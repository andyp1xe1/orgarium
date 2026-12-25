use super::frame::{Frame, Shown};
use super::header::Control;
use super::registry::set_recent_file_for_test;
use super::report_tests::alerted;
use super::tests::{app, cmd, frame, real};
use gpui::{Entity, SharedString, TestAppContext, VisualTestContext, px, size};
use runtime::CanonicalPath;
use std::fs;
use std::path::{Path, PathBuf};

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

fn shown(cx: &mut VisualTestContext) -> Option<PathBuf> {
    let frame = frame(cx);
    cx.update(|_, cx| {
        let shell = frame.read(cx).shell().cloned();
        shell.map(|s| s.read(cx).path.as_path().to_path_buf())
    })
}

fn rows(cx: &mut VisualTestContext) -> (Vec<SharedString>, Option<SharedString>) {
    let frame = frame(cx);
    cx.update(|_, cx| {
        let Shown::Dashboard(d) = &frame.read(cx).shown else {
            panic!("the window shows a note");
        };
        let d = d.read(cx);
        let titles = d.shown().map(|e| e.name().into()).collect();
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
fn the_dashboard_lists_the_recent_notes_and_opens_one_where_it_was_left_and_back_returns_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = two_notes(&real(&dir));
    let mut app = app();
    let (_, cx) = dashboard(&mut app, &real(&dir), &[(&b, 0), (&a, 18)]);
    assert_eq!(shown(cx), None);
    assert_eq!(rows(cx).0, ["Beta", "Alpha"], "newest first");
    assert_eq!(selected_row(cx), None, "none is selected until asked");
    cx.simulate_keystrokes("down");
    let first = selected_row(cx);
    assert_eq!(first.as_deref(), Some("Beta"), "Down starts at the first");
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(shown(cx).as_deref(), Some(a.as_path()));
    assert_eq!(caret(cx), 18);
    assert!(enabled(cx, Control::Back));

    let page = frame(cx).read_with(cx, |f, cx| f.shell().unwrap().read(cx).page.clone());
    page.update(cx, |p, cx| p.set_caret(5, cx));
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Back));
    cx.run_until_parked();
    assert_eq!(shown(cx), None, "Back returns to the dashboard");
    assert!(enabled(cx, Control::Forward));
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Forward));
    cx.run_until_parked();
    assert_eq!(shown(cx).as_deref(), Some(a.as_path()));
    assert_eq!(caret(cx), 5, "and Forward to the note where it was left");
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Back));
    cx.run_until_parked();
    for order in [["Alpha", "Beta"], ["Beta", "Alpha"]] {
        let column = cx.update(|_, cx| ui_kit::Controls::get(cx, "recent-column-0"));
        cx.simulate_click(column.unwrap().center(), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(
            rows(cx).0,
            order,
            "a column title sorts by it, then the other way"
        );
    }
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
    cx.cx.update(|cx| crate::open_or_focus(ca, cx));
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
    let (_, cx) = dashboard(&mut app, &real(&dir), &[(&a, 0), (&b, 0)]);
    fs::remove_file(&a).unwrap();
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(shown(cx), None);
    assert!(alerted(cx).is_some(), "the failure shows");
}

#[test]
fn showing_the_dashboard_brings_forward_a_window_that_shows_it_or_opens_one() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = two_notes(&real(&dir));
    let mut app = app();
    let (_, cx) = super::tests::open(&mut app, a);
    let count = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.windows().len());
    assert_eq!(count(cx), 1);
    cx.cx.update(super::show_dashboard);
    cx.run_until_parked();
    assert_eq!(
        count(cx),
        2,
        "the note's window shows no dashboard, so one opens"
    );
    cx.cx.update(super::show_dashboard);
    cx.run_until_parked();
    assert_eq!(count(cx), 2, "and then that one comes forward");
}

fn selected_row(cx: &mut VisualTestContext) -> Option<String> {
    let frame = frame(cx);
    cx.update(|_, cx| {
        let Shown::Dashboard(d) = &frame.read(cx).shown else {
            return None;
        };
        let d = d.read(cx);
        let id = d.recent.read(cx).selected(cx)?;
        let path = runtime::decode_path(&id)?;
        d.shown().find(|e| e.path == path).map(|e| e.name())
    })
}

#[test]
fn home_shows_the_twelve_latest_names_a_loose_note_s_folder_and_keeps_its_order_between_visits() {
    let dir = tempfile::tempdir().unwrap();
    let loose = real(&dir).join("loose");
    fs::create_dir_all(&loose).unwrap();
    let paths: Vec<PathBuf> = (0..15)
        .map(|i| {
            let path = loose.join(format!("n{:02}.org", 14 - i));
            fs::write(&path, format!("#+title: Note {i:02}\n")).unwrap();
            path
        })
        .collect();
    let notes: Vec<(&Path, usize)> = paths.iter().map(|p| (p.as_path(), 0)).collect();
    let mut app = app();
    let (_, cx) = dashboard(&mut app, &real(&dir), &notes);
    let newest: Vec<String> = (0..12).map(|i| format!("Note {i:02}")).collect();
    assert_eq!(rows(cx).0, newest, "the twelve newest");
    let at = frame(cx);
    let (first, place) = cx.update(|_, cx| {
        let Shown::Dashboard(d) = &at.read(cx).shown else {
            panic!("the window shows a note");
        };
        let first = d.read(cx).shown().next().unwrap().notebook.clone();
        (d.entity_id(), first)
    });
    let folder = super::shown::folder(&loose, notebook::home_dir().as_deref());
    assert_eq!(
        place, folder,
        "a note outside every notebook names its folder"
    );

    let column = cx.update(|_, cx| ui_kit::Controls::get(cx, "recent-column-0"));
    cx.simulate_click(column.unwrap().center(), gpui::Modifiers::none());
    cx.simulate_click(column.unwrap().center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let sorted = rows(cx).0;
    assert_eq!(
        sorted.first().map(|s| s.as_ref()),
        Some("Note 11"),
        "by title, reversed"
    );
    cx.update(|window, cx| {
        if let Shown::Dashboard(d) = &at.read(cx).shown {
            super::dashboard::Dashboard::focus(&d.clone(), window, cx);
        }
    });
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert!(shown(cx).is_some());
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Back));
    cx.run_until_parked();
    let again = cx.update(|_, cx| match &at.read(cx).shown {
        Shown::Dashboard(d) => d.entity_id(),
        _ => panic!("Back returns to Home"),
    });
    assert_eq!(again, first, "one Home for the window");
    assert_eq!(
        rows(cx).0,
        sorted,
        "its order holds, sorted by what it reads, not by file names"
    );

    let home = |cx: &mut VisualTestContext| {
        let home = at.read_with(cx, |f, _| match &f.shown {
            Shown::Dashboard(d) => Some(d.clone()),
            _ => None,
        });
        home.expect("the window shows Home")
    };
    let row = |path: &Path| format!("recent-row-{}", runtime::encode_path(path));
    let one = cx.update(|_, cx| ui_kit::Controls::get(cx, &row(&paths[0])));
    cx.simulate_click(one.unwrap().center(), gpui::Modifiers::none());
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    let menu_open = |cx: &mut VisualTestContext| home(cx).read_with(cx, |d, _| d.menu.is_some());
    assert!(menu_open(cx), "a row's menu");
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Forward));
    cx.run_until_parked();
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Back));
    cx.run_until_parked();
    assert!(!menu_open(cx), "a visit leaves no menu open from the last");

    let gone = runtime::encode_path(&paths[0]).into();
    let list = home(cx).read_with(cx, |d, _| d.recent.clone());
    list.update(cx, |_, cx| cx.emit(ui_kit::ListEvent::Remove(gone)));
    cx.run_until_parked();
    let left: Vec<PathBuf> =
        home(cx).read_with(cx, |d, _| d.shown().map(|e| e.path.clone()).collect());
    assert_eq!(
        left.len(),
        12,
        "the next note takes the place of one removed"
    );
    assert!(!left.contains(&paths[0]), "and the one removed is gone");
}

#[test]
fn a_window_that_starts_on_a_note_keeps_one_home_too() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = two_notes(&real(&dir));
    let mut app = app();
    let (_, cx) = super::tests::open(&mut app, a.clone());
    let at = frame(cx);
    let home = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            at.update(cx, |f, cx| {
                f.show_page(runtime::spine::Key::Home, window, cx)
            })
        });
        cx.run_until_parked();
        at.read_with(cx, |f, _| match &f.shown {
            Shown::Dashboard(d) => d.entity_id(),
            _ => panic!("the window shows Home"),
        })
    };
    let first = home(cx);
    cx.simulate_keystrokes(super::tests::step_key(super::history::Step::Back));
    cx.run_until_parked();
    assert_eq!(shown(cx).as_deref(), Some(a.as_path()));
    assert_eq!(home(cx), first, "the Home made on the first visit");
}

#[test]
fn a_column_picked_while_home_reads_its_notes_sorts_by_what_it_reads() {
    let dir = tempfile::tempdir().unwrap();
    let loose = real(&dir).join("loose");
    fs::create_dir_all(&loose).unwrap();
    let paths: Vec<PathBuf> = (0..4)
        .map(|i| {
            let path = loose.join(format!("n{}.org", 3 - i));
            fs::write(&path, format!("#+title: Note {i}\n")).unwrap();
            path
        })
        .collect();
    let notes: Vec<(&Path, usize)> = paths.iter().map(|p| (p.as_path(), 0)).collect();
    let mut app = app();
    let pause = runtime::test_support::IoPause::before();
    let (_, cx) = dashboard(&mut app, &real(&dir), &notes);
    let at = frame(cx);
    let home = at.read_with(cx, |f, _| match &f.shown {
        Shown::Dashboard(d) => d.clone(),
        _ => panic!("the window shows Home"),
    });
    assert!(pause.try_take_started(), "the read of the notes paused");
    let drawn = |cx: &mut VisualTestContext| -> Vec<PathBuf> {
        home.read_with(cx, |d, _| d.shown().map(|e| e.path.clone()).collect())
    };
    let column = cx.update(|_, cx| ui_kit::Controls::get(cx, "recent-column-0"));
    cx.simulate_click(column.unwrap().center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        drawn(cx),
        paths,
        "a sort picked while Home reads waits for the read"
    );
    let sorted = |cx: &mut VisualTestContext| home.read_with(cx, |d, _| d.sort);
    assert_eq!(sorted(cx), None, "nor marks the column sorted yet");
    home.update(cx, |d, cx| d.fit(600., cx));
    cx.run_until_parked();
    assert_eq!(drawn(cx), paths, "and a resize moves no row");
    assert_eq!(sorted(cx), None);
    let gone = runtime::encode_path(&paths[1]).into();
    let list = home.read_with(cx, |d, _| d.recent.clone());
    list.update(cx, |_, cx| cx.emit(ui_kit::ListEvent::Remove(gone)));
    cx.run_until_parked();
    assert_eq!(
        drawn(cx),
        [&paths[0], &paths[2], &paths[3]].map(PathBuf::clone),
        "a row removed while Home reads leaves at once, and the rest stay"
    );
    drop(pause);
    cx.run_until_parked();
    assert_eq!(rows(cx).0, ["Note 0", "Note 2", "Note 3"]);
}
