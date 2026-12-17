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
    if taken_on_disk(Some(from), to) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            notebook::taken(to),
        ));
    }
    Ok(())
}

fn taken_on_disk(from: Option<&Path>, to: &Path) -> bool {
    let self_case = from.is_some_and(|f| notebook::same_name(f, to));
    if !self_case && fs::symlink_metadata(to).is_ok() {
        return true;
    }
    let Some(target) = to.file_name() else {
        return false;
    };
    let dir = match to.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        Some(_) => Path::new("."),
        None => return false,
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let own = self_case.then(|| from.and_then(Path::file_name)).flatten();
    let wanted = dir.join(target);
    entries.flatten().any(|e| {
        let name = e.file_name();
        own != Some(name.as_os_str()) && notebook::same_name(&e.path(), &wanted)
    })
}

pub fn create_named_note(dir: &Path, raw: &str) -> Result<(PathBuf, String), String> {
    let path = notebook::renamed_path(&dir.join("_"), raw, true)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if taken_on_disk(None, &path) {
        return Err(notebook::taken(&path));
    }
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
