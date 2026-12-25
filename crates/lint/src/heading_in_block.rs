use crate::{Finding, Fix, Rule};
use org_model::BlockKind;
use org_syntax::{Opener, block_end, heading, opener};
use org_text::Note;
use std::ops::Range;

/// The blocks whose lines `org-unescape-code-in-string` reads.
const TAKES_A_COMMA: [&str; 3] = ["src", "example", "export"];

struct Cut {
    name: String,
    block: Range<usize>,
    headings: Vec<Range<usize>>,
}

pub(crate) fn find(note: &Note) -> impl Iterator<Item = Finding> {
    note.blocks()
        .filter(|(_, b, _)| !matches!(b.kind, BlockKind::Begin(_) | BlockKind::Verbatim(_)))
        .filter_map(|(_, _, lines)| cut(note.text(), lines.start))
        .filter_map(|cut| {
            let commas: Vec<(Range<usize>, String)> = (cut.headings.iter())
                .map(|h| (h.start..h.start, ",".to_owned()))
                .collect();
            whole_with(note, &cut, &commas).then(|| Finding {
                rule: Rule::HeadingInBlock,
                range: cut.headings[0].clone(),
                message: format!(
                    "This line is a heading to Org, so the {} block above ends here",
                    cut.name
                ),
                fix: (TAKES_A_COMMA.contains(&cut.name.as_str())).then_some(Fix {
                    label: "Put a comma before it",
                    edits: commas,
                }),
            })
        })
}

fn cut(text: &str, start: usize) -> Option<Cut> {
    let mut lines = lines(text, start);
    let name = block_name(&text[lines.next()?])?;
    let mut headings = Vec::new();
    for line in lines {
        let l = &text[line.clone()];
        if block_end(l, &name) {
            return (!headings.is_empty()).then_some(Cut {
                name,
                block: start..line.end,
                headings,
            });
        }
        if block_name(l).as_ref() == Some(&name) {
            return None;
        }
        if heading(l).is_some() {
            headings.push(line.start..line.start + l.trim_end_matches('\r').len());
        }
    }
    None
}

fn whole_with(note: &Note, cut: &Cut, commas: &[(Range<usize>, String)]) -> bool {
    let above = note
        .blocks()
        .take_while(|(_, _, r)| r.start < cut.block.start);
    let section = (above
        .filter(|(_, b, _)| matches!(b.kind, BlockKind::Heading(_)))
        .last())
    .map_or(0, |(_, _, r)| r.start);
    let mut text = note.text()[section..cut.block.end].to_owned();
    for (at, comma) in commas.iter().rev() {
        text.insert_str(at.start - section, comma);
    }
    let start = cut.block.start - section;
    let read = Note::new(text.as_str());
    let first = read.blocks().find(|(_, _, r)| r.start == start);
    let last = read.blocks().last();
    first.is_some_and(|(_, b, _)| matches!(b.kind, BlockKind::Begin(_) | BlockKind::Verbatim(_)))
        && last
            .is_some_and(|(_, b, _)| matches!(b.kind, BlockKind::End(_) | BlockKind::Verbatim(_)))
}

fn block_name(line: &str) -> Option<String> {
    match opener(line.trim_start_matches([' ', '\t']))? {
        Opener::Block(name) => Some(name),
        _ => None,
    }
}

fn lines(text: &str, start: usize) -> impl Iterator<Item = Range<usize>> {
    let mut at = start;
    text[start..].split('\n').map(move |l| {
        let line = at..at + l.len();
        at = line.end + 1;
        line
    })
}
