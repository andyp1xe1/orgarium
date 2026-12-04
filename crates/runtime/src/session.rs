//! Lossless plain-text session persistence storing open note paths and carets across restarts.
use crate::io::{atomic_write, unblock};
use crate::path::{CanonicalPath, decode_path, encode_path};
use gpui::{BackgroundExecutor, Task};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::{fs, io};

/// One open note and its caret offset saved in the session file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionEntry {
    pub path: CanonicalPath,
    pub caret: usize,
}

#[derive(Default)]
struct WriterInner {
    in_flight: bool,
    pending: Option<Vec<SessionEntry>>,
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

/// Latest-wins background writer for the session file.
pub struct SessionWriter {
    file: PathBuf,
    state: Arc<Mutex<WriterInner>>,
    _task: Option<Task<()>>,
}

impl SessionWriter {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            state: Arc::new(Mutex::new(WriterInner::default())),
            _task: None,
        }
    }

    fn enqueue_inner(
        &mut self,
        entries: Vec<SessionEntry>,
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
                let _ = unblock(&bg_loop, move || save_session(&f, &batch)).await;
            }
            #[cfg(test)]
            tests::pause_before_exit().await;
        }));
    }

    /// Queue `entries` to write; replaces any unstarted snapshot while a write is in flight.
    pub fn enqueue(&mut self, entries: Vec<SessionEntry>, bg: &BackgroundExecutor) {
        self.enqueue_inner(entries, None, bg);
    }

    /// Queue `entries` and return a task that completes once the latest snapshot is on disk.
    pub fn flush(&mut self, entries: Vec<SessionEntry>, bg: &BackgroundExecutor) -> Task<()> {
        let (tx, rx) = async_channel::bounded(1);
        self.enqueue_inner(entries, Some(tx), bg);
        bg.spawn(async move {
            let _ = rx.recv().await;
        })
    }
}

/// Default per-user session file (`$XDG_STATE_HOME/orgarium/session` on Unix).
pub fn default_session_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("session"))
}

/// Default per-user log file of an app started in the background (`$XDG_STATE_HOME/orgarium/log` on Unix).
pub fn default_log_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("log"))
}

pub(crate) fn state_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir).join("orgarium"));
    }
    #[cfg(unix)]
    return Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state/orgarium"));
    #[cfg(windows)]
    return Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("orgarium"));
    #[cfg(not(any(unix, windows)))]
    None
}

/// Write `entries` atomically as `<caret>\t<encoded_path>` lines.
pub fn save_session(file: &Path, entries: &[SessionEntry]) -> io::Result<()> {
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

/// Read saved session entries from `file`; returns an empty list if the file does not exist.
pub fn load_session(file: &Path) -> io::Result<Vec<SessionEntry>> {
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
            out.push(SessionEntry { path, caret });
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
