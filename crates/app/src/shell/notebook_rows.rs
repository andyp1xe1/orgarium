use super::notebook_commands::FOLDER_ID;
use super::notebook_tree::Key;
use super::shown;
use gpui::SharedString;
use notebook::Entry;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;
use ui_kit::{Cell, Column, Icon, Row};

const MODIFIED_FROM: f32 = 380.;
const TAGS_FROM: f32 = 540.;
const FOLDER_FROM: f32 = 700.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    pub tree: bool,
    pub side: bool,
    pub width: f32,
}

impl View {
    pub(super) fn page(tree: bool) -> Self {
        View {
            tree,
            side: false,
            width: f32::INFINITY,
        }
    }

    pub(super) fn keys(self) -> Vec<Key> {
        let at = |from: f32| self.width >= from;
        let mut keys = vec![Key::Title];
        if !self.tree && at(FOLDER_FROM) {
            keys.push(Key::Folder);
        }
        if at(TAGS_FROM) {
            keys.push(Key::Tags);
        }
        if at(MODIFIED_FROM) {
            keys.push(Key::Modified);
        }
        keys
    }
}

pub(super) fn columns(view: View) -> Vec<Column> {
    let column = |k: &Key| match k {
        Key::Title => Column::fill(if view.tree { "Name" } else { "Title" }),
        Key::Folder => Column::fixed("Folder", 160.),
        Key::Tags => Column::fixed("Tags", 200.),
        Key::Modified => Column::fixed("Modified", 100.).end(),
    };
    view.keys().iter().map(column).collect()
}

#[derive(Clone, Copy)]
pub(super) struct Item<'a> {
    pub entry: Entry<'a>,
    pub under: &'a Path,
}

impl<'a> Item<'a> {
    pub(super) fn path(&self) -> &'a Path {
        match self.entry {
            Entry::Read(n) => &n.path,
            Entry::Unread(l) => &l.path,
        }
    }

    pub(super) fn title(&self) -> Cow<'a, str> {
        match self.entry {
            Entry::Read(n) => Cow::Borrowed(&n.title),
            Entry::Unread(l) => Cow::Owned(notebook::stem(&l.path)),
        }
    }

    pub(super) fn tags(&self) -> &'a [String] {
        match self.entry {
            Entry::Read(n) => &n.tags,
            Entry::Unread(_) => &[],
        }
    }

    pub(super) fn modified(&self) -> Option<SystemTime> {
        self.entry.modified()
    }

    pub(super) fn read(&self) -> bool {
        matches!(self.entry, Entry::Read(_))
    }

    pub(super) fn folder(&self) -> String {
        inside(self.under, self.path())
    }

    pub(super) fn file_name(&self) -> Cow<'a, str> {
        self.path()
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default()
    }
}

pub(super) fn note_row(n: &Item, view: View, now: chrono::DateTime<chrono::Local>) -> Row {
    let when = n
        .modified()
        .map(|t| shown::modified(t, now))
        .unwrap_or_default();
    let label = match view.tree {
        true => n.file_name().into_owned(),
        false => n.title().into_owned(),
    };
    let cell = |k: Key| match k {
        Key::Title => label.clone().into(),
        Key::Folder => n.folder().into(),
        Key::Tags => Cell::Tags(n.tags().iter().map(|t| t.clone().into()).collect()),
        Key::Modified => when.clone().into(),
    };
    Row {
        id: runtime::encode_path(n.path()).into(),
        cells: view.keys().into_iter().map(cell).collect(),
        icon: view.tree.then_some(Icon::FileText),
        ..Row::default()
    }
}

pub(super) fn folders(
    notes: &[Item],
    dirs: &[String],
    draft: Option<(&str, Row)>,
    row: &dyn Fn(&Item) -> Row,
) -> Vec<Row> {
    #[derive(Default)]
    struct Dir<'a, 'b> {
        dirs: BTreeMap<String, Dir<'a, 'b>>,
        notes: Vec<&'b Item<'a>>,
        draft: Option<Row>,
    }
    fn rows(dir: &mut Dir, at: &str, row: &dyn Fn(&Item) -> Row) -> Vec<Row> {
        let mut names: Vec<String> = dir.dirs.keys().cloned().collect();
        names.sort_by_key(|n| n.to_lowercase());
        let mut out: Vec<Row> = names
            .iter()
            .map(|name| {
                let path = if at.is_empty() {
                    name.clone()
                } else {
                    format!("{at}/{name}")
                };
                let children = rows(dir.dirs.get_mut(name).unwrap(), &path, row);
                Row {
                    id: SharedString::from(format!("{FOLDER_ID}{path}")),
                    cells: vec![name.clone().into()],
                    children,
                    icon: Some(Icon::Folder),
                    folder: true,
                }
            })
            .collect();
        if let Some(d) = dir.draft.take() {
            out.push(d);
        }
        out.extend(dir.notes.iter().map(|n| row(n)));
        out
    }
    fn at<'a, 'b, 'c>(top: &'c mut Dir<'a, 'b>, folder: &str) -> &'c mut Dir<'a, 'b> {
        let mut dir = top;
        for name in folder.split('/').filter(|s| !s.is_empty()) {
            dir = dir.dirs.entry(name.to_owned()).or_default();
        }
        dir
    }
    let mut top = Dir::default();
    for folder in dirs {
        at(&mut top, folder);
    }
    for note in notes {
        at(&mut top, &note.folder()).notes.push(note);
    }
    if let Some((folder, row)) = draft {
        at(&mut top, folder).draft = Some(row);
    }
    rows(&mut top, "", row)
}

pub(super) fn matches(note: &Item, filter: &str) -> bool {
    let title = note.title().to_lowercase();
    let file = note.file_name().to_lowercase();
    filter.split_whitespace().all(|word| {
        let word = word.to_lowercase();
        match word.strip_prefix('#') {
            Some(tag) => note
                .tags()
                .iter()
                .any(|t| t.to_lowercase().starts_with(tag)),
            None => title.contains(&word) || file.contains(&word),
        }
    })
}

pub(super) fn needs_read(key: Key, tree: bool, filter: &str) -> bool {
    let by_content = matches!((key, tree), (Key::Tags, _) | (Key::Title, false));
    by_content || !filter.trim().is_empty()
}

pub(super) fn compare(key: Key, tree: bool, a: &Item, b: &Item) -> std::cmp::Ordering {
    by_key(key, tree, a, b).then_with(|| a.path().cmp(b.path()))
}

fn by_key(key: Key, tree: bool, a: &Item, b: &Item) -> std::cmp::Ordering {
    let text = |s: &str| s.to_lowercase();
    match key {
        Key::Title if tree => text(&a.file_name()).cmp(&text(&b.file_name())),
        Key::Title => text(&a.title()).cmp(&text(&b.title())),
        Key::Folder => text(&a.folder()).cmp(&text(&b.folder())),
        Key::Tags => a.tags().cmp(b.tags()),
        Key::Modified => a.modified().cmp(&b.modified()),
    }
}

pub(super) fn inside(root: &Path, note: &Path) -> String {
    note.parent().map(|d| relative(root, d)).unwrap_or_default()
}

pub(super) fn relative(root: &Path, path: &Path) -> String {
    let names = path
        .strip_prefix(root)
        .into_iter()
        .flat_map(|d| d.iter())
        .map(|n| n.to_string_lossy());
    names.collect::<Vec<_>>().join("/")
}

pub(super) fn row_shown(tree: bool, id: &str, kept: &[Item], dirs: &[String]) -> bool {
    match id.strip_prefix(FOLDER_ID) {
        Some(rel) => {
            let under = |f: &str| f == rel || f.starts_with(&format!("{rel}/"));
            tree && (dirs.iter().any(|d| d == rel) || kept.iter().any(|n| under(&n.folder())))
        }
        None => kept.iter().any(|n| runtime::encode_path(n.path()) == id),
    }
}
