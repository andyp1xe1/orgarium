use crate::containers::Containers;
use org_model::{Block, BlockKind};
use std::ops::Range;

#[derive(Clone, Debug, Default)]
pub struct List {
    pub items: Vec<Item>,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub block: usize,
    pub parent: Option<usize>,
}

impl List {
    pub fn under(&self, parent: Option<usize>) -> impl Iterator<Item = &Item> {
        let below = self.items[parent.map_or(0, |k| k + 1)..].iter();
        below.take_while(move |i| parent.is_none() || i.parent >= parent)
    }

    pub fn children(&self, parent: Option<usize>) -> impl Iterator<Item = &Item> {
        self.under(parent).filter(move |i| i.parent == parent)
    }
}

pub struct Lists {
    pub lists: Vec<List>,
    start: usize,
    holders: Vec<Option<(usize, usize)>>,
}

impl Lists {
    pub fn holder(&self, block: usize) -> Option<(usize, usize)> {
        self.holders[block - self.start]
    }
}

/// Org reads a quote's lists on their own.
pub fn lists(blocks: &[Block], range: Range<usize>) -> Lists {
    let mut lists: Vec<List> = Vec::new();
    let mut holders = Vec::with_capacity(range.len());
    let mut containers = Containers::default();
    let mut open: Vec<usize> = Vec::new();
    for (block, b) in range.clone().zip(&blocks[range.clone()]) {
        let inside = containers.in_block();
        let between_lists = open.is_empty();
        containers.begin(b);
        if !inside && matches!(b.kind, BlockKind::ListItem(_)) {
            if between_lists {
                lists.push(List::default());
            }
            let items = &mut lists.last_mut().expect("a list").items;
            open.truncate(containers.open_items() - 1);
            let parent = open.last().copied();
            items.push(Item { block, parent });
            open.push(items.len() - 1);
        }
        open.truncate(containers.open_items());
        let holder = open.last().filter(|_| !inside);
        holders.push(holder.map(|&k| (lists.len() - 1, k)));
        containers.end(b);
        open.truncate(containers.open_items());
    }
    Lists {
        lists,
        start: range.start,
        holders,
    }
}

pub fn list_of(blocks: &[Block], item: usize) -> Option<(List, usize)> {
    let mut found = lists(blocks, around(blocks, item));
    let (l, k) = found.holder(item)?;
    Some((found.lists.swap_remove(l), k))
}

fn around(blocks: &[Block], block: usize) -> Range<usize> {
    let heading = |b: &Block| matches!(b.kind, BlockKind::Heading(_));
    let section = blocks[..block].iter().rposition(heading);
    let section = section.map_or(0, |h| h + 1);
    let mut starts = vec![section];
    for (j, b) in blocks[..block].iter().enumerate().skip(section) {
        match b.kind {
            BlockKind::Begin(_) => starts.push(j + 1),
            BlockKind::End(_) => _ = starts.pop(),
            _ => {}
        }
    }
    let mut depth = 0;
    let end = blocks[block..].iter().position(|b| match b.kind {
        BlockKind::Heading(_) => true,
        BlockKind::End(_) if depth == 0 => true,
        BlockKind::End(_) => {
            depth -= 1;
            false
        }
        BlockKind::Begin(_) => {
            depth += 1;
            false
        }
        _ => false,
    });
    let start = starts.last().copied().unwrap_or(section);
    start..end.map_or(blocks.len(), |n| block + n)
}

pub fn item_depths(blocks: &[Block], open: Containers) -> Vec<usize> {
    debug_assert!(!open.in_block());
    let mut levels = vec![(0, open)];
    let mut depths = Vec::with_capacity(blocks.len());
    for b in blocks {
        if matches!(b.kind, BlockKind::End(_)) {
            levels.pop();
        }
        let (outer, level) = levels.last_mut().expect("a level");
        level.begin(b);
        let depth = *outer + level.open_items();
        depths.push(depth);
        level.end(b);
        if matches!(b.kind, BlockKind::Begin(_)) {
            levels.push((depth, Containers::default()));
        }
    }
    depths
}
