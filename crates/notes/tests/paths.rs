use notebook::{LinkTarget, expand_home, is_note, parse_link, renamed_path, tilde};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

#[test]
fn the_home_folder_is_read_and_written_as_tilde_one_way() {
    let home = Path::new("/home/ada");
    let sep = MAIN_SEPARATOR;
    let read: [(&str, Option<PathBuf>); 5] = [
        ("~", Some(home.to_path_buf())),
        ("~/notes", Some(home.join("notes"))),
        (&format!("~{sep}notes"), Some(home.join("notes"))),
        ("~ada/notes", None),
        ("/srv/notes", None),
    ];
    for (written, path) in read {
        assert_eq!(expand_home(written, Some(home)), path, "{written}");
    }
    assert_eq!(expand_home("~/notes", None), None, "no home folder");

    let written = [
        (home.to_path_buf(), Some("~".to_owned())),
        (
            home.join("notes").join("a"),
            Some(format!("~{sep}notes{sep}a")),
        ),
        (PathBuf::from("/srv/notes"), None),
    ];
    for (path, shown) in written {
        assert_eq!(tilde(&path, Some(home), sep), shown, "{}", path.display());
    }
    assert_eq!(
        tilde(&home.join("x"), Some(home), '/').as_deref(),
        Some("~/x")
    );
    let unrooted = Path::new("");
    assert_eq!(tilde(Path::new("/srv/notes"), Some(unrooted), '/'), None);
}

#[test]
fn a_file_link_with_no_file_names_nothing() {
    let note = Path::new("/n/a.org");
    for target in ["file:", "file:::Plans", "foo.org/", ".org", "sub/.org"] {
        assert_eq!(parse_link(target, note), None, "{target}");
    }
    for (target, file) in [
        ("file:b.org::Plans", "b.org"),
        ("x.Org", "x.Org"),
        ("NOTE.ORG", "NOTE.ORG"),
        ("Plan.Org::*Goals", "Plan.Org"),
    ] {
        let parsed = parse_link(target, note);
        let want = Path::new("/n").join(file);
        assert!(
            matches!(parsed, Some(LinkTarget::File { ref path, relative: true }) if *path == want),
            "{target}: {parsed:?}"
        );
    }
}

#[test]
fn a_note_has_a_name_before_its_extension() {
    for name in ["a.org", "a.ORG", "..org", "日本語.Org", "sub/a.org"] {
        assert!(is_note(name), "{name}");
    }
    for name in [".org", "sub/.org", "a.org/", "org", "é.og", "a.org.bak", ""] {
        assert!(!is_note(name), "{name}");
    }
    let renamed = renamed_path(Path::new("/n/Plan.Org"), ".org", true);
    assert_eq!(renamed, Ok(Path::new("/n").join(".org.Org")));
}
