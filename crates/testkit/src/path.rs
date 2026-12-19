use std::path::{Path, PathBuf};

/// `root` joined with each non-empty `/`-separated part of `rel`.
pub fn under(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .filter(|part| !part.is_empty())
        .fold(root.to_path_buf(), |p, part| p.join(part))
}

/// `root` joined with `rel` as it stands, keeping its `/` as a user or a
/// config writes it, for tests of separator handling.
pub fn as_written(root: &Path, rel: &str) -> PathBuf {
    root.join(rel)
}
