use super::chrome;
use super::dashboard::Dashboard;
use super::frame::{Frame, Shown};
use super::history::Step;
use super::notebook_page::NotebookPage;
use gpui::{
    App, Context, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyBinding,
    ParentElement, SharedString, Styled, Window, actions, div, prelude::FluentBuilder, px,
};
use note_page::style;

actions!(app, [SwitchFocus, FocusPage, NextControl, PrevControl]);

pub(super) const STEPS: f32 = 116.;
const SIDEBAR: f32 = 36.;

pub const HEADER: &str = "Header";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Drawer,
    Back,
    Forward,
    Minimize,
    Maximize,
    Close,
}

impl Control {
    pub const ALL: [Control; 6] = [
        Control::Drawer,
        Control::Back,
        Control::Forward,
        Control::Minimize,
        Control::Maximize,
        Control::Close,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Control::Drawer => "sidebar",
            Control::Back => "back",
            Control::Forward => "forward",
            Control::Minimize => "minimize",
            Control::Maximize => "maximize",
            Control::Close => "close",
        }
    }
}

pub fn home_key(mac: bool) -> &'static str {
    if mac { "cmd-shift-h" } else { "alt-home" }
}

/// Not Ctrl+B: that is bold in the note.
pub fn drawer_key(mac: bool) -> &'static str {
    if mac { "cmd-\\" } else { "ctrl-\\" }
}

/// On macOS the page uses Alt with the arrows for words.
pub fn step_keys(mac: bool) -> [&'static str; 2] {
    if mac {
        ["cmd-[", "cmd-]"]
    } else {
        ["alt-left", "alt-right"]
    }
}

pub fn shortcut(step: Step) -> &'static str {
    match (step, cfg!(target_os = "macos")) {
        (Step::Back, true) => "Cmd+[",
        (Step::Forward, true) => "Cmd+]",
        (Step::Back, false) => "Alt+Left",
        (Step::Forward, false) => "Alt+Right",
    }
}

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

impl Frame {
    pub fn enabled(&self, control: Control) -> bool {
        match control {
            Control::Drawer => self.sidebar_works,
            Control::Back => self.history.can(Step::Back),
            Control::Forward => self.history.can(Step::Forward),
            _ => true,
        }
    }

    pub fn focus_of(&self, control: Control) -> &FocusHandle {
        let i = Control::ALL.iter().position(|c| *c == control).unwrap_or(0);
        &self.controls[i]
    }

    fn focused(&self, window: &Window) -> Option<Control> {
        Control::ALL
            .into_iter()
            .find(|c| self.focus_of(*c).is_focused(window))
    }

    pub fn switch_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Shown::Note(shell) = &self.shown
            && shell.read(cx).is_leased(cx)
        {
            return;
        }
        if self.focused(window).is_some() {
            return self.focus_page(window, cx);
        }
        self.move_focus(0, 1, window, cx);
    }

    pub fn settle_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused(window).is_some_and(|c| !self.enabled(c)) {
            self.next_control(1, window, cx);
        }
    }

    pub fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.shown {
            Shown::Note(shell) => window.focus(&shell.read(cx).page.focus_handle(cx), cx),
            Shown::Dashboard(d) => Dashboard::focus(d, window, cx),
            Shown::Notebook(p) => NotebookPage::focus(p, window, cx),
            Shown::Empty(_) => {}
        }
        cx.notify();
    }

    pub fn next_control(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.focused(window).map_or(0, |c| {
            let i = Control::ALL.iter().position(|x| *x == c).unwrap_or(0);
            i as isize + by
        });
        self.move_focus(at, by, window, cx);
    }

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

impl Frame {
    pub(super) fn control(
        &self,
        control: Control,
        icon: ui_kit::Icon,
        name: &'static str,
    ) -> ui_kit::Button {
        let pal = ui_kit::Palette {
            ink: style::muted(),
            ..style::palette()
        };
        ui_kit::Button::new(control.id(), "", pal)
            .icon(icon)
            .label(name)
            .disabled(!self.enabled(control))
            .track_focus(self.focus_of(control))
            .min_w(px(36.))
            .h(px(28.))
    }

    pub(super) fn steps(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let step = |f: &Self, s: Step, control, icon, name| {
            f.control(control, icon, name)
                .about(about(s))
                .on_click(cx.listener(move |f, _, window, cx| f.step(s, window, cx)))
        };
        let back = step(
            self,
            Step::Back,
            Control::Back,
            ui_kit::Icon::ChevronLeft,
            "Back",
        );
        let forward = step(
            self,
            Step::Forward,
            Control::Forward,
            ui_kit::Icon::ChevronRight,
            "Forward",
        );
        div()
            .flex_none()
            .w(px(STEPS))
            .flex()
            .gap_1()
            .child(div().flex_none().w(px(SIDEBAR)))
            .child(back)
            .child(forward)
    }

    pub(super) fn sidebar_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let key = if cfg!(target_os = "macos") {
            "Cmd+\\"
        } else {
            "Ctrl+\\"
        };
        let button = self
            .control(Control::Drawer, ui_kit::Icon::PanelLeft, "Sidebar")
            .about(format!("Pin or unpin the sidebar ({key})"))
            .on_click(cx.listener(|f, _, window, cx| f.toggle_drawer(window, cx)));
        let area = self.drawer.button.clone();
        let mark = gpui::canvas(move |b, _, _| area.set(Some(b)), |_, _, _, _| {});
        let sidebar = div()
            .relative()
            .child(mark.absolute().size_full())
            .child(button);
        self.header_keys(div(), cx)
            .absolute()
            .left(px(super::spine::WIDTH + 12.))
            .top((chrome::HEADER_HEIGHT - px(28.)) / 2.)
            .child(sidebar)
    }

    pub(super) fn title(&self, named: bool, show_file: bool, cx: &App) -> impl IntoElement + use<> {
        let (title, file) = match &self.shown {
            Shown::Note(shell) => {
                let s = shell.read(cx);
                let title = s.title(cx);
                let stem = s.name();
                let name = s
                    .path
                    .as_path()
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned());
                let file = (show_file && !notebook::stem_matches_title(&stem, &title))
                    .then(|| format!("· {}", name.unwrap_or_else(|| format!("{stem}.org"))));
                (Some(title), file)
            }
            _ => (None, None),
        };
        let title = title.filter(|_| named);
        let file = file.filter(|_| named);
        chrome::drag_area()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .gap_2()
            .items_center()
            .text_color(style::muted())
            .children(title.map(|t| {
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis_middle()
                    .whitespace_nowrap()
                    .child(t)
            }))
            .children(file.map(|f| {
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(style::muted())
                    .child(f)
            }))
    }

    pub(super) fn header_keys<E: InteractiveElement>(&self, el: E, cx: &mut Context<Self>) -> E {
        el.key_context(HEADER)
            .on_action(cx.listener(|f, _: &NextControl, w, cx| f.next_control(1, w, cx)))
            .on_action(cx.listener(|f, _: &PrevControl, w, cx| f.next_control(-1, w, cx)))
            .on_action(cx.listener(|f, _: &FocusPage, w, cx| f.focus_page(w, cx)))
    }

    pub(super) fn header(
        &self,
        steps: bool,
        spaced: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let named = steps || spaced;
        let conflict = match &self.shown {
            Shown::Note(shell) if shell.read(cx).is_conflict(cx) => {
                Some(chrome::conflict(shell, cx))
            }
            _ => None,
        };
        let header = div().id("header");
        self.header_keys(header, cx)
            .h(chrome::HEADER_HEIGHT)
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .font_family(style::SANS)
            .text_size(px(13.))
            .when(steps, |d| d.child(self.steps(cx)))
            .when(spaced, |d| d.child(div().flex_none().w(px(STEPS))))
            .child(self.title(named, true, cx))
            .children(conflict)
            .children(self.contract_button(cx))
            .child(self.window_controls(cx))
    }

    fn contract_button(&self, cx: &mut Context<Self>) -> Option<ui_kit::Button> {
        let note = self.contract_to(cx)?;
        let name = self
            .shown_title(&note, cx)
            .or_else(|| note.file_stem().map(|s| s.to_string_lossy().into_owned()))?;
        let pal = ui_kit::Palette {
            ink: style::muted(),
            ..style::palette()
        };
        let button = ui_kit::Button::new("contract", "", pal)
            .icon(ui_kit::Icon::Minimize)
            .label("Back to the note")
            .about(format!("Back to {name}"))
            .min_w(px(36.))
            .h(px(28.))
            .on_click(cx.listener(|f, _, window, cx| f.contract(window, cx)));
        Some(button)
    }

    fn shown_title(&self, note: &std::path::Path, cx: &gpui::App) -> Option<String> {
        let Shown::Notebook(page) = &self.shown else {
            return None;
        };
        let snapshot = page.read(cx).tree.read(cx).latest();
        match snapshot.entry(note)? {
            notebook::Entry::Read(n) => Some(n.title.clone()),
            notebook::Entry::Unread(_) => None,
        }
    }

    fn window_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .gap_1()
            .child(
                self.control(Control::Minimize, ui_kit::Icon::Minus, "Minimize")
                    .on_click(|_, window, _| window.minimize_window()),
            )
            .child(
                self.control(Control::Maximize, ui_kit::Icon::Square, "Maximize")
                    .on_click(|_, window, _| window.zoom_window()),
            )
            .child(
                self.control(Control::Close, ui_kit::Icon::X, "Close")
                    .on_click(cx.listener(|f, _, window, cx| {
                        if f.request_close(window, cx) {
                            window.remove_window();
                        }
                    })),
            )
    }
}
