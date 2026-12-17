use super::notebook_tree::Key;
use super::ui_state::{UiState, get, id, keep, load_for_test, parse, render, update};
use runtime::spine::Key as Tab;

#[test]
fn a_change_is_written_to_the_file_read_at_the_next_launch_and_odd_lines_are_skipped() {
    let state = UiState {
        pinned: true,
        width: 312.,
        float_width: 420.,
        ..UiState::default()
    };
    assert_eq!(parse(&render(&state)), state);
    let mut kept = state.clone();
    let listed = |path: &str| Tab::Notebook(path.into());
    let tabs = [
        (listed("/home/a b/Notes"), false, (Key::Title, false), true),
        (listed("/home/notes  "), false, (Key::Tags, true), false),
        (
            listed("/home/two\nlines = é"),
            true,
            (Key::Folder, false),
            false,
        ),
        (Tab::Inbox, true, (Key::Modified, true), false),
        (Tab::View("work-2".into()), true, (Key::Tags, false), true),
    ];
    for (tab, drawer, sort, tree) in &tabs {
        let side = kept.tabs.entry(id(tab)).or_default().side(*drawer);
        (side.sort, side.tree) = (*sort, *tree);
    }
    assert_eq!(
        parse(&render(&kept)),
        kept,
        "a path with spaces too, at its end as well, or a new line"
    );
    let odd = parse("drawer = sideways\ndrawer-width = wide\ncolour = red\n");
    assert_eq!(odd, UiState::default());

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("state").join("ui");
    let app = super::tests::app();
    app.update(|cx| load_for_test(file.clone(), None, cx));
    assert_eq!(app.update(|cx| get(cx)), UiState::default(), "no file yet");
    app.update(|cx| keep(&Tab::View("work".into()), false, |s| s.tree = false, cx));
    let view = app.update(|cx| super::ui_state::tab(&Tab::View("work".into()), cx));
    assert!(!view.page.tree, "a view keeps its own");
    app.update(|cx| {
        update(
            |s| (s.pinned, s.width, s.float_width) = (true, 300., 450.),
            cx,
        )
    });
    app.run_until_parked();
    let next = super::tests::app();
    next.update(|cx| load_for_test(file, None, cx));
    let mut want = UiState {
        pinned: true,
        width: 300.,
        float_width: 450.,
        ..UiState::default()
    };
    want.tabs = app.update(|cx| get(cx)).tabs;
    assert_eq!(next.update(|cx| get(cx)), want);
}

#[test]
fn a_tab_s_saved_state_is_dropped_only_by_a_config_that_read_without_it() {
    let rows: [(&str, Option<&str>, &str, bool); 12] = [
        (
            "listed",
            Some("[[tab]]\nnotebook = '{work}'\n"),
            "work",
            true,
        ),
        ("a config with no tabs", Some(""), "work", false),
        (
            "listing another",
            Some("[[tab]]\nnotebook = '{root}/other'\n"),
            "work",
            false,
        ),
        (
            "a config that fails to parse",
            Some("tab = ["),
            "work",
            true,
        ),
        ("no config file", None, "work", true),
        (
            "listed, its folder not there",
            Some("[[tab]]\nnotebook = '{root}/gone'\n"),
            "gone",
            true,
        ),
        (
            "listed with a problem",
            Some("[[tab]]\nnotebook = '{work}'\ninbox = '{root}/elsewhere'\ncolour = 'red'\n"),
            "work",
            true,
        ),
        (
            "listed inside another notebook",
            Some("[[tab]]\nnotebook = '{root}'\n[[tab]]\nnotebook = '{work}'\n"),
            "work",
            true,
        ),
        (
            "a view listed",
            Some("[[tab]]\nnotebook = '{work}'\n[[tab]]\nid = 'w'\nfolders = ['{work}/x']\n"),
            "view:w",
            true,
        ),
        (
            "a view listed with a problem",
            Some("[[tab]]\nid = 'w'\nfolders = ['{root}/elsewhere']\n"),
            "view:w",
            true,
        ),
        (
            "an id on a notebook's entry",
            Some("[[tab]]\nnotebook = '{work}'\nid = 'w'\n"),
            "view:w",
            false,
        ),
        (
            "a view no longer listed",
            Some("[[tab]]\nnotebook = '{work}'\n"),
            "view:w",
            false,
        ),
    ];
    for (why, config, folder, kept) in rows {
        let dir = tempfile::tempdir().unwrap();
        let root = super::tests::real(&dir);
        for made in ["work", "other"] {
            std::fs::create_dir_all(root.join(made)).unwrap();
        }
        let file = runtime::ConfigFile {
            path: root.join("config.toml"),
            home: Some(root.clone()),
        };
        if let Some(text) = config {
            let text = text.replace("{work}", &root.join("work").to_string_lossy());
            let text = text.replace("{root}", &root.to_string_lossy());
            std::fs::write(&file.path, text).unwrap();
        }
        let ui = root.join("ui");
        let tab = match folder.strip_prefix("view:") {
            Some(view) => Tab::View(view.into()),
            None => Tab::Notebook(root.join(folder)),
        };
        let notebook = id(&tab);
        let saved = format!("tab = page title asc list {notebook}\n");
        std::fs::write(&ui, &saved).unwrap();
        let read = super::notebooks::read_config_in(Some(file));
        let app = super::tests::app();
        app.update(|cx| load_for_test(ui.clone(), read.as_ref(), cx));
        app.run_until_parked();
        let text = std::fs::read_to_string(&ui).unwrap();
        assert_eq!(text.contains(&notebook), kept, "{why}: {text}");
    }
}

#[test]
fn a_config_set_at_runtime_drops_the_state_of_a_tab_it_no_longer_lists() {
    let dir = tempfile::tempdir().unwrap();
    let root = super::tests::real(&dir);
    let (work, other) = (root.join("work"), root.join("other"));
    let listing = |roots: &[&std::path::PathBuf]| runtime::Config {
        tabs: roots
            .iter()
            .map(|r| super::tests::folder(r.to_path_buf()))
            .collect(),
        listed_notebooks: roots.iter().map(|r| r.to_path_buf()).collect(),
        ..Default::default()
    };
    let app = super::tests::app();
    app.update(|cx| {
        crate::init(cx);
        load_for_test(root.join("ui"), None, cx);
        super::tests::set_config(listing(&[&work, &other]), cx);
        for tab in [&work, &other] {
            keep(&Tab::Notebook(tab.clone()), false, |s| s.tree = true, cx);
        }
        super::tests::set_config(listing(&[&work]), cx);
    });
    app.run_until_parked();
    let tabs = app.update(|cx| get(cx).tabs);
    assert!(tabs.contains_key(&id(&Tab::Notebook(work))), "{tabs:?}");
    assert!(!tabs.contains_key(&id(&Tab::Notebook(other))), "{tabs:?}");
}
