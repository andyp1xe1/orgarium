use crate::lines::{blank, footnote_label, list_marker, split_indent};
use org_model::{Block, BlockKind, LiteralKind};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Containers {
    items: Vec<usize>,
    pub(crate) footnote: bool,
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
        self.begin(block);
        self.end(block);
    }

    pub(crate) fn open_items(&self) -> usize {
        self.items.len()
    }

    pub(crate) fn begin(&mut self, block: &Block) {
        if !self.in_block() {
            let first = block.source.split('\n').next().unwrap_or_default();
            self.pass(first);
            match &block.kind {
                BlockKind::Footnote(_) => self.footnote = true,
                BlockKind::ListItem(_) => self.items.push(text_column(first)),
                _ => {}
            }
        }
    }

    pub(crate) fn end(&mut self, block: &Block) {
        let opaque = match &block.kind {
            BlockKind::Begin(_) | BlockKind::End(_) => true,
            BlockKind::Verbatim(_) | BlockKind::Drawer(_) => true,
            BlockKind::Literal(l) => {
                matches!(l.kind, LiteralKind::Dynamic | LiteralKind::LatexEnv)
            }
            _ => false,
        };
        if !self.in_block() && !opaque {
            block.source.split('\n').skip(1).for_each(|l| self.pass(l));
        }
        match &block.kind {
            BlockKind::Begin(_) => self.depth += 1,
            BlockKind::End(_) => self.depth = self.depth.saturating_sub(1),
            _ => {}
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

    pub(crate) fn item(&self, line: &str) -> Option<usize> {
        let at = text_column(line);
        self.items.iter().rev().find(|&&own| own < at).copied()
    }

    pub(crate) fn hold(&self, first: &str) -> impl Fn(&str) -> bool + use<> {
        let item = self.item(first);
        move |line| item.is_none_or(|own| text_column(line) > own)
    }
}
