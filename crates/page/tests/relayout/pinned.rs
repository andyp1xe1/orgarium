pub(super) fn edits() -> Vec<(String, usize, Vec<&'static str>)> {
    let nested = "#+begin_quote\n#+begin_center\nbody\n#+end_center\n#+end_quote\n\nafter\n";
    let code = format!(
        "{}#+begin_src text\n{}#+end_src\n\nafter\n",
        "x\n\n".repeat(47),
        "x\n".repeat(250)
    );
    let settings = "#+title: T\n#+author: me\n#+a: 1\n#+b: 2\n#+c: 3\n#+d: 4\n\nBody\n";
    let titles = "#+title: A\n#+title: B\n#+author: me\n\nBody\n";
    let quote = "Before\n\n#+begin_quote\nBody\n#+end_quote\n";
    let todo = "#+TODO: NEXT | DONE\n\n* NEXT Fix it\n";
    let at = |text: &str, s: &str| text.find(s).unwrap();
    let mut all = vec![
        ("- a\n\n  t1\n\n  t2\n- b\n".to_owned(), 4, vec!["\n"]),
        (
            nested.to_owned(),
            at(nested, "body") + 2,
            vec!["x", "\n", "y"],
        ),
        (code, 0, vec!["\n", "\n"]),
        (
            settings.replace("#+author", "x\n#+author"),
            at(settings, "\n") + 2,
            vec!["backspace", "backspace", "\n", "y"],
        ),
        (
            settings.to_owned(),
            at(settings, "#+a"),
            vec!["x", "\n", "y"],
        ),
        (
            format!("x\n{settings}"),
            1,
            vec!["backspace", "x", "backspace"],
        ),
        (
            titles.to_owned(),
            "#+title: A\n".len(),
            vec!["backspace", "backspace", "x"],
        ),
        (
            format!("x\n{titles}").replace("#+author: me\n", ""),
            1,
            vec!["backspace", "x"],
        ),
        (quote.to_owned(), at(quote, "Body"), vec!["backspace"; 3]),
        (
            todo.to_owned(),
            at(todo, " |"),
            vec![
                "backspace",
                "backspace",
                "backspace",
                "backspace",
                "W",
                "A",
                "I",
                "T",
            ],
        ),
        (
            "* a\nb\n".to_owned(),
            6,
            vec!["backspace", "left", "left", "left", "ctrl-z"],
        ),
        (
            "* a\nb".to_owned(),
            5,
            vec!["\n", "left", "left", "left", "left", "ctrl-z"],
        ),
    ];
    all.extend(links());
    all
}

fn links() -> Vec<(String, usize, Vec<&'static str>)> {
    let at = |text: &str, s: &str| text.find(s).unwrap();
    let mut all = Vec::new();
    let links = "See [[https://example.org][the site]] and [[id:x]] on <2026-11-28 Sat>.\n* H\nSCHEDULED: <2026-11-28 Sat>\n\nBelow\n";
    let keys = vec![
        "left",
        "right",
        "right",
        "x",
        "backspace",
        "y",
        "left",
        "backspace",
    ];
    for (needle, k) in [
        ("[[https", 0),
        ("site", 2),
        ("[[id", 0),
        ("x]]", 1),
        ("<2026", 0),
    ] {
        all.push((links.to_owned(), at(links, needle) + k, keys.clone()));
    }
    all.push((
        links.to_owned(),
        at(links, " on"),
        vec!["backspace", "left", "backspace", "right"],
    ));
    all.push((
        links.to_owned(),
        links.rfind("Sat>").unwrap() + 4,
        vec!["left", "x", "right", "backspace"],
    ));
    all
}
