use super::home_list::{HomeChanged, home_list};
use super::recent_live_tests::{
    canon, changed_on_disk, drawn, entry, follow, home, list, look, write,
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
use std::path::{Path, PathBuf};
use std::rc::Rc;

fn kept(cx: &mut VisualTestContext) -> Vec<(PathBuf, usize)> {
    let notes = cx.update(|_, cx| recent(cx).0);
    notes.into_iter().map(|n| (n.path, n.caret)).collect()
}

fn with_id(path: &Path, title: &str, id: &str) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = format!(":PROPERTIES:\n:ID: {id}\n:END:\n#+title: {title}\n");
    fs::write(path, text).unwrap();
    path.to_path_buf()
}

#[test]
fn a_recent_note_follows_what_other_programs_do_to_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let [a, b, missing] = ["a", "b", "missing"].map(|n| root.join(format!("{n}.org")));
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
    fs::remove_file(&a).unwrap();
    look(&cx.cx);
    assert_eq!(drawn(&frame, cx), ["found", "b"]);
    assert_eq!(kept(cx).len(), 3, "the list keeps a deleted note");
}

#[test]
fn a_note_renamed_outside_is_followed_by_its_org_id_in_an_open_notebook() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = root.join("work");
    let a = with_id(&work.join("a.org"), "a", "id-a");
    let b = write(&work.join("b.org"), "b");
    let c = write(&work.join("c.org"), "c");
    let mut app = app();
    list(&root, &[&a, &b, &c], &app);
    let notebook = app.update(|cx| acquire_notebook(Scope::Folder(work.clone()), cx));
    let (frame, cx) = home(&mut app);
    cx.update(|_, cx| left(&canon(&a), 4, cx));
    let told: Rc<RefCell<Vec<usize>>> = Rc::default();
    let seen = Rc::clone(&told);
    cx.update(|_, cx| {
        cx.subscribe(&home_list(cx), move |_, e: &HomeChanged, _| {
            seen.borrow_mut().push(e.snapshot.rows().len())
        })
        .detach()
    });
    let to = work.join("other").join("moved.org");
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::rename(&a, &to).unwrap();
    changed_on_disk(&notebook, &a, &cx.cx);
    changed_on_disk(&notebook, &to, &cx.cx);
    look(&cx.cx);
    assert_eq!(drawn(&frame, cx), ["a", "b", "c"]);
    assert_eq!(kept(cx)[0], (to, 4), "with its caret");
    assert!(told.borrow().iter().all(|rows| *rows == 3), "never away");

    let d = work.join("d.org");
    fs::rename(&b, &d).unwrap();
    changed_on_disk(&notebook, &b, &cx.cx);
    changed_on_disk(&notebook, &d, &cx.cx);
    look(&cx.cx);
    assert_eq!(drawn(&frame, cx), ["a", "c"], "one with no ID leaves");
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
