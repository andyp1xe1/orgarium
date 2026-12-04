use super::*;
use gpui::TestAppContext;
use std::cell::RefCell;

struct ExitPause {
    entered: async_channel::Sender<()>,
    release: async_channel::Receiver<()>,
}

thread_local! {
    static EXIT_PAUSE: RefCell<Option<Arc<ExitPause>>> = const { RefCell::new(None) };
}

pub(super) async fn pause_before_exit() {
    let hook = EXIT_PAUSE.with(|h| h.borrow().clone());
    if let Some(h) = hook {
        let _ = h.entered.send(()).await;
        let _ = h.release.recv().await;
    }
}

struct ExitGuard {
    entered: async_channel::Receiver<()>,
    release: async_channel::Sender<()>,
}

impl ExitGuard {
    fn install() -> Self {
        let ((etx, entered), (release, rrx)) =
            (async_channel::unbounded(), async_channel::unbounded());
        let hook = Arc::new(ExitPause {
            entered: etx,
            release: rrx,
        });
        EXIT_PAUSE.with(|h| *h.borrow_mut() = Some(hook));
        Self { entered, release }
    }

    fn disarm(&self) {
        EXIT_PAUSE.with(|h| *h.borrow_mut() = None);
    }
}

impl Drop for ExitGuard {
    fn drop(&mut self) {
        self.disarm();
        let _ = self.release.try_send(());
    }
}

#[gpui::test]
async fn enqueue_racing_worker_exit_is_written(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let file = root.join("recent");
    let a = CanonicalPath::resolve(&root.join("a.org")).unwrap();
    fs::write(a.as_path(), "alpha").unwrap();

    let exit = ExitGuard::install();
    let mut writer = RecentWriter::new(file.clone());
    let bg = cx.background_executor.clone();
    let mk = |caret| {
        vec![RecentNote {
            path: a.clone(),
            caret,
        }]
    };

    writer.enqueue(mk(1), &bg);
    cx.run_until_parked();
    assert!(
        exit.entered.try_recv().is_ok(),
        "worker paused right after finding empty queue and before exiting"
    );
    assert_eq!(load_recent(&file).unwrap(), mk(1));

    // Enqueue a newer snapshot in the window between the worker seeing an empty queue and exiting.
    exit.disarm();
    writer.enqueue(mk(2), &bg);
    let _ = exit.release.try_send(());
    cx.run_until_parked();

    assert_eq!(
        load_recent(&file).unwrap(),
        mk(2),
        "enqueue racing worker exit must not be stranded"
    );
}
