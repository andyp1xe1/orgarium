use super::frame::{Frame, Shown};
use super::history::Listing;
pub(super) use super::notebook_tree::NotebookEvent;
use super::notebook_tree::NotebookTree;
use super::spine_tabs;
use gpui::{
    AnyElement, App, AppContext, Context, Div, Entity, EventEmitter, IntoElement, ParentElement,
    Render, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};
use note_page::style;
use runtime::spine::{Key, Reach};
use std::path::PathBuf;
use ui_kit::{Button, Icon, Segmented, field};

pub struct NotebookPage {
    pub(super) tab: Key,
    name: String,
    folder: PathBuf,
    pub(super) tree: Entity<NotebookTree>,
    _events: Subscription,
}

impl EventEmitter<NotebookEvent> for NotebookPage {}

impl NotebookPage {
    pub fn new(
        listing: Listing,
        reach: Reach,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (tab, name) = (listing.tab.clone(), name_of(&listing.tab, cx));
        let folder = reach.folder.clone();
        let tree = cx.new(|cx| NotebookTree::new(listing, reach, window, cx));
        let _events = cx.subscribe(&tree, |_, _, e: &NotebookEvent, cx| cx.emit(e.clone()));
        NotebookPage {
            tab,
            name,
            folder,
            tree,
            _events,
        }
    }

    pub fn listing(&self, cx: &App) -> Listing {
        self.tree.read(cx).listing(cx)
    }

    pub fn focus(page: &Entity<Self>, window: &mut Window, cx: &mut App) {
        NotebookTree::focus(&page.read(cx).tree.clone(), window, cx);
    }

    fn view_button(&self, tree: bool, cx: &App) -> Button {
        let (id, icon, name) = match tree {
            true => ("view-tree", Icon::ListTree, "Tree, by folder"),
            false => ("view-list", Icon::List, "List"),
        };
        let (on, page) = (self.tree.read(cx).tree() == tree, self.tree.clone());
        Button::new(id, "", style::palette())
            .icon(icon)
            .label(name)
            .on(on)
            .on_click(move |_, _, cx| page.update(cx, |t, cx| t.set_tree(tree, cx)))
    }

    fn new_button(&self, folder: bool, cx: &App) -> Button {
        let (id, text, icon, disabled) = match folder {
            true => (
                "new-folder",
                "New folder",
                Icon::FolderPlus,
                !self.tree.read(cx).can_new_folder(),
            ),
            false => ("new-note", "New note", Icon::Plus, false),
        };
        let tree = self.tree.clone();
        Button::new(id, text, style::palette())
            .icon(icon)
            .disabled(disabled)
            .on_click(move |_, window, cx| {
                tree.update(cx, |t, cx| {
                    let dir = t.target_dir(cx);
                    match folder {
                        true => t.new_folder(dir, window, cx),
                        false => t.start_new_note(dir, window, cx),
                    }
                })
            })
    }
}

pub(super) const NO_NOTEBOOK: &str = "Add a notebook with + to start.";

fn name_of(tab: &Key, cx: &App) -> String {
    let spine = spine_tabs::spine(cx);
    spine_tabs::name(
        &runtime::spine::find(tab, &spine),
        notebook::home_dir().as_deref(),
    )
}

fn page() -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .px(px(8.))
        .pb(px(8.))
        .font_family(style::SANS)
        .text_size(px(13.))
}

fn bar(name: Button) -> Div {
    div()
        .flex_none()
        .h(px(36.))
        .px(px(4.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().flex_none().child(name))
}

pub(super) fn empty(tab: &Key, cx: &App) -> AnyElement {
    let name = Button::new("notebook-name", name_of(tab, cx), style::palette());
    let why = div()
        .p(px(12.))
        .text_color(style::muted())
        .child(NO_NOTEBOOK);
    page().child(bar(name)).child(why).into_any_element()
}

impl Render for NotebookPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = style::palette();
        let folder = self.folder.clone();
        let name = Button::new("notebook-name", self.name.clone(), p)
            .on_click(move |_, _, cx| cx.reveal_path(&folder));
        let view = Segmented::new("view", "View", p)
            .tabs()
            .item(self.view_button(false, cx))
            .item(self.view_button(true, cx));
        let (filter, trees) = {
            let t = self.tree.read(cx);
            (t.filter.clone(), t.trees())
        };
        let bar = bar(name)
            .child(div().flex_1())
            .child(div().w(px(240.)).child(field(&filter, &p, window, cx)))
            .when(trees, |b| b.child(div().flex_none().w(px(80.)).child(view)))
            .child(self.new_button(false, cx))
            .when(trees, |b| b.child(self.new_button(true, cx)));
        page()
            .child(bar)
            .child(div().flex_1().min_h_0().child(self.tree.clone()))
    }
}

impl Frame {
    pub(super) fn page_of(
        &self,
        listing: Listing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Shown {
        let spine = spine_tabs::spine(cx);
        match runtime::spine::find(&listing.tab, &spine).reach(&spine) {
            Some(reach) => {
                Shown::Notebook(cx.new(|cx| NotebookPage::new(listing, reach, window, cx)))
            }
            None => Shown::Empty(listing.tab),
        }
    }
}
