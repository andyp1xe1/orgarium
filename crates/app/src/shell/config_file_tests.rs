use super::registry::quit_count_for_test;
use super::settings::roots;
use super::tests::{app_with, real};
use gpui::TestAppContext;
use runtime::ConfigFile;
use runtime::test_support::IoPause;
use std::fs;

#[test]
fn config_edits_asked_for_at_once_all_land_in_order_and_before_a_quit() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let folders = ["a", "b", "c"].map(|n| root.join(n));
    for f in &folders {
        fs::create_dir_all(f).unwrap();
    }
    let [a, b, c] = folders;
    let file = ConfigFile {
        path: root.join("config.toml"),
        home: Some(root.clone()),
    };
    file.add_notebook(&a).unwrap();
    let app = app_with(Some(file.clone()));
    app.update(crate::init);
    let pause = IoPause::before();
    let tasks = app.update(|cx| {
        drop(super::notebooks::list_folder(b.clone(), cx));
        let added = super::notebooks::list_folder(c.clone(), cx);
        let removed = super::notebooks::unlist(a.clone(), cx);
        super::registry::request_quit(cx);
        (added, removed)
    });
    app.run_until_parked();
    let quits = |app: &TestAppContext| app.update(|cx| quit_count_for_test(cx));
    assert_eq!(quits(&app), 0, "quit waits for the edits");
    pause.disarm();
    drop(pause);
    app.run_until_parked();
    assert!(tasks.0.is_ready() && tasks.1.is_ready());
    assert_eq!(quits(&app), 1);
    let written = file.load().unwrap();
    assert_eq!(written.notebooks().collect::<Vec<_>>(), [&b, &c]);
    assert_eq!(app.update(|cx| roots(cx)), [b, c]);
}

#[test]
fn a_quit_with_no_config_edit_waiting_does_not_read_the_config() {
    let dir = tempfile::tempdir().unwrap();
    let path = real(&dir).join("config.toml");
    let app = app_with(Some(ConfigFile { path, home: None }));
    app.update(crate::init);
    app.run_until_parked();
    let _pause = IoPause::before();
    app.update(super::registry::request_quit);
    app.run_until_parked();
    assert_eq!(app.update(|cx| quit_count_for_test(cx)), 1);
}

#[test]
fn a_config_edit_asked_for_just_before_the_last_window_closes_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let root = real(&dir);
    let folder = root.join("a");
    fs::create_dir_all(&folder).unwrap();
    let file = ConfigFile {
        path: root.join("config.toml"),
        home: Some(root),
    };
    let app = app_with(Some(file.clone()));
    app.update(crate::init);
    app.run_until_parked();
    app.update(|cx| drop(super::notebooks::list_folder(folder.clone(), cx)));
    app.quit();
    let written = file.load().unwrap();
    assert_eq!(written.notebooks().collect::<Vec<_>>(), [&folder]);
}
