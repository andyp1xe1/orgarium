use super::home_list::{HomeChanged, HomeRow, home_list};
use super::recent_live_tests::{
    canon, changed_on_disk, drawn, entry, follow, home, list, look, saved, write,
};
use super::recent_notes::{left, recent};
use super::registry::acquire_notebook;
use super::tests::{app, real};
use gpui::VisualTestContext;
use notebook::{PathChange, Scope};
use runtime::GONE_GRACE;
use runtime::test_support::IoPause;
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

fn kept(cx: &mut VisualTestContext) -> Vec<(PathBuf, usize)> {
    let notes = cx.update(|_, cx| recent(cx).0);
    notes.into_iter().map(|n| (n.path, n.caret)).collect()
}

#[test]
fn a_recent_note_follows_what_other_programs_do_to_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let [a, b, c] = ["a", "b", "c"].map(|n| root.join("in").join(format!("{n}.org")));
    let missing = root.join("in").join("missing.org");
    write(&a, "a");
    write(&b, "b");
    let mut app = app();
    list(&root, &[&a, &missing, &b], &app);
    let (frame, cx) = home(&mut app);
    assert_eq!(drawn(&frame, cx), ["a", "b"], "a missing note is not shown");
    write(&a, "changed");
    write(&missing, "found");
    look(&cx.cx);
    assert_eq!(drawn(&frame, cx), ["changed", "found", "b"]);

    fs::rename(&a, &c).unwrap();
    look(&cx.cx);
    assert_eq!(drawn(&frame, cx), ["changed", "found", "b"], "a rename");
    cx.update(|_, cx| left(&canon(&a), 4, cx));
    assert_eq!(
        kept(cx)[0],
        (c.clone(), 4),
        "a window still at the old name"
    );
    let d = root.join("in").join("d.org");
    fs::rename(&c, &d).unwrap();
    look(&cx.cx);
    cx.update(|_, cx| left(&canon(&a), 5, cx));
    assert_eq!(kept(cx)[0], (d.clone(), 5), "after a second rename");
    write(&a, "made again");
    saved(&a, &cx.cx);
    cx.update(|_, cx| left(&canon(&a), 7, cx));
    assert_eq!(kept(cx)[..2], [(a.clone(), 7), (d.clone(), 5)]);

    fs::remove_file(&d).unwrap();
    look(&cx.cx);
    assert_eq!(drawn(&frame, cx), ["made again", "found", "b"]);
    assert_eq!(kept(cx).len(), 4, "the list keeps a deleted note");
    fs::rename(&a, &d).unwrap();
    look(&cx.cx);
    assert_eq!(drawn(&frame, cx), ["made again", "found", "b"]);
    assert_eq!(kept(cx).len(), 3, "renamed over the deleted one");
}

#[test]
fn a_note_deleted_and_written_again_by_a_save_never_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let a = write(&root.join("a.org"), "a");
    let mut app = app();
    list(&root, &[&a], &app);
    let (frame, cx) = home(&mut app);
    fs::remove_file(&a).unwrap();
    cx.update(|_, cx| super::note_details::look(cx));
    cx.run_until_parked();
    assert_eq!(drawn(&frame, cx), ["a"]);
    write(&a, "saved");
    cx.executor().advance_clock(GONE_GRACE);
    cx.run_until_parked();
    assert_eq!(drawn(&frame, cx), ["saved"]);
}

#[test]
fn a_note_deleted_before_its_notebook_hears_of_it_stays_away() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = root.join("work");
    let [a, b] = ["a", "b"].map(|n| write(&work.join(format!("{n}.org")), n));
    let mut app = app();
    list(&root, &[&a, &b], &app);
    let notebook = app.update(|cx| acquire_notebook(Scope::Folder(work), cx));
    let (frame, cx) = home(&mut app);
    fs::remove_file(&a).unwrap();
    look(&cx.cx);
    assert_eq!(drawn(&frame, cx), ["b"], "the notebook still lists it");
    changed_on_disk(&notebook, &a, &cx.cx);
    assert_eq!(drawn(&frame, cx), ["b"]);
}

#[test]
fn a_note_written_while_it_is_read_ends_as_on_disk_and_is_else_read_once() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let a = write(&root.join("a.org"), "old");
    let app = app();
    let pause = IoPause::after_commit();
    list(&root, &[&a], &app);
    app.run_until_parked();
    write(&a, "written");
    app.update(super::note_details::look);
    app.update(super::note_details::look);
    pause.release();
    app.run_until_parked();
    pause.release();
    app.run_until_parked();
    assert_eq!(app.update(|cx| entry(&a, cx).name()), "written");
    assert_eq!(pause.count(), 2, "asked twice meanwhile, looked once more");
}

#[test]
fn a_note_the_app_makes_where_a_gone_one_was_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let [a, b] = ["a", "b"].map(|n| write(&root.join(format!("{n}.org")), n));
    let mut app = app();
    list(&root, &[&a, &b], &app);
    let (frame, cx) = home(&mut app);
    fs::remove_file(&a).unwrap();
    look(&cx.cx);
    assert_eq!(drawn(&frame, cx), ["b"]);
    let made = cx.update(|_, cx| super::files::create_named_note(root, "a".into(), cx));
    cx.run_until_parked();
    drop(made);
    assert_eq!(drawn(&frame, cx), ["a", "b"]);
}

#[test]
fn a_title_typed_and_never_saved_leaves_with_its_notebook() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let a = write(&root.join("a.org"), "saved");
    let app = app();
    list(&root, &[&a], &app);
    let notebook = app.update(|cx| acquire_notebook(Scope::Loose(a.clone()), cx));
    app.run_until_parked();
    let title = || app.update(|cx| entry(&a, cx).name());
    app.update(|cx| {
        let typed = "#+title: typed\n";
        notebook.update(cx, |nb, cx| _ = nb.update_from_text(&canon(&a), typed, cx))
    });
    app.run_until_parked();
    assert_eq!(title(), "typed");
    app.update(|_| drop(notebook));
    app.run_until_parked();
    assert_eq!(title(), "saved");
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
    look(&app);
    let moves = told.borrow().iter().filter(|e| !e.moved.is_empty()).count();
    assert_eq!((moves, told.borrow()[0].moved.len()), (1, 3));
    for change in told.borrow().iter() {
        let rows = change.snapshot.rows();
        assert_eq!(rows.iter().map(HomeRow::name).collect::<Vec<_>>(), notes);
    }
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
    look(&cx.cx);
    let pause = IoPause::after_commit();
    cx.update(|_, cx| super::note_details::look(cx));
    cx.run_until_parked();
    fs::rename(&old, &new).unwrap();
    cx.update(|_, cx| {
        let change = PathChange::Moved {
            from: &old,
            to: &new,
        };
        follow(change, cx)
    });
    assert_eq!(drawn(&frame, cx), ["b"]);
    pause.release();
    cx.run_until_parked();
    assert_eq!(drawn(&frame, cx), ["b"], "the look from before the rename");
    drop(pause);
    cx.run_until_parked();
    assert_eq!(drawn(&frame, cx), ["b"]);
}
