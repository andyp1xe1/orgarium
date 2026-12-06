//! The dashboard: the notes opened lately, newest first, and a way to open others.
use super::registry::{listed, names, recent};
use super::shown;
use gpui::{
    AppContext, Context, Entity, EventEmitter, FontWeight, InteractiveElement, IntoElement,
    ParentElement, PathPromptOptions, Render, SharedString, Styled, Subscription, Task, Window,
    div, px,
};
use note_page::style;
use notebook::Scope;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use ui_kit::{Cell, Column, ListEvent, ListState, Row, list};

/// What the person asks of the dashboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DashboardEvent {
    /// Open these notes: the first in this window, the others in their own.
    Open(Vec<PathBuf>),
    /// Show the page of the notebook in this folder.
    OpenNotebook(PathBuf),
}

gpui::actions!(dashboard, [OtherList]);

/// Key context of the dashboard, where Tab moves between its lists.
pub const DASHBOARD: &str = "Dashboard";

/// A recent note as the dashboard lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub path: PathBuf,
    /// Its title once read, else its file name.
    pub title: String,
    /// Its notebook's name, or nothing for a note in no notebook.
    pub notebook: String,
    pub tags: Vec<String>,
    pub modified: Option<SystemTime>,
}

const TITLE: usize = 0;
const MODIFIED: usize = 3;

pub struct Dashboard {
    pub(super) recent: Entity<ListState>,
    pub(super) notebooks: Entity<ListState>,
    /// The notebooks' sort: the column, and last first.
    notebooks_sort: Option<(usize, bool)>,
    /// Whether the notebooks have the keys, not the recent notes.
    pub(super) on_notebooks: bool,
    /// The recent notes, newest first until sorted, as listed.
    pub(super) entries: Vec<Entry>,
    /// The column the rows are sorted by, last first when true. None keeps them newest first.
    pub(super) sort: Option<(usize, bool)>,
    /// The commands shown for a row, and the row they are for.
    pub(super) menu: Option<super::dashboard_commands::Open>,
    _events: [Subscription; 2],
    pub(super) _work: Option<Task<()>>,
    _read: Option<Task<()>>,
}

impl EventEmitter<DashboardEvent> for Dashboard {}

impl Dashboard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let columns = vec![
            Column::fill("Title"),
            Column::fixed("Notebook", 160.),
            Column::fixed("Tags", 200.),
            Column::fixed("Modified", 100.).end(),
        ];
        let list = cx.new(|cx| ListState::new(columns, cx));
        let paths: Vec<PathBuf> = recent(cx).0.into_iter().map(|n| n.path).collect();
        let entries: Vec<Entry> = paths.iter().map(|p| unread(p)).collect();
        list.update(cx, |l, cx| l.set_rows(&rows(&entries), cx));
        let notebooks = cx.new(|cx| ListState::new(super::notebooks::columns(), cx));
        let shelf = super::notebooks::rows(None, cx);
        notebooks.update(cx, |l, cx| l.set_rows(&shelf, cx));
        let _events = [
            cx.subscribe_in(&list, window, |d, _, e: &ListEvent, w, cx| {
                d.on_recent(e, w, cx)
            }),
            cx.subscribe_in(&notebooks, window, |d, _, e: &ListEvent, w, cx| {
                d.on_notebooks(e, w, cx)
            }),
        ];
        let mut dashboard = Dashboard {
            recent: list,
            notebooks,
            notebooks_sort: None,
            on_notebooks: false,
            entries,
            sort: None,
            menu: None,
            _events,
            _work: None,
            _read: None,
        };
        dashboard.read_entries(cx);
        dashboard
    }

    /// Read each recent note's file, and what notebook it is in, off the main thread, then list the notes so.
    pub(super) fn read_entries(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self.entries.iter().map(|e| e.path.clone()).collect();
        let (folders, names) = (listed(cx), names(cx));
        let read = runtime::spawn_io(cx, move || {
            let home = shown::home();
            let read = |p: &PathBuf| entry(p, &folders, &names, home.as_deref());
            paths.iter().map(read).collect::<Vec<_>>()
        });
        self._read = Some(cx.spawn(async move |this, cx| {
            let entries = read.await;
            let _ = this.update(cx, |d, cx| {
                d.entries = entries;
                d.show(cx);
            });
        }));
    }

    /// Give the keys to the list that had them: the recent notes at first.
    pub fn focus(dashboard: &Entity<Self>, window: &mut Window, cx: &mut gpui::App) {
        let d = dashboard.read(cx);
        let list = if d.on_notebooks {
            d.notebooks.clone()
        } else {
            d.recent.clone()
        };
        list.update(cx, |l, cx| l.focus(window, cx));
    }

    /// Tab: the keys go to the other list.
    fn other_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.on_notebooks = !self.on_notebooks;
        let list = if self.on_notebooks {
            &self.notebooks
        } else {
            &self.recent
        };
        list.clone().update(cx, |l, cx| l.focus(window, cx));
    }

    pub(super) fn sort_notebooks(&mut self, column: usize, cx: &mut Context<Self>) {
        self.notebooks_sort = match self.notebooks_sort {
            Some((at, last_first)) if at == column => Some((column, !last_first)),
            _ => Some((column, false)),
        };
        self.show_notebooks(cx);
    }

    pub(super) fn show_notebooks(&mut self, cx: &mut Context<Self>) {
        let (rows, sort) = (
            super::notebooks::rows(self.notebooks_sort, cx),
            self.notebooks_sort,
        );
        self.notebooks.update(cx, |l, cx| {
            l.set_rows(&rows, cx);
            if let Some((column, last_first)) = sort {
                l.sorted(column, last_first, cx);
            }
        });
    }

    /// Ask the OS for a folder, list it in `config.toml`, and show its page.
    fn open_folder(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("List".into()),
        });
        self._work = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = picked.await else {
                return;
            };
            if let Some(folder) = paths.pop() {
                let _ = this.update(cx, |d, cx| d.list_folder(folder, cx));
            }
        }));
    }

    /// List `folder` in `config.toml` and show its page.
    pub(super) fn list_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let listed = super::notebooks::list_folder(folder, cx);
        self._work = Some(cx.spawn(async move |this, cx| {
            let listed = listed.await;
            let _ = this.update(cx, |d, cx| match listed {
                Ok(root) => {
                    d.show_notebooks(cx);
                    cx.emit(DashboardEvent::OpenNotebook(root));
                }
                Err(e) => crate::report(e),
            });
        }));
    }

    /// Sort by `column`, or the other way if it is the sorted one. Modified sorts newest first at first.
    pub(super) fn sort_by(&mut self, column: usize, cx: &mut Context<Self>) {
        self.sort = match self.sort {
            Some((at, last_first)) if at == column => Some((column, !last_first)),
            _ => Some((column, column == MODIFIED)),
        };
        self.show(cx);
    }

    /// Sort the notes as asked, and list them so.
    pub(super) fn show(&mut self, cx: &mut Context<Self>) {
        if let Some((column, last_first)) = self.sort {
            self.entries.sort_by(|a, b| {
                let order = match column {
                    TITLE => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                    MODIFIED => a.modified.cmp(&b.modified),
                    1 => a.notebook.to_lowercase().cmp(&b.notebook.to_lowercase()),
                    _ => a.tags.cmp(&b.tags),
                };
                if last_first { order.reverse() } else { order }
            });
        }
        let (sort, entries) = (self.sort, &self.entries);
        self.recent.update(cx, |l, cx| {
            l.set_rows(&rows(entries), cx);
            if let Some((column, last_first)) = sort {
                l.sorted(column, last_first, cx);
            }
        });
    }

    /// Ask the OS for notes to open.
    fn open_files(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Open".into()),
        });
        self._work = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                let _ = this.update(cx, |_, cx| cx.emit(DashboardEvent::Open(paths)));
            }
        }));
    }
}

impl Render for Dashboard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = style::palette();
        let open_file = ui_kit::Button::new("open-file", "Open file…", p)
            .on_click(cx.listener(|d, _, _, cx| d.open_files(cx)));
        let open_folder = ui_kit::Button::new("open-folder", "Open folder…", p)
            .on_click(cx.listener(|d, _, _, cx| d.open_folder(cx)));
        let notes = list(&self.recent, p)
            .named("recent")
            .with_menu()
            .removable()
            .empty("The notes you open show up here.");
        let shelf = list(&self.notebooks, p)
            .named("notebooks")
            .with_menu()
            .removable()
            .empty("Open a folder of notes to list it here.");
        div()
            .key_context(DASHBOARD)
            .on_action(cx.listener(|d, _: &OtherList, w, cx| d.other_list(w, cx)))
            .size_full()
            .flex()
            .flex_col()
            .px(px(8.))
            .pb(px(8.))
            .child(bar("Recent notes", open_file))
            .child(div().flex_1().min_h_0().child(notes))
            .child(bar("Notebooks", open_folder))
            .child(div().h(px(220.)).flex_none().child(shelf))
            .children(self.menu.as_ref().map(|m| m.menu.clone()))
    }
}

/// A section's title, with its button at the right.
fn bar(title: &'static str, button: ui_kit::Button) -> impl IntoElement {
    div()
        .flex_none()
        .h(px(36.))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_between()
        .font_family(style::SANS)
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(style::ink())
        .child(title)
        .child(button)
}

/// A note before its file is read: its file name and nothing else.
fn unread(path: &Path) -> Entry {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
    Entry {
        path: path.to_path_buf(),
        title: stem.unwrap_or_default(),
        notebook: String::new(),
        tags: Vec::new(),
        modified: None,
    }
}

/// A note with its file read: its title and tags, its notebook's name, and when it changed.
fn entry(
    path: &Path,
    listed: &[PathBuf],
    names: &std::collections::HashMap<PathBuf, String>,
    home: Option<&Path>,
) -> Entry {
    let mut e = unread(path);
    if let Ok(summary) = notebook::read_summary(path) {
        (e.title, e.tags) = (summary.title, summary.tags);
    }
    e.modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if let Scope::Folder(root) = Scope::for_note(path, listed) {
        e.notebook = shown::notebook(&root, names, home);
    }
    e
}

/// One row a note: its title, notebook, tags, and when it changed.
fn rows(entries: &[Entry]) -> Vec<Row> {
    let now = chrono::Local::now();
    let row = |e: &Entry| Row {
        id: SharedString::from(runtime::encode_path(&e.path)),
        cells: vec![
            e.title.clone().into(),
            e.notebook.clone().into(),
            Cell::Tags(e.tags.iter().map(|t| t.clone().into()).collect()),
            e.modified
                .map(|t| shown::modified(t, now))
                .unwrap_or_default()
                .into(),
        ],
        ..Row::default()
    };
    entries.iter().map(row).collect()
}
