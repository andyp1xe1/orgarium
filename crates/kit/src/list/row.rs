use super::view::{ICON, ICON_GAP, Look, named, sized};
use super::{
    ARROW, BUTTON, Cell, Column, Drawn, GAP, INDENT, ListEvent, ListState, ROW, ROW_GROUP, SPACE,
    drag,
};
use crate::{Button, Icon, Palette, Probed, look};
use gpui::{
    App, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, canvas, div, prelude::FluentBuilder, px,
};
use gpui_base::TreeEntry;
use std::rc::Rc;

pub(super) fn row(
    entry: &TreeEntry,
    (selected, here): (bool, bool),
    drawn: &Drawn,
    state: &Entity<ListState>,
    look: &Look,
) -> impl IntoElement + use<> {
    let id = entry.item().id.clone();
    let is_folder = entry.is_folder() || drawn.folder;
    let empty_folder = drawn.folder && !entry.is_folder();
    let expanded = entry.is_expanded() || (empty_folder && look.expanded.borrow().contains(&id));
    let icon = match (drawn.icon, expanded) {
        (Some(Icon::Folder), true) => Some(Icon::FolderOpen),
        (icon, _) => icon,
    };
    let (p, list) = (&look.p, look.name.as_ref());
    let arrow = match (is_folder, expanded) {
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
                (0, Some(field)) => crate::prompt_field(field, p).into_any_element(),
                _ => content(cell, c, name, selected, p).into_any_element(),
            };
            sized(div(), c, 0.)
                .flex()
                .items_center()
                .whitespace_nowrap()
                .when(i > 0, |d| d.text_color(p.muted))
                .children(lead)
                .child(shown)
                .when(
                    i == 0 && empty_folder && expanded && editing.is_none(),
                    |d| {
                        d.child(
                            div()
                                .flex_none()
                                .ml(px(8.))
                                .text_size(px(11.))
                                .text_color(p.muted)
                                .child("Empty"),
                        )
                    },
                )
        });
    let state_mark = look::State {
        cursor: selected,
        hovered: here,
        ..Default::default()
    };
    let fills = look::Fills {
        text: p.ink,
        chosen: p.chosen,
        cursor: p.chosen.1,
    };
    let name = named(list, format!("row-{id}"));
    let fill = div()
        .size_full()
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(GAP))
        .rounded(px(crate::RADIUS));
    let ask = asker(state, &id);
    let (opened, menu) = (ask.clone(), ask.clone());
    let wanted = look.menu;
    let one_click = look.open_on_click && !is_folder;
    let lit = look::hover(p);
    let landing = look.band.contains(&id);
    let cut = look.cut.as_ref() == Some(&id);
    let cut_name = SharedString::from(format!("cut-{id}"));
    let fill = look::item(fill, name.clone(), state_mark, fills, p.paper, false, p)
        .when(!selected && !here && !landing, |f| {
            f.group_hover(ROW_GROUP, move |s| s.bg(lit))
        })
        .when(cut, |f| f.opacity(0.45).note(move || cut_name))
        .children(cells)
        .children(buttons(&id, selected, look, ask))
        .when(editing.is_some(), |f| {
            let drawn = look.editing_drawn.clone();
            f.child(canvas(move |_, _, _| drawn.set(true), |_, _, _, _| {}).absolute())
        });
    div()
        .id(name.clone())
        .group(ROW_GROUP)
        .probe(name)
        .h(px(ROW))
        .py(px(SPACE))
        .when(landing, |d| drag::lit(d, &id, p))
        .child(fill)
        .when(look.movable, |el| {
            let label = drawn.cells.first().map(Cell::text).unwrap_or_default();
            drag::row(el, state, &id, label, drawn.icon, *p)
        })
        .on_click(move |e, _, cx| {
            cx.stop_propagation();
            if empty_folder {
                opened(Ask::ToggleFolder, cx);
            } else if !is_folder && e.click_count() == if one_click { 1 } else { 2 } {
                opened(Ask::Open, cx);
            }
        })
        .on_mouse_down(MouseButton::Right, move |e, _, cx| {
            cx.stop_propagation();
            if wanted {
                menu(Ask::Menu(e.position), cx);
            }
        })
}

type Asker = Rc<dyn Fn(Ask, &mut App)>;

#[derive(Clone, Copy)]
enum Ask {
    Open,
    ToggleFolder,
    Menu(gpui::Point<gpui::Pixels>),
    Remove,
}

fn asker(state: &Entity<ListState>, id: &SharedString) -> Asker {
    let (weak, id) = (state.downgrade(), id.clone());
    Rc::new(move |ask, cx| {
        let id = id.clone();
        _ = weak.update(cx, |s, cx| {
            if s.waiting(cx) && matches!(ask, Ask::Menu(_) | Ask::Remove) {
                return;
            }
            s.select(&id, cx);
            match ask {
                Ask::ToggleFolder => s.toggle_empty_folder(&id, cx),
                Ask::Open => cx.emit(ListEvent::Open(id)),
                Ask::Menu(at) => cx.emit(ListEvent::Menu { id: Some(id), at }),
                Ask::Remove => cx.emit(ListEvent::Remove(id)),
            }
        });
    })
}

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
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(!selected, |d| {
                d.opacity(0.).group_hover(ROW_GROUP, |s| s.opacity(1.))
            })
            .children(more)
            .children(x),
    )
}

fn content(
    cell: &Cell,
    column: &Column,
    name: impl Fn() -> SharedString,
    selected: bool,
    p: &Palette,
) -> impl IntoElement {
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
        Cell::Text(text) => fit.child(div().min_w_0().text_ellipsis_middle().child(text.clone())),
        Cell::Tags(tags) => fit
            .gap(px(crate::chip::GAP))
            .children(tags.iter().enumerate().map(|(n, tag)| {
                crate::chip::chip(tag.clone(), (p.muted, chip))
                    .probe(SharedString::from(format!("{}-tag-{n}", name())))
                    .when(!selected, |d| d.group_hover(ROW_GROUP, |s| s.bg(lit)))
            })),
    }
}
