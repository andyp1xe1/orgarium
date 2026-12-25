use chrono::{DateTime, Local};
use notebook::Scope;
use std::collections::HashMap;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::time::SystemTime;

pub(super) fn folder(dir: &Path, home: Option<&Path>) -> String {
    let shown = notebook::tilde(dir, home, MAIN_SEPARATOR);
    shown.unwrap_or_else(|| dir.to_string_lossy().into_owned())
}

pub(super) fn notebook(
    root: &Path,
    names: &HashMap<PathBuf, String>,
    home: Option<&Path>,
) -> String {
    if let Some(name) = names.get(root) {
        return name.clone();
    }
    if home == Some(root) {
        return "Home".to_owned();
    }
    let name = root.file_name().map(|n| n.to_string_lossy().into_owned());
    name.unwrap_or_else(|| folder(root, home))
}

pub(super) fn place(
    scope: &Scope,
    names: &HashMap<PathBuf, String>,
    home: Option<&Path>,
) -> String {
    match scope {
        Scope::Folder(root) => notebook(root, names, home),
        Scope::Loose(_) => folder(scope.root(), home),
    }
}

pub(super) fn modified(time: SystemTime, now: DateTime<Local>) -> String {
    let at: DateTime<Local> = time.into();
    let (day, today) = (at.date_naive(), now.date_naive());
    if day >= today {
        at.format("%H:%M").to_string()
    } else if today.pred_opt() == Some(day) {
        "Yesterday".to_owned()
    } else if at.format("%Y").to_string() == now.format("%Y").to_string() {
        at.format("%-d %b").to_string()
    } else {
        at.format("%-d %b %Y").to_string()
    }
}

pub(super) fn open_error(path: &Path, e: &std::io::Error) -> String {
    let name = path
        .file_stem()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    match e.kind() {
        std::io::ErrorKind::NotFound => format!("\u{201c}{name}\u{201d} was moved or deleted."),
        _ => format!("\u{201c}{name}\u{201d} would not open: {e}"),
    }
}
