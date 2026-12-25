#[path = "config/tabs.rs"]
mod tabs;

use runtime::{Config, ConfigFile, Look, Nested, Problem, Tab};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use testkit::under;
use testkit::{Rng, cases};

fn setup() -> (tempfile::TempDir, ConfigFile) {
    let dir = tempfile::tempdir().unwrap();
    let file = ConfigFile {
        path: under(dir.path(), "config/orgarium/config.toml"),
        home: Some(dir.path().join("home")),
    };
    (dir, file)
}

fn listed(file: &ConfigFile) -> Vec<PathBuf> {
    let config = file.load().unwrap();
    config.notebooks().map(Path::to_path_buf).collect()
}

#[test]
fn a_missing_file_lists_nothing_and_the_first_add_creates_it() {
    let (_dir, file) = setup();
    assert_eq!(file.load().unwrap(), Config::default());
    let notes = file.home.clone().unwrap().join("notes");
    assert!(file.add_notebook(&notes).unwrap());
    let text = fs::read_to_string(&file.path).unwrap();
    assert_eq!(text, "[[tab]]\nnotebook = \"~/notes\"\n");
    assert_eq!(listed(&file), [notes]);
}

#[test]
fn paths_expand_the_home_and_start_from_the_config_folder() {
    let (dir, file) = setup();
    let text = "[[tab]]\nnotebook = \"~\"\nname = \"Home\"\ntheme = \"orange\"\n\n\
                [[tab]]\nnotebook = \"docs/../wiki\"\n";
    fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    fs::write(&file.path, text).unwrap();
    let home = dir.path().join("home");
    let tab = |root: PathBuf, name: Option<&str>, theme: Option<&str>| Tab::Notebook {
        root,
        look: Look {
            name: name.map(str::to_owned),
            theme: theme.map(str::to_owned),
        },
    };
    let tabs = vec![
        tab(home.clone(), Some("Home"), Some("orange")),
        tab(under(dir.path(), "config/orgarium/wiki"), None, None),
    ];
    assert_eq!(file.load().unwrap().tabs, tabs);
}

#[test]
fn a_broken_file_is_an_error_that_says_where_and_is_never_rewritten() {
    let cases = [
        ("[[tab]\n", "line 1"),
        ("tab = 1\n", "write each tab as a [[tab]] table"),
        (
            "new_notebooks = 1\n",
            "expected a string\nin `new_notebooks`",
        ),
        ("inbox = [\"a\"]\n", "inbox"),
        ("inbox = \"\"\n", "inbox is an empty path"),
        ("new_notebooks = \"\"\n", "new_notebooks is an empty path"),
    ];
    let (dir, file) = setup();
    fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    for (text, says) in cases {
        fs::write(&file.path, text).unwrap();
        let err = file.load().unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidData, "{text}");
        assert!(err.to_string().contains(says), "{text}: {err}");
        assert!(err.to_string().contains("config.toml"), "{err}");
        let folder = dir.path().join("x");
        assert!(file.add_notebook(&folder).is_err(), "{text}");
        assert!(file.remove_notebook(&folder).is_err(), "{text}");
        assert_eq!(fs::read_to_string(&file.path).unwrap(), text);
    }
}

#[test]
fn adding_a_listed_folder_by_another_spelling_or_a_nesting_one_changes_nothing() {
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    assert!(file.add_notebook(&home.join("notes")).unwrap());
    let before = fs::read_to_string(&file.path).unwrap();
    assert!(!file.add_notebook(&under(&home, "notes/./x/..")).unwrap());
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut cases = vec![
        ("notes/work", "is inside the notebook"),
        ("", "holds the notebook"),
    ];
    #[cfg(unix)]
    {
        fs::create_dir_all(under(&home, "notes/work")).unwrap();
        std::os::unix::fs::symlink(under(&home, "notes/work"), home.join("work-link")).unwrap();
        cases.push(("work-link", "is inside the notebook"));
        cases.push(("work-link/new", "is inside the notebook"));
    }
    for (folder, says) in cases {
        let err = file.add_notebook(&home.join(folder)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidInput, "{folder}");
        assert!(err.to_string().contains(says), "{folder}: {err}");
    }
    assert_eq!(fs::read_to_string(&file.path).unwrap(), before);
    assert!(file.add_notebook(&home.join("notes2")).unwrap());
}

#[test]
fn a_notebook_tab_inside_another_or_repeating_one_is_left_out_and_reported() {
    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str]);
    let cases: [Case; 7] = [
        ("~/notes ~/work", &[], &["notes", "work"]),
        ("~/notes ~/notes2", &[], &["notes", "notes2"]),
        (
            "~/notes ~/notes/work",
            &[("notes", "notes/work")],
            &["notes"],
        ),
        (
            "~/notes/work/ ~/notes/",
            &[("notes", "notes/work")],
            &["notes"],
        ),
        (
            "~/notes ~/b ~/notes/.",
            &[("notes", "notes")],
            &["notes", "b"],
        ),
        (
            "~ ~/notes ~/notes/a/../work",
            &[("", "notes"), ("", "notes/work")],
            &[""],
        ),
        ("~/a ~/a/b ~/a", &[("a", "a/b"), ("a", "a")], &["a"]),
    ];
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    for (paths, pairs, kept) in cases {
        let text: String = paths
            .split(' ')
            .map(|p| format!("[[tab]]\nnotebook = \"{p}\"\n"))
            .collect();
        fs::write(&file.path, text).unwrap();
        let want: Vec<_> = pairs
            .iter()
            .map(|(outer, inner)| Nested {
                outer: runtime::resolve_folder(&home.join(outer)),
                inner: runtime::resolve_folder(&home.join(inner)),
            })
            .collect();
        let written: Vec<_> = paths
            .split(' ')
            .map(|p| home.join(&p[2.min(p.len())..]))
            .collect();
        assert_eq!(runtime::nested(&written), want, "{paths}");
        let problems: Vec<_> = want.into_iter().map(Problem::Nested).collect();
        let loaded = file.load().unwrap();
        assert_eq!(loaded.problems, problems, "{paths}");
        let resolved = |all: &[PathBuf]| all.iter().map(|p| runtime::resolve_folder(p)).collect();
        let every: Vec<_> = resolved(&loaded.listed_notebooks);
        assert_eq!(
            every,
            resolved(&written),
            "{paths}: every entry, left out or not"
        );
        let kept: Vec<_> = kept.iter().map(|k| home.join(k)).collect();
        assert_eq!(listed(&file), kept, "{paths}");
    }
}

#[test]
fn edits_keep_comments_and_other_settings() {
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    let text = "# My notebooks.\ntheme = \"paper\"\n\n\
                # Work.\n[[tab]]\nnotebook = \"~/work\" # the big one\n\n\
                # Home.\n[[tab]]\nnotebook = \"~/home-notes\"\n";
    fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    fs::write(&file.path, text).unwrap();
    assert!(file.add_notebook(&home.join("wiki")).unwrap());
    assert!(
        file.remove_notebook(&home.join("home-notes"))
            .unwrap()
            .is_some()
    );
    assert!(file.move_tab(0, 1).unwrap());
    let after = fs::read_to_string(&file.path).unwrap();
    assert!(
        after.starts_with("# My notebooks.\ntheme = \"paper\"\n\n[[tab]]\nnotebook = \"~/wiki\"\n"),
        "{after}"
    );
    for kept in [
        "# My notebooks.",
        "theme = \"paper\"",
        "# Work.",
        "# the big one",
    ] {
        assert!(after.contains(kept), "lost {kept:?}:\n{after}");
    }
    assert!(!after.contains("home-notes"), "{after}");
    assert_eq!(listed(&file), [home.join("wiki"), home.join("work")]);
}

#[test]
fn removing_the_last_notebook_drops_the_list_and_an_unlisted_folder_changes_nothing() {
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    assert!(file.remove_notebook(&home.join("notes")).unwrap().is_none());
    assert!(!file.path.exists());
    file.add_notebook(&home.join("notes")).unwrap();
    assert!(file.remove_notebook(&home.join("notes")).unwrap().is_some());
    assert_eq!(fs::read_to_string(&file.path).unwrap(), "");
}

#[test]
fn a_folder_outside_the_home_is_written_in_full() {
    let (dir, file) = setup();
    let folder = dir.path().join("elsewhere");
    file.add_notebook(&folder).unwrap();
    assert_eq!(listed(&file), [folder]);
    let no_home = ConfigFile {
        path: file.path.clone(),
        home: None,
    };
    assert_eq!(listed(&no_home), [dir.path().join("elsewhere")]);
}

#[test]
fn random_edits_list_what_a_model_lists() {
    for case in 0..cases(20, 200) {
        let mut rng = Rng::new(case as u64);
        let (_dir, file) = setup();
        let home = file.home.clone().unwrap();
        let folders: Vec<PathBuf> = ["a", "b", "c", "d/e"].map(|f| home.join(f)).into();
        fs::create_dir_all(file.path.parent().unwrap()).unwrap();
        fs::write(&file.path, "# Mine.\nfont = \"ETbb\"\n").unwrap();
        let mut model: Vec<PathBuf> = Vec::new();
        for step in 0..12 {
            let folder = &folders[rng.below(folders.len())];
            let changed = if rng.one_in(2) {
                let new = !model.contains(folder);
                if new {
                    model.push(folder.clone());
                }
                assert_eq!(file.add_notebook(&respell(folder, &mut rng)).unwrap(), new);
                new
            } else {
                let had = model.contains(folder);
                model.retain(|f| f != folder);
                assert_eq!(file.remove_notebook(folder).unwrap().is_some(), had);
                had
            };
            let text = fs::read_to_string(&file.path).unwrap();
            assert_eq!(
                listed(&file),
                model,
                "case {case} step {step} ({changed}):\n{text}"
            );
            assert!(
                text.contains("# Mine.") && text.contains("font = \"ETbb\""),
                "{text}"
            );
        }
    }
}

fn respell(folder: &Path, rng: &mut Rng) -> PathBuf {
    match rng.below(3) {
        0 => folder.join("."),
        1 => under(folder, "z/.."),
        _ => folder.to_path_buf(),
    }
}

#[test]
fn a_name_is_set_changed_and_taken_away_and_the_rest_of_the_file_stays() {
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    let text = "# Mine.\n[[tab]]\nnotebook = \"~/work\" # the big one\ntheme = \"orange\"\n";
    fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    fs::write(&file.path, text).unwrap();
    let work = home.join("work");
    let name = |file: &ConfigFile| file.load().unwrap().tabs[0].look().name.clone();
    assert!(file.set_name(&work, Some("Work notes")).unwrap());
    assert_eq!(name(&file).as_deref(), Some("Work notes"));
    assert!(
        !file.set_name(&work, Some("Work notes")).unwrap(),
        "the same name changes nothing"
    );
    assert!(file.set_name(&work, Some("Job")).unwrap());
    assert!(file.set_name(&work, None).unwrap());
    assert_eq!(name(&file), None);
    assert!(
        !file.set_name(&home.join("elsewhere"), Some("X")).unwrap(),
        "an unlisted folder"
    );
    let after = fs::read_to_string(&file.path).unwrap();
    for kept in ["# Mine.", "# the big one", "theme = \"orange\""] {
        assert!(after.contains(kept), "lost {kept:?}:\n{after}");
    }
}

#[test]
fn a_missing_file_loads_as_none_and_an_empty_one_as_the_defaults() {
    let (_dir, file) = setup();
    assert_eq!(file.load_existing().unwrap(), None);
    std::fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    std::fs::write(&file.path, "").unwrap();
    assert_eq!(file.load_existing().unwrap(), Some(file.load().unwrap()));
}

#[cfg(target_os = "linux")]
#[test]
fn a_home_folder_not_in_utf8_still_writes_folders_under_it_as_tilde() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join(std::ffi::OsStr::from_bytes(b"h\xff"));
    let file = ConfigFile {
        path: dir.path().join("config.toml"),
        home: Some(home.clone()),
    };
    assert!(file.add_notebook(&home.join("notes")).unwrap());
    let text = fs::read_to_string(&file.path).unwrap();
    assert_eq!(text, "[[tab]]\nnotebook = \"~/notes\"\n");
    let away = dir.path().join(std::ffi::OsStr::from_bytes(b"x\xff"));
    let refused = file.add_notebook(&away).unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::InvalidInput);
}

#[cfg(unix)]
#[test]
fn an_edit_to_a_linked_config_changes_the_file_it_leads_to_and_keeps_the_link() {
    use std::os::unix::fs::symlink;
    for exists in [true, false] {
        let (dir, file) = setup();
        let kept = under(dir.path(), "dotfiles/orgarium.toml");
        fs::create_dir_all(kept.parent().unwrap()).unwrap();
        fs::create_dir_all(file.path.parent().unwrap()).unwrap();
        if exists {
            fs::write(&kept, "# mine\n").unwrap();
        }
        let between = kept.with_file_name("link.toml");
        symlink("orgarium.toml", &between).unwrap();
        symlink(&between, &file.path).unwrap();
        file.add_notebook(&dir.path().join("notes")).unwrap();
        for link in [&file.path, &between] {
            assert!(fs::symlink_metadata(link).unwrap().is_symlink());
        }
        let text = fs::read_to_string(&kept).unwrap();
        assert_eq!(text.contains("# mine"), exists);
        assert_eq!(listed(&file), [dir.path().join("notes")]);
    }
}
