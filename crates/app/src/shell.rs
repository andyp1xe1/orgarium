mod about;
#[cfg(test)]
mod alias_tests;
mod chrome;
#[cfg(test)]
mod corpus_tests;
#[cfg(test)]
mod cross_tests;
mod dashboard;
mod dashboard_commands;
#[cfg(test)]
mod dashboard_commands_tests;
#[cfg(test)]
mod dashboard_tests;
mod doc;
mod drawer;
mod drawer_drag;
mod drawer_hover;
#[cfg(test)]
mod drawer_pin_tests;
#[cfg(test)]
mod drawer_preview_tests;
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
mod inbox_tests;
#[cfg(test)]
mod labels_tests;
#[cfg(test)]
mod leave_tests;
mod move_links;
mod naming;
#[cfg(test)]
mod nav_tests;
mod new_note;
mod notebook_commands;
#[cfg(test)]
mod notebook_commands_tests;
mod notebook_moves;
mod notebook_page;
#[cfg(test)]
mod notebook_page_tests;
mod notebook_rows;
mod notebook_tree;
#[cfg(test)]
mod notebook_tree_tests;
mod notebooks;
mod paste;
#[cfg(test)]
mod paste_tests;
mod quit;
mod recent_notes;
#[cfg(test)]
mod recent_tests;
mod registry;
mod reload;
#[cfg(test)]
mod reload_tests;
#[cfg(test)]
mod report_tests;
#[cfg(test)]
mod review_tests;
mod shown;
#[cfg(test)]
mod shown_tests;
mod spine;
mod spine_menu;
mod spine_tabs;
#[cfg(test)]
mod spine_tests;
#[cfg(test)]
mod tests;
pub mod ui_state;
#[cfg(test)]
mod ui_state_tests;

pub(crate) use doc::load_note;
pub use notebooks::read_config;
#[cfg(test)]
pub(super) use registry::store;
pub use registry::{
    caret_of, focus_existing, init_store, quit_on_signal, read_recent, request_quit, set_config,
    set_recent, watch_exit_status,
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
        CloseDrawer,
        NewNote
    ]
);

pub struct Shell {
    pub(super) path: CanonicalPath,
    pub(super) page: Entity<TextPage>,
    pub(super) store: Entity<DocumentStore>,
    pub(super) last_title: String,
    pub(super) pending_nav: Option<Task<()>>,
    pub(super) pending_close: Option<Task<()>>,
    pub(super) notebook: Entity<Notebook>,
    pub(super) _events: Option<Subscription>,
    pub(super) _store_events: Subscription,
    pub(super) _notebook_events: Subscription,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Miss {
    CannotLeave,
    AlreadyOpen,
    NoId,
}

#[derive(Clone)]
pub(super) enum Arrival {
    Id(Option<String>),
    Caret(usize),
}

impl Shell {
    pub(super) fn title(&self, cx: &gpui::App) -> String {
        notebook::title(self.page.read(cx).editor.note.doc(), self.path.as_path())
    }

    pub(super) fn name(&self) -> String {
        self.path.file_stem()
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.page.clone())
    }
}

pub fn bind_keys(cx: &mut gpui::App) {
    header::bind_keys(cx);
    let new_note = if cfg!(target_os = "macos") {
        "cmd-n"
    } else {
        "ctrl-n"
    };
    cx.bind_keys([
        gpui::KeyBinding::new("escape", CloseDrawer, Some(drawer::DRAWER)),
        gpui::KeyBinding::new(new_note, NewNote, None),
    ]);
}
