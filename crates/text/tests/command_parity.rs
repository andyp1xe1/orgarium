mod parity;

use org_model::{Moment, PlanningKind};
use org_text::{Note, Selection, TextEditor};
use parity::{Case, Exception, commands, cookies, keys, planning, repeat};
use std::path::Path;
use testkit::under;

fn now() -> Moment {
    Moment {
        date: chrono::NaiveDate::from_ymd_opt(2026, 11, 27).unwrap(),
        time: chrono::NaiveTime::from_hms_opt(10, 5, 0),
        until: None,
    }
}

fn on_box(e: &TextEditor) -> bool {
    let i = e.note.block_holding(e.sel.head);
    let item = i.and_then(|i| e.note.doc().blocks.get(i)).map(|b| &b.kind);
    matches!(item, Some(org_model::BlockKind::ListItem(it)) if it.checkbox.is_some())
}

fn plan(e: &mut TextEditor, h: usize, kind: PlanningKind, set: bool) -> bool {
    let stamp = set.then(|| org_syntax::parse_timestamp("<2026-12-01 Tue>").unwrap().0);
    e.set_planning(h, kind, stamp);
    true
}

fn run(commands: &str, text: &str, at: usize) -> String {
    let mut e = TextEditor::new(text);
    e.set_selection(Selection::caret(at));
    let mut steps = Vec::new();
    let mut last = "";
    for command in commands.split(' ') {
        let h = e.heading_at_caret();
        let again = last == command;
        let ok = match (command, h) {
            ("checkbox", _) => !on_box(&e) || e.toggle_checkbox_at_caret(),
            ("return", _) => {
                e.enter();
                true
            }
            ("indent-item", _) => e.indent_items(false),
            ("outdent-item", _) => e.indent_items(true),
            ("todo-right", Some(h)) => {
                e.cycle_todo(h, true, now());
                true
            }
            ("todo-left", Some(h)) => {
                e.cycle_todo(h, false, now());
                true
            }
            ("priority-up", Some(h)) => e.shift_priority(h, true, again),
            ("priority-down", Some(h)) => e.shift_priority(h, false, again),
            ("demote", Some(h)) => e.shift_level(h, true, false),
            ("promote", Some(h)) => e.shift_level(h, false, false),
            ("demote-subtree", Some(h)) => e.shift_level(h, true, true),
            ("promote-subtree", Some(h)) => e.shift_level(h, false, true),
            ("schedule", Some(h)) => plan(&mut e, h, PlanningKind::Scheduled, true),
            ("deadline", Some(h)) => plan(&mut e, h, PlanningKind::Deadline, true),
            ("unschedule", Some(h)) => plan(&mut e, h, PlanningKind::Scheduled, false),
            ("undeadline", Some(h)) => plan(&mut e, h, PlanningKind::Deadline, false),
            _ => panic!("{command} has no heading in {text:?}"),
        };
        assert_eq!(
            e.note.doc(),
            Note::new(e.text()).doc(),
            "incremental reparse mismatch after {command} in {text:?}"
        );
        steps.push(format!("{}\n{}", if ok { "ok" } else { "error" }, e.text()));
        last = command;
    }
    steps.join("\x1e")
}

fn statuses(steps: &str) -> String {
    let status = |s: &str| s.split('\n').next().unwrap_or_default().to_owned();
    steps
        .split('\x1e')
        .map(status)
        .collect::<Vec<_>>()
        .join(" ")
}

fn last_text(steps: &str) -> &str {
    let last = steps.rsplit('\x1e').next().unwrap_or_default();
    last.split_once('\n').map_or("", |(_, t)| t)
}

fn org(what: &str, cases: &[Case]) -> Option<Vec<String>> {
    let emacs = match testkit::emacs::Emacs::find() {
        Ok(e) => e,
        Err(why) => {
            testkit::skipped(what, &why);
            return None;
        }
    };
    let docs: Vec<String> = cases
        .iter()
        .map(|(cmd, text, at, _)| format!("{cmd}\n{}\n{text}", text.find(at).unwrap()))
        .collect();
    let docs: Vec<&str> = docs.iter().map(String::as_str).collect();
    let script = under(Path::new(env!("CARGO_MANIFEST_DIR")), "tests/commands.el");
    Some(emacs.run(&script, &docs).1)
}

fn differences(cases: &[Case], theirs: &[String]) -> Vec<String> {
    let mut wrong = Vec::new();
    for ((cmd, text, at, status), org) in cases.iter().zip(theirs) {
        if statuses(org) != *status {
            let got = statuses(org);
            wrong.push(format!(
                "{cmd} at {at:?} in {text:?}: Org's status {got:?}, expected {status:?}"
            ));
        }
        let ours = run(cmd, text, text.find(at).unwrap());
        if ours != *org {
            wrong.push(format!(
                "{cmd} at {at:?} in {text:?}, after each step:\n ours {ours:?}\n  org {org:?}"
            ));
        }
    }
    wrong
}

fn matches_org(what: &str, cases: Vec<Case>, odd: Vec<Exception>) {
    let mut all = cases.clone();
    all.extend(odd.iter().map(|(c, _, _)| c.clone()));
    let Some(theirs) = org(what, &all) else {
        return;
    };
    let mut wrong = differences(&cases, &theirs);
    for (((cmd, text, at, status), app, why), org) in odd.iter().zip(&theirs[cases.len()..]) {
        if statuses(org) != *status {
            wrong.push(format!("{cmd} at {at:?} in {text:?}: Org's status changed"));
        }
        assert_ne!(
            *app,
            last_text(org),
            "{why}: Org now writes what the app does"
        );
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_heading_and_checkbox_commands_write_what_org_writes() {
    matches_org("Org commands", commands::cases(), commands::exceptions());
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_scheduled_and_deadline_go_where_org_writes_them() {
    matches_org("Org planning", planning::cases(), planning::exceptions());
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_repeating_tasks_write_what_org_writes() {
    let cases = repeat::cases();
    if let Some(theirs) = org("Org repeating tasks", &cases) {
        let wrong = differences(&cases, &theirs);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_statistics_cookies_write_what_org_writes() {
    let cases = cookies::cases();
    if let Some(theirs) = org("Org statistics cookies", &cases) {
        let wrong = differences(&cases, &theirs);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_enter_writes_what_org_writes() {
    matches_org("Org's Return", keys::enter_cases(), Vec::new());
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_tab_and_shift_tab_move_an_item_as_orgs_tree_commands_do() {
    matches_org("Org's item trees", keys::tab_cases(), Vec::new());
}

#[test]
fn every_case_gives_orgs_statuses_and_reads_as_a_fresh_note() {
    let mut cases = commands::cases();
    cases.extend(repeat::cases());
    cases.extend(cookies::cases());
    cases.extend(planning::cases());
    cases.extend(keys::enter_cases());
    cases.extend(keys::tab_cases());
    for (cmd, text, at, status) in &cases {
        let ours = run(cmd, text, text.find(at).unwrap());
        assert_eq!(statuses(&ours), *status, "{cmd} at {at:?} in {text:?}");
    }
    let mut odd = commands::exceptions();
    odd.extend(planning::exceptions());
    for ((cmd, text, at, _), app, why) in odd {
        let ours = run(cmd, &text, text.find(at).unwrap());
        assert_eq!(last_text(&ours), app, "{why}");
    }
}

type UndoCase = (&'static str, &'static str, fn(&mut TextEditor));

#[test]
fn a_command_of_many_edits_is_one_undo_step() {
    let cases: [UndoCase; 4] = [
        (
            "#+STARTUP: logdrawer\n* TODO Pay\nDEADLINE: <2026-12-01 Tue +1m> SCHEDULED: <2026-11-25 Wed>\nBody\n",
            "#+STARTUP: logdrawer\n* TODO Pay\nDEADLINE: <2027-01-01 Fri +1m>\n:PROPERTIES:\n:LAST_REPEAT: [2026-11-27 Fri 10:05]\n:END:\n:LOGBOOK:\n- State \"DONE\"       from \"TODO\"       [2026-11-27 Fri 10:05]\n:END:\nBody\n",
            |e| e.set_todo(1, Some("DONE"), now()),
        ),
        (
            "* H [fn::[0/1]]\n- [ ] a\n#+begin_quote\n[/]\n- [X] q1\n#+end_quote\n:NOTES:\n[/]\n- [ ] d1\n:END:\n",
            "* H [fn::[2/3]]\n- [X] a\n#+begin_quote\n[1/1]\n- [X] q1\n#+end_quote\n:NOTES:\n[0/1]\n- [ ] d1\n:END:\n",
            |e| assert!(e.toggle_checkbox(1)),
        ),
        (
            "* GP [/]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n** P [/]\n*** TODO a\n",
            "* GP [1/1]\n:PROPERTIES:\n:COOKIE_DATA: recursive\n:END:\n** P [1/1]\n*** DONE a\nCLOSED: [2026-11-27 Fri 10:05]\n",
            |e| e.set_todo(3, Some("DONE"), now()),
        ),
        (
            "* P [/]\n** TODO a\n",
            "* P [0/1]\n** TODO a\n",
            // The same state still counts a stale parent cookie again, as Org does.
            |e| e.set_todo(1, Some("TODO"), now()),
        ),
    ];
    for (before, after, command) in cases {
        let mut e = TextEditor::new(before);
        command(&mut e);
        assert_eq!(e.text(), after);
        assert!(e.undo(), "{before:?}");
        assert_eq!(e.text(), before);
    }
}
