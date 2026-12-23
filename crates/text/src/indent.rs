use crate::Note;
use org_model::BlockKind;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Indent {
    pub items: usize,
    pub columns: usize,
}

impl Note {
    pub(crate) fn indent(&self, i: usize) -> Indent {
        self.indents.get(i).copied().unwrap_or_default()
    }

    fn own_indent(&self, j: usize) -> (usize, bool) {
        let (block, lines) = self.block(j).expect("a block");
        let line = &self.text()[lines];
        let ws = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
        let item = matches!(block.kind, BlockKind::ListItem(_));
        (org_syntax::columns(ws), item)
    }

    fn ends_every_list(&self, j: usize, depth: usize, gap_known: bool) -> bool {
        if depth > 0 {
            return false;
        }
        let (block, _) = self.block(j).expect("a block");
        let flat = self.own_indent(j) == (0, false) && !matches!(block.kind, BlockKind::End(_));
        let gap = || {
            let (lines, above) = (&self.lines[j], &self.lines[j - 1]);
            crate::lists::ends_lists(&self.text()[above.end..lines.start])
        };
        flat || (j > 0 && gap_known && gap())
    }

    fn list_span(&self, changed: Range<usize>) -> Range<usize> {
        let n = self.doc().blocks.len();
        let (start, end) = (changed.start.min(n), changed.end.min(n));
        let blocks = &self.doc().blocks;
        let heading = (0..start)
            .rev()
            .find(|&k| matches!(blocks[k].kind, BlockKind::Heading(_)));
        let first = heading.unwrap_or(0);
        let (mut from, mut depth) = (first, 0usize);
        for (j, block) in blocks.iter().enumerate().skip(first) {
            if j <= start && self.ends_every_list(j, depth, true) {
                from = j;
            }
            if j >= end && self.ends_every_list(j, depth, j > end) {
                return from..j + 1;
            }
            match block.kind {
                BlockKind::Begin(_) => depth += 1,
                BlockKind::End(_) => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        from..n
    }

    pub(crate) fn read_indents(&mut self, changed: Range<usize>) {
        self.indents
            .resize(self.doc().blocks.len(), Indent::default());
        let span = self.list_span(changed.clone());
        let held = self.holders(span.clone());
        for (j, items) in span.zip(held) {
            let columns = self.own_indent(j).0;
            let indent = Indent { items, columns };
            if self.indents[j] != indent && !changed.contains(&j) {
                self.ids[j] = crate::next_id();
            }
            self.indents[j] = indent;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn indents(text: &str) -> Vec<(usize, usize)> {
        let note = Note::new(text);
        (0..note.doc().blocks.len())
            .map(|i| note.indent(i))
            .map(|n| (n.items, n.columns))
            .collect()
    }

    #[test]
    fn items_count_the_items_that_hold_them_however_they_are_indented() {
        assert_eq!(
            indents("- a\n  - b\n\t- c\n\n    text under b\n- d\n\nPara\n"),
            [(1, 0), (2, 2), (3, 8), (2, 4), (1, 0), (0, 0)]
        );
        assert_eq!(indents(" \t- a\n\t - b\n"), [(1, 8), (1, 9)]);
        assert_eq!(indents("\t- a\n \t- b\n"), [(1, 8), (2, 8)]);
        assert_eq!(indents("* H\n  - item\n"), [(0, 0), (1, 2)]);
        assert_eq!(indents("   indented, no list\n"), [(0, 3)]);
    }

    #[test]
    fn items_hold_text_only_until_their_list_ends() {
        assert_eq!(indents("- a\n\n\n  text\n"), [(1, 0), (0, 2)]);
        assert_eq!(indents("- a\n\n  text\n"), [(1, 0), (1, 2)]);
        assert_eq!(
            indents("  - a\n  text\n    - b\n"),
            [(1, 2), (0, 2), (1, 4)]
        );
        assert_eq!(
            indents("- a\n  - b\n\n   t\n\n  u\n"),
            [(1, 0), (2, 2), (2, 3), (1, 2)]
        );
        assert_eq!(
            indents("- a\n  - b\n\n t\n\n   u\n"),
            [(1, 0), (2, 2), (1, 1), (1, 3)]
        );
        assert_eq!(
            indents("- a\n  #+begin_quote\n  - q\n  t\n  #+end_quote\n  more\n"),
            [(1, 0), (1, 2), (2, 2), (1, 2), (1, 2), (1, 2)]
        );
        assert_eq!(
            indents("- a\n  #+begin_quote\n  x\n\n\n  y\n  #+end_quote\n  more\n"),
            [(1, 0), (1, 2), (1, 2), (1, 2), (1, 2), (1, 2)]
        );
        assert_eq!(
            indents("- a\n  | x |\n#+TBLFM: $1=1\n  more\n"),
            [(1, 0), (1, 2), (0, 2)]
        );
        assert_eq!(
            indents("- a\n  - b\n    | x |\n  #+TBLFM: $1=1\n"),
            [(1, 0), (2, 2), (2, 4)]
        );
        assert_eq!(indents("- a\n\n  \u{a0}\n"), [(1, 0), (1, 2)]);
        assert_eq!(indents("  - a\n- b\n\n  para\n"), [(1, 2), (1, 0), (1, 2)]);
        assert_eq!(
            indents("  - a\n- b\n\n  para\n  - c\n"),
            [(1, 2), (1, 0), (1, 2), (2, 2)]
        );
        assert_eq!(
            indents("- a\n    - b\n  text\n      - c\n"),
            [(1, 0), (2, 4), (1, 2), (2, 6)]
        );
    }
}
