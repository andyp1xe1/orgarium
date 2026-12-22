use notebook::Scope;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use testkit::under;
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
            f.path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

type Row<'a> = (
    &'a str,
    &'a [&'a str],
    Option<&'a str>,
    Option<&'a str>,
    (&'a str, bool),
);

#[test]
fn a_note_belongs_to_its_listed_folder_else_to_a_repository_with_none_listed() {
    // The note, the listed roots, the scope's folder (none: loose), `listed_root`, and
    // whether the scope holds a path.
    let cases: [Row; 10] = [
        ("repo/docs/a.org", &[], Some("repo"), None, ("repo", true)),
        (
            "repo/docs/a.org",
            &["repo/docs"],
            Some("repo/docs"),
            Some("repo/docs"),
            ("repo/b.org", false),
        ),
        (
            "repo/b.org",
            &["repo/docs"],
            None,
            None,
            ("repo/c.org", false),
        ),
        (
            "notes/inner/c.org",
            &["notes"],
            Some("notes"),
            Some("notes"),
            ("notes/inner", true),
        ),
        (
            "notes2/d.org",
            &["notes"],
            None,
            None,
            ("notes/d.org", false),
        ),
        (
            "big/notes2/d.org",
            &["big/notes"],
            None,
            None,
            ("big/notes2", false),
        ),
        (
            "big/notes/d.org",
            &["big/notes"],
            Some("big/notes"),
            Some("big/notes"),
            ("big/notes2/d.org", false),
        ),
        (
            "repo/docs/a.org",
            &["repo/docs", "repo"],
            Some("repo"),
            Some("repo"),
            ("repo/docs", true),
        ),
        (
            "repo/docs/a.org",
            &["repo", "repo/docs"],
            Some("repo"),
            Some("repo"),
            ("repo/x/y.org", true),
        ),
        (
            "loose/.scratch.org",
            &[],
            None,
            None,
            ("loose/.scratch.org", true),
        ),
    ];
    let (_dir, root) = tree();
    for repo in ["repo", "notes/inner", "big"] {
        fs::create_dir_all(root.join(repo).join(".git")).unwrap();
    }
    for (note, listed, belongs, outermost, (probe, held)) in cases {
        let file = write(&root, note, "");
        let listed: Vec<_> = listed.iter().map(|l| root.join(l)).collect();
        let want = match belongs {
            Some(folder) => Scope::Folder(root.join(folder)),
            None => Scope::Loose(file.clone()),
        };
        let scope = Scope::for_note(&file, &listed);
        assert_eq!(scope, want, "{note} in {listed:?}");
        let found = notebook::listed_root(&file, &listed);
        assert_eq!(
            found,
            outermost.map(|r| root.join(r)).as_deref(),
            "{note} in {listed:?}"
        );
        if let Some(found) = found {
            assert_eq!(
                scope,
                Scope::Folder(found.to_path_buf()),
                "{note}: the listed root is the scope"
            );
        }
        assert!(scope.holds(&file), "{note}'s scope holds it");
        assert!(
            scope.filter().holds(&file, false),
            "{note}'s filter holds it"
        );
        assert_eq!(
            scope.holds(&root.join(probe)),
            held,
            "{note}'s scope and {probe}"
        );
    }
}

#[test]
fn a_note_outside_any_notebook_is_loose_and_covers_only_itself() {
    let (_dir, root) = tree();
    let note = write(&root, "downloads/n.org", "");
    write(&root, "downloads/other.org", "");
    let scope = Scope::for_note(&note, &[] as &[PathBuf]);
    assert_eq!(scope, Scope::Loose(note.clone()));
    assert_eq!(scope.root(), root.join("downloads"));
    let scan = scope.scan(|| false);
    let paths: Vec<&PathBuf> = scan.notes.iter().map(|n| &n.path).collect();
    assert_eq!(paths, [&note]);
    assert!(scan.filter.covers(&note, false));
    assert!(!scan.filter.covers(&note, true), "it is a file");
    assert!(
        !scan
            .filter
            .covers(&under(&root, "downloads/other.org"), false)
    );
    assert!(!scan.filter.is_rule(&under(&root, "downloads/.gitignore")));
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
    let mut entered = Vec::new();
    repo.walk(|| false, |dir| entered.push(dir.to_path_buf()));
    entered.sort();
    assert_eq!(
        entered,
        [root.clone(), root.join("docs")],
        "the walk enters only the folders it keeps, so only those are watched"
    );
    let docs = Scope::Folder(root.join("docs"));
    assert_eq!(
        found(&docs),
        ["keep.tmp.org", "n.org"],
        "the rules above a listed folder apply"
    );
    let filter = repo.scan(|| false).filter;
    assert!(filter.is_rule(&under(&root, "docs/.gitignore")));
    assert!(!filter.covers(&under(&root, "target/new.org"), false));
    assert!(!filter.covers(&root.join("target"), true));
    assert!(filter.covers(&under(&root, "docs/new.org"), false));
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
    fs::create_dir_all(under(&root, "empty/inner")).unwrap();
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

#[test]
fn the_walk_records_each_note_s_modified_time_as_reading_the_file_finds_it() {
    let (_dir, root) = tree();
    let plain = write(&root, "a.org", "");
    let target = write(&root, ".hidden/target.org", "");
    let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000);
    let file = fs::File::options().write(true).open(&target).unwrap();
    file.set_modified(long_ago).unwrap();
    let link = root.join("link.org");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let want: Vec<PathBuf> = [plain.clone(), link]
        .into_iter()
        .filter(|p| p.exists())
        .collect();
    let read = |p: &PathBuf| notebook::read_text(p).unwrap().1;
    let scan = Scope::Folder(root.clone()).scan(|| false);
    let walked: Vec<_> = scan.notes.iter().map(|n| (&n.path, n.modified)).collect();
    let on_disk: Vec<_> = want.iter().map(|p| (p, read(p))).collect();
    assert_eq!(walked, on_disk);
    let loose = Scope::Loose(plain.clone()).scan(|| false);
    assert_eq!(loose.notes[0].modified, read(&plain));
}

#[test]
fn a_notebook_inside_an_ignored_folder_is_kept_with_its_notes() {
    let (_dir, root) = tree();
    write(&root, ".git/info/exclude", "");
    write(&root, ".gitignore", "build/\n");
    let note = write(&root, "build/docs/a.org", "");
    let docs = under(&root, "build/docs");
    let filter = Scope::Folder(docs.clone()).scan(|| false).filter;
    assert!(filter.covers(&note, false));
    assert!(filter.covers(&docs, true));
    assert!(!filter.covers(&docs, false), "it is a folder");
}
