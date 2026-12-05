//! The dashboard in a note window: shown in place of the page, either behind the window's first note, which ‹
//! reaches, or in front of the note the header's mark was pressed on. ‹ and › move between it and the note.
use super::Shell;
use super::history::Step;
use crate::home::{Home, OpenNotes};
use gpui::{Context, Entity, Focusable, Subscription, Window};
use runtime::CanonicalPath;

pub(crate) struct Desk {
    pub(super) view: Entity<Home>,
    /// The step that leaves it for the note: Back when the mark put it in front of the note, Forward when ‹ went to
    /// it from the first note.
    pub(super) leave: Step,
    _events: Subscription,
}

impl Shell {
    /// Show the dashboard in place of the note, left again by `leave`. Not while the note holds a draft.
    pub fn show_desk(&mut self, leave: Step, window: &mut Window, cx: &mut Context<Self>) {
        if self.desk.is_some() || self.store.read(cx).is_leased(&self.path) {
            return;
        }
        let view = Home::embedded(cx);
        let events = cx.subscribe_in(&view, window, |s, _, e: &OpenNotes, w, cx| {
            s.open_from_desk(e.0.clone(), w, cx)
        });
        window.focus(&view.focus_handle(cx), cx);
        self.desk = Some(Desk {
            view,
            leave,
            _events: events,
        });
        self.settle_focus(window, cx);
        cx.notify();
    }

    /// Back to the note.
    pub fn hide_desk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.desk.take().is_some() {
            self.focus_page(window, cx);
        }
    }

    /// The dashboard opened `notes`: this window goes to the first, and the rest open in windows of their own.
    fn open_from_desk(
        &mut self,
        notes: Vec<CanonicalPath>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut notes = notes.into_iter();
        let Some(first) = notes.next() else {
            return;
        };
        notes.for_each(|note| crate::open_or_focus(note, cx));
        if first == self.path {
            return self.hide_desk(window, cx);
        }
        self.open_here(first, window, cx);
    }
}
