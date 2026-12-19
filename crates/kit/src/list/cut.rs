use super::{ListEvent, ListState};
use gpui::{Context, SharedString};

impl ListState {
    pub fn set_cut(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        if self.cut == id {
            return;
        }
        let shut = id
            .as_ref()
            .is_some_and(|id| self.expanded.borrow_mut().remove(id));
        if let Some(folder) = id.clone().filter(|_| shut)
            && self.selected(cx).is_some_and(|s| self.holds(&folder, &s))
        {
            self.select(&folder, cx);
        }
        self.cut = id;
        if shut {
            self.rebuild(true, cx);
        }
        cx.notify();
    }

    pub(super) fn holds(&self, folder: &SharedString, id: &SharedString) -> bool {
        let mut up = self.parents.get(id);
        while let Some(parent) = up {
            if parent == folder {
                return true;
            }
            up = self.parents.get(parent);
        }
        false
    }

    pub(super) fn uncut(&mut self, cx: &mut Context<Self>) {
        match self.cut {
            Some(_) => cx.emit(ListEvent::Uncut),
            None => cx.propagate(),
        }
    }
}
