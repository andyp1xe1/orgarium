pub mod delta;

use gpui::BackgroundExecutor;
use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

struct Hook {
    after_commit: bool,
    started: async_channel::Sender<()>,
    release: async_channel::Receiver<()>,
    count: AtomicUsize,
}

thread_local! {
    static HOOK: RefCell<Option<Arc<Hook>>> = const { RefCell::new(None) };
}

pub struct IoPause {
    started: async_channel::Receiver<()>,
    release: async_channel::Sender<()>,
    hook: Arc<Hook>,
}

impl IoPause {
    pub fn before() -> Self {
        Self::install(false)
    }

    pub fn after_commit() -> Self {
        Self::install(true)
    }

    fn install(after_commit: bool) -> Self {
        let ((started_tx, started), (release, release_rx)) =
            (async_channel::unbounded(), async_channel::unbounded());
        let hook = Arc::new(Hook {
            after_commit,
            started: started_tx,
            release: release_rx,
            count: AtomicUsize::new(0),
        });
        HOOK.with(|h| *h.borrow_mut() = Some(Arc::clone(&hook)));
        Self {
            started,
            release,
            hook,
        }
    }

    pub fn disarm(&self) {
        HOOK.with(|h| *h.borrow_mut() = None);
    }

    pub fn try_take_started(&self) -> bool {
        self.started.try_recv().is_ok()
    }

    pub fn release(&self) {
        let _ = self.release.try_send(());
    }

    pub fn count(&self) -> usize {
        self.hook.count.load(Ordering::Acquire)
    }
}

impl Drop for IoPause {
    fn drop(&mut self) {
        self.disarm();
        for _ in 0..self.count() {
            let _ = self.release.try_send(());
        }
    }
}

async fn wait_at(hook: Option<&Arc<Hook>>, after_commit: bool) {
    if let Some(h) = hook.filter(|h| h.after_commit == after_commit) {
        h.count.fetch_add(1, Ordering::AcqRel);
        let _ = h.started.send(()).await;
        let _ = h.release.recv().await;
    }
}

/// A page's revision and text, shared with the test that edits them.
pub fn buf_reader(buf: &Arc<Mutex<(u64, String)>>) -> crate::NoteReader {
    let (b1, b2) = (Arc::clone(buf), Arc::clone(buf));
    crate::NoteReader::new(
        move |_| Some(b1.lock().unwrap().0),
        move |_| Some(b2.lock().unwrap().clone()),
    )
}

pub(crate) async fn run_io<T: Send + 'static>(
    bg: &BackgroundExecutor,
    f: impl FnOnce() -> T + Send + 'static,
) -> T {
    let hook = HOOK.with(|h| h.borrow().clone());
    wait_at(hook.as_ref(), false).await;
    let res = bg.spawn(async move { f() }).await;
    wait_at(hook.as_ref(), true).await;
    res
}

/// An unread reply keeps a Windows pipe open.
pub fn unread_request(dir: &std::path::Path) -> interprocess::local_socket::Stream {
    use interprocess::local_socket::prelude::*;
    use std::io::Write;
    let (name, _) = crate::instance::socket_name(dir).unwrap();
    let mut stream = interprocess::local_socket::Stream::connect(name).unwrap();
    stream.write_all(b"open\n").unwrap();
    stream
}

pub fn read_reply(mut stream: interprocess::local_socket::Stream) -> String {
    use std::io::Read;
    let mut reply = [0u8; 3];
    stream.read_exact(&mut reply).unwrap();
    String::from_utf8_lossy(&reply).into_owned()
}

pub fn walked(root: &std::path::Path, notes: &[notebook::Listed]) -> notebook::Scan {
    notebook::Scan {
        notes: notes.to_vec(),
        folders: Vec::new(),
        others: Vec::new(),
        filter: notebook::Scope::Folder(root.to_path_buf()).filter(),
    }
}
