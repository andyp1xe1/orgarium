//! The app's own dialog for `window.prompt`: a card over the dimmed window with the question, its detail wrapped
//! under it, and kit buttons. The first answer is the main one, drawn in the accent at the right end; Enter gives
//! it, and Escape gives the cancel answer when there is one. Tab and the arrows move among the dialog's own
//! buttons. On every platform the app's questions look alike.
use crate::{Button, Palette, card};
use gpui::{
    App, AppContext, Context, EventEmitter, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, ParentElement, PromptButton, PromptResponse, Render, SharedString, Styled, Window,
    actions, div, px, relative,
};
use std::rc::Rc;

actions!(kit_prompt, [Confirm, Dismiss, Next, Prev]);

/// Key context of an open dialog.
pub const PROMPT: &str = "KitPrompt";

/// Draw every `window.prompt` as this dialog, in the colours `palette` gives when it is drawn.
pub fn install(palette: impl Fn(&App) -> Palette + 'static, cx: &mut App) {
    let palette: Rc<dyn Fn(&App) -> Palette> = Rc::new(palette);
    cx.set_prompt_builder(
        move |_level, message, detail, answers, handle, window, cx| {
            let palette = Rc::clone(&palette);
            let dialog = cx.new(|cx| Dialog {
                message: message.to_owned().into(),
                detail: detail.map(|d| d.to_owned().into()),
                answers: answers.to_vec(),
                focus: cx.focus_handle(),
                buttons: answers.iter().map(|_| cx.focus_handle()).collect(),
                palette,
            });
            handle.with_view(dialog, window, cx)
        },
    );
}

struct Dialog {
    message: SharedString,
    detail: Option<SharedString>,
    answers: Vec<PromptButton>,
    focus: FocusHandle,
    /// Each answer's button, by the answer's index.
    buttons: Vec<FocusHandle>,
    palette: Rc<dyn Fn(&App) -> Palette>,
}

impl EventEmitter<PromptResponse> for Dialog {}

impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Dialog {
    fn answer(&mut self, index: usize, cx: &mut Context<Self>) {
        cx.emit(PromptResponse(index));
    }

    /// The answer Escape gives: the one marked cancel, if any.
    fn cancel(&self) -> Option<usize> {
        self.answers.iter().position(PromptButton::is_cancel)
    }

    /// The answers left to right: the main one last, at the right end, where the eye ends.
    fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (1..self.answers.len()).collect();
        order.extend((!self.answers.is_empty()).then_some(0));
        order
    }

    /// Move the focus `by` one button either way among the dialog's own, wrapping; from none, to the first or the
    /// last. Focus never leaves for the page under the dialog.
    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let order = self.order();
        let at = order
            .iter()
            .position(|&i| self.buttons[i].is_focused(window));
        let n = order.len() as isize;
        let next = match at {
            Some(k) => (k as isize + by).rem_euclid(n),
            None if by > 0 => 0,
            None => n - 1,
        };
        if let Some(&i) = order.get(next as usize) {
            window.focus(&self.buttons[i], cx);
        }
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = (self.palette)(cx);
        let button = |index: usize, answer: &PromptButton| {
            let b = Button::new(format!("prompt-{index}"), answer.label().clone(), p)
                .track_focus(&self.buttons[index]);
            let b = if index == 0 { b.primary() } else { b };
            b.on_click(cx.listener(move |d, _, _, cx| d.answer(index, cx)))
        };
        let buttons = self
            .order()
            .into_iter()
            .map(|i| button(i, &self.answers[i]));
        let question = card(crate::dialog("prompt", self.message.clone()), &p)
            .w(px(400.))
            .max_w(relative(0.9))
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .font_family(p.font)
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.ink)
                    .child(self.message.clone()),
            )
            .children(
                self.detail
                    .clone()
                    .map(|detail| div().text_size(px(13.)).text_color(p.muted).child(detail)),
            )
            .child(
                div()
                    .pt(px(12.))
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .children(buttons),
            );
        div()
            .key_context(PROMPT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|d, _: &Confirm, _, cx| d.answer(0, cx)))
            .on_action(cx.listener(|d, _: &Dismiss, _, cx| {
                if let Some(cancel) = d.cancel() {
                    d.answer(cancel, cx);
                }
            }))
            .on_action(cx.listener(|d, _: &Next, w, cx| d.step(1, w, cx)))
            .on_action(cx.listener(|d, _: &Prev, w, cx| d.step(-1, w, cx)))
            .occlude()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.ink.opacity(0.22))
            .child(question)
    }
}
