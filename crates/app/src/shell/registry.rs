//! Process-wide globals: document store, shared per-notebook index/watcher, window routing, quit flush, and the recent
//! notes with their carets.
use super::{Arrival, Shell, doc::find};
use gpui::{
    AnyWindowHandle, App, AppContext, AsyncApp, Entity, EntityId, Global, PromptLevel, Task,
    WeakEntity,
};
use notebook::Scope;
use runtime::{
    CanonicalPath, DocumentStore, Notebook, QuitSignal, RecentNote, RecentWriter, SaveError,
};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

struct Store(Entity<DocumentStore>);
impl Global for Store {}

#[derive(Default)]
struct Notebooks {
    by_scope: BTreeMap<Scope, WeakEntity<Notebook>>,
    /// The folders `config.toml` lists, with symbolic links resolved.
    listed: Arc<Vec<PathBuf>>,
    /// The config the launch screen adds notebooks to; none in tests.
    config: Option<runtime::ConfigFile>,
    /// The notes opened lately, newest first, each with its caret, and what writes them; no writer in tests.
    recent: Vec<RecentNote>,
    recent_writer: Option<RecentWriter>,
    shells: Vec<(AnyWindowHandle, WeakEntity<Shell>)>,
    quit_task: Option<Task<()>>,
    use_os_watcher: bool,
    #[cfg(test)]
    quit_count: usize,
}
impl Global for Notebooks {}

fn notebooks_mut(cx: &mut App) -> Option<&mut Notebooks> {
    cx.has_global::<Notebooks>()
        .then(|| cx.global_mut::<Notebooks>())
}

pub fn store(cx: &App) -> Entity<DocumentStore> {
    cx.global::<Store>().0.clone()
}

pub fn init_store(cx: &mut App) {
    init_runtime(
        cx,
        true,
        runtime::default_recent_path().map(RecentWriter::new),
    );
}

pub(super) fn init_runtime(cx: &mut App, use_os_watcher: bool, writer: Option<RecentWriter>) {
    if cx.try_global::<Store>().is_none() {
        let store = cx.new(|_| DocumentStore::new());
        cx.set_global(Store(store));
    }
    if cx.try_global::<Notebooks>().is_none() {
        cx.set_global(Notebooks {
            recent_writer: writer,
            use_os_watcher,
            ..Default::default()
        });
        cx.on_app_quit(save_on_exit).detach();
    }
}

#[cfg(test)]
pub(super) fn set_recent_writer_for_test(file: PathBuf, cx: &mut App) {
    if !cx.has_global::<Notebooks>() {
        cx.set_global(Notebooks::default());
    }
    cx.global_mut::<Notebooks>().recent_writer = Some(RecentWriter::new(file));
}

#[cfg(test)]
pub(super) fn quit_count_for_test(cx: &App) -> usize {
    cx.try_global::<Notebooks>().map_or(0, |n| n.quit_count)
}

/// The notebook `scope` covers, shared by every window that shows one of its notes: its index stays live.
pub(crate) fn acquire_notebook(scope: Scope, cx: &mut App) -> Entity<Notebook> {
    if let Some(existing) = cx
        .try_global::<Notebooks>()
        .and_then(|n| n.by_scope.get(&scope))
        .and_then(WeakEntity::upgrade)
    {
        return existing;
    }
    let source = if cx
        .try_global::<Notebooks>()
        .is_some_and(|n| n.use_os_watcher)
    {
        runtime::WatchSource::Os
    } else {
        runtime::WatchSource::Channel(async_channel::unbounded().1)
    };
    let notebook = Notebook::open(scope.clone(), store(cx), source, cx);
    if cx.has_global::<Notebooks>() {
        let n = cx.global_mut::<Notebooks>();
        n.by_scope.retain(|_, v| v.upgrade().is_some());
        n.by_scope.insert(scope, notebook.downgrade());
    }
    notebook
}

/// The folders `file` lists, with symbolic links resolved. A config that does not read is reported, and a listed
/// folder that is not there is left out.
pub fn read_listed(file: Option<&runtime::ConfigFile>) -> Vec<PathBuf> {
    let Some(file) = file else {
        return Vec::new();
    };
    match file.load() {
        Ok(config) => config
            .notebooks
            .into_iter()
            .filter_map(|n| n.path.canonicalize().ok())
            .collect(),
        Err(e) => {
            crate::report(e);
            Vec::new()
        }
    }
}

/// Take `listed` as the notebooks the config lists, for the notes opened from now on.
pub fn set_listed(listed: Vec<PathBuf>, cx: &mut App) {
    if let Some(n) = notebooks_mut(cx) {
        n.listed = Arc::new(listed);
    }
}

/// Use `config` for the notebooks the launch screen adds.
pub fn set_config(config: Option<runtime::ConfigFile>, cx: &mut App) {
    if let Some(n) = notebooks_mut(cx) {
        n.config = config;
    }
}

/// Start from `recent`, the notes read at launch.
pub fn set_recent(recent: Vec<RecentNote>, cx: &mut App) {
    if let Some(n) = notebooks_mut(cx) {
        n.recent = recent;
    }
}

pub fn config_file(cx: &App) -> Option<runtime::ConfigFile> {
    cx.try_global::<Notebooks>().and_then(|n| n.config.clone())
}

/// The notes opened lately, newest first.
pub fn recent_notes(cx: &App) -> Vec<RecentNote> {
    cx.try_global::<Notebooks>()
        .map(|n| n.recent.clone())
        .unwrap_or_default()
}

/// Where the caret was when `path` was last seen.
pub fn caret_of(path: &CanonicalPath, cx: &App) -> Option<usize> {
    let n = cx.try_global::<Notebooks>()?;
    n.recent.iter().find(|r| r.path == *path).map(|r| r.caret)
}

/// Put `path` first among the recent notes, at `caret`: a note was opened.
pub(super) fn remember(path: &CanonicalPath, caret: usize, cx: &mut App) {
    edit_recent(cx, |list| runtime::remember(list, path, caret));
}

/// Keep `caret` as where `path` was, in its place in the list: a note was saved or left.
pub(super) fn keep_caret(path: &CanonicalPath, caret: usize, cx: &mut App) {
    edit_recent(cx, |list| match list.iter_mut().find(|r| r.path == *path) {
        Some(note) => note.caret = caret,
        None => runtime::remember(list, path, caret),
    });
}

/// Change the list, then write it off the UI thread.
fn edit_recent(cx: &mut App, change: impl FnOnce(&mut Vec<RecentNote>)) {
    let bg = cx.background_executor().clone();
    if let Some(n) = notebooks_mut(cx) {
        change(&mut n.recent);
        if let Some(writer) = n.recent_writer.as_mut() {
            writer.enqueue(n.recent.clone(), &bg);
        }
    }
}

pub fn listed(cx: &App) -> Arc<Vec<PathBuf>> {
    cx.try_global::<Notebooks>()
        .map(|n| Arc::clone(&n.listed))
        .unwrap_or_default()
}

pub(super) fn register_shell(handle: AnyWindowHandle, weak: WeakEntity<Shell>, cx: &mut App) {
    if cx.has_global::<Notebooks>() {
        let n = cx.global_mut::<Notebooks>();
        n.shells.retain(|(_, w)| w.upgrade().is_some());
        n.shells.push((handle, weak));
    }
}

fn live_shells(skip: Option<EntityId>, cx: &App) -> Vec<(AnyWindowHandle, Entity<Shell>)> {
    cx.try_global::<Notebooks>()
        .map(|n| {
            n.shells
                .iter()
                .filter_map(|(h, w)| w.upgrade().map(|e| (*h, e)))
                .filter(|(_, e)| Some(e.entity_id()) != skip)
                .collect()
        })
        .unwrap_or_default()
}

pub fn focus_existing(path: &CanonicalPath, cx: &mut App) -> bool {
    focus_open_note(path, None, Arrival::Id(None), cx)
}

pub(super) fn is_open_elsewhere(path: &CanonicalPath, skip: Option<EntityId>, cx: &App) -> bool {
    live_shells(skip, cx)
        .into_iter()
        .any(|(_, s)| s.read(cx).path == *path)
}

pub(super) fn focus_open_note(
    path: &CanonicalPath,
    skip: Option<EntityId>,
    arrival: Arrival,
    cx: &mut App,
) -> bool {
    // A window's handle keeps the type it was opened with, and a dashboard window can become a note window since,
    // so the note view itself is updated, through whichever window holds it.
    let Some((handle, shell)) = live_shells(skip, cx)
        .into_iter()
        .find(|(_, s)| s.read(cx).path == *path)
    else {
        return false;
    };
    handle
        .update(cx, |_, window, cx| {
            shell.update(cx, |s, cx| {
                let at = match arrival {
                    Arrival::Caret(at) => Some(at),
                    Arrival::Id(id) => find(&s.page, s.path.as_path(), id.as_deref(), cx)
                        .ok()
                        .flatten(),
                };
                if let Some(at) = at {
                    s.page.update(cx, |p, cx| {
                        p.set_caret(p.text().floor_char_boundary(at.min(p.text().len())), cx);
                    });
                }
            });
            window.activate_window();
            cx.activate(true);
        })
        .is_ok()
}

/// Keep every open note's caret, then write the list; done once the list is on disk.
fn flush_recent(cx: &mut App) -> Option<Task<()>> {
    let carets: Vec<_> = (live_shells(None, cx).into_iter())
        .map(|(_, s)| (s.read(cx).path.clone(), s.read(cx).caret(cx)))
        .collect();
    for (path, caret) in carets {
        keep_caret(&path, caret, cx);
    }
    let bg = cx.background_executor().clone();
    let n = notebooks_mut(cx)?;
    let list = n.recent.clone();
    n.recent_writer.as_mut().map(|w| w.flush(list, &bg))
}

/// Who answers when a note does not save while leaving.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ask {
    /// A dialog in the note's window.
    Window,
    /// The dialog, with a line in the terminal that sent Ctrl-C.
    WindowAndTerminal,
    /// Nobody: the note stays unsaved.
    Nobody,
}

enum Choice {
    KeepMine,
    Retry,
    Discard,
    Cancel,
}

/// Save `paths`, asking about each note that does not save. Returns the notes left unsaved, or `None` if the user cancels.
pub(super) async fn save_or_ask(
    paths: Vec<CanonicalPath>,
    ask: Ask,
    cx: &mut AsyncApp,
) -> Option<Vec<CanonicalPath>> {
    let mut unsaved = Vec::new();
    loop {
        let todo = paths
            .iter()
            .filter(|p| !unsaved.contains(*p))
            .cloned()
            .collect();
        let flush = cx.update(|cx| store(cx).update(cx, |s, cx| s.flush(todo, false, false, cx)));
        let Err((path, err)) = flush.await else {
            return Some(unsaved);
        };
        match choose(&path, &err, ask, cx).await {
            Choice::KeepMine => {
                let keep = cx
                    .update(|cx| store(cx).update(cx, |s, cx| s.flush_one(&path, true, false, cx)));
                let _ = keep.await;
            }
            Choice::Retry => {}
            Choice::Discard => unsaved.push(path),
            Choice::Cancel => return None,
        }
    }
}

async fn choose(path: &CanonicalPath, err: &SaveError, ask: Ask, cx: &mut AsyncApp) -> Choice {
    if ask == Ask::Nobody {
        return Choice::Discard;
    }
    let name = path.file_stem();
    let conflict = matches!(err, SaveError::Conflict);
    let (message, detail, answers) = if conflict {
        (
            format!("{name} changed on disk"),
            "Keep mine overwrites the file. Discard mine leaves it as it is on disk.".to_owned(),
            ["Keep mine", "Discard mine", "Cancel"],
        )
    } else {
        (
            format!("Couldn't save {name}"),
            err.to_string(),
            ["Try again", "Discard mine", "Cancel"],
        )
    };
    if ask == Ask::WindowAndTerminal {
        crate::report(format_args!(
            "{message}. Choose in the window, or press Ctrl-C again to quit without saving it."
        ));
    }
    let answer = cx.update(|cx| {
        let (handle, _) = live_shells(None, cx)
            .into_iter()
            .find(|(_, s)| s.read(cx).path == *path)?;
        handle
            .update(cx, |_, window, cx| {
                window.activate_window();
                window.prompt(PromptLevel::Warning, &message, Some(&detail), &answers, cx)
            })
            .ok()
    });
    let Some(answer) = answer else {
        return Choice::Discard;
    };
    match answer.await {
        Ok(0) if conflict => Choice::KeepMine,
        Ok(0) => Choice::Retry,
        Ok(1) => Choice::Discard,
        _ => Choice::Cancel,
    }
}

/// Where a quit leaves the status to exit with: 128 plus the signal that quit the app, else 0.
struct ExitStatus(Rc<Cell<i32>>);
impl Global for ExitStatus {}

/// Report the exit status into `cell`, which `main` reads once the app stops running.
pub fn watch_exit_status(cell: Rc<Cell<i32>>, cx: &mut App) {
    cx.set_global(ExitStatus(cell));
}

fn quitting(cx: &App) -> bool {
    cx.try_global::<Notebooks>()
        .is_some_and(|n| n.quit_task.is_some())
}

fn finish_quit(status: i32, cx: &mut App) {
    #[cfg(test)]
    if cx.has_global::<Notebooks>() {
        cx.global_mut::<Notebooks>().quit_count += 1;
    }
    if let Some(cell) = cx.try_global::<ExitStatus>() {
        cell.0.set(status);
    }
    cx.quit();
}

/// Quit: close overlays, save every open note (asking about any that does not save), keep their carets, and exit.
pub fn request_quit(cx: &mut App) {
    start_quit(Ask::Window, 0, cx);
}

/// Quit for a signal. Ctrl-C asks like Quit and a second Ctrl-C exits at once. SIGTERM never asks.
pub fn quit_on_signal(signal: QuitSignal, cx: &mut App) {
    let status = signal.exit_status();
    match signal {
        QuitSignal::Interrupt if quitting(cx) => finish_quit(status, cx),
        QuitSignal::Interrupt => start_quit(Ask::WindowAndTerminal, status, cx),
        QuitSignal::Terminate => start_quit(Ask::Nobody, status, cx),
    }
}

fn start_quit(ask: Ask, status: i32, cx: &mut App) {
    if ask != Ask::Nobody && quitting(cx) {
        return;
    }
    let shells = live_shells(None, cx);
    for (handle, shell) in &shells {
        let page = shell.read(cx).page.clone();
        let _ = handle.update(cx, |_, window, cx| {
            page.update(cx, |p, cx| p.dismiss_overlays(window, cx));
        });
    }
    let paths = shells
        .iter()
        .map(|(_, s)| s.read(cx).path.clone())
        .collect();
    let task = cx.spawn(async move |cx| {
        let Some(unsaved) = save_or_ask(paths, ask, cx).await else {
            cx.update(|cx| {
                if let Some(n) = notebooks_mut(cx) {
                    n.quit_task = None;
                }
            });
            return;
        };
        cx.update(|cx| {
            store(cx).update(cx, |s, _| unsaved.iter().for_each(|p| s.discard(p)));
        });
        if let Some(written) = cx.update(flush_recent) {
            written.await;
        }
        cx.update(|cx| finish_quit(status, cx));
    });
    match notebooks_mut(cx) {
        Some(n) => n.quit_task = Some(task),
        None => task.detach(),
    }
}

/// The last save, whatever quits the app: the OS menu, logout, or a forced quit. It cannot ask or cancel, and GPUI gives it 200 ms.
fn save_on_exit(cx: &mut App) -> impl Future<Output = ()> + use<> {
    store(cx).read(cx).write_on_exit(cx)
}
