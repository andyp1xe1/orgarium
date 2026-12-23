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
    pub holder: Vec<Option<(usize, usize)>>,
}

/// Org reads a quote's lists on their own.
pub fn lists(blocks: &[Block], range: Range<usize>) -> Lists {
    let mut lists: Vec<List> = Vec::new();
    let mut holder = Vec::with_capacity(range.len());
    let mut containers = Containers::default();
    let mut open: Vec<usize> = Vec::new();
    for (block, b) in range.clone().zip(&blocks[range]) {
        if containers.in_block() {
            containers.read(b);
            holder.push(None);
            continue;
        }
        let ended = open.is_empty();
        containers.begin(b);
        let item = matches!(b.kind, BlockKind::ListItem(_));
        open.truncate(containers.items() - usize::from(item));
        if item {
            if ended {
                lists.push(List::default());
            }
            let items = &mut lists.last_mut().expect("a list").items;
            let parent = open.last().copied();
            items.push(Item { block, parent });
            open.push(items.len() - 1);
        }
        holder.push(open.last().map(|&k| (lists.len() - 1, k)));
        containers.end(b);
        open.truncate(containers.items());
    }
    Lists { lists, holder }
}

pub fn held(blocks: &[Block], open: Containers) -> Vec<usize> {
    let mut levels = vec![open];
    let mut out = Vec::with_capacity(blocks.len());
    for b in blocks {
        if matches!(b.kind, BlockKind::End(_)) {
            levels.pop();
        }
        levels.last_mut().expect("a level").begin(b);
        out.push(levels.iter().map(Containers::items).sum());
        levels.last_mut().expect("a level").end(b);
        if matches!(b.kind, BlockKind::Begin(_)) {
            levels.push(Containers::default());
        }
    }
    out
}
