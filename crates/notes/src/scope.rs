use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::fs::{DirEntry, FileType};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scope {
    Folder(PathBuf),
    Loose(PathBuf),
}

/// The listed notebook that holds `path`: the outermost of `roots` at or above it.
pub fn listed_root<'a, R>(path: &Path, roots: impl IntoIterator<Item = &'a R>) -> Option<&'a Path>
where
    R: AsRef<Path> + ?Sized + 'a,
{
    let holding = roots.into_iter().map(AsRef::as_ref);
    holding
        .filter(|r| path.starts_with(r))
        .min_by_key(|r| r.components().count())
}

impl Scope {
    /// `listed_root`, else an unlisted repository holding no listed root, else the note alone.
    pub fn for_note<'a, R>(file: &Path, roots: impl IntoIterator<Item = &'a R> + Clone) -> Scope
    where
        R: AsRef<Path> + ?Sized + 'a,
    {
        let dir = file.parent().unwrap_or(Path::new(""));
        let holds_none = |r: &Path| !roots.clone().into_iter().any(|l| l.as_ref().starts_with(r));
        let repo = || repository(dir).filter(|r| holds_none(r));
        match listed_root(dir, roots.clone()).or_else(repo) {
            Some(root) => Scope::Folder(root.to_path_buf()),
            None => Scope::Loose(file.to_path_buf()),
        }
    }

    /// The scope's extent: under its root, or the loose note itself.
    pub fn holds(&self, path: &Path) -> bool {
        match self {
            Scope::Folder(root) => path.starts_with(root),
            Scope::Loose(file) => path == file,
        }
    }

    pub fn root(&self) -> &Path {
        match self {
            Scope::Folder(root) => root,
            Scope::Loose(file) => file.parent().unwrap_or(Path::new("")),
        }
    }

    pub fn filter(&self) -> Filter {
        Filter {
            scope: self.clone(),
            rules: Vec::new(),
            git: None,
        }
    }

    pub fn scan(&self, cancelled: impl FnMut() -> bool) -> Scan {
        self.walk(cancelled, |_| {})
    }

    pub fn walk(&self, mut cancelled: impl FnMut() -> bool, mut enter: impl FnMut(&Path)) -> Scan {
        let mut filter = self.filter();
        let root = match self {
            Scope::Loose(file) => {
                let notes = file.is_file().then(|| Listed::stat(file.clone()));
                return Scan {
                    notes: notes.into_iter().collect(),
                    folders: Vec::new(),
                    others: Vec::new(),
                    filter,
                };
            }
            Scope::Folder(root) => root,
        };
        let repo = repository(root);
        filter.git = Some(repo.is_some());
        if let Some(repo) = repo {
            filter
                .rules
                .push(GitignoreBuilder::new(repo).build_global().0);
            filter.read_rules(repo, &repo.join(".git").join("info").join("exclude"));
            let above: Vec<_> = root
                .ancestors()
                .skip(1)
                .take_while(|d| d.starts_with(repo))
                .collect();
            for dir in above.into_iter().rev() {
                filter.read_rules(dir, &dir.join(".gitignore"));
            }
        }
        let (mut notes, mut folders, mut others) = (Vec::new(), Vec::new(), Vec::new());
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            if cancelled() {
                break;
            }
            enter(&dir);
            if filter.git == Some(true) {
                filter.read_rules(&dir, &dir.join(".gitignore"));
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let (path, Ok(kind)) = (entry.path(), entry.file_type()) else {
                    continue;
                };
                match filter.kind(&path, kind.is_dir()) {
                    Kind::Folder => {
                        folders.push(path.clone());
                        stack.push(path);
                    }
                    Kind::Note => notes.push(Listed::of(&entry, kind)),
                    Kind::Other => others.push(path),
                    Kind::Left | Kind::Outside => {}
                }
            }
        }
        notes.sort();
        folders.sort();
        others.sort();
        Scan {
            notes,
            folders,
            others,
            filter,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Listed {
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
}

impl Listed {
    fn of(entry: &DirEntry, kind: FileType) -> Self {
        match kind.is_symlink() {
            true => Self::stat(entry.path()),
            false => Self {
                modified: entry.metadata().and_then(|m| m.modified()).ok(),
                path: entry.path(),
            },
        }
    }

    fn stat(path: PathBuf) -> Self {
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        Self { path, modified }
    }
}

#[derive(Debug)]
pub struct Scan {
    pub notes: Vec<Listed>,
    pub folders: Vec<PathBuf>,
    pub others: Vec<PathBuf>,
    pub filter: Filter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Note,
    Folder,
    Other,
    Left,
    Outside,
}

#[derive(Clone, Debug)]
pub struct Filter {
    scope: Scope,
    /// Shallowest first, so a deeper one overrides, as in git.
    rules: Vec<Gitignore>,
    git: Option<bool>,
}

impl Filter {
    pub fn kind(&self, path: &Path, is_dir: bool) -> Kind {
        if !self.scope.holds(path) {
            return Kind::Outside;
        }
        let root = match &self.scope {
            Scope::Loose(_) if is_dir => return Kind::Left,
            Scope::Loose(_) => return Kind::Note,
            Scope::Folder(root) => root,
        };
        let rel = path.strip_prefix(root).unwrap_or(path);
        let hidden = || rel.iter().any(|c| c.to_string_lossy().starts_with('.'));
        let left = match path == root {
            true => !is_dir,
            false => hidden() || self.ignored(path, is_dir),
        };
        let note = || {
            path.file_name()
                .is_some_and(|n| crate::is_note(&n.to_string_lossy()))
        };
        match is_dir {
            _ if left => Kind::Left,
            true => Kind::Folder,
            false if note() => Kind::Note,
            false => Kind::Other,
        }
    }

    pub fn covers(&self, path: &Path, is_dir: bool) -> bool {
        matches!(self.kind(path, is_dir), Kind::Note | Kind::Folder)
    }

    pub fn known(&self) -> bool {
        matches!(self.scope, Scope::Loose(_)) || self.git.is_some()
    }

    pub fn holds(&self, path: &Path, is_dir: bool) -> bool {
        !matches!(self.kind(path, is_dir), Kind::Left | Kind::Outside)
    }

    pub fn is_rule(&self, path: &Path) -> bool {
        let rule = path.file_name().is_some_and(|n| n == ".gitignore");
        self.git != Some(false) && rule && self.scope.holds(path)
    }

    pub fn has_rules_under(&self, dir: &Path) -> bool {
        self.rules.iter().any(|r| r.path().starts_with(dir))
    }

    /// As git decides: an ignored folder's contents stay ignored.
    fn ignored(&self, path: &Path, is_dir: bool) -> bool {
        let root = self.scope.root();
        let dirs: Vec<&Path> = path
            .ancestors()
            .skip(1)
            .take_while(|d| *d != root)
            .collect();
        dirs.into_iter().rev().any(|d| self.matched(d, true)) || self.matched(path, is_dir)
    }

    /// An ignore file speaks only of what is inside its folder.
    fn matched(&self, path: &Path, is_dir: bool) -> bool {
        let inside = |r: &&Gitignore| path.starts_with(r.path()) && path != r.path();
        for rules in self.rules.iter().rev().filter(inside) {
            match rules.matched(path, is_dir) {
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
                Match::None => {}
            }
        }
        false
    }

    fn read_rules(&mut self, dir: &Path, file: &Path) {
        if !file.is_file() {
            return;
        }
        let mut builder = GitignoreBuilder::new(dir);
        builder.add(file);
        if let Ok(rules) = builder.build()
            && !rules.is_empty()
        {
            self.rules.push(rules);
        }
    }
}

fn repository(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|d| d.join(".git").exists())
}
