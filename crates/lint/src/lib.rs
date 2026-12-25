mod heading_in_block;

use org_text::Note;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    HeadingInBlock,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub rule: Rule,
    pub range: Range<usize>,
    pub message: String,
    pub fix: Option<Fix>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    pub label: &'static str,
    pub edits: Vec<(Range<usize>, String)>,
}

pub fn lint(note: &Note) -> Vec<Finding> {
    let mut found: Vec<Finding> = heading_in_block::find(note).collect();
    found.sort_by_key(|f| f.range.start);
    found
}
