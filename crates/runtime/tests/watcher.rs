#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use gpui::{AppContext, TestAppContext};
use notebook::Scope;
use notify::event::{CreateKind, Event, EventKind, ModifyKind, RemoveKind, RenameMode};
use runtime::test_support::IoPause;
use runtime::{
    DocumentStore, IndexChanged, Notebook, WATCH_DEBOUNCE, WatchEvent, WatchSource,
    start_os_watcher, walk_watched,
};
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use testkit::under;

#[gpui::test]
async fn notebook_applies_disk_modifications_and_deletions(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let a = root.join("a.org");
    let b = root.join("b.org");
    fs::write(&a, "#+title: Alpha\n").unwrap();
    fs::write(&b, "#+title: Beta\n").unwrap();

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
    assert_eq!(nb.read_with(cx, |n, _| n.snapshot().read_so_far().len()), 2);

    fs::write(&a, "#+title: Alpha External\n").unwrap();
    fs::remove_file(&b).unwrap();
    nb.update(cx, |n, cx| {
        n.dispatch_watch_event(&WatchEvent::Changed(vec![a.clone(), b.clone()]), cx)
    });
    cx.run_until_parked();

    let snap = nb.read_with(cx, |n, _| n.snapshot());
    assert_eq!(snap.read_so_far().len(), 1);
    assert_eq!(
        snap.title_of("file:a.org", &a).as_deref(),
        Some("Alpha External")
    );
    assert_eq!(snap.title_of("file:b.org", &a), None);
}

#[gpui::test]
async fn watcher_coalesces_events_filters_hidden_and_rescans_on_errors(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let hidden = root.join(".git");
    fs::create_dir_all(&hidden).unwrap();
    let a = root.join("a.org");
    let b = root.join("b.org");
    fs::write(hidden.join("ignored.org"), "#+title: Hidden\n").unwrap();
    fs::write(root.join(".orgarium.1.tmp"), "#+title: Temp\n").unwrap();

    let (tx, rx) = async_channel::unbounded();
    let store = cx.new(|_| DocumentStore::new());
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root.clone()),
            store,
            WatchSource::Channel(rx),
            cx,
        )
    });
    cx.run_until_parked();
    assert!(nb.read_with(cx, |n, _| n.snapshot().read_so_far().is_empty()));

    let published = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&published);
    let _sub = cx.update(|cx| {
        cx.subscribe(&nb, move |_, e: &IndexChanged, _| {
            let paths: Vec<_> = (e.snapshot.read_so_far())
                .iter()
                .map(|n| n.path.clone())
                .collect();
            log.lock().unwrap().push(paths);
        })
    });

    let pause = IoPause::before();
    fs::write(&a, "#+title: A\n").unwrap();
    fs::write(&b, "#+title: B\n").unwrap();
    let modify = |p| Ok(Event::new(EventKind::Modify(ModifyKind::Any)).add_path(p));
    tx.try_send(modify(hidden.join("ignored.org"))).unwrap();
    tx.try_send(modify(root.join(".orgarium.1.tmp"))).unwrap();
    tx.try_send(modify(a.clone())).unwrap();
    tx.try_send(modify(b.clone())).unwrap();
    tx.try_send(modify(a.clone())).unwrap();

    cx.run_until_parked();
    assert_eq!(pause.count(), 0, "events wait for debounce window");

    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
    assert!(pause.try_take_started(), "one coalesced refresh started");
    pause.disarm();
    pause.release();
    cx.run_until_parked();

    assert_eq!(pause.count(), 1, "burst must coalesce into one batch");
    assert_eq!(
        *published.lock().unwrap(),
        vec![vec![a.clone(), b.clone()]],
        "must publish one coalesced Changed([a, b]) update"
    );
    let snap = nb.read_with(cx, |n, _| n.snapshot());
    assert_eq!(snap.read_so_far().len(), 2);
    assert_eq!(snap.title_of("file:a.org", &a).as_deref(), Some("A"));
    assert_eq!(snap.title_of("file:b.org", &a).as_deref(), Some("B"));

    fs::remove_file(&b).unwrap();
    tx.try_send(Err(notify::Error::generic("overflow")))
        .unwrap();
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(nb.read_with(cx, |n, _| n.snapshot().read_so_far().len()), 1);
}

#[gpui::test]
async fn directory_create_rename_and_remove_trigger_rescan(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (tx, rx) = async_channel::unbounded();
    let store = cx.new(|_| DocumentStore::new());
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root.clone()),
            store,
            WatchSource::Channel(rx),
            cx,
        )
    });
    cx.run_until_parked();

    let sub = root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("in.org"), "#+title: Inside\n").unwrap();
    tx.try_send(Ok(
        Event::new(EventKind::Create(CreateKind::Folder)).add_path(sub.clone())
    ))
    .unwrap();
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(nb.read_with(cx, |n, _| n.snapshot().read_so_far().len()), 1);

    let renamed = root.join("sub2");
    fs::rename(&sub, &renamed).unwrap();
    tx.try_send(Ok(Event::new(EventKind::Modify(ModifyKind::Name(
        RenameMode::Both,
    )))
    .add_path(sub)
    .add_path(renamed.clone())))
        .unwrap();
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
    let snap = nb.read_with(cx, |n, _| n.snapshot());
    assert_eq!(
        snap.read_so_far().len(),
        1,
        "old path must be pruned after rename"
    );
    assert_eq!(snap.title_of("file:sub/in.org", &root.join("p.org")), None);
    assert_eq!(
        snap.title_of("file:sub2/in.org", &root.join("p.org")),
        Some("Inside".into())
    );

    fs::remove_dir_all(&renamed).unwrap();
    tx.try_send(Ok(
        Event::new(EventKind::Remove(RemoveKind::Folder)).add_path(renamed)
    ))
    .unwrap();
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(nb.read_with(cx, |n, _| n.snapshot().read_so_far().len()), 0);
}

#[test]
fn real_os_watcher_reports_changes_in_the_folders_a_walk_enters_and_none_it_skips() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join(".gitignore"), "target/\n").unwrap();
    let built = under(&root, "target/debug/built.org");
    let note = under(&root, "deep/er/note.org");
    for path in [&built, &note] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "initial\n").unwrap();
    }
    let scope = Scope::Folder(root.clone());
    let (watches, rx) = start_os_watcher(&scope).unwrap();
    walk_watched(&scope, Some(&watches), || false);
    fs::write(&built, "updated\n").unwrap();
    fs::write(&note, "updated\n").unwrap();
    let seen = seen_until(&rx, &note);
    if cfg!(any(target_os = "linux", target_os = "android")) {
        let under_target = seen.iter().any(|p| p.starts_with(root.join("target")));
        assert!(
            !under_target,
            "inotify never watches a folder the walk skips"
        );
    }

    let fresh = under(&root, "fresh/n.org");
    fs::create_dir_all(fresh.parent().unwrap()).unwrap();
    fs::write(&fresh, "initial\n").unwrap();
    walk_watched(&scope, Some(&watches), || false);
    fs::write(&fresh, "updated\n").unwrap();
    seen_until(&rx, &fresh);
}

fn seen_until(
    rx: &async_channel::Receiver<notify::Result<Event>>,
    want: &std::path::Path,
) -> Vec<std::path::PathBuf> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        match rx.try_recv() {
            Ok(Ok(ev)) => seen.extend(ev.paths),
            _ => std::thread::sleep(Duration::from_millis(15)),
        }
        if seen.iter().any(|p| p == want) {
            return seen;
        }
    }
    panic!("the watcher never reported {}", want.display());
}

#[gpui::test]
async fn notebook_open_with_os_source_handles_missing_dir_without_blocking(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("does-not-exist");
    let store = cx.new(|_| DocumentStore::new());
    let _nb = cx.update(|cx| Notebook::open(Scope::Folder(missing), store, WatchSource::Os, cx));
    cx.run_until_parked();
}

fn modified(
    tx: &async_channel::Sender<notify::Result<Event>>,
    paths: &[&std::path::Path],
    cx: &mut TestAppContext,
) {
    for p in paths {
        let ev = Event::new(EventKind::Modify(ModifyKind::Any)).add_path(p.to_path_buf());
        tx.try_send(Ok(ev)).unwrap();
    }
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
}

fn note_paths(nb: &gpui::Entity<Notebook>, cx: &mut TestAppContext) -> Vec<std::path::PathBuf> {
    nb.read_with(cx, |n, _| {
        n.snapshot()
            .read_so_far()
            .iter()
            .map(|n| n.path.clone())
            .collect()
    })
}

#[gpui::test]
async fn in_a_repository_ignored_changes_read_nothing_and_an_ignore_file_change_rescans(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(under(&root, "target/debug")).unwrap();
    fs::write(root.join(".gitignore"), "target/\n").unwrap();
    let (a, built) = (root.join("a.org"), under(&root, "target/built.org"));
    fs::write(&a, "#+title: A\n").unwrap();
    fs::write(&built, "#+title: Built\n").unwrap();
    let (tx, rx) = async_channel::unbounded();
    let store = cx.new(|_| DocumentStore::new());
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root.clone()),
            store,
            WatchSource::Channel(rx),
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(note_paths(&nb, cx), std::slice::from_ref(&a));

    let pause = IoPause::before();
    let new_dir =
        Event::new(EventKind::Create(CreateKind::Folder)).add_path(under(&root, "target/debug"));
    tx.try_send(Ok(new_dir)).unwrap();
    modified(&tx, &[&built], cx);
    assert_eq!(
        pause.count(),
        0,
        "a change in an ignored folder reads nothing, not even a rescan"
    );
    pause.disarm();

    fs::write(root.join(".gitignore"), "").unwrap();
    modified(&tx, &[&root.join(".gitignore")], cx);
    assert_eq!(
        note_paths(&nb, cx),
        [a, built],
        "the new rules apply after a rescan"
    );
}

#[gpui::test]
async fn a_loose_note_follows_only_itself(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (note, other) = (root.join("note.org"), root.join("other.org"));
    fs::write(&note, "#+title: Note\n").unwrap();
    fs::write(&other, "#+title: Other\n").unwrap();
    let (tx, rx) = async_channel::unbounded();
    let store = cx.new(|_| DocumentStore::new());
    let scope = Scope::Loose(note.clone());
    let nb = cx.update(|cx| Notebook::open(scope, store, WatchSource::Channel(rx), cx));
    cx.run_until_parked();
    assert_eq!(note_paths(&nb, cx), std::slice::from_ref(&note));
    assert_eq!(nb.read_with(cx, |n, _| n.root().to_path_buf()), root);

    fs::write(&other, "#+title: Other again\n").unwrap();
    fs::write(&note, "#+title: Note again\n").unwrap();
    modified(&tx, &[&other, &note], cx);
    let snap = nb.read_with(cx, |n, _| n.snapshot());
    assert_eq!(note_paths(&nb, cx), std::slice::from_ref(&note));
    assert_eq!(
        snap.title_of("file:note.org", &note).as_deref(),
        Some("Note again")
    );
}

#[gpui::test]
async fn an_empty_folder_or_a_file_that_is_no_note_made_or_removed_reaches_the_index(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (tx, rx) = async_channel::unbounded();
    let store = cx.new(|_| DocumentStore::new());
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root.clone()),
            store,
            WatchSource::Channel(rx),
            cx,
        )
    });
    cx.run_until_parked();
    let folders =
        |cx: &mut TestAppContext| nb.read_with(cx, |n, _| n.snapshot().folders_so_far().to_vec());
    assert!(folders(cx).is_empty());

    let empty = root.join("empty");
    fs::create_dir(&empty).unwrap();
    tx.try_send(Ok(
        Event::new(EventKind::Create(CreateKind::Folder)).add_path(empty.clone())
    ))
    .unwrap();
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
    assert_eq!(folders(cx), std::slice::from_ref(&empty));

    fs::remove_dir(&empty).unwrap();
    tx.try_send(Ok(
        Event::new(EventKind::Remove(RemoveKind::Folder)).add_path(empty)
    ))
    .unwrap();
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();
    assert!(folders(cx).is_empty());

    let others = |cx: &mut TestAppContext| {
        nb.read_with(cx, |n, _| {
            n.snapshot().complete().unwrap().others().to_vec()
        })
    };
    let (img, hidden) = (root.join("img.png"), root.join(".img.png"));
    for (made, file) in [(true, &img), (true, &hidden), (false, &img)] {
        match made {
            true => fs::write(file, "").unwrap(),
            false => fs::remove_file(file).unwrap(),
        }
        let kind = match made {
            true => EventKind::Create(CreateKind::File),
            false => EventKind::Remove(RemoveKind::File),
        };
        tx.try_send(Ok(Event::new(kind).add_path(file.clone())))
            .unwrap();
        cx.executor().advance_clock(WATCH_DEBOUNCE);
        cx.run_until_parked();
        let want = if made { vec![img.clone()] } else { Vec::new() };
        assert_eq!(others(cx), want, "{}", file.display());
    }

    let dotted = root.join("v1.2");
    fs::create_dir(&dotted).unwrap();
    fs::write(dotted.join("a.png"), "").unwrap();
    let send = |kind: EventKind, cx: &mut TestAppContext| {
        tx.try_send(Ok(Event::new(kind).add_path(dotted.clone())))
            .unwrap();
        cx.executor().advance_clock(WATCH_DEBOUNCE);
        cx.run_until_parked();
    };
    send(EventKind::Create(CreateKind::Folder), cx);
    assert_eq!(others(cx), [dotted.join("a.png")]);
    fs::remove_dir_all(&dotted).unwrap();
    send(EventKind::Remove(RemoveKind::Any), cx);
    assert!(
        others(cx).is_empty() && folders(cx).is_empty(),
        "a folder gone, whatever its name"
    );
}

#[gpui::test]
async fn a_removed_path_goes_whatever_its_name_suggests_it_was(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::write(root.join(".gitignore"), "build/\n").unwrap();
    let (folder, file) = (root.join("x.org"), root.join("build"));
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("in.org"), "").unwrap();
    fs::write(folder.join("in.png"), "").unwrap();
    fs::write(&file, "").unwrap();
    let (tx, rx) = async_channel::unbounded();
    let store = cx.new(|_| DocumentStore::new());
    let scope = Scope::Folder(root.clone());
    let nb = cx.update(|cx| Notebook::open(scope, store, WatchSource::Channel(rx), cx));
    cx.run_until_parked();
    let done = |cx: &mut TestAppContext| {
        let snap = nb.read_with(cx, |n, _| n.snapshot());
        snap.complete().unwrap()
    };
    assert_eq!(done(cx).others(), [file.clone(), folder.join("in.png")]);

    fs::remove_dir_all(&folder).unwrap();
    fs::remove_file(&file).unwrap();
    for path in [&folder, &file] {
        let gone = Event::new(EventKind::Remove(RemoveKind::Any)).add_path(path.clone());
        tx.try_send(Ok(gone)).unwrap();
        cx.executor().advance_clock(WATCH_DEBOUNCE);
        cx.run_until_parked();
    }
    let done = done(cx);
    assert!(done.folders().is_empty(), "{:?}", done.folders());
    assert!(done.others().is_empty(), "{:?}", done.others());
    assert_eq!(done.note_files().count(), 0);
}
