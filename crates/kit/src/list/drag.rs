use super::{ListEvent, ListState, ROW};
use crate::{AutoScroll, AutoScrolls, Icon, Palette, Probed};
use gpui::{
    App, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, Render, ScrollHandle, SharedString, StatefulInteractiveElement,
    Styled, Task, Window, div, point, px,
};
use std::collections::HashSet;
use std::time::Duration;

const OPEN_AFTER: Duration = Duration::from_millis(600);

/// Whether what is dragged would land in the folder, or at the top for none. The list
/// says when a drag starts and where it lands; its owner keeps what is dragged.
pub type Moves = Box<dyn Fn(Option<&str>, &App) -> bool>;

/// A row being dragged, which any list that moves rows, or a tab that takes them, may take.
#[derive(Clone)]
pub(crate) struct Dragged {
    label: SharedString,
    icon: Option<Icon>,
    p: Palette,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        div()
            .h(px(ROW))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(crate::RADIUS))
            .border_1()
            .border_color(p.edge)
            .bg(p.paper)
            .opacity(0.9)
            .font_family(p.font)
            .text_size(px(13.))
            .text_color(p.ink)
            .children(self.icon.map(|i| i.draw(14., p.muted)))
            .child(self.label.clone())
    }
}

pub(crate) fn row<E: StatefulInteractiveElement>(
    el: E,
    state: &Entity<ListState>,
    id: &SharedString,
    label: SharedString,
    icon: Option<Icon>,
    p: Palette,
) -> E {
    let dragged = Dragged { label, icon, p };
    let (from, id) = (state.downgrade(), id.clone());
    el.on_drag(dragged, move |d, _, _, cx| {
        _ = from.update(cx, |_, cx| cx.emit(ListEvent::Drag(id.clone())));
        cx.new(|_| d.clone())
    })
}

pub(crate) fn lit<E: Styled + ParentElement>(el: E, id: &str, p: &Palette) -> E {
    let name = SharedString::from(format!("drop-{id}"));
    el.bg(p.accent.opacity(0.15)).note(move || name)
}

pub(crate) fn top<E: InteractiveElement>(el: E, state: &Entity<ListState>) -> E {
    let (moved, dropped, out) = (state.downgrade(), state.downgrade(), state.downgrade());
    el.on_drag_move::<Dragged>(move |e, _, cx| {
        _ = moved.update(cx, |s, cx| s.drag_to(e.event.position, e.bounds, cx));
    })
    .can_drop(|d, _, _| d.is::<Dragged>())
    .on_drop(move |_: &Dragged, window, cx| {
        let at = window.mouse_position();
        _ = dropped.update(cx, |s, cx| s.drop_at(at, cx));
    })
    .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
        _ = out.update(cx, |s, cx| s.end_drag(cx));
    })
}

#[derive(Default)]
pub(crate) struct Dropping {
    over_list: bool,
    over: Option<Option<SharedString>>,
    at: Option<Point<Pixels>>,
    opening: Option<Task<()>>,
    scroll: AutoScroll,
}

impl ListState {
    pub fn set_moves(&mut self, moves: Option<Moves>, cx: &mut Context<Self>) {
        self.moves = moves;
        cx.notify();
    }

    pub(crate) fn movable(&self) -> bool {
        self.moves.is_some()
    }

    fn drop_target(&self, onto: Option<&SharedString>, cx: &App) -> Option<Option<SharedString>> {
        let into = match onto {
            Some(row) if self.folders().contains(row) => Some(row.clone()),
            Some(row) => self.parents().get(row).cloned(),
            None => None,
        };
        let moves = self.moves.as_ref()?;
        moves(into.as_deref(), cx).then_some(into)
    }

    pub(crate) fn landing(&self, cx: &App) -> Option<Option<SharedString>> {
        let at = self.dropping.at.filter(|_| cx.has_active_drag())?;
        self.drop_target(self.row_at(at, cx).as_ref(), cx)
    }

    /// The rows a drop would land among: the folder's own and every row under it.
    pub(crate) fn band(&self, landing: &Option<Option<SharedString>>) -> HashSet<SharedString> {
        let Some(Some(folder)) = landing else {
            return HashSet::new();
        };
        let under = self.parents().keys().filter(|id| self.holds(folder, id));
        under.cloned().chain([folder.clone()]).collect()
    }

    fn scroller(&self, cx: &App) -> ScrollHandle {
        let tree = self.tree.read(cx);
        tree.scroll_handle().0.borrow().base_handle.clone()
    }

    fn row_at(&self, at: Point<Pixels>, cx: &App) -> Option<SharedString> {
        let list = self.scroller(cx);
        let y = at.y - list.bounds().top() - list.offset().y;
        let ix = (y >= px(0.)).then(|| (y / px(ROW)).floor() as usize)?;
        self.tree.read(cx).entry(ix).map(|e| e.item().id.clone())
    }

    fn drag_to(&mut self, at: Point<Pixels>, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let inside = bounds.contains(&at);
        let over = inside.then(|| self.row_at(at, cx));
        self.dropping.over_list = true;
        self.dropping.at = inside.then_some(at);
        let delta = AutoScroll::delta_near(at, bounds).filter(|d| self.can_scroll(*d, cx));
        let scrolled = self.dropping.scroll.is_active();
        AutoScroll::follow(self, at, delta, cx);
        if scrolled && delta.is_none() {
            self.dropping.opening = self.opening(cx);
        }
        self.hover(over, cx);
    }

    fn hover(&mut self, over: Option<Option<SharedString>>, cx: &mut Context<Self>) {
        if self.dropping.over == over {
            let wants = matches!(&self.dropping.over, Some(Some(f)) if self.can_open(f, cx));
            match (wants, self.dropping.opening.is_some()) {
                (true, false) => self.dropping.opening = self.opening(cx),
                (false, true) => self.dropping.opening = None,
                _ => {}
            }
            return;
        }
        self.dropping.over = over;
        self.dropping.opening = self.opening(cx);
        cx.notify();
    }

    fn can_open(&self, folder: &SharedString, cx: &App) -> bool {
        let full = self.parents.values().any(|p| *p == *folder);
        let shut = full && !self.expanded.borrow().contains(folder);
        let fits = self.drop_target(Some(folder), cx).is_some();
        shut && fits && !self.dropping.scroll.is_active()
    }

    fn opening(&self, cx: &mut Context<Self>) -> Option<Task<()>> {
        let Some(Some(folder)) = self.dropping.over.clone() else {
            return None;
        };
        self.can_open(&folder, cx).then(|| {
            cx.spawn(async move |s, cx| {
                cx.background_executor().timer(OPEN_AFTER).await;
                _ = s.update(cx, |s, cx| match cx.has_active_drag() {
                    true => s.open_under_drag(folder, cx),
                    false => s.end_drag(cx),
                });
            })
        })
    }

    fn open_under_drag(&mut self, folder: SharedString, cx: &mut Context<Self>) {
        if self.expanded.borrow_mut().insert(folder) {
            self.redraw(cx);
        }
    }

    fn can_scroll(&self, delta: Pixels, cx: &App) -> bool {
        let list = self.scroller(cx);
        let (at, most) = (list.offset(), list.max_offset());
        if delta < px(0.) {
            at.y < px(0.)
        } else {
            at.y > -most.y
        }
    }

    pub(super) fn schedule_rehover(&self, cx: &mut Context<Self>) {
        if self.dropping.at.is_some() {
            let this = cx.weak_entity();
            cx.defer(move |cx| _ = this.update(cx, |l, cx| l.rehover(cx)));
        }
    }

    fn rehover(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.dropping.at {
            let over = Some(self.row_at(at, cx));
            self.hover(over, cx);
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.dropping.over_list {
            self.dropping = Dropping::default();
            cx.notify();
        }
    }

    fn drop_at(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let onto = self.row_at(at, cx);
        self.dropping = Dropping::default();
        if let Some(into) = self.drop_target(onto.as_ref(), cx) {
            cx.emit(ListEvent::Moved { into });
        }
        cx.notify();
    }
}

impl AutoScrolls for ListState {
    fn auto_scroll(&mut self) -> &mut AutoScroll {
        &mut self.dropping.scroll
    }

    fn scroll_step(&mut self, delta: Pixels, _: Point<Pixels>, cx: &mut Context<Self>) {
        if !cx.has_active_drag() {
            return self.end_drag(cx);
        }
        let list = self.scroller(cx);
        let (at, most) = (list.offset(), list.max_offset());
        list.set_offset(point(at.x, (at.y - delta).clamp(-most.y, px(0.))));
        if !self.can_scroll(delta, cx) {
            self.dropping.scroll.stop();
            self.dropping.opening = self.opening(cx);
        }
        self.rehover(cx);
        cx.notify();
    }
}
