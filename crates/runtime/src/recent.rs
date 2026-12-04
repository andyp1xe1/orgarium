//! The notes opened lately, newest first, for the launch screen: one encoded path a line in the state folder.
use crate::io::atomic_write;
use crate::path::{decode_path, encode_path};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::{fs, io};

/// How many notes the list keeps.
pub const RECENT_LIMIT: usize = 20;

/// One read-and-write at a time, so two windows opening notes at once both get listed.
static EDIT: Mutex<()> = Mutex::new(());

/// The user's list: `$XDG_STATE_HOME/orgarium/recent` on Unix, `%LOCALAPPDATA%\orgarium\recent` on Windows.
pub fn default_recent_path() -> Option<PathBuf> {
    crate::session::state_dir().map(|d| d.join("recent"))
}

/// Read the list in `file`, newest first. A missing file is an empty list; a line that does not decode, or
/// repeats one above it, is skipped.
pub fn load_recent(file: &Path) -> io::Result<Vec<PathBuf>> {
    let raw = match fs::read_to_string(file) {
        Ok(raw) => raw,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out: Vec<PathBuf> = Vec::new();
    for path in raw.lines().filter_map(decode_path) {
        if !out.contains(&path) {
            out.push(path);
        }
    }
    Ok(out)
}

/// Put `note` first in the list in `file`, dropping its older place and what falls past [`RECENT_LIMIT`].
pub fn record_recent(file: &Path, note: &Path) -> io::Result<()> {
    let _one = EDIT.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = load_recent(file)?;
    list.retain(|p| p != note);
    list.insert(0, note.to_path_buf());
    list.truncate(RECENT_LIMIT);
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let text: String = list.iter().map(|p| encode_path(p) + "\n").collect();
    atomic_write(file, text.as_bytes())
}
