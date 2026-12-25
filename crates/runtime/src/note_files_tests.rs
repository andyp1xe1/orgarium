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
    fn look(&mut self) -> BTreeSet<PathBuf> {
        let (files, missing) = self.files.look_once(&self.ask);
        self.files = files;
        missing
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
}

type Act = fn(&Setup);
type Case = (&'static str, Act, Became);

#[test]
fn a_look_tells_what_became_of_a_file() {
    let cases: [Case; 9] = [
        (
            "written",
            |s| fs::write(&s.a, "longer").unwrap(),
            Became::Changed,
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
            Became::Changed,
        ),
        (
            "renamed",
            |s| fs::rename(&s.a, s.folder.join("b.org")).unwrap(),
            Became::Gone,
        ),
        (
            "kept as a backup and written again",
            |s| {
                fs::rename(&s.a, s.folder.join("a.org~")).unwrap();
                fs::write(&s.a, "saved").unwrap();
            },
            Became::Changed,
        ),
        (
            "a folder in its place",
            |s| {
                fs::remove_file(&s.a).unwrap();
                fs::create_dir(&s.a).unwrap();
            },
            Became::Gone,
        ),
        (
            "removed, and another made",
            |s| {
                fs::remove_file(&s.a).unwrap();
                fs::write(s.folder.join("new.org"), "one more").unwrap();
            },
            Became::Gone,
        ),
        (
            "a folder further up renamed",
            |s| fs::rename(s.root.join("up"), s.root.join("down")).unwrap(),
            Became::Gone,
        ),
        (
            "a folder further up removed",
            |s| fs::remove_dir_all(s.root.join("up")).unwrap(),
            Became::Gone,
        ),
        (
            "moved to another folder",
            |s| fs::rename(&s.a, s.root.join("a.org")).unwrap(),
            Became::Gone,
        ),
    ];
    for (what, act, became) in cases {
        let mut s = setup();
        act(&s);
        let missing = s.look();
        assert_eq!(missing.contains(&s.a), became == Became::Gone, "{what}");
        assert_eq!(
            s.files.get(&s.a).unwrap().gone,
            became == Became::Gone,
            "{what}"
        );
        if s.a.is_dir() {
            fs::remove_dir(&s.a).unwrap();
        }
        fs::create_dir_all(&s.folder).unwrap();
        fs::write(&s.a, "#+title: back again").unwrap();
        s.look();
        assert_eq!(s.title(&s.a).as_deref(), Some("back again"), "{what}");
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
