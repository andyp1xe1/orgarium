//! The notes opened lately, newest first, each with where its caret was: the dashboard lists them, and a note
//! opens again at its caret. One `<caret>\t<encoded path>` line a note in the state folder.
use crate::io::{atomic_write, unblock};
use crate::path::{CanonicalPath, decode_path, encode_path};
use gpui::{BackgroundExecutor, Task};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::{fs, io};

/// A note opened lately, and its caret's byte offset when it was last seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentNote {
    pub path: CanonicalPath,
    pub caret: usize,
}

#[derive(Default)]
struct WriterInner {
    in_flight: bool,
    pending: Option<Vec<RecentNote>>,
    waiters: Vec<async_channel::Sender<()>>,
}

struct ClearInFlight(Option<Arc<Mutex<WriterInner>>>);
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

/// Latest-wins background writer for the list.
pub struct RecentWriter {
    file: PathBuf,
    state: Arc<Mutex<WriterInner>>,
    _task: Option<Task<()>>,
}

impl RecentWriter {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            state: Arc::new(Mutex::new(WriterInner::default())),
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

    /// Queue `entries` to write; replaces any unstarted snapshot while a write is in flight.
    pub fn enqueue(&mut self, entries: Vec<RecentNote>, bg: &BackgroundExecutor) {
        self.enqueue_inner(entries, None, bg);
    }

    /// Queue `entries` and return a task that completes once the latest snapshot is on disk.
    pub fn flush(&mut self, entries: Vec<RecentNote>, bg: &BackgroundExecutor) -> Task<()> {
        let (tx, rx) = async_channel::bounded(1);
        self.enqueue_inner(entries, Some(tx), bg);
        bg.spawn(async move {
            let _ = rx.recv().await;
        })
    }
}

/// How many notes the list keeps.
pub const RECENT_LIMIT: usize = 100;

/// The user's list: `$XDG_STATE_HOME/orgarium/recent` on Unix, `%LOCALAPPDATA%\orgarium\recent` on Windows.
pub fn default_recent_path() -> Option<PathBuf> {
    crate::state::state_dir().map(|d| d.join("recent"))
}

/// Put `path` first in `list` with `caret`, dropping its older place and what falls past [`RECENT_LIMIT`].
pub fn remember(list: &mut Vec<RecentNote>, path: &CanonicalPath, caret: usize) {
    list.retain(|n| n.path != *path);
    list.insert(
        0,
        RecentNote {
            path: path.clone(),
            caret,
        },
    );
    list.truncate(RECENT_LIMIT);
}

/// Write `entries` atomically as `<caret>\t<encoded_path>` lines.
pub fn save_recent(file: &Path, entries: &[RecentNote]) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = String::new();
    for entry in entries {
        let _ = writeln!(
            out,
            "{}\t{}",
            entry.caret,
            encode_path(entry.path.as_path())
        );
    }
    atomic_write(file, out.as_bytes())
}

/// Read the list in `file`, newest first; a missing file is an empty list, and a note that is gone is left out.
pub fn load_recent(file: &Path) -> io::Result<Vec<RecentNote>> {
    let raw = match fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let (mut out, mut seen) = (Vec::new(), std::collections::HashSet::new());
    for line in raw.lines() {
        if let Some((c, enc)) = line.split_once('\t')
            && let (Ok(caret), Some(dec)) = (c.parse(), decode_path(enc))
            && let Ok(path) = CanonicalPath::resolve(&dec)
            && seen.insert(path.clone())
        {
            out.push(RecentNote { path, caret });
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "recent_tests.rs"]
mod tests;
