use gpui::{Pixels, ShapedLine, px};
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct Cluster {
    pub range: Range<usize>,
    pub x: Pixels,
    pub w: Pixels,
    pub rtl: bool,
}

impl Cluster {
    fn before(&self) -> Pixels {
        if self.rtl { self.x + self.w } else { self.x }
    }

    fn after(&self) -> Pixels {
        if self.rtl { self.x } else { self.x + self.w }
    }
}

pub struct Segment {
    pub range: Range<usize>,
    pub x: Pixels,
    pub drop: Pixels,
    pub shaped: ShapedLine,
    #[cfg_attr(not(feature = "probes"), expect(dead_code))]
    pub inks: Inks,
}

#[cfg(feature = "probes")]
pub type Inks = Vec<(usize, gpui::Hsla)>;
#[cfg(not(feature = "probes"))]
pub type Inks = ();

#[cfg(feature = "probes")]
pub fn inks_of(runs: &[gpui::TextRun]) -> Inks {
    runs.iter().map(|r| (r.len, r.color)).collect()
}

#[cfg(not(feature = "probes"))]
pub fn inks_of(_: &[gpui::TextRun]) -> Inks {}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub range: Range<usize>,
    pub underline: Option<gpui::UnderlineStyle>,
    pub strike: Option<gpui::StrikethroughStyle>,
}

pub struct RowText {
    pub range: Range<usize>,
    pub body: usize,
    pub ink: usize,
    pub segments: Vec<Segment>,
    pub clusters: Vec<Cluster>,
    pub strokes: Vec<Stroke>,
    pub metrics: (Pixels, Pixels),
    pub start_x: Pixels,
}

impl RowText {
    pub fn stroke_spans(&self, stroke: &Stroke) -> Vec<(Pixels, Pixels)> {
        let inside = |c: &&Cluster| {
            c.w > px(0.) && stroke.range.start <= c.range.start && c.range.end <= stroke.range.end
        };
        let mut spans: Vec<(Pixels, Pixels)> = self
            .clusters
            .iter()
            .filter(inside)
            .map(|c| (c.x, c.x + c.w))
            .collect();
        spans.sort_by(|a, b| super::measure::cmp(a.0, b.0));
        let mut out: Vec<(Pixels, Pixels)> = Vec::new();
        for (a, b) in spans {
            match out.last_mut() {
                Some(last) if a <= last.1 + px(0.5) => last.1 = last.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }

    pub fn baseline(&self, line_height: Pixels) -> Pixels {
        let (ascent, descent) = self.metrics;
        (line_height - ascent - descent) / 2. + ascent
    }

    pub fn stroke_y(&self, line_height: Pixels, underline: bool) -> Pixels {
        let (ascent, descent) = self.metrics;
        let top = (line_height - ascent - descent) / 2.;
        if underline {
            top + ascent + descent * 0.618
        } else {
            (ascent * 0.5 + top + ascent) * 0.5
        }
    }

    fn caret_x(&self, i: usize) -> Pixels {
        let i = i.min(self.ink);
        let k = self.clusters.partition_point(|c| c.range.start < i);
        match (
            self.clusters.get(k),
            k.checked_sub(1).map(|p| &self.clusters[p]),
        ) {
            (Some(c), _) if c.range.start == i => c.before(),
            _ if i == self.body => self.start_x,
            (_, Some(p)) => p.after(),
            (Some(c), None) => c.before(),
            (None, None) => self.start_x,
        }
    }

    fn under(&self, x: Pixels) -> Option<&Cluster> {
        let c = self.clusters.iter().filter(|c| c.w > px(0.));
        c.into_iter().find(|c| c.x <= x && x < c.x + c.w)
    }

    fn nearest(&self, x: Pixels) -> usize {
        if let Some(c) = self.under(x) {
            let left = x < c.x + c.w / 2.;
            return if left == c.rtl {
                c.range.end
            } else {
                c.range.start
            };
        }
        let drawn = || self.clusters.iter().filter(|c| c.w > px(0.));
        let leftmost = drawn().min_by(|a, b| super::measure::cmp(a.x, b.x));
        let edge = match leftmost {
            Some(c) if x < c.x => Some((c, true)),
            _ => drawn()
                .max_by(|a, b| super::measure::cmp(a.x + a.w, b.x + b.w))
                .map(|c| (c, false)),
        };
        match edge {
            Some((c, true)) if !c.rtl => self.range.start,
            Some((c, false)) if !c.rtl => self.range.end,
            Some((c, left)) if left == c.rtl => c.range.end,
            Some((c, _)) => c.range.start,
            None => self.range.start,
        }
    }
}

pub struct Line {
    pub start: usize,
    pub len: usize,
    pub top: Pixels,
    pub rows: std::sync::Arc<Vec<RowText>>,
    pub key: u64,
}

impl Line {
    pub fn row_of(&self, i: usize, end: bool) -> usize {
        let last = self.rows.len() - 1;
        let n = self.rows.partition_point(|r| r.range.end <= i).min(last);
        if end && n > 0 && self.rows[n].range.start == i {
            n - 1
        } else {
            n
        }
    }

    pub fn x(&self, r: usize, i: usize) -> Pixels {
        let row = &self.rows[r];
        row.caret_x(i.clamp(row.range.start, row.range.end))
    }

    pub fn drawn_right(&self, r: usize) -> Pixels {
        let clusters = self.rows[r].clusters.iter();
        clusters.map(|c| c.x + c.w).fold(px(0.), Pixels::max)
    }

    pub fn closest(&self, r: usize, x: Pixels) -> usize {
        let row = &self.rows[r];
        row.nearest(x)
    }

    pub fn grapheme_near(&self, r: usize, x: Pixels) -> Option<Range<usize>> {
        let row = &self.rows[r];
        let distance = |c: &&Cluster| {
            let d = if x < c.x { c.x - x } else { x - (c.x + c.w) };
            d.max(px(0.))
        };
        let drawn = row.clusters.iter().filter(|c| c.w > px(0.));
        let near = drawn.min_by(|a, b| super::measure::cmp(distance(a), distance(b)));
        near.map(|c| c.range.clone())
    }

    pub fn grapheme_at(&self, r: usize, x: Pixels) -> Option<Range<usize>> {
        self.rows[r].under(x).map(|c| c.range.clone())
    }

    pub fn spans(&self, r: usize, a: usize, b: usize) -> Vec<(Pixels, Pixels)> {
        let row = &self.rows[r];
        let mut parts: Vec<(Pixels, Pixels)> = row
            .clusters
            .iter()
            .filter(|c| a <= c.range.start && c.range.end <= b && c.w > px(0.))
            .map(|c| (c.x, c.x + c.w))
            .collect();
        parts.sort_by(|p, q| super::measure::cmp(p.0, q.0));
        let mut out: Vec<(Pixels, Pixels)> = Vec::new();
        for (l, rt) in parts {
            match out.last_mut() {
                Some(last) if l <= last.1 + px(0.5) => last.1 = last.1.max(rt),
                _ => out.push((l, rt)),
            }
        }
        out
    }

    pub fn wraps_after(&self, r: usize) -> bool {
        r + 1 < self.rows.len()
    }
}
