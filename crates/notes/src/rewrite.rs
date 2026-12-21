use crate::paths::{FileLink, Style, file_link, relative, resolve_file, tilde};
use org_model::{AtomKind, BlockKind, Document, MarkKind};
use org_syntax::spans::{Span, SpanKind, cell_spans, spans};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};

pub fn remap_path(path: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}

#[derive(Clone, Copy, Debug)]
pub enum PathChange<'a> {
    Moved { from: &'a Path, to: &'a Path },
    Removed(&'a Path),
}

impl PathChange<'_> {
    pub fn apply(self, path: &Path) -> Option<PathBuf> {
        match self {
            PathChange::Moved { from, to } => {
                Some(remap_path(path, from, to).unwrap_or_else(|| path.to_path_buf()))
            }
            PathChange::Removed(gone) => (!path.starts_with(gone)).then(|| path.to_path_buf()),
        }
    }

    pub fn follow(self, path: &mut PathBuf) -> bool {
        self.apply(path).map(|next| *path = next).is_some()
    }
}

pub fn file_target(path: &Path, home: Option<&Path>) -> String {
    let body = tilde(path, home, '/').unwrap_or_else(|| slash_path(path));
    format!("file:{body}")
}

pub fn rewrite_links_edits(
    src: &str,
    old_note: &Path,
    from: &Path,
    to: &Path,
    home: Option<&Path>,
) -> Vec<(Range<usize>, String)> {
    let new_note = remap_path(old_note, from, to).unwrap_or_else(|| old_note.to_path_buf());
    let ctx = Ctx {
        old_note,
        new_note: &new_note,
        from,
        to,
        home,
    };
    let doc = org_syntax::parse(src);
    let mut edits = Vec::new();
    walk_links(&doc, &mut |found| {
        if let Some(rep) = rewrite_target(&found.target, &ctx) {
            edits.push((found.range, found.form.write(&rep, src)));
        }
    });
    edits
}

struct Ctx<'a> {
    old_note: &'a Path,
    new_note: &'a Path,
    from: &'a Path,
    to: &'a Path,
    home: Option<&'a Path>,
}

pub(crate) struct Found {
    range: Range<usize>,
    pub(crate) target: String,
    form: Form,
}

enum Form {
    Bare,
    Labeled(Range<usize>),
    Url,
}

impl Form {
    fn write(&self, target: &str, src: &str) -> String {
        let escaped = || org_syntax::escape_link(target);
        match self {
            Form::Bare => format!("[[{}]]", escaped()),
            Form::Labeled(label) => format!("[[{}][{}]]", escaped(), &src[label.clone()]),
            Form::Url => {
                let plain = matches!(
                    spans(target).as_slice(),
                    [Span { range: r, kind: SpanKind::Mark { kind: MarkKind::Url, .. } }]
                        if *r == (0..target.len())
                );
                match plain {
                    true => target.to_owned(),
                    false => format!("[[{}]]", escaped()),
                }
            }
        }
    }
}

type Each<'a> = &'a mut dyn FnMut(Found);

pub(crate) fn walk_links(doc: &Document, each: Each) {
    let mut pos = doc.leading.len();
    for block in &doc.blocks {
        let start = pos;
        pos += block.source.len() + block.trailing.len();
        walk_block(&block.kind, start, &block.source, each);
    }
}

fn walk_block(kind: &BlockKind, start: usize, source: &str, each: Each) {
    let slice_from = match kind {
        BlockKind::Paragraph(_) | BlockKind::Footnote(_) => Some(0),
        BlockKind::ListItem(item) => Some(item.indent.len() + item.marker.len()),
        BlockKind::Title(t) => Some(t.indent.len() + 2 + t.key.len() + 1 + t.gap.len()),
        BlockKind::Keyword(k) => Some(k.indent.len() + 2 + k.key.len() + 1 + k.gap.len()),
        BlockKind::Heading(_) => {
            let line = source.split('\n').next().unwrap_or("");
            let skip = line.bytes().take_while(|&b| b == b'*').count();
            walk_region(start + skip, &line[skip..], false, each);
            return;
        }
        BlockKind::Table(_) => {
            walk_table(start, source, each);
            return;
        }
        _ => None,
    };
    if let Some(skip) = slice_from
        && skip < source.len()
    {
        walk_region(start + skip, &source[skip..], false, each);
    }
}

fn walk_table(start: usize, source: &str, each: Each) {
    let mut line_at = start;
    for line in source.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let trimmed = body.trim_start();
        if trimmed.starts_with('|') && !trimmed.starts_with("|-") {
            let mut offset = body.len() - trimmed.len() + 1;
            for cell in trimmed[1..].split('|') {
                walk_region(line_at + offset, cell, true, each);
                offset += cell.len() + 1;
            }
        }
        line_at += line.len();
    }
}

fn walk_region(base: usize, text: &str, in_cell: bool, each: Each) {
    let org = || {
        text.as_bytes()
            .windows(4)
            .any(|w| w.eq_ignore_ascii_case(b".org"))
    };
    if !text.contains(':') && !text.contains("[[") && !org() {
        return;
    }
    let found = if in_cell {
        cell_spans(text)
    } else {
        spans(text)
    };
    walk_spans(&found, base, text, each);
}

fn walk_spans(list: &[Span], base: usize, text: &str, each: Each) {
    for sp in list {
        let range = base + sp.range.start..base + sp.range.end;
        let (target, form) = match &sp.kind {
            SpanKind::Atom(AtomKind::Link(target)) => (target.to_string(), Form::Bare),
            SpanKind::Mark {
                kind: MarkKind::Link(target),
                inner,
                ..
            } => {
                let label = base + inner.start..base + inner.end;
                (target.to_string(), Form::Labeled(label))
            }
            SpanKind::Mark {
                kind: MarkKind::Url,
                ..
            } => (text[sp.range.clone()].to_owned(), Form::Url),
            SpanKind::Mark { children, .. } => {
                walk_spans(children, base, text, each);
                continue;
            }
            SpanKind::Atom(_) | SpanKind::Opaque(_) => continue,
        };
        each(Found {
            range,
            target,
            form,
        });
    }
}

fn rewrite_target(target: &str, ctx: &Ctx) -> Option<String> {
    let FileLink {
        prefixed,
        file,
        suffix,
    } = file_link(target)?;
    let (style, old_resolved) = resolve_file(file, ctx.old_note, ctx.home);
    let moved_target = remap_path(&old_resolved, ctx.from, ctx.to);
    let dir_changed = ctx.new_note.parent() != ctx.old_note.parent();
    if moved_target.is_none() && !(style == Style::Relative && dir_changed) {
        return None;
    }
    let final_target = moved_target.unwrap_or(old_resolved);
    let new_file = format_file(style, &final_target, ctx.new_note, ctx.home);
    let prefix = if prefixed { "file:" } else { "" };
    let new_raw = match suffix {
        Some(s) => format!("{prefix}{new_file}::{s}"),
        None => format!("{prefix}{new_file}"),
    };
    (new_raw != target).then_some(new_raw)
}

fn format_file(style: Style, target: &Path, new_note: &Path, home: Option<&Path>) -> String {
    match style {
        Style::Home => {
            if let Some(shown) = tilde(target, home, '/') {
                return shown;
            }
            let base = new_note.parent().unwrap_or(Path::new("."));
            slash_path(&relative(target, base))
        }
        Style::Absolute => slash_path(target),
        Style::Relative => {
            let base = new_note.parent().unwrap_or(Path::new("."));
            slash_path(&relative(target, base))
        }
    }
}

pub(crate) fn slash_path(path: &Path) -> String {
    let mut parts = Vec::new();
    let mut has_prefix = false;
    let mut rooted = false;
    for c in path.components() {
        match c {
            Component::Prefix(p) => {
                has_prefix = true;
                parts.push(p.as_os_str().to_string_lossy().into_owned());
            }
            Component::RootDir => rooted = true,
            Component::CurDir => {}
            Component::ParentDir => parts.push("..".to_owned()),
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
        }
    }
    let joined = parts.join("/");
    if rooted && !has_prefix {
        format!("/{joined}")
    } else if rooted && has_prefix && parts.len() == 1 {
        format!("{joined}/")
    } else {
        joined
    }
}
