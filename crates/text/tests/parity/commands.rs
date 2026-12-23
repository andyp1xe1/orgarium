use super::{Case, Exception, aligned, case};

fn heading_cases() -> Vec<Case> {
    let done = "* DONE x\nCLOSED: [2026-11-01 Sun 10:00]\nbody\n";
    let late = "* TODO x\nDEADLINE: <2026-12-01 Tue> CLOSED: [2026-11-01 Sun 10:00]\n";
    let seqs = "#+TODO: TODO | DONE\n#+TODO: IDEA | SHIPPED\n* x\n";
    let r5 = "todo-right todo-right todo-right todo-right todo-right";
    let l5 = "todo-left todo-left todo-left todo-left todo-left";
    vec![
        case("todo-right", "* x\n", "x", "ok"),
        case("todo-right", "* TODO x\nbody\n", "body", "ok"),
        case("todo-right", done, "x", "ok"),
        case(
            "todo-right",
            "* TODO x\nSCHEDULED: <2026-11-20 Fri>\n",
            "x",
            "ok",
        ),
        case("todo-right", late, "x", "ok"),
        case(
            "todo-right",
            "#+TODO: A | B C\n* B x\nCLOSED: [2026-11-01 Sun 10:00]\n",
            "x",
            "ok",
        ),
        case("todo-left", "* TODO [#A] x\n", "x", "ok"),
        case(
            "todo-left",
            "* DONE x\nCLOSED: [2026-11-01 Sun 10:00] DEADLINE: <2026-12-01 Tue>\n",
            "x",
            "ok",
        ),
        case(
            "todo-right",
            "#+TODO: NEXT WAIT | DONE\n* WAIT x\n",
            "x",
            "ok",
        ),
        case(r5, seqs, "x", "ok ok ok ok ok"),
        case(l5, seqs, "x", "ok ok ok ok ok"),
        case(
            "todo-right todo-right todo-left",
            "* x\nbody\n* y\n",
            "body",
            "ok ok ok",
        ),
        case(
            "todo-right todo-right todo-right todo-right todo-right todo-right todo-right",
            "#+SEQ_TODO: S1 | S2\n#+TODO: T1 | T2\n#+TYP_TODO: Y1 | Y2\n#+TODO: U | V\n* x\n",
            "x",
            "ok ok ok ok ok ok ok",
        ),
        case(
            "todo-left todo-left todo-left",
            "#+SEQ_TODO: S1 | S2\n#+TYP_TODO: Y1 | Y2\n* x\n",
            "x",
            "ok ok ok",
        ),
        case(
            "todo-right",
            "* x\nCLOSED: [2026-11-01 Sun 10:00]\n",
            "x",
            "ok",
        ),
        case(
            "todo-left",
            "* x\nCLOSED: [2026-11-01 Sun 10:00]\n",
            "x",
            "ok",
        ),
        case(
            "todo-left",
            "* TODO x\nCLOSED: [2026-11-01 Sun 10:00]\n",
            "x",
            "ok",
        ),
        case(
            "todo-right",
            "#+TODO: A B | C\n* A x\nCLOSED: [2026-11-01 Sun 10:00]\n",
            "x",
            "ok",
        ),
    ]
}

fn priority_cases() -> Vec<Case> {
    let ups = "priority-up priority-up priority-up priority-up";
    let downs = "priority-down priority-down priority-down priority-down";
    vec![
        case(ups, "* x\n", "x", "ok ok ok ok"),
        case(downs, "* x\n", "x", "ok ok ok ok"),
        case("priority-up priority-down", "* x\n", "x", "ok ok"),
        case("priority-up", "* [#C] x\n", "x", "ok"),
        case(
            "priority-down",
            "#+PRIORITIES: A E C\n* [#D] x\n",
            "x",
            "ok",
        ),
        case("priority-up", "#+PRIORITIES: A E C\n* x\n", "x", "ok"),
        case("priority-up", "#+PRIORITIES: A C D\n* x\n", "x", "error"),
        case("priority-up", "#+PRIORITIES: A C\n* x\n", "x", "ok"),
        case(
            "priority-up priority-up",
            "#+PRIORITIES: 1 20 12\n* [#12] x\n",
            "x",
            "ok ok",
        ),
        case("priority-down", "#+PRIORITIES: 1 20 12\n* x\n", "x", "ok"),
        case(
            "priority-up priority-up",
            "#+PRIORITIES: 1 20 12\n* [#2] x\n",
            "x",
            "ok ok",
        ),
        case(
            "priority-down",
            "#+PRIORITIES: 1 20 12\n* [#20] x\n",
            "x",
            "ok",
        ),
        case("priority-up", "* [#5] x\n", "x", "ok"),
        case("priority-up", "* TODO [#b] x\n", "x", "ok"),
    ]
}

fn level_cases() -> Vec<Case> {
    vec![
        case("demote", "* a\n** b\n", "a", "ok"),
        case("promote", "* a\n** b\n", "b", "ok"),
        case("promote", "* a\n", "a", "error"),
        case(
            "demote",
            "* a\nSCHEDULED: <2026-11-20 Fri>\nbody\n",
            "a",
            "ok",
        ),
        case("demote-subtree", "* a\n** b\n*** c\n* d\n", "a", "ok"),
        case("promote-subtree", "** a\n*** b\nbody\n** c\n", "a", "ok"),
        case("promote-subtree", "* a\n** b\n", "a", "error"),
        case("demote", "#+STARTUP: odd\n* a\n", "a", "ok"),
        case("demote", "#+STARTUP: odd\n** a\n", "a", "ok"),
        case("promote", "#+STARTUP: odd\n*** a\n", "a", "ok"),
        case("promote", "#+STARTUP: odd\n** a\n", "a", "ok"),
        case("promote", "#+STARTUP: odd\n**** a\n", "a", "ok"),
        case("promote", "#+STARTUP: odd\n* a\n", "a", "error"),
        case(
            "demote-subtree",
            "#+STARTUP: odd\n* a\n*** b\n** c\n* d\n",
            "a",
            "ok",
        ),
        case(
            "promote-subtree",
            "#+STARTUP: odd\n*** a\n***** b\n**** c\n*** d\n",
            "a",
            "ok",
        ),
        case(
            "demote",
            "#+STARTUP: odd\n#+STARTUP: oddeven\n* a\n",
            "a",
            "ok",
        ),
        case("demote", "#+STARTUP: oddeven odd\n* a\n", "a", "ok"),
        case("demote", "#+startup: ODD\n* x\n", "x", "ok"),
        case("demote", "#+STARTUP: odd\n**** a\n", "a", "ok"),
        case("promote", "#+STARTUP: odd\n****** a\n", "a", "ok"),
        case("demote", "* a\n#+STARTUP: odd\n", "a", "ok"),
        case("demote", ":NOTES:\n#+STARTUP: odd\n:END:\n* x\n", "x", "ok"),
        case(
            "demote",
            "#+BEGIN: clocktable\n#+STARTUP: odd\n#+END:\n* x\n",
            "x",
            "ok",
        ),
        case(
            "demote",
            "* y\n:PROPERTIES:\n#+STARTUP: odd\n:END:\n* x\n",
            "x",
            "ok",
        ),
        case(
            "demote",
            "#+begin_src\n#+STARTUP: odd\n#+end_src\n* x\n",
            "x",
            "ok",
        ),
        case("demote", "#+STARTUP: hidestars\u{a0}odd\n* x\n", "x", "ok"),
        case("demote", "#+STARTUP: odd\u{a0}\n* x\n", "x", "ok"),
        case(
            "demote",
            "#+STARTUP: odd\n#+STARTUP: hidestars\n* x\n",
            "x",
            "ok",
        ),
    ]
}

fn checkbox_cases() -> Vec<Case> {
    let tree = "* h [/] [%]\n- [-] p [0/2]\n  - [X] a\n  - [ ] b\n- [ ] q\n";
    vec![
        case("checkbox", "- [ ] a\n- [-] b\n- [X] c\n", "a", "ok"),
        case("checkbox", "- [ ] a\n- [-] b\n- [X] c\n", "b", "ok"),
        case("checkbox", "- [ ] a\n- [-] b\n- [X] c\n", "c", "ok"),
        case("checkbox", "1. [ ] one\n", "one", "ok"),
        case("checkbox", "- plain\n", "plain", "ok"),
        case("checkbox", tree, "] b", "ok"),
        case("checkbox checkbox", tree, "] b", "ok ok"),
        case("checkbox", tree, "] a", "ok"),
        case("checkbox", tree, "] p", "ok"),
        case("checkbox", tree, "] q", "ok"),
        case(
            "checkbox",
            "* h [/]\n- [ ] p\n  - [ ] a\n  - [ ] b\n",
            "] p",
            "ok",
        ),
        case(
            "checkbox",
            "* h [/]\n- plain [/]\n  - [ ] a\n  - [ ] b\n* next [/]\n- [ ] z\n",
            "] a",
            "ok",
        ),
        case(
            "checkbox",
            "* h [%]\nText [/] here.\n- [ ] a\n- [X] b\n\nMore\n- [ ] c\n",
            "] a",
            "ok",
        ),
        case("checkbox", "- [ ] a\n  - [X] b\n  - [ ] c\n", "] c", "ok"),
    ]
}

fn list_cases() -> Vec<Case> {
    vec![
        case(
            "checkbox",
            "* h [/]\n- [ ] parent\n\n\n  - [ ] child\n",
            "] child",
            "ok",
        ),
        case(
            "checkbox",
            "* h [/]\n- [ ] parent\n\n  - [ ] child\n",
            "] child",
            "ok",
        ),
        case(
            "checkbox",
            "* h [/]\n- [ ] a\n text\n- [ ] b\n",
            "] b",
            "ok",
        ),
        case(
            "checkbox",
            "* h [/]\n  - [ ] a\n text\n  - [ ] b\n",
            "] b",
            "ok",
        ),
        case(
            "checkbox",
            "* h [/]\n- [X] p [2/2]\n  - [X] a\n  - [X] b\n",
            "] p",
            "ok",
        ),
        case(
            "checkbox",
            "* h [/]\n- [ ] a\n#+begin_quote\n- [ ] q\n#+end_quote\n- [ ] b\n",
            "] b",
            "ok",
        ),
        case(
            "checkbox",
            "* h [/]\n:PROPERTIES:\n:ORDERED: t\n:END:\n- [ ] a\n- [ ] b\n",
            "] b",
            "error",
        ),
        case(
            "checkbox checkbox",
            "* h [/]\n:PROPERTIES:\n:ORDERED: t\n:END:\n- [ ] a\n- [ ] b\n",
            "] a",
            "ok ok",
        ),
        case(
            "checkbox",
            "* h [/]\n:PROPERTIES:\n:ORDERED: t\n:END:\n- [X] a\n- [X] b\n- [ ] c\n",
            "] a",
            "ok",
        ),
        case(
            "checkbox",
            "* h [/]\n:PROPERTIES:\n:ORDERED: t\n:END:\n- [ ] a\n  - [X] a1\n- [ ] b\n",
            "] b",
            "ok",
        ),
        case(
            "checkbox",
            "* h\n:PROPERTIES:\n:ORDERED: nil\n:END:\n- [ ] a\n- [ ] b\n",
            "] b",
            "ok",
        ),
    ]
}

fn tag_cases() -> Vec<Case> {
    let tagged = format!("{}\n** b\n", aligned("* TODO a", ":t:"));
    let tabbed = format!("* TODO x{}:abc:\n", "\t".repeat(8));
    vec![
        case("demote", &tagged, "a", "ok"),
        case("demote-subtree", &tagged, "a", "ok"),
        case(
            "todo-left",
            &format!("{}\n", aligned("* x", ":a:")),
            "x",
            "ok",
        ),
        case(
            "todo-right",
            &format!("{}\n", aligned("* TODO x", ":a:b:")),
            "x",
            "ok",
        ),
        case(
            "priority-up",
            &format!("{}\n", aligned("* TODO [#B] x", ":a:")),
            "x",
            "ok",
        ),
        case(
            "priority-down",
            &format!("{}\n", aligned("* x", ":a:")),
            "x",
            "ok",
        ),
        case(
            "promote",
            &format!("* a\n{}\n", aligned("** b", ":t:x:")),
            "b",
            "ok",
        ),
        case("todo-right", &tabbed, "x", "ok"),
        case("demote", &tabbed, "x", "ok"),
        case(
            "todo-right",
            &format!("* x{}:abc:\n", "\t".repeat(9)),
            "x",
            "ok",
        ),
        case(
            "todo-right",
            &format!("{}\n", aligned("* 進行", ":a:")),
            "行",
            "ok",
        ),
        case(
            "demote",
            &format!("{}\n", aligned("* TODO 進行", ":a:")),
            "行",
            "ok",
        ),
        case(
            "checkbox",
            &format!("{}\n- [ ] a\n", aligned("* h [/]", ":t:")),
            "] a",
            "ok",
        ),
    ]
}

pub fn cases() -> Vec<Case> {
    let mut cases = heading_cases();
    cases.extend(priority_cases());
    cases.extend(level_cases());
    cases.extend(checkbox_cases());
    cases.extend(list_cases());
    cases.extend(tag_cases());
    cases
}

pub fn exceptions() -> Vec<Exception> {
    let tags = "Org aligns tags to its tags column; the app keeps them in the column they were in";
    let uneven = "Org's list commands nest an unevenly indented list in their own way; the app nests it as Org's parser does";
    vec![
        (
            case("todo-left", "* x :a:\n", "x", "ok"),
            "* DONE x :a:\nCLOSED: [2026-11-27 Fri 10:05]\n",
            tags,
        ),
        (
            case("priority-up", "* TODO [#B] x :a:\n", "x", "ok"),
            "* TODO [#A] x :a:\n",
            tags,
        ),
        (
            case("checkbox", "- [ ] long\n  more\n", "more", "error"),
            "- [X] long\n  more\n",
            "Org toggles only from an item's first line; the app from any line of the item",
        ),
        (
            case("checkbox", " \t- [ ] p [/]\n\t - [ ] c\n", "] c", "ok"),
            " \t- [ ] p [0/0]\n\t - [X] c\n",
            "Org's list commands count a tab to the next tab stop; the app counts it eight, as Org's parser does",
        ),
        (
            case(
                "checkbox",
                "- [ ] a [/]\n    - [ ] b [/]\n  text [/]\n      - [ ] c\n",
                "] c",
                "ok",
            ),
            "- [-] a [1/2]\n    - [ ] b [0/0]\n  text [1/2]\n      - [X] c\n",
            uneven,
        ),
        (
            case(
                "checkbox",
                "* h [/]\n  - [ ] a\n- [ ] b\n\n  para\n  - [ ] c\n",
                "] b",
                "ok",
            ),
            "* h [0/2]\n  - [ ] a\n- [ ] b\n\n  para\n  - [ ] c\n",
            uneven,
        ),
    ]
}
