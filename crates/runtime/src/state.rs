use std::path::PathBuf;

/// `$XDG_STATE_HOME` on Unix, `%LOCALAPPDATA%` on Windows.
pub fn default_recent_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("recent"))
}

pub fn default_ui_path() -> Option<PathBuf> {
    state_dir().map(|d| d.join("ui"))
}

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
    return Some(
        notebook::home_dir()?
            .join(".local")
            .join("state")
            .join("orgarium"),
    );
    #[cfg(windows)]
    return Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("orgarium"));
    #[cfg(not(any(unix, windows)))]
    None
}
