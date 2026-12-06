//! Notebook page file commands.
use super::frame::{Frame, Shown};
use super::notebook_page_tests::{dashboard, notebook, open_first_notebook, shows_notebook};
use super::notebook_tree::NotebookTree;
use super::registry::{recent, set_bin_for_test, set_recent_file_for_test};
use super::tests::{app, real};
use gpui::{Entity, TestAppContext, VisualTestContext};
use runtime::{CanonicalPath, WatchEvent};
use std::fs;
use std::path::{Path, PathBuf};

/// Opens the work notebook with `plan.org` recent and selected, and a test trash folder.
pub(super) fn page_on_plan<'a>(
    app: &'a mut TestAppContext,
    root: &Path,
) -> (Entity<Frame>, PathBuf, &'a mut VisualTestContext) {
    let work = notebook(root);
    let plan = work.join("meetings/plan.org");
    let file = root.join("recent");
    fs::write(&file, format!("7\t{}\n", plan.display())).unwrap();
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    app.update(|cx| {
        crate::init(cx);
        set_recent_file_for_test(file, cx);
        set_bin_for_test(bin, cx);
    });
    let (frame, cx) = dashboard(app, &work);
    open_first_notebook(cx);
    assert!(shows_notebook(cx));
    let id = runtime::encode_path(&plan);
    let list = with_page(&frame, cx, |p, _| p.list.clone());
    cx.update(|window, cx| {
        list.update(cx, |l, cx| {
            l.select(&id.into(), cx);
            l.focus(window, cx);
        })
    });
    cx.run_until_parked();
    (frame, work, cx)
}

pub(super) fn with_page<R>(
    frame: &Entity<Frame>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut NotebookTree, &mut gpui::Context<NotebookTree>) -> R,
) -> R {
    let tree = frame.read_with(cx, |f, cx| match &f.shown {
        Shown::Notebook(p) => p.read(cx).tree.clone(),
        _ => panic!("the window shows no notebook"),
    });
    tree.update(cx, f)
}

/// Stands in for the file watcher.
pub(super) fn rescan(frame: &Entity<Frame>, cx: &mut VisualTestContext) {
    with_page(frame, cx, |p, cx| {
        p.notebook().clone().update(cx, |nb, cx| {
            nb.dispatch_watch_event(&WatchEvent::Rescan, cx)
        })
    });
    cx.run_until_parked();
}

pub(super) fn error(frame: &Entity<Frame>, cx: &mut VisualTestContext) -> Option<String> {
    with_page(frame, cx, |p, _| p.error.clone())
}

pub(super) fn selected(frame: &Entity<Frame>, cx: &mut VisualTestContext) -> Option<String> {
    with_page(frame, cx, |p, cx| {
        p.list.read(cx).selected(cx).map(|s| s.to_string())
    })
}

#[test]
fn f2_renames_a_note_s_file_and_the_recent_notes_and_the_selection_follow() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    cx.simulate_keystrokes("f2");
    cx.simulate_input("Q1 plan");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let renamed = work.join("meetings/Q1 plan.org");
    assert!(renamed.exists() && !work.join("meetings/plan.org").exists());
    assert_eq!(error(&frame, cx), None);
    let kept = cx.update(|_, cx| recent(cx).caret_of(&renamed));
    assert_eq!(kept, Some(7), "the recent notes follow, with the caret");
    rescan(&frame, cx);
    assert_eq!(selected(&frame, cx), Some(runtime::encode_path(&renamed)));
}

#[test]
fn a_name_that_will_not_do_says_why_and_leaves_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    cx.simulate_keystrokes("f2");
    cx.simulate_input("a/b");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(error(&frame, cx).is_some_and(|e| e.contains("cannot hold")));
    assert!(work.join("meetings/plan.org").exists());
    cx.simulate_keystrokes("f2");
    cx.simulate_input("standup");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(
        error(&frame, cx).is_some_and(|e| e.contains("there already")),
        "nor over another note"
    );
}

#[test]
fn delete_sends_a_note_to_the_trash_and_off_the_recent_notes() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app();
    let (_, work, cx) = page_on_plan(&mut app, &root);
    cx.simulate_keystrokes("delete");
    cx.run_until_parked();
    assert!(!work.join("meetings/plan.org").exists());
    assert!(root.join("bin/plan.org").exists(), "it is in the trash");
    assert!(cx.update(|_, cx| recent(cx).0.is_empty()));
}

#[test]
fn a_note_open_in_a_window_is_not_renamed_or_trashed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let plan = CanonicalPath::resolve(&work.join("meetings/plan.org")).unwrap();
    cx.update(|_, cx| crate::open_or_focus(plan, cx));
    cx.run_until_parked();
    with_page(&frame, cx, |p, cx| {
        let id = runtime::encode_path(&work.join("meetings/plan.org"));
        p.rename(&id, "other", cx);
        p.trash(&id, cx);
    });
    cx.run_until_parked();
    assert!(work.join("meetings/plan.org").exists());
    assert!(error(&frame, cx).is_some_and(|e| e.contains("Close the note")));
}

#[test]
fn a_folder_renamed_takes_its_notes_and_the_recent_notes_follow() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.rename("folder:meetings", "calls", cx));
    cx.run_until_parked();
    assert!(work.join("calls/plan.org").exists() && !work.join("meetings").exists());
    let kept = cx.update(|_, cx| recent(cx).caret_of(&work.join("calls/plan.org")));
    assert_eq!(kept, Some(7));
}

#[test]
fn new_note_starts_an_untitled_note_and_opens_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.new_note(work.clone(), cx));
    cx.run_until_parked();
    let shown = frame.read_with(cx, |f, cx| {
        f.shell().map(|s| s.read(cx).path.as_path().to_path_buf())
    });
    assert_eq!(shown, Some(work.join("Untitled.org")));
}

#[test]
fn copy_link_links_by_id_when_a_note_has_one_and_else_by_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &root);
    let release = work.join("release.org");
    fs::write(
        &release,
        ":PROPERTIES:\n:ID: rel-1\n:END:\n#+title: Release checklist\n",
    )
    .unwrap();
    rescan(&frame, cx);
    let copy = |path: &Path, cx: &mut VisualTestContext| {
        let path = path.to_path_buf();
        with_page(&frame, cx, |p, cx| p.copy_link_for_test(&path, cx));
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()))
    };
    assert_eq!(
        copy(&release, cx).as_deref(),
        Some("[[id:rel-1][Release checklist]]")
    );
    let plan = copy(&work.join("meetings/plan.org"), cx).unwrap();
    assert!(
        plan.starts_with("[[file:") && plan.ends_with("meetings/plan.org][Quarterly planning]]"),
        "{plan}"
    );
}
