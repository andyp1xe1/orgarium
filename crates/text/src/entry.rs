use org_model::{BlockKind, Document, DrawerBody, LiteralKind, Property};
use std::ops::Range;

pub(crate) fn heading_level(doc: &Document, h: usize) -> Option<usize> {
    match &doc.blocks.get(h)?.kind {
        BlockKind::Heading(head) => Some(head.level),
        _ => None,
    }
}

pub(crate) fn parent_heading(doc: &Document, h: usize) -> Option<usize> {
    let level = heading_level(doc, h).filter(|&l| l > 1)?;
    (0..h)
        .rev()
        .find(|&i| heading_level(doc, i).is_some_and(|l| l < level))
}

pub(crate) fn entry_end(doc: &Document, h: usize) -> usize {
    ((h + 1)..doc.blocks.len())
        .find(|&i| matches!(doc.blocks[i].kind, BlockKind::Heading(_)))
        .unwrap_or(doc.blocks.len())
}

pub(crate) fn planning_block(doc: &Document, h: usize) -> Option<usize> {
    let next = doc.blocks.get(h + 1)?;
    matches!(next.kind, BlockKind::Planning(_)).then_some(h + 1)
}

pub(crate) fn property_drawer(doc: &Document, h: Option<usize>) -> Option<usize> {
    let Some(h) = h else {
        let mut blocks = doc.blocks.iter().enumerate();
        return blocks
            .find(|(_, b)| !matches!(&b.kind, BlockKind::Literal(l) if l.kind == LiteralKind::Comment))
            .and_then(|(i, b)| matches!(&b.kind, BlockKind::Drawer(d) if d.is_properties()).then_some(i));
    };
    let after = planning_block(doc, h).unwrap_or(h);
    if !doc.blocks[after].trailing.is_empty() {
        return None;
    }
    matches!(&doc.blocks.get(after + 1)?.kind, BlockKind::Drawer(d) if d.is_properties())
        .then_some(after + 1)
}

pub(crate) fn last_meta_block(doc: &Document, h: usize) -> usize {
    property_drawer(doc, Some(h))
        .or_else(|| planning_block(doc, h))
        .unwrap_or(h)
}

pub(crate) fn drawer_props(doc: &Document, idx: usize) -> &[Property] {
    match doc.blocks.get(idx).map(|b| &b.kind) {
        Some(BlockKind::Drawer(d)) => match &d.body {
            DrawerBody::Properties(props) => props,
            DrawerBody::Lines(_) => &[],
        },
        _ => &[],
    }
}

pub(crate) fn local_prop<'a>(doc: &'a Document, h: Option<usize>, key: &str) -> Option<&'a str> {
    let props = drawer_props(doc, property_drawer(doc, h)?);
    let p = props.iter().find(|p| p.key.eq_ignore_ascii_case(key))?;
    Some(p.value.as_str())
}

/// Org's order: its own, its ancestors', the file's drawer, then the last `#+PROPERTY:` line.
pub(crate) fn inherited_prop<'a>(doc: &'a Document, h: usize, key: &str) -> Option<&'a str> {
    let mut at = Some(h);
    while let Some(i) = at {
        if let Some(v) = local_prop(doc, Some(i), key) {
            return Some(v);
        }
        at = parent_heading(doc, i);
    }
    if let Some(i) = property_drawer(doc, None) {
        return drawer_props(doc, i)
            .iter()
            .find(|p| p.key.eq_ignore_ascii_case(key))
            .map(|p| p.value.as_str())
            .or_else(|| file_property(doc, key));
    }
    file_property(doc, key)
}

fn file_property<'a>(doc: &'a Document, key: &str) -> Option<&'a str> {
    file_properties(doc)
        .filter(|(name, v)| name.eq_ignore_ascii_case(key) && !v.is_empty())
        .map(|(_, v)| v)
        .next_back()
}

pub(crate) fn file_properties(doc: &Document) -> impl DoubleEndedIterator<Item = (&str, &str)> {
    doc.blocks.iter().filter_map(|b| match &b.kind {
        BlockKind::Keyword(k) if k.key.eq_ignore_ascii_case("property") => {
            let line = k.value.text.trim();
            Some(match line.split_once(char::is_whitespace) {
                Some((name, rest)) => (name, rest.trim()),
                None => (line, ""),
            })
        }
        _ => None,
    })
}

pub(crate) fn startup_options(doc: &Document) -> impl Iterator<Item = String> {
    let blanks = [' ', '\t', '\n', '\r', '\x0b', '\x0c'];
    org_syntax::keywords(&doc.blocks, |k| k.key.eq_ignore_ascii_case("startup"))
        .into_iter()
        .flat_map(move |k| {
            (k.value.text.split(blanks))
                .filter(|w| !w.is_empty())
                .map(str::to_ascii_lowercase)
                .collect::<Vec<_>>()
        })
}

pub(crate) fn body_bounds(text: &str, range: Range<usize>) -> Option<(usize, usize)> {
    let slice = &text[range.clone()];
    let open_nl = slice.find('\n')?;
    let close_nl = slice.rfind('\n')?;
    Some((range.start + open_nl + 1, range.start + close_nl + 1))
}
