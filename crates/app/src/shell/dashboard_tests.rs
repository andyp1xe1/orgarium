//! The dashboard: a window shows it, opens a recent note in its place, and Back, Forward, and Home move between them.
use super::frame::{Frame, Shown};
use super::header::Control;
use super::registry::set_recent_file_for_test;
use super::tests::{app, cmd, frame, real};
use gpui::{Entity, SharedString, TestAppContext, VisualTestContext, px, size};
use runtime::CanonicalPath;
use std::fs;
use std::path::{Path, PathBuf};

/// A dashboard window, with the recent notes `notes` lists, newest first, each at its caret.
fn dashboard<'a>(
    app: &'a mut TestAppContext,
    root: &Path,
    notes: &[(&Path, usize)],
) -> (Entity<Frame>, &'a mut VisualTestContext) {
    let file = root.join("recent");
    let lines: String = notes
        .iter()
        .map(|(p, caret)| format!("{caret}\t{}\n", p.display()))
        .collect();
    fs::write(&file, lines).unwrap();
    app.update(|cx| {
        crate::init(cx);
        set_recent_file_for_test(file, cx);
    });
    let (frame, cx) = app.add_window_view(Frame::dashboard);
    cx.simulate_resize(size(px(900.), px(700.)));
    cx.run_until_parked();
    (frame, cx)
}

/// What the window shows: a note's path, or none for the dashboard.
fn shown(cx: &mut VisualTestContext) -> Option<PathBuf> {
    let frame = frame(cx);
    cx.update(|_, cx| {
        let shell = frame.read(cx).shell().cloned();
        shell.map(|s| s.read(cx).path.as_path().to_path_buf())
    })
}

/// The dashboard's rows, by title, and the selected one's id.
fn rows(cx: &mut VisualTestContext) -> (Vec<SharedString>, Option<SharedString>) {
    let frame = frame(cx);
    cx.update(|_, cx| {
        let Shown::Dashboard(d) = &frame.read(cx).shown else {
            panic!("the window shows a note");
        };
        let d = d.read(cx);
        let titles = d.entries.iter().map(|e| e.title.as_str().into()).collect();
        (titles, d.recent.read(cx).selected(cx))
    })
}

fn caret(cx: &mut VisualTestContext) -> usize {
    let frame = frame(cx);
    cx.update(|_, cx| frame.read(cx).shell().unwrap().read(cx).caret(cx))
}

fn enabled(cx: &mut VisualTestContext, control: Control) -> bool {
    let frame = frame(cx);
    cx.update(|_, cx| frame.read(cx).enabled(control))
}

fn two_notes(root: &Path) -> (PathBuf, PathBuf) {
    let (a, b) = (root.join("a.org"), root.join("b.org"));
    fs::write(&a, "#+title: Alpha\n0123456789\n").unwrap();
    fs::write(&b, "#+title: Beta\nbeta text\n").unwrap();
    (a, b)
}

#[test]
fn the_dashboard_lists_the_recent_notes_by_title_and_enter_opens_one_where_it_was_left() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two_notes(&real(&dir));
    let mut app = app();
    let (_, cx) = dashboard(&mut app, &real(&dir), &[(&b, 0), (&a, 18)]);
    assert_eq!(shown(cx), None);
    assert_eq!(rows(cx).0, ["Beta", "Alpha"]);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(shown(cx).as_deref(), Some(a.as_path()));
    assert_eq!(caret(cx), 18);
    assert!(enabled(cx, Control::Back));
}

#[test]
fn back_returns_to_the_dashboard_and_forward_to_the_note_where_it_was_left() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two_notes(&real(&dir));
    let mut app = app();
    let (_, cx) = dashboard(&mut app, &real(&dir), &[(&a, 0), (&b, 0)]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let page = frame(cx).read_with(cx, |f, cx| f.shell().unwrap().read(cx).page.clone());
    page.update(cx, |p, cx| p.set_caret(5, cx));
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Back));
    cx.run_until_parked();
    assert_eq!(shown(cx), None);
    assert!(enabled(cx, Control::Forward));
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Forward));
    cx.run_until_parked();
    assert_eq!(shown(cx).as_deref(), Some(a.as_path()));
    assert_eq!(caret(cx), 5);
}

#[test]
fn home_saves_the_note_first_and_back_returns_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = two_notes(&real(&dir));
    let mut app = app();
    let (shell, cx) = super::tests::open(&mut app, a.clone());
    cx.simulate_keystrokes(&cmd("end"));
    cx.simulate_input("!");
    let at = super::tests::caret(&shell, cx);
    let frame = frame(cx);
    frame.update_in(cx, |f, window, cx| f.go_home(window, cx));
    cx.run_until_parked();
    assert_eq!(shown(cx), None);
    assert!(
        fs::read_to_string(&a).unwrap().ends_with('!'),
        "saved before it left"
    );
    let kept = cx.update(|_, cx| super::registry::recent(cx).caret_of(&a));
    assert_eq!(
        kept,
        Some(at),
        "the recent notes keep the caret it was left at"
    );
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Back));
    cx.run_until_parked();
    assert_eq!(shown(cx).as_deref(), Some(a.as_path()));
    assert_eq!(caret(cx), at);
}

#[test]
fn a_note_open_in_another_window_comes_forward_and_the_dashboard_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two_notes(&real(&dir));
    let mut app = app();
    let (_, cx) = dashboard(&mut app, &real(&dir), &[(&a, 0), (&b, 0)]);
    let ca = CanonicalPath::resolve(&a).unwrap();
    cx.update(|_, cx| crate::open_or_focus(ca, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(shown(cx), None, "the dashboard stays");
    let windows = cx.update(|_, cx| super::tests::note_windows(cx).len());
    assert_eq!(windows, 1, "and no second window opens the note");
}

#[test]
fn a_recent_note_that_is_gone_says_so_and_the_dashboard_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two_notes(&real(&dir));
    let mut app = app();
    let (frame, cx) = dashboard(&mut app, &real(&dir), &[(&a, 0), (&b, 0)]);
    fs::remove_file(&a).unwrap();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(shown(cx), None);
    assert!(
        frame.read_with(cx, |f, _| f.error.is_some()),
        "the failure shows"
    );
}

#[test]
fn showing_the_dashboard_brings_forward_a_window_that_shows_it_or_opens_one() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = two_notes(&real(&dir));
    let mut app = app();
    let (_, cx) = super::tests::open(&mut app, a);
    let count = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.windows().len());
    assert_eq!(count(cx), 1);
    cx.update(|_, cx| super::show_dashboard(cx));
    cx.run_until_parked();
    assert_eq!(
        count(cx),
        2,
        "the note's window shows no dashboard, so one opens"
    );
    cx.update(|_, cx| super::show_dashboard(cx));
    cx.run_until_parked();
    assert_eq!(count(cx), 2, "and then that one comes forward");
}

/// The dashboard's notes as listed: title, notebook, and tags.
fn listed(cx: &mut VisualTestContext) -> Vec<(String, String, Vec<String>)> {
    let frame = frame(cx);
    cx.update(|_, cx| {
        let Shown::Dashboard(d) = &frame.read(cx).shown else {
            panic!("the window shows a note");
        };
        let d = d.read(cx);
        let row =
            |e: &super::dashboard::Entry| (e.title.clone(), e.notebook.clone(), e.tags.clone());
        d.entries.iter().map(row).collect()
    })
}

#[test]
fn each_recent_note_shows_its_notebook_and_tags() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let (work, loose) = (root.join("work"), root.join("loose"));
    fs::create_dir_all(work.join("meetings")).unwrap();
    fs::create_dir_all(&loose).unwrap();
    let (plan, todo) = (work.join("meetings/plan.org"), loose.join("todo.org"));
    fs::write(&plan, "#+title: Plan\n#+filetags: :q1:team:\n").unwrap();
    fs::write(&todo, "#+title: Todo\n").unwrap();
    let mut app = app();
    app.update(|cx| {
        let named = runtime::ListedNotebook {
            name: Some("Work notes".into()),
            ..super::tests::folder(work.clone())
        };
        crate::init(cx);
        super::registry::set_listed(vec![named], cx);
    });
    let (_, cx) = dashboard(&mut app, &root, &[(&plan, 0), (&todo, 0)]);
    let want = [
        ("Plan", "Work notes", vec!["q1", "team"]),
        ("Todo", "", vec![]),
    ];
    let want: Vec<_> = want
        .into_iter()
        .map(|(t, n, g)| {
            (
                t.into(),
                n.into(),
                g.into_iter().map(String::from).collect(),
            )
        })
        .collect();
    assert_eq!(listed(cx), want, "a note in no notebook names none");
}

#[test]
fn a_column_title_sorts_by_it_and_again_the_other_way() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two_notes(&real(&dir));
    let mut app = app();
    let (frame, cx) = dashboard(&mut app, &real(&dir), &[(&a, 0), (&b, 0)]);
    assert_eq!(rows(cx).0, ["Alpha", "Beta"], "newest first: as listed");
    let sort = |cx: &mut VisualTestContext| {
        let column = cx
            .update(|_, cx| ui_kit::Controls::get(cx, "recent-column-0"))
            .unwrap();
        cx.simulate_click(column.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    let _ = frame;
    sort(cx);
    assert_eq!(rows(cx).0, ["Alpha", "Beta"]);
    sort(cx);
    assert_eq!(rows(cx).0, ["Beta", "Alpha"]);
}
