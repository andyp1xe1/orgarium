//! A binder: the tabs of its notebooks down the window's left, stacked as the tabs of pages one over the other, and
//! the sheet a tab opens. Each tab is a trapezoid with smooth corners, fixed to the page's side and narrowing toward
//! the window's edge, its name turned up it. The front tab, open or under the pointer, stands out a little further
//! and over its neighbours. A tab whose drawer is open is drawn by [`sheet`] instead, as one shape with the drawer.
use crate::shape::{Corner, corner, smooth, smooth_line};
use crate::sideways::{Reading, turn};
use crate::{Icon, Probed};
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Hsla, InteractiveElement, IntoElement, ParentElement,
    Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement, Styled, Window, canvas,
    div, ease_out_quint, hsla, point, px,
};
use gpui_base::motion::{Transition, transition};
use std::rc::Rc;
use std::time::Duration;

/// The name's size, and the most of its length a tab shows.
pub const TEXT: f32 = 11.;
pub const ROOM: f32 = 110.;
/// The space across a tab on each side of its name, and how much further the front tab stands out.
const ACROSS: f32 = 6.;
const FORWARD: f32 = 5.;
/// The slope of a tab's top and bottom: how far they come in along the tab for each px across it.
const SLOPE: f32 = 0.36;
/// The space along a tab past its slopes, at each end of its name.
const ENDS: f32 = 7.;
/// How far each tab runs under the next.
const OVERLAP: f32 = 5.;
/// The round of a tab's free corners, and of its feet where it runs into its sheet.
const ROUND: f32 = 5.;
const FOOT: f32 = 4.;
/// The side of the icon on a tab with no name.
const ICON: f32 = 13.;
/// How long a tab takes to come forward or go back.
pub const MOVE: Duration = Duration::from_millis(180);

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Hover = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A tab: its name or icon, its colour's deeper shade and pastel, and what it does.
#[derive(Clone)]
pub struct Tab {
    pub id: SharedString,
    pub name: SharedString,
    /// Drawn in place of the name, as on the binder's cover.
    pub icon: Option<Icon>,
    pub tint: (Hsla, Hsla),
    /// Open, or under the pointer: it stands out over its neighbours.
    pub front: bool,
    /// Its drawer is open: [`sheet`] draws it, as one shape with the drawer.
    pub joined: bool,
    /// It is the tab of the page shown: it runs into the page, in the page's colour, in front of the others.
    pub merged: bool,
    pub on_click: Handler,
    pub on_hover: Hover,
}

impl Tab {
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        tint: (Hsla, Hsla),
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        on_hover: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Tab {
            id: id.into(),
            name: name.into(),
            icon: None,
            tint,
            front: false,
            joined: false,
            merged: false,
            on_click: Rc::new(on_click),
            on_hover: Rc::new(on_hover),
        }
    }
}

/// Where a tab lies in its binder: its top and length along the spine, and how far it stands out at rest and in
/// front.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub top: f32,
    pub length: f32,
    pub rest: f32,
    pub forward: f32,
}

impl Place {
    /// How far its top and bottom come in at its free edge, `width` px out.
    pub fn slope(width: f32) -> f32 {
        width * SLOPE
    }
}

/// Where each tab of `tabs` lies, from `top` down, with names drawn in `font`.
pub fn layout(tabs: &[Tab], font: &[u8], top: f32) -> Vec<Place> {
    let mut at = top;
    let mut places = Vec::new();
    for t in tabs {
        let (across, along) = match t.icon {
            Some(_) => (ICON, ICON),
            None => turn(font, &t.name, TEXT, ROOM, Reading::Up)
                .map_or((ICON, ICON), |n| (n.width, n.height)),
        };
        let rest = across + 2. * ACROSS;
        let forward = rest + FORWARD;
        let length = along + 2. * (Place::slope(forward) + ENDS);
        places.push(Place {
            top: at,
            length,
            rest,
            forward,
        });
        at += length - OVERLAP;
    }
    places
}

/// The tabs of a binder, `width` px wide, starting `top` px down, names drawn in `font`; the page's tab in `page`,
/// its fill and its outline.
#[derive(IntoElement)]
pub struct Binder {
    tabs: Vec<Tab>,
    width: f32,
    top: f32,
    font: &'static [u8],
    page: (Hsla, Hsla),
}

pub fn binder(
    tabs: Vec<Tab>,
    width: f32,
    top: f32,
    font: &'static [u8],
    page: (Hsla, Hsla),
) -> Binder {
    Binder {
        tabs,
        width,
        top,
        font,
        page,
    }
}

impl RenderOnce for Binder {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let places = layout(&self.tabs, self.font, self.top);
        // Back to front: the tabs in order, then the page's, then the one under the pointer over them all.
        let rank = |t: &Tab| (t.merged as u8) + 2 * (t.front as u8);
        let mut order: Vec<usize> = (0..self.tabs.len()).collect();
        order.sort_by_key(|i| rank(&self.tabs[*i]));
        let policy = Transition::new(MOVE).ease(ease_out_quint());
        let mut drawn = Vec::new();
        for i in order {
            let (t, p) = (&self.tabs[i], places[i]);
            if t.joined {
                continue;
            }
            let target = if t.front || t.merged {
                p.forward
            } else {
                p.rest
            };
            let w = transition(
                (t.id.clone(), "width"),
                px(target),
                policy.clone(),
                window,
                cx,
            );
            let page = t.merged.then_some(self.page);
            drawn.push(tab(t, p, f32::from(w), self.font, page));
        }
        div().relative().w(px(self.width)).h_full().children(drawn)
    }
}

/// The outline of a tab `w` px out and `p.length` long, fixed on its right at `right`, its top at `top`; with feet
/// when it runs into a sheet.
fn outline(right: f32, top: f32, w: f32, length: f32, feet: bool) -> Vec<Corner> {
    let s = Place::slope(w);
    let foot = if feet { FOOT } else { 0. };
    vec![
        corner(point(px(right), px(top + length)), foot),
        corner(point(px(right - w), px(top + length - s)), ROUND),
        corner(point(px(right - w), px(top + s)), ROUND),
        corner(point(px(right), px(top)), foot),
    ]
}

/// One tab, laid at `p` and `w` px out: its shade and outline, its name, and its click and hover. The page's tab, in
/// `page`'s fill and outline, runs into the page on soft feet, outlined round the tab alone.
fn tab(t: &Tab, p: Place, w: f32, font: &[u8], page: Option<(Hsla, Hsla)>) -> AnyElement {
    let (deep, pastel) = t.tint;
    let front = t.front;
    let paint = canvas(
        |_, _, _| {},
        move |b: Bounds<Pixels>, _, window, _| {
            let (right, top) = (f32::from(b.right()), f32::from(b.top()));
            if let Some((fill, line)) = page {
                let edge = outline(right, top, w, p.length, true);
                // Past the feet the line runs on along the page's edge, so they curve into it, then stops.
                let mut open = vec![corner(point(px(right), px(top + p.length + FOOT * 2.)), 0.)];
                open.extend(edge.iter().copied());
                open.push(corner(point(px(right), px(top - FOOT * 2.)), 0.));
                if let Some(path) = smooth(&edge, None) {
                    window.paint_path(path, fill);
                }
                if let Some(path) = smooth_line(&open, 1.) {
                    window.paint_path(path, line);
                }
                return;
            }
            let edge = outline(right, top, w, p.length, false);
            if front {
                for (dy, a) in [(1.5, 0.07), (3., 0.04)] {
                    let fall: Vec<_> = edge
                        .iter()
                        .map(|c| corner(point(c.at.x, c.at.y + px(dy)), c.radius))
                        .collect();
                    if let Some(path) = smooth(&fall, None) {
                        window.paint_path(path, hsla(0., 0., 0., a));
                    }
                }
            }
            if let Some(path) = smooth(&edge, None) {
                window.paint_path(path, pastel);
            }
            if let Some(path) = smooth(&edge, Some(1.)) {
                window.paint_path(path, deep.opacity(0.28));
            }
        },
    );
    let id = t.id.clone();
    let (click, hover) = (t.on_click.clone(), t.on_hover.clone());
    gpui_base::Button::new(t.id.clone())
        .role(Role::Tab)
        .accessibility_label(t.name.clone())
        .aria_selected(front)
        .focusable(false)
        .tab_stop(false)
        .probe(move || id.clone())
        .absolute()
        .top(px(p.top))
        .right_0()
        .w(px(w))
        .h(px(p.length))
        .child(paint.absolute().size_full())
        .child(label(t, p, w, font, deep))
        .on_click(move |e, window, cx| click(e, window, cx))
        .on_hover(move |over, window, cx| hover(*over, window, cx))
        .into_any_element()
}

/// The name turned up a tab `w` px out, or its icon, in the middle of it.
fn label(t: &Tab, p: Place, w: f32, font: &[u8], color: Hsla) -> AnyElement {
    let inner = match t.icon {
        Some(icon) => Some(icon.draw(ICON, color).into_any_element()),
        None => crate::sideways(font, &t.name, TEXT, ROOM, Reading::Up, color),
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .w(px(w))
        .h(px(p.length))
        .flex()
        .items_center()
        .justify_center()
        .children(inner)
        .into_any_element()
}

/// Where a sheet's card lies in its container: from the left and the top, how wide, and how far from the bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub bottom: f32,
}

/// The sheet a tab opens: one shape with its tab, filled in `fill` and outlined in `edge`, its content laid in
/// `card`. The tab is fixed at the card's left edge at its place; floating, the card's free corners round off and it
/// casts a shadow, docked it lies flat.
#[derive(IntoElement)]
pub struct Sheet {
    tab: Option<(Tab, Place)>,
    card: Card,
    floating: bool,
    fill: Hsla,
    edge: Hsla,
    font: &'static [u8],
    content: Option<AnyElement>,
}

/// The card's round, floating.
const CARD_ROUND: f32 = 9.;

pub fn sheet(
    tab: Option<(Tab, Place)>,
    card: Card,
    floating: bool,
    (fill, edge): (Hsla, Hsla),
    font: &'static [u8],
) -> Sheet {
    Sheet {
        tab,
        card,
        floating,
        fill,
        edge,
        font,
        content: None,
    }
}

impl Sheet {
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }
}

impl RenderOnce for Sheet {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (card, floating, fill, edge) = (self.card, self.floating, self.fill, self.edge);
        let round = if floating { CARD_ROUND } else { 0. };
        let tab = self.tab.clone();
        let paint = canvas(
            |_, _, _| {},
            move |b: Bounds<Pixels>, _, window, _| {
                let (ox, oy) = (f32::from(b.left()), f32::from(b.top()));
                let (l, t) = (ox + card.left, oy + card.top);
                let (r, bot) = (l + card.width, f32::from(b.bottom()) - card.bottom);
                let mut corners = vec![
                    corner(point(px(l), px(t)), 0.),
                    corner(point(px(r), px(t)), round),
                    corner(point(px(r), px(bot)), round),
                    corner(point(px(l), px(bot)), 0.),
                ];
                if let Some((_, p)) = &tab {
                    corners.extend(outline(l, oy + p.top, p.forward, p.length, true));
                }
                if let Some(path) = smooth(&corners, None) {
                    window.paint_path(path, fill);
                }
                if let Some(path) = smooth(&corners, Some(1.)) {
                    window.paint_path(path, edge);
                }
            },
        );
        let shadow = floating.then(|| {
            let fall = gpui::BoxShadow {
                color: hsla(0., 0., 0., 0.12),
                offset: point(px(3.), px(6.)),
                blur_radius: px(20.),
                spread_radius: px(0.),
                inset: false,
            };
            div()
                .absolute()
                .left(px(card.left))
                .top(px(card.top))
                .w(px(card.width))
                .bottom(px(card.bottom))
                .rounded_r(px(round))
                .shadow(vec![fall])
        });
        let tab = self.tab.map(|(t, p)| {
            let (click, hover) = (t.on_click.clone(), t.on_hover.clone());
            let id = t.id.clone();
            gpui_base::Button::new(t.id.clone())
                .role(Role::Tab)
                .accessibility_label(t.name.clone())
                .aria_selected(true)
                .focusable(false)
                .tab_stop(false)
                .probe(move || id.clone())
                .absolute()
                .top(px(p.top))
                .left(px(card.left - p.forward))
                .w(px(p.forward))
                .h(px(p.length))
                .child(label(&t, p, p.forward, self.font, t.tint.0))
                .on_click(move |e, window, cx| click(e, window, cx))
                .on_hover(move |over, window, cx| hover(*over, window, cx))
        });
        let content = div()
            .absolute()
            .left(px(card.left))
            .top(px(card.top))
            .w(px(card.width))
            .bottom(px(card.bottom))
            .rounded_r(px(round))
            .overflow_hidden()
            // A press on the sheet is the sheet's, not the page's under it.
            .occlude()
            .children(self.content);
        div()
            .absolute()
            .size_full()
            .children(shadow)
            .child(paint.absolute().size_full())
            .children(tab)
            .child(content)
    }
}
