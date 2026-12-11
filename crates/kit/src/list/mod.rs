mod cut;
mod drag;
mod row;
mod view;
use crate::{Check, Hint, Icon, PromptEvent, PromptField};
pub use drag::Moves;
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Point,
    ScrollStrategy, SharedString, Subscription, Window, actions,
};
use gpui_base::actions::Confirm;
use gpui_base::{TreeEvent, TreeItem, TreeState};
use std::cell::{Cell as Slot, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
pub use view::{List, list};

actions!(
    kit_list,
    [Open, Rename, Remove, Menu, Cut, Copy, Paste, Uncut]
);

pub(crate) const BUTTON: f32 = 24.;

pub const LIST: &str = gpui_base::tree_key_context();

pub const ROW: f32 = 30.;
pub(crate) const SPACE: f32 = 2.;
pub(crate) const INDENT: f32 = 16.;
pub(crate) const ARROW: f32 = 16.;
pub(crate) const GAP: f32 = 12.;
pub(crate) const ROW_GROUP: &str = "kit-list-row";
pub(crate) const TITLE_PAD: f32 = 4.;

#[derive(Clone, Debug)]
pub struct Column {
    pub title: SharedString,
    pub width: Option<f32>,
    pub end: bool,
}

impl Column {
    pub fn fill(title: impl Into<SharedString>) -> Self {
        Column {
            title: title.into(),
            width: None,
            end: false,
        }
    }

    pub fn fixed(title: impl Into<SharedString>, width: f32) -> Self {
        Column {
            width: Some(width),
            ..Column::fill(title)
        }
    }

    pub fn end(self) -> Self {
        Column { end: true, ..self }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cell {
    Text(SharedString),
    Tags(Vec<SharedString>),
}

impl Cell {
    fn text(&self) -> SharedString {
        match self {
            Cell::Text(t) => t.clone(),
            Cell::Tags(tags) => tags.join(" ").into(),
        }
    }
}

impl<T: Into<SharedString>> From<T> for Cell {
    fn from(text: T) -> Self {
        Cell::Text(text.into())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub id: SharedString,
    pub cells: Vec<Cell>,
    pub children: Vec<Row>,
    pub icon: Option<Icon>,
    pub folder: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Drawn {
    pub cells: Vec<Cell>,
    pub icon: Option<Icon>,
    pub folder: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListEvent {
    Open(SharedString),
    Sort(usize),
    Menu {
        id: SharedString,
        at: Point<Pixels>,
    },
    Remove(SharedString),
    Rename(SharedString),
    Cut(SharedString),
    Copy(SharedString),
    Paste(Option<SharedString>),
    Renamed {
        id: SharedString,
        to: String,
    },
    EditCancelled,
    Moved {
        id: SharedString,
        into: Option<SharedString>,
    },
    Uncut,
}

pub(crate) struct Editing {
    pub id: SharedString,
    pub field: Entity<PromptField>,
    _events: Subscription,
}

pub struct ListState {
    tree: Entity<TreeState>,
    columns: Rc<Vec<Column>>,
    drawn: Rc<RefCell<HashMap<SharedString, Drawn>>>,
    parents: HashMap<SharedString, SharedString>,
    folders: HashSet<SharedString>,
    rows: Rc<[Row]>,
    pub(crate) expanded: Rc<RefCell<HashSet<SharedString>>>,
    sort: Option<(usize, bool)>,
    pub(crate) editing: Rc<RefCell<Option<Editing>>>,
    pub(crate) anchor: Rc<Slot<Option<Point<Pixels>>>>,
    pub(crate) within: FocusHandle,
    pub(crate) held: bool,
    pub(crate) current: Option<SharedString>,
    dropping: drag::Dropping,
    moves: Option<drag::Moves>,
    cut: Option<SharedString>,
    _expansion: Subscription,
}

impl EventEmitter<ListEvent> for ListState {}

impl ListState {
    pub fn new(columns: Vec<Column>, cx: &mut Context<Self>) -> Self {
        let tree = cx.new(|cx| TreeState::new(cx));
        let _expansion = cx.subscribe(&tree, |list, _, event: &TreeEvent, _| match event {
            TreeEvent::Expanded(id) => _ = list.expanded.borrow_mut().insert(id.clone()),
            TreeEvent::Collapsed(id) => _ = list.expanded.borrow_mut().remove(id),
        });
        ListState {
            tree,
            columns: Rc::new(columns),
            drawn: Rc::default(),
            parents: HashMap::new(),
            folders: HashSet::new(),
            rows: Rc::new([]),
            expanded: Rc::default(),
            sort: None,
            editing: Rc::default(),
            anchor: Rc::default(),
            within: cx.focus_handle(),
            held: false,
            current: None,
            dropping: drag::Dropping::default(),
            moves: None,
            cut: None,
            _expansion,
        }
    }

    pub fn set_rows(&mut self, rows: &[Row], cx: &mut Context<Self>) {
        self.rows = rows.into();
        self.rebuild(cx);
        self.tree.update(cx, |tree, _| {
            if let Some(ix) = tree.selected_index() {
                tree.scroll_to_item(ix, ScrollStrategy::Nearest);
            }
        });
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let selected = self.selected(cx);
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
        });
        cx.notify();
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

    pub fn selected(&self, cx: &App) -> Option<SharedString> {
        self.tree.read(cx).selected_item().map(|i| i.id.clone())
    }

    pub fn select(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let mut up = self.parents.get(id).cloned();
        while let Some(folder) = up {
            self.expanded.borrow_mut().insert(folder.clone());
            up = self.parents.get(&folder).cloned();
        }
        self.tree.update(cx, |tree, cx| {
            tree.set_selected_item(Some(&TreeItem::new(id.clone(), "")), cx);
            tree.reveal_item(id, ScrollStrategy::Nearest, cx);
        });
    }

    pub fn set_columns(&mut self, columns: Vec<Column>, cx: &mut Context<Self>) {
        self.columns = Rc::new(columns);
        cx.notify();
    }

    pub fn sorted(&mut self, column: usize, descending: bool, cx: &mut Context<Self>) {
        self.sort = Some((column, descending));
        cx.notify();
    }

    pub fn set_current(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        if self.current != id {
            self.current = id;
            cx.notify();
        }
    }

    pub(crate) fn select_end(&mut self, last: bool, cx: &mut Context<Self>) {
        let none = self.tree.read(cx).selected_index().is_none();
        let tree = self.tree.read(cx);
        let count = (0..).take_while(|ix| tree.entry(*ix).is_some()).count();
        if none && count > 0 {
            let at = if last { count - 1 } else { 0 };
            self.tree
                .update(cx, |tree, cx| tree.set_selected_index(Some(at), cx));
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.tree
            .update(cx, |tree, cx| tree.set_selected_index(None, cx));
        cx.notify();
    }

    pub fn hold(&mut self, held: bool, cx: &mut Context<Self>) {
        self.held = held;
        cx.notify();
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.within.clone()
    }

    pub fn contains_focus(&self, window: &Window, cx: &App) -> bool {
        // The containment check reads the last frame, which a field just made lacks.
        let naming = self.editing.borrow().as_ref().is_some_and(|e| {
            e.field
                .read(cx)
                .input()
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        });
        naming || self.within.contains_focused(window, cx)
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
    }

    pub fn edit(
        &mut self,
        id: SharedString,
        text: &str,
        hint: Hint,
        check: Check,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = cx.new(|cx| PromptField::new(text, hint, check, window, cx));
        let named = id.clone();
        let _events = cx.subscribe_in(
            &field,
            window,
            move |l, _, e: &PromptEvent, w, cx| match e {
                PromptEvent::Commit(to) => cx.emit(ListEvent::Renamed {
                    id: named.clone(),
                    to: to.clone(),
                }),
                PromptEvent::Cancel => l.cancel_editing(w, cx),
            },
        );
        *self.editing.borrow_mut() = Some(Editing { id, field, _events });
        cx.notify();
    }

    pub fn answer(
        &mut self,
        id: &str,
        answer: Result<(), SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let field = self
            .editing
            .borrow()
            .as_ref()
            .filter(|e| e.id == id)
            .map(|e| e.field.clone());
        let Some(field) = field else {
            return false;
        };
        match answer {
            Ok(()) if field.focus_handle(cx).contains_focused(window, cx) => {
                self.stop_editing(window, cx)
            }
            Ok(()) => {
                self.editing.borrow_mut().take();
                cx.notify();
            }
            Err(why) => field.update(cx, |f, cx| f.refuse(why, window, cx)),
        }
        true
    }

    pub fn waiting(&self, cx: &App) -> bool {
        let editing = self.editing.borrow();
        editing.as_ref().is_some_and(|e| e.field.read(cx).waiting())
    }

    fn stop_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.borrow_mut().take().is_some() {
            self.focus(window, cx);
            cx.notify();
        }
    }

    fn cancel_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.borrow_mut().take().is_some() {
            self.focus(window, cx);
            cx.emit(ListEvent::EditCancelled);
            cx.notify();
        }
    }

    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        if self.editing.borrow().is_none() {
            cx.emit(ListEvent::Paste(self.selected(cx)));
        }
    }

    pub fn editing(&self) -> Option<SharedString> {
        self.editing.borrow().as_ref().map(|e| e.id.clone())
    }

    fn ask(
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

    pub fn is_expanded(&self, id: &str) -> bool {
        self.expanded.borrow().contains(id)
    }

    pub(crate) fn toggle_empty_folder(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if !self.folders.contains(id) {
            return;
        }
        let mut expanded = self.expanded.borrow_mut();
        if !expanded.remove(id) {
            expanded.insert(id.clone());
        }
        drop(expanded);
        cx.notify();
    }

    pub(crate) fn arrow_empty_folder(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.editing.borrow().is_some() {
            return;
        }
        let Some(entry) = self.tree.read(cx).selected_entry() else {
            return;
        };
        let id = entry.item().id.clone();
        if entry.is_folder() || !self.folders.contains(&id) {
            return;
        }
        let changed = {
            let mut expanded = self.expanded.borrow_mut();
            if open {
                expanded.insert(id)
            } else {
                expanded.remove(&id)
            }
        };
        if changed {
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub fn remap_expanded(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        let mut expanded = self.expanded.borrow_mut();
        let next: HashSet<SharedString> = expanded
            .drain()
            .map(|id| {
                if id.as_ref() == from {
                    SharedString::from(to.to_owned())
                } else if let Some(rest) = id.as_ref().strip_prefix(&prefix) {
                    SharedString::from(format!("{to}/{rest}"))
                } else {
                    id
                }
            })
            .collect();
        *expanded = next;
    }

    pub(crate) fn parents(&self) -> &HashMap<SharedString, SharedString> {
        &self.parents
    }

    pub(crate) fn folders(&self) -> &HashSet<SharedString> {
        &self.folders
    }

    fn open_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.tree.read(cx).selected_entry() else {
            return;
        };
        if self.editing.borrow().is_some() {
            return;
        }
        let id = entry.item().id.clone();
        if entry.is_folder() {
            window.dispatch_action(Box::new(Confirm { secondary: false }), cx);
        } else if self.folders.contains(&id) {
            self.toggle_empty_folder(&id, cx);
        } else {
            cx.emit(ListEvent::Open(id));
        }
    }
}
