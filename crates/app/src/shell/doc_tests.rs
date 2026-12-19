use super::notebook_page_tests::notebook;
use super::tests::{app, folder, real, set_config};
use gpui::TestAppContext;
use std::fs;
use std::path::{Path, PathBuf};
use testkit::under;

fn app_with_notebook(root: &Path) -> (TestAppContext, PathBuf) {
    let work = notebook(root);
    let app = app();
    app.update(|cx| {
        crate::init(cx);
        set_config(
            runtime::Config {
                tabs: vec![folder(work.clone())],
                ..Default::default()
            },
            cx,
        );
    });
    (app, work)
}

fn open_missing(app: &TestAppContext, path: &Path) -> Option<String> {
    let canon = runtime::CanonicalPath::resolve(path).unwrap();
    let opened = app.update(|cx| super::load_note(canon, false, cx));
    let failed = std::rc::Rc::new(std::cell::RefCell::new(None));
    let slot = failed.clone();
    app.spawn(async move |_| *slot.borrow_mut() = opened.await.err().map(|e| e.to_string()))
        .detach();
    app.run_until_parked();
    failed.take()
}

#[test]
fn a_note_opened_by_a_name_with_no_file_gets_its_file_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (app, work) = app_with_notebook(&real(&dir));
    let fresh = under(&work, "drafts/fresh.org");
    assert_eq!(open_missing(&app, &fresh), None);
    assert!(fresh.is_file(), "made, with its folder");
    assert_eq!(fs::read_to_string(&fresh).unwrap(), "");
    let twin = under(&work, "drafts/FRESH.org");
    if !twin.exists() {
        let failed = open_missing(&app, &twin);
        assert_eq!(failed.as_deref(), Some("FRESH.org is there already"));
        assert!(!twin.exists(), "no twin made");
    }
}

#[cfg(unix)]
#[test]
fn a_note_that_cannot_be_made_does_not_open_and_nothing_is_made() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let (app, work) = app_with_notebook(&real(&dir));
    symlink(work.join("nowhere"), work.join("dangling")).unwrap();
    let dangling = work.join("dangling").join("note.org");
    assert!(
        open_missing(&app, &dangling).is_some(),
        "under a dangling link"
    );
    assert!(!work.join("nowhere").exists(), "nothing made there");

    let locked = work.join("locked");
    fs::create_dir(&locked).unwrap();
    let Some(read_only) = testkit::read_only(&locked, "a note in a read-only folder") else {
        return;
    };
    let failed = ["note.org", "sub/note.org"].map(|rel| open_missing(&app, &under(&locked, rel)));
    drop(read_only);
    for (rel, failed) in ["note.org", "sub/note.org"].iter().zip(failed) {
        assert!(failed.is_some(), "{rel} in a read-only folder");
    }
    assert_eq!(fs::read_dir(&locked).unwrap().count(), 0, "nothing made");
}
