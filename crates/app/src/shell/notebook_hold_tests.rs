use super::frame::Frame;
use super::notebook_commands_tests::{page_on_plan, selected, with_page};
use super::notebook_rows::relative;
use super::notebook_tree::Key;
use super::tests::{app, real};
use gpui::{Entity, VisualTestContext};
use notebook::{Complete, Entry, Index, Listed, Progress};
use runtime::test_support::delta::change_to;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use testkit::under;

fn shown(frame: &Entity<Frame>, work: &Path, cx: &mut VisualTestContext) -> Vec<(String, String)> {
    with_page(frame, cx, |p, _| {
        let title = |path: &Path| match p.snapshot.entry(path) {
            Some(Entry::Read(n)) => n.title.clone(),
            Some(Entry::Unread(_)) => "unread".to_string(),
            None => "gone".to_string(),
        };
        (p.order.keys().iter())
            .map(|k| (relative(work, k), title(k)))
            .collect()
    })
}

fn listed(read: &Index, leave: &[&Path], add: &[&Path]) -> Arc<Index> {
    let unread = (read.listed())
        .map(|e| e.path().to_path_buf())
        .filter(|p| !leave.contains(&p.as_path()))
        .chain(add.iter().map(|p| p.to_path_buf()))
        .map(|path| Listed {
            path,
            modified: None,
        })
        .collect();
    let folders = read.folders_so_far().to_vec();
    let root = read.root().to_path_buf();
    Arc::new(Index::partial(
        root,
        Progress::Listed,
        Vec::new(),
        unread,
        folders,
        Vec::new(),
    ))
}

#[test]
fn a_shown_list_holds_its_rows_while_its_notebook_reads_again_and_then_catches_up_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app();
    let (frame, work, cx) = page_on_plan(&mut app, &real(&dir));
    with_page(&frame, cx, |p, cx| p.set_tree(false, cx));
    with_page(&frame, cx, |p, cx| {
        p.sort = (Key::Title, false);
        p.resort(cx);
    });
    cx.run_until_parked();
    let plan = runtime::encode_path(&under(&work, "meetings/plan.org"));
    with_page(&frame, cx, |p, cx| {
        p.list
            .update(cx, |l, cx| l.select(&plan.clone().into(), cx))
    });
    let before = shown(&frame, &work, cx);
    let notebook = with_page(&frame, cx, |p, _| p.notebook().clone());
    let read = notebook.read_with(cx, |n, _| n.snapshot());
    let emit = |from: &Index, to: Arc<Index>, cx: &mut VisualTestContext| {
        notebook.update(cx, |_, cx| cx.emit(change_to(from, to)));
        cx.run_until_parked();
    };

    let unread = listed(&read, &[], &[]);
    emit(&read, unread.clone(), cx);
    assert_eq!(
        shown(&frame, &work, cx),
        before,
        "nothing blanks or unreads"
    );
    assert_eq!(selected(&frame, cx), Some(plan.clone()));
    let (release, q2) = (under(&work, "release.org"), under(&work, "meetings/q2.org"));
    let changed = listed(&read, &[&release], &[&q2]);
    emit(&unread, changed.clone(), cx);
    assert_eq!(
        shown(&frame, &work, cx),
        before,
        "nor does a change while held"
    );

    fs::remove_file(&release).unwrap();
    fs::write(&q2, "#+title: Q2\n").unwrap();
    fs::write(under(&work, "meetings/standup.org"), "#+title: A standup\n").unwrap();
    let caught = Arc::new(Index::from(Complete::scan(&work)));
    emit(&changed, caught, cx);
    let caught_up = [
        ("hiring/2025/backend.org", "Interview notes"),
        ("meetings/q2.org", "Q2"),
        ("meetings/plan.org", "Quarterly planning"),
        ("meetings/standup.org", "A standup"),
    ];
    let caught_up: Vec<(String, String)> = (caught_up.iter())
        .map(|(k, t)| (k.to_string(), t.to_string()))
        .collect();
    assert_eq!(shown(&frame, &work, cx), caught_up);
    assert_eq!(selected(&frame, cx), Some(plan));
}
