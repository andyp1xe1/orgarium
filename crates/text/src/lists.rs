//! As `org-list-struct`.
use crate::Note;
use org_model::BlockKind;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Item {
        block: usize,
        ind: usize,
    },
    Text {
        block: usize,
        ind: usize,
    },
    /// Two blank lines, which end every list.
    End,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct List {
    pub items: Vec<(usize, usize, Option<usize>)>,
    kids: Vec<Vec<usize>>,
}

impl List {
    pub fn children(&self, parent: Option<usize>) -> impl Iterator<Item = usize> + '_ {
        let n = parent.unwrap_or(self.items.len());
        self.kids
            .get(n)
            .into_iter()
            .flatten()
            .map(|&k| self.items[k].0)
    }

    pub fn descendants(&self, parent: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![parent];
        while let Some(p) = stack.pop() {
            if let Some(kids) = self.kids.get(p) {
                for &k in kids {
                    out.push(self.items[k].0);
                    stack.push(k);
                }
            }
        }
        out
    }

    fn push(&mut self, block: usize, ind: usize, parent: Option<usize>) {
        self.items.push((block, ind, parent));
        self.kids.push(Vec::new());
    }

    fn link(&mut self) {
        let mut tops = Vec::new();
        for (k, (_, _, p)) in self.items.iter().enumerate() {
            match p {
                Some(p) => self.kids[*p].push(k),
                None => tops.push(k),
            }
        }
        self.kids.push(tops);
    }
}

pub(crate) struct Lists {
    pub lists: Vec<List>,
    of: Vec<(usize, usize, usize)>,
}

impl Lists {
    pub fn of(&self, block: usize) -> Option<(&List, usize, usize)> {
        let n = self.of.binary_search_by_key(&block, |(b, _, _)| *b).ok()?;
        let (_, l, k) = self.of[n];
        Some((self.lists.get(l)?, l, k))
    }
}

pub(crate) struct DirectLists {
    pub lists: Vec<List>,
    pub holder: Vec<Option<(usize, usize)>>,
}

impl Note {
    pub(crate) fn direct_lists(&self, blocks: Range<usize>) -> DirectLists {
        let mut lists = Vec::new();
        let mut holder = vec![None; blocks.len()];
        let mut done = None;
        each_list(&self.rows(blocks.clone()), |list, held| {
            for (b, _, owner) in held {
                if done.is_none_or(|d| b > d) {
                    holder[b - blocks.start] = owner.map(|k| (lists.len(), k));
                    done = Some(b);
                }
            }
            lists.push(list);
        });
        DirectLists { lists, holder }
    }

    pub(crate) fn lists(&self, blocks: Range<usize>) -> Lists {
        let mut all = Lists {
            lists: Vec::new(),
            of: Vec::new(),
        };
        self.read_lists(blocks, &mut all);
        all.of.sort_unstable();
        all
    }

    /// Org reads a quote's lists on their own.
    fn read_lists(&self, blocks: Range<usize>, all: &mut Lists) {
        let rows = self.rows(blocks.clone());
        let Lists { lists, of } = all;
        let first = of.len();
        let mut r = 0;
        while r < rows.len() {
            if let Row::Item { block, .. } = rows[r]
                && of[first..].last().is_none_or(|(b, _, _)| *b < block)
            {
                let (list, last) = list_at(&rows, r);
                for (k, (b, _, _)) in list.items.iter().enumerate() {
                    if of[first..].last().is_none_or(|(o, _, _)| o < b) {
                        of.push((*b, lists.len(), k));
                    }
                }
                lists.push(list);
                r = last.max(r);
            }
            r += 1;
        }
        for inner in self.quotes(blocks) {
            self.read_lists(inner, all);
        }
    }

    pub(crate) fn holders(&self, blocks: Range<usize>) -> Vec<usize> {
        let mut out = vec![0; blocks.len()];
        self.hold(blocks.clone(), 0, blocks.start, &mut out);
        out
    }

    fn hold(&self, blocks: Range<usize>, outer: usize, base: usize, out: &mut [usize]) {
        out[blocks.start - base..blocks.end - base].fill(outer);
        let mut done = None;
        each_list(&self.rows(blocks.clone()), |_, held| {
            for (b, n, _) in held {
                if done.is_none_or(|d| b > d) {
                    out[b - base] = outer + n;
                    done = Some(b);
                }
            }
        });
        for inner in self.quotes(blocks.clone()) {
            let around = out[inner.start - 1 - base];
            if inner.end < blocks.end {
                out[inner.end - base] = around;
            }
            self.hold(inner, around, base, out);
        }
    }

    pub(crate) fn quotes(&self, blocks: Range<usize>) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        let (mut depth, mut start) = (0usize, 0);
        for j in blocks {
            match self.doc().blocks[j].kind {
                BlockKind::Begin(_) => {
                    if depth == 0 {
                        start = j + 1;
                    }
                    depth += 1;
                }
                BlockKind::End(_) if depth > 0 => {
                    depth -= 1;
                    if depth == 0 {
                        out.push(start..j);
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn rows(&self, blocks: Range<usize>) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut depth = 0usize;
        let mut last_end = None;
        for j in blocks {
            let Some((block, lines)) = self.block(j) else {
                break;
            };
            let gap = last_end.map(|end| &self.text()[end..lines.start]);
            if depth == 0 && gap.is_some_and(ends_lists) {
                rows.push(Row::End);
            }
            last_end = Some(lines.end);
            let text = &self.text()[lines.clone()];
            let ind = |line: &str| {
                org_syntax::columns(
                    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()],
                )
            };
            match &block.kind {
                BlockKind::Begin(_) => {
                    if depth == 0 {
                        rows.push(Row::Text {
                            block: j,
                            ind: ind(text),
                        });
                    }
                    depth += 1;
                }
                BlockKind::End(_) => depth = depth.saturating_sub(1),
                _ if depth > 0 => {}
                BlockKind::ListItem(_) => {
                    let mut lines = text.split('\n');
                    let first = lines.next().unwrap_or_default();
                    rows.push(Row::Item {
                        block: j,
                        ind: ind(first),
                    });
                    rows.extend(lines.map(|l| Row::Text {
                        block: j,
                        ind: ind(l),
                    }));
                }
                BlockKind::Paragraph(_) | BlockKind::Table(_) => {
                    rows.extend(text.split('\n').map(|l| Row::Text {
                        block: j,
                        ind: ind(l),
                    }));
                }
                _ => rows.push(Row::Text {
                    block: j,
                    ind: ind(text),
                }),
            }
        }
        rows
    }
}

pub(crate) fn shape(b: &org_model::Block) -> (u8, Vec<usize>, bool) {
    let ind = |line: &str| {
        org_syntax::columns(&line[..line.len() - line.trim_start_matches([' ', '\t']).len()])
    };
    let lines = b.source.strip_suffix('\n').unwrap_or(&b.source);
    let (kind, every) = match b.kind {
        BlockKind::Begin(_) => (1, false),
        BlockKind::End(_) => (2, false),
        BlockKind::ListItem(_) => (3, true),
        BlockKind::Paragraph(_) | BlockKind::Table(_) => (4, true),
        _ => (0, false),
    };
    let first = lines.split('\n').next().unwrap_or_default();
    let inds = match every {
        true => lines.split('\n').map(ind).collect(),
        false => vec![ind(first)],
    };
    (kind, inds, ends_lists(&format!("\n{}", b.trailing)))
}

pub(crate) fn ends_lists(gap: &str) -> bool {
    gap.matches('\n').count() >= 3
}

fn each_list(rows: &[Row], mut visit: impl FnMut(List, Vec<(usize, usize, Option<usize>)>)) {
    let mut r = 0;
    while r < rows.len() {
        if !matches!(rows[r], Row::Item { .. }) {
            r += 1;
            continue;
        }
        let (list, _) = list_at(rows, r);
        let first = list.items.first().map(|i| i.0);
        let starts =
            |q: &usize| matches!(rows[*q], Row::Item { block, .. } if Some(block) == first);
        let top = (0..=r).rev().find(starts).unwrap_or(r);
        let (held, end) = held(rows, top, &list);
        visit(list, held);
        r = end.max(r + 1);
    }
}

fn held(rows: &[Row], top: usize, list: &List) -> (Vec<(usize, usize, Option<usize>)>, usize) {
    let top_ind = list.items.first().map_or(0, |i| i.1);
    let chain = |k: usize| {
        let mut out = vec![k];
        while let Some(p) = out.last().and_then(|&c| list.items[c].2) {
            out.push(p);
        }
        out
    };
    let (mut out, mut open, mut next) = (Vec::new(), Vec::new(), 0);
    let mut r = top;
    while r < rows.len() {
        match rows[r] {
            Row::End => break,
            Row::Text { ind, .. } if ind <= top_ind => break,
            Row::Item { block, .. } => {
                if list.items.get(next).map(|i| i.0) != Some(block) {
                    break;
                }
                open = chain(next);
                open.reverse();
                out.push((block, open.len(), Some(next)));
                next += 1;
            }
            Row::Text { block, ind } => {
                while open.last().is_some_and(|&p| list.items[p].1 >= ind) {
                    open.pop();
                }
                if out.last().is_none_or(|(b, _, _)| *b != block) {
                    out.push((block, open.len(), open.last().copied()));
                }
            }
        }
        r += 1;
    }
    (out, r)
}

/// As `org-list-struct`.
fn list_at(rows: &[Row], at: usize) -> (List, usize) {
    let Row::Item { ind, .. } = rows[at] else {
        return (List::default(), at);
    };
    let (mut top, mut top_ind, mut text_min) = (at, ind, usize::MAX);
    for r in (0..at).rev() {
        match rows[r] {
            Row::End | Row::Text { ind: 0, .. } => break,
            Row::Item { ind, .. } => {
                if ind < text_min {
                    (top, top_ind) = (r, ind);
                }
            }
            Row::Text { ind, .. } => text_min = text_min.min(ind),
        }
    }
    let mut last = at;
    for (r, row) in rows.iter().enumerate().skip(at + 1) {
        match *row {
            Row::End => break,
            Row::Text { ind, .. } if ind <= top_ind => break,
            Row::Item { .. } => last = r,
            Row::Text { .. } => {}
        }
    }
    let mut list = List::default();
    let mut open: Vec<usize> = Vec::new();
    for row in &rows[top..=last] {
        let Row::Item { block, ind } = *row else {
            continue;
        };
        while open.last().is_some_and(|&p| list.items[p].1 >= ind) {
            open.pop();
        }
        list.push(block, ind, open.last().copied());
        open.push(list.items.len() - 1);
    }
    list.link();
    (list, last)
}
