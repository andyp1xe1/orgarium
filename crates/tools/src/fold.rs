use crate::outline::{Section, outline};
use org_model::BlockKind;
use org_text::Note;
use std::ops::Range;

pub fn folds(note: &Note) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    sections(&outline(note), &mut out);
    for (_, block, lines) in note.blocks() {
        let foldable = matches!(block.kind, BlockKind::Drawer(_) | BlockKind::Verbatim(_));
        if foldable && note.text()[lines.clone()].contains('\n') {
            out.push(lines);
        }
    }
    out.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    out
}

fn sections(list: &[Section], out: &mut Vec<Range<usize>>) {
    for s in list {
        out.push(s.heading.start..s.range.end);
        sections(&s.children, out);
    }
}
