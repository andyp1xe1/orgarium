use crate::Selection;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Typing,
    Backspace,
    Forward,
    Other,
}

#[derive(Clone, Copy, Debug)]
struct Run {
    group: Group,
    at: usize,
    after_space: bool,
}

#[derive(Debug)]
pub(crate) struct Edit {
    pub at: usize,
    pub old: String,
    pub new: String,
}

impl Edit {
    pub fn after(&self) -> Range<usize> {
        self.at..self.at + self.new.len()
    }

    pub fn before(&self) -> Range<usize> {
        self.at..self.at + self.old.len()
    }

    fn absorb(&mut self, next: &Edit) -> bool {
        let end = self.at + self.new.len();
        if next.old.is_empty() && next.at == end {
            self.new.push_str(&next.new);
        } else if next.new.is_empty() && next.at + next.old.len() == end && self.new.is_empty() {
            self.old.insert_str(0, &next.old);
            self.at = next.at;
        } else if next.new.is_empty() && next.at == end && self.new.is_empty() {
            self.old.push_str(&next.old);
        } else {
            return false;
        }
        true
    }
}

#[derive(Debug)]
pub(crate) struct Step {
    pub edits: Vec<Edit>,
    pub before: Selection,
    pub after: Selection,
}

#[derive(Default)]
pub(crate) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    run: Option<Run>,
    command: Option<bool>,
    revision: u64,
}

impl History {
    pub fn record(
        &mut self,
        revision: u64,
        text: &str,
        sel: Selection,
        range: &Range<usize>,
        with: &str,
        group: Group,
    ) {
        if revision != self.revision {
            self.forget();
        }
        let open = match self.command.as_mut() {
            Some(opened) => !std::mem::replace(opened, true),
            None => !self.continues(sel.head, range, with, group),
        };
        if open || self.undo.is_empty() {
            self.undo.push(Step {
                edits: Vec::new(),
                before: sel,
                after: sel,
            });
        }
        self.redo.clear();
        self.run = match group {
            _ if self.command.is_some() => None,
            Group::Typing if !with.contains('\n') => Some(Run {
                group,
                at: range.start + with.len(),
                after_space: with.ends_with(char::is_whitespace),
            }),
            Group::Backspace | Group::Forward => Some(Run {
                group,
                at: range.start,
                after_space: false,
            }),
            _ => None,
        };
        let edit = Edit {
            at: range.start,
            old: text[range.clone()].to_owned(),
            new: with.to_owned(),
        };
        let edits = &mut self.undo.last_mut().expect("a step").edits;
        if !edits.last_mut().is_some_and(|last| last.absorb(&edit)) {
            edits.push(edit);
        }
    }

    fn continues(&self, caret: usize, range: &Range<usize>, with: &str, group: Group) -> bool {
        let Some(run) = self.run.filter(|r| r.group == group) else {
            return false;
        };
        match group {
            Group::Typing => {
                let new_word = run.after_space && with.starts_with(char::is_alphanumeric);
                range.is_empty() && range.start == run.at && !new_word
            }
            Group::Backspace | Group::Forward => caret == run.at,
            Group::Other => false,
        }
    }

    pub fn left_at(&mut self, caret: usize) {
        if let Some(run) = &mut self.run {
            run.at = caret;
        }
    }

    pub fn close(&mut self) {
        self.run = None;
    }

    pub fn command(&mut self, open: bool) {
        self.run = None;
        self.command = open.then_some(false);
    }

    pub fn in_command(&self) -> bool {
        self.command.is_some()
    }

    pub fn undo(&mut self, sel: Selection) -> Option<&Step> {
        let mut step = self.undo.pop()?;
        step.after = sel;
        self.redo.push(step);
        self.run = None;
        self.redo.last()
    }

    pub fn redo(&mut self, sel: Selection) -> Option<&Step> {
        let mut step = self.redo.pop()?;
        step.before = sel;
        self.undo.push(step);
        self.run = None;
        self.undo.last()
    }

    pub fn steps(&self) -> usize {
        self.undo.len()
    }

    pub fn seen(&mut self, revision: u64) {
        self.revision = revision;
    }

    pub fn fits(&self, revision: u64) -> bool {
        revision == self.revision
    }

    fn forget(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.run = None;
    }
}
