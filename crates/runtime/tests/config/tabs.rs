use super::setup;
use runtime::{Config, ConfigFile, Look, Problem, Query, Removal, Sources, Tab};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use testkit::under;

const NOTEBOOKS: &str = "new_notebooks = \"~/Notes\"\ninbox = \"~/notes/inbox\"\n\n\
    [[tab]]\nnotebook = \"~/notes\"\nname = \"Notes\"\ntheme = \"orange\"\n\n\
    [[tab]]\nnotebook = \"~/school\"\n";

const VIEWS: &str = "\n[[tab]]\nid = \"work\"\nfolders = [\"~/notes/work\"]\n\n\
    [[tab]]\nid = \"travel\"\nfolders = [\"~/notes\"]\nfilter = \"#travel\"\ninbox = \"~/notes/travel\"\nname = \"Travel\"\n\n\
    [[tab]]\nid = \"exams\"\nfolders = [\"~/notes\", \"~/school\"]\nfilter = \"#exam\"\ninbox = \"~/school/exams\"\ntheme = \"red\"\n\n\
    [[tab]]\nid = \"todo\"\nfilter = \"#todo\"\n\n\
    [[tab]]\nid = \"a-and-b\"\nfolders = [\"~/notes/a\", \"~/school/b\"]\n\n\
    [[tab]]\nid = \"c\"\nfolders = [\"~/notes/c\"]\ninbox = \"~/school/d\"\n";

fn put(file: &ConfigFile, text: &str) {
    fs::create_dir_all(file.path.parent().unwrap()).unwrap();
    fs::write(&file.path, text).unwrap();
}

fn text(file: &ConfigFile) -> String {
    fs::read_to_string(&file.path).unwrap()
}

fn inbox(notebook: &Path, dir: &str) -> Option<PathBuf> {
    Some(notebook.join(dir))
}

fn look(name: Option<&str>, theme: Option<&str>) -> Look {
    Look {
        name: name.map(Into::into),
        theme: theme.map(Into::into),
    }
}

fn view(
    id: &str,
    sources: Sources,
    filter: Option<&str>,
    inbox: Option<PathBuf>,
    look: Look,
) -> Tab {
    let filter = filter.map(Into::into);
    Tab::View {
        id: id.into(),
        query: Query { sources, filter },
        inbox,
        look,
    }
}

fn names(config: &Config) -> Vec<String> {
    let name = |tab: &Tab| match tab {
        Tab::Notebook { look, root, .. } => look
            .name
            .clone()
            .unwrap_or_else(|| root.file_name().unwrap().to_string_lossy().into_owned()),
        Tab::View { id, look, .. } => look.name.clone().unwrap_or_else(|| id.clone()),
    };
    config.tabs.iter().map(name).collect()
}

#[test]
fn the_tabs_read_as_written_and_views_written_by_the_app_read_back_the_same() {
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    let (notes, school) = (home.join("notes"), home.join("school"));
    put(&file, &format!("{NOTEBOOKS}{VIEWS}"));
    let folders = |f: &[(&Path, &str)]| {
        Sources::Folders(f.iter().map(|(n, d)| inbox(n, d).unwrap()).collect())
    };
    let want = Config {
        new_notebooks: Some(home.join("Notes")),
        inbox: inbox(&notes, "inbox"),
        tabs: vec![
            Tab::Notebook {
                root: notes.clone(),
                look: look(Some("Notes"), Some("orange")),
            },
            Tab::Notebook {
                root: school.clone(),
                look: Look::default(),
            },
            view(
                "work",
                folders(&[(&notes, "work")]),
                None,
                None,
                Look::default(),
            ),
            view(
                "travel",
                folders(&[(&notes, "")]),
                Some("#travel"),
                inbox(&notes, "travel"),
                look(Some("Travel"), None),
            ),
            view(
                "exams",
                folders(&[(&notes, ""), (&school, "")]),
                Some("#exam"),
                inbox(&school, "exams"),
                look(None, Some("red")),
            ),
            view("todo", Sources::All, Some("#todo"), None, Look::default()),
            view(
                "a-and-b",
                folders(&[(&notes, "a"), (&school, "b")]),
                None,
                None,
                Look::default(),
            ),
            view(
                "c",
                folders(&[(&notes, "c")]),
                None,
                inbox(&school, "d"),
                Look::default(),
            ),
        ],
        listed_notebooks: vec![notes.clone(), school.clone()],
        listed_views: ["work", "travel", "exams", "todo", "a-and-b", "c"]
            .map(Into::into)
            .into(),
        problems: Vec::new(),
    };
    let config = file.load().unwrap();
    assert_eq!(config, want);
    let own: Vec<_> = config.tabs.iter().map(Tab::own_inbox).collect();
    assert_eq!(
        own[..2],
        [Some(notes.as_path()), Some(school.as_path())],
        "the root"
    );
    assert_eq!(own[2..4], [None, inbox(&notes, "travel").as_deref()]);
    assert_eq!((own[5], own[6]), (None, None), "the app's Inbox");
    put(&file, NOTEBOOKS);
    for tab in &config.tabs[2..] {
        let Tab::View {
            id,
            query,
            inbox,
            look,
        } = tab
        else {
            unreachable!()
        };
        file.add_view(id, query, inbox.as_deref(), look).unwrap();
    }
    assert_eq!(text(&file), format!("{NOTEBOOKS}{VIEWS}"));
    assert_eq!(file.load().unwrap(), want);
}

#[test]
fn an_entry_with_a_problem_is_reported_and_left_out() {
    let serde = "tab 3: a tab is a notebook (notebook, name, theme) or a view";
    let no_notebook = "\"~/c\" is not inside any notebook";
    let empty = |key: &str| format!("tab 3: {key} names an empty path");
    let (empty_folders, empty_inbox) = (empty("folders"), empty("inbox"));
    let bad_id =
        |id: &str| format!("tab 3: id {id:?} is not lowercase letters, digits, and dashes");
    let cases: &[(&str, Option<&str>)] = &[
        ("id = \"v\"\nfolders = [\"~/a/x/y\"]", None),
        ("id = \"v\"\nfolders = [\"~/a\"]", None),
        ("id = \"v\"\nfilter = \"t\"", None),
        ("id = \"v\"\nfilter = \"t\"\ninbox = \"~/b/x\"", None),
        (
            "id = \"v\"\nfolders = [\"~/a\"]\nfilter = \"t\"\ninbox = \"~/b/x\"",
            None,
        ),
        ("id = \"v\"\nfolders = [\"~/a/x\"]\ninbox = \"~/b/y\"", None),
        (
            "id = \"v\"\nfolders = [\"~/c\"]\nfilter = \"t\"",
            Some(no_notebook),
        ),
        (
            "id = \"v\"\nfolders = [\"~/a\", \"~/c\"]",
            Some(no_notebook),
        ),
        (
            "id = \"v\"\nfilter = \"t\"\ninbox = \"~/c\"",
            Some(no_notebook),
        ),
        (
            "id = \"v\"\nname = \"Nothing\"",
            Some("tab 3: a view needs folders or filter"),
        ),
        (
            "id = \"v\"\nfolders = []",
            Some("tab 3: a view needs folders or filter"),
        ),
        ("id = \"v\"\nfolders = \"~/a\"", Some(serde)),
        ("id = \"v\"\nin = [\"~/a\"]", Some(serde)),
        ("notebook = \"~/c\"\nfolders = [\"~/a\"]", Some(serde)),
        ("notebook = \"~/c\"\nfilter = \"t\"", Some(serde)),
        ("notebook = \"~/c\"\ninbox = \"~/c/p\"", Some(serde)),
        (
            "id = \"v\"\nfolders = [\"~/a\"]\nfolder = \"x\"",
            Some(serde),
        ),
        ("notebook = \"~/c\"\nname = true", Some(serde)),
        ("id = \"v\"\nfolders = [\"~/a\", 1]", Some(serde)),
        ("id = \"v\"\nfilter = 2", Some(serde)),
        ("folders = [\"~/a\"]", Some("tab 3: a view needs an id")),
        ("id = \"\"\nfolders = [\"~/a\"]", Some(&bad_id(""))),
        ("id = \"Work\"\nfolders = [\"~/a\"]", Some(&bad_id("Work"))),
        (
            "id = \"my work\"\nfolders = [\"~/a\"]",
            Some(&bad_id("my work")),
        ),
        (
            "notebook = \"\"",
            Some("tab 3: notebook names an empty path"),
        ),
        ("id = \"v\"\nfolders = [\"\"]", Some(&empty_folders)),
        (
            "id = \"v\"\nfolders = [\"~/a\", \"\"]",
            Some(&empty_folders),
        ),
        (
            "id = \"v\"\nfilter = \"t\"\ninbox = \"\"",
            Some(&empty_inbox),
        ),
        ("notebook = \"~/a/.\"", Some(" has a tab already")),
        ("notebook = \"~/b/in\"", Some(" is inside the notebook")),
    ];
    let (_dir, file) = setup();
    for &(tab, says) in cases {
        let text =
            format!("[[tab]]\nnotebook = \"~/a\"\n[[tab]]\nnotebook = \"~/b\"\n[[tab]]\n{tab}\n");
        put(&file, &text);
        let config = file.load().unwrap();
        let problems: Vec<_> = config.problems.iter().map(ToString::to_string).collect();
        match says {
            None => assert_eq!(
                (config.tabs.len(), problems.len()),
                (3, 0),
                "{tab}: {problems:?}"
            ),
            Some(says) => {
                assert_eq!(config.tabs.len(), 2, "{tab}");
                assert!(
                    problems.len() == 1 && problems[0].contains(says),
                    "{tab}: {problems:?}"
                );
            }
        }
    }
}

#[test]
fn a_view_whose_id_is_taken_is_reported_and_left_out_and_not_added() {
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    let text = "[[tab]]\nnotebook = \"~/a\"\n[[tab]]\nid = \"work\"\nfolders = [\"~/a/x\"]\n\
                [[tab]]\nid = \"work\"\nfolders = [\"~/a/y\"]\n";
    put(&file, text);
    let config = file.load().unwrap();
    let problems: Vec<_> = config.problems.iter().map(ToString::to_string).collect();
    assert_eq!(problems, ["tab 3: id \"work\" is taken by tab 2"]);
    assert_eq!(names(&config), ["a", "work"]);
    let query = Query {
        sources: Sources::Folders(vec![under(&home, "a/z")]),
        filter: None,
    };
    let err = file.add_view("work", &query, None, &Look::default());
    assert_eq!(err.unwrap_err().kind(), ErrorKind::InvalidInput);
    assert_eq!(self::text(&file), text, "a refused view writes nothing");
}

#[test]
fn tabs_are_added_moved_and_removed_and_a_bad_entry_stays_in_the_file() {
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    let start = "[[tab]]\nnotebook = \"~/a\"\n[[tab]]\nid = \"one\"\nfolders = [\"~/a\"]\n\
                 [[tab]]\nid = \"bad\"\nfolders = [\"~/gone\"]\n\
                 [[tab]]\nnotebook = \"~/b\"\n[[tab]]\nid = \"two\"\nfilter = \"two\"\n";
    let moves: [((usize, usize), [&str; 4]); 5] = [
        ((0, 0), ["a", "one", "b", "two"]),
        ((0, 3), ["one", "b", "two", "a"]),
        ((3, 0), ["two", "a", "one", "b"]),
        ((1, 2), ["a", "b", "one", "two"]),
        ((2, 1), ["a", "b", "one", "two"]),
    ];
    for ((from, to), want) in moves {
        put(&file, start);
        assert_eq!(file.move_tab(from, to).unwrap(), from != to);
        let config = file.load().unwrap();
        assert_eq!(names(&config), want, "{from} to {to}:\n{}", text(&file));
        assert_eq!(config.problems.len(), 1, "the bad entry is still there");
    }
    put(&file, start);
    assert_eq!(
        file.move_tab(0, 4).unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        file.remove_tab(4).unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    let bad = Query {
        sources: Sources::Folders(vec![home.join("c")]),
        filter: Some("t".into()),
    };
    let err = file
        .add_view("c", &bad, None, &Look::default())
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("tab 6: \"~/c\" is not inside any notebook"),
        "{err}"
    );
    assert_eq!(text(&file), start, "a refused view writes nothing");
    let removed = file.remove_tab(1).unwrap();
    assert!(matches!(removed.tab, Tab::View { id, .. } if id == "one"));
    assert_eq!(names(&file.load().unwrap()), ["a", "b", "two"]);
    assert!(text(&file).contains("bad"));
}

#[test]
fn removing_a_notebook_s_tab_drops_what_its_views_read_there_and_rewrites_no_path() {
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    let b = home.join("b");
    let before_text = "inbox = \"~/a/inbox\" # mine\n\
         [[tab]]\nnotebook = \"~/a\"\n[[tab]]\nnotebook = \"~/b\"\n\
         [[tab]]\nid = \"work\"\nfolders = [\"~/a/work\"]\n\
         [[tab]]\nid = \"only-a\"\nfolders = [\"~/a\"]\nfilter = \"only a\"\n\
         [[tab]]\nid = \"both\"\nfolders = [\"~/a/x\", \"~/b\"] # both\nfilter = \"both\"\n\
         [[tab]]\nid = \"all\"\nfilter = \"all\"\ninbox = \"~/a/x\"\n\
         [[tab]]\nid = \"two\"\nfolders = [\"~/b/y\", \"~/a/z\"]\ninbox = \"~/b/p\"\nname = \"two folders\"\n\
         [[tab]]\nid = \"z\"\nfolders = [\"~/a/z\"]\nfilter = \"t\"\ninbox = \"~/a/z\"\n\
         [[tab]]\nid = \"only-b\"\nfolders = [\"~/b\"]\nfilter = \"only b\"\n\
         [[tab]]\nid = \"keep\"\nfilter = \"keep\"\ninbox = \"~/b/q\"\n";
    put(&file, before_text);
    let before = file.load().unwrap();
    let tab = |i: usize| before.tabs[i].clone();
    let with = |i: usize, sources: Option<Sources>, inbox: Option<PathBuf>| match tab(i) {
        Tab::View {
            id, query, look, ..
        } => Tab::View {
            id,
            query: Query {
                sources: sources.unwrap_or(query.sources),
                ..query
            },
            inbox,
            look,
        },
        Tab::Notebook { .. } => unreachable!(),
    };
    let removal = file.remove_tab(0).unwrap();
    let only = |d: &str| Some(Sources::Folders(vec![inbox(&b, d).unwrap()]));
    let want = Removal {
        tab: tab(0),
        views_gone: vec![tab(2), tab(3), tab(7)],
        views_changed: vec![
            (tab(4), with(4, only(""), None)),
            (tab(5), with(5, None, None)),
            (tab(6), with(6, only("y"), inbox(&b, "p"))),
        ],
        inbox_moves: true,
    };
    assert_eq!(removal, want);
    let config = file.load().unwrap();
    let mut left = vec![tab(1)];
    left.extend(want.views_changed.into_iter().map(|(_, v)| v));
    left.extend([tab(8), tab(9)]);
    let after = text(&file);
    assert_eq!(config.tabs, left, "{after}");
    assert_eq!((config.inbox, config.problems.len()), (None, 0));
    assert!(
        after.contains("# both") && !after.contains("# mine"),
        "{after}"
    );
    for path in after.split('"').filter(|s| s.starts_with('~')) {
        assert!(!path.starts_with("~/a"), "{after}");
        assert!(
            before_text.contains(&format!("\"{path}\"")),
            "{path} was rewritten:\n{after}"
        );
    }
}

#[test]
fn the_inbox_is_the_written_folder_inside_a_notebook_else_inbox_in_the_first() {
    let (_dir, file) = setup();
    let home = file.home.clone().unwrap();
    let (a, b) = (home.join("a"), home.join("b"));
    let two = "[[tab]]\nnotebook = \"~/a\"\n\n[[tab]]\nnotebook = \"~/b\"\n";
    let cases = [
        ("", two, None, inbox(&a, "inbox"), None),
        (
            "inbox = \"~/b/new\"\n",
            two,
            inbox(&b, "new"),
            inbox(&b, "new"),
            None,
        ),
        ("inbox = \"~/b\"\n", two, inbox(&b, ""), inbox(&b, ""), None),
        (
            "inbox = \"~/c/new\"\n",
            two,
            None,
            inbox(&a, "inbox"),
            Some("~/c/new"),
        ),
        ("", "", None, None, None),
        ("inbox = \"~/c/new\"\n", "", None, None, Some("~/c/new")),
    ];
    for (top, tabs, written, default, outside) in cases {
        put(&file, &format!("{top}{tabs}"));
        let config = file.load().unwrap();
        let problems = outside.map(|w| Problem::Inbox(home.join(&w[2..])));
        assert_eq!(config.inbox, written, "{top}{tabs}");
        assert_eq!(config.inbox_folder(), default, "{top}{tabs}");
        assert_eq!(
            config.problems,
            problems.into_iter().collect::<Vec<_>>(),
            "{top}{tabs}"
        );
    }
}
