//! A notebook's notes as a list or a tree of folders, filtered by title or tag and sorted, with the commands on its
//! rows. The notebook's page and a note's drawer each draw one.
use super::history::Listing;
pub(super) use super::notebook_rows::matches;
use super::notebook_rows::{
    View, columns, compare, folders, inside, keys, modified, note_row, relative,
};
use super::registry::acquire_notebook;
use gpui::{
    AnyWindowHandle, App, AppContext, Context, Entity, EventEmitter, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Task, Window, div,
};
use note_page::style;
use notebook::{Index, Scope};
use runtime::Notebook;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use ui_kit::{InputEvent, InputState, ListEvent, ListState, list};

/// How long the page waits after the notebook changes before it reads when its notes changed.
const SETTLE: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotebookEvent {
    Open(PathBuf),
}

/// What a column shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Title,
    Folder,
    Tags,
    Modified,
}

/// A note in the notebook, as the page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub path: PathBuf,
    pub title: String,
    /// Its folder inside the notebook, with `/` between names, and empty at the top.
    pub folder: String,
    pub tags: Vec<String>,
    pub id: Option<String>,
}

pub struct NotebookTree {
    pub(super) root: PathBuf,
    pub(super) filter: Entity<InputState>,
    pub(super) view: View,
    /// In a drawer, the note the window shows.
    current: Option<PathBuf>,
    _blur: Option<Subscription>,
    pub(super) list: Entity<ListState>,
    pub(super) notes: Vec<Note>,
    /// Every folder in the notebook, inside its root, with notes or without.
    folders: Vec<String>,
    modified: HashMap<PathBuf, SystemTime>,
    sort: (Key, bool),
    ready: bool,
    reading: bool,
    /// The row to select once the notes first have their times and so their order: the one left selected, or the
    /// first.
    pick: Option<Option<SharedString>>,
    pub(super) menu: Option<super::notebook_commands::Open>,
    pub(super) error: Option<String>,
    /// Row to select once it appears, e.g. after a rename.
    pub(super) reveal: Option<SharedString>,
    /// Edit the revealed row's name once it is selected, as for a new folder.
    pub(super) edit_revealed: bool,
    window: AnyWindowHandle,
    pub(super) _work: Option<Task<()>>,
    _notebook: Entity<Notebook>,
    _events: [Subscription; 3],
    _read: Option<Task<()>>,
}

impl EventEmitter<NotebookEvent> for NotebookTree {}

impl NotebookTree {
    /// The notes as `listing` left them: filtered, as a tree or a list, and the row selected.
    pub fn new(listing: Listing, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let notebook = acquire_notebook(Scope::Folder(listing.root.clone()), cx);
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter by title or #tag"));
        filter.update(cx, |f, cx| f.set_value(listing.filter.clone(), window, cx));
        let view = if listing.tree { View::Tree } else { View::List };
        let list = cx.new(|cx| ListState::new(columns(view), cx));
        let events = [
            cx.subscribe_in(
                &filter,
                window,
                |p, _, e: &InputEvent, window, cx| match e {
                    InputEvent::Change => p.show(cx),
                    InputEvent::PressEnter { .. } => {
                        p.list.clone().update(cx, |l, cx| l.focus(window, cx))
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(&list, window, |p, _, e: &ListEvent, w, cx| {
                p.on_list(e, w, cx)
            }),
            cx.subscribe(&notebook, |p, _, index: &Arc<Index>, cx| p.load(index, cx)),
        ];
        let mut page = NotebookTree {
            root: listing.root,
            filter,
            view,
            current: None,
            _blur: None,
            list,
            notes: Vec::new(),
            folders: Vec::new(),
            modified: HashMap::new(),
            sort: (Key::Modified, true),
            ready: false,
            reading: false,
            pick: Some(listing.selected),
            menu: None,
            error: None,
            reveal: None,
            edit_revealed: false,
            window: window.window_handle(),
            _work: None,
            _notebook: notebook.clone(),
            _events: events,
            _read: None,
        };
        page.load(&notebook.read(cx).snapshot(), cx);
        page
    }

    /// The notebook's tree, by title, for a note's drawer.
    pub fn side(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let listing = Listing {
            root,
            tree: true,
            ..Listing::default()
        };
        let mut page = Self::new(listing, window, cx);
        (page.view, page.sort, page.pick) = (View::Side, (Key::Title, false), None);
        page.list.update(cx, |l, cx| {
            l.set_columns(columns(View::Side), cx);
            l.hold(true, cx);
        });
        let within = page.list.read(cx).focus_handle();
        page._blur = Some(cx.on_focus_out(&within, window, |p, _, _, cx| p.back_to_current(cx)));
        page.show(cx);
        page
    }

    /// The keys left the drawer: its selection goes back to the note the window shows, unless a menu or a name
    /// typed in place took them.
    fn back_to_current(&mut self, cx: &mut Context<Self>) {
        if self.menu.is_some() || self.list.read(cx).editing().is_some() {
            return;
        }
        if let Some(path) = &self.current {
            let id = runtime::encode_path(path).into();
            self.list.update(cx, |l, cx| l.select(&id, cx));
        }
    }

    /// Whether the notes show under their folders: in the drawer, or on the page as a tree.
    pub(super) fn tree(&self) -> bool {
        self.view != View::List
    }

    /// Select the note at `path` once the tree shows it, as the note the window shows.
    pub fn reveal_note(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.current = Some(path.to_path_buf());
        self.reveal = Some(runtime::encode_path(path).into());
        self.show(cx);
    }

    #[cfg(test)]
    pub(super) fn notebook(&self) -> &Entity<Notebook> {
        &self._notebook
    }

    /// The notes as they are shown now, for the trail to put back.
    pub fn listing(&self, cx: &App) -> Listing {
        Listing {
            root: self.root.clone(),
            filter: self.filter.read(cx).value().to_string(),
            tree: self.tree(),
            selected: self.list.read(cx).selected(cx),
        }
    }

    /// Give the keys to the list, or to the filter while the list is empty and the filter shows.
    pub fn focus(tree: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let t = tree.read(cx);
        let (list, filter, side) = (t.list.clone(), t.filter.clone(), t.view == View::Side);
        if side || list.read(cx).selected(cx).is_some() {
            list.update(cx, |l, cx| l.focus(window, cx));
        } else {
            filter.update(cx, |f, cx| f.focus(window, cx));
        }
    }

    fn on_list(&mut self, event: &ListEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        match event {
            ListEvent::Open(id) => {
                if let Some(path) = runtime::decode_path(id) {
                    cx.emit(NotebookEvent::Open(path));
                }
            }
            ListEvent::Sort(at) => {
                let key = keys(self.view)[*at];
                self.sort = match self.sort {
                    (k, last_first) if k == key => (key, !last_first),
                    _ => (key, key == Key::Modified),
                };
                self.show(cx);
            }
            ListEvent::Menu { id, at } => self.show_menu(id, *at, window, cx),
            ListEvent::Remove(id) => self.trash(id, cx),
            ListEvent::Rename(id) => self.start_rename(id, window, cx),
            ListEvent::Renamed { id, to } => self.rename(id, to, cx),
            ListEvent::Moved { id, into } => self.move_row(id, into.as_deref(), cx),
        }
    }

    /// Show the notes as a tree of folders, or as one list.
    pub(super) fn set_tree(&mut self, tree: bool, cx: &mut Context<Self>) {
        if self.view != View::Side && self.tree() != tree {
            self.view = if tree { View::Tree } else { View::List };
            let columns = columns(self.view);
            self.list.update(cx, |l, cx| l.set_columns(columns, cx));
            self.show(cx);
        }
    }

    /// Take the notebook's notes from `index`, and read when they changed once the notebook settles.
    fn load(&mut self, index: &Index, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let note = |n: &notebook::Note| Note {
            path: n.path.clone(),
            title: n.title.clone(),
            folder: inside(&root, &n.path),
            tags: n.tags.clone(),
            id: n.id.clone(),
        };
        self.notes = index
            .notes()
            .iter()
            .filter(|n| !n.heading)
            .map(note)
            .collect();
        self.folders = index.folders().iter().map(|f| relative(&root, f)).collect();
        self.ready = index.is_ready();
        self.show(cx);
        if !self.reading {
            self.reading = true;
            self._read = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SETTLE).await;
                let Ok(paths) = this.read_with(cx, |p, _| {
                    p.notes.iter().map(|n| n.path.clone()).collect::<Vec<_>>()
                }) else {
                    return;
                };
                let read = cx
                    .update(|cx| runtime::spawn_io(cx, move || modified(&paths)))
                    .await;
                let _ = this.update(cx, |p, cx| {
                    (p.modified, p.reading) = (read, false);
                    p.show(cx);
                    if let Some(pick) = p.pick.take() {
                        p.select(pick.or_else(|| p.first(cx)), cx);
                    }
                });
            }));
        }
    }

    /// List the notes the filter keeps, sorted, as rows.
    pub(super) fn show(&mut self, cx: &mut Context<Self>) {
        let filter = self.filter.read(cx).value().to_string();
        let mut kept: Vec<&Note> = self.notes.iter().filter(|n| matches(n, &filter)).collect();
        let (key, last_first) = self.sort;
        kept.sort_by(|a, b| {
            let order = compare(key, a, b, &self.modified);
            if last_first { order.reverse() } else { order }
        });
        let now = chrono::Local::now();
        let view = self.view;
        let row = |n: &Note| note_row(n, view, self.modified.get(&n.path), now);
        let dirs = match filter.trim().is_empty() {
            true => &self.folders[..],
            false => &[],
        };
        let rows = match self.tree() {
            true => folders(&kept, dirs, &row),
            false => kept.iter().map(|n| row(n)).collect(),
        };
        let at = keys(view).iter().position(|k| *k == key);
        let shows = (self.reveal.as_ref()).is_some_and(|id| self.shows(id, &kept, dirs));
        let reveal = if shows { self.reveal.take() } else { None };
        self.list.update(cx, |l, cx| {
            l.set_rows(&rows, cx);
            if let Some(at) = at {
                l.sorted(at, last_first, cx);
            }
            if let Some(id) = &reveal {
                l.select(id, cx);
            }
        });
        if let Some(id) = reveal.filter(|_| std::mem::take(&mut self.edit_revealed)) {
            self.edit_later(id, cx);
        }
        cx.notify();
    }

    /// Edits the row's name once the window can take the keys, as `show` runs where it has none.
    fn edit_later(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let window = self.window;
        cx.spawn(async move |this, cx| {
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |p, cx| p.start_rename(&id, window, cx))
            });
        })
        .detach();
    }

    pub(super) fn clear_filter(&mut self, cx: &mut Context<Self>) {
        let (window, filter, page) = (self.window, self.filter.clone(), cx.weak_entity());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                filter.update(cx, |f, cx| f.set_value(String::new(), window, cx))
            });
            let _ = page.update(cx, |p, cx| p.show(cx));
        });
    }

    fn select(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        if let Some(id) = id {
            self.list.update(cx, |l, cx| l.select(&id, cx));
        }
    }

    /// The id of the first note listed.
    fn first(&self, cx: &App) -> Option<SharedString> {
        let filter = self.filter.read(cx).value().to_string();
        let (key, last_first) = self.sort;
        let kept = self.notes.iter().filter(|n| matches(n, &filter));
        let first = kept.min_by(|a, b| {
            let order = compare(key, a, b, &self.modified);
            if last_first { order.reverse() } else { order }
        });
        first
            .filter(|_| !self.tree())
            .map(|n| runtime::encode_path(&n.path).into())
    }

    /// Whether `id` is among the rows built from `kept` and `dirs`.
    fn shows(&self, id: &str, kept: &[&Note], dirs: &[String]) -> bool {
        match id.strip_prefix(super::notebook_commands::FOLDER_ID) {
            Some(rel) => {
                let under = |f: &str| f == rel || f.starts_with(&format!("{rel}/"));
                self.tree()
                    && (dirs.iter().any(|d| d == rel) || kept.iter().any(|n| under(&n.folder)))
            }
            None => kept.iter().any(|n| runtime::encode_path(&n.path) == id),
        }
    }

    /// What the list says when it shows no note.
    pub(super) fn empty(&self, cx: &App) -> &'static str {
        match (
            self.ready,
            self.notes.is_empty(),
            self.filter.read(cx).value().is_empty(),
        ) {
            (false, true, _) => "Reading the notebook…",
            (true, true, _) => "No notes yet.",
            (_, false, false) => "No note matches the filter.",
            _ => "",
        }
    }
}

impl Render for NotebookTree {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notes = list(&self.list, style::palette())
            .with_menu()
            .removable_by_key()
            .empty(self.empty(cx));
        let notes = match self.view {
            View::List => notes,
            View::Tree => notes.movable(),
            View::Side => notes.named("drawer").headless().movable().open_on_click(),
        };
        div()
            .size_full()
            .child(notes)
            .children(self.menu.as_ref().map(|m| m.menu.clone()))
    }
}
