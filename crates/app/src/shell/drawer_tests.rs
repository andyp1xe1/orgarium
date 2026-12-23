use super::Shell;
use super::frame::{Frame, Shown};
use super::notebook_page_tests::{drawn, notebook};
use super::notebook_tree::NotebookTree;
use super::tests::{app, folder, frame, open, real, step_key, text};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use std::path::{Path, PathBuf};
use testkit::under;
use ui_kit::Controls;

pub(super) fn plan<'a>(
    app: &'a mut TestAppContext,
    root: &Path,
) -> (Entity<Shell>, PathBuf, &'a mut VisualTestContext) {
    let work = notebook(root);
    let personal = root.join("personal");
    std::fs::create_dir_all(&personal).unwrap();
    std::fs::write(personal.join("ideas.org"), "#+title: Ideas\n").unwrap();
    app.update(|cx| {
        crate::init(cx);
        let listed = vec![folder(work.clone()), folder(personal)];
        super::tests::set_config(
            runtime::Config {
                tabs: listed,
                ..Default::default()
            },
            cx,
        );
    });
    let (shell, cx) = open(app, under(&work, "meetings/plan.org"));
    cx.simulate_resize(size(px(980.), px(760.)));
    cx.update(|window, cx| {
        window.activate_window();
        cx.set_reduce_motion(true);
    });
    cx.run_until_parked();
    (shell, work, cx)
}

pub(super) fn root_of(work: &Path) -> PathBuf {
    work.parent().unwrap().to_path_buf()
}

pub(super) fn key() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-\\"
    } else {
        "ctrl-\\"
    }
}

pub(super) fn row(path: &Path) -> String {
    format!("drawer-row-{}", runtime::encode_path(path))
}

pub(super) fn tab(root: &Path) -> String {
    format!("tab-{}", runtime::encode_path(root))
}

pub(super) fn shown(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> PathBuf {
    shell.read_with(cx, |s, _| s.path.as_path().to_path_buf())
}

pub(super) fn drawer(cx: &mut VisualTestContext) -> (bool, bool) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let frame = frame(cx);
    cx.update(|window, cx| {
        let f = frame.read(cx);
        (f.drawer_shown(window), f.docks(window))
    })
}

pub(super) fn selected(cx: &mut VisualTestContext) -> Option<String> {
    drawer(cx);
    let frame = frame(cx);
    cx.update(|_, cx| {
        let tree = frame.read(cx).drawer.tree()?;
        let list = tree.read(cx).list.clone();
        list.read(cx).selected(cx).map(|s| s.to_string())
    })
}

pub(super) fn drawer_has_keys(cx: &mut VisualTestContext) -> bool {
    let frame = frame(cx);
    cx.update(|window, cx| frame.read(cx).drawer.focus.contains_focused(window, cx))
}

pub(super) fn click(cx: &mut VisualTestContext, name: &str) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let at = cx.update(|_, cx| Controls::get(cx, name)).unwrap();
    cx.simulate_click(at.center(), Modifiers::none());
    cx.run_until_parked();
}

pub(super) fn page_of(cx: &mut VisualTestContext) -> Option<String> {
    frame(cx).read_with(cx, |f: &Frame, cx| match &f.shown {
        Shown::Notebook(p) => Some(
            p.read(cx)
                .tab
                .root()?
                .file_name()?
                .to_string_lossy()
                .into_owned(),
        ),
        _ => None,
    })
}

pub(super) fn showing(cx: &mut VisualTestContext) -> Option<String> {
    drawer(cx);
    let frame = frame(cx);
    cx.update(|_, cx| {
        let root = match frame.read(cx).drawer.shows() {
            runtime::spine::Key::Home => return Some("Home".to_owned()),
            key => key.root()?.to_path_buf(),
        };
        Some(root.file_name()?.to_string_lossy().into_owned())
    })
}

pub(super) fn rest(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_mouse_move(gpui::point(px(x), px(y)), None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(500));
    cx.run_until_parked();
    drawer(cx);
}

pub(super) fn on_spine(cx: &mut VisualTestContext) {
    rest(cx, 20., 600.);
}

pub(super) fn away(cx: &mut VisualTestContext) {
    rest(cx, 900., 600.);
}

#[test]
fn the_pointer_on_the_spine_opens_the_note_s_notebook_over_the_page_until_it_moves_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    assert_eq!(drawer(cx), (false, false), "it starts closed");
    assert!(drawn(cx, &tab(&work)), "and the notebook has its tab");
    on_spine(cx);
    assert_eq!(drawer(cx), (true, false), "over the page");
    assert_eq!(showing(cx).as_deref(), Some("work"));
    assert!(drawn(cx, "drawer-row-folder:hiring"));
    assert!(!drawn(cx, "drawer-column-0"), "titles only");
    assert!(!drawer_has_keys(cx), "the note keeps the keys");
    rest(cx, 150., 600.);
    assert_eq!(drawer(cx), (true, false), "on the drawer, it stays");
    away(cx);
    assert_eq!(drawer(cx), (false, false), "away, it goes");
    let at = cx.update(|_, cx| Controls::get(cx, "sidebar")).unwrap();
    rest(cx, f32::from(at.center().x), f32::from(at.center().y));
    assert_eq!(drawer(cx), (true, false), "the sidebar button opens it too");
    away(cx);
    assert_eq!(drawer(cx), (false, false));
}

#[test]
fn a_note_clicked_in_the_drawer_opens_here_and_the_drawer_stays_until_the_pointer_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (shell, work, cx) = plan(&mut app, &real(&dir));
    on_spine(cx);
    let release = work.join("release.org");
    click(cx, &row(&release));
    assert_eq!(shown(&shell, cx), release);
    assert_eq!(drawer(cx), (true, false), "the pointer is still on it");
    assert_eq!(selected(cx), Some(runtime::encode_path(&release)));
    away(cx);
    assert_eq!(drawer(cx), (false, false));
    cx.simulate_keystrokes(step_key(super::history::Step::Back));
    cx.run_until_parked();
    let plan = under(&work, "meetings/plan.org");
    assert_eq!(shown(&shell, cx), plan);
    click(cx, "tab-home");
    let recent = format!("home-row-{}", runtime::encode_path(&release));
    click(cx, &format!("{recent}-remove"));
    assert_eq!(shown(&shell, cx), plan, "a row's x opens no note");
    assert!(!drawn(cx, &recent), "and takes it off the recent notes");
    assert!(drawer_has_keys(cx), "the drawer has the keys");
    away(cx);
    assert_eq!(drawer(cx), (false, false));
    cx.simulate_input("!");
    assert!(text(&shell, cx).contains('!'), "then the note has them");
}

#[test]
fn a_tab_moves_the_drawer_to_its_notebook_and_on_its_own_tab_opens_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let personal = root_of(&work).join("personal");
    on_spine(cx);
    click(cx, &tab(&personal));
    assert_eq!(showing(cx).as_deref(), Some("personal"));
    away(cx);
    on_spine(cx);
    let note_s = Some("work");
    assert_eq!(
        showing(cx).as_deref(),
        note_s,
        "back to the note's once it left"
    );
    away(cx);
    assert_eq!(drawer(cx), (false, false));
    click(cx, &tab(&personal));
    assert_eq!(drawer(cx), (true, false), "a click opens it too");
    assert_eq!(showing(cx).as_deref(), Some("personal"));
    click(cx, &tab(&work));
    assert_eq!(showing(cx).as_deref(), Some("work"));
    click(cx, &tab(&personal));
    click(cx, &tab(&personal));
    let page = page_of(cx);
    assert_eq!(page.as_deref(), Some("personal"), "its tab again: the page");
    assert_eq!(drawer(cx), (false, false));
    cx.simulate_keystrokes(step_key(super::history::Step::Back));
    cx.run_until_parked();
    assert_eq!(page_of(cx), None, "and Back returns to the note");
}

#[test]
fn home_is_a_tab_like_a_notebook_s_its_drawer_the_recent_notes_and_its_page_the_dashboard() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    click(cx, "tab-home");
    assert_eq!(drawer(cx), (true, false), "its drawer, over the note");
    assert_eq!(showing(cx).as_deref(), Some("Home"));
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    assert!(drawn(cx, &format!("home-row-{plan}")), "the recent notes");
    let tools = (drawn(cx, "drawer-new-note"), drawn(cx, "drawer-new-folder"));
    assert_eq!(tools, (true, false));
    let pins = frame(cx).read_with(cx, |f: &Frame, _| f.enabled(super::header::Control::Drawer));
    assert!(
        !pins,
        "Home's drawer does not dock, so the sidebar button rests"
    );
    cx.simulate_keystrokes(key());
    let over = (true, false);
    assert_eq!(drawer(cx), over, "nor does its key pin the note's notebook");
    click(cx, "tab-home");
    let home = frame(cx).read_with(cx, |f: &Frame, _| matches!(f.shown, Shown::Dashboard(_)));
    assert!(home, "its tab again: its page, the dashboard");
    assert_eq!(drawer(cx), (false, false));
    click(cx, &tab(&work));
    let from_home = "from Home's page, a tab shows the note its notebook was left on";
    assert_eq!(page_of(cx), None, "{from_home}");
    assert_eq!(
        drawer(cx),
        (false, false),
        "unpinned, with no drawer beside it"
    );
}

#[test]
fn the_sidebar_button_pins_the_drawer_beside_the_note_until_it_is_pressed_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (shell, work, cx) = plan(&mut app, &real(&dir));
    let ui = root_of(&work).join("ui");
    cx.update(|_, cx| super::ui_state::load_for_test(ui.clone(), None, cx));
    click(cx, "sidebar");
    assert_eq!(drawer(cx), (true, true), "docked");
    let kept = std::fs::read_to_string(&ui).unwrap_or_default();
    assert!(
        kept.contains("drawer = pinned"),
        "and kept for the next launch: {kept}"
    );
    click(cx, &row(&work.join("release.org")));
    assert_eq!(shown(&shell, cx), work.join("release.org"));
    away(cx);
    assert_eq!(drawer(cx), (true, true), "it stays");
    cx.simulate_resize(size(px(600.), px(760.)));
    assert_eq!(drawer(cx), (false, false), "a narrow window docks none");
    cx.simulate_resize(size(px(980.), px(760.)));
    assert_eq!(drawer(cx), (true, true));
    cx.simulate_keystrokes(key());
    assert_eq!(
        drawer(cx),
        (true, false),
        "the key unpins it, floating where it lay"
    );
    rest(cx, 150., 600.);
    away(cx);
    assert_eq!(
        drawer(cx),
        (false, false),
        "until the pointer has been on it and left"
    );
    cx.simulate_keystrokes(key());
    assert_eq!(drawer(cx), (true, true), "and pins it again");
    click(cx, &row(&work.join("release.org")));
    assert!(selected(cx).is_some());
    let body = cx.update(|_, cx| Controls::get(cx, "drawer-body"));
    let body = body.expect("the list's body is drawn");
    let below = gpui::point(body.center().x, body.bottom() - px(20.));
    cx.simulate_click(below, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(selected(cx), None, "a click on no row selects none");
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(
        selected(cx),
        None,
        "nor once the window is let go and back, as a drag of it does"
    );
    assert!(drawer_has_keys(cx));
}

#[test]
fn a_note_gone_from_its_folder_is_not_opened_and_the_drawer_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (shell, work, cx) = plan(&mut app, &real(&dir));
    cx.simulate_keystrokes(key());
    let release = work.join("release.org");
    let name = row(&release);
    assert!(drawn(cx, &name));
    std::fs::remove_file(&release).unwrap();
    click(cx, &name);
    assert_eq!(shown(&shell, cx), under(&work, "meetings/plan.org"));
    assert_eq!(
        super::report_tests::alerted(cx).as_deref(),
        Some("\u{201c}release\u{201d} was moved or deleted.")
    );
    assert!(!drawn(cx, &name), "and its row is gone");
}

pub(super) fn row_menu(cx: &mut VisualTestContext, work: &Path) -> Entity<NotebookTree> {
    on_spine(cx);
    let release = row(&work.join("release.org"));
    let on_row = cx.update(|_, cx| Controls::get(cx, &release)).unwrap();
    rest(
        cx,
        f32::from(on_row.center().x),
        f32::from(on_row.center().y),
    );
    click(cx, &format!("{release}-menu"));
    let tree = frame(cx).read_with(cx, |f: &Frame, _| f.drawer.tree().unwrap());
    assert!(
        tree.read_with(cx, |t, _| t.menu.is_some()),
        "the menu is open"
    );
    tree
}

fn polls(cx: &mut VisualTestContext) -> bool {
    frame(cx).read_with(cx, |f: &Frame, _| f.drawer.hover.is_some())
}

#[test]
fn a_row_s_menu_or_its_rename_locks_the_drawer_without_polling_until_it_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (shell, work, cx) = plan(&mut app, &real(&dir));

    let tree = row_menu(cx, &work);
    let kept = under(&work, "meetings/plan.org");
    assert_eq!(shown(&shell, cx), kept, "the window keeps its note");
    away(cx);
    assert_eq!(drawer(cx), (true, false), "the menu locks the drawer");
    assert!(!polls(cx), "no hover timer polls while locked");
    cx.simulate_click(gpui::point(px(900.), px(600.)), Modifiers::none());
    cx.run_until_parked();
    let closed = tree.read_with(cx, |t, _| t.menu.is_none());
    assert!(closed, "a press outside closes the menu");
    assert_eq!(drawer(cx), (false, false), "and the drawer goes right away");

    let tree = row_menu(cx, &work);
    click(cx, "menu-Rename file");
    assert!(tree.read_with(cx, |t, cx| t.list.read(cx).editing().is_some()));
    away(cx);
    assert_eq!(drawer(cx), (true, false), "in-place rename keeps it locked");
    assert!(!polls(cx));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(drawer(cx), (false, false), "escape unlocks and closes it");

    std::fs::write(work.join("later.org"), "").unwrap();
    row_menu(cx, &work);
    click(cx, "menu-Rename file");
    cx.simulate_input("later");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    away(cx);
    assert_eq!(drawer(cx), (true, false), "a refusal keeps it locked");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(drawer(cx), (false, false), "and escape lets it go");
}

#[test]
fn the_drawer_goes_when_the_pointer_leaves_it_slowly_through_its_edge() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, _, cx) = plan(&mut app, &real(&dir));
    on_spine(cx);
    rest(cx, 150., 600.);
    assert_eq!(drawer(cx), (true, false));
    let frame = frame(cx);
    let edge = cx.update(|_, cx| frame.read(cx).drawer.area.get()).unwrap();
    let right = f32::from(edge.right());
    rest(cx, right + 4., 600.);
    assert_eq!(drawer(cx), (true, false), "just past its edge, it stays");
    rest(cx, right + 40., 600.);
    assert_eq!(drawer(cx), (false, false), "further on, it goes");
}

fn out_of_window(cx: &mut VisualTestContext, x: f32, y: f32) {
    let at = gpui::point(px(x), px(y));
    cx.simulate_mouse_move(at, None, Modifiers::none());
    let left = gpui::MouseExitEvent {
        position: at,
        ..Default::default()
    };
    cx.simulate_event(left);
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(500));
    cx.run_until_parked();
}

#[test]
fn the_drawer_goes_when_the_pointer_leaves_the_window_and_does_not_open_once_it_has() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, _, cx) = plan(&mut app, &real(&dir));
    out_of_window(cx, 1., 600.);
    assert_eq!(
        drawer(cx),
        (false, false),
        "out through the spine, it opens not"
    );
    on_spine(cx);
    rest(cx, 150., 600.);
    assert_eq!(drawer(cx), (true, false));
    out_of_window(cx, 150., 1.);
    assert_eq!(
        drawer(cx),
        (false, false),
        "out through the drawer, it goes"
    );
    on_spine(cx);
    out_of_window(cx, 1., 600.);
    assert_eq!(drawer(cx), (false, false), "out through the spine, it goes");
}

#[test]
fn a_drawer_row_s_note_that_fails_to_open_leaves_the_keys_to_the_next_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let shell = frame(cx).read_with(cx, |f: &Frame, _| f.shell().unwrap().clone());
    let gone = under(&work, "gone.org");
    cx.update(|window, cx| shell.update(cx, |s, cx| s.show_note(gone, window, cx)));
    cx.run_until_parked();
    let stays = shell.read_with(cx, |s, _| s.keys_stay);
    assert!(!stays, "a later page, as on a reload, takes the keys");
}
