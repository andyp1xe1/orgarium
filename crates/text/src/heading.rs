use crate::edit::{Selection, TextEditor};
use crate::undo::Group;
use org_model::{BlockKind, Moment, PlanningKind, Priority, Timestamp, When};
use org_syntax::{HeadingParts, TodoKeywords};
use std::ops::Range;

pub(crate) struct Line {
    pub(crate) at: usize,
    pub(crate) end: usize,
    pub(crate) parts: HeadingParts,
}

impl Line {
    fn range(&self, r: Range<usize>) -> Range<usize> {
        self.at + r.start..self.at + r.end
    }

    fn after_keyword(&self) -> usize {
        self.parts
            .priority
            .as_ref()
            .map_or(self.parts.title.start, |p| p.start)
    }
}

impl TextEditor {
    pub(crate) fn heading_line(&self, h: usize) -> Option<Line> {
        let (block, lines) = self.note.block(h)?;
        let BlockKind::Heading(head) = &block.kind else {
            return None;
        };
        let line = &self.text()[lines.clone()];
        let line = line.split('\n').next().unwrap_or(line);
        Some(Line {
            at: lines.start,
            end: lines.start + line.strip_suffix('\r').unwrap_or(line).len(),
            parts: crate::deco::parts(line, head),
        })
    }

    /// As `org-todo`: done adds `CLOSED:`; none, or open from none or done, removes it.
    pub fn set_todo(&mut self, h: usize, keyword: Option<&str>, now: Moment) {
        self.one_step(|e| {
            e.keeping_tags(h, |e| e.write_todo(h, keyword, now));
            e.update_todo_cookies(h);
        });
        self.keep_caret();
    }

    fn write_todo(&mut self, h: usize, keyword: Option<&str>, now: Moment) {
        let Some(l) = self.heading_line(h) else {
            return;
        };
        let words = TodoKeywords::of(self.note.doc());
        let current = l
            .parts
            .keyword
            .clone()
            .map(|r| self.text()[l.range(r)].to_owned());
        let was_done = current.as_deref().is_some_and(|k| words.is_done(k));
        let now_done = keyword.is_some_and(|k| words.is_done(k));
        if now_done
            && !was_done
            && let Some(done) = keyword
            && self.repeat_heading(h, current.as_deref(), done, now)
        {
            return;
        }
        let open = |k: Option<&str>| k.is_some_and(|k| words.open.iter().any(|o| o == k));
        let reopened = keyword.is_none() || (open(keyword) && !open(current.as_deref()));
        self.write_keyword(h, keyword);
        if now_done && !was_done {
            let stamp = Timestamp {
                active: false,
                when: When::At(now),
                repeater: None,
                warning: None,
            };
            self.set_planning(h, PlanningKind::Closed, Some(stamp));
        } else if reopened {
            self.set_planning(h, PlanningKind::Closed, None);
        }
    }

    pub(crate) fn write_keyword(&mut self, h: usize, keyword: Option<&str>) {
        let Some(l) = self.heading_line(h) else {
            return;
        };
        if l.parts.keyword.clone().map(|r| &self.text()[l.range(r)]) == keyword {
            return;
        }
        match (l.parts.keyword.clone(), keyword) {
            (Some(r), Some(k)) => self.edit(l.range(r), k),
            (Some(r), None) => self.edit(l.at + r.start..l.at + l.after_keyword(), ""),
            (None, Some(k)) => {
                let at = l.at + l.after_keyword();
                self.edit(at..at, &format!("{k} "));
            }
            (None, None) => {}
        }
    }

    pub fn set_priority(&mut self, h: usize, p: Option<Priority>) {
        self.one_step(|e| e.keeping_tags(h, |e| e.write_priority(h, p)));
        self.keep_caret();
    }

    fn write_priority(&mut self, h: usize, p: Option<Priority>) {
        let Some(l) = self.heading_line(h) else {
            return;
        };
        let title = l.parts.title.clone();
        match (l.parts.priority.clone(), p) {
            (Some(r), Some(p)) => self.edit(l.range(r), &format!("[#{p}]")),
            (Some(r), None) => self.edit(l.at + r.start..l.at + title.start, ""),
            (None, Some(p)) => {
                let follows = !title.is_empty() || l.parts.tags.is_some();
                let at = l.at + title.start;
                self.edit(at..at, &format!("[#{p}]{}", if follows { " " } else { "" }));
            }
            (None, None) => {}
        }
    }

    pub fn set_tags(&mut self, h: usize, tags: &[String]) {
        let Some(l) = self.heading_line(h) else {
            return;
        };
        let text = match tags.is_empty() {
            true => String::new(),
            false => format!(":{}:", tags.join(":")),
        };
        match (l.parts.tags.clone(), text.is_empty()) {
            (Some(t), false) => self.edit(l.range(t), &text),
            (Some(t), true) => self.edit(l.at + l.parts.title.end..l.at + t.end, ""),
            (None, false) => {
                let start = (l.at + l.parts.tail).min(l.end);
                let spaced = self.text()[..start].ends_with([' ', '\t']);
                self.edit(
                    start..l.end,
                    &format!("{}{text}", if spaced { "" } else { " " }),
                );
            }
            (None, true) => {}
        }
        self.keep_caret();
    }
}

impl TextEditor {
    pub(crate) fn keeping_tags(&mut self, h: usize, f: impl FnOnce(&mut Self)) {
        let column = self.tags_end(h);
        f(self);
        let (Some(was), Some(now)) = (column, self.tags_end(h)) else {
            return;
        };
        let Some((line, gap)) = self.heading_line(h).and_then(|l| {
            let at = l.at + l.parts.tags?.start;
            let before = &self.text()[l.at..at];
            Some((l.at, l.at + before.trim_end_matches([' ', '\t']).len()..at))
        }) else {
            return;
        };
        let text = self.text();
        if now == was {
            return;
        }
        if text[gap.clone()].contains('\t') {
            let from = org_syntax::width(&text[line..gap.start]);
            let width = now - org_syntax::width(&text[line..gap.end]);
            let spaces = (was.saturating_sub(width)).saturating_sub(from).max(1);
            self.edit(gap, &" ".repeat(spaces));
        } else if now > was {
            let cut = (now - was).min(gap.len().saturating_sub(1));
            self.edit(gap.end - cut..gap.end, "");
        } else if now < was {
            self.edit(gap.end..gap.end, &" ".repeat(was - now));
        }
    }

    /// As `org-return` in a heading.
    pub(crate) fn enter_in_heading(&mut self) -> bool {
        let sel = self.sel.range();
        let Some(h) = self.note.block_holding(sel.start) else {
            return false;
        };
        let Some(l) = self.heading_line(h) else {
            return false;
        };
        let title = l.range(l.parts.title.clone());
        let splits = title.start <= sel.start && sel.end <= title.end;
        if !splits && (sel.start == l.at || !sel.is_empty()) {
            return false;
        }
        let below = match splits {
            true => self.text()[sel.end..title.end].trim_start_matches([' ', '\t']),
            false => "",
        };
        let below = format!("\n{below}");
        self.one_step(|e| {
            if splits {
                e.keeping_tags(h, |e| e.edit(sel.start..title.end, ""));
            }
            let end = e.heading_line(h).map_or(l.end, |l| l.end);
            e.replace_text(end..end, &below, Group::Other);
            e.sel = Selection::caret(end + 1);
        });
        true
    }

    fn tags_end(&self, h: usize) -> Option<usize> {
        let l = self.heading_line(h)?;
        let t = l.parts.tags?;
        Some(org_syntax::width(&self.text()[l.at..l.at + t.end]))
    }

    pub fn heading_at_caret(&self) -> Option<usize> {
        self.heading_of(self.note.block_at_or_before(self.sel.head)?)
    }

    /// As `org-todo` with `right` or `left`.
    pub fn cycle_todo(&mut self, h: usize, forward: bool, now: Moment) {
        let Some(l) = self.heading_line(h) else {
            return;
        };
        let current = l
            .parts
            .keyword
            .clone()
            .map(|r| self.text()[l.range(r)].to_owned());
        let next = TodoKeywords::of(self.note.doc()).next(current.as_deref(), forward);
        self.set_todo(h, next.as_deref(), now);
    }

    /// As `org-priority-up` and `-down`.
    pub fn shift_priority(&mut self, h: usize, up: bool, again: bool) -> bool {
        let Some(BlockKind::Heading(head)) = self.note.doc().blocks.get(h).map(|b| &b.kind) else {
            return false;
        };
        let range = org_syntax::priorities(self.note.doc());
        let current = head.priority;
        let next = match (current, again, up) {
            (Some(p), _, true) => p.0.checked_sub(1),
            (Some(p), _, false) => p.0.checked_add(1),
            (None, true, true) => Some(range.lowest.0),
            (None, true, false) => Some(range.highest.0),
            (None, false, _) => Some(range.default.0),
        };
        let next = next.map(Priority).filter(|p| range.allow(*p));
        if next.is_none() && current.is_none() {
            return false;
        }
        self.set_priority(h, next);
        true
    }

    pub fn tags_caret(&self, h: usize) -> Option<usize> {
        let l = self.heading_line(h)?;
        Some(match l.parts.tags {
            Some(t) => l.at + t.end - 1,
            None => l.end,
        })
    }
}
