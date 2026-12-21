use crate::changed::IndexChanged;
use crate::io::unblock;
pub use crate::live_index::{Arrivals, LiveIndex};
use crate::path::CanonicalPath;
use crate::store::{DocumentStore, StoreEvent};
use crate::watch::{
    WatchEvent, WatchSource, Watches, debounce_loop, start_os_watcher, walk_watched,
};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Priority, Subscription, Task};
use notebook::{Complete, Filter, Index, Note, Scope, notes_in, notes_read};
use org_model::Document;
use std::collections::{BTreeSet, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

const INDEX_BATCH_SIZE: usize = 32;
const READ_TRIES: usize = 3;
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
    watches: Option<Arc<Watches>>,
    _store_events: Subscription,
    _watch_task: Task<()>,
    scan_task: Option<Task<()>>,
    pending_refresh: BTreeSet<PathBuf>,
    refresh_task: Option<Task<()>>,
    refresh_waiters: Vec<async_channel::Sender<()>>,
    complete_waiters: Vec<async_channel::Sender<Complete>>,
}

impl EventEmitter<IndexChanged> for Notebook {}

impl Notebook {
    pub fn open(
        scope: Scope,
        store: Entity<DocumentStore>,
        source: WatchSource,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let mut index = LiveIndex::new(scope.clone());
            // Reserve generation 1 synchronously so any live update before the OS watcher starts
            // outranks the initial scan and is never dropped by `finish_scan`.
            let initial_gen = index.next_gen();
            index.begin_scan(initial_gen);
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
                                    .update(cx, |nb: &mut Self, _| nb.watches = Some(Arc::new(w)))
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
                let first =
                    |nb: &mut Self, cx: &mut Context<Self>| match nb.index.awaits_scan(initial_gen)
                    {
                        true => nb.start_scan_at(initial_gen, cx),
                        false => nb.start_scan(cx),
                    };
                if this.update(cx, first).is_err() {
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
                watches: None,
                _store_events,
                _watch_task,
                scan_task: None,
                pending_refresh: BTreeSet::new(),
                refresh_task: None,
                refresh_waiters: Vec::new(),
                complete_waiters: Vec::new(),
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

    pub fn covers(&self, path: &Path) -> Option<bool> {
        let rules_read = matches!(self.scope, Scope::Loose(_)) || self.index.walked();
        match self.filter.covers(path, false) {
            false => Some(false),
            true => rules_read.then_some(true),
        }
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
        self.update_from_read(path, doc, None, cx)
    }

    pub fn update_from_read(
        &mut self,
        path: &CanonicalPath,
        doc: &Document,
        read_at: Option<SystemTime>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.pending_refresh.remove(path.as_path());
        let (at, notes) = (path.as_path().to_path_buf(), notes_in(doc, path.as_path()));
        let changed = self.index.upsert_read(at, notes, read_at);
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

    pub fn record_moved(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) -> Arrivals {
        self.pending_refresh.retain(|p| !p.starts_with(from));
        let filter = Arc::clone(&self.filter);
        let keep = |p: &Path, is_dir| filter.covers(p, is_dir);
        let (changed, arrivals, reread) = self.index.moved(from, to, keep);
        if changed {
            self.publish(cx);
        }
        self.refresh_paths(reread, cx);
        arrivals
    }

    pub fn record_arrived(&mut self, arrivals: &Arrivals, cx: &mut Context<Self>) {
        let mut changed = false;
        for dir in (arrivals.folders.iter()).filter(|d| self.filter.holds(d, true)) {
            changed |= self.index.add_folder(dir.clone());
        }
        let mut notes = Vec::new();
        for file in arrivals.files.iter().chain(&arrivals.others) {
            if self.filter.covers(file, false) {
                notes.push(file.clone());
            } else if self.filter.holds(file, false) {
                changed |= self.index.mark_other(file.clone(), true);
            }
        }
        changed |= self.index.list_arrived(&notes);
        if changed {
            self.publish(cx);
        }
        self.refresh_paths(notes, cx);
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
        self.index.begin_scan(scan_gen);
        let (scope, batch_size) = (self.scope.clone(), self.batch_size);
        let watches = self.watches.clone();
        self.scan_task = Some(cx.spawn(async move |this, cx| {
            let cancel = Arc::new(AtomicBool::new(false));
            let (_guard, bg, wc) = (
                CancelOnDrop(Arc::clone(&cancel)),
                cx.background_executor().clone(),
                Arc::clone(&cancel),
            );
            let walk =
                move || walk_watched(&scope, watches.as_deref(), || wc.load(Ordering::Acquire));
            let scan = unblock(&bg, walk).await;
            let (files, folders, others) = (scan.notes, scan.folders, scan.others);
            let filter = scan.filter;
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let Ok(files) = this.update(cx, |nb, cx| {
                nb.filter = Arc::new(filter);
                let dirs = nb.index.set_folders(scan_gen, folders);
                let listed = nb.index.list(scan_gen, &files);
                if nb.index.set_others(scan_gen, others) | dirs | listed {
                    nb.publish(cx);
                }
                nb.index
                    .unread_first(files.into_iter().map(|n| n.path).collect())
            }) else {
                return;
            };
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

    pub fn complete(&mut self, cx: &mut Context<Self>) -> Task<Option<Complete>> {
        if let Some(complete) = self.snapshot.complete() {
            return Task::ready(Some(complete));
        }
        let (tx, rx) = async_channel::bounded(1);
        self.complete_waiters.push(tx);
        cx.spawn(async move |_, _| rx.recv().await.ok())
    }

    pub fn complete_both(
        a: &Entity<Self>,
        b: &Entity<Self>,
        cx: &mut App,
    ) -> Task<Option<(Complete, Complete)>> {
        let same = a == b;
        let (a, b) = (a.downgrade(), b.downgrade());
        cx.spawn(async move |cx| {
            loop {
                let first = a.update(cx, |nb, cx| nb.complete(cx)).ok()?.await?;
                if same {
                    return Some((first.clone(), first));
                }
                let second = b.update(cx, |nb, cx| nb.complete(cx)).ok()?.await?;
                if let Some(first) = a.read_with(cx, |nb, _| nb.snapshot.complete()).ok()? {
                    return Some((first, second));
                }
            }
        })
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let changed = self.index.take_delta();
        self.snapshot = Arc::clone(&changed.snapshot);
        if let Some(complete) = self.snapshot.complete() {
            for tx in self.complete_waiters.drain(..) {
                _ = tx.try_send(complete.clone());
            }
        }
        cx.emit(changed);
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
            match read_retrying(&path) {
                Ok((src, modified)) => raw.push((path, src, modified)),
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

fn read_retrying(path: &Path) -> std::io::Result<(String, Option<SystemTime>)> {
    let mut tries = 1;
    loop {
        match notebook::read_text(path) {
            Err(e) if e.kind() == ErrorKind::Interrupted && tries < READ_TRIES => tries += 1,
            read => return read,
        }
    }
}
