use org_model::BlockKind;
use org_text::{Dir, Note, Selection, TextEditor, Unit};
use testkit::{Rng, random};

#[derive(Clone, Copy, PartialEq)]
enum Run {
    Typing { at: usize, after_space: bool },
    Backspace { at: usize },
    Delete { at: usize },
}

#[derive(Default)]
struct Snapshots {
    undo: Vec<(String, Selection)>,
    redo: Vec<(String, Selection)>,
    run: Option<Run>,
}

impl Snapshots {
    fn edit(&mut self, before: &(String, Selection), continues: bool, next: Option<Run>) {
        if !continues || self.undo.is_empty() {
            self.undo.push(before.clone());
        }
        self.redo.clear();
        self.run = next;
    }
}

enum Act {
    Type(String),
    Delete(Dir, Unit),
    Command,
    Break,
    Undo(bool),
    Redo(bool),
}

fn act(rng: &mut Rng, e: &mut TextEditor, seeds: &[String]) -> (String, Act) {
    let text = e.text().to_owned();
    let typed = |e: &mut TextEditor, s: &str| {
        e.type_text(s);
        (format!("type {s:?}"), Act::Type(s.to_owned()))
    };
    match rng.below(12) {
        0 | 1 => typed(e, ["x", "y", " ", "z", "1"][rng.below(5)]),
        2 => typed(e, &random::insertion(rng, seeds)),
        3 => {
            let dir = [Dir::Back, Dir::Forward][rng.below(2)];
            let unit = [Unit::Grapheme, Unit::Word][rng.below(2)];
            e.delete(dir, unit);
            (format!("delete {dir:?} {unit:?}"), Act::Delete(dir, unit))
        }
        4 => {
            e.enter();
            ("enter".into(), Act::Command)
        }
        5 => {
            let at = random::boundary(rng, &text);
            e.set_selection(Selection::caret(at));
            (format!("caret {at}"), Act::Break)
        }
        6 => {
            let r = random::range(rng, &text);
            let sel = Selection {
                anchor: r.start,
                head: r.end,
            };
            e.set_selection(sel);
            (format!("select {r:?}"), Act::Break)
        }
        7 => {
            let mark = ['*', '/', '~'][rng.below(3)];
            e.toggle_mark(mark);
            (format!("mark {mark}"), Act::Command)
        }
        8 => {
            let out = rng.one_in(2);
            e.indent_items(out);
            (format!("indent items, out {out}"), Act::Command)
        }
        9 => {
            e.break_undo_group();
            ("pause".into(), Act::Break)
        }
        10 => ("undo".into(), Act::Undo(e.undo())),
        _ => ("redo".into(), Act::Redo(e.redo())),
    }
}

fn backspace_command(note: &Note, at: usize) -> bool {
    let Some(i) = note.block_holding(at) else {
        return false;
    };
    let (block, lines) = note.block(i).expect("a block");
    let fence = i
        .checked_sub(1)
        .and_then(|k| note.block(k))
        .is_some_and(|(b, r)| matches!(b.kind, BlockKind::Begin(_)) && r.end + 1 == at)
        && lines.start == at;
    fence
        || match &block.kind {
            BlockKind::ListItem(item) => at == lines.start + item.indent.len() + item.marker.len(),
            BlockKind::Heading(h) => {
                let line = &note.text()[lines.clone()];
                at == lines.start + h.level + usize::from(line[h.level..].starts_with(' '))
            }
            _ => false,
        }
}

fn mark_delete_command(at: usize, before: &str, after: &str, caret: usize) -> bool {
    let tail_after = after.len().checked_sub(before.len() - at);
    let intact_tail = tail_after.is_some_and(|i| after.get(i..) == before.get(at..));
    !intact_tail && caret < at
}

fn follow(s: &mut Snapshots, act: &Act, before: (String, Selection), was: &Note, e: &TextEditor) {
    let changed = e.text() != before.0;
    let sel = before.1;
    match act {
        Act::Undo(done) => {
            assert_eq!(
                *done,
                !s.undo.is_empty(),
                "whether there was a step to undo"
            );
            if let Some(step) = s.undo.pop() {
                s.redo.push(before);
                assert_eq!((e.text(), e.sel), (step.0.as_str(), step.1), "undo");
                s.run = None;
            }
        }
        Act::Redo(done) => {
            assert_eq!(
                *done,
                !s.redo.is_empty(),
                "whether there was a step to redo"
            );
            if let Some(step) = s.redo.pop() {
                s.undo.push(before);
                assert_eq!((e.text(), e.sel), (step.0.as_str(), step.1), "redo");
                s.run = None;
            }
        }
        Act::Break => s.run = None,
        Act::Command if changed => s.edit(&before, false, None),
        Act::Command => s.run = None,
        Act::Type(_) | Act::Delete(..) if !changed => {}
        Act::Type(t) if t.contains('\n') => s.edit(&before, false, None),
        Act::Type(t) => {
            let r = sel.range();
            let at_insert = if r.is_empty() {
                e.sel.head - t.len()
            } else {
                r.start
            };
            let new_word = t.starts_with(char::is_alphanumeric);
            let continues = matches!(s.run, Some(Run::Typing { at, after_space })
                if r.is_empty() && at_insert == at && !(after_space && new_word));
            let next = Run::Typing {
                at: e.sel.head,
                after_space: t.ends_with(char::is_whitespace),
            };
            s.edit(&before, continues, Some(next));
        }
        Act::Delete(..) if !sel.is_empty() => s.edit(&before, false, None),
        Act::Delete(Dir::Back, unit) => {
            if (*unit == Unit::Grapheme && backspace_command(was, sel.head))
                || mark_delete_command(sel.head, &before.0, e.text(), e.sel.head)
            {
                return s.edit(&before, false, None);
            }
            let start = sel.head - (before.0.len() - e.text().len());
            let continues = s.run == Some(Run::Backspace { at: sel.head });
            s.edit(&before, continues, Some(Run::Backspace { at: start }));
        }
        Act::Delete(Dir::Forward, _) => {
            if mark_delete_command(sel.head, &before.0, e.text(), e.sel.head) {
                return s.edit(&before, false, None);
            }
            let continues = s.run == Some(Run::Delete { at: sel.head });
            s.edit(&before, continues, Some(Run::Delete { at: sel.head }));
        }
    }
}

#[test]
fn undo_and_redo_give_the_texts_of_whole_snapshots() {
    let seeds = testkit::seeds();
    let mut rng = Rng::new(11);
    for case in 0..testkit::cases(60, 3000) {
        let start = match rng.below(2) {
            0 => random::document(&mut rng, 12),
            _ => seeds[rng.below(seeds.len())].clone(),
        };
        let mut e = TextEditor::new(start);
        let mut s = Snapshots::default();
        let mut log = Vec::new();
        for step in 0..40 {
            let before = (e.text().to_owned(), e.sel);
            let was = Note::new(e.text());
            let (what, done) = act(&mut rng, &mut e, &seeds);
            log.push(what);
            let checked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                follow(&mut s, &done, before.clone(), &was, &e);
                let fresh = Note::new(e.text());
                assert!(*e.note.doc() == *fresh.doc(), "blocks as a fresh read");
            }));
            if checked.is_err() {
                panic!(
                    "case {case} step {step}: {log:?}\n  text before: {:?}",
                    before.0
                );
            }
        }
        let first = s.undo.first().map(|(t, _)| t.clone());
        while e.undo() {}
        assert_eq!(
            Some(e.text().to_owned()),
            first.or(Some(e.text().to_owned())),
            "case {case}: undo all the way back"
        );
    }
}

#[test]
fn a_run_of_deletes_is_one_step_wherever_its_cuts_fall() {
    type Press = (Dir, Unit);
    let rows: [(&str, &[Press], usize); 5] = [
        (
            "[[linkz|sc]] $1\n",
            &[(Dir::Forward, Unit::Word), (Dir::Forward, Unit::Word)],
            1,
        ),
        (
            "|] [[id:1][/it/]]\n",
            &[(Dir::Forward, Unit::Word), (Dir::Forward, Unit::Word)],
            1,
        ),
        (
            "ab [[l|inkz]] c\n",
            &[
                (Dir::Back, Unit::Grapheme),
                (Dir::Back, Unit::Grapheme),
                (Dir::Back, Unit::Grapheme),
            ],
            1,
        ),
        (
            "a *b*.| c\n",
            &[(Dir::Back, Unit::Grapheme), (Dir::Back, Unit::Word)],
            1,
        ),
        (
            "a *bc|* d\n",
            &[(Dir::Back, Unit::Grapheme), (Dir::Back, Unit::Grapheme)],
            2,
        ),
    ];
    let steps = rows.map(|(row, deletes, _)| {
        let caret = row.find('|').unwrap();
        let text = row.replacen('|', "", 1);
        let mut e = TextEditor::new(&text);
        e.set_selection(Selection::caret(caret));
        for &(dir, unit) in deletes {
            let before = e.text().to_owned();
            e.delete(dir, unit);
            assert_ne!(e.text(), before, "{row:?}: {dir:?} {unit:?} takes nothing");
        }
        let steps = e.undo_steps();
        while e.undo() {}
        let back = (e.text(), e.sel);
        assert_eq!(back, (text.as_str(), Selection::caret(caret)), "{row:?}");
        (row, steps)
    });
    assert_eq!(steps, rows.map(|(row, _, steps)| (row, steps)));
}

#[test]
fn a_delete_that_takes_nothing_beside_a_link_leaves_the_typing_run_open() {
    let text = "[[id:1]]";
    let start = Selection::caret(text.len());
    let mut e = TextEditor::new(text);
    e.set_selection(start);
    e.type_text("x");
    e.delete(Dir::Forward, Unit::Grapheme);
    assert_eq!((e.text(), e.sel), ("[[id:1]]x", Selection::caret(9)));
    e.type_text("y");
    assert_eq!(e.undo_steps(), 1);
    assert!(e.undo());
    assert_eq!((e.text(), e.sel), (text, start));
}

#[test]
fn an_edit_the_history_did_not_make_leaves_nothing_to_undo() {
    let mut e = TextEditor::new("one\n");
    e.set_selection(Selection::caret(3));
    e.type_text("x");
    e.note.replace(0..0, "zero ");
    assert!(!e.undo(), "the steps no longer describe the text");
    assert_eq!(e.text(), "zero onex\n");
    e.type_text("y");
    assert!(e.undo());
    assert_eq!(e.text(), "zero onex\n");
    assert!(!e.undo());
}
