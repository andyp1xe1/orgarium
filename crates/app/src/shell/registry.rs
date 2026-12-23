use super::quit::save_on_exit;
pub(super) use super::quit::{Ask, save_or_ask};
pub use super::quit::{quit_on_signal, request_quit, watch_exit_status};
#[cfg(test)]
pub(super) use super::recent_notes::set_recent_file_for_test;
pub use super::recent_notes::{caret_of, read_recent, set_recent};
pub(super) use super::recent_notes::{changed, forget, left, opened, recent};
use super::{Arrival, Shell, doc::find, frame::Frame};
use gpui::{
    AnyWindowHandle, App, AppContext, Context, Entity, EventEmitter, Global, Subscription, Task,
    WeakEntity, WindowHandle,
};
use notebook::Scope;
use runtime::{CanonicalPath, DocumentStore, Notebook, NotebooksChanged};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

struct Store(Entity<DocumentStore>);
impl Global for Store {}

#[derive(Default)]
pub(super) struct Notebooks {
    bin: Option<PathBuf>,
    pub(super) quit_task: Option<Task<()>>,
    use_os_watcher: bool,
    #[cfg(test)]
    pub(super) quit_count: usize,
}
impl Global for Notebooks {}

struct Registry(Entity<NotebookRegistry>);
impl Global for Registry {}

#[derive(Default)]
pub(super) struct NotebookRegistry {
    live: BTreeMap<Scope, (WeakEntity<Notebook>, Subscription)>,
    scopes: Arc<BTreeSet<Scope>>,
}

impl EventEmitter<NotebooksChanged> for NotebookRegistry {}

impl NotebookRegistry {
    fn opened(&mut self, scope: Scope, notebook: &Entity<Notebook>, cx: &mut Context<Self>) {
        let at = scope.clone();
        let released = cx.observe_release(notebook, move |r, _, cx| r.released(&at, cx));
        let entry = (notebook.downgrade(), released);
        let replaced = self.live.insert(scope.clone(), entry).is_some();
        let (added, updated) = match replaced {
            true => (Vec::new(), vec![scope]),
            false => (vec![scope], Vec::new()),
        };
        self.publish(added, Vec::new(), updated, cx);
    }

    fn released(&mut self, scope: &Scope, cx: &mut Context<Self>) {
        if self.live.remove(scope).is_some() {
            self.publish(Vec::new(), vec![scope.clone()], Vec::new(), cx);
        }
    }

    fn publish(
        &mut self,
        added: Vec<Scope>,
        removed: Vec<Scope>,
        updated: Vec<Scope>,
        cx: &mut Context<Self>,
    ) {
        self.scopes = Arc::new(self.live.keys().cloned().collect());
        cx.emit(NotebooksChanged {
            added,
            removed,
            updated,
            moved: Vec::new(),
            snapshot: Arc::clone(&self.scopes),
        });
    }
}

pub(super) fn registry(cx: &App) -> Option<Entity<NotebookRegistry>> {
    cx.try_global::<Registry>().map(|r| r.0.clone())
}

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
    if cx.try_global::<Registry>().is_none() {
        let registry = cx.new(|_| NotebookRegistry::default());
        cx.set_global(Registry(registry));
    }
    if let Some(settings) = super::settings::Settings::init(config, cx) {
        super::ui_state::subscribe(&settings, cx);
        super::paste::subscribe(&settings, cx);
    }
    super::note_details::init(use_os_watcher, cx);
    super::recent_notes::init(cx);
    super::home_list::init(cx);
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
    let Some(registry) = registry(cx) else {
        return Vec::new();
    };
    let live = registry.read(cx).live.values();
    live.filter_map(|(nb, _)| nb.upgrade()).collect()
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
    registry(cx)?.read(cx).live.get(scope)?.0.upgrade()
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
    if let Some(registry) = registry(cx) {
        registry.update(cx, |r, cx| r.opened(scope, &notebook, cx));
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
