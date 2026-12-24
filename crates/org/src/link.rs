//! As `org-element-link-parser`.
use crate::chars::word;
use crate::closers::{Source, work};
use crate::inline::{Found, ZWSP, prev_char};
use org_model::{AtomKind, MarkKind};

pub(crate) fn link(src: &mut Source, i: usize, links: bool) -> Option<Found> {
    if !links {
        return None;
    }
    first_link(src, i)
}

fn bracket(src: &mut Source, i: usize, close: usize) -> Option<Found> {
    let rest = &src.s[i..];
    let target = &one_line(&unescape(&rest[2..close]));
    let after = &rest[close..];
    if after.starts_with("]]") {
        return Some(Found::Atom(AtomKind::Link(target.to_owned()), close + 2));
    }
    after.strip_prefix("][")?;
    let end = src.find(i + close + 2, "]]")? - (i + close + 2);
    if end == 0 {
        return None;
    }
    let start = close + 2;
    Some(Found::Span {
        kind: MarkKind::Link(target.to_owned()),
        inner: start..start + end,
        len: start + end + 2,
    })
}

/// In `org-link-bracket-re`'s order.
fn escapes(s: &str, i: usize) -> Vec<usize> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'\\') {
        return Vec::new();
    }
    let run = b[i..].iter().take_while(|&&c| c == b'\\').count();
    work::add(run);
    let end = i + run;
    let bracket = matches!(b.get(end), Some(b'[' | b']'));
    let mut out = Vec::new();
    if bracket && run % 2 == 1 {
        out.push(end + 1);
    }
    if let Some(c) = s[end..].chars().next().filter(|_| !bracket) {
        out.push(end + c.len_utf8());
    }
    if run >= 2 {
        out.push(end);
    }
    if bracket && run % 2 == 0 && run >= 3 {
        out.push(end + 1);
    }
    out
}

/// As `org-link-bracket-re` backtracks.
fn first_close<T>(s: &str, mut close: impl FnMut(usize) -> Option<T>) -> Option<T> {
    let plain = |i: usize| {
        let n = (s.as_bytes()[i..].iter())
            .take_while(|c| !matches!(c, b'[' | b']' | b'\\'))
            .count();
        work::add(n);
        i + n
    };
    let mut failed = std::collections::HashSet::new();
    let start = plain(0);
    let mut todo = vec![(start, escapes(s, start), 0)];
    while let Some((i, options, next)) = todo.last_mut() {
        let i = *i;
        if let Some(&j) = options.get(*next) {
            *next += 1;
            let j = plain(j);
            if !failed.contains(&j) {
                todo.push((j, escapes(s, j), 0));
            }
            continue;
        }
        todo.pop();
        if i > 0
            && s.as_bytes().get(i) == Some(&b']')
            && let Some(found) = close(i)
        {
            return Some(found);
        }
        failed.insert(i);
    }
    None
}

fn first_link(src: &mut Source, at: usize) -> Option<Found> {
    let whole = src.s;
    first_close(&whole[at + 2..], |i| bracket(src, at, i + 2))
}

/// As `org-link-unescape`.
pub fn unescape(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut chars = path.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let run = path[i..].chars().take_while(|&c| c == '\\').count();
        for _ in 1..run {
            chars.next();
        }
        let before_bracket = matches!(path[i + run..].chars().next(), None | Some('[' | ']'));
        let keep = if before_bracket { run / 2 } else { run };
        out.extend(std::iter::repeat_n('\\', keep));
    }
    out
}

/// As `org-link-escape`.
pub fn escape(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 4);
    let mut run = 0;
    for c in path.chars() {
        match c {
            '\\' => run += 1,
            '[' | ']' => {
                out.extend(std::iter::repeat_n('\\', run * 2 + 1));
                run = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', run));
                run = 0;
            }
        }
        if c != '\\' {
            out.push(c);
        }
    }
    out.extend(std::iter::repeat_n('\\', run * 2));
    out
}

/// Org reads a line break in a path, with the spaces around it, as one space.
fn one_line(path: &str) -> String {
    if !path.contains('\n') {
        return path.to_owned();
    }
    let lines: Vec<&str> = path.split('\n').collect();
    let last = lines.len() - 1;
    let trimmed = lines
        .iter()
        .enumerate()
        .map(|(n, line)| match (n == 0, n == last) {
            (true, _) => line.trim_end_matches([' ', '\t']),
            (_, true) => line.trim_start_matches([' ', '\t']),
            _ => line.trim_matches([' ', '\t']),
        });
    trimmed.collect::<Vec<_>>().join(" ")
}

/// Org's link types under `emacs -Q`.
const LINK_TYPES: [&str; 24] = [
    "bbdb",
    "bibtex",
    "docview",
    "doi",
    "elisp",
    "eww",
    "file+emacs",
    "file+sys",
    "file",
    "ftp",
    "gnus",
    "help",
    "https",
    "http",
    "id",
    "info",
    "irc",
    "mailto",
    "mhe",
    "news",
    "rmail",
    "shell",
    "shortdoc",
    "w3m",
];

fn link_type(rest: &str) -> Option<&'static str> {
    let b = rest.as_bytes();
    LINK_TYPES.into_iter().find(|t| {
        b.len() > t.len() && b[..t.len()].eq_ignore_ascii_case(t.as_bytes()) && b[t.len()] == b':'
    })
}

/// As `org-link-angle-re`.
pub(crate) fn angle(src: &mut Source, i: usize) -> Option<Found> {
    let rest = src.s[i..].strip_prefix('<')?;
    let kind = link_type(rest)?;
    work::add(kind.len() + 2);
    let close = src.angle_close(i + 1 + kind.len() + 1)?;
    let len = close + 1 - i;
    Some(Found::Span {
        kind: MarkKind::Url,
        inner: 0..len,
        len,
    })
}

/// As `org-link-plain-re`.
pub(crate) fn url(src: &mut Source, i: usize) -> Option<Found> {
    let s = src.s;
    if prev_char(s, i).is_some_and(joins_latin_word) {
        return None;
    }
    let kind = link_type(&s[i..])?;
    work::add(kind.len() + 1);
    let len = plain_path_end(src, i + kind.len() + 1)? - i;
    Some(Found::Span {
        kind: MarkKind::Url,
        inner: 0..len,
        len,
    })
}

/// Where Emacs's `\\<` sees no word start, per `word-combining-categories`.
pub(crate) fn joins_latin_word(c: char) -> bool {
    (word(c) && (latin(c) || combining(c))) || ('\u{80}'..='\u{9f}').contains(&c)
}

/// Emacs's `char-script-table` script `latin`.
fn latin(c: char) -> bool {
    matches!(c as u32,
        0x0..=0x7F | 0xA0..=0x24F | 0x2B0..=0x2E9 | 0x2EC..=0x36F | 0x1AB0..=0x1AFF
        | 0x1DC0..=0x1EFF | 0x2C60..=0x2C7F | 0xA700..=0xA7FF | 0xAB30..=0xAB64
        | 0xAB66..=0xAB6F | 0xFB00..=0xFB06 | 0xFE20..=0xFE2F | 0x10780..=0x107BF
        | 0x1DF00..=0x1DFFF)
}

/// Emacs's category `^`.
fn combining(c: char) -> bool {
    use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};
    c.general_category() == GeneralCategory::NonspacingMark
        || ('\u{20D0}'..='\u{20FF}').contains(&c)
}

fn plain_path_char(c: char) -> bool {
    !" \t\n[]()<>".contains(c)
}

const PATH_STOP: &[u8] = b" \t\n[]()<>";

/// As `org-link-plain-re`.
fn plain_path_end(src: &mut Source, p: usize) -> Option<usize> {
    let s = src.s;
    let run = src.find_any(p, PATH_STOP).unwrap_or(s.len());
    if run == p {
        let first = path_unit(&s[run..])?;
        return tail(src, run + first);
    }
    let after = tail(src, run);
    let in_run = match src.run_ok {
        Some((end, ok)) if end == run => ok,
        _ => {
            let k = s[..run].rfind(|c: char| !plain_path_char(c) || ends_path_char(c));
            work::add(run - k.unwrap_or(0));
            let ok = k.filter(|&k| plain_path_char(s[k..].chars().next().unwrap_or(' ')));
            src.run_ok = Some((run, ok));
            ok
        }
    };
    let first = s[p..].chars().next().map_or(1, char::len_utf8);
    let in_run = in_run
        .filter(|&k| k >= p + first)
        .map(|k| k + s[k..].chars().next().map_or(1, char::len_utf8));
    after.or(in_run)
}

fn tail(src: &mut Source, at: usize) -> Option<usize> {
    let s = src.s;
    let mut chain = Vec::new();
    let mut k = at;
    let mut known = None;
    loop {
        if let Some(&best) = src.tails.get(&k) {
            known = best;
            break;
        }
        let Some(len) = path_unit(&s[k..]) else {
            break;
        };
        work::add(len);
        chain.push((k, k + len, ends_path(&s[k..k + len])));
        k += len;
    }
    let mut best = known;
    for (start, end, ok) in chain.into_iter().rev() {
        if best.is_none() && ok {
            best = Some(end);
        }
        src.tails.insert(start, best);
    }
    best
}

fn ends_path_char(c: char) -> bool {
    let mut b = [0; 4];
    ends_path(c.encode_utf8(&mut b))
}

fn path_unit(s: &str) -> Option<usize> {
    let c = s.chars().next()?;
    if plain_path_char(c) {
        return Some(c.len_utf8());
    }
    if !"<([".contains(c) {
        return None;
    }
    let mut at = 1;
    loop {
        let c = s[at..].chars().next()?;
        if plain_path_char(c) {
            at += c.len_utf8();
        } else if "<([".contains(c) {
            let inner = s[at + 1..].find(|c| !plain_path_char(c))? + at + 1;
            if !"])>".contains(&s[inner..inner + 1]) {
                return None;
            }
            at = inner + 1;
        } else if "])>".contains(c) {
            return Some(at + 1);
        } else {
            return None;
        }
    }
}

fn ends_path(unit: &str) -> bool {
    let c = unit.chars().next().unwrap_or(' ');
    unit.len() > c.len_utf8()
        || c == '-'
        || c == '/'
        || !(c.is_ascii_punctuation() || c.is_whitespace() || c == ZWSP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_escape_and_unescape_as_org_does() {
        for (path, written) in [
            ("a b.org", "a b.org"),
            ("a[1].org", "a\\[1\\].org"),
            ("x\\", "x\\\\"),
            ("x\\]y", "x\\\\\\]y"),
            ("a\\b", "a\\b"),
        ] {
            assert_eq!(escape(path), written, "{path}");
            assert_eq!(unescape(written), path, "{written}");
            let link = format!("[[{written}][d]] after");
            let Some(Found::Span { kind, len, .. }) =
                super::link(&mut crate::closers::Text::new(&link).source(), 0, true)
            else {
                panic!("{link} is a link")
            };
            assert_eq!(kind, MarkKind::Link(path.to_owned()));
            assert_eq!(len, link.len() - " after".len());
        }
    }
}
