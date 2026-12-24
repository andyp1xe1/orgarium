use super::*;
use std::fs;

struct Setup {
    root: PathBuf,
    folder: PathBuf,
    a: PathBuf,
    files: Files,
    _dir: tempfile::TempDir,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::canonicalize(dir.path()).unwrap();
    let folder = root.join("up").join("in");
    fs::create_dir_all(&folder).unwrap();
    let a = folder.join("a.org");
    fs::write(&a, "one").unwrap();
    fs::write(folder.join("other.org"), "other").unwrap();
    let mut files = Files {
        wanted: [a.clone()].into(),
        ..Files::default()
    };
    let modified = crate::modified(&a);
    let path = a.clone();
    assert_eq!(files.news(), [FileNews::There { path, modified }]);
    assert_eq!(files.news(), [], "nothing changed");
    Setup {
        root,
        folder,
        a,
        files,
        _dir: dir,
    }
}

type Act = fn(&Setup);
type Case = (&'static str, Act, fn(&Setup) -> Vec<FileNews>);

#[test]
fn a_look_tells_what_became_of_a_file() {
    let cases: [Case; 14] = [
        (
            "written",
            |s| fs::write(&s.a, "longer").unwrap(),
            |s| vec![FileNews::Changed(s.a.clone())],
        ),
        (
            "replaced by a file with the same date",
            |s| {
                let at = crate::modified(&s.a).unwrap();
                let new = s.folder.join("new.tmp");
                fs::write(&new, "replaced").unwrap();
                let file = fs::File::options().write(true).open(&new).unwrap();
                file.set_modified(at).unwrap();
                drop(file);
                fs::rename(&new, &s.a).unwrap();
            },
            |s| vec![FileNews::Changed(s.a.clone())],
        ),
        (
            "renamed",
            |s| fs::rename(&s.a, s.folder.join("b.org")).unwrap(),
            |s| to(s, s.folder.join("b.org")),
        ),
        (
            "kept as a backup, not written again",
            |s| fs::rename(&s.a, s.folder.join("a.org~")).unwrap(),
            |s| vec![FileNews::Gone(s.a.clone())],
        ),
        (
            "kept as a backup and written again",
            |s| {
                fs::rename(&s.a, s.folder.join("a.org~")).unwrap();
                fs::write(&s.a, "saved").unwrap();
            },
            |s| vec![FileNews::Changed(s.a.clone())],
        ),
        (
            "hidden",
            |s| fs::rename(&s.a, s.folder.join(".a.org")).unwrap(),
            |s| vec![FileNews::Gone(s.a.clone())],
        ),
        (
            "moved away, with a link left to it",
            |s| {
                let to = s.root.join("a.org");
                fs::rename(&s.a, &to).unwrap();
                #[cfg(unix)]
                std::os::unix::fs::symlink(&to, s.folder.join("link.org")).unwrap();
            },
            |s| vec![FileNews::Gone(s.a.clone())],
        ),
        (
            "a folder in its place",
            |s| {
                fs::remove_file(&s.a).unwrap();
                fs::create_dir(&s.a).unwrap();
            },
            |s| vec![FileNews::Gone(s.a.clone())],
        ),
        (
            "removed, and another made",
            |s| {
                fs::remove_file(&s.a).unwrap();
                fs::write(s.folder.join("new.org"), "one more").unwrap();
            },
            |s| vec![FileNews::Gone(s.a.clone())],
        ),
        (
            "its folder renamed",
            |s| fs::rename(&s.folder, s.root.join("up").join("out")).unwrap(),
            |s| to(s, s.root.join("up").join("out").join("a.org")),
        ),
        (
            "a folder further up renamed",
            |s| fs::rename(s.root.join("up"), s.root.join("down")).unwrap(),
            |s| to(s, s.root.join("down").join("in").join("a.org")),
        ),
        (
            "both renamed",
            |s| {
                fs::rename(&s.a, s.folder.join("b.org")).unwrap();
                fs::rename(s.root.join("up"), s.root.join("down")).unwrap();
            },
            |s| to(s, s.root.join("down").join("in").join("b.org")),
        ),
        (
            "a folder further up removed",
            |s| fs::remove_dir_all(s.root.join("up")).unwrap(),
            |s| vec![FileNews::Gone(s.a.clone())],
        ),
        (
            "moved to another folder",
            |s| fs::rename(&s.a, s.root.join("a.org")).unwrap(),
            |s| vec![FileNews::Gone(s.a.clone())],
        ),
    ];
    for (what, act, news) in cases {
        let mut s = setup();
        act(&s);
        let first = s.files.news();
        assert_eq!(
            first.is_empty(),
            !s.files.missing.is_empty(),
            "{what}: one lost waits"
        );
        if !first.is_empty() {
            assert_eq!(first, news(&s), "{what}");
            continue;
        }
        assert_eq!(s.files.news(), news(&s), "{what}");
        if s.a.is_dir() {
            fs::remove_dir(&s.a).unwrap();
        }
        fs::create_dir_all(&s.folder).unwrap();
        fs::write(&s.a, "back").unwrap();
        let back = s.files.news();
        let there = matches!(&back[..], [FileNews::There { path, .. }] if *path == s.a);
        assert!(there, "{what}, then written again: {back:?}");
    }
}

fn to(s: &Setup, to: PathBuf) -> Vec<FileNews> {
    let from = s.a.clone();
    vec![FileNews::Moved { from, to }]
}

#[test]
fn each_lost_file_waits_for_itself() {
    let mut s = setup();
    let b = s.folder.join("other.org");
    s.files.wanted.insert(b.clone());
    s.files.news();
    fs::remove_file(&s.a).unwrap();
    assert_eq!(s.files.news(), []);
    fs::remove_file(&b).unwrap();
    assert_eq!(s.files.news(), [FileNews::Gone(s.a.clone())]);
    fs::write(&b, "saved").unwrap();
    assert_eq!(s.files.news(), [FileNews::Changed(b)]);
    assert!(s.files.missing.is_empty());
}

#[test]
fn a_file_dropped_and_wanted_again_is_told_again() {
    let mut s = setup();
    fs::remove_file(&s.a).unwrap();
    s.files.news();
    assert_eq!(s.files.news(), [FileNews::Gone(s.a.clone())]);
    s.files.hear(Ask::Want(BTreeSet::new()));
    s.files.hear(Ask::Want([s.a.clone()].into()));
    assert_eq!(s.files.news(), [FileNews::Gone(s.a.clone())]);
}

#[cfg(unix)]
#[test]
fn files_that_take_each_other_s_names_all_follow() {
    let mut s = setup();
    let [b, c] = ["other.org", "c.org"].map(|n| s.folder.join(n));
    s.files.wanted.insert(b.clone());
    s.files.news();
    let moved = |from: &PathBuf, to: &PathBuf| FileNews::Moved {
        from: from.clone(),
        to: to.clone(),
    };
    fs::rename(&s.a, &c).unwrap();
    fs::rename(&b, &s.a).unwrap();
    assert_eq!(s.files.news(), [moved(&s.a, &c)]);
    assert_eq!(s.files.news(), [moved(&b, &s.a)]);
    let mut s = setup();
    let [b, c] = ["other.org", "c.org"].map(|n| s.folder.join(n));
    s.files.wanted.insert(b.clone());
    s.files.news();
    fs::rename(&s.a, &c).unwrap();
    fs::rename(&b, &s.a).unwrap();
    fs::rename(&c, &b).unwrap();
    assert_eq!(s.files.news(), [moved(&s.a, &b), moved(&b, &s.a)]);
}
