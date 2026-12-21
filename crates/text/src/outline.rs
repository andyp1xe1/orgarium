use crate::edit::TextEditor;
use crate::entry::startup_options;
use org_model::{BlockKind, Document};

impl TextEditor {
    pub fn heading_line_at_caret(&self) -> Option<usize> {
        let i = self.note.block_holding(self.sel.head)?;
        let (block, _) = self.note.block(i)?;
        matches!(block.kind, BlockKind::Heading(_)).then_some(i)
    }

    /// As `org-do-demote`, `org-do-promote`, `org-demote-subtree` and `org-promote-subtree`.
    pub fn shift_level(&mut self, h: usize, demote: bool, subtree: bool) -> bool {
        let Some(top) = self.level(h) else {
            return false;
        };
        if !demote && top == 1 {
            return false;
        }
        let odd = odd_levels(self.note.doc());
        let mut headings = vec![h];
        if subtree {
            let below = (h + 1..self.note.doc().blocks.len())
                .map_while(|j| match self.level(j) {
                    Some(l) if l <= top => None,
                    _ => Some(j),
                })
                .filter(|&j| self.level(j).is_some());
            headings.extend(below);
        }
        self.one_step(|e| {
            for j in headings.into_iter().rev() {
                e.shift_one(j, demote, odd);
            }
        });
        true
    }

    fn level(&self, i: usize) -> Option<usize> {
        match &self.note.doc().blocks.get(i)?.kind {
            BlockKind::Heading(h) => Some(h.level),
            _ => None,
        }
    }

    fn shift_one(&mut self, j: usize, demote: bool, odd: bool) {
        let (Some(at), Some(level)) = (self.heading_line(j).map(|l| l.at), self.level(j)) else {
            return;
        };
        let to = valid_level(level, demote, odd);
        self.keeping_tags(j, |e| match demote {
            true => e.edit(at..at, &"*".repeat(to - level)),
            false => e.edit(at..at + level - to, ""),
        });
    }
}

fn odd_levels(doc: &Document) -> bool {
    let mut odd = false;
    for option in startup_options(doc) {
        match option.as_str() {
            "odd" => odd = true,
            "oddeven" => odd = false,
            _ => {}
        }
    }
    odd
}

fn valid_level(level: usize, demote: bool, odd: bool) -> usize {
    match (demote, odd) {
        (true, false) => level + 1,
        (true, true) => (level + 1) | 1,
        (false, false) => level.saturating_sub(1).max(1),
        (false, true) => level.saturating_sub(2) | 1,
    }
}
