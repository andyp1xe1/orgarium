use super::frame::Frame;
use super::settings_tests::{config_of, open_note_view};
use super::tests::{app, real, set_config};
use gpui::{Entity, VisualTestContext};
use runtime::spine::Key;
use runtime::test_support::IoPause;
use std::fs;
use std::path::{Path, PathBuf};
use testkit::under;

fn repo_note(root: &Path, at: &str) -> PathBuf {
    let note = under(root, at);
    fs::create_dir_all(note.parent().unwrap().join(".git")).unwrap();
    fs::write(&note, "#+title: Note\n").unwrap();
    note
}

fn selected_on(frame: &Entity<Frame>, tab: &Key, cx: &mut VisualTestContext) -> Option<String> {
    frame.read_with(cx, |f, cx| {
        let (tree, _) = f.drawer.trees.get(tab)?;
        let list = tree.read(cx).list.clone();
        list.read(cx).selected(cx).map(|s| s.to_string())
    })
}

#[test]
fn a_drawer_sync_while_the_note_s_notebook_is_worked_out_lights_no_tab_until_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (folder, other) = (root.join("folder"), root.join("other"));
    fs::create_dir_all(&other).unwrap();
    let note = repo_note(&folder, "repo/n.org");
    let (old, new) = (
        Key::Notebook(folder.clone()),
        Key::Notebook(folder.join("repo")),
    );

    let mut app = app();
    app.update(|cx| {
        crate::init(cx);
        set_config(config_of(&[&folder]), cx);
    });
    let (frame, cx) = open_note_view(&mut app, &note);
    assert_eq!(frame.read_with(cx, |f, cx| f.lit(cx)), old);

    let pause = IoPause::before();
    cx.update(|_, cx| set_config(config_of(&[&other]), cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "rescope paused");
    cx.update(|w, cx| frame.update(cx, |f, cx| f.sync_drawer(w, cx)));
    frame.read_with(cx, |f, _| {
        assert!(f.drawer.awaiting_rescope, "still waits");
        assert!(!f.drawer.trees.contains_key(&old), "the old tab is not lit");
    });

    drop(pause);
    cx.run_until_parked();
    frame.read_with(cx, |f, cx| {
        assert!(!f.drawer.awaiting_rescope);
        assert_eq!((f.lit(cx), &f.drawer.last_lit), (new.clone(), &new));
        assert!(f.drawer.trees.contains_key(&new), "the new tab is lit");
    });
}

#[test]
fn a_note_s_notebook_worked_out_on_the_tab_already_lit_leaves_the_tab_on_the_note_shown() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (work, other) = (root.join("work"), root.join("other"));
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&other).unwrap();
    let first = repo_note(&root, "repo/first.org");
    let second = repo_note(&root, "repo/second.org");
    let tab = Key::Notebook(root.join("repo"));

    let mut app = app();
    app.update(|cx| {
        crate::init(cx);
        set_config(config_of(&[&work]), cx);
    });
    let (frame, cx) = open_note_view(&mut app, &first);
    assert_eq!(frame.read_with(cx, |f, cx| f.lit(cx)), tab);

    let pause = IoPause::before();
    cx.update(|w, cx| {
        let shell = frame.read(cx).shell().unwrap().clone();
        shell.update(cx, |s, cx| s.open(second.clone(), w, cx));
    });
    cx.run_until_parked();
    assert!(pause.try_take_started(), "resolve paused");
    pause.release();
    cx.run_until_parked();
    assert!(pause.try_take_started(), "load_note paused");
    cx.update(|_, cx| set_config(config_of(&[&work, &other]), cx));
    drop(pause);
    cx.run_until_parked();

    frame.read_with(cx, |f, cx| {
        assert!(!f.drawer.awaiting_rescope);
        assert_eq!(f.lit(cx), tab);
        assert_eq!(f.drawer.left_on_note.get(&tab), Some(&second));
    });
    let row = runtime::encode_path(&second);
    assert_eq!(selected_on(&frame, &tab, cx), Some(row), "its row revealed");
}
