use org_model::{Block, BlockKind, LiteralKind};

type Rewrite = fn(&Block, Option<&Block>, &str) -> Option<String>;

pub const EXCEPTIONS: &[(&str, Rewrite)] = &[
    ("a link description that starts with ]", link_bracket),
    ("priority cookies we do not read", unread_priority),
    ("empty tags such as :a::b:", empty_tag),
    (
        "planning words with no date, or in lower case",
        planning_as_text,
    ),
    (
        "a dynamic block with no name, or text after its #+end:",
        odd_dynamic_block,
    ),
    ("a keyword whose name is a colon", colon_keyword),
    (
        "an unclosed #+begin: or #+begin_ line with a colon",
        unclosed_begin_keyword,
    ),
    (
        "a paragraph line that looks like an unclosed element",
        paragraph_split,
    ),
];

pub fn normalize(doc: &str) -> String {
    let mut doc = doc.replace('\r', "");
    for _ in 0..8 {
        let next = round(&doc);
        if next == doc {
            break;
        }
        doc = next;
    }
    doc
}

fn round(doc: &str) -> String {
    let doc = clock_lines(&loose_timestamps(&uppercase_fn(&script_commands(doc))));
    let read = org_syntax::parse(&doc);
    let mut out = read.leading.clone();
    for (n, b) in read.blocks.iter().enumerate() {
        let before = n.checked_sub(1).map(|k| &read.blocks[k]);
        let mut source = b.source.clone();
        for (_, rewrite) in EXCEPTIONS {
            if let Some(s) = rewrite(b, before, &source) {
                source = s;
            }
        }
        out.push_str(&source);
        out.push_str(&b.trailing);
    }
    if !read.final_newline && out.ends_with('\n') {
        out.pop();
    }
    out
}

fn heading_line(b: &Block, source: &str) -> Option<(String, org_syntax::HeadingParts)> {
    let BlockKind::Heading(h) = &b.kind else {
        return None;
    };
    let line = source.trim_end_matches('\n').to_owned();
    let parts = org_syntax::heading_parts(&line, h.level, |w| h.keyword.as_deref() == Some(w));
    Some((line, parts))
}

fn unread_priority(b: &Block, _: Option<&Block>, source: &str) -> Option<String> {
    let (line, parts) = heading_line(b, source)?;
    let ours = parts.priority.map(|p| p.start);
    let mut out = String::new();
    let mut last = 0;
    for (at, _) in line.match_indices("[#").filter(|(at, _)| Some(*at) != ours) {
        out.push_str(&line[last..at]);
        out.push_str("[ #");
        last = at + 2;
    }
    (last > 0).then(|| format!("{out}{}\n", &line[last..]))
}

fn empty_tag(b: &Block, _: Option<&Block>, source: &str) -> Option<String> {
    let (line, parts) = heading_line(b, source)?;
    let token_start = line.trim_end().rfind([' ', '\t'])? + 1;
    let token = &line.trim_end()[token_start..];
    let odd =
        parts.tags.is_none() && token.len() > 2 && token.starts_with(':') && token.ends_with(':');
    let fixed = format!("{}{}\n", &line[..token_start], token.replace("::", ":"));
    (odd && token.contains("::")).then_some(fixed)
}

fn planning_as_text(b: &Block, before: Option<&Block>, source: &str) -> Option<String> {
    let after_heading = before.is_some_and(|p| matches!(p.kind, BlockKind::Heading(_)));
    let word = source.trim_start().to_ascii_uppercase();
    let planning = ["SCHEDULED:", "DEADLINE:", "CLOSED:"]
        .iter()
        .any(|w| word.starts_with(w));
    (after_heading && planning && !matches!(b.kind, BlockKind::Planning(_)))
        .then(|| format!("x{source}"))
}

fn clock_lines(doc: &str) -> String {
    let mut out = String::with_capacity(doc.len());
    for line in doc.split_inclusive('\n') {
        let start = line.trim_start();
        let word = start
            .get(..6)
            .is_some_and(|w| w.eq_ignore_ascii_case("CLOCK:"));
        let both = start.starts_with("CLOCK:") && org_clock(&start[6..]);
        if word && !both {
            out.push('x');
        }
        out.push_str(line);
    }
    out
}

/// As `org-element-clock-line-re`.
fn org_clock(rest: &str) -> bool {
    let rest = rest.trim_end_matches(['\n', ' ', '\t']);
    let spaced = rest.starts_with([' ', '\t']);
    let rest = rest.trim_start_matches([' ', '\t']);
    let duration = |s: &str| {
        let s = s.trim_start_matches([' ', '\t']);
        s.strip_prefix("=>").is_some_and(|d| {
            let d = d.trim_start_matches([' ', '\t']);
            d.split_once(':').is_some_and(|(h, m)| {
                !h.is_empty()
                    && h.bytes().all(|c| c.is_ascii_digit())
                    && m.len() == 2
                    && m.bytes().all(|c| c.is_ascii_digit())
            })
        })
    };
    if !spaced {
        return false;
    }
    if duration(rest) && rest.starts_with("=>") {
        return true;
    }
    match org_syntax::parse_timestamp(rest) {
        Some((t, len)) if !t.active => {
            let after = &rest[len..];
            after.is_empty() || matches!(t.when, org_model::When::Range(..)) && duration(after)
        }
        _ => false,
    }
}

fn odd_dynamic_block(b: &Block, _: Option<&Block>, source: &str) -> Option<String> {
    let BlockKind::Literal(l) = &b.kind else {
        return None;
    };
    let lines: Vec<&str> = source.trim_end_matches('\n').split('\n').collect();
    let first = lines[0].trim_start();
    let nameless = first.get(8..).is_none_or(|n| n.trim().is_empty());
    let last = lines[lines.len() - 1].trim();
    let bare_end = last.len() == 6 || last.len() == 5;
    (l.kind == LiteralKind::Dynamic && (nameless || !bare_end)).then(|| format!("x{source}"))
}

fn colon_keyword(b: &Block, _: Option<&Block>, source: &str) -> Option<String> {
    let text = matches!(
        b.kind,
        BlockKind::Paragraph(_) | BlockKind::ListItem(_) | BlockKind::Footnote(_)
    );
    let odd = |line: &str| {
        let name = line.trim_start().strip_prefix("#+:").unwrap_or_default();
        name.split(char::is_whitespace)
            .next()
            .is_some_and(|n| n.contains(':'))
    };
    if !text || !source.split('\n').any(odd) {
        return None;
    }
    let lines: Vec<String> = source
        .split('\n')
        .map(|line| match odd(line) {
            true => format!("x{line}"),
            false => line.to_owned(),
        })
        .collect();
    Some(lines.join("\n"))
}

fn unclosed_begin_keyword(b: &Block, _: Option<&Block>, source: &str) -> Option<String> {
    let BlockKind::Keyword(k) = &b.kind else {
        return None;
    };
    k.key
        .to_ascii_lowercase()
        .starts_with("begin")
        .then(|| format!("x{source}"))
}

fn paragraph_split(b: &Block, before: Option<&Block>, source: &str) -> Option<String> {
    let follows = before.is_some_and(|p| {
        matches!(
            p.kind,
            BlockKind::Paragraph(_) | BlockKind::Keyword(_) | BlockKind::Footnote(_)
        ) && p.trailing.is_empty()
    });
    let paragraph = matches!(b.kind, BlockKind::Paragraph(_) | BlockKind::Keyword(_));
    let after_item =
        before.is_some_and(|p| matches!(p.kind, BlockKind::ListItem(_)) && p.trailing.is_empty());
    let start = source.trim_start().to_ascii_lowercase();
    let opener = ["#+begin", "\\begin{", ":"]
        .iter()
        .any(|o| start.starts_with(o));
    ((follows || after_item && opener) && paragraph).then(|| format!("\n{source}"))
}

fn link_bracket(_: &Block, _: Option<&Block>, source: &str) -> Option<String> {
    source
        .contains("][]")
        .then(|| source.replace("][]", "] []"))
}

fn script_commands(doc: &str) -> String {
    let mut out = String::with_capacity(doc.len());
    let mut last = None;
    for (at, c) in doc.char_indices() {
        out.push(c);
        let after = &doc[at + c.len_utf8()..];
        let mark = matches!(c, '_' | '^');
        let run = after
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | ',' | '\\')))
            .map_or(after, |end| &after[..end]);
        let fragment = last.is_some_and(|p: char| p.is_alphanumeric()) && run.contains('\\');
        let link = last.is_some_and(|p: char| !p.is_whitespace())
            && !run.is_empty()
            && after[run.len()..].starts_with(':');
        let opaque = last.is_some_and(|p: char| !p.is_whitespace())
            && ["{{{", "src_", "call_"]
                .iter()
                .any(|o| after.starts_with(o));
        if mark && (fragment || link || opaque) {
            out.push(' ');
        }
        last = Some(c);
    }
    out
}

fn uppercase_fn(doc: &str) -> String {
    let mut out = String::with_capacity(doc.len());
    let mut rest = doc;
    while let Some(at) = rest.find('[') {
        out.push_str(&rest[..=at]);
        rest = &rest[at + 1..];
        if rest.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("fn:")) && !rest.starts_with("fn:")
        {
            out.push_str("fn:");
            rest = &rest[3..];
        }
    }
    out + rest
}

fn loose_timestamps(doc: &str) -> String {
    let mut out = String::with_capacity(doc.len());
    let mut rest = doc;
    while let Some(at) = rest.find(['<', '[']) {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let loose = loose_date(tail) && org_syntax::parse_timestamp(tail).is_none();
        out.push(if loose {
            '('
        } else {
            tail.as_bytes()[0] as char
        });
        rest = &tail[1..];
    }
    out + rest
}

/// As `org-ts-regexp-both`.
fn loose_date(s: &str) -> bool {
    let b = s.as_bytes();
    let digits =
        |r: std::ops::Range<usize>| b.get(r).is_some_and(|d| d.iter().all(u8::is_ascii_digit));
    let shape = digits(1..5)
        && b.get(5) == Some(&b'-')
        && digits(6..8)
        && b.get(8) == Some(&b'-')
        && digits(9..11);
    let line = s.split('\n').next().unwrap_or_default();
    shape && matches!(b.get(11), Some(b' ' | b']' | b'>')) && line[11..].contains([']', '>'])
}
