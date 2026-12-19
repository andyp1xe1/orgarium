use gpui::TestAppContext;
use notebook::PathChange;
use runtime::test_support::IoPause;
use runtime::{RECENT_LIMIT, RecentNote, RecentNotes, RecentWriter, load_recent, save_recent};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use testkit::under;

fn note(path: &str, caret: usize) -> RecentNote {
    RecentNote {
        path: PathBuf::from(path),
        caret,
    }
}

fn paths(list: &RecentNotes) -> Vec<&Path> {
    list.0.iter().map(|n| n.path.as_path()).collect()
}

#[test]
fn the_list_round_trips_and_keeps_notes_that_are_gone() {
    let dir = tempfile::tempdir().unwrap();
    let file = under(dir.path(), "state/recent");
    assert_eq!(load_recent(&file).unwrap(), RecentNotes::default());
    let notes = vec![note("/notes/a.org", 3), note("/unplugged/drive/b.org", 42)];
    save_recent(&file, &notes).unwrap();
    assert_eq!(load_recent(&file).unwrap().0, notes);
}

#[cfg(unix)]
#[test]
fn the_list_round_trips_paths_with_newlines_tabs_and_non_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("recent");
    let notes = vec![
        RecentNote {
            path: PathBuf::from("/n/line1\nline2\twith%20.org"),
            caret: 7,
        },
        RecentNote {
            path: PathBuf::from(OsStr::from_bytes(b"/n/raw_\xff\xfe.org")),
            caret: 19,
        },
    ];
    save_recent(&file, &notes).unwrap();
    assert_eq!(load_recent(&file).unwrap().0, notes);
}

#[test]
fn a_broken_line_is_skipped_and_a_note_listed_twice_keeps_its_newest_place() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("recent");
    fs::write(
        &file,
        "4\t/a.org\nnot a line\nx\t/b.org\n9\t/c.org\n1\t/a.org\n",
    )
    .unwrap();
    assert_eq!(
        load_recent(&file).unwrap().0,
        [note("/a.org", 4), note("/c.org", 9)]
    );
}

#[test]
fn opening_moves_a_note_first_and_leaving_keeps_its_place() {
    let mut list = RecentNotes::default();
    for (path, caret) in [("/a.org", 1), ("/b.org", 2), ("/c.org", 3)] {
        list.opened(Path::new(path), caret);
    }
    assert_eq!(paths(&list), ["/c.org", "/b.org", "/a.org"].map(Path::new));
    list.left(Path::new("/a.org"), 10);
    assert_eq!(paths(&list), ["/c.org", "/b.org", "/a.org"].map(Path::new));
    assert_eq!(list.caret_of(Path::new("/a.org")), Some(10));
    list.opened(Path::new("/a.org"), 11);
    assert_eq!(paths(&list), ["/a.org", "/c.org", "/b.org"].map(Path::new));
    assert!(list.remove(Path::new("/c.org")));
    assert!(!list.remove(Path::new("/c.org")), "and only once");
    assert_eq!(paths(&list), ["/a.org", "/b.org"].map(Path::new));
    list.left(Path::new("/d.org"), 4);
    assert_eq!(
        list.0[0],
        note("/d.org", 4),
        "a note the list lost goes first"
    );
    assert_eq!(list.caret_of(Path::new("/e.org")), None);
}

#[test]
fn the_list_keeps_the_newest_notes_up_to_its_limit() {
    let mut list = RecentNotes::default();
    for i in 0..RECENT_LIMIT + 5 {
        list.opened(Path::new(&format!("/{i}.org")), i);
    }
    assert_eq!(list.0.len(), RECENT_LIMIT);
    assert_eq!(list.0[0].caret, RECENT_LIMIT + 4);
    assert_eq!(list.0[RECENT_LIMIT - 1].caret, 5);
}

#[gpui::test]
async fn the_writer_serializes_and_coalesces_writes(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let file = root.join("recent");
    let a = root.join("a.org");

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
    assert_eq!(load_recent(&file).unwrap().0, mk(3));
}

#[gpui::test]
async fn two_concurrent_flushes_both_wait_for_in_flight_write(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let file = root.join("recent");
    let a = root.join("a.org");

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
    assert_eq!(load_recent(&file).unwrap().0, mk(2));
}

fn moved<'a>(from: &'a str, to: &'a str) -> PathChange<'a> {
    PathChange::Moved {
        from: Path::new(from),
        to: Path::new(to),
    }
}

#[test]
fn a_moved_note_or_folder_keeps_its_notes_in_place_under_their_new_paths() {
    let mut list = RecentNotes::default();
    for (path, caret) in [("/w/a.org", 1), ("/w/m/b.org", 2), ("/w/mm/c.org", 3)] {
        list.opened(Path::new(path), caret);
    }
    list.changed(moved("/w/m", "/w/meetings"));
    assert_eq!(
        paths(&list),
        ["/w/mm/c.org", "/w/meetings/b.org", "/w/a.org"].map(Path::new),
        "m/ only, not mm/"
    );
    list.changed(moved("/w/a.org", "/w/alpha.org"));
    assert_eq!(list.caret_of(Path::new("/w/alpha.org")), Some(1));
    list.changed(PathChange::Removed(Path::new("/w/meetings")));
    assert_eq!(paths(&list), ["/w/mm/c.org", "/w/alpha.org"].map(Path::new));
}
