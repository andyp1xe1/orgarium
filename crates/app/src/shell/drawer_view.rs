//! How the drawer draws: its header, a part of the window's, over its tree. The sheet it lies on, with its tab, is
//! drawn by the binder.
use super::drawer::{DRAWER, INSET};
use super::frame::Frame;
use super::notebook_tree::NotebookTree;
use super::spine::{FONT, TOP, WIDTH};
use gpui::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, Styled, Window,
    canvas, div, px,
};
use note_page::style;
use ui_kit::{Button, Card, Icon};

impl Frame {
    /// The drawer's header, a part of the window's: Back and Forward and the note's name, where the page's header has
    /// them, then New note, New folder, the notebook's page, and the pin.
    fn drawer_header(
        &self,
        tree: &Entity<NotebookTree>,
        floating: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let quiet = ui_kit::Palette {
            ink: style::muted(),
            ..style::palette()
        };
        let root = tree.read(cx).root.clone();
        let page = Button::new("drawer-notebook", "", quiet)
            .icon(Icon::ListTree)
            .label("Notebook page")
            .on_click(cx.listener(|f, _, w, cx| f.show_notebook_page(w, cx)));
        let new = |id: &'static str, icon, label: &'static str, folder: bool| {
            let (tree, root) = (tree.clone(), root.clone());
            Button::new(id, "", quiet)
                .icon(icon)
                .label(label)
                .on_click(move |_, _, cx| {
                    let root = root.clone();
                    tree.update(cx, |t, cx| match folder {
                        true => t.new_folder(root, cx),
                        false => t.new_note(root, cx),
                    })
                })
        };
        let pin = Button::new("drawer-pin", "", quiet)
            .icon(Icon::PanelLeft)
            .label("Keep beside the note")
            .on(self.drawer.pinned)
            .on_click(cx.listener(|f, _, w, cx| f.toggle_pin(w, cx)));
        // Back and Forward land where the page's header has them: the card's inset and border move them, the padding
        // and height move them back.
        let (pad, height) = match floating {
            true => (8., f32::from(super::chrome::HEADER_HEIGHT) - 2. * INSET),
            false => (8., f32::from(super::chrome::HEADER_HEIGHT)),
        };
        self.header_keys(div(), cx)
            .flex_none()
            .pl(px(pad))
            .h(px(height))
            .flex()
            .items_center()
            .gap(px(2.))
            .child(self.steps(cx))
            // The note's name, where the page's header has it: its tab names the notebook.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(6.))
                    .overflow_hidden()
                    .flex()
                    .child(self.title(true, cx)),
            )
            .child(new("drawer-new-note", Icon::Plus, "New note", false))
            .child(new(
                "drawer-new-folder",
                Icon::FolderPlus,
                "New folder",
                true,
            ))
            .child(page)
            .child(pin)
    }

    /// The drawer: its header over its tree, coming in from below or above as the notebook shown changes.
    pub(super) fn drawer_panel(
        &self,
        floating: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let tree = self.drawer.tree()?;
        let t = tree.read(cx);
        let id = format!("drawer-tree-{}", runtime::encode_path(&t.root));
        let error = t.error.clone().map(|e| {
            div()
                .flex_none()
                .px(px(8.))
                .pb(px(4.))
                .text_size(px(12.))
                .text_color(style::warn())
                .child(e)
        });
        let body = ui_kit::motion::enter(id, self.drawer.rise, tree.clone(), cx);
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
            .child(self.drawer_header(&tree, floating, cx))
            .children(error)
            .child(div().flex_1().min_h_0().overflow_hidden().child(body));
        let area = self.drawer.area.clone();
        let mark = canvas(move |b, _, _| area.set(Some(b)), |_, _, _, _| {});
        let weak = cx.weak_entity();
        Some(
            ui_kit::hover_zone("drawer", move |over, window, cx| {
                _ = weak.update(cx, |f, cx| f.hover_drawer(over, window, cx));
            })
            .size_full()
            .relative()
            .child(mark.absolute().size_full())
            .child(panel)
            .into_any_element(),
        )
    }

    /// The window under its frame: the spine, then the page with its header, and the drawer docked beside the page
    /// or floating over it, lying on a sheet that its tab runs into.
    pub(super) fn columns(
        &self,
        body: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Back and Forward sit at one place: in the page's header, or in the drawer's when it is over or beside it.
        let docks = self.docks(window);
        let floats = self.drawer_shown(window) && !docks;
        let presence = ui_kit::motion::presence("drawer", floats, window, cx);
        let card = !docks && presence > 0.001;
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
        let colors = (style::paper(), style::edge());
        let mut under = None;
        let main = match docks.then(|| self.drawer_panel(false, cx)).flatten() {
            Some(panel) => {
                let kept = super::ui_state::get(cx).width;
                let split = &self.drawer.split;
                let width = split
                    .read(cx)
                    .sizes()
                    .first()
                    .map_or(kept, |w| f32::from(*w));
                let card = Card {
                    left: WIDTH,
                    top: 0.,
                    width,
                    bottom: 0.,
                };
                under = Some(ui_kit::sheet(joined.clone(), card, false, colors, FONT));
                ui_kit::split("drawer-split", split, panel, content, style::palette())
                    .width(kept, 180., 480.)
                    .on_resize(|w, cx| super::ui_state::update(|s| s.width = w, cx))
                    .into_any_element()
            }
            None => content.into_any_element(),
        };
        let over = card
            .then(|| self.drawer_panel(true, cx))
            .flatten()
            .map(|panel| {
                let card = Card {
                    left: WIDTH,
                    top: INSET,
                    width: super::drawer::WIDTH,
                    bottom: INSET,
                };
                let sheet = ui_kit::sheet(joined.filter(|_| floats), card, true, colors, FONT);
                div()
                    .absolute()
                    .size_full()
                    .opacity(presence)
                    .child(sheet.content(panel))
            });
        div()
            .size_full()
            .relative()
            .flex()
            .children(under)
            .child(self.spine(tabs))
            .child(div().flex_1().min_w_0().h_full().flex().child(main))
            .children(over)
            .into_any_element()
    }
}
