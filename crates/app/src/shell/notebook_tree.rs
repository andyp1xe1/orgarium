use super::history::Listing;
use super::notebook_commands::Row;
use super::notebook_rows::{View, columns, needs_read};
use super::registry::acquire_notebook;
use super::ui_state::Side;
use gpui::{
    AnyWindowHandle, App, AppContext, Context, Entity, EventEmitter, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Task, Window, div,
};
use note_page::style;
use notebook::{Entry, Index, Progress, Scope};
use runtime::spine::{Key as Tab, Reach};
use runtime::{IndexChanged, Notebook};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use ui_kit::{InputEvent, InputState, ListEvent, ListState, LiveOrder, list};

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
    pub(super) snapshot: Arc<Index>,
    pub(super) order: LiveOrder<PathBuf>,
    pub(super) seeded: bool,
    pub(super) missed: Option<Arc<Index>>,
    pub(super) sort: (Key, bool),
    pub(super) pick: Option<Option<SharedString>>,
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
                    InputEvent::Change => p.resort(cx),
                    InputEvent::PressEnter { .. } => {
                        p.list.clone().update(cx, |l, cx| l.focus(window, cx))
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(&list, window, |p, _, e: &ListEvent, w, cx| {
                p.on_list(e, w, cx)
            }),
            cx.subscribe(&notebook, |p, _, e: &IndexChanged, cx| p.on_index(e, cx)),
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
            snapshot: notebook.read(cx).snapshot(),
            order: LiveOrder::default(),
            seeded: false,
            missed: None,
            sort: kept.sort,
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
        page.resort(cx);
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
        let follow = |p: &mut Option<PathBuf>| {
            *p = p
                .take()
                .map(|c| notebook::remap_path(&c, from, to).unwrap_or(c));
        };
        follow(&mut self.current);
        follow(&mut self.pending_new_note);
        follow(&mut self.pending_new_folder);
        let (folder, notebook) = (&self.folder, self.notebook.read(cx));
        let listed = |p: &PathBuf| p.starts_with(folder) && notebook.covers(p) != Some(false);
        let inside = |k: &PathBuf| notebook::remap_path(k, from, to).filter(listed);
        self.order.rekey_with(inside);
        let moved = |id: &str| match self.row(id)? {
            Row::Note(p) => Some(self.id(&Row::Note(notebook::remap_path(&p, from, to)?))),
            Row::Folder(p) => (notebook::remap_path(&p, from, to))
                .filter(|p| p.starts_with(&self.folder))
                .map(|p| self.id(&Row::Folder(p))),
        };
        let remap = |id: &SharedString| moved(id).unwrap_or_else(|| id.clone());
        let reveal = self.reveal.as_ref().map(remap);
        let pick = self.pick.as_ref().map(|p| p.as_ref().map(remap));
        self.list.update(cx, |l, cx| l.remap(moved, cx));
        (self.reveal, self.pick) = (reveal, pick);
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
                self.resort(cx);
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
            self.resort(cx);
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

    pub(super) fn after_read(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        if let Some(Entry::Read(_)) = self.snapshot.entry(path) {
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
                this.update(cx, |t, cx| then(t, window, cx))
            });
        })
        .detach();
        true
    }

    pub(super) fn edit_later(&mut self, id: SharedString, cx: &mut Context<Self>) {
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
            let _ = page.update(cx, |p, cx| p.resort(cx));
        });
    }

    pub(super) fn select(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        if let Some(id) = id {
            self.list.update(cx, |l, cx| l.select(&id, cx));
        }
    }

    pub(super) fn known(&self, index: &Index, filter: &str) -> bool {
        let progress = index.progress();
        match needs_read(self.sort.0, self.tree(), filter) {
            true => progress >= Progress::CatchingUp,
            false => progress >= Progress::Listed,
        }
    }

    pub(super) fn empty(&self, cx: &App) -> &'static str {
        if self.pending_new_note.is_some() {
            return "";
        }
        let filter = self.filter.read(cx).value();
        if !self.known(&self.snapshot, &filter) || !self.order.is_empty() {
            return "";
        }
        let any = (self.snapshot.listed()).any(|e| e.path().starts_with(&self.folder));
        match (any, filter.is_empty()) {
            (false, _) => "No notes yet.",
            (true, false) => "No note matches the filter.",
            (true, true) => "",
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
