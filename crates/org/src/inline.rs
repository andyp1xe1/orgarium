//! Rules follow `org-element.el`.
use crate::closers::{MAX_DEPTH, Source, Text, work};
use crate::lines::footnote_label_char;
use crate::link::{angle, link, url};
use crate::opaque;
use org_model::{ATOM, Atom, AtomKind, Mark, MarkKind, MathDelim, Rich};

pub(crate) const ZWSP: char = '\u{200B}';

pub fn parse(s: &str) -> Rich {
    parse_in(s, Scope::Text)
}

pub(crate) fn parse_in(s: &str, scope: Scope) -> Rich {
    let mut rich = Rich::default();
    into(&mut rich, &mut Text::new(s).source(), scope);
    rich
}

fn into(rich: &mut Rich, src: &mut Source, scope: Scope) {
    let s = src.s;
    let mut plain = 0;
    let mut i = 0;
    while i < s.len() {
        match object_at(src, i, scope) {
            Some(Found::Atom(kind, len)) => {
                rich.text.push_str(&s[plain..i]);
                rich.text.push(ATOM);
                rich.atoms.push(Atom {
                    kind,
                    source: s[i..i + len].to_owned(),
                });
                i += len;
                plain = i;
            }
            Some(Found::Span { kind, inner, len }) => {
                let emphasis = kind.delimiter().is_some();
                let before = match emphasis {
                    true => unseparated(s, plain, i),
                    false => &s[plain..i],
                };
                rich.text.push_str(before);
                if let MarkKind::Footnote(_) = kind {
                    rich.text.push_str(&s[i..i + inner.start]);
                }
                let start = rich.text.len();
                let slot = rich.marks.len();
                rich.marks.push(Mark {
                    range: start..start,
                    kind: kind.clone(),
                });
                let body = i + inner.start..i + inner.end;
                if kind.literal() || src.depth >= MAX_DEPTH {
                    rich.text.push_str(&s[body]);
                } else {
                    into(rich, &mut src.inside(body), scope.inside(&kind));
                }
                rich.marks[slot].range.end = rich.text.len();
                if let MarkKind::Footnote(_) = kind {
                    rich.text.push_str(&s[i + inner.end..i + len]);
                }
                i += len;
                if emphasis && let Some(after) = s[i..].strip_prefix(ZWSP) {
                    let next = after.chars().next();
                    if next.is_some_and(needs_separator) {
                        i += ZWSP.len_utf8();
                    }
                }
                plain = i;
            }
            Some(Found::Plain(len) | Found::Opaque(_, len)) => i += len,
            None => i += s[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    rich.text.push_str(&s[plain..]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Text,
    /// Org reads no inline Babel calls or source blocks in a cell.
    Cell,
    LinkLabel,
}

impl Scope {
    /// Per `org-element-object-restrictions`.
    pub(crate) fn inside(self, kind: &MarkKind) -> Self {
        match kind {
            MarkKind::Link(_) => Self::LinkLabel,
            _ => Self::Text,
        }
    }

    fn links(self) -> bool {
        self != Self::LinkLabel
    }
}

pub(crate) enum Found {
    Plain(usize),
    Opaque(crate::spans::Opaque, usize),
    Atom(AtomKind, usize),
    Span {
        kind: MarkKind,
        inner: std::ops::Range<usize>,
        len: usize,
    },
}

pub(crate) fn prev_char(s: &str, i: usize) -> Option<char> {
    s[..i].chars().next_back()
}

pub(crate) fn object_at(src: &mut Source, i: usize, scope: Scope) -> Option<Found> {
    let s = src.s;
    let rest = &s[i..];
    let c = rest.chars().next()?;
    match c {
        '[' if rest.starts_with("[[") => link(src, i, scope.links()),
        '<' if scope != Scope::LinkLabel && rest.starts_with("<<") && !s[..i].ends_with('<') => {
            target(rest)
        }
        '[' | '<' => {
            if scope != Scope::LinkLabel
                && let Some((t, len)) = timestamp(src, i)
            {
                return Some(Found::Atom(AtomKind::Timestamp(t), len));
            }
            match (c, scope) {
                ('[', Scope::LinkLabel) => cookie(src, i),
                ('[', _) => footnote(src, i).or_else(|| cookie(src, i)),
                ('<', _) if scope.links() => angle(src, i),
                _ => None,
            }
        }
        '\\' if rest.starts_with("\\\\") => None,
        '\\' => entity(rest)
            .or_else(|| math_bracketed(src, i))
            .or_else(|| command(rest)),
        '$' => math_dollar(src, i),
        '@' => opaque::export_snippet(src, i),
        '{' => opaque::macro_call(src, i),
        '*' | '/' | '_' | '+' | '~' | '=' => emphasis(src, i, c),
        'c' | 's'
            if scope != Scope::Cell && (rest.starts_with("call_") || rest.starts_with("src_")) =>
        {
            opaque::babel(src, i)
        }
        c if scope.links() && c.is_ascii_alphabetic() => url(src, i),
        _ => None,
    }
}

/// As `org-target-regexp`.
fn target(rest: &str) -> Option<Found> {
    let name = rest.strip_prefix("<<")?;
    let end = name.find(['<', '>', '\n', '\r']);
    work::add(end.map_or(name.len(), |e| e + 1));
    let end = end?;
    let title = &name[..end];
    if title.is_empty() || title.starts_with([' ', '\t']) || title.ends_with([' ', '\t']) {
        return None;
    }
    name[end..]
        .starts_with(">>")
        .then_some(Found::Plain(end + 4))
}

/// As `org-element-footnote-reference-parser`: to the `]` pairing the first `[`, across lines.
fn footnote(src: &mut Source, i: usize) -> Option<Found> {
    let rest = &src.s[i..];
    let after = rest.strip_prefix("[fn:")?;
    let label = after.len() - after.trim_start_matches(footnote_label_char).len();
    work::add(label + 1);
    let inline = after[label..].starts_with(':');
    if !inline && (label == 0 || !after[label..].starts_with(']')) {
        return None;
    }
    let k = src.pair(i, b'[')? - i;
    if !inline {
        let inner = rest[1..k].to_owned();
        return Some(Found::Atom(AtomKind::FootnoteRef(inner), k + 1));
    }
    Some(Found::Span {
        kind: MarkKind::Footnote(after[..label].to_owned()),
        inner: 4 + label + 1..k,
        len: k + 1,
    })
}

fn timestamp(src: &mut Source, i: usize) -> Option<(org_model::Timestamp, usize)> {
    let rest = &src.s[i..];
    if rest.starts_with("<%%") {
        let end = src.find_any(i + 1, b">\n")?;
        return crate::time::parse(&rest[..=end - i]);
    }
    let end = rest[1..]
        .find(['<', '[', '\n'])
        .map_or(rest.len(), |k| k + 1);
    work::add(end);
    crate::time::parse(rest)
}

fn cookie(src: &mut Source, i: usize) -> Option<Found> {
    let rest = &src.s[i..];
    let n = rest[1..]
        .bytes()
        .take_while(|b| b.is_ascii_digit() || matches!(b, b'/' | b'%'))
        .count();
    work::add(n + 1);
    let end = 1 + n;
    if rest.as_bytes().get(end) != Some(&b']') {
        return None;
    }
    let inner = &rest[1..end];
    let ok = match inner.split_once('/') {
        Some((a, b)) => [a, b].iter().all(|p| p.bytes().all(|b| b.is_ascii_digit())),
        None => inner
            .strip_suffix('%')
            .is_some_and(|d| d.bytes().all(|b| b.is_ascii_digit())),
    };
    ok.then(|| Found::Atom(AtomKind::Cookie(inner.to_owned()), end + 1))
}

fn math_bracketed(src: &mut Source, i: usize) -> Option<Found> {
    let rest = &src.s[i..];
    let (delim, close) = if rest.starts_with("\\(") {
        (MathDelim::Paren, "\\)")
    } else if rest.starts_with("\\[") {
        (MathDelim::Bracket, "\\]")
    } else {
        return None;
    };
    let end = src.find(i + 2, close)? - i;
    let tex = rest[2..end].to_owned();
    Some(Found::Atom(AtomKind::Math { tex, delim }, end + 2))
}

fn entity(rest: &str) -> Option<Found> {
    let body = &rest[1..];
    if let Some(spaces) = body.strip_prefix('_') {
        let n = spaces.len() - spaces.trim_start_matches(' ').len();
        let name = &body[..1 + n];
        return (n > 0 && crate::entities::utf8(name).is_some())
            .then(|| Found::Atom(AtomKind::Entity(name.to_owned()), 1 + name.len()));
    }
    let special = [
        "there4", "sup1", "sup2", "sup3", "frac12", "frac14", "frac34", "frac13",
    ]
    .into_iter()
    .find(|s| body.starts_with(s));
    let letters = body.len()
        - body
            .trim_start_matches(|c: char| c.is_ascii_alphabetic())
            .len();
    work::add(letters + 1);
    let name = match special {
        Some(s) if !body[s.len()..].starts_with(|c: char| c.is_alphabetic()) => s,
        _ => &body[..letters],
    };
    if name.is_empty() || body[name.len()..].starts_with(|c: char| c.is_alphabetic()) {
        return None;
    }
    crate::entities::utf8(name)?;
    let braces = if body[name.len()..].starts_with("{}") {
        2
    } else {
        0
    };
    Some(Found::Atom(
        AtomKind::Entity(name.to_owned()),
        1 + name.len() + braces,
    ))
}

fn command(rest: &str) -> Option<Found> {
    let b = rest.as_bytes();
    let mut n = 1 + b[1..]
        .iter()
        .take_while(|c| c.is_ascii_alphabetic())
        .count();
    work::add(n);
    if n == 1 {
        return None;
    }
    if b.get(n) == Some(&b'*') {
        n += 1;
    }
    loop {
        let (close, banned): (u8, &[u8]) = match b.get(n) {
            Some(b'[') => (b']', b"[]\n{}"),
            Some(b'{') => (b'}', b"{}\n"),
            _ => break,
        };
        let len = b[n + 1..]
            .iter()
            .take_while(|c| !banned.contains(c))
            .count();
        work::add(len + 2);
        if b.get(n + 1 + len) != Some(&close) {
            break;
        }
        n += len + 2;
    }
    let tex = rest[..n].to_owned();
    Some(Found::Atom(
        AtomKind::Math {
            tex,
            delim: MathDelim::Command,
        },
        n,
    ))
}

/// Per `org-element-latex-fragment-parser`.
fn math_dollar(src: &mut Source, i: usize) -> Option<Found> {
    let s = src.s;
    let rest = &s[i..];
    if let Some(body) = rest.strip_prefix("$$") {
        let end = src.find(i + 2, "$$")? - i - 2;
        let tex = body[..end].to_owned();
        let kind = AtomKind::Math {
            tex,
            delim: MathDelim::DoubleDollar,
        };
        return Some(Found::Atom(kind, end + 4));
    }
    if prev_char(s, i) == Some('$') {
        return None;
    }
    let body = &rest[1..];
    let first = body.chars().next()?;
    // As `org-element-latex-fragment-parser`.
    let after_ok = |k: usize| {
        body[k + 1..]
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || "!#,.:;?@^`\"'()<>[]{}\u{200b}".contains(c))
    };
    if first.is_whitespace() || ".,;".contains(first) {
        return None;
    }
    let k = body.find('$');
    work::add(k.map_or(body.len(), |k| k + 1));
    let k = k?;
    let before = body[..k].chars().next_back()?;
    if before.is_whitespace() || ".,".contains(before) || !after_ok(k) {
        return None;
    }
    let kind = AtomKind::Math {
        tex: body[..k].to_owned(),
        delim: MathDelim::Dollar,
    };
    Some(Found::Atom(kind, k + 2))
}

/// Org's emphasis borders, besides whitespace.
pub const PRE: &str = "-('\"{";
pub const POST: &str = "-.,;:!?'\")}\\[";

fn unseparated(s: &str, plain: usize, i: usize) -> &str {
    let before = &s[plain..i];
    match before.strip_suffix(ZWSP) {
        Some(b) if prev_char(s, i - ZWSP.len_utf8()).is_some_and(needs_separator_after) => b,
        _ => before,
    }
}

pub(crate) fn needs_separator(c: char) -> bool {
    c == ZWSP || (!is_ws(c) && !POST.contains(c))
}

pub(crate) fn needs_separator_after(c: char) -> bool {
    c == ZWSP || (!is_ws(c) && !PRE.contains(c))
}

/// Org treats a zero-width space as whitespace.
pub fn is_ws(c: char) -> bool {
    c.is_whitespace() || c == '\u{200B}'
}

fn emphasis(src: &mut Source, i: usize, mark: char) -> Option<Found> {
    let s = src.s;
    if prev_char(s, i).is_some_and(|p| !is_ws(p) && !PRE.contains(p)) {
        return None;
    }
    let body_start = i + 1;
    let first = s[body_start..].chars().next()?;
    if is_ws(first) {
        return None;
    }
    let k = src.emphasis_close(body_start + 1, mark as u8)?;
    let kind = match mark {
        '*' => MarkKind::Bold,
        '/' => MarkKind::Italic,
        '_' => MarkKind::Underline,
        '+' => MarkKind::Strike,
        '~' => MarkKind::Code,
        _ => MarkKind::Verbatim,
    };
    Some(Found::Span {
        kind,
        inner: 1..k - i,
        len: k + 1 - i,
    })
}
