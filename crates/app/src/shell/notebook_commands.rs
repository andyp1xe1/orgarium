use super::files;
use super::notebook_tree::{NotebookEvent, NotebookTree};
use super::paste::How;
use gpui::{
    App, AppContext, ClipboardItem, Context, Entity, Pixels, Point, SharedString, Subscription,
    Task, Window,
};
use note_page::style;
use std::path::{Path, PathBuf};
use ui_kit::Hint;
use ui_kit::menu::{Commands, MenuEvent};

pub(super) struct Open {
    pub menu: Entity<Commands>,
    row: Row,
    actions: Vec<Action>,
    _events: Subscription,
}

#[derive(Clone, Debug)]
pub(super) enum Row {
    Note(PathBuf),
    Folder(PathBuf),
}

impl Row {
    pub(super) fn path(&self) -> &PathBuf {
        match self {
            Row::Note(p) | Row::Folder(p) => p,
        }
    }

    pub(super) fn path_mut(&mut self) -> &mut PathBuf {
        match self {
            Row::Note(p) | Row::Folder(p) => p,
        }
    }

    pub(super) fn at(&self, path: PathBuf) -> Row {
        match self {
            Row::Note(_) => Row::Note(path),
            Row::Folder(_) => Row::Folder(path),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Open,
    OpenNewWindow,
    NewNoteHere,
    NewFolderHere,
    RenameTitle,
    RenameFile,
    RenameFolder,
    Trash,
    Reveal,
    CopyLink,
    Cut,
    Copy,
    Paste,
}

pub(super) const FOLDER_ID: &str = "folder:";
pub(super) const NEW_NOTE_ID: &str = "new-note:";

impl NotebookTree {
    pub(super) fn row(&self, id: &str) -> Option<Row> {
        match id.strip_prefix(FOLDER_ID) {
            Some(rel) => Some(Row::Folder(
                rel.split('/')
                    .filter(|s| !s.is_empty())
                    .fold(self.folder.clone(), |p, part| p.join(part)),
            )),
            None => runtime::decode_path(id).map(Row::Note),
        }
    }

    pub(super) fn show_menu(
        &mut self,
        id: Option<&str>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = id.map_or(Some(Row::Folder(self.dir_at(None))), |id| self.row(id)) else {
            return;
        };
        let hands_off = self.hands_off(cx).is_some();
        let entries: Vec<(&'static str, Action)> = match (&row, id) {
            (Row::Folder(dir), None) => [
                ("New note here", Action::NewNoteHere),
                ("New folder here", Action::NewFolderHere),
                ("Paste", Action::Paste),
                ("Show in file manager", Action::Reveal),
            ]
            .into_iter()
            .filter(|(_, a)| self.trees() || *a != Action::NewFolderHere)
            .filter(|(_, a)| *a != Action::Reveal || (!hands_off && self.made(dir, cx)))
            .collect(),
            (Row::Note(_), _) => vec![
                ("Open", Action::Open),
                ("Open in new window", Action::OpenNewWindow),
                ("Rename title", Action::RenameTitle),
                ("Rename file", Action::RenameFile),
                ("Cut", Action::Cut),
                ("Copy", Action::Copy),
                ("Paste", Action::Paste),
                ("Move to trash", Action::Trash),
                ("Show in file manager", Action::Reveal),
                ("Copy link", Action::CopyLink),
            ],
            (Row::Folder(_), Some(_)) => vec![
                ("New note here", Action::NewNoteHere),
                ("New folder here", Action::NewFolderHere),
                ("Rename", Action::RenameFolder),
                ("Cut", Action::Cut),
                ("Copy", Action::Copy),
                ("Paste", Action::Paste),
                ("Move to trash", Action::Trash),
                ("Show in file manager", Action::Reveal),
            ],
        };
        let pastes = self.can_paste(&self.dir_at(id), cx);
        let items = entries
            .iter()
            .map(|(l, a)| (SharedString::from(*l), *a != Action::Paste || pastes))
            .collect();
        let actions = entries.into_iter().map(|(_, a)| a).collect();
        let menu = cx.new(|cx| Commands::new("Commands", items, at, style::palette(), window, cx));
        let _events = cx.subscribe_in(&menu, window, |p, _, e: &MenuEvent, w, cx| {
            p.on_menu(e, w, cx)
        });
        self.menu = Some(Open {
            menu,
            row,
            actions,
            _events,
        });
        self.list.update(cx, |l, cx| l.hold(true, cx));
        cx.emit(NotebookEvent::Lock(true));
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
        if let MenuEvent::Picked(n) = event
            && let Some(&action) = open.actions.get(*n)
        {
            self.run(open.row, action, window, cx);
        }
        if self.menu.is_none() && self.list.read(cx).editing().is_none() {
            cx.emit(NotebookEvent::Lock(false));
        }
        cx.notify();
    }

    fn run(&mut self, row: Row, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id(&row);
        match (row, action) {
            (Row::Note(p), Action::Open) => cx.emit(NotebookEvent::Show(p)),
            (Row::Note(p), Action::OpenNewWindow) => {
                super::dashboard_commands::open_new_window(p, cx)
            }
            (Row::Folder(p), Action::NewNoteHere) => self.start_new_note(p, window, cx),
            (Row::Folder(p), Action::NewFolderHere) => self.new_folder(p, cx),
            (_, Action::RenameTitle) => self.start_rename_title(&id, window, cx),
            (_, Action::RenameFile) => self.start_rename_file(&id, window, cx),
            (_, Action::RenameFolder) => self.start_rename(&id, window, cx),
            (_, Action::Trash) => self.trash(&id, cx),
            (Row::Note(p) | Row::Folder(p), Action::Reveal) => cx.reveal_path(&p),
            (Row::Note(p), Action::CopyLink) => self.copy_link(&p, cx),
            (_, Action::Cut) => self.hold(&id, How::Cut, cx),
            (_, Action::Copy) => self.hold(&id, How::Copy, cx),
            (Row::Folder(p), Action::Paste) => self.paste(p, window, cx),
            (_, Action::Paste) => self.paste(self.dir_at(Some(&id)), window, cx),
            _ => {}
        }
    }

    pub(super) fn id(&self, row: &Row) -> SharedString {
        match row {
            Row::Note(p) => runtime::encode_path(p).into(),
            Row::Folder(p) => {
                let rel = p.strip_prefix(&self.folder).unwrap_or(p);
                let rel: Vec<_> = rel.iter().map(|n| n.to_string_lossy()).collect();
                format!("{FOLDER_ID}{}", rel.join("/")).into()
            }
        }
    }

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
        let note = match self.snapshot.entry(p) {
            Some(notebook::Entry::Read(n)) => Some(n),
            _ => None,
        };
        let Some(name) = note.map(|n| n.title.clone()).filter(|_| !self.waiting(cx)) else {
            return;
        };
        self.rename_file_only = false;
        let hint = Hint::new("Note title", "rename", "keep");
        self.ask_name(id, &name, hint, super::naming::title_check(), window, cx);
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

    pub(super) fn rename(
        &mut self,
        id: &str,
        to: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == NEW_NOTE_ID {
            return self.commit_new_note(to, window, cx);
        }
        let Some(row) = self.row(id) else {
            return self.settle(id, window, cx);
        };
        let file_only = self.rename_file_only;
        let from = row.path().clone();
        let root = self.root.clone();
        let task = match &row {
            Row::Note(_) if !file_only => files::rename_title(from, to.to_owned(), cx),
            Row::Note(_) => files::rename_file(root, from, to.to_owned(), true, cx),
            Row::Folder(_) => files::rename_file(root, from, to.to_owned(), false, cx),
        };
        let then = move |p: &mut Self, new_path, cx: &mut Context<Self>| {
            p.pending_new_folder = None;
            p.reveal = Some(p.id(&row.at(new_path)));
            p.show(cx);
        };
        self.answered(id, task, then, window, cx);
    }

    pub(super) fn trash(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(row) = self.row(id) else {
            return;
        };
        let task = files::trash_path(self.root.clone(), row.path().clone(), cx);
        self.after(task, |_, _| {}, cx);
    }

    fn made(&self, dir: &Path, cx: &App) -> bool {
        *dir == self.root
            || self
                .notebook()
                .read(cx)
                .snapshot()
                .folders_so_far()
                .iter()
                .any(|f| f == dir)
    }

    /// Where what is put at a row goes: the folder it is or is in, where the tree shows
    /// folders, else where the tab's new notes go, which is a notebook's top.
    pub(super) fn dir_at(&self, id: Option<&str>) -> PathBuf {
        match id.and_then(|id| self.row(id)).filter(|_| self.view.tree) {
            Some(Row::Folder(dir)) => dir,
            Some(Row::Note(note)) => note.parent().unwrap_or(&self.inbox).to_path_buf(),
            None => self.inbox.clone(),
        }
    }

    pub(super) fn target_dir(&self, cx: &App) -> PathBuf {
        self.dir_at(self.list.read(cx).selected(cx).as_deref())
    }

    pub(super) fn start_new_note(
        &mut self,
        dir: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.hands_off(cx) {
            Some(_) => cx.emit(NotebookEvent::NewNote),
            None => self.new_note(dir, window, cx),
        }
    }

    pub(super) fn new_note(&mut self, dir: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting(cx) {
            return;
        }
        let filtered = !self.filter.read(cx).value().is_empty();
        if filtered {
            self.filter
                .update(cx, |f, cx| f.set_value(String::new(), window, cx));
        }
        let check = self.name_check(true, cx);
        self.pending_new_note = Some(dir);
        match filtered {
            true => self.resort(cx),
            false => self.show(cx),
        }
        self.list
            .update(cx, |l, cx| l.select(&NEW_NOTE_ID.into(), cx));
        let hint = Hint::new("Note title", "create", "discard").cancel_on_blur();
        self.ask_name(NEW_NOTE_ID, "", hint, check, window, cx);
    }

    pub(super) fn naming_new_note_in(&self, dir: &Path, cx: &App) -> bool {
        self.pending_new_note.as_deref() == Some(dir)
            && self.list.read(cx).editing().as_deref() == Some(NEW_NOTE_ID)
    }

    pub(super) fn cancel_pending_new_note(&mut self, cx: &mut Context<Self>) {
        if self.pending_new_note.take().is_some() {
            self.show(cx);
        }
    }

    pub(super) fn discard_pending_new_folder(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.pending_new_folder.take() {
            let task = files::discard_new_folder(self.root.clone(), path, cx);
            self.after(task, |p, cx| p.show(cx), cx);
        }
    }

    pub(super) fn draft_row(
        &self,
        view: super::notebook_rows::View,
    ) -> Option<(String, ui_kit::Row)> {
        let dir = self.pending_new_note.as_ref()?;
        let folder = super::notebook_rows::relative(&self.folder, dir);
        let row = ui_kit::Row {
            id: NEW_NOTE_ID.into(),
            cells: vec!["".into()],
            icon: view.tree.then_some(ui_kit::Icon::FileText),
            ..ui_kit::Row::default()
        };
        Some((folder, row))
    }

    fn commit_new_note(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.pending_new_note.clone() else {
            return self.settle(NEW_NOTE_ID, window, cx);
        };
        let task = files::create_named_note(dir, name.to_owned(), cx);
        let then = |p: &mut Self, path: PathBuf, cx: &mut Context<Self>| {
            p.pending_new_note = None;
            p.reveal = Some(p.id(&Row::Note(path.clone())));
            p.show(cx);
            cx.emit(NotebookEvent::Open(path));
        };
        self.answered(NEW_NOTE_ID, task, then, window, cx);
    }

    pub(super) fn new_folder(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        if self.waiting(cx) || !self.trees() {
            return;
        }
        let task = files::create_folder(dir, cx);
        self.after_path(
            task,
            |p, path, cx| {
                p.reveal = Some(p.id(&Row::Folder(path.clone())));
                p.pending_new_folder = Some(path);
                p.edit_revealed = true;
                p.clear_filter(cx);
                p.set_tree(true, cx);
            },
            cx,
        );
    }

    #[cfg(test)]
    pub(super) fn copy_link_for_test(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.copy_link(path, cx);
    }

    fn copy_link(&mut self, path: &Path, cx: &mut Context<Self>) {
        let later = path.to_path_buf();
        if !self.after_read(path, cx, move |t, _, cx| t.write_link(&later, cx)) {
            self.write_link(path, cx);
        }
    }

    fn write_link(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(notebook::Entry::Read(note)) = self.snapshot.entry(path) else {
            return;
        };
        let target = match &note.id {
            Some(id) => format!("id:{id}"),
            None => notebook::file_target(&note.path, notebook::home_dir().as_deref()),
        };
        let link = format!("[[{target}][{}]]", note.title);
        cx.write_to_clipboard(ClipboardItem::new_string(link));
    }

    fn after(
        &mut self,
        task: Task<Result<(), String>>,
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
                Err(e) => p.fail(e, cx),
            });
        }));
    }

    pub(super) fn after_path<E: std::fmt::Display + 'static>(
        &mut self,
        task: Task<Result<PathBuf, E>>,
        then: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self._work = Some(cx.spawn(async move |this, cx| {
            let done = task.await;
            let _ = this.update(cx, |p, cx| match done {
                Ok(path) => {
                    then(p, path, cx);
                    cx.notify();
                }
                Err(e) => p.fail(e.to_string(), cx),
            });
        }));
    }
}
