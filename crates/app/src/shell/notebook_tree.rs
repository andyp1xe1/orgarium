use super::history::Listing;
pub(super) use super::notebook_rows::matches;
use super::notebook_rows::{
    View, columns, compare, folders, needs_read, note_row, notes_under, relative, row_shown,
};
use super::registry::acquire_notebook;
use super::ui_state::Side;
use gpui::{
    AnyWindowHandle, App, AppContext, Context, Entity, EventEmitter, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Task, Window, div,
};
use note_page::style;
use notebook::{Index, Progress, Scope};
use runtime::Notebook;
use runtime::spine::{Key as Tab, Reach};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use ui_kit::{InputEvent, InputState, ListEvent, ListState, list};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotebookEvent {
    /// Open the note to write in it, the keys going with it.
    Open(PathBuf),
    /// Show the note, its row keeping the keys until the note is turned to.
    Show(PathBuf),
    Lock(bool),
    Unnamed,
    NewNote,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Title,
    Folder,
    Tags,
    Modified,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub path: PathBuf,
    pub title: String,
    pub titled: bool,
    pub folder: String,
    pub tags: Vec<String>,
    pub id: Option<String>,
    pub modified: Option<SystemTime>,
    pub read: bool,
}

pub struct NotebookTree {
    pub(super) root: PathBuf,
    pub(super) folder: PathBuf,
    pub(super) inbox: PathBuf,
    pub(super) tab: Tab,
    pub(super) filter: Entity<InputState>,
    pub(super) view: View,
    /// A notebook's folders show as a tree or a list; a view's notes only as a list.
    trees: bool,
    current: Option<PathBuf>,
    _blur: Option<Subscription>,
    pub(super) list: Entity<ListState>,
    pub(super) notes: Vec<Note>,
    folders: Vec<String>,
    sort: (Key, bool),
    progress: Progress,
    pick: Option<Option<SharedString>>,
    pub(super) menu: Option<super::notebook_commands::Open>,
    pub(super) reveal: Option<SharedString>,
    pub(super) edit_revealed: bool,
    pub(super) rename_file_only: bool,
    pub(super) pending_new_note: Option<PathBuf>,
    pub(super) pending_new_folder: Option<PathBuf>,
    window: AnyWindowHandle,
    pub(super) _work: Option<Task<()>>,
    pub(super) _naming: Option<Task<()>>,
    pub(super) pending_put: Option<Task<()>>,
    notebook: Entity<Notebook>,
    _events: [Subscription; 4],
}

impl EventEmitter<NotebookEvent> for NotebookTree {}

impl NotebookTree {
    pub fn new(
        listing: Listing,
        reach: Reach,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kept = super::ui_state::tab(&listing.tab, cx).page;
        Self::build(listing, reach, kept, false, window, cx)
    }

    fn build(
        listing: Listing,
        reach: Reach,
        kept: Side,
        side: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let notebook = acquire_notebook(Scope::Folder(reach.root.clone()), cx);
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter by title or #tag"));
        filter.update(cx, |f, cx| f.set_value(listing.filter.clone(), window, cx));
        let tree = kept.tree && reach.tree;
        let view = match side {
            true => View {
                tree,
                side,
                width: super::drawer::WIDTH,
            },
            false => View::page(tree),
        };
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
            cx.observe_global::<super::paste::Held>(|p, cx| p.mark_cut(cx)),
        ];
        let mut page = NotebookTree {
            root: reach.root,
            folder: reach.folder,
            inbox: reach.inbox,
            tab: listing.tab,
            filter,
            view,
            trees: reach.tree,
            current: None,
            _blur: None,
            list,
            notes: Vec::new(),
            folders: Vec::new(),
            sort: kept.sort,
            progress: Progress::Walking,
            pick: (!side).then_some(listing.selected),
            menu: None,
            reveal: None,
            edit_revealed: false,
            rename_file_only: false,
            pending_new_note: None,
            pending_new_folder: None,
            window: window.window_handle(),
            _work: None,
            _naming: None,
            pending_put: None,
            notebook: notebook.clone(),
            _events: events,
        };
        page.set_view(view, cx);
        page.mark_cut(cx);
        page.load(&notebook.read(cx).snapshot(), cx);
        page
    }

    pub fn side(tab: Tab, reach: Reach, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let kept = super::ui_state::tab(&tab, cx).drawer;
        let mut page = Self::build(Listing::of(tab), reach, kept, true, window, cx);
        let within = page.list.read(cx).focus_handle();
        let blur = cx.on_focus_out(&within, window, |p, _, window, cx| {
            if window.is_window_active() {
                p.back_to_current(cx);
            }
        });
        page._blur = Some(blur);
        page
    }

    fn back_to_current(&mut self, cx: &mut Context<Self>) {
        if self.menu.is_some() || self.list.read(cx).editing().is_some() {
            return;
        }
        if let Some(path) = &self.current {
            let id = runtime::encode_path(path).into();
            self.list.update(cx, |l, cx| l.select(&id, cx));
        }
    }

    pub(super) fn fit(&mut self, width: f32, cx: &mut Context<Self>) {
        let wider = View { width, ..self.view };
        if self.view.side && wider.keys() != self.view.keys() {
            self.set_view(wider, cx);
            self.show(cx);
        }
        self.view.width = width;
    }

    pub(super) fn tree(&self) -> bool {
        self.view.tree
    }

    pub(super) fn trees(&self) -> bool {
        self.trees
    }

    pub(super) fn on_path_moved(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        if let Some(cur) = &self.current
            && let Some(next) = notebook::remap_path(cur, from, to)
        {
            let id = SharedString::from(runtime::encode_path(&next));
            self.current = Some(next);
            self.list.update(cx, |l, cx| l.set_current(Some(id), cx));
        }
        let rel_from = relative(&self.folder, from);
        let rel_to = relative(&self.folder, to);
        if !rel_from.is_empty() && !rel_to.is_empty() {
            let from_id = format!("{}{rel_from}", super::notebook_commands::FOLDER_ID);
            let to_id = format!("{}{rel_to}", super::notebook_commands::FOLDER_ID);
            self.list
                .update(cx, |l, _| l.remap_expanded(&from_id, &to_id));
        }
    }

    pub fn reveal_note(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.current = Some(path.to_path_buf());
        let id = SharedString::from(runtime::encode_path(path));
        self.list
            .update(cx, |l, cx| l.set_current(Some(id.clone()), cx));
        self.reveal = Some(id);
        self.show(cx);
    }

    pub(super) fn notebook(&self) -> &Entity<Notebook> {
        &self.notebook
    }

    pub(super) fn gone(&mut self, path: &Path, cx: &mut Context<Self>) {
        let e = std::io::Error::from(std::io::ErrorKind::NotFound);
        self.fail(super::shown::open_error(path, &e), cx);
        self.notebook.update(cx, |nb, cx| {
            nb.dispatch_watch_event(&runtime::WatchEvent::Rescan, cx)
        });
        cx.notify();
    }

    pub(super) fn fail(&mut self, why: String, cx: &mut Context<Self>) {
        cx.emit(NotebookEvent::Failed(why));
    }

    pub fn listing(&self, cx: &App) -> Listing {
        Listing {
            tab: self.tab.clone(),
            filter: self.filter.read(cx).value().to_string(),
            selected: self.list.read(cx).selected(cx),
        }
    }

    pub fn focus(tree: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let t = tree.read(cx);
        let (list, filter, side) = (t.list.clone(), t.filter.clone(), t.view.side);
        let current = t.current.clone().filter(|_| side);
        if side || list.read(cx).selected(cx).is_some() {
            list.update(cx, |l, cx| {
                if let Some(path) = current.filter(|_| l.selected(cx).is_none()) {
                    l.select(&runtime::encode_path(&path).into(), cx);
                }
                l.focus(window, cx)
            });
        } else {
            filter.update(cx, |f, cx| f.focus(window, cx));
        }
    }

    fn on_list(&mut self, event: &ListEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ListEvent::Open(id) => {
                if let Some(path) = runtime::decode_path(id) {
                    cx.emit(NotebookEvent::Show(path));
                }
            }
            ListEvent::Sort(at) => {
                let key = self.view.keys()[*at];
                self.sort = match self.sort {
                    (k, last_first) if k == key => (key, !last_first),
                    _ => (key, key == Key::Modified),
                };
                let sort = self.sort;
                super::ui_state::keep(&self.tab, self.view.side, |s| s.sort = sort, cx);
                self.show(cx);
            }
            ListEvent::Menu { id, at } => self.show_menu(id.as_deref(), *at, window, cx),
            ListEvent::Remove(id) => self.trash(id, cx),
            ListEvent::Rename(id) => self.start_rename(id, window, cx),
            ListEvent::Renamed { id, to } => self.rename(id, to, window, cx),
            ListEvent::EditCancelled => {
                let naming = self.pending_new_note.is_some();
                self.cancel_pending_new_note(cx);
                self.discard_pending_new_folder(cx);
                cx.emit(NotebookEvent::Lock(false));
                if naming {
                    cx.emit(NotebookEvent::Unnamed);
                }
            }
            ListEvent::Drag(id) => self.start_drag(id, cx),
            ListEvent::Moved { into } => self.drop_in(self.dir_at(into.as_deref()), window, cx),
            ListEvent::Cut(id) => self.hold(id, super::paste::How::Cut, cx),
            ListEvent::Copy(id) => self.hold(id, super::paste::How::Copy, cx),
            ListEvent::Paste(into) => self.paste(self.dir_at(into.as_deref()), window, cx),
            ListEvent::Uncut => super::paste::let_go(cx),
        }
    }

    pub(super) fn set_tree(&mut self, tree: bool, cx: &mut Context<Self>) {
        if self.view.tree != tree && (self.trees || !tree) {
            super::ui_state::keep(&self.tab, self.view.side, |s| s.tree = tree, cx);
            self.set_view(View { tree, ..self.view }, cx);
            self.show(cx);
        }
    }

    fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        let moves = self.moves(cx);
        self.list.update(cx, |l, cx| {
            l.set_columns(columns(view), cx);
            l.set_moves(Some(moves), cx);
        });
    }

    fn load(&mut self, index: &Index, cx: &mut Context<Self>) {
        let folder = self.folder.clone();
        self.notes = notes_under(index, &folder);
        let under = (index.folders_so_far().iter()).filter(|f| f.starts_with(&folder));
        self.folders = under.map(|f| relative(&folder, f)).collect();
        self.progress = index.progress();
        self.list.update(cx, |l, cx| l.recheck(cx));
        self.show(cx);
    }

    pub(super) fn show(&mut self, cx: &mut Context<Self>) {
        let filter = self.filter.read(cx).value().to_string();
        let (known, needs) = (
            self.known(&filter),
            needs_read(self.sort.0, self.tree(), &filter),
        );
        let mut kept: Vec<&Note> = (self.notes.iter())
            .filter(|n| known && (n.read || !needs) && matches(n, &filter))
            .collect();
        let (key, last_first) = self.sort;
        let is_tree = self.tree();
        kept.sort_by(|a, b| {
            let order = compare(key, is_tree, a, b);
            if last_first { order.reverse() } else { order }
        });
        let now = chrono::Local::now();
        let view = self.view;
        let row = |n: &Note| note_row(n, view, now);
        let dirs = match known && filter.trim().is_empty() {
            true => &self.folders[..],
            false => &[],
        };
        let draft = self.draft_row(view);
        let rows = match is_tree {
            true => folders(
                &kept,
                dirs,
                draft.as_ref().map(|(f, r)| (f.as_str(), r.clone())),
                &row,
            ),
            false => draft
                .into_iter()
                .map(|(_, r)| r)
                .chain(kept.iter().map(|n| row(n)))
                .collect(),
        };
        let at = view.keys().iter().position(|k| *k == key);
        let shows = (self.reveal.as_ref()).is_some_and(|id| row_shown(is_tree, id, &kept, dirs));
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
        if let Some(pick) = self.pick.take_if(|_| known) {
            self.select(pick, cx);
        }
        cx.notify();
    }

    pub(super) fn after_read(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        if self.notes.iter().any(|n| n.path == path && n.read) {
            return false;
        }
        let (window, path) = (self.window, path.to_path_buf());
        let read = self.notebook.update(cx, |nb, cx| {
            nb.refresh_paths([path], cx);
            nb.when_refreshed(cx)
        });
        cx.spawn(async move |this, cx| {
            read.await;
            _ = window.update(cx, |_, window, cx| {
                this.update(cx, |t, cx| {
                    t.load(&t.notebook.read(cx).snapshot(), cx);
                    then(t, window, cx)
                })
            });
        })
        .detach();
        true
    }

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

    fn known(&self, filter: &str) -> bool {
        match needs_read(self.sort.0, self.tree(), filter) {
            true => self.progress >= Progress::CatchingUp,
            false => self.progress >= Progress::Listed,
        }
    }

    pub(super) fn empty(&self, cx: &App) -> &'static str {
        if self.pending_new_note.is_some() {
            return "";
        }
        let filter = self.filter.read(cx).value();
        match (
            self.known(&filter),
            self.notes.is_empty(),
            filter.is_empty(),
        ) {
            (false, _, _) => "Reading the notebook…",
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
        let notes = match self.view.side {
            true if self.view.keys().len() == 1 => notes.named("drawer").headless().open_on_click(),
            true => notes.named("drawer").open_on_click(),
            false => notes,
        };
        div()
            .size_full()
            .child(notes)
            .children(self.menu.as_ref().map(|m| m.menu.clone()))
    }
}
