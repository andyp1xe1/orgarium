//! The recent notes: their file, its writer, and keeping the newest first within the limit.
use gpui::TestAppContext;
use runtime::test_support::IoPause;
use runtime::{
    CanonicalPath, RECENT_LIMIT, RecentNote, RecentWriter, load_recent, remember, save_recent,
};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use testkit::{Rng, cases};

#[test]
fn the_list_round_trips_notes_and_carets() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let file = root.join("state/recent");
    assert!(load_recent(&file).unwrap().is_empty());

    let a = root.join("a.org");
    let b = root.join("b.org");
    fs::write(&a, "alpha").unwrap();
    fs::write(&b, "beta").unwrap();
    let entries = vec![
        RecentNote {
            path: CanonicalPath::resolve(&a).unwrap(),
            caret: 3,
        },
        RecentNote {
            path: CanonicalPath::resolve(&b).unwrap(),
            caret: 42,
        },
    ];
    save_recent(&file, &entries).unwrap();
    assert_eq!(load_recent(&file).unwrap(), entries);
}

#[cfg(unix)]
#[test]
fn the_list_round_trips_paths_with_newlines_tabs_and_non_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let file = root.join("recent");
    let weird_nl = root.join("line1\nline2\twith%20.org");
    let weird_bytes = root.join(OsStr::from_bytes(b"raw_\xff\xfe.org"));
    fs::write(&weird_nl, "a").unwrap();
    fs::write(&weird_bytes, "b").unwrap();
    let entries = vec![
        RecentNote {
            path: CanonicalPath::resolve(&weird_nl).unwrap(),
            caret: 7,
        },
        RecentNote {
            path: CanonicalPath::resolve(&weird_bytes).unwrap(),
            caret: 19,
        },
    ];
    save_recent(&file, &entries).unwrap();
    assert_eq!(load_recent(&file).unwrap(), entries);
}

#[gpui::test]
async fn the_writer_serializes_and_coalesces_writes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let file = root.join("recent");
    let a = CanonicalPath::resolve(&root.join("a.org")).unwrap();
    fs::write(a.as_path(), "alpha").unwrap();

    let pause = IoPause::before();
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
    assert!(pause.try_take_started());
    assert_eq!(pause.count(), 1);

    writer.enqueue(mk(2), &bg);
    let flushed = writer.flush(mk(3), &bg);
    cx.run_until_parked();
    assert_eq!(pause.count(), 1, "writes are strictly serialized");

    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started(), "latest snapshot coalesced");
    assert_eq!(pause.count(), 2);

    pause.release();
    cx.run_until_parked();
    flushed.await;
    assert_eq!(load_recent(&file).unwrap(), mk(3));
}

#[gpui::test]
async fn two_concurrent_flushes_both_wait_for_in_flight_write(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let file = root.join("recent");
    let a = CanonicalPath::resolve(&root.join("a.org")).unwrap();
    fs::write(a.as_path(), "alpha").unwrap();

    let pause = IoPause::before();
    let mut writer = RecentWriter::new(file.clone());
    let bg = cx.background_executor.clone();
    let mk = |caret| {
        vec![RecentNote {
            path: a.clone(),
            caret,
        }]
    };

    let done1 = Arc::new(AtomicBool::new(false));
    let done2 = Arc::new(AtomicBool::new(false));
    let (d1, d2) = (Arc::clone(&done1), Arc::clone(&done2));

    let f1 = writer.flush(mk(1), &bg);
    let t1 = bg.spawn(async move {
        f1.await;
        d1.store(true, Ordering::Release);
    });
    cx.run_until_parked();
    assert!(pause.try_take_started(), "write #1 paused");

    let f2 = writer.flush(mk(2), &bg);
    let t2 = bg.spawn(async move {
        f2.await;
        d2.store(true, Ordering::Release);
    });
    cx.run_until_parked();
    assert!(
        !done1.load(Ordering::Acquire),
        "flush #1 must wait while write is in flight"
    );
    assert!(
        !done2.load(Ordering::Acquire),
        "flush #2 must wait while write is in flight"
    );

    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started(), "write #2 paused");
    assert!(!done1.load(Ordering::Acquire));
    assert!(!done2.load(Ordering::Acquire));

    pause.release();
    cx.run_until_parked();
    t1.await;
    t2.await;
    assert!(done1.load(Ordering::Acquire));
    assert!(done2.load(Ordering::Acquire));
    assert_eq!(load_recent(&file).unwrap(), mk(2));
}

/// Random opens over more notes than the list holds: newest first, each note once with its latest caret, and at
/// most RECENT_LIMIT, as a plain list says.
#[test]
fn remember_keeps_the_newest_first_once_each_within_the_limit() {
    let dir = tempfile::tempdir().unwrap();
    let notes: Vec<CanonicalPath> = (0..RECENT_LIMIT + 5)
        .map(|i| {
            let path = dir.path().join(format!("n{i}.org"));
            fs::write(&path, "").unwrap();
            CanonicalPath::resolve(&path).unwrap()
        })
        .collect();
    for case in 0..cases(50) {
        let mut rng = Rng::new(case as u64);
        let (mut list, mut model) = (Vec::new(), Vec::<(CanonicalPath, usize)>::new());
        for _ in 0..400 {
            let (note, caret) = (&notes[rng.below(notes.len())], rng.below(1000));
            remember(&mut list, note, caret);
            model.retain(|(p, _)| p != note);
            model.insert(0, (note.clone(), caret));
            model.truncate(RECENT_LIMIT);
            let got: Vec<_> = list.iter().map(|n| (n.path.clone(), n.caret)).collect();
            assert_eq!(got, model, "case {case}");
        }
    }
}
