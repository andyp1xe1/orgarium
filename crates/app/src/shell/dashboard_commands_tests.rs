use super::frame::Frame;
use super::registry::{recent, set_recent_file_for_test};
use super::tests::{app_with, real};
use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px, size};
use runtime::{ConfigFile, load_recent};
use std::fs;
use std::path::{Path, PathBuf};
use testkit::under;
use ui_kit::Controls;

fn config_in(root: &Path) -> ConfigFile {
    ConfigFile {
        path: root.join("config.toml"),
        home: Some(root.to_path_buf()),
    }
}

fn dashboard<'a>(
    app: &'a mut TestAppContext,
    root: &Path,
) -> (Entity<Frame>, ConfigFile, &'a mut VisualTestContext) {
    let work = root.join("work");
    fs::create_dir_all(&work).unwrap();
    let (a, b) = (work.join("a.org"), work.join("b.org"));
    fs::write(&a, "#+title: Alpha\n").unwrap();
    fs::write(&b, "#+title: Beta\n").unwrap();
    let recent = root.join("recent");
    fs::write(&recent, format!("0\t{}\n0\t{}\n", a.display(), b.display())).unwrap();
    let config = config_in(root);
    config.add_notebook(&work).unwrap();
    app.update(|cx| {
        crate::init(cx);
        set_recent_file_for_test(recent, cx);
        let config = super::notebooks::read_config_in(Some(config.clone())).unwrap();
        super::tests::set_config(config, cx);
    });
    let (frame, cx) = app.add_window_view(Frame::dashboard);
    cx.simulate_resize(size(px(980.), px(760.)));
    cx.run_until_parked();
    (frame, config, cx)
}

fn press(cx: &mut VisualTestContext, name: &str, button: MouseButton) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let at = cx
        .update(|_, cx| Controls::get(cx, name))
        .unwrap_or_else(|| panic!("{name} is not drawn"));
    cx.simulate_mouse_down(at.center(), button, Modifiers::none());
    cx.simulate_mouse_up(at.center(), button, Modifiers::none());
    cx.run_until_parked();
}

fn row(list: &str, path: &Path) -> String {
    format!("{list}-row-{}", runtime::encode_path(path))
}

fn listed(config: &ConfigFile) -> Vec<(PathBuf, Option<String>)> {
    let tabs = config.load().unwrap().tabs;
    let notebooks = tabs
        .iter()
        .filter_map(|t| Some((t.root()?.to_path_buf(), t.look().name.clone())));
    notebooks.collect()
}

fn tab(root: &Path) -> String {
    format!("tab-{}", runtime::encode_path(root))
}

#[test]
fn a_recent_note_s_x_and_a_notebook_s_tab_menu_take_them_off_their_lists_and_leave_the_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app_with(Some(config_in(&root)));
    let (frame, config, cx) = dashboard(&mut app, &root);
    let place = |cx: &mut VisualTestContext| {
        frame.read_with(cx, |f, cx| match &f.shown {
            super::frame::Shown::Dashboard(d) => {
                d.read(cx).shown().next().unwrap().notebook.clone()
            }
            _ => panic!("the window shows Home"),
        })
    };
    let a = under(&root, "work/a.org");
    press(
        cx,
        &format!("{}-remove", row("recent", &a)),
        MouseButton::Left,
    );
    let paths: Vec<PathBuf> = cx.update(|_, cx| recent(cx).0.into_iter().map(|n| n.path).collect());
    assert_eq!(paths, [under(&root, "work/b.org")]);
    let kept = load_recent(&root.join("recent")).unwrap().0;
    assert_eq!(kept.len(), 1, "and the list on disk");
    assert!(a.exists(), "the note itself stays");

    let work = root.join("work");
    assert_eq!(place(cx), "work", "Home names the note's notebook");
    press(cx, &tab(&work), MouseButton::Right);
    press(cx, "menu-Remove from notebooks", MouseButton::Left);
    assert!(listed(&config).is_empty());
    let folder = super::shown::folder(&work, notebook::home_dir().as_deref());
    assert_eq!(
        place(cx),
        folder,
        "and its folder once the notebook is gone"
    );
    fs::create_dir_all(work.join(".git")).unwrap();
    let named = |look| runtime::Config {
        tabs: vec![runtime::Tab::Notebook {
            root: work.clone(),
            look,
        }],
        ..Default::default()
    };
    let look = runtime::Look {
        name: Some("Projects".into()),
        ..Default::default()
    };
    cx.update(|_, cx| super::tests::set_config(named(look), cx));
    cx.run_until_parked();
    assert_eq!(place(cx), "Projects", "or its tab's name once listed again");
    cx.update(|_, cx| super::tests::set_config(Default::default(), cx));
    cx.run_until_parked();
    assert_eq!(place(cx), "work", "or the repository that holds it");
    assert!(work.join("a.org").exists(), "its notes stay");
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(
        cx.update(|_, cx| Controls::get(cx, &tab(&work))).is_none(),
        "and its tab is gone"
    );
}

#[test]
fn removing_a_notebook_s_tab_leaves_the_view_of_it_that_was_open() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app_with(Some(config_in(&root)));
    let (frame, config, cx) = dashboard(&mut app, &root);
    let work = root.join("work");
    let query = runtime::Query {
        sources: runtime::Sources::Folders(vec![work.join("a")]),
        filter: None,
    };
    config
        .add_view("a", &query, None, &Default::default())
        .unwrap();
    let read = super::notebooks::read_config_in(Some(config.clone())).unwrap();
    cx.update(|_, cx| super::tests::set_config(read, cx));
    let view = runtime::spine::Key::View("a".into());
    cx.update(|window, cx| frame.update(cx, |f, cx| f.show_page(view.clone(), window, cx)));
    cx.run_until_parked();
    let lit = |cx: &mut VisualTestContext| frame.read_with(cx, |f, cx| f.lit(cx));
    assert_eq!(lit(cx), view);
    press(cx, &tab(&work), MouseButton::Right);
    press(cx, "menu-Remove from notebooks", MouseButton::Left);
    assert_eq!(lit(cx), runtime::spine::Key::Home, "the view went with it");
    let chosen = frame.read_with(cx, |f, _| f.drawer.chosen.clone());
    assert_ne!(chosen, view);
}

#[test]
fn home_draws_a_note_its_notebook_has_read_from_the_index_not_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let mut app = app_with(Some(config_in(&root)));
    let (frame, _, cx) = dashboard(&mut app, &root);
    let work = root.join("work");
    let show = |key: runtime::spine::Key, cx: &mut VisualTestContext| {
        cx.update(|window, cx| frame.update(cx, |f, cx| f.show_page(key, window, cx)));
        cx.run_until_parked();
    };
    show(runtime::spine::Key::Notebook(work.clone()), cx);
    fs::write(work.join("b.org"), "#+title: Beta on disk\n").unwrap();
    show(runtime::spine::Key::Home, cx);
    let titles = frame.read_with(cx, |f, cx| match &f.shown {
        super::frame::Shown::Dashboard(d) => {
            d.read(cx).shown().map(|e| e.name()).collect::<Vec<_>>()
        }
        _ => panic!("the window shows Home"),
    });
    assert_eq!(titles, ["Alpha", "Beta"], "the index's, with no file read");
}
