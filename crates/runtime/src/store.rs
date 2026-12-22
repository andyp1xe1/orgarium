use crate::io::{ContentHash, read_outcome, unblock, write_outcome};
use crate::note_state::{
    DiskState, Effect, Input, IoOutcome, NoteState, Phase, SaveError, SaveMode,
};
use crate::path::CanonicalPath;
use crate::watch::WatchEvent;
use gpui::{App, Context, EventEmitter, Task};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

pub const AUTOSAVE_DELAY: Duration = Duration::from_millis(500);

type RevReader = Box<dyn Fn(&App) -> Option<u64>>;
type SnapshotReader = Box<dyn Fn(&App) -> Option<(u64, String)>>;
pub type FlushResult = Result<Vec<(CanonicalPath, u64)>, (CanonicalPath, SaveError)>;

pub struct NoteReader {
    rev: RevReader,
    snapshot: SnapshotReader,
}

impl NoteReader {
    pub fn new(
        rev: impl Fn(&App) -> Option<u64> + 'static,
        snapshot: impl Fn(&App) -> Option<(u64, String)> + 'static,
    ) -> Self {
        Self {
            rev: Box::new(rev),
            snapshot: Box::new(snapshot),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreEvent {
    Saved {
        path: CanonicalPath,
        rev: u64,
        text: Arc<str>,
    },
    Reload {
        path: CanonicalPath,
        text: Arc<str>,
        hash: ContentHash,
        epoch: u64,
    },
    PhaseChanged {
        path: CanonicalPath,
        phase: Phase,
    },
}

type Waiter = (
    u64,
    bool,
    async_channel::Sender<(CanonicalPath, Result<u64, SaveError>)>,
);

struct OpenDoc {
    reader: Option<NoteReader>,
    state: NoteState,
    debounce: Option<Task<()>>,
    io_task: Option<Task<()>>,
    /// The text the write in flight took, kept so a move can restart it after the page has gone.
    writing: Option<(u64, String)>,
    waiters: Vec<Waiter>,
}

impl OpenDoc {
    fn live_rev(&self, cx: &App) -> Option<u64> {
        self.reader.as_ref().and_then(|r| (r.rev)(cx))
    }

    fn current_rev(&self, cx: &App) -> u64 {
        self.live_rev(cx)
            .unwrap_or(self.state.live_rev)
            .max(self.state.live_rev)
    }

    fn is_clean(&self, cx: &App) -> bool {
        self.state.is_clean() && self.live_rev(cx).is_none_or(|r| r <= self.state.saved_rev)
    }
}

#[derive(Default)]
pub struct DocumentStore {
    docs: BTreeMap<CanonicalPath, OpenDoc>,
}

impl EventEmitter<StoreEvent> for DocumentStore {}

impl DocumentStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self, path: &CanonicalPath) -> Option<&NoteState> {
        self.docs.get(path).map(|d| &d.state)
    }

    pub fn is_leased(&self, path: &CanonicalPath) -> bool {
        self.state(path).is_some_and(|s| s.leased)
    }

    pub fn is_clean(&self, path: &CanonicalPath, cx: &App) -> bool {
        self.docs.get(path).is_none_or(|d| d.is_clean(cx))
    }

    pub fn register(&mut self, path: CanonicalPath, base: DiskState, rev: u64, reader: NoteReader) {
        if let Some(doc) = self.docs.get_mut(&path) {
            (doc.reader, doc.debounce, doc.io_task) = (Some(reader), None, None);
            doc.state.reset(base, rev);
        } else {
            self.docs.insert(
                path,
                OpenDoc {
                    reader: Some(reader),
                    state: NoteState::new(base, rev),
                    debounce: None,
                    io_task: None,
                    writing: None,
                    waiters: Vec::new(),
                },
            );
        }
    }

    pub fn rebind_reader(&mut self, path: &CanonicalPath, reader: NoteReader) {
        if let Some(doc) = self.docs.get_mut(path) {
            doc.reader = Some(reader);
        }
    }

    pub fn unregister(&mut self, path: &CanonicalPath, cx: &App) {
        let remove = self.docs.get_mut(path).is_some_and(|d| {
            (d.reader, d.debounce) = (None, None);
            d.is_clean(cx)
        });
        if remove {
            self.docs.remove(path);
        }
    }

    pub fn write_on_exit(&self, cx: &App) -> impl Future<Output = ()> + use<> {
        let bg = cx.background_executor().clone();
        let writes: Vec<_> = self
            .docs
            .iter()
            .filter(|(_, d)| !d.is_clean(cx))
            .filter_map(|(path, d)| {
                let (rev, text) = (d.reader.as_ref()?.snapshot)(cx)?;
                let (path, base) = (path.clone(), d.state.base.hash());
                Some(move || write_outcome(&path, base, SaveMode::Normal, rev, text))
            })
            .collect();
        async move {
            for write in writes {
                unblock(&bg, write).await;
            }
        }
    }

    pub fn discard(&mut self, path: &CanonicalPath) {
        self.docs.remove(path);
    }

    pub fn open_paths_under(&self, path: &std::path::Path) -> Vec<CanonicalPath> {
        self.docs
            .keys()
            .filter(|k| k.as_path().starts_with(path))
            .cloned()
            .collect()
    }

    pub fn discard_under(&mut self, path: &std::path::Path) -> Vec<CanonicalPath> {
        let targets = self.open_paths_under(path);
        for p in &targets {
            self.docs.remove(p);
        }
        targets
    }

    pub fn rebind_under(
        &mut self,
        from: &std::path::Path,
        to: &std::path::Path,
        cx: &mut Context<Self>,
    ) -> Vec<(CanonicalPath, CanonicalPath)> {
        let pairs: Vec<(CanonicalPath, CanonicalPath)> = self
            .docs
            .keys()
            .filter_map(|old| {
                let next = notebook::remap_path(old.as_path(), from, to)?;
                Some((old.clone(), CanonicalPath::from_resolved(next)))
            })
            .collect();
        let mut moved = Vec::with_capacity(pairs.len());
        for (old, new) in pairs {
            if let Some(mut doc) = self.docs.remove(&old) {
                (doc.io_task, doc.debounce) = (None, None);
                let dirty = doc.state.phase == Phase::Dirty;
                self.docs.insert(new.clone(), doc);
                self.send(&new, Input::Rebound, cx);
                if dirty {
                    self.arm_debounce(&new, cx);
                }
                moved.push((old, new));
            }
        }
        moved
    }

    fn arm_debounce(&mut self, path: &CanonicalPath, cx: &mut Context<Self>) {
        if let Some(d) = self.docs.get_mut(path) {
            let target = path.clone();
            d.debounce = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(AUTOSAVE_DELAY).await;
                let _ = this.update(cx, |s, cx| s.send(&target, Input::DebounceFired, cx));
            }));
        }
    }

    pub fn notify_watch_event(&mut self, event: &WatchEvent, cx: &mut Context<Self>) {
        let targets: Vec<_> = match event {
            WatchEvent::Rescan => self.docs.keys().cloned().collect(),
            WatchEvent::Changed(paths) => (self.docs.keys())
                .filter(|doc| paths.iter().any(|p| doc.as_path().starts_with(p)))
                .cloned()
                .collect(),
        };
        for path in targets {
            self.send(&path, Input::DiskChanged, cx);
        }
    }

    pub fn flush_one(
        &mut self,
        path: &CanonicalPath,
        force: bool,
        check_lease: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<u64, SaveError>> {
        self.flush_map(std::slice::from_ref(path), force, check_lease, cx, |res| {
            res.map(|pairs| pairs.into_iter().next().map_or(0, |(_, r)| r))
                .map_err(|(_, e)| e)
        })
    }

    pub fn flush(
        &mut self,
        paths: Vec<CanonicalPath>,
        force: bool,
        check_lease: bool,
        cx: &mut Context<Self>,
    ) -> Task<FlushResult> {
        self.flush_map(&paths, force, check_lease, cx, std::convert::identity)
    }

    fn flush_map<R: 'static>(
        &mut self,
        paths: &[CanonicalPath],
        force: bool,
        check_lease: bool,
        cx: &mut Context<Self>,
        map: impl FnOnce(FlushResult) -> R + 'static,
    ) -> Task<R> {
        if check_lease && let Some(p) = paths.iter().find(|p| self.is_leased(p)) {
            return Task::ready(map(Err((p.clone(), SaveError::Leased))));
        }
        if paths.is_empty() {
            return Task::ready(map(Ok(Vec::new())));
        }
        let count = paths.len();
        let (tx, rx) = async_channel::unbounded();
        for path in paths {
            self.enqueue_waiter(path, force, tx.clone(), cx);
        }
        cx.spawn(async move |this, cx| {
            let (mut out, mut err, mut remaining) = (Vec::with_capacity(count), None, count);
            while remaining > 0 {
                let Ok((p, res)) = rx.recv().await else { break };
                let res = match res {
                    Ok(rev) => this
                        .update(cx, |s, cx| {
                            let Some(d) = s.docs.get(&p) else {
                                return Ok(Some(rev));
                            };
                            if d.live_rev(cx).is_none() || d.is_clean(cx) {
                                return Ok(Some(d.state.saved_rev));
                            }
                            if check_lease && d.state.leased {
                                return Err(SaveError::Leased);
                            }
                            s.enqueue_waiter(&p, false, tx.clone(), cx);
                            Ok(None)
                        })
                        .unwrap_or(Ok(Some(rev))),
                    Err(e) => Err(e),
                };
                match res {
                    Ok(None) => continue,
                    Ok(Some(saved)) => out.push((p, saved)),
                    Err(e) => _ = err.get_or_insert((p, e)),
                }
                remaining -= 1;
            }
            map(err.map_or(Ok(out), Err))
        })
    }

    fn enqueue_waiter(
        &mut self,
        path: &CanonicalPath,
        force: bool,
        tx: async_channel::Sender<(CanonicalPath, Result<u64, SaveError>)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(doc) = self.docs.get_mut(path) {
            let rev = doc.current_rev(cx);
            doc.waiters.push((rev, force, tx));
            self.send(path, Input::Flush { rev, force }, cx);
        } else {
            let _ = tx.try_send((path.clone(), Ok(0)));
        }
    }

    pub fn send(&mut self, path: &CanonicalPath, input: Input, cx: &mut Context<Self>) {
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        for effect in doc.state.apply(input) {
            match effect {
                Effect::ArmDebounce => self.arm_debounce(path, cx),
                Effect::CancelDebounce => {
                    if let Some(d) = self.docs.get_mut(path) {
                        d.debounce = None;
                    }
                }
                Effect::StartWrite {
                    op_id,
                    expected_base,
                    mode,
                } => {
                    let snapshot = self.docs.get(path).and_then(|d| {
                        let page = d.reader.as_ref().and_then(|r| (r.snapshot)(cx));
                        page.or_else(|| d.writing.clone())
                    });
                    let Some((rev, text)) = snapshot else {
                        let outcome = IoOutcome::Aborted;
                        self.send(path, Input::IoDone { op_id, outcome }, cx);
                        continue;
                    };
                    if let Some(d) = self.docs.get_mut(path) {
                        d.writing = Some((rev, text.clone()));
                    }
                    let p = path.clone();
                    self.spawn_io(
                        path,
                        op_id,
                        move || write_outcome(&p, expected_base, mode, rev, text),
                        cx,
                    );
                }
                Effect::StartRead { op_id } => {
                    let p = path.clone();
                    self.spawn_io(path, op_id, move || read_outcome(&p), cx);
                }
                Effect::ApplyReload { text, hash, epoch } => {
                    if let Some(d) = self.docs.get_mut(path) {
                        d.reader = None;
                    }
                    cx.emit(StoreEvent::Reload {
                        path: path.clone(),
                        text,
                        hash,
                        epoch,
                    });
                }
                Effect::UpdateIndex { rev, text } => {
                    cx.emit(StoreEvent::Saved {
                        path: path.clone(),
                        rev,
                        text,
                    });
                }
                Effect::ResolveWaiters { up_to_rev } => {
                    let saved = self.docs.get(path).map_or(0, |d| d.state.saved_rev);
                    self.drain_waiters(path, |t, _| t <= up_to_rev, Ok(saved));
                }
                Effect::FailWaiters {
                    err,
                    include_forced,
                } => self.drain_waiters(path, |_, f| include_forced || !f, Err(err)),
                Effect::NotifyPhase => {
                    if let Some(phase) = self.docs.get(path).map(|d| d.state.phase.clone()) {
                        cx.emit(StoreEvent::PhaseChanged {
                            path: path.clone(),
                            phase,
                        });
                    }
                }
            }
        }
    }

    fn drain_waiters(
        &mut self,
        path: &CanonicalPath,
        pred: impl Fn(u64, bool) -> bool,
        res: Result<u64, SaveError>,
    ) {
        if let Some(d) = self.docs.get_mut(path) {
            d.waiters.retain(|(t, f, tx)| {
                if pred(*t, *f) {
                    let _ = tx.try_send((path.clone(), res.clone()));
                    false
                } else {
                    true
                }
            });
        }
    }

    fn spawn_io(
        &mut self,
        path: &CanonicalPath,
        op_id: u64,
        work: impl FnOnce() -> IoOutcome + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        let done = path.clone();
        doc.io_task = Some(cx.spawn(async move |this, cx| {
            let outcome = unblock(&cx.background_executor().clone(), work).await;
            let _ = this.update(cx, |s, cx| {
                if let Some(d) = s.docs.get_mut(&done) {
                    d.writing = None;
                }
                s.send(&done, Input::IoDone { op_id, outcome }, cx)
            });
        }));
    }
}
