use crate::{Finding, Fix, Rule};
use org_model::{Block, BlockKind};
use org_syntax::{By, Cut, Opener, Place, opener, unclosed};
use org_text::Note;
use std::ops::Range;

/// The blocks whose lines `org-unescape-code-in-string` reads.
const TAKES_A_COMMA: [&str; 3] = ["src", "example", "export"];

const RAW: [&str; 2] = ["comment", "verse"];

struct Around {
    end: Place,
    raw: bool,
}

pub(crate) fn find(note: &Note) -> Vec<Finding> {
    let blocks = &note.doc().blocks;
    let mut found: Vec<Finding> = Vec::new();
    let mut around: Vec<Around> = Vec::new();
    for u in unclosed(blocks) {
        let Some(cut) = u.cut.filter(|c| c.by == By::Heading) else {
            continue;
        };
        around.retain(|a| a.end.block >= u.block);
        if around.iter().any(|a| a.end < cut.end) {
            continue;
        }
        let in_raw = around.iter().any(|a| a.raw);
        let opens = opens(&blocks[u.block]);
        around.push(Around {
            end: cut.end,
            raw: match &opens {
                Some(Opener::Block(name)) => RAW.contains(&name.as_str()),
                opens => matches!(opens, Some(Opener::Latex(_))),
            },
        });
        let Some(Opener::Block(name)) = opens else {
            continue;
        };
        let Some(mut new) = finding(note, u.block, cut, &name) else {
            continue;
        };
        new.fix = new.fix.filter(|_| !in_raw);
        match found.last_mut() {
            Some(outer) if mends(outer, new.range.start) => {}
            Some(outer) if outer.range == new.range => {
                outer.fix = outer.fix.take().or(new.fix);
            }
            _ => found.push(new),
        }
    }
    found
}

fn mends(f: &Finding, heading: usize) -> bool {
    (f.fix.iter().flat_map(|f| &f.edits)).any(|(at, _)| at.start == heading)
}

fn finding(note: &Note, block: usize, cut: Cut, name: &str) -> Option<Finding> {
    let blocks = &note.doc().blocks;
    let below = block + 1..cut.end.block + 1;
    let again = |b: &Block| matches!(opens(b), Some(Opener::Block(n)) if n == name);
    if blocks[below.clone()].iter().any(again) {
        return None;
    }
    let headings: Vec<Range<usize>> = below
        .filter(|&i| matches!(blocks[i].kind, BlockKind::Heading(_)))
        .filter_map(|i| Some(note.block(i)?.1))
        .collect();
    let first = headings.first()?.clone();
    let shown = note.text()[first.clone()].trim_end_matches('\r').len();
    let commas = headings.iter().map(|h| (h.start..h.start, ",".to_owned()));
    Some(Finding {
        rule: Rule::HeadingInBlock,
        range: first.start..first.start + shown,
        message: format!("This line is a heading to Org, so the {name} block above ends here"),
        fix: TAKES_A_COMMA.contains(&name).then(|| Fix {
            label: "Put a comma before it",
            edits: commas.collect(),
        }),
    })
}

fn opens(b: &Block) -> Option<Opener<'_>> {
    let line = b.source.split('\n').next()?;
    opener(line.trim_start_matches([' ', '\t']))
}
