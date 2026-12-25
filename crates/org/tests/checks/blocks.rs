pub const CASES: &[(&str, &str, &str)] = &[
    (
        "a table row not indented past the item's bullet starts a table after the list",
        "- a\n\n  | x |\n| y |\n",
        "item\ntable\ntable\n",
    ),
    (
        "a table in an item ends there with no blank line above it, and at a rule row",
        "- a\n  | x |\n| y |\n\n- a\n  | x |\n|---|\n  | y |\n",
        "item\ntable\ntable\nitem\ntable\ntable\n",
    ),
    (
        "a table stays in its item while its rows are indented past the bullet",
        "-   a\n    | x |\n |---|\n  | y |\n",
        "item\ntable\n",
    ),
    (
        "each item ends a table at a row not indented past its own bullet",
        "- a\n  - b\n\n    text\n\n    | x |\n   | x |\n  | y |\n | y |\n| z |\n",
        "item\nitem\ntable\ntable\ntable\n",
    ),
    (
        "a tab in a row's indentation counts eight wherever it stands",
        " \t- a\n\t  | x |\n\t | y |\n",
        "item\ntable\ntable\n",
    ),
    (
        "a table after a list that has ended is one table",
        "- a\n\n\n  | x |\n| x |\n\n- a\n\n  t\nt\n  | y |\n| y |\n\n- a\n  | z |\n\
         #+TBLFM: $1=1\n  | z |\n| z |\n",
        "item\ntable\nitem\ntable\nitem\ntable\ntable\n",
    ),
    (
        "the lines inside a block or a drawer end no item around it",
        "- a\n  #+begin_quote\n  | x |\n| x |\n  #+end_quote\n  | y |\n| z |\n\n- a\n  :X:\nt\n\
         :END:\n  | y |\n| z |\n\n- a\n  #+begin_src\nq\n  #+end_src\n  | x |\n| y |\n\n\
         - a\n  #+begin: x\nq\n  #+end:\n  | x |\n| y |\n\n\
         - a\n  #+begin_quote\n  x\n\n\n  y\n  #+end_quote\n  | z |\n| w |\n",
        "item\nquote-block\ntable\ntable\ntable\nitem\ndrawer\ntable\ntable\n\
         item\nsrc-block\ntable\ntable\nitem\ndynamic-block\ntable\ntable\n\
         item\nquote-block\ntable\ntable\n",
    ),
    (
        "an :END: line opens a drawer that the next one closes",
        "p\n:END:\n#+\n:END:\n",
        "drawer\n",
    ),
    (
        "an :END: line after a drawer's own opens a drawer, and the last one is text",
        "[fn:1] f\n* H\n:PROPERTIES:\n:ID: x\n:END:\n\t:end: \t\n*a*\n\n\n:END:\n*b\n:END:\nc*\n",
        "footnote-definition\nheadline\t-\t-\tH\t\nproperty-drawer\ndrawer\n\
         bold\t*b :END: c*\n",
    ),
    (
        "an :END: line in an item opens a drawer that closes in the item",
        "- a\n  :END:\n  - *b*\n  #+begin_src\n#\n  #+end_src\n :END:\n\n- c\n  :END:\n\n  *c*\n  :X:\n\
         :END:\n\n- d\n\n  e\nf\n  :END:\n:END:\n",
        "item\ndrawer\nitem\ndrawer\nitem\ndrawer\n",
    ),
    (
        "an :END: line stays text when its item ends before the next one",
        "- *a\n  :END:\n  b*\n:END:\n* H\n- a\n\n  *c\n :END:\n d*\n:END:\n* H\n- *e\n  :END:\n  f*\n\
         \n\n  :END:\n",
        "item\nbold\t*a :END: b*\nheadline\t-\t-\tH\t\nitem\nbold\t*c :END: d*\n\
         headline\t-\t-\tH\t\nitem\nbold\t*e :END: f*\n",
    ),
    (
        "an :END: line stays text when its footnote, quote or section ends before the next one",
        "[fn:1] *a\n:END:\nb*\n[fn:2] *c\n:END:\nd*\n\n\n#+begin_quote\n*e\n:END:\nf*\n\
         #+end_quote\n*g\n:END:\nh*\n* H\n:END:\n",
        "footnote-definition\nbold\t*a :END: b*\nfootnote-definition\nbold\t*c :END: d*\n\
         quote-block\nbold\t*e :END: f*\nbold\t*g :END: h*\nheadline\t-\t-\tH\t\n",
    ),
    (
        "a drawer in a footnote closes before two blank lines end it",
        "[fn:1] a\n:X:\n\n\nb\n:END:\n:END:\nc\n:END:\n",
        "footnote-definition\ndrawer\n",
    ),
    (
        "a drawer in a footnote closes before the next footnote",
        "[fn:1] a\n:X:\n[fn:2] b\n:END:\n:END:\nc\n:END:\n",
        "footnote-definition\nfootnote-definition\ndrawer\n",
    ),
    (
        "an :END: line with a no-break space after it opens no drawer",
        "p\n:END:\u{a0}\nq\n:END:\n",
        "",
    ),
    (
        "an :END: line with a no-break space before or after it closes no drawer",
        ":X:\nq\n\u{a0}:END:\nr\n:END:\u{a0}\n",
        "",
    ),
    (
        "a drawer name takes Org's word characters, combining marks and emoji among them",
        ":नोट्स:\nx\n:END:\n:ที่อยู่:\ny\n:END:\n:cafe\u{301}:\nz\n:END:\n:📝:\nw\n:END:\n",
        "drawer\ndrawer\ndrawer\ndrawer\n",
    ),
    (
        "a block in a footnote closes before two blank lines end it",
        "[fn:1] *a\n\n#+begin_src python\nb\n\n\n*c\n#+end_src\nd*\n\n\n\
         [fn:2] e\n\n#+begin: x\n\n\n*f*\n#+end:\n\n\n\
         [fn:3] h\n\n#+begin_src\ni\n\nj\n#+end_src\n",
        "footnote-definition\nbold\t*c #+end_src d*\nfootnote-definition\n\
         bold\t*f*\nfootnote-definition\nsrc-block\n",
    ),
    (
        "a quote or a LaTeX environment in a footnote closes before the next footnote",
        "[fn:1] a\n\n#+begin_quote\nb\n[fn:2] *c\n#+end_quote\nd*\n\n\\begin{x}\n\
         [fn:3] *e\n\\end{x}\nf*\n\n#+begin_quote\ng\n#+end_quote\n",
        "footnote-definition\nfootnote-definition\nbold\t*c #+end_quote d*\n\
         latex-fragment\t\\begin{x}\nfootnote-definition\nbold\t*e \\end{x} f*\n\
         latex-fragment\t\\end{x}\nquote-block\n",
    ),
    (
        "a comment or fixed-width lines end with their item",
        "- a\n  # c\n# d\n\n- a\n  : f\n: g\n\n- a\n  - b\n    # c\n   # d\n  # e\n",
        "item\ncomment\ncomment\nitem\nfixed-width\nfixed-width\nitem\nitem\n\
         comment\ncomment\n",
    ),
    (
        "a paragraph after a blank line ends with its item",
        "- a\n\n  *x\ny*\n\n- a\n  - b\n\n    *x\n  y*\n\n- a\n\n   *x\n  y*\n",
        "item\nitem\nitem\nitem\nbold\t*x y*\n",
    ),
    (
        "a tab in an item's indentation counts eight wherever it stands",
        " \t- a\n\t - b\n\n\n \t- *a\n\t b*\n\n\n\t- *c\n \td*\n",
        "item\nitem\nitem\nitem\nbold\t*c d*\n",
    ),
    (
        "a LaTeX environment closes in its item, and a block in it hides its lines",
        "- a\n  \\begin{x}\nq\n  \\end{x}\n\n- a\n  \\begin{x}\n  q\n\\end{x}\n\n\
         - a\n  \\begin{x}\n  :D:\nq\n  :END:\n  \\end{x}\n  | y |\n| z |\n",
        "item\nlatex-fragment\t\\begin{x}\nlatex-fragment\t\\end{x}\nitem\n\
         latex-fragment\t\\begin{x}\nlatex-fragment\t\\end{x}\nitem\nlatex-environment\n\
         table\ntable\n",
    ),
    (
        "an :END: line in a LaTeX environment hides none of its lines",
        "- a\n  \\begin{x}\n  :END:\n\\end{x}\n:END:\n",
        "item\nlatex-fragment\t\\begin{x}\nlatex-fragment\t\\end{x}\n",
    ),
    (
        "a block in an item may hold lines and blank lines that would end the item",
        "- a\n  #+begin_src\nq\n\n\n#+end_src\n  # b\n# c\n",
        "item\nsrc-block\ncomment\ncomment\n",
    ),
    (
        "two blank lines in a footnote end its item, even in a block",
        "[fn:1] t\n- a\n  #+begin_src\nq\n\n\n*b\n#+end_src\nc*\n",
        "footnote-definition\nitem\nbold\t*b #+end_src c*\n",
    ),
    (
        "a LaTeX environment in a footnote does not close on the next footnote's line",
        "[fn:1] a\n\\begin{x}\n[fn:2] \\end{x}\n",
        "footnote-definition\nlatex-fragment\t\\begin{x}\nfootnote-definition\n\
         latex-fragment\t\\end{x}\n",
    ),
    (
        "a no-break space makes a line no blank line and no end line",
        "#+begin_src\nx\n\u{a0}#+end_src\n#+end_src\u{a0}\n* H\n#+begin: x\n\u{a0}#+end:\n* H\n\
         - a\n  \u{a0}\n\n  *b\nc*\n\n[fn:1] a\n#+begin_src\nb\n\u{a0}\n\n#+end_src\n",
        "headline\t-\t-\tH\t\nheadline\t-\t-\tH\t\nitem\nfootnote-definition\nsrc-block\n",
    ),
    (
        "a block's name follows its underscore at once",
        "#+begin_ src\nx\n#+end_src\n",
        "",
    ),
    (
        "a begin line with no closer is a paragraph",
        "#+begin: *x*\n\n#+begin_a:b *x*\n",
        "bold\t*x*\nbold\t*x*\n",
    ),
    (
        "a begin line with no name is a keyword, closed or not",
        "#+begin:\n*x*\n#+end:\n\n#+begin: \t\n*y*\n\n#+begin:\u{a0}\n*z*\n#+end:\n",
        "bold\t*x*\nbold\t*y*\nbold\t*z*\n",
    ),
    (
        "a dynamic block closes at #+end: or #+end, then only spaces and tabs",
        "#+begin: x\ny\n#+end\n\n#+begin: x\ny\n  #+END: \t\n\n\
         #+begin: x\n*y*\n#+end: z\n#+end:\u{a0}\n#+endx\n",
        "dynamic-block\ndynamic-block\nbold\t*y*\n",
    ),
    (
        "a dynamic block in an item closes before the item ends",
        "- a\n  #+begin: x\n  q\n  #+end\n  | y |\n| z |\n* H\n\
         - a\n  #+begin: x\n*q*\n  #+end\n  | y |\n| z |\n* H\n\
         - a\n  #+begin: x\n  *q*\n#+end\n",
        "item\ndynamic-block\ntable\ntable\nheadline\t-\t-\tH\t\n\
         item\nbold\t*q*\ntable\nheadline\t-\t-\tH\t\nitem\nbold\t*q*\n",
    ),
    (
        "a block in an item skips the lines from a begin line with no name to #+end:",
        "- a\n  \\begin{x}\n  #+begin:\nq\n  #+end:\n  \\end{x}\n  | y |\n| z |\n",
        "item\nlatex-environment\ntable\ntable\n",
    ),
    (
        "a clock line needs a clock, in any case",
        "CLOCK: *x*\n\n*a\nclock: [2026-12-22 Tue 10:00]\nb*\n",
        "bold\t*x*\nclock\n",
    ),
    (
        "a clock line holds a date, a duration, or a range and its duration",
        "CLOCK: => 1:30\n\nCLOCK: =>1:30\n\nCLOCK: [2026-02-30 Mon]\n\nCLOCK: <2026-12-22>\n\n\
         CLOCK: [2026-12-22] => 1:00\n\nCLOCK: [2026-12-22]--[2026-12-23] => 1:00\n\n\
         CLOCK: [2026-12-22]--[2026-12-23]\n\nCLOCK: [2026-12-22 Tue]--[2026-12-23 Wed]\n\n\
         CLOCK: [2026-12-22 Tue]--[2026-12-23 Wed]=> 1:00\n\n\
         CLOCK: => 1:3\n\nCLOCK: => 1:300\n\nCLOCK: => :30\n\nCLOCK:[2026-12-22 Tue]\n",
        "clock\nclock\ntimestamp\t<2026-12-22>\ntimestamp\t[2026-12-22]\nclock\n\
         timestamp\t[2026-12-22]--[2026-12-23]\nclock\n\
         timestamp\t[2026-12-22 Tue]--[2026-12-23 Wed]\ntimestamp\t[2026-12-22 Tue]\n",
    ),
    (
        "a clock line with no clock stays in its paragraph, item or footnote",
        "*a\nCLOCK: bad\nb*\n\n- *a\n  CLOCK: bad\n  b*\n\n[fn:1] *a\nclock: bad\nb*\n",
        "bold\t*a CLOCK: bad b*\nitem\nbold\t*a CLOCK: bad b*\nfootnote-definition\n\
         bold\t*a clock: bad b*\n",
    ),
];
