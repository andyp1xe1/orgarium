use super::dashboard::{Dashboard, DashboardEvent};
use super::doc::{LoadedNote, load_note};
use super::drawer::Drawer;
use super::header::{Control, SwitchFocus};
use super::history::{Failed, Moved, Screen, Step, Trail};
use super::notebook_page::{NotebookEvent, NotebookPage};
use super::registry::{caret_of, focus_elsewhere};
use super::{GoBack, GoForward, GoHome, NewNote, Quit, SaveNow, Shell, ToggleDrawer, chrome};
use gpui::{
    App, AppContext, Bounds, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Render, Styled, Subscription, Task, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, div, px, size,
};
use runtime::CanonicalPath;
use runtime::spine::Key;
use std::io::ErrorKind;
use std::path::PathBuf;

pub(super) enum Shown {
    Note(Entity<Shell>),
    Dashboard(Entity<Dashboard>),
    Notebook(Entity<NotebookPage>),
    Empty(Key),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Move {
    Step(Step),
    New,
    Restore,
}

pub struct Frame {
    pub(super) shown: Shown,
    home: Option<Entity<Dashboard>>,
    pub(super) history: Trail,
    pub(super) controls: Vec<FocusHandle>,
    pending: Option<Task<()>>,
    _shown_events: Vec<Subscription>,
    _settings: Subscription,
    _active: Subscription,
    pub(super) drawer: Drawer,
    pub(super) tab_menu: Option<super::spine_menu::TabMenu>,
    pub(super) work: Option<Task<()>>,
    pub(super) sidebar_works: bool,
    pub(super) about: Option<super::about::Open>,
}

impl Frame {
    pub fn note(
        loaded: LoadedNote,
        caret: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shell = new_shell(loaded, caret, true, window, cx);
        let here = Screen::Note(shell.read(cx).here(cx));
        Self::showing(Shown::Note(shell), here, window, cx)
    }

    pub fn dashboard(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dashboard = cx.new(|cx| Dashboard::new(window, cx));
        Self::showing(Shown::Dashboard(dashboard), Screen::Dashboard, window, cx)
    }

    pub(super) fn home(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Dashboard> {
        if let Some(home) = &self.home {
            home.update(cx, |d, cx| d.visited(cx));
        }
        let made = || cx.new(|cx| Dashboard::new(window, cx));
        self.home.get_or_insert_with(made).clone()
    }

    fn showing(shown: Shown, here: Screen, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let home = match &shown {
            Shown::Dashboard(d) => Some(d.clone()),
            _ => None,
        };
        let mut frame = Frame {
            _shown_events: Self::listen(&shown, window, cx),
            _settings: cx.subscribe_in(&super::settings::settings(cx), window, Self::on_config),
            _active: cx.observe_window_activation(window, |_, window, cx| {
                if window.is_window_active() {
                    super::note_details::look(cx);
                }
            }),
            shown,
            home,
            history: Trail::new(here),
            controls: Control::ALL.iter().map(|_| cx.focus_handle()).collect(),
            pending: None,
            drawer: Drawer::new(cx),
            tab_menu: None,
            work: None,
            sidebar_works: true,
            about: None,
        };
        frame.sync_drawer(window, cx);
        if let Shown::Dashboard(d) = &frame.shown {
            Dashboard::focus(d, window, cx);
        }
        frame
    }

    fn listen(shown: &Shown, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        match shown {
            Shown::Note(shell) => vec![
                cx.subscribe_in(shell, window, Self::on_moved),
                cx.subscribe_in(shell, window, Self::on_rescoped),
                cx.subscribe_in(shell, window, |_, _, e: &Failed, w, cx| {
                    chrome::alert(&e.0, w, cx)
                }),
            ],
            Shown::Dashboard(d) => vec![cx.subscribe_in(d, window, Self::on_dashboard)],
            Shown::Notebook(p) => vec![cx.subscribe_in(p, window, Self::on_notebook)],
            Shown::Empty(_) => Vec::new(),
        }
    }

    pub fn shell(&self) -> Option<&Entity<Shell>> {
        match &self.shown {
            Shown::Note(shell) => Some(shell),
            _ => None,
        }
    }

    fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.lit(cx);
        self._shown_events = Self::listen(&shown, window, cx);
        let left = std::mem::replace(&mut self.shown, shown);
        if let Shown::Note(old) = &left
            && self.shell() != Some(old)
        {
            old.update(cx, |s, _| s.retire());
        }
        self.sync_drawer(window, cx);
        self.start_sweep(left, was, window, cx);
        self.focus_page(window, cx);
    }

    pub(super) fn replace_shown(
        &mut self,
        shown: Shown,
        screen: Screen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history.replace_current(screen);
        self.show(shown, window, cx);
        self.settle_focus(window, cx);
        cx.notify();
    }

    fn on_moved(
        &mut self,
        _: &Entity<Shell>,
        moved: &Moved,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match moved.clone() {
            Moved::Followed { from, to } => {
                self.history.followed(Screen::Note(from), Screen::Note(to))
            }
            Moved::Stepped { step, from, gone } => {
                match from {
                    Some(from) => self.history.stepped(step, Screen::Note(from)),
                    None if gone => self.history.forget(step),
                    None => {}
                }
                self.settle_focus(window, cx);
            }
        }
        self.sync_drawer(window, cx);
        cx.notify();
    }

    fn on_dashboard(
        &mut self,
        _: &Entity<Dashboard>,
        event: &DashboardEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DashboardEvent::Open(paths) = event else {
            return;
        };
        let Some((first, rest)) = paths.split_first() else {
            return;
        };
        let here = self.here(cx);
        self.open_here(first.clone(), Move::New, None, here, window, cx);
        for path in rest {
            let path = path.clone();
            let resolve = runtime::spawn_io(cx, move || CanonicalPath::resolve(&path));
            cx.spawn(async move |_, cx| {
                if let Ok(path) = resolve.await {
                    cx.update(|cx| crate::open_or_focus(path, cx));
                }
            })
            .detach();
        }
    }

    fn on_notebook(
        &mut self,
        page: &Entity<NotebookPage>,
        event: &NotebookEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NotebookEvent::Failed(why) => return chrome::alert(why, window, cx),
            NotebookEvent::NewNote => return self.new_note(page.read(cx).tab.clone(), window, cx),
            NotebookEvent::Unnamed if self.history.passing() => {
                return self.step(Step::Back, window, cx);
            }
            NotebookEvent::Unnamed => return,
            _ => {}
        }
        let (NotebookEvent::Open(path) | NotebookEvent::Show(path), Shown::Notebook(page)) =
            (event, &self.shown)
        else {
            return;
        };
        let tab = page.read(cx).tab.clone();
        self.open_here_from(path.clone(), tab, false, window, cx);
    }

    pub fn step(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let Some(to) = self.history.next(step).cloned() else {
            return;
        };
        match (&self.shown, to) {
            (Shown::Note(shell), Screen::Note(v)) => {
                shell.update(cx, |s, cx| s.step_to(step, v, window, cx))
            }
            (_, to) => self.go(to, Move::Step(step), window, cx),
        }
    }

    pub fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_page(Key::Home, window, cx);
    }

    pub(super) fn go(
        &mut self,
        to: Screen,
        how: Move,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Shown::Note(shell) = &self.shown else {
            let here = self.here(cx);
            return self.arrive(to, how, here, window, cx);
        };
        let leave = shell.update(cx, |s, cx| s.leave(window, cx));
        self.pending = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(here) = leave.await else {
                return;
            };
            let _ = this.update_in(cx, |f, window, cx| {
                f.arrive(to, how, Screen::Note(here), window, cx)
            });
        }));
    }

    fn arrive(
        &mut self,
        to: Screen,
        how: Move,
        here: Screen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = match &to {
            Screen::Note(v) => {
                let path = v.path.as_path().to_path_buf();
                return self.open_here(path, how, Some(v.caret), here, window, cx);
            }
            Screen::Dashboard => Shown::Dashboard(self.home(window, cx)),
            Screen::Notebook(listing) => self.page_of(listing.clone(), window, cx),
        };
        self.show(shown, window, cx);
        self.record(how, here, to);
        self.settle_focus(window, cx);
        cx.notify();
    }

    fn record(&mut self, how: Move, here: Screen, to: Screen) {
        match how {
            Move::Step(step) => self.history.stepped(step, here),
            Move::New | Move::Restore => self.history.followed(here, to),
        }
    }

    pub(super) fn open_here(
        &mut self,
        path: PathBuf,
        how: Move,
        caret: Option<usize>,
        here: Screen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read = runtime::spawn_io(cx, move || CanonicalPath::resolve(&path));
        self.pending = Some(cx.spawn_in(window, async move |this, cx| {
            let read = match read.await {
                Ok(path) => {
                    let Ok(load) = cx.update(|window, cx| {
                        let open = focus_elsewhere(&path, window.window_handle(), cx);
                        (!open).then(|| load_note(path.clone(), true, cx))
                    }) else {
                        return;
                    };
                    let Some(load) = load else {
                        return;
                    };
                    load.await
                        .map_err(|e| (super::shown::open_error(path.as_path(), &e), e.kind()))
                }
                Err(e) => Err((e.to_string(), e.kind())),
            };
            let _ = this.update_in(cx, |f, window, cx| {
                f.opened(read, how, caret, here, window, cx)
            });
        }));
    }

    fn opened(
        &mut self,
        read: Result<LoadedNote, (String, ErrorKind)>,
        how: Move,
        caret: Option<usize>,
        here: Screen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.shown, Shown::Note(_)) {
            return;
        }
        match read {
            Ok(loaded) if !focus_elsewhere(&loaded.path, window.window_handle(), cx) => {
                let chosen = !matches!(how, Move::Restore);
                let shell = new_shell(loaded, caret, chosen, window, cx);
                let to = Screen::Note(shell.read(cx).here(cx));
                self.show(Shown::Note(shell), window, cx);
                self.record(how, here, to);
            }
            Ok(_) => {}
            Err((e, kind)) => {
                chrome::alert(&e, window, cx);
                if let Move::Step(step) = how
                    && kind == ErrorKind::NotFound
                {
                    self.history.forget(step);
                }
            }
        }
        self.settle_focus(window, cx);
        cx.notify();
    }

    pub(super) fn open_note(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.here(cx);
        self.open_here(path, Move::New, None, here, window, cx);
    }

    pub(super) fn here(&self, cx: &App) -> Screen {
        match &self.shown {
            Shown::Note(shell) => Screen::Note(shell.read(cx).here(cx)),
            Shown::Dashboard(_) => Screen::Dashboard,
            Shown::Notebook(page) => Screen::Notebook(page.read(cx).listing(cx)),
            Shown::Empty(tab) => Screen::Notebook(super::history::Listing::of(tab.clone())),
        }
    }

    pub fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match &self.shown {
            Shown::Note(shell) => shell.update(cx, |s, cx| s.request_close(window, cx)),
            _ => true,
        }
    }
}

impl Render for Frame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui_kit::Controls::clear(cx);
        let spine = super::spine_tabs::spine(cx);
        let lit = runtime::spine::find(&self.lit(cx), &spine);
        note_page::theme::set(super::spine_tabs::theme(&lit, &spine));
        self.sidebar_works = self.sidebar_works(window, cx);
        let body = self.body_of(&self.shown, cx);
        let below = div()
            .relative()
            .size_full()
            .child(self.columns(body, window, cx))
            .children(self.about_card());
        let page = chrome::framed(below.into_any_element(), window);
        let root = div()
            .key_context("App")
            .size_full()
            .on_action(cx.listener(|f, _: &SaveNow, _, cx| {
                if let Some(shell) = f.shell() {
                    shell.update(cx, |s, cx| s.save_now(cx));
                }
            }))
            .on_action(cx.listener(|f, _: &GoBack, w, cx| f.step(Step::Back, w, cx)))
            .on_action(cx.listener(|f, _: &GoForward, w, cx| f.step(Step::Forward, w, cx)))
            .on_action(cx.listener(|f, _: &GoHome, w, cx| f.go_home(w, cx)))
            .on_action(cx.listener(|f, _: &ToggleDrawer, w, cx| f.toggle_drawer(w, cx)))
            .on_action(cx.listener(|f, _: &NewNote, w, cx| f.new_note(f.lit(cx), w, cx)))
            .on_action(cx.listener(|f, _: &SwitchFocus, w, cx| f.switch_focus(w, cx)))
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.defer(super::registry::request_quit)))
            .child(page);
        chrome::mouse_steps(
            root,
            cx.listener(|f, _, w, cx| f.step(Step::Back, w, cx)),
            cx.listener(|f, _, w, cx| f.step(Step::Forward, w, cx)),
        )
    }
}

fn new_shell(
    loaded: LoadedNote,
    caret: Option<usize>,
    chosen: bool,
    window: &mut Window,
    cx: &mut Context<Frame>,
) -> Entity<Shell> {
    let caret = caret.or_else(|| caret_of(&loaded.path, cx));
    cx.new(|cx| Shell::new(loaded, caret, chosen, window, cx))
}

fn options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(980.), px(840.)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some("Orgarium".into()),
            appears_transparent: true,
            ..Default::default()
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_min_size: Some(size(px(360.), px(240.))),
        app_id: Some("orgarium".into()),
        ..Default::default()
    }
}

fn open_window(
    build: impl FnOnce(&mut Window, &mut Context<Frame>) -> Frame,
    cx: &mut App,
) -> Result<(), String> {
    cx.open_window(options(cx), |window, cx| {
        let frame = cx.new(|cx| build(window, cx));
        let weak = frame.downgrade();
        window.on_window_should_close(cx, move |w, cx| {
            weak.update(cx, |f, cx| f.request_close(w, cx))
                .unwrap_or(true)
        });
        frame
    })
    .map(|_| ())
    .map_err(|e| format!("could not open a window: {e}"))
}

pub fn open_note_window(
    loaded: LoadedNote,
    caret: Option<usize>,
    cx: &mut App,
) -> Result<(), String> {
    open_window(|window, cx| Frame::note(loaded, caret, window, cx), cx)
}

pub fn open_dashboard_window(cx: &mut App) -> Result<(), String> {
    open_window(Frame::dashboard, cx)
}

pub fn show_dashboard(cx: &mut App) {
    let shows = super::registry::frames(cx).into_iter().find(|f| {
        f.read(cx)
            .is_ok_and(|f| matches!(f.shown, Shown::Dashboard(_)))
    });
    match shows {
        Some(w) => _ = w.update(cx, |_, window, _| window.activate_window()),
        None => {
            if let Err(e) = open_dashboard_window(cx) {
                crate::report(e);
            }
        }
    }
    cx.activate(true);
}
