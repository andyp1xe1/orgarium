//! A window: its frame and header, Back and Forward through what it showed, and the screen it shows now.
use super::dashboard::{Dashboard, DashboardEvent};
use super::doc::{LoadedNote, load_note};
use super::drawer::Drawer;
use super::header::{Control, SwitchFocus};
use super::history::{Listing, Moved, Screen, Step, Trail};
use super::notebook_page::{NotebookEvent, NotebookPage};
use super::registry::{caret_of, focus_existing};
use super::{GoBack, GoForward, GoHome, Quit, SaveNow, Shell, ToggleDrawer, chrome};
use gpui::{
    App, AppContext, Bounds, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Render, Styled, Subscription, Task, TitlebarOptions, Window, WindowBounds,
    WindowDecorations, WindowOptions, div, px, size,
};
use runtime::CanonicalPath;
use std::io::ErrorKind;
use std::path::PathBuf;

/// What a window shows now.
pub(super) enum Shown {
    Note(Entity<Shell>),
    Dashboard(Entity<Dashboard>),
    Notebook(Entity<NotebookPage>),
}

/// How a move enters the trail: one step back or forward, or as a new screen after the one shown.
#[derive(Clone, Copy, Debug)]
pub(super) enum Move {
    Step(Step),
    New,
}

pub struct Frame {
    pub(super) shown: Shown,
    /// What the window showed before and after, with the caret to put back in each note.
    pub(super) history: Trail,
    /// Focus of each header button, in `Control::ALL` order.
    pub(super) controls: Vec<FocusHandle>,
    /// Why the last note asked for from the dashboard did not open.
    pub(super) error: Option<String>,
    pending: Option<Task<()>>,
    _shown_events: Subscription,
    /// The tree of the note's notebook, beside the note.
    pub(super) drawer: Drawer,
}

impl Frame {
    /// A window showing `loaded`, at `caret` or else where it was left.
    pub fn note(
        loaded: LoadedNote,
        caret: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shell = new_shell(loaded, caret, window, cx);
        let here = Screen::Note(shell.read(cx).here(cx));
        let mut frame = Self::showing(Shown::Note(shell), here, window, cx);
        frame.sync_drawer(window, cx);
        frame
    }

    /// A window showing the dashboard.
    pub fn dashboard(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dashboard = cx.new(|cx| Dashboard::new(window, cx));
        Self::showing(Shown::Dashboard(dashboard), Screen::Dashboard, window, cx)
    }

    fn showing(shown: Shown, here: Screen, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let frame = Frame {
            _shown_events: Self::listen(&shown, window, cx),
            shown,
            history: Trail::new(here),
            controls: Control::ALL.iter().map(|_| cx.focus_handle()).collect(),
            error: None,
            pending: None,
            drawer: Drawer::new(cx),
        };
        if let Shown::Dashboard(d) = &frame.shown {
            Dashboard::focus(d, window, cx);
        }
        frame
    }

    fn listen(shown: &Shown, window: &mut Window, cx: &mut Context<Self>) -> Subscription {
        match shown {
            Shown::Note(shell) => cx.subscribe_in(shell, window, Self::on_moved),
            Shown::Dashboard(d) => cx.subscribe_in(d, window, Self::on_dashboard),
            Shown::Notebook(p) => cx.subscribe_in(p, window, Self::on_notebook),
        }
    }

    /// The note the window shows, if it shows one.
    pub fn shell(&self) -> Option<&Entity<Shell>> {
        match &self.shown {
            Shown::Note(shell) => Some(shell),
            _ => None,
        }
    }

    fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self._shown_events = Self::listen(&shown, window, cx);
        (self.shown, self.error) = (shown, None);
        self.sync_drawer(window, cx);
        self.focus_page(window, cx);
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
        let paths = match event {
            DashboardEvent::Open(paths) => paths,
            DashboardEvent::OpenNotebook(root) => {
                let listing = Listing {
                    root: root.clone(),
                    ..Listing::default()
                };
                return self.go(Screen::Notebook(listing), Move::New, window, cx);
            }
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
        _: &Entity<NotebookPage>,
        event: &NotebookEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let NotebookEvent::Open(path) = event;
        let here = self.here(cx);
        self.open_here(path.clone(), Move::New, None, here, window, cx);
    }

    /// Back or Forward, to whatever the window showed there.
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

    /// Home: the dashboard, as a new screen after this one.
    pub fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.shown, Shown::Dashboard(_)) {
            self.go(Screen::Dashboard, Move::New, window, cx);
        }
    }

    /// Show `to` in place of what the window shows, saving the note there and letting it go first.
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

    /// Show `to`, which was not open, and record the move from `here`.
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
            Screen::Dashboard => Shown::Dashboard(cx.new(|cx| Dashboard::new(window, cx))),
            Screen::Notebook(listing) => {
                let listing = listing.clone();
                Shown::Notebook(cx.new(|cx| NotebookPage::new(listing, window, cx)))
            }
        };
        self.show(shown, window, cx);
        self.record(how, here, to);
        self.settle_focus(window, cx);
        cx.notify();
    }

    fn record(&mut self, how: Move, here: Screen, to: Screen) {
        match how {
            Move::Step(step) => self.history.stepped(step, here),
            Move::New => self.history.followed(here, to),
        }
    }

    /// Open the note at `path` in place of what the window shows, or bring forward the window that has it. It opens
    /// at `caret`, else where it was left, and a step to a note that is gone drops it from the trail.
    fn open_here(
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
                    let Ok(load) = cx.update(|_, cx| {
                        (!focus_existing(&path, cx)).then(|| load_note(path.clone(), true, cx))
                    }) else {
                        return;
                    };
                    let Some(load) = load else {
                        return;
                    };
                    load.await.map_err(|e| (format!("{path}: {e}"), e.kind()))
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
            Ok(loaded) if !focus_existing(&loaded.path, cx) => {
                let shell = new_shell(loaded, caret, window, cx);
                let to = Screen::Note(shell.read(cx).here(cx));
                self.show(Shown::Note(shell), window, cx);
                self.record(how, here, to);
            }
            Ok(_) => {}
            Err((e, kind)) => {
                self.error = Some(e);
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

    /// Open the note at `path` in place of what the window shows, as a new screen after it.
    pub(super) fn open_note(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.here(cx);
        self.open_here(path, Move::New, None, here, window, cx);
    }

    /// What the window shows now, as the trail keeps it.
    fn here(&self, cx: &App) -> Screen {
        match &self.shown {
            Shown::Note(shell) => Screen::Note(shell.read(cx).here(cx)),
            Shown::Dashboard(_) => Screen::Dashboard,
            Shown::Notebook(page) => Screen::Notebook(page.read(cx).listing(cx)),
        }
    }

    /// Close the window: a note's is saved first, asking if it does not save. True if it closes now.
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
        let body = match &self.shown {
            Shown::Note(shell) => shell.clone().into_any_element(),
            Shown::Dashboard(d) => d.clone().into_any_element(),
            Shown::Notebook(p) => p.clone().into_any_element(),
        };
        let below = self.columns(body, window, cx);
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
    window: &mut Window,
    cx: &mut Context<Frame>,
) -> Entity<Shell> {
    let caret = caret.or_else(|| caret_of(&loaded.path, cx));
    cx.new(|cx| Shell::new(loaded.path, loaded.scope, loaded.base, caret, window, cx))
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

/// Open a window showing `loaded`, at `caret` or else where it was left.
pub fn open_note_window(
    loaded: LoadedNote,
    caret: Option<usize>,
    cx: &mut App,
) -> Result<(), String> {
    open_window(|window, cx| Frame::note(loaded, caret, window, cx), cx)
}

/// Open a window showing the dashboard.
pub fn open_dashboard_window(cx: &mut App) -> Result<(), String> {
    open_window(Frame::dashboard, cx)
}

/// Bring forward a window that shows the dashboard, or open one.
pub fn show_dashboard(cx: &mut App) {
    let shows = cx.windows().into_iter().find(|w| {
        w.downcast::<Frame>()
            .and_then(|f| {
                f.read(cx)
                    .ok()
                    .map(|f| matches!(f.shown, Shown::Dashboard(_)))
            })
            .unwrap_or(false)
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
