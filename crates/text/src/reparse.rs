use crate::Indent;
use crate::Note;
use org_model::{Block, BlockKind};
use org_syntax::{Above, Containers};
use std::ops::Range;
use std::sync::Arc;

pub(crate) fn trim<'a>(text: &str, range: Range<usize>, with: &'a str) -> (Range<usize>, &'a str) {
    let old = &text[range.clone()];
    let mut p = old
        .bytes()
        .zip(with.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(p) || !with.is_char_boundary(p) {
        p -= 1;
    }
    let (old, with) = (&old[p..], &with[p..]);
    let ends = old.bytes().rev().zip(with.bytes().rev());
    let mut q = ends.take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - q) || !with.is_char_boundary(with.len() - q) {
        q -= 1;
    }
    (range.start + p..range.end - q, &with[..with.len() - q])
}

fn whole_lines(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |n| n + 1);
    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |n| range.end + n + 1);
    start..end
}

struct Cursor {
    next: usize,
    open: Containers,
}

impl Note {
    pub(crate) fn reread(&mut self, range: Range<usize>, with: &str) {
        let lines = whole_lines(&self.text, &range);
        self.text.replace_range(range.clone(), with);
        let first = self.restart(lines.start);
        let from = first.map_or(0, |r| self.lines[r].start);
        let first = first.unwrap_or(0);
        let edit_end = range.start + with.len();
        let shift = |at: usize| at + range.len() - with.len();
        let doc = &self.doc;
        let open = Containers::after(&doc.blocks[..first]);
        let mut cursor = Cursor {
            next: first,
            open: open.clone(),
        };
        let mut met = None;
        let part = org_syntax::parse_from(
            &self.text,
            &self.cx,
            from,
            &doc.blocks[..first],
            cursor.open.clone(),
            |at, above| {
                if at < edit_end {
                    return false;
                }
                let j = cursor.find(&doc.blocks, &self.lines, shift(at));
                met = j.filter(|&j| Above::of(&doc.blocks[..j], &cursor.open) == above);
                met.is_some()
            },
        );
        let last = met.unwrap_or(self.lines.len());
        if org_syntax::todo_declarations(&doc.blocks[first..last])
            != org_syntax::todo_declarations(&part.blocks)
        {
            return self.read();
        }
        self.splice(
            first..last,
            (part, open),
            with.len() as isize - range.len() as isize,
        );
    }

    fn restart(&self, line: usize) -> Option<usize> {
        let blocks = &self.doc.blocks;
        let last = self
            .lines
            .partition_point(|r| r.start < line)
            .checked_sub(1)?;
        let nesting = |b: &Block| match b.kind {
            BlockKind::Begin(_) => 1,
            BlockKind::End(_) => -1,
            _ => 0,
        };
        let start = |k: usize| k.saturating_sub(usize::from(org_syntax::end_drawer(&blocks[k])));
        let (mut depth, mut until) = (0, start(last));
        let mut k = last;
        while k > 0 && !matches!(blocks[k].kind, BlockKind::Heading(_)) {
            k -= 1;
            depth += nesting(&blocks[k]);
            if self.open_ended[k] {
                until = start(k);
            }
        }
        let mut at = last;
        while at > until || depth != 0 {
            at -= 1;
            depth -= nesting(&blocks[at]);
        }
        (at > 0).then_some(at)
    }

    fn splice(
        &mut self,
        old: Range<usize>,
        (part, open): (org_syntax::Partial, Containers),
        delta: isize,
    ) {
        let doc = Arc::make_mut(&mut self.doc);
        let at = match part.leading {
            Some(leading) => {
                doc.leading = leading;
                doc.leading.len()
            }
            None => self.lines[old.start].start,
        };
        doc.final_newline = part.final_newline;
        let n = part.blocks.len();
        let old_blocks: Vec<Block> = doc.blocks.splice(old.clone(), part.blocks).collect();
        let mut ranges = Vec::with_capacity(n);
        crate::block_lines(
            &self.text,
            &doc.blocks[old.start..old.start + n],
            at,
            &mut ranges,
        );
        for r in &mut self.lines[old.end..] {
            *r = r.start.wrapping_add_signed(delta)..r.end.wrapping_add_signed(delta);
        }
        self.lines.splice(old.clone(), ranges);
        let open_ended = doc.blocks[old.start..old.start + n]
            .iter()
            .map(org_syntax::open_ended);
        self.open_ended.splice(old.clone(), open_ended);
        let old_ids: Vec<u64> = self
            .ids
            .splice(old.clone(), std::iter::repeat_n(0, n))
            .collect();
        let new = old.start..old.start + n;
        let indents = crate::indent::indents(&self.doc.blocks[new.clone()], open);
        let old_indents: Vec<Indent> = self.indents.splice(old.clone(), indents).collect();
        let (was, was_title) = (self.settings.clone(), self.settings_title);
        let settled = self.settled(&old_blocks, &old, &new);
        if !settled {
            let found = crate::settings::run(&self.doc.blocks);
            (self.settings, self.settings_read_to) = (found.run, found.reach);
            self.settings_title = found.title;
        }
        let rel = was.start.saturating_sub(old.start)..was.end.saturating_sub(old.start);
        let rel_title = was_title.and_then(|t| t.checked_sub(old.start));
        let ids = self.same_ids(
            (&old_blocks, &old_indents, &old_ids),
            (rel, rel_title),
            new.clone(),
        );
        self.ids.splice(new.clone(), ids);
        if let Some(after) = self.doc.blocks.get(new.end)
            && matches!(after.kind, BlockKind::Planning(_))
        {
            let was_done = old_blocks
                .last()
                .or_else(|| {
                    new.start
                        .checked_sub(1)
                        .and_then(|j| self.doc.blocks.get(j))
                })
                .is_some_and(|b| crate::heading_done(b, &self.todo));
            let now_done = new
                .end
                .checked_sub(1)
                .and_then(|j| self.doc.blocks.get(j))
                .is_some_and(|b| crate::heading_done(b, &self.todo));
            if was_done != now_done {
                self.ids[new.end] = crate::next_id();
            }
        }
        if !settled {
            self.settings_moved(was, old.clone(), new.clone());
            self.title_moved(was_title, (&old, &new));
        }
    }

    fn settled(&self, old_blocks: &[Block], old: &Range<usize>, new: &Range<usize>) -> bool {
        let reach = self.settings_read_to;
        if old.start > reach {
            return true;
        }
        let role = crate::settings::role;
        let now = &self.doc.blocks[new.clone()];
        let upto = (reach < old.end && reach < new.end).then(|| reach + 1 - old.start);
        match upto {
            Some(k) => old_blocks[..k]
                .iter()
                .map(role)
                .eq(now[..k].iter().map(role)),
            None => old_blocks.iter().map(role).eq(now.iter().map(role)),
        }
    }

    fn settings_moved(&mut self, was: Range<usize>, old: Range<usize>, new: Range<usize>) {
        let now = self.settings.clone();
        let old_index = |j: usize| match j {
            j if j < new.start => Some(j),
            j if j >= new.end => Some(j + old.len() - new.len()),
            _ => None,
        };
        let reach = now.end.max(was.end + new.len());
        for (j, id) in self.ids.iter_mut().enumerate().take(reach) {
            if let Some(k) = old_index(j)
                && was.contains(&k) != now.contains(&j)
            {
                *id = crate::next_id();
            }
        }
    }

    fn title_moved(&mut self, was: Option<usize>, (old, new): (&Range<usize>, &Range<usize>)) {
        let was = was.and_then(|k| match k {
            k if k < old.start => Some(k),
            k if k >= old.end => Some(k + new.len() - old.len()),
            _ => None,
        });
        if was == self.settings_title {
            return;
        }
        let outside = [was, self.settings_title].into_iter().flatten();
        for j in outside.filter(|j| !new.contains(j)) {
            if let Some(id) = self.ids.get_mut(j) {
                *id = crate::next_id();
            }
        }
    }

    pub(crate) fn same_ids(
        &self,
        (old, indents, ids): (&[Block], &[Indent], &[u64]),
        (settings, title): (Range<usize>, Option<usize>),
        new: Range<usize>,
    ) -> Vec<u64> {
        let blocks = &self.doc.blocks[new.clone()];
        let now = &self.indents[new.clone()];
        let member = |j: usize| self.settings.contains(&(new.start + j));
        let titled = |j: usize| self.settings_title == Some(new.start + j);
        let same = |k: usize, j: usize| {
            let old_done = matches!(old[k].kind, BlockKind::Planning(_))
                && k.checked_sub(1)
                    .map(|p| &old[p])
                    .or_else(|| {
                        new.start
                            .checked_sub(1)
                            .and_then(|p| self.doc.blocks.get(p))
                    })
                    .is_some_and(|b| crate::heading_done(b, &self.todo));
            let new_done = matches!(blocks[j].kind, BlockKind::Planning(_))
                && (new.start + j)
                    .checked_sub(1)
                    .and_then(|p| self.doc.blocks.get(p))
                    .is_some_and(|b| crate::heading_done(b, &self.todo));
            old[k] == blocks[j]
                && indents.get(k) == now.get(j)
                && settings.contains(&k) == member(j)
                && (title == Some(k)) == titled(j)
                && old_done == new_done
        };
        let (m, n) = (old.len(), blocks.len());
        let front = (0..m.min(n)).take_while(|&k| same(k, k)).count();
        let back = (0..(m - front).min(n - front))
            .take_while(|&k| same(m - 1 - k, n - 1 - k))
            .count();
        let mut out = ids[..front].to_vec();
        out.extend((front..n - back).map(|_| crate::next_id()));
        out.extend_from_slice(&ids[m - back..]);
        out
    }
}

impl Cursor {
    fn find(&mut self, blocks: &[Block], lines: &[Range<usize>], at: usize) -> Option<usize> {
        while self.next < lines.len() && lines[self.next].start < at {
            self.open.read(&blocks[self.next]);
            self.next += 1;
        }
        let j = self.next;
        (j < lines.len() && lines[j].start == at && !self.open.in_block()).then_some(j)
    }
}
