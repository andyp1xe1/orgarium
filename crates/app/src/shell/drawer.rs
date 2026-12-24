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
use std::cell::{Cell, RefCell};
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
    pub(super) trees: HashMap<Key, (Entity<NotebookTree>, Subscription)>,
    home: Option<Entity<Dashboard>>,
    pub last_lit: Key,
    pub awaiting_rescope: bool,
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
    pub area: Area,
    pub spine: Area,
    pub button: Area,
    pub pointer: ui_kit::Pointer,
    pub near: (bool, bool),
    pub(super) hover: Option<Task<()>>,
    /// The tab a dragged row is held over, which opens as a click would.
    pub(super) spring: Option<(Key, Task<()>)>,
    pub rise: Cell<f32>,
    pub drawn: Cell<bool>,
    pub parting: RefCell<Option<Key>>,
    pub sweep: RefCell<Option<super::sweep::Sweep>>,
    pub drawn_at: Cell<(f32, bool)>,
    pub focus: FocusHandle,
    _events: Vec<Subscription>,
}

impl Drawer {
    pub(super) fn new(cx: &mut Context<Frame>) -> Self {
        let kept = ui_state::get(cx);
        Drawer {
            trees: HashMap::new(),
            home: None,
            last_lit: Key::Home,
            awaiting_rescope: false,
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
            pointer: Rc::default(),
            near: (false, false),
            hover: None,
            spring: None,
            rise: Cell::new(RISE),
            drawn: Cell::new(false),
            parting: RefCell::default(),
            sweep: RefCell::default(),
            drawn_at: Cell::default(),
            focus: cx.focus_handle(),
            _events: Vec::new(),
        }
    }

    pub(super) fn shows(&self) -> &Key {
        self.preview.as_ref().unwrap_or(&self.chosen)
    }

    pub(super) fn tree(&self) -> Option<Entity<NotebookTree>> {
        self.trees.get(self.shows()).map(|(t, _)| t.clone())
    }

    pub(super) fn view_of(
        &self,
        tab: &Key,
    ) -> (Option<Entity<NotebookTree>>, Option<Entity<Dashboard>>) {
        let home = (*tab == Key::Home).then(|| self.home.clone()).flatten();
        (self.trees.get(tab).map(|(t, _)| t.clone()), home)
    }

    fn chosen_tree(&self) -> Option<Entity<NotebookTree>> {
        self.trees.get(&self.chosen).map(|(t, _)| t.clone())
    }

    pub(super) fn home(&self) -> Option<Entity<Dashboard>> {
        self.view_of(self.shows()).1
    }

    pub(super) fn has_view(&self, tab: &Key) -> bool {
        self.trees.contains_key(tab) || (*tab == Key::Home && self.home.is_some())
    }
}

impl Frame {
    pub(super) fn lit(&self, cx: &gpui::App) -> Key {
        if self.drawer.awaiting_rescope {
            return self.drawer.last_lit.clone();
        }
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
        self.drawer.awaiting_rescope =
            matches!(&self.shown, Shown::Note(shell) if shell.read(cx).rescoping());
        if !self.drawer.peeking || self.on_page() {
            (self.drawer.open, self.drawer.peeking) = (false, false);
        }
        if !self.drawer.awaiting_rescope {
            let tab = self.lit(cx);
            self.light_tab(tab, window, cx);
        }
    }

    pub(super) fn view_of(&mut self, tab: &Key, window: &mut Window, cx: &mut Context<Self>) {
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
        if self.drawer.trees.contains_key(tab) {
            return;
        }
        let spine = spine_tabs::spine(cx);
        if self.drawer.awaiting_rescope && !spine.iter().any(|t| t.key() == tab) {
            return;
        }
        if let Some(reach) = runtime::spine::find(tab, &spine).reach(&spine) {
            let tree = cx.new(|cx| NotebookTree::side(tab.clone(), reach, window, cx));
            let events = cx.subscribe_in(&tree, window, Self::on_drawer);
            self.drawer.trees.insert(tab.clone(), (tree, events));
        }
    }

    pub(super) fn drop_on_tab(&mut self, tab: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let spine = spine_tabs::spine(cx);
        let put = runtime::spine::find(tab, &spine).put(&spine);
        super::notebook_moves::drop_on(put, window, cx);
    }

    fn slide_to(&mut self, tab: &Key, window: &mut Window, cx: &mut Context<Self>) {
        self.view_of(tab, window, cx);
        if let Some(home) = self.drawer.view_of(tab).1 {
            home.update(cx, |d, cx| d.shows(cx));
        }
        if self.drawer.shows() != tab {
            let spine = spine_tabs::spine(cx);
            let at = |k: &Key| spine.iter().position(|t| t.key() == k).unwrap_or(0);
            let below = at(tab) >= at(self.drawer.shows());
            self.drawer.rise.set(if below { RISE } else { -RISE });
        } else if !self.drawer.drawn.get() {
            self.drawer.rise.set(0.);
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
        if self.drawer.awaiting_rescope {
            return;
        }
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
                    self.open_here_from(path.clone(), tab, false, window, cx);
                }
            }
            DashboardEvent::Lock(true) => self.lock_drawer(),
            DashboardEvent::Lock(false) => self.unlock_drawer(window, cx),
        }
    }

    /// Opens the note in the window; a row's note leaves the keys with its row.
    pub(super) fn open_here_from(
        &mut self,
        path: PathBuf,
        tab: Key,
        keys_stay: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drawer.from = Some((path.clone(), tab));
        match self.shell().cloned() {
            Some(shell) if keys_stay => shell.update(cx, |s, cx| s.show_note(path, window, cx)),
            Some(shell) => shell.update(cx, |s, cx| s.open(path, window, cx)),
            None => self.open_note(path, window, cx),
        }
    }

    fn restore_here(
        &mut self,
        path: PathBuf,
        tab: Key,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drawer.from = Some((path.clone(), tab));
        match self.shell().cloned() {
            Some(shell) => shell.update(cx, |s, cx| s.restore(path, window, cx)),
            None => {
                let here = self.here(cx);
                self.open_here(path, Move::Restore, None, here, window, cx);
            }
        }
    }

    fn on_drawer(
        &mut self,
        tree: &Entity<NotebookTree>,
        event: &NotebookEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (path, stay) = match event {
            NotebookEvent::Open(path) => (path, false),
            NotebookEvent::Show(path) => (path, true),
            NotebookEvent::Lock(true) => return self.lock_drawer(),
            NotebookEvent::Lock(false) => return self.unlock_drawer(window, cx),
            NotebookEvent::Unnamed => return,
            NotebookEvent::NewNote => return self.new_note(tree.read(cx).tab.clone(), window, cx),
            NotebookEvent::Failed(why) => return super::chrome::alert(why, window, cx),
        };
        let tab = tree.read(cx).tab.clone();
        let (path, tree) = (path.clone(), tree.downgrade());
        let there = runtime::spawn_io(cx, {
            let path = path.clone();
            move || runtime::is_file(&path)
        });
        cx.spawn_in(window, async move |this, cx| {
            let there = there.await;
            let _ = this.update_in(cx, |f, window, cx| match (there, f.shell().cloned()) {
                (false, _) => _ = tree.update(cx, |t, cx| t.gone(&path, cx)),
                (true, _) => f.open_here_from(path, tab, stay, window, cx),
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
            return self.restore_here(note, tab.clone(), window, cx);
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
            let docked = self.docks(window);
            self.set_pinned(false, window, cx);
            if docked {
                self.pop_out();
            }
            return;
        }
        self.choose(&tab, window, cx);
        self.set_pinned(true, window, cx);
    }

    pub(super) fn pop_out(&mut self) {
        let d = &mut self.drawer;
        (d.open, d.peeking, d.stay) = (true, true, true);
        d.rise.set(0.);
    }

    pub(super) fn contract_to(&self, cx: &gpui::App) -> Option<PathBuf> {
        match &self.shown {
            Shown::Notebook(_) => self.latest_note(&self.lit(cx), cx),
            _ => None,
        }
    }

    pub(super) fn contract(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(note) = self.contract_to(cx) {
            let tab = self.lit(cx);
            self.restore_here(note, tab, window, cx);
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
        self.keys_back_if_hidden(window, cx);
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
