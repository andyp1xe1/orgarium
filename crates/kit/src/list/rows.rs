use super::{Cell, Drawn, ListEvent, ListState, ROW, Row};
use gpui::{App, Context, Focusable, Pixels, SharedString, px};
use gpui::{DeferredScrollToItem, UniformListScrollHandle};
use gpui_base::{TreeItem, TreeState};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remap {
    Keep,
    To(SharedString),
    Gone,
}

enum Place {
    Top,
    Scroll(SharedString, DeferredScrollToItem),
    Rows(Pixels, Vec<(SharedString, usize)>),
}

impl ListState {
    pub fn update_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.rows = rows.into();
        self.rebuild(true, &|id, _| Some(id.clone()), cx);
    }

    pub fn reset_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.rows = rows.into();
        self.rebuild(false, &|id, _| Some(id.clone()), cx);
    }

    pub fn remap(&mut self, map: impl Fn(&str, &App) -> Remap, cx: &mut Context<Self>) {
        let keep = |id: &SharedString, cx: &App| match map(id, cx) {
            Remap::Keep => Some(id.clone()),
            Remap::To(next) => Some(next),
            Remap::Gone => None,
        };
        self.rows = self
            .rows
            .iter()
            .filter_map(|r| rekey(r, &|id| keep(id, cx)))
            .collect();
        let expanded = self
            .expanded
            .borrow_mut()
            .drain()
            .filter_map(|id| keep(&id, cx))
            .collect();
        *self.expanded.borrow_mut() = expanded;
        self.current = self.current.as_ref().and_then(|id| keep(id, cx));
        self.cut = self.cut.as_ref().and_then(|id| keep(id, cx));
        if !self.waiting(cx)
            && let Some(e) = self.editing.borrow_mut().as_mut()
            && let Some(next) = keep(&e.id, cx)
        {
            e.id = next;
        }
        self.rebuild(true, &keep, cx);
    }

    pub(super) fn redraw(&mut self, cx: &mut Context<Self>) {
        self.rebuild(true, &|id, _| Some(id.clone()), cx);
    }

    fn rebuild(
        &mut self,
        anchor: bool,
        moved: &impl Fn(&SharedString, &App) -> Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let tree = self.tree.read(cx);
        let selected = tree.selected_item().and_then(|i| moved(&i.id, cx));
        let place = match anchor {
            true => place(tree, &|id| moved(id, cx)),
            false => Place::Top,
        };
        let mut drawn = HashMap::new();
        self.parents.clear();
        self.folders.clear();
        let rows = self.rows.clone();
        let items: Vec<TreeItem> = rows
            .iter()
            .map(|r| self.item(r, None, &mut drawn))
            .collect();
        *self.drawn.borrow_mut() = drawn;
        self.tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            if let Some(id) = selected {
                tree.set_selected_item(Some(&TreeItem::new(id, "")), cx);
            }
            restore(tree, place);
        });
        self.drop_lost_edit(cx);
        if self.dropping.at.is_some() {
            let this = cx.weak_entity();
            cx.defer(move |cx| _ = this.update(cx, |l, cx| l.rehover(cx)));
        }
        cx.notify();
    }

    fn drop_lost_edit(&mut self, cx: &mut Context<Self>) {
        let lost = (self.editing.borrow().as_ref())
            .is_some_and(|e| !self.drawn.borrow().contains_key(&e.id));
        if lost && !self.waiting(cx) {
            if let Some(e) = self.editing.borrow_mut().take() {
                self.lost_focus = Some(e.field.read(cx).input().read(cx).focus_handle(cx));
            }
            cx.emit(ListEvent::EditCancelled);
        }
    }

    fn item(
        &mut self,
        row: &Row,
        parent: Option<&SharedString>,
        drawn: &mut HashMap<SharedString, Drawn>,
    ) -> TreeItem {
        let shown = Drawn {
            cells: row.cells.clone(),
            icon: row.icon,
            folder: row.folder,
        };
        drawn.insert(row.id.clone(), shown);
        if let Some(parent) = parent {
            self.parents.insert(row.id.clone(), parent.clone());
        }
        if row.folder || !row.children.is_empty() {
            self.folders.insert(row.id.clone());
        }
        let label = row.cells.first().map(Cell::text).unwrap_or_default();
        let children: Vec<TreeItem> = row
            .children
            .iter()
            .map(|c| self.item(c, Some(&row.id), drawn))
            .collect();
        TreeItem::new(row.id.clone(), label)
            .expanded(self.expanded.borrow().contains(&row.id))
            .children(children)
    }
}

fn rekey(row: &Row, moved: &impl Fn(&SharedString) -> Option<SharedString>) -> Option<Row> {
    Some(Row {
        id: moved(&row.id)?,
        cells: row.cells.clone(),
        children: row
            .children
            .iter()
            .filter_map(|c| rekey(c, moved))
            .collect(),
        icon: row.icon,
        folder: row.folder,
    })
}

fn place(tree: &TreeState, moved: &impl Fn(&SharedString) -> Option<SharedString>) -> Place {
    let scroll = tree.scroll_handle().0.borrow();
    if let Some(to) = scroll.deferred_scroll_to_item {
        return match tree.entry(to.item_index).and_then(|e| moved(&e.item().id)) {
            Some(id) => Place::Scroll(id, to),
            None => Place::Rows(px(0.), Vec::new()),
        };
    }
    let top = scroll.base_handle.offset().y;
    if top >= px(0.) {
        return Place::Rows(top, Vec::new());
    }
    let height = scroll.last_item_size.map_or(px(0.), |s| s.item.height);
    let first = (-top / px(ROW)).floor() as usize;
    let shown = (first..)
        .map_while(|ix| Some((ix, tree.entry(ix)?)))
        .take_while(|(ix, _)| px(ROW) * *ix as f32 + top < height)
        .filter_map(|(ix, entry)| Some((moved(&entry.item().id)?, ix)));
    Place::Rows(top, shown.collect())
}

fn restore(tree: &mut TreeState, place: Place) {
    let scroll: UniformListScrollHandle = tree.scroll_handle().clone();
    let mut state = scroll.0.borrow_mut();
    let offset = state.base_handle.offset();
    match place {
        Place::Top => {
            state.deferred_scroll_to_item = None;
            state.base_handle.set_offset(gpui::point(offset.x, px(0.)));
        }
        Place::Scroll(id, to) => {
            state.deferred_scroll_to_item =
                (tree.index_of(&id)).map(|item_index| DeferredScrollToItem { item_index, ..to });
        }
        Place::Rows(top, shown) => {
            let mut shifts: Vec<(isize, usize)> = Vec::new();
            for (id, was) in shown {
                let Some(now) = tree.index_of(&id) else {
                    continue;
                };
                let shift = was as isize - now as isize;
                match shifts.iter_mut().find(|(s, _)| *s == shift) {
                    Some((_, rows)) => *rows += 1,
                    None => shifts.push((shift, 1)),
                }
            }
            let most = shifts
                .iter()
                .fold(None, |best: Option<(isize, usize)>, &s| {
                    if best.is_some_and(|b| b.1 >= s.1) {
                        best
                    } else {
                        Some(s)
                    }
                });
            if let Some((shift, _)) = most {
                let top = (top + px(ROW) * shift as f32).min(px(0.));
                state.base_handle.set_offset(gpui::point(offset.x, top));
            }
        }
    }
}
