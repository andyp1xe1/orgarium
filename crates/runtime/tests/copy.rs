use runtime::{Links, copy_as, copy_free, new_ids};
use std::fs;
use std::io::ErrorKind;
use testkit::under;

const REWRITE: Links = Links::Rewrite { home: None };

#[test]
fn a_taken_name_gets_the_first_free_number_before_a_file_s_extension() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::write(d.join("plan.org"), "").unwrap();
    fs::write(d.join("PLAN 2.org"), "").unwrap();
    fs::create_dir_all(d.join("v1.2")).unwrap();
    fs::create_dir_all(d.join("src")).unwrap();
    fs::write(under(d, "src/new.org"), "").unwrap();
    fs::write(under(d, "src/Plan.org"), "").unwrap();
    for (from, free) in [
        ("src/Plan.org", "Plan 3.org"),
        ("v1.2", "v1.2 2"),
        ("src/new.org", "new.org"),
    ] {
        let made = copy_free(&d.join(from), d, &REWRITE).unwrap();
        assert_eq!(made.to, d.join(free), "{from}");
    }
    let err = copy_as(&under(d, "src/new.org"), &d.join("PLAN.org"), &REWRITE).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::AlreadyExists);
    assert_eq!(err.to_string(), "PLAN.org is there already");
    let err = copy_as(&d.join("src"), &d.join("V1.2"), &REWRITE).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::AlreadyExists);
    assert_eq!(err.to_string(), "V1.2 is there already");
}

#[test]
fn a_copied_note_gets_new_ids_and_keeps_every_other_line() {
    let text = concat!(
        "\n:PROPERTIES:\r\n:ID: a\r\n:END:\r\n#+title: T\n\n",
        "* H\n  :properties:\n  :CUSTOM_ID: k\n\t:id:   b\n  :END:\n",
        "The :ID: here stays.\n:ID: c stays too.\n:LOGBOOK:\n:ID: f\n:END:\n",
        "#+begin_src org\n:PROPERTIES:\n:ID: d\n:END:\n#+end_src\n",
        "#+begin_example\n  :ID: e\n#+end_example\n",
    );
    let copy = new_ids(text);
    let (old, new): (Vec<_>, Vec<_>) = text
        .split_inclusive('\n')
        .zip(copy.split_inclusive('\n'))
        .partition(|(a, b)| a == b);
    let changed: Vec<_> = new.iter().map(|(a, _)| a.trim()).collect();
    assert_eq!(changed, [":ID: a", ":id:   b"]);
    assert_eq!(old.len(), 22);
    assert_eq!(copy.lines().count(), text.lines().count());
    for (_, line) in new {
        let (key, id) = line.trim().split_once(' ').unwrap();
        assert!(key.eq_ignore_ascii_case(":ID:") && uuid_like(id), "{line}");
    }
    assert_eq!(copy.matches("\r\n").count(), 3, "line ends kept");
    assert!(copy.contains("\n\t:id: "), "indent and key kept");
}

fn uuid_like(id: &str) -> bool {
    id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

#[test]
fn a_folder_copies_with_all_it_holds_under_a_free_name() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(under(d, "a/deep")).unwrap();
    fs::write(under(d, "a/deep/n.org"), ":PROPERTIES:\n:ID: x\n:END:\n").unwrap();
    fs::write(under(d, "a/pic.png"), [0xff, 0x00]).unwrap();
    fs::create_dir(d.join("b")).unwrap();
    let mut made = copy_free(&d.join("a"), &d.join("b"), &REWRITE).unwrap();
    made.files.sort();
    assert_eq!(made.to, under(d, "b/a"));
    assert_eq!(made.folders.len(), 2, "{made:?}");
    assert_eq!(
        made.files,
        [under(d, "b/a/deep/n.org"), under(d, "b/a/pic.png")]
    );
    assert_eq!(fs::read(under(d, "b/a/pic.png")).unwrap(), [0xff, 0x00]);
    let note = fs::read_to_string(under(d, "b/a/deep/n.org")).unwrap();
    assert!(note.starts_with(":PROPERTIES:\n:ID: ") && !note.contains(":ID: x"));
    let again = copy_free(&d.join("a"), &d.join("b"), &REWRITE).unwrap();
    assert_eq!(again.to, under(d, "b/a 2"), "never over a name taken");
}

#[test]
fn a_copy_s_relative_links_still_reach_what_they_reached() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(under(d, "src/a")).unwrap();
    fs::create_dir(d.join("dst")).unwrap();
    let links = "[[file:../out.org][Out]] and [[file:sib.org][Sib]]\n";
    fs::write(under(d, "src/a/n.org"), links).unwrap();
    fs::write(under(d, "src/a/sib.org"), "").unwrap();
    copy_free(&under(d, "src/a"), &d.join("dst"), &REWRITE).unwrap();
    let copy = fs::read_to_string(under(d, "dst/a/n.org")).unwrap();
    assert_eq!(
        copy, "[[file:../../src/out.org][Out]] and [[file:sib.org][Sib]]\n",
        "a link out of the copy reaches the same note; one inside reaches the copy's"
    );
    copy_free(&under(d, "src/a"), &d.join("dst"), &Links::AsWritten).unwrap();
    let left = fs::read_to_string(under(d, "dst/a 2/n.org")).unwrap();
    assert_eq!(
        left, links,
        "a copy asked to leave its links leaves them as written"
    );

    for name in ["Plan.Org", "NOTE.ORG"] {
        let src = under(d, &format!("src/a/{name}"));
        fs::write(&src, ":PROPERTIES:\n:ID: old-id\n:END:\n[[../out.org]]\n").unwrap();
    }
    let made = copy_free(&under(d, "src/a"), &d.join("dst"), &REWRITE).unwrap();
    for name in ["Plan.Org", "NOTE.ORG"] {
        let copied = fs::read_to_string(made.to.join(name)).unwrap();
        assert!(
            copied.contains("[[../../src/out.org]]") && !copied.contains(":ID: old-id"),
            "{name}: {copied}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_link_in_a_copied_folder_is_copied_as_written_and_never_gone_into() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(under(d, "a/deep")).unwrap();
    fs::create_dir(d.join("b")).unwrap();
    std::os::unix::fs::symlink("../..", under(d, "a/deep/up")).unwrap();
    let made = copy_free(&d.join("a"), &d.join("b"), &REWRITE).unwrap();
    let link = under(d, "b/a/deep/up");
    assert!(!made.files.contains(&link), "a link is no note to read");
    assert_eq!(
        fs::read_link(&link).unwrap(),
        std::path::Path::new("..").join("..")
    );
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    let copied: Vec<_> = walk(&under(d, "b/a"));
    assert_eq!(
        copied,
        ["deep", "deep/up"],
        "the copy holds what the source holds"
    );
}

#[cfg(unix)]
fn walk(root: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let entry = entry.unwrap();
            let rel = entry
                .path()
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if entry.file_type().unwrap().is_dir() {
                todo.push(entry.path());
            }
            out.push(rel);
        }
    }
    out.sort();
    out
}

#[test]
fn a_dotfile_named_dot_org_is_copied_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir(d.join("src")).unwrap();
    fs::create_dir(d.join("dst")).unwrap();
    let body = ":PROPERTIES:\n:ID: keep\n:END:\n[[../out.org]]\n";
    fs::write(under(d, "src/.org"), body).unwrap();
    let made = copy_free(&d.join("src"), &d.join("dst"), &REWRITE).unwrap();
    assert_eq!(fs::read_to_string(made.to.join(".org")).unwrap(), body);
}

#[cfg(unix)]
#[test]
fn a_folder_copy_that_fails_midway_removes_only_what_it_made() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(under(d, "a/y")).unwrap();
    fs::create_dir_all(under(d, "a/z")).unwrap();
    fs::create_dir(d.join("b")).unwrap();
    fs::write(under(d, "a/y/n.org"), "").unwrap();
    let locked = under(d, "a/z/locked.org");
    fs::write(&locked, "").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&locked).is_ok() {
        eprintln!("skipped: an unreadable file reads here, as it does for root");
        return;
    }
    fs::write(under(d, "b/keep.org"), "").unwrap();
    assert!(copy_free(&d.join("a"), &d.join("b"), &REWRITE).is_err());
    assert_eq!(
        walk(&d.join("b")),
        ["keep.org"],
        "only what the copy made is gone"
    );
}
