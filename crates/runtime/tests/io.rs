use runtime::{
    CanonicalPath, DiskState, compare_and_write, create_empty_note, create_folder,
    create_named_note, create_untitled_note, hash_bytes, is_gone, move_free, read_existing,
    read_note, rename_no_overwrite, write_state,
};
use std::fs;
use std::io::ErrorKind;
use std::sync::Arc;
use testkit::under;

#[test]
fn compare_and_write_detects_external_changes_and_leaves_disk_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = CanonicalPath::resolve(&dir.path().join("note.org")).unwrap();

    let h1 = compare_and_write(&path, None, "v1").unwrap().unwrap();
    assert_eq!(fs::read_to_string(path.as_path()).unwrap(), "v1");

    fs::write(path.as_path(), "external").unwrap();
    let check = compare_and_write(&path, Some(h1), "v2").unwrap();
    assert_eq!(
        check,
        Err(DiskState::Present {
            text: Arc::from("external"),
            hash: hash_bytes(b"external"),
        })
    );
    assert_eq!(fs::read_to_string(path.as_path()).unwrap(), "external");

    fs::remove_file(path.as_path()).unwrap();
    let deleted = compare_and_write(&path, Some(h1), "v2").unwrap();
    assert_eq!(deleted, Err(DiskState::Missing));
}

#[test]
fn a_disk_that_already_holds_the_text_is_a_write_done() {
    let dir = tempfile::tempdir().unwrap();
    let path = CanonicalPath::resolve(&dir.path().join("note.org")).unwrap();
    fs::write(path.as_path(), "mine").unwrap();
    let done = Ok(hash_bytes(b"mine"));
    assert_eq!(
        compare_and_write(&path, Some(hash_bytes(b"old")), "mine").unwrap(),
        done
    );
    assert_eq!(compare_and_write(&path, None, "mine").unwrap(), done);
}

#[test]
fn missing_base_uses_no_replace_semantics_when_file_already_exists() {
    let dir = tempfile::tempdir().unwrap();
    let path = CanonicalPath::resolve(&dir.path().join("new.org")).unwrap();
    fs::write(path.as_path(), "created externally").unwrap();

    let res = compare_and_write(&path, None, "mine").unwrap();
    assert_eq!(
        res,
        Err(DiskState::Present {
            text: Arc::from("created externally"),
            hash: hash_bytes(b"created externally"),
        })
    );
    assert_eq!(
        fs::read_to_string(path.as_path()).unwrap(),
        "created externally"
    );
}

#[cfg(unix)]
#[test]
fn save_preserves_unix_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = CanonicalPath::resolve(&dir.path().join("secret.org")).unwrap();
    fs::write(path.as_path(), "v1").unwrap();
    fs::set_permissions(path.as_path(), fs::Permissions::from_mode(0o600)).unwrap();

    let res = compare_and_write(&path, Some(hash_bytes(b"v1")), "v2").unwrap();
    assert!(res.is_ok());
    let mode = fs::metadata(path.as_path()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "compare_and_write must preserve file mode");

    runtime::atomic_write(path.as_path(), b"v3").unwrap();
    let mode2 = fs::metadata(path.as_path()).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode2, 0o600, "atomic_write must preserve file mode");
}

#[test]
fn exclusive_temp_creation_retries_past_existing_temp_files() {
    let dir = tempfile::tempdir().unwrap();
    let pid = std::process::id();
    for seq in 1..20 {
        fs::write(
            dir.path().join(format!(".orgarium.{pid}.{seq}.tmp")),
            "busy",
        )
        .unwrap();
    }
    let path = CanonicalPath::resolve(&dir.path().join("note.org")).unwrap();
    let res = compare_and_write(&path, None, "hello").unwrap();
    assert!(res.is_ok());
    assert_eq!(fs::read_to_string(path.as_path()).unwrap(), "hello");
    assert_eq!(
        fs::read_to_string(dir.path().join(format!(".orgarium.{pid}.1.tmp"))).unwrap(),
        "busy"
    );
}

#[test]
fn invalid_utf8_fails_consistently_across_reads_and_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = CanonicalPath::resolve(&dir.path().join("bad.org")).unwrap();
    let bad = [0xff, 0xfe, 0x00];
    fs::write(path.as_path(), bad).unwrap();

    let existing_err = read_existing(&path).unwrap_err();
    let note_err = read_note(&path).unwrap_err();
    let update_err = compare_and_write(&path, Some(hash_bytes(b"v1")), "mine").unwrap_err();
    let create_err = compare_and_write(&path, None, "mine").unwrap_err();

    for err in [&existing_err, &note_err, &update_err, &create_err] {
        assert_eq!(err.kind(), ErrorKind::InvalidData);
    }
    assert_eq!(fs::read(path.as_path()).unwrap(), bad);
}

#[test]
fn a_state_file_is_written_into_a_folder_made_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = under(dir.path(), "state/orgarium/ui");
    assert!(is_gone(&file));
    write_state(&file, b"one").unwrap();
    write_state(&file, b"two").unwrap();
    assert!(!is_gone(&file));
    assert_eq!(fs::read_to_string(&file).unwrap(), "two");
}

#[test]
fn an_empty_note_is_made_with_its_folders_and_never_over_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let path = under(dir.path(), "a/b/new.org");
    create_empty_note(&path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "");
    fs::write(&path, "kept").unwrap();
    create_empty_note(&path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "kept");
    let up = under(dir.path(), "gone/../c/new.org");
    create_empty_note(&up).unwrap();
    assert!(under(dir.path(), "c/new.org").is_file());
}

#[test]
#[allow(clippy::disallowed_methods, reason = "a race needs real threads")]
fn creators_racing_for_the_same_new_folders_all_succeed() {
    let dir = tempfile::tempdir().unwrap();
    for round in 0..40 {
        let base = dir.path().join(format!("r{round}/deep/er"));
        let start = Arc::new(std::sync::Barrier::new(6));
        let racers: Vec<_> = (0..6)
            .map(|n| {
                let (start, base) = (start.clone(), base.clone());
                std::thread::spawn(move || {
                    start.wait();
                    match n % 2 {
                        0 => create_empty_note(&base.join("same.org")).map_err(|e| e.to_string()),
                        _ => create_named_note(&base, &format!("n{n}")).map(drop),
                    }
                })
            })
            .collect();
        for racer in racers {
            assert_eq!(racer.join().unwrap(), Ok(()), "round {round}");
        }
    }
}

#[test]
fn creators_make_no_case_twin_of_a_note_or_of_any_folder_they_make() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir_all(under(d, "Work/Sub")).unwrap();
    fs::write(d.join("Note.org"), "kept").unwrap();
    let names = |at: &str| {
        let mut names: Vec<_> = fs::read_dir(d.join(at))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    if fs::symlink_metadata(d.join("NOTE.org")).is_ok() {
        create_empty_note(&d.join("note.org")).unwrap();
        assert_eq!(fs::read_to_string(d.join("Note.org")).unwrap(), "kept");
        return;
    }
    let empty = |at: &str| create_empty_note(&d.join(at)).map_err(|e| e.to_string());
    let named = |at: &str| create_named_note(&d.join(at), "new").map(drop);
    for (made, taken) in [
        (empty("note.org"), "note.org"),
        (empty("work/new.org"), "work"),
        (empty("work/more/new.org"), "work"),
        (empty("Work/sub/more/new.org"), "sub"),
        (named("work"), "work"),
        (named("Work/sub/more"), "sub"),
    ] {
        assert_eq!(made, Err(format!("{taken} is there already")));
    }
    assert_eq!(names("."), ["Note.org", "Work"]);
    assert_eq!(names("Work"), ["Sub"]);
    assert!(names("Work/Sub").is_empty());
}

#[test]
fn a_path_under_a_file_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("was-a-folder");
    fs::write(&file, "").unwrap();
    assert!(is_gone(&file.join("note.org")));
}

#[test]
fn create_and_rename_refuse_a_case_twin_and_allow_changing_only_a_file_s_own_case() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let (a, b) = (d.join("a.org"), d.join("Standup.org"));
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();

    assert_eq!(
        create_named_note(d, "standup").unwrap_err(),
        "standup.org is there already"
    );
    let err = rename_no_overwrite(&a, &d.join("standup.org")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::AlreadyExists);
    assert_eq!(err.to_string(), "standup.org is there already");

    rename_no_overwrite(&a, &d.join("A.org")).unwrap();
    assert_eq!(fs::read_to_string(d.join("A.org")).unwrap(), "a");

    let twin = d.join("twin.org");
    let upper = d.join("TWIN.org");
    fs::write(&twin, "low").unwrap();
    if fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&upper)
        .is_ok()
    {
        fs::write(&upper, "up").unwrap();
        let err = rename_no_overwrite(&twin, &upper).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(err.to_string(), "TWIN.org is there already");
        assert_eq!(fs::read_to_string(&upper).unwrap(), "up");
    } else {
        rename_no_overwrite(&d.join("Twin.org"), &upper).unwrap();
        assert_eq!(fs::read_to_string(&upper).unwrap(), "low");
    }
}

#[cfg(unix)]
#[test]
fn create_and_rename_refuse_a_broken_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let link = d.join("Dead.org");
    let src = d.join("a.org");
    std::os::unix::fs::symlink(d.join("missing.org"), &link).unwrap();
    fs::write(&src, "a").unwrap();

    assert_eq!(
        create_named_note(d, "Dead").unwrap_err(),
        "Dead.org is there already"
    );
    assert_eq!(
        create_named_note(d, "dead").unwrap_err(),
        "dead.org is there already"
    );
    for target in ["Dead.org", "dead.org"] {
        let err = rename_no_overwrite(&src, &d.join(target)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists, "{target}");
        assert_eq!(err.to_string(), format!("{target} is there already"));
    }
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn free_name_creators_skip_case_twins() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    fs::create_dir(d.join("untitled folder")).unwrap();
    fs::create_dir(d.join("UNTITLED FOLDER 2")).unwrap();
    let folder = create_folder(d).unwrap();
    assert_eq!(folder, d.join("Untitled folder 3"));
    assert!(folder.is_dir());

    fs::write(d.join("untitled.org"), "old").unwrap();
    let (note, _) = create_untitled_note(d).unwrap();
    assert_eq!(note, d.join("Untitled 2.org"));
    assert_eq!(fs::read_to_string(d.join("untitled.org")).unwrap(), "old");

    fs::create_dir(d.join("sub")).unwrap();
    let src = under(d, "sub/Plan.org");
    fs::write(&src, "moved").unwrap();
    fs::write(d.join("plan.org"), "one").unwrap();
    fs::write(d.join("PLAN 2.org"), "two").unwrap();
    let landed = move_free(&src, d).unwrap();
    assert_eq!(landed, d.join("Plan 3.org"));
    assert_eq!(fs::read_to_string(&landed).unwrap(), "moved");
}

#[cfg(unix)]
#[test]
fn an_empty_note_that_cannot_be_made_is_an_error_and_leaves_nothing() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    symlink(d.join("nowhere"), d.join("dangling")).unwrap();
    assert!(create_empty_note(&d.join("dangling").join("note.org")).is_err());
    assert!(!d.join("nowhere").exists(), "nothing made behind the link");

    let locked = d.join("locked");
    fs::create_dir(&locked).unwrap();
    let mode = |m| fs::set_permissions(&locked, fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    if fs::write(locked.join("probe"), "").is_ok() {
        mode(0o755);
        let why = "this user writes through a read-only folder";
        return testkit::skipped("a note in a read-only folder", why);
    }
    let made = [
        create_empty_note(&locked.join("note.org")),
        create_empty_note(&locked.join("sub").join("note.org")),
    ];
    mode(0o755);
    for made in made {
        assert_eq!(made.unwrap_err().kind(), ErrorKind::PermissionDenied);
    }
    assert_eq!(fs::read_dir(&locked).unwrap().count(), 0, "nothing made");
}
