//! A window: the frame and header around what it shows, a note's view, and the dashboard.
#[cfg(test)]
mod alias_tests;
mod chrome;
#[cfg(test)]
mod corpus_tests;
mod dashboard;
mod dashboard_commands;
#[cfg(test)]
mod dashboard_commands_tests;
#[cfg(test)]
mod dashboard_tests;
mod doc;
mod drawer;
#[cfg(test)]
mod drawer_tests;
mod drawer_view;
mod files;
#[cfg(test)]
mod files_tests;
mod frame;
#[cfg(test)]
mod guard_matrix_tests;
#[cfg(test)]
mod guard_tests;
pub mod header;
mod history;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod labels_tests;
#[cfg(test)]
mod leave_tests;
#[cfg(test)]
mod nav_tests;
mod notebook_commands;
#[cfg(test)]
mod notebook_commands_tests;
mod notebook_page;
#[cfg(test)]
mod notebook_page_tests;
mod notebook_rows;
mod notebook_tree;
#[cfg(test)]
mod notebook_tree_tests;
mod notebooks;
mod recent_notes;
#[cfg(test)]
mod recent_tests;
mod registry;
mod reload;
#[cfg(test)]
mod reload_tests;
#[cfg(test)]
mod review_tests;
mod shown;
#[cfg(test)]
mod shown_tests;
mod spine;
#[cfg(test)]
mod tests;
pub mod ui_state;
#[cfg(test)]
mod ui_state_tests;

pub(crate) use doc::load_note;
#[cfg(test)]
pub(super) use registry::store;
pub use registry::{
    caret_of, focus_existing, init_store, quit_on_signal, read_listed, read_recent, request_quit,
    set_listed, set_recent, watch_exit_status,
};

pub use frame::{open_dashboard_window, open_note_window, show_dashboard};
use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription, Task, Window,
    actions, div,
};
use note_page::TextPage;
use runtime::{CanonicalPath, DocumentStore, Notebook};

actions!(
    app,
    [
        Quit,
        SaveNow,
        GoBack,
        GoForward,
        GoHome,
        ToggleDrawer,
        CloseDrawer
    ]
);

/// A note's view: its page, saved through the store, with its notebook's index.
pub struct Shell {
    pub(super) path: CanonicalPath,
    pub(super) page: Entity<TextPage>,
    pub(super) store: Entity<DocumentStore>,
    pub(super) error: Option<String>,
    pub(super) pending_nav: Option<Task<()>>,
    pub(super) pending_close: Option<Task<()>>,
    pub(super) notebook: Entity<Notebook>,
    pub(super) _events: Option<Subscription>,
    pub(super) _store_events: Subscription,
    pub(super) _notebook_events: Subscription,
}

/// Why a note did not open.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Miss {
    /// An overlay or lease holds a draft on the current note.
    Leased,
    /// Another window already owns this canonical path.
    AlreadyOpen,
    /// It does not hold the ID the link names.
    NoId,
}

/// Where the caret goes in a note opened by navigation.
#[derive(Clone)]
pub(super) enum Arrival {
    /// At the heading with this ID, else where another note was left, else at the top.
    Id(Option<String>),
    /// Back at a caret left earlier.
    Caret(usize),
}

impl Shell {
    /// The file's name: the header shows where the note lives; its title is on the page.
    pub(super) fn name(&self) -> String {
        self.path.file_stem()
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.page.clone())
    }
}

/// The keys of the header and the dashboard.
pub fn bind_keys(cx: &mut gpui::App) {
    header::bind_keys(cx);
    cx.bind_keys([
        gpui::KeyBinding::new("escape", CloseDrawer, Some(drawer::DRAWER)),
        gpui::KeyBinding::new("tab", dashboard::OtherList, Some(dashboard::DASHBOARD)),
        gpui::KeyBinding::new(
            "shift-tab",
            dashboard::OtherList,
            Some(dashboard::DASHBOARD),
        ),
    ]);
}
