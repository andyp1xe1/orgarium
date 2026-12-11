use super::notebook_tree::{NotebookEvent, NotebookTree};
use super::registry::{acquire_notebook, roots};
use gpui::{Context, Entity, Subscription, Window};
use notebook::{Index, Scope};
use runtime::Notebook;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use ui_kit::{Check, Hint};

pub(super) struct Held {
    root: PathBuf,
    index: Rc<RefCell<Arc<Index>>>,
    _notebook: Entity<Notebook>,
    _events: Subscription,
}

impl NotebookTree {
    pub(super) fn holding(
        notebook: &Entity<Notebook>,
        inbox: &Path,
        cx: &mut Context<Self>,
    ) -> Vec<Held> {
        let own = Self::follow(notebook.clone(), cx);
        let other = (!inbox.starts_with(&own.root))
            .then(|| roots(cx).into_iter().find(|r| inbox.starts_with(r)))
            .flatten()
            .map(|root| Self::follow(acquire_notebook(Scope::Folder(root), cx), cx));
        std::iter::once(own).chain(other).collect()
    }

    fn follow(notebook: Entity<Notebook>, cx: &mut Context<Self>) -> Held {
        let root = notebook.read(cx).root().to_path_buf();
        let index = Rc::new(RefCell::new(notebook.read(cx).snapshot()));
        let kept = index.clone();
        let _events = cx.subscribe(&notebook, move |_, _, now: &Arc<Index>, _| {
            *kept.borrow_mut() = now.clone()
        });
        Held {
            root,
            index,
            _notebook: notebook,
            _events,
        }
    }

    pub(super) fn ask_name(
        &mut self,
        id: &str,
        name: &str,
        hint: Hint,
        check: Check,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.list.update(cx, |l, cx| {
            l.edit(id.to_owned().into(), name, hint, check, window, cx)
        });
        cx.emit(NotebookEvent::Lock(true));
    }

    pub(super) fn name_check(&self, path: PathBuf, note: bool) -> Check {
        let dir = path.parent().unwrap_or(&path);
        let index = self.held.iter().find(|h| dir.starts_with(&h.root));
        let index = index.map(|h| h.index.clone()).unwrap_or_default();
        Rc::new(move |name| {
            let taken = |to: &Path| held(&index.borrow(), to);
            let free = notebook::free_path(&path, name, note, taken);
            free.map(|_| ()).map_err(Into::into)
        })
    }
}

fn held(index: &Index, to: &Path) -> bool {
    let notes = index.notes_under(to.parent().unwrap_or(to)).iter();
    let notes = notes.filter(|n| !n.heading).map(|n| &n.path);
    let mut near = notes.chain(index.folders()).chain(index.others());
    near.any(|p| notebook::same_name(p, to))
}

pub(super) fn title_check() -> Check {
    Rc::new(|title| notebook::check_title(title).map(|_| ()).map_err(Into::into))
}
