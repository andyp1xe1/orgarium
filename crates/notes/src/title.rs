use org_model::{BlockKind, Document};
use std::ops::Range;
use std::path::{Path, PathBuf};

const RESERVED_WIN_NAMES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Org joins every `#+title:` line with a space.
pub fn explicit_title(doc: &Document) -> Option<String> {
    let titles: Vec<String> = doc
        .blocks
        .iter()
        .filter_map(|b| match &b.kind {
            BlockKind::Title(t) => Some(plain(&t.text)),
            _ => None,
        })
        .filter(|t| !t.is_empty())
        .collect();
    let joined = titles.join(" ");
    (!joined.is_empty()).then_some(joined)
}

pub fn explicit_title_in(src: &str) -> Option<String> {
    explicit_title(&org_syntax::parse(src))
}

pub fn title(doc: &Document, path: &Path) -> String {
    explicit_title(doc).unwrap_or_else(|| stem(path))
}

pub fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(crate) fn plain(r: &org_model::Rich) -> String {
    r.text.replace(org_model::ATOM, "").trim().to_owned()
}

pub fn new_note_content(title: &str) -> String {
    format!("#+title: {title}\n\n")
}

/// Valid on Windows, macOS and Linux.
pub fn check_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let stem = name.split('.').next().unwrap_or("").to_ascii_lowercase();
    if name.is_empty() || name == "." || name == ".." {
        Err("A name cannot be empty.".into())
    } else if let Some(c) = name
        .chars()
        .find(|c| r#"/\:*?"<>|"#.contains(*c) || c.is_control())
    {
        Err(format!("A name cannot hold {c:?}."))
    } else if name.ends_with('.') {
        Err("A name cannot end with a dot.".into())
    } else if RESERVED_WIN_NAMES.contains(&stem.as_str()) {
        Err(format!("Windows keeps the name {name:?} for itself."))
    } else {
        Ok(name)
    }
}

pub fn check_title(title: &str) -> Result<&str, String> {
    let title = title.trim();
    if title.is_empty() {
        Err("A title cannot be empty.".into())
    } else if title.contains(['\n', '\r']) {
        Err("A title must be one line.".into())
    } else {
        Ok(title)
    }
}

pub fn is_note(name: &str) -> bool {
    let name = name.rsplit(std::path::is_separator).next().unwrap_or(name);
    let at = name.len().saturating_sub(4);
    at > 0
        && name
            .get(at..)
            .is_some_and(|ext| ext.eq_ignore_ascii_case(".org"))
}

pub fn same_name(a: &Path, b: &Path) -> bool {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    a.parent() == b.parent() && name(a) == name(b)
}

pub fn taken(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!("{name} is there already")
}

pub fn free_path(
    path: &Path,
    name: &str,
    note: bool,
    held: impl Fn(&Path) -> bool,
) -> Result<PathBuf, String> {
    let to = renamed_path(path, name, note)?;
    match !same_name(path, &to) && held(&to) {
        true => Err(taken(&to)),
        false => Ok(to),
    }
}

pub fn sanitize_filename(title: &str) -> Option<String> {
    let mut clean = String::with_capacity(title.len());
    let mut space = false;
    for c in title.chars() {
        if r#"/\:*?"<>|"#.contains(c) || c.is_control() || c.is_whitespace() {
            if !clean.is_empty() {
                space = true;
            }
        } else {
            if space {
                clean.push(' ');
                space = false;
            }
            clean.push(c);
        }
    }
    let clean = clean.trim().trim_end_matches('.').trim();
    if clean.is_empty() || clean == "." || clean == ".." {
        return None;
    }
    let stem = clean.split('.').next().unwrap_or("").to_ascii_lowercase();
    if RESERVED_WIN_NAMES.contains(&stem.as_str()) {
        return Some(format!("{clean}_"));
    }
    Some(clean.to_owned())
}

pub fn stem_matches_title(stem: &str, title: &str) -> bool {
    let (stem, title) = (stem.trim(), title.trim());
    if stem.is_empty() || title.is_empty() {
        return false;
    }
    stem.eq_ignore_ascii_case(title)
        || sanitize_filename(title).is_some_and(|s| stem.eq_ignore_ascii_case(&s))
}

pub fn renamed_path(path: &Path, name: &str, note: bool) -> Result<PathBuf, String> {
    let name = check_name(name)?;
    if !note || is_note(name) {
        return Ok(path.with_file_name(name));
    }
    let own = path.file_name().map(|n| n.to_string_lossy());
    let own = own.filter(|n| is_note(n));
    let ext = own.as_deref().map_or(".org", |n| &n[n.len() - 4..]);
    Ok(path.with_file_name(format!("{name}{ext}")))
}

pub fn set_title_edits(src: &str, new_title: &str) -> Vec<(Range<usize>, String)> {
    let new_title = new_title.trim();
    if new_title.is_empty() || new_title.contains(['\n', '\r']) {
        return Vec::new();
    }
    let doc = org_syntax::parse(src);
    let mut edits = Vec::new();
    let mut pos = doc.leading.len();
    let mut seen_title = false;
    let mut insert_at = doc.leading.len();
    let mut need_leading_nl = false;
    for (i, block) in doc.blocks.iter().enumerate() {
        let start = pos;
        let source_end = start + block.source.len();
        pos = source_end + block.trailing.len();
        if i == 0
            && let BlockKind::Drawer(d) = &block.kind
            && d.is_properties()
        {
            insert_at = source_end;
            need_leading_nl = !block.source.ends_with('\n');
        }
        if let BlockKind::Title(t) = &block.kind {
            if !seen_title {
                seen_title = true;
                let line_len = block.source.trim_end_matches(['\r', '\n']).len();
                let prefix = t.indent.len() + 2 + t.key.len() + 1;
                let (from, rep) = if t.gap.is_empty() {
                    (start + prefix, format!(" {new_title}"))
                } else {
                    (start + prefix + t.gap.len(), new_title.to_owned())
                };
                if src[from..start + line_len] != rep {
                    edits.push((from..start + line_len, rep));
                }
            } else {
                edits.push((start..source_end, String::new()));
            }
        }
    }
    if !seen_title {
        let lead = if need_leading_nl { "\n" } else { "" };
        edits.push((
            insert_at..insert_at,
            format!("{lead}#+title: {new_title}\n"),
        ));
    }
    edits
}

pub fn apply_edits(src: &str, edits: &[(Range<usize>, String)]) -> String {
    if edits.is_empty() {
        return src.to_owned();
    }
    let mut out = String::with_capacity(src.len());
    let mut cursor = 0;
    for (range, rep) in edits {
        out.push_str(&src[cursor..range.start]);
        out.push_str(rep);
        cursor = range.end;
    }
    out.push_str(&src[cursor..]);
    out
}
