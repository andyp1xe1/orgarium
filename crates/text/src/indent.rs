use crate::Note;
use org_model::{Block, BlockKind};
use org_syntax::Containers;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Indent {
    pub items: usize,
    pub columns: usize,
    pub quoted: bool,
}

impl Note {
    pub(crate) fn indent(&self, i: usize) -> Indent {
        self.indents.get(i).copied().unwrap_or_default()
    }
}

pub(crate) fn indents(blocks: &[Block], open: Containers) -> Vec<Indent> {
    let depths = org_syntax::item_depths(blocks, open);
    let mut quotes: Vec<bool> = Vec::new();
    (blocks.iter().zip(depths))
        .map(|(b, items)| {
            let line = b.source.split('\n').next().unwrap_or_default();
            let text = line.trim_start_matches([' ', '\t']);
            let columns = org_syntax::columns(&line[..line.len() - text.len()]);
            if matches!(b.kind, BlockKind::End(_)) {
                quotes.pop();
            }
            let quoted = quotes.last().copied().unwrap_or_default();
            if let BlockKind::Begin(fence) = &b.kind {
                quotes.push(quoted || fence.kind() == "quote");
            }
            Indent {
                items,
                columns,
                quoted,
            }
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
