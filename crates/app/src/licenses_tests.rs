use std::path::{Path, PathBuf};
use testkit::under;

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "target" && !name.starts_with('.') {
                files(&path, out);
            }
        } else if name.contains("LICENSE") || name == "NOTICE" {
            out.push(path);
        }
    }
}

#[test]
fn every_license_and_notice_in_the_sources_ships_in_full() {
    let root = under(Path::new(env!("CARGO_MANIFEST_DIR")), "../..");
    let mut found = Vec::new();
    files(&root, &mut found);
    assert!(found.len() >= 8, "found the license files: {found:?}");
    let text = super::text();
    for file in found {
        let body = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.contains(body.trim()),
            "{} is not in `orgarium --licenses`",
            file.display()
        );
    }
}
