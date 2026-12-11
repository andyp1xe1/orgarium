use crate::io::unblock;
pub use crate::live_index::{Arrivals, LiveIndex};
use crate::path::CanonicalPath;
use crate::store::{DocumentStore, StoreEvent};
use crate::watch::{WatchEvent, WatchSource, debounce_loop, start_os_watcher};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Priority, Subscription, Task};
use notebook::{Filter, Index, Note, Scope, notes_in, notes_read};
use notify::RecommendedWatcher;
use org_model::Document;
use std::collections::{BTreeSet, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const INDEX_BATCH_SIZE: usize = 32;
struct CancelOnDrop(Arc<AtomicBool>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

pub struct Notebook {
    scope: Scope,
    filter: Arc<Filter>,
    index: LiveIndex,
    snapshot: Arc<Index>,
    store: Entity<DocumentStore>,
    batch_size: usize,
    _watcher: Option<RecommendedWatcher>,
    _store_events: Subscription,
    _watch_task: Task<()>,
    scan_task: Option<Task<()>>,
    pending_refresh: BTreeSet<PathBuf>,
    refresh_task: Option<Task<()>>,
    refresh_waiters: Vec<async_channel::Sender<()>>,
    ready_waiters: Vec<async_channel::Sender<()>>,
}

impl EventEmitter<Arc<Index>> for Notebook {}

impl Notebook {
    pub fn open(
        scope: Scope,
        store: Entity<DocumentStore>,
        source: WatchSource,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let mut index = LiveIndex::new(scope.root().to_path_buf());
            // Reserve generation 1 synchronously so any live update before the OS watcher starts
            // outranks the initial scan and is never dropped by `finish_scan`.
            let initial_gen = index.next_gen();
            let snapshot = index.snapshot();
            let watched = scope.clone();
            let _store_events = cx.subscribe(&store, Self::on_store);
            let _watch_task = cx.spawn(async move |this, cx| {
                let rx = match source {
                    WatchSource::Channel(rx) => Some(rx),
                    WatchSource::Os => {
                        let bg = cx.background_executor().clone();
                        match unblock(&bg, move || start_os_watcher(&watched)).await {
                            Ok((w, rx)) => {
                                if this
                                    .update(cx, |nb: &mut Self, _| nb._watcher = Some(w))
                                    .is_err()
                                {
                                    return;
                                }
                                Some(rx)
                            }
                            Err(_) => None,
                        }
                    }
                };
                if this
                    .update(cx, |nb, cx| nb.start_scan_at(initial_gen, cx))
                    .is_err()
                {
                    return;
                }
                if let Some(rx) = rx {
                    debounce_loop(this, cx, rx).await;
                }
            });
            Self {
                filter: Arc::new(scope.filter()),
                scope,
                index,
                snapshot,
                store,
                batch_size: INDEX_BATCH_SIZE,
                _watcher: None,
                _store_events,
                _watch_task,
                scan_task: None,
                pending_refresh: BTreeSet::new(),
                refresh_task: None,
                refresh_waiters: Vec::new(),
                ready_waiters: Vec::new(),
            }
        })
    }

    pub fn set_batch_size(&mut self, size: usize) {
        self.batch_size = size.max(1);
    }

    pub fn snapshot(&self) -> Arc<Index> {
        Arc::clone(&self.snapshot)
    }

    pub fn root(&self) -> &Path {
        self.index.root()
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub(crate) fn filter(&self) -> Arc<Filter> {
        Arc::clone(&self.filter)
    }

    pub fn update_from_doc(
        &mut self,
        path: &CanonicalPath,
        doc: &Document,
        cx: &mut Context<Self>,
    ) -> bool {
        self.pending_refresh.remove(path.as_path());
        let changed = self
            .index
            .upsert(path.as_path().to_path_buf(), notes_in(doc, path.as_path()));
        if changed {
            self.publish(cx);
        }
        changed
    }

    pub fn update_from_text(
        &mut self,
        path: &CanonicalPath,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        self.update_from_doc(path, &org_syntax::parse(text), cx)
    }

    pub fn record_folder(&mut self, dir: PathBuf, cx: &mut Context<Self>) -> bool {
        let changed = self.index.add_folder(dir);
        if changed {
            self.publish(cx);
        }
        changed
    }

    pub fn record_moved(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) -> Arrivals {
        self.pending_refresh.retain(|p| !p.starts_with(from));
        let (changed, arrivals) = self.index.moved(from, to);
        if changed {
            self.publish(cx);
        }
        arrivals
    }

    pub fn record_arrived(&mut self, arrivals: &Arrivals, cx: &mut Context<Self>) {
        let mut changed = false;
        for dir in &arrivals.folders {
            changed |= self.index.add_folder(dir.clone());
        }
        for file in &arrivals.others {
            changed |= self.index.mark_other(file.clone(), true);
        }
        if changed {
            self.publish(cx);
        }
        self.refresh_paths(arrivals.files.iter().cloned(), cx);
    }

    pub fn record_removed(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        self.pending_refresh.retain(|p| !p.starts_with(path));
        let changed = self.index.remove_under(path);
        if changed {
            self.publish(cx);
        }
        changed
    }

    pub fn refresh_paths(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let mut added = false;
        for path in paths {
            if self.filter.covers(&path, false) {
                self.pending_refresh.insert(path);
                added = true;
            }
        }
        if added && self.refresh_task.is_none() {
            self.launch_refresh(cx);
        }
    }

    pub fn when_refreshed(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.refresh_task.is_none() && self.pending_refresh.is_empty() {
            return Task::ready(());
        }
        let (tx, rx) = async_channel::bounded(1);
        self.refresh_waiters.push(tx);
        cx.spawn(async move |_, _| {
            let _ = rx.recv().await;
        })
    }

    fn on_store(
        &mut self,
        store: Entity<DocumentStore>,
        event: &StoreEvent,
        cx: &mut Context<Self>,
    ) {
        let StoreEvent::Saved { path, rev, .. } = event else {
            return;
        };
        if store
            .read(cx)
            .state(path)
            .is_some_and(|s| s.live_rev > *rev)
        {
            return;
        }
        self.refresh_paths(std::iter::once(path.as_path().to_path_buf()), cx);
    }

    pub fn dispatch_watch_event(&mut self, event: &WatchEvent, cx: &mut Context<Self>) {
        match event {
            WatchEvent::Rescan => self.start_scan(cx),
            WatchEvent::Changed(paths) => {
                self.mark_others(paths, cx);
                self.refresh_paths(paths.iter().cloned(), cx)
            }
        }
        self.store
            .update(cx, |s, cx| s.notify_watch_event(event, cx));
    }

    fn mark_others(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let others = paths
            .iter()
            .filter(|p| !self.filter.covers(p, false) && self.filter.holds(p, false));
        let marks: Vec<(PathBuf, bool)> = others.map(|p| (p.clone(), p.exists())).collect();
        let mut changed = false;
        for (path, there) in marks {
            changed |= match there {
                true => path.is_file() && self.index.mark_other(path, true),
                false => self.index.remove_under(&path),
            };
        }
        if changed {
            self.publish(cx);
        }
    }

    fn start_scan(&mut self, cx: &mut Context<Self>) {
        let scan_gen = self.index.next_gen();
        self.start_scan_at(scan_gen, cx);
    }

    fn start_scan_at(&mut self, scan_gen: u64, cx: &mut Context<Self>) {
        let (scope, batch_size) = (self.scope.clone(), self.batch_size);
        self.scan_task = Some(cx.spawn(async move |this, cx| {
            let cancel = Arc::new(AtomicBool::new(false));
            let (_guard, bg, wc) = (
                CancelOnDrop(Arc::clone(&cancel)),
                cx.background_executor().clone(),
                Arc::clone(&cancel),
            );
            let scan = unblock(&bg, move || scope.scan(|| wc.load(Ordering::Acquire))).await;
            let (files, folders, others) = (scan.notes, scan.folders, scan.others);
            let filter = scan.filter;
            if cancel.load(Ordering::Acquire)
                || this
                    .update(cx, |nb, cx| {
                        nb.filter = Arc::new(filter);
                        let dirs = nb.index.set_folders(scan_gen, folders);
                        if nb.index.set_others(scan_gen, others) | dirs {
                            nb.publish(cx);
                        }
                    })
                    .is_err()
            {
                return;
            }
            let mut seen: HashSet<PathBuf> = files.iter().cloned().collect();
            for chunk in files.chunks(batch_size) {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                let (parsed, removed) = read_and_parse(chunk.to_vec(), &bg, &cancel).await;
                removed.iter().for_each(|g| {
                    seen.remove(g);
                });
                if cancel.load(Ordering::Acquire)
                    || this
                        .update(cx, |nb, cx| {
                            if nb.index.apply_changes(scan_gen, parsed, removed) {
                                nb.publish(cx);
                            }
                        })
                        .is_err()
                {
                    return;
                }
            }
            if !cancel.load(Ordering::Acquire) {
                let _ = this.update(cx, |nb, cx| {
                    nb.scan_task = None;
                    if nb.index.finish_scan(scan_gen, &seen) {
                        nb.publish(cx);
                    }
                });
            }
        }));
    }

    fn launch_refresh(&mut self, cx: &mut Context<Self>) {
        if self.pending_refresh.is_empty() {
            self.refresh_task = None;
            for tx in self.refresh_waiters.drain(..) {
                let _ = tx.try_send(());
            }
            return;
        }
        let batch: Vec<_> = std::mem::take(&mut self.pending_refresh)
            .into_iter()
            .collect();
        let refresh_gen = self.index.next_gen();
        self.refresh_task = Some(cx.spawn(async move |this, cx| {
            let cancel = Arc::new(AtomicBool::new(false));
            let _guard = CancelOnDrop(Arc::clone(&cancel));
            let (parsed, removed) =
                read_and_parse(batch, &cx.background_executor().clone(), &cancel).await;
            if !cancel.load(Ordering::Acquire) {
                let _ = this.update(cx, |nb, cx| {
                    if nb.index.apply_changes(refresh_gen, parsed, removed) {
                        nb.publish(cx);
                    }
                    nb.launch_refresh(cx);
                });
            }
        }));
    }

    pub fn when_ready(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        if self.snapshot.is_ready() {
            return Task::ready(true);
        }
        let (tx, rx) = async_channel::bounded(1);
        self.ready_waiters.push(tx);
        cx.spawn(async move |_, _| rx.recv().await.is_ok())
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let snap = self.index.snapshot();
        self.snapshot = Arc::clone(&snap);
        if snap.is_ready() {
            for tx in self.ready_waiters.drain(..) {
                _ = tx.try_send(());
            }
        }
        cx.emit(snap);
    }
}

async fn read_and_parse(
    paths: Vec<PathBuf>,
    bg: &gpui::BackgroundExecutor,
    cancel: &Arc<AtomicBool>,
) -> (Vec<(PathBuf, Vec<Note>)>, Vec<PathBuf>) {
    let rc = Arc::clone(cancel);
    let (raw, removed) = unblock(bg, move || {
        let (mut raw, mut removed) = (Vec::new(), Vec::new());
        for path in paths {
            if rc.load(Ordering::Acquire) {
                break;
            }
            match notebook::read_text(&path) {
                Ok((src, modified)) => raw.push((path, src, modified)),
                Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) => {}
                Err(_) => removed.push(path),
            }
        }
        (raw, removed)
    })
    .await;
    if cancel.load(Ordering::Acquire) {
        return (Vec::new(), Vec::new());
    }
    let pc = Arc::clone(cancel);
    let parsed = bg
        .spawn_with_priority(Priority::Low, async move {
            raw.into_iter()
                .take_while(|_| !pc.load(Ordering::Acquire))
                .map(|(p, src, at)| (p.clone(), notes_read(&org_syntax::parse(&src), &p, at)))
                .collect()
        })
        .await;
    (parsed, removed)
}
