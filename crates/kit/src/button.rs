//! A button: an action, or one choice among others shown in a pastel tint.
//! Built on GPUI Kit's headless button, which brings focus, Enter and
//! Space, and the accessible role.
use crate::{Icon, Palette, Probed, look, solid, tooltip::tip};
use gpui::{
    AnimationExt, AnyElement, App, ClickEvent, FocusHandle, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, Refineable, RenderOnce, Role, SharedString,
    StatefulInteractiveElement, StyleRefinement, Styled, Window, accesskit::Toggled, div,
    prelude::FluentBuilder, px, transparent_black,
};
use std::rc::Rc;

/// Key context of a focused button: Enter and Space are its own.
pub const BUTTON: &str = "KitButton";

pub(crate) type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub(crate) type Drawn = Rc<dyn Fn(gpui::Bounds<gpui::Pixels>, &mut App)>;

/// How loud a button is: the one main action, or everything else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Quiet,
    Primary,
}

#[derive(IntoElement)]
pub struct Button {
    id: SharedString,
    text: SharedString,
    label: Option<SharedString>,
    about: Option<SharedString>,
    detail: Option<SharedString>,
    icon: Option<Icon>,
    end_icon: Option<(Icon, bool)>,
    tone: Tone,
    pub(crate) on: bool,
    pointed: bool,
    /// Given a chosen state or a list row: keyboard focus shows as a fill, not a ring.
    choice: bool,
    disabled: bool,
    grow: bool,
    expanded: Option<bool>,
    pub(crate) tab_stop: bool,
    focusable: bool,
    pub(crate) role: Role,
    tint: Option<(Hsla, Hsla)>,
    /// What the button sits on, for its focus ring; the paper by default.
    pub(crate) ground: Option<Hsla>,
    palette: Palette,
    pub(crate) focus: Option<FocusHandle>,
    pub(crate) handler: Option<Handler>,
    pub(crate) drawn: Option<Drawn>,
    /// Content in place of the text, such as an app's own mark; give it a `label`.
    body: Option<AnyElement>,
    /// Content drawn over the body while the pointer is on the button.
    lit: Option<AnyElement>,
    style: StyleRefinement,
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Button {
    /// A button named `id` (for tests and checks) showing `text`.
    pub fn new(
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        palette: Palette,
    ) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            label: None,
            about: None,
            detail: None,
            icon: None,
            end_icon: None,
            tone: Tone::Quiet,
            on: false,
            pointed: false,
            choice: false,
            disabled: false,
            grow: false,
            expanded: None,
            tab_stop: true,
            focusable: true,
            role: Role::Button,
            tint: None,
            ground: None,
            palette,
            focus: None,
            handler: None,
            drawn: None,
            body: None,
            lit: None,
            style: StyleRefinement::default(),
        }
    }

    /// Show `body` in place of the text, such as a mark of the app's own. Give it a `label`.
    pub fn body(mut self, body: impl IntoElement) -> Self {
        self.body = Some(body.into_any_element());
        self
    }

    /// Draw `lit` over the body while the pointer is on the button, fading in and out: such as a mark that is quiet
    /// at rest and shows its own colours on hover. Give it the body's shape.
    pub fn lit(mut self, lit: impl IntoElement) -> Self {
        self.lit = Some(lit.into_any_element());
        self
    }

    pub fn primary(mut self) -> Self {
        self.tone = Tone::Primary;
        self
    }

    /// Show it chosen: the current state, a picked option, the open tab.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self.choice = true;
        self
    }

    /// Highlighted by the keyboard in a list.
    pub fn pointed(mut self, pointed: bool) -> Self {
        self.pointed = pointed;
        self.choice = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Share a row's width equally with its siblings.
    pub fn grow(mut self) -> Self {
        self.grow = true;
        self
    }

    /// An icon before the text; with no text, give it a `label`.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// An icon at the right end, such as a dropdown's chevron.
    pub fn end_icon(mut self, icon: Icon) -> Self {
        self.end_icon = Some((icon, true));
        self
    }

    /// The accessible name, when the button shows an icon or a value.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What it does: a tooltip and the accessible description.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = Some(about.into());
        self
    }

    /// Secondary text at the right end.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The tint when chosen: text and background, as the state chips.
    pub fn tint(mut self, tint: (Hsla, Hsla)) -> Self {
        self.tint = Some(tint);
        self
    }

    pub fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    /// For a button that opens a popover: whether it is open; open, it shows no tooltip.
    pub fn expanded(mut self, open: bool) -> Self {
        self.expanded = Some(open);
        self
    }

    /// Whether Tab stops on it; it can still take focus otherwise.
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    /// Whether a press moves focus onto it; a list row leaves it on the list.
    pub fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// What a click, Enter or Space does.
    /// Tell `f` where the button is drawn, each frame.
    pub(crate) fn on_drawn(
        mut self,
        f: impl Fn(gpui::Bounds<gpui::Pixels>, &mut App) + 'static,
    ) -> Self {
        self.drawn = Some(Rc::new(f));
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.handler = Some(Rc::new(f));
        self
    }

    /// The button's mark from the one look, given whether the keyboard is in use and the button has focus.
    fn state(&self, keyboard: bool, focused: bool) -> look::State {
        let quiet = self.tone == Tone::Quiet && !self.disabled;
        look::State {
            chosen: quiet && self.on,
            cursor: quiet && ((self.choice && focused) || (self.pointed && keyboard)),
            hovered: false,
            disabled: false,
        }
    }

    /// Its text, its chosen text and fill, and the cursor's fill: the hover's, as a list's row.
    fn fills(&self) -> look::Fills {
        let p = self.palette;
        let chosen = self.tint.unwrap_or(p.chosen);
        // A choice with its own tint keeps its color when not chosen.
        let text = match (self.tone, self.disabled) {
            (_, true) => p.faint,
            (Tone::Primary, _) => p.on_accent,
            _ if self.tint.is_some() => chosen.0,
            _ => p.ink,
        };
        look::Fills {
            text,
            chosen,
            cursor: look::hover(&p),
        }
    }
}

/// The button's chosen state, as its role reads it out.
fn aria_state(b: gpui_base::Button, role: Role, on: bool) -> gpui_base::Button {
    match role {
        Role::RadioButton | Role::MenuItemRadio => {
            b.aria_toggled(if on { Toggled::True } else { Toggled::False })
        }
        Role::Tab | Role::ListBoxOption => b.aria_selected(on),
        _ => b,
    }
}

type Mark = Option<(Icon, bool)>;

/// GPUI's test window builds no accessibility tree, so the label is recorded as attached.
fn say(
    b: gpui_base::Button,
    (id, text, disabled): (&SharedString, &SharedString, bool),
    label: SharedString,
) -> gpui_base::Button {
    let labels = || crate::probe::Labels {
        text: text.clone(),
        label: label.clone(),
        disabled,
    };
    b.labeled(|| id.clone(), labels).accessibility_label(label)
}

fn content(
    id: &SharedString,
    (text, detail): (SharedString, Option<SharedString>),
    (icon, end): (Option<Icon>, Mark),
    (fg, muted): (Hsla, Hsla),
    size: f32,
) -> (gpui::Div, Option<gpui::Div>, Option<gpui::Svg>) {
    let main = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .when_some(icon, |d, i| d.child(i.draw(size, fg)))
        .when(!text.is_empty(), |d| d.child(text));
    let detail = detail.map(|d| {
        let named = || format!("{id} detail").into();
        div()
            .text_size(px(12.))
            .text_color(muted)
            .inked(named)
            .child(d)
    });
    let end = end.map(|(i, shown)| i.draw(size, if shown { fg } else { transparent_black() }));
    (main, detail, end)
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = self.palette;
        let keyboard = look::keyboard(window, cx);
        let focus = self.focus.clone().unwrap_or_else(|| {
            let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle());
            state.read(cx).clone()
        });
        let ground = self.ground.unwrap_or(p.paper);
        let focused = !self.disabled && self.focusable && keyboard && focus.is_focused(window);
        let (state, fills) = (self.state(keyboard, focused), self.fills());
        let fg = look::shown(state, fills, ground, &p).map_or(fills.text, |(_, t, _)| t);
        let primary = self.tone == Tone::Primary && !self.disabled;
        let bg = if primary {
            p.accent
        } else {
            transparent_black()
        };
        // A plain button has no chosen state, so keyboard focus is its ring.
        let ring = focused && !self.choice;
        let strong = self.on || self.tone == Tone::Primary;
        let label = self.label.clone().unwrap_or_else(|| self.text.clone());
        if !self.text.is_empty() {
            crate::probe::record(cx, |c| {
                c.texts.insert(self.id.clone(), self.text.clone());
            });
        }
        let icon_only = self.text.is_empty() && self.detail.is_none() && self.body.is_none();
        let tip_text = (self.about.clone()).or_else(|| icon_only.then(|| label.clone()));
        let size = if self.grow { 13. } else { 14. };
        let icons = (self.icon, self.end_icon);
        let b = gpui_base::Button::new(self.id.clone()).role(self.role);
        let mut b = say(b, (&self.id, &self.text, self.disabled), label)
            .disabled(self.disabled)
            .tab_stop(self.tab_stop)
            .focusable(self.focusable)
            .when(self.focusable, |b| b.key_context(BUTTON))
            .probe(|| self.id.clone())
            .min_h(px(24.))
            .min_w(px(24.))
            .px(px(match (self.grow, icon_only) {
                (true, _) => 4.,
                (false, true) => 5.,
                (false, false) => 8.,
            }))
            .gap(px(6.))
            .rounded(px(6.))
            .font_family(p.font)
            .text_size(px(if self.grow { 12. } else { 13. }))
            .text_color(fg)
            .bg(bg)
            .when(strong, |b| b.font_weight(FontWeight::MEDIUM))
            .when(primary, |b| {
                let hover = p.accent.opacity(0.85);
                b.hover(move |s| s.bg(hover))
            })
            .when(!self.disabled, |b| b.active(|s| s.opacity(0.8)))
            .when(self.grow, |b| {
                b.flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
            })
            .when(self.focusable, |b| b.track_focus(&focus))
            .when_some(self.expanded, |b, open| b.aria_expanded(open))
            .when_some(self.about.clone(), |b, about| b.aria_description(about))
            .when_some(tip_text, |b, about| {
                let open = self.expanded == Some(true);
                b.when(!open, |b| b.tooltip(tip(about, p)))
            })
            .when_some(self.handler, |b, f| b.on_click(move |e, w, cx| f(e, w, cx)))
            .when_some(self.drawn, |b, f| {
                let at = gpui::canvas(move |bounds, _, cx| f(bounds, cx), |_, _, _, _| {});
                b.child(at.absolute().top_0().left_0().size_full())
            });
        b = aria_state(b, self.role, self.on);
        b.style().refine(&self.style);
        let quiet = self.tone == Tone::Quiet && !self.disabled;
        if quiet {
            b = look::item(b, || self.id.clone(), state, fills, ground, true, &p);
        }
        if ring {
            b = look::ringed(b.bg(solid(bg, ground)), || self.id.clone(), ground, &p);
        }
        if let Some(body) = self.body {
            let lit = self.lit.map(|lit| lit_over(lit, &self.id, window, cx));
            let b = match &lit {
                Some((_, hover)) => {
                    let hover = hover.clone();
                    b.on_hover(move |on, _, cx| hover.update(cx, |h, cx| h.set(*on, cx)))
                }
                None => b,
            };
            let over = lit.and_then(|(over, _)| over);
            return b.child(div().relative().child(body).children(over));
        }
        let shown = (self.text, self.detail);
        let (text, detail, end) = content(&self.id, shown, icons, (fg, p.muted), size);
        b.when(detail.is_some() || end.is_some(), |b| b.justify_between())
            .child(text)
            .children(detail)
            .children(end)
    }
}

/// Whether the pointer is on a button, and whether it has been: its lit layer appears only once hovered, so nothing
/// fades out when the window first draws.
#[derive(Default)]
struct Hover {
    on: bool,
    ever: bool,
}

impl Hover {
    fn set(&mut self, on: bool, cx: &mut gpui::Context<Self>) {
        if self.on != on {
            (self.on, self.ever) = (on, self.ever || on);
            cx.notify();
        }
    }
}

/// How long the lit layer takes to fade in or out.
const FADE: std::time::Duration = std::time::Duration::from_millis(160);

/// `lit` laid over a button's body, fading with the pointer, and the hover state that drives it.
fn lit_over(
    lit: AnyElement,
    id: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> (Option<AnyElement>, gpui::Entity<Hover>) {
    let hover = window.use_keyed_state(SharedString::from(format!("{id}-lit")), cx, |_, _| {
        Hover::default()
    });
    let Hover { on, ever } = *hover.read(cx);
    let over = ever.then(|| {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(lit)
            .with_animation(
                gpui::ElementId::NamedInteger(format!("{id}-fade").into(), on as u64),
                gpui::Animation::new(FADE),
                move |d, t| d.opacity(if on { t } else { 1. - t }),
            )
            .into_any_element()
    });
    (over, hover)
}
