use crate::{Indent, Look, Note};
use org_model::{AtomKind, BlockKind, MarkKind, PlanningKind, Timestamp};
use std::collections::BTreeSet;
use std::ops::Range;

#[cfg(feature = "probes")]
thread_local! {
    static REVEAL_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(feature = "probes")]
pub fn reveal_scans() -> usize {
    REVEAL_SCANS.with(std::cell::Cell::get)
}

pub type Reveal = BTreeSet<(usize, usize)>;

#[derive(Clone, Debug, PartialEq)]
pub struct Deco {
    pub range: Range<usize>,
    pub kind: DecoKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DecoKind {
    Style(Face),
    Conceal {
        element: Range<usize>,
        label: Option<String>,
    },
    Widget {
        widget: Widget,
        reveal: Option<Range<usize>>,
    },
    Hang,
    Indent(Indent),
    Look(Look),
}

impl DecoKind {
    pub(crate) fn reveal_range(&self) -> Option<(usize, usize)> {
        let range = match self {
            Self::Conceal { element, .. } => element,
            Self::Widget {
                reveal: Some(range),
                ..
            } => range,
            _ => return None,
        };
        Some((range.start, range.end))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    Mark(MarkKind),
    Heading(usize),
    Code,
    Muted,
    Quote,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Widget {
    Todo(String, bool),
    Priority(org_model::Priority),
    Tag(String),
    Date(Timestamp),
    Planning(PlanningKind, Timestamp, bool),
    Bullet(Bullet),
    Key(String),
    Properties(usize),
    Object(AtomKind),
    /// Org reads it as one space.
    Space,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Bullet {
    Heading(usize),
    Item(usize),
    Number(String),
    Check(char),
}

impl Note {
    pub fn reveal_at(&self, at: usize) -> Reveal {
        self.reveal_in(at..at)
    }

    pub fn reveal_in(&self, range: Range<usize>) -> Reveal {
        #[cfg(feature = "probes")]
        REVEAL_SCANS.with(|n| n.set(n.get() + 1));
        let first = self.block_at_or_before(range.start).unwrap_or(0);
        self.block_at_or_before(range.end)
            .into_iter()
            .flat_map(|last| first..=last)
            .flat_map(|i| self.decorations(i))
            .filter_map(|d| d.kind.reveal_range())
            .chain(self.settings_text().map(|r| (r.start, r.end)))
            .filter(|&(start, end)| start <= range.end && range.start <= end)
            .collect()
    }

    pub fn decorations(&self, i: usize) -> Vec<Deco> {
        let Some((block, lines)) = self.block(i) else {
            return Vec::new();
        };
        let text = &self.text()[lines.clone()];
        let at = lines.start;
        let indent = self.indent(i);
        let mut out = self.block_decorations(i);
        match &block.kind {
            BlockKind::Heading(h) => {
                heading(text, at, h, &self.todo, &mut out);
                self.inline(i, &mut out);
            }
            BlockKind::Paragraph(_) => {
                self.inline(i, &mut out);
                indents(text, at, 0..usize::MAX, usize::MAX, &mut out);
            }
            BlockKind::Footnote(_) => self.inline(i, &mut out),
            BlockKind::ListItem(item) => {
                list_item(at, item, indent, &mut out);
                self.inline(i, &mut out);
                indents(text, at, 1..usize::MAX, usize::MAX, &mut out);
            }
            BlockKind::Title(_) | BlockKind::Keyword(_) if self.in_settings(i) => {
                self.setting(i, text, at, &mut out);
            }
            BlockKind::Title(_) | BlockKind::Keyword(_) => {
                out.push(style(at..at + text.len(), Face::Code));
            }
            BlockKind::Planning(p) => {
                let done = i > 0
                    && self
                        .doc
                        .blocks
                        .get(i - 1)
                        .is_some_and(|b| crate::heading_done(b, &self.todo));
                planning(at, &p.items, done, &mut out);
            }
            BlockKind::Begin(_) | BlockKind::End(_) => {
                out.push(conceal(at..at + text.len(), at..at + text.len(), None));
            }
            BlockKind::Verbatim(v) => {
                let open = text.find('\n').unwrap_or(text.len());
                let lang = v.language().map_or_else(|| v.kind(), str::to_owned);
                out.push(conceal(at..at + open, at..at + open, Some(lang)));
                let close = text.rfind('\n').unwrap_or(text.len());
                if close > open {
                    out.push(conceal(
                        at + close + 1..at + text.len(),
                        at + close + 1..at + text.len(),
                        None,
                    ));
                    out.push(style(at + open + 1..at + close, Face::Code));
                    let common = text.len() - text.trim_start_matches([' ', '\t']).len();
                    let body = 1..text[..close].matches('\n').count() + 1;
                    indents(text, at, body, common, &mut out);
                    out.push(style(at + close + 1..at + text.len(), Face::Muted));
                }
                out.push(style(at..at + open, Face::Muted));
            }
            BlockKind::Drawer(d) if d.is_properties() => {
                let all = at..at + text.len();
                let n = match &d.body {
                    org_model::DrawerBody::Properties(p) => p.len(),
                    org_model::DrawerBody::Lines(_) => 0,
                };
                out.push(revealed(all.clone(), Widget::Properties(n), all.clone()));
                literal(text, at, &mut out);
            }
            BlockKind::Table(_) | BlockKind::Literal(_) | BlockKind::Drawer(_) => {
                literal(text, at, &mut out);
            }
        }
        out
    }

    pub(crate) fn inline_source(&self, i: usize) -> Option<Range<usize>> {
        let (block, lines) = self.block(i)?;
        let start = lines.start;
        let from = match &block.kind {
            BlockKind::Heading(h) => {
                let line = self.text()[lines].split('\n').next()?;
                let r = parts(line, h).title;
                return Some(start + r.start..start + r.end);
            }
            BlockKind::Paragraph(_) | BlockKind::Footnote(_) => 0,
            BlockKind::ListItem(item) => item.indent.len() + item.marker.len(),
            BlockKind::Title(_) | BlockKind::Keyword(_) => return self.setting_source(i),
            _ => return None,
        };
        Some(start + from..lines.end)
    }

    fn inline(&self, i: usize, out: &mut Vec<Deco>) {
        if let Some(r) = self.inline_source(i) {
            if self.indent(i).quoted {
                out.push(style(r.clone(), Face::Quote));
            }
            let text = &self.text()[r.clone()];
            for sp in org_syntax::spans::spans(text) {
                crate::objects::span(sp, r.start, text, out);
            }
        }
    }
}

fn literal(text: &str, at: usize, out: &mut Vec<Deco>) {
    out.push(style(at..at + text.len(), Face::Code));
    let common = text.len() - text.trim_start_matches([' ', '\t']).len();
    indents(text, at, 0..usize::MAX, common, out);
}

pub(crate) fn conceal(range: Range<usize>, element: Range<usize>, label: Option<String>) -> Deco {
    Deco {
        range,
        kind: DecoKind::Conceal { element, label },
    }
}

pub(crate) fn hang(range: Range<usize>) -> Deco {
    Deco {
        range,
        kind: DecoKind::Hang,
    }
}

fn list_item(at: usize, item: &org_model::ListItem, indent: Indent, out: &mut Vec<Deco>) {
    let end = item.indent.len() + item.marker.len();
    let bullet = match item.checkbox() {
        Some(c) => Bullet::Check(c),
        None if item.ordered() => Bullet::Number(item.bullet().to_owned()),
        None => Bullet::Item(indent.items.saturating_sub(1)),
    };
    let marker = at..at + end;
    out.push(revealed(
        marker.clone(),
        Widget::Bullet(bullet),
        marker.clone(),
    ));
    out.push(hang(marker.clone()));
    out.push(style(marker, Face::Muted));
}

fn indents(text: &str, at: usize, lines: Range<usize>, limit: usize, out: &mut Vec<Deco>) {
    let mut start = 0;
    for (n, line) in text.split('\n').enumerate() {
        let ws = (line.len() - line.trim_start_matches([' ', '\t']).len()).min(limit);
        if lines.contains(&n) && ws > 0 {
            let r = at + start..at + start + ws;
            out.push(conceal(r.clone(), r.clone(), None));
            out.push(hang(r));
        }
        start += line.len() + 1;
    }
}

pub(crate) fn style(range: Range<usize>, face: Face) -> Deco {
    Deco {
        range,
        kind: DecoKind::Style(face),
    }
}

pub(crate) fn widget(range: Range<usize>, w: Widget) -> Deco {
    Deco {
        range,
        kind: DecoKind::Widget {
            widget: w,
            reveal: None,
        },
    }
}

pub(crate) fn revealed(range: Range<usize>, w: Widget, reveal: Range<usize>) -> Deco {
    Deco {
        range,
        kind: DecoKind::Widget {
            widget: w,
            reveal: Some(reveal),
        },
    }
}

pub(crate) fn parts(line: &str, h: &org_model::Heading) -> org_syntax::HeadingParts {
    org_syntax::heading_parts(line, h.level, |w| h.keyword.as_deref() == Some(w))
}

fn heading(
    text: &str,
    at: usize,
    h: &org_model::Heading,
    todo: &org_syntax::TodoKeywords,
    out: &mut Vec<Deco>,
) {
    let line_end = text.find('\n').unwrap_or(text.len());
    let line = &text[..line_end];
    let p = parts(line, h);
    let i = p.title.start;
    let mut chips = Vec::new();
    if let (Some(r), Some(k)) = (&p.keyword, &h.keyword) {
        chips.push((r.clone(), Widget::Todo(k.clone(), todo.is_done(k))));
    }
    if let (Some(r), Some(c)) = (&p.priority, h.priority) {
        chips.push((r.clone(), Widget::Priority(c)));
    }
    let stars_end = chips.first().map_or(i, |(r, _)| r.start);
    let ends = chips.iter().map(|(r, _)| r.end);
    let starts = chips.iter().skip(1).map(|(r, _)| r.start).chain([i]);
    let gaps: Vec<_> = ends.zip(starts).map(|(a, b)| a..b).collect();
    let prefix = at..at + i;
    let bullet = Widget::Bullet(Bullet::Heading(h.level));
    out.push(revealed(at..at + stars_end, bullet, prefix.clone()));
    for (r, w) in chips {
        out.push(revealed(at + r.start..at + r.end, w, prefix.clone()));
    }
    for g in gaps.into_iter().filter(|g| !g.is_empty()) {
        out.push(conceal(at + g.start..at + g.end, prefix.clone(), None));
    }
    out.push(style(prefix, Face::Muted));
    if let Some(tags) = &p.tags {
        tag_chips(at + tags.start, &h.tags, out);
        out.push(style(at + tags.start..at + tags.end, Face::Muted));
    }
    out.push(style(at + i..at + p.title.end, Face::Heading(h.level)));
}

fn tag_chips(start: usize, tags: &[String], out: &mut Vec<Deco>) {
    let all = start..start + 2 + tags.iter().map(|t| t.len() + 1).sum::<usize>() - 1;
    let mut t = start + 1;
    for (n, tag) in tags.iter().enumerate() {
        let end = t + tag.len() + usize::from(n == tags.len() - 1);
        out.push(revealed(t - 1..end, Widget::Tag(tag.clone()), all.clone()));
        t += tag.len() + 1;
    }
}

fn planning(at: usize, items: &[org_model::PlanningItem], done: bool, out: &mut Vec<Deco>) {
    for item in items {
        let range = at + item.range.start..at + item.range.end;
        let w = Widget::Planning(item.kind, item.stamp.clone(), done);
        out.push(revealed(range.clone(), w, range));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(note: &Note, i: usize) -> Vec<(String, &'static str)> {
        note.decorations(i)
            .into_iter()
            .filter(|d| !matches!(d.kind, DecoKind::Indent(_) | DecoKind::Look(_)))
            .map(|d| {
                let t = note.text()[d.range.clone()].to_owned();
                let k = match d.kind {
                    DecoKind::Style(_) => "style",
                    DecoKind::Conceal { .. } => "conceal",
                    DecoKind::Widget { .. } => "widget",
                    DecoKind::Hang => "hang",
                    DecoKind::Indent(_) => "indent",
                    DecoKind::Look(_) => "look",
                };
                (t, k)
            })
            .collect()
    }

    #[test]
    fn a_heading_its_planning_and_a_setting() {
        let note =
            Note::new("#+author: me\n** TODO [#A] Plan *it* :a:b:\nDEADLINE: <2026-11-28 Sat>\n");
        assert_eq!(
            shown(&note, 0),
            [
                ("#+author: ".into(), "widget"),
                ("#+author: ".into(), "hang"),
                ("#+author: ".into(), "style")
            ]
        );
        let h = shown(&note, 1);
        assert_eq!(h[0], ("** ".into(), "widget"));
        assert_eq!(h[1], ("TODO".into(), "widget"));
        assert_eq!(h[2], ("[#A]".into(), "widget"));
        assert!(h.contains(&(":a".into(), "widget")), "{h:?}");
        assert!(h.contains(&(":b:".into(), "widget")), "{h:?}");
        assert!(h.contains(&("Plan *it*".into(), "style")), "{h:?}");
        assert!(h.contains(&("*".into(), "conceal")), "{h:?}");
        assert_eq!(
            shown(&note, 2),
            [("DEADLINE: <2026-11-28 Sat>".into(), "widget")]
        );
    }

    #[test]
    fn code_shows_its_language_and_hides_its_fences() {
        let note = Note::new("#+begin_src python\nx = 1\n#+end_src\n");
        let d = shown(&note, 0);
        assert_eq!(d[0], ("#+begin_src python".into(), "conceal"));
        assert_eq!(d[1], ("#+end_src".into(), "conceal"));
        assert_eq!(d[2], ("x = 1".into(), "style"));
    }

    fn bullets(note: &Note) -> Vec<(String, Bullet)> {
        let all = (0..note.doc().blocks.len()).flat_map(|i| note.decorations(i));
        all.filter_map(|d| match d.kind {
            DecoKind::Widget {
                widget: Widget::Bullet(b),
                reveal,
            } => {
                assert_eq!(reveal, Some(d.range.clone()), "opens as its own text");
                Some((note.text()[d.range].to_owned(), b))
            }
            _ => None,
        })
        .collect()
    }

    #[test]
    fn a_list_items_indent_and_marker_are_one_bullet_and_hang() {
        let note = Note::new("- a\n  - [X] b\n    more\n3) c\n* H\n");
        assert_eq!(
            bullets(&note),
            [
                ("- ".into(), Bullet::Item(0)),
                ("  - [X] ".into(), Bullet::Check('X')),
                ("3) ".into(), Bullet::Number("3)".into())),
                ("* ".into(), Bullet::Heading(1)),
            ]
        );
        let nested = shown(&note, 1);
        assert!(nested.contains(&("  - [X] ".into(), "hang")), "{nested:?}");
        assert!(nested.contains(&("    ".into(), "conceal")), "{nested:?}");
        assert!(nested.contains(&("    ".into(), "hang")), "{nested:?}");
    }

    #[test]
    fn a_table_in_a_list_item_hides_its_common_indent() {
        let note = Note::new("- a\n  | x |\n  |---|\n");
        let table = shown(&note, 1);
        let hangs = table
            .iter()
            .filter(|(t, k)| *k == "hang" && t == "  ")
            .count();
        assert_eq!(hangs, 2, "{table:?}");
    }

    #[test]
    fn code_in_a_list_item_hides_only_its_common_indent() {
        let note = Note::new("- a\n\n   #+begin_src sh\n   one\n   \ttwo\n   #+end_src\n");
        let code = shown(&note, 1);
        let hidden: Vec<_> = code.iter().filter(|(_, k)| *k == "hang").collect();
        assert_eq!(hidden.len(), 2, "{code:?}");
        assert!(
            hidden.iter().all(|(t, _)| t == "   "),
            "the tab stays: {code:?}"
        );
    }
}
