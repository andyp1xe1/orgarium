use crate::skipped;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// `dir` made read-only until the guard drops, even in a panic.
pub struct ReadOnly(PathBuf);

/// Makes `dir` read-only, or reports `what` as skipped and gives `None`
/// where this user writes through a read-only folder.
pub fn read_only(dir: &Path, what: &str) -> Option<ReadOnly> {
    let guard = ReadOnly(dir.to_path_buf());
    set(dir, 0o555).expect("make the folder read-only");
    let probe = dir.join("probe");
    if fs::write(&probe, "").is_ok() {
        fs::remove_file(&probe).expect("remove the probe");
        skipped(what, "this user writes through a read-only folder");
        return None;
    }
    Some(guard)
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        let _ = set(&self.0, 0o755);
    }
}

fn set(dir: &Path, mode: u32) -> std::io::Result<()> {
    fs::set_permissions(dir, fs::Permissions::from_mode(mode))
}
