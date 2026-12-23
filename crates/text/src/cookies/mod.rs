mod props;

use crate::Note;
use crate::checkbox::Edit;
use crate::edit::TextEditor;
use crate::entry::{body_bounds, heading_level, parent_heading};
use org_model::{AtomKind, BlockKind, Document, DrawerBody, LiteralKind};
use org_syntax::spans::{Span, SpanKind, spans};
use org_syntax::{List, TodoKeywords};
use props::{has_word, inherited_cookie_data, local_cookie_data};
use std::collections::HashMap;
use std::ops::Range;

impl TextEditor {
    /// As `org-update-checkbox-count`.
    pub(crate) fn checkbox_cookie_edits(
        &self,
        heading: Option<usize>,
        body: Range<usize>,
        boxes: &HashMap<usize, char>,
    ) -> Vec<Edit> {
        let prop = local_cookie_data(self.note.doc(), heading);
        if prop.as_deref().is_some_and(|v| has_word(v, "todo", false)) {
            return Vec::new();
        }
        let recursive = prop
            .as_deref()
            .is_some_and(|v| has_word(v, "recursive", false));
        let mut edits = Vec::new();
        let count = scan_container(&self.note, body, 0, boxes, recursive, &mut edits);
        if let Some(h) = heading {
            let cookies = self.heading_cookies(h);
            push_cookies_at(self.text(), 0, cookies, count, Some(h), &mut edits);
        }
        edits
    }

    /// As `org-update-parent-todo-statistics`.
    pub(crate) fn update_todo_cookies(&mut self, h: usize) {
        let Some(ltoggle) = heading_level(self.note.doc(), h) else {
            return;
        };
        let Some(parent) = parent_heading(self.note.doc(), h) else {
            return;
        };
        let inherited = inherited_cookie_data(self.note.doc(), parent);
        let recursive = inherited
            .as_ref()
            .is_some_and(|(v, _)| has_word(v, "recursive", true));
        let lim = inherited.and_then(|(_, src)| src);
        let mut cur = Some(parent);
        let mut first = true;
        while let Some(anc) = cur {
            if !(recursive || first) || lim.is_some_and(|l| anc < l) {
                break;
            }
            first = false;
            if local_cookie_data(self.note.doc(), Some(anc))
                .as_deref()
                .is_some_and(|v| has_word(v, "checkbox", false))
            {
                break;
            }
            let cookies = self.heading_cookies(anc);
            if !cookies.is_empty() {
                let count = count_todo_children(self.note.doc(), anc, ltoggle, recursive);
                let edits: Vec<_> = cookies
                    .into_iter()
                    .filter_map(|(r, pct)| {
                        let text = format_cookie(count.0, count.1, pct);
                        (self.text()[r.clone()] != text).then_some((r, text))
                    })
                    .collect();
                if !edits.is_empty() {
                    self.keeping_tags(anc, |e| e.edit_many(edits));
                }
            }
            cur = parent_heading(self.note.doc(), anc);
        }
    }

    fn heading_cookies(&self, h: usize) -> Vec<(Range<usize>, bool)> {
        let Some(l) = self.heading_line(h) else {
            return Vec::new();
        };
        let within = l.at + l.parts.title.start..l.at + l.parts.title.end;
        let mut out = Vec::new();
        scan_text_cookies(self.text(), within, 0, &mut out);
        out
    }
}

fn scan_container(
    note: &Note,
    blocks: Range<usize>,
    base: usize,
    overrides: &HashMap<usize, char>,
    recursive: bool,
    edits: &mut Vec<Edit>,
) -> (usize, usize) {
    let direct = org_syntax::lists(&note.doc().blocks, blocks.clone());
    let has_box: Vec<bool> = direct
        .lists
        .iter()
        .map(|l| {
            l.items
                .iter()
                .any(|i| box_mark(note, i.block, overrides).is_some())
        })
        .collect();
    let mut total = direct.lists.iter().fold((0, 0), |acc, l| {
        let c = count_list(note, l, None, overrides, recursive);
        (acc.0 + c.0, acc.1 + c.1)
    });
    let mut own_cookies = Vec::new();
    let mut j = blocks.start;
    while j < blocks.end {
        let holder = direct.holder[j - blocks.start];
        let contributes = holder.is_none_or(|(l, _)| !has_box[l]);
        match &note.doc().blocks[j].kind {
            BlockKind::Begin(_) => {
                let end = matching_end(note.doc(), j, blocks.end);
                let sub = scan_container(note, j + 1..end, base, overrides, recursive, edits);
                if contributes {
                    total = (total.0 + sub.0, total.1 + sub.1);
                }
                j = (end + 1).min(blocks.end);
                continue;
            }
            BlockKind::Drawer(d) if matches!(d.body, DrawerBody::Lines(_)) => {
                if let Some(sub) = scan_opaque_container(note, j, base, recursive, edits)
                    && contributes
                {
                    total = (total.0 + sub.0, total.1 + sub.1);
                }
            }
            BlockKind::Literal(l) if l.kind == LiteralKind::Dynamic => {
                if let Some(sub) = scan_opaque_container(note, j, base, recursive, edits)
                    && contributes
                {
                    total = (total.0 + sub.0, total.1 + sub.1);
                }
            }
            BlockKind::Verbatim(v) if v.kind() == "verse" => {
                scan_verse_cookies(note, j, base, edits);
            }
            _ => {
                let cookies = block_cookies(note, j, blocks.end, base);
                if let Some((l, k)) = holder {
                    if !cookies.is_empty() {
                        let c = count_list(note, &direct.lists[l], Some(k), overrides, recursive);
                        push_cookies_at(note.text(), base, cookies, c, None, edits);
                    }
                } else {
                    own_cookies.extend(cookies);
                }
            }
        }
        j += 1;
    }
    push_cookies_at(note.text(), base, own_cookies, total, None, edits);
    total
}

fn scan_opaque_container(
    note: &Note,
    j: usize,
    base: usize,
    recursive: bool,
    edits: &mut Vec<Edit>,
) -> Option<(usize, usize)> {
    let (_, range) = note.block(j)?;
    let (body_start, close_start) = body_bounds(note.text(), range)?;
    let sub_note = Note::new(&note.text()[body_start..close_start]);
    let empty = HashMap::new();
    Some(scan_container(
        &sub_note,
        0..sub_note.doc().blocks.len(),
        base + body_start,
        &empty,
        recursive,
        edits,
    ))
}

fn scan_verse_cookies(note: &Note, j: usize, base: usize, edits: &mut Vec<Edit>) {
    let Some((_, range)) = note.block(j) else {
        return;
    };
    let Some((body_start, close_start)) = body_bounds(note.text(), range) else {
        return;
    };
    let mut found = Vec::new();
    scan_text_cookies(note.text(), body_start..close_start, base, &mut found);
    push_cookies_at(note.text(), base, found, (0, 0), None, edits);
}

fn block_cookies(note: &Note, j: usize, limit: usize, base: usize) -> Vec<(Range<usize>, bool)> {
    let Some((block, lines)) = note.block(j) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match &block.kind {
        BlockKind::Paragraph(_) => scan_text_cookies(note.text(), lines, base, &mut out),
        BlockKind::ListItem(it) => {
            let from = lines.start + it.indent.len() + it.marker.len();
            scan_text_cookies(note.text(), from..lines.end, base, &mut out);
        }
        BlockKind::Footnote(f) => {
            let skip = (4 + f.label.len() + 1 + f.gap.len()).min(lines.len());
            scan_text_cookies(note.text(), lines.start + skip..lines.end, base, &mut out);
        }
        BlockKind::Keyword(k) if is_affiliated_caption(note.doc(), j, limit) => {
            let key_start = lines.start + k.indent.len() + 2;
            if k.key.len() > 8
                && k.key[..8].eq_ignore_ascii_case("caption[")
                && k.key.ends_with(']')
            {
                let dual = key_start + 8..key_start + k.key.len() - 1;
                scan_text_cookies(note.text(), dual, base, &mut out);
            }
            let val_start = (key_start + k.key.len() + 1 + k.gap.len()).min(lines.end);
            scan_text_cookies(note.text(), val_start..lines.end, base, &mut out);
        }
        _ => {}
    }
    out
}

fn is_affiliated_caption(doc: &Document, j: usize, limit: usize) -> bool {
    let BlockKind::Keyword(k) = &doc.blocks[j].kind else {
        return false;
    };
    let is_cap = k.key.eq_ignore_ascii_case("caption")
        || (k.key.len() > 8 && k.key[..8].eq_ignore_ascii_case("caption[") && k.key.ends_with(']'));
    if !is_cap {
        return false;
    }
    let mut cur = j;
    while cur + 1 < limit && doc.blocks[cur].trailing.is_empty() {
        let next = &doc.blocks[cur + 1];
        if matches!(
            crate::settings::role(next).0,
            crate::settings::Role::Affiliated(_)
        ) {
            cur += 1;
            continue;
        }
        return !matches!(
            next.kind,
            BlockKind::Heading(_) | BlockKind::End(_) | BlockKind::Planning(_)
        ) && !matches!(
            &next.kind,
            BlockKind::Literal(l) if matches!(l.kind, LiteralKind::Comment | LiteralKind::Clock)
        );
    }
    false
}

fn scan_text_cookies(
    text: &str,
    within: Range<usize>,
    base: usize,
    out: &mut Vec<(Range<usize>, bool)>,
) {
    let slice = &text[within.clone()];
    if !slice.contains(['%', '/']) {
        return;
    }
    collect_span_cookies(&spans(slice), base + within.start, out);
}

fn collect_span_cookies(list: &[Span], offset: usize, out: &mut Vec<(Range<usize>, bool)>) {
    for sp in list {
        match &sp.kind {
            SpanKind::Atom(AtomKind::Cookie(c)) => out.push((
                offset + sp.range.start..offset + sp.range.end,
                c.ends_with('%'),
            )),
            SpanKind::Mark { children, .. } => collect_span_cookies(children, offset, out),
            _ => {}
        }
    }
}

fn count_list(
    note: &Note,
    list: &List,
    parent: Option<usize>,
    overrides: &HashMap<usize, char>,
    recursive: bool,
) -> (usize, usize) {
    let items = (list.under(parent)).filter(|i| recursive || i.parent == parent);
    let (mut on, mut all) = (0, 0);
    for i in items {
        if let Some(m) = box_mark(note, i.block, overrides) {
            all += 1;
            if m == 'X' {
                on += 1;
            }
        }
    }
    (on, all)
}

fn box_mark(note: &Note, b: usize, overrides: &HashMap<usize, char>) -> Option<char> {
    overrides
        .get(&b)
        .copied()
        .or_else(|| match &note.doc().blocks.get(b)?.kind {
            BlockKind::ListItem(it) => it.checkbox(),
            _ => None,
        })
}

pub(crate) fn quote_around(doc: &Document, i: usize, within: Range<usize>) -> Range<usize> {
    let mut depth = 0usize;
    for j in (within.start..i).rev() {
        match doc.blocks[j].kind {
            BlockKind::End(_) => depth += 1,
            BlockKind::Begin(_) if depth == 0 => {
                return j + 1..matching_end(doc, j, within.end);
            }
            BlockKind::Begin(_) => depth -= 1,
            _ => {}
        }
    }
    within
}

fn matching_end(doc: &Document, open: usize, limit: usize) -> usize {
    let mut depth = 0usize;
    for (j, block) in doc.blocks.iter().enumerate().take(limit).skip(open) {
        match block.kind {
            BlockKind::Begin(_) => depth += 1,
            BlockKind::End(_) if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    return j;
                }
            }
            _ => {}
        }
    }
    limit
}

fn format_cookie(on: usize, all: usize, percent: bool) -> String {
    match percent {
        true => format!("[{}%]", 100 * on / all.max(1)),
        false => format!("[{on}/{all}]"),
    }
}

fn push_cookies_at(
    text: &str,
    base: usize,
    cookies: Vec<(Range<usize>, bool)>,
    count: (usize, usize),
    heading: Option<usize>,
    edits: &mut Vec<Edit>,
) {
    for (r, pct) in cookies {
        let new = format_cookie(count.0, count.1, pct);
        if text[r.start - base..r.end - base] != new {
            edits.push((r, new, heading));
        }
    }
}

fn count_todo_children(
    doc: &Document,
    anc: usize,
    ltoggle: usize,
    recursive: bool,
) -> (usize, usize) {
    let Some(anc_level) = heading_level(doc, anc) else {
        return (0, 0);
    };
    let words = TodoKeywords::of(doc);
    let (mut done, mut all) = (0, 0);
    for b in &doc.blocks[anc + 1..] {
        let BlockKind::Heading(head) = &b.kind else {
            continue;
        };
        if head.level <= anc_level {
            break;
        }
        if (recursive || head.level == ltoggle)
            && let Some(kw) = head.keyword.as_deref()
        {
            all += 1;
            if words.is_done(kw) {
                done += 1;
            }
        }
    }
    (done, all)
}
