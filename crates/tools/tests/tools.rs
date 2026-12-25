use org_model::Moment;
use org_text::Note;
use org_tools::{Action, Edit};

fn now() -> Moment {
    Moment {
        date: chrono::NaiveDate::from_ymd_opt(2026, 12, 19).unwrap(),
        time: None,
        until: None,
    }
}

fn applied(text: &str, edits: &[Edit]) -> String {
    let mut out = text.to_owned();
    for e in edits.iter().rev() {
        out.replace_range(e.range.clone(), &e.text);
    }
    out
}

#[test]
fn an_outline_nests_sections_and_ends_each_at_the_next_peer() {
    let text = "intro\n* A <2026-12-19 Sat>\n** B\nbody\n* TODO C\n";
    let top = org_tools::outline(&Note::new(text));
    let shape: Vec<_> = top
        .iter()
        .map(|s| {
            (
                s.title.as_str(),
                s.keyword.as_deref(),
                &text[s.range.clone()],
                s.children.len(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (
                "A <2026-12-19 Sat>",
                None,
                "* A <2026-12-19 Sat>\n** B\nbody\n",
                1
            ),
            ("C", Some("TODO"), "* TODO C\n", 0),
        ]
    );
}

#[test]
fn format_aligns_tables_and_leaves_aligned_ones_alone() {
    let text = "* T\n| a | bb |\n|-\n| ccc | d |\nafter\n";
    let note = Note::new(text);
    let once = applied(text, &org_tools::format(&note));
    assert_eq!(
        once,
        "* T\n| a   | bb |\n|-----+----|\n| ccc | d  |\nafter\n"
    );
    assert_eq!(org_tools::format(&Note::new(once.as_str())), []);
}

#[test]
fn lint_names_an_opener_with_no_closer() {
    let text = "#+begin_src rust\nfn main() {}\n";
    let found = org_tools::lint(&Note::new(text));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(&text[found[0].range.clone()], "#+begin_src rust");
    assert_eq!(
        org_tools::lint(&Note::new("#+begin_src rust\nx\n#+end_src\n")),
        []
    );
}

#[test]
fn actions_are_offered_only_where_they_change_the_note() {
    let text = "* Task\n- [ ] item\n";
    let note = Note::new(text);
    let on_item: Vec<Action> = org_tools::actions(&note, text.find("item").unwrap(), now())
        .into_iter()
        .map(|(a, _)| a)
        .collect();
    assert!(on_item.contains(&Action::ToggleCheckbox), "{on_item:?}");
    assert!(
        !on_item.contains(&Action::Promote),
        "a level-1 heading cannot rise"
    );
    let todo = org_tools::act(&note, 2, Action::NextTodo, now()).unwrap();
    assert_eq!(applied(text, &[todo]), "* TODO Task\n- [ ] item\n");
}

#[test]
fn an_edit_between_two_texts_splits_on_char_boundaries() {
    let e = Edit::between("a\u{e9}b", "a\u{e8}b").unwrap();
    assert_eq!((e.range, e.text.as_str()), (1..3, "\u{e8}"));
    assert_eq!(Edit::between("same", "same"), None);
    let grown = Edit::between("aa", "aaa").unwrap();
    assert_eq!(applied("aa", &[grown]), "aaa");
}

#[test]
fn the_link_under_an_offset_is_found_inside_marks() {
    let text = "see *[[id:abc][there]]* now\n";
    let note = Note::new(text);
    assert_eq!(
        org_tools::link_at(&note, text.find("there").unwrap()).as_deref(),
        Some("id:abc")
    );
    assert_eq!(org_tools::link_at(&note, 1), None);
}
