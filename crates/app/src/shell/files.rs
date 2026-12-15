use super::frame::{Frame, Shown};
use super::history::{Listing, Screen};
use super::move_links::snapshot_for_rewrite;
use super::registry::{
    acquire_notebook, bin, changed, frames, live_notebooks, live_shell_at, notebooks_holding, store,
};
use super::settings::roots;
use gpui::{App, AsyncApp, Context, Entity, Task, Window};
use notebook::{Complete, PathChange, Scope};
use runtime::spine::Key;
use runtime::{CanonicalPath, Links, Notebook};
use std::path::{Path, PathBuf};

pub(super) fn create_named_note(
    dir: PathBuf,
    name: String,
    cx: &mut App,
) -> Task<Result<PathBuf, String>> {
    let made = runtime::spawn_io(cx, move || {
        let (path, text) = runtime::create_named_note(&dir, &name)?;
        let below_title = text.find('\n').map_or(text.len(), |at| at + 1);
        let canon = CanonicalPath::resolve(&path).map_err(|e| e.to_string())?;
        Ok::<_, String>((canon, below_title))
    });
    cx.spawn(async move |cx| {
        let (canon, caret) = made.await?;
        cx.update(|cx| super::registry::opened(&canon, caret, cx));
        let path = canon.into_path_buf();
        let folders = path.parent().map(Path::to_path_buf).into_iter().collect();
        let files = vec![path.clone()];
        arrived(
            runtime::Arrivals {
                files,
                folders,
                others: Vec::new(),
            },
            cx,
        )
        .await;
        Ok(path)
    })
}

pub(super) fn create_folder(dir: PathBuf, cx: &mut App) -> Task<Result<PathBuf, String>> {
    let made = runtime::spawn_io(cx, move || {
        runtime::create_folder(&dir).map_err(|e| e.to_string())
    });
    cx.spawn(async move |cx| {
        let path = made.await?;
        cx.update(|cx| {
            let arrivals = runtime::Arrivals {
                folders: vec![path.clone()],
                ..Default::default()
            };
            for nb in notebooks_holding([path.as_path()], cx) {
                nb.update(cx, |n, cx| n.record_arrived(&arrivals, cx));
            }
        });
        Ok(path)
    })
}

pub(super) fn discard_new_folder(
    root: PathBuf,
    path: PathBuf,
    cx: &mut App,
) -> Task<Result<(), String>> {
    let p = path.clone();
    let removed = runtime::spawn_io(cx, move || {
        runtime::remove_empty_folder(&p).map_err(|e| e.to_string())
    });
    cx.spawn(async move |cx| {
        removed.await?;
        cx.update(|cx| {
            for nb in live_notebooks(cx) {
                nb.update(cx, |n, cx| _ = n.record_removed(&path, cx));
            }
            paths_changed(PathChange::Removed(&path), &root, cx);
        });
        Ok(())
    })
}

pub(super) fn rename_title(
    path: PathBuf,
    new_title: String,
    cx: &mut App,
) -> Task<Result<PathBuf, String>> {
    let new_title = match notebook::check_title(&new_title) {
        Ok(title) => title.to_owned(),
        Err(e) => return Task::ready(Err(e)),
    };
    cx.spawn(async move |cx| rename_title_async(path, new_title, cx).await)
}

async fn rename_title_async(
    path: PathBuf,
    new_title: String,
    cx: &mut AsyncApp,
) -> Result<PathBuf, String> {
    let (shell, leased) = cx.update(|cx| {
        let shell = live_shell_at(&path, cx);
        let leased = shell.as_ref().is_some_and(|s| s.read(cx).is_leased(cx));
        (shell, leased)
    });
    if leased {
        return Err("Close the open popup in the note first.".into());
    }
    apply_title_update(&path, shell, &new_title, cx).await?;
    cx.update(refresh_dashboards);
    Ok(path)
}

async fn apply_title_update(
    path: &Path,
    shell: Option<Entity<super::Shell>>,
    new_title: &str,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    if let Some(shell) = shell {
        cx.update(|cx| {
            let page = shell.read(cx).page.clone();
            let edits = notebook::set_title_edits(page.read(cx).text(), new_title);
            if !edits.is_empty() {
                page.update(cx, |p, cx| p.apply_edits(&edits, cx));
                let doc = page.read(cx).editor.note.doc().clone();
                let canon = shell.read(cx).path.clone();
                shell.update(cx, |s, cx| {
                    s.last_title = s.title(cx);
                    s.notebook
                        .update(cx, |nb, cx| _ = nb.update_from_doc(&canon, &doc, cx));
                    cx.notify();
                });
            }
        });
        return Ok(());
    }
    let (p, t) = (path.to_path_buf(), new_title.to_owned());
    let updated = cx
        .update(|cx| runtime::spawn_io(cx, move || runtime::rewrite_closed_title(&p, &t)))
        .await
        .map_err(|e| e.to_string())?;
    if updated.is_some() {
        refresh_indexed(vec![path.to_path_buf()], cx).await;
    }
    Ok(())
}

pub(super) fn rename_file(
    root: PathBuf,
    path: PathBuf,
    new_name: String,
    is_note: bool,
    cx: &mut App,
) -> Task<Result<PathBuf, String>> {
    let next = match notebook::renamed_path(&path, &new_name, is_note) {
        Ok(to) if to == path => return Task::ready(Ok(path)),
        Ok(to) => to,
        Err(e) => return Task::ready(Err(e)),
    };
    let spot = Spot::Exact(next);
    cx.spawn(async move |cx| {
        let links = rewrite_links();
        let moved = move_path_async(root, path, spot, links, cx).await;
        moved.map_err(|e| e.to_string())
    })
}

pub(super) fn rewrite_links() -> Links {
    Links::Rewrite {
        home: notebook::home_dir(),
    }
}

pub(super) enum Spot {
    Exact(PathBuf),
    Free(PathBuf),
}

#[derive(Debug)]
pub(super) enum Failed {
    Taken { at: PathBuf, why: String },
    Gone(String),
    Other(String),
}

impl Failed {
    fn of(e: std::io::Error, from: &Path, at: Option<&Path>) -> Failed {
        match (e.kind(), at) {
            (std::io::ErrorKind::AlreadyExists, Some(at)) => Failed::Taken {
                at: runtime::clash_on_disk(Some(from), at).unwrap_or_else(|| at.into()),
                why: e.to_string(),
            },
            (std::io::ErrorKind::NotFound, _) if runtime::is_gone(from) => {
                Failed::Gone(e.to_string())
            }
            _ => Failed::Other(e.to_string()),
        }
    }
}

impl From<String> for Failed {
    fn from(why: String) -> Self {
        Failed::Other(why)
    }
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Failed::Taken { why, .. } | Failed::Gone(why) | Failed::Other(why) => f.write_str(why),
        }
    }
}

pub(super) fn move_path(
    root: PathBuf,
    from: PathBuf,
    spot: Spot,
    links: Links,
    cx: &mut App,
) -> Task<Result<PathBuf, Failed>> {
    cx.spawn(async move |cx| move_path_async(root, from, spot, links, cx).await)
}

async fn move_path_async(
    root: PathBuf,
    from: PathBuf,
    spot: Spot,
    links: Links,
    cx: &mut AsyncApp,
) -> Result<PathBuf, Failed> {
    let waited = match links {
        Links::Rewrite { home } => Some((home, complete_at(&root, cx).await?)),
        Links::AsWritten => None,
    };
    save_open_under(&from, "moving", cx).await?;
    let f = from.clone();
    let to = cx
        .update(|cx| {
            runtime::spawn_io(cx, move || match spot {
                Spot::Exact(to) => runtime::rename_no_overwrite(&f, &to)
                    .map_err(|e| Failed::of(e, &f, Some(&to)))
                    .map(|()| to),
                Spot::Free(dir) => {
                    runtime::move_free(&f, &dir).map_err(|e| Failed::of(e, &f, None))
                }
            })
        })
        .await?;
    let relink = cx.update(|cx| {
        let relink = waited.map(|(home, (nb, waited))| {
            let index = nb.read(cx).snapshot().complete().unwrap_or(waited);
            (home, snapshot_for_rewrite(&index, cx))
        });
        store(cx).update(cx, |s, cx| _ = s.rebind_under(&from, &to, cx));
        let notebooks = live_notebooks(cx);
        let mut arrivals = runtime::Arrivals::default();
        for nb in &notebooks {
            let departed = nb.update(cx, |n, cx| n.record_moved(&from, &to, cx));
            arrivals.files.extend(departed.files);
            arrivals.folders.extend(departed.folders);
            arrivals.others.extend(departed.others);
        }
        let arriving = (arrivals.files.iter())
            .chain(&arrivals.folders)
            .chain(&arrivals.others);
        for nb in notebooks_holding(arriving.map(PathBuf::as_path), cx) {
            nb.update(cx, |n, cx| n.record_arrived(&arrivals, cx));
        }
        let change = PathChange::Moved {
            from: &from,
            to: &to,
        };
        paths_changed(change, &root, cx);
        refresh_dashboards(cx);
        relink
    });
    if let Some((home, before)) = relink {
        super::move_links::rewrite_after_move(before, &from, &to, home, cx).await;
    }
    Ok(to)
}

async fn complete_at(
    root: &Path,
    cx: &mut AsyncApp,
) -> Result<(Entity<Notebook>, Complete), Failed> {
    let scope = Scope::Folder(root.to_path_buf());
    let notebook = cx.update(|cx| acquire_notebook(scope, cx));
    let complete = notebook.update(cx, |n, cx| n.complete(cx)).await;
    let complete =
        complete.ok_or_else(|| Failed::Other("The notebook could not be read.".into()))?;
    Ok((notebook, complete))
}

async fn save_open_under(path: &Path, doing: &str, cx: &mut AsyncApp) -> Result<(), String> {
    let open_under = cx.update(|cx| store(cx).read(cx).open_paths_under(path));
    if open_under.is_empty() {
        return Ok(());
    }
    let flush = cx.update(|cx| store(cx).update(cx, |s, cx| s.flush(open_under, false, true, cx)));
    flush
        .await
        .map(|_| ())
        .map_err(|(_, e)| format!("Could not save open note before {doing}: {e}"))
}

pub(super) fn copy_path(
    from: PathBuf,
    spot: Spot,
    links: Links,
    cx: &mut App,
) -> Task<Result<PathBuf, Failed>> {
    cx.spawn(async move |cx| {
        save_open_under(&from, "copying", cx).await?;
        let copied = cx
            .update(|cx| {
                runtime::spawn_io(cx, move || match spot {
                    Spot::Exact(to) => runtime::copy_as(&from, &to, &links)
                        .map_err(|e| Failed::of(e, &from, Some(&to))),
                    Spot::Free(dir) => runtime::copy_free(&from, &dir, &links)
                        .map_err(|e| Failed::of(e, &from, None)),
                })
            })
            .await?;
        let (files, folders) = (copied.files, copied.folders);
        arrived(
            runtime::Arrivals {
                files,
                folders,
                others: Vec::new(),
            },
            cx,
        )
        .await;
        cx.update(refresh_dashboards);
        Ok(copied.to)
    })
}

async fn arrived(arrivals: runtime::Arrivals, cx: &mut AsyncApp) {
    let waiters: Vec<_> = cx.update(|cx| {
        let arriving = (arrivals.files.iter()).chain(&arrivals.folders);
        let holding = notebooks_holding(arriving.map(PathBuf::as_path), cx);
        let arrive = |nb: Entity<Notebook>| {
            nb.update(cx, |n, cx| {
                n.record_arrived(&arrivals, cx);
                n.when_refreshed(cx)
            })
        };
        holding.into_iter().map(arrive).collect()
    });
    for w in waiters {
        w.await;
    }
}

pub(super) async fn refresh_indexed(paths: Vec<PathBuf>, cx: &mut AsyncApp) {
    let waiters: Vec<_> = cx.update(|cx| {
        live_notebooks(cx)
            .into_iter()
            .filter_map(|nb| {
                let scope = nb.read(cx).scope();
                let hits: Vec<_> = paths.iter().filter(|p| scope.holds(p)).cloned().collect();
                (!hits.is_empty()).then(|| {
                    nb.update(cx, |n, cx| {
                        n.refresh_paths(hits, cx);
                        n.when_refreshed(cx)
                    })
                })
            })
            .collect()
    });
    for w in waiters {
        w.await;
    }
}

pub(super) fn trash_path(root: PathBuf, path: PathBuf, cx: &mut App) -> Task<Result<(), String>> {
    cx.spawn(async move |cx| {
        let open_under = cx.update(|cx| store(cx).read(cx).open_paths_under(&path));
        if !open_under.is_empty() {
            let leased = cx.update(|cx| {
                let s = store(cx);
                let st = s.read(cx);
                open_under.iter().any(|p| st.is_leased(p))
            });
            if leased {
                return Err("Close the open popup in the note first.".into());
            }
            let flush = cx.update(|cx| {
                store(cx).update(cx, |s, cx| s.flush(open_under.clone(), false, true, cx))
            });
            let _ = flush.await;
        }
        let (p, test_bin) = (path.clone(), cx.update(|cx| bin(cx)));
        cx.update(|cx| runtime::spawn_io(cx, move || runtime::to_trash(&p, test_bin.as_deref())))
            .await?;
        cx.update(|cx| {
            store(cx).update(cx, |s, _| _ = s.discard_under(&path));
            for nb in live_notebooks(cx) {
                nb.update(cx, |n, cx| _ = n.record_removed(&path, cx));
            }
            paths_changed(PathChange::Removed(&path), &root, cx);
            refresh_dashboards(cx);
        });
        Ok(())
    })
}

fn paths_changed(change: PathChange, root: &Path, cx: &mut App) {
    changed(change, cx);
    super::paste::follow(change, cx);
    for frame in frames(cx) {
        let _ = frame.update(cx, |f, window, cx| {
            f.on_path_changed(change, root, window, cx)
        });
    }
}

pub(super) fn refresh_dashboards(cx: &mut App) {
    for frame in frames(cx) {
        let _ = frame.update(cx, |f, _, cx| f.refresh_home(cx));
    }
}

impl Frame {
    fn on_path_changed(
        &mut self,
        change: PathChange,
        root: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history.changed(change);
        self.drawer
            .left_on_note
            .retain(|_, note| change.follow(note));
        match change {
            PathChange::Moved { from, to } => self.follow_move(from, to, cx),
            PathChange::Removed(path) => self.leave_removed(path, root, window, cx),
        }
    }

    fn follow_move(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        match &self.shown {
            Shown::Note(shell) => shell.update(cx, |s, cx| s.on_path_moved(from, to, cx)),
            Shown::Notebook(page) => {
                let tree = page.read(cx).tree.clone();
                tree.update(cx, |t, cx| t.on_path_moved(from, to, cx));
            }
            Shown::Dashboard(_) | Shown::Empty(_) => {}
        }
        for tree in self.drawer.all_trees() {
            tree.update(cx, |t, cx| t.on_path_moved(from, to, cx));
        }
        cx.notify();
    }

    fn leave_removed(
        &mut self,
        path: &Path,
        root: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let affected = matches!(
            &self.shown,
            Shown::Note(shell) if shell.read(cx).path.as_path().starts_with(path)
        );
        if affected {
            let is_listed = roots(cx).iter().any(|r| r == root);
            let (shown, screen) = if is_listed {
                let listing = Listing::of(Key::Notebook(root.to_path_buf()));
                (
                    self.page_of(listing.clone(), window, cx),
                    Screen::Notebook(listing),
                )
            } else {
                (Shown::Dashboard(self.home(window, cx)), Screen::Dashboard)
            };
            self.replace_shown(shown, screen, window, cx);
        }
        cx.notify();
    }

    pub(super) fn refresh_home(&mut self, cx: &mut Context<Self>) {
        if let Shown::Dashboard(d) = &self.shown {
            d.update(cx, |d, cx| d.refresh(cx));
        }
        if let Some(home) = self.drawer.home_entity() {
            home.update(cx, |d, cx| d.refresh(cx));
        }
    }
}
