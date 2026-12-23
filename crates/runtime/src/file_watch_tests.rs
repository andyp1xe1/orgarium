use super::*;
use std::fs;

fn event(kind: EventKind, paths: &[&Path], tracker: Option<usize>) -> Told {
    let mut event = Event::new(kind);
    for path in paths {
        event = event.add_path(path.to_path_buf());
    }
    if let Some(tracker) = tracker {
        event = event.set_tracker(tracker);
    }
    Told::Heard(Ok(event))
}

fn name(mode: RenameMode) -> EventKind {
    EventKind::Modify(ModifyKind::Name(mode))
}

type Rename = (&'static str, &'static str, bool);
type Case = (
    &'static str,
    &'static [Rename],
    &'static [&'static str],
    Option<&'static str>,
);

#[test]
fn a_rename_is_followed_only_to_a_note_and_only_when_the_old_name_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    let cases: [Case; 6] = [
        (
            "renamed",
            &[("a.org", "b.org", true)],
            &["b.org"],
            Some("b.org"),
        ),
        (
            "renamed twice",
            &[("a.org", "b.org", true), ("b.org", "c.org", true)],
            &["c.org"],
            Some("c.org"),
        ),
        ("a backup", &[("a.org", "a.org~", true)], &["a.org~"], None),
        (
            "out, and another in",
            &[("a.org", "x.org", false)],
            &["x.org"],
            None,
        ),
        (
            "renamed, then deleted",
            &[("a.org", "b.org", true)],
            &[],
            None,
        ),
        (
            "another note",
            &[("z.org", "b.org", true)],
            &["b.org"],
            None,
        ),
    ];
    for (what, renames, there, to) in cases {
        for name in there {
            fs::write(at(name), "").unwrap();
        }
        let mut files = Files::new(async_channel::unbounded().0);
        files.hear(Told::Want([at("a.org")].into()));
        for (i, (from, to, paired)) in renames.iter().enumerate() {
            let left = Some(2 * i);
            let came = if *paired { left } else { Some(2 * i + 1) };
            files.hear(event(name(RenameMode::From), &[&at(from)], left));
            files.hear(event(name(RenameMode::To), &[&at(to)], came));
        }
        let from = at("a.org");
        let news = match to {
            Some(to) => FileNews::Moved { from, to: at(to) },
            None => FileNews::Gone(from),
        };
        assert_eq!(files.news(), [news], "{what}");
        fs::write(at("a.org"), "").unwrap();
        files.hear(event(name(RenameMode::From), &[&at("a.org")], None));
        let [FileNews::There { modified, .. }] = &files.news()[..] else {
            panic!("{what}: a note written again stays");
        };
        assert!(modified.is_some());
        fs::remove_file(at("a.org")).unwrap();
        for name in there {
            fs::remove_file(at(name)).unwrap();
        }
    }
}

#[test]
fn the_real_watcher_tells_of_a_wanted_file_changed_renamed_removed_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = crate::canonicalize(dir.path()).unwrap();
    let folder = root.join("in").join("deep");
    fs::create_dir_all(&folder).unwrap();
    let (a, b) = (folder.join("a.org"), folder.join("b.org"));
    fs::write(&a, "one").unwrap();
    let (tell, told) = async_channel::unbounded();
    let mut files = Files::new(tell);
    let round = |files: &mut Files| {
        let until = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            std::thread::sleep(WATCH_DEBOUNCE);
            files.hear_all(&told);
            if LOOKS {
                files.hear(Told::Look);
            }
            if files.due() {
                files.follow_folders();
                let news = files.news();
                if !news.is_empty() {
                    return news;
                }
            }
            assert!(std::time::Instant::now() < until, "nothing was heard");
        }
    };
    let there = |news: Vec<FileNews>, at: &Path| {
        assert!(
            matches!(&news[..], [FileNews::There { path, .. }] if path == at),
            "{news:?}"
        );
    };
    files.hear(Told::Want([a.clone()].into()));
    there(round(&mut files), &a);
    fs::write(folder.join("other.org"), "").unwrap();
    fs::write(&a, "two").unwrap();
    there(round(&mut files), &a);
    std::thread::sleep(WATCH_DEBOUNCE);
    files.hear_all(&told);
    files.news();
    {
        fs::rename(&a, &b).unwrap();
        let (from, to) = (a.clone(), b.clone());
        assert_eq!(round(&mut files), [FileNews::Moved { from, to }]);
        fs::rename(&b, &a).unwrap();
        there(round(&mut files), &a);
    }
    let (inner, outer) = (root.join("in").join("other"), root.join("out"));
    fs::rename(root.join("in"), &outer).expect("a folder above a watched one can be renamed");
    fs::rename(&outer, root.join("in")).unwrap();
    std::thread::sleep(WATCH_DEBOUNCE);
    files.hear_all(&told);
    files.follow_folders();
    files.news();
    fs::rename(&folder, &inner).expect("a watched folder can be renamed");
    let (from, to) = (a.clone(), inner.join("a.org"));
    let moved = match cfg!(target_os = "linux") {
        true => FileNews::Moved { from, to },
        false => FileNews::Gone(from),
    };
    assert_eq!(round(&mut files), [moved]);
    fs::rename(&inner, &folder).unwrap();
    there(round(&mut files), &a);
    fs::remove_file(&a).unwrap();
    assert_eq!(round(&mut files), [FileNews::Gone(a.clone())]);
    fs::remove_dir_all(root.join("in")).unwrap();
    std::thread::sleep(WATCH_DEBOUNCE);
    files.hear_all(&told);
    files.follow_folders();
    assert_eq!(files.news(), [], "a note is told gone once");
    fs::create_dir_all(&folder).unwrap();
    fs::write(&a, "back").unwrap();
    there(round(&mut files), &a);
}
