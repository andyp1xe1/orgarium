use super::notebook_commands_tests::{page_on_plan, rescan, with_page};
use super::paste_tests::{COPY, CUT, Frame, held_on, keys_on, put, row_id};
use super::tests::{app, real};
use gpui::VisualTestContext;
use std::fs;
use std::path::Path;
use testkit::under;

struct Cross {
    case: &'static str,
    name: &'static str,
    keys: &'static str,
    answer: Option<&'static str>,
    asked: Option<&'static str>,
    stays: bool,
    lands: bool,
}

const BREAKS: Option<&str> = Some("1 link will break");

const CROSS: [Cross; 6] = [
    Cross {
        case: "a copy no link reaches",
        name: "lone.org",
        keys: COPY,
        answer: None,
        asked: None,
        stays: true,
        lands: true,
    },
    Cross {
        case: "a move no link reaches",
        name: "alone.org",
        keys: CUT,
        answer: None,
        asked: None,
        stays: false,
        lands: true,
    },
    Cross {
        case: "a copy whose link breaks",
        name: "cited.org",
        keys: COPY,
        answer: Some("Copy anyway"),
        asked: BREAKS,
        stays: true,
        lands: true,
    },
    Cross {
        case: "Cancel",
        name: "linked.org",
        keys: CUT,
        answer: Some("Cancel"),
        asked: BREAKS,
        stays: true,
        lands: false,
    },
    Cross {
        case: "a name taken there",
        name: "lone.org",
        keys: COPY,
        answer: Some("Keep both"),
        asked: Some("lone.org is there already"),
        stays: true,
        lands: true,
    },
    Cross {
        case: "Move anyway",
        name: "linked.org",
        keys: CUT,
        answer: Some("Move anyway"),
        asked: BREAKS,
        stays: false,
        lands: true,
    },
];

fn show(frame: &Frame, root: &Path, cx: &mut VisualTestContext) {
    let root = root.to_path_buf();
    cx.update(|window, cx| frame.update(cx, |f, cx| f.show_notebook_page(root, window, cx)));
    cx.run_until_parked();
}

fn track(roots: &[&Path], cx: &mut VisualTestContext) {
    let tabs = roots
        .iter()
        .map(|r| super::tests::folder(r.to_path_buf()))
        .collect();
    cx.update(|_, cx| {
        super::tests::set_config(
            runtime::Config {
                tabs,
                ..Default::default()
            },
            cx,
        )
    });
}

#[test]
fn a_paste_into_another_notebook_asks_only_when_links_break_and_leaves_them_as_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let personal = real(&dir).join("personal");
    fs::create_dir_all(&personal).unwrap();
    let links = "[[file:lone.org]]\n";
    for (name, text) in [
        ("lone.org", ""),
        ("alone.org", ""),
        ("linked.org", links),
        ("cited.org", links),
    ] {
        fs::write(work.join(name), text).unwrap();
    }
    rescan(&frame, cx);
    track(&[&work, &personal], cx);
    show(&frame, &personal, cx);
    let inbox = with_page(&frame, cx, |p, _| p.inbox.clone());
    for row in CROSS {
        show(&frame, &work, cx);
        keys_on(&frame, Some(&row_id(&work, row.name)), row.keys, cx);
        show(&frame, &personal, cx);
        let asked = put(&frame, None, None, row.answer, cx).map(|(m, _)| m);
        assert_eq!(asked.as_deref(), row.asked, "{}", row.case);
        assert_eq!(
            work.join(row.name).exists(),
            row.stays,
            "{}: the one held",
            row.case
        );
        assert_eq!(
            inbox.join(row.name).exists(),
            row.lands,
            "{}: the other notebook",
            row.case
        );
    }
    assert!(
        inbox.join("lone 2.org").exists(),
        "Keep both in the other notebook"
    );
    for name in ["linked.org", "cited.org"] {
        let text = fs::read_to_string(inbox.join(name)).unwrap();
        assert_eq!(text, links, "{name}: its links are left as written");
    }
    show(&frame, &work, cx);
    keys_on(&frame, Some(&row_id(&work, "lone.org")), COPY, cx);
    show(&frame, &personal, cx);
    let mine = row_id(&inbox, "lone.org");
    assert!(held_on(&frame, &mine, cx), "held");
    track(&[&personal], cx);
    assert!(
        !held_on(&frame, &mine, cx),
        "and let go when its notebook's tab is removed"
    );
}

fn press_drag(
    cx: &mut VisualTestContext,
    row: &str,
    onto: &str,
) -> (gpui::Point<gpui::Pixels>, gpui::MouseButton) {
    let at = |cx: &mut VisualTestContext, name: &str| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let drawn = cx.update(|_, cx| ui_kit::Controls::get(cx, name));
        drawn
            .unwrap_or_else(|| panic!("{name} is not drawn"))
            .center()
    };
    let (from, to) = (at(cx, &format!("row-{row}")), at(cx, onto));
    let (left, none) = (gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_down(from, left, none);
    cx.simulate_mouse_move(from + gpui::point(gpui::px(0.), gpui::px(6.)), left, none);
    cx.simulate_mouse_move(to, left, none);
    cx.run_until_parked();
    (to, left)
}

pub(super) fn drag_onto(cx: &mut VisualTestContext, row: &str, onto: &str) {
    let (to, left) = press_drag(cx, row, onto);
    cx.simulate_mouse_up(to, left, gpui::Modifiers::none());
    cx.run_until_parked();
}

#[test]
fn a_row_dropped_on_another_notebook_s_tab_goes_to_its_root_and_held_there_opens_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let personal = real(&dir).join("personal");
    fs::create_dir_all(personal.join("trips")).unwrap();
    for (name, text) in [("alone.org", ""), ("linked.org", "[[file:release.org]]\n")] {
        fs::write(work.join(name), text).unwrap();
    }
    rescan(&frame, cx);
    track(&[&work, &personal], cx);
    show(&frame, &work, cx);
    let tab = format!("tab-{}", runtime::encode_path(&personal));
    drag_onto(cx, &row_id(&work, "alone.org"), "tab-home");
    assert!(work.join("alone.org").exists(), "Home takes no drop");
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    drag_onto(cx, &row_id(&work, "meetings/plan.org"), "body");
    let plan = under(&work, "meetings/plan.org");
    assert!(plan.exists(), "a list takes nothing of its own");
    drag_onto(cx, &row_id(&work, "alone.org"), &tab);
    assert!(personal.join("alone.org").exists() && !work.join("alone.org").exists());
    drag_onto(cx, &row_id(&work, "linked.org"), &tab);
    let asked = cx.pending_prompt().map(|(m, _)| m);
    assert_eq!(asked, BREAKS.map(String::from), "as a paste asks");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(work.join("linked.org").exists() && !personal.join("linked.org").exists());

    super::notebook_tree_tests::tree(&frame, cx);
    let (_, left) = press_drag(cx, &row_id(&work, "linked.org"), &tab);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(700));
    cx.run_until_parked();
    let page = with_page(&frame, cx, |p, _| p.root.clone());
    assert_eq!(
        page, personal,
        "held over its tab, the notebook's page shows"
    );
    super::notebook_tree_tests::tree(&frame, cx);
    let trips = cx
        .update(|_, cx| ui_kit::Controls::get(cx, "row-folder:trips"))
        .unwrap();
    let none = gpui::Modifiers::none();
    cx.simulate_mouse_move(trips.center(), left, none);
    cx.simulate_mouse_up(trips.center(), left, none);
    cx.run_until_parked();
    cx.simulate_prompt_answer("Move anyway");
    cx.run_until_parked();
    assert!(
        under(&personal, "trips/linked.org").exists(),
        "into a folder there"
    );
}

#[test]
fn a_row_moved_out_of_a_notebook_still_being_read_waits_for_the_read_to_count_its_links() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    let personal = real(&dir).join("personal");
    fs::create_dir_all(&personal).unwrap();
    fs::write(work.join("alone.org"), "").unwrap();
    rescan(&frame, cx);
    track(&[&work, &personal], cx);
    show(&frame, &work, cx);
    fs::write(work.join("late.org"), "[[file:alone.org]]\n").unwrap();

    let pause = runtime::test_support::IoPause::before();
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let rescan = runtime::WatchEvent::Rescan;
    notebook.update(cx, |nb, cx| nb.dispatch_watch_event(&rescan, cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "the walk paused");
    pause.release();
    cx.run_until_parked();
    assert!(
        pause.try_take_started(),
        "the read of the note found paused"
    );
    let tab = format!("tab-{}", runtime::encode_path(&personal));
    drag_onto(cx, &row_id(&work, "alone.org"), &tab);
    assert!(cx.pending_prompt().is_none() && work.join("alone.org").exists());
    assert!(
        pause.try_take_started(),
        "the tab's notebook, opened, walks"
    );

    pause.disarm();
    pause.release();
    cx.run_until_parked();
    assert!(cx.pending_prompt().is_none(), "it waits for both notebooks");
    pause.release();
    cx.run_until_parked();
    let asked = cx.pending_prompt().map(|(m, _)| m);
    assert_eq!(
        asked,
        BREAKS.map(String::from),
        "the note read late links to it"
    );
}

#[test]
fn a_note_moved_while_its_notebook_is_read_rewrites_the_links_in_notes_not_read_yet() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    fs::write(work.join("alone.org"), "").unwrap();
    rescan(&frame, cx);
    super::notebook_tree_tests::tree(&frame, cx);
    let late = work.join("late.org");
    fs::write(&late, "[[file:alone.org]]\n").unwrap();

    let pause = runtime::test_support::IoPause::before();
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let rescan = runtime::WatchEvent::Rescan;
    notebook.update(cx, |nb, cx| nb.dispatch_watch_event(&rescan, cx));
    cx.run_until_parked();
    assert!(pause.try_take_started(), "the walk paused");
    pause.release();
    cx.run_until_parked();
    assert!(
        pause.try_take_started(),
        "the read of the note found paused"
    );
    pause.disarm();
    drag_onto(cx, &row_id(&work, "alone.org"), "row-folder:meetings");
    pause.release();
    cx.run_until_parked();
    assert!(under(&work, "meetings/alone.org").exists());
    let text = fs::read_to_string(&late).unwrap();
    assert_eq!(text, "[[file:meetings/alone.org]]\n");
}
