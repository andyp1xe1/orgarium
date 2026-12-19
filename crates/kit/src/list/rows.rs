use super::{Cell, Drawn, ListEvent, ListState, ROW, Row};
use gpui::{Context, Focusable, Pixels, SharedString, px};
use gpui::{DeferredScrollToItem, UniformListScrollHandle};
use gpui_base::{TreeItem, TreeState};
use std::collections::HashMap;

enum Place {
    Top,
    Scroll(SharedString, DeferredScrollToItem),
    Rows(Vec<(SharedString, Pixels)>),
}

impl ListState {
    pub fn update_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.rows = rows.into();
        self.rebuild(true, cx);
    }

    pub fn reset_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.rows = rows.into();
        self.rebuild(false, cx);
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

    pub(super) fn rebuild(&mut self, anchor: bool, cx: &mut Context<Self>) {
        let renamed = std::mem::take(&mut self.renamed);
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
        self.drop_lost_edit(cx);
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

fn place(tree: &TreeState, moved: &impl Fn(&SharedString) -> SharedString) -> Place {
    let scroll = tree.scroll_handle().0.borrow();
    if let Some(to) = scroll.deferred_scroll_to_item {
        return match tree.entry(to.item_index) {
            Some(entry) => Place::Scroll(moved(&entry.item().id), to),
            None => Place::Rows(Vec::new()),
        };
    }
    let top = scroll.base_handle.offset().y;
    if top >= px(0.) {
        return Place::Rows(Vec::new());
    }
    let height = scroll.last_item_size.map_or(px(0.), |s| s.item.height);
    let first = (-top / px(ROW)).floor() as usize;
    let shown = (first..)
        .map_while(|ix| Some((ix, tree.entry(ix)?)))
        .map(|(ix, entry)| (moved(&entry.item().id), px(ROW) * ix as f32 + top))
        .take_while(|(_, y)| *y < height);
    Place::Rows(shown.collect())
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
        Place::Rows(shown) => {
            let kept = shown
                .into_iter()
                .find_map(|(id, y)| Some((tree.index_of(&id)?, y)));
            if let Some((ix, y)) = kept {
                let top = (y - px(ROW) * ix as f32).min(px(0.));
                state.base_handle.set_offset(gpui::point(offset.x, top));
            }
        }
    }
}
