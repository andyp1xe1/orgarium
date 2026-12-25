#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use runtime::{CanonicalPath, InstanceRole, Request, SingleInstance};
use std::fs;
use std::time::{Duration, Instant};

fn recv(rx: &async_channel::Receiver<Request>) -> Request {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if let Ok(r) = rx.try_recv() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for a request");
}

fn recv_path(rx: &async_channel::Receiver<Request>) -> CanonicalPath {
    match recv(rx) {
        Request::Open(path) => path,
        other => panic!("expected a note to open, got {other:?}"),
    }
}

#[test]
fn secondary_launch_hands_off_all_paths_in_one_request_and_releases_lock_on_drop() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let a = root.join("a.org");
    let b = root.join("b.org");
    let c = root.join("c.org");
    fs::write(&a, "a").unwrap();
    fs::write(&b, "b").unwrap();
    fs::write(&c, "c").unwrap();
    let pa = CanonicalPath::resolve(&a).unwrap();
    let pb = CanonicalPath::resolve(&b).unwrap();
    let pc = CanonicalPath::resolve(&c).unwrap();

    let (guard, incoming) = match SingleInstance::acquire_in(&root, std::slice::from_ref(&pa)) {
        InstanceRole::Primary { guard, incoming } => (guard, incoming),
        _ => panic!("first launch must become primary"),
    };

    assert!(matches!(
        SingleInstance::acquire_in(&root, &[pb.clone(), pc.clone()]),
        InstanceRole::HandedOff
    ));
    assert_eq!(recv_path(&incoming), pb);
    assert_eq!(recv_path(&incoming), pc);

    drop(guard);
    assert!(matches!(
        SingleInstance::acquire_in(&root, &[pa]),
        InstanceRole::Primary { .. }
    ));
}

#[cfg(unix)]
#[test]
fn ipc_hands_off_paths_with_newlines_tabs_and_non_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let mut names = vec![root.join("line1\nline2\t%20.org")];
    if !cfg!(target_os = "macos") {
        names.push(root.join(OsStr::from_bytes(b"raw_\xff\xfe.org")));
    }
    let paths: Vec<CanonicalPath> = names
        .iter()
        .map(|p| {
            fs::write(p, "x").unwrap();
            CanonicalPath::resolve(p).unwrap()
        })
        .collect();

    let (_guard, incoming) = match SingleInstance::acquire_in(&root, &[]) {
        InstanceRole::Primary { guard, incoming } => (guard, incoming),
        _ => panic!("must become primary"),
    };
    assert!(matches!(
        SingleInstance::acquire_in(&root, &paths),
        InstanceRole::HandedOff
    ));
    for p in paths {
        assert_eq!(recv_path(&incoming), p);
    }
}

#[test]
fn drop_joins_listener_before_releasing_lock_so_next_primary_keeps_socket() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let note = root.join("note.org");
    fs::write(&note, "hi").unwrap();
    let p = CanonicalPath::resolve(&note).unwrap();

    for _ in 0..20 {
        let (guard, incoming) = match SingleInstance::acquire_in(&root, std::slice::from_ref(&p)) {
            InstanceRole::Primary { guard, incoming } => (guard, incoming),
            _ => panic!("must become primary after prior guard dropped"),
        };
        assert!(matches!(
            SingleInstance::acquire_in(&root, std::slice::from_ref(&p)),
            InstanceRole::HandedOff
        ));
        assert_eq!(recv_path(&incoming), p);
        drop(guard);
    }
}

#[test]
fn a_launch_right_after_quitting_becomes_primary_while_the_old_pipe_drains() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (guard, incoming) = match SingleInstance::acquire_in(&root, &[]) {
        InstanceRole::Primary { guard, incoming } => (guard, incoming),
        _ => panic!("first launch must become primary"),
    };
    let client = runtime::test_support::unread_request(&root);
    assert_eq!(recv(&incoming), Request::Show);
    drop(guard);
    let reader = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        runtime::test_support::read_reply(client)
    });
    let role = SingleInstance::acquire_in(&root, &[]);
    assert_eq!(reader.join().unwrap(), "ok\n");
    assert!(matches!(role, InstanceRole::Primary { .. }));
}

#[cfg(unix)]
#[test]
fn stalled_ipc_server_times_out_within_deadline() {
    use std::fs::OpenOptions;
    use std::os::unix::net::UnixListener;

    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let note = root.join("note.org");
    fs::write(&note, "hi").unwrap();
    let p = CanonicalPath::resolve(&note).unwrap();

    let lock = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(root.join("orgarium.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let listener = UnixListener::bind(root.join("orgarium.sock")).unwrap();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let _conn = listener.accept();
        let _ = done_rx.recv_timeout(Duration::from_secs(3));
    });

    let (res_tx, res_rx) = std::sync::mpsc::channel();
    let root_c = root.clone();
    std::thread::spawn(move || {
        let role = SingleInstance::acquire_in(&root_c, &[p]);
        let _ = res_tx.send(matches!(role, InstanceRole::Standalone));
    });

    let got = res_rx.recv_timeout(Duration::from_millis(2500));
    let _ = done_tx.send(());
    let _ = server.join();
    drop(lock);
    assert_eq!(got, Ok(true), "stalled server must time out to Standalone");
}

#[test]
fn open_in_running_hands_off_without_taking_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let a = root.join("a.org");
    fs::write(&a, "a").unwrap();
    let pa = CanonicalPath::resolve(&a).unwrap();

    let started = Instant::now();
    assert!(!SingleInstance::open_in_running_in(
        &root,
        std::slice::from_ref(&pa)
    ));
    assert!(
        started.elapsed() < Duration::from_millis(400),
        "no app: fail at once"
    );
    assert!(
        matches!(
            SingleInstance::acquire_in(&root, &[]),
            InstanceRole::Primary { .. }
        ),
        "a failed hand-off leaves the lock free"
    );

    let (_guard, incoming) = match SingleInstance::acquire_in(&root, &[]) {
        InstanceRole::Primary { guard, incoming } => (guard, incoming),
        _ => panic!("must become primary"),
    };
    assert!(
        SingleInstance::open_in_running_in(&root, &[]),
        "an empty hand-off reaches the app"
    );
    assert_eq!(recv(&incoming), Request::Show, "which shows the dashboard");
    assert!(SingleInstance::open_in_running_in(
        &root,
        std::slice::from_ref(&pa)
    ));
    assert_eq!(recv_path(&incoming), pa);
}

#[test]
fn the_app_answers_ready_only_once_marked() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    assert!(!SingleInstance::is_ready_in(&root), "no app");

    let (guard, _incoming) = match SingleInstance::acquire_in(&root, &[]) {
        InstanceRole::Primary { guard, incoming } => (guard, incoming),
        _ => panic!("must become primary"),
    };
    assert!(
        !SingleInstance::is_ready_in(&root),
        "listening but still starting"
    );
    guard.mark_ready();
    assert!(SingleInstance::is_ready_in(&root));
}

#[test]
fn show_and_quit_reach_the_running_app() {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    assert!(!SingleInstance::ask_to_quit_in(&root), "no app");
    let (_guard, incoming) = match SingleInstance::acquire_in(&root, &[]) {
        InstanceRole::Primary { guard, incoming } => (guard, incoming),
        _ => panic!("must become primary"),
    };
    assert!(matches!(
        SingleInstance::acquire_in(&root, &[]),
        InstanceRole::HandedOff
    ));
    assert_eq!(recv(&incoming), Request::Show);
    assert!(incoming.try_recv().is_err(), "and nothing else");
    assert!(SingleInstance::ask_to_quit_in(&root));
    assert_eq!(recv(&incoming), Request::Quit);
}
