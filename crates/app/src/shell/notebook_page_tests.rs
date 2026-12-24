use super::drawer_tests::click;
use super::frame::{Frame, Shown};
use super::history::Step;
use super::notebook_rows::Item;
use super::notebook_rows::matches;
use super::tests::{app, frame, real, step_key};
use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use runtime::spine::Key;
use std::fs;
use std::path::{Path, PathBuf};
use testkit::under;
use ui_kit::Controls;

pub(super) fn notebook(root: &Path) -> PathBuf {
    let work = root.join("work");
    let write = |rel: &str, text: &str| {
        let path = work.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "release.org",
        "#+title: Release checklist\n#+filetags: :release:\n",
    );
    write(
        "meetings/plan.org",
        "#+title: Quarterly planning\n#+filetags: :planning:q1:\n",
    );
    write("meetings/standup.org", "#+title: Standup\n");
    write(
        "hiring/2025/backend.org",
        "#+title: Interview notes\n#+filetags: :hiring:\n",
    );
    work
}

pub(super) fn dashboard<'a>(
    app: &'a mut TestAppContext,
    work: &Path,
) -> (Entity<Frame>, &'a mut VisualTestContext) {
    let listed = runtime::Tab::Notebook {
        root: work.to_path_buf(),
        look: runtime::Look {
            name: Some("Work".into()),
            theme: None,
        },
    };
    app.update(|cx| {
        crate::init(cx);
        super::tests::set_config(
            runtime::Config {
                tabs: vec![listed],
                ..Default::default()
            },
            cx,
        );
    });
    let (frame, cx) = app.add_window_view(Frame::dashboard);
    cx.simulate_resize(size(px(980.), px(760.)));
    cx.run_until_parked();
    (frame, cx)
}

pub(super) fn page(cx: &mut VisualTestContext) -> Vec<(String, String, Vec<String>)> {
    let frame = frame(cx);
    cx.update(|_, cx| {
        let Shown::Notebook(p) = &frame.read(cx).shown else {
            panic!("the window shows no notebook");
        };
        let tree = p.read(cx).tree.read(cx);
        let under = (tree.snapshot.listed()).filter(|e| e.path().starts_with(&tree.folder));
        let item = |entry| Item {
            entry,
            under: &tree.folder,
        };
        let mut notes: Vec<_> = (under.map(item))
            .map(|n| (n.title().into_owned(), n.folder(), n.tags().to_vec()))
            .collect();
        notes.sort();
        notes
    })
}

pub(super) fn shows_notebook(cx: &mut VisualTestContext) -> bool {
    let frame = frame(cx);
    cx.update(|_, cx| matches!(frame.read(cx).shown, Shown::Notebook(_)))
}

pub(super) fn drawn(cx: &mut VisualTestContext, name: &str) -> bool {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| Controls::get(cx, name)).is_some()
}

pub(super) fn open_first_notebook(cx: &mut VisualTestContext) {
    let frame = frame(cx);
    cx.update(|window, cx| {
        let root = super::settings::roots(cx)[0].clone();
        frame.update(cx, |f, cx| f.show_notebook_page(root, window, cx))
    });
    cx.run_until_parked();
}

#[test]
fn a_listed_notebook_s_page_shows_each_note_s_folder_inside_it_and_its_tags() {
    let dir = tempfile::tempdir().unwrap();
    let work = notebook(&real(&dir));
    let mut app = app();
    let (_, cx) = dashboard(&mut app, &work);
    let tab = format!(
        "tab-{}",
        runtime::encode_path(&runtime::canonicalize(&work).unwrap())
    );
    assert!(drawn(cx, &tab), "the spine has the notebook's tab");
    open_first_notebook(cx);
    assert!(shows_notebook(cx));
    let tags = |t: &[&str]| t.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        page(cx),
        [
            (
                "Interview notes".into(),
                "hiring/2025".into(),
                tags(&["hiring"])
            ),
            (
                "Quarterly planning".into(),
                "meetings".into(),
                tags(&["planning", "q1"])
            ),
            ("Release checklist".into(), "".into(), tags(&["release"])),
            ("Standup".into(), "meetings".into(), tags(&[])),
        ]
    );
}

#[test]
fn a_page_s_first_frame_lists_the_last_modified_note_first() {
    let dir = tempfile::tempdir().unwrap();
    let work = notebook(&real(&dir));
    fs::write(work.join("draft.org"), "#+title: Draft\n").unwrap();
    let at = |rel: &str, secs: u64| {
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
        let file = fs::File::options()
            .write(true)
            .open(work.join(rel))
            .unwrap();
        file.set_modified(time).unwrap();
    };
    at("draft.org", 1_000_000);
    at("release.org", 2_000_000);
    let mut app = app();
    let (_, cx) = dashboard(&mut app, &work);
    open_first_notebook(cx);
    let y = |cx: &mut VisualTestContext, rel: &str| {
        let row = format!("row-{}", runtime::encode_path(&under(&work, rel)));
        assert!(drawn(cx, &row), "{rel} is drawn");
        cx.update(|_, cx| Controls::get(cx, &row)).unwrap().origin.y
    };
    assert!(
        y(cx, "release.org") < y(cx, "draft.org"),
        "the newer note is above before any later pass"
    );
}

#[test]
fn the_filter_keeps_notes_by_words_of_their_title_and_by_tag() {
    let note = |path: &str, title: &str, tags: &[&str]| {
        let mut n = read_note(path);
        n.title = title.into();
        n.tags = tags.iter().map(|t| t.to_string()).collect();
        std::sync::Arc::new(n)
    };
    let plan = note(
        "/n/Quarterly planning.org",
        "Quarterly planning",
        &["planning", "q1"],
    );
    let plan = &item(notebook::Entry::Read(&plan));
    assert!(matches(plan, ""));
    assert!(matches(plan, "plan"));
    assert!(matches(plan, "QUARTER plan"), "every word, any case");
    assert!(matches(plan, "#q1"));
    assert!(
        matches(plan, "#plan quarterly"),
        "a tag by its start, with a word"
    );
    assert!(!matches(plan, "#release"));
    assert!(!matches(plan, "standup"));
    let renamed_file = note("/n/q1-notes.org", "Quarterly planning", &["planning", "q1"]);
    assert!(
        matches(&item(notebook::Entry::Read(&renamed_file)), "q1-notes"),
        "filter matches filenames too"
    );
}

#[test]
fn rows_alike_in_what_they_sort_by_keep_one_order_by_path_read_or_not() {
    use super::notebook_tree::Key;
    let same = |name: &str| {
        let mut n = read_note(&format!("/n/{name}.org"));
        n.title = "Same".into();
        std::sync::Arc::new(n)
    };
    let (z, m) = (same("z"), same("m"));
    let a = notebook::Listed {
        path: PathBuf::from("/n/a.org"),
        modified: None,
    };
    for key in [Key::Title, Key::Folder, Key::Tags, Key::Modified] {
        for tree in [false, true] {
            let mut rows = [
                item(notebook::Entry::Read(&z)),
                item(notebook::Entry::Unread(&a)),
                item(notebook::Entry::Read(&m)),
            ];
            rows.sort_by(|a, b| super::notebook_rows::compare(key, tree, a, b));
            let names: Vec<_> = rows
                .iter()
                .map(|n| n.path().display().to_string())
                .collect();
            assert_eq!(
                names,
                ["/n/a.org", "/n/m.org", "/n/z.org"],
                "{key:?}, in the tree {tree}"
            );
        }
    }
}

#[test]
fn a_page_opens_as_the_tree_and_back_from_a_note_returns_to_it_with_its_filter_and_selection() {
    let dir = tempfile::tempdir().unwrap();
    let work = notebook(&real(&dir));
    let mut app = app();
    let (frame, cx) = dashboard(&mut app, &work);
    open_first_notebook(cx);
    assert!(drawn(cx, "row-folder:meetings"), "it opens as the tree");
    let list = cx.update(|_, cx| Controls::get(cx, "view-list")).unwrap();
    cx.simulate_click(list.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        !drawn(cx, "row-folder:meetings"),
        "the list has no folder rows"
    );
    let tree = frame.read_with(cx, |f, cx| match &f.shown {
        Shown::Notebook(p) => p.read(cx).tree.clone(),
        _ => unreachable!(),
    });
    let filter = tree.read_with(cx, |t, _| t.filter.clone());
    cx.update(|window, cx| filter.update(cx, |f, cx| f.set_value("#planning", window, cx)));
    tree.update(cx, |t, cx| t.show(cx));
    let list = tree.read_with(cx, |t, _| t.list.clone());
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    cx.update(|window, cx| {
        list.update(cx, |l, cx| {
            l.select(&plan.clone().into(), cx);
            l.focus(window, cx);
        })
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let shown = |cx: &mut VisualTestContext| {
        frame.read_with(cx, |f, cx| {
            f.shell().map(|s| s.read(cx).path.as_path().to_path_buf())
        })
    };
    assert_eq!(shown(cx), Some(under(&work, "meetings/plan.org")));
    cx.simulate_keystrokes(step_key(Step::Back));
    cx.run_until_parked();
    assert!(shows_notebook(cx));
    let (filter, selected) = frame.read_with(cx, |f, cx| {
        let Shown::Notebook(p) = &f.shown else {
            unreachable!()
        };
        let p = p.read(cx).tree.read(cx);
        (
            p.filter.read(cx).value().to_string(),
            p.list.read(cx).selected(cx),
        )
    });
    assert_eq!(filter, "#planning");
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    assert_eq!(selected.as_deref(), Some(plan.as_str()));
    cx.simulate_keystrokes(step_key(Step::Back));
    cx.run_until_parked();
    assert!(
        !shows_notebook(cx) && shown(cx).is_none(),
        "and Back again to the dashboard"
    );
    open_first_notebook(cx);
    click(cx, "view-tree");
    cx.update(|window, cx| frame.update(cx, |f, cx| f.show_page(Key::Home, window, cx)));
    cx.run_until_parked();
    open_first_notebook(cx);
    click(cx, "view-list");
    cx.simulate_keystrokes(step_key(Step::Back));
    cx.run_until_parked();
    cx.simulate_keystrokes(step_key(Step::Back));
    cx.run_until_parked();
    assert!(shows_notebook(cx));
    assert!(
        !drawn(cx, "row-folder:meetings"),
        "Back to where it showed the tree keeps the list picked since"
    );
}

#[test]
fn a_folder_added_from_the_spine_is_listed_in_the_config_and_its_page_shows() {
    let dir = tempfile::tempdir().unwrap();
    let work = notebook(&real(&dir));
    let config = runtime::ConfigFile {
        path: under(&real(&dir), "config/config.toml"),
        home: Some(real(&dir)),
    };
    let mut app = app();
    app.update(|cx| {
        crate::init(cx);
        super::settings::set_config_file_for_test(config.clone(), cx);
    });
    let (frame, cx) = app.add_window_view(Frame::dashboard);
    cx.run_until_parked();
    cx.update(|window, cx| frame.update(cx, |f, cx| f.list_folder(work.clone(), window, cx)));
    cx.run_until_parked();
    let listed: Vec<_> = config
        .load()
        .unwrap()
        .notebooks()
        .map(Path::to_path_buf)
        .collect();
    assert_eq!(listed, std::slice::from_ref(&work), "the config lists it");
    assert!(shows_notebook(cx), "and its page shows");
    assert_eq!(page(cx).len(), 4);
    cx.simulate_keystrokes(step_key(Step::Back));
    cx.run_until_parked();
    let tab = format!("tab-{}", runtime::encode_path(&work));
    assert!(
        drawn(cx, &tab),
        "and Back, on the dashboard, the spine has its tab"
    );
}

fn in_order(cx: &mut VisualTestContext, prefix: &str, names: &[&str]) -> Vec<String> {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let mut rows: Vec<_> = (cx.global::<Controls>().drawn.iter())
            .filter_map(|(id, at)| {
                let id = id.strip_prefix(prefix).filter(|id| id.ends_with(".org"))?;
                let path = runtime::decode_path(id)?;
                let name = path.file_stem()?.to_string_lossy().into_owned();
                names
                    .contains(&name.as_str())
                    .then_some((at.origin.y, name))
            })
            .collect();
        rows.sort_by(|a, b| f32::from(a.0).total_cmp(&f32::from(b.0)));
        rows.into_iter().map(|(_, name)| name).collect()
    })
}

#[test]
fn a_tab_keeps_the_order_and_view_picked_for_its_page_and_its_drawer_into_the_next_launch() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let work = notebook(&root);
    let names = ["alpha", "mid", "zulu"];
    for (name, secs) in [
        ("alpha", 1_000_000),
        ("mid", 3_000_000),
        ("zulu", 2_000_000),
    ] {
        let path = work.join(format!("{name}.org"));
        fs::write(&path, format!("#+title: {name}\n")).unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap();
    }
    let ui = root.join("ui");
    fs::write(&ui, "drawer = pinned\ndrawer-width = 400\n").unwrap();
    let (newest_first, by_name, last_name_first) = (
        ["mid", "zulu", "alpha"],
        ["alpha", "mid", "zulu"],
        ["zulu", "mid", "alpha"],
    );
    for launch in ["first launch", "next launch"] {
        let mut app = app();
        app.update(|cx| super::ui_state::load_for_test(ui.clone(), None, cx));
        let (frame, cx) = dashboard(&mut app, &work);
        open_first_notebook(cx);
        if launch == "first launch" {
            assert_eq!(
                in_order(cx, "row-", &names),
                newest_first,
                "a page starts newest first"
            );
            assert!(drawn(cx, "row-folder:meetings"), "and as the tree");
            click(cx, "column-0");
            click(cx, "view-list");
        }
        assert!(
            !drawn(cx, "row-folder:meetings"),
            "{launch}: the page as the list"
        );
        assert_eq!(
            in_order(cx, "row-", &names),
            by_name,
            "{launch}: the page by name"
        );
        cx.update(|window, cx| frame.update(cx, |f, cx| f.show_page(Key::Home, window, cx)));
        cx.run_until_parked();
        open_first_notebook(cx);
        assert_eq!(
            in_order(cx, "row-", &names),
            by_name,
            "{launch}: back on it, still"
        );
        click(
            cx,
            &format!("row-{}", runtime::encode_path(&work.join("alpha.org"))),
        );
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
        let drawer = "drawer-row-";
        if launch == "first launch" {
            assert_eq!(
                in_order(cx, drawer, &names),
                by_name,
                "a drawer starts by name"
            );
            click(cx, "drawer-column-0");
        }
        assert!(
            drawn(cx, "drawer-row-folder:meetings"),
            "{launch}: the drawer as the tree, apart from the page"
        );
        assert_eq!(
            in_order(cx, drawer, &names),
            last_name_first,
            "{launch}: the drawer"
        );
    }
}

fn read_note(path: &str) -> notebook::Note {
    notebook::Note {
        path: PathBuf::from(path),
        title: String::new(),
        titled: false,
        id: None,
        heading: false,
        tags: Vec::new(),
        modified: None,
        links: Vec::new(),
    }
}

fn item(entry: notebook::Entry<'_>) -> Item<'_> {
    Item {
        entry,
        under: Path::new("/n"),
    }
}
