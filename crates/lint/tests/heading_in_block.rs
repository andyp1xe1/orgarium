use org_lint::{Finding, Rule, lint};
use org_model::{BlockKind, LiteralKind};
use org_text::{Note, TextEditor};
use std::path::Path;
use testkit::emacs::Emacs;
use testkit::{Rng, random, under};

type Case = (
    &'static str,
    &'static str,
    &'static [&'static str],
    Option<&'static str>,
);

const CASES: [Case; 23] = [
    (
        "a heading in a code block",
        "#+begin_src org\na\n* H\nb\n#+end_src\nafter\n",
        &["* H"],
        Some("#+begin_src org\na\n,* H\nb\n#+end_src\nafter\n"),
    ),
    (
        "every heading in the block gets a comma, and a line with one keeps it",
        "* Top\n#+BEGIN_EXAMPLE\n* A\n,* B\n*bold*\n*** C d\n#+end_example\n",
        &["* A"],
        Some("* Top\n#+BEGIN_EXAMPLE\n,* A\n,* B\n*bold*\n,*** C d\n#+end_example\n"),
    ),
    (
        "in an item, with the block indented",
        "- i\n  #+begin_export html\n* H\n  #+end_export  \n  more\n",
        &["* H"],
        Some("- i\n  #+begin_export html\n,* H\n  #+end_export  \n  more\n"),
    ),
    (
        "with CRLF line ends",
        "#+begin_src org\r\n* H\r\n#+end_src\r\n",
        &["* H"],
        Some("#+begin_src org\r\n,* H\r\n#+end_src\r\n"),
    ),
    (
        "two blocks",
        "#+begin_src a\n* A\n#+end_src\n\n#+begin_src b\n* B\n#+end_src\n",
        &["* A", "* B"],
        Some("#+begin_src a\n,* A\n#+end_src\n\n#+begin_src b\n,* B\n#+end_src\n"),
    ),
    (
        "one comma for a block in a block",
        "#+begin_src org\n* A\n#+begin_example\n* B\n#+end_example\n#+end_src\n",
        &["* A"],
        Some("#+begin_src org\n,* A\n#+begin_example\n,* B\n#+end_example\n#+end_src\n"),
    ),
    (
        "a comma in the inner block mends the quote around it",
        "#+begin_quote\n#+begin_src org\n* H\n#+end_src\n#+end_quote\n",
        &["* H"],
        Some("#+begin_quote\n#+begin_src org\n,* H\n#+end_src\n#+end_quote\n"),
    ),
    (
        "a comma does not help a block that ends after the quote around it",
        "#+begin_quote\n#+begin_src org\n* H\n#+end_quote\n#+end_src\n",
        &["* H"],
        None,
    ),
    (
        "a comment block around it would show the comma",
        "#+begin_comment\n#+begin_src org\n* H\n#+end_src\n#+end_comment\n",
        &["* H"],
        None,
    ),
    (
        "a LaTeX environment around it would show the comma",
        "\\begin{x}\n#+begin_src org\n* H\n#+end_src\n\\end{x}\n",
        &["* H"],
        None,
    ),
    (
        "a quote would show the comma",
        "#+begin_quote\na\n* H\n#+end_quote\n",
        &["* H"],
        None,
    ),
    (
        "a comment block would show the comma",
        "#+begin_comment\n* H\n#+end_comment\n",
        &["* H"],
        None,
    ),
    (
        "a block that its footnote cuts before the heading",
        "[fn:1] n\n#+begin_src org\na\n\n\n* H\n#+end_src\n",
        &[],
        None,
    ),
    (
        "a block that the end of its quote cuts before the heading",
        "#+begin_quote\n#+begin_src org\na\n#+end_quote\n* H\n#+end_src\n",
        &[],
        None,
    ),
    (
        "a closed block",
        "#+begin_src org\na\n#+end_src\n* H\n",
        &[],
        None,
    ),
    (
        "a line with its comma",
        "#+begin_src org\n,* H\n#+end_src\n",
        &[],
        None,
    ),
    (
        "stars that start no heading",
        "#+begin_src c\n*p = 1;\n**\n * x\n#+end_src\n",
        &[],
        None,
    ),
    (
        "no end line at all",
        "#+begin_src org\na\n* H\nb\n",
        &[],
        None,
    ),
    (
        "a block left open above another one",
        "#+begin_src a\nx\n* H\n#+begin_src b\ny\n#+end_src\n",
        &[],
        None,
    ),
    (
        "the end line of another block",
        "#+begin_src a\nx\n* H\n#+end_example\n",
        &[],
        None,
    ),
    ("an end line alone", "* H\n#+end_src\n", &[], None),
    (
        "a block cut by its footnote and not by a heading",
        "[fn:1] n\n#+begin_src a\nx\n\n\ny\n#+end_src\n* H\n",
        &[],
        None,
    ),
    (
        "a name that only starts alike",
        "#+begin_src a\n* H\n#+end_srcs\n",
        &[],
        None,
    ),
];

fn fixed(text: &str, found: &[Finding]) -> Option<String> {
    let edits: Vec<_> = (found.iter())
        .filter_map(|f| f.fix.clone())
        .flat_map(|f| f.edits)
        .collect();
    let mut e = TextEditor::new(text);
    e.apply_edits(&edits);
    (!edits.is_empty()).then(|| e.text().to_owned())
}

#[test]
fn a_heading_line_that_cuts_a_block_is_found_and_a_comma_keeps_it_in() {
    for (name, text, at, after) in CASES {
        let found = lint(&Note::new(text));
        let ranges: Vec<&str> = found.iter().map(|f| &text[f.range.clone()]).collect();
        assert_eq!(ranges, at, "{name}");
        assert!(found.iter().all(|f| f.rule == Rule::HeadingInBlock));
        let now = fixed(text, &found);
        assert_eq!(now.as_deref(), after, "{name}");
        if let Some(now) = now {
            assert_eq!(
                lint(&Note::new(now.as_str())),
                [],
                "{name}: nothing is left"
            );
        }
    }
}

#[test]
fn fixes_in_random_notes_add_only_commas_and_leave_nothing_to_fix() {
    let mut fixes = 0;
    for seed in 0..testkit::cases(300, 30_000) as u64 {
        let mut rng = Rng::new(seed * 131 + 9);
        let text = random::nested(&mut rng, 14).replace("begin_foo", "begin_example");
        let text = text.replace("end_foo", "end_example");
        let found = lint(&Note::new(text.as_str()));
        let Some(now) = fixed(&text, &found) else {
            continue;
        };
        assert_eq!(now.replace(",* ", "* "), text, "seed {seed}");
        let read = Note::new(now.as_str());
        let commas = found.iter().filter_map(|f| f.fix.as_ref());
        for (n, (at, _)) in commas.flat_map(|f| &f.edits).enumerate() {
            let block = read.block_holding(at.start + n).and_then(|i| read.block(i));
            let whole = block.is_some_and(|(b, _)| match &b.kind {
                BlockKind::Verbatim(_) | BlockKind::Drawer(_) => true,
                BlockKind::Literal(l) => l.kind == LiteralKind::Dynamic,
                _ => false,
            });
            assert!(whole, "seed {seed}: the heading is in its block: {now:?}");
        }
        let left = lint(&read);
        assert!(
            left.iter().all(|f| f.fix.is_none()),
            "seed {seed}: {left:?}"
        );
        fixes += 1;
    }
    assert!(fixes > 0, "some notes had something to fix");
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_reads_each_fixed_block_whole_and_its_text_as_it_was() {
    let emacs = match Emacs::find() {
        Ok(e) => e,
        Err(why) => return testkit::skipped("fixed blocks as Org reads them", &why),
    };
    let fixes =
        || (CASES.iter()).filter_map(|(name, text, _, after)| Some((name, text, (*after)?)));
    let docs: Vec<String> = fixes()
        .flat_map(|(_, text, after)| [text, after].map(|t| t.replace('\r', "")))
        .collect();
    let docs: Vec<&str> = docs.iter().map(String::as_str).collect();
    let script = under(Path::new(env!("CARGO_MANIFEST_DIR")), "tests/blocks.el");
    let (_, read) = emacs.run(&script, &docs);
    for ((name, text, _), read) in fixes().zip(read.chunks(2)) {
        assert_eq!(read[0], "", "{name}: Org reads no block before");
        assert_eq!(
            read[1],
            bodies(text),
            "{name}: and the text as written after"
        );
    }
}

fn bodies(text: &str) -> String {
    let mut out = String::new();
    let mut inside: Option<String> = None;
    for line in text.replace('\r', "").split_inclusive('\n') {
        let word = line.trim().to_ascii_lowercase();
        let name = (word.strip_prefix("#+begin_")).and_then(|w| w.split(' ').next());
        match (&inside, name) {
            (Some(name), _) if word == format!("#+end_{name}") => inside = None,
            (Some(_), _) => out.push_str(line.strip_prefix(',').unwrap_or(line)),
            (None, Some(name)) if name != "quote" => inside = Some(name.to_owned()),
            _ => {}
        }
    }
    out
}
