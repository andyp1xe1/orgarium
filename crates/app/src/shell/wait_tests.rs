use super::Shell;
use super::nav_tests::path;
use super::report_tests::alerted;
use super::tests::{app, folder, follow, open, real, set_config, step_key};
use gpui::{Entity, VisualTestContext};
use runtime::test_support::IoPause;
use std::fs;
use std::path::{Path, PathBuf};

const LINKS: &str = "[[file:b.org][to file]] [[id:late][to late]]\n";

fn notes(dir: &tempfile::TempDir) -> (PathBuf, PathBuf) {
    let notes = real(dir).join("notes");
    fs::create_dir_all(&notes).unwrap();
    let s = notes.join("s.org");
    fs::write(&s, LINKS).unwrap();
    fs::write(notes.join("b.org"), "B\n").unwrap();
    (notes, s)
}

fn found_late(root: &Path) -> PathBuf {
    let late = root.join("late.org");
    fs::write(&late, ":PROPERTIES:\n:ID: late\n:END:\n#+title: Late\n").unwrap();
    late
}

fn read_paused(late: &Path, shell: &Entity<Shell>, cx: &mut VisualTestContext) -> IoPause {
    let pause = IoPause::before();
    let notebook = shell.read_with(cx, |s, _| s.notebook.clone());
    let arrivals = runtime::Arrivals {
        files: vec![late.to_path_buf()],
        ..Default::default()
    };
    notebook.update(cx, |nb, cx| nb.record_arrived(&arrivals, cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "the read of the note found");
    pause.disarm();
    let progress = notebook.read_with(cx, |nb, _| nb.snapshot().progress());
    assert_eq!(progress, notebook::Progress::CatchingUp);
    pause
}

#[test]
fn an_id_link_waits_for_the_notebook_to_be_read_and_a_file_link_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let (notes, s) = notes(&dir);
    let mut app = app();
    let (shell, cx) = open(&mut app, s.clone());
    let late = found_late(&notes);
    let pause = read_paused(&late, &shell, cx);
    follow(&shell, cx, "to file");
    cx.run_until_parked();
    assert_eq!(path(&shell, cx), notes.join("b.org"), "a file link at once");
    cx.simulate_keystrokes(step_key(super::history::Step::Back));
    cx.run_until_parked();
    assert_eq!(path(&shell, cx), s);
    follow(&shell, cx, "to late");
    assert_eq!(alerted(cx), None, "it waits without a message");
    assert_eq!(path(&shell, cx), s);
    pause.release();
    cx.run_until_parked();
    assert_eq!(path(&shell, cx), late, "read, it follows");
}

#[test]
fn an_id_link_leaves_a_notebook_still_read_when_its_note_moves_to_another_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let (notes, s) = notes(&dir);
    let mut app = app();
    let (shell, cx) = open(&mut app, s.clone());
    let elsewhere = real(&dir).join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let late = found_late(&elsewhere);
    let other = notes.join("other.org");
    fs::write(&other, "").unwrap();
    let pause = read_paused(&other, &shell, cx);
    let before = shell.read_with(cx, |s, _| s.notebook.clone());
    follow(&shell, cx, "to late");
    cx.run_until_parked();
    let all = runtime::Config {
        tabs: vec![folder(real(&dir))],
        ..Default::default()
    };
    cx.update(|_, cx| set_config(all, cx));
    cx.run_until_parked();
    let now = shell.read_with(cx, |s, _| s.notebook.clone());
    assert_ne!(before, now, "the note is in another notebook");
    assert_eq!(alerted(cx), None);
    assert_eq!(
        path(&shell, cx),
        late,
        "found there, the old one still read"
    );
    drop(pause);
}

#[test]
fn an_id_link_followed_from_a_note_edited_meanwhile_ends_without_a_word() {
    let dir = tempfile::tempdir().unwrap();
    let (notes, s) = notes(&dir);
    let mut app = app();
    let (shell, cx) = open(&mut app, s.clone());
    let other = notes.join("other.org");
    fs::write(&other, "").unwrap();
    let pause = read_paused(&other, &shell, cx);
    follow(&shell, cx, "to late");
    cx.run_until_parked();
    let page = shell.read_with(cx, |s, _| s.page.clone());
    page.update(cx, |p, cx| p.apply_edits(&[(0..0, "x".into())], cx));
    pause.release();
    cx.run_until_parked();
    assert_eq!(alerted(cx), None, "no note is missing");
    assert_eq!(path(&shell, cx), s, "it stays on the note edited");
}

#[test]
fn an_id_saved_just_before_the_link_is_followed_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let (_, s) = notes(&dir);
    fs::write(&s, "[[id:fresh][go]]\n").unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, s.clone());
    let page = shell.read_with(cx, |s, _| s.page.clone());
    let end = super::tests::text(&shell, cx).len();
    page.update(cx, |p, cx| p.set_caret(end, cx));
    cx.simulate_input("* F");
    cx.simulate_keystrokes("enter");
    cx.simulate_input(":PROPERTIES:");
    cx.simulate_keystrokes("enter");
    cx.simulate_input(":ID: fresh");
    cx.simulate_keystrokes("enter");
    cx.simulate_input(":END:");
    follow(&shell, cx, "go");
    cx.run_until_parked();
    assert_eq!(alerted(cx), None, "no note missing");
    let text = super::tests::text(&shell, cx);
    assert_eq!(path(&shell, cx), s);
    assert_eq!(super::tests::caret(&shell, cx), text.find("* F").unwrap());
}

#[test]
fn an_id_saved_in_another_window_just_before_the_link_is_followed_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (a, b) = super::tests::notes(&root, "[[id:fresh][go]]\n", "B\n");
    let canon = |p: &Path| runtime::CanonicalPath::resolve(p).unwrap();
    let (ca, cb) = (canon(&a), canon(&b));
    let app = app();
    app.update(|cx| {
        crate::init(cx);
        let config = runtime::Config {
            tabs: vec![folder(root)],
            ..Default::default()
        };
        set_config(config, cx);
        crate::open_or_focus(ca.clone(), cx);
        crate::open_or_focus(cb.clone(), cx);
    });
    app.run_until_parked();
    let at = |path: &runtime::CanonicalPath, cx: &gpui::App| {
        let windows = super::tests::note_windows(cx).into_iter();
        let mut windows = windows.filter(|w| w.read_with(cx, |s, _| s.path == *path) == Ok(true));
        windows.next().unwrap()
    };
    let (wa, wb) = app.update(|cx| (at(&ca, cx), at(&cb, cx)));
    let fresh = "* F\n:PROPERTIES:\n:ID: fresh\n:END:\n";
    let pause = IoPause::before();
    app.update(|cx| {
        _ = wb.update(cx, |s, _, cx| {
            let (page, path) = (s.page.clone(), s.path.clone());
            page.update(cx, |p, cx| p.apply_edits(&[(2..2, fresh.into())], cx));
            let save = s
                .store
                .update(cx, |st, cx| st.flush_one(&path, false, false, cx));
            save.detach();
        });
    });
    app.run_until_parked();
    assert!(pause.try_take_started(), "the save");
    pause.release();
    app.run_until_parked();
    assert!(pause.try_take_started(), "the saved note's read");
    pause.disarm();
    app.update(|cx| _ = wa.update(cx, |s, w, cx| s.follow("id:fresh", w, cx)));
    app.run_until_parked();
    pause.release();
    app.run_until_parked();
    app.update(|cx| {
        assert_eq!(wa.read_with(cx, |s, _| s.path.clone()), Ok(ca));
        let caret = wb.read_with(cx, |s, cx| s.caret(cx));
        assert_eq!(caret, Ok(2), "the other window shows the id just saved");
    });
}
