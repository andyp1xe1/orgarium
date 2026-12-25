use org_model::BlockKind;

#[test]
fn todo_word_without_a_complete_suffix_is_a_keyword() {
    let k = org_syntax::TodoKeywords::of(&org_syntax::parse("#+TODO: ( DONE\n"));
    assert_eq!(
        (k.open, k.done),
        (vec!["(".to_owned()], vec!["DONE".to_owned()])
    );
}

#[test]
fn rich_text_drops_the_zero_width_spaces_that_emacs_keeps() {
    let s = "a\u{200b}*bc*\u{200b}de";
    assert_eq!(org_syntax::parse_inline(s).text, "abcde");
    let spans = org_syntax::spans::spans(s);
    assert_eq!(&s[spans[0].range.clone()], "*bc*");
}

#[test]
fn a_star_and_a_tab_at_the_margin_ends_a_paragraph() {
    for src in ["a ~x\nb\n*\t- c ~y~ d\n", "a ~x\n*\nc ~y~\n"] {
        let doc = org_syntax::parse(src);
        let kinds: Vec<_> = doc
            .blocks
            .iter()
            .map(|b| matches!(b.kind, BlockKind::Paragraph(_)))
            .collect();
        assert_eq!(kinds, [true, true], "two paragraphs in {src:?}");
        assert_eq!(org_syntax::write(&doc), src);
    }
}

fn drawer_under_heading(body: &str) -> Option<Vec<(String, String)>> {
    let doc = org_syntax::parse(&format!("* H\n{body}"));
    match &doc.blocks.get(1).map(|b| &b.kind) {
        Some(BlockKind::Drawer(d)) => match &d.body {
            org_model::DrawerBody::Properties(p) => {
                Some(p.iter().map(|p| (p.key.clone(), p.value.clone())).collect())
            }
            org_model::DrawerBody::Lines(_) => None,
        },
        other => panic!("{body:?} read as {other:?}"),
    }
}

#[test]
fn property_lines_are_read_as_org_property_drawer_re_reads_them() {
    let pairs = |p: &[(&str, &str)]| -> Option<Vec<(String, String)>> {
        Some(
            p.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        )
    };
    let indented = ":PROPERTIES:\n  :ID: x\n\t:CREATED: today\n:END:\n";
    assert_eq!(
        drawer_under_heading(indented),
        pairs(&[("ID", "x"), ("CREATED", "today")])
    );
    let spaced = ":PROPERTIES:\n:ID with space: x\n:END:\n";
    assert_eq!(drawer_under_heading(spaced), None, "a key with a space");
    let colons = ":PROPERTIES:\n:a:b: v\n:empty:\n:END:\n";
    assert_eq!(
        drawer_under_heading(colons),
        pairs(&[("a:b", "v"), ("empty", "")])
    );
    assert_eq!(
        drawer_under_heading(":PROPERTIES:\n:x:y\n:END:\n"),
        None,
        "no space after the key"
    );
}

/// Emacs reads a file with DOS line ends as LF.
#[test]
fn elements_read_the_same_with_crlf_line_ends() {
    let kinds = |src: &str| -> Vec<String> {
        let blocks = org_syntax::parse(src).blocks;
        blocks
            .iter()
            .map(|b| format!("{:?}", b.kind).replace("\\r", ""))
            .collect()
    };
    for lf in [
        "\\begin{equation}\nx\n\\end{equation}\n",
        "a\n\\begin{equation}\nx\n\\end{equation} \nb\n",
        "\\begin{a}\\end{a}\n",
        "- a\n  # c\n  #\n  # d\n# e\n",
        "- a\n  : c\n  :\n  : d\n: e\n",
        "-\n  *a\nb*\n",
        "CLOCK: => 1:30\n",
        "#+begin: x\ny\n#+end\n",
    ] {
        let crlf = lf.replace('\n', "\r\n");
        assert_eq!(kinds(&crlf), kinds(lf), "{crlf:?}");
    }
}

#[test]
fn angle_links_keep_their_brackets_in_table_alignment() {
    let doc = org_syntax::parse("| <https://x> |\n| a |\n");
    let BlockKind::Table(t) = &doc.blocks[0].kind else {
        panic!("a table")
    };
    assert_eq!(
        org_syntax::align_table(t),
        "| <https://x> |\n| a           |\n"
    );
}
