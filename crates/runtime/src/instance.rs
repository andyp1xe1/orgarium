//! Single-instance process coordination via a lifetime kernel file lock and local socket hand-off.
use crate::path::{CanonicalPath, decode_path, encode_path};
use interprocess::local_socket::{ListenerOptions, Name, prelude::*};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const HANDOFF_TIMEOUT: Duration = Duration::from_millis(500);
const POLL_STEP: Duration = Duration::from_millis(10);

/// What a later launch asks the running app to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Request {
    Open(CanonicalPath),
    Quit,
    /// Come forward: a launch with nothing to open. The app raises its window, or shows the dashboard with none.
    Show,
}

/// Result of attempting to become (or hand off to) the single running Orgarium process.
pub enum InstanceRole {
    Primary {
        guard: InstanceGuard,
        incoming: async_channel::Receiver<Request>,
    },
    HandedOff,
    Standalone,
}

/// Holds the lifetime kernel lock and joins the listener thread before unlinking and releasing the lock.
pub struct InstanceGuard {
    ready: Arc<AtomicBool>,
    listener_thread: Option<JoinHandle<()>>,
    sock_path: Option<PathBuf>,
    sock_name: Name<'static>,
    _lock: File,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        let deadline = Instant::now() + HANDOFF_TIMEOUT;
        if let Ok(mut stream) = LocalSocketStream::connect(self.sock_name.borrow()) {
            let _ = stream.set_nonblocking(true);
            let _ = write_all_until(&mut stream, b"shutdown\n", deadline);
        }
        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }
        if let Some(path) = &self.sock_path {
            let _ = fs::remove_file(path);
        }
    }
}

impl InstanceGuard {
    /// Tell launches that ask that the app is up, once its first windows are open.
    pub fn mark_ready(&self) {
        self.ready.store(true, Ordering::Release);
    }
}

/// Coordinates single-instance launch hand-off per user.
pub struct SingleInstance;

impl SingleInstance {
    pub fn acquire(paths: &[CanonicalPath]) -> InstanceRole {
        Self::acquire_in(&default_runtime_dir(), paths)
    }

    /// Hand `paths` to the running app without trying to become it. False when no app answers.
    pub fn open_in_running(paths: &[CanonicalPath]) -> bool {
        Self::open_in_running_in(&default_runtime_dir(), paths)
    }

    pub fn open_in_running_in(dir: &Path, paths: &[CanonicalPath]) -> bool {
        let Ok((sock_name, _)) = socket_name(dir) else {
            return false;
        };
        let deadline = Instant::now() + HANDOFF_TIMEOUT;
        LocalSocketStream::connect(sock_name.borrow())
            .is_ok_and(|mut stream| send_open(&mut stream, paths, deadline).is_ok())
    }

    /// Ask the running app to quit as its Quit action does. False when no app answers.
    pub fn ask_to_quit() -> bool {
        Self::ask_to_quit_in(&default_runtime_dir())
    }

    pub fn ask_to_quit_in(dir: &Path) -> bool {
        Self::ask(dir, b"quit\n", "ok")
    }

    /// Ask the running app to come forward. False when no app answers.
    pub fn ask_show() -> bool {
        Self::ask_show_in(&default_runtime_dir())
    }

    pub fn ask_show_in(dir: &Path) -> bool {
        Self::ask(dir, b"show\n", "ok")
    }

    /// Whether a running app answers that it is up.
    pub fn is_ready() -> bool {
        Self::is_ready_in(&default_runtime_dir())
    }

    pub fn is_ready_in(dir: &Path) -> bool {
        Self::ask(dir, b"ready\n", "yes")
    }

    fn ask(dir: &Path, request: &[u8], want: &str) -> bool {
        let Ok((sock_name, _)) = socket_name(dir) else {
            return false;
        };
        let deadline = Instant::now() + HANDOFF_TIMEOUT;
        let Ok(mut stream) = LocalSocketStream::connect(sock_name.borrow()) else {
            return false;
        };
        stream.set_nonblocking(true).is_ok()
            && write_all_until(&mut stream, request, deadline).is_ok()
            && read_line_until(&mut stream, deadline).is_ok_and(|l| l.trim() == want)
    }

    pub fn acquire_in(dir: &Path, paths: &[CanonicalPath]) -> InstanceRole {
        if fs::create_dir_all(dir).is_err() {
            return InstanceRole::Standalone;
        }
        let Ok(lock) = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(dir.join("orgarium.lock"))
        else {
            return InstanceRole::Standalone;
        };
        match lock.try_lock() {
            Ok(()) => start_primary(dir, lock),
            Err(TryLockError::WouldBlock) => hand_off(dir, paths),
            Err(TryLockError::Error(_)) => InstanceRole::Standalone,
        }
    }
}

fn start_primary(dir: &Path, lock: File) -> InstanceRole {
    let Ok((sock_name, sock_path)) = socket_name(dir) else {
        return InstanceRole::Standalone;
    };
    if let Some(p) = &sock_path {
        let _ = fs::remove_file(p);
    }
    let Ok(listener) = ListenerOptions::new()
        .name(sock_name.borrow())
        .reclaim_name(false)
        .create_sync()
    else {
        return InstanceRole::Standalone;
    };
    let (tx, rx) = async_channel::unbounded();
    let ready = Arc::new(AtomicBool::new(false));
    let serving = Arc::clone(&ready);
    let Ok(handle) = std::thread::Builder::new()
        .name("orgarium-ipc".into())
        .spawn(move || serve_loop(listener, tx, &serving))
    else {
        if let Some(p) = &sock_path {
            let _ = fs::remove_file(p);
        }
        return InstanceRole::Standalone;
    };
    InstanceRole::Primary {
        guard: InstanceGuard {
            ready,
            listener_thread: Some(handle),
            sock_path,
            sock_name,
            _lock: lock,
        },
        incoming: rx,
    }
}

fn serve_loop(
    listener: LocalSocketListener,
    tx: async_channel::Sender<Request>,
    ready: &AtomicBool,
) {
    for mut conn in listener.incoming().flatten() {
        let _ = conn.set_nonblocking(true);
        let deadline = Instant::now() + HANDOFF_TIMEOUT;
        let Ok(line) = read_line_until(&mut conn, deadline) else {
            continue;
        };
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed == "shutdown" {
            break;
        }
        if trimmed == "ready" {
            let reply: &[u8] = if ready.load(Ordering::Acquire) {
                b"yes\n"
            } else {
                b"no\n"
            };
            let _ = write_all_until(&mut conn, reply, deadline);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("open") {
            for raw in rest.split('\t').filter(|s| !s.is_empty()) {
                if let Some(decoded) = decode_path(raw)
                    && let Ok(canon) = CanonicalPath::resolve(&decoded)
                {
                    let _ = tx.try_send(Request::Open(canon));
                }
            }
            let _ = write_all_until(&mut conn, b"ok\n", deadline);
        }
        let simple = match trimmed {
            "quit" => Some(Request::Quit),
            "show" => Some(Request::Show),
            _ => None,
        };
        if let Some(request) = simple {
            let _ = tx.try_send(request);
            let _ = write_all_until(&mut conn, b"ok\n", deadline);
        }
    }
}

fn hand_off(dir: &Path, paths: &[CanonicalPath]) -> InstanceRole {
    let Ok((sock_name, _)) = socket_name(dir) else {
        return InstanceRole::Standalone;
    };
    let deadline = Instant::now() + HANDOFF_TIMEOUT;
    let mut stream = loop {
        match LocalSocketStream::connect(sock_name.borrow()) {
            Ok(s) => break s,
            Err(_) if Instant::now() < deadline => std::thread::sleep(POLL_STEP),
            Err(_) => return InstanceRole::Standalone,
        }
    };
    if send_open(&mut stream, paths, deadline).is_ok() {
        InstanceRole::HandedOff
    } else {
        InstanceRole::Standalone
    }
}

fn send_open(
    stream: &mut LocalSocketStream,
    paths: &[CanonicalPath],
    deadline: Instant,
) -> io::Result<()> {
    stream.set_nonblocking(true)?;
    let mut payload = String::from("open");
    for path in paths {
        payload.push('\t');
        payload.push_str(&encode_path(path.as_path()));
    }
    payload.push('\n');
    write_all_until(stream, payload.as_bytes(), deadline)?;
    if read_line_until(stream, deadline)?.trim() == "ok" {
        Ok(())
    } else {
        Err(io::Error::other("unexpected ipc reply"))
    }
}

fn poll_io<T>(deadline: Instant, mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match op() {
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(io::Error::from(ErrorKind::TimedOut));
                }
                std::thread::sleep(POLL_STEP);
            }
            res => return res,
        }
    }
}

fn write_all_until(
    stream: &mut LocalSocketStream,
    mut buf: &[u8],
    deadline: Instant,
) -> io::Result<()> {
    while !buf.is_empty() {
        let n = poll_io(deadline, || stream.write(buf))?;
        if n == 0 {
            return Err(io::Error::from(ErrorKind::WriteZero));
        }
        buf = &buf[n..];
    }
    Ok(())
}

fn read_line_until(stream: &mut LocalSocketStream, deadline: Instant) -> io::Result<String> {
    let (mut out, mut byte) = (Vec::with_capacity(256), [0u8; 1]);
    loop {
        if poll_io(deadline, || stream.read(&mut byte))? == 0 {
            break;
        }
        out.push(byte[0]);
        if byte[0] == b'\n' || out.len() >= 1024 * 1024 {
            break;
        }
    }
    String::from_utf8(out).map_err(|_| io::Error::new(ErrorKind::InvalidData, "invalid utf-8"))
}

#[cfg(unix)]
fn socket_name(dir: &Path) -> io::Result<(Name<'static>, Option<PathBuf>)> {
    use interprocess::local_socket::GenericFilePath;
    let path = dir.join("orgarium.sock");
    Ok((
        path.clone().to_fs_name::<GenericFilePath>()?.into_owned(),
        Some(path),
    ))
}

#[cfg(windows)]
fn socket_name(dir: &Path) -> io::Result<(Name<'static>, Option<PathBuf>)> {
    use interprocess::local_socket::GenericNamespaced;
    let pipe = format!(
        "orgarium-{:x?}",
        crate::hash_bytes(dir.to_string_lossy().as_bytes())
    );
    Ok((pipe.to_ns_name::<GenericNamespaced>()?.into_owned(), None))
}

fn default_runtime_dir() -> PathBuf {
    #[cfg(unix)]
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR")
        && !dir.is_empty()
    {
        return PathBuf::from(dir).join("orgarium");
    }
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "user".into());
    std::env::temp_dir().join(format!("orgarium-{user}"))
}
