//! Outlines with smooth corners: a polygon whose corners each round off along a cubic curve that eases in, as a
//! squircle's do, rather than meeting its sides at a circle's sudden bend. A corner that turns inward rounds the
//! same way, so a tab can run into the sheet it belongs to with soft feet.
use gpui::{Path, PathBuilder, Pixels, Point, point, px};

/// How far before a corner its curve starts, as a share of the corner's radius, and how near the corner its control
/// points lie, as a share of that distance. Beyond 1 and near 1, the curve eases in as a squircle's does.
const REACH: f32 = 1.35;
const PULL: f32 = 0.72;

/// A corner of an outline: where it is, and how much it rounds off.
#[derive(Clone, Copy, Debug)]
pub struct Corner {
    pub at: Point<Pixels>,
    pub radius: f32,
}

pub fn corner(at: Point<Pixels>, radius: f32) -> Corner {
    Corner { at, radius }
}

/// The closed outline through `corners`, in order, each rounded off by its radius; filled, or stroked `stroke` px
/// wide. A radius is cut down so no two curves overlap along a side.
pub fn smooth(corners: &[Corner], stroke: Option<f32>) -> Option<Path<Pixels>> {
    let n = corners.len();
    if n < 3 {
        return None;
    }
    let ends: Vec<_> = (0..n)
        .map(|i| ends(corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]))
        .collect();
    let mut p = match stroke {
        Some(w) => PathBuilder::stroke(px(w)),
        None => PathBuilder::fill(),
    };
    p.move_to(ends[0].after);
    for i in 1..=n {
        let e = &ends[i % n];
        p.line_to(e.before);
        match e.controls {
            Some((a, b)) => p.cubic_bezier_to(e.after, a, b),
            None => p.line_to(e.after),
        }
    }
    p.close();
    p.build().ok()
}

/// The open line through `corners`, from the first to the last, stroked `stroke` px wide; the corners between round
/// off as [`smooth`]'s do, and the ends are where the line starts and stops.
pub fn smooth_line(corners: &[Corner], stroke: f32) -> Option<Path<Pixels>> {
    let n = corners.len();
    if n < 2 {
        return None;
    }
    let mut p = PathBuilder::stroke(px(stroke));
    p.move_to(corners[0].at);
    for i in 1..n - 1 {
        let e = ends(corners[i - 1], corners[i], corners[i + 1]);
        p.line_to(e.before);
        match e.controls {
            Some((a, b)) => p.cubic_bezier_to(e.after, a, b),
            None => p.line_to(e.after),
        }
    }
    p.line_to(corners[n - 1].at);
    p.build().ok()
}

/// Where a corner's curve starts and ends, and its control points; none for a sharp corner.
struct Ends {
    before: Point<Pixels>,
    after: Point<Pixels>,
    controls: Option<(Point<Pixels>, Point<Pixels>)>,
}

fn ends(prev: Corner, c: Corner, next: Corner) -> Ends {
    let (into, len_in) = unit(prev.at, c.at);
    let (out, len_out) = unit(c.at, next.at);
    // Each side is shared by two corners, so a curve may take at most half of it.
    let reach = (c.radius * REACH).min(len_in / 2.).min(len_out / 2.);
    if reach <= 0.01 {
        return Ends {
            before: c.at,
            after: c.at,
            controls: None,
        };
    }
    let at = |dir: (f32, f32), d: f32| point(c.at.x + px(dir.0 * d), c.at.y + px(dir.1 * d));
    let before = at(into, -reach);
    let after = at(out, reach);
    let near = reach * (1. - PULL);
    Ends {
        before,
        after,
        controls: Some((at(into, -near), at(out, near))),
    }
}

/// The direction from `a` to `b`, and how far.
fn unit(a: Point<Pixels>, b: Point<Pixels>) -> ((f32, f32), f32) {
    let (dx, dy) = (f32::from(b.x - a.x), f32::from(b.y - a.y));
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.001 {
        return ((0., 0.), 0.);
    }
    ((dx / len, dy / len), len)
}
