//! How a list draws: its column titles, its rows and their cells, and the buttons a row shows under the pointer.
use super::{
    ARROW, BUTTON, Cell, Column, Drawn, Editing, GAP, INDENT, ListEvent, ListState, Menu, Open,
    ROW, ROW_GROUP, Remove, Rename, TITLE_PAD, drag,
};
use crate::{Button, Icon, Palette, Probed, look};
use gpui::{
    App, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, StyleRefinement, Styled, Window, canvas, div,
    prelude::FluentBuilder, px,
};
use gpui_base::{Scrollbar, Tree, TreeEntry};
use std::cell::RefCell;
use std::rc::Rc;

/// The list `state` draws, in the colours of `p`.
#[derive(IntoElement)]
pub struct List {
    state: Entity<ListState>,
    p: Palette,
    empty: SharedString,
    name: SharedString,
    menu: bool,
    removable: bool,
    by_key: bool,
    movable: bool,
    headless: bool,
    open_on_click: bool,
}

/// Draw `state` in `p`.
pub fn list(state: &Entity<ListState>, p: Palette) -> List {
    List {
        state: state.clone(),
        p,
        empty: SharedString::default(),
        name: SharedString::default(),
        menu: false,
        removable: false,
        by_key: false,
        movable: false,
        headless: false,
        open_on_click: false,
    }
}

impl List {
    /// A name for the list's titles and rows, such as `recent-column-0`, where a window draws more than one list.
    pub fn named(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    /// Rows have commands: a ⋯ under the pointer and on the selected row, a right click, and Shift+F10 show them.
    pub fn with_menu(mut self) -> Self {
        self.menu = true;
        self
    }

    /// Rows can be taken away: a × under the pointer and on the selected row, and Delete.
    pub fn removable(mut self) -> Self {
        self.removable = true;
        self
    }

    /// Delete removes rows, with no × button.
    pub fn removable_by_key(mut self) -> Self {
        self.by_key = true;
        self
    }

    /// Rows can be dragged onto folders, or to the space below the rows for the top level.
    pub fn movable(mut self) -> Self {
        self.movable = true;
        self
    }

    /// No column titles, as in a sidebar.
    pub fn headless(mut self) -> Self {
        self.headless = true;
        self
    }

    /// One click opens a row that is not a folder, as in a sidebar. A folder opens or closes on one click anyway.
    pub fn open_on_click(mut self) -> Self {
        self.open_on_click = true;
        self
    }

    /// What the list says when it has no rows.
    pub fn empty(mut self, text: impl Into<SharedString>) -> Self {
        self.empty = text.into();
        self
    }
}

/// What every row of one list draws with.
#[derive(Clone)]
struct Look {
    columns: Rc<Vec<Column>>,
    p: Palette,
    name: SharedString,
    menu: bool,
    removable: bool,
    movable: bool,
    open_on_click: bool,
    /// Whether any row has an icon, so the first title leaves room for it.
    icons: bool,
    editing: Rc<RefCell<Option<Editing>>>,
    anchor: Rc<std::cell::Cell<Option<gpui::Point<gpui::Pixels>>>>,
}

impl Look {
    /// How wide the buttons at the end of a row are, together.
    fn buttons(&self) -> f32 {
        BUTTON * (self.menu as u8 + self.removable as u8) as f32
    }
}

impl RenderOnce for List {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = self.p;
        let s = self.state.read(cx);
        let (tree, drawn, sort) = (s.tree.clone(), s.drawn.clone(), s.sort);
        let icons = drawn.borrow().values().any(|d| d.icon.is_some());
        let look = Look {
            columns: s.columns.clone(),
            p,
            name: self.name.clone(),
            menu: self.menu,
            removable: self.removable,
            movable: self.movable,
            open_on_click: self.open_on_click,
            icons,
            editing: s.editing.clone(),
            anchor: s.anchor.clone(),
        };
        let has_rows = tree.read(cx).entry(0).is_some();
        let scroll = tree.read(cx).scroll_handle().clone();
        let header = header(&self.state, &look, sort);
        let state = self.state.clone();
        let within = s.within.clone();
        let focused = s.held || within.contains_focused(window, cx);
        let rows = Tree::new(&tree)
            .size_full()
            .list_style(StyleRefinement::default().size_full())
            .item(move |_, entry, at, _, _| {
                let drawn = drawn
                    .borrow()
                    .get(&entry.item().id)
                    .cloned()
                    .unwrap_or_default();
                let selected = at.is_selected() && focused;
                row(entry, selected, &drawn, &state, &look).into_any_element()
            });
        // An empty list still draws its tree, under the words, so it keeps the keys.
        let empty = (!has_rows).then(|| {
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .child(self.empty)
        });
        let body = div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(rows)
            .children(has_rows.then(|| Scrollbar::vertical(&scroll)))
            .children(empty)
            .when(self.movable, |d| drag::top(d, &self.state));
        let (menu, removable) = (self.menu, self.removable || self.by_key);
        div()
            .track_focus(&within)
            .size_full()
            .flex()
            .flex_col()
            .font_family(p.font)
            .text_size(px(13.))
            .text_color(p.ink)
            .on_action(
                window.listener_for(&self.state, |s, _: &Open, w, cx| s.open_selected(w, cx)),
            )
            .on_action(window.listener_for(&self.state, |s, _: &Rename, _, cx| {
                s.ask(|id, _| Some(ListEvent::Rename(id)), cx)
            }))
            .on_action(
                window.listener_for(&self.state, move |s, _: &Remove, _, cx| {
                    s.ask(|id, _| removable.then_some(ListEvent::Remove(id)), cx)
                }),
            )
            .on_action(window.listener_for(&self.state, move |s, _: &Menu, _, cx| {
                s.ask(|id, at| menu.then_some(ListEvent::Menu { id, at: at? }), cx)
            }))
            .on_action(
                window.listener_for(&self.state, |s, _: &crate::field::Escape, w, cx| {
                    s.stop_editing(w, cx)
                }),
            )
            .when(!self.headless, |d| d.child(header))
            .child(body)
    }
}

/// The column titles: each a button that asks to sort by its column, the sorted one with its arrow.
fn header(
    state: &Entity<ListState>,
    look: &Look,
    sort: Option<(usize, bool)>,
) -> impl IntoElement + use<> {
    let (p, name) = (look.p, look.name.as_ref());
    let titles = look.columns.iter().enumerate().map(|(i, c)| {
        let arrow = match sort {
            Some((at, true)) if at == i => Some(Icon::ChevronDown),
            Some((at, false)) if at == i => Some(Icon::ChevronUp),
            _ => None,
        };
        let weak = state.downgrade();
        let title = Button::new(named(name, format!("column-{i}")), c.title.clone(), p)
            .when_some(arrow, Button::end_icon)
            .tab_stop(false)
            .px(px(TITLE_PAD))
            .on_click(move |_, _, cx| _ = weak.update(cx, |_, cx| cx.emit(ListEvent::Sort(i))));
        sized(div(), c, 2. * TITLE_PAD)
            .mx(px(-TITLE_PAD))
            .flex()
            .when(c.end, |d| d.justify_end())
            .when(i == 0, |d| d.pl(px(lead(look.icons))))
            .child(title)
    });
    div()
        .flex_none()
        .h(px(ROW + 4.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(GAP))
        .border_b_1()
        .border_color(p.edge)
        .text_color(p.muted)
        .children(titles)
        .when(look.buttons() > 0., |d| {
            d.child(div().flex_none().w(px(look.buttons())))
        })
}

/// `el` as wide as `column` says, and `more` wider if it is fixed.
fn sized<E: Styled>(el: E, column: &Column, more: f32) -> E {
    match column.width {
        Some(w) => el.w(px(w + more)).flex_none(),
        None => el.flex_1().min_w_0(),
    }
}

/// One row: its folder arrow, its cells, the selection's fill, its buttons, a double click that opens it, and a
/// right click that shows its commands.
fn row(
    entry: &TreeEntry,
    selected: bool,
    drawn: &Drawn,
    state: &Entity<ListState>,
    look: &Look,
) -> impl IntoElement + use<> {
    let icon = match (drawn.icon, entry.is_expanded()) {
        (Some(Icon::Folder), true) => Some(Icon::FolderOpen),
        (icon, _) => icon,
    };
    let (p, list) = (&look.p, look.name.as_ref());
    let id = entry.item().id.clone();
    let arrow = match (entry.is_folder(), entry.is_expanded()) {
        (false, _) => None,
        (true, true) => Some(Icon::ChevronDown),
        (true, false) => Some(Icon::ChevronRight),
    };
    let editing = look
        .editing
        .borrow()
        .as_ref()
        .filter(|e| e.id == id)
        .map(|e| e.field.clone());
    let cells = look
        .columns
        .iter()
        .zip(&drawn.cells)
        .enumerate()
        .map(|(i, (c, cell))| {
            let lead = (i == 0).then(|| {
                let slot = div().flex_none().w(px(ARROW)).flex().items_center();
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(px(INDENT * entry.depth() as f32))
                    .child(slot.children(arrow.map(|a| a.draw(12., p.muted))))
                    .children(icon.map(|i| div().mr(px(ICON_GAP)).child(i.draw(ICON, p.muted))))
            });
            let name = || named(list, format!("row-{id}-{i}"));
            let shown = match (i, &editing) {
                (0, Some(field)) => crate::field::in_place(field, p).into_any_element(),
                _ => content(cell, c, name, selected, p).into_any_element(),
            };
            sized(div(), c, 0.)
                .flex()
                .items_center()
                .whitespace_nowrap()
                .when(i > 0, |d| d.text_color(p.muted))
                .children(lead)
                .child(shown)
        });
    // The selection takes the cursor's flat fill in the chosen colour: no shadow, as rows lie flat.
    let state_mark = look::State {
        cursor: selected,
        ..Default::default()
    };
    let fills = look::Fills {
        text: p.ink,
        chosen: p.chosen,
        cursor: p.chosen.1,
    };
    let name = named(list, format!("row-{id}"));
    let el = div()
        .id(name.clone())
        .group(ROW_GROUP)
        .probe(name.clone())
        .h(px(ROW))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(GAP))
        .rounded(px(crate::RADIUS));
    let ask = asker(state, &id);
    let (opened, menu) = (ask.clone(), ask.clone());
    let wanted = look.menu;
    let one_click = look.open_on_click && !entry.is_folder() && !drawn.folder;
    look::item(el, name, state_mark, fills, p.paper, true, p)
        .children(cells)
        .children(buttons(&id, selected, look, ask))
        .when(look.movable, |el| {
            let label = drawn.cells.first().map(Cell::text).unwrap_or_default();
            drag::row(el, state, &id, label, drawn.icon, *p)
        })
        .on_click(move |e, _, cx| {
            if e.click_count() == if one_click { 1 } else { 2 } {
                opened(Ask::Open, cx);
            }
        })
        .on_mouse_down(MouseButton::Right, move |e, _, cx| {
            if wanted {
                menu(Ask::Menu(e.position), cx);
            }
        })
}

/// Asks the list for something of one row.
type Asker = Rc<dyn Fn(Ask, &mut App)>;

/// What a row asks of its list.
#[derive(Clone, Copy)]
enum Ask {
    Open,
    Menu(gpui::Point<gpui::Pixels>),
    Remove,
}

/// Ask the list in `state` for something of the row `id`: the row is selected first, then the list says so.
fn asker(state: &Entity<ListState>, id: &SharedString) -> Asker {
    let (weak, id) = (state.downgrade(), id.clone());
    Rc::new(move |ask, cx| {
        let id = id.clone();
        _ = weak.update(cx, |s, cx| {
            s.select(&id, cx);
            cx.emit(match ask {
                Ask::Open => ListEvent::Open(id),
                Ask::Menu(at) => ListEvent::Menu { id, at },
                Ask::Remove => ListEvent::Remove(id),
            });
        });
    })
}

/// The ⋯ and the × at the end of a row: shown under the pointer, and on the selected row, whose ⋯ marks where
/// Shift+F10 shows the menu.
fn buttons(id: &SharedString, selected: bool, look: &Look, ask: Asker) -> Option<gpui::Div> {
    if look.buttons() == 0. {
        return None;
    }
    let quiet = Palette {
        ink: look.p.muted,
        ..look.p
    };
    let (menu, remove) = (ask.clone(), ask);
    let more = look.menu.then(|| {
        let anchor = look.anchor.clone();
        let mark = canvas(
            move |b, _, _| {
                if selected {
                    anchor.set(Some(gpui::point(b.left(), b.bottom())));
                }
            },
            |_, _, _, _| {},
        );
        let button = Button::new(named(&look.name, format!("row-{id}-menu")), "", quiet)
            .icon(Icon::Ellipsis)
            .label("Commands")
            .tab_stop(false)
            .w(px(BUTTON))
            .h(px(BUTTON))
            .on_click(move |e, _, cx| menu(Ask::Menu(e.position()), cx));
        div()
            .relative()
            .child(button)
            .child(mark.absolute().size_full())
    });
    let x = look.removable.then(|| {
        Button::new(named(&look.name, format!("row-{id}-remove")), "", quiet)
            .icon(Icon::X)
            .label("Remove")
            .tab_stop(false)
            .w(px(BUTTON))
            .h(px(BUTTON))
            .on_click(move |_, _, cx| remove(Ask::Remove, cx))
    });
    Some(
        div()
            .flex_none()
            .flex()
            .w(px(look.buttons()))
            .when(!selected, |d| {
                d.opacity(0.).group_hover(ROW_GROUP, |s| s.opacity(1.))
            })
            .children(more)
            .children(x),
    )
}

/// A cell's content, cut short with an ellipsis, or its chips cut at the cell's edge.
fn content(
    cell: &Cell,
    column: &Column,
    name: impl Fn() -> SharedString,
    selected: bool,
    p: &Palette,
) -> impl IntoElement {
    // A chip on a lit row goes one step darker than the row, so it never sinks into the selection or the hover.
    let chip = match selected {
        true => look::deeper(p.chosen.1, p),
        false => p.hover,
    };
    let lit = look::deeper(p.hover, p);
    let fit = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .overflow_hidden()
        .when(column.end, |d| d.justify_end());
    match cell {
        Cell::Text(text) => fit.child(div().min_w_0().text_ellipsis().child(text.clone())),
        Cell::Tags(tags) => fit
            .gap(px(crate::chip::GAP))
            .children(tags.iter().enumerate().map(|(n, tag)| {
                crate::chip::chip(tag.clone(), (p.muted, chip))
                    .probe(SharedString::from(format!("{}-tag-{n}", name())))
                    .when(!selected, |d| d.group_hover(ROW_GROUP, |s| s.bg(lit)))
            })),
    }
}

const ICON: f32 = 14.;
const ICON_GAP: f32 = 6.;

/// How far the first column's text sits in on a top-level row.
fn lead(icons: bool) -> f32 {
    match icons {
        true => ARROW + ICON + ICON_GAP,
        false => ARROW,
    }
}

/// `what` under the list's name, if it has one.
fn named(list: &str, what: String) -> SharedString {
    match list {
        "" => what.into(),
        list => format!("{list}-{what}").into(),
    }
}
