use org_text::Note;
use std::ops::Range;
use testkit::{Rng, random};

const SNIPPETS: [&str; 24] = [
    "\n#+begin_src\n",
    "#+end_src",
    "\n#+begin_quote\n",
    "#+end_quote\n",
    "* ",
    "\n** H\n",
    "- ",
    "\n- item\n",
    "\n\n",
    "\n",
    ":PROPERTIES:\n",
    ":END:",
    "#+TODO: A | B\n",
    "\n#+TODO: NEXT\n",
    "|",
    "| x | y |\n",
    "é",
    "🌊",
    "SCHEDULED: <2026-11-28 Sat>",
    "# ",
    "  ",
    "x",
    "[fn:2] ",
    "TODO ",
];

fn place(rng: &mut Rng, text: &str) -> usize {
    let mut at = rng.below(text.len() + 1);
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    match rng.below(3) {
        0 => text[..at].rfind('\n').map_or(0, |n| n + 1),
        1 => text[at..].find('\n').map_or(text.len(), |n| at + n),
        _ => at,
    }
}

fn edit(rng: &mut Rng, text: &str) -> (Range<usize>, String) {
    let start = place(rng, text);
    let mut end = (start + rng.below(24)).min(text.len());
    while !text.is_char_boundary(end) {
        end += 1;
    }
    let snippet = SNIPPETS[rng.below(SNIPPETS.len())].to_owned();
    match rng.below(4) {
        0 if text.len() > 40 => (start..end, String::new()),
        1 => (start..end, snippet),
        _ => (start..start, snippet),
    }
}

const FENCES: [(&str, &str); 9] = [
    ("#+begin_src\n", "#+end_src\n"),
    ("#+begin_example\n", "#+end_example\n"),
    ("#+begin: x\n", "#+end:\n"),
    ("#+begin: x\n", "#+end\n"),
    ("#+begin:\n", "#+end:\n"),
    ("#+begin_quote\n", "#+end_quote\n"),
    (":LOGBOOK:\n", ":END:\n"),
    (":END:\n", ":END:\n"),
    ("\\begin{x}\n", "\\end{x}\n"),
];

fn fence(rng: &mut Rng, text: &str) -> Option<[(Range<usize>, String); 2]> {
    let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(n, _)| n + 1));
    let above_heading = rng.below(2) == 0;
    let lines: Vec<usize> = starts
        .filter(|&at| !above_heading || text[at..].starts_with(['*']))
        .collect();
    let start = *lines.get(rng.below(lines.len()))?;
    let (open, close) = FENCES[rng.below(FENCES.len())];
    let moved = format!("{}{open}{}", &text[..start], &text[start..]);
    let mut below = start + open.len();
    for _ in 0..1 + rng.below(3) {
        below = moved[below..]
            .find('\n')
            .map_or(moved.len(), |n| below + n + 1);
    }
    Some([
        (start..start, open.to_owned()),
        (below..below, close.to_owned()),
    ])
}

fn assert_same(note: &Note, history: &[(Range<usize>, String)]) {
    let full = Note::new(note.text());
    let ranges = |n: &Note| n.blocks().map(|(_, _, r)| r).collect::<Vec<_>>();
    let ctx = || format!("after edits {history:?}\ntext {:?}", note.text());
    assert_eq!(note.doc(), full.doc(), "{}", ctx());
    assert_eq!(ranges(note), ranges(&full), "{}", ctx());
    let placed = |n: &Note| {
        let blocks = 0..n.doc().blocks.len();
        blocks.map(|i| n.block_decorations(i)).collect::<Vec<_>>()
    };
    assert_eq!(placed(note), placed(&full), "nesting {}", ctx());
    assert_eq!(note.settings_text(), full.settings_text(), "{}", ctx());
    assert_eq!(note.ids().len(), note.doc().blocks.len(), "{}", ctx());
}

#[test]
fn random_edits_read_as_the_whole_note_reads() {
    for (n, base) in testkit::fixed().iter().enumerate() {
        for seed in 0..testkit::cases(8, 400) as u64 {
            let mut rng = Rng::new(seed * 7919 + n as u64 + 1);
            let mut note = Note::new(base.text.as_str());
            let mut history = Vec::new();
            for _ in 0..40 {
                let edits = match fence(&mut rng, note.text()).filter(|_| rng.below(5) == 0) {
                    Some(two) => two.to_vec(),
                    None => vec![edit(&mut rng, note.text())],
                };
                for (range, with) in edits {
                    history.push((range.clone(), with.clone()));
                    note.replace(range, &with);
                    assert_same(&note, &history);
                }
            }
        }
    }
}

#[test]
fn random_edits_to_nested_elements_read_as_the_whole_note_reads() {
    for seed in 0..testkit::cases(100, 60_000) as u64 {
        let mut rng = Rng::new(seed * 7919 + 5);
        let mut note = Note::new(random::nested(&mut rng, 16).as_str());
        let mut history = Vec::new();
        for _ in 0..12 {
            let ends = note.text().match_indices('\n').map(|(n, _)| n + 1);
            let starts: Vec<usize> = std::iter::once(0).chain(ends).collect();
            let from = rng.below(starts.len());
            let to = (from + rng.below(3)).min(starts.len() - 1);
            let (to, with) = match rng.below(4) {
                0 => (to, String::new()),
                1 => (from, "  ".to_owned()),
                _ => (to, random::nested_line(&mut rng)),
            };
            let range = starts[from]..starts[to];
            history.push((range.clone(), with.clone()));
            note.replace(range, &with);
            assert_same(&note, &history);
        }
    }
}

#[test]
fn blocks_an_edit_leaves_alone_keep_their_ids() {
    let mut note = Note::new("* A\nText\n* B\nMore\n* C\n");
    let before = note.ids().to_vec();
    note.replace(14..14, "x");
    let after = note.ids();
    assert_eq!(after[..3], before[..3]);
    assert_ne!(after[3], before[3], "the edited paragraph");
    assert_eq!(after[4], before[4]);
}

#[test]
fn keywords_that_join_or_leave_the_settings_get_new_ids() {
    let text = "#+title: T\nText\n#+a: 1\n#+b: 2\n#+c: 3\n#+d: 4\n\nBody\n";
    let mut note = Note::new(text);
    let before = note.ids().to_vec();
    let at = text.find("Text").unwrap();
    note.replace(at..at + 5, "");
    assert_same(&note, &[]);
    let after = note.ids().to_vec();
    assert_eq!(after[0], before[0], "the title stays in the settings");
    for (k, id) in after.iter().enumerate().take(5).skip(1) {
        assert!(!before.contains(id), "keyword {k} joins the settings");
    }
    assert_eq!(after[5], before[6], "the body is where it was");
    note.replace(at..at, "Text\n");
    assert_same(&note, &[]);
    for (k, id) in note.ids().iter().enumerate().take(6).skip(2) {
        assert!(!after.contains(id), "keyword {k} leaves them");
    }
}

#[test]
fn a_title_line_that_becomes_or_stops_being_the_page_title_gets_a_new_id() {
    let text = "#+title: A\n#+author: x\n#+a: 1\n#+b: 2\n#+title: B\n\nBody\n";
    let mut note = Note::new(text);
    let before = note.ids().to_vec();
    note.replace(2..7, "subtitle");
    assert_same(&note, &[]);
    assert!(
        !before.contains(&note.ids()[4]),
        "the second title is the page title now"
    );
    assert_eq!(note.ids()[2..4], before[2..4]);

    let mut note = Note::new("#+title: A\n#+author: me\n\nBody\n");
    let before = note.ids().to_vec();
    note.replace(0..0, "#+title: B\n");
    assert_same(&note, &[]);
    assert!(!before.contains(&note.ids()[1]), "A is a title row now");
    assert_eq!(note.ids()[2], before[1], "the author is where it was");
}

fn placed(note: &Note) -> Vec<Vec<org_text::DecoKind>> {
    (0..note.doc().blocks.len())
        .map(|i| {
            note.block_decorations(i)
                .into_iter()
                .map(|d| d.kind)
                .collect()
        })
        .collect()
}

#[test]
fn closing_an_opener_above_a_heading_reads_it_again() {
    let cases = [
        ("#+begin_src\n", "#+end_src\n"),
        ("#+BEGIN_EXAMPLE\n", "#+END_EXAMPLE\n"),
        ("  #+begin_verse\n", "#+end_verse\n"),
        ("#+begin: test\n", "#+end:\n"),
        ("#+begin: test\n", "#+end\n"),
        ("#+begin_quote\n", "#+end_quote\n"),
        ("#+begin_center\n", "#+end_center\n"),
        (":PROPERTIES:\n", ":END:\n"),
        (":LOGBOOK:\n", ":END:\n"),
        (":END:\n", ":END:\n"),
        ("\\begin{equation}\n", "\\end{equation}\n"),
        ("[fn:1] note\n", "more\n"),
        ("- item\n", "  more\n"),
    ];
    for (open, close) in cases {
        for before in ["", "* Top\n", "* Top\nText\n\n"] {
            let text = format!("{before}{open}* H\nx\n");
            let at = text.len() - 2;
            let mut note = Note::new(text.as_str());
            note.replace(at..at, close);
            assert_same(&note, &[(at..at, close.to_owned())]);
            note.replace(at..at + close.len(), "");
            assert_same(&note, &[(at..at + close.len(), String::new())]);
        }
    }
}

#[test]
fn closing_an_opener_far_above_in_a_list_reads_it_again() {
    let items: String = (0..30).map(|n| format!("- item {n}\n")).collect();
    for (open, close) in [
        ("#+begin_src\n", "#+end_src\n"),
        ("#+begin_quote\n", "#+end_quote\n"),
        ("#+begin: x\n", "#+end:\n"),
        ("#+begin: x\n", "#+end\n"),
        (":LOGBOOK:\n", ":END:\n"),
        ("Text\n:END:\n", ":END:\n"),
        ("\\begin{x}\n", "\\end{x}\n"),
    ] {
        let text = format!("* H\n{items}{open}{items}{items}");
        let at = text.len() - items.len() / 2;
        let at = text[..at].rfind('\n').unwrap() + 1;
        let mut note = Note::new(text.as_str());
        note.replace(at..at, close);
        assert_same(&note, &[(at..at, close.to_owned())]);
        note.replace(at..at + close.len(), "");
        assert_same(&note, &[(at..at + close.len(), String::new())]);
    }
}

#[test]
fn an_edit_inside_a_quote_reads_from_the_opener() {
    let items: String = (0..20).map(|n| format!("- item {n}\n")).collect();
    let text = format!("{items}#+begin_quote\n{items}#+end_quote\n{items}");
    let at = text.find("#+end_quote").unwrap() - 3;
    for with in ["x", "\n#+end_quote\n", "\n* H\n"] {
        let mut note = Note::new(text.as_str());
        note.replace(at..at, with);
        assert_same(&note, &[(at..at, with.to_owned())]);
    }
}

type Step = (&'static str, &'static str, &'static str);

fn identities(note: &Note) -> Vec<(u64, org_model::Block, Vec<org_text::DecoKind>)> {
    let blocks = note.doc().blocks.iter().cloned();
    (note.ids().iter().copied().zip(blocks).zip(placed(note)))
        .map(|((id, b), p)| (id, b, p))
        .collect()
}

fn apply(
    note: &mut Note,
    range: Range<usize>,
    with: &str,
    history: &mut Vec<(Range<usize>, String)>,
) {
    let kept = identities(note);
    history.push((range.clone(), with.to_owned()));
    note.replace(range, with);
    assert_same(note, history);
    for (id, block, place) in identities(note) {
        if let Some((_, was, was_place)) = kept.iter().find(|k| k.0 == id) {
            assert!(
                *was == block && *was_place == place,
                "a block kept its id but is not the block it was, after edits {history:?}"
            );
        }
    }
}

fn edits_read_as_the_whole_note_reads(text: &str, steps: &[Step]) {
    let mut note = Note::new(text);
    let (mut history, mut undo) = (Vec::new(), Vec::new());
    for (find, old, with) in steps {
        let at =
            (note.text().find(find)).unwrap_or_else(|| panic!("{find:?} in {:?}", note.text()));
        let range = at..at + old.len();
        assert_eq!(&note.text()[range.clone()], *old);
        apply(&mut note, range, with, &mut history);
        undo.push((at..at + with.len(), *old));
    }
    for (range, old) in undo.into_iter().rev() {
        apply(&mut note, range, old, &mut history);
    }
    assert_eq!(note.text(), text);
}

fn line_edits() -> Vec<(&'static str, Vec<Step>)> {
    let crlf = "* H\r\nText\r\n\r\n- a\r\n  - b\r\n\r\nMore\r\n";
    let planned = "* H\nSCHEDULED: <2026-11-28 Sat>\n:PROPERTIES:\n:ID: x\n:END:\nText\n";
    let opener = "* H\n- a\n- b\nline\nText\n#+end_src\n\n- c\n";
    let drawer = "* H\nText\n:PROPERTIES:\n:ID: x\n:END:\n";
    let late = "* H\nSCHEDULED: <2026-11-28 Sat>\nText\n:PROPERTIES:\n:ID: x\n:END:\n";
    let lists = "- a\n  - b\n  - c\n\nPara\n- d\n  - e\n";
    vec![
        (crlf, vec![("Text", "Text", "Tex x")]),
        (crlf, vec![("\r\n\r\n- a", "\r\n\r\n- a", "\r\n- a")]),
        (crlf, vec![("  - b\r\n", "  - b\r\n", "")]),
        ("* A\nText\n* B\nMore\n* C\n", vec![("* B\n", "* B\n", "")]),
        ("* A\n** B\n- x\n", vec![("** B\n", "** B\n", "")]),
        ("One\n\nTwo\n", vec![("\n\nTwo", "\n\n", "\n")]),
        ("- a\n\n\n- b\n", vec![("\n\n\n- b", "\n\n\n", "\n\n")]),
        (
            planned,
            vec![(":PROPERTIES:", ":PROPERTIES:\n:ID: x\n:END:\n", "")],
        ),
        (planned, vec![(":END:", ":END:\n", "")]),
        (
            planned,
            vec![("SCHEDULED", "SCHEDULED: <2026-11-28 Sat>\n", "")],
        ),
        (drawer, vec![("Text", "Text\n", "")]),
        (late, vec![("Text", "Text\n", "")]),
        (opener, vec![("line", "line", "#+begin_src")]),
        (opener, vec![("line", "line", ":LOGBOOK:")]),
        ("p\n:END:\n#+\n:END:\n", vec![("#+\n", "#+\n:END:", "#+")]),
        (
            "- a\n  :end:\n  #+begin_src\nx\n  :END:\n\n  p\n\n  #+end_src\n",
            vec![("  #+end_src", "  #+end_src\n", "")],
        ),
        (
            "- a\n\n  p\n\n  b\n\n  c\n\n  d\n\n  | x |\n| y |\n",
            vec![("  b", "  ", ""), ("b\n", "", "  "), ("- a", "- ", "")],
        ),
        (
            "[fn:1] a\n\nb\n\nc\n\nd\n:END:\ne\n\n\n:END:\n",
            vec![("[fn:1]", "[fn:1] ", "")],
        ),
        (
            "[fn:1] a\n\nb\n\nc\n\nd\n:X:\ne\n\n\n:END:\n",
            vec![("[fn:1]", "[fn:1] ", "")],
        ),
        ("- a\n\n  t1\n\n  t2\n- b\n", vec![("\n  t1", "", "\n")]),
        (" \t- a\n\t - b\n", vec![(" \t- a", " ", "")]),
        ("Text\n\n \tmore\n", vec![(" \tmore", " \t", "\t ")]),
        (
            lists,
            vec![
                ("", "", "x"),
                ("", "", "  "),
                ("  - b", "", "- z\n"),
                ("\n\nPara", "\n", ""),
                ("- d", "", "  "),
            ],
        ),
    ]
}

fn held_edits() -> Vec<(&'static str, Vec<Step>)> {
    vec![
        (
            "[fn:1] a\n\nb\n\n#+begin_src\nc\n\nd\n#+end_src\n\ne\n",
            vec![
                ("\nd", "", "\n"),
                ("\n\nd", "\n", ""),
                ("d\n", "", "[fn:2] "),
            ],
        ),
        (
            "[fn:1] a\n\nb\n\nc\n\n#+begin_quote\nd\n\n\ne\n#+end_quote\n",
            vec![("[fn:1]", "[fn:1] ", ""), ("a", "", "[fn:1] ")],
        ),
        (
            "- a\n\n  p\n\n  b\n\n  \\begin{x}\n c\n  \\end{x}\n\n  # d\n # e\n",
            vec![
                ("- a", "- ", ""),
                ("a", "", "- "),
                (" c", "", " "),
                ("- a", "", " "),
            ],
        ),
        (
            "- a\n  \\begin{x}\n  #+begin_src\n\\end{x}\n\nb\n\nc\n#+end_src\n",
            vec![("#+end_src", "#+end_src", "d")],
        ),
        (
            "- a\n  #+begin: x\nq\n  #+end\n\n  p\n\n  #+end:\n",
            vec![("  #+end:", "  #+end:", "p")],
        ),
        (
            "  - a\n- b\n\n  para\n\n  more\n",
            vec![("- b", "", "  "), ("  - a", "  ", "")],
        ),
        (
            "- a\n    - b\n  text\n      - c\n\n    more\n",
            vec![("  text", "", "   "), ("    - b", "  ", "")],
        ),
    ]
}

fn todo_line_edits() -> Vec<(&'static str, Vec<Step>)> {
    let dynamic =
        "* A before\n#+begin: x\n#+begin_src org\n#+TODO: A | B\n#+end_src\n#+end:\n* A x\n";
    let end_src = ("#+end_src\n", "#+end_src\n", "");
    vec![
        (
            "* NEXT a\n\nText\n#+TODO: TODO | DONE\n",
            vec![(": TODO", ": TODO", ": NEXT")],
        ),
        (
            "#+begin_src org\n#+TODO: A | B\n#+end_src\n* A x\n",
            vec![("#+begin_src", "#+begin_src org\n", "")],
        ),
        (
            dynamic,
            vec![
                end_src,
                ("#+begin_src", "#+begin_src org\n", ""),
                ("#+end:\n", "#+end:\n", ""),
            ],
        ),
        (
            "#+TODO: A | B\n* A one\n#+begin_src org\nx\n#+end_src\n* A two\n* B three\n",
            vec![end_src],
        ),
        (
            "* A one\n#+begin_src org\n#+TODO: A | B\n#+end_src\n* A two\n* TODO three\n",
            vec![end_src],
        ),
    ]
}

fn settings_edits() -> Vec<(&'static str, Vec<Step>)> {
    let comment = "#+a: 1\n# c\n#+title: T\n#+b: 2\n\nBody\n";
    vec![
        (
            comment,
            vec![
                ("# c", "# c\n", ""),
                ("#+title", "", "# d\n"),
                ("# d", "# d", "# e"),
                ("# e", "# e", "Text"),
            ],
        ),
        (
            comment,
            vec![
                ("#+b", "#+b: 2\n", ""),
                ("#+title: T", "#+title: T", "Text"),
                ("Text", "Text", "#+title: U"),
            ],
        ),
    ]
}

#[test]
fn directed_edits_read_as_the_whole_note_reads() {
    let edits = (line_edits().into_iter())
        .chain(held_edits())
        .chain(settings_edits());
    for (text, steps) in edits.chain(todo_line_edits()) {
        edits_read_as_the_whole_note_reads(text, &steps);
    }
    let body = "Some text.\n\n".repeat(200);
    let far = format!("#+TODO: A | B\n{body}* A far\n* C farther\n");
    edits_read_as_the_whole_note_reads(&far, &[("A | B", "A", "C")]);
}
