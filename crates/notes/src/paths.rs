use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf};

pub fn home_dir() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    (!home.is_empty()).then(|| PathBuf::from(home))
}

fn after_home(written: &str) -> Option<&str> {
    let rest = written.strip_prefix('~')?;
    match rest.strip_prefix(['/', MAIN_SEPARATOR]) {
        Some(rest) => Some(rest.trim_start_matches(['/', MAIN_SEPARATOR])),
        None => rest.is_empty().then_some(rest),
    }
}

pub fn expand_home(written: &str, home: Option<&Path>) -> Option<PathBuf> {
    Some(home?.join(after_home(written)?))
}

pub fn under_home<'a>(path: &'a Path, home: Option<&Path>) -> Option<&'a Path> {
    path.strip_prefix(home.filter(|h| h.has_root())?).ok()
}

pub fn tilde(path: &Path, home: Option<&Path>, sep: char) -> Option<String> {
    let parts: Vec<_> = (under_home(path, home)?.components())
        .filter_map(|c| match c {
            Component::Normal(p) => Some(p.to_string_lossy()),
            Component::ParentDir => Some("..".into()),
            _ => None,
        })
        .collect();
    Some(match parts.is_empty() {
        true => "~".to_owned(),
        false => format!("~{sep}{}", parts.join(&sep.to_string())),
    })
}

pub fn normalize(p: &Path) -> PathBuf {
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Style {
    Home,
    Absolute,
    Relative,
}

pub(crate) fn resolve_file(file: &str, note: &Path, home: Option<&Path>) -> (Style, PathBuf) {
    if let Some(rest) = after_home(file) {
        let path = home.map_or_else(|| PathBuf::from(file), |h| h.join(rest));
        return (Style::Home, normalize(&path));
    }
    let path = Path::new(file);
    if path.is_absolute() {
        return (Style::Absolute, normalize(path));
    }
    let base = note.parent().unwrap_or(Path::new("."));
    (Style::Relative, normalize(&base.join(path)))
}

pub(crate) struct FileLink<'a> {
    pub prefixed: bool,
    pub file: &'a str,
    pub suffix: Option<&'a str>,
}

pub(crate) fn file_link(target: &str) -> Option<FileLink<'_>> {
    let (prefixed, rest) = match target.strip_prefix("file:") {
        Some(rest) => (true, rest),
        None => (false, target),
    };
    let (file, suffix) = match rest.split_once("::") {
        Some((file, suffix)) => (file, Some(suffix)),
        None => (rest, None),
    };
    let local = prefixed || (crate::is_note(file) && !file.contains(':'));
    (local && !file.is_empty()).then_some(FileLink {
        prefixed,
        file,
        suffix,
    })
}
