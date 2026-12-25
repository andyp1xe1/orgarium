use super::{Case, aligned, ok};

pub fn enter_cases() -> Vec<Case> {
    let full = aligned("* TODO [#A] Plan the day", ":work:home:");
    let deep = aligned("** Plan", ":work:");
    let wide = aligned("* 進行 中", ":work:");
    let bare = aligned("* Plan", ":work:");
    let drawer = format!("{bare}\n:PROPERTIES:\n:ID: x\n:END:\nbody\n");
    let planning = format!("{bare}\nSCHEDULED: <2026-11-20 Fri>\n");
    let rows: [(&str, &[&'static str]); 12] = [
        (
            &format!("{full}\nbody\n"),
            &[
                "* TODO", " TODO", "TODO", "DO [", " [#A]", "[#A]", "A]", " Plan", "Plan", "lan",
                " the", "the", "  ", " :work", ":work", "ork:", ":home", "\nbody",
            ],
        ),
        (&format!("{deep}\n"), &["** Plan", "* Plan", " Plan", "an "]),
        (&format!("{wide}\n"), &["進", "行", " 中", "  "]),
        (&drawer, &["* Plan", "Plan", "an ", "  ", "ork", "\n:PROP"]),
        (&planning, &["* Plan", "an ", "ork", "\nSCHED"]),
        (
            "* Plan the day\n",
            &["* Plan", " Plan", "Plan", " the", "the", "\n"],
        ),
        ("* Plan  \n", &["an  ", "  \n", " \n", "\n"]),
        ("* TODO Plan\n", &["DO", "Plan", "\n"]),
        ("* :work:\n", &["* :", ":work", "ork", "\n"]),
        ("* TODO :work:\n", &["DO", ":work", "\n"]),
        ("* [#A] :work:\n", &["#A", ":work", "\n"]),
        ("- p\n- ab\n  more\n- z\n", &["- p", "- ab", "- z"]),
    ];
    rows.iter()
        .flat_map(|(text, places)| places.iter().map(move |&at| ok("return", text, at)))
        .collect()
}

pub fn tab_cases() -> Vec<Case> {
    [
        "- p\n- a\n  more\n- z\n",
        "- p\n- a\n more\n- z\n",
        "- p\n- a\n\n  para\n\n  two\n- z\n",
        "- p\n- a\n  #+begin_src sh\n  ls\n\n    deep\n  #+end_src\n- z\n",
        "- p\n- a\n  | x | y |\n  |---+---|\n  | 1 | 2 |\n  #+TBLFM: $1=1\n- z\n",
        "- p\n- a\n  #+begin_quote\n  said\n  - q\n    - r\n  #+end_quote\n- z\n",
        "- p\n- a\n  :LOG:\n  x\n  :END:\n- z\n",
        "- p\n- a\n  - c\n    - d\n- z\n",
        "- p\n- a\n  - c\n    t\n  text of a\n- z\n",
        "#+begin_quote\n- p\n- a\n  t\n#+end_quote\n",
        "- p\n- [ ] a\n  more\n",
        "+ p\n+ a\n  more\n",
    ]
    .map(|text| ok("indent-item outdent-item", text, "a\n"))
    .into()
}
