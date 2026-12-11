mod support;
use gpui::Focusable;
use gpui::{
    AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    Render, Styled, TestAppContext, VisualTestContext, Window, div, px, size,
};
use std::rc::Rc;
use support::{drawn, palette};
use ui_kit::{
    Check, Controls, Hint, InputEvent, InputState, PromptEvent, PromptField, field, prompt_field,
};

struct Harness {
    input: Entity<InputState>,
    changes: usize,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(field(&self.input, &palette(), window, cx))
    }
}

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_base::init(cx);
        ui_kit::bind_keys(cx);
    });
}

#[gpui::test]
fn typing_in_the_field_changes_its_value_and_says_so(cx: &mut TestAppContext) {
    init(cx);
    let (h, cx) = cx.add_window_view(|window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter"));
        cx.subscribe(&input, |h: &mut Harness, _, e: &InputEvent, _| {
            if matches!(e, InputEvent::Change) {
                h.changes += 1;
            }
        })
        .detach();
        input.update(cx, |i, cx| i.focus(window, cx));
        Harness { input, changes: 0 }
    });
    cx.simulate_resize(size(px(300.), px(100.)));
    cx.simulate_input("oat");
    cx.run_until_parked();
    let (value, changes) = h.read_with(cx, |h, cx| (h.input.read(cx).value(), h.changes));
    assert_eq!(value.as_ref(), "oat");
    assert_eq!(changes, 3);
}

struct Asking {
    field: Entity<PromptField>,
    elsewhere: FocusHandle,
    events: Vec<PromptEvent>,
}

impl Render for Asking {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Controls::clear(cx);
        div()
            .size_full()
            .flex()
            .child(prompt_field(&self.field, &palette()))
            .child(div().track_focus(&self.elsewhere))
    }
}

fn ask<'a>(
    cx: &'a mut TestAppContext,
    text: &str,
    hint: Hint,
    check: Check,
) -> (Entity<Asking>, &'a mut VisualTestContext) {
    init(cx);
    let (h, cx) = cx.add_window_view(|window, cx| {
        let field = cx.new(|cx| PromptField::new(text, hint, check, window, cx));
        cx.subscribe(&field, |h: &mut Asking, _, e: &PromptEvent, _| {
            h.events.push(e.clone())
        })
        .detach();
        let elsewhere = cx.focus_handle();
        Asking {
            field,
            elsewhere,
            events: Vec::new(),
        }
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(size(px(400.), px(100.)));
    cx.run_until_parked();
    (h, cx)
}

fn text(cx: &mut VisualTestContext, name: &str) -> Option<String> {
    drawn(cx, name);
    cx.update(|_, cx| {
        let c = cx.global::<Controls>();
        c.texts
            .get(name)
            .filter(|_| c.drawn.contains_key(name))
            .map(|t| t.to_string())
    })
}

fn blur(h: &Entity<Asking>, cx: &mut VisualTestContext) {
    h.update_in(cx, |h, window, cx| window.focus(&h.elsewhere, cx));
    cx.update(|window, _| window.refresh());
}

#[gpui::test]
fn a_prompt_commits_trimmed_on_enter_cancels_on_escape_does_as_asked_on_blur_and_ends_once(
    cx: &mut TestAppContext,
) {
    type Act = fn(&Entity<Asking>, &mut VisualTestContext);
    let away: Act = |_, cx| cx.deactivate_window();
    let new = |what: &str| PromptEvent::Commit(what.into());
    let cases: [(&str, &str, bool, Act, &[PromptEvent]); 9] = [
        (
            "Enter",
            "Old",
            false,
            |_, cx| cx.simulate_keystrokes("N e w enter"),
            &[new("New")],
        ),
        (
            "trimmed",
            "",
            false,
            |_, cx| {
                cx.simulate_input("  Oat  ");
                cx.simulate_keystrokes("enter");
            },
            &[new("Oat")],
        ),
        (
            "empty",
            "Old",
            false,
            |_, cx| cx.simulate_keystrokes("backspace enter"),
            &[new("")],
        ),
        (
            "Escape",
            "Old",
            false,
            |_, cx| cx.simulate_keystrokes("N escape"),
            &[PromptEvent::Cancel],
        ),
        ("blur commits", "Old", false, blur, &[new("Old")]),
        ("blur cancels", "", true, blur, &[PromptEvent::Cancel]),
        (
            "leaving the window commits",
            "Old",
            false,
            away,
            &[new("Old")],
        ),
        ("leaving the window cancels nothing", "", true, away, &[]),
        (
            "once",
            "Old",
            false,
            |h, cx| {
                cx.simulate_keystrokes("O a t enter escape enter");
                blur(h, cx);
            },
            &[new("Oat")],
        ),
    ];
    for (what, start, cancels, act, want) in cases {
        let hint = Hint::new("Name", "rename", "keep");
        let hint = if cancels { hint.cancel_on_blur() } else { hint };
        let (h, cx) = ask(cx, start, hint, Rc::new(|_| Ok(())));
        let keys = |h: &Entity<Asking>, cx: &mut VisualTestContext| {
            h.update_in(cx, |h, window, cx| {
                h.field.focus_handle(cx).is_focused(window)
            })
        };
        assert!(keys(&h, cx), "{what}: a new prompt has the keys");
        act(&h, cx);
        cx.run_until_parked();
        assert_eq!(h.read_with(cx, |h, _| h.events.clone()), want, "{what}");
        if what.starts_with("blur") {
            assert!(!keys(&h, cx), "{what}: a blurred prompt has not");
        }
    }
}

#[gpui::test]
fn a_prompt_shows_its_keys_and_an_error_until_typing_and_commits_again(cx: &mut TestAppContext) {
    let hint = Hint::new("Note title", "create", "discard");
    let (h, cx) = ask(cx, "", hint, Rc::new(|_| Ok(())));
    assert_eq!(
        text(cx, "prompt-field-keys").as_deref(),
        Some("Enter create, Escape discard")
    );
    assert_eq!(text(cx, "prompt-field-error"), None);
    cx.simulate_input("Oat");
    cx.simulate_keystrokes("enter");
    let taken = "a note with that name exists";
    h.update(cx, |h, cx| {
        h.field
            .update(cx, |f, cx| f.set_error(Some(taken.into()), cx))
    });
    assert_eq!(text(cx, "prompt-field-error").as_deref(), Some(taken));
    cx.simulate_keystrokes("s enter");
    assert_eq!(text(cx, "prompt-field-error"), None, "typing clears it");
    let events = h.read_with(cx, |h, _| h.events.clone());
    assert_eq!(
        events,
        [
            PromptEvent::Commit("Oat".into()),
            PromptEvent::Commit("Oats".into())
        ]
    );
}

#[gpui::test]
fn a_check_says_what_is_wrong_as_you_type_and_enter_commits_only_what_passes(
    cx: &mut TestAppContext,
) {
    let new = |what: &str| PromptEvent::Commit(what.into());
    let check: Check = Rc::new(|t| match t {
        "" => Err("A name cannot be empty.".into()),
        "Oat" => Err("Oat is there already".into()),
        _ => Ok(()),
    });
    let taken = Some("Oat is there already");
    let empty = Some("A name cannot be empty.");
    let cases: [(&str, &str, Option<&str>, &[PromptEvent]); 5] = [
        ("nothing wrong yet", "", None, &[]),
        ("failing as typed", "O a t", taken, &[]),
        ("Enter blocked", "O a t enter", taken, &[]),
        ("Enter on a field never typed in", "enter", empty, &[]),
        (
            "fixed and Enter",
            "O a t enter s enter",
            None,
            &[new("Oats")],
        ),
    ];
    for (what, keys, error, want) in cases {
        let hint = Hint::new("Name", "rename", "keep");
        let (h, cx) = ask(cx, "", hint, check.clone());
        if !keys.is_empty() {
            cx.simulate_keystrokes(keys);
        }
        cx.run_until_parked();
        assert_eq!(text(cx, "prompt-field-error").as_deref(), error, "{what}");
        assert_eq!(h.read_with(cx, |h, _| h.events.clone()), want, "{what}");
    }
    type Act = fn(&Entity<Asking>, &mut VisualTestContext);
    let away: Act = |_, cx| cx.deactivate_window();
    let leaves: [(&str, Act, Option<&str>, &[PromptEvent]); 2] = [
        (
            "a blur keeps the old name",
            blur,
            None,
            &[PromptEvent::Cancel],
        ),
        ("leaving the window keeps the field", away, taken, &[]),
    ];
    for (what, leave, error, want) in leaves {
        let hint = Hint::new("Name", "rename", "keep");
        let (h, cx) = ask(cx, "Oat", hint, check.clone());
        leave(&h, cx);
        cx.run_until_parked();
        assert_eq!(text(cx, "prompt-field-error").as_deref(), error, "{what}");
        assert_eq!(h.read_with(cx, |h, _| h.events.clone()), want, "{what}");
    }
}
