use org_text::{LinkEdit, LinkQueryKind, Selection, TextEditor};
use std::path::Path;
use testkit::under;

fn selecting(text: &str, selected: &str) -> TextEditor {
    let mut e = TextEditor::new(text);
    let start = text.find(selected).unwrap();
    e.set_selection(Selection {
        anchor: start,
        head: start + selected.len(),
    });
    e
}

#[test]
fn a_selection_in_a_link_selects_its_target_in_place() {
    let text = "Read the [[id:old][manual]] now.\n";
    let target_start = text.find("id:old").unwrap();
    for selected in ["manual", "anu", "id:old", "old", "[[id:old][manual]]"] {
        let mut e = selecting(text, selected);
        assert!(e.edit_link_in_place(), "{selected}");
        assert_eq!(
            e.sel,
            Selection {
                anchor: target_start,
                head: target_start + "id:old".len(),
            },
            "{selected}"
        );
        e.type_text("id:new");
        assert_eq!(e.text(), "Read the [[id:new][manual]] now.\n", "{selected}");
    }
}

#[test]
fn a_selection_over_link_syntax_is_refused() {
    let text = "Read the [[id:old][manual]] now, [[id:b][b]].\n";
    for selected in [
        "the [[id:old][man",
        "manual]] now",
        "[[id:old]",
        "the [[id:old][manual]]",
        "manual]] now, [[id:b][b",
    ] {
        let mut e = selecting(text, selected);
        assert!(e.link_edit().is_none(), "{selected}");
        assert!(!e.edit_link_in_place(), "{selected}");
        assert_eq!(e.text(), text, "{selected}");
    }
    let mut e = selecting(text, "now");
    assert!(matches!(e.link_edit(), Some(LinkEdit::Wrap(_))));
    assert!(e.edit_link_in_place());
    assert!(e.text().contains("[[][now]]"), "{}", e.text());
    assert!(e.in_empty_link());
    let before = e.text().to_owned();
    assert!(
        e.edit_link_in_place(),
        "repeating in empty link does not nest"
    );
    assert_eq!(e.text(), before);
    e.type_text("id:now");
    assert!(e.text().contains("[[id:now][now]]"), "{}", e.text());
}

#[test]
fn editing_plain_unlabelled_and_empty_links_in_place() {
    let mut e = selecting("See https://x.org/a now.\n", "x.org");
    e.set_selection(Selection::caret(e.sel.anchor));
    assert!(e.edit_link_in_place());
    assert_eq!(&e.text()[e.sel.range()], "https://x.org/a");
    e.type_text("https://y.org/b");
    assert_eq!(e.text(), "See https://y.org/b now.\n");

    let mut e = selecting("See [[id:old]] now.\n", "old");
    e.set_selection(Selection::caret(e.sel.anchor));
    assert!(e.edit_link_in_place());
    assert_eq!(&e.text()[e.sel.range()], "id:old");
    e.type_text("id:new");
    assert_eq!(e.text(), "See [[id:new]] now.\n");

    let mut e = TextEditor::new("Here\n");
    e.set_selection(Selection::caret(2));
    assert!(e.edit_link_in_place());
    assert_eq!(e.text(), "He[[]]re\n");
    assert_eq!(e.sel, Selection::caret(4));
    assert!(e.in_empty_link());
    assert!(e.edit_link_in_place());
    assert_eq!(e.text(), "He[[]]re\n", "does not nest empty brackets");
    e.type_text("id:x");
    assert_eq!(e.text(), "He[[id:x]]re\n");
}

#[test]
fn link_query_covers_open_empty_and_in_bracket_targets() {
    let mut e = TextEditor::new("See [[ca\n");
    e.set_selection(Selection::caret(8));
    let q = e.link_query().expect("open query");
    assert_eq!(&e.text()[q.query.clone()], "ca");
    assert!(matches!(q.kind, LinkQueryKind::Open(_)));
    e.complete_link(&q, "id:cave", "Cave");
    assert_eq!(e.text(), "See [[id:cave][Cave]]\n");

    let mut e = TextEditor::new("Read [[pack][the plan]] now.\n");
    e.set_selection(Selection::caret(e.text().find("][").unwrap()));
    let q = e.link_query().expect("in-bracket target query");
    assert_eq!(&e.text()[q.query.clone()], "pack");
    assert!(matches!(
        q.kind,
        LinkQueryKind::Target {
            has_label: true,
            ..
        }
    ));
    e.complete_link(&q, "id:pack", "Packing");
    assert_eq!(e.text(), "Read [[id:pack][the plan]] now.\n");
    assert_eq!(e.sel, Selection::caret(e.text().find(" now").unwrap()));

    let mut e = TextEditor::new("Read [[pack]] now.\n");
    e.set_selection(Selection::caret(e.text().find("]]").unwrap()));
    let q = e.link_query().expect("unlabelled target query");
    assert!(matches!(
        q.kind,
        LinkQueryKind::Target {
            has_label: false,
            ..
        }
    ));
    e.complete_link(&q, "id:pack", "Packing");
    assert_eq!(e.text(), "Read [[id:pack][Packing]] now.\n");

    let mut e = TextEditor::new("Read [[id:abc][the plan]] now.\n");
    e.set_selection(Selection::caret(e.text().find("abc").unwrap()));
    assert!(
        e.link_query().is_none(),
        "scheme target is not a note query"
    );
    e.set_selection(Selection::caret(e.text().find("plan").unwrap()));
    assert!(e.link_query().is_none(), "label is not a target query");

    let mut e = TextEditor::new("Read ~[[pack][the plan]]~ now.\n");
    e.set_selection(Selection::caret(e.text().find("pack").unwrap() + 2));
    assert!(e.link_query().is_none(), "literal code has no link query");

    let mut e = TextEditor::new("λa\n");
    e.set_selection(Selection::caret("λa".len()));
    assert!(
        e.link_query().is_none(),
        "multibyte text before caret is safe"
    );
    assert!(!e.in_empty_link());
}

/// Labels Org writes with no `]]` left; it leaves one in a run of three, as in `a]]]b`.
const LABELS: [&str; 6] = ["Plans", "Plans [Q4]", "a]]b", "[x]", "a]", "]]"];

#[test]
fn every_short_label_reads_back_as_one_link_with_that_label() {
    let alphabet = ['a', ']', '[', ' '];
    let mut labels = vec![String::new()];
    for _ in 0..5 {
        let longer: Vec<String> = labels
            .iter()
            .flat_map(|l| alphabet.iter().map(move |c| format!("{l}{c}")))
            .collect();
        labels.extend(longer);
    }
    labels.sort();
    labels.dedup();
    for label in labels.iter().filter(|l| !l.is_empty()) {
        let mut e = TextEditor::new("\n");
        e.insert_link(0..0, "id:x", label);
        let written = e.text()[..e.text().len() - 1].to_owned();
        assert!(!written[2..written.len() - 2].contains("]]"), "{written:?}");
        let link = e
            .link_at(1)
            .unwrap_or_else(|| panic!("{label:?}: no link in {written:?}"));
        assert_eq!(link.range, 0..written.len(), "{label:?} as {written:?}");
        assert_eq!(link.target, "id:x");
        let shown = e.text()[link.label.unwrap()].replace('\u{200B}', "");
        assert_eq!(&shown, label, "{written:?}");
    }
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_a_label_is_written_as_org_link_make_string_writes_it() {
    let emacs = match testkit::emacs::Emacs::find() {
        Ok(e) => e,
        Err(why) => return testkit::skipped("org-link-make-string", &why),
    };
    let docs: Vec<String> = LABELS.iter().map(|l| format!("id:x\n{l}")).collect();
    let docs: Vec<&str> = docs.iter().map(String::as_str).collect();
    let script = under(Path::new(env!("CARGO_MANIFEST_DIR")), "tests/link.el");
    let (_, theirs) = emacs.run(&script, &docs);
    for (label, org) in LABELS.iter().zip(theirs) {
        let mut e = TextEditor::new("");
        e.insert_link(0..0, "id:x", label);
        assert_eq!(e.text(), org, "{label}");
    }
}

fn link_at(e: &TextEditor, needle: &str) -> (String, String) {
    let link = e
        .link_at(e.text().find(needle).unwrap() + 1)
        .expect("a link");
    (e.text()[link.range].to_owned(), link.target)
}

#[test]
fn a_bracket_links_target_is_escaped_and_reads_back_as_written() {
    for target in ["file:a b.org", "file:a[1].org", "id:x]y", "file:c:\\dir\\"] {
        let mut e = TextEditor::new("Read [[old][the plan]] now.\n");
        e.set_selection(Selection::caret(e.text().find("][").unwrap()));
        let q = e.link_query().expect("in-bracket query");
        e.complete_link(&q, target, "Plan");
        assert_eq!(link_at(&e, "[[").1, target, "{:?}", e.text());
        assert!(e.text().contains("][the plan]]"), "{:?}", e.text());
    }
}
