use crate::links::{Link, collect};
use crate::{Dir, TextEditor, Unit};
use std::ops::Range;

#[cfg(feature = "probes")]
thread_local! {
    static SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(feature = "probes")]
pub fn link_scans() -> usize {
    SCANS.with(std::cell::Cell::get)
}

pub(crate) struct Cut {
    pub range: Range<usize>,
    pub with: String,
    pub caret: Option<usize>,
    pub around_caret: bool,
}

impl Cut {
    fn of(range: Range<usize>) -> Self {
        Cut {
            range,
            with: String::new(),
            caret: None,
            around_caret: false,
        }
    }
}

const REACH: usize = 8;

pub(crate) struct Around {
    start: usize,
    text: String,
    links: Vec<Link>,
}

fn links_in(text: &str, base: usize) -> Vec<Link> {
    #[cfg(feature = "probes")]
    SCANS.with(|s| s.set(s.get() + 1));
    let mut out = Vec::new();
    let mut from = 0;
    let part = |from: usize, to: usize, out: &mut Vec<Link>| {
        let seg = &text[from..to];
        if seg.contains("[[") {
            collect(org_syntax::spans::spans(seg), base + from, seg, out);
        }
    };
    for (n, line) in text.split_inclusive('\n').scan(0, |at, l| {
        let start = *at;
        *at += l.len();
        Some((start, l))
    }) {
        if line.trim().is_empty() || line.starts_with('*') {
            part(from, n, &mut out);
            from = if line.starts_with('*') {
                n
            } else {
                n + line.len()
            };
        }
    }
    part(from, text.len(), &mut out);
    out.retain(|l| !l.plain);
    out
}

fn cuts_syntax(link: &Link, cut: &Range<usize>) -> bool {
    let r = &link.range;
    if cut.start <= r.start && r.end <= cut.end {
        return false;
    }
    let mut syntax = vec![r.start..r.start + 2, r.end - 2..r.end];
    if let Some(label) = &link.label {
        syntax.push(label.start - 2..label.start);
    }
    syntax
        .iter()
        .any(|s| cut.start < s.end && s.start < cut.end)
}

fn moved(links: &[Range<usize>], cut: &Range<usize>, added: usize) -> Option<Vec<Range<usize>>> {
    let n = cut.len();
    let at = |x: usize| match x {
        x if x <= cut.start => Some(x),
        x if x >= cut.end => Some(x - n + added),
        _ => None,
    };
    (links.iter())
        .filter(|r| !(cut.start <= r.start && r.end <= cut.end))
        .map(|r| Some(at(r.start)?..at(r.end)?))
        .collect()
}

impl Around {
    fn keeps(&self, cut: &Range<usize>, with: &str) -> bool {
        if self.links.iter().any(|l| cuts_syntax(l, cut)) {
            return false;
        }
        let local = cut.start - self.start..cut.end - self.start;
        let before: Vec<Range<usize>> = (self.links.iter())
            .map(|l| l.range.start - self.start..l.range.end - self.start)
            .collect();
        let after = [&self.text[..local.start], with, &self.text[local.end..]].concat();
        let got: Vec<Range<usize>> = links_in(&after, 0).into_iter().map(|l| l.range).collect();
        moved(&before, &local, with.len()) == Some(got)
    }

    /// As `org-link-make-string` would.
    fn relabel(&self, cut: &Range<usize>) -> Option<Cut> {
        let label = (self.links.iter())
            .filter_map(|l| l.label.clone())
            .find(|l| l.start <= cut.start && cut.end <= l.end)?;
        let read =
            |a: usize, b: usize| self.text[a - self.start..b - self.start].replace('\u{200B}', "");
        let before = read(label.start, cut.start);
        let kept = before.clone() + &read(cut.end, label.end);
        let with = crate::links::description(&kept);
        if kept.is_empty() || with == self.text[label.start - self.start..label.end - self.start] {
            return None;
        }
        let n = before.chars().count();
        let shown = with.char_indices().filter(|(_, c)| *c != '\u{200B}');
        let caret = shown
            .chain([(with.len(), ' ')])
            .nth(n)
            .map_or(with.len(), |(i, _)| i);
        Some(Cut {
            caret: Some(label.start + caret),
            range: label,
            with,
            around_caret: false,
        })
    }

    fn nearest(&self, cut: Range<usize>, dir: Dir) -> Option<Cut> {
        let window = self.start..self.start + self.text.len();
        let outside = cut.start < window.start || window.end < cut.end;
        if cut.is_empty() || outside || self.links.is_empty() {
            return Some(Cut::of(cut));
        }
        let text = &self.text;
        let step = |at: usize, n: usize, fwd: bool| -> Option<usize> {
            let l = at - self.start;
            let chars: Vec<usize> = match fwd {
                true => text[l..].chars().take(n).map(char::len_utf8).collect(),
                false => text[..l]
                    .chars()
                    .rev()
                    .take(n)
                    .map(char::len_utf8)
                    .collect(),
            };
            let len: usize = chars.iter().sum();
            (chars.len() == n).then_some(if fwd { at + len } else { at - len })
        };
        let back = dir == Dir::Back;
        let (near, far) = if back {
            (cut.end, cut.start)
        } else {
            (cut.start, cut.end)
        };
        let make = |near: usize, far: usize| near.min(far)..near.max(far);
        let syntax = |a: usize, b: usize| {
            let (a, b) = (a.min(b) - self.start, a.max(b) - self.start);
            text[a..b]
                .chars()
                .all(|c| matches!(c, '[' | ']' | '\\' | '\u{200B}'))
        };
        let mut tries = vec![cut.clone()];
        for wider in [1, 2] {
            if let Some(f) = step(far, wider, !back) {
                tries.push(make(near, f));
            }
        }
        for skip in 0..=REACH {
            let Some(n) = step(near, skip, !back).filter(|&n| syntax(near, n)) else {
                break;
            };
            let longest = match skip {
                0 => text[cut.start - self.start..cut.end - self.start]
                    .chars()
                    .count(),
                _ => REACH,
            };
            for j in 1..=longest {
                let f = match skip {
                    0 => step(far, j, back),
                    _ => step(n, j, !back),
                };
                if let Some(f) = f {
                    tries.push(make(n, f));
                }
            }
        }
        let fits =
            |c: &Range<usize>| !c.is_empty() && window.start <= c.start && c.end <= window.end;
        let mut edits: Vec<Cut> = tries.into_iter().filter(fits).map(Cut::of).collect();
        if let Some(relabel) = self.relabel(&cut) {
            edits.insert(edits.len().min(3), relabel);
        }
        edits.into_iter().find(|c| self.keeps(&c.range, &c.with))
    }
}

impl TextEditor {
    pub(crate) fn around(&self, cut: &Range<usize>) -> Option<Around> {
        let note = &self.note;
        let first = note.block_at_or_before(cut.start)?.saturating_sub(1);
        let last = (note.block_at_or_before(cut.end).unwrap_or(0) + 1)
            .min(note.doc().blocks.len().checked_sub(1)?);
        let start = note.block(first)?.1.start.min(cut.start);
        let end = note.block(last)?.1.end.max(cut.end).min(self.text().len());
        if !self.text()[start..end].contains("[[") {
            return None;
        }
        let mut text = self.text()[start..end].to_owned();
        for i in first..=last {
            let (_, lines) = note.block(i)?;
            let keep = note.inline_source(i).unwrap_or(lines.start..lines.start);
            for r in [lines.start..keep.start, keep.end..lines.end] {
                let (a, b) = (
                    r.start.max(start) - start,
                    r.end.min(end).max(start) - start,
                );
                if a < b {
                    let blank: String = text[a..b]
                        .chars()
                        .map(|c| {
                            if c == '\n' {
                                "\n".to_owned()
                            } else {
                                " ".repeat(c.len_utf8())
                            }
                        })
                        .collect();
                    text.replace_range(a..b, &blank);
                }
            }
        }
        let links = links_in(&text, start);
        Some(Around { start, text, links })
    }

    pub(crate) fn cut_for(&self, at: usize, dir: Dir, unit: Unit) -> Option<Cut> {
        let to = self.step(at, dir, unit);
        let plain = at.min(to)..at.max(to);
        let around = self.around(&(plain.start.min(at)..plain.end.max(at)));
        let edge = matches!(unit, Unit::Grapheme | Unit::Word)
            .then(|| self.edge_delete(at, dir, unit, around.as_ref()))
            .flatten();
        let cut = edge.unwrap_or(plain);
        let (cut, whole_mark) = match self.expand_empty_mark(cut.clone()) {
            Some(expanded) => (expanded, true),
            None => (cut, false),
        };
        let cut = match &around {
            Some(a) if whole_mark => a
                .links
                .iter()
                .find(|l| l.label.as_ref() == Some(&cut))
                .map_or(cut, |l| l.range.clone()),
            _ => cut,
        };
        let around_caret = cut.start < at && at < cut.end;
        let mut cut = match &around {
            Some(a) => a.nearest(cut, dir)?,
            None => Cut::of(cut),
        };
        cut.around_caret = around_caret;
        let r = &cut.range;
        let caret = match at {
            at if at < r.start => at,
            at if at > r.end => at - r.len() + cut.with.len(),
            _ => r.start,
        };
        cut.caret = cut.caret.or(Some(caret));
        Some(cut)
    }

    fn edge_delete(
        &self,
        at: usize,
        dir: Dir,
        unit: Unit,
        around: Option<&Around>,
    ) -> Option<Range<usize>> {
        let back = dir == Dir::Back;
        if let Some(date) = self.date_at_edge(at, back) {
            return Some(date);
        }
        let edge = |r: &Range<usize>| if back { r.end == at } else { r.start == at };
        let link = (around?.links.iter())
            .filter(|l| edge(&l.range))
            .min_by_key(|l| l.range.len())?;
        let label = link
            .label
            .clone()
            .unwrap_or(link.range.start + 2..link.range.end - 2);
        let part = if back {
            self.step(label.end, dir, unit).max(label.start)..label.end
        } else {
            label.start..self.step(label.start, dir, unit).min(label.end)
        };
        if part.start <= label.start && label.end <= part.end {
            return Some(link.range.clone());
        }
        Some(part)
    }

    fn date_at_edge(&self, at: usize, back: bool) -> Option<Range<usize>> {
        let dates = self.dates(if back { at.saturating_sub(1) } else { at });
        (dates.into_iter().map(|(r, _)| r)).find(|r| if back { r.end == at } else { r.start == at })
    }
}
