use crate::lines::{Opener, blank, drawer_end, footnote_label, list_marker, opener, split_indent};
use crate::parse::close;
use org_model::{Block, BlockKind, LiteralKind};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Containers {
    items: Vec<usize>,
    footnote: bool,
    depth: usize,
}

/// As `org-current-text-column`.
pub(crate) fn text_column(line: &str) -> usize {
    let (indent, _) = split_indent(line);
    indent.bytes().map(|b| if b == b'\t' { 8 } else { 1 }).sum()
}

impl Containers {
    pub fn after(blocks: &[Block]) -> Self {
        let heading = |b: &Block| matches!(b.kind, BlockKind::Heading(_));
        let from = blocks.iter().rposition(heading).unwrap_or(0);
        let mut open = Self::default();
        blocks[from..].iter().for_each(|b| open.read(b));
        open
    }

    pub fn in_block(&self) -> bool {
        self.depth > 0
    }

    pub fn read(&mut self, block: &Block) {
        let inside = self.in_block();
        let opaque = match &block.kind {
            BlockKind::Begin(_) => {
                self.depth += 1;
                true
            }
            BlockKind::End(_) => {
                self.depth = self.depth.saturating_sub(1);
                true
            }
            BlockKind::Verbatim(_) | BlockKind::Drawer(_) => true,
            BlockKind::Literal(l) => {
                matches!(l.kind, LiteralKind::Dynamic | LiteralKind::LatexEnv)
            }
            _ => false,
        };
        if !inside {
            let (first, rest) = block
                .source
                .split_once('\n')
                .unwrap_or((block.source.as_str(), ""));
            self.enter(first);
            if !opaque {
                rest.split('\n').for_each(|l| self.pass(l));
            }
        }
        let ends =
            matches!(block.kind, BlockKind::Heading(_)) || block.trailing.matches('\n').count() > 1;
        if ends && !self.in_block() {
            *self = Self::default();
        }
    }

    pub(crate) fn enter(&mut self, first: &str) {
        self.pass(first);
        let (indent, rest) = split_indent(first);
        if footnote_label(first).is_some() {
            self.footnote = true;
        } else if list_marker(indent, rest).is_some() {
            self.items.push(text_column(first));
        }
    }

    pub(crate) fn pass(&mut self, line: &str) {
        if !self.items.is_empty() && !blank(line) {
            let at = text_column(line);
            self.items
                .truncate(self.items.partition_point(|&own| own < at));
        }
    }

    fn item(&self, line: &str) -> Option<usize> {
        let at = text_column(line);
        self.items.iter().rev().find(|&&own| own < at).copied()
    }

    pub(crate) fn hold(&self, first: &str) -> impl Fn(&str) -> bool + use<> {
        let item = self.item(first);
        move |line| item.is_none_or(|own| text_column(line) > own)
    }

    /// As `org-element--list-struct`, which skips blocks and drawers but no LaTeX environment.
    pub(crate) fn reach(&self, lines: &[&str], i: usize, end: usize) -> bool {
        let gap = |k: usize| blank(lines[k]) && blank(lines[k - 1]);
        let ends_footnote = |k: usize| gap(k) || footnote_label(lines[k]).is_some();
        let in_footnote =
            |i: usize, end: usize| !(self.footnote && (i + 1..end).any(ends_footnote));
        if !in_footnote(i, end) {
            return false;
        }
        let latex = |line: &str| matches!(opener(split_indent(line).1), Some(Opener::Latex(_)));
        let own = match self.item(lines[i]) {
            Some(own) if drawer_end(lines[i]) || latex(lines[i]) => own,
            _ => return true,
        };
        let mut k = i + 1;
        while k <= end {
            if gap(k) || !blank(lines[k]) && text_column(lines[k]) <= own {
                return false;
            }
            k = 1 + match opener(split_indent(lines[k]).1) {
                Some(Opener::Latex(_)) | None => k,
                Some(open) => close(lines, k, &open)
                    .filter(|&end| in_footnote(k, end))
                    .unwrap_or(k),
            };
        }
        true
    }
}
