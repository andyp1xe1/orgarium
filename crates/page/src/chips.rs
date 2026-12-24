use crate::style;
use gpui::{
    Bounds, Corners, FontWeight, Hsla, Pixels, ShapedLine, SharedString, TextRun, Window, fill,
    hsla, point, px, size,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChipKind {
    Todo,
    Priority,
    Tags(usize),
    Key,
}

pub struct Chip {
    pub kind: ChipKind,
    pub label: ShapedLine,
    marked: ShapedLine,
    pub bounds: Bounds<Pixels>,
    pub fg: Hsla,
    pub bg: Hsla,
    pub source: Option<std::ops::Range<usize>>,
}

use ui_kit::chip::PAD;
pub use ui_kit::chip::{GAP, HEIGHT, LABEL, RADIUS};

impl Chip {
    pub fn new(
        window: &Window,
        text: impl Into<SharedString>,
        kind: ChipKind,
        (fg, bg): (Hsla, Hsla),
    ) -> Self {
        let text = text.into();
        let label = shape(window, text.clone(), fg, FontWeight::MEDIUM);
        let marked = shape(window, text, selected_fg(fg), FontWeight::MEDIUM);
        let w = label.width + px(PAD * 2.);
        Self {
            kind,
            label,
            marked,
            bounds: Bounds::new(point(px(0.), px(0.)), size(w, px(HEIGHT))),
            fg,
            bg,
            source: None,
        }
    }

    pub fn fitting(
        window: &Window,
        text: &str,
        kind: ChipKind,
        colors: (Hsla, Hsla),
        most: Pixels,
    ) -> Self {
        let chip = Self::new(window, text.to_owned(), kind.clone(), colors);
        if chip.width() <= most {
            return chip;
        }
        let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let cut = |n: usize| {
            let t = format!("{}\u{2026}", &text[..ends[n]]);
            Self::new(window, t, kind.clone(), colors)
        };
        let (mut lo, mut hi) = (0, ends.len() - 1);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if cut(mid).width() <= most {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        cut(lo)
    }

    pub fn of(mut self, source: std::ops::Range<usize>) -> Self {
        self.source = Some(source);
        self
    }

    pub fn selected(&self, sel: &std::ops::Range<usize>, base: usize) -> bool {
        self.source
            .as_ref()
            .is_some_and(|s| sel.start < base + s.end && base + s.start < sel.end)
    }

    pub fn colors(&self, selected: bool) -> (Hsla, Hsla) {
        match selected && self.boxed() {
            true => (selected_fg(self.fg), selected_bg(self.bg)),
            false => (self.fg, self.bg),
        }
    }

    pub fn boxed(&self) -> bool {
        self.bg.a > 0.
    }

    pub fn paint(
        &self,
        bounds: Bounds<Pixels>,
        selected: bool,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> (Hsla, Hsla) {
        use gpui::TextAlign;
        let (fg, bg) = self.colors(selected);
        paint_pill(bounds, bg, window);
        let h = bounds.size.height;
        let text = bounds.origin + point(px(PAD), px(0.));
        let marked = selected && self.boxed();
        let label = if marked { &self.marked } else { &self.label };
        let _ = label.paint(text, h, TextAlign::Left, None, window, cx);
        (fg, bg)
    }

    pub fn tall(mut self, h: Pixels) -> Self {
        self.bounds.size.height = h;
        self
    }

    pub fn at(mut self, x: Pixels, y: Pixels) -> Self {
        self.bounds.origin = point(x, y);
        self
    }

    pub fn width(&self) -> Pixels {
        self.bounds.size.width
    }
}

pub(crate) fn paint_pill(bounds: Bounds<Pixels>, bg: Hsla, window: &mut Window) {
    if bg.a > 0. {
        window.paint_quad(fill(bounds, bg).corner_radii(px(RADIUS)));
    }
}

pub(crate) fn paint_split_pill(
    head: Bounds<Pixels>,
    tail: Bounds<Pixels>,
    (fg, bg): (Hsla, Hsla),
    window: &mut Window,
) {
    let r = px(RADIUS);
    let left = Corners {
        top_left: r,
        top_right: px(0.),
        bottom_right: px(0.),
        bottom_left: r,
    };
    let right = Corners {
        top_left: px(0.),
        top_right: r,
        bottom_right: r,
        bottom_left: px(0.),
    };
    let (hc, tc) = if head.left() <= tail.left() {
        (left, right)
    } else {
        (right, left)
    };
    window.paint_quad(fill(head, bg).corner_radii(hc));
    window.paint_quad(fill(tail, fg).corner_radii(tc));
}

fn shape(window: &Window, text: SharedString, color: Hsla, weight: FontWeight) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: style::face(style::SANS, weight, false),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text, px(LABEL), &[run], None)
}

pub fn selected_fg(fg: Hsla) -> Hsla {
    hsla(fg.h, fg.s, fg.l.min(0.25), fg.a)
}

pub fn selected_bg(bg: Hsla) -> Hsla {
    let (f, b) = (gpui::Rgba::from(style::selection()), gpui::Rgba::from(bg));
    let mix = |x: f32, y: f32| x * f.a + y * (1. - f.a);
    gpui::Rgba {
        r: mix(f.r, b.r),
        g: mix(f.g, b.g),
        b: mix(f.b, b.b),
        a: 1.,
    }
    .into()
}

pub fn tint(hue: f32) -> (Hsla, Hsla) {
    crate::theme::current().tone.of(hue)
}

pub fn setting() -> (Hsla, Hsla) {
    (style::muted(), gpui::transparent_black())
}

pub fn text_pad() -> f32 {
    PAD
}

pub fn neutral() -> (Hsla, Hsla) {
    (style::muted(), style::chip())
}

pub fn todo(keyword: &str, done: bool) -> (Hsla, Hsla) {
    let t = crate::theme::current();
    match (done, keyword) {
        (true, "DONE") => tint(t.done),
        (true, _) => neutral(),
        (false, "TODO") => tint(t.todo),
        (false, _) => tint(t.open),
    }
}

pub fn priority(p: org_model::Priority) -> (Hsla, Hsla) {
    let [a, b, c] = crate::theme::current().priority;
    match p.0 {
        b'A' | 1 => tint(a),
        b'B' | 2 => tint(b),
        b'C' | 3 => tint(c),
        _ => neutral(),
    }
}

pub fn overdue() -> (Hsla, Hsla) {
    tint(crate::theme::current().overdue)
}

pub fn due_today() -> (Hsla, Hsla) {
    tint(crate::theme::current().today)
}

pub fn chosen() -> (Hsla, Hsla) {
    crate::theme::current().chosen
}

pub fn date() -> (Hsla, Hsla) {
    (style::accent(), style::chip())
}
