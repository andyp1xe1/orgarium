use crate::Edit;
use org_model::Moment;
use org_text::{Note, Selection, TextEditor};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NextTodo,
    ToggleCheckbox,
    Demote,
    Promote,
}

impl Action {
    pub const ALL: [Action; 4] = [
        Action::NextTodo,
        Action::ToggleCheckbox,
        Action::Demote,
        Action::Promote,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Action::NextTodo => "org.nextTodo",
            Action::ToggleCheckbox => "org.toggleCheckbox",
            Action::Demote => "org.demoteSubtree",
            Action::Promote => "org.promoteSubtree",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Action::NextTodo => "Next TODO state",
            Action::ToggleCheckbox => "Toggle checkbox",
            Action::Demote => "Demote subtree",
            Action::Promote => "Promote subtree",
        }
    }

    pub fn named(name: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.name() == name)
    }
}

pub fn actions(note: &Note, at: usize, now: Moment) -> Vec<(Action, Edit)> {
    Action::ALL
        .into_iter()
        .filter_map(|a| act(note, at, a, now).map(|e| (a, e)))
        .collect()
}

pub fn act(note: &Note, at: usize, action: Action, now: Moment) -> Option<Edit> {
    let mut ed = TextEditor::new(note.text());
    ed.set_selection(Selection::caret(at));
    let heading = ed.heading_at_caret();
    match (action, heading) {
        (Action::NextTodo, Some(h)) => ed.cycle_todo(h, true, now),
        (Action::ToggleCheckbox, _) => _ = ed.toggle_checkbox_at_caret(),
        (Action::Demote, Some(h)) => _ = ed.shift_level(h, true, true),
        (Action::Promote, Some(h)) => _ = ed.shift_level(h, false, true),
        _ => return None,
    }
    Edit::between(note.text(), ed.text())
}
