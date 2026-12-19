use super::{Cell, Drawn, ListEvent, ListState, ROW, Row};
use gpui::{Context, Focusable, Pixels, SharedString, px};
use gpui::{DeferredScrollToItem, UniformListScrollHandle};
use gpui_base::{TreeItem, TreeState};
use std::collections::HashMap;

enum Place {
    Top,
    Scroll(SharedString, DeferredScrollToItem),
    Rows(Pixels, Vec<(SharedString, usize)>),
}

type Renamed = HashMap<SharedString, SharedString>;

impl ListState {
    pub fn update_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.rows = rows.into();
        let renamed = std::mem::take(&mut self.renamed);
        self.rebuild(true, &renamed, cx);
    }

    pub fn reset_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.rows = rows.into();
        let renamed = std::mem::take(&mut self.renamed);
        self.rebuild(false, &renamed, cx);
    }

    pub fn remap_id(&mut self, old: &str, new: &str, cx: &mut Context<Self>) {
        let (old, new) = (
            SharedString::from(old.to_owned()),
            SharedString::from(new.to_owned()),
        );
        for to in self.renamed.values_mut().filter(|to| **to == old) {
            *to = new.clone();
        }
        self.renamed.insert(old, new);
        cx.notify();
    }

    pub(super) fn redraw(&mut self, cx: &mut Context<Self>) {
        self.rebuild(true, &Renamed::new(), cx);
    }

    fn rebuild(&mut self, anchor: bool, renamed: &Renamed, cx: &mut Context<Self>) {
        let moved = |id: &SharedString| renamed.get(id).unwrap_or(id).clone();
        let tree = self.tree.read(cx);
        let selected = tree.selected_item().map(|i| moved(&i.id));
        let place = match anchor {
            true => place(tree, &moved),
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
        self.follow_edit(renamed, cx);
        cx.notify();
    }

    fn follow_edit(&mut self, renamed: &Renamed, cx: &mut Context<Self>) {
        if self.waiting(cx) {
            return;
        }
        if let Some(e) = self.editing.borrow_mut().as_mut()
            && let Some(to) = renamed.get(&e.id)
        {
            e.id = to.clone();
        }
        let lost = (self.editing.borrow().as_ref())
            .is_some_and(|e| !self.drawn.borrow().contains_key(&e.id));
        if lost {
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

fn place(tree: &TreeState, moved: &impl Fn(&SharedString) -> SharedString) -> Place {
    let scroll = tree.scroll_handle().0.borrow();
    if let Some(to) = scroll.deferred_scroll_to_item {
        return match tree.entry(to.item_index) {
            Some(entry) => Place::Scroll(moved(&entry.item().id), to),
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
        .map(|(ix, entry)| (moved(&entry.item().id), ix));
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
