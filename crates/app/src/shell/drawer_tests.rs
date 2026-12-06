//! The spine and the drawer: a notebook's tree over the page or beside the note, opened by its tab or its key.
use super::Shell;
use super::frame::{Frame, Shown};
use super::notebook_page_tests::{dashboard, drawn, notebook};
use super::tests::{app, folder, frame, open, real, step_key};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px, size};
use std::path::{Path, PathBuf};
use ui_kit::Controls;

/// `plan.org` of the work notebook, open in an active window 980 px wide.
fn plan<'a>(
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
        super::registry::set_listed(listed, cx);
    });
    let (shell, cx) = open(app, work.join("meetings/plan.org"));
    cx.simulate_resize(size(px(980.), px(760.)));
    // Focus leaves the drawer only in the window that has the keys, as on a desktop; and the drawer comes at once,
    // as the test's clock does not run its slide.
    cx.update(|window, cx| {
        window.activate_window();
        cx.set_reduce_motion(true);
    });
    cx.run_until_parked();
    (shell, work, cx)
}

fn root_of(work: &Path) -> PathBuf {
    work.parent().unwrap().to_path_buf()
}

fn key() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-\\"
    } else {
        "ctrl-\\"
    }
}

fn row(path: &Path) -> String {
    format!("drawer-row-{}", runtime::encode_path(path))
}

fn tab(root: &Path) -> String {
    format!("tab-{}", runtime::encode_path(root))
}

fn shown(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> PathBuf {
    shell.read_with(cx, |s, _| s.path.as_path().to_path_buf())
}

/// Whether the drawer shows, and docked beside the page rather than over it.
fn drawer(cx: &mut VisualTestContext) -> (bool, bool) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let frame = frame(cx);
    cx.update(|window, cx| {
        let f = frame.read(cx);
        (f.drawer_shown(window), f.docks(window))
    })
}

fn selected(cx: &mut VisualTestContext) -> Option<String> {
    drawer(cx);
    let frame = frame(cx);
    cx.update(|_, cx| {
        let tree = frame.read(cx).drawer.tree()?;
        let list = tree.read(cx).list.clone();
        list.read(cx).selected(cx).map(|s| s.to_string())
    })
}

fn drawer_has_keys(cx: &mut VisualTestContext) -> bool {
    let frame = frame(cx);
    cx.update(|window, cx| frame.read(cx).drawer.focus.contains_focused(window, cx))
}

fn click(cx: &mut VisualTestContext, name: &str) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let at = cx.update(|_, cx| Controls::get(cx, name)).unwrap();
    cx.simulate_click(at.center(), Modifiers::none());
    cx.run_until_parked();
}

#[test]
fn the_key_opens_the_note_s_notebook_over_the_page_with_the_keys_and_escape_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    assert_eq!(drawer(cx), (false, false), "it starts closed");
    assert!(drawn(cx, &tab(&work)), "and the notebook has its tab");
    cx.simulate_keystrokes(key());
    assert_eq!(drawer(cx), (true, false), "over the page");
    assert!(drawn(cx, "drawer-row-folder:hiring"));
    assert!(!drawn(cx, "drawer-column-0"), "titles only");
    assert_eq!(
        selected(cx),
        Some(runtime::encode_path(&work.join("meetings/plan.org")))
    );
    assert!(drawer_has_keys(cx));
    cx.simulate_keystrokes("escape");
    assert_eq!(drawer(cx), (false, false));
    assert!(!drawer_has_keys(cx), "the note has the keys again");
}

#[test]
fn a_note_clicked_in_the_drawer_opens_here_and_the_drawer_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (shell, work, cx) = plan(&mut app, &real(&dir));
    cx.simulate_keystrokes(key());
    let release = work.join("release.org");
    click(cx, &row(&release));
    assert_eq!(shown(&shell, cx), release);
    assert_eq!(drawer(cx), (false, false), "its work done");
    cx.simulate_keystrokes(step_key(super::history::Step::Back));
    cx.run_until_parked();
    assert_eq!(shown(&shell, cx), work.join("meetings/plan.org"));
    assert_eq!(
        selected(cx),
        Some(runtime::encode_path(&work.join("meetings/plan.org")))
    );
}

#[test]
fn pinned_the_drawer_stays_beside_the_note_until_a_narrow_window_floats_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (shell, work, cx) = plan(&mut app, &real(&dir));
    let ui = root_of(&work).join("ui");
    cx.update(|_, cx| super::ui_state::load_for_test(ui.clone(), cx));
    cx.simulate_keystrokes(key());
    click(cx, "drawer-pin");
    assert_eq!(drawer(cx), (true, true), "docked");
    let kept = std::fs::read_to_string(&ui).unwrap_or_default();
    assert!(
        kept.contains("drawer = pinned"),
        "and kept for the next launch: {kept}"
    );
    click(cx, &row(&work.join("release.org")));
    assert_eq!(shown(&shell, cx), work.join("release.org"));
    assert_eq!(drawer(cx), (true, true), "it stays");
    cx.simulate_resize(size(px(600.), px(760.)));
    assert_eq!(drawer(cx), (false, false), "a narrow window docks none");
    cx.simulate_resize(size(px(980.), px(760.)));
    cx.simulate_keystrokes(key());
    assert_eq!(drawer(cx), (false, false), "the key hides it, unpinned");
}

#[test]
fn a_tab_opens_its_notebook_on_the_dashboard_and_a_note_opens_in_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let work = notebook(&real(&dir));
    let mut app = app();
    let (frame, cx) = dashboard(&mut app, &work);
    cx.update(|window, cx| {
        window.activate_window();
        cx.set_reduce_motion(true);
    });
    click(cx, &tab(&work));
    assert_eq!(drawer(cx), (true, false));
    click(cx, &tab(&work));
    assert_eq!(drawer(cx), (false, false), "its tab again closes it");
    click(cx, &tab(&work));
    click(cx, &row(&work.join("release.org")));
    let path = frame.read_with(cx, |f: &Frame, cx| {
        f.shell().map(|s| s.read(cx).path.as_path().to_path_buf())
    });
    assert_eq!(path, Some(work.join("release.org")));
}

#[test]
fn resting_on_a_tab_opens_its_drawer_without_the_keys_until_the_pointer_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let frame = frame(cx);
    let hover = |over: bool, cx: &mut VisualTestContext| {
        let root = work.clone();
        cx.update(|window, cx| frame.update(cx, |f, cx| f.hover_tab(root, over, window, cx)));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
        cx.run_until_parked();
    };
    hover(true, cx);
    assert_eq!(drawer(cx), (true, false));
    assert!(!drawer_has_keys(cx), "the note keeps the keys");
    hover(false, cx);
    assert_eq!(drawer(cx), (false, false));
}

#[test]
fn the_drawer_s_name_opens_the_notebook_s_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    cx.simulate_keystrokes(key());
    click(cx, "drawer-notebook");
    let page = frame(cx).read_with(cx, |f: &Frame, cx| match &f.shown {
        Shown::Notebook(p) => Some((p.read(cx).root.clone(), p.read(cx).tree.read(cx).tree())),
        _ => None,
    });
    assert_eq!(page, Some((work, true)));
    assert_eq!(drawer(cx), (false, false));
}

/// The notebook the drawer shows, by its folder's name.
fn showing(cx: &mut VisualTestContext) -> Option<String> {
    drawer(cx);
    let frame = frame(cx);
    cx.update(|_, cx| {
        let root = frame.read(cx).drawer.root()?;
        Some(root.file_name()?.to_string_lossy().into_owned())
    })
}

fn hover(cx: &mut VisualTestContext, root: &Path, over: bool) {
    let (frame, root) = (frame(cx), root.to_path_buf());
    cx.update(|window, cx| frame.update(cx, |f, cx| f.hover_tab(root, over, window, cx)));
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
}

#[test]
fn with_the_drawer_pinned_the_pointer_on_another_tab_shows_that_notebook_until_it_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let personal = root_of(&work).join("personal");
    cx.simulate_keystrokes(key());
    click(cx, "drawer-pin");
    assert_eq!(showing(cx).as_deref(), Some("work"));
    // Off the drawer, where the pin's click left the pointer: a preview stays while the pointer is on the drawer.
    let off = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_move(gpui::point(px(900.), px(600.)), None, Modifiers::none());
    };
    off(cx);
    hover(cx, &personal, true);
    assert_eq!(
        showing(cx).as_deref(),
        Some("personal"),
        "a glance shows it"
    );
    assert!(drawn(cx, &row(&personal.join("ideas.org"))));
    assert_eq!(drawer(cx), (true, true), "docked still");
    hover(cx, &personal, false);
    assert_eq!(showing(cx).as_deref(), Some("work"), "and goes back");
    click(cx, &tab(&personal));
    off(cx);
    hover(cx, &personal, false);
    assert_eq!(showing(cx).as_deref(), Some("personal"), "a click keeps it");
}

#[test]
fn a_tab_under_the_pointer_stands_out_and_the_page_s_tab_stays_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let personal = root_of(&work).join("personal");
    let width = |cx: &mut VisualTestContext, root: &Path| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let name = tab(root);
        cx.update(|_, cx| Controls::get(cx, &name))
            .unwrap()
            .size
            .width
    };
    let at_rest = width(cx, &personal);
    let page = width(cx, &work);
    assert!(page > at_rest, "the tab of the page shown stands out");
    let frame = frame(cx);
    let p = personal.clone();
    cx.update(|window, cx| frame.update(cx, |f, cx| f.hover_tab(p, true, window, cx)));
    assert!(
        width(cx, &personal) > at_rest,
        "the one under the pointer comes out"
    );
    assert_eq!(width(cx, &work), page, "and the page's stays");
}

#[test]
fn moving_straight_from_one_tab_to_the_next_shows_the_next_whichever_way_the_move_is_heard() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    let personal = root_of(&work).join("personal");
    hover(cx, &personal, true);
    assert_eq!(showing(cx).as_deref(), Some("personal"));
    let frame = frame(cx);
    let (w, p) = (work.clone(), personal.clone());
    cx.update(|window, cx| {
        frame.update(cx, |f, cx| {
            f.hover_tab(w, true, window, cx);
            f.hover_tab(p, false, window, cx);
        })
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(showing(cx).as_deref(), Some("work"));
    assert_eq!(
        drawer(cx),
        (true, false),
        "still open, as the pointer is on a tab"
    );
}
