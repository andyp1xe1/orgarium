//! The harness the list's tests draw a list in, and what they read from it.
#![allow(dead_code, unused_imports)]
pub use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, Modifiers, MouseButton,
    ParentElement, Pixels, Point, Render, SharedString, Styled, TestAppContext, VisualTestContext,
    Window, div, hsla, point, px, size,
};
pub use ui_kit::{Cell, Column, Controls, ListEvent, ListState, Palette, Row, list};

pub fn palette() -> Palette {
    let grey = hsla(0., 0., 0.5, 1.);
    Palette {
        ink: hsla(0., 0., 0.1, 1.),
        muted: grey,
        faint: grey,
        accent: hsla(0.05, 0.6, 0.4, 1.),
        paper: hsla(0., 0., 1., 1.),
        edge: hsla(0., 0., 0.85, 1.),
        ring: hsla(0.05, 0.6, 0.4, 1.),
        on_accent: hsla(0., 0., 1., 1.),
        hover: hsla(0., 0., 0.94, 1.),
        range: grey,
        chosen: (hsla(0.05, 0.55, 0.32, 1.), hsla(0.05, 0.6, 0.93, 1.)),
        font: "Noto Sans",
    }
}

gpui::actions!(harness, [Outer]);

pub struct Harness {
    pub list: Entity<ListState>,
    pub events: Vec<ListEvent>,
    /// How many times a key bound around the list reached it.
    pub outer: usize,
    /// Drawn as a sidebar: no titles, and one click opens.
    pub side: bool,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Controls::clear(cx);
        div()
            .key_context("Outer")
            .on_action(cx.listener(|h, _: &Outer, _, _| h.outer += 1))
            .size_full()
            .child({
                let l = list(&self.list, palette())
                    .with_menu()
                    .removable()
                    .movable()
                    .empty("No notes");
                if self.side {
                    l.headless().open_on_click()
                } else {
                    l
                }
            })
    }
}

pub fn leaf(id: &str) -> Row {
    Row {
        id: id.into(),
        cells: vec![
            format!("Note {id}").into(),
            Cell::Tags(Vec::new()),
            "today".into(),
        ],
        ..Row::default()
    }
}

pub fn folder(id: &str, children: Vec<Row>) -> Row {
    Row {
        children,
        ..leaf(id)
    }
}

pub fn open(cx: &mut TestAppContext, rows: Vec<Row>) -> (Entity<Harness>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_base::init(cx);
        ui_kit::bind_keys(cx);
        cx.bind_keys([gpui::KeyBinding::new("tab", Outer, Some("Outer"))]);
    });
    let (h, vcx) = cx.add_window_view(|window, cx| {
        let columns = vec![
            Column::fill("Title"),
            Column::fixed("Tags", 120.),
            Column::fixed("Modified", 90.).end(),
        ];
        let list = cx.new(|cx| ListState::new(columns, cx));
        cx.subscribe(&list, |h: &mut Harness, _, e: &ListEvent, _| {
            h.events.push(e.clone())
        })
        .detach();
        list.update(cx, |l, cx| {
            l.set_rows(&rows, cx);
            l.focus(window, cx);
        });
        Harness {
            list,
            events: Vec::new(),
            outer: 0,
            side: false,
        }
    });
    vcx.simulate_resize(size(px(500.), px(300.)));
    vcx.run_until_parked();
    (h, vcx)
}

pub fn selected(h: &Entity<Harness>, cx: &mut VisualTestContext) -> Option<SharedString> {
    h.read_with(cx, |h, cx| h.list.read(cx).selected(cx))
}

pub fn events(h: &Entity<Harness>, cx: &mut VisualTestContext) -> Vec<ListEvent> {
    h.update(cx, |h, _| std::mem::take(&mut h.events))
}

/// Whether the row or title `name` is drawn, after the whole window draws again.
pub fn drawn(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| Controls::get(cx, name)).is_some()
}

pub fn set_rows(h: &Entity<Harness>, rows: Vec<Row>, cx: &mut VisualTestContext) {
    h.update(cx, |h, cx| h.list.update(cx, |l, cx| l.set_rows(&rows, cx)));
    cx.run_until_parked();
}

pub fn center(cx: &mut VisualTestContext, name: &str) -> Point<Pixels> {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| Controls::get(cx, name)).unwrap().center()
}
