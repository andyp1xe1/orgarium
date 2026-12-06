//! The spine: the binder down the window's left, full height, on every screen. Its header is free space that moves
//! the window. Below, the binder's tabs: Home as its cover, then each listed notebook in its colour. The open tab,
//! or the one under the pointer, stands out in front; the tab of an open drawer runs into it.
use super::chrome;
use super::frame::{Frame, Shown};
use super::registry::{listed, names, notebook_color};
use super::shown;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, px};
use note_page::style;
use ui_kit::{Icon, Tab};

/// The spine's width, and how far down its tabs start.
pub(super) const WIDTH: f32 = 40.;
pub(super) const TOP: f32 = 44.;
/// The face the tabs' names are drawn in.
pub(super) const FONT: &[u8] = note_page::SANS_MEDIUM;

impl Frame {
    /// The binder's tabs, top to bottom: the cover, then the notebooks.
    pub(super) fn tabs(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Tab> {
        let shown = self
            .drawer_shown(window)
            .then(|| self.drawer.root())
            .flatten();
        // The tab of the notebook the drawer shows runs into the drawer; the tab of what the page shows, into the
        // page; and the one under the pointer stands out over them.
        let page = self.context_notebook(cx);
        let hovered = self.drawer.hovered.clone();
        let weak = cx.weak_entity();
        let mut cover = Tab::new(
            "tab-home",
            "Home",
            (style::muted(), style::chip()),
            cx.listener(|f, _, window, cx| f.go_home(window, cx)),
            move |over, _, cx| {
                _ = weak.update(cx, |f, cx| {
                    f.drawer.over_cover = over;
                    cx.notify();
                })
            },
        );
        cover.icon = Some(Icon::House);
        cover.front = self.drawer.over_cover;
        cover.merged = matches!(self.shown, Shown::Dashboard(_));
        let mut tabs = vec![cover];
        let (names, home_dir) = (names(cx), shown::home());
        for root in listed(cx).iter() {
            let name = shown::notebook(root, &names, home_dir.as_deref());
            let (click, hover) = (root.clone(), root.clone());
            let weak = cx.weak_entity();
            let mut tab = Tab::new(
                format!("tab-{}", runtime::encode_path(root)),
                name,
                notebook_color(root, cx),
                cx.listener(move |f, _, window, cx| f.toggle_tab(&click, window, cx)),
                move |over, window, cx| {
                    let root = hover.clone();
                    _ = weak.update(cx, |f, cx| f.hover_tab(root, over, window, cx));
                },
            );
            let is = |r: &Option<std::path::PathBuf>| r.as_deref() == Some(root.as_path());
            tab.front = is(&hovered);
            tab.joined = is(&shown);
            tab.merged = is(&page) && !tab.joined;
            tabs.push(tab);
        }
        tabs
    }

    pub(super) fn spine(&self, tabs: Vec<Tab>) -> AnyElement {
        let top = chrome::drag_area()
            .flex_none()
            .w_full()
            .h(chrome::HEADER_HEIGHT);
        div()
            .flex_none()
            .relative()
            .w(px(WIDTH))
            .h_full()
            .child(top)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(ui_kit::binder(
                        tabs,
                        WIDTH,
                        TOP,
                        FONT,
                        (style::paper(), style::edge()),
                    )),
            )
            .into_any_element()
    }
}
