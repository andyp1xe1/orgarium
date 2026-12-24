//! As `org-element-headline-parser`.
use crate::chars::alnum;
use org_model::Heading;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub struct HeadingParts {
    pub keyword: Option<Range<usize>>,
    pub priority: Option<Range<usize>>,
    pub title: Range<usize>,
    pub tags: Option<Range<usize>>,
    pub tail: usize,
}

pub fn heading_parts(line: &str, level: usize, is_keyword: impl Fn(&str) -> bool) -> HeadingParts {
    let blank = |at: usize| line.len() - line[at..].trim_start_matches([' ', '\t']).len();
    let mut i = blank(level);
    let mut keyword = None;
    let end = line.strip_suffix('\r').unwrap_or(line).len();
    let word = line[i..end].find(' ').map_or(end, |n| i + n);
    if word > i && is_keyword(&line[i..word]) {
        keyword = Some(i..word);
        i = blank(word);
    }
    let mut priority = None;
    if let Some(p) = line[i..].strip_prefix("[#")
        && let Some(n) = (1..=2).find(|&n| p.get(n..n + 1) == Some("]") && priority_text(&p[..n]))
    {
        priority = Some(i..i + 3 + n);
        i = blank(i + 3 + n);
    }
    let tail = i + line[i..].trim_end_matches([' ', '\t', '\r']).len();
    let body = &line[i..tail];
    let space = body.rfind([' ', '\t']);
    let token_start = space.map_or(i, |k| i + k + 1);
    let spaced = line[..token_start].ends_with([' ', '\t']);
    let tags = (spaced && is_tags(&line[token_start..tail])).then_some(token_start..tail);
    let title_end = match &tags {
        Some(t) => i + line[i..t.start].trim_end_matches([' ', '\t']).len(),
        None => tail,
    };
    HeadingParts {
        keyword,
        priority,
        title: i..title_end,
        tags,
        tail,
    }
}

pub fn priority_text(text: &str) -> bool {
    org_model::Priority::parse(text).is_some()
}

fn is_tags(token: &str) -> bool {
    token.len() > 2
        && token.starts_with(':')
        && token.ends_with(':')
        && token[1..token.len() - 1]
            .split(':')
            .all(|t| !t.is_empty() && t.chars().all(|c| alnum(c) || "_@#%".contains(c)))
}

pub fn unread(level: usize) -> Heading {
    Heading {
        level,
        keyword: None,
        priority: None,
        title: org_model::Rich::default(),
        tags: Vec::new(),
        tags_gap: String::new(),
        trailing_space: String::new(),
    }
}

pub fn heading(line: &str, level: usize, todo: &[String]) -> Heading {
    let parts = heading_parts(line, level, |w| todo.iter().any(|k| k == w));
    let tags = parts.tags.clone().map_or_else(Vec::new, |t| {
        line[t.start + 1..t.end - 1]
            .split(':')
            .map(String::from)
            .collect()
    });
    let gap_end = parts.tags.as_ref().map_or(parts.title.end, |t| t.start);
    Heading {
        level,
        keyword: parts.keyword.map(|k| line[k].to_owned()),
        priority: parts
            .priority
            .and_then(|p| org_model::Priority::parse(&line[p.start + 2..p.end - 1])),
        title: crate::inline::parse(&line[parts.title.clone()]),
        tags,
        tags_gap: line[parts.title.end..gap_end].to_owned(),
        trailing_space: line[parts.tail..].to_owned(),
    }
}
