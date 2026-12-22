use crate::changed::IndexChanged;
use crate::io::unblock;
pub use crate::live_index::{Arrivals, LiveIndex};
use crate::path::CanonicalPath;
use crate::store::{DocumentStore, StoreEvent};
use crate::watch::{
    WatchEvent, WatchSource, Watches, debounce_loop, start_os_watcher, walk_watched,
};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Priority, Subscription, Task};
use notebook::{Complete, Filter, Index, Kind, Note, Progress, Scope, notes_in, notes_read};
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

    pub(crate) fn rules(&self) -> &Filter {
        self.index.rules()
    }

    pub(crate) fn was_folder(&self, gone: &Path) -> bool {
        let walking = self.scan_task.is_some() || self.index.progress() == Progress::Walking;
        match self.index.held(gone) {
            Some(kind) => kind == Kind::Folder,
            None => walking && gone.extension().is_none() && self.rules().holds(gone, true),
        }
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
        let (changed, arrivals, reread) = self.index.moved(from, to);
        if changed {
            self.publish(cx);
        }
        self.refresh_paths(reread, cx);
        arrivals
    }

    pub fn record_arrived(&mut self, arrivals: &Arrivals, cx: &mut Context<Self>) {
        let (changed, notes) = self.index.arrived(arrivals);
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
        self.pending_refresh.extend(paths);
        if self.refresh_task.is_none() {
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
        let mut there = Arrivals::default();
        let mut changed = false;
        for path in paths {
            if self.index.kind(path, false) != Kind::Other {
                continue;
            }
            if path.is_file() {
                there.others.push(path.clone());
            } else if !path.is_dir() || self.index.kind(path, true) != Kind::Folder {
                changed |= self.index.remove_under(path);
            }
        }
        if self.index.arrived(&there).0 || changed {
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
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let Ok(files) = this.update(cx, |nb, cx| {
                let files = nb.index.apply_walk(scan_gen, scan);
                nb.publish(cx);
                files
            }) else {
                return;
            };
            let mut seen: HashSet<PathBuf> = files.iter().cloned().collect();
            for chunk in files.chunks(batch_size) {
                if cancel.load(Ordering::Acquire) {
                    return;
                }
                let Reads {
                    parsed, removed, ..
                } = read_and_parse(chunk.to_vec(), &bg, &cancel).await;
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
        let batch: Vec<_> = std::mem::take(&mut self.pending_refresh)
            .into_iter()
            .filter(|p| self.index.kind(p, false) == Kind::Note)
            .collect();
        if batch.is_empty() {
            self.refresh_task = None;
            for tx in self.refresh_waiters.drain(..) {
                let _ = tx.try_send(());
            }
            return;
        }
        let refresh_gen = self.index.next_gen();
        self.refresh_task = Some(cx.spawn(async move |this, cx| {
            let cancel = Arc::new(AtomicBool::new(false));
            let _guard = CancelOnDrop(Arc::clone(&cancel));
            let Reads {
                parsed,
                removed,
                missing,
            } = read_and_parse(batch, &cx.background_executor().clone(), &cancel).await;
            if !cancel.load(Ordering::Acquire) {
                let _ = this.update(cx, |nb, cx| {
                    let mut changed = nb.index.apply_changes(refresh_gen, parsed, removed);
                    for path in missing {
                        changed |= nb.index.remove_under_at(&path, refresh_gen);
                    }
                    if changed {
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

#[derive(Default)]
struct Reads {
    parsed: Vec<(PathBuf, Vec<Note>)>,
    removed: Vec<PathBuf>,
    missing: Vec<PathBuf>,
}

async fn read_and_parse(
    paths: Vec<PathBuf>,
    bg: &gpui::BackgroundExecutor,
    cancel: &Arc<AtomicBool>,
) -> Reads {
    let rc = Arc::clone(cancel);
    let (raw, removed, missing) = unblock(bg, move || {
        let (mut raw, mut removed, mut missing) = (Vec::new(), Vec::new(), Vec::new());
        for path in paths {
            if rc.load(Ordering::Acquire) {
                break;
            }
            match read_retrying(&path) {
                Ok((src, modified)) => raw.push((path, src, modified)),
                Err(e) => {
                    if e.kind() == ErrorKind::NotFound {
                        missing.push(path.clone());
                    }
                    removed.push(path);
                }
            }
        }
        (raw, removed, missing)
    })
    .await;
    if cancel.load(Ordering::Acquire) {
        return Reads::default();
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
    Reads {
        parsed,
        removed,
        missing,
    }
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
