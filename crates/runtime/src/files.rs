use crate::io::{compare_and_write, hash_bytes, rename_with_retry};
use crate::path::CanonicalPath;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub fn rename_no_overwrite(from: &Path, to: &Path) -> io::Result<()> {
    check_free(from, to)?;
    rename_with_retry(from, to)
}

pub fn move_free(from: &Path, dir: &Path) -> io::Result<PathBuf> {
    let (stem, ext) = crate::copy::stem_and_ext(from);
    let (to, ()) = first_free(dir, &stem, &ext, |path, _| rename_no_overwrite(from, path))?;
    Ok(to)
}

pub fn check_free(from: &Path, to: &Path) -> io::Result<()> {
    require_free(Some(from), to)
}

pub(crate) fn require_free(from: Option<&Path>, to: &Path) -> io::Result<()> {
    if clash_on_disk(from, to).is_some() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            notebook::taken(to),
        ));
    }
    Ok(())
}

pub fn clash_on_disk(from: Option<&Path>, to: &Path) -> Option<PathBuf> {
    let matches = dir_matches(to);
    let from = from.filter(|f| notebook::same_name(f, to));
    let from_exists = from.is_some_and(|f| fs::symlink_metadata(f).is_ok());
    let to_exists = fs::symlink_metadata(to).is_ok();
    let same_entry = from.is_some_and(|f| matches.is_none() && to_exists && same_disk_entry(f, to));
    resolve_clash(from, from_exists, to, to_exists, same_entry, matches)
}

fn dir_matches(to: &Path) -> Option<Vec<PathBuf>> {
    let target = to.file_name()?;
    let dir = match to.parent()? {
        d if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let entries = fs::read_dir(dir).ok()?;
    let wanted = dir.join(target);
    Some(
        entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| notebook::same_name(p, &wanted))
            .collect(),
    )
}

fn same_disk_entry(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let (Ok(ma), Ok(mb)) = (fs::symlink_metadata(a), fs::symlink_metadata(b)) else {
            return false;
        };
        ma.dev() == mb.dev() && ma.ino() == mb.ino()
    }
    #[cfg(not(unix))]
    {
        matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(ca), Ok(cb)) if ca == cb)
    }
}

fn resolve_clash(
    self_from: Option<&Path>,
    from_exists: bool,
    to: &Path,
    to_exists: bool,
    same_entry: bool,
    matches: Option<Vec<PathBuf>>,
) -> Option<PathBuf> {
    if let Some(from) = self_from {
        let Some(matches) = matches else {
            return (to_exists && !same_entry).then(|| to.to_path_buf());
        };
        if from_exists && matches.len() <= 1 {
            return None;
        }
        return matches
            .iter()
            .find(|p| p.as_path() == to && p.file_name() != from.file_name())
            .cloned()
            .or_else(|| {
                matches
                    .into_iter()
                    .find(|p| p.file_name() != from.file_name())
            });
    }
    let matches = matches.unwrap_or_default();
    matches
        .iter()
        .find(|p| p.as_path() == to)
        .cloned()
        .or_else(|| matches.into_iter().next())
        .or_else(|| to_exists.then(|| to.to_path_buf()))
}

pub fn create_named_note(dir: &Path, raw: &str) -> Result<(PathBuf, String), String> {
    let path = notebook::renamed_path(&dir.join("_"), raw, true)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    require_free(None, &path).map_err(|e| e.to_string())?;
    let title = notebook::stem(&path);
    let content = notebook::new_note_content(&title);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => notebook::taken(&path),
            _ => e.to_string(),
        })?;
    file.write_all(content.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| e.to_string())?;
    Ok((path, content))
}

pub fn create_untitled_note(dir: &Path) -> io::Result<(PathBuf, String)> {
    first_free(dir, "Untitled", ".org", |path, stem| {
        let content = notebook::new_note_content(stem);
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        Ok(content)
    })
}

pub fn create_folder(dir: &Path) -> io::Result<PathBuf> {
    let (path, ()) = first_free(dir, "Untitled folder", "", |path, _| fs::create_dir(path))?;
    Ok(path)
}

pub fn remove_empty_folder(path: &Path) -> io::Result<()> {
    fs::remove_dir(path)
}

pub fn create_empty_note(path: &Path) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        other => other.map(drop),
    }
}

pub(crate) fn first_free<T>(
    dir: &Path,
    stem: &str,
    ext: &str,
    mut create: impl FnMut(&Path, &str) -> io::Result<T>,
) -> io::Result<(PathBuf, T)> {
    for n in 1.. {
        let label = match n {
            1 => stem.to_owned(),
            n => format!("{stem} {n}"),
        };
        let path = dir.join(format!("{label}{ext}"));
        if require_free(None, &path).is_err() {
            continue;
        }
        match create(&path, &label) {
            Ok(made) => return Ok((path, made)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!("a free name comes before the numbers run out")
}

pub fn to_trash(path: &Path, bin: Option<&Path>) -> Result<(), String> {
    match bin {
        Some(bin) => fs::rename(path, bin.join(name(path))).map_err(|e| e.to_string()),
        None => trash::delete(path).map_err(|e| e.to_string()),
    }
}

pub fn rewrite_closed_title(path: &Path, new_title: &str) -> io::Result<Option<String>> {
    let src = fs::read_to_string(path)?;
    let edits = notebook::set_title_edits(&src, new_title);
    if edits.is_empty() {
        return Ok(None);
    }
    let hash = hash_bytes(src.as_bytes());
    let updated = notebook::apply_edits(&src, &edits);
    let canon = CanonicalPath::resolve(path)?;
    match compare_and_write(&canon, Some(hash), &updated)? {
        Ok(_) => Ok(Some(updated)),
        Err(_) => Err(io::Error::other("file changed on disk while renaming")),
    }
}

pub fn rewrite_closed_links(
    notes: Vec<(PathBuf, PathBuf)>,
    from: &Path,
    to: &Path,
    home: Option<&Path>,
) -> Vec<(PathBuf, String)> {
    let mut rewritten = Vec::new();
    for (old_path, new_path) in notes {
        let Ok(src) = fs::read_to_string(&new_path) else {
            continue;
        };
        let edits = notebook::rewrite_links_edits(&src, &old_path, from, to, home);
        if edits.is_empty() {
            continue;
        }
        let hash = hash_bytes(src.as_bytes());
        let updated = notebook::apply_edits(&src, &edits);
        let canon = CanonicalPath::from_resolved(new_path.clone());
        if matches!(compare_and_write(&canon, Some(hash), &updated), Ok(Ok(_))) {
            rewritten.push((new_path, updated));
        }
    }
    rewritten
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::resolve_clash;
    use std::path::{Path, PathBuf};

    #[test]
    fn self_case_allows_one_matching_entry_even_with_stale_case_and_refuses_two() {
        let dir = Path::new("/n");
        let stale = dir.join("note.org");
        let on_disk = dir.join("Note.org");
        let target = dir.join("NOTE.org");
        assert_eq!(
            resolve_clash(
                Some(&stale),
                true,
                &target,
                false,
                false,
                Some(vec![on_disk.clone()]),
            ),
            None,
        );
        assert_eq!(
            resolve_clash(
                Some(&stale),
                true,
                &target,
                false,
                false,
                Some(vec![stale.clone(), on_disk.clone()]),
            ),
            Some(on_disk.clone()),
        );
        assert_eq!(
            resolve_clash(
                Some(&stale),
                false,
                &target,
                false,
                false,
                Some(vec![on_disk.clone()]),
            ),
            Some(on_disk),
        );
        assert_eq!(
            resolve_clash(Some(&stale), true, &target, true, false, None),
            Some(target.clone()),
        );
        assert_eq!(
            resolve_clash(Some(&stale), true, &target, true, true, None),
            None,
        );
        assert_eq!(
            resolve_clash(Some(&stale), true, &target, false, false, None),
            None,
        );
        assert_eq!(
            resolve_clash(
                None,
                false,
                &dir.join("Foo.org"),
                false,
                false,
                Some(vec![PathBuf::from("/n/foo.org")]),
            ),
            Some(PathBuf::from("/n/foo.org")),
        );
    }
}
