use super::home_list::{HomeChanged, HomeRow, home_list};
use super::note_details::note_details;
use super::recent_live_tests::{canon, changed_on_disk, drawn, entry, home, list, tell, write};
use super::recent_notes::left;
use super::registry::acquire_notebook;
use super::tests::{app, real};
use notebook::Scope;
use runtime::FileNews;
use runtime::test_support::IoPause;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[test]
fn a_recent_note_no_notebook_covers_follows_what_other_programs_do_to_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let loose = root.join("loose");
    let [a, b] = ["a", "b"].map(|n| write(&loose.join(format!("{n}.org")), n));
    let missing = loose.join("missing.org");
    let mut app = app();
    list(&root, &[&a, &missing, &b], &app);
    let (frame, cx) = home(&mut app);
    tell(vec![FileNews::Gone(missing.clone())], cx);
    assert_eq!(drawn(&frame, cx), ["a", "b"], "a missing note is not shown");
    let there = |path: &PathBuf| FileNews::There {
        path: path.clone(),
        modified: runtime::modified(path),
    };
    let pause = IoPause::before();
    tell(vec![there(&a)], cx);
    assert_eq!(pause.count(), 0, "a file that did not change is not read");
    drop(pause);
    write(&a, "changed");
    tell(vec![FileNews::Changed(a.clone())], cx);
    assert_eq!(drawn(&frame, cx), ["changed", "b"]);
    let to = loose.join("c.org");
    fs::rename(&a, &to).unwrap();
    let from = a.clone();
    let moved = |from: PathBuf, to: &PathBuf| FileNews::Moved {
        from,
        to: to.clone(),
    };
    tell(vec![moved(from, &to)], cx);
    assert_eq!(
        drawn(&frame, cx),
        ["changed", "b"],
        "a rename keeps the row"
    );
    let listed = cx.update(|_, cx| super::recent_notes::recent(cx).0[0].path.clone());
    assert_eq!(listed, to);
    cx.update(|_, cx| left(&canon(&a), 4, cx));
    let notes = cx.update(|_, cx| super::recent_notes::recent(cx));
    assert_eq!(
        notes.caret_of(&to),
        Some(4),
        "a window still at the old name"
    );
    assert_eq!(notes.caret_of(&a), None);
    fs::remove_file(&to).unwrap();
    tell(vec![FileNews::Gone(to.clone())], cx);
    assert_eq!(drawn(&frame, cx), ["b"]);
    write(&to, "back");
    write(&missing, "found");
    tell(vec![there(&to), there(&missing)], cx);
    assert_eq!(drawn(&frame, cx), ["back", "found", "b"]);

    fs::remove_file(&missing).unwrap();
    tell(vec![FileNews::Gone(missing.clone())], cx);
    fs::rename(&to, &missing).unwrap();
    let pause = IoPause::before();
    tell(vec![moved(to, &missing)], cx);
    assert_eq!(
        drawn(&frame, cx),
        ["back", "b"],
        "over a note that was gone"
    );
    let started = pause.count();
    for _ in 0..5 {
        tell(vec![FileNews::Changed(missing.clone())], cx);
    }
    assert_eq!(
        pause.count(),
        started,
        "news while a note is read starts no other read"
    );
    write(&missing, "last");
    drop(pause);
    cx.run_until_parked();
    assert_eq!(drawn(&frame, cx), ["last", "b"]);
}

fn moved(from: &Path, to: &Path) -> FileNews {
    FileNews::Moved {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
    }
}

#[test]
fn a_note_known_gone_before_its_notebook_hears_of_it_stays_gone() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = root.join("work");
    let [a, b] = ["a", "b"].map(|n| write(&work.join(format!("{n}.org")), n));
    let mut app = app();
    list(&root, &[&a, &b], &app);
    let notebook = app.update(|cx| acquire_notebook(Scope::Folder(work), cx));
    let (frame, cx) = home(&mut app);
    fs::remove_file(&a).unwrap();
    tell(vec![FileNews::Gone(a.clone())], cx);
    assert_eq!(drawn(&frame, cx), ["b"], "the notebook still lists it");
    changed_on_disk(&notebook, &a, &cx.cx);
    assert_eq!(drawn(&frame, cx), ["b"]);
}

#[test]
fn a_look_at_the_files_while_they_are_read_reads_none_twice() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let a = write(&root.join("a.org"), "a");
    let app = app();
    let pause = IoPause::before();
    list(&root, &[&a], &app);
    app.run_until_parked();
    let there = |modified| FileNews::There {
        path: a.clone(),
        modified,
    };
    let look = |modified| {
        app.update(|cx| {
            let news = vec![there(modified)];
            note_details(cx).update(cx, |d, cx| d.on_files(news, cx))
        });
        pause.release();
        app.run_until_parked();
    };
    look(runtime::modified(&a));
    assert_eq!(pause.count(), 1, "the read saw what the look saw");
    assert_eq!(app.update(|cx| entry(&a, cx).name()), "a");
    look(Some(std::time::SystemTime::UNIX_EPOCH));
    assert_eq!(pause.count(), 2, "another date is read again");
}

#[test]
fn a_note_written_or_deleted_while_it_is_read_ends_as_on_disk() {
    for deleted in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = real(&dir);
        let a = write(&root.join("a.org"), "old");
        let app = app();
        let pause = IoPause::after_commit();
        list(&root, &[&a], &app);
        app.run_until_parked();
        let on_files = |news| {
            app.update(|cx| note_details(cx).update(cx, |d, cx| d.on_files(vec![news], cx)));
            app.run_until_parked();
        };
        if deleted {
            on_files(FileNews::Gone(a.clone()));
        }
        write(&a, "new");
        let there = FileNews::There {
            path: a.clone(),
            modified: Some(std::time::SystemTime::UNIX_EPOCH),
        };
        if !deleted {
            on_files(there.clone());
        }
        drop(pause);
        app.run_until_parked();
        if deleted {
            on_files(there);
        }
        assert_eq!(app.update(|cx| entry(&a, cx).name()), "new", "{deleted}");
    }
}

#[test]
fn a_note_renamed_over_another_takes_its_place_in_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let [a, b, c] = ["a", "b", "c"].map(|n| write(&root.join(format!("{n}.org")), n));
    let mut app = app();
    list(&root, &[&a, &b, &c], &app);
    let (frame, cx) = home(&mut app);
    fs::rename(&c, &a).unwrap();
    tell(vec![moved(&c, &a)], cx);
    assert_eq!(drawn(&frame, cx), ["c", "b"]);
    let notes = cx.update(|_, cx| super::recent_notes::recent(cx).0);
    let paths: Vec<_> = notes.into_iter().map(|n| n.path).collect();
    assert_eq!(paths, [a, b]);
}

#[test]
fn a_folder_renamed_outside_moves_its_notes_in_one_change() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (old, new) = (root.join("old"), root.join("new"));
    let notes = ["a.org", "b.org", "c.org"];
    let paths = notes.map(|n| write(&old.join(n), n));
    let app = app();
    list(&root, &paths.iter().collect::<Vec<_>>(), &app);
    app.run_until_parked();
    let told: Rc<RefCell<Vec<HomeChanged>>> = Rc::default();
    let seen = Rc::clone(&told);
    app.update(|cx| {
        cx.subscribe(&home_list(cx), move |_, e: &HomeChanged, _| {
            seen.borrow_mut().push(e.clone())
        })
        .detach()
    });
    fs::rename(&old, &new).unwrap();
    let news = notes.map(|n| moved(&old.join(n), &new.join(n))).to_vec();
    app.update(|cx| note_details(cx).update(cx, |d, cx| d.on_files(news, cx)));
    app.run_until_parked();
    let moves = told.borrow().iter().filter(|e| !e.moved.is_empty()).count();
    assert_eq!((moves, told.borrow()[0].moved.len()), (1, 3));
    for change in told.borrow().iter() {
        let rows = change.snapshot.rows();
        assert_eq!(rows.iter().map(HomeRow::name).collect::<Vec<_>>(), notes);
    }
}

#[test]
fn notes_that_swap_names_outside_all_follow() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let [a, b] = ["a", "b"].map(|n| write(&root.join(format!("{n}.org")), n));
    let c = root.join("c.org");
    let mut app = app();
    list(&root, &[&a, &b], &app);
    let (frame, cx) = home(&mut app);
    cx.update(|_, cx| left(&canon(&a), 1, cx));
    fs::rename(&b, &c).unwrap();
    fs::rename(&a, &b).unwrap();
    tell(vec![moved(&a, &b), moved(&b, &c)], cx);
    assert_eq!(drawn(&frame, cx), ["a", "b"], "each keeps its row");
    let recent = |cx: &mut gpui::VisualTestContext| {
        let notes = cx.update(|_, cx| super::recent_notes::recent(cx).0);
        let notes = notes.into_iter().map(|n| (n.path, n.caret));
        notes.collect::<Vec<_>>()
    };
    assert_eq!(recent(cx), [(b.clone(), 1), (c.clone(), 0)]);
    let d = root.join("d.org");
    fs::rename(&b, &d).unwrap();
    tell(vec![moved(&b, &d)], cx);
    cx.update(|_, cx| left(&canon(&a), 5, cx));
    assert_eq!(
        recent(cx),
        [(d.clone(), 5), (c, 0)],
        "after a second rename"
    );
    write(&a, "made again");
    super::recent_live_tests::saved(&a, &cx.cx);
    cx.update(|_, cx| left(&canon(&a), 7, cx));
    assert_eq!(
        recent(cx)[0],
        (a, 7),
        "a save at the old name makes it a note"
    );
    assert_eq!(recent(cx)[1], (d, 5));
}

#[test]
fn a_gone_note_stays_gone_when_the_app_renames_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (old, new) = (root.join("old"), root.join("new"));
    let [a, b] = ["a", "b"].map(|n| write(&old.join(format!("{n}.org")), n));
    let mut app = app();
    list(&root, &[&a, &b], &app);
    let (frame, cx) = home(&mut app);
    fs::remove_file(&a).unwrap();
    tell(vec![FileNews::Gone(a)], cx);
    fs::rename(&old, &new).unwrap();
    cx.update(|_, cx| {
        let change = notebook::PathChange::Moved {
            from: &old,
            to: &new,
        };
        super::recent_live_tests::follow(change, cx)
    });
    cx.run_until_parked();
    assert_eq!(drawn(&frame, cx), ["b"]);
}
