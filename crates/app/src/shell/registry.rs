//! Process-wide globals: document store, shared per-notebook index/watcher, window routing, quit flush, and session persistence.
use super::{Arrival, Shell, doc::find};
use gpui::{
    AnyWindowHandle, App, AppContext, AsyncApp, Entity, EntityId, Global, PromptLevel, Task,
    WeakEntity,
};
use notebook::Scope;
use runtime::{
    CanonicalPath, DocumentStore, Notebook, QuitSignal, SaveError, SessionEntry, SessionWriter,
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
    /// The config the launch screen adds notebooks to, and the list of recent notes; none in tests.
    config: Option<runtime::ConfigFile>,
    recent: Option<PathBuf>,
    shells: Vec<(AnyWindowHandle, WeakEntity<Shell>)>,
    session: Option<SessionWriter>,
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
        runtime::default_session_path().map(SessionWriter::new),
    );
}

pub(super) fn init_runtime(cx: &mut App, use_os_watcher: bool, session: Option<SessionWriter>) {
    if cx.try_global::<Store>().is_none() {
        let store = cx.new(|_| DocumentStore::new());
        cx.set_global(Store(store));
    }
    if cx.try_global::<Notebooks>().is_none() {
        cx.set_global(Notebooks {
            session,
            use_os_watcher,
            ..Default::default()
        });
        cx.on_app_quit(save_on_exit).detach();
    }
}

#[cfg(test)]
pub(super) fn set_session_writer_for_test(file: PathBuf, cx: &mut App) {
    if !cx.has_global::<Notebooks>() {
        cx.set_global(Notebooks::default());
    }
    cx.global_mut::<Notebooks>().session = Some(SessionWriter::new(file));
}

#[cfg(test)]
pub(super) fn quit_count_for_test(cx: &App) -> usize {
    cx.try_global::<Notebooks>().map_or(0, |n| n.quit_count)
}

pub(super) fn acquire_notebook(scope: Scope, cx: &mut App) -> Entity<Notebook> {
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

/// Use `config` for the notebooks the launch screen adds and `recent` for the notes opened lately.
pub fn set_notebook_files(
    config: Option<runtime::ConfigFile>,
    recent: Option<PathBuf>,
    cx: &mut App,
) {
    if let Some(n) = notebooks_mut(cx) {
        (n.config, n.recent) = (config, recent);
    }
}

pub fn config_file(cx: &App) -> Option<runtime::ConfigFile> {
    cx.try_global::<Notebooks>().and_then(|n| n.config.clone())
}

pub fn recent_file(cx: &App) -> Option<PathBuf> {
    cx.try_global::<Notebooks>().and_then(|n| n.recent.clone())
}

/// Put `path` first among the recent notes, off the UI thread.
pub(super) fn record_recent(path: &CanonicalPath, cx: &mut App) {
    if let Some(file) = recent_file(cx) {
        let note = path.as_path().to_path_buf();
        runtime::spawn_io(cx, move || {
            if let Err(e) = runtime::record_recent(&file, &note) {
                crate::report(format_args!("{}: {e}", file.display()));
            }
        })
        .detach();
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
    let Some(win) = live_shells(skip, cx)
        .into_iter()
        .find(|(_, s)| s.read(cx).path == *path)
        .and_then(|(h, _)| h.downcast::<Shell>())
    else {
        return false;
    };
    win.update(cx, |s, window, cx| {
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
        window.activate_window();
        cx.activate(true);
    })
    .is_ok()
}

pub(super) fn collect_session(
    current: Option<SessionEntry>,
    skip: Option<EntityId>,
    cx: &App,
) -> Vec<SessionEntry> {
    current
        .into_iter()
        .chain(
            live_shells(skip, cx)
                .into_iter()
                .map(|(_, s)| s.read(cx).session_entry(cx)),
        )
        .collect()
}

pub fn persist_session(cx: &mut App) {
    enqueue_session(collect_session(None, None, cx), cx);
}

pub(super) fn enqueue_session(entries: Vec<SessionEntry>, cx: &mut App) {
    let bg = cx.background_executor().clone();
    if cx.has_global::<Notebooks>()
        && let Some(w) = cx.global_mut::<Notebooks>().session.as_mut()
    {
        w.enqueue(entries, &bg);
    }
}

fn flush_final_session(cx: &mut App) -> Option<Task<()>> {
    let entries = collect_session(None, None, cx);
    let bg = cx.background_executor().clone();
    notebooks_mut(cx)?
        .session
        .as_mut()
        .map(|w| w.flush(entries, &bg))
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

/// Quit: close overlays, save every open note (asking about any that does not save), write the session, and exit.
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
        if let Some(session) = cx.update(flush_final_session) {
            session.await;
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
