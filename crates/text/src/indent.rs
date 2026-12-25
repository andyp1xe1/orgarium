use crate::Note;
use crate::edit::TextEditor;
use org_model::{Block, BlockKind};
use org_syntax::{Containers, blank, fenced};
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

    fn item_blocks(&self, item: usize) -> Range<usize> {
        let blocks = &self.doc().blocks;
        let depth = self.indent(item).items;
        let end = (item + 1..blocks.len()).find(|&i| match blocks[i].kind {
            BlockKind::ListItem(_) => self.indent(i).items <= depth,
            _ => self.indent(i).items < depth,
        });
        item..end.unwrap_or(blocks.len())
    }

    fn lines_moving_together(&self, blocks: Range<usize>) -> Vec<Vec<usize>> {
        let item = blocks.start;
        let mut groups = vec![Vec::new()];
        let mut open = Containers::default();
        for i in blocks {
            let (block, lines) = self.block(i).expect("a block");
            let mut starts = self.line_starts(lines);
            let inside = open.in_block();
            open.read(block);
            match (inside, open.in_block()) {
                (false, true) => {
                    groups[0].append(&mut starts);
                    groups.push(Vec::new());
                }
                (true, true) => groups.last_mut().expect("a quote").append(&mut starts),
                (true, false) => groups.push(starts),
                (false, false) => {
                    let first = starts.remove(0);
                    if i > item {
                        groups[0].push(first);
                    }
                    if fenced(block) {
                        let close = starts.pop();
                        groups.push(starts);
                        starts = close.into_iter().collect();
                    }
                    groups.extend(starts.into_iter().map(|s| vec![s]));
                }
            }
        }
        groups
    }

    fn line_starts(&self, lines: Range<usize>) -> Vec<usize> {
        let mut at = lines.start;
        let start = |line: &str| {
            let start = at;
            at += line.len();
            (!blank(line)).then_some(start)
        };
        let text = &self.text()[lines];
        text.split_inclusive('\n').filter_map(start).collect()
    }
}

impl TextEditor {
    pub(crate) fn indent_lines(&mut self, outdent: bool) -> bool {
        let blocks = &self.note.doc().blocks;
        let items: Vec<usize> = (self.note.blocks_in(self.sel.range()))
            .filter(|&i| matches!(blocks[i].kind, BlockKind::ListItem(_)))
            .collect();
        if items.is_empty() {
            return false;
        }
        let text = self.text();
        let by = |starts: &[usize], most: usize| match outdent {
            true => (starts.iter().map(|&s| spare(&text[s..]))).fold(most, usize::min),
            false => most,
        };
        let shift = |start: usize, n: usize| match outdent {
            true => (start..start + n, String::new()),
            false => (start..start, " ".repeat(n)),
        };
        let mut edits = Vec::new();
        let mut moved = 0;
        for i in items {
            let (_, lines) = self.note.block(i).expect("item");
            let first = by(&[lines.start], 2);
            if i < moved || first == 0 {
                continue;
            }
            let held = self.note.item_blocks(i);
            moved = held.end;
            edits.push(shift(lines.start, first));
            let groups = self.note.lines_moving_together(held);
            let most = by(&groups[0], first);
            for group in groups {
                let n = by(&group, most);
                edits.extend(group.into_iter().map(|s| shift(s, n)));
            }
        }
        self.edit_many(edits);
        true
    }
}

fn spare(line: &str) -> usize {
    let text = line.trim_start_matches(' ');
    match line.len() - text.len() {
        1 | 2 if text.starts_with('*') => 0,
        n => n.min(2),
    }
}

pub(crate) fn indents(blocks: &[Block], open: Containers) -> Vec<Indent> {
    let depths = org_syntax::item_depths(blocks, open);
    (blocks.iter().zip(depths))
        .map(|(b, items)| {
            let line = b.source.split('\n').next().unwrap_or_default();
            let text = line.trim_start_matches([' ', '\t']);
            let columns = org_syntax::columns(&line[..line.len() - text.len()]);
            Indent { items, columns }
        })
        .collect()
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
