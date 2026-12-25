use crate::deco::{conceal, hang, revealed, style};
use crate::{Deco, DecoKind, Face, Note, Widget};
use org_model::{Block, BlockKind, DrawerBody, LiteralKind};
use org_syntax::spans::{Span, SpanKind};
use org_syntax::tags::{ORG_SPACE, tag_pieces};
use std::ops::Range;

/// `org-element-affiliated-keywords`, and any `ATTR_` key.
const AFFILIATED: [&str; 13] = [
    "caption", "data", "header", "headers", "label", "name", "plot", "resname", "result",
    "results", "source", "srcname", "tblname",
];

/// `org-element-dual-keywords`.
const DUAL: [&str; 2] = ["caption", "results"];

/// `org-element-document-properties`.
const PARSED: [&str; 3] = ["title", "author", "date"];

#[cfg(feature = "probes")]
thread_local! {
    static VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(feature = "probes")]
pub fn settings_visits() -> usize {
    VISITS.with(std::cell::Cell::get)
}

#[cfg(feature = "probes")]
fn visit() {
    VISITS.with(|v| v.set(v.get() + 1));
}

#[cfg(not(feature = "probes"))]
fn visit() {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Comment,
    Properties,
    Keyword,
    Title,
    /// Org reads a dual keyword with a space in its brackets as a paragraph when nothing takes it.
    Affiliated(bool),
    Orphans,
    Other,
}

pub(crate) fn role(b: &Block) -> (Role, bool) {
    visit();
    let role = match &b.kind {
        BlockKind::Literal(l) if l.kind == LiteralKind::Comment => Role::Comment,
        BlockKind::Literal(_) | BlockKind::Paragraph(_)
            if org_syntax::clock_word(&b.source).is_some() =>
        {
            Role::Orphans
        }
        BlockKind::Drawer(d) if matches!(d.body, DrawerBody::Properties(_)) => Role::Properties,
        BlockKind::Heading(_) => Role::Orphans,
        BlockKind::Title(_) => Role::Title,
        BlockKind::Keyword(k) => keyword_role(&k.key),
        _ => Role::Other,
    };
    (role, !b.trailing.is_empty())
}

/// Org reads `#+call:` as a Babel call.
fn keyword_role(key: &str) -> Role {
    let lower = key.to_ascii_lowercase();
    let name = match lower.split_once('[') {
        Some((dual, _)) if DUAL.contains(&dual) => dual,
        Some(_) => return Role::Keyword,
        None => lower.as_str(),
    };
    if AFFILIATED.contains(&name) || name.starts_with("attr_") {
        Role::Affiliated(!key.contains(char::is_whitespace))
    } else if name == "call" {
        Role::Other
    } else {
        Role::Keyword
    }
}

pub(crate) struct Found {
    pub run: Range<usize>,
    pub reach: usize,
    pub title: Option<usize>,
}

/// As `org-element` reads the top of a note: affiliated keywords belong to the element below, or stand alone before a blank line, comment, clock line, heading or the end.
pub(crate) fn run(blocks: &[Block]) -> Found {
    let n = blocks.len();
    let mut i = 0;
    while i < n && matches!(role(&blocks[i]).0, Role::Comment | Role::Properties) {
        i += 1;
    }
    let start = i;
    let mut end = i;
    let mut title = None;
    while i < n {
        let (now, mut blank) = role(&blocks[i]);
        match now {
            Role::Title => {
                title = title.or(Some(i));
                i += 1;
                end = i;
            }
            Role::Keyword => {
                i += 1;
                end = i;
            }
            Role::Comment => i += 1,
            Role::Affiliated(_) => {
                let mut next = i + 1;
                while !blank && next < n {
                    let (r, b) = role(&blocks[next]);
                    if !matches!(r, Role::Affiliated(_)) {
                        break;
                    }
                    (next, blank) = (next + 1, b);
                }
                let after = (next < n).then(|| role(&blocks[next]).0);
                let taken = matches!(after, Some(Role::Keyword | Role::Title)) && !blank;
                let alone = blank || matches!(after, None | Some(Role::Comment | Role::Orphans));
                let stop = match (taken, alone) {
                    (true, _) => next,
                    (false, true) => (i..next)
                        .find(|&k| role(&blocks[k]).0 == Role::Affiliated(false))
                        .unwrap_or(next),
                    (false, false) => i,
                };
                if stop > i {
                    end = stop;
                }
                i = next;
                if stop < next {
                    break;
                }
            }
            _ => break,
        }
    }
    Found {
        run: start..end,
        reach: i,
        title,
    }
}

impl Note {
    pub(crate) fn in_settings(&self, i: usize) -> bool {
        self.settings.contains(&i)
    }

    pub(crate) fn is_page_title(&self, i: usize) -> bool {
        self.settings_title == Some(i)
    }

    pub fn settings_text(&self) -> Option<Range<usize>> {
        let s = &self.settings;
        let first = self.block(s.start).filter(|_| !s.is_empty())?.1;
        let last = self.block(s.end - 1)?.1;
        Some(first.start..last.end)
    }

    pub(crate) fn setting(&self, i: usize, text: &str, at: usize, out: &mut Vec<Deco>) {
        let Some(all) = self.settings_text() else {
            return;
        };
        let from = out.len();
        let Some((block, _)) = self.block(i) else {
            return;
        };
        match &block.kind {
            BlockKind::Title(t) if self.is_page_title(i) => {
                let key = at..at + t.indent.len() + 2 + t.key.len() + 1 + t.gap.len();
                out.push(conceal(key.clone(), all.clone(), None));
                out.push(style(key.clone(), Face::Muted));
                value(key.end..at + text.len(), self.text(), true, out);
            }
            BlockKind::Title(t) => {
                let key = at..at + t.indent.len() + 2 + t.key.len() + 1 + t.gap.len();
                out.push(revealed(
                    key.clone(),
                    Widget::Key(t.key.clone()),
                    all.clone(),
                ));
                out.push(hang(key.clone()));
                out.push(style(key.clone(), Face::Muted));
                value(key.end..at + text.len(), self.text(), true, out);
            }
            BlockKind::Keyword(k) => {
                let key = at..at + k.indent.len() + 2 + k.key.len() + 1 + k.gap.len();
                out.push(revealed(
                    key.clone(),
                    Widget::Key(k.key.clone()),
                    all.clone(),
                ));
                out.push(hang(key.clone()));
                out.push(style(key.clone(), Face::Muted));
                let parsed = PARSED.contains(&k.key.to_ascii_lowercase().as_str());
                let range = key.end..at + text.len();
                match k.key.eq_ignore_ascii_case("filetags") {
                    true => tags(range, self.text(), out),
                    false => value(range, self.text(), parsed, out),
                }
            }
            _ => {}
        }
        for d in &mut out[from..] {
            match &mut d.kind {
                DecoKind::Conceal { element, .. } => *element = all.clone(),
                DecoKind::Widget { reveal, .. } => *reveal = Some(all.clone()),
                _ => {}
            }
        }
    }

    pub(crate) fn setting_source(&self, i: usize) -> Option<Range<usize>> {
        let (block, lines) = self.block(i).filter(|_| self.in_settings(i))?;
        let start = lines.start;
        let from = match &block.kind {
            BlockKind::Title(t) => t.indent.len() + 2 + t.key.len() + 1 + t.gap.len(),
            BlockKind::Keyword(k) if PARSED.contains(&k.key.to_ascii_lowercase().as_str()) => {
                k.indent.len() + 2 + k.key.len() + 1 + k.gap.len()
            }
            _ => return None,
        };
        Some(start + from..lines.end)
    }
}

fn value(range: Range<usize>, text: &str, parsed: bool, out: &mut Vec<Deco>) {
    let spans = org_syntax::spans::spans(&text[range.clone()]);
    if parsed {
        for sp in spans {
            crate::objects::span(sp, range.start, &text[range.clone()], out);
        }
        return;
    }
    let trimmed = text[range.clone()].trim_end().len();
    if let [
        Span {
            kind: SpanKind::Atom(org_model::AtomKind::Timestamp(t)),
            range: r,
        },
    ] = spans.as_slice()
        && *r == (0..trimmed)
    {
        let date = range.start..range.start + trimmed;
        out.push(crate::deco::widget(date, Widget::Date(t.clone())));
    }
}

/// Org reads `::` as an empty tag, which draws nothing.
fn tags(range: Range<usize>, text: &str, out: &mut Vec<Deco>) {
    let value = &text[range.clone()];
    let mut at = 0;
    for word in value.split_inclusive(ORG_SPACE) {
        let body = word.trim_end_matches(ORG_SPACE);
        let start = range.start + at;
        let pieces = tag_pieces(body);
        if pieces.is_empty() && !body.is_empty() {
            out.push(conceal(start..start + body.len(), 0..0, None));
        }
        let mut from = 0;
        for (n, &(a, b)) in pieces.iter().enumerate() {
            let end = if n + 1 == pieces.len() { body.len() } else { b };
            let w = Widget::Tag(body[a..b].to_owned());
            out.push(revealed(start + from..start + end, w, 0..0));
            from = end;
        }
        if word.len() > body.len() {
            let gap = start + body.len()..start + word.len();
            out.push(conceal(gap, 0..0, None));
        }
        at += word.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(text: &str) -> Vec<String> {
        let note = Note::new(text);
        let r = note.settings.clone();
        assert!(r.end <= note.doc().blocks.len());
        r.map(|i| note.text()[note.block(i).unwrap().1].to_owned())
            .collect()
    }

    #[test]
    fn the_settings_are_the_keyword_lines_at_the_top() {
        let t = "#+title: T\n\n#+author: me\n#+filetags: :a:\nText\n#+date: no\n";
        assert_eq!(
            settings(t),
            ["#+title: T", "#+author: me", "#+filetags: :a:"]
        );
        let roam = ":PROPERTIES:\n:ID: 1\n:END:\n# note\n#+title: T\n* H\n";
        assert_eq!(settings(roam), ["#+title: T"]);
        assert!(settings("Text\n#+title: T\n").is_empty());
        assert_eq!(
            settings("#+title: T\n# c\n#+author: a\n"),
            ["#+title: T", "# c", "#+author: a"],
            "the comment is inside the block"
        );
        let mixed = "# a\n#+title: T\n\n# b\n\n# c\n#+author: a\n# d\n\n# e\nText\n";
        assert_eq!(settings(mixed), ["#+title: T", "# b", "# c", "#+author: a"]);
        assert_eq!(settings("#+title: T\n# c\nText\n"), ["#+title: T"]);
        assert_eq!(settings("#+title: T\n# c\n"), ["#+title: T"]);
        assert!(settings("# a\n\n# b\n").is_empty());
        let block = "#+title: T\n#+begin_comment\nc\n#+end_comment\n#+author: a\n";
        assert_eq!(settings(block), ["#+title: T"], "not a comment line");
    }

    #[test]
    fn affiliated_keywords_are_read_as_org_element_reads_them() {
        assert_eq!(settings("#+title: T\n#+name: t\n| a |\n"), ["#+title: T"]);
        let caption = "#+title: T\n#+name: t\n#+caption: c\n| a |\n";
        assert_eq!(
            settings(caption),
            ["#+title: T"],
            "both belong to the table"
        );
        let orphan = "#+title: T\n#+name: t\n\n| a |\n";
        assert_eq!(
            settings(orphan),
            ["#+title: T", "#+name: t"],
            "a keyword of its own"
        );
        let comment = "#+title: T\n#+name: t\n# c\n";
        assert_eq!(
            settings(comment),
            ["#+title: T", "#+name: t"],
            "none before a comment"
        );
        let between = "#+title: T\n#+name: t\n# c\n#+author: a\n";
        assert_eq!(
            settings(between),
            ["#+title: T", "#+name: t", "# c", "#+author: a"]
        );
        let table = "#+title: T\n# c\n#+name: t\n| a |\n";
        assert_eq!(settings(table), ["#+title: T"], "the comment is outside");
        let paragraph = "#+title: T\n# c\n#+name: t\n#+results[a b]: r\n\nText\n";
        assert_eq!(settings(paragraph), ["#+title: T", "# c", "#+name: t"]);
        let on_keyword = "#+name: x\n#+author: y\n";
        assert_eq!(
            settings(on_keyword),
            ["#+name: x", "#+author: y"],
            "the AUTHOR keyword with NAME as its affiliated keyword"
        );
        let call = "#+title: T\n#+call: f()\n#+author: a\n";
        assert_eq!(settings(call), ["#+title: T"], "a Babel call");
        let begin = "#+title: T\n#+begin: x\n#+author: a\n";
        assert_eq!(settings(begin), ["#+title: T"], "an unclosed dynamic block");
        let nameless = "#+title: T\n#+begin:\n#+end:\n#+author: a\n";
        let all: Vec<&str> = nameless.lines().collect();
        assert_eq!(settings(nameless), all, "keywords, with no block's name");
        for clock in ["CLOCK: bad", "clock: bad"] {
            let text = format!("#+title: T\n#+name: t\n{clock}\n");
            assert_eq!(settings(&text), ["#+title: T", "#+name: t"], "{clock}");
        }
    }

    fn tag_chips(text: &str) -> Vec<(String, String)> {
        let note = Note::new(text);
        (note.decorations(0).into_iter())
            .filter_map(|d| match d.kind {
                DecoKind::Widget {
                    widget: Widget::Tag(t),
                    ..
                } => Some((t, note.text()[d.range].to_owned())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn filetags_are_chips_as_org_splits_them() {
        let cases: [(&str, &[(&str, &str)]); 4] = [
            (
                "#+filetags: :a:b: c\n",
                &[("a", ":a"), ("b", ":b:"), ("c", "c")],
            ),
            (
                "#+filetags: :two\u{a0}words:\n",
                &[("two\u{a0}words", ":two\u{a0}words:")],
            ),
            ("#+filetags: ::foo::\n", &[("foo", "::foo::")]),
            ("#+filetags: a\u{2003}b\n", &[("a\u{2003}b", "a\u{2003}b")]),
        ];
        for (text, want) in cases {
            let want: Vec<_> = (want.iter())
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect();
            assert_eq!(tag_chips(text), want, "{text:?}");
        }
    }

    #[test]
    fn a_second_title_line_is_a_setting_row() {
        let note = Note::new("#+title: A\n#+title: B\n");
        assert_eq!(note.look(0), crate::Look::Title);
        assert_eq!(note.look(1), crate::Look::Setting);
        let key = note.decorations(1).into_iter().find_map(|d| match d.kind {
            DecoKind::Widget {
                widget: Widget::Key(k),
                ..
            } => Some(k),
            _ => None,
        });
        assert_eq!(key.as_deref(), Some("title"));
        let note = Note::new("#+author: a\n# c\n#+title: A\n#+title: B\n");
        assert_eq!(note.look(1), crate::Look::Literal);
        assert_eq!(note.look(2), crate::Look::Title);
        assert_eq!(note.look(3), crate::Look::Setting);
    }

    #[test]
    fn the_caret_anywhere_in_the_settings_opens_all_of_them() {
        let text = "#+title: T\n# c\n\n#+author: me\n# d\n\nBody\n";
        let note = Note::new(text);
        let all = (0, text.find("me").unwrap() + 2);
        for at in all.0..=all.1 {
            assert!(note.reveal_at(at).contains(&all), "at {at}");
        }
        for after in ["# d", "Body"] {
            let at = text.find(after).unwrap();
            assert!(!note.reveal_at(at).contains(&all), "at {after}");
        }
    }
}
