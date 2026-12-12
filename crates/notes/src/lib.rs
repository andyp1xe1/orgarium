mod rewrite;
mod scope;
mod title;
use org_model::{BlockKind, Document, DrawerBody};
pub use rewrite::{PathChange, file_target, remap_path, rewrite_links_edits};
pub use scope::{Filter, Scan, Scope};
use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;
pub use title::{
    apply_edits, check_name, check_title, explicit_title, explicit_title_in, free_path,
    new_note_content, renamed_path, same_name, sanitize_filename, set_title_edits, stem,
    stem_matches_title, taken, title,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub path: PathBuf,
    pub title: String,
    pub titled: bool,
    pub id: Option<String>,
    pub heading: bool,
    pub tags: Vec<String>,
    pub modified: Option<SystemTime>,
    pub links: Vec<Link>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Id(String),
    File { path: PathBuf, relative: bool },
}

impl Link {
    pub fn moved(&self, old_note: &Path, new_note: &Path) -> Link {
        let dir = |note: &Path| note.parent().unwrap_or(Path::new(".")).to_path_buf();
        match self {
            Link::File {
                path,
                relative: true,
            } => Link::File {
                path: normalize(&dir(new_note).join(relative(path, &dir(old_note)))),
                relative: true,
            },
            link => link.clone(),
        }
    }
}

fn links_of(doc: &Document, from: &Path) -> Vec<Link> {
    let mut out = Vec::new();
    rewrite::walk_links(doc, &mut |found| out.extend(link_to(&found.target, from)));
    out
}

fn link_to(target: &str, from: &Path) -> Option<Link> {
    match parse_link(target, from)? {
        LinkTarget::Id(id) => Some(Link::Id(id)),
        LinkTarget::File { path, relative } => Some(Link::File { path, relative }),
        LinkTarget::External(_) => None,
    }
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    root: PathBuf,
    notes: Vec<Note>,
    folders: Vec<PathBuf>,
    others: Vec<PathBuf>,
    by_id: HashMap<String, usize>,
    into_path: BTreeMap<PathBuf, Vec<usize>>,
    to_id: HashMap<String, Vec<usize>>,
    ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Id(String),
    File { path: PathBuf, relative: bool },
    External(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Note,
    Heading(usize),
}

pub fn parse_link(target: &str, from: &Path) -> Option<LinkTarget> {
    if let Some(id) = target.strip_prefix("id:") {
        let id = id.split("::").next().unwrap_or(id);
        return Some(LinkTarget::Id(id.to_owned()));
    }
    let file = target.strip_prefix("file:").or_else(|| {
        let head = target.split("::").next().unwrap_or(target);
        let looks_local = head.ends_with(".org") && !head.contains(':');
        looks_local.then_some(target)
    });
    if let Some(file) = file {
        let file = file.split("::").next().unwrap_or(file);
        let base = from.parent().unwrap_or(Path::new("."));
        let relative = !(file.starts_with('~') || Path::new(file).is_absolute());
        let path = normalize(&base.join(expand(file)));
        return Some(LinkTarget::File { path, relative });
    }
    target
        .contains(':')
        .then(|| LinkTarget::External(target.to_owned()))
}

fn id_of(drawer: &BlockKind) -> Option<String> {
    let BlockKind::Drawer(d) = drawer else {
        return None;
    };
    let DrawerBody::Properties(props) = &d.body else {
        return None;
    };
    props
        .iter()
        .find(|p| p.key.eq_ignore_ascii_case("id"))
        .map(|p| p.value.trim().to_owned())
        .filter(|v| !v.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub title: String,
    pub titled: bool,
    pub tags: Vec<String>,
}

pub fn read_summary(path: &Path) -> std::io::Result<Summary> {
    let doc = org_syntax::parse(&std::fs::read_to_string(path)?);
    let explicit = explicit_title(&doc);
    Ok(Summary {
        titled: explicit.is_some(),
        title: explicit.unwrap_or_else(|| title(&doc, path)),
        tags: file_tags(&doc),
    })
}

/// Org reads every `#+filetags:` line.
pub fn file_tags(doc: &Document) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in &doc.blocks {
        let BlockKind::Keyword(k) = &b.kind else {
            continue;
        };
        if !k.key.eq_ignore_ascii_case("filetags") {
            continue;
        }
        for tag in org_syntax::tags::file_tags(&k.value.text) {
            if !out.iter().any(|t| t == tag) {
                out.push(tag.to_owned());
            }
        }
    }
    out
}

pub fn read_text(path: &Path) -> std::io::Result<(String, Option<SystemTime>)> {
    let mut file = std::fs::File::open(path)?;
    let modified = file.metadata()?.modified().ok();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut file, &mut text)?;
    Ok((text, modified))
}

pub fn notes_in(doc: &Document, path: &Path) -> Vec<Note> {
    notes_read(doc, path, None)
}

pub fn notes_read(doc: &Document, path: &Path, modified: Option<SystemTime>) -> Vec<Note> {
    let explicit = explicit_title(doc);
    let mut out = vec![Note {
        path: path.to_path_buf(),
        titled: explicit.is_some(),
        title: explicit.unwrap_or_else(|| title(doc, path)),
        id: None,
        heading: false,
        tags: file_tags(doc),
        modified,
        links: links_of(doc, path),
    }];
    for (place, id) in ids(doc) {
        match place {
            Place::Note => out[0].id = Some(id),
            Place::Heading(i) => out.push(Note {
                path: path.to_path_buf(),
                title: heading_title(doc, i),
                titled: false,
                id: Some(id),
                heading: true,
                tags: Vec::new(),
                modified,
                links: Vec::new(),
            }),
        }
    }
    out
}

pub fn locate(doc: &Document, id: &str) -> Option<Place> {
    ids(doc)
        .into_iter()
        .find_map(|(place, x)| x.eq_ignore_ascii_case(id).then_some(place))
}

fn ids(doc: &Document) -> Vec<(Place, String)> {
    let mut place = Place::Note;
    let mut out = Vec::new();
    for (i, b) in doc.blocks.iter().enumerate() {
        match &b.kind {
            BlockKind::Heading(_) => place = Place::Heading(i),
            k @ BlockKind::Drawer(_) => out.extend(id_of(k).map(|id| (place, id))),
            _ => {}
        }
    }
    out
}

fn heading_title(doc: &Document, i: usize) -> String {
    match &doc.blocks[i].kind {
        BlockKind::Heading(h) => title::plain(&h.title),
        _ => String::new(),
    }
}

impl Index {
    pub fn from_notes(root: PathBuf, mut notes: Vec<Note>, ready: bool) -> Self {
        notes.sort_by(|a, b| a.path.cmp(&b.path));
        let mut by_id = HashMap::new();
        let mut into_path: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
        let mut to_id: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, n) in notes.iter().enumerate() {
            if let Some(id) = &n.id {
                by_id.entry(id.to_ascii_lowercase()).or_insert(i);
            }
            for link in &n.links {
                match link {
                    Link::File { path, .. } => into_path.entry(path.clone()).or_default().push(i),
                    Link::Id(id) => to_id.entry(id.to_ascii_lowercase()).or_default().push(i),
                }
            }
        }
        Self {
            root,
            notes,
            folders: Vec::new(),
            others: Vec::new(),
            by_id,
            into_path,
            to_id,
            ready,
        }
    }

    pub fn with_folders(mut self, folders: Vec<PathBuf>) -> Self {
        self.folders = folders;
        self
    }

    pub fn with_others(mut self, others: Vec<PathBuf>) -> Self {
        self.others = others;
        self
    }

    pub fn scan(root: &Path) -> Self {
        let mut notes = Vec::new();
        let scan = Scope::Folder(root.to_path_buf()).scan(|| false);
        for path in scan.notes {
            if let Ok((src, modified)) = read_text(&path) {
                notes.extend(notes_read(&org_syntax::parse(&src), &path, modified));
            }
        }
        let index = Self::from_notes(root.to_path_buf(), notes, true);
        index.with_folders(scan.folders).with_others(scan.others)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    pub fn others(&self) -> &[PathBuf] {
        &self.others
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    pub fn has(&self, path: &Path) -> bool {
        let at = self.notes.partition_point(|n| n.path.as_path() < path);
        self.notes.get(at).is_some_and(|n| n.path == path) || self.folders.iter().any(|d| d == path)
    }

    pub fn notes_under(&self, dir: &Path) -> &[Note] {
        let start = self.notes.partition_point(|n| n.path.as_path() < dir);
        let len = self.notes[start..].partition_point(|n| n.path.starts_with(dir));
        &self.notes[start..start + len]
    }

    pub fn links_into(&self, dir: &Path) -> impl Iterator<Item = &Note> {
        let under = self.into_path.range(dir.to_path_buf()..);
        let under = under.take_while(move |(target, _)| target.starts_with(dir));
        under.flat_map(move |(_, from)| from.iter().map(move |&i| &self.notes[i]))
    }

    pub fn links_to_id(&self, id: &str) -> impl Iterator<Item = &Note> {
        let from = self.to_id.get(&id.to_ascii_lowercase());
        from.into_iter().flatten().map(move |&i| &self.notes[i])
    }

    pub fn lookup_id(&self, id: &str) -> Option<&Path> {
        let &i = self.by_id.get(&id.to_ascii_lowercase())?;
        Some(self.notes[i].path.as_path())
    }

    pub fn title_of(&self, target: &str, from: &Path) -> Option<String> {
        match parse_link(target, from)? {
            LinkTarget::Id(id) => {
                let &i = self.by_id.get(&id.to_ascii_lowercase())?;
                Some(self.notes[i].title.clone())
            }
            LinkTarget::File { path, .. } => {
                let start = self
                    .notes
                    .partition_point(|n| n.path.as_path() < path.as_path());
                self.notes[start..]
                    .iter()
                    .take_while(|n| n.path == path)
                    .find(|n| !n.heading)
                    .map(|n| n.title.clone())
            }
            LinkTarget::External(_) => None,
        }
    }

    pub fn target(note: &Note, from: &Path) -> String {
        match &note.id {
            Some(id) => format!("id:{id}"),
            None => {
                let base = from.parent().unwrap_or(Path::new("."));
                format!("file:{}", rewrite::slash_path(&relative(&note.path, base)))
            }
        }
    }
}

fn expand(file: &str) -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    match (file.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) if !home.is_empty() => Path::new(&home).join(rest),
        _ => PathBuf::from(file),
    }
}

pub(crate) fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => _ = out.pop(),
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn relative(path: &Path, base: &Path) -> PathBuf {
    let (p, b): (Vec<_>, Vec<_>) = (path.components().collect(), base.components().collect());
    let common = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut out = PathBuf::new();
    out.extend(std::iter::repeat_n("..", b.len() - common));
    out.extend(&p[common..]);
    out
}
