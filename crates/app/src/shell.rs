mod about;
#[cfg(test)]
mod alias_tests;
mod chrome;
mod columns;
#[cfg(test)]
mod config_file_tests;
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
#[cfg(test)]
mod doc_tests;
mod drawer;
mod drawer_config;
mod drawer_drag;
mod drawer_hover;
#[cfg(test)]
mod drawer_pin_tests;
#[cfg(test)]
mod drawer_preview_tests;
#[cfg(test)]
mod drawer_tests;
#[cfg(test)]
mod drawer_typing_tests;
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
mod home_list;
#[cfg(test)]
mod inbox_tests;
#[cfg(test)]
mod labels_tests;
#[cfg(test)]
mod leave_tests;
mod move_links;
mod naming;
#[cfg(test)]
mod naming_tests;
#[cfg(test)]
mod nav_tests;
mod new_note;
mod note_details;
mod notebook_commands;
#[cfg(test)]
mod notebook_commands_tests;
#[cfg(test)]
mod notebook_hold_tests;
mod notebook_live;
#[cfg(test)]
mod notebook_live_tests;
mod notebook_moves;
#[cfg(test)]
mod notebook_moves_tests;
mod notebook_page;
#[cfg(test)]
mod notebook_page_tests;
#[cfg(test)]
mod notebook_reveal_tests;
mod notebook_rows;
mod notebook_tree;
#[cfg(test)]
mod notebook_tree_tests;
mod notebooks;
#[cfg(test)]
mod open_notes_tests;
#[cfg(test)]
mod outside_changes_tests;
mod paste;
#[cfg(test)]
mod paste_tests;
#[cfg(test)]
mod put_wait_tests;
mod quit;
#[cfg(test)]
mod recent_live_tests;
mod recent_notes;
#[cfg(test)]
mod recent_tests;
mod registry;
mod reload;
#[cfg(test)]
mod reload_tests;
#[cfg(test)]
mod report_tests;
mod rescope;
#[cfg(test)]
mod rescope_tests;
#[cfg(test)]
mod review_tests;
mod settings;
#[cfg(test)]
mod settings_tests;
mod shown;
#[cfg(test)]
mod shown_tests;
mod spine;
mod spine_menu;
#[cfg(test)]
mod spine_model_tests;
mod spine_tabs;
#[cfg(test)]
mod spine_tests;
mod sweep;
#[cfg(test)]
mod tests;
pub mod ui_state;
#[cfg(test)]
mod ui_state_tests;
#[cfg(test)]
mod views_tests;
#[cfg(test)]
mod wait_tests;

pub(crate) use doc::load_note;
pub use notebooks::read_config;
#[cfg(test)]
pub(super) use registry::store;
pub use registry::{
    caret_of, focus_existing, init_store, quit_on_signal, read_recent, request_quit, set_recent,
    watch_exit_status,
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
    /// The note the navigation opens leaves the keys where they are, as a drawer's row.
    pub(super) keys_stay: bool,
    pub(super) chosen: bool,
    pub(super) pending_close: Option<Task<()>>,
    pub(super) pending_rescope: Option<Task<()>>,
    pub(super) notebook: Entity<Notebook>,
    pub(super) _events: Option<Subscription>,
    pub(super) _store_events: Option<Subscription>,
    pub(super) _notebook_events: Option<Subscription>,
    pub(super) _settings_events: Option<Subscription>,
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
