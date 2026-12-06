//! A notebook's page: its name, a filter, the list or the tree, and New note and New folder, above its notes.
use super::history::Listing;
pub(super) use super::notebook_tree::NotebookEvent;
use super::notebook_tree::NotebookTree;
use super::registry::names;
use super::shown;
use gpui::{
    App, AppContext, Context, Entity, EventEmitter, IntoElement, ParentElement, Render, Styled,
    Subscription, Window, div, px,
};
use note_page::style;
use std::path::PathBuf;
use ui_kit::{Button, Icon, Segmented, field};

pub struct NotebookPage {
    pub(super) root: PathBuf,
    name: String,
    pub(super) tree: Entity<NotebookTree>,
    _events: Subscription,
}

impl EventEmitter<NotebookEvent> for NotebookPage {}

impl NotebookPage {
    /// The page as `listing` left it: its filter, the tree or the list, and the row selected.
    pub fn new(listing: Listing, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = listing.root.clone();
        let name = shown::notebook(&root, &names(cx), shown::home().as_deref());
        let tree = cx.new(|cx| NotebookTree::new(listing, window, cx));
        let _events = cx.subscribe(&tree, |_, _, e: &NotebookEvent, cx| cx.emit(e.clone()));
        NotebookPage {
            root,
            name,
            tree,
            _events,
        }
    }

    /// The page as it is now, for the trail to put back.
    pub fn listing(&self, cx: &App) -> Listing {
        self.tree.read(cx).listing(cx)
    }

    /// Give the keys to the list, or to the filter while the list is empty.
    pub fn focus(page: &Entity<Self>, window: &mut Window, cx: &mut App) {
        NotebookTree::focus(&page.read(cx).tree.clone(), window, cx);
    }

    fn view_button(
        &self,
        id: &'static str,
        icon: Icon,
        name: &'static str,
        tree: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id, "", style::palette())
            .icon(icon)
            .label(name)
            .on(self.tree.read(cx).tree() == tree)
            .on_click(
                cx.listener(move |p, _, _, cx| p.tree.update(cx, |t, cx| t.set_tree(tree, cx))),
            )
    }

    fn new_button(
        &self,
        id: &'static str,
        text: &'static str,
        icon: Icon,
        folder: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        let root = self.root.clone();
        Button::new(id, text, style::palette())
            .icon(icon)
            .on_click(cx.listener(move |p, _, _, cx| {
                let root = root.clone();
                p.tree.update(cx, |t, cx| match folder {
                    true => t.new_folder(root, cx),
                    false => t.new_note(root, cx),
                })
            }))
    }
}

impl Render for NotebookPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = style::palette();
        let root = self.root.clone();
        let name = Button::new("notebook-name", self.name.clone(), p)
            .on_click(move |_, _, cx| cx.reveal_path(&root));
        let view = Segmented::new("view", "View", p)
            .tabs()
            .item(self.view_button("view-list", Icon::List, "List", false, cx))
            .item(self.view_button("view-tree", Icon::ListTree, "Tree, by folder", true, cx));
        let (filter, failure) = {
            let t = self.tree.read(cx);
            (t.filter.clone(), t.failure())
        };
        let bar = div()
            .flex_none()
            .h(px(36.))
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_none().child(name))
            .child(failure)
            .child(div().w(px(240.)).child(field(&filter, &p, window, cx)))
            .child(div().flex_none().w(px(80.)).child(view))
            .child(self.new_button("new-note", "New note", Icon::Plus, false, cx))
            .child(self.new_button("new-folder", "New folder", Icon::FolderPlus, true, cx));
        div()
            .size_full()
            .flex()
            .flex_col()
            .px(px(8.))
            .pb(px(8.))
            .font_family(style::SANS)
            .text_size(px(13.))
            .child(bar)
            .child(div().flex_1().min_h_0().child(self.tree.clone()))
    }
}
