use super::*;
use std::fs;

struct Setup {
    root: PathBuf,
    folder: PathBuf,
    a: PathBuf,
    ask: Ask,
    files: NoteFiles,
    _dir: tempfile::TempDir,
}

impl Setup {
    fn look(&mut self) -> (Looked, BTreeSet<PathBuf>) {
        let (looked, missing) = self.files.look_once(&self.ask);
        self.files = looked.files.clone();
        let to = |p: &PathBuf| looked.moved.get(p).cloned().unwrap_or_else(|| p.clone());
        self.ask.wanted = self.ask.wanted.iter().map(to).collect();
        (looked, missing)
    }

    fn title(&self, path: &Path) -> Option<String> {
        Some(self.files.get(path)?.note.as_ref()?.title.clone())
    }
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::canonicalize(dir.path()).unwrap();
    let folder = root.join("up").join("in");
    fs::create_dir_all(&folder).unwrap();
    let a = folder.join("a.org");
    fs::write(&a, "#+title: one").unwrap();
    fs::write(folder.join("other.org"), "#+title: other").unwrap();
    let mut s = Setup {
        root,
        folder,
        ask: Ask {
            wanted: [a.clone()].into(),
            covered: BTreeSet::new(),
            roots: Vec::new(),
        },
        a,
        files: NoteFiles::default(),
        _dir: dir,
    };
    s.look();
    assert_eq!(s.title(&s.a).as_deref(), Some("one"));
    s
}

#[derive(Debug, PartialEq)]
enum Became {
    Changed,
    Gone,
    Moved(PathBuf),
}

type Act = fn(&Setup);
type Case = (&'static str, Act, fn(&Setup) -> Became);

#[test]
fn a_look_tells_what_became_of_a_file() {
    let cases: [Case; 14] = [
        (
            "written",
            |s| fs::write(&s.a, "longer").unwrap(),
            |_| Became::Changed,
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
            |_| Became::Changed,
        ),
        (
            "renamed",
            |s| fs::rename(&s.a, s.folder.join("b.org")).unwrap(),
            |s| Became::Moved(s.folder.join("b.org")),
        ),
        (
            "kept as a backup, not written again",
            |s| fs::rename(&s.a, s.folder.join("a.org~")).unwrap(),
            |_| Became::Gone,
        ),
        (
            "kept as a backup and written again",
            |s| {
                fs::rename(&s.a, s.folder.join("a.org~")).unwrap();
                fs::write(&s.a, "saved").unwrap();
            },
            |_| Became::Changed,
        ),
        (
            "hidden",
            |s| fs::rename(&s.a, s.folder.join(".a.org")).unwrap(),
            |_| Became::Gone,
        ),
        (
            "moved away, with a link left to it",
            |s| {
                let to = s.root.join("a.org");
                fs::rename(&s.a, &to).unwrap();
                #[cfg(unix)]
                std::os::unix::fs::symlink(&to, s.folder.join("link.org")).unwrap();
            },
            |_| Became::Gone,
        ),
        (
            "a folder in its place",
            |s| {
                fs::remove_file(&s.a).unwrap();
                fs::create_dir(&s.a).unwrap();
            },
            |_| Became::Gone,
        ),
        (
            "removed, and another made",
            |s| {
                fs::remove_file(&s.a).unwrap();
                fs::write(s.folder.join("new.org"), "one more").unwrap();
            },
            |_| Became::Gone,
        ),
        (
            "its folder renamed",
            |s| fs::rename(&s.folder, s.root.join("up").join("out")).unwrap(),
            |s| Became::Moved(s.root.join("up").join("out").join("a.org")),
        ),
        (
            "a folder further up renamed",
            |s| fs::rename(s.root.join("up"), s.root.join("down")).unwrap(),
            |s| Became::Moved(s.root.join("down").join("in").join("a.org")),
        ),
        (
            "both renamed",
            |s| {
                fs::rename(&s.a, s.folder.join("b.org")).unwrap();
                fs::rename(s.root.join("up"), s.root.join("down")).unwrap();
            },
            |s| Became::Moved(s.root.join("down").join("in").join("b.org")),
        ),
        (
            "a folder further up removed",
            |s| fs::remove_dir_all(s.root.join("up")).unwrap(),
            |_| Became::Gone,
        ),
        (
            "moved to another folder",
            |s| fs::rename(&s.a, s.root.join("a.org")).unwrap(),
            |_| Became::Gone,
        ),
    ];
    for (what, act, became) in cases {
        let mut s = setup();
        act(&s);
        let (became, was) = (became(&s), s.a.clone());
        let (looked, missing) = s.look();
        assert_eq!(missing.contains(&was), became != Became::Changed, "{what}");
        let now = match looked.moved.get(&was) {
            Some(to) => Became::Moved(to.clone()),
            None if looked.files.get(&was).unwrap().gone => Became::Gone,
            None => Became::Changed,
        };
        assert_eq!(now, became, "{what}");
        if let Became::Moved(to) = &became {
            assert_eq!(s.title(to).as_deref(), Some("one"), "{what}");
            continue;
        }
        if s.a.is_dir() {
            fs::remove_dir(&s.a).unwrap();
        }
        fs::create_dir_all(&s.folder).unwrap();
        fs::write(&s.a, "#+title: back again").unwrap();
        s.look();
        assert_eq!(s.title(&was).as_deref(), Some("back again"), "{what}");
    }
}

#[cfg(unix)]
#[test]
fn files_that_take_each_other_s_names_all_follow() {
    for swap in [false, true] {
        let mut s = setup();
        let [b, c] = ["other.org", "c.org"].map(|n| s.folder.join(n));
        s.ask.wanted.insert(b.clone());
        s.look();
        fs::rename(&s.a, &c).unwrap();
        fs::rename(&b, &s.a).unwrap();
        let mut end = &c;
        if swap {
            fs::rename(&c, &b).unwrap();
            end = &b;
        }
        let moved = s.look().0.moved;
        let all = BTreeMap::from([(s.a.clone(), end.clone()), (b.clone(), s.a.clone())]);
        assert_eq!(moved, all);
        assert_eq!(s.title(&s.a).as_deref(), Some("other"));
        assert_eq!(s.title(end).as_deref(), Some("one"));
    }
}

#[test]
fn a_covered_file_is_not_read_until_it_is_uncovered() {
    let mut s = setup();
    let b = s.folder.join("other.org");
    s.ask.wanted.insert(b.clone());
    s.ask.covered.insert(b.clone());
    s.look();
    assert!(!s.files.get(&b).unwrap().read);
    s.ask.covered.clear();
    s.look();
    assert_eq!(s.title(&b).as_deref(), Some("other"));
}

#[cfg(unix)]
#[test]
fn a_file_that_is_no_regular_one_is_never_read() {
    let mut s = setup();
    let device = PathBuf::from("/dev/zero");
    s.ask.wanted.insert(device.clone());
    s.look();
    let detail = s.files.get(&device).unwrap();
    assert!(detail.read && !detail.gone && detail.note.is_none());
}
