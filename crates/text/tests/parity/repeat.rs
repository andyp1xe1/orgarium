use super::{Case, aligned, ok};

fn r(text: &str) -> Case {
    ok("todo-right", text, "Task")
}

fn repeater_step_cases() -> Vec<Case> {
    [
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "* TODO Task\nSCHEDULED: <2026-11-01 Sun ++1w>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri ++1w>\n",
        "* TODO Task\nSCHEDULED: <2026-12-05 Sat ++1w>\n",
        "* TODO Task\nSCHEDULED: <2026-11-01 Sun .+1w>\n",
        "* TODO Task\nSCHEDULED: <2026-12-05 Sat .+1w>\n",
        "* TODO Task\nSCHEDULED: <2027-01-31 Sun +1m>\n",
        "* TODO Task\nSCHEDULED: <2026-08-31 Mon ++1m>\n",
        "* TODO Task\nSCHEDULED: <2024-02-29 Thu +1y>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri 09:00 +2h>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri 09:00 .+2h>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri 05:00 ++2h>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri 10:05 ++2h>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri 11:00 ++2h>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri 09:00-10:30 +2h>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri 09:00-10:30 .+2h>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri 23:00-23:30 +2h>\n",
        "* TODO Task\nSCHEDULED: <2026-11-20 Fri 09:00 .+1d>\n",
        "* TODO Task\nSCHEDULED: <2026-11-20 Fri 09:00-10:30 +1d>\n",
        "* TODO Task\nDEADLINE: <2026-11-27 Fri +1w --2d>\n",
        "* TODO Task\nDEADLINE: <2026-11-27 Fri --2d +1w>\n",
        "* TODO Task\nDEADLINE: <2026-11-27 Fri +1w -2d>\n",
        "* TODO Task\nDEADLINE: <2026-11-27 Fri -2d +1w>\n",
        "* TODO Task\nSCHEDULED: <2026-11-25 Wed .+2d/3d>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri 9:00 +2h>\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri +0d>\n",
    ]
    .into_iter()
    .map(r)
    .collect()
}

fn scope_and_planning_cases() -> Vec<Case> {
    [
        "* TODO Task\nDEADLINE: <2026-12-01 Tue +1m> SCHEDULED: <2026-11-25 Wed>\n",
        "* TODO Task\nDEADLINE: <2026-12-01 Tue> SCHEDULED: <2026-11-27 Fri +1d>\n",
        "* TODO Task\nDEADLINE: <2026-12-01 Tue +1w> SCHEDULED: <2026-11-27 Fri +1d>\n",
        "* TODO Task\nCLOSED: [2026-11-20 Fri 08:00] SCHEDULED: <2026-11-27 Fri +1d>\n",
        "* TODO Task\nSCHEDULED: <2026-11-25 Wed>\nMeet <2026-11-27 Fri +1d>\n",
        "* TODO Task\nBody <2026-11-27 Fri +2d> and [2026-11-27 Fri +2d]\n",
        "* TODO Task <2026-11-27 Fri +1w>\n",
        "* TODO Task\n- item <2026-11-27 Fri +1d>\n#+begin_quote\n<2026-11-27 Fri +2d>\n#+end_quote\n| <2026-11-27 Fri +3d> |\n",
        "* TODO Task\n<2026-11-27 Fri +1w>--<2026-11-29 Sun>\n",
        "* TODO Task\n<2026-11-27 Fri +1w>--<2026-11-29 Sun +1w>\n",
        "* TODO Task\n:PROPERTIES:\n:WHEN: <2026-11-27 Fri +1d>\n:END:\n",
        "* TODO Task\n:NOTES:\n<2026-11-27 Fri +1d>\n:END:\n",
        "* TODO Task\n#+begin_verse\n<2026-11-27 Fri +1d>\n#+end_verse\n",
        "* TODO Task\n** TODO Child\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "* TODO Task\n#+begin_src org\n<2026-11-27 Fri +1d>\n#+end_src\n",
        "* TODO Task\n# <2026-11-27 Fri +1d>\n",
        "* TODO Task\n~<2026-11-27 Fri +1d>~\n",
        "* TODO Task\n*bold <2026-11-27 Fri +1d>*\n",
        "* TODO Task\n[[https://example.org][due <2026-11-27 Fri +2d>]]\n",
        "* TODO Task\n<%%(diary-float t 4 2)>\n",
    ]
    .into_iter()
    .map(r)
    .collect()
}

fn state_and_logging_cases() -> Vec<Case> {
    let mut out: Vec<Case> = [
        "#+TODO: TODO NEXT WAIT | DONE\n* WAIT Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+TODO: TODO NEXT WAIT | DONE\n* WAIT Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:PROPERTIES:\n:REPEAT_TO_STATE: NEXT\n:END:\n",
        "#+TODO: TODO(t) NEXT(n) WAIT(w) | DONE(d)\n* WAIT Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:PROPERTIES:\n:REPEAT_TO_STATE: NEXT\n:END:\n",
        "#+TODO: TODO NEXT | DONE\n* NEXT Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:PROPERTIES:\n:REPEAT_TO_STATE: BOGUS\n:END:\n",
        "#+TODO: A B | C\n#+TODO: D E | F\n* E Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+TYP_TODO: Alice Bob | DONE\n* Bob Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+TODO: IN_PROGRESS | COMPLETED_OK\n* IN_PROGRESS Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "* DONE Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+TODO: TODO | DONE CANCELLED\n* DONE Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+STARTUP: LOGDRAWER\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:LOGBOOK:\n- State \"DONE\"       from \"TODO\"       [2026-11-26 Thu 10:05]\n:END:\nBody\n",
        "#+STARTUP: logdrawer nologstatesreversed\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:LOGBOOK:\n- State \"DONE\"       from \"TODO\"       [2026-11-26 Thu 10:05]\n:END:\n",
        "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:LOGBOOK:\n:END:\nBody\n",
        "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\nBody\n:LOGBOOK:\n- old\n:END:\n",
        "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:logbook:\n- old\n:end:\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:PROPERTIES:\n:ID: abc\n:LAST_REPEAT: [2026-11-20 Fri 09:00]\n:END:\nBody\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:PROPERTIES:\n:LOG_INTO_DRAWER: NOTES\n:END:\n",
        "* Parent\n:PROPERTIES:\n:LOG_INTO_DRAWER: t\n:END:\n** TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        ":PROPERTIES:\n:LOG_INTO_DRAWER: t\n:END:\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+PROPERTY: LOG_INTO_DRAWER t\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:PROPERTIES:\n:LOG_INTO_DRAWER: nil\n:END:\n",
        "#+STARTUP: nologrepeat\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        "#+STARTUP: nologrepeat\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\nCLOCK: [2026-11-27 Fri 09:00]--[2026-11-27 Fri 10:00] =>  1:00\n",
        "#+STARTUP: nologrepeat\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:LOGBOOK:\nCLOCK: [2026-11-27 Fri 09:00]--[2026-11-27 Fri 10:00] =>  1:00\n:END:\n",
        "#+STARTUP: nologrepeat\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\nCLOCK: bad\n",
        "#+STARTUP: nologrepeat\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:LOGBOOK:\nCLOCK: bad\n:END:\n",
        "#+STARTUP: nologrepeat\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\nclock: [2026-11-27 Fri 09:00]\n",
        "#+STARTUP: nologrepeat\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:LOGBOOK:\nclock: [2026-11-27 Fri 09:00]\n:END:\n",
        "#+STARTUP: nologrepeat\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:PROPERTIES:\n:LOGGING: logrepeat\n:END:\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n:PROPERTIES:\n:LOGGING: nologrepeat\n:END:\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n\nBody\n",
        "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n\nBody\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n* Next\n",
        "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n* Next\n",
        "* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>",
        "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>",
    ]
    .into_iter()
    .map(r)
    .collect();
    let tagged = format!(
        "#+TODO: NEXT WAIT | DONE\n{}\nSCHEDULED: <2026-11-27 Fri +1d>\n",
        aligned("* WAIT Task", ":a:")
    );
    out.extend([
        ok(
            "todo-left",
            "* Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
            "Task",
        ),
        ok("todo-right", &tagged, "Task"),
        ok(
            "todo-right todo-right",
            "* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\nBody\n",
            "Task",
        ),
        ok(
            "todo-right todo-right",
            "#+STARTUP: logdrawer\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\nBody\n",
            "Task",
        ),
        ok(
            "todo-right todo-right",
            "#+STARTUP: nologstatesreversed\n* TODO Task\nSCHEDULED: <2026-11-27 Fri +1d>\n",
            "Task",
        ),
    ]);
    out
}

pub fn cases() -> Vec<Case> {
    let mut cases = repeater_step_cases();
    cases.extend(scope_and_planning_cases());
    cases.extend(state_and_logging_cases());
    cases
}
