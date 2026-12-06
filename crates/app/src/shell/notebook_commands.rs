//! Row commands on the notebook page.
use super::files;
use super::notebook_tree::{NotebookEvent, NotebookTree};
use super::registry::{bin, forget_under, moved, open_under};
use gpui::{
    AppContext, ClipboardItem, Context, Entity, IntoElement, ParentElement, Pixels, Point,
    SharedString, Styled, Subscription, Task, Window, div,
};
use note_page::style;
use std::path::PathBuf;
use ui_kit::menu::{Commands, MenuEvent};

pub(super) struct Open {
    pub menu: Entity<Commands>,
    row: Row,
    _events: Subscription,
}

#[derive(Clone, Debug)]
enum Row {
    Note(PathBuf),
    Folder(PathBuf),
}

impl Row {
    fn path(&self) -> &PathBuf {
        match self {
            Row::Note(p) | Row::Folder(p) => p,
        }
    }

    /// The same kind of row at `path`.
    fn at(&self, path: PathBuf) -> Row {
        match self {
            Row::Note(_) => Row::Note(path),
            Row::Folder(_) => Row::Folder(path),
        }
    }
}

const NOTE: [&str; 6] = [
    "Open",
    "Open in new window",
    "Rename",
    "Move to trash",
    "Show in file manager",
    "Copy link",
];
const FOLDER: [&str; 5] = [
    "New note here",
    "New folder here",
    "Rename",
    "Move to trash",
    "Show in file manager",
];

/// Folder row ids are this prefix plus the folder's path in the notebook.
pub(super) const FOLDER_ID: &str = "folder:";

impl NotebookTree {
    fn row(&self, id: &str) -> Option<Row> {
        match id.strip_prefix(FOLDER_ID) {
            Some(rel) => Some(Row::Folder(self.root.join(rel))),
            None => runtime::decode_path(id).map(Row::Note),
        }
    }

    pub(super) fn show_menu(
        &mut self,
        id: &str,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.row(id) else {
            return;
        };
        let labels: &[&str] = match row {
            Row::Note(_) => &NOTE,
            Row::Folder(_) => &FOLDER,
        };
        let items = labels
            .iter()
            .map(|l| (SharedString::from(*l), true))
            .collect();
        let menu = cx.new(|cx| Commands::new("Commands", items, at, style::palette(), window, cx));
        let _events = cx.subscribe_in(&menu, window, |p, _, e: &MenuEvent, w, cx| {
            p.on_menu(e, w, cx)
        });
        self.menu = Some(Open { menu, row, _events });
        self.list.update(cx, |l, cx| l.hold(true, cx));
        cx.notify();
    }

    fn on_menu(&mut self, event: &MenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.menu.take() else {
            return;
        };
        self.list.clone().update(cx, |l, cx| {
            l.hold(false, cx);
            l.focus(window, cx);
        });
        if let MenuEvent::Picked(n) = event {
            self.run(open.row, *n, window, cx);
        }
        cx.notify();
    }

    fn run(&mut self, row: Row, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id(&row);
        match (row, n) {
            (Row::Note(p), 0) => cx.emit(NotebookEvent::Open(p)),
            (Row::Note(p), 1) => super::dashboard_commands::open_new_window(p, cx),
            (Row::Folder(p), 0) => self.new_note(p, cx),
            (Row::Folder(p), 1) => self.new_folder(p, cx),
            (_, 2) => self.start_rename(&id, window, cx),
            (_, 3) => self.trash(&id, cx),
            (Row::Note(p) | Row::Folder(p), 4) => cx.reveal_path(&p),
            (Row::Note(p), _) => self.copy_link(&p, cx),
            (Row::Folder(_), _) => {}
        }
    }

    fn id(&self, row: &Row) -> SharedString {
        match row {
            Row::Note(p) => runtime::encode_path(p).into(),
            Row::Folder(p) => {
                let rel = p.strip_prefix(&self.root).unwrap_or(p);
                let rel: Vec<_> = rel.iter().map(|n| n.to_string_lossy()).collect();
                format!("{FOLDER_ID}{}", rel.join("/")).into()
            }
        }
    }

    /// F2: edit the row's name in place.
    pub(super) fn start_rename(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.row(id) else {
            return;
        };
        let name = match &row {
            Row::Note(p) => p.file_stem(),
            Row::Folder(p) => p.file_name(),
        };
        let name = name
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let id = SharedString::from(id.to_owned());
        self.list.update(cx, |l, cx| l.edit(id, &name, window, cx));
    }

    pub(super) fn rename(&mut self, id: &str, to: &str, cx: &mut Context<Self>) {
        let Some(row) = self.row(id) else {
            return;
        };
        let from = row.path().clone();
        let to = match files::renamed_path(&from, to, matches!(row, Row::Note(_))) {
            Ok(to) if to == from => return,
            Ok(to) => to,
            Err(e) => return self.fail(e, cx),
        };
        if open_under(&from, cx) {
            return self.fail("Close the note's window to rename it.".into(), cx);
        }
        let (f, t) = (from.clone(), to.clone());
        let renamed = runtime::spawn_io(cx, move || files::rename_no_overwrite(&f, &t));
        let new = self.id(&row.at(to.clone()));
        self.after(
            renamed,
            move |p, cx| {
                moved(&from, &to, cx);
                p.reveal = Some(new);
            },
            cx,
        );
    }

    /// Moves the row's file or folder into the folder row `into`, or to the notebook's top.
    pub(super) fn move_row(&mut self, id: &str, into: Option<&str>, cx: &mut Context<Self>) {
        let (Some(row), dir) = (self.row(id), into.map(|i| self.row(i))) else {
            return;
        };
        let dir = match dir {
            None => self.root.clone(),
            Some(Some(Row::Folder(dir))) => dir,
            Some(_) => return,
        };
        let from = row.path().clone();
        let Some(name) = from.file_name() else {
            return;
        };
        let to = dir.join(name);
        if dir.starts_with(&from) || to == from {
            return;
        }
        if open_under(&from, cx) {
            return self.fail("Close the note's window to move it.".into(), cx);
        }
        let (f, t) = (from.clone(), to.clone());
        let done = runtime::spawn_io(cx, move || files::rename_no_overwrite(&f, &t));
        let new = self.id(&row.at(to.clone()));
        self.after(
            done,
            move |p, cx| {
                moved(&from, &to, cx);
                p.reveal = Some(new);
            },
            cx,
        );
    }

    pub(super) fn trash(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(row) = self.row(id) else {
            return;
        };
        let path = row.path().clone();
        if open_under(&path, cx) {
            return self.fail(
                "Close the note's window to move it to the trash.".into(),
                cx,
            );
        }
        let (p, bin) = (path.clone(), bin(cx));
        let trashed = runtime::spawn_io(cx, move || files::to_trash(&p, bin.as_deref()));
        self.after(trashed, move |_, cx| forget_under(&path, cx), cx);
    }

    pub(super) fn new_note(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let made = runtime::spawn_io(cx, move || files::create_untitled(&dir));
        self._work = Some(cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |p, cx| match made {
                Ok(path) => cx.emit(NotebookEvent::Open(path)),
                Err(e) => p.fail(e.to_string(), cx),
            });
        }));
    }

    /// Creates a folder in `dir`, shows it in the tree, and edits its name.
    pub(super) fn new_folder(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let made = runtime::spawn_io(cx, move || files::create_folder(&dir));
        self._work = Some(cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |p, cx| match made {
                Ok(path) => {
                    p.reveal = Some(p.id(&Row::Folder(path)));
                    p.edit_revealed = true;
                    p.clear_filter(cx);
                    p.set_tree(true, cx);
                }
                Err(e) => p.fail(e.to_string(), cx),
            });
        }));
    }

    #[cfg(test)]
    pub(super) fn copy_link_for_test(&mut self, path: &PathBuf, cx: &mut Context<Self>) {
        self.copy_link(path, cx);
    }

    /// Copies an `id:` link if the note has an ID, else a `file:` link.
    fn copy_link(&mut self, path: &PathBuf, cx: &mut Context<Self>) {
        let Some(note) = self.notes.iter().find(|n| &n.path == path) else {
            return;
        };
        let target = match &note.id {
            Some(id) => format!("id:{id}"),
            None => format!(
                "file:{}",
                super::shown::folder(path, super::shown::home().as_deref())
            ),
        };
        let link = format!("[[{target}][{}]]", note.title);
        cx.write_to_clipboard(ClipboardItem::new_string(link));
    }

    /// Runs `then` if `task` succeeds, else shows the error.
    fn after<E: ToString + 'static>(
        &mut self,
        task: Task<Result<(), E>>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self._work = Some(cx.spawn(async move |this, cx| {
            let done = task.await;
            let _ = this.update(cx, |p, cx| match done {
                Ok(()) => {
                    then(p, cx);
                    cx.notify();
                }
                Err(e) => p.fail(e.to_string(), cx),
            });
        }));
    }

    fn fail(&mut self, why: String, cx: &mut Context<Self>) {
        self.error = Some(why);
        cx.notify();
    }

    pub(super) fn failure(&self) -> impl IntoElement + use<> {
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .text_color(style::warn())
            .children(self.error.clone())
    }
}
