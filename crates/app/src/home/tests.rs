//! The launch screen: what it lists, and each way it opens or starts a note.
use super::{Home, untitled_in};
use crate::shell::Shell;
use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use std::fs;
use std::path::{Path, PathBuf};
use ui_kit::Controls;

/// A test app whose config and recent list live in `dir`, with the launch screen open.
fn launch(dir: &Path, listed: Vec<PathBuf>) -> (TestAppContext, WindowHandle<Home>) {
    launch_with(dir, listed, Vec::new())
}

/// [`launch`], with `recent` as the notes opened lately.
fn launch_with(
    dir: &Path,
    listed: Vec<PathBuf>,
    recent: Vec<runtime::RecentNote>,
) -> (TestAppContext, WindowHandle<Home>) {
    let app = crate::shell::test_app();
    let config = runtime::ConfigFile {
        path: dir.join("config/config.toml"),
        home: None,
    };
    app.update(|cx| {
        crate::init(cx);
        crate::shell::set_listed(listed, cx);
        crate::shell::set_config(Some(config), cx);
        crate::shell::set_recent(recent, cx);
        super::show(cx);
    });
    app.run_until_parked();
    let home = app.update(|cx| cx.windows().into_iter().find_map(|w| w.downcast::<Home>()));
    (app, home.expect("the launch screen is open"))
}

fn press(app: &TestAppContext, home: WindowHandle<Home>, name: &str) {
    let mut cx = VisualTestContext::from_window(home.into(), app);
    cx.run_until_parked();
    let at = cx
        .update(|_, cx| Controls::get(cx, name))
        .expect(name)
        .center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

/// The notes open in windows, and whether the launch screen is still open.
fn windows(app: &TestAppContext) -> (Vec<PathBuf>, bool) {
    app.run_until_parked();
    app.update(|cx| {
        // What each window shows now: a dashboard window becomes a note window in place.
        let roots: Vec<gpui::AnyView> = (cx.windows().into_iter())
            .filter_map(|w| w.update(cx, |root, _, _| root).ok())
            .collect();
        let shells = roots
            .iter()
            .filter_map(|r| r.clone().downcast::<Shell>().ok());
        let notes = shells
            .map(|s| s.read(cx).path.as_path().to_path_buf())
            .collect();
        let home = roots.iter().any(|r| r.clone().downcast::<Home>().is_ok());
        (notes, home)
    })
}

fn real(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().canonicalize().unwrap()
}

#[test]
fn untitled_names_count_up_and_leave_existing_notes_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    fs::write(root.join("untitled.org"), "kept").unwrap();
    assert_eq!(untitled_in(&root).unwrap(), root.join("untitled-2.org"));
    assert_eq!(untitled_in(&root).unwrap(), root.join("untitled-3.org"));
    assert_eq!(
        fs::read_to_string(root.join("untitled.org")).unwrap(),
        "kept"
    );
}

#[test]
fn a_recent_note_opens_and_the_screen_closes_and_gone_notes_are_not_listed() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (a, gone) = (root.join("a.org"), root.join("gone.org"));
    fs::write(&a, "* A\n").unwrap();
    fs::write(&gone, "").unwrap();
    let note = |p: &PathBuf| runtime::RecentNote {
        path: runtime::CanonicalPath::resolve(p).unwrap(),
        caret: 0,
    };
    let recent = vec![note(&gone), note(&a)];
    fs::remove_file(&gone).unwrap();
    let (app, home) = launch_with(&root, Vec::new(), recent);
    let listed = app
        .update(|cx| home.read_with(cx, |h, _| h.recent.clone()))
        .unwrap();
    assert_eq!(listed, std::slice::from_ref(&a));
    press(&app, home, "recent-0");
    assert_eq!(windows(&app), (vec![a.clone()], false));
    let count = app.update(|cx| cx.windows().len());
    assert_eq!(
        count, 1,
        "the dashboard's window became the note's, in place"
    );
    let first = app.update(|cx| crate::shell::recent_notes(cx)[0].path.clone());
    assert_eq!(first.as_path(), a, "opening puts it first");
}

#[test]
fn the_plus_by_a_notebook_starts_a_note_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let notes = real(&dir).join("notes");
    fs::create_dir(&notes).unwrap();
    let (app, home) = launch(&real(&dir), vec![notes.clone()]);
    press(&app, home, "new-in-0");
    let made = notes.join("untitled.org");
    assert!(made.is_file());
    assert_eq!(windows(&app), (vec![made], false));
}

#[test]
fn new_note_asks_for_a_folder_and_starts_the_note_there() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (app, home) = launch(&root, Vec::new());
    press(&app, home, "new-note");
    let chosen = root.clone();
    app.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files);
        Some(vec![chosen])
    });
    assert_eq!(windows(&app), (vec![root.join("untitled.org")], false));
}

#[test]
fn open_file_opens_every_chosen_note() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (a, b) = (root.join("a.org"), root.join("b.org"));
    fs::write(&a, "a\n").unwrap();
    fs::write(&b, "b\n").unwrap();
    let (app, home) = launch(&root, Vec::new());
    press(&app, home, "open-file");
    let chosen = vec![a.clone(), b.clone()];
    app.simulate_path_prompt_response(|options| {
        assert!(options.files && options.multiple);
        Some(chosen)
    });
    let (mut open, home_open) = windows(&app);
    open.sort();
    assert_eq!((open, home_open), (vec![a, b], false));
}

#[test]
fn open_folder_lists_it_in_the_config_and_on_the_screen() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let notes = root.join("notes");
    fs::create_dir(&notes).unwrap();
    let (app, home) = launch(&root, Vec::new());
    press(&app, home, "open-folder");
    let chosen = notes.clone();
    app.simulate_path_prompt_response(|_| Some(vec![chosen]));
    app.run_until_parked();
    let config = runtime::ConfigFile {
        path: root.join("config/config.toml"),
        home: None,
    };
    let listed: Vec<_> = config
        .load()
        .unwrap()
        .notebooks
        .into_iter()
        .map(|n| n.path)
        .collect();
    assert_eq!(listed, std::slice::from_ref(&notes));
    let shown = app
        .update(|cx| home.read_with(cx, |h, _| h.notebooks.clone()))
        .unwrap();
    assert_eq!(shown, [notes]);
    assert_eq!(
        windows(&app),
        (Vec::new(), true),
        "the screen stays to start a note"
    );
}

#[test]
fn a_cancelled_prompt_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (app, home) = launch(&real(&dir), Vec::new());
    press(&app, home, "new-note");
    app.simulate_path_prompt_response(|_| None);
    assert_eq!(windows(&app), (Vec::new(), true));
    assert!(!real(&dir).join("untitled.org").exists());
}

#[test]
fn showing_it_again_brings_the_same_window_forward() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _) = launch(&real(&dir), Vec::new());
    app.update(super::show);
    let count = app.update(|cx| {
        cx.windows()
            .into_iter()
            .filter(|w| w.downcast::<Home>().is_some())
            .count()
    });
    assert_eq!(count, 1);
}

#[test]
fn the_x_by_a_notebook_asks_first_and_unlists_it_only_on_remove() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let notes = root.join("notes");
    fs::create_dir(&notes).unwrap();
    fs::write(notes.join("kept.org"), "* Kept\n").unwrap();
    let config = runtime::ConfigFile {
        path: root.join("config/config.toml"),
        home: None,
    };
    config.add_notebook(&notes).unwrap();
    let (app, home) = launch(&root, vec![notes.clone()]);
    let listed = |app: &TestAppContext| {
        let shown = app
            .update(|cx| home.read_with(cx, |h, _| h.notebooks.clone()))
            .unwrap();
        let saved: Vec<_> = config
            .load()
            .unwrap()
            .notebooks
            .into_iter()
            .map(|n| n.path)
            .collect();
        (shown, saved)
    };
    let cx = VisualTestContext::from_window(home.into(), &app);
    press(&app, home, "remove-0");
    assert!(cx.has_pending_prompt(), "it asks before it removes");
    cx.simulate_prompt_answer("Cancel");
    app.run_until_parked();
    assert_eq!(listed(&app), (vec![notes.clone()], vec![notes.clone()]));
    press(&app, home, "remove-0");
    cx.simulate_prompt_answer("Remove");
    app.run_until_parked();
    assert_eq!(listed(&app), (Vec::new(), Vec::new()));
    assert!(
        notes.join("kept.org").is_file(),
        "the notes stay where they are"
    );
}

#[cfg(unix)]
#[test]
fn a_notebook_listed_through_a_link_is_unlisted_too() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let notes = root.join("notes");
    fs::create_dir(&notes).unwrap();
    std::os::unix::fs::symlink(&notes, root.join("link")).unwrap();
    let config = runtime::ConfigFile {
        path: root.join("config/config.toml"),
        home: None,
    };
    config.add_notebook(&root.join("link")).unwrap();
    super::unlist(&config, &notes).unwrap();
    assert!(config.load().unwrap().notebooks.is_empty());
}
