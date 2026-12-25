#![allow(dead_code, unused_imports)]
pub use super::support::{drawn, palette};
pub use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, Modifiers, MouseButton,
    ParentElement, Pixels, Point, Render, SharedString, Styled, TestAppContext, VisualTestContext,
    Window, div, hsla, point, px, size,
};
pub use ui_kit::{Cell, Column, Controls, ListEvent, ListState, Moves, Palette, Remap, Row, list};

gpui::actions!(harness, [Outer]);

pub struct Harness {
    pub list: Entity<ListState>,
    pub events: Vec<ListEvent>,
    /// The row a drag started from, kept as a list's owner keeps it.
    pub dragged: std::rc::Rc<std::cell::RefCell<Option<SharedString>>>,
    pub outer: usize,
    pub side: bool,
    pub pad: Pixels,
}

impl Render for Harness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Controls::clear(cx);
        div()
            .key_context("Outer")
            .on_action(cx.listener(|h, _: &Outer, _, _| h.outer += 1))
            .size_full()
            .p(self.pad)
            .child({
                let l = list(&self.list, palette())
                    .with_menu()
                    .removable()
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
            if let ListEvent::Drag(id) = e {
                *h.dragged.borrow_mut() = Some(id.clone());
            }
            h.events.push(e.clone())
        })
        .detach();
        list.update(cx, |l, cx| {
            l.reset_rows(&rows, cx);
            l.set_moves(Some(Box::new(|_, _| true)), cx);
            l.focus(window, cx);
        });
        Harness {
            list,
            events: Vec::new(),
            dragged: Default::default(),
            outer: 0,
            side: false,
            pad: px(0.),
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

pub fn update_rows(h: &Entity<Harness>, rows: Vec<Row>, cx: &mut VisualTestContext) {
    h.update(cx, |h, cx| {
        h.list.update(cx, |l, cx| l.update_rows(&rows, cx))
    });
    cx.run_until_parked();
}

pub fn center(cx: &mut VisualTestContext, name: &str) -> Point<Pixels> {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| Controls::get(cx, name)).unwrap().center()
}

pub fn scroll(by: f32, cx: &mut VisualTestContext) {
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: point(px(250.), px(150.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(by))),
        modifiers: Modifiers::none(),
        touch_phase: gpui::TouchPhase::Moved,
    });
    cx.run_until_parked();
}

pub fn edit(h: &Entity<Harness>, id: &str, cx: &mut VisualTestContext) {
    h.update_in(cx, |h, window, cx| {
        h.list.update(cx, |l, cx| {
            l.edit(
                id.to_string().into(),
                "Old",
                ui_kit::Hint::new("Name", "rename", "keep"),
                std::rc::Rc::new(|_, _| Ok(())),
                window,
                cx,
            )
        })
    });
    cx.run_until_parked();
}
