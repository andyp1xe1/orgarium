use super::notebook_tree::{NotebookEvent, NotebookTree};
use gpui::{App, Context, SharedString, Task, Window};
use notebook::Complete;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use ui_kit::{Check, Hint};

impl NotebookTree {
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
        let notebook = self.notebook().clone();
        Rc::new(move |name, cx| {
            let index = notebook.read(cx).snapshot().complete();
            let held = |to: &Path| match &index {
                Some(index) => Ok(held(index, to)),
                None => Err("Reading the notebook…".to_owned()),
            };
            let free = notebook::free_path(&path, name, note, held);
            free.map(|_| ()).map_err(Into::into)
        })
    }

    pub(super) fn waiting(&self, cx: &App) -> bool {
        self.list.read(cx).waiting(cx)
    }

    pub(super) fn settle(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.list.clone();
        if list.update(cx, |l, cx| l.answer(id, Ok(()), window, cx)) {
            cx.emit(NotebookEvent::Lock(false));
        }
    }

    pub(super) fn answered<E: std::fmt::Display + 'static>(
        &mut self,
        id: &str,
        task: Task<Result<PathBuf, E>>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = id.to_owned();
        self._naming = Some(cx.spawn_in(window, async move |this, cx| {
            let done = task.await.map_err(|e| e.to_string());
            _ = this.update_in(cx, |p, window, cx| {
                let answer = done.as_ref().map(|_| ()).map_err(SharedString::from);
                let list = p.list.clone();
                let open = list.update(cx, |l, cx| l.answer(&id, answer, window, cx));
                match done {
                    Ok(path) => {
                        if open {
                            cx.emit(NotebookEvent::Lock(false));
                        }
                        then(p, path, cx);
                        cx.notify();
                    }
                    Err(why) if !open => p.fail(why, cx),
                    Err(_) => {}
                }
            });
        }));
    }
}

fn held(index: &Complete, to: &Path) -> bool {
    let dirs = index
        .folders()
        .iter()
        .chain(index.others())
        .map(PathBuf::as_path);
    let mut near = index.note_files().chain(dirs);
    near.any(|p| notebook::same_name(p, to))
}

pub(super) fn title_check() -> Check {
    Rc::new(|title, _| notebook::check_title(title).map(|_| ()).map_err(Into::into))
}
