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
        each_list(&self.rows(blocks.clone()), |list, held| {
            for (b, _, item) in held {
                holder[b - blocks.start] = Some((lists.len(), item));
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
        each_list(&self.rows(blocks.clone()), |list, _| {
            let l = all.lists.len();
            let items = list.items.iter().enumerate();
            all.of.extend(items.map(|(k, (b, _, _))| (*b, l, k)));
            all.lists.push(list);
        });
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
        each_list(&self.rows(blocks.clone()), |_, held| {
            for (b, n, _) in held {
                out[b - base] = outer + n;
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
            let ind = org_syntax::text_column;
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

pub(crate) fn shape(b: &org_model::Block) -> (u8, Vec<&str>, bool) {
    let lines = b.source.strip_suffix('\n').unwrap_or(&b.source);
    let (kind, every) = match b.kind {
        BlockKind::Begin(_) => (1, false),
        BlockKind::End(_) => (2, false),
        BlockKind::ListItem(_) => (3, true),
        BlockKind::Paragraph(_) | BlockKind::Table(_) => (4, true),
        _ => (0, false),
    };
    let inds = (lines.split('\n'))
        .take(if every { usize::MAX } else { 1 })
        .map(|l| &l[..l.len() - l.trim_start_matches([' ', '\t']).len()])
        .collect();
    (kind, inds, ends_lists(&format!("\n{}", b.trailing)))
}

pub(crate) fn ends_lists(gap: &str) -> bool {
    gap.matches('\n').count() >= 3
}

/// As `org-element--list-struct`.
fn each_list(rows: &[Row], mut visit: impl FnMut(List, Vec<(usize, usize, usize)>)) {
    let mut list = List::default();
    let mut held: Vec<(usize, usize, usize)> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for row in rows.iter().chain([&Row::End]) {
        let (block, ind) = match *row {
            Row::Item { block, ind } | Row::Text { block, ind } => (block, ind),
            Row::End => (usize::MAX, 0),
        };
        while open.last().is_some_and(|&p| list.items[p].1 >= ind) {
            open.pop();
        }
        if matches!(row, Row::Item { .. }) {
            list.push(block, ind, open.last().copied());
            open.push(list.items.len() - 1);
        }
        match open.last() {
            Some(&item) if held.last().is_none_or(|(b, _, _)| *b != block) => {
                held.push((block, open.len(), item));
            }
            None if !held.is_empty() => {
                list.link();
                visit(std::mem::take(&mut list), std::mem::take(&mut held));
            }
            _ => {}
        }
    }
}
