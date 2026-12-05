//! Back and forward through the notes followed links led to, as in a browser.
use super::doc::load_note;
use super::registry::focus_open_note;
use super::{Arrival, Shell};
use gpui::{Context, Window};
use notebook::{LinkTarget, parse_link};
use runtime::{CanonicalPath, SaveError};
use std::path::PathBuf;

/// A note left, and the caret to put back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    pub path: CanonicalPath,
    pub caret: usize,
}

/// Which way to move through the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Back,
    Forward,
}

/// The notes behind and ahead of the open one, the nearest last.
#[derive(Default)]
pub struct History {
    pub back: Vec<Visit>,
    pub forward: Vec<Visit>,
}

impl History {
    pub fn can(&self, step: Step) -> bool {
        !self.stack(step).is_empty()
    }

    pub fn next(&self, step: Step) -> Option<&Visit> {
        self.stack(step).last()
    }

    pub fn followed(&mut self, from: Visit) {
        self.back.push(from);
        self.forward.clear();
    }

    pub fn stepped(&mut self, step: Step, from: Visit) {
        let (to, other) = match step {
            Step::Back => (&mut self.back, &mut self.forward),
            Step::Forward => (&mut self.forward, &mut self.back),
        };
        to.pop();
        other.push(from);
    }

    pub fn forget(&mut self, step: Step) {
        match step {
            Step::Back => self.back.pop(),
            Step::Forward => self.forward.pop(),
        };
    }

    fn stack(&self, step: Step) -> &Vec<Visit> {
        match step {
            Step::Back => &self.back,
            Step::Forward => &self.forward,
        }
    }
}

enum NavKind {
    Follow(String),
    Step(Step, Visit),
    /// A note the dashboard opened, at its caret from the recent list.
    Open(CanonicalPath),
}

impl Shell {
    fn here(&self, cx: &Context<Self>) -> Visit {
        Visit {
            path: self.path.clone(),
            caret: self.page.read(cx).editor.sel.head,
        }
    }

    fn resolve_target(
        &mut self,
        target: &str,
        cx: &mut Context<Self>,
    ) -> Option<(PathBuf, Option<String>)> {
        let snap = self.notebook.read(cx).snapshot();
        match parse_link(target, self.path.as_path()) {
            Some(LinkTarget::Id(id)) => match snap.lookup_id(&id) {
                Some(path) => Some((path.to_path_buf(), Some(id))),
                None if !snap.is_ready() => {
                    self.fail("Still indexing notebook...".into(), cx);
                    None
                }
                None => {
                    self.fail(format!("No note for {target}"), cx);
                    None
                }
            },
            Some(LinkTarget::File(path)) => Some((path, None)),
            Some(LinkTarget::External(url)) => {
                cx.open_url(&url);
                None
            }
            None => {
                self.fail(format!("No note for {target}"), cx);
                None
            }
        }
    }

    /// Follow a link: notes open here asynchronously (or focus the window that already owns them).
    pub fn follow(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(NavKind::Follow(target.to_owned()), window, cx);
    }

    /// Open `note` here, where its caret was, as following a link does.
    pub fn open_here(&mut self, note: CanonicalPath, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(NavKind::Open(note), window, cx);
    }

    /// Go back or forward a note; a missing file leaves history, an unreadable one stays. The dashboard is behind the
    /// first note, and while it shows, only the step back to the note goes anywhere.
    pub fn step(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(desk) = &self.desk {
            let view = desk.view.clone();
            let left_page =
                step == Step::Back && view.update(cx, |home, cx| home.close_notebook(window, cx));
            if !left_page && desk.leave == step {
                self.hide_desk(window, cx);
            }
            return;
        }
        match self.history.next(step).cloned() {
            Some(to) => self.navigate(NavKind::Step(step, to), window, cx),
            None if step == Step::Back => self.show_desk(Step::Forward, window, cx),
            None => {}
        }
    }

    fn navigate(&mut self, kind: NavKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.read(cx).is_leased(&self.path) {
            return;
        }
        let (self_id, here, from_path) = (cx.entity_id(), self.here(cx), self.path.clone());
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
            let (path, arrival, step_dir) = match kind {
                NavKind::Follow(target) => {
                    let Some((raw, id)) = this
                        .update(cx, |s, cx| s.resolve_target(&target, cx))
                        .ok()
                        .flatten()
                    else {
                        return;
                    };
                    let raw_c = raw.clone();
                    match cx
                        .update(|_, cx| {
                            runtime::spawn_io(cx, move || CanonicalPath::resolve(&raw_c))
                        })
                        .unwrap()
                        .await
                    {
                        Ok(p) => (p, Arrival::Id(id), None),
                        Err(e) => {
                            let _ = this
                                .update(cx, |s, cx| s.fail(format!("{}: {e}", raw.display()), cx));
                            return;
                        }
                    }
                }
                NavKind::Step(step, to) => (to.path, Arrival::Caret(to.caret), Some(step)),
                NavKind::Open(note) => {
                    let caret = cx.update(|_, cx| crate::shell::caret_of(&note, cx));
                    (
                        note,
                        Arrival::Caret(caret.ok().flatten().unwrap_or(0)),
                        None,
                    )
                }
            };
            if cx
                .update(|_, cx| focus_open_note(&path, Some(self_id), arrival.clone(), cx))
                .unwrap_or(false)
            {
                return;
            }
            let read = cx
                .update(|_, cx| load_note(path.clone(), true, cx))
                .unwrap()
                .await;
            let _ = this.update_in(cx, |s, window, cx| {
                if !s.still_at(&from_path, flushed_rev, cx) {
                    return;
                }
                match read {
                    Ok(loaded) => {
                        if s.commit_open(loaded, arrival, window, cx).is_ok() {
                            s.hide_desk(window, cx);
                            match step_dir {
                                Some(step) => s.history.stepped(step, here),
                                None if s.here(cx) != here => s.history.followed(here),
                                None => {}
                            }
                        }
                    }
                    Err(e) => {
                        s.fail(format!("{path}: {e}"), cx);
                        if let Some(step) = step_dir
                            && e.kind() == std::io::ErrorKind::NotFound
                        {
                            s.history.forget(step);
                        }
                    }
                }
                if step_dir.is_some() {
                    s.settle_focus(window, cx);
                }
            });
        }));
    }
}
