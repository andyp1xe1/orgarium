//! The recent notes: newest first, each once, at most RECENT_LIMIT, through any order of opens.
use runtime::{RECENT_LIMIT, load_recent, record_recent};
use std::fs;
use std::path::PathBuf;
use testkit::{Rng, cases};

#[test]
fn a_missing_list_is_empty_and_the_first_note_creates_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("state/recent");
    assert!(load_recent(&file).unwrap().is_empty());
    let note = dir.path().join("a note.org");
    record_recent(&file, &note).unwrap();
    assert_eq!(load_recent(&file).unwrap(), [note]);
}

#[test]
fn bad_and_repeated_lines_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("recent");
    let (a, b) = (dir.path().join("a.org"), dir.path().join("b.org"));
    let enc = |p: &PathBuf| runtime::encode_path(p);
    fs::write(&file, format!("{}\n\n{}\n{}\n", enc(&a), enc(&b), enc(&a))).unwrap();
    assert_eq!(load_recent(&file).unwrap(), [a, b]);
}

/// Random opens over a few notes list what a plain list says.
#[test]
fn random_opens_list_what_a_model_lists() {
    for case in 0..cases(100) {
        let mut rng = Rng::new(case as u64);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("recent");
        let notes: Vec<PathBuf> = (0..RECENT_LIMIT + 5)
            .map(|i| dir.path().join(format!("n{i}.org")))
            .collect();
        let mut model: Vec<PathBuf> = Vec::new();
        for _ in 0..40 {
            let note = &notes[rng.below(notes.len())];
            model.retain(|p| p != note);
            model.insert(0, note.clone());
            model.truncate(RECENT_LIMIT);
            record_recent(&file, note).unwrap();
            assert_eq!(load_recent(&file).unwrap(), model, "case {case}");
        }
    }
}
