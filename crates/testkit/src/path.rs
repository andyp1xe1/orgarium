use std::path::{Path, PathBuf};

/// `root` joined with each non-empty `/`-separated part of `rel`.
pub fn under(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .filter(|part| !part.is_empty())
        .fold(root.to_path_buf(), |p, part| p.join(part))
}
