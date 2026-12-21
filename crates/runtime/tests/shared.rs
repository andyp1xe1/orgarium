use notebook::{Index, Note, Scope, notes_in};
use runtime::LiveIndex;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn parsed(path: &Path, text: &str) -> Vec<Note> {
    notes_in(&org_syntax::parse(text), path)
}

fn at(index: &Index, path: &Path) -> Arc<Note> {
    let note = index.read_so_far().iter().find(|n| n.path == path);
    Arc::clone(note.expect("the note is in the index"))
}

#[test]
fn a_snapshot_shares_every_note_a_change_left_alone_with_the_one_before() {
    let root = PathBuf::from("/nb");
    let (a, b, c) = (root.join("a.org"), root.join("b.org"), root.join("c.org"));
    let mut idx = LiveIndex::new(Scope::Folder(root.clone()));
    let scan = idx.next_gen();
    let read = [
        (&a, "#+title: A\n"),
        (&b, "#+title: B\n"),
        (&c, "#+title: C\n"),
    ];
    let read = read.map(|(p, text)| (p.clone(), parsed(p, text)));
    idx.apply_changes(scan, read.into(), vec![]);
    let before = idx.snapshot();

    idx.upsert(a.clone(), parsed(&a, "#+title: A again\n"));
    idx.moved(&c, &root.join("d.org"), |_, _| true);
    let rescan = idx.next_gen();
    idx.apply_changes(
        rescan,
        vec![(b.clone(), parsed(&b, "#+title: B\n"))],
        vec![],
    );
    idx.upsert(b.clone(), parsed(&b, "#+title: B\n"));
    let after = idx.snapshot();

    assert!(
        Arc::ptr_eq(&at(&before, &b), &at(&after, &b)),
        "read again unchanged, or left alone, shared"
    );
    assert_eq!(at(&after, &a).title, "A again");
    assert!(!Arc::ptr_eq(&at(&before, &a), &at(&after, &a)));
    assert_eq!(at(&after, &root.join("d.org")).title, "C");
}
