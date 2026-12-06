//! App-wide state: document store, notebooks, windows, and quitting.
#[cfg(test)]
pub(super) use super::recent_notes::set_recent_file_for_test;
pub use super::recent_notes::{caret_of, read_recent, set_recent};
pub(super) use super::recent_notes::{forget, forget_under, left, moved, opened, recent};
use super::{Arrival, Shell, doc::find};
use gpui::{
    AnyWindowHandle, App, AppContext, AsyncApp, Entity, EntityId, Global, PromptLevel, Task,
    WeakEntity,
};
use notebook::Scope;
use runtime::{
    CanonicalPath, ConfigFile, DocumentStore, ListedNotebook, Notebook, QuitSignal, RecentNotes,
    RecentWriter, SaveError,
};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

struct Store(Entity<DocumentStore>);
impl Global for Store {}

#[derive(Default)]
pub(super) struct Notebooks {
    by_scope: BTreeMap<Scope, WeakEntity<Notebook>>,
    /// The folders `config.toml` lists, with symbolic links resolved.
    listed: Arc<Vec<PathBuf>>,
    /// The names `config.toml` gives some of them.
    names: Arc<HashMap<PathBuf, String>>,
    /// The colours `config.toml` names for some of them.
    colors: Arc<HashMap<PathBuf, String>>,
    /// The config the app edits: the user's, unless a test gives another.
    config: Option<ConfigFile>,
    /// Trash folder that tests use in place of the OS trash.
    bin: Option<PathBuf>,
    shells: Vec<(AnyWindowHandle, WeakEntity<Shell>)>,
    pub(super) recent: RecentNotes,
    /// None when the list did not read, so a broken file is never written over.
    pub(super) recent_writer: Option<RecentWriter>,
    quit_task: Option<Task<()>>,
    use_os_watcher: bool,
    #[cfg(test)]
    quit_count: usize,
}
impl Global for Notebooks {}

pub(super) fn notebooks_mut(cx: &mut App) -> Option<&mut Notebooks> {
    cx.has_global::<Notebooks>()
        .then(|| cx.global_mut::<Notebooks>())
}

pub fn store(cx: &App) -> Entity<DocumentStore> {
    cx.global::<Store>().0.clone()
}

pub fn init_store(cx: &mut App) {
    init_runtime(cx, true);
}

pub(super) fn init_runtime(cx: &mut App, use_os_watcher: bool) {
    if cx.try_global::<Store>().is_none() {
        let store = cx.new(|_| DocumentStore::new());
        cx.set_global(Store(store));
    }
    if cx.try_global::<Notebooks>().is_none() {
        cx.set_global(Notebooks {
            use_os_watcher,
            ..Default::default()
        });
        cx.on_app_quit(save_on_exit).detach();
    }
}

pub(super) fn bin(cx: &App) -> Option<PathBuf> {
    cx.try_global::<Notebooks>().and_then(|n| n.bin.clone())
}

#[cfg(test)]
pub(super) fn set_bin_for_test(dir: PathBuf, cx: &mut App) {
    if let Some(n) = notebooks_mut(cx) {
        n.bin = Some(dir);
    }
}

pub(super) fn open_under(path: &std::path::Path, cx: &App) -> bool {
    live_shells(None, cx)
        .iter()
        .any(|(_, s)| s.read(cx).path.as_path().starts_with(path))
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

/// The notebooks `config.toml` lists whose folders exist, with symbolic links resolved. A broken config is reported.
pub fn read_listed() -> Vec<ListedNotebook> {
    read_listed_in(runtime::ConfigFile::user())
}

/// As [`read_listed`], from `file`.
pub(super) fn read_listed_in(file: Option<ConfigFile>) -> Vec<ListedNotebook> {
    let Some(file) = file else {
        return Vec::new();
    };
    match file.load() {
        Ok(config) => config
            .notebooks
            .into_iter()
            .filter_map(|n| {
                if let Some(color) = &n.color
                    && note_page::chips::notebook(Some(color), "").is_none()
                {
                    let names: Vec<_> = note_page::chips::NOTEBOOK_COLORS.map(|(n, _)| n).into();
                    crate::report(format!(
                        "config.toml: {}: color {color:?} is not one of {}",
                        n.path.display(),
                        names.join(", ")
                    ));
                }
                Some(ListedNotebook {
                    path: n.path.canonicalize().ok()?,
                    ..n
                })
            })
            .collect(),
        Err(e) => {
            crate::report(e);
            Vec::new()
        }
    }
}

/// Take `listed` as the notebooks the config lists, for the notes opened from now on.
pub fn set_listed(listed: Vec<ListedNotebook>, cx: &mut App) {
    if let Some(n) = notebooks_mut(cx) {
        let named = listed
            .iter()
            .filter_map(|l| Some((l.path.clone(), l.name.clone()?)));
        n.names = Arc::new(named.collect());
        let colored = listed
            .iter()
            .filter_map(|l| Some((l.path.clone(), l.color.clone()?)));
        n.colors = Arc::new(colored.collect());
        n.listed = Arc::new(listed.into_iter().map(|l| l.path).collect());
    }
}

/// The config the app edits.
pub(super) fn config_file(cx: &App) -> Option<ConfigFile> {
    let given = cx.try_global::<Notebooks>().and_then(|n| n.config.clone());
    given.or_else(ConfigFile::user)
}

#[cfg(test)]
pub(super) fn set_config_file_for_test(file: ConfigFile, cx: &mut App) {
    if let Some(n) = notebooks_mut(cx) {
        n.config = Some(file);
    }
}

/// The names the config gives listed notebooks, by folder.
pub(super) fn names(cx: &App) -> Arc<HashMap<PathBuf, String>> {
    cx.try_global::<Notebooks>()
        .map(|n| Arc::clone(&n.names))
        .unwrap_or_default()
}

/// The colour of the notebook at `root`: the one the config names, else one from its folder's name.
pub(super) fn notebook_color(root: &std::path::Path, cx: &App) -> (gpui::Hsla, gpui::Hsla) {
    let named = cx
        .try_global::<Notebooks>()
        .and_then(|n| n.colors.get(root).cloned());
    let folder = root.file_name().map(|n| n.to_string_lossy().into_owned());
    let folder = folder.unwrap_or_default();
    note_page::chips::notebook(named.as_deref(), &folder)
        .or_else(|| note_page::chips::notebook(None, &folder))
        .unwrap_or_default()
}

pub(super) fn listed(cx: &App) -> Arc<Vec<PathBuf>> {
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
    let Some((handle, shell)) = live_shells(skip, cx)
        .into_iter()
        .find(|(_, s)| s.read(cx).path == *path)
    else {
        return false;
    };
    handle
        .update(cx, |_, window, cx| {
            let (page, path) = (shell.read(cx).page.clone(), shell.read(cx).path.clone());
            let at = match arrival {
                Arrival::Caret(at) => Some(at),
                Arrival::Id(id) => find(&page, path.as_path(), id.as_deref(), cx)
                    .ok()
                    .flatten(),
            };
            if let Some(at) = at {
                page.update(cx, |p, cx| {
                    p.set_caret(p.text().floor_char_boundary(at.min(p.text().len())), cx);
                });
            }
            window.activate_window();
            cx.activate(true);
        })
        .is_ok()
}

/// Keep every open note's caret, and write the recent notes. Done once the list is on disk.
fn flush_recent(cx: &mut App) -> Option<Task<()>> {
    for (_, shell) in live_shells(None, cx) {
        let (path, caret) = (shell.read(cx).path.clone(), shell.read(cx).caret(cx));
        left(&path, caret, cx);
    }
    let bg = cx.background_executor().clone();
    let n = notebooks_mut(cx)?;
    let list = n.recent.0.clone();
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

/// Quit: close overlays, save every open note (asking about any that does not save), write the recent notes, and exit.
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
