use std::path::{Path, PathBuf};

/// `root` joined with each `/`-separated part of `rel`.
pub fn under(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(root.to_path_buf(), |p, part| p.join(part))
}
