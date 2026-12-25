use crate::containers::Containers;
use crate::ends::Ends;
use crate::lines::{blank, drawer_end, heading};
use crate::parse::{Context, blocks_until};
use org_model::{Block, BlockKind, Document, LiteralKind};

fn comment(b: &Block) -> bool {
    matches!(&b.kind, BlockKind::Literal(l) if l.kind == LiteralKind::Comment)
}

pub fn end_drawer(block: &Block) -> bool {
    matches!(&block.kind, BlockKind::Drawer(d) if d.name.eq_ignore_ascii_case("end"))
}

pub fn open_ended(block: &Block) -> bool {
    let opens = |line| crate::lines::opener(crate::lines::split_indent(line).1);
    let closed = match &block.kind {
        BlockKind::Begin(_) | BlockKind::Verbatim(_) | BlockKind::Keyword(_) => true,
        BlockKind::Drawer(_) => !end_drawer(block),
        BlockKind::Literal(l) => match l.kind {
            LiteralKind::Dynamic => block.source.trim_end().ends_with(':'),
            LiteralKind::LatexEnv => {
                let lines: Vec<&str> = block.source.split_inclusive('\n').collect();
                !Ends::new(&lines).hides_past_its_end()
            }
            _ => false,
        },
        _ => false,
    };
    let first = block.source.split('\n').next().unwrap_or("");
    !closed && (opens(first).is_some() || block.source.lines().any(drawer_end))
}

#[derive(Debug, PartialEq)]
pub struct Above<'a> {
    last: [Option<&'a Block>; 2],
    properties_may_follow: bool,
    open: &'a Containers,
}

impl<'a> Above<'a> {
    pub fn of(blocks: &'a [Block], open: &'a Containers) -> Self {
        let n = blocks.len();
        Self {
            last: [blocks.get(n.wrapping_sub(1)), blocks.get(n.wrapping_sub(2))],
            properties_may_follow: crate::parse::file_properties_may_follow(blocks),
            open,
        }
    }
}

#[derive(Debug, Default)]
pub struct Partial {
    pub leading: Option<String>,
    pub blocks: Vec<Block>,
    pub end: usize,
    pub split: usize,
    pub final_newline: bool,
}

struct Lines<'a> {
    rest: std::str::SplitInclusive<'a, char>,
    at: usize,
    len: usize,
    last: Option<&'a str>,
}

impl<'a> Lines<'a> {
    fn grow(
        &mut self,
        lines: &mut Vec<&'a str>,
        starts: &mut Vec<usize>,
        from: usize,
    ) -> Option<usize> {
        for line in self.rest.by_ref() {
            let i = lines.len();
            starts.push(self.at);
            self.at += line.len();
            let line = match self.last {
                Some(own) if self.at == self.len => own,
                _ => line,
            };
            lines.push(line);
            if i >= from && heading(line).is_some() {
                return Some(i);
            }
        }
        if starts.last() != Some(&self.len) {
            starts.push(self.len);
        }
        None
    }
}

pub fn parse_from(
    src: &str,
    cx: &Context,
    from: usize,
    above: &[Block],
    mut open: Containers,
    mut stop: impl FnMut(usize, Above) -> bool,
) -> Partial {
    let final_newline = src.is_empty() || src.ends_with('\n');
    let last =
        (!final_newline).then(|| format!("{}\n", &src[src.rfind('\n').map_or(0, |n| n + 1)..]));
    let mut text = Lines {
        rest: src[from..].split_inclusive('\n'),
        at: from,
        len: src.len(),
        last: last.as_deref(),
    };
    let (mut lines, mut starts) = (Vec::new(), Vec::new());
    let mut pause = text.grow(&mut lines, &mut starts, 1);
    let keep = above.iter().rposition(|b| !comment(b)).unwrap_or(0);
    let seed = keep.min(above.len().saturating_sub(2));
    let mut doc = Document {
        blocks: above[seed..].to_vec(),
        ..Document::default()
    };
    let mut i = 0;
    let mut leading = None;
    if from == 0 {
        let top = lines.iter().take_while(|l| blank(l)).count();
        leading = Some(lines[..top].concat());
        i = top;
    }
    let mut asked = None;
    loop {
        let mut paused = false;
        i = blocks_until(
            &lines,
            i,
            cx,
            &mut doc,
            &mut open,
            &mut |i, blocks, open| {
                if asked == Some(i) {
                    return false;
                }
                asked = Some(i);
                let stopped = stop(starts[i], Above::of(blocks, open));
                paused = !stopped && Some(i) == pause;
                stopped || paused
            },
        );
        if !paused {
            break;
        }
        pause = text.grow(&mut lines, &mut starts, i + 1);
    }
    Partial {
        leading,
        blocks: doc.blocks.split_off(above.len() - seed),
        end: starts[i],
        split: text.at,
        final_newline,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unclosed_opener_is_open_ended() {
        let cases = [
            ("#+begin_src\nx\n", true),
            ("#+BEGIN_QUOTE\nx\n", true),
            ("#+begin: clocktable\nx\n", true),
            ("#+begin: clocktable\nx\n#+end\n", true),
            ("#+begin: clocktable\nx\n#+end:\n", false),
            ("#+begin:\nx\n", false),
            ("\\begin{equation}\nx\n", true),
            (":LOGBOOK:\nx\n", true),
            ("Text\n:END:\nx\n", true),
            ("#+begin_src\nx\n#+end_src\n", false),
            ("#+BEGINNER: value\n", false),
            ("#+begin_\nx\n", false),
            ("\\begin{x\n", false),
            ("\\begin{x}\n#+begin_src\n\\end{x}\n", true),
            ("\\begin{x}\n#+begin: y\n#+end\n\\end{x}\n", true),
            ("\\begin{x}\n:D:\nq\n:END:\n\\end{x}\n", false),
            ("Text\n", false),
        ];
        for (text, open) in cases {
            let doc = crate::parse(text);
            assert_eq!(open_ended(&doc.blocks[0]), open, "{text:?}");
        }
    }

    #[test]
    fn no_block_runs_past_a_heading_below_it() {
        let lines = [
            ("#+begin_src", "#+end_src"),
            ("  #+BEGIN_EXAMPLE x", "#+END_EXAMPLE"),
            ("#+begin_quote", "#+end_quote"),
            ("#+begin_foo", "#+end_foo"),
            ("#+begin: clocktable", "#+end:"),
            (":PROPERTIES:", ":END:"),
            (":LOGBOOK:", ":END:"),
            (":END:", ":END:"),
            ("\\begin{equation}", "\\end{equation}"),
            ("[fn:1] a note", "more"),
            ("- item", "  more"),
            ("| a |", "| b |"),
            ("# comment", "# more"),
            (": fixed", ": more"),
            ("#+title: T", "x"),
            ("Text", "more"),
        ];
        for (open, close) in lines {
            let doc = crate::parse(&format!("{open}\n* H\n{close}\n"));
            let first = &doc.blocks[0];
            assert!(!matches!(first.kind, BlockKind::Begin(_)), "{open}");
            assert!(!first.source.contains("* H"), "{open}");
        }
    }

    #[test]
    fn reading_that_stops_at_a_heading_splits_nothing_below_it() {
        let text = format!(
            "first\n\nsecond\n\nthird\n\n* Huge\n{}",
            "line\n".repeat(1000)
        );
        let huge = text.find("* Huge").unwrap();
        let cx = Context::of(&crate::parse(&text));
        let part = parse_from(&text, &cx, 0, &[], Containers::default(), |at, _| {
            at == huge
        });
        assert_eq!(part.end, huge);
        assert_eq!(
            part.split,
            huge + "* Huge\n".len(),
            "split up to the heading's line"
        );
    }
}
