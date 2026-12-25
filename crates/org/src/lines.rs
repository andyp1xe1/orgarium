pub fn without_newline(line: &str) -> &str {
    line.strip_suffix('\n').unwrap_or(line)
}

pub fn blank(line: &str) -> bool {
    line.trim_matches([' ', '\t', '\r', '\n']).is_empty()
}

pub fn split_indent(line: &str) -> (&str, &str) {
    let line = without_newline(line);
    let n = line.len() - line.trim_start_matches([' ', '\t']).len();
    (&line[..n], &line[n..])
}

pub fn columns(indent: &str) -> usize {
    indent
        .chars()
        .fold(0, |w, c| if c == '\t' { (w / 8 + 1) * 8 } else { w + 1 })
}

/// As Emacs's `string-width`: tabs at 8, wide characters two.
pub fn width(text: &str) -> usize {
    use unicode_width::UnicodeWidthChar;
    text.chars().fold(0, |w, c| match c {
        '\t' => (w / 8 + 1) * 8,
        c => w + c.width().unwrap_or(0),
    })
}

pub fn heading(line: &str) -> Option<usize> {
    let stars = line.bytes().take_while(|b| *b == b'*').count();
    (stars > 0 && line.as_bytes().get(stars) == Some(&b' ')).then_some(stars)
}

pub fn rule(rest: &str) -> bool {
    let dashes = rest.bytes().take_while(|b| *b == b'-').count();
    dashes >= 5 && rest[dashes..].trim().is_empty()
}

pub fn fixed_width(rest: &str) -> bool {
    let rest = rest.strip_suffix('\r').unwrap_or(rest);
    rest == ":" || rest.starts_with(": ")
}

pub fn comment(rest: &str) -> bool {
    let rest = rest.strip_suffix('\r').unwrap_or(rest);
    rest == "#" || rest.starts_with("# ")
}

/// As `org-drawer-regexp`: Org's word characters take in `$`, `%`, `'`, `-` and `_`.
pub fn drawer_name(rest: &str) -> Option<&str> {
    let rest = rest.strip_suffix('\r').unwrap_or(rest);
    let rest = rest.trim_end_matches([' ', '\t']);
    let inner = rest.strip_prefix(':')?.strip_suffix(':')?;
    let word = |c: char| crate::chars::word(c) || matches!(c, '_' | '-');
    (!inner.is_empty() && inner.chars().all(word)).then_some(inner)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Opener<'a> {
    Block(String),
    Dynamic { named: bool },
    Latex(&'a str),
    Drawer(&'a str),
}

/// As `org-element--latex-begin-environment`.
fn latex_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'*')
}

/// As `org-element--latex-begin-environment`: any case.
fn latex_begin(rest: &str) -> Option<&str> {
    let after = rest
        .get(..7)
        .filter(|head| head.eq_ignore_ascii_case("\\begin{"))
        .map(|_| &rest[7..])?;
    let (name, _) = after.split_once('}')?;
    latex_name(name).then_some(name)
}

/// As `org-element--latex-end-environment`.
pub fn latex_end(line: &str, name: &str) -> bool {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let line = line.trim_end_matches([' ', '\t']).as_bytes();
    let tag = format!("\\end{{{name}}}");
    line.len() >= tag.len() && line[line.len() - tag.len()..].eq_ignore_ascii_case(tag.as_bytes())
}

pub fn opener(rest: &str) -> Option<Opener<'_>> {
    if let Some(name) = drawer_name(rest) {
        return Some(Opener::Drawer(name));
    }
    if let Some(name) = latex_begin(rest) {
        return Some(Opener::Latex(name));
    }
    let head = rest.get(..8)?;
    if head.eq_ignore_ascii_case("#+begin:") {
        let name = rest[8..].trim_start_matches([' ', '\t']);
        let named = name.starts_with(|c: char| !crate::inline::is_ws(c));
        return Some(Opener::Dynamic { named });
    }
    if !head.eq_ignore_ascii_case("#+begin_") {
        return None;
    }
    let name = (rest[8..].split(char::is_whitespace).next()).filter(|name| !name.is_empty())?;
    Some(Opener::Block(name.to_ascii_lowercase()))
}

pub fn drawer_end(line: &str) -> bool {
    drawer_name(split_indent(line).1).is_some_and(|name| name.eq_ignore_ascii_case("end"))
}

/// `org-element-dual-keywords`.
const DUAL: [&str; 2] = ["caption", "results"];

/// As `org-element--affiliated-re`: a dual keyword's bracketed value runs to the last `]:`.
pub fn keyword(rest: &str) -> Option<(&str, &str, &str)> {
    let body = rest.strip_prefix("#+")?;
    if let Some(Opener::Block(_) | Opener::Dynamic { named: true }) = opener(rest) {
        return None;
    }
    let dual = (DUAL.iter())
        .find(|d| {
            body.get(..d.len())
                .is_some_and(|k| k.eq_ignore_ascii_case(d))
        })
        .filter(|d| body[d.len()..].starts_with('['))
        .and_then(|_| body.rfind("]:"))
        .map(|close| close + 1);
    let colon = match dual {
        Some(at) => at,
        None => body.find(':')?,
    };
    let key = &body[..colon];
    if key.is_empty() || (dual.is_none() && key.contains(char::is_whitespace)) {
        return None;
    }
    let after = &body[colon + 1..];
    let value = after.trim_start_matches([' ', '\t']);
    Some((key, &after[..after.len() - value.len()], value))
}

/// As `org-clock-line-re`.
pub fn clock_word(line: &str) -> Option<&str> {
    let (_, rest) = split_indent(line);
    let word = rest.get(..6)?;
    word.eq_ignore_ascii_case("CLOCK:").then(|| &rest[6..])
}

/// As `org-element-clock-line-re`.
pub fn clock(line: &str) -> bool {
    let Some(after) = clock_word(line) else {
        return false;
    };
    let after = after.strip_suffix('\r').unwrap_or(after);
    let after = after.trim_end_matches([' ', '\t']);
    let spaced = |s: &str| s.starts_with([' ', '\t']);
    let date = |s: &str| spaced(s) && whole_date(s.trim_start_matches([' ', '\t']));
    match before_duration(after) {
        Some("") => true,
        Some(range) => range
            .match_indices("]--[")
            .any(|(at, _)| date(&range[..=at]) && whole_date(&range[at + 3..])),
        None => date(after),
    }
}

/// As `org-ts-regexp-inactive`: a space after the date lets it run to the last `]`.
fn whole_date(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    b.len() > 11
        && b[0] == b'['
        && digits(1..5)
        && b[5] == b'-'
        && digits(6..8)
        && b[8] == b'-'
        && digits(9..11)
        && matches!(b[11..], [b']'] | [b' ', .., b']'])
}

fn before_duration(s: &str) -> Option<&str> {
    let (before, time) = s.rsplit_once("=>")?;
    let (hours, minutes) = time.trim_start_matches([' ', '\t']).split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let spaced = before.ends_with([' ', '\t']) && time.starts_with([' ', '\t']);
    (spaced && digits(hours) && digits(minutes) && minutes.len() == 2)
        .then(|| before.trim_end_matches([' ', '\t']))
}

pub struct Marker {
    pub len: usize,
    pub checkbox: Option<usize>,
}

pub fn list_marker(indent: &str, rest: &str) -> Option<Marker> {
    let b = rest.strip_suffix('\r').unwrap_or(rest).as_bytes();
    let bullet = match b.first()? {
        b'-' | b'+' => 1,
        b'*' if !indent.is_empty() => 1,
        b'0'..=b'9' => {
            let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
            match b.get(digits) {
                Some(b'.' | b')') => digits + 1,
                _ => return None,
            }
        }
        _ => return None,
    };
    let mut n = bullet;
    let space = |n: usize| b.get(n).is_none_or(|c| *c == b' ' || *c == b'\t');
    if !space(n) {
        return None;
    }
    let skip = |mut n: usize| {
        while matches!(b.get(n), Some(b' ' | b'\t')) {
            n += 1;
        }
        n
    };
    n = skip(n);
    let mut checkbox = None;
    if rest[n..].starts_with("[@")
        && let Some(close) = rest[n..].find(']')
        && space(n + close + 1)
    {
        n = skip(n + close + 1);
    }
    if b.len() >= n + 3
        && b[n] == b'['
        && b[n + 2] == b']'
        && matches!(b[n + 1], b' ' | b'X' | b'x' | b'-')
        && space(n + 3)
    {
        checkbox = Some(n);
        n = skip(n + 3);
    }
    Some(Marker { len: n, checkbox })
}

/// As `org-footnote-definition-re`.
pub fn footnote_label(line: &str) -> Option<&str> {
    let label = line.strip_prefix("[fn:")?;
    let label = &label[..label.find(']')?];
    (!label.is_empty() && label.chars().all(footnote_label_char)).then_some(label)
}

/// As in `org-footnote-re`.
pub(crate) fn footnote_label_char(c: char) -> bool {
    crate::chars::word(c) || c == '-' || c == '_'
}

pub fn starts_element(line: &str) -> bool {
    if blank(line) || heading(line).is_some() || line.starts_with("%%(") {
        return true;
    }
    if footnote_label(line).is_some() {
        return true;
    }
    let (indent, rest) = split_indent(line);
    rest.starts_with('|')
        || rule(rest)
        || fixed_width(rest)
        || comment(rest)
        || clock(rest)
        || opener(rest).is_some()
        || keyword(rest).is_some()
        || list_marker(indent, rest).is_some()
        || star_bullet(rest)
}

/// As `org-element-paragraph-separate`.
fn star_bullet(rest: &str) -> bool {
    let rest = rest.strip_suffix('\r').unwrap_or(rest);
    rest == "*" || rest.starts_with("*\t")
}

#[cfg(test)]
mod tests {
    #[test]
    fn drawer_names_take_the_word_characters_of_orgs_syntax_table() {
        for name in [
            ":LOGBOOK:",
            ":$:",
            ":a%b:",
            ":it's:",
            ":x-y_z:",
            ":end:",
            ":a\u{301}:",
            ":a\u{1b44}:",
            ":a\u{20dd}:",
        ] {
            assert!(super::drawer_name(name).is_some(), "{name}");
        }
        for name in [":a b:", ":a+b:", "::", ":a.b:", ":½:"] {
            assert!(super::drawer_name(name).is_none(), "{name}");
        }
    }
}
