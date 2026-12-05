//! The dashboard in a note window: behind the first note, in front of the note the mark was pressed on, and opening
//! notes in this window at their carets.
use super::Shell;
use super::header::Control;
use super::history::Step;
use super::nav_tests::{chain, enabled, focused, path, press};
use super::registry::set_recent;
use super::tests::{app, caret, follow, open, real, step_key};
use gpui::{Entity, VisualTestContext};
use runtime::{CanonicalPath, RecentNote};

fn on_desk(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    shell.read_with(cx, |s, _| s.desk.is_some())
}

#[test]
fn back_from_the_first_note_shows_the_dashboard_and_forward_returns_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let [a, ..] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    let at = follow(&shell, cx, "to b") - 1;
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(path(&shell, cx), a);
    cx.simulate_keystrokes(step_key(Step::Back));
    assert!(
        on_desk(&shell, cx),
        "the dashboard is behind the first note"
    );
    assert_eq!(enabled(&shell, cx), (false, true), "only Forward leaves it");
    cx.simulate_keystrokes(step_key(Step::Back));
    assert!(on_desk(&shell, cx), "nothing is behind the dashboard");
    cx.simulate_keystrokes(step_key(Step::Forward));
    assert!(!on_desk(&shell, cx));
    assert_eq!(path(&shell, cx), a);
    assert!(caret(&shell, cx) >= at, "the note is as it was left");
}

#[test]
fn the_mark_puts_the_dashboard_in_front_of_the_note_and_back_returns_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, ..] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    follow(&shell, cx, "to b");
    press(cx, Control::Home.id());
    assert!(on_desk(&shell, cx));
    assert_eq!(enabled(&shell, cx), (true, false), "only Back leaves it");
    cx.simulate_keystrokes("f6");
    assert_eq!(
        focused(&shell, cx),
        Some(Control::Back),
        "F6 skips the mark that is off"
    );
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(step_key(Step::Back));
    assert!(!on_desk(&shell, cx));
    assert_eq!(path(&shell, cx), b);
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(path(&shell, cx), a, "the history is as it was");
}

#[test]
fn a_note_opened_from_the_dashboard_opens_here_at_its_caret_and_back_returns() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, ..] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    let remembered = RecentNote {
        path: CanonicalPath::resolve(&b).unwrap(),
        caret: 7,
    };
    cx.update(|_, cx| {
        let mut recent = super::registry::recent_notes(cx);
        recent.push(remembered);
        set_recent(recent, cx);
    });
    press(cx, Control::Home.id());
    assert!(on_desk(&shell, cx));
    press(cx, "recent-1");
    assert!(!on_desk(&shell, cx));
    assert_eq!(path(&shell, cx), b, "opened in this window");
    assert_eq!(caret(&shell, cx), 7, "where its caret was");
    assert_eq!(cx.update(|_, cx| cx.windows().len()), 1);
    cx.simulate_keystrokes(step_key(Step::Back));
    assert_eq!(path(&shell, cx), a);
}

#[test]
fn back_leaves_a_notebooks_page_then_the_dashboard() {
    let dir = tempfile::tempdir().unwrap();
    let [a, ..] = chain(&real(&dir));
    let mut app = app();
    let (shell, cx) = open(&mut app, a.clone());
    press(cx, Control::Home.id());
    press(cx, "notebook-0");
    let in_notebook = |shell: &Entity<Shell>, cx: &mut VisualTestContext| {
        shell.read_with(cx, |s, cx| {
            s.desk
                .as_ref()
                .is_some_and(|d| d.view.read(cx).in_notebook())
        })
    };
    assert!(in_notebook(&shell, cx));
    assert_eq!(enabled(&shell, cx), (true, false));
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(step_key(Step::Back));
    assert!(
        on_desk(&shell, cx) && !in_notebook(&shell, cx),
        "Back to the dashboard first"
    );
    cx.simulate_keystrokes(step_key(Step::Back));
    assert!(!on_desk(&shell, cx));
    assert_eq!(path(&shell, cx), a, "then to the note");
}
