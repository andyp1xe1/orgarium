use org_model::{Block, BlockKind};
use org_text::{Dir, Note, Selection, TextEditor, Unit};

fn at(e: &TextEditor, needle: &str) -> usize {
    e.text()
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} in {:?}", e.text()))
}

fn select(e: &mut TextEditor, from: &str, to: &str) {
    let (anchor, head) = (at(e, from), at(e, to));
    e.set_selection(Selection { anchor, head });
}

fn kinds(e: &TextEditor) -> Vec<&'static str> {
    assert_eq!(e.note.doc(), Note::new(e.text()).doc(), "{:?}", e.text());
    let name = |k: &BlockKind| match k {
        BlockKind::Heading(_) => "heading",
        BlockKind::Planning(_) => "planning",
        BlockKind::Drawer(_) => "drawer",
        BlockKind::Keyword(_) => "keyword",
        BlockKind::Title(_) => "title",
        BlockKind::Paragraph(_) => "paragraph",
        BlockKind::ListItem(_) => "item",
        BlockKind::Footnote(_) => "footnote",
        BlockKind::Table(_) => "table",
        BlockKind::Begin(_) => "begin",
        BlockKind::End(_) => "end",
        BlockKind::Verbatim(_) => "verbatim",
        BlockKind::Literal(_) => "literal",
    };
    e.note.doc().blocks.iter().map(|b| name(&b.kind)).collect()
}

#[test]
fn typing_over_a_selection_across_blocks_joins_what_is_left() {
    let text = "* Plan :a:\nSCHEDULED: <2026-11-20 Fri>\n:PROPERTIES:\n:ID: x\n:END:\nText here\n| a |\n- item\n";
    let mut e = TextEditor::new(text);
    select(&mut e, "lan", "here");
    e.type_text("X");
    assert_eq!(e.text(), "* PXhere\n| a |\n- item\n");
    assert_eq!(kinds(&e), ["heading", "table", "item"]);
    select(&mut e, "here", "item");
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(e.text(), "* PXitem\n");
    assert_eq!(kinds(&e), ["heading"]);
    e.undo();
    e.undo();
    assert_eq!(e.text(), text, "each edit is one step back");
}

#[test]
fn deleting_the_line_break_between_blocks_joins_them_as_org_reads_them() {
    let mut e = TextEditor::new("- one\n- two\nAfter\n");
    e.set_selection(Selection::caret(at(&e, "\nAfter")));
    e.delete(Dir::Forward, Unit::Grapheme);
    assert_eq!(e.text(), "- one\n- twoAfter\n");
    assert_eq!(kinds(&e), ["item", "item"]);
    let mut e = TextEditor::new("Para\n* Head\n");
    e.set_selection(Selection::caret(at(&e, "* Head")));
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(e.text(), "Para* Head\n", "the heading line becomes text");
    assert_eq!(kinds(&e), ["paragraph"]);
}

#[test]
fn tab_nests_an_item_under_the_one_above_and_shift_tab_takes_it_back() {
    let mut e = TextEditor::new("- a\n- b\n- c\n");
    e.set_selection(Selection::caret(at(&e, "b")));
    assert!(e.indent_items(false));
    assert_eq!(e.text(), "- a\n  - b\n- c\n");
    e.set_selection(Selection::caret(at(&e, "b") + 1));
    e.enter();
    e.type_text("b2");
    assert_eq!(
        e.text(),
        "- a\n  - b\n  - b2\n- c\n",
        "Enter keeps the depth"
    );
    select(&mut e, "b\n", "b2");
    assert!(e.indent_items(false));
    assert_eq!(
        e.text(),
        "- a\n    - b\n    - b2\n- c\n",
        "a selection moves every item in it"
    );
    assert!(e.indent_items(true));
    assert!(e.indent_items(true));
    assert_eq!(e.text(), "- a\n- b\n- b2\n- c\n");
    assert!(!e.indent_items(true) || e.text() == "- a\n- b\n- b2\n- c\n");
    assert_eq!(kinds(&e), ["item"; 4]);
}

fn marked(row: &str) -> (String, Selection) {
    let mut ends = row.match_indices('|').map(|(at, _)| at);
    let anchor = ends.next().expect("a caret");
    let head = ends.next().map_or(anchor, |at| at - 1);
    (row.replace('|', ""), Selection { anchor, head })
}

const ENTER: &[(&str, &str)] = &[
    ("|* Plan :work:\n", "\n|* Plan :work:\n"),
    ("*|* Plan :work:\n", "** Plan :work:\n|\n"),
    ("* TO|DO Plan   :work:\n", "* TODO Plan   :work:\n|\n"),
    (
        "* TODO [#|A] Plan   :work:\n",
        "* TODO [#A] Plan   :work:\n|\n",
    ),
    (
        "* TODO [#A] |Plan the day  :work:home:\nbody\n",
        "* TODO [#A]               :work:home:\n|Plan the day\nbody\n",
    ),
    (
        "* TODO [#A] Plan| the day  :work:home:\nbody\n",
        "* TODO [#A] Plan          :work:home:\n|the day\nbody\n",
    ),
    (
        "* Plan the day|  :work:home:\nbody\n",
        "* Plan the day  :work:home:\n|\nbody\n",
    ),
    ("* Plan | :work:\n", "* Plan  :work:\n|\n"),
    ("* Plan  :w|ork:home:\n", "* Plan  :work:home:\n|\n"),
    ("* Plan  :work:|\n", "* Plan  :work:\n|\n"),
    ("* |:work:\n", "* :work:\n|\n"),
    ("* TODO |:work:\n", "* TODO :work:\n|\n"),
    ("* Plan| the day", "* Plan\n|the day"),
    (
        "* Plan| :work:\n:PROPERTIES:\n:ID: x\n:END:\n",
        "* Plan :work:\n|\n:PROPERTIES:\n:ID: x\n:END:\n",
    ),
    (
        "* Pl|an the| day  :work:\n",
        "* Pl            :work:\n|day\n",
    ),
    ("* |Plan|  :work:\n", "*       :work:\n|\n"),
    ("* Pl|an :wo|rk:\n", "* Pl\n|rk:\n"),
    ("*| Pl|an :work:\n", "*\n|an :work:\n"),
    ("|- ab\n", "\n|- ab\n"),
    ("- p\n  -| ab\n    more\n", "- p\n\n  -| ab\n    more\n"),
    ("- p\n |  - ab\n", "- p\n\n |  - ab\n"),
    ("1. a\n2|. b\n", "1. a\n\n2|. b\n"),
    ("- [| ] milk\n", "\n- [| ] milk\n"),
    ("3. [@3] |[X] milk\n", "\n3. [@3] |[X] milk\n"),
    ("- [ ] |milk\n", "- [ ] \n- [ ] |milk\n"),
    ("- a|b\n", "- a\n- |b\n"),
    ("- a\n-| \n", "- a\n|\n"),
    ("- ab\n  m|ore\n", "- ab\n  m\n- |ore\n"),
    ("|- a|b\n", "\n- |b\n"),
];

#[test]
fn enter_keeps_a_heading_and_an_item_whole() {
    let mut wrong = Vec::new();
    for (row, after) in ENTER {
        let (text, sel) = marked(row);
        let mut e = TextEditor::new(&text);
        e.set_selection(sel);
        e.enter();
        if (e.text().to_owned(), e.sel) != marked(after) {
            wrong.push(format!("{row:?} gives {:?}, {:?}", e.text(), e.sel));
        }
        kinds(&e);
        assert!(e.undo());
        assert_eq!((e.text(), e.sel), (text.as_str(), sel), "one step: {row:?}");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_nested_item_keeps_its_continuation_lines_with_it() {
    let mut e = TextEditor::new("1. one\n2. two\n   more\n3. three\n");
    e.set_selection(Selection::caret(at(&e, "two")));
    assert!(e.indent_items(false));
    assert_eq!(e.text(), "1. one\n  2. two\n     more\n3. three\n");
    assert_eq!(kinds(&e), ["item", "item", "item"]);
}

fn held(e: &TextEditor) -> Vec<(usize, Vec<usize>)> {
    let blocks = &e.note.doc().blocks;
    let indent = |b: &Block| b.source.len() - b.source.trim_start().len();
    let mut held: Vec<_> = blocks.iter().map(|b| (indent(b), Vec::new())).collect();
    let all = 0..blocks.len();
    let mut ranges = vec![all];
    while let Some(range) = ranges.pop() {
        let found = org_syntax::lists(blocks, range.clone());
        let mut j = range.start;
        while j < range.end {
            let mut open = org_syntax::Containers::default();
            let closed = |b: &Block| {
                open.read(b);
                !open.in_block()
            };
            let close = j + blocks[j..].iter().position(closed).expect("a close");
            let mut holder = found.holder(j);
            while let Some((l, k)) = holder {
                let item = found.lists[l].items[k];
                held[item.block].1.extend(j..=close);
                holder = item.parent.map(|p| (l, p));
            }
            if close > j {
                ranges.push(j + 1..close);
            }
            j = close + 1;
        }
    }
    held
}

const TAB: &[(&str, &str, &str, &str)] = &[
    (
        "- p\n- a\n  more\n- z\n",
        "a\n",
        "- p\n  - a\n    more\n- z\n",
        "- p\n- a\n  more\n- z\n",
    ),
    (
        "- p\n  - a\n\n    para\n- z\n",
        "a\n",
        "- p\n    - a\n\n      para\n- z\n",
        "- p\n- a\n\n  para\n- z\n",
    ),
    (
        "- p\n  - a\n    #+begin_src py\n    if x:\n\n      y\n    #+end_src\n",
        "a\n",
        "- p\n    - a\n      #+begin_src py\n      if x:\n\n        y\n      #+end_src\n",
        "- p\n- a\n  #+begin_src py\n  if x:\n\n    y\n  #+end_src\n",
    ),
    (
        "- p\n  - a\n    - c\n   #+begin_src py\nif x:\n  y\n   #+end_src\n",
        "a\n",
        "- p\n    - a\n      - c\n     #+begin_src py\n  if x:\n    y\n     #+end_src\n",
        "- p\n- a\n  - c\n #+begin_src py\nif x:\n  y\n #+end_src\n",
    ),
    (
        "- p\n  - a\n    #+begin_example\n x\n   y\n    #+end_example\n",
        "a\n",
        "- p\n    - a\n      #+begin_example\n   x\n     y\n      #+end_example\n",
        "- p\n- a\n  #+begin_example\nx\n  y\n  #+end_example\n",
    ),
    (
        "- p\n  - a\n    #+begin_example\n  * x\n    #+end_example\n",
        "a\n",
        "- p\n    - a\n      #+begin_example\n    * x\n      #+end_example\n",
        "- p\n- a\n  #+begin_example\n  * x\n  #+end_example\n",
    ),
    (
        "- p\n  - a\n    | x |\n    | y |\n#+TBLFM: $1=1\n",
        "a\n",
        "- p\n    - a\n      | x |\n      | y |\n  #+TBLFM: $1=1\n",
        "- p\n- a\n  | x |\n  | y |\n#+TBLFM: $1=1\n",
    ),
    (
        "- p\n  - a\n    #+begin_quote\nsaid\n- q\n  - r\n    #+end_quote\n",
        "a\n",
        "- p\n    - a\n      #+begin_quote\n  said\n  - q\n    - r\n      #+end_quote\n",
        "- p\n- a\n  #+begin_quote\nsaid\n- q\n  - r\n  #+end_quote\n",
    ),
    (
        "#+begin_quote\n- p\n  - a\n    :LOG:\n    x\n    :END:\n#+end_quote\n",
        "a\n",
        "#+begin_quote\n- p\n    - a\n      :LOG:\n      x\n      :END:\n#+end_quote\n",
        "#+begin_quote\n- p\n- a\n  :LOG:\n  x\n  :END:\n#+end_quote\n",
    ),
    (
        "- p\n  - a\n    - c\n    text of a\n- z\n",
        "a\n",
        "- p\n    - a\n      - c\n      text of a\n- z\n",
        "- p\n- a\n  - c\n  text of a\n- z\n",
    ),
    (
        "- p\n  - a\n    - c\n      - d\n- z\n",
        "c\n",
        "- p\n    - a\n      - c\n        - d\n- z\n",
        "- p\n- a\n  - c\n    - d\n- z\n",
    ),
    (
        "- a\n  more\n  - c\n    t\n",
        "c\n",
        "  - a\n    more\n    - c\n      t\n",
        "- a\n  more\n- c\n  t\n",
    ),
    (
        "- p\n  - a\n\tmore\n    - c\n",
        "a\n",
        "- p\n    - a\n  \tmore\n      - c\n",
        "- p\n- a\n\tmore\n  - c\n",
    ),
    (
        "- p\n  - a\n\t- c\n\n          text of c\n",
        "a\n",
        "- p\n    - a\n  \t- c\n\n            text of c\n",
        "- p\n- a\n\t- c\n\n          text of c\n",
    ),
    (
        "1. p\n   2. a\n      more\n",
        "a\n",
        "1. p\n     2. a\n        more\n",
        "1. p\n 2. a\n    more\n",
    ),
    (
        "- p\n  * a\n    more\n",
        "a\n",
        "- p\n    * a\n      more\n",
        "- p\n  * a\n    more\n",
    ),
    (
        "- p\n  - a\n    more\n\n    para\n    #+begin_quote\nsaid\n  #+begin_center\n  x\n  #+end_center\n  - q\n#+end_quote\n",
        "a\n",
        "- p\n    - a\n      more\n\n      para\n      #+begin_quote\n  said\n    #+begin_center\n    x\n    #+end_center\n    - q\n  #+end_quote\n",
        "- p\n- a\n  more\n\n  para\n  #+begin_quote\nsaid\n  #+begin_center\n  x\n  #+end_center\n  - q\n#+end_quote\n",
    ),
    (
        "- p\n - a\n    #+begin_example\n * x\n    #+end_example\n",
        "a\n",
        "- p\n   - a\n      #+begin_example\n   * x\n      #+end_example\n",
        "- p\n- a\n   #+begin_example\n * x\n   #+end_example\n",
    ),
    (
        "- p\n    - a\n      #+begin_example\n      x\n \n      y\n      #+end_example\n  text of p\n",
        "a\n",
        "- p\n      - a\n        #+begin_example\n        x\n \n        y\n        #+end_example\n  text of p\n",
        "- p\n  - a\n    #+begin_example\n    x\n \n    y\n    #+end_example\n  text of p\n",
    ),
];

#[test]
fn an_item_moves_with_all_it_holds() {
    let mut wrong = Vec::new();
    for &(text, last, tab, shift_tab) in TAB {
        for (outdent, after) in [(false, tab), (true, shift_tab)] {
            let mut e = TextEditor::new(text);
            select(&mut e, "a\n", last);
            let (sel, before) = (e.sel, held(&e));
            assert!(e.indent_items(outdent));
            if e.text() != after {
                wrong.push(format!("{text:?}, out {outdent}: {:?}", e.text()));
            }
            let changed = e.text() != text;
            kinds(&e);
            for (was, now) in before.iter().zip(&held(&e)) {
                if was.0 != now.0 && was.1 != now.1 {
                    wrong.push(format!("{text:?}, out {outdent}: {was:?} to {now:?}"));
                }
            }
            assert_eq!(e.undo(), changed, "{text:?}");
            assert_eq!((e.text(), e.sel), (text, sel), "one step: {text:?}");
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn backspace_at_the_start_of_a_quote_unwraps_it() {
    let text = "Before\n#+begin_quote\nQuoted\nlines\n#+end_quote\nAfter\n";
    let mut e = TextEditor::new(text);
    e.set_selection(Selection::caret(at(&e, "Quoted")));
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(e.text(), "Before\nQuoted\nlines\nAfter\n");
    assert_eq!(e.sel, Selection::caret(at(&e, "Quoted")));
    assert_eq!(kinds(&e), ["paragraph"]);
    e.undo();
    assert_eq!(e.text(), text, "both fences come back in one step");
    let nested = "#+begin_quote\n#+begin_center\nx\n#+end_center\n#+end_quote\n";
    let mut e = TextEditor::new(nested);
    e.set_selection(Selection::caret(at(&e, "#+begin_center")));
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(
        e.text(),
        "#+begin_center\nx\n#+end_center\n",
        "the outer pair"
    );
    let mut e = TextEditor::new("#+begin_quote\n[!note] Look\n#+end_quote");
    e.set_selection(Selection::caret(at(&e, "[!note]")));
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(
        e.text(),
        "[!note] Look\n",
        "a callout too, at the end of the note"
    );
}

#[test]
fn backspace_elsewhere_in_a_quote_edits_the_text() {
    let mut e = TextEditor::new("#+begin_quote\nQuoted\nlines\n#+end_quote\n");
    e.set_selection(Selection::caret(at(&e, "lines")));
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(e.text(), "#+begin_quote\nQuotedlines\n#+end_quote\n");
    assert_eq!(kinds(&e), ["begin", "paragraph", "end"]);
}

#[test]
fn a_code_block_follows_its_fences() {
    let mut e = TextEditor::new("#+begin_src sh\nls\n#+end_src\n");
    let lang = |e: &TextEditor| match &e.note.doc().blocks[0].kind {
        BlockKind::Verbatim(v) => v.language().map(str::to_owned),
        other => panic!("{other:?}"),
    };
    assert_eq!(lang(&e).as_deref(), Some("sh"));
    let sh = at(&e, "sh");
    e.set_selection(Selection {
        anchor: sh,
        head: sh + 2,
    });
    e.type_text("python :results output");
    assert_eq!(lang(&e).as_deref(), Some("python"));
    let mut e2 = TextEditor::new(e.text());
    e2.set_selection(Selection {
        anchor: at(&e2, "\n#+end_src"),
        head: e2.text().len() - 1,
    });
    e2.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(
        kinds(&e2),
        ["paragraph"],
        "an open fence is text: {:?}",
        e2.text()
    );
    e2.type_text("\n#+END_SRC");
    assert_eq!(
        kinds(&e2),
        ["verbatim"],
        "a closing fence in any case closes it"
    );
    e.set_selection(Selection {
        anchor: 0,
        head: at(&e, "ls"),
    });
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(e.text(), "ls\n#+end_src\n");
    let left = kinds(&e);
    assert!(
        left.iter().all(|k| *k == "paragraph"),
        "without its opening line the code is text: {left:?}"
    );
}

#[test]
fn deleting_the_title_or_a_setting_takes_only_that_line() {
    let text = "#+title: Notes\n#+author: me\n#+filetags: :a:\n\nBody\n";
    let mut e = TextEditor::new(text);
    assert_eq!(kinds(&e), ["title", "keyword", "keyword", "paragraph"]);
    e.set_selection(Selection {
        anchor: 0,
        head: at(&e, "#+author"),
    });
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(e.text(), "#+author: me\n#+filetags: :a:\n\nBody\n");
    assert_eq!(
        kinds(&e),
        ["keyword", "keyword", "paragraph"],
        "no title, none made up"
    );
    e.set_selection(Selection {
        anchor: 0,
        head: at(&e, "#+filetags"),
    });
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(e.text(), "#+filetags: :a:\n\nBody\n");
    let mut e = TextEditor::new(text);
    let value = at(&e, "Notes");
    e.set_selection(Selection {
        anchor: value,
        head: value + "Notes".len(),
    });
    e.delete(Dir::Back, Unit::Grapheme);
    assert_eq!(
        e.text(),
        "#+title: \n#+author: me\n#+filetags: :a:\n\nBody\n"
    );
    assert_eq!(
        kinds(&e)[0],
        "title",
        "an empty title is still the title line"
    );
}
