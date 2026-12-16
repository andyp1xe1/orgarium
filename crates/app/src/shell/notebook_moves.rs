use super::notebook_tree::NotebookTree;
use super::paste::{Clip, How};
use super::registry::acquire_notebook;
use gpui::{App, Context, EntityId, Global, WeakEntity, Window};
use notebook::{Index, Scope};
use runtime::Move;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use ui_kit::Moves;

/// What a drag holds, and the list and tree it came from, until it lands or the next
/// starts.
#[derive(Default)]
struct Dragging(Option<(EntityId, WeakEntity<NotebookTree>, Clip)>);

impl Global for Dragging {}

/// Read on a drop too, which comes once the drag itself is over.
fn dragged(cx: &App) -> Option<(EntityId, Clip)> {
    let dragging = cx.try_global::<Dragging>()?.0.as_ref();
    dragging.map(|(list, _, clip)| (*list, clip.clone()))
}

fn take_dragged(cx: &mut App) -> Option<(WeakEntity<NotebookTree>, Clip)> {
    let taken = cx.try_global::<Dragging>().and_then(|d| d.0.clone());
    cx.set_global(Dragging(None));
    taken.map(|(_, tree, clip)| (tree, clip))
}

/// A row dropped on a tab moves to where the tab puts things, by the tree it came from;
/// with nowhere to put it, it is let go.
pub(super) fn drop_on(put: Option<runtime::spine::Put>, window: &mut Window, cx: &mut App) {
    let (Some((from, clip)), Some(put)) = (take_dragged(cx), put) else {
        return;
    };
    let to = acquire_notebook(Scope::Folder(put.root), cx);
    _ = from.update(cx, |t, cx| t.put(clip.to(to, put.dir), window, cx));
}

impl NotebookTree {
    pub(super) fn start_drag(&mut self, id: &str, cx: &mut Context<Self>) {
        let (list, tree) = (self.list.entity_id(), cx.weak_entity());
        let clip = self.clip(id, How::Drag);
        cx.set_global(Dragging(clip.map(|clip| (list, tree, clip))));
    }

    /// Whether what is dragged would move into the folder, or ask first there. A list,
    /// which shows no folders, takes only what comes from another tab, and only when it
    /// then shows it.
    pub(super) fn takes_drop(&self, dir: &Path, cx: &App) -> bool {
        if !self.view.tree && !self.keeps(cx) {
            return false;
        }
        dragged(cx).is_some_and(|(from, clip)| {
            let own_list = !self.view.tree && from == self.list.entity_id();
            let answer = clip
                .to(self.notebook().clone(), dir.to_path_buf())
                .answer(cx);
            !own_list && !matches!(answer, Move::NoOp | Move::Impossible)
        })
    }

    fn spine_put(&self, cx: &App) -> Option<runtime::spine::Put> {
        let spine = super::spine_tabs::spine(cx);
        runtime::spine::find(&self.tab, &spine).put(&spine)
    }

    fn keeps(&self, cx: &App) -> bool {
        self.spine_put(cx).is_some_and(|p| p.tab == self.tab)
    }

    pub(super) fn hands_off(&self, cx: &App) -> Option<runtime::spine::Put> {
        self.spine_put(cx).filter(|p| p.tab != self.tab)
    }

    pub(super) fn drop_in(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, clip)) = take_dragged(cx) {
            self.put(clip.to(self.notebook().clone(), dir), window, cx);
        }
    }

    pub(super) fn here(&self, cx: &App) -> Arc<Index> {
        self.notebook().read(cx).snapshot()
    }

    pub(super) fn moves(&self, cx: &mut Context<Self>) -> Moves {
        let this = cx.weak_entity();
        Box::new(move |into, cx| {
            let tree = this.upgrade();
            tree.is_some_and(|t| t.read(cx).takes_drop(&t.read(cx).dir_at(into), cx))
        })
    }
}
