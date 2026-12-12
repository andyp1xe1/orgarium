use super::drawer::{DRAWER, INSET};
use super::drawer_drag::{MIN, PAGE_ROOM, Zone};
use super::frame::Frame;
use super::notebook_tree::NotebookTree;
use super::spine::{FONT, TOP, WIDTH};
use gpui::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, Styled, Window,
    canvas, div, px,
};
use note_page::style;
use runtime::spine::Key;
use ui_kit::{Button, Card, Icon};

impl Frame {
    fn fit_drawer(&self, width: f32, cx: &mut Context<Self>) {
        if let Some(tree) = self.drawer.tree() {
            tree.update(cx, |t, cx| t.fit(width, cx));
        }
        if let Some(home) = self.drawer.home() {
            home.update(cx, |h, cx| h.fit(width, cx));
        }
    }

    fn drawn_width(&self, window: &Window) -> f32 {
        let room = f32::from(window.viewport_size().width) - WIDTH - PAGE_ROOM;
        self.drawer_width(window).min(room).max(MIN)
    }

    fn edge(&self, left: f32, inset: f32, cx: &mut Context<Self>) -> AnyElement {
        let (moved, let_go) = (cx.weak_entity(), cx.weak_entity());
        ui_kit::grip(
            "drawer-grip",
            move |x, window, cx| _ = moved.update(cx, |f, cx| f.drag_edge(x, window, cx)),
            move |window, cx| _ = let_go.update(cx, |f, cx| f.let_edge(window, cx)),
        )
        .absolute()
        .top(px(inset))
        .bottom(px(inset))
        .w(px(8.))
        .left(px(left - 4.))
        .into_any_element()
    }

    fn drawer_header(&self, floating: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let quiet = ui_kit::Palette {
            ink: style::muted(),
            ..style::palette()
        };
        let page = Button::new("drawer-notebook", "", quiet)
            .icon(Icon::Maximize)
            .label("Open as a page")
            .on_click(cx.listener(|f, _, w, cx| {
                let book = f.drawer.shows().clone();
                f.show_page(book, w, cx)
            }));
        let (pad, height) = match floating {
            true => (8., f32::from(super::chrome::HEADER_HEIGHT) - 2. * INSET),
            false => (8., f32::from(super::chrome::HEADER_HEIGHT)),
        };
        self.header_keys(div(), cx)
            .flex_none()
            .overflow_hidden()
            .pl(px(pad))
            .h(px(height))
            .flex()
            .items_center()
            .gap(px(2.))
            .child(self.steps(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(6.))
                    .overflow_hidden()
                    .flex()
                    .child(self.title(true, false, cx)),
            )
            .child(page)
    }

    fn drawer_tools(
        &self,
        tree: &Entity<NotebookTree>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = style::palette();
        let (filter, is_tree) = {
            let t = tree.read(cx);
            (t.filter.clone(), t.tree())
        };
        let view = |id: &'static str, icon, name: &'static str, to: bool| {
            let tree = tree.clone();
            Button::new(id, "", p)
                .icon(icon)
                .label(name)
                .on(is_tree == to)
                .on_click(move |_, _, cx| tree.update(cx, |t, cx| t.set_tree(to, cx)))
        };
        let new = |id: &'static str, icon, label: &'static str, folder: bool| {
            let tree = tree.clone();
            Button::new(id, "", p)
                .icon(icon)
                .label(label)
                .on_click(move |_, window, cx| {
                    tree.update(cx, |t, cx| {
                        let dir = t.target_dir(cx);
                        match folder {
                            true => t.new_folder(dir, cx),
                            false => t.new_note(dir, window, cx),
                        }
                    })
                })
        };
        let views = ui_kit::Segmented::new("drawer-view", "View", p)
            .tabs()
            .item(view("drawer-view-list", Icon::List, "List", false))
            .item(view(
                "drawer-view-tree",
                Icon::ListTree,
                "Tree, by folder",
                true,
            ));
        div()
            .flex_none()
            .h(px(32.))
            .px(px(4.))
            .pb(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(ui_kit::field(&filter, &p, window, cx)),
            )
            .child(div().flex_none().w(px(64.)).child(views))
            .child(new("drawer-new-note", Icon::Plus, "New note", false))
            .child(new(
                "drawer-new-folder",
                Icon::FolderPlus,
                "New folder",
                true,
            ))
    }

    fn home_tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let new = Button::new("drawer-new-note", "", style::palette())
            .icon(Icon::Plus)
            .label("New note")
            .on_click(cx.listener(|f, _, window, cx| f.new_note(Key::Home, window, cx)));
        div()
            .flex_none()
            .h(px(32.))
            .px(px(4.))
            .pb(px(4.))
            .flex()
            .justify_end()
            .child(new)
    }

    pub(super) fn drawer_panel(
        &self,
        floating: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (id, tools, view) = match (self.drawer.tree(), self.drawer.home()) {
            (Some(tree), _) => {
                let t = tree.read(cx);
                let id = format!("drawer-tree-{}", runtime::encode_path(&t.root));
                let tools = self.drawer_tools(&tree, window, cx).into_any_element();
                (id, Some(tools), tree.into_any_element())
            }
            (None, Some(home)) => (
                "drawer-home".to_owned(),
                Some(self.home_tools(cx).into_any_element()),
                home.into_any_element(),
            ),
            (None, None) => return None,
        };
        let body = ui_kit::motion::enter(id, self.drawer.rise, view, cx);
        let panel = div()
            .key_context(DRAWER)
            .track_focus(&self.drawer.focus)
            .on_action(cx.listener(|f, _: &super::CloseDrawer, w, cx| f.close_drawer(w, cx)))
            .size_full()
            .flex()
            .flex_col()
            .px(px(4.))
            .pb(px(8.))
            .font_family(style::SANS)
            .text_size(px(13.))
            .child(self.drawer_header(floating, cx))
            .children(tools)
            .child(div().flex_1().min_h_0().overflow_hidden().child(body));
        let area = self.drawer.area.clone();
        let mark = canvas(move |b, _, _| area.set(Some(b)), |_, _, _, _| {});
        let zone = self.drawer.drag.and_then(|d| d.zone);
        let hint = zone.map(|zone| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(style::paper().opacity(0.85))
                .text_color(style::muted())
                .child(match zone {
                    Zone::Page => "Let go to open the notebook's page",
                    Zone::Unpin => "Let go to unpin the sidebar",
                })
        });
        let weak = cx.weak_entity();
        Some(
            ui_kit::hover_zone("drawer", move |over, window, cx| {
                _ = weak.update(cx, |f, cx| f.hover_area(false, over, window, cx));
            })
            .size_full()
            .relative()
            .child(mark.absolute().size_full())
            .child(panel)
            .children(hint)
            .into_any_element(),
        )
    }

    pub(super) fn columns(
        &self,
        body: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let docks = self.docks(window);
        let floats = self.drawer_shown(window) && !docks;
        self.drawer.drawn.set(self.drawer_shown(window));
        let card = floats;
        let tabs = self.tabs(window, cx);
        let places = ui_kit::binder::layout(&tabs, FONT, TOP);
        let joined = tabs.iter().zip(&places).find(|(t, _)| t.joined);
        let joined = joined.map(|(t, p)| (t.clone(), *p));
        let content = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .child(self.header(!docks && !card, card, cx))
            .child(div().flex_1().min_h_0().child(body));
        let colors = (style::paper(), style::edge(), style::ink());
        let width = self.drawn_width(window);
        if self.drawer_shown(window) {
            self.fit_drawer(width, cx);
        }
        let mut under = None;
        let mut grip = None;
        let main = match docks
            .then(|| self.drawer_panel(false, window, cx))
            .flatten()
        {
            Some(panel) => {
                let card = Card {
                    left: WIDTH,
                    top: 0.,
                    width,
                    bottom: 0.,
                };
                under = Some(ui_kit::sheet(joined.clone(), card, false, colors, FONT));
                grip = Some(self.edge(WIDTH + width, 0., cx));
                div()
                    .size_full()
                    .flex()
                    .child(div().flex_none().w(px(width)).h_full().child(panel))
                    .child(content)
                    .into_any_element()
            }
            None => content.into_any_element(),
        };
        let over = card
            .then(|| self.drawer_panel(true, window, cx))
            .flatten()
            .map(|panel| {
                let card = Card {
                    left: WIDTH,
                    top: INSET,
                    width,
                    bottom: INSET,
                };
                let sheet = ui_kit::sheet(joined.filter(|_| floats), card, true, colors, FONT);
                div()
                    .absolute()
                    .size_full()
                    .child(sheet.content(panel))
                    .child(self.edge(WIDTH + width, INSET, cx))
            });
        div()
            .size_full()
            .relative()
            .flex()
            .child(Self::spine_ground(window))
            .children(under)
            .child(self.spine(tabs, cx))
            .child(div().flex_1().min_w_0().h_full().flex().child(main))
            .children(grip)
            .children(over)
            .child(self.sidebar_button(cx))
            .children(self.tab_menu.as_ref().map(|m| m.menu.clone()))
            .into_any_element()
    }
}
