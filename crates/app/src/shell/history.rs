use super::doc::{LoadedNote, load_note};
use super::registry::focus_open_note;
use super::{Arrival, Shell};
use gpui::{App, AsyncWindowContext, Context, EventEmitter, WeakEntity, Window};
use gpui_base::History;
use notebook::{Complete, LinkTarget, PathChange, parse_link};
use runtime::spine::Key;
use runtime::{CanonicalPath, SaveError};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    pub path: CanonicalPath,
    pub caret: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Back,
    Forward,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Note(Visit),
    Dashboard,
    Notebook(Listing),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub tab: Key,
    pub filter: String,
    pub selected: Option<gpui::SharedString>,
}

impl Listing {
    pub fn of(tab: Key) -> Listing {
        Listing {
            tab,
            filter: String::new(),
            selected: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    Followed {
        from: Visit,
        to: Visit,
    },
    Stepped {
        step: Step,
        from: Option<Visit>,
        gone: bool,
    },
}

pub struct Trail {
    screens: History<Screen>,
    passing: bool,
}

impl Trail {
    pub fn new(here: Screen) -> Self {
        let mut history = History::new();
        history.push(here);
        Trail {
            screens: history,
            passing: false,
        }
    }

    pub fn can(&self, step: Step) -> bool {
        match step {
            Step::Back => self.screens.can_back(),
            Step::Forward => self.screens.can_forward(),
        }
    }

    pub fn next(&self, step: Step) -> Option<&Screen> {
        match step {
            Step::Back => self.screens.entries().rev().nth(1),
            Step::Forward => self.screens.forward_entries().next(),
        }
    }

    pub fn replace_current(&mut self, screen: Screen) {
        self.passing = false;
        self.screens.replace_current(screen);
    }

    pub fn pass(&mut self) {
        self.passing = true;
    }

    pub fn passing(&self) -> bool {
        self.passing
    }

    pub fn followed(&mut self, from: Screen, to: Screen) {
        if std::mem::take(&mut self.passing) {
            return self.screens.replace_current(to);
        }
        self.screens.replace_current(from);
        self.screens.push(to);
    }

    pub fn stepped(&mut self, step: Step, from: Screen) {
        let passing = std::mem::take(&mut self.passing);
        self.screens.replace_current(from);
        match step {
            Step::Back => _ = self.screens.back(),
            Step::Forward => _ = self.screens.forward(),
        }
        if passing {
            self.forget(Step::Forward);
        }
    }

    pub fn forget(&mut self, step: Step) {
        let (behind, ahead) = (
            self.screens.entries().len(),
            self.screens.forward_entries().len(),
        );
        let gone = match step {
            Step::Back if behind > 1 => behind - 2,
            Step::Forward if ahead > 0 => behind + ahead - 1,
            _ => return,
        };
        let mut n = 0;
        self.screens.retain(|_| {
            n += 1;
            n - 1 != gone
        });
    }

    pub fn changed(&mut self, change: PathChange) {
        let screen = |s: &Screen| match s {
            Screen::Note(v) => Some(Screen::Note(Visit {
                path: CanonicalPath::from_resolved(change.apply(v.path.as_path())?),
                caret: v.caret,
            })),
            Screen::Notebook(l) => Some(Screen::Notebook(match l.tab.root() {
                Some(root) => Listing {
                    tab: Key::Notebook(change.apply(root).unwrap_or_else(|| root.to_path_buf())),
                    ..l.clone()
                },
                None => l.clone(),
            })),
            Screen::Dashboard => Some(Screen::Dashboard),
        };
        let back: Vec<Screen> = self.screens.entries().filter_map(screen).collect();
        let ahead: Vec<Screen> = self.screens.forward_entries().filter_map(screen).collect();
        let mut next = History::new();
        for s in back.into_iter().chain(ahead.iter().cloned()) {
            next.push(s);
        }
        for _ in 0..ahead.len() {
            let _ = next.back();
        }
        self.screens = next;
    }

    #[cfg(test)]
    pub fn stacks(&self) -> (Vec<&Screen>, Vec<&Screen>) {
        let behind = self.screens.entries().len().saturating_sub(1);
        let back = self.screens.entries().take(behind).collect();
        (back, self.screens.forward_entries().rev().collect())
    }
}

enum NavKind {
    Follow(String),
    Open(PathBuf),
    Restore(PathBuf),
    Show(PathBuf),
    Step(Step, Visit),
}

impl EventEmitter<Moved> for Shell {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed(pub String);

impl EventEmitter<Failed> for Shell {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rescoped;

impl EventEmitter<Rescoped> for Shell {}

impl Shell {
    pub(super) fn here(&self, cx: &App) -> Visit {
        Visit {
            path: self.path.clone(),
            caret: self.page.read(cx).editor.sel.head,
        }
    }

    pub fn follow(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(NavKind::Follow(target.to_owned()), window, cx);
    }

    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(NavKind::Open(path), window, cx);
    }

    pub fn restore(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(NavKind::Restore(path), window, cx);
    }

    /// Opens the note and leaves the keys where they are.
    pub fn show_note(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(NavKind::Show(path), window, cx);
    }

    pub fn step_to(&mut self, step: Step, to: Visit, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(NavKind::Step(step, to), window, cx);
    }

    fn navigate(&mut self, kind: NavKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_leased(cx) {
            return;
        }
        let keys_stay = matches!(kind, NavKind::Show(_));
        let chosen = !matches!(kind, NavKind::Restore(_));
        let (here, from_path) = (self.here(cx), self.path.clone());
        let leave = self
            .store
            .update(cx, |s, cx| s.flush_one(&from_path, false, true, cx));
        self.pending_nav = Some(cx.spawn_in(window, async move |this, cx| {
            let flushed_rev = match leave.await {
                Ok(rev) => rev,
                Err(SaveError::Leased) => return,
                Err(e) => {
                    let _ = this.update(cx, |s, cx| {
                        s.fail(format!("{}: {e}", from_path.file_stem()), cx)
                    });
                    return;
                }
            };
            let leaving = (&from_path, flushed_rev);
            let Some(to) = resolve_nav(&this, kind, leaving, cx).await else {
                return;
            };
            let read = cx
                .update(|_, cx| load_note(to.path.clone(), true, cx))
                .unwrap()
                .await;
            let from = Leaving {
                path: from_path,
                rev: flushed_rev,
                here,
            };
            let _ = this.update_in(cx, |s, window, cx| {
                s.chosen = chosen;
                s.finish_nav(from, to, read, keys_stay, window, cx)
            });
        }));
    }

    fn finish_nav(
        &mut self,
        from: Leaving,
        to: Going,
        read: std::io::Result<LoadedNote>,
        keys_stay: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.still_at(&from.path, from.rev, cx) {
            return;
        }
        if focus_open_note(
            &to.path,
            Some(window.window_handle()),
            to.arrival.clone(),
            cx,
        ) {
            return;
        }
        let (mut moved, mut gone) = (false, false);
        match read {
            Ok(loaded) => {
                self.keys_stay = keys_stay;
                moved = self.commit_open(loaded, to.arrival, window, cx).is_ok();
                self.keys_stay = false;
            }
            Err(e) => {
                self.fail(super::shown::open_error(to.path.as_path(), &e), cx);
                gone = e.kind() == std::io::ErrorKind::NotFound;
            }
        }
        let here = from.here;
        let left = moved.then_some(here.clone());
        match to.step {
            Some(step) => cx.emit(Moved::Stepped {
                step,
                from: left,
                gone,
            }),
            None if moved && self.here(cx) != here => {
                let to = self.here(cx);
                cx.emit(Moved::Followed { from: here, to });
            }
            None => {}
        }
    }
}

struct Leaving {
    path: CanonicalPath,
    rev: u64,
    here: Visit,
}

struct Going {
    path: CanonicalPath,
    arrival: Arrival,
    step: Option<Step>,
}

async fn resolve_nav(
    this: &WeakEntity<Shell>,
    kind: NavKind,
    leaving: (&CanonicalPath, u64),
    cx: &mut AsyncWindowContext,
) -> Option<Going> {
    match kind {
        NavKind::Step(step, to) => Some(Going {
            path: to.path,
            arrival: Arrival::Caret(to.caret),
            step: Some(step),
        }),
        NavKind::Follow(target) => follow(this, target, leaving, cx).await,
        NavKind::Open(raw) | NavKind::Show(raw) | NavKind::Restore(raw) => {
            resolve_canon(this, raw, None, cx).await
        }
    }
}

async fn follow(
    this: &WeakEntity<Shell>,
    target: String,
    leaving: (&CanonicalPath, u64),
    cx: &mut AsyncWindowContext,
) -> Option<Going> {
    let (raw, id) = match parse_link(&target, leaving.0.as_path()) {
        Some(LinkTarget::Id(id)) => {
            let index = complete_index(this, leaving, cx).await?;
            (index.lookup_id(&id).map(Path::to_path_buf), Some(id))
        }
        Some(LinkTarget::File { path, .. }) => (Some(path), None),
        Some(LinkTarget::External(url)) => {
            _ = cx.update(|_, cx| cx.open_url(&url));
            return None;
        }
        None => (None, None),
    };
    let Some(raw) = raw else {
        _ = this.update(cx, |s, cx| s.fail(format!("No note for {target}"), cx));
        return None;
    };
    resolve_canon(this, raw, id, cx).await
}

enum Waited {
    Rescoped,
    Done(Option<Complete>),
}

async fn complete_index(
    this: &WeakEntity<Shell>,
    (path, rev): (&CanonicalPath, u64),
    cx: &mut AsyncWindowContext,
) -> Option<Complete> {
    loop {
        rescoped(this, cx).await?;
        let (tx, rx) = async_channel::bounded(2);
        let (notebook, refreshed, _rescoped) = this
            .update(cx, |s, cx| {
                if !s.still_at(path, rev, cx) {
                    return None;
                }
                let moved = tx.clone();
                let rescoped = cx.subscribe_self(move |_, _: &Rescoped, _| {
                    _ = moved.try_send(Waited::Rescoped);
                });
                let refreshed = s.notebook.update(cx, |nb, cx| nb.when_refreshed(cx));
                Some((s.notebook.clone(), refreshed, rescoped))
            })
            .ok()??;
        let read = notebook.clone();
        let _complete = cx.spawn(async move |cx| {
            refreshed.await;
            let complete = read.update(cx, |nb, cx| nb.complete(cx));
            _ = tx.send(Waited::Done(complete.await)).await;
        });
        let waited = rx.recv().await.ok()?;
        let settled = this.update(cx, |s, cx| {
            let here = s.notebook == notebook && !s.rescoping();
            s.still_at(path, rev, cx).then_some(here)
        });
        match (settled.ok()??, waited) {
            (true, Waited::Done(complete)) => return complete,
            _ => continue,
        }
    }
}

async fn rescoped(this: &WeakEntity<Shell>, cx: &mut AsyncWindowContext) -> Option<()> {
    let (tx, rx) = async_channel::bounded(1);
    let waiting = this
        .update(cx, |s, cx| {
            let done = move |_: &mut Shell, _: &Rescoped, _: &mut Context<Shell>| {
                _ = tx.try_send(());
            };
            s.rescoping().then(|| cx.subscribe_self(done))
        })
        .ok()?;
    if let Some(_rescoping) = waiting {
        rx.recv().await.ok()?;
    }
    Some(())
}

async fn resolve_canon(
    this: &WeakEntity<Shell>,
    raw: PathBuf,
    id: Option<String>,
    cx: &mut AsyncWindowContext,
) -> Option<Going> {
    let raw_c = raw.clone();
    match cx
        .update(|_, cx| runtime::spawn_io(cx, move || CanonicalPath::resolve(&raw_c)))
        .ok()?
        .await
    {
        Ok(path) => Some(Going {
            path,
            arrival: Arrival::Id(id),
            step: None,
        }),
        Err(e) => {
            let _ = this.update(cx, |s, cx| s.fail(super::shown::open_error(&raw, &e), cx));
            None
        }
    }
}
