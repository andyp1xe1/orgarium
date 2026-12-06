//! The window's chrome: the frame a floating window draws, moves, and resizes by, the mouse's Back and Forward buttons, and the header's conflict buttons. The only app code that handles the mouse itself.
use super::Shell;
use gpui::{
    AnyElement, App, CursorStyle, Decorations, Div, Entity, HitboxBehavior, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, NavigationDirection, ParentElement, Pixels, Point,
    ResizeEdge, Size, Styled, Window, WindowControlArea, canvas, div, point,
    prelude::FluentBuilder, px,
};
use note_page::style;

const FRAME: Pixels = px(8.);
pub(super) const HEADER_HEIGHT: Pixels = px(40.);

/// `body` inside the frame a floating window draws for itself.
pub(super) fn framed(body: AnyElement, window: &mut Window) -> Div {
    let floating = matches!(
        window.window_decorations(),
        Decorations::Client { tiling } if !tiling.is_tiled()
    ) && !window.is_maximized()
        && !window.is_fullscreen();
    if !floating {
        window.set_client_inset(px(0.));
    }
    let inner = div()
        .size_full()
        .bg(style::paper())
        .when(floating, |d| {
            d.border_1().border_color(style::faint()).rounded(px(10.))
        })
        .overflow_hidden()
        .child(body);
    div()
        .size_full()
        .when(floating, |d| apply_floating_frame(d, window))
        .child(inner)
}

/// The part of the header that moves the window, and zooms it on a double click.
pub(super) fn drag_area() -> Div {
    div()
        .flex_1()
        .h_full()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |e, window, _| {
            if e.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
}

/// `root` with the mouse's own Back and Forward buttons doing `back` and `forward`.
pub(super) fn mouse_steps(
    root: Div,
    back: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    forward: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Div {
    root.on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), back)
        .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), forward)
}

/// Reload and Keep mine, shown while the note's unsaved edits conflict with the file on disk.
pub(super) fn conflict(shell: &Entity<Shell>, cx: &App) -> impl IntoElement + use<> {
    let pal = style::palette();
    let saving = shell.read(cx).is_saving(cx);
    let (reload, keep) = (shell.downgrade(), shell.downgrade());
    div()
        .flex()
        .gap_1()
        .child(
            ui_kit::Button::new("conflict-reload", "Reload", pal)
                .h(px(24.))
                .disabled(saving)
                .on_click(move |_, _, cx| _ = reload.update(cx, |s, cx| s.reload_from_disk(cx))),
        )
        .child(
            ui_kit::Button::new("conflict-keep", "Keep mine", pal)
                .h(px(24.))
                .disabled(saving)
                .on_click(move |_, _, cx| _ = keep.update(cx, |s, cx| s.keep_mine(cx))),
        )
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
