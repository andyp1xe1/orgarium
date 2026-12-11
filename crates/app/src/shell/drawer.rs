use super::dashboard::{Dashboard, DashboardEvent};
use super::drawer_drag::Drag;
use super::frame::{Frame, Move, Shown};
use super::history::{Listing, Screen};
use super::notebook_tree::{NotebookEvent, NotebookTree};
use super::registry::recent;
use super::spine_tabs;
use super::ui_state;
use gpui::{
    AppContext, Bounds, Context, Entity, FocusHandle, Pixels, Subscription, Task, Window, px,
};
use notebook::Scope;
use runtime::spine::{Key, Note};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

const MIN_WINDOW: f32 = 640.;
pub(super) const WIDTH: f32 = 280.;
pub(super) const INSET: f32 = 4.;
const RISE: f32 = 14.;
pub const DRAWER: &str = "Drawer";

pub(super) type Area = Rc<Cell<Option<Bounds<Pixels>>>>;

pub(super) struct Drawer {
    trees: HashMap<Key, Entity<NotebookTree>>,
    home: Option<Entity<Dashboard>>,
    pub chosen: Key,
    pub preview: Option<Key>,
    pub from: Option<(PathBuf, Key)>,
    pub left_on_note: HashMap<Key, PathBuf>,
    pub open: bool,
    pub peeking: bool,
    pub stay: bool,
    pub pinned: bool,
    pub float_width: f32,
    pub width: f32,
    pub drag: Option<Drag>,
    pub hovered: Option<Key>,
    pub over_add: bool,
    /// The drawer moves under a still pointer, so enter and leave events don't pair up.
    pub area: Area,
    pub spine: Area,
    pub button: Area,
    pub(super) hover: Option<Task<()>>,
    pub rise: f32,
    pub drawn: Cell<bool>,
    pub focus: FocusHandle,
    _events: Vec<Subscription>,
}

impl Drawer {
    pub(super) fn new(cx: &mut Context<Frame>) -> Self {
        let kept = ui_state::get(cx);
        Drawer {
            trees: HashMap::new(),
            home: None,
            chosen: Key::Home,
            preview: None,
            from: None,
            left_on_note: HashMap::new(),
            open: false,
            peeking: false,
            stay: false,
            pinned: kept.pinned,
            float_width: kept.float_width,
            width: kept.width,
            drag: None,
            hovered: None,
            over_add: false,
            area: Rc::default(),
            spine: Rc::default(),
            button: Rc::default(),
            hover: None,
            rise: RISE,
            drawn: Cell::new(false),
            focus: cx.focus_handle(),
            _events: Vec::new(),
        }
    }

    pub(super) fn shows(&self) -> &Key {
        self.preview.as_ref().unwrap_or(&self.chosen)
    }

    pub(super) fn forget(&mut self, tab: &Key) {
        if self.chosen == *tab {
            self.chosen = Key::Home;
        }
        if self.preview.as_ref() == Some(tab) {
            self.preview = None;
        }
    }

    pub(super) fn tree(&self) -> Option<Entity<NotebookTree>> {
        self.trees.get(self.shows()).cloned()
    }

    fn chosen_tree(&self) -> Option<Entity<NotebookTree>> {
        self.trees.get(&self.chosen).cloned()
    }

    pub(super) fn home(&self) -> Option<Entity<Dashboard>> {
        (*self.shows() == Key::Home)
            .then(|| self.home.clone())
            .flatten()
    }

    pub(super) fn home_entity(&self) -> Option<Entity<Dashboard>> {
        self.home.clone()
    }

    pub(super) fn all_trees(&self) -> Vec<Entity<NotebookTree>> {
        self.trees.values().cloned().collect()
    }

    fn has_view(&self, tab: &Key) -> bool {
        self.trees.contains_key(tab) || (*tab == Key::Home && self.home.is_some())
    }
}

impl Frame {
    pub(super) fn lit(&self, cx: &gpui::App) -> Key {
        let spine = spine_tabs::spine(cx);
        let tab = match &self.shown {
            Shown::Note(shell) => {
                let shell = shell.read(cx);
                let note = Note {
                    path: shell.path.as_path(),
                    notebook: match shell.notebook.read(cx).scope() {
                        Scope::Folder(root) => Some(root),
                        Scope::Loose(_) => None,
                    },
                };
                let from = self.drawer.from.as_ref().filter(|(p, _)| p == note.path);
                let from = from.and_then(|(_, key)| spine.iter().find(|t| t.key() == key));
                runtime::spine::lit(note, from, &spine)
            }
            Shown::Notebook(page) => return page.read(cx).tab.clone(),
            Shown::Dashboard(_) => return Key::Home,
            Shown::Empty(tab) => return tab.clone(),
        };
        tab.key().clone()
    }

    pub(super) fn on_page(&self) -> bool {
        !matches!(self.shown, Shown::Note(_))
    }

    pub(super) fn sync_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.drawer.peeking || self.on_page() {
            (self.drawer.open, self.drawer.peeking) = (false, false);
        }
        let tab = self.lit(cx);
        match &self.shown {
            Shown::Note(shell) if tab != Key::Home => {
                let note = shell.read(cx).path.as_path().to_path_buf();
                self.drawer.left_on_note.insert(tab.clone(), note);
            }
            _ => _ = self.drawer.left_on_note.remove(&tab),
        }
        self.choose(&tab, window, cx);
        if let (Some(tree), Shown::Note(shell)) = (self.drawer.tree(), &self.shown) {
            let path = shell.read(cx).path.as_path().to_path_buf();
            tree.update(cx, |t, cx| t.reveal_note(&path, cx));
        }
    }

    fn view_of(&mut self, tab: &Key, window: &mut Window, cx: &mut Context<Self>) {
        if self.drawer._events.is_empty() {
            let focus = self.drawer.focus.clone();
            let left =
                cx.on_focus_out(&focus, window, |f, _, window, cx| f.drawer_left(window, cx));
            self.drawer._events.push(left);
        }
        if *tab == Key::Home && self.drawer.home.is_none() {
            let home = cx.new(|cx| Dashboard::side(window, cx));
            let events = cx.subscribe_in(&home, window, Self::on_home);
            self.drawer._events.push(events);
            self.drawer.home = Some(home);
        }
        let made = self.drawer.trees.get(tab);
        if made.is_some_and(|t| t.read(cx).current(cx)) {
            return;
        }
        self.drawer.trees.remove(tab);
        let spine = spine_tabs::spine(cx);
        if let Some(reach) = runtime::spine::find(tab, &spine).reach(&spine) {
            let tree = cx.new(|cx| NotebookTree::side(tab.clone(), reach, window, cx));
            let events = cx.subscribe_in(&tree, window, Self::on_drawer);
            self.drawer._events.push(events);
            self.drawer.trees.insert(tab.clone(), tree);
        }
    }

    fn slide_to(&mut self, tab: &Key, window: &mut Window, cx: &mut Context<Self>) {
        self.view_of(tab, window, cx);
        if self.drawer.shows() != tab {
            let spine = spine_tabs::spine(cx);
            let at = |k: &Key| spine.iter().position(|t| t.key() == k).unwrap_or(0);
            let below = at(tab) >= at(self.drawer.shows());
            self.drawer.rise = if below { RISE } else { -RISE };
        } else if !self.drawer.drawn.get() {
            self.drawer.rise = 0.;
        }
    }

    pub(super) fn choose(&mut self, tab: &Key, window: &mut Window, cx: &mut Context<Self>) {
        self.slide_to(tab, window, cx);
        (self.drawer.chosen, self.drawer.preview) = (tab.clone(), None);
    }

    pub(super) fn preview(&mut self, tab: &Key, window: &mut Window, cx: &mut Context<Self>) {
        self.slide_to(tab, window, cx);
        let other = self.drawer.chosen != *tab && self.drawer.has_view(tab);
        self.drawer.preview = other.then(|| tab.clone());
    }

    pub(super) fn back_to_lit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.lit(cx);
        self.choose(&tab, window, cx);
    }

    fn on_home(
        &mut self,
        _: &Entity<Dashboard>,
        event: &DashboardEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            DashboardEvent::Open(paths) => {
                if let Some(path) = paths.first() {
                    let tab = self.drawer.shows().clone();
                    self.open_here_from(path.clone(), tab, window, cx);
                }
            }
            DashboardEvent::Lock(true) => self.lock_drawer(),
            DashboardEvent::Lock(false) => self.unlock_drawer(window, cx),
        }
    }

    pub(super) fn open_here_from(
        &mut self,
        path: PathBuf,
        tab: Key,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drawer.from = Some((path.clone(), tab));
        match self.shell().cloned() {
            Some(shell) => shell.update(cx, |s, cx| s.open(path, window, cx)),
            None => self.open_note(path, window, cx),
        }
    }

    fn on_drawer(
        &mut self,
        tree: &Entity<NotebookTree>,
        event: &NotebookEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = match event {
            NotebookEvent::Open(path) => path,
            NotebookEvent::Lock(true) => return self.lock_drawer(),
            NotebookEvent::Lock(false) => return self.unlock_drawer(window, cx),
            NotebookEvent::Unnamed => return,
            NotebookEvent::Failed(why) => return super::chrome::alert(why, window, cx),
        };
        let tab = tree.read(cx).tab.clone();
        let (path, tree) = (path.clone(), tree.downgrade());
        let there = runtime::spawn_io(cx, {
            let path = path.clone();
            move || path.is_file()
        });
        cx.spawn_in(window, async move |this, cx| {
            let there = there.await;
            let _ = this.update_in(cx, |f, window, cx| match (there, f.shell().cloned()) {
                (false, _) => _ = tree.update(cx, |t, cx| t.gone(&path, cx)),
                (true, _) => f.open_here_from(path, tab, window, cx),
            });
        })
        .detach();
    }

    fn drawer_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.drawer_busy(cx) && !self.drawer.peeking && !self.docks(window) {
            self.drawer.open = false;
            self.back_to_lit(window, cx);
            cx.notify();
        }
    }

    pub(super) fn drawer_busy(&self, cx: &gpui::App) -> bool {
        self.drawer.drag.is_some()
            || self.tab_menu.is_some()
            || self
                .drawer
                .home()
                .is_some_and(|h| h.read(cx).menu.is_some())
            || self.drawer.tree().is_some_and(|t| {
                let t = t.read(cx);
                t.menu.is_some() || t.list.read(cx).editing().is_some()
            })
    }

    fn room_to_dock(&self, window: &Window) -> bool {
        matches!(self.shown, Shown::Note(_)) && window.viewport_size().width >= px(MIN_WINDOW)
    }

    pub(super) fn docks(&self, window: &Window) -> bool {
        self.drawer.pinned
            && self.room_to_dock(window)
            && self.drawer.chosen != Key::Home
            && self.drawer.has_view(&self.drawer.chosen)
    }

    fn tab_to_pin(&self, window: &Window, cx: &gpui::App) -> Key {
        match self.drawer_shown(window) && !self.docks(window) {
            true => self.drawer.chosen.clone(),
            false => self.lit(cx),
        }
    }

    pub(super) fn sidebar_works(&self, window: &Window, cx: &gpui::App) -> bool {
        !self.on_page() && (self.docks(window) || self.tab_to_pin(window, cx) != Key::Home)
    }

    pub(super) fn drawer_shown(&self, window: &Window) -> bool {
        self.drawer.has_view(&self.drawer.chosen) && (self.drawer.open || self.docks(window))
    }

    pub(super) fn pinned_view(&self, window: &Window) -> bool {
        self.on_page() || (self.drawer.pinned && self.docks(window))
    }

    pub(super) fn toggle_tab(&mut self, tab: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let lit = self.lit(cx) == *tab;
        let left_on = (!lit).then(|| self.drawer.left_on_note.get(tab));
        if let Some(note) = left_on.flatten().cloned() {
            return self.open_here_from(note, tab.clone(), window, cx);
        }
        let showing = self.drawer_shown(window) && self.drawer.shows() == tab;
        if self.drawer.pinned || self.on_page() || showing {
            return self.show_page(tab.clone(), window, cx);
        }
        self.choose(tab, window, cx);
        if !self.drawer.has_view(tab) {
            return self.show_page(tab.clone(), window, cx);
        }
        (self.drawer.open, self.drawer.peeking) = (true, true);
        cx.notify();
    }

    pub(super) fn toggle_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sidebar_works(window, cx) {
            return;
        }
        let tab = self.tab_to_pin(window, cx);
        if self.pinned_view(window) {
            return self.set_pinned(false, window, cx);
        }
        self.choose(&tab, window, cx);
        self.set_pinned(true, window, cx);
    }

    pub(super) fn contract_to(&self, cx: &gpui::App) -> Option<PathBuf> {
        match &self.shown {
            Shown::Notebook(_) => self.latest_note(&self.lit(cx), cx),
            _ => None,
        }
    }

    pub(super) fn contract(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(note) = self.contract_to(cx) {
            self.open_note(note, window, cx);
        }
    }

    pub(super) fn latest_note(&self, tab: &Key, cx: &gpui::App) -> Option<PathBuf> {
        let recent = recent(cx).0;
        let mut notes = recent.into_iter().map(|n| n.path);
        let spine = spine_tabs::spine(cx);
        match (tab, runtime::spine::find(tab, &spine).reach(&spine)) {
            (Key::Home, _) => notes.next(),
            (_, Some(reach)) => notes.find(|p| p.starts_with(&reach.folder)),
            (_, None) => None,
        }
    }

    pub(super) fn close_drawer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_keys = self.drawer.focus.contains_focused(window, cx);
        (self.drawer.open, self.drawer.peeking) = (false, false);
        self.back_to_lit(window, cx);
        if had_keys {
            self.focus_page(window, cx);
        }
        cx.notify();
    }

    pub(super) fn set_pinned(&mut self, pinned: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer.pinned = pinned;
        ui_state::update(|s| s.pinned = pinned, cx);
        self.drawer.peeking = false;
        let floats = pinned && matches!(self.shown, Shown::Note(_)) && !self.docks(window);
        self.drawer.open = floats && self.drawer.chosen_tree().is_some();
        if let Some(tree) = self.drawer.chosen_tree().filter(|_| self.drawer.open) {
            NotebookTree::focus(&tree, window, cx);
        }
        cx.notify();
    }

    pub(super) fn show_page(&mut self, tab: Key, window: &mut Window, cx: &mut Context<Self>) {
        (self.drawer.open, self.drawer.peeking, self.drawer.preview) = (false, false, None);
        if self.on_page() && self.lit(cx) == tab {
            self.focus_page(window, cx);
            return cx.notify();
        }
        let to = match tab {
            Key::Home => Screen::Dashboard,
            Key::View(_) => return,
            tab => Screen::Notebook(Listing::of(tab)),
        };
        self.go(to, Move::New, window, cx);
    }

    pub(super) fn show_notebook_page(
        &mut self,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_page(Key::Notebook(root), window, cx);
    }
}
