use super::row::row;
use super::{
    ARROW, BUTTON, Column, Copy, Cut, Editing, GAP, ListEvent, ListState, Menu, Open, Paste, ROW,
    Remove, Rename, TITLE_PAD, Uncut, drag,
};
use crate::{Button, Icon, Palette, Probed};
use gpui::{
    App, AvailableSpace, Bounds, ContentMask, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement, StyleRefinement, Styled,
    Window, canvas, div, prelude::FluentBuilder, px,
};
use gpui_base::{Scrollbar, Tree};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

#[derive(IntoElement)]
pub struct List {
    state: Entity<ListState>,
    p: Palette,
    empty: SharedString,
    name: SharedString,
    menu: bool,
    removable: bool,
    by_key: bool,
    headless: bool,
    open_on_click: bool,
}

pub fn list(state: &Entity<ListState>, p: Palette) -> List {
    List {
        state: state.clone(),
        p,
        empty: SharedString::default(),
        name: SharedString::default(),
        menu: false,
        removable: false,
        by_key: false,
        headless: false,
        open_on_click: false,
    }
}

impl List {
    pub fn named(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    pub fn with_menu(mut self) -> Self {
        self.menu = true;
        self
    }

    pub fn removable(mut self) -> Self {
        self.removable = true;
        self
    }

    pub fn removable_by_key(mut self) -> Self {
        self.by_key = true;
        self
    }

    pub fn headless(mut self) -> Self {
        self.headless = true;
        self
    }

    pub fn open_on_click(mut self) -> Self {
        self.open_on_click = true;
        self
    }

    pub fn empty(mut self, text: impl Into<SharedString>) -> Self {
        self.empty = text.into();
        self
    }
}

#[derive(Clone)]
pub(super) struct Look {
    pub(super) columns: Rc<Vec<Column>>,
    pub(super) p: Palette,
    pub(super) name: SharedString,
    pub(super) menu: bool,
    pub(super) removable: bool,
    pub(super) movable: bool,
    pub(super) open_on_click: bool,
    pub(super) icons: bool,
    pub(super) editing: Rc<RefCell<Option<Editing>>>,
    pub(super) expanded: Rc<RefCell<HashSet<SharedString>>>,
    pub(super) anchor: Rc<std::cell::Cell<Option<gpui::Point<gpui::Pixels>>>>,
    pub(super) band: HashSet<SharedString>,
    pub(super) cut: Option<SharedString>,
    pub(super) editing_drawn: Rc<std::cell::Cell<bool>>,
}

impl Look {
    pub(super) fn buttons(&self) -> f32 {
        BUTTON * (self.menu as u8 + self.removable as u8) as f32
    }
}

impl RenderOnce for List {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = self.p;
        if let Some(field) = self.state.update(cx, |s, _| s.lost_focus.take())
            && (field.is_focused(window) || window.focused(cx).is_none())
        {
            self.state.update(cx, |s, cx| s.focus(window, cx));
        }
        let s = self.state.read(cx);
        let (tree, drawn, sort) = (s.tree.clone(), s.drawn.clone(), s.sort);
        let icons = drawn.borrow().values().any(|d| d.icon.is_some());
        let landing = s.landing(cx);
        let look = Look {
            columns: s.columns.clone(),
            p,
            name: self.name.clone(),
            menu: self.menu,
            removable: self.removable,
            movable: s.movable(),
            open_on_click: self.open_on_click,
            icons,
            editing: s.editing.clone(),
            expanded: s.expanded.clone(),
            anchor: s.anchor.clone(),
            band: s.band(&landing),
            cut: s.cut.clone(),
            editing_drawn: Rc::default(),
        };
        let offscreen = offscreen_prompt(&look);
        let (to_top, movable) = (landing == Some(None), look.movable);
        let has_rows = tree.read(cx).entry(0).is_some();
        let scroll = tree.read(cx).scroll_handle().clone();
        let header = header(&self.state, &look, sort);
        let state = self.state.clone();
        let within = s.within.clone();
        let current = s.current.clone();
        let focused = s.held || s.contains_focus(window, cx);
        let rows = Tree::new(&tree)
            .size_full()
            .list_style(StyleRefinement::default().size_full())
            .item(move |_, entry, at, _, _| {
                let drawn = drawn
                    .borrow()
                    .get(&entry.item().id)
                    .cloned()
                    .unwrap_or_default();
                let selected = focused && at.is_selected();
                let here = !focused && current.as_ref() == Some(&entry.item().id);
                row(entry, (selected, here), &drawn, &state, &look).into_any_element()
            });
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
        let (clear, place) = (self.state.downgrade(), self.state.downgrade());
        let body_name = named(&self.name, "body".into());
        let body = div()
            .id(body_name.clone())
            .probe(body_name)
            .flex_1()
            .min_h_0()
            .relative()
            .on_click(move |_, _, cx| _ = clear.update(cx, |s, cx| s.clear_selection(cx)))
            .when(self.menu, |d| {
                d.on_mouse_down(MouseButton::Right, move |e, _, cx| {
                    _ = place.update(cx, |s, cx| s.place_menu(e.position, cx));
                })
            })
            .child(rows)
            .child(offscreen)
            .children(has_rows.then(|| Scrollbar::vertical(&scroll)))
            .children(empty)
            .when(to_top, |d| drag::lit(d, "top", &p))
            .when(movable, |d| drag::top(d, &self.state));
        let (menu, removable) = (self.menu, self.removable || self.by_key);
        let (down, up, right, left) = (
            self.state.clone(),
            self.state.clone(),
            self.state.clone(),
            self.state.clone(),
        );
        div()
            .track_focus(&within)
            .capture_action(move |_: &gpui_base::actions::SelectDown, _, cx| {
                down.update(cx, |s, cx| s.select_end(false, cx));
            })
            .capture_action(move |_: &gpui_base::actions::SelectUp, _, cx| {
                up.update(cx, |s, cx| s.select_end(true, cx));
            })
            .capture_action(move |_: &gpui_base::actions::SelectRight, _, cx| {
                right.update(cx, |s, cx| s.arrow_empty_folder(true, cx));
            })
            .capture_action(move |_: &gpui_base::actions::SelectLeft, _, cx| {
                left.update(cx, |s, cx| s.arrow_empty_folder(false, cx));
            })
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
            .when(removable, |d| {
                d.on_action(window.listener_for(&self.state, |s, _: &Cut, _, cx| {
                    s.ask(|id, _| Some(ListEvent::Cut(id)), cx)
                }))
                .on_action(window.listener_for(&self.state, |s, _: &Copy, _, cx| {
                    s.ask(|id, _| Some(ListEvent::Copy(id)), cx)
                }))
                .on_action(window.listener_for(&self.state, |s, _: &Paste, _, cx| s.paste(cx)))
            })
            .on_action(window.listener_for(&self.state, |s, _: &Uncut, _, cx| s.uncut(cx)))
            .on_action(window.listener_for(&self.state, move |s, _: &Menu, _, cx| {
                s.ask(
                    |id, at| {
                        menu.then_some(ListEvent::Menu {
                            id: Some(id),
                            at: at?,
                        })
                    },
                    cx,
                )
            }))
            .when(!self.headless, |d| d.child(header))
            .child(body)
    }
}

fn offscreen_prompt(look: &Look) -> impl IntoElement + use<> {
    let (drawn, editing, p) = (look.editing_drawn.clone(), look.editing.clone(), look.p);
    canvas(
        move |bounds, window, cx| {
            if drawn.get() {
                return None;
            }
            let field = editing.borrow().as_ref().map(|e| e.field.clone())?;
            let mut field = crate::prompt_field(&field, &p).into_any_element();
            let space = bounds.size.map(AvailableSpace::Definite);
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                field.prepaint_as_root(bounds.origin, space, window, cx)
            });
            Some(field)
        },
        |_, field, window, cx| {
            if let Some(mut field) = field {
                let mask = ContentMask {
                    bounds: Bounds::default(),
                };
                window.with_content_mask(Some(mask), |window| field.paint(window, cx));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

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

pub(super) fn sized<E: Styled>(el: E, column: &Column, more: f32) -> E {
    match column.width {
        Some(w) => el.w(px(w + more)).flex_none(),
        None => el.flex_1().min_w_0(),
    }
}

pub(super) const ICON: f32 = 14.;
pub(super) const ICON_GAP: f32 = 6.;

fn lead(icons: bool) -> f32 {
    match icons {
        true => ARROW + ICON + ICON_GAP,
        false => ARROW,
    }
}

pub(super) fn named(list: &str, what: String) -> SharedString {
    match list {
        "" => what.into(),
        list => format!("{list}-{what}").into(),
    }
}
