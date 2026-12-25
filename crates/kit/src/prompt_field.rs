use crate::field::apply_style;
use crate::{Icon, InputEvent, InputState, Palette, Probed};
use gpui::{
    AnyElement, App, AppContext, AvailableSpace, Bounds, Context, Entity, EventEmitter,
    FocusHandle, Focusable, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce,
    SharedString, Styled, Subscription, Window, canvas, div, point, prelude::FluentBuilder, px,
    size,
};
use gpui_base::input::{Escape, Input};
use std::rc::Rc;

pub type Check = Rc<dyn Fn(&str, &App) -> Result<(), SharedString>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptEvent {
    Commit(String),
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub what: SharedString,
    pub commit: SharedString,
    pub cancel: SharedString,
    pub blur_cancels: bool,
}

impl Hint {
    pub fn new(
        what: impl Into<SharedString>,
        commit: impl Into<SharedString>,
        cancel: impl Into<SharedString>,
    ) -> Self {
        Hint {
            what: what.into(),
            commit: commit.into(),
            cancel: cancel.into(),
            blur_cancels: false,
        }
    }

    pub fn cancel_on_blur(self) -> Self {
        Hint {
            blur_cancels: true,
            ..self
        }
    }

    pub fn keys(&self) -> SharedString {
        format!("Enter {}, Escape {}", self.commit, self.cancel).into()
    }
}

pub struct PromptField {
    input: Entity<InputState>,
    hint: Hint,
    error: Option<SharedString>,
    check: Check,
    done: bool,
    waiting: bool,
    _events: Subscription,
}

impl EventEmitter<PromptEvent> for PromptField {}

impl Focusable for PromptField {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl PromptField {
    pub fn new(
        text: &str,
        hint: Hint,
        check: Check,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let what = hint.what.clone();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(what));
        input.update(cx, |f, cx| {
            f.set_value(text.to_owned(), window, cx);
            f.focus(window, cx);
            f.select_all(window, cx);
        });
        let _events = cx.subscribe_in(
            &input,
            window,
            |f, input, e: &InputEvent, window, cx| match e {
                InputEvent::Blur if f.hint.blur_cancels => {
                    if window.is_window_active() {
                        f.cancel(cx);
                    }
                }
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    let give_up = matches!(e, InputEvent::Blur) && window.is_window_active();
                    f.commit(input.read(cx).value().trim().to_owned(), give_up, cx);
                }
                InputEvent::Change => {
                    let value = input.read(cx).value().trim().to_owned();
                    let error = (!value.is_empty()).then(|| (f.check)(&value, cx).err());
                    f.show(error.flatten(), cx);
                }
                _ => {}
            },
        );
        PromptField {
            input,
            hint,
            error: None,
            check,
            done: false,
            waiting: false,
            _events,
        }
    }

    pub fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    fn show(&mut self, error: Option<SharedString>, cx: &mut Context<Self>) {
        self.error = error;
        cx.notify();
    }

    fn commit(&mut self, value: String, give_up: bool, cx: &mut Context<Self>) {
        if self.done {
            return;
        }
        if value.is_empty() {
            return self.cancel(cx);
        }
        match (self.check)(&value, cx) {
            Ok(()) => {
                self.waiting = true;
                self.input.update(cx, |i, cx| i.set_readonly(true, cx));
                self.end(PromptEvent::Commit(value), cx)
            }
            Err(_) if give_up => self.cancel(cx),
            Err(e) => self.show(Some(e), cx),
        }
    }

    pub fn waiting(&self) -> bool {
        self.waiting
    }

    pub fn refuse(&mut self, error: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        (self.done, self.waiting) = (false, false);
        self.input.update(cx, |i, cx| {
            i.set_readonly(false, cx);
            i.focus(window, cx);
        });
        self.show(Some(error), cx);
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.end(PromptEvent::Cancel, cx);
    }

    fn end(&mut self, event: PromptEvent, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.done, true) {
            cx.emit(event);
        }
    }
}

const PAD: f32 = 3.;
const BORDER: f32 = 1.;
const ERROR_GAP: f32 = 1.;
const ERROR_TEXT: f32 = 11.;

pub fn prompt_field(state: &Entity<PromptField>, p: &Palette) -> PromptView {
    PromptView {
        state: state.clone(),
        p: *p,
    }
}

#[derive(IntoElement)]
pub struct PromptView {
    state: Entity<PromptField>,
    p: Palette,
}

impl RenderOnce for PromptView {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (p, f) = (&self.p, self.state.read(cx));
        let (input, hint, error) = (f.input.clone(), f.hint.clone(), f.error.clone());
        let empty = input.read(cx).value().is_empty();
        apply_style(&input, p, cx);
        let weak = self.state.downgrade();
        div()
            .relative()
            .flex_1()
            .min_w(px(80.))
            .max_w(px(420.))
            .h(px(22.))
            .ml(px(-(PAD + BORDER)))
            .px(px(PAD))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(4.))
            .border_1()
            .border_color(p.ring)
            .bg(p.paper)
            .font_family(p.font)
            .text_size(px(13.))
            .text_color(p.ink)
            .on_action(move |_: &Escape, _, cx| _ = weak.update(cx, |f, cx| f.cancel(cx)))
            .child(div().flex_1().min_w_0().child(Input::new(&input)))
            .child(keys(&hint, empty, p))
            .children(error.map(|e| error_beside(e, *p)))
            .probe("prompt-field")
    }
}

fn keys(hint: &Hint, words: bool, p: &Palette) -> impl IntoElement {
    let key = |mark: AnyElement, what: &SharedString| {
        div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(mark)
            .when(words, |d| d.child(what.clone()))
    };
    let enter = Icon::CornerDownLeft.draw(11., p.muted).into_any_element();
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(10.))
        .text_color(p.muted)
        .whitespace_nowrap()
        .child(key(enter, &hint.commit))
        .child(key(keycap("Esc", p).into_any_element(), &hint.cancel))
        .texted("prompt-field-keys", hint.keys())
}

fn keycap(key: &'static str, p: &Palette) -> impl IntoElement {
    div()
        .flex_none()
        .px(px(2.))
        .rounded(px(3.))
        .border_1()
        .border_color(p.muted.opacity(0.6))
        .text_size(px(9.))
        .line_height(px(12.))
        .child(key)
}

fn error_beside(error: SharedString, p: Palette) -> impl IntoElement {
    canvas(
        move |inner, window, cx| {
            place_error(error, inner.dilate(px(BORDER)), &p, window, cx);
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn place_error(
    error: SharedString,
    field: Bounds<Pixels>,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
) {
    let mask = window.content_mask();
    let (top, bottom) = (mask.bounds.top(), mask.bounds.bottom());
    let (over, under) = (field.top() - px(ERROR_GAP), field.bottom() + px(ERROR_GAP));
    let (above, below) = (over - top, bottom - under);
    let room = above.max(below);
    let space = size(
        AvailableSpace::Definite(field.size.width),
        AvailableSpace::MaxContent,
    );
    let mut line = error_line(error.clone(), None, p);
    let mut height = line.layout_as_root(space, window, cx).height;
    if height > room {
        let tall = window.text_style().line_height;
        let tall = window.pixel_snap(tall.to_pixels(px(ERROR_TEXT).into(), window.rem_size()));
        let lines = ((room - px(2. * (PAD + BORDER))) / tall).max(1.) as usize;
        line = error_line(error, Some(lines), p);
        height = line.layout_as_root(space, window, cx).height;
    }
    let y = match height <= below || above <= below {
        true => under,
        false => over - height,
    };
    let at = point(field.left(), y.min(bottom - height).max(top));
    window.defer_draw(line, at, 1, Some(mask));
}

fn error_line(error: SharedString, lines: Option<usize>, p: &Palette) -> AnyElement {
    div()
        .px(px(PAD))
        .py(px(PAD))
        .rounded(px(4.))
        .border_1()
        .border_color(p.ring)
        .bg(p.paper)
        .text_size(px(ERROR_TEXT))
        .text_color(p.warn)
        .whitespace_normal()
        .when_some(lines, |d, n| d.line_clamp(n).text_ellipsis())
        .child(error.clone())
        .texted("prompt-field-error", error)
        .into_any_element()
}
