//! A one-line text field: GPUI Kit's headless input, framed in the palette, with the focus ring while it has the keys.
use crate::Palette;
use gpui::{App, Entity, Focusable, IntoElement, ParentElement, Styled, Window, div, px};
/// The field's Escape, which it passes on when it has nothing of its own to undo, such as a selection.
pub use gpui_base::input::Escape;
use gpui_base::input::Input;
pub use gpui_base::input::{InputEvent, InputState};

/// The field for `state`, in the colours and face of `p`.
pub fn field(
    state: &Entity<InputState>,
    p: &Palette,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    div()
        .w_full()
        .h(px(30.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(crate::RADIUS))
        .border_1()
        .border_color(if focused { p.ring } else { p.edge })
        .bg(p.paper)
        .font_family(p.font)
        .text_size(px(13.))
        .text_color(p.ink)
        .child(Input::new(state))
}
