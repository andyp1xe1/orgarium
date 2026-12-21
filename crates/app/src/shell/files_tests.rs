use notebook::{check_name, check_title, free_path, renamed_path, same_name};
use runtime::{create_folder, create_named_note, create_untitled_note, rename_no_overwrite};
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use testkit::under;

#[test]
fn a_name_must_do_on_every_os() {
    assert_eq!(check_name("  Plans  "), Ok("Plans"));
    assert_eq!(check_name("q1.review"), Ok("q1.review"));
    for bad in [
        "", " ", ".", "..", "a/b", r"a\b", "a:b", "what?", "a*", "<a>", "a|b", "\"a\"", "end.",
        "a\tb",
    ] {
        assert!(check_name(bad).is_err(), "{bad:?}");
    }
    for kept in ["CON", "nul.org", "Com1", "lpt9.txt"] {
        assert!(check_name(kept).is_err(), "Windows keeps {kept:?}");
    }
    assert_eq!(
        check_name("console"),
        Ok("console"),
        "only the whole name before a dot"
    );
}

#[test]
fn a_note_keeps_its_org_and_a_folder_takes_the_name_as_it_is() {
    let note = Path::new("/n/work/plan.org");
    assert_eq!(
        renamed_path(note, "Q1 plan", true).unwrap(),
        Path::new("/n/work/Q1 plan.org")
    );
    assert_eq!(
        renamed_path(note, "q1.ORG", true).unwrap(),
        Path::new("/n/work/q1.ORG")
    );
    let mixed = Path::new("/n/work/Plan.Org");
    assert_eq!(
        renamed_path(mixed, "Budget", true).unwrap(),
        Path::new("/n/work/Budget.Org")
    );
    assert_eq!(
        renamed_path(mixed, "Plan", true).unwrap(),
        Path::new("/n/work/Plan.Org")
    );
    let folder = Path::new("/n/work/meetings");
    assert_eq!(
        renamed_path(folder, "calls", false).unwrap(),
        Path::new("/n/work/calls")
    );
    assert!(renamed_path(note, "a/b", true).is_err());
}

#[test]
fn a_name_held_there_is_taken_but_not_by_the_one_renamed_and_a_title_is_one_line() {
    let note = Path::new("/n/work/plan.org");
    let held = [PathBuf::from("/n/work/Standup.org"), note.to_path_buf()];
    let held = |to: &Path| held.iter().any(|h| same_name(h, to));
    let free = |name: &str, path: &Path, note: bool| free_path(path, name, note, held);
    let taken = Err("standup.org is there already".to_owned());
    assert_eq!(free("standup", note, true), taken, "whatever the case");
    assert_eq!(free("PLAN", note, true), Ok("/n/work/PLAN.org".into()));
    let new = Path::new("/n/work/_");
    assert_eq!(
        free("plan", new, true).unwrap_err(),
        "plan.org is there already"
    );
    assert_eq!(
        free("Standup.org", new, false).unwrap_err(),
        "Standup.org is there already"
    );
    assert_eq!(free("standup", new, false), Ok("/n/work/standup".into()));
    let same = |a: &str, b: &str| same_name(Path::new(a), Path::new(b));
    assert!(
        same("/n/work/a.org", "/n/work/A.ORG"),
        "names whatever the case"
    );
    assert!(
        !same("/n/work/a.org", "/n/Work/a.org"),
        "folders as they are"
    );
    assert_eq!(
        same("/n/work/a.org", r"/n\work\A.org"),
        cfg!(windows),
        "mixed separators, where they are separators"
    );
    assert_eq!(check_title("  Q1  "), Ok("Q1"));
    assert_eq!(check_title("  "), Err("A title cannot be empty.".into()));
    assert_eq!(check_title("a\nb"), Err("A title must be one line.".into()));
}

#[test]
fn a_rename_never_goes_over_a_file_but_may_change_only_the_case() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.org"), dir.path().join("b.org"));
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();
    let err = rename_no_overwrite(&a, &b).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read_to_string(&b).unwrap(), "b", "b is as it was");
    rename_no_overwrite(&a, &dir.path().join("A.org")).unwrap();
    assert_eq!(fs::read_to_string(dir.path().join("A.org")).unwrap(), "a");
}

#[test]
fn a_new_note_or_folder_takes_the_first_free_name_and_a_note_a_matching_title() {
    let dir = tempfile::tempdir().unwrap();
    let (first, first_text) = create_untitled_note(dir.path()).unwrap();
    let (second, second_text) = create_untitled_note(dir.path()).unwrap();
    assert_eq!(first, dir.path().join("Untitled.org"));
    assert_eq!(second, dir.path().join("Untitled 2.org"));
    assert_eq!(first_text, "#+title: Untitled\n\n");
    assert_eq!(second_text, "#+title: Untitled 2\n\n");
    assert_eq!(fs::read_to_string(&first).unwrap(), "#+title: Untitled\n\n");
    let (named, text) = create_named_note(dir.path(), "Sprint plan").unwrap();
    assert_eq!(named, dir.path().join("Sprint plan.org"));
    assert_eq!(text, "#+title: Sprint plan\n\n");
    assert!(
        create_named_note(dir.path(), "Sprint plan").is_err(),
        "never overwrites an existing note"
    );
    fs::write(dir.path().join("Untitled folder"), "").unwrap();
    let made = create_folder(dir.path()).unwrap();
    assert_eq!(made, dir.path().join("Untitled folder 2"));
    assert!(made.is_dir());
}

#[test]
fn a_loose_notebook_holds_only_its_note_through_a_folder_made_beside_it_and_a_rename() {
    let dir = tempfile::tempdir().unwrap();
    let folder = super::tests::real(&dir);
    let note = folder.join("loose.org");
    fs::write(&note, "#+title: Loose\n").unwrap();
    let mut app = super::tests::app();
    let scope = notebook::Scope::Loose(note.clone());
    let loose = app.update(|cx| super::registry::acquire_notebook(scope, cx));
    app.run_until_parked();
    let index = |app: &mut gpui::TestAppContext| {
        loose.read_with(app, |n, _| n.snapshot().complete().unwrap())
    };
    let files = |app: &mut gpui::TestAppContext| -> Vec<PathBuf> {
        index(app).note_files().map(Path::to_path_buf).collect()
    };
    assert_eq!(files(&mut app), std::slice::from_ref(&note));

    let made = app.update(|cx| super::files::create_folder(folder.join("beside"), cx));
    app.run_until_parked();
    assert!(made.is_ready());
    assert!(
        index(&mut app).folders().is_empty(),
        "a folder beside the note is not the loose notebook's"
    );

    let rename = |cx: &mut gpui::App| {
        super::files::rename_file(folder.clone(), note.clone(), "renamed".into(), true, cx)
    };
    let renamed = app.update(rename);
    app.run_until_parked();
    assert!(renamed.is_ready());
    assert!(folder.join("renamed.org").exists());
    assert!(
        files(&mut app).is_empty(),
        "the renamed note leaves the old loose notebook"
    );
}

#[test]
fn a_folder_moved_in_tells_every_notebook_that_holds_what_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let root = super::tests::real(&dir);
    let (nb, sub) = (root.join("nb"), root.join("sub"));
    let note = sub.join("x.org");
    fs::create_dir_all(&sub).unwrap();
    fs::write(&note, "#+title: Old\n").unwrap();
    fs::create_dir_all(nb.join("sub")).unwrap();
    fs::write(under(&nb, "sub/x.org"), "#+title: Moved\n").unwrap();
    let mut app = super::tests::app();
    let (_folder, loose) = app.update(|cx| {
        let folder = notebook::Scope::Folder(nb.clone());
        let loose = notebook::Scope::Loose(note.clone());
        let acquire = super::registry::acquire_notebook;
        (acquire(folder, cx), acquire(loose, cx))
    });
    app.run_until_parked();
    let title = |app: &mut gpui::TestAppContext| {
        let index = loose.read_with(app, |n, _| n.snapshot());
        index.title_of("file:x.org", &note)
    };
    assert_eq!(title(&mut app).as_deref(), Some("Old"));
    fs::remove_dir_all(&sub).unwrap();
    let spot = super::files::Spot::Exact(sub.clone());
    let links = runtime::Links::AsWritten;
    let moved =
        app.update(|cx| super::files::move_path(nb.clone(), nb.join("sub"), spot, links, cx));
    app.run_until_parked();
    assert!(moved.is_ready());
    assert_eq!(
        title(&mut app).as_deref(),
        Some("Moved"),
        "the loose notebook of the note that arrives reads it"
    );
}

#[test]
fn a_move_into_another_notebook_brings_the_other_files_its_rules_keep() {
    let dir = tempfile::tempdir().unwrap();
    let root = super::tests::real(&dir);
    let (work, personal) = (root.join("work"), root.join("personal"));
    fs::create_dir_all(under(&work, "trip/.cache")).unwrap();
    fs::create_dir_all(under(&work, "trip/skip")).unwrap();
    fs::create_dir_all(personal.join(".git")).unwrap();
    fs::write(personal.join(".gitignore"), "*.log\nskip/\n").unwrap();
    for name in [
        "trip/plan.org",
        "trip/map.png",
        "trip/debug.log",
        "trip/.cache/x",
        "trip/skip/x",
        "photo.jpg",
    ] {
        fs::write(work.join(name), "").unwrap();
    }
    let app = super::tests::app();
    let (_work, personal_nb) = app.update(|cx| {
        let acquire = super::registry::acquire_notebook;
        let folder = |p: &Path| notebook::Scope::Folder(p.to_path_buf());
        (acquire(folder(&work), cx), acquire(folder(&personal), cx))
    });
    app.run_until_parked();
    for name in ["trip", "photo.jpg"] {
        let spot = super::files::Spot::Exact(personal.join(name));
        let (links, from) = (runtime::Links::AsWritten, work.join(name));
        let moved = app.update(|cx| super::files::move_path(work.clone(), from, spot, links, cx));
        app.run_until_parked();
        assert!(moved.is_ready(), "{name}");
    }
    let index = personal_nb.read_with(&app, |n, _| n.snapshot().complete().unwrap());
    let mut others = index.others().to_vec();
    others.sort();
    assert_eq!(
        others,
        [personal.join("photo.jpg"), under(&personal, "trip/map.png")]
    );
    assert_eq!(index.folders(), [personal.join("trip")]);
}
