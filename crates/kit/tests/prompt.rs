//! The app's own dialog for `window.prompt`: answers by click, Enter and Escape, and the main answer last.
use futures::channel::oneshot;
use gpui::{
    KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, ParentElement, PromptLevel, Render, Styled,
    TestAppContext, VisualTestContext, Window, div, hsla, px, size,
};
use ui_kit::{Controls, Palette};

fn palette() -> Palette {
    let grey = hsla(0., 0., 0.5, 1.);
    Palette {
        ink: hsla(0., 0., 0.1, 1.),
        muted: grey,
        faint: grey,
        accent: hsla(0.05, 0.6, 0.4, 1.),
        paper: hsla(0., 0., 1., 1.),
        edge: hsla(0., 0., 0.9, 1.),
        ring: hsla(0.05, 0.6, 0.4, 1.),
        on_accent: hsla(0., 0., 1., 1.),
        hover: hsla(0., 0., 0.94, 1.),
        range: grey,
        chosen: (hsla(0.05, 0.55, 0.32, 1.), hsla(0.05, 0.6, 0.93, 1.)),
        font: "Noto Sans",
    }
}

struct Page;

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        div().size_full().child("A page under the dialog")
    }
}

/// A window asking `answers`, with the app's dialog installed.
fn ask(cx: &mut TestAppContext, answers: &[&str]) -> (oneshot::Receiver<usize>, VisualTestContext) {
    cx.update(|cx| {
        ui_kit::bind_keys(cx);
        ui_kit::prompt::install(|_| palette(), cx);
    });
    let (_, vcx) = cx.add_window_view(|_, _| Page);
    vcx.simulate_resize(size(px(600.), px(400.)));
    let answers = answers.to_vec();
    let rx = vcx.update(|window, cx| {
        let detail =
            "Its folder and notes stay where they are. Only the list in config.toml changes.";
        window.prompt(
            PromptLevel::Warning,
            "Remove docs from your notebooks?",
            Some(detail),
            &answers,
            cx,
        )
    });
    vcx.run_until_parked();
    (rx, vcx.clone())
}

fn answered(rx: &mut oneshot::Receiver<usize>, cx: &mut VisualTestContext) -> Option<usize> {
    cx.run_until_parked();
    rx.try_recv().ok().flatten()
}

/// Press and let go of `key`, as a person does: a focused button acts when the key comes up.
fn press(cx: &mut VisualTestContext, key: &str) {
    let keystroke = Keystroke::parse(key).unwrap();
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
}

fn shown(cx: &mut VisualTestContext, name: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.run_until_parked();
    cx.update(|_, cx| Controls::get(cx, name))
}

#[gpui::test]
fn a_click_gives_its_answer_and_the_main_answer_is_last(cx: &mut TestAppContext) {
    let (mut rx, mut cx) = ask(cx, &["Remove", "Cancel"]);
    let (main, other) = (
        shown(&mut cx, "prompt-0").unwrap(),
        shown(&mut cx, "prompt-1").unwrap(),
    );
    assert!(
        main.left() > other.right(),
        "the main answer sits at the right end"
    );
    cx.simulate_click(other.center(), Modifiers::none());
    assert_eq!(answered(&mut rx, &mut cx), Some(1));
}

#[gpui::test]
fn enter_gives_the_main_answer(cx: &mut TestAppContext) {
    let (mut rx, mut cx) = ask(cx, &["Remove", "Cancel"]);
    cx.simulate_keystrokes("enter");
    assert_eq!(answered(&mut rx, &mut cx), Some(0));
}

#[gpui::test]
fn escape_gives_the_cancel_answer(cx: &mut TestAppContext) {
    let (mut rx, mut cx) = ask(cx, &["Keep mine", "Discard mine", "Cancel"]);
    cx.simulate_keystrokes("escape");
    assert_eq!(answered(&mut rx, &mut cx), Some(2));
}

#[gpui::test]
fn with_no_cancel_answer_escape_leaves_the_question_open(cx: &mut TestAppContext) {
    let (mut rx, mut cx) = ask(cx, &["Try again", "Discard mine"]);
    cx.simulate_keystrokes("escape");
    assert_eq!(answered(&mut rx, &mut cx), None);
    assert!(shown(&mut cx, "prompt-0").is_some(), "the dialog stays");
}

#[gpui::test]
fn enter_on_a_button_reached_by_tab_gives_that_button(cx: &mut TestAppContext) {
    let (mut rx, mut cx) = ask(cx, &["Remove", "Cancel"]);
    cx.simulate_keystrokes("tab");
    press(&mut cx, "enter");
    assert_eq!(
        answered(&mut rx, &mut cx),
        Some(1),
        "Tab reaches Cancel first, and Enter presses it"
    );
}

#[gpui::test]
fn the_keys_move_among_the_dialogs_buttons_only_and_wrap(cx: &mut TestAppContext) {
    let (mut rx, mut cx) = ask(cx, &["Remove", "Cancel"]);
    cx.simulate_keystrokes("tab tab tab");
    press(&mut cx, "enter");
    assert_eq!(
        answered(&mut rx, &mut cx),
        Some(1),
        "Cancel, Remove, then Cancel again"
    );
}

#[gpui::test]
fn shift_tab_from_the_question_reaches_the_main_answer(cx: &mut TestAppContext) {
    let (mut rx, mut cx) = ask(cx, &["Remove", "Cancel"]);
    cx.simulate_keystrokes("shift-tab");
    press(&mut cx, "enter");
    assert_eq!(answered(&mut rx, &mut cx), Some(0));
}
