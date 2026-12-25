use crate::closers::work;
use crate::containers::{Containers, text_column};
use crate::lines::{
    Opener, blank, drawer_end, footnote_label, heading, latex_end, opener, split_indent,
    without_newline,
};
use crate::unclosed::By;
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Scan {
    from: usize,
    stop: usize,
    found: bool,
}

pub(crate) struct Ends<'l, 'a> {
    lines: &'l [&'a str],
    /// Org's sections end every element at a heading.
    section: bool,
    closers: HashMap<Opener<'a>, Scan>,
    listed: Option<Scan>,
    footnote: Option<Scan>,
    item: Option<((usize, bool), Vec<usize>)>,
}

fn scan(
    lines: &[&str],
    known: Option<Scan>,
    from: usize,
    section: bool,
    test: impl Fn(usize) -> bool,
) -> Scan {
    if let Some(known) = known.filter(|s| (s.from..=s.stop).contains(&from)) {
        return known;
    }
    let ends_section = |k: usize| section && heading(lines[k]).is_some();
    let ends = |&k: &usize| ends_section(k) || test(k);
    let stop = (from..lines.len()).find(ends).unwrap_or(lines.len());
    work::add(stop - from.min(stop));
    let found = stop < lines.len() && !ends_section(stop);
    Scan { from, stop, found }
}

impl<'l, 'a> Ends<'l, 'a> {
    pub(crate) fn new(lines: &'l [&'a str]) -> Self {
        Self {
            lines,
            section: true,
            closers: HashMap::new(),
            listed: None,
            footnote: None,
            item: None,
        }
    }

    pub(crate) fn past_headings(lines: &'l [&'a str]) -> Self {
        Self {
            section: false,
            ..Self::new(lines)
        }
    }

    pub(crate) fn cut(
        &mut self,
        i: usize,
        opens: &Opener<'a>,
        open: &Containers,
    ) -> Option<(By, usize)> {
        let end = self.close(i, opens)?;
        let by = match () {
            _ if !self.in_footnote(i, end, open) => By::Footnote,
            _ if !self.reach(i, end, open) => By::Item,
            _ => By::Heading,
        };
        Some((by, end))
    }

    pub(crate) fn close(&mut self, i: usize, opens: &Opener<'a>) -> Option<usize> {
        let (lines, section) = (self.lines, self.section);
        let key = match opens {
            Opener::Drawer(_) => Opener::Drawer("end"),
            opens => opens.clone(),
        };
        let known = self.closers.get(&key).copied();
        let is = |k: usize, end: &str| ends_as(lines[k], end);
        let found = match &key {
            Opener::Dynamic { .. } => scan(lines, known, i + 1, section, |k| {
                is(k, "#+end:") || is(k, "#+end")
            }),
            Opener::Block(name) => {
                let end = format!("#+end_{name}");
                scan(lines, known, i + 1, section, |k| is(k, &end))
            }
            Opener::Latex(name) => scan(lines, known, i, section, |k| {
                latex_end(without_newline(lines[k]), name)
            }),
            Opener::Drawer(_) => scan(lines, known, i + 1, section, |k| drawer_end(lines[k])),
        };
        self.closers.insert(key, found);
        found.found.then_some(found.stop)
    }

    /// As `org-element--list-struct`, where only `#+end:` ends what `#+begin:` starts.
    fn skip(&mut self, i: usize, opens: &Opener<'a>) -> Option<usize> {
        if !matches!(opens, Opener::Dynamic { .. }) {
            return self.close(i, opens);
        }
        let lines = self.lines;
        let found = scan(lines, self.listed, i + 1, self.section, |k| {
            ends_as(lines[k], "#+end:")
        });
        self.listed = Some(found);
        found.found.then_some(found.stop)
    }

    pub(crate) fn close_in(
        &mut self,
        i: usize,
        opens: &Opener<'a>,
        open: &Containers,
    ) -> Option<usize> {
        let end = self.close(i, opens)?;
        self.reach(i, end, open).then_some(end)
    }

    fn in_footnote(&mut self, i: usize, end: usize, open: &Containers) -> bool {
        if !open.footnote {
            return true;
        }
        let lines = self.lines;
        let found = scan(lines, self.footnote, i + 1, self.section, |k| {
            blank(lines[k]) && blank(lines[k - 1]) || footnote_label(lines[k]).is_some()
        });
        self.footnote = Some(found);
        found.stop > end
    }

    /// As `org-element--list-struct`.
    fn reach(&mut self, i: usize, end: usize, open: &Containers) -> bool {
        if !self.in_footnote(i, end, open) {
            return false;
        }
        let lines = self.lines;
        let Some(own) = open.item(lines[i]) else {
            return true;
        };
        let within = (own, open.footnote);
        if let Some((known, path)) = &self.item
            && *known == within
            && path.binary_search(&i).is_ok()
        {
            return path.last().is_some_and(|&stop| stop > end);
        }
        let mut path = Vec::new();
        let mut k = i;
        while k <= end {
            work::add(1);
            path.push(k);
            let ends = match blank(lines[k]) {
                true => blank(lines[k - 1]),
                false => text_column(lines[k]) <= own,
            };
            if ends {
                self.item = Some((within, path));
                return false;
            }
            let skip = (hides(lines[k]).and_then(|opens| self.skip(k, &opens)))
                .filter(|&end| self.in_footnote(k, end, open));
            k = 1 + skip.unwrap_or(k);
        }
        true
    }

    pub(crate) fn hides_past_its_end(&mut self) -> bool {
        let mut k = 1;
        while k < self.lines.len() {
            k = 1 + match hides(self.lines[k]) {
                None => k,
                Some(opens) => match self.skip(k, &opens) {
                    Some(end) => end,
                    None => return true,
                },
            };
        }
        false
    }
}

fn ends_as(line: &str, end: &str) -> bool {
    let rest = split_indent(line).1.trim_end_matches([' ', '\t', '\r']);
    rest.eq_ignore_ascii_case(end)
}

fn hides(line: &str) -> Option<Opener<'_>> {
    opener(split_indent(line).1)
        .filter(|opens| !matches!(opens, Opener::Latex(_)) && !drawer_end(line))
}

#[cfg(test)]
mod tests {
    use super::work::BYTES;

    fn work(text: &str) -> usize {
        BYTES.with(|b| b.set(0));
        crate::parse(text);
        BYTES.with(|b| b.get())
    }

    #[test]
    fn looking_for_ends_costs_in_step_with_the_note() {
        let shapes = |n: usize| {
            let (latex, src) = ("  \\begin{x}\n".repeat(n), "  #+begin_src\n".repeat(n));
            let dynamic = "  #+begin: x\n".repeat(n);
            [
                format!("- a\n{latex}{src}q\n  \\end{{x}}\n"),
                format!("- a\n  \\begin{{x}}\n{src}  \\end{{x}}\n"),
                format!("[fn:1] a\n{src}\n\n#+end_src\n"),
                format!("{src}x\n"),
                format!("- a\n{dynamic}q\n  #+end\n"),
            ]
        };
        for (short, long) in shapes(200).into_iter().zip(shapes(800)) {
            let (a, b) = (work(&short), work(&long));
            assert!(b <= 5 * a.max(1), "{a} lines read for 200, {b} for 800");
        }
    }
}
