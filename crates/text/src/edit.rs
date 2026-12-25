use crate::undo::{Group, History};
use crate::{DecoKind, Note};
use org_model::BlockKind;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(at: usize) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Grapheme,
    Word,
    Line,
    Document,
}

pub struct TextEditor {
    pub note: Note,
    pub sel: Selection,
    history: History,
    pub(crate) pair: Option<(usize, char, u64)>,
    pub(crate) typed_delim: Option<(usize, u64)>,
}

impl TextEditor {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            note: Note::new(text),
            sel: Selection::default(),
            history: History::default(),
            pair: None,
            typed_delim: None,
        }
    }

    pub fn text(&self) -> &str {
        self.note.text()
    }

    pub fn widget_at(&self, offset: usize) -> Option<Range<usize>> {
        self.atom_at(offset, offset)
    }

    fn atom_at(&self, offset: usize, from: usize) -> Option<Range<usize>> {
        let i = self.note.block_holding(offset)?;
        self.note
            .decorations(i)
            .into_iter()
            .filter_map(|d| match d.kind {
                DecoKind::Widget { reveal, .. } => {
                    let open = reveal.is_some_and(|e| e.start <= from && from <= e.end);
                    (!open).then_some(d.range)
                }
                _ => None,
            })
            .find(|r| r.start < offset && offset < r.end)
    }

    pub fn step(&self, at: usize, dir: Dir, unit: Unit) -> usize {
        let text = self.text();
        let to = match (unit, dir) {
            (Unit::Document, Dir::Back) => 0,
            (Unit::Document, Dir::Forward) => text.len(),
            (Unit::Line, Dir::Back) => text[..at].rfind('\n').map_or(0, |n| n + 1),
            (Unit::Line, Dir::Forward) => text[at..].find('\n').map_or(text.len(), |n| at + n),
            (Unit::Grapheme, Dir::Back) => text[..at]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i),
            (Unit::Grapheme, Dir::Forward) => text[at..]
                .graphemes(true)
                .next()
                .map_or(at, |g| at + g.len()),
            (Unit::Word, Dir::Back) => {
                let mut to = 0;
                for (i, w) in text[..at].split_word_bound_indices().rev() {
                    to = i;
                    if w.chars().any(char::is_alphanumeric) {
                        break;
                    }
                }
                to
            }
            (Unit::Word, Dir::Forward) => {
                let mut to = text.len();
                for (i, w) in text[at..].split_word_bound_indices() {
                    if w.chars().any(char::is_alphanumeric) {
                        to = at + i + w.len();
                        break;
                    }
                }
                to
            }
        };
        match self.atom_at(to, at) {
            Some(w) if dir == Dir::Back => w.start,
            Some(w) => w.end,
            None => to,
        }
    }

    pub fn move_caret(&mut self, dir: Dir, unit: Unit, extend: bool) {
        let s = self.sel;
        let head = if !extend && !s.is_empty() && unit == Unit::Grapheme {
            match dir {
                Dir::Back => s.range().start,
                Dir::Forward => s.range().end,
            }
        } else {
            self.step(s.head, dir, unit)
        };
        self.set_selection(Selection {
            anchor: if extend { s.anchor } else { head },
            head,
        });
    }

    fn clear_mark_state(&mut self) {
        self.pair = None;
        self.typed_delim = None;
    }

    pub fn set_selection(&mut self, sel: Selection) {
        self.clear_mark_state();
        let len = self.text().len();
        let fit = |o: usize| {
            let o = self.text().floor_char_boundary(o.min(len));
            match self.widget_at(o) {
                Some(w) => w.start,
                None => o,
            }
        };
        self.sel = Selection {
            anchor: fit(sel.anchor),
            head: fit(sel.head),
        };
        self.history.close();
    }

    pub fn break_undo_group(&mut self) {
        self.history.close();
    }

    pub(crate) fn one_step(&mut self, f: impl FnOnce(&mut Self)) {
        let outer = self.history.in_command();
        if !outer {
            self.history.command(true);
        }
        f(self);
        if !outer {
            self.history.command(false);
        }
    }

    pub(crate) fn replace_text(&mut self, range: Range<usize>, with: &str, group: Group) {
        self.clear_mark_state();
        let text = self.note.text();
        if text[range.clone()] == *with {
            self.sel = Selection::caret(range.start + with.len());
            return;
        }
        self.history
            .record(self.note.revision(), text, self.sel, &range, with, group);
        let end = range.start + with.len();
        self.note.replace(range, with);
        self.history.seen(self.note.revision());
        self.sel = Selection::caret(end);
    }

    pub fn type_text(&mut self, s: &str) {
        let group = if s.contains('\n') {
            Group::Other
        } else {
            Group::Typing
        };
        let range = self.typing_range(s);
        let redirected = range != self.sel.range();
        self.replace_text(range, s, group);
        self.note_typed_delim(s, redirected);
    }

    pub fn delete(&mut self, dir: Dir, unit: Unit) {
        if !self.sel.is_empty() {
            let cut = self.sel.range();
            let cut = self.expand_empty_mark(cut.clone()).unwrap_or(cut);
            return self.replace_text(cut, "", Group::Other);
        }
        let at = self.sel.head;
        let special = self.delete_empty_pair(unit)
            || (dir == Dir::Back
                && unit == Unit::Grapheme
                && (self.delete_marker(at) || self.unwrap_fence(at)));
        if special {
            return;
        }
        let Some(cut) = self.cut_for(at, dir, unit) else {
            let to = self.step(at, dir, unit);
            self.set_selection(Selection::caret(to));
            return;
        };
        if cut.range.is_empty() && cut.with.is_empty() {
            return;
        }
        let group = match (cut.around_caret, dir) {
            (true, _) => Group::Other,
            (false, Dir::Back) => Group::Backspace,
            (false, Dir::Forward) => Group::Forward,
        };
        self.replace_text(cut.range, &cut.with, group);
        self.sel = Selection::caret(cut.caret.unwrap_or(self.sel.head));
        self.history.left_at(self.sel.head);
    }

    fn delete_marker(&mut self, at: usize) -> bool {
        let Some(i) = self.note.block_holding(at) else {
            return false;
        };
        let Some((block, lines)) = self.note.block(i) else {
            return false;
        };
        match &block.kind {
            BlockKind::ListItem(item) => {
                let marker = lines.start + item.indent.len()
                    ..lines.start + item.indent.len() + item.marker.len();
                if at != marker.end {
                    return false;
                }
                self.replace_text(marker.clone(), "", Group::Other);
                self.sel = Selection::caret(marker.start);
                true
            }
            BlockKind::Heading(h) => {
                let line = &self.text()[lines.clone()];
                let prefix = h.level + usize::from(line[h.level..].starts_with(' '));
                if at != lines.start + prefix {
                    return false;
                }
                let remove = if h.level > 1 {
                    lines.start..lines.start + 1
                } else {
                    lines.start..lines.start + prefix
                };
                let n = remove.len();
                self.replace_text(remove, "", Group::Other);
                self.sel = Selection::caret(at - n);
                true
            }
            _ => false,
        }
    }

    pub fn enter(&mut self) {
        if self.enter_in_heading() {
            return;
        }
        let at = self.sel.range().start;
        let i = self.note.block_holding(at);
        let line_start = self.text()[..at].rfind('\n').map_or(0, |n| n + 1);
        let line_end = self.step(at, Dir::Forward, Unit::Line);
        let kind = i
            .and_then(|i| self.note.block(i))
            .map(|(b, _)| b.kind.clone());
        let insert = match kind {
            Some(BlockKind::ListItem(item)) => {
                let empty = self.text()[line_start..line_end].trim() == item.marker.trim();
                if empty && self.sel.is_empty() {
                    self.replace_text(line_start..line_end, "", Group::Other);
                    return;
                }
                let text = i.and_then(|i| self.note.inline_source(i));
                if self.sel.is_empty() && text.is_some_and(|t| at < t.start) {
                    self.edit(line_start..line_start, "\n");
                    return;
                }
                let next = next_marker(&item.marker);
                format!("\n{}{next}", item.indent)
            }
            Some(BlockKind::Verbatim(_)) => {
                let indent: String = self.text()[line_start..at]
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .collect();
                format!("\n{indent}")
            }
            _ => "\n".into(),
        };
        self.replace_text(self.sel.range(), &insert, Group::Other);
    }

    pub fn undo(&mut self) -> bool {
        if !self.history.fits(self.note.revision()) {
            return false;
        }
        let Some(step) = self.history.undo(self.sel) else {
            return false;
        };
        for e in step.edits.iter().rev() {
            self.note.replace(e.after(), &e.old);
        }
        self.sel = step.before;
        self.clear_mark_state();
        self.history.seen(self.note.revision());
        true
    }

    pub fn redo(&mut self) -> bool {
        if !self.history.fits(self.note.revision()) {
            return false;
        }
        let Some(step) = self.history.redo(self.sel) else {
            return false;
        };
        for e in &step.edits {
            self.note.replace(e.before(), &e.new);
        }
        self.sel = step.after;
        self.clear_mark_state();
        self.history.seen(self.note.revision());
        true
    }

    pub fn undo_steps(&self) -> usize {
        self.history.steps()
    }
}

fn next_marker(marker: &str) -> String {
    let bullet = marker.split_whitespace().next().unwrap_or("-");
    let next = match bullet.strip_suffix(['.', ')']) {
        Some(n) => match n.parse::<u64>() {
            Ok(n) => format!("{}{}", n + 1, &bullet[bullet.len() - 1..]),
            Err(_) => bullet.to_owned(),
        },
        None => bullet.to_owned(),
    };
    let checkbox = marker.contains("[ ]")
        || marker.contains("[X]")
        || marker.contains("[x]")
        || marker.contains("[-]");
    if checkbox {
        format!("{next} [ ] ")
    } else {
        format!("{next} ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(e: &TextEditor, needle: &str) -> usize {
        e.text().find(needle).expect("in the text")
    }

    #[test]
    fn arrows_step_over_widgets_and_through_everything() {
        let mut e = TextEditor::new("* TODO Plan [1/2] :a:\nDEADLINE: <2026-11-28 Sat>\nText\n");
        let mut stops = vec![0];
        e.set_selection(Selection::caret(0));
        while e.sel.head < e.text().len() {
            e.move_caret(Dir::Forward, Unit::Grapheme, false);
            stops.push(e.sel.head);
        }
        assert!(stops.iter().all(|&o| e.widget_at(o).is_none()));
        let todo = at(&e, "TODO");
        assert!(
            (todo..=todo + 4).all(|o| stops.contains(&o)),
            "a heading's prefix is text where the caret is"
        );
        let cookie = at(&e, "[1/2]");
        assert!(stops.contains(&cookie) && !stops.contains(&(cookie + 2)));
        let dl = at(&e, "DEADLINE");
        assert!(
            (dl..dl + 26).all(|o| stops.contains(&o)),
            "a planning item opens as its text"
        );
    }

    #[test]
    fn backspace_takes_widgets_and_markers_whole() {
        let mut e = TextEditor::new("Meet <2026-11-28 Sat> now\n");
        let after = at(&e, ">") + 1;
        e.set_selection(Selection::caret(after));
        e.delete(Dir::Back, Unit::Grapheme);
        assert_eq!(e.text(), "Meet  now\n", "a date goes whole");
        let mut e = TextEditor::new("** Plan\n- item\n");
        e.set_selection(Selection::caret(3));
        e.delete(Dir::Back, Unit::Grapheme);
        assert_eq!(e.text(), "* Plan\n- item\n", "one star");
        e.delete(Dir::Back, Unit::Grapheme);
        assert_eq!(e.text(), "Plan\n- item\n", "the last star and its space");
        let item = at(&e, "item");
        e.set_selection(Selection::caret(item));
        e.delete(Dir::Back, Unit::Grapheme);
        assert_eq!(e.text(), "Plan\nitem\n", "the marker");
    }

    #[test]
    fn enter_continues_lists_and_leaves_them() {
        let mut e = TextEditor::new("- [ ] milk\n");
        e.set_selection(Selection::caret(10));
        e.enter();
        e.type_text("eggs");
        assert_eq!(e.text(), "- [ ] milk\n- [ ] eggs\n");
        e.enter();
        e.enter();
        e.type_text("Done.");
        assert_eq!(e.text(), "- [ ] milk\n- [ ] eggs\nDone.\n");
        let mut e = TextEditor::new("3. c\n");
        e.set_selection(Selection::caret(4));
        e.enter();
        assert_eq!(e.text(), "3. c\n4. \n");
    }

    #[test]
    fn enter_in_paragraphs_and_blank_lines_inserts_one_newline() {
        let mut e = TextEditor::new("Hello\n");
        e.set_selection(Selection::caret(5));
        e.enter();
        assert_eq!(e.text(), "Hello\n\n");
        e.type_text("World");
        assert_eq!(e.text(), "Hello\nWorld\n");
        e.enter();
        e.enter();
        e.type_text("Next");
        assert_eq!(e.text(), "Hello\nWorld\n\nNext\n");

        let mut e = TextEditor::new("- item\n\n");
        e.set_selection(Selection::caret(7));
        e.enter();
        assert_eq!(
            e.text(),
            "- item\n\n\n",
            "blank line after list stays plain"
        );
    }
}
