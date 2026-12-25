use super::{Case, aligned, ok};

fn map(cmd: &'static str, at: &'static str, texts: &[&str]) -> Vec<Case> {
    texts.iter().map(|t| ok(cmd, t, at)).collect()
}

fn inline_and_element_cases() -> Vec<Case> {
    let mut out = map(
        "checkbox",
        "] a",
        &[
            "* H [fn::[0/1]]\n- [ ] a\n",
            "* H *[0/1]* /[0/1]/ _[0/1]_ +[0/1]+\n- [ ] a\n",
            "* H [fn::/[0/1]/]\n- [ ] a\n",
            "* H [[https://x.org][done [0/1] now]]\n- [ ] a\n",
            "* H ~[0/1]~ =[0/1]=\n- [ ] a\n",
            "* H\n[fn:1] [/]\n- [ ] a\n",
            "* H\n- tag [/] :: body\n  - [ ] a\n",
            "* H\n#+CAPTION: [/]\n- [ ] a\n",
            "* H\n#+CAPTION[short [/]]: long [/]\n- [ ] a\n",
            "* H\n#+CAPTION: [/]\n\n- [ ] a\n",
            "* H\n#+CAPTION: [/]\n#+NAME: tbl\n- [ ] a\n",
            "* H\n- [ ] a\n#+CAPTION: [/]\nCLOCK: bad\n",
            "* H\n- [ ] a\n#+CAPTION: [/]\nclock: bad\n",
            "#+TITLE: T [/]\n- [ ] a\n",
            "* H\n#+begin_verse\n[/] [%]\n#+end_verse\n- [ ] a\n",
            "* H\n- [ ] a\n  #+begin_verse\n  [/]\n  #+end_verse\n",
            "* H\n| [/] |\n- [ ] a\n",
            "* H\n#+begin_src org\n[/]\n#+end_src\n- [ ] a\n",
            "* H\n#+begin_example\n[/]\n#+end_example\n- [ ] a\n",
            "* H\n#+begin_comment\n[/]\n#+end_comment\n- [ ] a\n",
            "* H [/]\n:PROPERTIES:\n:FOO: [/]\n:END:\n- [ ] a\n",
        ],
    );
    out.push(ok(
        "checkbox",
        "* H [/]\n- [ ] p [fn::[/]] *[0/2]*\n  - [ ] c1\n  - [ ] c2\n",
        "] c1",
    ));
    out.push(ok(
        "checkbox",
        &format!("{}\n- [ ] a\n", aligned("* H [fn::[/]]", ":tag:")),
        "] a",
    ));
    out
}

fn container_cases() -> Vec<Case> {
    let mut out = map(
        "checkbox",
        "] a",
        &[
            "* H [/]\n- [ ] a\n#+begin_quote\n[/]\n- [ ] q1\n- [X] q2\n#+end_quote\n",
            "* H [/]\n- [ ] a\n#+begin_quote\n[/]\n#+end_quote\n",
            "* H [/]\n- [ ] a\n#+begin_center\n[/]\n- [X] c1\n#+end_center\n#+begin_note\n[/]\n- [ ] n1\n#+end_note\n",
            "* H [/]\n- [ ] a\n:NOTES:\n[/]\n- [ ] d1\n- [X] d2\n:END:\n",
            "* H [/]\n- [ ] a\n:NOTES:\n[/]\n:END:\n",
            "* H [/]\n- [ ] a\n:NOTES:\n\n[/]\n\n- [ ] d1\n\n:END:\n",
            "* H [/]\n- [ ] a\n#+BEGIN: clocktable\n[/]\n- [ ] d1\n#+END:\n",
            "* H [/]\n- [ ] a\n:NOTES:\n[/]\n- [ ] d1\n#+begin_quote\n[/]\n- [X] q1\n#+end_quote\n:END:\n",
            "* H [/]\n- [ ] a\n#+begin_quote\n[/]\n- [ ] q1\n:NOTES:\n[/]\n- [X] d1\n:END:\n#+end_quote\n",
            "* H [/]\n- [ ] a\n  para [/]\n",
            "  - [ ] a\n- [ ] b\n\n  para [/]\n",
            "* H [/]\n- [ ] a\n- [ ] p [/]\n  #+begin_quote\n  [/]\n  - [X] q1\n  #+end_quote\n",
            "* H [/]\n- [ ] a\n- plain\n  #+begin_quote\n  [/]\n  - [X] q1\n  #+end_quote\n",
            "* H [/]\n- [ ] a\n#+begin_quote\n[/]\n- [ ] q1\n",
            "Top [/]\n- [ ] a\n#+begin_quote\n[/]\n- [X] q1\n#+end_quote\n:NOTES:\n[/]\n- [ ] d1\n:END:\n* Next [/]\n- [ ] z\n",
        ],
    );
    out.extend(map(
        "checkbox",
        "] q1",
        &[
            "* H [/]\n- [ ] a\n#+begin_quote\n[/]\n- [ ] q1\n- [X] q2\n#+end_quote\n",
            "* H [/]\n- [ ] a\n#+begin_quote\n[/]\n- [ ] q1\n\n\n- [X] q2\n#+end_quote\n",
            "* H [/]\n#+begin_quote\n[/]\n- [ ] q1\n#+end_quote\n:NOTES:\n[/]\n- [X] d1\n:END:\n",
            "* H [/]\n- plain\n  #+begin_quote\n  [/]\n  - [ ] q1\n  #+end_quote\n",
        ],
    ));
    out.extend(map(
        "checkbox",
        "] c1",
        &[
            "* H [/]\n- [ ] p\n  para [/]\n  - [ ] c1\n  - [ ] c2\n",
            "* H [/]\n- [ ] p\n  - [ ] c1\n\n  para [/]\n  - [ ] c2\n",
            "* H [/]\n- [ ] p\n  more [/]\n  - [ ] c1\n",
            "* H [/]\n- [ ] p\n  #+CAPTION: [/]\n  - [ ] c1\n",
            "* H [/]\n- [ ] p [/]\n  - [ ] c1\n  #+begin_quote\n  [/]\n  - [X] q1\n  #+end_quote\n",
            "* H [/]\n- [ ] p [/]\n  - [ ] c1\n  :NOTES:\n  [/]\n  - [X] d1\n  :END:\n",
        ],
    ));
    out.extend(map(
        "checkbox",
        "] b",
        &[
            "* H [/]\n- a\n  #+begin_quote\n  - [ ] q\n  #+end_quote\n\n\n- [ ] b\n",
            "* H [/]\n- [ ] a\n  - [X] a1\n  #+begin_quote\n  x\n  #+end_quote\n\n\n- [ ] b\n",
            "* H [/]\n:PROPERTIES:\n:ORDERED: t\n:END:\n- [ ] a\n  #+begin_quote\n  x\n  #+end_quote\n\n\n- [ ] b\n",
            "* H [/]\n#+begin_quote\n[/]\n- a\n  #+begin_center\n  - [ ] q\n  #+end_center\n\n\n- [ ] b\n#+end_quote\n",
        ],
    ));
    out.push(ok(
        "checkbox",
        "  - [ ] a\n- [ ] b [/]\n\n  para [/]\n  - [ ] c\n",
        "] c",
    ));
    out.push(ok(
        "checkbox",
        "* H [/]\n#+begin_quote\n[/]\n- [ ] q1\n#+begin_center\n[/]\n- [X] q2\n#+end_center\n#+end_quote\n",
        "] q2",
    ));
    out.push(ok(
        "checkbox",
        "* H [/]\n- [ ] p\n  - [ ] c1\n    para [/]\n    - [ ] g1\n  - [ ] c2\n",
        "] g1",
    ));
    out
}

fn checkbox_cookie_data_cases() -> Vec<Case> {
    let mut out = map(
        "checkbox",
        "] a",
        &[
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: todo\n:END:\n- [ ] a\n- plain [/]\n  - [ ] b\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: checkbox\n:END:\n- [ ] a\n** DONE sub\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n- [ ] a\n  - [X] a1\n#+begin_quote\n[/]\n- [ ] q\n  - [X] q1\n#+end_quote\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n- [ ] a\n:NOTES:\n[/]\n- [ ] d1\n  - [X] d2\n:END:\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n- [ ] a\n** Sub\n- [X] b\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: mytodo\n:END:\n- [ ] a\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: my-todo\n:END:\n- [ ] a\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: my_todo\n:END:\n- [ ] a\n",
            "* H [%]\n- [ ] a\n- [ ] b\n- [ ] c\n",
        ],
    );
    out.extend(map(
        "checkbox",
        "] c1",
        &[
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: todo recursive\n:END:\n- [ ] p [/]\n  - [ ] c1\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n- [ ] p [/]\n  - [ ] c1\n  - [ ] c2\n    - [X] g1\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: checkbox recursive\n:END:\n- [ ] p [/]\n  - [ ] c1\n  - [ ] c2\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: RECURSIVE\n:END:\n- [ ] p [/]\n  - [ ] c1\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n- plain [/]\n  - [ ] c1\n    - [X] g1\n",
            "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n- [ ] p [/]\n  - [ ] c1\n  #+begin_quote\n  [/]\n  - [X] q1\n  #+end_quote\n",
            "* H [/]\nSCHEDULED: <2026-11-27 Fri>\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n- [ ] p\n  - [ ] c1\n",
            "* P\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n** H [/]\n- [ ] p\n  - [ ] c1\n",
            "#+PROPERTY: COOKIE_DATA recursive\n* H [/]\n- [ ] p\n  - [ ] c1\n",
            ":PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\nTop [/]\n- [ ] p\n  - [ ] c1\n",
            "#+PROPERTY: COOKIE_DATA recursive\nTop [/]\n- [ ] p\n  - [ ] c1\n",
            "* H [/]\n\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n- [ ] p\n  - [ ] c1\n",
        ],
    ));
    out.push(ok(
        "checkbox",
        "* H [/]\n:PROPERTIES:\n:COOKIE_DATA: todo\n:END:\n#+begin_quote\n[/]\n- [ ] q1\n#+end_quote\n",
        "] q1",
    ));
    out
}

fn todo_basic_cases() -> Vec<Case> {
    let mut out = map(
        "todo-right",
        "TODO a",
        &[
            "* P [/] [%]\n** TODO a\n** TODO b\n** plain\n",
            "* P [%]\n** TODO a\n** TODO b\n** TODO c\n",
            "* P [/]\nBody [/]\n** TODO a\n",
            "* P [fn::[/]]\n** TODO a\n",
            "* P *[/]*\n** TODO a\n",
            "* P [/] *[%]* [fn::[/]]\n** TODO a\n** DONE b\n",
            "* P [/]\n** TODO a\n** COMMENT TODO b\n** TODO COMMENT c\n",
            "* P [/]\n** TODO a\n** DONE b :ARCHIVE:\n",
            "* P [/]\n** TODO a\nSCHEDULED: <2026-11-27 Fri +1d>\n** DONE b\n",
            "* P [2/2]\n** TODO a\nSCHEDULED: <2026-11-27 Fri +1d>\n** DONE b\n",
            "#+TODO: TODO | DONE\n* P [/]\n** TODO a\nSCHEDULED: <2026-11-27 Fri +1d>\n:PROPERTIES:\n:REPEAT_TO_STATE: DONE\n:END:\n",
            "* P [/]\n** TODO a",
        ],
    );
    out.extend(map(
        "todo-right",
        "TODO g",
        &[
            "* P [/]\n** C [/]\n*** TODO g\n",
            "* P [/]\n** TODO c\n*** TODO g\n",
            "* P [/]\n*** TODO g\n** TODO c\n",
        ],
    ));
    out.extend([
        ok("todo-right", "* P [/]\n** TODO a\n** plain\n", "plain"),
        ok("todo-right", "* P [/]\n** DONE a\n** TODO b\n", "DONE a"),
        ok("todo-right", "* P [%]\n** DONE a\n", "DONE a"),
        ok("todo-right", "* TODO P [/]\n** DONE a\n", "TODO P"),
        ok("todo-right", "* P [/]\n*** TODO g1\n** TODO c\n*** DONE g2\n", "TODO g1"),
        ok("todo-right", "* P [/]\n** TODO c\n*** DONE g\n** DONE d\n", "TODO c"),
        ok("todo-right", "#+TODO: NEXT WAIT | DONE CANCELLED\n* P [/] [%]\n** WAIT a\n** CANCELLED b\n** NEXT c\n", "WAIT a"),
        ok("todo-left", "* P [1/1]\n** a\nSCHEDULED: <2026-11-27 Fri +1d>\n** DONE b\n", "** a"),
        ok("todo-right todo-right todo-right", "* P [/] [%]\n** a\n** TODO b\n", "** a"),
        ok("todo-right", &format!("{}\n** TODO a\n** TODO b\n", aligned("* P [/] [%]", ":tag:")), "TODO a"),
        ok("todo-right", &format!("{}\n** TODO a\n", aligned("* P [fn::[/]]", ":tag:")), "TODO a"),
        ok("todo-right", &format!("{}\n** TODO a\n", aligned("* 進行 [/]", ":tag:")), "TODO a"),
    ]);
    out
}

fn todo_cookie_data_cases() -> Vec<Case> {
    let mut out = map(
        "todo-right",
        "TODO g",
        &[
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n** TODO c [/]\n*** TODO g\n*** DONE h\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: todo recursive\n:END:\n** C [/]\n*** TODO g\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: RECURSIVE\n:END:\n** C [/]\n*** TODO g\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: TODO RECURSIVE\n:END:\n** C [/]\n*** TODO g\n",
            "* GP [/]\n** P [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n*** C [/]\n**** TODO g\n",
            "* GP [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n** P [/]\n*** C [/]\n**** TODO g\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n** C [/]\n:PROPERTIES:\n:COOKIE_DATA: checkbox\n:END:\n*** TODO g\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n** C [/]\n:PROPERTIES:\n:COOKIE_DATA: todo\n:END:\n*** TODO g\n",
            "* GP [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n** P [/]\n:PROPERTIES:\n:COOKIE_DATA: checkbox\n:END:\n*** C [/]\n**** TODO g\n",
            "* GP [/]\n** P [/]\n:PROPERTIES:\n:COOKIE_DATA: checkbox recursive\n:END:\n*** TODO g\n",
            "#+PROPERTY: COOKIE_DATA recursive\n* P [/]\n** C [/]\n*** TODO g\n",
            ":PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n* P [/]\n** C [/]\n*** TODO g\n",
            "#+PROPERTY: COOKIE_DATA recursive\n* GP [/]\n** P [/]\n:PROPERTIES:\n:COOKIE_DATA:\n:END:\n*** C [/]\n**** TODO g\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: todo\n:COOKIE_DATA+: recursive\n:END:\n** C [/]\n*** TODO g\n",
            "* GP [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n** P [/]\n*** C [/]\n:PROPERTIES:\n:COOKIE_DATA+: todo\n:END:\n**** TODO g\n",
            "#+PROPERTY: COOKIE_DATA todo\n#+PROPERTY: COOKIE_DATA+ recursive\n* P [/]\n** C [/]\n*** TODO g\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: nonrecursive\n:END:\n** C [/]\n*** TODO g\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: my-recursive\n:END:\n** C [/]\n*** TODO g\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: my_recursive\n:END:\n** C [/]\n*** TODO g\n",
        ],
    );
    out.extend(map(
        "todo-right",
        "TODO a",
        &[
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: checkbox\n:END:\n** TODO a\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: CHECKBOX\n:END:\n** TODO a\n",
            "* P [/]\n:PROPERTIES:\n:COOKIE_DATA: todo\n:END:\n** TODO a\n",
        ],
    ));
    out.push(ok(
        "todo-right",
        "* GP [/]\n** P [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n*** TODO c\n**** DONE g\n",
        "TODO c",
    ));
    out
}

pub fn cases() -> Vec<Case> {
    let mut cases = inline_and_element_cases();
    cases.extend(container_cases());
    cases.extend(checkbox_cookie_data_cases());
    cases.extend(todo_basic_cases());
    cases.extend(todo_cookie_data_cases());
    cases
}
