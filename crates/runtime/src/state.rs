//! The per-user state folder: the recent notes and the log of an app started in the background.
use std::path::PathBuf;

/// The recent notes: `$XDG_STATE_HOME/orgarium/recent` on Unix, `%LOCALAPPDATA%\orgarium\recent` on Windows.
pub fn default_recent_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("recent"))
}

/// What the window's frame keeps between launches, in the same folder.
pub fn default_ui_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("ui"))
}

/// The log of an app started in the background, in the same folder.
pub fn default_log_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("log"))
}

fn state_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME")
        && !dir.is_empty()
    {
        return Some(PathBuf::from(dir).join("orgarium"));
    }
    #[cfg(unix)]
    return Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state/orgarium"));
    #[cfg(windows)]
    return Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("orgarium"));
    #[cfg(not(any(unix, windows)))]
    None
}
