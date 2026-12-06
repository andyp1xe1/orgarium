use super::header::{Control, about, shortcut, step_keys};
use super::history::{Screen, Step};
use super::tests::{app, caret, follow, open, real, step_key};
use gpui::{
    Bounds, Entity, Modifiers, MouseButton, NavigationDirection, Pixels, VisualTestContext,
};
use std::{fs, path::Path, path::PathBuf};
use ui_kit::Controls;

pub(super) const A: &str = "Go [[id:b][to b]].\n";
pub(super) const B: &str =
    "* B\n:PROPERTIES:\n:ID: b\n:END:\nGo [[id:c][to c]] or [[id:d][to d]].\n";
pub(super) const C: &str = "Text\n* C\n:PROPERTIES:\n:ID: c\n:END:\n";
pub(super) const D: &str = "* D\n:PROPERTIES:\n:ID: d\n:END:\n";

/// Notes a to d in `dir`: a links to b, and b to c and d.
pub(super) fn chain(dir: &Path) -> [PathBuf; 4] {
    let names = ["a", "b", "c", "d"];
    let texts = [A, B, C, D];
    names.map(|n| {
        let p = dir.join(format!("{n}.org"));
        let i = names.iter().position(|x| *x == n).unwrap();
        fs::write(&p, texts[i]).unwrap();
        p
    })
}

pub(super) fn path(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> PathBuf {
    shell.read_with(cx, |s, _| s.path.as_path().to_path_buf())
}

/// The notes behind and ahead, by path.
pub(super) fn stacks(
    shell: &Entity<Shell>,
    cx: &mut VisualTestContext,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let paths = |v: Vec<&Screen>| {
        v.into_iter()
            .map(|s| match s {
                Screen::Note(v) => v.path.as_path().to_path_buf(),
                Screen::Dashboard => PathBuf::from("dashboard"),
                Screen::Notebook(l) => l.root.clone(),
            })
            .collect()
    };
    let _ = shell;
    super::tests::frame(cx).read_with(cx, |f, _| {
        let (back, forward) = f.history.stacks();
        (paths(back), paths(forward))
    })
}

fn enabled(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> (bool, bool) {
    let _ = shell;
    super::tests::frame(cx).read_with(cx, |f, _| {
        (f.enabled(Control::Back), f.enabled(Control::Forward))
    })
}

pub(super) fn bounds(cx: &mut VisualTestContext, name: &str) -> Bounds<Pixels> {
    cx.update(|_, cx| Controls::get(cx, name)).expect(name)
}

pub(super) fn press(cx: &mut VisualTestContext, name: &str) {
    let at = bounds(cx, name).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

use super::Shell;

#[test]
fn back_and_forward_walk_both_stacks_and_put_the_caret_back() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c, _] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    assert_eq!(enabled(&shell, cx), (false, false));
    let in_a = follow(&shell, cx, "to b");
    let in_b = follow(&shell, cx, "to c");
    assert_eq!(path(&shell, cx), c);
    let in_c = C.find("* C").unwrap();
    assert_eq!(caret(&shell, cx), in_c);
    assert_eq!(stacks(&shell, cx), (vec![a.clone(), b.clone()], vec![]));
    assert_eq!(enabled(&shell, cx), (true, false));

    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!((path(&shell, cx), caret(&shell, cx)), (b.clone(), in_b));
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!((path(&shell, cx), caret(&shell, cx)), (a.clone(), in_a));
    assert_eq!(stacks(&shell, cx), (vec![], vec![c.clone(), b.clone()]));
    assert_eq!(enabled(&shell, cx), (false, true));
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(path(&shell, cx), a, "nothing behind the first note");

    cx.simulate_keystrokes(step_key(Step::Forward));
    assert_eq!((path(&shell, cx), caret(&shell, cx)), (b.clone(), in_b));
    assert_eq!(enabled(&shell, cx), (true, true));
    cx.simulate_keystrokes(step_key(Step::Forward));
    assert_eq!((path(&shell, cx), caret(&shell, cx)), (c.clone(), in_c));
    cx.simulate_keystrokes(step_key(Step::Forward));
    assert_eq!(path(&shell, cx), c, "nothing ahead of the last note");
    assert_eq!(stacks(&shell, cx), (vec![a, b], vec![]));
}

#[test]
fn a_new_jump_from_the_middle_drops_what_was_ahead() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, _, d] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    follow(&shell, cx, "to b");
    follow(&shell, cx, "to c");
    cx.simulate_keystrokes(step_key(Step::Back));
    follow(&shell, cx, "to d");
    assert_eq!(path(&shell, cx), d);
    assert_eq!(stacks(&shell, cx), (vec![a, b], vec![]));
    assert_eq!(enabled(&shell, cx), (true, false));
}

#[test]
fn a_note_gone_from_the_history_shows_why_and_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c, _] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    let in_a = follow(&shell, cx, "to b");
    follow(&shell, cx, "to c");
    let in_c = caret(&shell, cx);
    fs::remove_file(&b).unwrap();
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!((path(&shell, cx), caret(&shell, cx)), (c.clone(), in_c));
    assert!(
        shell.read_with(cx, |s, _| s.error.is_some()),
        "the failure shows"
    );
    assert_eq!(stacks(&shell, cx), (vec![a.clone()], vec![]));
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!((path(&shell, cx), caret(&shell, cx)), (a.clone(), in_a));
    assert_eq!(shell.read_with(cx, |s, _| s.error.clone()), None);
    assert_eq!(stacks(&shell, cx), (vec![], vec![c.clone()]));
    cx.simulate_keystrokes(step_key(Step::Forward));
    assert_eq!(path(&shell, cx), c);
}

#[test]
fn a_note_that_cannot_be_read_stays_in_the_history() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, _, _] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    follow(&shell, cx, "to b");
    fs::write(&a, [0xff, 0xfe]).unwrap();
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(path(&shell, cx), b);
    assert!(shell.read_with(cx, |s, _| s.error.is_some()));
    assert_eq!(stacks(&shell, cx), (vec![a.clone()], vec![]));
    fs::write(&a, A).unwrap();
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(path(&shell, cx), a);
}

#[test]
fn the_header_buttons_step_and_are_disabled_with_nothing_to_go_to() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, _, _] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    let (back, forward, minimize) = (
        bounds(cx, "back"),
        bounds(cx, "forward"),
        bounds(cx, "minimize"),
    );
    assert!(back.right() <= forward.left() && forward.right() < minimize.left());
    for b in [back, forward] {
        assert!(b.size.width >= gpui::px(24.) && b.size.height >= gpui::px(24.));
        assert!(b.bottom() <= gpui::px(40.), "in the header");
    }
    press(cx, "back");
    press(cx, "forward");
    assert_eq!(path(&shell, cx), a, "disabled buttons do nothing");
    follow(&shell, cx, "to b");
    press(cx, "back");
    assert_eq!(path(&shell, cx), a);
    press(cx, "forward");
    assert_eq!(path(&shell, cx), b);
}

#[test]
fn each_click_of_a_mouse_side_button_steps_once() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c, _] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    follow(&shell, cx, "to b");
    follow(&shell, cx, "to c");
    let on_page = gpui::point(gpui::px(400.), gpui::px(300.));
    let click = |cx: &mut VisualTestContext, d| {
        let button = MouseButton::Navigate(d);
        cx.simulate_mouse_down(on_page, button, Modifiers::none());
        cx.simulate_mouse_up(on_page, button, Modifiers::none());
        cx.run_until_parked();
    };
    let (back, forward) = (NavigationDirection::Back, NavigationDirection::Forward);
    for (d, to) in [(back, &b), (back, &a), (forward, &b), (forward, &c)] {
        click(cx, d);
        assert_eq!(&path(&shell, cx), to, "one click, one step {d:?}");
    }
    assert_eq!(stacks(&shell, cx), (vec![a, b], vec![]));
}

#[test]
fn the_tooltips_name_the_action_and_its_key() {
    assert_eq!(
        &*about(Step::Back),
        &format!("Back ({})", shortcut(Step::Back))
    );
    assert_eq!(
        &*about(Step::Forward),
        &format!("Forward ({})", shortcut(Step::Forward))
    );
    if !cfg!(target_os = "macos") {
        assert_eq!(&*about(Step::Back), "Back (Alt+Left)");
        assert_eq!(&*about(Step::Forward), "Forward (Alt+Right)");
    }
}

/// WCAG contrast of two opaque colors.
fn contrast(a: gpui::Hsla, b: gpui::Hsla) -> f32 {
    let lin = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = |c: gpui::Hsla| {
        let c = gpui::Rgba::from(c);
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Press and release `name`: a button clicks on the release.
pub(super) fn key(cx: &mut VisualTestContext, name: &str) {
    let keystroke = gpui::Keystroke::parse(name).unwrap();
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

pub(super) fn focused(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<Control> {
    let _ = shell;
    let frame = super::tests::frame(cx);
    cx.update(|window, cx| {
        let f = frame.read(cx);
        Control::ALL
            .into_iter()
            .find(|c| f.focus_of(*c).is_focused(window))
    })
}

#[test]
fn f6_reaches_the_header_whose_buttons_show_a_ring_and_work_from_the_keys() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, _, _] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    cx.simulate_keystrokes("f6");
    assert_eq!(
        focused(&shell, cx),
        Some(Control::Minimize),
        "skips disabled buttons"
    );
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused(&shell, cx), Some(Control::Close), "wraps around");
    cx.simulate_keystrokes("escape");
    assert_eq!(focused(&shell, cx), None);
    follow(&shell, cx, "to b");
    cx.simulate_keystrokes("f6");
    assert_eq!(focused(&shell, cx), Some(Control::Back));
    let ring = cx.update(|_, cx| {
        (cx.global::<Controls>().marks.iter().rev())
            .find(|(name, mark)| name.as_ref() == "back" && mark.ring)
            .map(|(_, mark)| (mark.color, mark.ground))
    });
    let (color, ground) = ring.expect("a focus ring on Back");
    assert!(contrast(color, ground) >= 3., "the ring has 3:1");
    key(cx, "enter");
    assert_eq!(path(&shell, cx), a);
    cx.simulate_keystrokes("f6");
    assert_eq!(
        focused(&shell, cx),
        Some(Control::Forward),
        "past Back, which does nothing"
    );
    key(cx, "space");
    assert_eq!(path(&shell, cx), b);
    cx.simulate_keystrokes("f6 f6");
    assert_eq!(focused(&shell, cx), None, "F6 again goes back to the page");
}

#[test]
fn the_step_keys_and_f6_mean_nothing_to_the_page() {
    for mac in [false, true] {
        let app = app();
        app.update(|cx| {
            note_page::bind_keys_for(cx, mac);
            for key in step_keys(mac).into_iter().chain(["f6"]) {
                let input = gpui::Keystroke::parse(key).unwrap();
                let taken = cx.all_bindings_for_input(&[input]);
                assert!(taken.is_empty(), "the page binds {key} (mac: {mac})");
            }
        });
    }
}

/// Rest the pointer on control `name` long enough for its tooltip, and check that the tooltip says `says`.
fn tip_on(cx: &mut VisualTestContext, name: &str, says: &str) {
    let at = bounds(cx, name).center();
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    let shown = format!("tooltip: {says}");
    assert!(
        cx.update(|_, cx| Controls::shows(cx, &shown)),
        "{name} shows the tooltip {says:?}"
    );
}

#[test]
fn back_forward_and_the_link_bar_name_their_keys_in_their_tooltips() {
    let dir = tempfile::tempdir().unwrap();
    let [a, _, _, _] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a);
    let page = shell.read_with(cx, |s, _| s.page.clone());
    page.update(cx, |p, cx| p.set_caret(A.find("to b").unwrap(), cx));
    cx.run_until_parked();
    let m = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    tip_on(cx, "link-open", &format!("Open link ({m}+Enter)"));
    tip_on(cx, "link-copy", &format!("Copy link ({m}+Shift+C)"));
    tip_on(cx, "link-edit", &format!("Change target ({m}+K)"));
    tip_on(cx, "link-remove", &format!("Remove link ({m}+Shift+K)"));
    follow(&shell, cx, "to b");
    tip_on(cx, "back", &about(Step::Back));
    cx.simulate_keystrokes(step_key(Step::Back));
    tip_on(cx, "forward", &about(Step::Forward));
}

#[test]
fn a_header_press_leaves_the_focus_on_the_page_or_the_next_button_that_works() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c, _] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    follow(&shell, cx, "to b");
    follow(&shell, cx, "to c");
    let page_focused = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let page = shell.read(cx).page.clone();
            gpui::Focusable::focus_handle(page.read(cx), cx).is_focused(window)
        })
    };
    cx.simulate_keystrokes("f6");
    key(cx, "enter");
    assert_eq!(path(&shell, cx), b);
    assert!(
        page_focused(cx),
        "a step puts the focus on the page it opens"
    );
    fs::remove_file(&a).unwrap();
    cx.simulate_keystrokes("f6");
    assert_eq!(focused(&shell, cx), Some(Control::Back));
    key(cx, "enter");
    assert_eq!(path(&shell, cx), b, "a is gone");
    assert_eq!(enabled(&shell, cx), (false, true));
    assert_eq!(
        focused(&shell, cx),
        Some(Control::Forward),
        "the focus moves on from the button that went disabled"
    );
    key(cx, "enter");
    assert_eq!(path(&shell, cx), c);
}

#[cfg(unix)]
#[test]
fn a_note_behind_a_closed_folder_stays_in_the_history() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(real(&dir).join(".git")).unwrap();
    let sub = real(&dir).join("sub");
    fs::create_dir(&sub).unwrap();
    let a = sub.join("a.org");
    fs::write(&a, A).unwrap();
    let b = real(&dir).join("b.org");
    fs::write(&b, B).unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    follow(&shell, cx, "to b");
    assert_eq!(path(&shell, cx), b);
    let mode = |m| fs::set_permissions(&sub, fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if fs::read_to_string(&a).is_ok() {
        mode(0o755);
        eprintln!("SKIPPED: a closed folder: this user reads through it");
        return;
    }
    cx.simulate_keystrokes(step_key(Step::Back));
    mode(0o755);
    assert_eq!(path(&shell, cx), b);
    assert!(
        shell.read_with(cx, |s, _| s.error.is_some()),
        "the failure shows"
    );
    assert_eq!(
        stacks(&shell, cx),
        (vec![a.clone()], vec![]),
        "the visit stays"
    );
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(path(&shell, cx), a);
}

#[test]
fn a_link_to_where_the_caret_is_changes_no_history() {
    let dir = tempfile::tempdir().unwrap();
    let [_, b, _, _] = chain(&real(&dir));
    let s = real(&dir).join("s.org");
    let own =
        "[[file:s.org][me]] [[id:h][head]] [[id:b][to b]].\n* H\n:PROPERTIES:\n:ID: h\n:END:\n";
    fs::write(&s, own).unwrap();
    let mut app = app();
    let (shell, cx) = open(&mut app, s.clone());
    follow(&shell, cx, "to b");
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(stacks(&shell, cx), (vec![], vec![b.clone()]));
    let again = own.replace("me]]", "me again]]");
    fs::write(&s, &again).unwrap();
    let page = shell.read_with(cx, |s, _| s.page.clone());
    page.update(cx, |p, cx| p.set_caret(0, cx));
    cx.simulate_keystrokes(&super::tests::cmd("enter"));
    assert_eq!(
        super::tests::text(&shell, cx),
        again,
        "the link was followed"
    );
    assert_eq!(caret(&shell, cx), 0);
    assert_eq!(
        stacks(&shell, cx),
        (vec![], vec![b]),
        "same note, same caret"
    );
    follow(&shell, cx, "head");
    assert_eq!(caret(&shell, cx), again.find("* H").unwrap());
    assert_eq!(
        stacks(&shell, cx),
        (vec![s.clone()], vec![]),
        "another caret is a visit"
    );
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(path(&shell, cx), s);
}
