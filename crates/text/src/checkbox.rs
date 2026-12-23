//! As `org-toggle-checkbox`.
use crate::edit::TextEditor;
use org_model::{BlockKind, DrawerBody, ListItem};
use org_syntax::List;
use std::collections::HashMap;
use std::ops::Range;

pub(crate) type Edit = (Range<usize>, String, Option<usize>);

impl TextEditor {
    pub fn toggle_checkbox_at_caret(&mut self) -> bool {
        let Some(i) = self.note.block_holding(self.sel.head) else {
            return false;
        };
        self.item(i).is_some_and(|it| it.checkbox.is_some()) && self.toggle_checkbox(i)
    }

    pub fn toggle_checkbox(&mut self, i: usize) -> bool {
        let Some(c) = self.item(i).and_then(ListItem::checkbox) else {
            return false;
        };
        let (heading, body) = self.section(i);
        let quote = crate::cookies::quote_around(self.note.doc(), i, body.clone());
        let found = org_syntax::lists(&self.note.doc().blocks, quote.clone());
        let Some((l, at)) = found.holder[i - quote.start] else {
            return false;
        };
        let list = &found.lists[l];
        let mut boxes: HashMap<usize, char> = self.boxes(list);
        boxes.insert(i, if c == 'X' { ' ' } else { 'X' });
        fix_parents(list, &mut boxes);
        if self.ordered(heading) && !hold_order(list, &mut boxes, at) {
            return false;
        }
        let mut edits = self.box_edits(&boxes);
        edits.extend(self.checkbox_cookie_edits(heading, body, &boxes));
        if edits.is_empty() {
            return true;
        }
        let (lines, body): (Vec<_>, Vec<_>) = edits.into_iter().partition(|(_, _, h)| h.is_some());
        self.one_step(|e| {
            e.edit_many(body.into_iter().map(|(r, t, _)| (r, t)).collect());
            if let Some(h) = lines.first().and_then(|(_, _, h)| *h) {
                let lines = lines.into_iter().map(|(r, t, _)| (r, t)).collect();
                e.keeping_tags(h, |e| e.edit_many(lines));
            }
        });
        self.keep_caret();
        true
    }

    fn item(&self, i: usize) -> Option<&ListItem> {
        match &self.note.doc().blocks.get(i)?.kind {
            BlockKind::ListItem(item) => Some(item),
            _ => None,
        }
    }

    fn section(&self, i: usize) -> (Option<usize>, Range<usize>) {
        let blocks = &self.note.doc().blocks;
        let heading = |j: &usize| matches!(blocks[*j].kind, BlockKind::Heading(_));
        let start = (0..=i).rev().find(heading);
        let end = (i + 1..blocks.len()).find(heading).unwrap_or(blocks.len());
        (start, start.map_or(0, |h| h + 1)..end)
    }

    fn ordered(&self, h: Option<usize>) -> bool {
        let blocks = &self.note.doc().blocks;
        blocks
            .iter()
            .skip(h.unwrap_or(0))
            .take(3)
            .any(|b| match &b.kind {
                BlockKind::Drawer(d) => match &d.body {
                    DrawerBody::Properties(ps) => ps.iter().any(|p| {
                        p.key.eq_ignore_ascii_case("ordered")
                            && !matches!(p.value.trim(), "" | "nil")
                    }),
                    DrawerBody::Lines(_) => false,
                },
                _ => false,
            })
    }

    fn boxes(&self, list: &List) -> HashMap<usize, char> {
        list.items
            .iter()
            .filter_map(|i| Some((i.block, self.item(i.block)?.checkbox()?)))
            .collect()
    }

    fn box_edits(&self, boxes: &HashMap<usize, char>) -> Vec<Edit> {
        let mut out = Vec::new();
        for (&b, &mark) in boxes {
            let Some(item) = self.item(b) else { continue };
            let (Some(at), Some(c)) = (item.checkbox, item.checkbox()) else {
                continue;
            };
            if c != mark {
                let (_, lines) = self.note.block(b).expect("item");
                let at = lines.start + item.indent.len() + at + 1;
                out.push((at..at + c.len_utf8(), mark.to_string(), None));
            }
        }
        out
    }
}

/// As `org-list-struct-fix-box`.
fn fix_parents(list: &List, boxes: &mut HashMap<usize, char>) {
    let mut parents: Vec<usize> = (0..list.items.len())
        .filter(|&p| {
            boxes.contains_key(&list.items[p].block) && list.children(Some(p)).next().is_some()
        })
        .collect();
    parents.reverse();
    for p in parents {
        let marks: Vec<char> = list
            .children(Some(p))
            .filter_map(|i| boxes.get(&i.block).copied())
            .collect();
        let (on, off) = (marks.contains(&'X'), marks.contains(&' '));
        let mark = match () {
            _ if (on && off) || marks.contains(&'-') => '-',
            _ if on => 'X',
            _ if off => ' ',
            _ => continue,
        };
        boxes.insert(list.items[p].block, mark);
    }
}

/// Org refuses a toggle that `:ORDERED:` holds back.
fn hold_order(list: &List, boxes: &mut HashMap<usize, char>, toggled: usize) -> bool {
    let order: Vec<(usize, usize)> = list
        .items
        .iter()
        .enumerate()
        .map(|(k, i)| (k, i.block))
        .filter(|(_, b)| boxes.contains_key(b))
        .collect();
    let Some(first) = order.iter().position(|(_, b)| boxes[b] == ' ') else {
        return true;
    };
    if !order[first..].iter().any(|(_, b)| boxes[b] == 'X') {
        return true;
    }
    if toggled > order[first].0 {
        return false;
    }
    for (_, b) in &order[first..] {
        boxes.insert(*b, ' ');
    }
    fix_parents(list, boxes);
    true
}
