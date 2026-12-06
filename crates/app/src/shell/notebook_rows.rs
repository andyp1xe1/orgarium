//! The rows of a notebook's page: its notes as a list, or under their folders, filtered and sorted.
use super::notebook_commands::FOLDER_ID;
use super::notebook_tree::{Key, Note};
use super::shown;
use gpui::SharedString;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use ui_kit::{Cell, Column, Icon, Row};

/// How the notes are shown: as one list, as a tree of folders, or as the tree in a note's sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum View {
    List,
    Tree,
    Side,
}

/// The columns the list shows, and what each shows.
pub(super) fn keys(view: View) -> &'static [Key] {
    match view {
        View::Side => &[Key::Title],
        View::Tree => &[Key::Title, Key::Tags, Key::Modified],
        View::List => &[Key::Title, Key::Folder, Key::Tags, Key::Modified],
    }
}

pub(super) fn columns(view: View) -> Vec<Column> {
    let column = |k: &Key| match k {
        Key::Title => Column::fill("Title"),
        Key::Folder => Column::fixed("Folder", 160.),
        Key::Tags => Column::fixed("Tags", 200.),
        Key::Modified => Column::fixed("Modified", 100.).end(),
    };
    keys(view).iter().map(column).collect()
}

pub(super) fn note_row(
    n: &Note,
    view: View,
    modified: Option<&SystemTime>,
    now: chrono::DateTime<chrono::Local>,
) -> Row {
    let when = modified
        .map(|t| shown::modified(*t, now))
        .unwrap_or_default();
    let tags = Cell::Tags(n.tags.iter().map(|t| t.clone().into()).collect());
    let cells = match view {
        View::Side => vec![n.title.clone().into()],
        View::Tree => vec![n.title.clone().into(), tags, when.into()],
        View::List => vec![
            n.title.clone().into(),
            n.folder.clone().into(),
            tags,
            when.into(),
        ],
    };
    Row {
        id: runtime::encode_path(&n.path).into(),
        cells,
        icon: (view != View::List).then_some(Icon::FileText),
        ..Row::default()
    }
}

/// The notes under their folders, and the folders in `dirs` even with no notes: the folders first, by name, then
/// the notes in their order.
pub(super) fn folders(notes: &[&Note], dirs: &[String], row: &dyn Fn(&Note) -> Row) -> Vec<Row> {
    #[derive(Default)]
    struct Dir<'a> {
        dirs: BTreeMap<String, Dir<'a>>,
        notes: Vec<&'a Note>,
    }
    fn rows(dir: &Dir, at: &str, row: &dyn Fn(&Note) -> Row) -> Vec<Row> {
        let mut names: Vec<&String> = dir.dirs.keys().collect();
        names.sort_by_key(|n| n.to_lowercase());
        let folder = |name: &&String| {
            let path = if at.is_empty() {
                (*name).clone()
            } else {
                format!("{at}/{name}")
            };
            Row {
                id: SharedString::from(format!("{FOLDER_ID}{path}")),
                cells: vec![(*name).clone().into()],
                children: rows(&dir.dirs[*name], &path, row),
                icon: Some(Icon::Folder),
                folder: true,
            }
        };
        let mut out: Vec<Row> = names.iter().map(folder).collect();
        out.extend(dir.notes.iter().map(|n| row(n)));
        out
    }
    fn at<'a, 'b>(top: &'b mut Dir<'a>, folder: &str) -> &'b mut Dir<'a> {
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
        at(&mut top, &note.folder).notes.push(note);
    }
    rows(&top, "", row)
}

/// Whether `note` is one the filter keeps: every word in its title, and every `#tag` among its tags, any case.
pub(super) fn matches(note: &Note, filter: &str) -> bool {
    let title = note.title.to_lowercase();
    filter.split_whitespace().all(|word| {
        let word = word.to_lowercase();
        match word.strip_prefix('#') {
            Some(tag) => note.tags.iter().any(|t| t.to_lowercase().starts_with(tag)),
            None => title.contains(&word),
        }
    })
}

pub(super) fn compare(
    key: Key,
    a: &Note,
    b: &Note,
    modified: &HashMap<PathBuf, SystemTime>,
) -> std::cmp::Ordering {
    let text = |s: &str| s.to_lowercase();
    match key {
        Key::Title => text(&a.title).cmp(&text(&b.title)),
        Key::Folder => text(&a.folder).cmp(&text(&b.folder)),
        Key::Tags => a.tags.cmp(&b.tags),
        Key::Modified => modified.get(&a.path).cmp(&modified.get(&b.path)),
    }
}

/// `note`'s folder inside `root`, with `/` between names, and empty at the top.
pub(super) fn inside(root: &Path, note: &Path) -> String {
    note.parent().map(|d| relative(root, d)).unwrap_or_default()
}

/// `path` inside `root`, with `/` between names.
pub(super) fn relative(root: &Path, path: &Path) -> String {
    let names = path
        .strip_prefix(root)
        .into_iter()
        .flat_map(|d| d.iter())
        .map(|n| n.to_string_lossy());
    names.collect::<Vec<_>>().join("/")
}

/// When each file at `paths` changed, for those that can be read.
pub(super) fn modified(paths: &[PathBuf]) -> HashMap<PathBuf, SystemTime> {
    let changed = |p: &PathBuf| Some((p.clone(), std::fs::metadata(p).ok()?.modified().ok()?));
    paths.iter().filter_map(changed).collect()
}
