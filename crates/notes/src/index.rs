use crate::paths::relative;
use crate::{
    Filter, Link, LinkTarget, Listed, Note, Scope, notes_read, parse_link, read_text, rewrite,
};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Progress {
    Walking,
    Listed,
    CatchingUp,
    Read,
}

#[derive(Clone, Copy, Debug)]
pub enum Entry<'a> {
    Read(&'a Note),
    Unread(&'a Listed),
}

impl Entry<'_> {
    pub fn path(&self) -> &Path {
        match self {
            Entry::Read(n) => &n.path,
            Entry::Unread(l) => &l.path,
        }
    }

    pub fn modified(&self) -> Option<SystemTime> {
        match self {
            Entry::Read(n) => n.modified,
            Entry::Unread(l) => l.modified,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Maps {
    by_id: HashMap<String, usize>,
    into_path: BTreeMap<PathBuf, Vec<usize>>,
    to_id: HashMap<String, Vec<usize>>,
}

impl Maps {
    fn of(notes: &[Arc<Note>]) -> Self {
        let mut maps = Maps::default();
        for (i, n) in notes.iter().enumerate() {
            if let Some(id) = &n.id {
                maps.by_id.entry(id.to_ascii_lowercase()).or_insert(i);
            }
            for link in &n.links {
                match link {
                    Link::File { path, .. } => maps.into_path.entry(path.clone()).or_default(),
                    Link::Id(id) => maps.to_id.entry(id.to_ascii_lowercase()).or_default(),
                }
                .push(i);
            }
        }
        maps
    }
}

#[derive(Clone, Debug)]
struct Core {
    root: PathBuf,
    notes: Vec<Arc<Note>>,
    folders: Vec<PathBuf>,
    others: Vec<PathBuf>,
    rules: Arc<Filter>,
    maps: OnceLock<Maps>,
}

impl Core {
    fn new(
        root: PathBuf,
        mut notes: Vec<Arc<Note>>,
        folders: Vec<PathBuf>,
        others: Vec<PathBuf>,
    ) -> Self {
        notes.sort_by(|a, b| a.path.cmp(&b.path));
        Self {
            rules: Arc::new(Scope::Folder(root.clone()).filter()),
            root,
            notes,
            folders,
            others,
            maps: OnceLock::new(),
        }
    }

    fn maps(&self) -> &Maps {
        self.maps.get_or_init(|| Maps::of(&self.notes))
    }

    fn files(&self) -> impl Iterator<Item = &Note> {
        self.notes.iter().filter(|n| !n.heading).map(|n| n.as_ref())
    }

    fn clash(&self, path: &Path) -> Option<&Path> {
        self.files()
            .map(|n| n.path.as_path())
            .chain(self.folders.iter().map(PathBuf::as_path))
            .chain(self.others.iter().map(PathBuf::as_path))
            .find(|p| crate::same_name(p, path))
    }

    fn file(&self, path: &Path) -> Option<&Note> {
        let start = self.notes.partition_point(|n| n.path.as_path() < path);
        let mut at = self.notes[start..].iter().take_while(|n| n.path == path);
        at.find(|n| !n.heading).map(|n| n.as_ref())
    }

    fn title_of(&self, target: &str, from: &Path) -> Option<String> {
        match parse_link(target, from)? {
            LinkTarget::Id(id) => {
                let &i = self.maps().by_id.get(&id.to_ascii_lowercase())?;
                Some(self.notes[i].title.clone())
            }
            LinkTarget::File { path, .. } => self.file(&path).map(|n| n.title.clone()),
            LinkTarget::External(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Complete(Arc<Core>);

#[derive(Clone, Debug)]
struct PartialData {
    core: Core,
    progress: Progress,
    unread: Vec<Listed>,
}

#[derive(Clone, Debug)]
enum Inner {
    Partial(Box<PartialData>),
    Complete(Complete),
}

#[derive(Clone, Debug)]
pub struct Index(Inner);

impl Default for Index {
    fn default() -> Self {
        Self::partial(
            PathBuf::new(),
            Progress::Walking,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    }
}

impl From<Complete> for Index {
    fn from(complete: Complete) -> Self {
        Self(Inner::Complete(complete))
    }
}

impl Index {
    pub fn partial(
        root: PathBuf,
        progress: Progress,
        notes: Vec<Arc<Note>>,
        mut unread: Vec<Listed>,
        folders: Vec<PathBuf>,
        others: Vec<PathBuf>,
    ) -> Self {
        assert_ne!(progress, Progress::Read, "a partial index is never read");
        unread.sort();
        Self(Inner::Partial(Box::new(PartialData {
            core: Core::new(root, notes, folders, others),
            progress,
            unread,
        })))
    }

    pub fn with_rules(self, rules: Arc<Filter>) -> Self {
        match self.0 {
            Inner::Partial(mut p) => {
                p.core.rules = rules;
                Self(Inner::Partial(p))
            }
            Inner::Complete(c) => Self::from(c.with_rules(rules)),
        }
    }

    fn core(&self) -> &Core {
        match &self.0 {
            Inner::Partial(p) => &p.core,
            Inner::Complete(c) => &c.0,
        }
    }

    pub fn covers(&self, path: &Path, is_dir: bool) -> Option<bool> {
        let rules = &self.core().rules;
        match rules.covers(path, is_dir) {
            false => Some(false),
            true => rules.known().then_some(true),
        }
    }

    pub fn complete(&self) -> Option<Complete> {
        match &self.0 {
            Inner::Complete(c) => Some(c.clone()),
            Inner::Partial(_) => None,
        }
    }

    pub fn progress(&self) -> Progress {
        match &self.0 {
            Inner::Partial(p) => p.progress,
            Inner::Complete(_) => Progress::Read,
        }
    }

    pub fn root(&self) -> &Path {
        &self.core().root
    }

    pub fn read_so_far(&self) -> &[Arc<Note>] {
        &self.core().notes
    }

    pub fn listed(&self) -> impl Iterator<Item = Entry<'_>> {
        let unread: &[Listed] = match &self.0 {
            Inner::Partial(p) => &p.unread,
            Inner::Complete(_) => &[],
        };
        let read = self.core().files().map(Entry::Read);
        read.chain(unread.iter().map(Entry::Unread))
    }

    pub fn entry(&self, path: &Path) -> Option<Entry<'_>> {
        if let Some(note) = self.core().file(path) {
            return Some(Entry::Read(note));
        }
        let Inner::Partial(p) = &self.0 else {
            return None;
        };
        let i = p.unread.partition_point(|l| l.path.as_path() < path);
        p.unread
            .get(i)
            .filter(|l| l.path == path)
            .map(Entry::Unread)
    }

    pub fn folders_so_far(&self) -> &[PathBuf] {
        &self.core().folders
    }

    pub fn taken(&self, path: &Path) -> bool {
        let unread: &[Listed] = match &self.0 {
            Inner::Partial(p) => &p.unread,
            Inner::Complete(_) => &[],
        };
        self.core().clash(path).is_some() || unread.iter().any(|u| crate::same_name(&u.path, path))
    }

    pub fn title_of(&self, target: &str, from: &Path) -> Option<String> {
        self.core().title_of(target, from)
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

impl Complete {
    pub fn from_notes(root: PathBuf, notes: Vec<Note>) -> Self {
        Self::from_shared(root, notes.into_iter().map(Arc::new).collect())
    }

    pub fn from_shared(root: PathBuf, notes: Vec<Arc<Note>>) -> Self {
        Self(Arc::new(Core::new(root, notes, Vec::new(), Vec::new())))
    }

    pub fn with_folders(mut self, folders: Vec<PathBuf>) -> Self {
        Arc::make_mut(&mut self.0).folders = folders;
        self
    }

    pub fn with_others(mut self, others: Vec<PathBuf>) -> Self {
        Arc::make_mut(&mut self.0).others = others;
        self
    }

    pub fn with_rules(mut self, rules: Arc<Filter>) -> Self {
        Arc::make_mut(&mut self.0).rules = rules;
        self
    }

    pub fn scan(root: &Path) -> Self {
        let mut notes = Vec::new();
        let scan = Scope::Folder(root.to_path_buf()).scan(|| false);
        for path in scan.notes.into_iter().map(|n| n.path) {
            if let Ok((src, modified)) = read_text(&path) {
                notes.extend(notes_read(&org_syntax::parse(&src), &path, modified));
            }
        }
        let index = Self::from_notes(root.to_path_buf(), notes);
        let index = index.with_folders(scan.folders).with_others(scan.others);
        index.with_rules(Arc::new(scan.filter))
    }

    fn core(&self) -> &Core {
        &self.0
    }

    pub fn root(&self) -> &Path {
        &self.core().root
    }

    pub fn notes(&self) -> &[Arc<Note>] {
        &self.core().notes
    }

    pub fn note_files(&self) -> impl Iterator<Item = &Path> {
        self.core().files().map(|n| n.path.as_path())
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.core().folders
    }

    pub fn others(&self) -> &[PathBuf] {
        &self.0.others
    }

    pub fn clash(&self, path: &Path) -> Option<&Path> {
        self.core().clash(path)
    }

    pub fn has(&self, path: &Path) -> bool {
        self.clash(path).is_some()
    }

    pub fn notes_under(&self, dir: &Path) -> &[Arc<Note>] {
        let notes = self.notes();
        let start = notes.partition_point(|n| n.path.as_path() < dir);
        let len = notes[start..].partition_point(|n| n.path.starts_with(dir));
        &notes[start..start + len]
    }

    pub fn links_into(&self, dir: &Path) -> impl Iterator<Item = &Note> {
        let under = self.core().maps().into_path.range(dir.to_path_buf()..);
        let under = under.take_while(move |(target, _)| target.starts_with(dir));
        under.flat_map(move |(_, from)| from.iter().map(move |&i| self.notes()[i].as_ref()))
    }

    pub fn links_to_id(&self, id: &str) -> impl Iterator<Item = &Note> {
        let from = self.core().maps().to_id.get(&id.to_ascii_lowercase());
        from.into_iter()
            .flatten()
            .map(move |&i| self.notes()[i].as_ref())
    }

    pub fn lookup_id(&self, id: &str) -> Option<&Path> {
        let &i = self.core().maps().by_id.get(&id.to_ascii_lowercase())?;
        Some(self.notes()[i].path.as_path())
    }

    pub fn title_of(&self, target: &str, from: &Path) -> Option<String> {
        self.core().title_of(target, from)
    }
}
