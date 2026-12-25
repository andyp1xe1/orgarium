use crate::style::{self, BlockStyle};
use chrono::NaiveDate;
use gpui::{FontStyle, FontWeight, Hsla, Pixels, StrikethroughStyle, TextRun, UnderlineStyle, px};
use org_model::{AtomKind, MarkKind, PlanningKind, Timestamp, When};
use org_text::{Face, Piece, Shown, Widget};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy)]
pub struct PillCtx {
    pub today: NaiveDate,
    pub code_block: bool,
}

#[derive(Clone, Debug)]
pub enum PillAction {
    Date(Timestamp),
    Planning(PlanningKind, Timestamp),
}

#[derive(Clone, Debug)]
pub struct PillSegment {
    pub head: Range<usize>,
    pub tail: Option<Range<usize>>,
}

#[derive(Clone, Debug)]
pub struct Pill {
    pub range: Range<usize>,
    pub source: Range<usize>,
    pub fg: Hsla,
    pub bg: Hsla,
    pub segments: Vec<PillSegment>,
    pub chip_sized: bool,
    pub pad: Pixels,
    pub action: Option<PillAction>,
}

fn is_chip_widget(w: &Widget) -> bool {
    matches!(
        w,
        Widget::Date(_) | Widget::Planning(..) | Widget::Properties(_)
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DatePart {
    Head,
    Tail,
    Sep,
}

fn date_layout(w: &Widget, today: NaiveDate) -> Option<(String, Vec<PillSegment>)> {
    let (prefix, stamp) = match w {
        Widget::Date(t) => ("", t),
        Widget::Planning(kind, t, _) => {
            let name = match kind {
                PlanningKind::Scheduled => "Scheduled ",
                PlanningKind::Deadline => "Deadline ",
                PlanningKind::Closed => "Closed ",
            };
            (name, t)
        }
        _ => return None,
    };
    let parts = crate::dates::pill_parts(stamp, today);
    let mut text = String::new();
    let mut segs = Vec::with_capacity(parts.len());
    for (n, (head, tail)) in parts.into_iter().enumerate() {
        if n > 0 {
            text.push_str(" – ");
        }
        let h_start = text.len();
        text.push(' ');
        if n == 0 {
            text.push_str(prefix);
        }
        text.push_str(&head);
        text.push(' ');
        let h_end = text.len();
        let tail = if tail.is_empty() {
            None
        } else {
            text.push(' ');
            text.push_str(&tail);
            text.push(' ');
            Some(h_end..text.len())
        };
        segs.push(PillSegment {
            head: h_start..h_end,
            tail,
        });
    }
    Some((text, segs))
}

fn date_part_at(segs: &[PillSegment], offset: usize) -> DatePart {
    for s in segs {
        if s.head.contains(&offset) {
            return DatePart::Head;
        }
        if s.tail.as_ref().is_some_and(|t| t.contains(&offset)) {
            return DatePart::Tail;
        }
    }
    DatePart::Sep
}

pub fn label(w: &Widget, beside: bool, today: NaiveDate) -> String {
    if let Some((text, _)) = date_layout(w, today) {
        return text;
    }
    match w {
        Widget::Todo(..) | Widget::Priority(_) | Widget::Tag(_) if beside => String::new(),
        Widget::Todo(k, _) => k.clone(),
        Widget::Priority(p) => p.to_string(),
        Widget::Tag(t) => t.clone(),
        Widget::Bullet(_) | Widget::Key(_) => String::new(),
        Widget::Properties(1) => " 1 property ".to_owned(),
        Widget::Properties(n) => format!(" {n} properties "),
        Widget::Object(kind) => object_label(kind, today),
        Widget::Space => " ".to_owned(),
        Widget::Date(_) | Widget::Planning(..) => unreachable!(),
    }
}

fn object_label(kind: &AtomKind, today: NaiveDate) -> String {
    match kind {
        AtomKind::Entity(name) => org_syntax::entity(name)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("\\{name}")),
        AtomKind::Link(target) => target
            .strip_prefix("id:")
            .or_else(|| target.strip_prefix("file:"))
            .unwrap_or(target)
            .to_owned(),
        AtomKind::Math { tex, .. } => tex.trim().to_owned(),
        AtomKind::FootnoteRef(inner) => inner.trim_start_matches("fn:").to_owned(),
        AtomKind::Cookie(inner) => inner.clone(),
        AtomKind::Timestamp(t) => crate::dates::label(t, today),
    }
}

pub fn colors(w: &Widget, today: NaiveDate) -> (Hsla, Hsla) {
    match w {
        Widget::Planning(PlanningKind::Closed, ..) => crate::chips::neutral(),
        Widget::Date(t) | Widget::Planning(_, t, _) if !t.active => crate::chips::neutral(),
        Widget::Planning(_, t, done) => {
            let date = match &t.when {
                When::At(m) | When::Range(m, _) => Some(m.date),
                When::Diary(_) => None,
            };
            match date {
                Some(d) if !done && d < today => crate::chips::overdue(),
                Some(d) if !done && d == today => crate::chips::due_today(),
                _ => crate::chips::date(),
            }
        }
        Widget::Date(_) | Widget::Object(AtomKind::Link(_)) => crate::chips::date(),
        Widget::Todo(k, done) => crate::chips::todo(k, *done),
        Widget::Priority(p) => crate::chips::priority(*p),
        _ => crate::chips::neutral(),
    }
}

pub fn runs(shown: &Shown, base: &BlockStyle, ctx: PillCtx) -> Vec<TextRun> {
    let len = shown.text.len();
    let mut cuts = vec![0, len];
    for (r, _) in &shown.faces {
        cuts.extend([r.start, r.end]);
    }
    let mut date_segs: Vec<(usize, Vec<PillSegment>)> = Vec::new();
    for (idx, p) in shown.pieces.iter().enumerate() {
        let r = p.shown();
        cuts.extend([r.start, r.end]);
        if let Piece::Widget { widget, .. } = p
            && let Some((_, segs)) = date_layout(widget, ctx.today)
        {
            for s in &segs {
                cuts.extend([r.start + s.head.start, r.start + s.head.end]);
                if let Some(t) = &s.tail {
                    cuts.extend([r.start + t.start, r.start + t.end]);
                }
            }
            date_segs.push((idx, segs));
        }
    }
    cuts.retain(|c| *c <= len);
    cuts.sort_unstable();
    cuts.dedup();
    let mut faces: Vec<&(Range<usize>, Face)> = shown.faces.iter().collect();
    faces.sort_by_key(|(r, _)| r.start);
    let (mut next, mut piece) = (0, 0);
    let mut active: Vec<&(Range<usize>, Face)> = Vec::new();
    let mut out = Vec::new();
    for w in cuts.windows(2).filter(|w| w[0] < w[1]) {
        let (a, b) = (w[0], w[1]);
        while let Some(f) = faces.get(next).filter(|(r, _)| r.start <= a) {
            active.push(f);
            next += 1;
        }
        active.retain(|(r, _)| b <= r.end);
        while shown.pieces.get(piece).is_some_and(|p| p.shown().end <= a) {
            piece += 1;
        }
        let over = shown.pieces.get(piece).filter(|p| p.shown().start <= a);
        let date_part = over.and_then(|p| {
            let segs = date_segs.iter().find(|(i, _)| *i == piece)?;
            Some(date_part_at(&segs.1, a - p.shown().start))
        });
        let here: Vec<&Face> = active.iter().map(|(_, f)| f).collect();
        let run = run(base, b - a, &here, over, date_part, ctx);
        out.extend(split_by_face(run, &shown.text[a..b]));
    }
    out
}

fn split_by_face(run: TextRun, text: &str) -> Vec<TextRun> {
    let regular = run.font.weight == FontWeight::NORMAL && run.font.style == FontStyle::Normal;
    if regular || run.font.family != style::SERIF || text.is_ascii() {
        return vec![run];
    }
    let mut out: Vec<TextRun> = Vec::new();
    for g in text.graphemes(true) {
        let font = match g.chars().next() {
            Some(c) if !c.is_ascii() => style::serif_face_with(c, &run.font),
            _ => &run.font,
        };
        match out.last_mut() {
            Some(last) if last.font == *font => last.len += g.len(),
            _ => out.push(TextRun {
                len: g.len(),
                font: font.clone(),
                ..run.clone()
            }),
        }
    }
    out
}

fn run(
    base: &BlockStyle,
    len: usize,
    faces: &[&Face],
    piece: Option<&Piece>,
    date_part: Option<DatePart>,
    ctx: PillCtx,
) -> TextRun {
    let has = |k: &MarkKind| faces.iter().any(|f| matches!(f, Face::Mark(m) if m == k));
    let widget = match piece {
        Some(Piece::Widget { widget, .. }) if *widget != Widget::Space => Some(widget),
        _ => None,
    };
    let link = widget.is_none()
        && faces
            .iter()
            .any(|f| matches!(f, Face::Mark(MarkKind::Link(_) | MarkKind::Url)));
    let code =
        has(&MarkKind::Code) || has(&MarkKind::Verbatim) || faces.iter().any(|f| **f == Face::Code);
    let hidden_label = matches!(piece, Some(Piece::Hidden { .. }));
    let lang = ctx.code_block && hidden_label;
    let is_chip = widget.is_some_and(is_chip_widget) || lang;
    let weight = match (date_part, is_chip, has(&MarkKind::Bold)) {
        (Some(DatePart::Tail), _, _) => FontWeight::SEMIBOLD,
        (_, true, _) => FontWeight::MEDIUM,
        (_, false, true) => FontWeight::BOLD,
        (_, false, false) => base.weight,
    };
    let family = match (is_chip, code && widget.is_none()) {
        (true, _) => style::SANS,
        (false, true) => style::MONO,
        (false, false) => base.family,
    };
    let muted = hidden_label || faces.iter().any(|f| **f == Face::Muted);
    let color = match (date_part, widget, link, muted) {
        (Some(DatePart::Tail), _, _, _) => style::paper(),
        (Some(DatePart::Sep), _, _, _) => style::muted(),
        (_, Some(w), _, _) => colors(w, ctx.today).0,
        (_, _, true, _) => style::accent(),
        (_, _, _, true) => style::muted(),
        _ => base.color,
    };
    TextRun {
        len,
        font: style::face(family, weight, has(&MarkKind::Italic)),
        color,
        background_color: None,
        underline: (has(&MarkKind::Underline) || link).then(|| UnderlineStyle {
            thickness: px(1.),
            color: Some(if link { style::faint() } else { color }),
            wavy: false,
        }),
        strikethrough: has(&MarkKind::Strike).then(|| StrikethroughStyle {
            thickness: px(1.),
            color: Some(color),
        }),
    }
}

pub fn code_ranges(shown: &Shown) -> Vec<Range<usize>> {
    merged_faces(shown, |f| {
        matches!(
            f,
            Face::Code | Face::Mark(MarkKind::Code | MarkKind::Verbatim)
        )
    })
}

pub fn inline_code_ranges(shown: &Shown) -> Vec<Range<usize>> {
    merged_faces(shown, |f| {
        matches!(f, Face::Mark(MarkKind::Code | MarkKind::Verbatim))
    })
}

fn merged_faces(shown: &Shown, pick: impl Fn(&Face) -> bool) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = (shown.faces.iter())
        .filter(|(_, f)| pick(f))
        .map(|(r, _)| r.clone())
        .collect();
    ranges.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in ranges {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

pub fn code_at(code: &[Range<usize>], d: usize) -> bool {
    let k = code.partition_point(|r| r.end < d);
    code.get(k).is_some_and(|r| r.start < d && d <= r.end)
}

pub fn pills(shown: &Shown, ctx: PillCtx) -> Vec<Pill> {
    shown
        .pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Widget {
                source,
                shown,
                widget,
            } if !shown.is_empty() && *widget != Widget::Space => {
                let (fg, bg) = colors(widget, ctx.today);
                let chip_sized = is_chip_widget(widget);
                let action = match widget {
                    Widget::Date(stamp) => Some(PillAction::Date(stamp.clone())),
                    Widget::Planning(kind, stamp, _) => {
                        Some(PillAction::Planning(*kind, stamp.clone()))
                    }
                    _ => None,
                };
                let segments = match date_layout(widget, ctx.today) {
                    Some((_, segs)) => segs
                        .into_iter()
                        .map(|s| PillSegment {
                            head: shown.start + s.head.start..shown.start + s.head.end,
                            tail: s.tail.map(|t| shown.start + t.start..shown.start + t.end),
                        })
                        .collect(),
                    None => vec![PillSegment {
                        head: shown.clone(),
                        tail: None,
                    }],
                };
                Some(Pill {
                    range: shown.clone(),
                    source: source.clone(),
                    fg,
                    bg,
                    segments,
                    chip_sized,
                    pad: px(0.),
                    action,
                })
            }
            Piece::Hidden { source, shown } if ctx.code_block && !shown.is_empty() => Some(Pill {
                range: shown.clone(),
                source: source.clone(),
                fg: style::muted(),
                bg: style::chip(),
                segments: vec![PillSegment {
                    head: shown.clone(),
                    tail: None,
                }],
                chip_sized: true,
                pad: px(6.),
                action: None,
            }),
            _ => None,
        })
        .collect()
}
