pub mod auto_scroll;
pub mod binder;
pub mod button;
pub mod calendar;
pub mod chip;
pub mod clock;
pub mod dropdown;
pub mod edge;
pub mod field;
pub mod icon;
pub mod list;
pub mod look;
pub mod menu;
pub mod modal;
pub mod motion;
pub mod probe;
pub mod prompt;
pub mod prompt_field;
pub mod segmented;
pub mod shape;
pub mod sheet;
pub mod sideways;
pub mod split;
pub mod tooltip;

pub use auto_scroll::{AutoScroll, AutoScrolls};
pub use binder::{Binder, Drops, Eased, Place, Tab, binder};
pub use button::Button;
pub use dropdown::{Dropdown, Item};
pub use edge::{EdgeLine, Opening, edge};
pub use field::{InputEvent, InputState, field};
pub use icon::Icon;
pub use list::{Cell, Column, ListEvent, ListState, LiveOrder, Moves, Remap, Row, list};
pub use modal::{Modal, modal};
pub use motion::{Grip, HoverZone, Pointer, grip, hover_zone, slide_in, track_pointer};
pub use prompt_field::{Check, Hint, PromptEvent, PromptField, prompt_field};
pub use segmented::Segmented;
pub use sheet::{Card, Sheet, sheet};
pub use sideways::sideways;
pub use split::{Split, SplitState, split};

pub use probe::{Controls, Probed};

use gpui::{
    App, BoxShadow, Div, Hsla, InteractiveElement, KeyBinding, ParentElement, Role, SharedString,
    Stateful, StatefulInteractiveElement, Styled, actions, div, point, px,
};

pub fn scrolling(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div().id(id).overflow_y_scroll()
}

pub fn dialog(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).probe(id).role(Role::Dialog).aria_label(label)
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub ink: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub paper: Hsla,
    pub edge: Hsla,
    pub ring: Hsla,
    pub warn: Hsla,
    pub on_accent: Hsla,
    pub hover: Hsla,
    pub range: Hsla,
    pub chosen: (Hsla, Hsla),
    pub font: &'static str,
}

pub fn solid(c: Hsla, under: Hsla) -> Hsla {
    let (f, b) = (gpui::Rgba::from(c), gpui::Rgba::from(under));
    let mix = |x: f32, y: f32| x * f.a + y * (1. - f.a);
    gpui::Rgba {
        r: mix(f.r, b.r),
        g: mix(f.g, b.g),
        b: mix(f.b, b.b),
        a: 1.,
    }
    .into()
}

pub fn lift(p: &Palette) -> Vec<BoxShadow> {
    let shade = |a: f32, y: f32, blur: f32, spread: f32| BoxShadow {
        color: p.ink.opacity(a),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    };
    vec![shade(0.05, 1., 2., 0.), shade(0.07, 4., 10., -2.)]
}

pub const RADIUS: f32 = 6.;
pub const CARD_RADIUS: f32 = 8.;

pub fn raised<E: Styled + ParentElement>(el: E, p: &Palette) -> E {
    raised_at(el, p, RADIUS)
}

pub fn card<E: Styled + ParentElement>(el: E, p: &Palette) -> E {
    raised_at(el, p, CARD_RADIUS)
}

fn raised_at<E: Styled + ParentElement>(el: E, p: &Palette, radius: f32) -> E {
    el.child(look::track_wheel())
        .bg(p.paper)
        .border_1()
        .border_color(p.edge)
        .rounded(px(radius))
        .shadow(lift(p))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
    pub step: Option<std::time::Duration>,
}

actions!(
    ui_kit,
    [
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        PageUp,
        PageDown,
        Home,
        End,
        Pick,
        Close
    ]
);

pub const CONTEXT: &str = "Kit";

pub fn bind_keys(cx: &mut App) {
    look::track_keys(cx);
    let ctx = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("left", Left, ctx),
        KeyBinding::new("right", Right, ctx),
        KeyBinding::new("up", Up, ctx),
        KeyBinding::new("down", Down, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("shift-up", SelectUp, ctx),
        KeyBinding::new("shift-down", SelectDown, ctx),
        KeyBinding::new("pageup", PageUp, ctx),
        KeyBinding::new("pagedown", PageDown, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("end", End, ctx),
        KeyBinding::new("enter", Pick, ctx),
        KeyBinding::new("space", Pick, ctx),
    ]);
    let list = Some(dropdown::LIST);
    cx.bind_keys([
        KeyBinding::new("up", Up, list),
        KeyBinding::new("down", Down, list),
        KeyBinding::new("enter", Pick, list),
        KeyBinding::new("space", Pick, list),
        KeyBinding::new("escape", Close, list),
        KeyBinding::new("down", Down, Some(dropdown::DROPDOWN)),
        KeyBinding::new("enter", gpui::NoAction, Some(button::BUTTON)),
        KeyBinding::new("space", gpui::NoAction, Some(button::BUTTON)),
        KeyBinding::new("left", Left, Some(segmented::SEGMENTS)),
        KeyBinding::new("right", Right, Some(segmented::SEGMENTS)),
        KeyBinding::new("enter", list::Open, Some(list::LIST)),
        KeyBinding::new("f2", list::Rename, Some(list::LIST)),
        KeyBinding::new("delete", list::Remove, Some(list::LIST)),
        KeyBinding::new("shift-f10", list::Menu, Some(list::LIST)),
        KeyBinding::new("secondary-x", list::Cut, Some(list::LIST)),
        KeyBinding::new("secondary-c", list::Copy, Some(list::LIST)),
        KeyBinding::new("secondary-v", list::Paste, Some(list::LIST)),
        KeyBinding::new("escape", list::Uncut, Some(list::LIST)),
        KeyBinding::new("enter", prompt::Confirm, Some(prompt::PROMPT)),
        KeyBinding::new("escape", prompt::Dismiss, Some(prompt::PROMPT)),
        KeyBinding::new("tab", prompt::Next, Some(prompt::PROMPT)),
        KeyBinding::new("right", prompt::Next, Some(prompt::PROMPT)),
        KeyBinding::new("shift-tab", prompt::Prev, Some(prompt::PROMPT)),
        KeyBinding::new("left", prompt::Prev, Some(prompt::PROMPT)),
        KeyBinding::new("escape", modal::Dismiss, Some(modal::MODAL)),
        KeyBinding::new("tab", modal::Next, Some(modal::MODAL)),
        KeyBinding::new("shift-tab", modal::Prev, Some(modal::MODAL)),
    ]);
}
