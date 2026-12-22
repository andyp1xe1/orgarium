#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use gpui::{AppContext, TestAppContext};
use notebook::{Complete, Entry, Progress, Scope, notes_in};
use runtime::test_support::IoPause;
use runtime::{
    CanonicalPath, DiskState, DocumentStore, IndexChanged, Input, LiveIndex, NoteReader, Notebook,
    WatchEvent, WatchSource, hash_bytes,
};
use std::collections::HashSet;
use std::fs;
use std::sync::{Arc, Mutex};
use testkit::under;

#[test]
fn live_index_pure_generation_ordering_and_pruning() {
    let root = std::path::PathBuf::from("/nb");
    let a = root.join("a.org");
    let b = root.join("b.org");
    let mut idx = LiveIndex::new(Scope::Folder(root));

    let scan_gen = idx.next_gen();
    idx.apply_walk(
        scan_gen,
        runtime::test_support::walked(idx.snapshot().root(), &[]),
    );
    assert!(idx.upsert(
        a.clone(),
        notes_in(&org_syntax::parse("#+title: Live A\n"), &a)
    ));
    assert!(!idx.upsert(
        a.clone(),
        notes_in(&org_syntax::parse("#+title: Live A\n"), &a)
    ));

    assert!(idx.apply_changes(
        scan_gen,
        vec![
            (
                a.clone(),
                notes_in(&org_syntax::parse("#+title: Stale A\n"), &a)
            ),
            (b.clone(), notes_in(&org_syntax::parse("#+title: B\n"), &b)),
        ],
        vec![],
    ));
    let snap = idx.snapshot();
    assert_eq!(snap.title_of("file:a.org", &a).as_deref(), Some("Live A"));
    assert_eq!(snap.title_of("file:b.org", &a).as_deref(), Some("B"));

    let seen: HashSet<_> = [b.clone()].into_iter().collect();
    assert!(idx.finish_scan(scan_gen, &seen));
    let snap = idx.snapshot();
    assert_eq!(snap.complete().unwrap().notes().len(), 2);

    assert!(idx.remove(b.clone()));
    assert!(!idx.remove(b));
    assert_eq!(idx.snapshot().read_so_far().len(), 1);
}

#[test]
fn deleted_note_stays_gone_when_older_refresh_arrives_after_scan() {
    let root = std::path::PathBuf::from("/nb");
    let a = root.join("a.org");
    let b = root.join("b.org");
    let mut idx = LiveIndex::new(Scope::Folder(root));

    let notes_a = notes_in(&org_syntax::parse("#+title: A\n"), &a);
    let notes_b = notes_in(&org_syntax::parse("#+title: B\n"), &b);
    assert!(idx.upsert(a.clone(), notes_a.clone()));
    assert!(idx.upsert(b.clone(), notes_b));

    let old_refresh_gen = idx.next_gen();
    let scan_gen = idx.next_gen();
    idx.apply_walk(
        scan_gen,
        runtime::test_support::walked(idx.snapshot().root(), &[]),
    );

    assert!(idx.apply_changes(scan_gen, vec![], vec![a.clone()]));
    let seen: HashSet<_> = [b.clone()].into_iter().collect();
    assert!(idx.finish_scan(scan_gen, &seen));
    assert_eq!(idx.snapshot().title_of("file:a.org", &b), None);

    assert!(!idx.apply_changes(old_refresh_gen, vec![(a.clone(), notes_a)], vec![]));
    assert_eq!(idx.snapshot().title_of("file:a.org", &b), None);
    assert_eq!(idx.snapshot().read_so_far().len(), 1);
}

#[gpui::test]
async fn background_scan_lists_every_note_from_the_walk_then_reads_them_in_batches(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    for i in 0..5 {
        let path = root.join(format!("n{i}.org"));
        fs::write(
            &path,
            format!(":PROPERTIES:\n:ID: id-{i}\n:END:\n#+title: Note {i}\n"),
        )
        .unwrap();
    }

    let pause = IoPause::before();
    let store = cx.new(|_| DocumentStore::new());
    let (_tx, rx) = async_channel::unbounded();
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root.clone()),
            store,
            WatchSource::Channel(rx),
            cx,
        )
    });
    nb.update(cx, |n, _| n.set_batch_size(2));
    let updates = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&updates);
    let _sub = cx.update(|cx| {
        cx.subscribe(&nb, move |_, e: &IndexChanged, _| {
            let snap = &e.snapshot;
            log.lock()
                .unwrap()
                .push((snap.read_so_far().len(), snap.progress()));
        })
    });

    cx.run_until_parked();
    assert!(pause.try_take_started(), "directory walk paused");
    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started(), "batch 1 paused");
    let listed = nb.read_with(cx, |n, _| n.snapshot());
    assert_eq!(listed.progress(), Progress::Listed);
    assert!(listed.read_so_far().is_empty());
    let from_walk: Vec<_> = (listed.listed())
        .map(|e| (e.path().to_path_buf(), e.modified()))
        .collect();
    let on_disk = (0..5).map(|i| {
        let path = root.join(format!("n{i}.org"));
        let modified = fs::metadata(&path).unwrap().modified().ok();
        (path, modified)
    });
    assert_eq!(from_walk, on_disk.collect::<Vec<_>>());
    let ready = nb.update(cx, |n, cx| n.complete(cx));

    for (read, unread) in [(2, 3), (4, 1), (5, 0)] {
        pause.release();
        cx.run_until_parked();
        let snap = nb.read_with(cx, |n, _| n.snapshot());
        let left = snap.listed().filter(|e| matches!(e, Entry::Unread(_)));
        assert_eq!((snap.read_so_far().len(), left.count()), (read, unread));
    }

    let snap = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
    let reference = Complete::scan(&root);
    assert_eq!(snap.notes(), reference.notes());
    assert_eq!(snap.lookup_id("ID-3"), Some(root.join("n3.org").as_path()));
    assert_eq!(
        snap.title_of("file:n2.org", &root.join("n0.org"))
            .as_deref(),
        Some("Note 2")
    );
    assert!(updates.lock().unwrap().len() >= 3);
    assert!(
        ready.await.is_some(),
        "a wait from mid-read ends once the read is full"
    );
    assert!(
        nb.update(cx, |n, cx| n.complete(cx)).await.is_some(),
        "and once read, at once"
    );
}

#[gpui::test]
async fn update_from_doc_skips_republish_on_body_only_edit(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let path = CanonicalPath::resolve(&root.join("a.org")).unwrap();

    let store = cx.new(|_| DocumentStore::new());
    let (_tx, rx) = async_channel::unbounded();
    let nb =
        cx.update(|cx| Notebook::open(Scope::Folder(root), store, WatchSource::Channel(rx), cx));
    cx.run_until_parked();

    let publishes = Arc::new(Mutex::new(0usize));
    let count = Arc::clone(&publishes);
    let _sub = cx.update(|cx| {
        cx.subscribe(&nb, move |_, _: &IndexChanged, _| {
            *count.lock().unwrap() += 1;
        })
    });

    let doc1 = org_syntax::parse("#+title: Alpha\n\nFirst body.\n");
    assert!(nb.update(cx, |n, cx| n.update_from_doc(&path, &doc1, cx)));
    let snap1 = nb.read_with(cx, |n, _| n.snapshot());
    assert_eq!(*publishes.lock().unwrap(), 1);

    let doc2 = org_syntax::parse("#+title: Alpha\n\nSecond body with more prose.\n");
    assert!(!nb.update(cx, |n, cx| n.update_from_doc(&path, &doc2, cx)));
    let snap2 = nb.read_with(cx, |n, _| n.snapshot());
    assert_eq!(
        *publishes.lock().unwrap(),
        1,
        "body-only edit must not republish"
    );
    assert!(Arc::ptr_eq(&snap1, &snap2));

    let doc3 = org_syntax::parse("#+title: Alpha Renamed\n\nSecond body.\n");
    assert!(nb.update(cx, |n, cx| n.update_from_doc(&path, &doc3, cx)));
    let snap3 = nb.read_with(cx, |n, _| n.snapshot());
    assert_eq!(*publishes.lock().unwrap(), 2);
    assert_eq!(
        snap3.title_of("file:a.org", path.as_path()).as_deref(),
        Some("Alpha Renamed")
    );
}

#[gpui::test]
async fn live_doc_override_wins_over_stale_scan_batch(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let file = root.join("a.org");
    fs::write(&file, "#+title: Old\n").unwrap();
    let path = CanonicalPath::resolve(&file).unwrap();

    let pause = IoPause::before();
    let store = cx.new(|_| DocumentStore::new());
    let (_tx, rx) = async_channel::unbounded();
    let nb =
        cx.update(|cx| Notebook::open(Scope::Folder(root), store, WatchSource::Channel(rx), cx));
    nb.update(cx, |n, _| n.set_batch_size(1));

    cx.run_until_parked();
    assert!(pause.try_take_started());
    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started());

    let live_doc = org_syntax::parse("#+title: Live New\n");
    nb.update(cx, |n, cx| n.update_from_doc(&path, &live_doc, cx));

    pause.release();
    cx.run_until_parked();
    let snap = nb.read_with(cx, |n, _| n.snapshot());
    assert!(snap.complete().is_some());
    assert_eq!(
        snap.title_of("file:a.org", path.as_path()).as_deref(),
        Some("Live New")
    );
}

#[gpui::test]
async fn rescan_removes_deleted_notes_and_preserves_mid_scan_watcher_additions(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let a = root.join("a.org");
    let b = root.join("b.org");
    fs::write(&a, ":PROPERTIES:\n:ID: gone-id\n:END:\n#+title: A\n").unwrap();
    fs::write(&b, ":PROPERTIES:\n:ID: keep-id\n:END:\n#+title: B\n").unwrap();

    let store = cx.new(|_| DocumentStore::new());
    let (_tx, rx) = async_channel::unbounded();
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root.clone()),
            store,
            WatchSource::Channel(rx),
            cx,
        )
    });
    nb.update(cx, |n, _| n.set_batch_size(1));
    cx.run_until_parked();
    assert_eq!(
        nb.read_with(cx, |n, _| n
            .snapshot()
            .complete()
            .unwrap()
            .lookup_id("gone-id")
            .map(ToOwned::to_owned)),
        Some(a.clone())
    );

    fs::remove_file(&a).unwrap();
    let pause = IoPause::before();
    nb.update(cx, |n, cx| n.dispatch_watch_event(&WatchEvent::Rescan, cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "walk paused");
    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started(), "scan batch paused after walk");
    pause.disarm();

    let new_note = root.join("new.org");
    fs::write(
        &new_note,
        ":PROPERTIES:\n:ID: new-id\n:END:\n#+title: New\n",
    )
    .unwrap();
    nb.update(cx, |n, cx| {
        n.dispatch_watch_event(&WatchEvent::Changed(vec![new_note.clone()]), cx)
    });
    cx.run_until_parked();
    assert_eq!(
        nb.read_with(cx, |n, _| n
            .snapshot()
            .complete()
            .unwrap()
            .lookup_id("new-id")
            .map(ToOwned::to_owned)),
        Some(new_note.clone()),
        "watcher-added note must be visible before scan finishes"
    );

    pause.release();
    cx.run_until_parked();
    let snap = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
    assert_eq!(snap.lookup_id("gone-id"), None);
    assert_eq!(snap.lookup_id("keep-id"), Some(b.as_path()));
    assert_eq!(snap.lookup_id("new-id"), Some(new_note.as_path()));
}

#[gpui::test]
async fn invalid_utf8_file_is_removed_to_match_index_scan(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let a = root.join("a.org");
    fs::write(&a, ":PROPERTIES:\n:ID: bad-utf8\n:END:\n#+title: Valid\n").unwrap();

    let store = cx.new(|_| DocumentStore::new());
    let (_tx, rx) = async_channel::unbounded();
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root.clone()),
            store,
            WatchSource::Channel(rx),
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(
        nb.read_with(cx, |n, _| n
            .snapshot()
            .complete()
            .unwrap()
            .lookup_id("bad-utf8")
            .map(ToOwned::to_owned)),
        Some(a.clone())
    );

    fs::write(&a, [0xff, 0xfe, 0x00]).unwrap();
    nb.update(cx, |n, cx| {
        n.dispatch_watch_event(&WatchEvent::Changed(vec![a.clone()]), cx)
    });
    cx.run_until_parked();

    let snap = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
    let reference = Complete::scan(&root);
    assert_eq!(snap.notes(), reference.notes());
    assert_eq!(snap.lookup_id("bad-utf8"), None);
}

#[gpui::test]
async fn older_save_and_queued_refresh_do_not_overwrite_newer_live_edit(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (a, b) = (root.join("a.org"), root.join("b.org"));
    fs::write(&a, "#+title: Disk A\n").unwrap();
    fs::write(&b, "#+title: Disk B\n").unwrap();
    let path_a = CanonicalPath::resolve(&a).unwrap();

    let live = Arc::new(Mutex::new((0u64, "#+title: Disk A\n".to_owned())));
    let (r_live, s_live) = (Arc::clone(&live), Arc::clone(&live));
    let store = cx.new(|_| {
        let mut s = DocumentStore::new();
        let reader = NoteReader::new(
            move |_| Some(r_live.lock().unwrap().0),
            move |_| Some(s_live.lock().unwrap().clone()),
        );
        let base = DiskState::Present {
            text: Arc::from("#+title: Disk A\n"),
            hash: hash_bytes(b"#+title: Disk A\n"),
        };
        s.register(path_a.clone(), base, 0, reader);
        s
    });
    let (_tx, rx) = async_channel::unbounded();
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root),
            store.clone(),
            WatchSource::Channel(rx),
            cx,
        )
    });
    cx.run_until_parked();

    *live.lock().unwrap() = (1, "#+title: Saved Rev 1\n".to_owned());
    store.update(cx, |s, cx| s.send(&path_a, Input::Edited { rev: 1 }, cx));
    let pause = IoPause::after_commit();
    let flush1 = store.update(cx, |s, cx| s.flush_one(&path_a, false, false, cx));
    cx.run_until_parked();
    assert!(pause.try_take_started());
    pause.disarm();

    *live.lock().unwrap() = (2, "#+title: Live Rev 2\n".to_owned());
    store.update(cx, |s, cx| s.send(&path_a, Input::Edited { rev: 2 }, cx));
    nb.update(cx, |n, cx| {
        n.update_from_doc(&path_a, &org_syntax::parse("#+title: Live Rev 2\n"), cx)
    });

    pause.release();
    cx.run_until_parked();
    assert_eq!(flush1.await, Ok(2));
    assert_eq!(
        nb.read_with(cx, |n, _| n.snapshot().title_of("file:a.org", &a))
            .as_deref(),
        Some("Live Rev 2")
    );

    let pause2 = IoPause::before();
    nb.update(cx, |n, cx| {
        n.dispatch_watch_event(&WatchEvent::Changed(vec![b.clone()]), cx);
    });
    cx.run_until_parked();
    assert!(pause2.try_take_started());
    nb.update(cx, |n, cx| {
        n.dispatch_watch_event(&WatchEvent::Changed(vec![a.clone()]), cx);
        n.update_from_doc(&path_a, &org_syntax::parse("#+title: Live Queue\n"), cx);
    });
    pause2.disarm();
    pause2.release();
    cx.run_until_parked();
    assert_eq!(
        nb.read_with(cx, |n, _| n.snapshot().title_of("file:a.org", &a))
            .as_deref(),
        Some("Live Queue")
    );
}

#[gpui::test]
async fn a_move_out_of_a_notebook_hands_its_notes_and_folders_to_the_one_it_lands_in(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let top = runtime::canonicalize(dir.path()).unwrap();
    let (a, b) = (top.join("a"), top.join("b"));
    fs::create_dir_all(under(&a, "f/g")).unwrap();
    fs::create_dir(&b).unwrap();
    fs::write(under(&a, "f/n.org"), "#+title: N\n[[file:../x.org]]\n").unwrap();
    fs::write(under(&a, "f/g/img.png"), "").unwrap();
    let store = cx.new(|_| DocumentStore::new());
    let open = |root: &std::path::Path, cx: &mut TestAppContext| {
        let (_tx, rx) = async_channel::unbounded();
        let scope = Scope::Folder(root.to_path_buf());
        cx.update(|cx| Notebook::open(scope, store.clone(), WatchSource::Channel(rx), cx))
    };
    let (from, to) = (open(&a, cx), open(&b, cx));
    cx.run_until_parked();
    fs::rename(a.join("f"), b.join("f")).unwrap();
    let arrivals = from.update(cx, |n, cx| n.record_moved(&a.join("f"), &b.join("f"), cx));
    for nb in [&from, &to] {
        nb.update(cx, |n, cx| n.record_arrived(&arrivals, cx));
    }
    cx.run_until_parked();
    let (gone, there) = (
        from.read_with(cx, |n, _| n.snapshot()).complete().unwrap(),
        to.read_with(cx, |n, _| n.snapshot()).complete().unwrap(),
    );
    assert!(
        gone.notes().is_empty() && gone.folders().is_empty() && gone.others().is_empty(),
        "{:?}",
        gone.folders()
    );
    assert_eq!(there.others(), [under(&b, "f/g/img.png")]);
    let note = &there.notes()[0];
    assert_eq!(
        (note.path.clone(), note.title.as_str()),
        (under(&b, "f/n.org"), "N")
    );
    let link = notebook::Link::File {
        path: b.join("x.org"),
        relative: true,
    };
    assert_eq!(note.links, [link], "its links read from where it landed");
    let mut folders = there.folders().to_vec();
    folders.sort();
    assert_eq!(folders, [b.join("f"), under(&b, "f/g")]);
    to.update(cx, |n, cx| n.record_moved(&b.join("f"), &b.join("h"), cx));
    let others = |cx: &mut TestAppContext| {
        to.read_with(cx, |n, _| {
            n.snapshot().complete().unwrap().others().to_vec()
        })
    };
    assert_eq!(others(cx), [under(&b, "h/g/img.png")], "a move inside it");
    to.update(cx, |n, cx| n.record_removed(&b.join("h"), cx));
    assert!(others(cx).is_empty(), "a removal");
}
