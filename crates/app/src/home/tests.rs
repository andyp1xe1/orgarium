//! The launch screen: what it lists, and each way it opens or starts a note.
use super::Home;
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
fn a_typed_name_is_the_file_name_and_the_title() {
    use super::naming::file_name;
    let named = |f: &str, t: &str| Ok(Some((f.to_owned(), t.to_owned())));
    assert_eq!(
        file_name("Meeting notes"),
        named("Meeting notes.org", "Meeting notes")
    );
    assert_eq!(file_name("  Trip.org "), named("Trip.org", "Trip"));
    assert_eq!(file_name(""), Ok(None));
    assert_eq!(file_name(" .org"), Ok(None));
    assert!(file_name("a/b").is_err());
    assert!(file_name("a\\b").is_err());
    assert!(
        file_name(".hidden").is_err(),
        "a dot first would hide it from the notebook"
    );
}

/// Type `name` into the focused field and press Enter.
fn name_it(app: &TestAppContext, home: WindowHandle<Home>, name: &str) {
    let mut cx = VisualTestContext::from_window(home.into(), app);
    cx.simulate_input(name);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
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
        .update(|cx| {
            home.read_with(cx, |h, _| {
                h.recent.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>()
            })
        })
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
fn the_plus_by_a_notebook_asks_for_a_name_and_starts_the_note_by_it() {
    let dir = tempfile::tempdir().unwrap();
    let notes = real(&dir).join("notes");
    fs::create_dir(&notes).unwrap();
    let (app, home) = launch(&real(&dir), vec![notes.clone()]);
    press(&app, home, "new-in-0");
    assert_eq!(
        windows(&app),
        (Vec::new(), true),
        "it asks for the name first"
    );
    name_it(&app, home, "Trip plan");
    let made = notes.join("Trip plan.org");
    assert_eq!(fs::read_to_string(&made).unwrap(), "#+title: Trip plan\n");
    assert_eq!(windows(&app), (vec![made], false));
}

#[test]
fn new_note_asks_for_a_folder_then_a_name() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (app, home) = launch(&root, Vec::new());
    press(&app, home, "new-note");
    let chosen = root.clone();
    app.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files);
        Some(vec![chosen])
    });
    app.run_until_parked();
    name_it(&app, home, "Ideas");
    assert_eq!(windows(&app), (vec![root.join("Ideas.org")], false));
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

/// Notes in `dir`, each changed `hours` ago: old, new, and one in a subfolder.
fn dated_notes(dir: &Path) -> [PathBuf; 3] {
    let note = |rel: &str, text: &str, hours: u64| {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at)
            .unwrap();
        path
    };
    [
        note("old.org", "#+title: Old one\n", 72),
        note("new.org", "* New one\n", 1),
        note("sub/deep.org", "#+title: Deep\n", 48),
    ]
}

fn page(app: &TestAppContext, home: WindowHandle<Home>) -> Vec<(String, String)> {
    app.run_until_parked();
    app.update(|cx| {
        home.read_with(cx, |h, cx| {
            let page = h.notebook.as_ref().expect("a notebook's page shows");
            let filter = page.filter.read(cx).value().to_string();
            (page.entries.iter())
                .filter(|e| super::notebook::matches(&e.title, &filter))
                .map(|e| (e.title.clone(), e.place.clone()))
                .collect()
        })
        .unwrap()
    })
}

#[test]
fn a_notebooks_page_lists_its_notes_newest_first_and_the_filter_narrows_them() {
    let dir = tempfile::tempdir().unwrap();
    let notes = real(&dir).join("notes");
    let [_, new, _] = dated_notes(&notes);
    let (app, home) = launch(&real(&dir), vec![notes.clone()]);
    press(&app, home, "notebook-0");
    let titles = |rows: Vec<(String, String)>| rows.into_iter().map(|(t, _)| t).collect::<Vec<_>>();
    assert_eq!(titles(page(&app, home)), ["New one", "Deep", "Old one"]);
    assert!(
        page(&app, home).contains(&("Deep".into(), "sub".into())),
        "the subfolder is shown"
    );

    let mut cx = VisualTestContext::from_window(home.into(), &app);
    cx.simulate_input("ONE");
    assert_eq!(
        titles(page(&app, home)),
        ["New one", "Old one"],
        "case does not matter"
    );
    press(&app, home, "note-0");
    assert_eq!(
        windows(&app),
        (vec![new], false),
        "the window becomes the note's"
    );
}

#[test]
fn back_leaves_a_notebooks_page_for_the_dashboard() {
    let dir = tempfile::tempdir().unwrap();
    let notes = real(&dir).join("notes");
    dated_notes(&notes);
    let (app, home) = launch(&real(&dir), vec![notes]);
    press(&app, home, "notebook-0");
    let shown =
        |app: &TestAppContext| app.update(|cx| home.read_with(cx, |h, _| h.in_notebook()).unwrap());
    assert!(shown(&app));
    press(&app, home, "back");
    assert!(!shown(&app), "back on the dashboard");
}

#[test]
fn escape_makes_no_note() {
    let dir = tempfile::tempdir().unwrap();
    let notes = real(&dir).join("notes");
    fs::create_dir(&notes).unwrap();
    let (app, home) = launch(&real(&dir), vec![notes.clone()]);
    press(&app, home, "new-in-0");
    let mut cx = VisualTestContext::from_window(home.into(), &app);
    cx.simulate_input("Draft");
    cx.simulate_keystrokes("escape");
    app.run_until_parked();
    let asking = app.update(|cx| home.read_with(cx, |h, _| h.naming.is_some()).unwrap());
    assert!(!asking, "the field is gone");
    assert_eq!(
        fs::read_dir(&notes).unwrap().count(),
        0,
        "and no note was made"
    );
}

#[test]
fn a_taken_name_leaves_the_note_alone_and_enter_then_opens_it() {
    let dir = tempfile::tempdir().unwrap();
    let notes = real(&dir).join("notes");
    fs::create_dir(&notes).unwrap();
    let kept = notes.join("Plan.org");
    fs::write(&kept, "* Kept\n").unwrap();
    let (app, home) = launch(&real(&dir), vec![notes.clone()]);
    press(&app, home, "new-in-0");
    name_it(&app, home, "Plan");
    let problem = app.update(|cx| {
        home.read_with(cx, |h, _| h.naming.as_ref().and_then(|n| n.problem.clone()))
            .unwrap()
    });
    assert!(problem.is_some_and(|p| p.contains("already there")));
    assert_eq!(fs::read_to_string(&kept).unwrap(), "* Kept\n");
    let mut cx = VisualTestContext::from_window(home.into(), &app);
    cx.simulate_keystrokes("enter");
    assert_eq!(windows(&app), (vec![kept], false));
}
