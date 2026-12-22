use crate::notebook::Notebook;
use gpui::{AsyncApp, WeakEntity};
use notebook::{Scan, Scope};
use notify::event::{CreateKind, ModifyKind, RemoveKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const WATCH_DEBOUNCE: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    Changed(Vec<PathBuf>),
    Rescan,
}

pub enum WatchSource {
    Os,
    Channel(async_channel::Receiver<notify::Result<Event>>),
}

const PER_FOLDER: bool = cfg!(any(target_os = "linux", target_os = "android"));

#[expect(clippy::disallowed_types, reason = "#223")]
pub struct Watches(std::sync::Mutex<RecommendedWatcher>);

impl Watches {
    pub fn enter(&self, dir: &Path) {
        if !PER_FOLDER {
            return;
        }
        if let Ok(mut watcher) = self.0.lock() {
            _ = watcher.watch(dir, RecursiveMode::NonRecursive);
        }
    }
}

pub fn walk_watched(
    scope: &Scope,
    watches: Option<&Watches>,
    cancelled: impl FnMut() -> bool,
) -> Scan {
    scope.walk(cancelled, |dir| watches.iter().for_each(|w| w.enter(dir)))
}

#[expect(clippy::disallowed_types, reason = "#223")]
pub fn start_os_watcher(
    scope: &Scope,
) -> notify::Result<(Watches, async_channel::Receiver<notify::Result<Event>>)> {
    let (tx, rx) = async_channel::unbounded();
    let mut watcher = notify::recommended_watcher(move |res| {
        let _ = tx.try_send(res);
    })?;
    let mode = match scope {
        Scope::Folder(_) if !PER_FOLDER => RecursiveMode::Recursive,
        _ => RecursiveMode::NonRecursive,
    };
    watcher.watch(scope.root(), mode)?;
    Ok((Watches(std::sync::Mutex::new(watcher)), rx))
}

pub(crate) async fn debounce_loop(
    this: WeakEntity<Notebook>,
    cx: &mut AsyncApp,
    rx: async_channel::Receiver<notify::Result<Event>>,
) {
    let (mut paths, mut rescan) = (BTreeSet::new(), false);
    while let Ok(first) = rx.recv().await {
        cx.background_executor().timer(WATCH_DEBOUNCE).await;
        let batch = |nb: &Notebook, _: &gpui::App| {
            collect(first, nb, &mut paths, &mut rescan);
            while let Ok(more) = rx.try_recv() {
                collect(more, nb, &mut paths, &mut rescan);
            }
        };
        if this.read_with(cx, batch).is_err() {
            return;
        }
        let event = if rescan {
            paths.clear();
            rescan = false;
            Some(WatchEvent::Rescan)
        } else {
            (!paths.is_empty())
                .then(|| WatchEvent::Changed(std::mem::take(&mut paths).into_iter().collect()))
        };
        if let Some(ev) = event
            && this
                .update(cx, |nb, cx| nb.dispatch_watch_event(&ev, cx))
                .is_err()
        {
            return;
        }
    }
}

fn collect(
    msg: notify::Result<Event>,
    nb: &Notebook,
    paths: &mut BTreeSet<PathBuf>,
    rescan: &mut bool,
) {
    let Ok(ev) = msg else {
        *rescan = true;
        return;
    };
    if ev.need_rescan() {
        *rescan = true;
        return;
    }
    if matches!(ev.kind, EventKind::Access(_)) {
        return;
    }
    let dir_kind = matches!(
        ev.kind,
        EventKind::Create(CreateKind::Folder) | EventKind::Remove(RemoveKind::Folder)
    );
    let maybe_dir_gone = matches!(
        ev.kind,
        EventKind::Modify(ModifyKind::Name(_)) | EventKind::Remove(RemoveKind::Any)
    );
    let rules = nb.rules();
    for path in ev.paths {
        if rules.is_rule(&path) {
            *rescan = true;
            return;
        }
        let is_dir = dir_kind || path.is_dir();
        let vanished = !is_dir && maybe_dir_gone;
        let kept_folder = is_dir && rules.holds(&path, true);
        if kept_folder || (vanished && nb.was_folder(&path)) {
            *rescan = true;
            return;
        }
        if rules.holds(&path, false) || (vanished && rules.holds(&path, true)) {
            paths.insert(path);
        }
    }
}
