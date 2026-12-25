use org_text::Note;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub range: Range<usize>,
    pub rule: &'static str,
    pub message: String,
}

pub fn lint(note: &Note) -> Vec<Finding> {
    note.blocks()
        .filter(|(_, block, _)| org_syntax::open_ended(block))
        .map(|(_, _, lines)| {
            let first = note.text()[lines.clone()].split('\n').next().unwrap_or("");
            Finding {
                range: lines.start..lines.start + first.len(),
                rule: "unclosed",
                message: format!(
                    "{} has no closing line, so Org reads it as text",
                    first.trim()
                ),
            }
        })
        .collect()
}
