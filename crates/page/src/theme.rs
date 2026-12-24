use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, Pixels, Window, hsla, rgb,
};
use std::cell::Cell;

const READS: f32 = 4.5;
const PULL: f32 = 0.5;
const MOST: f32 = 15. / 360.;
const NESTED_SELECTION: f32 = 0.15;

const TODO: f32 = 0.02;
const OPEN: f32 = 0.11;
const DONE: f32 = 0.36;
const PRIORITY: [f32; 3] = [0.0, 0.08, 0.14];
const OVERDUE: f32 = 0.0;
const TODAY: f32 = 0.09;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub text: (f32, f32),
    pub fill: (f32, f32),
}

impl Tone {
    pub fn of(self, hue: f32) -> (Hsla, Hsla) {
        let (ts, tl) = self.text;
        let (fs, fl) = self.fill;
        let fill = hsla(hue, fs, fl, 1.);
        (text_in(hue, ts, tl, fill), fill)
    }
}

const LIGHT: Tone = Tone {
    text: (0.55, 0.3),
    fill: (0.6, 0.93),
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub hue: f32,
    pub ink: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub edge: Hsla,
    pub paper: Hsla,
    pub accent: Hsla,
    pub chip: Hsla,
    pub code_bg: Hsla,
    pub quote_bg: Hsla,
    pub selection: Hsla,
    pub chosen: (Hsla, Hsla),
    pub tone: Tone,
    pub todo: f32,
    pub open: f32,
    pub done: f32,
    pub priority: [f32; 3],
    pub overdue: f32,
    pub today: f32,
    pub warn: Hsla,
    pub error: Hsla,
}

impl Theme {
    pub fn warm() -> Self {
        Theme {
            hue: 0.045,
            ink: rgb(0x1d1c1a).into(),
            muted: rgb(0x696662).into(),
            faint: rgb(0xc9c5bd).into(),
            edge: rgb(0xe3dfd7).into(),
            paper: rgb(0xfdfcfa).into(),
            accent: rgb(0x9b4a2c).into(),
            chip: rgb(0xefece6).into(),
            code_bg: rgb(0xf3f0ea).into(),
            quote_bg: hsla(0.09, 0.5, 0.45, 0.075),
            selection: hsla(0.08, 0.7, 0.55, 0.22),
            chosen: LIGHT.of(0.045),
            tone: LIGHT,
            todo: TODO,
            open: OPEN,
            done: DONE,
            priority: PRIORITY,
            overdue: OVERDUE,
            today: TODAY,
            warn: rgb(0x8a590f).into(),
            error: rgb(0xb3261e).into(),
        }
    }

    pub fn of_hue(hue: f32) -> Self {
        let tone = |s: f32, l: f32| hsla(hue, s, l, 1.);
        let by = turn(TODO, hue);
        let turned = |meaning: f32| (meaning + by).rem_euclid(1.);
        let (paper, chip) = (tone(0.8, 0.978), tone(0.4, 0.925));
        let quote_bg = hsla(hue, 0.5, 0.45, 0.075);
        let selection = hsla(hue, 0.7, 0.55, 0.22);
        let nested = quote_fill(quote_bg, paper, 1);
        let seen = selection.opacity(NESTED_SELECTION / selection.a);
        let selected = ui_kit::solid(seen, nested);
        let reads = |s: f32, from: f32| {
            let steps = (0..40).map(|n| from - n as f32 * 0.01);
            let ok = |l: &f32| {
                [paper, chip, selected]
                    .iter()
                    .all(|bg| contrast(tone(s, *l), *bg) >= READS)
            };
            tone(s, steps.clone().find(ok).unwrap_or(0.2))
        };
        Theme {
            hue,
            ink: tone(0.1, 0.11),
            muted: reads(0.06, 0.42),
            faint: tone(0.12, 0.76),
            edge: tone(0.25, 0.87),
            paper,
            accent: reads(0.55, 0.4),
            chip,
            code_bg: tone(0.35, 0.945),
            quote_bg,
            selection,
            chosen: LIGHT.of(hue),
            tone: LIGHT,
            todo: turned(TODO),
            open: turned(OPEN),
            done: turned(DONE),
            priority: PRIORITY.map(turned),
            overdue: turned(OVERDUE),
            today: turned(TODAY),
            warn: text_in(turned(OPEN), 0.8, 0.32, paper),
            error: text_in(turned(OVERDUE), 0.7, 0.42, paper),
        }
    }
}

impl Theme {
    pub fn tab(&self) -> (Hsla, Hsla) {
        self.tone.of(self.hue)
    }
}

pub const HUES: [(&str, f32); 12] = [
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

pub fn names() -> Vec<&'static str> {
    std::iter::once("warm")
        .chain(HUES.iter().map(|(name, _)| *name))
        .collect()
}

pub fn named(name: &str) -> Option<Theme> {
    if name.eq_ignore_ascii_case("warm") {
        return Some(Theme::warm());
    }
    let (_, hue) = HUES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?;
    Some(Theme::of_hue(*hue))
}

/// A fixed hash, so a repository takes the same theme wherever it is cloned.
pub fn for_folder(folder: &str) -> Theme {
    Theme::of_hue(HUES[(fnv1a(folder) % 12) as usize].1)
}

pub fn fnv1a(text: &str) -> u32 {
    text.bytes()
        .fold(0x811c_9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

thread_local! {
    static CURRENT: Cell<Theme> = Cell::new(Theme::warm());
}

pub fn set(theme: Theme) {
    CURRENT.with(|c| c.set(theme));
}

pub fn current() -> Theme {
    CURRENT.with(Cell::get)
}

pub fn turn(hue: f32, to: f32) -> f32 {
    let mut d = to - hue;
    if d > 0.5 {
        d -= 1.;
    } else if d < -0.5 {
        d += 1.;
    }
    (d * PULL).clamp(-MOST, MOST)
}

pub(crate) fn quote_fill(tint: Hsla, paper: Hsla, shade: usize) -> Hsla {
    let first = ui_kit::solid(tint, paper);
    match shade {
        0 => first,
        _ => ui_kit::solid(tint, first),
    }
}

fn text_in(hue: f32, s: f32, from: f32, ground: Hsla) -> Hsla {
    let steps = (0..40).map(|n| from - n as f32 * 0.01);
    let l = steps
        .clone()
        .find(|l| contrast(hsla(hue, s, *l, 1.), ground) >= READS)
        .unwrap_or(0.2);
    hsla(hue, s, l, 1.)
}

fn contrast(a: Hsla, b: Hsla) -> f32 {
    ui_kit::look::contrast(a, b)
}

pub fn with<R>(theme: Theme, f: impl FnOnce() -> R) -> R {
    let was = current();
    set(theme);
    let out = f();
    set(was);
    out
}

/// Lays out and paints `child` in `theme`, as views inside it render only then.
pub fn within(theme: Theme, child: impl IntoElement) -> Within {
    Within {
        theme,
        child: child.into_any_element(),
    }
}

pub struct Within {
    theme: Theme,
    child: AnyElement,
}

impl IntoElement for Within {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Within {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = &mut self.child;
        (with(self.theme, || child.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        with(self.theme, || child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let child = &mut self.child;
        with(self.theme, || child.paint(window, cx));
    }
}
