use crate::changed::{Changed, RecentChanged};
use crate::io::{is_gone, modified, unblock, write_state};
use crate::path::{decode_path, encode_path};
use gpui::{BackgroundExecutor, Task};
use notebook::{Note, Scope};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use std::{fs, io};

pub const RECENT_LIMIT: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentNote {
    pub path: PathBuf,
    pub caret: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentNotes(pub Vec<RecentNote>);

impl RecentNotes {
    pub fn opened(&mut self, path: &Path, caret: usize) {
        self.0.retain(|n| n.path != path);
        let path = path.to_path_buf();
        self.0.insert(0, RecentNote { path, caret });
        self.0.truncate(RECENT_LIMIT);
    }

    pub fn left(&mut self, path: &Path, caret: usize) {
        match self.0.iter_mut().find(|n| n.path == path) {
            Some(note) => note.caret = caret,
            None => self.opened(path, caret),
        }
    }

    pub fn remove(&mut self, path: &Path) -> bool {
        let before = self.0.len();
        self.0.retain(|n| n.path != path);
        self.0.len() != before
    }

    pub fn changed(&mut self, change: notebook::PathChange) {
        let mut seen = HashSet::new();
        (self.0).retain_mut(|n| change.follow(&mut n.path) && seen.insert(n.path.clone()));
    }

    pub fn caret_of(&self, path: &Path) -> Option<usize> {
        self.0.iter().find(|n| n.path == path).map(|n| n.caret)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentEntry {
    pub path: PathBuf,
    pub rank: usize,
    pub scope: Option<Scope>,
    pub notebook: String,
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub modified: Option<SystemTime>,
    pub read: bool,
}

impl RecentEntry {
    pub fn name(&self) -> String {
        let stem = || notebook::stem(&self.path);
        self.title.clone().unwrap_or_else(stem)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentSnapshot {
    entries: Vec<RecentEntry>,
}

impl RecentSnapshot {
    pub fn new(entries: Vec<RecentEntry>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[RecentEntry] {
        &self.entries
    }

    pub fn entry(&self, path: &Path) -> Option<&RecentEntry> {
        self.entries.iter().find(|e| e.path == path)
    }

    pub fn changed_to(&self, next: Arc<Self>, mut moved: Vec<(PathBuf, PathBuf)>) -> RecentChanged {
        let (mut added, mut updated) = (Vec::new(), Vec::new());
        for entry in &next.entries {
            match self.entry(&entry.path) {
                None => added.push(entry.path.clone()),
                Some(before) if before != entry => updated.push(entry.path.clone()),
                Some(_) => {}
            }
        }
        let gone = |e: &&RecentEntry| next.entry(&e.path).is_none();
        let removed = self.entries.iter().filter(gone);
        let mut removed: Vec<PathBuf> = removed.map(|e| e.path.clone()).collect();
        for paths in [&mut added, &mut removed, &mut updated] {
            paths.sort();
        }
        moved.retain(|(from, to)| removed.contains(from) && added.contains(to));
        Changed {
            added,
            removed,
            updated,
            moved,
            snapshot: next,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentMeta {
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub modified: Option<SystemTime>,
}

impl From<&Note> for RecentMeta {
    fn from(note: &Note) -> Self {
        Self {
            title: Some(note.title.clone()),
            tags: note.tags.clone(),
            modified: note.modified,
        }
    }
}

pub fn read_recent_meta(path: &Path) -> Option<RecentMeta> {
    let Ok((text, modified)) = notebook::read_text(path) else {
        return (!is_gone(path)).then(|| RecentMeta {
            modified: modified(path),
            ..Default::default()
        });
    };
    let notes = notebook::notes_read(&org_syntax::parse(&text), path, modified);
    notes.first().map(RecentMeta::from)
}

#[derive(Default)]
struct WriterInner {
    in_flight: bool,
    pending: Option<Vec<RecentNote>>,
    waiters: Vec<async_channel::Sender<()>>,
}

#[expect(clippy::disallowed_types, reason = "#220")]
struct ClearInFlight(Option<Arc<std::sync::Mutex<WriterInner>>>);
impl Drop for ClearInFlight {
    fn drop(&mut self) {
        if let Some(state) = self.0.take()
            && let Ok(mut st) = state.lock()
        {
            st.in_flight = false;
            for tx in st.waiters.drain(..) {
                let _ = tx.try_send(());
            }
        }
    }
}

#[expect(clippy::disallowed_types, reason = "#220")]
pub struct RecentWriter {
    file: PathBuf,
    state: Arc<std::sync::Mutex<WriterInner>>,
    _task: Option<Task<()>>,
}

impl RecentWriter {
    #[expect(clippy::disallowed_types, reason = "#220")]
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            state: Arc::new(std::sync::Mutex::new(WriterInner::default())),
            _task: None,
        }
    }

    fn enqueue_inner(
        &mut self,
        entries: Vec<RecentNote>,
        waiter: Option<async_channel::Sender<()>>,
        bg: &BackgroundExecutor,
    ) {
        let mut st = self.state.lock().unwrap();
        st.pending = Some(entries);
        if let Some(tx) = waiter {
            st.waiters.push(tx);
        }
        if st.in_flight {
            return;
        }
        st.in_flight = true;
        drop(st);
        let (file, state, bg_loop) = (self.file.clone(), Arc::clone(&self.state), bg.clone());
        self._task = Some(bg.spawn(async move {
            let mut guard = ClearInFlight(Some(Arc::clone(&state)));
            loop {
                let batch = {
                    let mut st = state.lock().unwrap();
                    match st.pending.take() {
                        Some(batch) => batch,
                        None => {
                            st.in_flight = false;
                            for tx in st.waiters.drain(..) {
                                let _ = tx.try_send(());
                            }
                            guard.0 = None;
                            break;
                        }
                    }
                };
                let f = file.clone();
                let _ = unblock(&bg_loop, move || save_recent(&f, &batch)).await;
            }
            #[cfg(test)]
            tests::pause_before_exit().await;
        }));
    }

    pub fn enqueue(&mut self, entries: Vec<RecentNote>, bg: &BackgroundExecutor) {
        self.enqueue_inner(entries, None, bg);
    }

    pub fn flush(&mut self, entries: Vec<RecentNote>, bg: &BackgroundExecutor) -> Task<()> {
        let (tx, rx) = async_channel::bounded(1);
        self.enqueue_inner(entries, Some(tx), bg);
        bg.spawn(async move {
            let _ = rx.recv().await;
        })
    }
}

pub fn save_recent(file: &Path, notes: &[RecentNote]) -> io::Result<()> {
    let mut out = String::new();
    for note in notes {
        let _ = writeln!(out, "{}\t{}", note.caret, encode_path(&note.path));
    }
    write_state(file, out.as_bytes())
}

pub fn load_recent(file: &Path) -> io::Result<RecentNotes> {
    let raw = match fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(RecentNotes::default()),
        Err(e) => return Err(e),
    };
    let mut list = RecentNotes::default();
    for line in raw.lines().rev() {
        if let Some((c, enc)) = line.split_once('\t')
            && let (Ok(caret), Some(path)) = (c.parse(), decode_path(enc))
        {
            list.opened(&path, caret);
        }
    }
    Ok(list)
}

#[cfg(test)]
#[path = "recent_tests.rs"]
mod tests;
