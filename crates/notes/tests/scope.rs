use notebook::Scope;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use testkit::{Rng, cases, skipped};

fn tree() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    (dir, root)
}

fn write(root: &Path, rel: &str, text: &str) -> PathBuf {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

fn found(scope: &Scope) -> Vec<String> {
    let root = scope.root();
    scope
        .scan(|| false)
        .notes
        .iter()
        .map(|f| {
            f.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

#[test]
fn a_note_belongs_to_its_listed_folder_else_to_a_repository_with_none_listed() {
    let cases: [(&str, &[&str], Option<&str>); 9] = [
        ("repo/docs/a.org", &[], Some("repo")),
        ("repo/docs/a.org", &["repo/docs"], Some("repo/docs")),
        ("repo/b.org", &["repo/docs"], None),
        ("notes/inner/c.org", &["notes"], Some("notes")),
        ("notes2/d.org", &["notes"], None),
        ("big/notes2/d.org", &["big/notes"], None),
        ("big/notes/d.org", &["big/notes"], Some("big/notes")),
        ("repo/docs/a.org", &["repo/docs", "repo"], Some("repo")),
        ("repo/docs/a.org", &["repo", "repo/docs"], Some("repo")),
    ];
    let (_dir, root) = tree();
    for repo in ["repo", "notes/inner", "big"] {
        fs::create_dir_all(root.join(repo).join(".git")).unwrap();
    }
    for (note, listed, belongs) in cases {
        let file = write(&root, note, "");
        let listed: Vec<_> = listed.iter().map(|l| root.join(l)).collect();
        let want = match belongs {
            Some(folder) => Scope::Folder(root.join(folder)),
            None => Scope::Loose(file.clone()),
        };
        assert_eq!(
            Scope::for_note(&file, &listed),
            want,
            "{note} in {listed:?}"
        );
    }
}

#[test]
fn a_note_outside_any_notebook_is_loose_and_covers_only_itself() {
    let (_dir, root) = tree();
    let note = write(&root, "downloads/n.org", "");
    write(&root, "downloads/other.org", "");
    let scope = Scope::for_note(&note, &[]);
    assert_eq!(scope, Scope::Loose(note.clone()));
    assert_eq!(scope.root(), root.join("downloads"));
    let scan = scope.scan(|| false);
    assert_eq!(scan.notes, std::slice::from_ref(&note));
    assert!(scan.filter.covers(&note, false));
    assert!(!scan.filter.covers(&root.join("downloads/other.org"), false));
    assert!(!scan.filter.is_rule(&root.join("downloads/.gitignore")));
}

#[test]
fn outside_a_repository_ignore_files_are_not_followed() {
    let (_dir, root) = tree();
    write(&root, ".gitignore", "*.org\n");
    write(&root, "a.org", "");
    write(&root, "sub/b.org", "");
    write(&root, ".hidden/c.org", "");
    write(&root, "d.txt", "");
    let scope = Scope::Folder(root.clone());
    assert_eq!(found(&scope), ["a.org", "sub/b.org"]);
    assert!(
        !scope
            .scan(|| false)
            .filter
            .is_rule(&root.join(".gitignore"))
    );
}

#[test]
fn in_a_repository_the_scan_follows_its_ignore_files() {
    let (_dir, root) = tree();
    write(&root, ".git/info/exclude", "excluded.org\n");
    write(&root, ".gitignore", "target/\n*.tmp.org\n");
    write(&root, "docs/.gitignore", "!keep.tmp.org\ndrafts/\n");
    for rel in [
        "a.org",
        "excluded.org",
        "target/built.org",
        "x.tmp.org",
        "docs/keep.tmp.org",
        "docs/other.tmp.org",
        "docs/drafts/d.org",
        "docs/n.org",
    ] {
        write(&root, rel, "");
    }
    let repo = Scope::Folder(root.clone());
    assert_eq!(found(&repo), ["a.org", "docs/keep.tmp.org", "docs/n.org"]);
    let docs = Scope::Folder(root.join("docs"));
    assert_eq!(
        found(&docs),
        ["keep.tmp.org", "n.org"],
        "the rules above a listed folder apply"
    );
    let filter = repo.scan(|| false).filter;
    assert!(filter.is_rule(&root.join("docs/.gitignore")));
    assert!(!filter.covers(&root.join("target/new.org"), false));
    assert!(!filter.covers(&root.join("target"), true));
    assert!(filter.covers(&root.join("docs/new.org"), false));
}

const NAMES: [&str; 6] = ["a", "b", "build", "keep", "zq", "sub"];
const FILES: [&str; 5] = ["n.org", "keep.org", "zq.org", "b.org", "x.txt"];
const RULES: [&str; 14] = [
    "*.org",
    "!keep.org",
    "zq.org",
    "build/",
    "/build",
    "sub/*.org",
    "!sub/",
    "b",
    "**/zq/",
    "keep*",
    "!*.org",
    "a/",
    "/n.org",
    "# a comment",
];

#[test]
fn the_scan_and_the_filter_ignore_what_git_ignores() {
    if Command::new("git").arg("--version").output().is_err() {
        return skipped("the_scan_and_the_filter_ignore_what_git_ignores", "no git");
    }
    for case in 0..cases(20, 600) {
        let mut rng = Rng::new(case as u64);
        let (_dir, root) = tree();
        let git = |args: &[&str]| {
            Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(args)
                .output()
                .unwrap()
        };
        assert!(git(&["init", "-q"]).status.success());
        let mut notes = Vec::new();
        for _ in 0..12 {
            let depth = rng.below(3);
            let mut rel: Vec<&str> = (0..depth).map(|_| rng.pick(&NAMES)).collect();
            rel.push(rng.pick(&FILES));
            let rel = rel.join("/");
            write(&root, &rel, "");
            notes.push(rel);
        }
        for _ in 0..1 + rng.below(3) {
            let dir: Vec<&str> = (0..rng.below(2)).map(|_| rng.pick(&NAMES)).collect();
            let rules: Vec<&str> = (0..1 + rng.below(3)).map(|_| rng.pick(&RULES)).collect();
            let at = if dir.is_empty() {
                ".gitignore".to_owned()
            } else {
                format!("{}/.gitignore", dir.join("/"))
            };
            write(&root, &at, &(rules.join("\n") + "\n"));
        }
        let out = git(&[
            "ls-files",
            "--others",
            "--cached",
            "--exclude-standard",
            "-z",
        ]);
        let listed = String::from_utf8(out.stdout).unwrap();
        let listed = listed.split('\0').filter(|f| !f.is_empty());
        let shown = |f: &&str| !f.split('/').any(|c| c.starts_with('.'));
        let (mut want, mut others): (Vec<String>, Vec<String>) = listed
            .filter(shown)
            .map(str::to_owned)
            .partition(|f| f.ends_with(".org"));
        want.sort();
        others.sort();
        let scope = Scope::Folder(root.clone());
        let mut got = found(&scope);
        got.sort();
        let ignores = describe(&root);
        assert_eq!(got, want, "case {case}\n{ignores}");
        let scan = scope.scan(|| false);
        let rel = |f: &PathBuf| {
            f.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        };
        let mut got: Vec<String> = scan.others.iter().map(rel).collect();
        got.sort();
        assert_eq!(got, others, "case {case}: other files\n{ignores}");
        let filter = scan.filter;
        notes.sort();
        notes.dedup();
        for rel in notes.iter().filter(|n| n.ends_with(".org")) {
            let covered = filter.covers(&root.join(rel), false);
            assert_eq!(covered, want.contains(rel), "case {case}: {rel}\n{ignores}");
        }
    }
}

fn describe(root: &Path) -> String {
    let mut out = String::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() && path.file_name().is_some_and(|n| n != ".git") {
                stack.push(path);
            } else if path.file_name().is_some_and(|n| n == ".gitignore") {
                let rel = path.strip_prefix(root).unwrap().display().to_string();
                out += &format!("{rel}:\n{}", fs::read_to_string(&path).unwrap());
            }
        }
    }
    out
}

#[test]
fn the_scan_lists_every_folder_it_covers_with_notes_or_without_and_its_other_files() {
    let (_dir, root) = tree();
    fs::create_dir_all(root.join(".git")).unwrap();
    write(&root, ".gitignore", "build/\n");
    write(&root, "a/b/n.org", "");
    for other in [
        "a/img.png",
        "a/b/README",
        ".hidden/y.png",
        "build/out/x.png",
    ] {
        write(&root, other, "");
    }
    fs::create_dir_all(root.join("empty/inner")).unwrap();
    let scan = Scope::Folder(root.clone()).scan(|| false);
    let rel = |found: &[PathBuf]| -> Vec<String> {
        let rel = |f: &PathBuf| {
            f.strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        };
        found.iter().map(rel).collect()
    };
    assert_eq!(rel(&scan.folders), ["a", "a/b", "empty", "empty/inner"]);
    assert_eq!(rel(&scan.others), ["a/b/README", "a/img.png"]);
}
