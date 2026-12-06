//! Chips and shared pill drawing primitives: TODO state, priority, tags, setting keys, and inline/range pills.
use crate::style;
use gpui::{
    Bounds, Corners, FontWeight, Hsla, Pixels, ShapedLine, SharedString, TextRun, Window, fill,
    hsla, point, px, size,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChipKind {
    Todo,
    Priority,
    /// The `n`th tag.
    Tags(usize),
    /// A setting's key: a click puts the caret on it.
    Key,
}

pub struct Chip {
    pub kind: ChipKind,
    pub label: ShapedLine,
    /// The label in the deeper colour it takes on a selected chip.
    marked: ShapedLine,
    /// Relative to the block: x within the text column, y from its top.
    pub bounds: Bounds<Pixels>,
    pub fg: Hsla,
    pub bg: Hsla,
    /// The Org text it stands for, in the note.
    pub source: Option<std::ops::Range<usize>>,
}

use ui_kit::chip::PAD;
/// A chip's measures, which the kit's chips share.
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

    /// A chip no wider than `most`: its text cut at the last letter that fits, with an ellipsis after it.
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

    /// The chip stands for `source` in the note.
    pub fn of(mut self, source: std::ops::Range<usize>) -> Self {
        self.source = Some(source);
        self
    }

    /// Does the selection `sel` take in some of what the chip stands for, in a block that starts at `base`?
    pub fn selected(&self, sel: &std::ops::Range<usize>, base: usize) -> bool {
        self.source
            .as_ref()
            .is_some_and(|s| sel.start < base + s.end && base + s.start < sel.end)
    }

    /// Its text and background colours as drawn, selected or not.
    pub fn colors(&self, selected: bool) -> (Hsla, Hsla) {
        match (selected, self.bg.a > 0.) {
            (true, true) => (selected_fg(self.fg), selected_bg(self.bg)),
            (true, false) => (selected_fg(self.fg), self.bg),
            (false, _) => (self.fg, self.bg),
        }
    }

    /// Paint at `bounds` (in window coordinates), with the selection's tint if `selected`; returns the colours drawn.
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
        let label = if selected { &self.marked } else { &self.label };
        let _ = label.paint(text, h, TextAlign::Left, None, window, cx);
        (fg, bg)
    }

    /// As tall as `h`, its label centred in it.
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

/// A chip's text colour on a selected chip: deep enough to read on the selection's tint.
pub fn selected_fg(fg: Hsla) -> Hsla {
    hsla(fg.h, fg.s, fg.l.min(0.25), fg.a)
}

/// A chip's background with the selection's tint laid over it.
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

fn tint(hue: f32) -> (Hsla, Hsla) {
    (hsla(hue, 0.55, 0.3, 1.), hsla(hue, 0.6, 0.93, 1.))
}

/// The 12 colours a notebook can take, by name, each a hue drawn as a chip is.
pub const NOTEBOOK_COLORS: [(&str, f32); 12] = [
    ("red", 0.0),
    ("orange", 0.07),
    ("amber", 0.11),
    ("yellow", 0.15),
    ("lime", 0.22),
    ("green", 0.36),
    ("teal", 0.47),
    ("cyan", 0.53),
    ("blue", 0.6),
    ("indigo", 0.67),
    ("violet", 0.76),
    ("pink", 0.9),
];

/// A notebook's colour: the one `config.toml` names, else one picked by the folder's name with FNV-1a, a fixed hash,
/// so a repository takes the same colour wherever it is cloned. None if `named` is not one of the 12.
pub fn notebook(named: Option<&str>, folder: &str) -> Option<(Hsla, Hsla)> {
    let hue = match named {
        Some(name) => {
            NOTEBOOK_COLORS
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))?
                .1
        }
        None => NOTEBOOK_COLORS[(fnv1a(folder) % 12) as usize].1,
    };
    Some(tint(hue))
}

/// The 32-bit FNV-1a hash of `text`.
pub fn fnv1a(text: &str) -> u32 {
    text.bytes()
        .fold(0x811c_9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

/// A setting's key: muted text, no box.
pub fn setting() -> (Hsla, Hsla) {
    (style::muted(), gpui::transparent_black())
}

/// The space before a chip's text; a label without a box lines up with the text column by shifting left by it.
pub fn text_pad() -> f32 {
    PAD
}

pub fn neutral() -> (Hsla, Hsla) {
    (style::muted(), style::chip())
}

/// Open states are warm, done states green or grey.
pub fn todo(keyword: &str, done: bool) -> (Hsla, Hsla) {
    match (done, keyword) {
        (true, "DONE") => tint(0.36),
        (true, _) => neutral(),
        (false, "TODO") => tint(0.02),
        (false, _) => tint(0.11),
    }
}

pub fn priority(p: org_model::Priority) -> (Hsla, Hsla) {
    match p.0 {
        b'A' | 1 => tint(0.0),
        b'B' | 2 => tint(0.08),
        b'C' | 3 => tint(0.14),
        _ => neutral(),
    }
}

pub fn overdue() -> (Hsla, Hsla) {
    tint(0.0)
}

pub fn due_today() -> (Hsla, Hsla) {
    tint(0.09)
}

/// A chosen option in a control: the accent's hue, as a pastel.
pub fn chosen() -> (Hsla, Hsla) {
    tint(0.045)
}

pub fn date() -> (Hsla, Hsla) {
    (style::accent(), style::chip())
}
