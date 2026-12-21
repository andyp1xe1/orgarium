use super::notebook_commands::Row;
use super::notebook_tree::NotebookTree;
use super::paste::{Clip, How};
use super::registry::acquire_notebook;
use gpui::{App, Context, EntityId, Global, WeakEntity, Window};
use notebook::Scope;
use runtime::MovePath;
use runtime::spine::Key as Tab;
use std::path::{Path, PathBuf};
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

fn spine_put_of(tab: &Tab, cx: &App) -> Option<runtime::spine::Put> {
    let spine = super::spine_tabs::spine(cx);
    runtime::spine::find(tab, &spine).put(&spine)
}

fn can_drop(tree: bool, tab: &Tab, list: EntityId, dir: &Path, cx: &App) -> bool {
    if !tree && !spine_put_of(tab, cx).is_some_and(|p| p.tab == *tab) {
        return false;
    }
    dragged(cx).is_some_and(|(from, clip)| {
        let own_list = !tree && from == list;
        let lands = runtime::check_move_path(clip.path(), dir);
        !own_list && matches!(lands, MovePath::To(_))
    })
}

pub(super) fn dir_in(tree: bool, folder: &Path, inbox: &Path, id: Option<&str>) -> PathBuf {
    match id.and_then(|id| Row::from_id(folder, id)).filter(|_| tree) {
        Some(Row::Folder(dir)) => dir,
        Some(Row::Note(note)) => note.parent().unwrap_or(inbox).to_path_buf(),
        None => inbox.to_path_buf(),
    }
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
        can_drop(self.view.tree, &self.tab, self.list.entity_id(), dir, cx)
    }

    pub(super) fn hands_off(&self, cx: &App) -> Option<runtime::spine::Put> {
        spine_put_of(&self.tab, cx).filter(|p| p.tab != self.tab)
    }

    pub(super) fn drop_in(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, clip)) = take_dragged(cx) {
            self.put(clip.to(self.notebook().clone(), dir), window, cx);
        }
    }

    pub(super) fn moves(&self) -> Moves {
        let (tree, folder, inbox, tab, list) = (
            self.view.tree,
            self.folder.clone(),
            self.inbox.clone(),
            self.tab.clone(),
            self.list.entity_id(),
        );
        Box::new(move |into, cx| {
            let dir = dir_in(tree, &folder, &inbox, into);
            can_drop(tree, &tab, list, &dir, cx)
        })
    }
}
