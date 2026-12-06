//! Controls: a calendar derived from GPUI Kit 0.6.6 (Longbridge,
//! Apache-2.0, see NOTICE), a clock-face time picker, and buttons,
//! segmented controls, dropdowns, menus, tooltips, a text field and a
//! list on GPUI Kit's headless parts. Page code builds its controls from these.
pub mod binder;
pub mod button;
pub mod calendar;
pub mod chip;
pub mod clock;
pub mod dropdown;
pub mod field;
pub mod icon;
pub mod list;
pub mod look;
pub mod menu;
pub mod motion;
pub mod probe;
pub mod segmented;
pub mod shape;
pub mod sideways;
pub mod split;
pub mod tooltip;

pub use binder::{Binder, Card, Place, Sheet, Tab, binder, sheet};
pub use button::Button;
pub use dropdown::{Dropdown, Item};
pub use field::{InputEvent, InputState, field};
pub use icon::Icon;
pub use list::{Cell, Column, ListEvent, ListState, Row, list};
pub use motion::{HoverZone, hover_zone, slide_in};
pub use segmented::Segmented;
pub use sideways::sideways;
pub use split::{Split, SplitState, split};

pub use probe::{Controls, Probed};

use gpui::{
    App, BoxShadow, Div, Hsla, InteractiveElement, KeyBinding, ParentElement, Role, SharedString,
    Stateful, StatefulInteractiveElement, Styled, actions, div, point, px,
};

/// A popover card, named `id` and read out as a dialog called `label`.
pub fn dialog(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).probe(id).role(Role::Dialog).aria_label(label)
}

/// Colors and face the pickers draw with, given by the app.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub ink: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub accent: Hsla,
    pub paper: Hsla,
    /// The quiet 1 px border of a popover or a card at rest.
    pub edge: Hsla,
    /// The focus ring: 3:1 against the paper.
    pub ring: Hsla,
    /// Text on the accent color.
    pub on_accent: Hsla,
    /// A segmented control's track and the dial's face.
    pub hover: Hsla,
    /// Days between the ends of a range.
    pub range: Hsla,
    /// A chosen thing, text and background: a soft pastel, as the chips.
    pub chosen: (Hsla, Hsla),
    pub font: &'static str,
}

/// `c` laid over `under` by its alpha, as one opaque color.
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

/// A small soft shadow under a popover, a menu or a tooltip.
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

/// The radius of a popover, a menu, a list, or a tooltip.
pub const RADIUS: f32 = 6.;
/// The radius of a dialog's card, such as the date picker's.
pub const CARD_RADIUS: f32 = 8.;

/// Paper, a quiet 1 px edge, a 6 px radius and a small soft shadow: what a
/// popover sits on. While it shows, the wheel counts as the pointer.
pub fn raised<E: Styled + ParentElement>(el: E, p: &Palette) -> E {
    raised_at(el, p, RADIUS)
}

/// A dialog's card: [`raised`], with the card's radius.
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

/// Transitions between a picker's views. Off by default: a view
/// changes in one frame, with nothing to flicker; an app may turn them on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
    /// Cross-fade when the dial changes between hours and minutes.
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

/// Key context of a focused calendar or clock.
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
    ]);
}
