use crate::Edit;
use org_model::BlockKind;
use org_text::Note;

pub fn format(note: &Note) -> Vec<Edit> {
    note.blocks()
        .filter_map(|(_, block, lines)| {
            let BlockKind::Table(table) = &block.kind else {
                return None;
            };
            let aligned = org_syntax::align_table(table);
            let start = lines.start;
            let old = &note.text()[start..start + block.source.len()];
            Edit::between(old, &aligned).map(|e| Edit {
                range: start + e.range.start..start + e.range.end,
                text: e.text,
            })
        })
        .collect()
}
