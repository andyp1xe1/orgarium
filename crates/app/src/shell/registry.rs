use super::quit::save_on_exit;
pub(super) use super::quit::{Ask, save_or_ask};
pub use super::quit::{quit_on_signal, request_quit, watch_exit_status};
#[cfg(test)]
pub(super) use super::recent_notes::set_recent_file_for_test;
pub use super::recent_notes::{caret_of, read_recent, set_recent};
pub(super) use super::recent_notes::{changed, forget, left, opened, recent};
#[cfg(test)]
pub(super) use super::settings::set_config_file_for_test;
pub(super) use super::settings::{config, names, roots};
use super::{Arrival, Shell, doc::find, frame::Frame};
use gpui::{AnyWindowHandle, App, AppContext, Entity, Global, Task, WeakEntity, WindowHandle};
use notebook::Scope;
use runtime::{CanonicalPath, DocumentStore, Notebook, RecentNotes, RecentWriter};
use std::collections::BTreeMap;
use std::path::PathBuf;

struct Store(Entity<DocumentStore>);
impl Global for Store {}

#[derive(Default)]
pub(super) struct Notebooks {
    by_scope: BTreeMap<Scope, WeakEntity<Notebook>>,
    bin: Option<PathBuf>,
    pub(super) recent: RecentNotes,
    /// None when the list did not read, so a broken file is never written over.
    pub(super) recent_writer: Option<RecentWriter>,
    pub(super) quit_task: Option<Task<()>>,
    use_os_watcher: bool,
    #[cfg(test)]
    pub(super) quit_count: usize,
}
impl Global for Notebooks {}

pub(super) fn notebooks_mut(cx: &mut App) -> Option<&mut Notebooks> {
    cx.has_global::<Notebooks>()
        .then(|| cx.global_mut::<Notebooks>())
}

pub fn store(cx: &App) -> Entity<DocumentStore> {
    cx.global::<Store>().0.clone()
}

pub fn init_store(config: Option<runtime::Config>, cx: &mut App) {
    init_runtime(cx, true, config);
}

pub(super) fn init_runtime(cx: &mut App, use_os_watcher: bool, config: Option<runtime::Config>) {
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
    if let Some(settings) = super::settings::Settings::init(config, cx) {
        cx.subscribe(
            &settings,
            |_, change: &super::settings::ConfigChanged, cx| {
                super::ui_state::prune(&change.now, cx);
            },
        )
        .detach();
        cx.subscribe(
            &settings,
            |_, change: &super::settings::ConfigChanged, cx| {
                super::paste::on_config_changed(change, cx);
            },
        )
        .detach();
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

pub(super) fn live_notebooks(cx: &App) -> Vec<Entity<Notebook>> {
    cx.try_global::<Notebooks>()
        .map(|n| {
            n.by_scope
                .values()
                .filter_map(WeakEntity::upgrade)
                .collect()
        })
        .unwrap_or_default()
}

/// The live notebooks whose scope holds any of `paths`.
pub(super) fn notebooks_holding<'a>(
    paths: impl IntoIterator<Item = &'a std::path::Path> + Clone,
    cx: &App,
) -> Vec<Entity<Notebook>> {
    let mut live = live_notebooks(cx);
    live.retain(|nb| {
        let scope = nb.read(cx).scope();
        paths.clone().into_iter().any(|p| scope.holds(p))
    });
    live
}

pub(super) fn live_notebook(scope: &Scope, cx: &App) -> Option<Entity<Notebook>> {
    let notebooks = cx.try_global::<Notebooks>()?;
    notebooks.by_scope.get(scope)?.upgrade()
}

pub(super) fn frames(cx: &App) -> Vec<WindowHandle<Frame>> {
    let windows = cx.windows().into_iter();
    windows.filter_map(|w| w.downcast::<Frame>()).collect()
}

pub(super) fn open_notes(
    skip: Option<AnyWindowHandle>,
    cx: &App,
) -> Vec<(WindowHandle<Frame>, Entity<Shell>)> {
    let skip = skip.map(|w| w.window_id());
    let others = frames(cx)
        .into_iter()
        .filter(|f| Some(f.window_id()) != skip);
    others
        .filter_map(|f| {
            let frame = f.read(cx);
            debug_assert!(frame.is_ok(), "a window on the stack must be skipped");
            Some((f, frame.ok()?.shell()?.clone()))
        })
        .collect()
}

pub(super) fn live_shell_at(path: &std::path::Path, cx: &App) -> Option<Entity<Shell>> {
    open_notes(None, cx)
        .into_iter()
        .find(|(_, s)| s.read(cx).path.as_path() == path)
        .map(|(_, s)| s)
}

pub(super) fn indexed_note(path: &std::path::Path, cx: &App) -> Option<notebook::Note> {
    for nb in live_notebooks(cx) {
        let snap = nb.read(cx).snapshot();
        if let Some(n) = snap
            .read_so_far()
            .iter()
            .find(|n| !n.heading && n.path == path)
        {
            return Some(notebook::Note::clone(n));
        }
    }
    None
}

#[cfg(test)]
pub(super) fn quit_count_for_test(cx: &App) -> usize {
    cx.try_global::<Notebooks>().map_or(0, |n| n.quit_count)
}

pub(super) fn acquire_notebook(scope: Scope, cx: &mut App) -> Entity<Notebook> {
    if let Some(existing) = live_notebook(&scope, cx) {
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

pub fn focus_existing(path: &CanonicalPath, cx: &mut App) -> bool {
    focus_open_note(path, None, Arrival::Id(None), cx)
}

pub(super) fn focus_elsewhere(path: &CanonicalPath, here: AnyWindowHandle, cx: &mut App) -> bool {
    focus_open_note(path, Some(here), Arrival::Id(None), cx)
}

pub(super) fn is_open_elsewhere(path: &CanonicalPath, skip: AnyWindowHandle, cx: &App) -> bool {
    open_notes(Some(skip), cx)
        .into_iter()
        .any(|(_, s)| s.read(cx).path == *path)
}

pub(super) fn focus_open_note(
    path: &CanonicalPath,
    skip: Option<AnyWindowHandle>,
    arrival: Arrival,
    cx: &mut App,
) -> bool {
    let Some((handle, shell)) = open_notes(skip, cx)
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
