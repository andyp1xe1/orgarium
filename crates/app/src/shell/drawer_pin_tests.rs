use super::drawer_drag::Zone;
use super::drawer_preview_tests::rest_on_tab;
use super::drawer_tests::{
    away, click, drawer, key, on_spine, page_of, plan, rest, root_of, showing, tab,
};
use super::frame::{Frame, Shown};
use super::history::Step;
use super::notebook_page_tests::drawn;
use super::tests::{app, frame, real, step_key};
use gpui::{Modifiers, Pixels, Point, VisualTestContext, px};
use runtime::spine::Key;
use std::cmp::Ordering;
use std::path::PathBuf;
use testkit::under;
use ui_kit::Controls;

pub(super) fn drag_to(cx: &mut VisualTestContext, x: f32) {
    let frame = frame(cx);
    cx.update(|window, cx| frame.update(cx, |f, cx| f.drag_edge(px(x), window, cx)));
    cx.run_until_parked();
}

pub(super) fn let_go(cx: &mut VisualTestContext) {
    let frame = frame(cx);
    cx.update(|window, cx| frame.update(cx, |f, cx| f.let_edge(window, cx)));
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(500));
    cx.run_until_parked();
}

fn grip_by_mouse(cx: &mut VisualTestContext, y: Pixels, by: Point<Pixels>) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let grip = cx.update(|_, cx| Controls::get(cx, "drawer-grip")).unwrap();
    let from = gpui::point(grip.center().x, y);
    let (left, none) = (gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_down(from, left, none);
    cx.simulate_mouse_move(from + by / 2., left, none);
    cx.simulate_mouse_move(from + by, left, none);
    cx.simulate_mouse_up(from + by, left, none);
    cx.run_until_parked();
}

fn note(cx: &mut VisualTestContext) -> Option<PathBuf> {
    frame(cx).read_with(cx, |f: &Frame, cx| {
        Some(f.shell()?.read(cx).path.as_path().to_path_buf())
    })
}

fn recent(cx: &mut VisualTestContext) -> Vec<PathBuf> {
    cx.update(|_, cx| super::registry::recent(cx).0.into_iter().map(|n| n.path))
        .collect()
}

fn open_row(cx: &mut VisualTestContext, list: &str, path: &std::path::Path) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let row = format!("{list}row-{}", runtime::encode_path(path));
    let at = cx.update(|_, cx| Controls::get(cx, &row)).unwrap();
    cx.simulate_click(at.center(), Modifiers::none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

fn pinned(cx: &mut VisualTestContext) -> bool {
    frame(cx).read_with(cx, |f: &Frame, _| f.drawer.pinned)
}

fn zone(cx: &mut VisualTestContext) -> Option<super::drawer_drag::Zone> {
    frame(cx).read_with(cx, |f: &Frame, _| f.drawer.drag.and_then(|d| d.zone))
}

#[test]
fn the_drawer_s_edge_dragged_holds_it_and_far_enough_unpins_it_or_opens_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, _, cx) = plan(&mut app, &real(&dir));
    on_spine(cx);
    drag_to(cx, 400.);
    away(cx);
    assert_eq!(drawer(cx), (true, false), "the drag holds it");
    let_go(cx);
    assert_eq!(drawer(cx), (false, false), "let go away from it, it goes");

    on_spine(cx);
    drag_to(cx, 440.);
    assert_eq!(zone(cx), None);
    let_go(cx);
    assert!(drawn(cx, "drawer-column-0"), "wider, it shows the time");
    let width = frame(cx).read_with(cx, |f: &Frame, _| f.drawer.float_width);
    on_spine(cx);
    drag_to(cx, 60.);
    assert_eq!(zone(cx), None, "floating, nothing toward the spine");
    drag_to(cx, 700.);
    assert_eq!(zone(cx), Some(Zone::Page), "past the page's room");
    let_go(cx);
    assert_eq!(page_of(cx).as_deref(), Some("work"));
    let kept = frame(cx).read_with(cx, |f: &Frame, _| f.drawer.float_width);
    assert_eq!(kept, width, "the drawer keeps the width it had before");
    cx.simulate_keystrokes(step_key(Step::Back));
    cx.run_until_parked();
    assert_eq!(page_of(cx), None);
    let unpinned = "the page left it unpinned, so Back shows the note alone";
    assert_eq!(drawer(cx), (false, false), "{unpinned}");
    cx.simulate_keystrokes(key());
    assert_eq!(drawer(cx), (true, true));
    let page = frame(cx).read_with(cx, |f: &Frame, cx| f.shell().unwrap().read(cx).page.clone());
    let end = page.read_with(cx, |p, _| p.text().len());
    page.update(cx, |p, cx| p.set_caret(end, cx));
    let sel = |cx: &mut VisualTestContext| page.read_with(cx, |p, _| p.editor.sel);
    let (before, width) = (
        sel(cx),
        frame(cx).read_with(cx, |f: &Frame, _| f.drawer.width),
    );
    let y = page.read_with(cx, |p, _| p.row_point(0, px(0.)).unwrap().y);
    grip_by_mouse(cx, y, gpui::point(px(-40.), px(200.)));
    let pulled = frame(cx).read_with(cx, |f: &Frame, _| f.drawer.width);
    assert!(pulled < width, "the mouse pulls the edge in");
    let note = "pulling the edge leaves the note's caret and selection alone";
    assert_eq!(sel(cx), before, "{note}");
    rest(cx, 150., 400.);
    drag_to(cx, 360.);
    assert_eq!(zone(cx), None, "an ordinary width says nothing");
    let_go(cx);
    assert_eq!(drawer(cx), (true, true), "and stays");
    drag_to(cx, 100.);
    assert_eq!(zone(cx), Some(Zone::Unpin));
    drag_to(cx, 300.);
    assert_eq!(zone(cx), None, "back out of it, it says nothing");
    drag_to(cx, 100.);
    away(cx);
    let_go(cx);
    assert!(!frame(cx).read_with(cx, |f: &Frame, _| f.drawer.pinned));
    assert_eq!(drawer(cx), (true, false), "unpinned, it floats");
    away(cx);
    let stays = "and stays, though let go away from it";
    assert_eq!(drawer(cx), (true, false), "{stays}");
    rest(cx, 150., 400.);
    away(cx);
    let left = "until the pointer has been on it and left";
    assert_eq!(drawer(cx), (false, false), "{left}");
    cx.simulate_keystrokes(key());
    drag_to(cx, 700.);
    assert_eq!(zone(cx), Some(Zone::Page));
    let_go(cx);
    assert_eq!(page_of(cx).as_deref(), Some("work"));
}

#[test]
fn a_page_keeps_the_drawer_as_pinned_as_it_was_and_contracts_to_its_notebook_s_last_note() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (shell, work, cx) = plan(&mut app, &real(&dir));
    let personal = root_of(&work).join("personal");
    click(cx, &tab(&work));
    click(cx, &tab(&work));
    assert_eq!(
        page_of(cx).as_deref(),
        Some("work"),
        "its tab again: the page"
    );
    assert!(!pinned(cx), "which leaves the drawer unpinned");
    on_spine(cx);
    assert_eq!(
        drawer(cx),
        (false, false),
        "the pointer opens no drawer over a page"
    );
    click(cx, &tab(&personal));
    assert_eq!(
        page_of(cx).as_deref(),
        Some("personal"),
        "a tab shows its page"
    );
    assert!(
        !drawn(cx, "contract"),
        "no note of it opened yet: nothing to contract to"
    );
    let ideas = runtime::encode_path(&personal.join("ideas.org"));
    let row = format!("row-{ideas}");
    assert!(drawn(cx, &row));
    let at = cx.update(|_, cx| Controls::get(cx, &row)).unwrap();
    cx.simulate_click(at.center(), Modifiers::none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(page_of(cx), None, "a note opened from the page");
    assert_eq!(
        drawer(cx),
        (false, false),
        "shows with the drawer still unpinned"
    );
    click(cx, &tab(&work));
    click(cx, &tab(&work));
    assert_eq!(page_of(cx).as_deref(), Some("work"));
    let sidebar = frame(cx).read_with(cx, |f: &Frame, _| f.enabled(super::header::Control::Drawer));
    assert!(!sidebar, "on a page, the sidebar button does nothing");
    let before = recent(cx);
    click(cx, "contract");
    assert_eq!(
        recent(cx),
        before,
        "the note it contracts to keeps its place"
    );
    let plan = under(&work, "meetings/plan.org");
    assert_eq!(
        shell.read_with(cx, |s, _| s.path.as_path().to_path_buf()),
        plan,
        "contracted, the page goes back to the notebook's note opened last"
    );
    assert_eq!(
        drawer(cx),
        (false, false),
        "with the drawer unpinned, as it was"
    );
}

#[test]
fn a_pinned_drawer_docks_again_beside_the_note_its_page_contracts_to_or_its_tab_shows() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let plan = under(&work, "meetings/plan.org");
    cx.simulate_keystrokes(key());
    assert_eq!(drawer(cx), (true, true), "pinned beside the note");
    click(cx, "drawer-notebook");
    assert_eq!(page_of(cx).as_deref(), Some("work"));
    click(cx, "contract");
    assert_eq!(drawer(cx), (true, true), "contracted, it docks again");
    click(cx, "tab-home");
    assert!(drawn(cx, "tab-home"));
    let home = frame(cx).read_with(cx, |f: &Frame, _| {
        matches!(f.shown, super::frame::Shown::Dashboard(_))
    });
    assert!(home);
    assert!(
        !drawn(cx, "contract"),
        "Home's page has no notes of its own to contract to"
    );
    click(cx, &tab(&work));
    let left_on = "its tab shows the note it was left on";
    assert_eq!(note(cx), Some(plan), "{left_on}");
    assert_eq!(
        drawer(cx),
        (true, true),
        "still contracted, the drawer beside it"
    );
}

#[test]
fn pinned_tabs_open_the_notes_they_were_left_on_and_the_lit_tab_opens_its_page() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let call = under(&root, "work/inbox/call.org");
    std::fs::create_dir_all(call.parent().unwrap()).unwrap();
    std::fs::write(&call, "#+title: Call\n").unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &root);
    let personal = root_of(&work).join("personal");
    let (plan, ideas) = (
        under(&work, "meetings/plan.org"),
        under(&personal, "ideas.org"),
    );
    cx.simulate_keystrokes(key());
    for (id, note_of) in [(tab(&personal), &ideas), ("tab-inbox".to_owned(), &call)] {
        click(cx, &id);
        open_row(cx, "", note_of);
        assert_eq!(note(cx).as_ref(), Some(note_of));
    }
    let chosen = recent(cx);
    let personal_page = Key::Notebook(personal.clone());
    let cases = [
        (tab(&work), Ok(&plan)),
        ("tab-inbox".to_owned(), Ok(&call)),
        (tab(&personal), Ok(&ideas)),
        ("tab-inbox".to_owned(), Ok(&call)),
        ("tab-inbox".to_owned(), Err(Key::Inbox)),
        (tab(&work), Ok(&plan)),
        (tab(&personal), Ok(&ideas)),
        (tab(&personal), Err(personal_page)),
    ];
    for (n, (id, want)) in cases.into_iter().enumerate() {
        click(cx, &id);
        let page = frame(cx).read_with(cx, |f: &Frame, cx| match &f.shown {
            Shown::Notebook(p) => Some(p.read(cx).tab.clone()),
            _ => None,
        });
        let got = note(cx).ok_or_else(|| page.unwrap());
        assert_eq!(got.as_ref(), want.as_ref().map(|p| *p), "click {n} on {id}");
        assert_eq!(
            drawer(cx),
            (want.is_ok(), want.is_ok()),
            "click {n} on {id}"
        );
    }
    assert_eq!(
        recent(cx),
        chosen,
        "a tab's note comes back without moving up the recent notes"
    );
    let release = under(&work, "release.org");
    click(cx, &tab(&work));
    assert_eq!(note(cx).as_ref(), Some(&plan));
    assert_eq!(
        recent(cx),
        chosen,
        "restored into a new note view, it keeps its place"
    );
    open_row(cx, "drawer-", &release);
    assert_eq!(
        recent(cx).first(),
        Some(&release),
        "and the next note opened moves up"
    );
    click(cx, &tab(&personal));
    open_row(cx, "", &ideas);
    click(cx, &tab(&work));
    assert_eq!(note(cx).as_ref(), Some(&release));
    assert_eq!(
        recent(cx).first(),
        Some(&ideas),
        "restored into the view there, too"
    );
    open_row(cx, "drawer-", &plan);
    assert_eq!(
        recent(cx).first(),
        Some(&plan),
        "and the next note opened there moves up"
    );
}

#[test]
fn unpinned_tabs_open_the_notes_they_were_left_on_too_and_float_the_drawer_on_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let personal = root_of(&work).join("personal");
    let (plan, ideas) = (
        under(&work, "meetings/plan.org"),
        under(&personal, "ideas.org"),
    );
    click(cx, &tab(&personal));
    click(cx, &tab(&personal));
    assert_eq!(page_of(cx).as_deref(), Some("personal"));
    click(cx, &tab(&work));
    assert_eq!(note(cx).as_ref(), Some(&plan), "from a page, work's note");
    click(cx, &tab(&personal));
    let left_on_page = "personal was left on its page, not a note: the drawer floats on it";
    assert_eq!(drawer(cx), (true, false), "{left_on_page}");
    assert_eq!(showing(cx).as_deref(), Some("personal"), "{left_on_page}");
    click(cx, &format!("drawer-row-{}", runtime::encode_path(&ideas)));
    assert_eq!(
        note(cx).as_ref(),
        Some(&ideas),
        "opened from the floating drawer"
    );
    let cases = [
        (tab(&work), &plan),
        (tab(&personal), &ideas),
        (tab(&work), &plan),
    ];
    for (n, (id, want)) in cases.into_iter().enumerate() {
        click(cx, &id);
        assert_eq!(note(cx).as_ref(), Some(want), "click {n} on {id}: its note");
        assert_eq!(page_of(cx), None, "click {n} on {id}: not its page");
        assert!(!drawer(cx).1, "click {n} on {id}: nothing docks");
        assert!(!pinned(cx), "click {n} on {id}: still unpinned");
    }
    rest_on_tab(cx, &personal);
    assert_eq!(showing(cx).as_deref(), Some("personal"), "resting on it");
    click(cx, &tab(&personal));
    assert_eq!(
        note(cx).as_ref(),
        Some(&ideas),
        "a click after the rest, its note"
    );
    assert_eq!(page_of(cx), None, "a click after the rest, not its page");
    click(cx, "tab-home");
    click(cx, "tab-home");
    assert_eq!(page_of(cx), None);
    assert_eq!(note(cx), None, "Home's page");
    click(cx, &tab(&personal));
    assert_eq!(note(cx).as_ref(), Some(&ideas), "from Home's page too");
    assert_eq!(drawer(cx), (false, false), "beside it, no drawer");
}

fn rise(cx: &mut VisualTestContext) -> Ordering {
    frame(cx).read_with(cx, |f: &Frame, _| f.drawer.rise.get().total_cmp(&0.))
}

#[test]
fn the_drawer_s_list_comes_from_the_side_of_the_tab_clicked_and_in_place_back_on_its_notebook_or_floating_out()
 {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let personal = root_of(&work).join("personal");
    cx.simulate_keystrokes(key());
    click(cx, &tab(&personal));
    assert_eq!(
        rise(cx),
        Ordering::Greater,
        "personal is below work: from below"
    );
    click(cx, &tab(&work));
    assert_eq!(drawer(cx), (true, true), "back on work's note");
    assert_eq!(rise(cx), Ordering::Less, "work is above: from above");
    click(cx, "drawer-notebook");
    assert_eq!(page_of(cx).as_deref(), Some("work"));
    click(cx, "contract");
    assert_eq!(drawer(cx), (true, true), "docked beside work's note");
    let back = "back on the notebook it showed, no tab between: in place";
    assert_eq!(rise(cx), Ordering::Equal, "{back}");
    cx.simulate_keystrokes(key());
    assert_eq!(
        drawer(cx),
        (true, false),
        "unpinned, it floats where it lay"
    );
    assert_eq!(rise(cx), Ordering::Equal, "popped out, its list in place");
    rest(cx, 150., 600.);
    away(cx);
    super::drawer_preview_tests::rest_on_tab(cx, &personal);
    assert_eq!(drawer(cx), (true, false), "floating, on personal");
    let out = "a floating drawer comes out with its list in place";
    assert_eq!(rise(cx), Ordering::Equal, "{out}");
}

#[test]
fn a_window_launched_on_home_s_page_opens_a_recent_note_with_the_drawer_as_it_was_kept() {
    for (kept, want) in [("pinned", (true, true)), ("floating", (false, false))] {
        let dir = tempfile::tempdir().unwrap();
        let root = real(&dir);
        let work = super::notebook_page_tests::notebook(&root);
        let plan = under(&work, "meetings/plan.org");
        let recent = root.join("recent");
        std::fs::write(&recent, format!("0\t{}\n", plan.display())).unwrap();
        let ui = root.join("ui");
        std::fs::write(&ui, format!("drawer = {kept}\n")).unwrap();
        let mut app = app();
        app.update(|cx| {
            crate::init(cx);
            super::registry::set_recent_file_for_test(recent, cx);
            super::ui_state::load_for_test(ui, None, cx);
            let config = runtime::Config {
                tabs: vec![super::tests::folder(work.clone())],
                ..Default::default()
            };
            super::tests::set_config(config, cx);
        });
        let (_, cx) = app.add_window_view(Frame::dashboard);
        cx.simulate_resize(gpui::size(px(980.), px(760.)));
        cx.update(|window, cx| {
            window.activate_window();
            cx.set_reduce_motion(true);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert_eq!(note(cx), Some(plan), "{kept}: the recent note opens");
        assert_eq!(drawer(cx), want, "{kept}: with the drawer as it was kept");
    }
}

#[test]
fn a_note_opened_from_the_docked_drawer_keeps_its_row_s_keys_until_typing_turns_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    cx.simulate_keystrokes(key());
    assert_eq!(drawer(cx), (true, true), "docked");
    let release = runtime::canonicalize(&under(&work, "release.org")).unwrap();
    click(cx, &super::drawer_tests::row(&release));
    assert_eq!(note(cx), Some(release.clone()), "the click opens it");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-x"
    } else {
        "ctrl-x"
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let cut = format!("cut-{}", runtime::encode_path(&release));
    let shown = cx.update(|_, cx| cx.global::<Controls>().shown.contains(cut.as_str()));
    assert!(shown, "and Ctrl+X cuts it, as it would a folder");
    let text = |cx: &mut VisualTestContext| {
        frame(cx).read_with(cx, |f: &Frame, cx| {
            f.shell().unwrap().read(cx).page.read(cx).text().to_owned()
        })
    };
    assert!(!text(cx).contains('q'));
    cx.simulate_keystrokes("q w");
    cx.run_until_parked();
    let typed = text(cx);
    assert_eq!(
        typed.matches("qw").count(),
        1,
        "typing goes into it once: {typed:?}"
    );
}
