use crate::element::{ours, unplaced};
use crate::emacs::script;
use testkit::emacs::{Emacs, ORG};

const CASES: &[(&str, &str, &str)] = &[
    (
        "heading separators",
        "* TODO  [#A] two spaces\n* TODO \t[#B]\tx\n*  TODO y\n* [#A]x\n* [#字] wide\n\
         * TODO\n* TODO \n* TODO :t:\n*  :g:\n* TODO  a  :t:\n*   \n* x\t:t:\n",
        "headline\tTODO\tA\ttwo spaces\t\nheadline\tTODO\tB\tx\t\nheadline\tTODO\t-\ty\t\n\
         headline\t-\tA\tx\t\nheadline\t-\t-\t[#字] wide\t\nheadline\tTODO\t-\t\t\n\
         headline\tTODO\t-\t\t\nheadline\tTODO\t-\t\tt\nheadline\t-\t-\t\tg\n\
         headline\tTODO\t-\ta\tt\nheadline\t-\t-\t\t\nheadline\t-\t-\tx\tt\n",
    ),
    (
        "a tag takes letters, marks and digits, and a footnote label Org's word characters",
        "* Plan :नोट्स:\n* Half :½:\nSee this.[fn:नोट्स] [fn:📝] [fn:①]\n\n\
         [fn:नोट्स] The note.\n\n[fn:a①] Text.\n",
        "headline\t-\t-\tPlan\tनोट्स\nheadline\t-\t-\tHalf :½:\t\n\
         footnote-reference\t[fn:नोट्स]\nfootnote-reference\t[fn:📝]\n\
         footnote-definition\n",
    ),
    (
        "todo keys and logging",
        "#+TODO: TODO(t) WAIT(w@/!) | DONE(d!)\n* WAIT a\n* TODO b\n* DONE c\n",
        "headline\tWAIT\t-\ta\t\nheadline\tTODO\t-\tb\t\nheadline\tDONE\t-\tc\t\n",
    ),
    (
        "todo words with an open parenthesis",
        "#+TODO: WAIT( ( A(a) | B\n* WAIT( x\n* ( y\n* A z\n* B w\n",
        "headline\tWAIT(\t-\tx\t\nheadline\t(\t-\ty\t\nheadline\tA\t-\tz\t\nheadline\tB\t-\tw\t\n",
    ),
    (
        "todo suffixes and a bar inside a word",
        "#+TODO: X(y)z E(f)(g) TODO(t)| DONE\n* X(y)z a\n* E b\n* TODO(t)| c\n* TODO d\n",
        "headline\tX(y)z\t-\ta\t\nheadline\tE\t-\tb\t\nheadline\tTODO(t)|\t-\tc\t\n\
         headline\t-\t-\tTODO d\t\n",
    ),
    (
        "a todo line in a source block declares nothing",
        "#+begin_src org\n#+TODO: A | B\n#+end_src\n* A x\n* TODO y\n",
        "src-block\nheadline\t-\t-\tA x\t\nheadline\tTODO\t-\ty\t\n",
    ),
    (
        "a todo line in a quote declares",
        "#+begin_quote\n#+TODO: A B\n#+end_quote\n* A x\n* TODO y\n",
        "quote-block\nheadline\tA\t-\tx\t\nheadline\t-\t-\tTODO y\t\n",
    ),
    (
        "todo lines in dynamic blocks and drawers declare",
        "#+begin: clocktable\n#+TODO: A | B\n#+end:\n:LOGBOOK:\n#+TODO: C D\n:END:\n\
         #+begin: x\n:drawer:\n#+TODO: E F\n:end:\n#+end:\n* A x\n* C y\n* E z\n",
        "dynamic-block\ndrawer\ndynamic-block\nheadline\tA\t-\tx\t\nheadline\tC\t-\ty\t\n\
         headline\tE\t-\tz\t\n",
    ),
    (
        "a todo line in a source block in a drawer declares nothing",
        ":drawer:\n#+begin_src org\n#+TODO: A | B\n#+end_src\n:end:\n* A x\n",
        "drawer\nheadline\t-\t-\tA x\t\n",
    ),
    (
        "a todo line makes a property drawer a plain drawer that declares",
        "* h\n:PROPERTIES:\n#+TODO: A | B\n:END:\n* A x\n",
        "headline\t-\t-\th\t\ndrawer\nheadline\tA\t-\tx\t\n",
    ),
    (
        "an empty todo line declares no states",
        "#+TODO:\n* TODO x\n",
        "headline\t-\t-\tTODO x\t\n",
    ),
    (
        "a second bar is no state",
        "#+TODO: A | B | C\n* B x\n* C y\n* | z\n* A |\n",
        "headline\tB\t-\tx\t\nheadline\tC\t-\ty\t\nheadline\t-\t-\t| z\t\nheadline\tA\t-\t|\t\n",
    ),
    (
        "four-digit years",
        "[-124-11-25] <+124-11-25 Mon> [0124-1a-25] <2026-11-30 Mon> [0124-11-25]\n",
        "timestamp\t<2026-11-30 Mon>\ntimestamp\t[0124-11-25]\n",
    ),
    (
        "zero-width spaces at emphasis",
        "a\u{200b}*bc*\u{200b}de\n\n\u{200b}*d* x\n\n*b*\u{200b}\u{200b}x\n",
        "TEXT\ta<ZWSP>\nbold\t*bc*\nTEXT\t<ZWSP>de\nTEXT\t<ZWSP>\nbold\t*d*\nbold\t*b*\n\
         TEXT\t<ZWSP><ZWSP>x\n",
    ),
    (
        "bold inside and around a link",
        "[[k][ *x* ]] and *[[k][ y ]]*\n",
        "link\t[[k][ *x* ]]\nbold\t*x*\nbold\t*[[k][ y ]]*\nlink\t[[k][ y ]]\n",
    ),
    (
        "entities",
        "\\alpha{}l and \\alpha b\n",
        "entity\t\\alpha{}\nentity\t\\alpha\n",
    ),
    (
        "implicit radio links are outside the comparison; explicit links are not",
        "<<<radio>>>\n\nradio and [[k][radio]]\n",
        "link\t[[k][radio]]\n",
    ),
    (
        "named target names are plain text",
        "<<[[k][desc]]target>> and [[k][elsewhere]]\n",
        "link\t[[k][elsewhere]]\n",
    ),
    (
        "a trailing zero-width space is outside a plain link",
        "https://example.org\u{200b} after\n",
        "link\thttps://example.org\nTEXT\t<ZWSP> after\n",
    ),
    (
        "a bracket link's path escapes its brackets with backslashes",
        "[[file:a\\[1\\].org][one]] [[x\\\\]] [[a\\b]] [[a[b]] [[c\\\\]d]]\n",
        "link\t[[file:a\\[1\\].org][one]]\nlink\t[[x\\\\]]\nlink\t[[a\\b]]\n",
    ),
    (
        "a run of backslashes before a bracket in a path splits so the bracket is escaped",
        "[[x\\\\\\\\[y]] and [[a\\\\\\\\]]] and [[b\\\\]]\n",
        "link\t[[x\\\\\\\\[y]]\nlink\t[[a\\\\\\\\]]\nlink\t[[b\\\\]]\n",
    ),
    (
        "an unescaped bracket in a bracket link's path leaves a plain link inside the brackets",
        "[[file:a[1].org]] and [[https://x.org/a[b]]\n",
        "link\tfile:a[1].org\nlink\thttps://x.org/a[b]\n",
    ),
    (
        "a bracket link's path can go over lines",
        "See [[https://a\n  b][x]] and [[k \nl]] here\n",
        "link\t[[https://a b][x]]\nlink\t[[k l]]\n",
    ),
    (
        "a link label reads cookies and emphasis but no direct timestamp or footnote",
        "[[k][<2026-11-30> [fn:2] [50%] *<2026-11-30>*]]\n",
        "link\t[[k][<2026-11-30> [fn:2] [50%] *<2026-11-30>*]]\nstatistics-cookie\t[50%]\nbold\t*<2026-11-30>*\ntimestamp\t<2026-11-30>\n",
    ),
    (
        "a standalone table cookie is ignored but its neighboring link remains",
        "| [[a][50%]] | [25%] |\n",
        "table\nlink\t[[a][50%]]\n",
    ),
    (
        "a LaTeX environment opens in any case",
        "\\BEGIN{equation}\nx\n\\End{Equation}\n\n\\Begin{a*}\n\\end{a*}\n",
        "latex-environment\nlatex-environment\n",
    ),
    (
        "a begin line with no environment name is a line of its paragraph",
        "*a\n\\begin{not an env}\nb*\n",
        "bold\t*a \\begin{not an env} b*\nlatex-fragment\t\\begin{not an env}\n",
    ),
    (
        "an inline footnote holds objects, over lines too",
        "x [fn::one\n[[id:foo]] and <2026-12-01 Tue>]\n\n\
         [fn:n:*b* [fn::c] [50%] \\alpha https://x.org]\n",
        "footnote-reference\t[fn::one [[id:foo]] and <2026-12-01 Tue>]\nlink\t[[id:foo]]\n\
         timestamp\t<2026-12-01 Tue>\nfootnote-reference\t[fn:n:*b* [fn::c] [50%] \\alpha https://x.org]\n\
         bold\t*b*\nfootnote-reference\t[fn::c]\nstatistics-cookie\t[50%]\nentity\t\\alpha\n\
         link\thttps://x.org\n",
    ),
    (
        "an inline footnote in a table cell holds objects",
        "| a [fn::*b* <2026-12-01 Tue>] | c |\n",
        "table\nfootnote-reference\t[fn::*b* <2026-12-01 Tue>]\nbold\t*b*\ntimestamp\t<2026-12-01 Tue>\n",
    ),
    (
        "export snippets, macros, inline calls and inline source are objects of their own",
        "@@html:x@@ {{{m(a)}}} call_f(x) src_sh{y} {{{n}}} call_g[h](i)[j]\n\n\
         *@@h:x@@* [fn::{{{m}}}]\n",
        "export-snippet\t@@html:x@@\nmacro\t{{{m(a)}}}\ninline-babel-call\tcall_f(x)\n\
         inline-src-block\tsrc_sh{y}\nmacro\t{{{n}}}\ninline-babel-call\tcall_g[h](i)[j]\n\
         bold\t*@@h:x@@*\nexport-snippet\t@@h:x@@\nfootnote-reference\t[fn::{{{m}}}]\nmacro\t{{{m}}}\n",
    ),
    (
        "a table cell and a link label read snippets and macros, and a label reads calls too",
        "| @@h:x@@ {{{m}}} call_f(x) src_sh{y} |\n\n[[k][@@h:x@@ {{{m}}} call_f(x) src_sh{y}]]\n",
        "table\nexport-snippet\t@@h:x@@\nmacro\t{{{m}}}\n\
         link\t[[k][@@h:x@@ {{{m}}} call_f(x) src_sh{y}]]\nexport-snippet\t@@h:x@@\nmacro\t{{{m}}}\n\
         inline-babel-call\tcall_f(x)\ninline-src-block\tsrc_sh{y}\n",
    ),
    (
        "an export snippet runs over a begin line with no environment name",
        "a @@html:x\n\\begin{not an env}\ny@@ b\n",
        "export-snippet\t@@html:x \\begin{not an env} y@@\n",
    ),
    (
        "an inline footnote at a line's start, nested, stays in the paragraph",
        "x [fn::one\n[fn::two]\nend]\n\nx [fn::one\n[fn:a:two]\nend]\n\nx\n[fn:a] def\n",
        "footnote-reference\t[fn::one [fn::two] end]\nfootnote-reference\t[fn::two]\n\
         footnote-reference\t[fn::one [fn:a:two] end]\nfootnote-reference\t[fn:a:two]\n\
         footnote-definition\n",
    ),
    (
        "a footnote in a link label reads links of its own",
        "[[x][*desc [fn::https://a.org]*]]\n",
        "link\t[[x][*desc [fn::https://a.org]*]]\nbold\t*desc [fn::https://a.org]*\n\
         footnote-reference\t[fn::https://a.org]\nlink\thttps://a.org\n",
    ),
    (
        "angle links",
        "<https://x> <http:> <HTTP://x> <file:a b> <http:a\n  b> <http:a\n> <http:a\n  >\n\
         <<http://x>> <<http://x> a<https://x>b <http://x\n| <https://x> |\n",
        "link\t<https://x>\nlink\t<http:>\nlink\t<HTTP://x>\nlink\t<file:a b>\n\
         link\t<http:a b>\nlink\t<http://x>\nlink\t<https://x>\nlink\thttp://x\n\
         table\nlink\t<https://x>\n",
    ),
    (
        "plain and angle links inside emphasis in a link label",
        "[[k][https://x.org]] [[k][<https://x.org>]] [[k][*https://x.org*]] \
         [[k][/https://x.org/]] [[k][_https://x.org_]] [[k][+https://x.org+]] \
         [[k][~https://x.org~]] [[k][*<https://x.org>*]]\n",
        "link\t[[k][https://x.org]]\nlink\t[[k][<https://x.org>]]\n\
         link\t[[k][*https://x.org*]]\nbold\t*https://x.org*\nlink\thttps://x.org\n\
         link\t[[k][/https://x.org/]]\nitalic\t/https://x.org/\nlink\thttps://x.org\n\
         link\t[[k][_https://x.org_]]\nunderline\t_https://x.org_\nlink\thttps://x.org\n\
         link\t[[k][+https://x.org+]]\nstrike-through\t+https://x.org+\nlink\thttps://x.org\n\
         link\t[[k][~https://x.org~]]\ncode\t~https://x.org~\n\
         link\t[[k][*<https://x.org>*]]\nbold\t*<https://x.org>*\nlink\t<https://x.org>\n",
    ),
    (
        "a stray #+end_ line stays in its paragraph",
        "*a\n#+end_quote\nb*\n\n*a\n#+END_SRC\nb*\n\n*a\n#+end:\nb*\n",
        "bold\t*a #+end_quote b*\nbold\t*a #+END_SRC b*\n",
    ),
    (
        "tags after an empty title stay tags, up to the end of the note",
        "*  :g:\n* :tagsonly:\n* TODO  :b:",
        "headline\t-\t-\t\tg\nheadline\t-\t-\t\ttagsonly\nheadline\tTODO\t-\t\tb\n",
    ),
    (
        "tags after a tab and an empty title, at the end of the note",
        "* \t:a:",
        "headline\t-\t-\t\ta\n",
    ),
    (
        "the file's properties follow a comment",
        "# a\n# b\n:PROPERTIES:\n:Y: \n:END:\n",
        "comment\nproperty-drawer\n",
    ),
    (
        "the file's properties follow one comment at most",
        "#\n\n#\n:PROPERTIES:\n:Y: \n:END:\n",
        "comment\ncomment\ndrawer\n",
    ),
    (
        "the file's properties never follow a paragraph",
        "Text.\n:PROPERTIES:\n:Y: \n:END:\n",
        "drawer\n",
    ),
    (
        "an export snippet holds no objects and runs over lines to the next @@",
        "@@l:\\x@@\n\na @@html:x \\alpha{} <2026-11-30 Mon>\n  @@ b\n\n@@html:x \\alpha\n\n\
         @@:x@@ \\alpha\n\n@@a b:x@@ $y$\n\n[fn:x] @@html:x \\alpha{}\n  @@ *b*\n",
        "export-snippet\t@@l:\\x@@\n\
         export-snippet\t@@html:x \\alpha{} <2026-11-30 Mon> @@\nentity\t\\alpha\n\
         entity\t\\alpha\nlatex-fragment\t$y$\nfootnote-definition\n\
         export-snippet\t@@html:x \\alpha{} @@\nbold\t*b*\n",
    ),
    (
        "a LaTeX environment ends at \\end{NAME} in any case, then only spaces and tabs",
        "\\begin{equation}\n\\end{equation}\n\n\\begin{equation}\nx \\END{Equation} \t\n\n\
         \\begin{a*}\\end{a*}\n",
        "latex-environment\nlatex-environment\nlatex-environment\n",
    ),
    (
        "a LaTeX environment needs a name of letters, digits and stars, and nothing after its end",
        "\\begin{equation}\n\\end{equation}2\n\n\\begin{a b}\n\\end{a b}\n\n\\begin{}\n\\end{}\n",
        "latex-fragment\t\\begin{equation}\nlatex-fragment\t\\end{equation}\n\
         latex-fragment\t\\begin{a b}\nlatex-fragment\t\\end{a b}\n\
         latex-fragment\t\\begin{}\nlatex-fragment\t\\end{}\n",
    ),
    (
        "macros, inline calls and inline source hold no objects",
        "call_f()[[l]]\n\ncall_f[\\alpha](\\alpha)[\\alpha]\n\ncall_f((\\alpha))\n\nsrc_x{\\alpha}\n\n\
         src_x[:a \\alpha]{b {\\alpha}}\n\n{{{m(\\alpha)}}}\n\n{{{m(a,\n\\alpha)}}}\n\n\
         call_f[x] \\alpha\n\nxcall_f(\\alpha)\n\nsrc_x \\alpha\n\n{{{1m(\\alpha)}}}\n\n\
         {{{m (\\alpha)}}}\n\n| src_x{\\alpha} |\n",
        "inline-babel-call\tcall_f()[[l]]\n\
         inline-babel-call\tcall_f[\\alpha](\\alpha)[\\alpha]\n\
         inline-babel-call\tcall_f((\\alpha))\ninline-src-block\tsrc_x{\\alpha}\n\
         inline-src-block\tsrc_x[:a \\alpha]{b {\\alpha}}\nmacro\t{{{m(\\alpha)}}}\n\
         macro\t{{{m(a, \\alpha)}}}\nentity\t\\alpha\nentity\t\\alpha\nentity\t\\alpha\n\
         entity\t\\alpha\nentity\t\\alpha\ntable\nentity\t\\alpha\n",
    ),
    (
        "an inline footnote runs to the bracket that pairs with its own, over lines",
        "a [fn::\n]\n\na [fn:x:a\nb]\n\na [fn::b [c]\nd] e\n",
        "footnote-reference\t[fn:: ]\nfootnote-reference\t[fn:x:a b]\n\
         footnote-reference\t[fn::b [c] d]\n",
    ),
    (
        "an angle link over lines, with no path, or of an unknown type",
        "<http:\n  b> <unknown:x> <http:a\n\nb>\n",
        "link\t<http: b>\n",
    ),
    (
        "a stray end line stays in its paragraph, item or footnote",
        "*a\n#+end_foo bar\nb*\n\n*a\n#+end\nb*\n\n- *a\n  #+end_quote\n  b*\n\n\
         [fn:1] *a\n#+end_quote\nb*\n",
        "bold\t*a #+end_foo bar b*\nbold\t*a #+end b*\nitem\nbold\t*a #+end_quote b*\n\
         footnote-definition\nbold\t*a #+end_quote b*\n",
    ),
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
];

#[test]
fn we_read_the_cases_as_emacs_does() {
    for (name, src, expected) in CASES {
        assert_eq!(unplaced(&ours(src)), *expected, "{name}");
        assert_eq!(crate::parse::check_document(src), Ok(()), "{name}");
    }
}

#[test]
#[ignore = "compares with Org; make test-org"]
fn emacs_reads_the_cases_as_expected() {
    let emacs = match Emacs::find() {
        Ok(e) => e,
        Err(why) => return testkit::skipped("Emacs reads the oracle cases", &why),
    };
    let docs: Vec<&str> = CASES.iter().map(|c| c.1).collect();
    let (_, theirs) = emacs.run(&script("element.el"), &docs);
    for ((name, src, expected), theirs) in CASES.iter().zip(theirs) {
        assert_eq!(unplaced(&theirs), *expected, "Org {ORG} on {name}");
        assert_eq!(ours(src), theirs, "where objects start and end in {name}");
    }
}
