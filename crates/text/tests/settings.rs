use org_text::Note;
use std::path::Path;
use testkit::Rng;
use testkit::under;

fn settings_lines(text: &str) -> String {
    let note = Note::new(text);
    let Some(r) = note.settings_text() else {
        return String::new();
    };
    let first = text[..r.start].matches('\n').count() + 1;
    let lines = text[r].split('\n').count();
    let blank_or_comment = |n: usize| {
        (text.split('\n').nth(n - 1).map(str::trim))
            .is_none_or(|l| l.is_empty() || l == "#" || l.starts_with("# "))
    };
    (first..first + lines)
        .filter(|&n| !blank_or_comment(n))
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

const CASES: [&str; 33] = [
    "#+title: T\n#+NAME[x]: n\n| a |\n",
    "#+title: T\n#+caption[short caption]: Long\n#+author: Me\n",
    "#+title: T\n#+caption[short caption]: Long\n| a |\n",
    "#+title: T\n#+results[a b]: r\n\n#+author: Me\n",
    "#+title: T\n#+author: me\n\nBody\n",
    "#+name: n\n#+author: a\n",
    "#+title: T\n#+name: n\n# comment\n",
    "#+title: T\n#+name: n\n#+call: f()\n#+author: a\n",
    "#+title: T\n#+begin: x\n#+author: a\n",
    "#+title: T\n#+name: t\n| a |\n",
    "#+title: T\n#+name: t\n\n| a |\n",
    "#+title: T\n#+attr_html: :a\n#+caption: c\n#+author: a\n",
    "#+title: T\n#+attr_html: :a\nCLOCK: [2026-11-28 Sat 10:00]\n",
    "#+title: T\n#+name: x\n* H\n",
    "#+title: T\n#+name: x",
    ":PROPERTIES:\n  :ID: x\n:END:\n#+title: A\n",
    "# c\n:PROPERTIES:\n:ID: x\n:END:\n# d\n#+title: A\n",
    "Text\n#+title: T\n",
    "#+title: T\n# c\n#+author: a\n",
    "#+author: a\n# c\n#+title: T\n",
    "#+title: T\n# c\nText\n#+author: a\n",
    "#+title: T\n# c\n#+name: t\n| a |\n",
    "#+title: T\n#+name: n\n# c\n#+author: a\n",
    "#+title: T\n# c\n#+name: n\n#+results[a b]: r\n\nText\n",
    "#+title: T\n\n# c\n\n  #\n\n#+author: a\n\n# d\n",
    "#+title: T\n# c\n# d\n#+author: a\n",
    "# c\n\n# d\n",
    "#+title: T\n#+begin_comment\nc\n#+end_comment\n#+author: a\n",
    "#+title: T\n#+begin:\n#+end:\n#+author: a\n",
    "#+title: T\n#+name: n\n#+begin:\n#+author: a\n",
    "#+title: T\n#+begin_x:\n#+author: a\n",
    "#+title: T\n#+attr_html: :a\nCLOCK: bad\n",
    "#+title: T\n#+name: n\n  clock:bad\n",
];

fn random_top(rng: &mut Rng) -> String {
    const PIECES: [&str; 19] = [
        "#+NAME[x]: n\n",
        "#+caption[short caption]: c\n",
        "#+RESULTS[a b]:\n",
        "#+title: T\n",
        "#+author: me\n",
        "#+name: n\n",
        "#+attr_html: :a\n",
        "#+caption[s]: c\n",
        "#+call: f()\n",
        "#+begin: x\n",
        "#+begin:\n",
        "# comment\n",
        "\n",
        "| a |\n",
        "Text\n",
        "* H\n",
        "CLOCK: [2026-11-28 Sat 10:00]\n",
        "CLOCK: bad\n",
        "#+results:\n",
    ];
    let mut out = String::new();
    if rng.one_in(4) {
        out.push_str(":PROPERTIES:\n:ID: x\n:END:\n");
    }
    for _ in 0..1 + rng.below(8) {
        out.push_str(PIECES[rng.below(PIECES.len())]);
    }
    out
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_settings_are_the_keyword_elements_org_element_reads() {
    let emacs = match testkit::emacs::Emacs::find() {
        Ok(e) => e,
        Err(why) => return testkit::skipped("settings as org-element reads them", &why),
    };
    let mut rng = Rng::new(11);
    let mut docs: Vec<String> = CASES.iter().map(|s| s.to_string()).collect();
    docs.extend((0..testkit::cases(400, 4000)).map(|_| random_top(&mut rng)));
    let refs: Vec<&str> = docs.iter().map(String::as_str).collect();
    let script = under(Path::new(env!("CARGO_MANIFEST_DIR")), "tests/settings.el");
    let (_, theirs) = emacs.run(&script, &refs);
    for (doc, org) in docs.iter().zip(theirs) {
        assert_eq!(settings_lines(doc), org, "{doc:?}");
    }
}

#[test]
fn finding_the_settings_after_a_key_costs_what_the_edit_reaches() {
    let text = format!("{}\n* Body\n", "#+attr_html: :class x\n".repeat(5000));
    let before = org_text::settings_visits();
    let mut note = Note::new(text.as_str());
    let read = org_text::settings_visits() - before;
    assert!(
        read <= 2 * 5002,
        "a fresh read visits each block a bounded number of times: {read}"
    );
    assert_eq!(
        note.settings_text().map(|r| r.len()),
        Some(text.find("\n\n").unwrap())
    );
    let before = org_text::settings_visits();
    for c in "typing under the heading".chars() {
        let at = note.text().len();
        note.replace(at..at, &c.to_string());
    }
    let typed = org_text::settings_visits() - before;
    assert!(typed <= 24 * 8, "{typed} visits for 24 keys");
    let mid = text.find(":class x").unwrap() + 8;
    let before = org_text::settings_visits();
    note.replace(mid..mid, "y");
    assert!(
        org_text::settings_visits() - before <= 8,
        "a key in a setting's value"
    );
}
