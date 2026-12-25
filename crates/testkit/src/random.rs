use crate::Rng;

const STARTS: &[&str] = &[
    "* ",
    "** ",
    "*** TODO ",
    "* DONE ",
    "* NEXT ",
    "*",
    "**",
    "*\t",
    "* [#A] ",
    "* TODO [#B] ",
    "- ",
    "+ ",
    "  - ",
    "1. ",
    "2) ",
    "- [ ] ",
    "- [X] ",
    "  - [-] ",
    "1. [@3] ",
    "- term :: ",
    "  * ",
    "|",
    "| a | b |",
    "|---+---|",
    "|-",
    "  | x |",
    "#+begin_src rust",
    "#+END_SRC",
    "#+begin_quote",
    "#+end_quote",
    "#+BEGIN_EXAMPLE",
    "#+END_EXAMPLE",
    "#+begin_verse",
    "#+end_verse",
    "#+begin_center",
    "#+end_center",
    "#+begin_note",
    "#+end_note",
    "#+BEGIN:",
    "#+begin: clocktable",
    "#+end:",
    "#+end",
    "#+end: x",
    "#+begin_",
    "#+end_",
    "#+TODO: A | B",
    "#+TODO: TODO WAIT(w)",
    "#+SEQ_TODO: X Y",
    "#+title: ",
    "#+TITLE:",
    "#+PRIORITIES: A C B",
    "#+key:",
    "#+:",
    "#+",
    ":PROPERTIES:",
    ":END:",
    ":end:",
    ":LOGBOOK:",
    ":ID: 123",
    ":EFFORT: 1:30",
    ":drawer:",
    ":",
    ": fixed",
    "# comment",
    "#",
    "-----",
    "------ x",
    "SCHEDULED: ",
    "DEADLINE: ",
    "CLOSED: ",
    "CLOCK: [2025-01-03 Fri 09:00]--[2025-01-03 Fri 10:30] =>  1:30",
    "CLOCK:",
    "CLOCK: bad",
    "clock: [2025-01-03 Fri 09:00]",
    "%%(diary)",
    "%%(",
    "[fn:1] ",
    "[fn:",
    "[fn:x]",
    "\\begin{equation}",
    "\\end{equation}",
    "\\begin{",
    "\\end{align*}",
    "$$",
    "\t",
    "    ",
    "",
    "",
];

const WORDS: &[&str] = &[
    "word",
    "TODO",
    "DONE",
    "[#A]",
    "[#Z]",
    "[#",
    ":tag:",
    ":a:b:",
    "::",
    ":",
    "<2026-11-30 Mon>",
    "<2026-11-30 Mon 10:00 +1w>",
    "<2026-11-30 Mon 10:00-11:30>",
    "[2026-11-30 Mon]",
    "<2025-01-06 Mon .+2d/3d>",
    "<2025-01-06 Mon ++1w -2d>",
    "<2026-02-30 Mon>",
    "<2026-11-3",
    "<%%(diary-float t 4 2)>",
    "<2026-11-30>--<2026-12-01>",
    "--",
    "<",
    ">",
    "[",
    "]",
    "[[link][desc]]",
    "[[https://x.org]]",
    "[[file:a.org::*h][/it/]]",
    "[[",
    "]]",
    "][",
    "https://example.org",
    "*bold*",
    "/it/",
    "_u_",
    "+s+",
    "=code=",
    "~verb~",
    "*",
    "=",
    "~",
    "/",
    "\\alpha",
    "\\alpha{}",
    "\\",
    "\\(",
    "\\)",
    "\\[",
    "\\]",
    "$x$",
    "$",
    "$$a$$",
    "$1",
    "\\(b\\)",
    "[fn:1]",
    "[fn::inline]",
    "[1/3]",
    "[50%]",
    "[/]",
    "é",
    "字",
    "😀",
    "e\u{301}",
    "\u{200B}",
    "\u{FEFF}",
    "ﬁ",
    "\t",
    "  ",
    " ",
    "|",
    "||",
    "+",
    "-",
    "::",
    "#+",
    "{",
    "}",
    "(",
    ")",
    "\"",
    "\\\\",
    "src_rust{x}",
    "call_f()",
    "@@html:x@@",
    "<<target>>",
    "<<<radio>>>",
    "{{{macro}}}",
];

const ENDS: &[&str] = &[
    "\n", "\n", "\n", "\n", "\n", "\r\n", "\r", " \n", "\t\n", "  \n",
];

pub fn line(rng: &mut Rng) -> String {
    let mut s = String::from(rng.pick(STARTS));
    if rng.one_in(6) {
        s = s.to_uppercase();
    } else if rng.one_in(8) {
        s = s.to_lowercase();
    }
    for _ in 0..rng.below(7) {
        if !s.is_empty() && !rng.one_in(4) {
            s.push(if rng.one_in(10) { '\t' } else { ' ' });
        }
        s.push_str(rng.pick(WORDS));
    }
    s
}

pub fn document(rng: &mut Rng, max: usize) -> String {
    let mut s = String::new();
    for _ in 0..rng.below(max + 1) {
        s.push_str(&line(rng));
        s.push_str(rng.pick(ENDS));
    }
    if rng.one_in(4) {
        s.pop();
    }
    s
}

const NESTED: &[&str] = &[
    "[fn:1] a",
    "[fn:2]",
    "- a",
    "- b",
    "1. c",
    "#+begin_src",
    "#+end_src",
    "#+begin_quote",
    "#+end_quote",
    "#+begin_foo",
    "#+end_foo",
    "#+begin: x",
    "#+begin:",
    "#+end:",
    "#+end",
    "#+end: z",
    "CLOCK: bad",
    "clock: => 1:00",
    ":X:",
    ":END:",
    "\\begin{x}",
    "\\end{x}",
    "# c",
    ": f",
    "| t |",
    "*x",
    "y*",
    "p *q*",
    "",
    "",
    "",
    "* H",
];

const INDENTS: &[&str] = &["", "", "  ", "  ", "   ", "    ", "\t", " "];

pub fn nested_line(rng: &mut Rng) -> String {
    let line = rng.pick(NESTED);
    let indent = match line.is_empty() || line.starts_with("[fn:") || line == "* H" {
        true => "",
        false => rng.pick(INDENTS),
    };
    format!("{indent}{line}\n")
}

pub fn nested(rng: &mut Rng, max: usize) -> String {
    let first = rng.pick(&["[fn:1] z\n", "- z\n", "  - z\n", "* H\n- z\n"]);
    let mut s = String::from(first);
    for _ in 0..2 + rng.below(max) {
        s.push_str(&nested_line(rng));
    }
    s
}

pub fn inline(rng: &mut Rng) -> String {
    let mut s = String::new();
    for _ in 0..rng.below(8) {
        if !rng.one_in(3) {
            s.push(' ');
        }
        s.push_str(rng.pick(WORDS));
    }
    s
}

pub fn boundary(rng: &mut Rng, s: &str) -> usize {
    let mut at = rng.below(s.len() + 1);
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

pub fn range(rng: &mut Rng, s: &str) -> std::ops::Range<usize> {
    let a = boundary(rng, s);
    let most = if rng.one_in(4) { 200 } else { 12 };
    let mut b = (a + rng.below(most)).min(s.len());
    while !s.is_char_boundary(b) {
        b += 1;
    }
    a..b
}

pub fn insertion(rng: &mut Rng, seeds: &[String]) -> String {
    match rng.below(6) {
        0 => line(rng) + rng.pick(ENDS),
        1 => rng.pick(WORDS).to_owned(),
        2 => rng.pick(ENDS).to_owned(),
        3 => rng.pick(STARTS).to_owned(),
        4 if !seeds.is_empty() => {
            let seed = &seeds[rng.below(seeds.len())];
            seed[range(rng, seed)].to_owned()
        }
        _ => String::new(),
    }
}

pub fn mutate(rng: &mut Rng, s: &str, seeds: &[String]) -> String {
    let mut s = s.to_owned();
    for _ in 0..1 + rng.below(8) {
        let r = range(rng, &s);
        let with = match rng.below(3) {
            0 => String::new(),
            1 => s[r.clone()].repeat(2),
            _ => insertion(rng, seeds),
        };
        s.replace_range(r, &with);
    }
    s
}
