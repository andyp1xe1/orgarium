use crate::containers::Containers;
use crate::ends::Ends;
use crate::lines::{Opener, drawer_end, opener, split_indent};
use org_model::{Block, BlockKind, LiteralKind};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unclosed {
    pub block: usize,
    pub cut: Option<Cut>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub by: By,
    pub end: Place,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub block: usize,
    pub line: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Heading,
    Footnote,
    Item,
}

pub fn unclosed(blocks: &[Block]) -> Vec<Unclosed> {
    let mut lines = Vec::new();
    let mut starts = Vec::with_capacity(blocks.len() + 1);
    for b in blocks {
        starts.push(lines.len());
        lines.extend(b.source.split_inclusive('\n'));
        lines.extend(b.trailing.split_inclusive('\n'));
    }
    starts.push(lines.len());
    let mut found = Vec::new();
    level(blocks, (&lines, &starts), 0..blocks.len(), &mut found);
    found.sort_by_key(|u| u.block);
    found
}

fn level(
    blocks: &[Block],
    (lines, starts): (&[&str], &[usize]),
    range: Range<usize>,
    found: &mut Vec<Unclosed>,
) {
    let from = starts[range.start];
    let mut ends = Ends::past_headings(&lines[from..starts[range.end]]);
    let mut open = Containers::default();
    let mut inner = None;
    for i in range {
        let b = &blocks[i];
        if !open.in_block() && !closed(b) {
            let line = lines[starts[i]];
            let opens = opener(split_indent(line).1).filter(|opens| {
                !matches!(opens, Opener::Dynamic { named: false }) && !drawer_end(line)
            });
            let place = |line: usize| {
                let block = starts.partition_point(|&s| s <= line) - 1;
                Place {
                    block,
                    line: line - starts[block],
                }
            };
            found.extend(opens.map(|opens| Unclosed {
                block: i,
                cut: (ends.cut(starts[i] - from, &opens, &open)).map(|(by, end)| Cut {
                    by,
                    end: place(from + end),
                }),
            }));
        }
        let was_in = open.in_block();
        open.read(b);
        match (was_in, open.in_block()) {
            (false, true) => inner = Some(i + 1),
            (true, false) => {
                let start = inner.take().unwrap_or(i);
                level(blocks, (lines, starts), start..i, found);
            }
            _ => {}
        }
    }
}

fn closed(b: &Block) -> bool {
    match &b.kind {
        BlockKind::Begin(_) | BlockKind::End(_) | BlockKind::Verbatim(_) | BlockKind::Drawer(_) => {
            true
        }
        BlockKind::Literal(l) => matches!(l.kind, LiteralKind::Dynamic | LiteralKind::LatexEnv),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Cuts<'a> = &'a [(&'a str, Option<(By, &'a str)>)];

    #[test]
    fn a_block_that_does_not_close_says_what_cut_it() {
        let cases: [(&str, Cuts); 17] = [
            ("#+begin_src\na\n#+end_src\n* H\n", &[]),
            ("#+begin_src\na\n", &[("#+begin_src", None)]),
            (
                "#+begin_src\na\n* H\n* I\nb\n#+end_src\n",
                &[("#+begin_src", Some((By::Heading, "#+end_src")))],
            ),
            (
                "#+begin_quote\n* H\n#+end_quote\n",
                &[("#+begin_quote", Some((By::Heading, "#+end_quote")))],
            ),
            (
                "[fn:1] n\n#+begin_src\na\n\n\nb\n#+end_src\n",
                &[("#+begin_src", Some((By::Footnote, "#+end_src")))],
            ),
            (
                "[fn:1] n\n#+begin_src\n* H\n\n\n#+end_src\n",
                &[("#+begin_src", Some((By::Footnote, "#+end_src")))],
            ),
            (
                "- i\n  \\begin{x}\nq\n  \\end{x}\n",
                &[("  \\begin{x}", Some((By::Item, "  \\end{x}")))],
            ),
            ("- i\n  #+begin_src\nq\n\n\n#+end_src\n", &[]),
            (
                ":X:\na\n* H\n:END:\n",
                &[(":X:", Some((By::Heading, ":END:")))],
            ),
            (
                "#+begin_quote\n#+begin_src\na\n#+end_quote\n* H\n#+end_src\n",
                &[("#+begin_src", None)],
            ),
            (
                "#+begin_quote\n\n[fn:1] n\n#+begin_src\n\n\n#+end_src\n#+end_quote\n",
                &[("#+begin_src", Some((By::Footnote, "#+end_src")))],
            ),
            (
                "#+begin_src\n#+begin_example\n* H\n#+end_src\n",
                &[
                    ("#+begin_src", Some((By::Heading, "#+end_src"))),
                    ("#+begin_example", None),
                ],
            ),
            (
                "#+begin: x\n* H\n#+end\n",
                &[("#+begin: x", Some((By::Heading, "#+end")))],
            ),
            ("#+begin: x\na\n#+end\n* H\n#+end:\n", &[]),
            ("#+begin:\na\n#+end:\n\n#+begin:\n* H\n#+end:\n", &[]),
            (":END:\na\n* H\n:END:\n", &[]),
            ("", &[]),
        ];
        for (text, want) in cases {
            let doc = crate::parse(text);
            let source = |i: usize| doc.blocks[i].source.trim_end_matches('\n');
            let line = |p: Place| source(p.block).split('\n').nth(p.line).unwrap_or_default();
            let found = unclosed(&doc.blocks);
            let got: Vec<_> = (found.iter())
                .map(|u| {
                    let first = source(u.block).split('\n').next().unwrap_or_default();
                    (first, u.cut.map(|c| (c.by, line(c.end))))
                })
                .collect();
            assert_eq!(got, want, "{text:?}");
        }
    }
}
