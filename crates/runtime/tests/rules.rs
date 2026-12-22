#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use gpui::{AppContext, Entity, TestAppContext};
use notebook::{Entry, Scope};
use notify::event::{DataChange, Event, EventKind, ModifyKind};
use runtime::test_support::IoPause;
use runtime::test_support::delta::check_delta;
use runtime::{
    Arrivals, CanonicalPath, DiskState, DocumentStore, IndexChanged, Input, NoteReader, Notebook,
    WATCH_DEBOUNCE, WatchEvent, WatchSource, hash_bytes,
};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use testkit::under;

type Log = Arc<Mutex<Vec<IndexChanged>>>;

fn open_repo(
    root: &Path,
    cx: &mut TestAppContext,
) -> (
    Entity<Notebook>,
    Entity<DocumentStore>,
    async_channel::Sender<notify::Result<Event>>,
    Log,
    gpui::Subscription,
) {
    let store = cx.new(|_| DocumentStore::new());
    let (tx, rx) = async_channel::unbounded();
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root.to_path_buf()),
            store.clone(),
            WatchSource::Channel(rx),
            cx,
        )
    });
    nb.update(cx, |n, _| n.set_batch_size(1));
    let log: Log = Arc::default();
    let seen = Arc::clone(&log);
    let last = Mutex::new(nb.read_with(cx, |n, _| n.snapshot()));
    let sub = cx.update(|cx| {
        cx.subscribe(&nb, move |_, e: &IndexChanged, _| {
            let mut last = last.lock().unwrap();
            check_delta(&last, e).unwrap();
            *last = Arc::clone(&e.snapshot);
            seen.lock().unwrap().push(e.clone());
        })
    });
    (nb, store, tx, log, sub)
}

#[gpui::test]
async fn gitignore_edit_during_rescan_updates_rules_notes_folders_and_others_together(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir_all(under(&root, ".git")).unwrap();
    fs::create_dir_all(under(&root, "sub/inner")).unwrap();
    fs::write(root.join(".gitignore"), "later.org\n").unwrap();
    fs::write(root.join("keep.org"), "#+title: Keep\n").unwrap();
    fs::write(under(&root, "sub/drop.org"), "#+title: Drop\n").unwrap();
    fs::write(under(&root, "sub/inner/deep.org"), "#+title: Deep\n").unwrap();
    fs::write(under(&root, "sub/pic.png"), "png").unwrap();
    fs::write(root.join("later.org"), "#+title: Later\n").unwrap();

    let (nb, _store, _tx, log, _sub) = open_repo(&root, cx);
    cx.run_until_parked();
    log.lock().unwrap().clear();

    let (drop_a, drop_b) = (
        under(&root, "sub/drop.org"),
        under(&root, "sub/inner/deep.org"),
    );
    let later = root.join("later.org");
    fs::write(root.join(".gitignore"), "sub/\n").unwrap();

    let pause = IoPause::before();
    nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "walk paused");
    let before = nb.read_with(cx, |n, _| n.snapshot());
    assert!(before.entry(&drop_a).is_some() && before.entry(&later).is_none());
    assert_eq!(
        nb.read_with(cx, |n, _| n.snapshot().covers(&drop_a, false)),
        Some(true)
    );
    assert_eq!(
        nb.read_with(cx, |n, _| n.snapshot().covers(&later, false)),
        Some(false)
    );

    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started(), "first batch paused after listing");
    let events = log.lock().unwrap().clone();
    assert_eq!(events.len(), 1, "listing publishes one event");
    let listed = &events[0];
    assert_eq!(listed.removed, vec![drop_a.clone(), drop_b.clone()]);
    assert_eq!(listed.added, vec![later.clone()]);
    assert!(listed.snapshot.folders_so_far().is_empty());
    assert!(listed.snapshot.entry(&drop_a).is_none());

    pause.disarm();
    pause.release();
    cx.run_until_parked();
    let done = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
    assert!(done.folders().is_empty() && done.others().is_empty());
    assert!(done.note_files().any(|p| p == later));
}

#[gpui::test]
async fn rules_only_gitignore_edit_emits_index_changed(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join("keep.org"), "#+title: Keep\n").unwrap();

    let (nb, _store, _tx, log, _sub) = open_repo(&root, cx);
    cx.run_until_parked();
    log.lock().unwrap().clear();

    let future = root.join("future.org");
    assert_eq!(
        nb.read_with(cx, |n, _| n.snapshot().covers(&future, false)),
        Some(true)
    );
    fs::write(root.join(".gitignore"), "future.org\n").unwrap();
    nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
    cx.run_until_parked();

    let events = log.lock().unwrap().clone();
    assert!(!events.is_empty(), "rules-only change must publish");
    assert!(events.iter().all(IndexChanged::is_empty));
    assert_eq!(
        nb.read_with(cx, |n, _| n.snapshot().covers(&future, false)),
        Some(false)
    );
}

#[gpui::test]
async fn mid_rescan_writes_refreshes_and_open_reads_of_ignored_files_add_nothing(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::create_dir_all(under(&root, "sub/dir")).unwrap();
    fs::write(root.join(".gitignore"), "already.org\n").unwrap();
    for rel in [
        "keep.org",
        "saved.org",
        "moved_from.org",
        "queued.org",
        "inflight.org",
        "already.org",
    ] {
        fs::write(root.join(rel), "#+title: Base\n").unwrap();
    }
    let (nb, _store, _tx, _log, _sub) = open_repo(&root, cx);
    cx.run_until_parked();

    let already = CanonicalPath::resolve(&root.join("already.org")).unwrap();
    let added = nb.update(cx, |n, cx| {
        n.update_from_read(&already, &org_syntax::parse("#+title: Open\n"), None, cx)
    });
    assert!(!added, "update_from_read of an ignored file adds nothing");
    assert!(nb.read_with(cx, |n, _| n.snapshot().entry(already.as_path()).is_none()));

    fs::write(
        root.join(".gitignore"),
        "already.org\nsaved.org\nmoved_to.org\narrived.org\nqueued.org\ninflight.org\nsub/\n",
    )
    .unwrap();
    fs::write(root.join("arrived.org"), "#+title: Arrived\n").unwrap();
    fs::write(under(&root, "sub/pic.png"), "png").unwrap();

    let pause = IoPause::before();
    nb.update(cx, |n, cx| n.refresh_paths([root.join("inflight.org")], cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "inflight refresh paused");
    nb.update(cx, |n, cx| {
        n.refresh_paths([root.join("queued.org")], cx);
        n.dispatch_watch_event(&WatchEvent::Rescan, cx);
    });
    let saved = CanonicalPath::resolve(&root.join("saved.org")).unwrap();
    fs::rename(root.join("moved_from.org"), root.join("moved_to.org")).unwrap();
    nb.update(cx, |n, cx| {
        n.update_from_doc(&saved, &org_syntax::parse("#+title: Live\n"), cx);
        n.record_moved(&root.join("moved_from.org"), &root.join("moved_to.org"), cx);
        n.record_arrived(
            &Arrivals {
                files: vec![root.join("arrived.org")],
                folders: vec![under(&root, "sub/dir")],
                others: vec![under(&root, "sub/pic.png")],
            },
            cx,
        );
    });
    pause.disarm();
    pause.release();
    cx.run_until_parked();

    let done = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
    let kept: Vec<_> = done.note_files().collect();
    assert_eq!(kept, [root.join("keep.org").as_path()]);
    assert!(done.folders().is_empty(), "{:?}", done.folders());
    assert!(done.others().is_empty(), "{:?}", done.others());
}

#[gpui::test]
async fn gitignore_edited_during_first_walk_starts_a_rescan(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join(".gitignore"), "").unwrap();
    fs::write(root.join("keep.org"), "#+title: Keep\n").unwrap();
    fs::write(root.join("drop.org"), "#+title: Drop\n").unwrap();

    let pause = IoPause::after_commit();
    let (nb, _store, tx, _log, _sub) = open_repo(&root, cx);
    cx.run_until_parked();
    assert!(
        pause.try_take_started(),
        "first walk read the rules and paused"
    );

    fs::write(root.join(".gitignore"), "drop.org\n").unwrap();
    tx.try_send(Ok(Event::new(EventKind::Modify(ModifyKind::Data(
        DataChange::Content,
    )))
    .add_path(root.join(".gitignore"))))
        .unwrap();
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
    pause.disarm();
    pause.release();
    cx.run_until_parked();

    let done = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
    let kept: Vec<_> = done.note_files().collect();
    assert_eq!(kept, [root.join("keep.org").as_path()]);
}

#[gpui::test]
async fn mixed_case_org_notes_are_listed_read_refreshed_on_save_and_resolved(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (upper, mixed) = (root.join("NOTE.ORG"), root.join("Plan.Org"));
    fs::write(&upper, "#+title: Upper\nSee [[Plan.Org]].\n").unwrap();
    fs::write(&mixed, "#+title: Mixed\nSee [[NOTE.ORG]].\n").unwrap();

    let (nb, store, _tx, _log, _sub) = open_repo(&root, cx);
    cx.run_until_parked();

    let snap = nb.read_with(cx, |n, _| n.snapshot());
    let done = snap.complete().unwrap();
    let mut files: Vec<_> = done.note_files().collect();
    files.sort();
    assert_eq!(files, [upper.as_path(), mixed.as_path()]);
    assert!(done.others().is_empty());
    assert_eq!(snap.title_of("Plan.Org", &upper).as_deref(), Some("Mixed"));
    assert_eq!(snap.title_of("NOTE.ORG", &mixed).as_deref(), Some("Upper"));

    let canon = CanonicalPath::resolve(&mixed).unwrap();
    let text = Arc::new(Mutex::new((1u64, "#+title: Saved Mixed\n".to_owned())));
    let (r, s) = (Arc::clone(&text), Arc::clone(&text));
    store.update(cx, |st, _| {
        st.register(
            canon.clone(),
            DiskState::Present {
                text: Arc::from("#+title: Mixed\nSee [[NOTE.ORG]].\n"),
                hash: hash_bytes(b"#+title: Mixed\nSee [[NOTE.ORG]].\n"),
            },
            0,
            NoteReader::new(
                move |_| Some(r.lock().unwrap().0),
                move |_| Some(s.lock().unwrap().clone()),
            ),
        );
    });
    store.update(cx, |st, cx| st.send(&canon, Input::Edited { rev: 1 }, cx));
    let flush = store.update(cx, |st, cx| st.flush_one(&canon, false, false, cx));
    cx.run_until_parked();
    assert_eq!(flush.await, Ok(1));

    let title = nb.read_with(cx, |n, _| match n.snapshot().entry(&mixed) {
        Some(Entry::Read(n)) => Some(n.title.clone()),
        _ => None,
    });
    assert_eq!(title.as_deref(), Some("Saved Mixed"));
}

#[gpui::test]
async fn an_edit_refused_during_a_rescan_leaves_the_note_for_the_walk_to_list(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join(".gitignore"), "later.org\n").unwrap();
    let later = root.join("later.org");
    fs::write(&later, "#+title: Later\n").unwrap();
    let (nb, _store, _tx, _log, _sub) = open_repo(&root, cx);
    cx.run_until_parked();

    fs::write(root.join(".gitignore"), "").unwrap();
    let pause = IoPause::before();
    nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "walk paused");
    let canon = CanonicalPath::resolve(&later).unwrap();
    nb.update(cx, |n, cx| {
        n.update_from_doc(&canon, &org_syntax::parse("#+title: Edited\n"), cx)
    });
    pause.disarm();
    pause.release();
    cx.run_until_parked();

    let done = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
    assert!(done.note_files().any(|p| p == later));
}

#[gpui::test]
async fn a_moved_file_is_a_note_or_not_by_its_new_name(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (note, text) = (root.join("a.org"), root.join("a.txt"));
    let (draft, named) = (root.join("b.txt"), root.join("b.ORG"));
    fs::write(&note, "#+title: A\n").unwrap();
    fs::write(&draft, "#+title: B\n").unwrap();
    let (nb, _store, _tx, _log, _sub) = open_repo(&root, cx);
    cx.run_until_parked();

    for (from, to) in [(&note, &text), (&draft, &named)] {
        fs::rename(from, to).unwrap();
        nb.update(cx, |n, cx| n.record_moved(from, to, cx));
    }
    cx.run_until_parked();

    let done = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
    assert_eq!(done.others(), std::slice::from_ref(&text));
    assert_eq!(done.note_files().collect::<Vec<_>>(), [named.as_path()]);
    assert_eq!(done.title_of("b.ORG", &note).as_deref(), Some("B"));
}

#[test]
fn a_walk_s_folders_and_files_enter_only_as_its_own_rules_let_them() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::create_dir(root.join("kept")).unwrap();
    fs::write(root.join(".gitignore"), "build/\n*.tmp\n").unwrap();
    let scope = Scope::Folder(root.clone());
    let mut scan = scope.scan(|| false);
    let outside = root.parent().unwrap().join("elsewhere");
    scan.folders
        .extend([root.join("build"), root.join(".hidden")]);
    scan.folders.extend([root.clone(), outside]);
    scan.others
        .extend([root.join("a.tmp"), root.join(".secret")]);

    let mut idx = runtime::LiveIndex::new(scope);
    let g = idx.next_gen();
    idx.apply_walk(g, scan);
    idx.finish_scan(g, &Default::default());
    let done = idx.snapshot().complete().unwrap();
    assert_eq!(done.folders(), [root.join("kept")]);
    assert!(done.others().is_empty(), "{:?}", done.others());
}
