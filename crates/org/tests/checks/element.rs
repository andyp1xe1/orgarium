use org_model::{AtomKind, Block, BlockKind, LiteralKind, MarkKind};
use org_syntax::spans::{Opaque, Span, SpanKind};
use std::ops::Range;

/// As `element-show`.
fn show(s: &str) -> String {
    let mut out = String::new();
    for (n, part) in s
        .split([' ', '\t', '\n'])
        .filter(|p| !p.is_empty())
        .enumerate()
    {
        if n > 0 {
            out.push(' ');
        }
        out.push_str(part);
    }
    out.trim_matches([' ', '\t', '\n', '\r'])
        .replace('\u{200b}', "<ZWSP>")
}

fn type_name(kind: &SpanKind) -> &'static str {
    match kind {
        SpanKind::Mark { kind, .. } => match kind {
            MarkKind::Bold => "bold",
            MarkKind::Italic => "italic",
            MarkKind::Underline => "underline",
            MarkKind::Strike => "strike-through",
            MarkKind::Code => "code",
            MarkKind::Verbatim => "verbatim",
            MarkKind::Link(_) | MarkKind::Url => "link",
            MarkKind::Footnote(_) => "footnote-reference",
        },
        SpanKind::Opaque(o) => match o {
            Opaque::ExportSnippet => "export-snippet",
            Opaque::Macro => "macro",
            Opaque::BabelCall => "inline-babel-call",
            Opaque::InlineSource => "inline-src-block",
        },
        SpanKind::Atom(a) => match a {
            AtomKind::Timestamp(_) => "timestamp",
            AtomKind::Link(_) => "link",
            AtomKind::Math { .. } => "latex-fragment",
            AtomKind::Entity(_) => "entity",
            AtomKind::FootnoteRef(_) => "footnote-reference",
            AtomKind::Cookie(_) => "statistics-cookie",
        },
    }
}

/// Emacs counts places from 1, in characters.
pub struct Places(Vec<usize>);

impl Places {
    fn of(doc: &str) -> Self {
        let mut at = vec![0; doc.len() + 1];
        let mut n = 1;
        for (b, c) in doc.char_indices() {
            at[b] = n;
            n += 1;
            at[b + 1..b + c.len_utf8()].fill(n);
        }
        at[doc.len()] = n;
        Places(at)
    }
}

#[derive(Clone, Copy)]
struct At<'a>(usize, &'a Places);

impl At<'_> {
    fn place(self, offset: usize) -> usize {
        self.1.0[self.0 + offset]
    }

    fn plus(self, offset: usize) -> Self {
        At(self.0 + offset, self.1)
    }
}

/// In `org-element-map` order.
fn objects(
    s: &str,
    at: At,
    spans: &[Span],
    range: Range<usize>,
    text: bool,
    out: &mut Vec<String>,
) {
    let mut from = range.start;
    let plain = |from: usize, to: usize, out: &mut Vec<String>| {
        if text && s[from..to].contains('\u{200b}') {
            out.push(format!("TEXT\t{}", show(&s[from..to])));
        }
    };
    for sp in spans {
        plain(from, sp.range.start, out);
        out.push(format!(
            "{}\t{}\t{}\t{}",
            type_name(&sp.kind),
            at.place(sp.range.start),
            at.place(sp.range.end),
            show(&s[sp.range.clone()])
        ));
        if let SpanKind::Mark {
            kind,
            inner,
            children,
        } = &sp.kind
            && !kind.literal()
        {
            objects(s, at, children, inner.clone(), text, out);
        }
        from = sp.range.end;
    }
    plain(from, range.end, out);
}

fn objects_in(s: &str, at: At, range: Range<usize>, text: bool, out: &mut Vec<String>) {
    let at = at.plus(range.start);
    let part = &s[range];
    objects(
        part,
        at,
        &org_syntax::spans::spans(part),
        0..part.len(),
        text,
        out,
    );
}

fn element(block: &Block) -> Option<&'static str> {
    Some(match &block.kind {
        BlockKind::Heading(_) => "headline",
        BlockKind::Planning(_) => "planning",
        BlockKind::Drawer(d) if d.is_properties() => "property-drawer",
        BlockKind::Drawer(_) => "drawer",
        BlockKind::ListItem(_) => "item",
        BlockKind::Table(_) => "table",
        BlockKind::Footnote(_) => "footnote-definition",
        BlockKind::Begin(f) => match f.kind().as_str() {
            "quote" => "quote-block",
            "center" => "center-block",
            _ => "special-block",
        },
        BlockKind::Verbatim(v) => match v.kind().as_str() {
            "src" => "src-block",
            "example" => "example-block",
            "export" => "export-block",
            "comment" => "comment-block",
            _ => "verse-block",
        },
        BlockKind::Literal(l) => match l.kind {
            LiteralKind::LatexEnv => "latex-environment",
            LiteralKind::FixedWidth => "fixed-width",
            LiteralKind::Comment => "comment",
            LiteralKind::Rule => "horizontal-rule",
            LiteralKind::Clock => "clock",
            LiteralKind::Diary => "diary-sexp",
            LiteralKind::Dynamic => "dynamic-block",
            LiteralKind::Unknown => "unknown",
        },
        BlockKind::End(_) | BlockKind::Keyword(_) | BlockKind::Title(_) => return None,
        BlockKind::Paragraph(_) => return None,
    })
}

fn block(b: &Block, at: At, out: &mut Vec<String>) {
    let src = b.source.as_str();
    match &b.kind {
        BlockKind::Heading(h) => {
            let line = src.split('\n').next().unwrap_or_default();
            let line = line.strip_suffix('\r').unwrap_or(line);
            let parts =
                org_syntax::heading_parts(line, h.level, |w| h.keyword.as_deref() == Some(w));
            out.push(format!(
                "headline\t{}\t{}\t{}\t{}",
                h.keyword.as_deref().unwrap_or("-"),
                h.priority.map_or("-".into(), |p| p.to_string()),
                &line[parts.title.clone()],
                h.tags.join(":")
            ));
            objects_in(line, at, parts.title, false, out);
        }
        BlockKind::Paragraph(_) => objects_in(src, at, 0..src.len(), true, out),
        BlockKind::ListItem(item) => {
            out.push("item".into());
            let start = (item.indent.len() + item.marker.len()).min(src.len());
            let (tag, text) = item_tag(src, start);
            if let Some(tag) = tag {
                objects_in(src, at, tag, false, out);
            }
            objects_in(src, at, text..src.len(), true, out);
        }
        BlockKind::Footnote(f) => {
            out.push("footnote-definition".into());
            let start = format!("[fn:{}]{}", f.label, f.gap).len();
            objects_in(src, at, start.min(src.len())..src.len(), true, out);
        }
        BlockKind::Table(_) => {
            out.push("table".into());
            let mut start = 0;
            for line in src.split_inclusive('\n') {
                let content = line.strip_suffix('\n').unwrap_or(line);
                table_row(
                    content.strip_suffix('\r').unwrap_or(content),
                    at.plus(start),
                    out,
                );
                start += line.len();
            }
        }
        _ => out.extend(element(b).map(str::to_owned)),
    }
}

fn item_tag(src: &str, start: usize) -> (Option<Range<usize>>, usize) {
    let line_end = src[start..].find('\n').map_or(src.len(), |n| start + n);
    let line = &src[start..line_end];
    let found = line.rmatch_indices("::").find(|(at, _)| {
        let after = &line[at + 2..];
        *at > 0
            && line[..*at].ends_with([' ', '\t'])
            && (after.is_empty() || after.starts_with([' ', '\t']))
    });
    let Some((at, _)) = found else {
        return (None, start);
    };
    let tag_end = start + line[..at].trim_end_matches([' ', '\t']).len();
    let rest = start + at + 2;
    let text = rest
        + (src[rest..line_end].len() - src[rest..line_end].trim_start_matches([' ', '\t']).len());
    (Some(start..tag_end), text)
}

fn table_row(line: &str, at: At, out: &mut Vec<String>) {
    let row = line.trim_start();
    if !row.starts_with('|') || row.starts_with("|-") {
        return;
    }
    let mut cells: Vec<&str> = row[1..].split('|').collect();
    if row.len() > 1 && row.ends_with('|') {
        cells.pop();
    }
    let mut start = line.len() - row.len() + 1;
    for cell in cells {
        let at = at.plus(start);
        start += cell.len() + 1;
        let spans: Vec<_> = org_syntax::spans::cell_spans(cell)
            .into_iter()
            .filter(|span| !matches!(span.kind, SpanKind::Atom(AtomKind::Cookie(_))))
            .collect();
        objects(cell, at, &spans, 0..cell.len(), false, out);
    }
}

pub fn ours(src: &str) -> String {
    let mut out = Vec::new();
    let places = Places::of(src);
    let doc = org_syntax::parse(src);
    let mut start = doc.leading.len();
    for b in &doc.blocks {
        block(b, At(start, &places), &mut out);
        start += b.source.len() + b.trailing.len();
    }
    out.iter().map(|l| format!("{l}\n")).collect()
}

pub fn unplaced(printed: &str) -> String {
    let line = |l: &str| {
        let f: Vec<&str> = l.split('\t').collect();
        let placed = f.len() == 4
            && f[0] != "headline"
            && f[1..3].iter().all(|n| n.parse::<usize>().is_ok());
        match placed {
            true => format!("{}\t{}\n", f[0], f[3]),
            false => format!("{l}\n"),
        }
    };
    printed.lines().map(line).collect()
}
