use crate::notebook::Notebook;
use gpui::{AsyncApp, WeakEntity};
use notebook::{Filter, Scope};
use notify::event::{CreateKind, ModifyKind, RemoveKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::PathBuf;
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

pub fn start_os_watcher(
    scope: &Scope,
) -> notify::Result<(
    RecommendedWatcher,
    async_channel::Receiver<notify::Result<Event>>,
)> {
    let (tx, rx) = async_channel::unbounded();
    let mut watcher = notify::recommended_watcher(move |res| {
        let _ = tx.try_send(res);
    })?;
    let mode = match scope {
        Scope::Folder(_) => RecursiveMode::Recursive,
        Scope::Loose(_) => RecursiveMode::NonRecursive,
    };
    watcher.watch(scope.root(), mode)?;
    Ok((watcher, rx))
}

pub(crate) async fn debounce_loop(
    this: WeakEntity<Notebook>,
    cx: &mut AsyncApp,
    rx: async_channel::Receiver<notify::Result<Event>>,
) {
    let (mut paths, mut rescan) = (BTreeSet::new(), false);
    while let Ok(first) = rx.recv().await {
        let Ok(filter) = this.read_with(cx, |nb, _| nb.filter()) else {
            return;
        };
        collect(first, &filter, &mut paths, &mut rescan);
        cx.background_executor().timer(WATCH_DEBOUNCE).await;
        while let Ok(more) = rx.try_recv() {
            collect(more, &filter, &mut paths, &mut rescan);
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
    filter: &Filter,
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
    for path in ev.paths {
        if filter.is_rule(&path) {
            *rescan = true;
            return;
        }
        let is_dir = dir_kind || path.is_dir() || (maybe_dir_gone && path.extension().is_none());
        if !filter.holds(&path, is_dir) {
            continue;
        }
        if is_dir {
            *rescan = true;
            return;
        }
        paths.insert(path);
    }
}
