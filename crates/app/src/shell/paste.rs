use super::files::{self, Failed, Spot};
use super::notebook_commands::Row;
use super::notebook_tree::NotebookTree;
use super::registry::acquire_notebook;
use super::settings::{ConfigChanged, Settings};
use gpui::{
    App, AsyncWindowContext, Context, Entity, Global, PromptLevel, Task, WeakEntity, Window,
};
use notebook::{Complete, PathChange, Scope};
use runtime::{Kind, Lands, Links, Move, MovePath, Moving, Notebook};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// A note or folder held to be put somewhere, by a cut, a copy, or a drag.
#[derive(Clone, Debug)]
pub(super) struct Clip {
    row: Row,
    notebook: Entity<Notebook>,
    how: How,
    token: Rc<()>,
}

impl Clip {
    pub(super) fn path(&self) -> &Path {
        self.row.path()
    }

    fn came_from(&self, tree: &NotebookTree, cx: &App) -> bool {
        self.notebook.read(cx).root() == tree.root
    }

    pub(super) fn to(self, to: Entity<Notebook>, dir: PathBuf) -> Put {
        Put {
            row: self.row,
            notebook: self.notebook,
            to,
            dir,
            how: self.how,
            token: self.token,
        }
    }

    fn is(&self, put: &Put) -> bool {
        Rc::ptr_eq(&self.token, &put.token)
    }
}

#[derive(Default)]
pub(super) struct Held(Option<Clip>);

impl Global for Held {}

fn held(cx: &App) -> Option<Clip> {
    cx.try_global::<Held>().and_then(|h| h.0.clone())
}

pub(super) fn let_go(cx: &mut App) {
    cx.set_global(Held(None));
}

fn let_go_of(put: &Put, cx: &mut App) {
    if put.how == How::Cut && held(cx).is_some_and(|c| c.is(put)) {
        let_go(cx);
    }
}

fn still_held(put: Put, cx: &App) -> Option<Put> {
    match put.how {
        How::Drag => Some(put),
        How::Cut | How::Copy => {
            let clip = held(cx).filter(|c| c.is(&put))?;
            Some(Put {
                row: clip.row,
                ..put
            })
        }
    }
}

pub(super) fn subscribe(settings: &Entity<Settings>, cx: &mut App) {
    cx.subscribe(settings, |_, change: &ConfigChanged, cx| {
        let gone = held(cx).is_some_and(|c| change.root_removed(c.notebook.read(cx).root()));
        if gone {
            let_go(cx);
        }
    })
    .detach();
}

pub(super) fn follow(change: PathChange, cx: &mut App) {
    let Some(mut clip) = held(cx) else {
        return;
    };
    let kept = change.follow(clip.row.path_mut());
    cx.set_global(Held(kept.then_some(clip)));
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum How {
    Drag,
    Cut,
    Copy,
}

impl How {
    pub(super) fn kind(self) -> Kind {
        match self {
            How::Drag | How::Cut => Kind::Move,
            How::Copy => Kind::Copy,
        }
    }
}

pub(super) struct Put {
    pub row: Row,
    pub notebook: Entity<Notebook>,
    pub to: Entity<Notebook>,
    pub dir: PathBuf,
    pub how: How,
    token: Rc<()>,
}

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    KeepBoth,
    Replace,
    Rename,
}

impl NotebookTree {
    pub(super) fn clip(&self, id: &str, how: How) -> Option<Clip> {
        let notebook = self.notebook().clone();
        let token = Rc::new(());
        self.row(id).map(|row| Clip {
            row,
            notebook,
            how,
            token,
        })
    }

    pub(super) fn hold(&mut self, id: &str, how: How, cx: &mut Context<Self>) {
        if let Some(clip) = self.clip(id, how) {
            cx.set_global(Held(Some(clip)));
        }
    }

    pub(super) fn mark_cut(&mut self, cx: &mut Context<Self>) {
        let cut = held(cx).filter(|c| c.how == How::Cut && c.came_from(self, cx));
        let cut = cut.map(|c| self.id(&c.row));
        self.list.update(cx, |l, cx| l.set_cut(cut, cx));
    }

    pub(super) fn can_paste(&self, dir: &Path, cx: &App) -> bool {
        let dir = self
            .hands_off(cx)
            .map_or_else(|| dir.to_path_buf(), |put| put.dir);
        held(cx).is_some_and(|clip| {
            runtime::check_move_path(clip.row.path(), &dir) != MovePath::Impossible
        })
    }

    pub(super) fn paste(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clip) = held(cx) else {
            return;
        };
        let put = match self.hands_off(cx) {
            Some(put) => clip.to(acquire_notebook(Scope::Folder(put.root), cx), put.dir),
            None => clip.to(self.notebook().clone(), dir),
        };
        self.put(put, window, cx);
    }

    fn shows(&self, put: &Put) -> bool {
        put.to == *self.notebook() && put.dir.starts_with(&self.folder)
    }

    pub(super) fn put(&mut self, put: Put, window: &mut Window, cx: &mut Context<Self>) {
        let both = Notebook::complete_both(&put.notebook, &put.to, cx);
        self.pending_put = Some(cx.spawn_in(window, async move |this, cx| {
            let both = both.await;
            _ = this.update_in(cx, |p, window, cx| {
                let Some(put) = still_held(put, cx) else {
                    return;
                };
                match both {
                    Some((from, to)) => p.put_into(put, &from, &to, window, cx),
                    None => p.fail("The notebook could not be read.".into(), cx),
                }
            });
        }));
    }

    fn put_into(
        &mut self,
        put: Put,
        from_index: &Complete,
        to_index: &Complete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moving = Moving {
            from: put.row.path(),
            dir: &put.dir,
            kind: put.how.kind(),
            from_index,
            to_index,
        };
        match runtime::check_move(moving) {
            Move::Ok(target) => self.place(
                put,
                files::rewrite_links(),
                Spot::Exact(target),
                None,
                None,
                window,
                cx,
            ),
            Move::Clash {
                target,
                existing,
                can_replace,
            } => self.clash(
                put,
                files::rewrite_links(),
                target,
                existing,
                can_replace,
                window,
                cx,
            ),
            Move::CrossNotebook {
                target,
                breaks,
                lands,
            } => self.cross(put, target, lands, breaks, window, cx),
            Move::NoOp => let_go_of(&put, cx),
            Move::Impossible => {}
        }
    }

    fn cross(
        &mut self,
        put: Put,
        target: PathBuf,
        lands: Lands,
        breaks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            if breaks > 0 && !confirm(breaks, put.how, &this, cx).await {
                return;
            }
            _ = this.update_in(cx, |p, window, cx| match lands {
                Lands::Free => p.place(
                    put,
                    Links::AsWritten,
                    Spot::Exact(target),
                    None,
                    None,
                    window,
                    cx,
                ),
                Lands::Clash {
                    existing,
                    can_replace,
                } => p.clash(
                    put,
                    Links::AsWritten,
                    target,
                    existing,
                    can_replace,
                    window,
                    cx,
                ),
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn clash(
        &mut self,
        put: Put,
        links: Links,
        target: PathBuf,
        existing: PathBuf,
        can_replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let can_rename = self.shows(&put) && (matches!(put.row, Row::Note(_)) || self.tree());
        let answers = clash_answers(can_replace, can_rename);
        cx.spawn_in(window, async move |this, cx| {
            let Some(choice) = ask(&name(put.row.path()), answers, &this, cx).await else {
                return;
            };
            let (spot, replace) = match choice {
                Choice::Replace => (Spot::Exact(target), Some(existing)),
                Choice::KeepBoth | Choice::Rename => (Spot::Free(put.dir.clone()), None),
            };
            _ = this.update_in(cx, |p, window, cx| {
                p.place(put, links, spot, replace, Some(choice), window, cx)
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        put: Put,
        links: Links,
        spot: Spot,
        replace: Option<PathBuf>,
        choice: Option<Choice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (here, there) = (
            put.to.read(cx).root().to_path_buf(),
            put.notebook.read(cx).root().to_path_buf(),
        );
        let replace = replace.map(|old| files::trash_path(here.clone(), old, cx));
        let (from, how, then) = (put.row.path().clone(), put.how, links.clone());
        let task: Task<Result<PathBuf, Failed>> = cx.spawn(async move |_, cx| {
            if let Some(replace) = replace {
                replace.await?;
            }
            match how {
                How::Copy => {
                    cx.update(|cx| files::copy_path(from, spot, links, cx))
                        .await
                }
                How::Drag | How::Cut => {
                    cx.update(|cx| files::move_path(there, from, spot, links, cx))
                        .await
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let done = task.await;
            _ = this.update_in(cx, |p, window, cx| {
                p.placed(put, then, done, choice, window, cx)
            });
        })
        .detach();
    }

    fn placed(
        &mut self,
        put: Put,
        links: Links,
        done: Result<PathBuf, Failed>,
        choice: Option<Choice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match done {
            Ok(to) => {
                let_go_of(&put, cx);
                if self.shows(&put) {
                    let id = self.id(&put.row.at(to));
                    self.show(cx);
                    let rename =
                        choice == Some(Choice::Rename) && self.list.read(cx).editing().is_none();
                    let mut shown = self.list.update(cx, |l, cx| l.select(&id, cx));
                    if !shown && rename && self.unfilter(window, cx) {
                        self.resort(cx);
                        shown = self.list.update(cx, |l, cx| l.select(&id, cx));
                    }
                    if shown && rename {
                        self.start_rename(&id, window, cx);
                    }
                }
            }
            Err(Failed::Taken { at: existing, .. }) => {
                let target = put.dir.join(name(put.row.path()));
                let can_replace = !put.row.path().starts_with(&existing);
                self.clash(put, links, target, existing, can_replace, window, cx)
            }
            Err(Failed::Gone(_)) => {
                let_go_of(&put, cx);
                self.fail(
                    format!("{} is no longer there to paste.", name(put.row.path())),
                    cx,
                );
            }
            Err(why) => self.fail(why.to_string(), cx),
        }
    }
}

async fn confirm(
    breaks: usize,
    how: How,
    this: &WeakEntity<NotebookTree>,
    cx: &mut AsyncWindowContext,
) -> bool {
    let anyway = match how {
        How::Copy => "Copy anyway",
        How::Drag | How::Cut => "Move anyway",
    };
    let plural = if breaks == 1 { "" } else { "s" };
    let asked = this.update_in(cx, |_, window, cx| {
        let asked = format!("{breaks} link{plural} will break");
        let detail = Some("Links into the other notebook are left as they are.");
        window.prompt(
            PromptLevel::Warning,
            &asked,
            detail,
            &[anyway, "Cancel"],
            cx,
        )
    });
    match asked {
        Ok(answer) => answer.await == Ok(0),
        Err(_) => false,
    }
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

type Answers = (Vec<(&'static str, Choice)>, Option<&'static str>);

fn clash_answers(can_replace: bool, can_rename: bool) -> Answers {
    let answers = [
        ("Keep both", Choice::KeepBoth),
        ("Replace", Choice::Replace),
        ("Rename", Choice::Rename),
    ];
    let offered = |c: Choice| match c {
        Choice::KeepBoth => true,
        Choice::Replace => can_replace,
        Choice::Rename => can_rename,
    };
    let detail = can_replace.then_some("Replace puts the one there in the trash.");
    let answers = answers.into_iter().filter(|(_, c)| offered(*c)).collect();
    (answers, detail)
}

async fn ask(
    name: &str,
    (answers, detail): Answers,
    this: &WeakEntity<NotebookTree>,
    cx: &mut AsyncWindowContext,
) -> Option<Choice> {
    let labels: Vec<&str> = answers.iter().map(|(l, _)| *l).chain(["Cancel"]).collect();
    let answer = this
        .update_in(cx, |_, window, cx| {
            let asked = format!("{name} is there already");
            window.prompt(PromptLevel::Warning, &asked, detail, &labels, cx)
        })
        .ok()?;
    answers.get(answer.await.ok()?).map(|(_, c)| *c)
}
