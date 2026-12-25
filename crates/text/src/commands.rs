use crate::edit::{Selection, TextEditor};
use crate::undo::Group;
use org_model::{Block, BlockKind, PlanningItem, PlanningKind, Timestamp};
use std::ops::Range;

impl TextEditor {
    pub fn apply_edits(&mut self, edits: &[(Range<usize>, String)]) {
        if edits.is_empty() {
            return;
        }
        let remap = |pos: usize| -> usize {
            let mut shift: isize = 0;
            for (r, rep) in edits {
                if pos <= r.start {
                    break;
                } else if pos <= r.end {
                    return ((r.start as isize) + shift + (rep.len() as isize)).max(0) as usize;
                }
                shift += rep.len() as isize - (r.end - r.start) as isize;
            }
            ((pos as isize) + shift).max(0) as usize
        };
        let (anchor, head) = (remap(self.sel.anchor), remap(self.sel.head));
        self.one_step(|ed| {
            for (r, rep) in edits.iter().rev() {
                ed.replace_text(r.clone(), rep, Group::Other);
            }
        });
        let len = self.note.text().len();
        self.sel = Selection {
            anchor: self.note.text().floor_char_boundary(anchor.min(len)),
            head: self.note.text().floor_char_boundary(head.min(len)),
        };
    }

    pub fn heading_of(&self, i: usize) -> Option<usize> {
        (0..=i).rev().find(|&j| {
            matches!(
                self.note.doc().blocks.get(j).map(|b| &b.kind),
                Some(BlockKind::Heading(_))
            )
        })
    }

    pub fn set_planning(&mut self, h: usize, kind: PlanningKind, stamp: Option<Timestamp>) {
        self.one_step(|e| e.write_planning(h, kind, stamp));
    }

    fn write_planning(&mut self, h: usize, kind: PlanningKind, stamp: Option<Timestamp>) {
        let line = match self.note.block(h + 1) {
            Some((b, r)) => match &b.kind {
                BlockKind::Planning(p) => Some((p.items.clone(), r)),
                _ => None,
            },
            None => None,
        };
        let new = |s: &Timestamp| format!("{} {}", keyword(kind), org_syntax::write_timestamp(s));
        let (items, line) = match (line, &stamp) {
            (Some(found), _) => found,
            (None, Some(s)) => {
                let (_, r) = self.note.block(h).expect("heading");
                return self.edit(r.end..r.end, &format!("\n{}", new(s)));
            }
            (None, None) => return,
        };
        let start = line.start;
        match (items.iter().position(|it| it.kind == kind), stamp) {
            (old, Some(s)) => {
                let item = new(&s);
                let front = start + items[0].range.start;
                let old = old.map(|n| start + items[n].range.start);
                let moved = |o: usize| {
                    let (r, _) = self.date_at(o)?;
                    let within = if o == r.end {
                        item.len()
                    } else {
                        item.floor_char_boundary(o - r.start)
                    };
                    (Some(r.start) == old && o < line.end).then_some(front + within)
                };
                let (anchor, head) = (moved(self.sel.anchor), moved(self.sel.head));
                let edits = put_first(self.text(), line, &items, kind, item);
                self.edit_many(edits);
                self.sel.anchor = anchor.unwrap_or(self.sel.anchor);
                self.sel.head = head.unwrap_or(self.sel.head);
            }
            (Some(_), None) if items.len() == 1 => {
                self.edit(start - 1..line.end, "");
            }
            (Some(n), None) if n + 1 < items.len() => self.edit(
                start + items[n].range.start..start + items[n + 1].range.start,
                "",
            ),
            (Some(n), None) => self.edit(
                start + items[n - 1].range.end..start + items[n].range.end,
                "",
            ),
            (None, None) => {}
        }
    }

    pub fn retag_planning(
        &mut self,
        h: usize,
        from: PlanningKind,
        to: PlanningKind,
        stamp: &Timestamp,
    ) {
        let found = self.note.block(h + 1).and_then(|(b, r)| match &b.kind {
            BlockKind::Planning(p) => p
                .items
                .iter()
                .find(|it| it.kind == from)
                .map(|it| r.start + it.range.start..r.start + it.range.end),
            _ => None,
        });
        let text = format!("{} {}", keyword(to), org_syntax::write_timestamp(stamp));
        match found {
            Some(range) => self.edit(range, &text),
            None => self.set_planning(h, to, Some(stamp.clone())),
        }
    }

    pub fn set_date(&mut self, range: Range<usize>, stamp: Option<&Timestamp>) {
        let text = stamp.map(org_syntax::write_timestamp).unwrap_or_default();
        self.edit(range, &text);
    }

    pub fn toggle_mark(&mut self, delimiter: char) {
        let r = self.sel.range();
        let d = delimiter.len_utf8();
        let revision = self.note.revision();
        if let Some((at, _, _)) = (self.pair.take())
            .filter(|&(at, c, rev)| c == delimiter && rev == revision && r == (at + d..at + d))
        {
            self.edit(at..at + 2 * d, "");
            self.sel = Selection::caret(at);
            return;
        }
        let text = self.text();
        if delimiter == '*' && r.is_empty() && heading_stars(text, r.start) {
            self.keep_caret();
            return;
        }
        let wrapped = r.start >= d
            && text[..r.start].ends_with(delimiter)
            && text[r.end..].starts_with(delimiter);
        if wrapped && !r.is_empty() {
            let inner = text[r.clone()].to_owned();
            self.edit(r.start - d..r.end + d, &inner);
            self.sel = Selection {
                anchor: r.start - d,
                head: r.end - d,
            };
            return;
        }
        let inner = text[r.clone()].to_owned();
        let s = format!("{delimiter}{inner}{delimiter}");
        self.edit(r.clone(), &s);
        self.sel = Selection {
            anchor: r.start + d,
            head: r.start + d + inner.len(),
        };
        if r.is_empty() {
            self.pair = Some((r.start, delimiter, self.note.revision()));
        }
    }

    pub fn indent_items(&mut self, outdent: bool) -> bool {
        let mut done = false;
        self.one_step(|e| done = e.indent_lines(outdent));
        done
    }

    pub(crate) fn unwrap_fence(&mut self, at: usize) -> bool {
        let Some(i) = self.note.block_holding(at) else {
            return false;
        };
        let blocks = &self.note.doc().blocks;
        let Some(b) = i.checked_sub(1) else {
            return false;
        };
        let (
            Some((_, first)),
            Some((
                Block {
                    kind: BlockKind::Begin(_),
                    ..
                },
                open,
            )),
        ) = (self.note.block(i), self.note.block(b))
        else {
            return false;
        };
        if first.start != at || open.end + 1 != at {
            return false;
        }
        let mut depth = 0usize;
        let close = (i..blocks.len()).find(|&j| match blocks[j].kind {
            BlockKind::Begin(_) => {
                depth += 1;
                false
            }
            BlockKind::End(_) if depth == 0 => true,
            BlockKind::End(_) => {
                depth -= 1;
                false
            }
            _ => false,
        });
        let Some((_, close)) = close.and_then(|j| self.note.block(j)) else {
            return false;
        };
        let line_end = (close.end + 1).min(self.text().len());
        self.one_step(|e| {
            e.edit(close.start..line_end, "");
            e.edit(open.start..at, "");
        });
        self.sel = Selection::caret(open.start);
        true
    }

    pub(crate) fn edit(&mut self, range: Range<usize>, with: &str) {
        self.edit_many(vec![(range, with.to_owned())]);
    }

    pub(crate) fn edit_many(&mut self, mut edits: Vec<(Range<usize>, String)>) {
        edits.sort_by_key(|(r, _)| r.start);
        let (Some(first), Some(last)) = (edits.first(), edits.last()) else {
            return;
        };
        let span = first.0.start..last.0.end;
        let mut text = String::new();
        let mut at = span.start;
        for (r, with) in &edits {
            text.push_str(&self.text()[at..r.start]);
            text.push_str(with);
            at = r.end;
        }
        let sel = self.sel;
        self.replace_text(span, &text, Group::Other);
        let follow = |o: usize| {
            let mut delta = 0isize;
            for (r, with) in &edits {
                if o >= r.end {
                    delta += with.len() as isize - r.len() as isize;
                } else {
                    return o.min(r.start).saturating_add_signed(delta);
                }
            }
            o.saturating_add_signed(delta)
        };
        self.sel = Selection {
            anchor: follow(sel.anchor),
            head: follow(sel.head),
        };
    }

    pub(crate) fn keep_caret(&mut self) {
        let s = self.sel;
        self.set_selection(s);
    }
}

fn keyword(kind: PlanningKind) -> &'static str {
    match kind {
        PlanningKind::Scheduled => "SCHEDULED:",
        PlanningKind::Deadline => "DEADLINE:",
        PlanningKind::Closed => "CLOSED:",
    }
}

/// As `org-add-planning-info`.
fn put_first(
    text: &str,
    line: Range<usize>,
    items: &[PlanningItem],
    kind: PlanningKind,
    new: String,
) -> Vec<(Range<usize>, String)> {
    let end = line.start + text[line.clone()].trim_end_matches('\r').len();
    let start_of = |n: usize| (items.get(n)).map_or(end, |it| line.start + it.range.start);
    let first = |k: PlanningKind| items.iter().position(|it| it.kind == k);
    let gone = [first(kind), first(PlanningKind::Closed)];
    let kept: Vec<usize> = (0..items.len())
        .filter(|n| !gone.contains(&Some(*n)))
        .collect();
    let Some((&next, &last)) = kept.first().zip(kept.last()) else {
        return vec![(start_of(0)..end, new)];
    };
    let mut edits = vec![(start_of(0)..start_of(next), format!("{new} "))];
    edits.extend(
        kept.windows(2)
            .map(|pair| (start_of(pair[0] + 1)..start_of(pair[1]), String::new())),
    );
    let before = text[..start_of(last + 1)].trim_end_matches([' ', '\t']);
    edits.push((before.len()..end, String::new()));
    edits
}

fn heading_stars(text: &str, at: usize) -> bool {
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
    text[start..at].chars().all(|c| c == '*')
        && text[at..end].trim_start_matches('*').starts_with(' ')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Dir, Unit};
    use chrono::NaiveDate;
    use org_model::Moment;

    fn now() -> Moment {
        Moment {
            date: NaiveDate::from_ymd_opt(2026, 11, 27).unwrap(),
            time: chrono::NaiveTime::from_hms_opt(10, 5, 0),
            until: None,
        }
    }

    #[test]
    fn state_priority_and_tags_change_only_their_text() {
        let mut e = TextEditor::new("* Plan            :x:\nBody\n");
        e.set_todo(0, Some("TODO"), now());
        assert_eq!(
            e.text(),
            "* TODO Plan       :x:\nBody\n",
            "the tags keep their column"
        );
        e.set_priority(0, Some(org_model::Priority(b'A')));
        assert_eq!(e.text(), "* TODO [#A] Plan  :x:\nBody\n");
        e.set_tags(0, &["x".into(), "y".into()]);
        assert_eq!(e.text(), "* TODO [#A] Plan  :x:y:\nBody\n");
        e.set_todo(0, Some("DONE"), now());
        assert_eq!(
            e.text(),
            "* DONE [#A] Plan  :x:y:\nCLOSED: [2026-11-27 Fri 10:05]\nBody\n"
        );
        e.set_todo(0, None, now());
        assert_eq!(e.text(), "* [#A] Plan       :x:y:\nBody\n");
        e.set_priority(0, None);
        e.set_tags(0, &[]);
        assert_eq!(e.text(), "* Plan\nBody\n");
        let mut e = TextEditor::new("* Plan :x:\n");
        e.set_todo(0, Some("TODO"), now());
        assert_eq!(e.text(), "* TODO Plan :x:\n", "one space always stays");
    }

    #[test]
    fn a_retag_changes_one_item_in_place_as_one_edit() {
        use PlanningKind::{Closed, Deadline, Scheduled};
        let cases = [
            (
                "* Lab\nDEADLINE: <2026-11-28 Sat> SCHEDULED: <2026-11-20 Fri>\n",
                (Deadline, Closed, "[2026-11-29 Sun]"),
                "* Lab\nCLOSED: [2026-11-29 Sun] SCHEDULED: <2026-11-20 Fri>\n",
            ),
            (
                "* a\nSCHEDULED: <2026-11-20 Fri> CLOSED: [2026-11-01 Sun 10:00]\n",
                (Scheduled, Deadline, "<2026-11-21 Sat>"),
                "* a\nDEADLINE: <2026-11-21 Sat> CLOSED: [2026-11-01 Sun 10:00]\n",
            ),
        ];
        for (before, (from, to, date), after) in cases {
            let mut e = TextEditor::new(before);
            let d = org_syntax::parse_timestamp(date).unwrap().0;
            e.retag_planning(0, from, to, &d);
            assert_eq!(e.text(), after);
            e.undo();
            assert_eq!(e.text(), before);
        }
    }

    #[test]
    fn a_mark_at_the_caret_toggles_and_heading_stars_stay() {
        let mut e = TextEditor::new("Say \n** Two\n");
        e.set_selection(Selection::caret(4));
        e.toggle_mark('*');
        assert_eq!(e.text(), "Say **\n** Two\n");
        e.toggle_mark('*');
        assert_eq!(e.text(), "Say \n** Two\n");
        assert_eq!(e.sel, Selection::caret(4));
        e.set_selection(Selection::caret(6));
        e.toggle_mark('*');
        assert_eq!(e.text(), "Say \n** Two\n", "between a heading's stars");
        e.set_selection(Selection::caret(5));
        e.toggle_mark('/');
        e.toggle_mark('/');
        assert_eq!(e.text(), "Say \n** Two\n", "any other mark toggles there");
        let mut e = TextEditor::new("ab/\n");
        e.set_selection(Selection::caret(3));
        e.toggle_mark('/');
        e.toggle_mark('/');
        assert_eq!(
            e.text(),
            "ab/\n",
            "after a delimiter, exactly the pair made"
        );
        e.toggle_mark('/');
        e.set_selection(Selection::caret(0));
        e.set_selection(Selection::caret(4));
        e.toggle_mark('/');
        assert_eq!(e.text(), "ab/////\n", "only right after the pair is made");
        let mut e = TextEditor::new("one two three\n");
        e.delete(Dir::Forward, Unit::Word);
        e.toggle_mark('*');
        assert_eq!(e.text(), " two three\n", "no stars before a space");
        e.delete(Dir::Forward, Unit::Word);
        assert_eq!(e.undo_steps(), 2, "the key ends the run of deletes");
        e.undo();
        assert_eq!(e.text(), " two three\n");
    }

    #[test]
    fn emphasis_checkboxes_and_indent() {
        let mut e = TextEditor::new("Make it bold\n- [ ] a\n- b\n");
        e.set_selection(Selection {
            anchor: 8,
            head: 12,
        });
        e.toggle_mark('*');
        assert_eq!(e.text(), "Make it *bold*\n- [ ] a\n- b\n");
        e.toggle_mark('*');
        assert_eq!(e.text(), "Make it bold\n- [ ] a\n- b\n");
        e.toggle_checkbox(1);
        assert_eq!(e.text(), "Make it bold\n- [X] a\n- b\n");
        let b = e.text().find("- b").unwrap() + 2;
        e.set_selection(Selection::caret(b));
        assert!(e.indent_items(false));
        assert_eq!(e.text(), "Make it bold\n- [X] a\n  - b\n");
        assert!(e.indent_items(true));
        assert_eq!(e.text(), "Make it bold\n- [X] a\n- b\n");
    }
}
