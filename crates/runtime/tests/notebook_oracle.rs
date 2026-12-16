#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use gpui::{AppContext, TestAppContext};
use notebook::{Complete, Index, Note, Progress, Scope};
use notify::event::{CreateKind, DataChange, Event, EventKind, ModifyKind, RemoveKind, RenameMode};
use runtime::test_support::IoPause;
use runtime::{
    CanonicalPath, DiskState, DocumentStore, Input, NoteReader, Notebook, StoreEvent,
    WATCH_DEBOUNCE, WatchEvent, WatchSource, hash_bytes,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use testkit::{Rng, cases};

fn make_note(title: &str, ids: &[&str]) -> String {
    let mut s = String::new();
    if let Some(first) = ids.first() {
        s.push_str(&format!(":PROPERTIES:\n:ID: {first}\n:END:\n"));
    }
    s.push_str(&format!("#+title: {title}\n\nBody.\n"));
    for (i, id) in ids.iter().skip(1).enumerate() {
        s.push_str(&format!("* Heading {i}\n:PROPERTIES:\n:ID: {id}\n:END:\n"));
    }
    s
}

fn assert_matches_scan(root: &Path, snap: &Index, ctx: &str) {
    assert_eq!(snap.progress(), Progress::Read, "{ctx}: every note read");
    let Some(snap) = snap.complete() else {
        panic!("{ctx}: a read index is complete");
    };
    let reference = Complete::scan(root);
    let untimed = |i: &Complete| {
        let notes = i.notes().iter().map(|n| Note::clone(n));
        notes
            .map(|n| Note {
                modified: None,
                ..n
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(untimed(&snap), untimed(&reference), "{ctx}: notes mismatch");
    for note in reference.notes() {
        if let Some(id) = &note.id {
            assert_eq!(
                snap.lookup_id(id),
                reference.lookup_id(id),
                "{ctx}: lookup_id({id})"
            );
        }
        if !note.heading {
            let rel = note.path.strip_prefix(root).unwrap_or(&note.path);
            let target = format!("file:{}", rel.display());
            let from = root.join("probe.org");
            assert_eq!(
                snap.title_of(&target, &from),
                reference.title_of(&target, &from),
                "{ctx}: title_of({target})"
            );
        }
    }
}

#[gpui::test]
async fn seeded_random_fs_mutations_match_fresh_index_scan(cx: &mut TestAppContext) {
    const NAMES: [&str; 6] = ["a.org", "b.org", "c.org", "d.org", "e.org", "f.org"];
    const DIRS: [&str; 3] = ["sub1", "sub2", "sub3"];
    const IDS: [&str; 6] = ["id-1", "id-2", "id-3", "id-4", "id-5", "id-6"];

    for seed in 0..cases(10, 200) {
        let mut rng = Rng::new(seed as u64 + 100);
        let dir = tempfile::tempdir().unwrap();
        let root = runtime::canonicalize(dir.path()).unwrap();
        let store = cx.new(|_| DocumentStore::new());
        let (tx, rx) = async_channel::unbounded();
        let nb = cx.update(|cx| {
            Notebook::open(
                Scope::Folder(root.clone()),
                store.clone(),
                WatchSource::Channel(rx),
                cx,
            )
        });
        cx.run_until_parked();

        let (mut files, mut dirs, mut seq) = (Vec::<PathBuf>::new(), Vec::<PathBuf>::new(), 0u64);
        let pick_parent = |r: &mut Rng, dirs: &[PathBuf]| -> PathBuf {
            if !dirs.is_empty() && r.one_in(2) {
                dirs[r.below(dirs.len())].clone()
            } else {
                root.clone()
            }
        };

        for step in 0..30 {
            seq += 1;
            match rng.below(9) {
                0..=1 => {
                    let parent = pick_parent(&mut rng, &dirs);
                    let path = parent.join(rng.pick(&NAMES));
                    let id = rng.pick(&IDS);
                    let body = if rng.one_in(3) {
                        make_note(&format!("Title {seq}"), &[id])
                    } else {
                        make_note(&format!("Title {seq}"), &[id, rng.pick(&IDS)])
                    };
                    fs::write(&path, &body).unwrap();
                    if !files.contains(&path) {
                        files.push(path.clone());
                    }
                    if rng.one_in(3) {
                        let canon = CanonicalPath::resolve(&path).unwrap();
                        nb.update(cx, |n, cx| n.update_from_text(&canon, &body, cx));
                    } else {
                        tx.try_send(Ok(
                            Event::new(EventKind::Create(CreateKind::File)).add_path(path)
                        ))
                        .unwrap();
                    }
                }
                2 => {
                    if files.is_empty() {
                        continue;
                    }
                    let path = files[rng.below(files.len())].clone();
                    if !path.exists() {
                        continue;
                    }
                    if rng.one_in(5) {
                        fs::write(&path, [0xff, 0xfe, 0x01]).unwrap();
                    } else {
                        let body = make_note(&format!("Edit {seq}"), &[rng.pick(&IDS)]);
                        fs::write(&path, &body).unwrap();
                    }
                    tx.try_send(Ok(Event::new(EventKind::Modify(ModifyKind::Data(
                        DataChange::Content,
                    )))
                    .add_path(path)))
                        .unwrap();
                }
                3 => {
                    if files.len() < 2 {
                        continue;
                    }
                    let a = files[rng.below(files.len())].clone();
                    let b = files[rng.below(files.len())].clone();
                    if a == b || !a.exists() || !b.exists() {
                        continue;
                    }
                    let moved_id = rng.pick(&IDS);
                    fs::write(&a, make_note(&format!("From {seq}"), &[])).unwrap();
                    fs::write(&b, make_note(&format!("To {seq}"), &[moved_id])).unwrap();
                    tx.try_send(Ok(Event::new(EventKind::Modify(ModifyKind::Data(
                        DataChange::Any,
                    )))
                    .add_path(a)
                    .add_path(b)))
                        .unwrap();
                }
                4 => {
                    if files.is_empty() {
                        continue;
                    }
                    let idx = rng.below(files.len());
                    let old = files[idx].clone();
                    if !old.exists() {
                        continue;
                    }
                    let new = pick_parent(&mut rng, &dirs).join(rng.pick(&NAMES));
                    if old == new {
                        continue;
                    }
                    if fs::rename(&old, &new).is_ok() {
                        files[idx] = new.clone();
                        tx.try_send(Ok(Event::new(EventKind::Modify(ModifyKind::Name(
                            RenameMode::Both,
                        )))
                        .add_path(old)
                        .add_path(new)))
                            .unwrap();
                    }
                }
                5 => {
                    if files.is_empty() {
                        continue;
                    }
                    let old = files.swap_remove(rng.below(files.len()));
                    let _ = fs::remove_file(&old);
                    tx.try_send(Ok(
                        Event::new(EventKind::Remove(RemoveKind::File)).add_path(old)
                    ))
                    .unwrap();
                }
                6 => {
                    let sub = root.join(rng.pick(&DIRS));
                    if sub.exists() {
                        continue;
                    }
                    fs::create_dir_all(&sub).unwrap();
                    let child = sub.join(rng.pick(&NAMES));
                    fs::write(&child, make_note(&format!("Sub {seq}"), &[rng.pick(&IDS)])).unwrap();
                    dirs.push(sub.clone());
                    files.push(child);
                    tx.try_send(Ok(
                        Event::new(EventKind::Create(CreateKind::Folder)).add_path(sub)
                    ))
                    .unwrap();
                }
                7 => {
                    if dirs.is_empty() {
                        continue;
                    }
                    let idx = rng.below(dirs.len());
                    let old = dirs[idx].clone();
                    let new = root.join(rng.pick(&DIRS));
                    if old == new || !old.exists() || new.exists() {
                        continue;
                    }
                    fs::rename(&old, &new).unwrap();
                    dirs[idx] = new.clone();
                    for f in &mut files {
                        if let Ok(rel) = f.strip_prefix(&old) {
                            *f = new.join(rel);
                        }
                    }
                    tx.try_send(Ok(Event::new(EventKind::Modify(ModifyKind::Name(
                        RenameMode::Both,
                    )))
                    .add_path(old)
                    .add_path(new)))
                        .unwrap();
                }
                _ => {
                    if dirs.is_empty() {
                        continue;
                    }
                    let old = dirs.swap_remove(rng.below(dirs.len()));
                    let _ = fs::remove_dir_all(&old);
                    files.retain(|f| !f.starts_with(&old));
                    tx.try_send(Ok(
                        Event::new(EventKind::Remove(RemoveKind::Folder)).add_path(old)
                    ))
                    .unwrap();
                }
            }

            cx.executor().advance_clock(WATCH_DEBOUNCE);
            cx.run_until_parked();
            let snap = nb.read_with(cx, |n, _| n.snapshot());
            assert_matches_scan(&root, &snap, &format!("seed={seed} step={step}"));
        }
    }
}

#[gpui::test]
async fn stale_disk_refresh_cannot_overwrite_newer_live_update(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let file = root.join("a.org");
    fs::write(&file, "#+title: Disk Old\n").unwrap();
    let path = CanonicalPath::resolve(&file).unwrap();

    let store = cx.new(|_| DocumentStore::new());
    let (_tx, rx) = async_channel::unbounded();
    let nb =
        cx.update(|cx| Notebook::open(Scope::Folder(root), store, WatchSource::Channel(rx), cx));
    cx.run_until_parked();

    nb.update(cx, |n, cx| {
        n.dispatch_watch_event(&WatchEvent::Changed(vec![file.clone()]), cx)
    });
    nb.update(cx, |n, cx| {
        n.update_from_text(&path, "#+title: Live New\n", cx)
    });

    cx.run_until_parked();
    let snap = nb.read_with(cx, |n, _| n.snapshot());
    assert_eq!(
        snap.title_of("file:a.org", path.as_path()).as_deref(),
        Some("Live New")
    );
}

#[gpui::test]
async fn notebook_routes_watch_events_directly_to_document_store(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let file = root.join("a.org");
    fs::write(&file, "v1").unwrap();
    let path = CanonicalPath::resolve(&file).unwrap();

    let store = cx.new(|_| {
        let mut s = DocumentStore::new();
        let reader = NoteReader::new(|_| Some(0), |_| Some((0, "v1".into())));
        let base = DiskState::Present {
            text: Arc::from("v1"),
            hash: hash_bytes(b"v1"),
        };
        s.register(path.clone(), base, 0, reader);
        s
    });
    let reloads = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&reloads);
    let _sub = cx.update(|cx| {
        cx.subscribe(&store, move |_, ev: &StoreEvent, _| {
            if let StoreEvent::Reload { text, .. } = ev {
                log.lock().unwrap().push(text.to_string());
            }
        })
    });

    let (tx, rx) = async_channel::unbounded();
    let _nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root),
            store.clone(),
            WatchSource::Channel(rx),
            cx,
        )
    });
    cx.run_until_parked();

    fs::write(&file, "v2").unwrap();
    tx.try_send(Ok(Event::new(EventKind::Modify(ModifyKind::Data(
        DataChange::Content,
    )))
    .add_path(file)))
        .unwrap();
    cx.executor().advance_clock(WATCH_DEBOUNCE);
    cx.run_until_parked();

    assert_eq!(*reloads.lock().unwrap(), vec!["v2".to_string()]);
}

#[gpui::test]
async fn live_update_before_initial_scan_finishes_is_not_dropped(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let store = cx.new(|_| DocumentStore::new());
    let (_tx, rx) = async_channel::unbounded();
    let nb = cx.update(|cx| {
        Notebook::open(
            Scope::Folder(root.clone()),
            store.clone(),
            WatchSource::Channel(rx),
            cx,
        )
    });
    let unsaved = CanonicalPath::from_resolved(root.join("fresh.org"));
    let sub = root.join("sub");
    nb.update(cx, |n, cx| {
        n.update_from_text(&unsaved, "#+title: Fresh\n", cx);
        let arrivals = runtime::Arrivals {
            folders: vec![sub.clone()],
            ..Default::default()
        };
        n.record_arrived(&arrivals, cx);
    });
    cx.run_until_parked();
    let snap = nb.read_with(cx, |n, _| n.snapshot()).complete().unwrap();
    assert!(snap.notes().iter().any(|n| n.path == unsaved.as_path()));
    assert!(snap.folders().contains(&sub));
}

#[gpui::test]
async fn stale_save_event_cannot_overwrite_newer_watcher_refresh(cx: &mut TestAppContext) {
    for deleted in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = runtime::canonicalize(dir.path()).unwrap();
        let file = root.join("a.org");
        fs::write(&file, "#+title: Base\n").unwrap();
        let path = CanonicalPath::resolve(&file).unwrap();

        let live = Arc::new(Mutex::new((0u64, "#+title: Base\n".to_owned())));
        let (r_live, s_live) = (Arc::clone(&live), Arc::clone(&live));
        let store = cx.new(|_| {
            let mut s = DocumentStore::new();
            let reader = NoteReader::new(
                move |_| Some(r_live.lock().unwrap().0),
                move |_| Some(s_live.lock().unwrap().clone()),
            );
            let base = DiskState::Present {
                text: Arc::from("#+title: Base\n"),
                hash: hash_bytes(b"#+title: Base\n"),
            };
            s.register(path.clone(), base, 0, reader);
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

        *live.lock().unwrap() = (1, "#+title: Stale Save\n".to_owned());
        store.update(cx, |s, cx| s.send(&path, Input::Edited { rev: 1 }, cx));
        let pause = IoPause::after_commit();
        let flush = store.update(cx, |s, cx| s.flush_one(&path, false, false, cx));
        cx.run_until_parked();
        assert!(pause.try_take_started(), "save paused after disk commit");
        pause.disarm();

        if deleted {
            fs::remove_file(&file).unwrap();
        } else {
            fs::write(&file, "#+title: Watcher New\n").unwrap();
        }
        nb.update(cx, |n, cx| {
            n.dispatch_watch_event(&WatchEvent::Changed(vec![file.clone()]), cx)
        });
        cx.run_until_parked();
        let expected = (!deleted).then_some("Watcher New".to_owned());
        assert_eq!(
            nb.read_with(cx, |n, _| n.snapshot().title_of("file:a.org", &file)),
            expected
        );

        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let probe = file.clone();
        let _sub = cx.update(|cx| {
            cx.subscribe(&nb, move |_, snap: &Arc<Index>, _| {
                log.lock()
                    .unwrap()
                    .push(snap.title_of("file:a.org", &probe));
            })
        });

        pause.release();
        cx.run_until_parked();
        assert_eq!(flush.await.is_ok(), !deleted);
        assert!(
            !seen
                .lock()
                .unwrap()
                .iter()
                .any(|t| t.as_deref() == Some("Stale Save")),
            "deleted={deleted}: late save must never publish stale title after watcher refresh"
        );
        assert_eq!(
            nb.read_with(cx, |n, _| n.snapshot().title_of("file:a.org", &file)),
            expected,
            "deleted={deleted}: newer watcher state must remain in index"
        );
    }
}
