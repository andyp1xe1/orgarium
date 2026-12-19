use super::about::{ABOUT, CLOSE, PICK, TEXT, TOGGLE, build_line};
use super::dashboard::BANNER;
use super::drawer_tests::{click, drawer, key, on_spine, page_of, plan, rest, shown, tab};
use super::frame::Frame;
use super::notebook_page_tests::drawn;
use super::spine::MARK;
use super::tests::{app, frame, real};
use gpui::{Focusable, VisualTestContext};
use testkit::under;
use ui_kit::Controls;

fn about(cx: &mut VisualTestContext) -> Result<Option<usize>, ()> {
    frame(cx).read_with(cx, |f: &Frame, cx| {
        let (card, _) = f.about.as_ref().ok_or(())?;
        Ok(card.read(cx).license)
    })
}

#[test]
fn the_mark_opens_about_over_the_note_with_its_licenses_and_close_or_escape_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (shell, work, cx) = plan(&mut app, &real(&dir));
    rest(cx, 20., 20.);
    assert_eq!(
        drawer(cx),
        (false, false),
        "the mark's strip opens no drawer"
    );
    on_spine(cx);
    assert!(drawer(cx).0, "the tabs' part still does");

    click(cx, MARK);
    assert_eq!(about(cx), Ok(None), "the card opens on its summary");
    assert!(drawn(cx, ABOUT));
    click(cx, TOGGLE);
    assert_eq!(about(cx), Ok(Some(0)), "the app's own license first");
    assert!(drawn(cx, TEXT));
    click(cx, PICK);
    click(cx, &format!("{PICK}-2"));
    assert_eq!(about(cx), Ok(Some(2)));
    click(cx, TOGGLE);
    assert_eq!(about(cx), Ok(None), "back to the summary");
    click(cx, CLOSE);
    assert_eq!(about(cx), Err(()));
    assert!(!drawn(cx, ABOUT));
    let plan = under(&work, "meetings/plan.org");
    assert_eq!(shown(&shell, cx), plan, "the note stays");

    click(cx, MARK);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(about(cx), Err(()), "Escape closes it too");
    let page = shell.read_with(cx, |s, cx| s.page.focus_handle(cx));
    let keys = cx.update(|window, _| page.is_focused(window));
    assert!(keys, "and gives the keys back to the note");

    assert!(!drawn(cx, BANNER));
    let frame = frame(cx);
    cx.update(|window, cx| frame.update(cx, |f, cx| f.go_home(window, cx)));
    cx.run_until_parked();
    assert!(drawn(cx, BANNER), "the dashboard shows the banner");
}

#[test]
fn the_build_line_gives_the_utc_date_and_the_commit_when_known() {
    let at = 1_796_687_999;
    assert_eq!(
        build_line(at, "54441e6"),
        "Built on 7 December 2026 · 54441e6"
    );
    assert_eq!(build_line(at, ""), "Built on 7 December 2026");
}

fn click_overlap(cx: &mut VisualTestContext, upper: &str) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let b = cx.update(|_, cx| Controls::get(cx, upper)).unwrap();
    let at = gpui::point(b.right() - gpui::px(3.), b.bottom() - gpui::px(2.));
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
}

#[test]
fn the_docked_drawer_s_tab_lies_over_its_neighbours_as_the_floating_drawer_s_does() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (_, work, cx) = plan(&mut app, &real(&dir));
    cx.simulate_keystrokes(key());
    assert_eq!(drawer(cx), (true, true), "docked on work");
    click_overlap(cx, &tab(&work));
    let over = "work's tab is over personal's, so it takes the click and opens its page";
    assert_eq!(page_of(cx).as_deref(), Some("work"), "{over}");
}
