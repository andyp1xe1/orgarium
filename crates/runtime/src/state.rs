//! The state folder: where the app keeps what it remembers between runs, and its log.
use std::path::PathBuf;

/// Default per-user log file of an app started in the background (`$XDG_STATE_HOME/orgarium/log` on Unix).
pub fn default_log_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("log"))
}

/// `$XDG_STATE_HOME/orgarium`, else `~/.local/state/orgarium`, on Unix; `%LOCALAPPDATA%\orgarium` on Windows.
pub(crate) fn state_dir() -> Option<PathBuf> {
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
