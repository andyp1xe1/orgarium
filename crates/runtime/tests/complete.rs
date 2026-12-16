#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use gpui::{AppContext, Entity, Task, TestAppContext};
use notebook::{Complete, Progress, Scope};
use runtime::test_support::IoPause;
use runtime::{Arrivals, DocumentStore, Notebook, WatchEvent, WatchSource};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn folder(names: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    for name in names {
        fs::write(root.join(name), format!("#+title: {name}\n")).unwrap();
    }
    (dir, root)
}

fn open(root: &Path, cx: &mut TestAppContext) -> Entity<Notebook> {
    let store = cx.new(|_| DocumentStore::new());
    let rx = async_channel::unbounded().1;
    let scope = Scope::Folder(root.to_path_buf());
    cx.update(|cx| Notebook::open(scope, store, WatchSource::Channel(rx), cx))
}

type Slot<T> = Rc<RefCell<Option<T>>>;

fn watch<T: 'static>(task: Task<T>, cx: &mut TestAppContext) -> Slot<T> {
    let slot = Rc::new(RefCell::new(None));
    let put = Rc::clone(&slot);
    cx.spawn(|_| async move { *put.borrow_mut() = Some(task.await) })
        .detach();
    slot
}

fn progress(nb: &Entity<Notebook>, cx: &mut TestAppContext) -> Progress {
    nb.read_with(cx, |n, _| n.snapshot().progress())
}

fn step(pause: &IoPause, cx: &mut TestAppContext) {
    assert!(pause.try_take_started(), "a read waits");
    pause.release();
    cx.run_until_parked();
}

fn paths(index: &Complete) -> Vec<PathBuf> {
    index.note_files().map(Path::to_path_buf).collect()
}

#[gpui::test]
async fn complete_answers_once_every_note_is_read_and_none_when_the_notebook_goes(
    cx: &mut TestAppContext,
) {
    let (_dir, root) = folder(&["a.org", "b.org"]);
    let pause = IoPause::before();
    let nb = open(&root, cx);
    nb.update(cx, |n, _| n.set_batch_size(1));
    cx.run_until_parked();
    let waited = watch(nb.update(cx, |n, cx| n.complete(cx)), cx);
    for stage in [Progress::Listed, Progress::Listed, Progress::Read] {
        assert!(waited.borrow().is_none(), "no answer before it is read");
        step(&pause, cx);
        assert_eq!(progress(&nb, cx), stage);
    }
    let answer = waited.borrow_mut().take().flatten().expect("read");
    assert_eq!(paths(&answer), [root.join("a.org"), root.join("b.org")]);
    let again = watch(nb.update(cx, |n, cx| n.complete(cx)), cx);
    cx.run_until_parked();
    assert!(
        matches!(*again.borrow(), Some(Some(_))),
        "once read, at once"
    );

    let gone = open(&root, cx);
    cx.run_until_parked();
    let waited = watch(gone.update(cx, |n, cx| n.complete(cx)), cx);
    drop(gone);
    cx.update(|_| {});
    drop(pause);
    cx.run_until_parked();
    let got = waited.borrow().as_ref().map(|c| c.is_some());
    assert_eq!(got, Some(false), "a notebook dropped");
}

#[gpui::test]
async fn complete_both_waits_for_each_notebook_and_again_for_one_that_went_partial(
    cx: &mut TestAppContext,
) {
    let ((_da, a_root), (_db, b_root)) = (folder(&["a.org"]), folder(&["b.org"]));
    let a = open(&a_root, cx);
    cx.run_until_parked();
    let same = watch(cx.update(|cx| Notebook::complete_both(&a, &a, cx)), cx);
    cx.run_until_parked();
    let (one, two) = same.borrow_mut().take().flatten().expect("one notebook");
    assert_eq!(
        (one.root(), two.root()),
        (a_root.as_path(), a_root.as_path())
    );

    let walk = IoPause::before();
    let b = open(&b_root, cx);
    cx.run_until_parked();
    let both = watch(cx.update(|cx| Notebook::complete_both(&a, &b, cx)), cx);
    cx.run_until_parked();
    assert!(both.borrow().is_none(), "the other is still walking");
    let arrived = a_root.join("new.org");
    fs::write(&arrived, "#+title: New\n").unwrap();
    let read = IoPause::before();
    let files = vec![arrived.clone()];
    let arrivals = Arrivals {
        files,
        ..Arrivals::default()
    };
    a.update(cx, |n, cx| n.record_arrived(&arrivals, cx));
    cx.run_until_parked();
    read.disarm();
    assert_eq!(progress(&a, cx), Progress::CatchingUp);
    step(&walk, cx);
    assert_eq!(progress(&b, cx), Progress::Read);
    assert!(both.borrow().is_none(), "one went partial");
    step(&read, cx);
    let (from, to) = both.borrow_mut().take().flatten().expect("both read");
    assert!(paths(&from).contains(&arrived));
    assert_eq!(to.root(), b_root);
}

#[gpui::test]
async fn a_rescan_of_a_read_notebook_keeps_it_complete_unless_it_finds_new_notes(
    cx: &mut TestAppContext,
) {
    let (_dir, root) = folder(&["a.org", "b.org", "c.org"]);
    let nb = open(&root, cx);
    nb.update(cx, |n, _| n.set_batch_size(1));
    cx.run_until_parked();
    fs::remove_file(root.join("c.org")).unwrap();
    let pause = IoPause::before();
    nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
    cx.run_until_parked();
    let waited = watch(nb.update(cx, |n, cx| n.complete(cx)), cx);
    cx.run_until_parked();
    assert!(matches!(*waited.borrow(), Some(Some(_))), "mid-walk");
    step(&pause, cx);
    assert_eq!(progress(&nb, cx), Progress::Read, "a rescan that deletes");
    drop(pause);
    cx.run_until_parked();
    let done = nb.read_with(cx, |n, _| n.snapshot().complete().unwrap());
    assert_eq!(paths(&done), [root.join("a.org"), root.join("b.org")]);

    for replaced in [false, true] {
        let new = root.join(format!("new {replaced}.org"));
        fs::write(&new, "#+title: New\n").unwrap();
        let pause = IoPause::before();
        nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
        cx.run_until_parked();
        step(&pause, cx);
        assert_eq!(progress(&nb, cx), Progress::CatchingUp, "{replaced}");
        if replaced {
            nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
            cx.run_until_parked();
            step(&pause, cx);
        }
        step(&pause, cx);
        let snap = nb.read_with(cx, |n, _| n.snapshot());
        let done = snap.complete().expect("complete before the re-read ends");
        assert!(
            paths(&done).contains(&new),
            "{replaced}: the new note first"
        );
        assert!(pause.try_take_started(), "{replaced}: the re-read goes on");
        drop(pause);
        cx.run_until_parked();
    }
}

#[gpui::test]
async fn a_first_scan_replaced_mid_read_or_before_it_starts_stays_partial_and_ends_read(
    cx: &mut TestAppContext,
) {
    let (_dir, root) = folder(&["a.org", "b.org", "c.org"]);
    let pause = IoPause::before();
    let nb = open(&root, cx);
    nb.update(cx, |n, _| n.set_batch_size(1));
    cx.run_until_parked();
    let waited = watch(nb.update(cx, |n, cx| n.complete(cx)), cx);
    step(&pause, cx);
    step(&pause, cx);
    assert_eq!(progress(&nb, cx), Progress::Listed);
    nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
    cx.run_until_parked();
    assert_eq!(progress(&nb, cx), Progress::Listed, "a rescan mid-read");
    pause.disarm();
    drop(pause);
    cx.run_until_parked();
    assert_eq!(progress(&nb, cx), Progress::Read);
    let done = waited.borrow_mut().take().flatten().expect("read");
    assert_eq!(paths(&done), paths(&Complete::scan(&root)));
}

#[gpui::test]
async fn a_scan_that_lists_before_the_watcher_starts_is_replaced_by_a_newer_one(
    cx: &mut TestAppContext,
) {
    let (_dir, root) = folder(&["a.org", "b.org"]);
    let watcher = IoPause::before();
    let store = cx.new(|_| DocumentStore::new());
    let scope = Scope::Folder(root.clone());
    let nb = cx.update(|cx| Notebook::open(scope, store, WatchSource::Os, cx));
    cx.run_until_parked();
    assert!(watcher.try_take_started(), "the watcher starts");
    watcher.disarm();
    let scan = IoPause::before();
    nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
    cx.run_until_parked();
    step(&scan, cx);
    assert_eq!(
        progress(&nb, cx),
        Progress::Listed,
        "listed at its generation"
    );
    scan.disarm();
    fs::remove_dir_all(&root).unwrap();
    let waited = watch(nb.update(cx, |n, cx| n.complete(cx)), cx);
    watcher.release();
    cx.run_until_parked();
    let done = waited.borrow_mut().take().flatten();
    assert!(done.expect("read").notes().is_empty(), "read again, newer");
    drop(scan);
}
