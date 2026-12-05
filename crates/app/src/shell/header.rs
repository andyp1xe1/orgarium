//! The header's buttons, the same in every window, and how the keyboard reaches them: F6 moves between the page and
//! the header, and Tab and the arrows move between its buttons.
use super::{Shell, history::Step};
use gpui::{
    App, Context, FocusHandle, Focusable, KeyBinding, ParentElement, SharedString, Styled, Window,
    actions, px,
};
use note_page::style;
use ui_kit::{Button, Icon};

actions!(app, [SwitchFocus, FocusPage, NextControl, PrevControl]);

/// Key context of the header.
pub const HEADER: &str = "Header";

/// The header's buttons, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// The mark: the dashboard.
    Home,
    Back,
    Forward,
    Minimize,
    Maximize,
    Close,
}

impl Control {
    pub const ALL: [Control; 6] = [
        Control::Home,
        Control::Back,
        Control::Forward,
        Control::Minimize,
        Control::Maximize,
        Control::Close,
    ];

    /// The button's name, for tests and checks.
    pub fn id(self) -> &'static str {
        match self {
            Control::Home => "dashboard",
            Control::Back => "back",
            Control::Forward => "forward",
            Control::Minimize => "minimize",
            Control::Maximize => "maximize",
            Control::Close => "close",
        }
    }
}

/// A header button: an icon in the header's quiet ink, named `name`. Every window's header is made of these.
pub(crate) fn button(id: &'static str, icon: Icon, name: &'static str, enabled: bool) -> Button {
    let pal = ui_kit::Palette {
        ink: style::muted(),
        ..style::palette()
    };
    Button::new(id, "", pal)
        .icon(icon)
        .label(name)
        .disabled(!enabled)
        .min_w(px(36.))
        .h(px(28.))
}

/// The mark, first in every header: the way to the dashboard, doing nothing while the dashboard is `here`. It is
/// quiet at rest, in the header's grey, and shows the logo's colours on hover: the wires in the accent and the r in
/// the ink, as the banner draws them.
pub(crate) fn mark(here: bool) -> Button {
    use crate::banner::{Ink, MARK_LETTER, MARK_WIRES};
    let layers = |wires: gpui::Hsla, letter: gpui::Hsla| {
        let layer = |bytes: &[u8], ink| {
            gpui::svg()
                .data(bytes)
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .text_color(ink)
        };
        gpui::div()
            .relative()
            .size(px(18.))
            .child(layer(MARK_WIRES, wires))
            .child(layer(MARK_LETTER, letter))
    };
    button(Control::Home.id(), Icon::Square, "Dashboard", !here)
        .body(layers(style::muted(), style::muted()))
        .lit(layers(Ink::Accent.color(), Ink::Text.color()))
        .about("Dashboard")
}

/// The keys of Back and Forward on macOS or on Linux; the page uses Alt with the arrows for words on macOS.
pub fn step_keys(mac: bool) -> [&'static str; 2] {
    if mac {
        ["cmd-[", "cmd-]"]
    } else {
        ["alt-left", "alt-right"]
    }
}

/// The keys of the back and forward steps, as the tooltips name them.
pub fn shortcut(step: Step) -> &'static str {
    match (step, cfg!(target_os = "macos")) {
        (Step::Back, true) => "Cmd+[",
        (Step::Forward, true) => "Cmd+]",
        (Step::Back, false) => "Alt+Left",
        (Step::Forward, false) => "Alt+Right",
    }
}

/// What a button's tooltip says: the action and its key.
pub fn about(step: Step) -> SharedString {
    let name = match step {
        Step::Back => "Back",
        Step::Forward => "Forward",
    };
    format!("{name} ({})", shortcut(step)).into()
}

pub fn bind_keys(cx: &mut App) {
    let ctx = Some(HEADER);
    cx.bind_keys([
        KeyBinding::new("f6", SwitchFocus, None),
        KeyBinding::new("escape", FocusPage, ctx),
        KeyBinding::new("tab", NextControl, ctx),
        KeyBinding::new("right", NextControl, ctx),
        KeyBinding::new("shift-tab", PrevControl, ctx),
        KeyBinding::new("left", PrevControl, ctx),
    ]);
}

impl Shell {
    /// Whether `control` can be pressed now.
    pub fn enabled(&self, control: Control) -> bool {
        match control {
            Control::Home => self.desk.is_none(),
            // Behind the first note is the dashboard, so Back always goes somewhere from a note.
            Control::Back => self.desk.as_ref().is_none_or(|d| d.leave == Step::Back),
            Control::Forward => match &self.desk {
                Some(d) => d.leave == Step::Forward,
                None => self.history.can(Step::Forward),
            },
            _ => true,
        }
    }

    /// The focus handle of `control`.
    pub fn focus_of(&self, control: Control) -> &FocusHandle {
        let i = Control::ALL.iter().position(|c| *c == control).unwrap_or(0);
        &self.controls[i]
    }

    /// The header button with the keyboard focus.
    fn focused(&self, window: &Window) -> Option<Control> {
        Control::ALL
            .into_iter()
            .find(|c| self.focus_of(*c).is_focused(window))
    }

    /// F6: from the page to the header's first button that works, and from the header back to the page; nothing while the page has a menu, the picker, or the link field open, which keep the keys.
    pub fn switch_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.read(cx).is_leased(&self.path) {
            return;
        }
        if self.focused(window).is_some() {
            return self.focus_page(window, cx);
        }
        self.move_focus(0, 1, window, cx);
    }

    /// After the history changed: a focused button that went disabled hands the focus to the next one that works.
    pub fn settle_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused(window).is_some_and(|c| !self.enabled(c)) {
            self.next_control(1, window, cx);
        }
    }

    /// Focus what fills the window: the dashboard while it shows, else the page.
    pub fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.desk {
            Some(desk) => window.focus(&desk.view.focus_handle(cx), cx),
            None => window.focus(&self.page.focus_handle(cx), cx),
        }
        cx.notify();
    }

    /// Move the focus `by` one button either way, skipping disabled ones and wrapping around.
    pub fn next_control(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.focused(window).map_or(0, |c| {
            let i = Control::ALL.iter().position(|x| *x == c).unwrap_or(0);
            i as isize + by
        });
        self.move_focus(at, by, window, cx);
    }

    /// Focus the first enabled button from index `at`, looking `by` one way.
    fn move_focus(&mut self, at: isize, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let n = Control::ALL.len() as isize;
        let found = (0..n)
            .map(|k| Control::ALL[(at + by * k).rem_euclid(n) as usize])
            .find(|c| self.enabled(*c));
        if let Some(c) = found {
            window.focus(&self.focus_of(c).clone(), cx);
            cx.notify();
        }
    }
}
