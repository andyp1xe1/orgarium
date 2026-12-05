//! Window shell: client-side frame, draggable header, and action bindings.
#[cfg(test)]
mod alias_tests;
#[cfg(test)]
mod corpus_tests;
mod desk;
#[cfg(test)]
mod desk_tests;
mod doc;
#[cfg(test)]
mod guard_matrix_tests;
#[cfg(test)]
mod guard_tests;
pub mod header;
mod history;
#[cfg(test)]
mod labels_tests;
#[cfg(test)]
mod leaving_tests;
#[cfg(test)]
mod nav_tests;
mod registry;
mod reload;
#[cfg(test)]
mod reload_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod tests;

pub(crate) use doc::{LoadedNote, load_note};
pub(crate) use registry::acquire_notebook;
#[cfg(test)]
pub(super) use registry::store;
pub use registry::{
    caret_of, config_file, focus_existing, init_store, listed, quit_on_signal, read_listed,
    recent_notes, request_quit, set_config, set_listed, set_recent, watch_exit_status,
};
#[cfg(test)]
pub(crate) use tests::app as test_app;

use gpui::{
    Context, CursorStyle, Decorations, Div, Entity, FocusHandle, FontWeight, HitboxBehavior,
    InteractiveElement, IntoElement, MouseButton, NavigationDirection, ParentElement, Pixels,
    Point, Render, ResizeEdge, Size, Styled, Subscription, Task, Window, WindowControlArea,
    actions, canvas, div, point, prelude::FluentBuilder, px,
};
use header::{Control, FocusPage, NextControl, PrevControl, SwitchFocus};
use history::{History, Step};
use note_page::{TextPage, style};
use runtime::{CanonicalPath, DocumentStore, Notebook};

actions!(app, [Quit, SaveNow, GoBack, GoForward]);

const FRAME: Pixels = px(8.);
const HEADER_HEIGHT: Pixels = px(40.);

pub struct Shell {
    pub(super) path: CanonicalPath,
    pub(super) page: Entity<TextPage>,
    pub(super) store: Entity<DocumentStore>,
    pub(super) error: Option<String>,
    pub(super) pending_nav: Option<Task<()>>,
    pub(super) pending_close: Option<Task<()>>,
    pub(super) notebook: Entity<Notebook>,
    /// The dashboard, while it shows in place of the note.
    pub(super) desk: Option<desk::Desk>,
    /// Notes behind and ahead, with the caret to restore.
    pub(super) history: History,
    /// Focus of each header button, in `Control::ALL` order.
    pub(super) controls: Vec<FocusHandle>,
    pub(super) _events: Option<Subscription>,
    pub(super) _store_events: Subscription,
    pub(super) _notebook_events: Subscription,
}

/// Why a note did not open.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Miss {
    /// An overlay or lease holds a draft on the current note.
    Leased,
    /// Another window already owns this canonical path.
    AlreadyOpen,
    /// It does not hold the ID the link names.
    NoId,
}

/// Where the caret goes in a note opened by navigation.
#[derive(Clone)]
pub(super) enum Arrival {
    /// At the heading with this ID, or at the top for the note's own ID or none.
    Id(Option<String>),
    /// Back at a caret left earlier.
    Caret(usize),
}

impl Shell {
    /// The file's name: the header shows where the note lives; its title is on the page.
    fn name(&self) -> String {
        self.path.file_stem()
    }

    /// The icon button for `control`, named `name`, focusable from the keyboard.
    fn control(&self, control: Control, icon: ui_kit::Icon, name: &'static str) -> ui_kit::Button {
        header::button(control.id(), icon, name, self.enabled(control))
            .track_focus(self.focus_of(control))
    }

    /// The mark: the dashboard, in place of the note.
    fn mark(&self, cx: &mut Context<Self>) -> ui_kit::Button {
        header::mark(self.desk.is_some())
            .track_focus(self.focus_of(Control::Home))
            .on_click(cx.listener(|s, _, w, cx| s.show_desk(Step::Back, w, cx)))
    }

    /// Back and Forward, each with its key in the tooltip.
    fn steps(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let step = |shell: &Self, s: Step, control, icon, name| {
            shell
                .control(control, icon, name)
                .about(header::about(s))
                .on_click(cx.listener(move |shell, _, window, cx| shell.step(s, window, cx)))
        };
        div()
            .flex()
            .gap_1()
            .child(step(
                self,
                Step::Back,
                Control::Back,
                ui_kit::Icon::ChevronLeft,
                "Back",
            ))
            .child(step(
                self,
                Step::Forward,
                Control::Forward,
                ui_kit::Icon::ChevronRight,
                "Forward",
            ))
    }

    /// Reload / Keep mine buttons shown when a dirty note conflicts with disk.
    fn conflict_actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = style::palette();
        let saving = self
            .store
            .read(cx)
            .state(&self.path)
            .is_some_and(runtime::NoteState::is_saving);
        div()
            .flex()
            .gap_1()
            .child(
                ui_kit::Button::new("conflict-reload", "Reload", pal)
                    .h(px(24.))
                    .disabled(saving)
                    .on_click(cx.listener(|s, _, _, cx| s.reload_from_disk(cx))),
            )
            .child(
                ui_kit::Button::new("conflict-keep", "Keep mine", pal)
                    .h(px(24.))
                    .disabled(saving)
                    .on_click(cx.listener(|s, _, _, cx| s.keep_mine(cx))),
            )
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("header")
            .key_context(header::HEADER)
            .on_action(cx.listener(|s, _: &NextControl, w, cx| s.next_control(1, w, cx)))
            .on_action(cx.listener(|s, _: &PrevControl, w, cx| s.next_control(-1, w, cx)))
            .on_action(cx.listener(|s, _: &FocusPage, w, cx| s.focus_page(w, cx)))
            .h(HEADER_HEIGHT)
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .font_family(style::SANS)
            .text_size(px(13.))
            .child(self.mark(cx))
            .child(self.steps(cx))
            .child(
                drag_area()
                    .flex_1()
                    .h_full()
                    .flex()
                    .gap_2()
                    .items_center()
                    .text_color(style::muted())
                    .children(self.desk.is_none().then(|| self.name()))
                    .children(self.error.as_ref().map(|e| {
                        div()
                            .id("error")
                            .text_color(gpui::rgb(0xb3261e))
                            .font_weight(FontWeight::MEDIUM)
                            .child(e.clone())
                    })),
            )
            .children(self.is_conflict(cx).then(|| self.conflict_actions(cx)))
            .child(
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
                            .on_click(cx.listener(|shell, _, window, cx| {
                                if shell.request_close(window, cx) {
                                    window.remove_window();
                                }
                            })),
                    ),
            )
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.header(cx))
            .child(div().flex_1().min_h_0().child(match &self.desk {
                Some(desk) => desk.view.clone().into_any_element(),
                None => self.page.clone().into_any_element(),
            }));
        framed(body, window)
            .key_context("App")
            .on_action(cx.listener(|shell, _: &SaveNow, _, cx| {
                shell.save_now(cx);
            }))
            .on_action(cx.listener(|s, _: &GoBack, w, cx| s.step(Step::Back, w, cx)))
            .on_action(cx.listener(|s, _: &GoForward, w, cx| s.step(Step::Forward, w, cx)))
            .on_action(cx.listener(|s, _: &SwitchFocus, w, cx| s.switch_focus(w, cx)))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|s, _, w, cx| s.step(Step::Back, w, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|s, _, w, cx| s.step(Step::Forward, w, cx)),
            )
            .on_action(cx.listener(|shell, _: &Quit, _, cx| {
                shell.request_quit(cx);
            }))
    }
}

/// Where a press moves the window, and a double press maximizes it: a header's empty part.
pub(crate) fn drag_area() -> Div {
    div()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |e, window, _| {
            if e.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
}

/// A window's client-drawn frame around `body`: the paper, and while the window floats, a border, rounded corners,
/// and edges to resize it by.
pub(crate) fn framed(body: Div, window: &mut Window) -> Div {
    let floating = matches!(
        window.window_decorations(),
        Decorations::Client { tiling } if !tiling.is_tiled()
    ) && !window.is_maximized()
        && !window.is_fullscreen();
    if !floating {
        window.set_client_inset(px(0.));
    }
    let body = body
        .bg(style::paper())
        .when(floating, |d| {
            d.border_1().border_color(style::faint()).rounded(px(10.))
        })
        .overflow_hidden();
    div()
        .size_full()
        .when(floating, |d| apply_floating_frame(d, window))
        .child(body)
}

/// Add resize hitboxes and inset padding for floating client-decorated windows.
fn apply_floating_frame(d: Div, window: &mut Window) -> Div {
    window.set_client_inset(FRAME);
    d.p(FRAME)
        .child(
            canvas(
                |_, window, _| {
                    let size = window.window_bounds().get_bounds().size;
                    window.insert_hitbox(
                        gpui::Bounds::new(point(px(0.), px(0.)), size),
                        HitboxBehavior::Normal,
                    )
                },
                |_, hitbox, window, _| {
                    let size = window.window_bounds().get_bounds().size;
                    if let Some(edge) = resize_edge(window.mouse_position(), size) {
                        window.set_cursor_style(cursor(edge), &hitbox);
                    }
                },
            )
            .size_full()
            .absolute(),
        )
        .on_mouse_down(MouseButton::Left, |e, window, _| {
            let size = window.window_bounds().get_bounds().size;
            if let Some(edge) = resize_edge(e.position, size) {
                window.start_window_resize(edge);
            }
        })
}

fn resize_edge(p: Point<Pixels>, size: Size<Pixels>) -> Option<ResizeEdge> {
    let (l, r) = (p.x < FRAME, p.x > size.width - FRAME);
    let (t, b) = (p.y < FRAME, p.y > size.height - FRAME);
    Some(match (t, b, l, r) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, ..) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        (_, _, _, true) => ResizeEdge::Right,
        _ => return None,
    })
}

fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}
