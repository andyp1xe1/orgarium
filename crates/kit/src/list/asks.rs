use super::{ListEvent, ListState};
use gpui::{Context, Pixels, Point, SharedString};

/// What a list asks its owner to do, with the selected row or with no row.
impl ListState {
    pub(crate) fn place_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.editing.borrow().is_none() {
            self.clear_selection(cx);
            cx.emit(ListEvent::Menu { id: None, at });
        }
    }

    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        if self.editing.borrow().is_none() {
            cx.emit(ListEvent::Paste(self.selected(cx)));
        }
    }

    pub(super) fn ask(
        &mut self,
        ask: impl FnOnce(SharedString, Option<Point<Pixels>>) -> Option<ListEvent>,
        cx: &mut Context<Self>,
    ) {
        if self.editing.borrow().is_none()
            && let Some(id) = self.selected(cx)
            && let Some(event) = ask(id, self.anchor.get())
        {
            cx.emit(event);
        }
    }
}
