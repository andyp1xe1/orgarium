#![allow(clippy::disallowed_types, clippy::disallowed_methods, reason = "tests")]
use gpui::{AppContext, TestAppContext};
use notebook::{Link, Scope};
use runtime::{
    CanonicalPath, DiskState, DocumentStore, Input, NoteReader, Notebook, WatchEvent, WatchSource,
    hash_bytes,
};
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use testkit::under;

enum Step {
    Scan,
    Live(&'static str),
    Save(&'static str),
    Edit(&'static str),
    Move(std::path::PathBuf, std::path::PathBuf),
}

fn set_time(path: &std::path::Path, secs: u64) {
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(secs))
        .unwrap();
}

struct Opened {
    nb: gpui::Entity<Notebook>,
    store: gpui::Entity<DocumentStore>,
    live: Arc<Mutex<(u64, String)>>,
    path: CanonicalPath,
}

fn open_with_one_note(
    root: &std::path::Path,
    a: &std::path::Path,
    first: &str,
    cx: &mut TestAppContext,
) -> Opened {
    fs::write(a, first).unwrap();
    set_time(a, 1_000_000);
    let path = CanonicalPath::resolve(a).unwrap();
    let live = Arc::new(Mutex::new((0u64, first.to_owned())));
    let (r_live, s_live) = (Arc::clone(&live), Arc::clone(&live));
    let (base, registered) = (Arc::<str>::from(first), path.clone());
    let store = cx.new(|_| {
        let mut s = DocumentStore::new();
        let reader = NoteReader::new(
            move |_| Some(r_live.lock().unwrap().0),
            move |_| Some(s_live.lock().unwrap().clone()),
        );
        let hash = hash_bytes(base.as_bytes());
        s.register(
            registered,
            DiskState::Present { text: base, hash },
            0,
            reader,
        );
        s
    });
    let (_tx, rx) = async_channel::unbounded();
    let scope = Scope::Folder(root.to_path_buf());
    let source = WatchSource::Channel(rx);
    let nb = cx.update(|cx| Notebook::open(scope, store.clone(), source, cx));
    cx.run_until_parked();
    Opened {
        nb,
        store,
        live,
        path,
    }
}

async fn apply(o: &Opened, step: Step, path: &std::path::Path, cx: &mut TestAppContext) {
    match step {
        Step::Scan => {}
        Step::Live(text) => o.nb.update(cx, |n, cx| {
            _ = n.update_from_doc(&o.path, &org_syntax::parse(text), cx)
        }),
        Step::Save(text) => {
            *o.live.lock().unwrap() = (1, text.to_owned());
            o.store
                .update(cx, |s, cx| s.send(&o.path, Input::Edited { rev: 1 }, cx));
            let flush = o
                .store
                .update(cx, |s, cx| s.flush_one(&o.path, false, false, cx));
            cx.run_until_parked();
            _ = flush.await;
        }
        Step::Edit(text) => {
            fs::write(path, text).unwrap();
            set_time(path, 2_000_000);
            let changed = WatchEvent::Changed(vec![path.to_path_buf()]);
            o.nb.update(cx, |n, cx| n.dispatch_watch_event(&changed, cx));
            cx.run_until_parked();
        }
        Step::Move(from, to) => {
            fs::rename(&from, &to).unwrap();
            o.nb.update(cx, |n, cx| _ = n.record_moved(&from, &to, cx));
        }
    }
}

#[gpui::test]
async fn the_index_holds_each_note_s_modified_time_and_links_as_on_disk(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let root = runtime::canonicalize(dir.path()).unwrap();
    let (a, b, c) = (
        root.join("a.org"),
        root.join("b.org"),
        under(&root, "sub/c.org"),
    );
    fs::create_dir_all(root.join("sub")).unwrap();
    let opened = open_with_one_note(&root, &a, "#+title: A\n[[file:x.org]] [[id:X]]\n", cx);
    let file = |rel: &str| Link::File {
        path: root.join(rel),
        relative: true,
    };
    let cases = [
        (
            "scan",
            Step::Scan,
            &a,
            true,
            vec![file("x.org"), Link::Id("X".into())],
        ),
        (
            "live edit",
            Step::Live("#+title: Live\n[[y.org]]\n"),
            &a,
            false,
            vec![file("y.org")],
        ),
        (
            "save",
            Step::Save("#+title: Saved\n[[file:sub/s.org]]\n"),
            &a,
            true,
            vec![file("sub/s.org")],
        ),
        (
            "watcher edit",
            Step::Edit("#+title: E\n[[file:sub/w.org]]\n"),
            &a,
            true,
            vec![file("sub/w.org")],
        ),
        (
            "rename",
            Step::Move(a.clone(), b.clone()),
            &b,
            false,
            vec![file("sub/w.org")],
        ),
        (
            "move",
            Step::Move(b.clone(), c.clone()),
            &c,
            false,
            vec![file("sub/sub/w.org")],
        ),
    ];
    let mut last = None;
    for (label, step, path, changes, links) in cases {
        apply(&opened, step, path, cx).await;
        let snap = opened.nb.read_with(cx, |n, _| n.snapshot());
        let note = snap
            .read_so_far()
            .iter()
            .find(|n| &n.path == path && !n.heading);
        let time = note.and_then(|n| n.modified);
        let disk = fs::metadata(path).unwrap().modified().ok();
        assert_eq!(time, disk, "{label}: the index holds the time on disk");
        assert_eq!(time != last, changes, "{label}");
        let held = note.map(|n| n.links.clone()).unwrap_or_default();
        assert_eq!(held, links, "{label}: the index holds the links as written");
        last = time;
    }
}
