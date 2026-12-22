use super::notebook_commands::{NEW_NOTE_ID, Row};
use super::notebook_tree::{NotebookEvent, NotebookTree};
use gpui::{App, Context, SharedString, Task, Window};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use ui_kit::{Check, Hint};

impl NotebookTree {
    pub(super) fn start_rename(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting(cx) {
            return;
        }
        match self.row(id) {
            Some(Row::Note(_)) if self.tree() => self.start_rename_file(id, window, cx),
            Some(Row::Note(_)) => self.start_rename_title(id, window, cx),
            Some(Row::Folder(p)) => {
                self.rename_file_only = true;
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let hint = match self.pending_new_folder.as_ref() == Some(&p) {
                    true => Hint::new("Folder name", "create", "discard").cancel_on_blur(),
                    false => Hint::new("Folder name", "rename", "keep"),
                };
                let check = self.name_check(false, cx);
                self.ask_name(id, &name, hint, check, window, cx);
            }
            None => {}
        }
    }

    pub(super) fn start_rename_title(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Row::Note(p)) = self.row(id).filter(|_| !self.waiting(cx)) else {
            return;
        };
        let (later, at) = (id.to_owned(), p.clone());
        let then = move |t: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            if t.list.read(cx).editing().is_none() {
                t.ask_title(&later, &at, w, cx);
            }
        };
        if self.after_read(&p, cx, then) {
            return;
        }
        self.ask_title(id, &p, window, cx);
    }

    fn ask_title(&mut self, id: &str, p: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let note = match self.latest().entry(p) {
            Some(notebook::Entry::Read(n)) => Some(n),
            _ => None,
        };
        let Some(name) = note.map(|n| n.title.clone()).filter(|_| !self.waiting(cx)) else {
            return;
        };
        self.rename_file_only = false;
        let hint = Hint::new("Note title", "rename", "keep");
        self.ask_name(id, &name, hint, title_check(), window, cx);
    }

    pub(super) fn start_rename_file(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Row::Note(p)) = self.row(id).filter(|_| !self.waiting(cx)) else {
            return;
        };
        self.rename_file_only = true;
        let name = notebook::stem(&p);
        let hint = Hint::new("File name", "rename", "keep");
        let check = self.name_check(true, cx);
        self.ask_name(id, &name, hint, check, window, cx);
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

    pub(super) fn name_check(&self, note: bool, cx: &Context<Self>) -> Check {
        let tree = cx.weak_entity();
        Rc::new(move |name, cx| {
            let Some(tree) = tree.upgrade() else {
                return Ok(());
            };
            let tree = tree.read(cx);
            let Some(path) = tree.named_path(cx) else {
                return Ok(());
            };
            let index = tree.notebook().read(cx).snapshot();
            let free = notebook::free_path(&path, name, note, |to| index.taken(to));
            free.map(|_| ()).map_err(Into::into)
        })
    }

    fn named_path(&self, cx: &App) -> Option<PathBuf> {
        let id = self.list.read(cx).editing()?;
        match id.as_ref() == NEW_NOTE_ID {
            true => Some(self.pending_new_note.as_ref()?.join("_")),
            false => Some(self.row(&id)?.path().clone()),
        }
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
                    Err(why) if !open => cx.defer_in(window, |p, _, cx| p.fail(why, cx)),
                    Err(_) => {}
                }
            });
        }));
    }
}

pub(super) fn title_check() -> Check {
    Rc::new(|title, _| notebook::check_title(title).map(|_| ()).map_err(Into::into))
}
