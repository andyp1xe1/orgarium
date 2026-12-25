use crate::theme;
use gpui::{Font, FontStyle, FontWeight, Hsla, Pixels, font, px};
use org_text::Look;
use std::sync::LazyLock;
use ttf_parser::name_id;

pub const SERIF: &str = "ETbb";
pub const MONO: &str = "IBM Plex Mono";
pub const SANS: &str = "Noto Sans";

pub fn ink() -> Hsla {
    theme::current().ink
}
pub fn muted() -> Hsla {
    theme::current().muted
}
pub fn faint() -> Hsla {
    theme::current().faint
}
pub fn edge() -> Hsla {
    theme::current().edge
}
pub fn ring() -> Hsla {
    accent().opacity(0.8)
}
pub fn paper() -> Hsla {
    theme::current().paper
}
pub fn accent() -> Hsla {
    theme::current().accent
}
pub fn warn() -> Hsla {
    theme::current().warn
}
pub fn error() -> Hsla {
    theme::current().error
}
pub fn hover() -> Hsla {
    ui_kit::look::hover(&palette())
}
pub fn quote_bg() -> Hsla {
    theme::current().quote_bg
}

pub fn quote_fill(shade: usize) -> Hsla {
    theme::quote_fill(quote_bg(), paper(), shade)
}
pub fn chip() -> Hsla {
    theme::current().chip
}
pub fn code_bg() -> Hsla {
    theme::current().code_bg
}

pub fn palette() -> ui_kit::Palette {
    ui_kit::Palette {
        ink: ink(),
        muted: muted(),
        faint: faint(),
        accent: accent(),
        paper: paper(),
        edge: edge(),
        ring: ring(),
        warn: warn(),
        on_accent: paper(),
        hover: chip(),
        range: accent().opacity(0.12),
        chosen: crate::chips::chosen(),
        font: SANS,
    }
}

pub fn selection() -> Hsla {
    theme::current().selection
}

pub fn selection_over(fill: Hsla) -> Hsla {
    let base = selection();
    let reads = |a: f32| {
        let on = ui_kit::solid(base.opacity(a / base.a), fill);
        [muted(), accent(), ink()]
            .iter()
            .all(|t| ui_kit::look::contrast(*t, on) >= 4.5)
    };
    let steps = (0..=22).map(|n| base.a - n as f32 * 0.01);
    let a = steps.clone().find(|a| reads(*a)).unwrap_or(0.);
    base.opacity(a / base.a)
}

#[derive(Clone, Debug)]
pub struct BlockStyle {
    pub size: Pixels,
    pub line_height: Pixels,
    pub weight: FontWeight,
    pub family: &'static str,
    pub color: Hsla,
    pub above: Pixels,
    pub indent: Pixels,
}

pub const BODY: f32 = 17.;
pub const QUOTE_MIN: f32 = 160.;
pub const QUOTE_RIGHT: f32 = 8.;
pub const SETTING_KEYS: f32 = 104.;
pub const SETTING_ROW: f32 = 28.;

pub fn block_style(look: Look) -> BlockStyle {
    let body = BlockStyle {
        size: px(BODY),
        line_height: px(BODY * 1.6),
        weight: FontWeight::NORMAL,
        family: SERIF,
        color: ink(),
        above: px(0.),
        indent: px(0.),
    };
    match look {
        Look::Heading(level) => heading(level),
        Look::Title => BlockStyle {
            size: px(32.),
            line_height: px(40.),
            weight: FontWeight::BOLD,
            ..body
        },
        Look::Item => body,
        Look::Paragraph => BlockStyle {
            above: px(2.),
            ..body
        },
        Look::Footnote => BlockStyle {
            size: px(14.),
            line_height: px(14. * 1.6),
            indent: px(26.),
            color: muted(),
            ..body
        },
        Look::Setting => BlockStyle {
            size: px(14.),
            line_height: px(SETTING_ROW),
            family: SANS,
            indent: px(SETTING_KEYS),
            ..body
        },
        Look::Planning | Look::Properties => BlockStyle {
            size: px(crate::chips::LABEL),
            line_height: px(26.),
            family: SANS,
            color: muted(),
            ..body
        },
        Look::Code => BlockStyle {
            size: code_size(SERIF, px(BODY)),
            line_height: px(22.),
            family: MONO,
            above: px(14.),
            indent: px(12.),
            ..body
        },
        Look::QuoteOpen | Look::QuoteClose => BlockStyle {
            size: px(12.),
            line_height: px(16.),
            family: MONO,
            color: muted(),
            above: px(if look == Look::QuoteOpen { 10. } else { 0. }),
            ..body
        },
        Look::Literal => BlockStyle {
            size: px(13.5),
            line_height: px(13.5 * 1.5),
            family: MONO,
            color: muted(),
            above: px(4.),
            ..body
        },
    }
}

pub fn heading(level: usize) -> BlockStyle {
    let (size, above) = match level {
        1 => (29., 30.),
        2 => (23., 24.),
        3 => (20., 18.),
        _ => (BODY, 14.),
    };
    BlockStyle {
        size: px(size),
        line_height: px(size * 1.3),
        weight: if level <= 2 {
            FontWeight::BOLD
        } else {
            FontWeight::SEMIBOLD
        },
        family: SERIF,
        color: ink(),
        above: px(above),
        indent: px(0.),
    }
}

pub fn x_height(family: &str) -> f32 {
    match family {
        SERIF => 0.433,
        MONO => 0.516,
        _ => 0.536,
    }
}

pub fn code_size(family: &str, size: Pixels) -> Pixels {
    let exact = f32::from(size) * x_height(family) / x_height(MONO);
    px((exact * 4.).round() / 4.)
}

pub const BUNDLED: &[(&str, &[u16], bool)] = &[
    (SERIF, &[400, 700], true),
    (MONO, &[400, 700], true),
    (SANS, &[400, 500, 600, 700], false),
];

pub fn face(family: &'static str, weight: FontWeight, italic: bool) -> Font {
    let (weights, italics) = BUNDLED
        .iter()
        .find(|(f, _, _)| *f == family)
        .map_or((&[400u16][..], false), |(_, w, i)| (*w, *i));
    let want = weight.0;
    let near = weights.iter().copied().min_by(|a, b| {
        let (da, db) = ((f32::from(*a) - want).abs(), (f32::from(*b) - want).abs());
        da.total_cmp(&db).then(b.cmp(a))
    });
    Font {
        weight: FontWeight(f32::from(near.unwrap_or(400))),
        style: if italic && italics {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
        ..font(family)
    }
}

static SERIF_FACES: LazyLock<Vec<(Font, ttf_parser::Face<'static>)>> = LazyLock::new(|| {
    let files = crate::FONTS.into_iter();
    files
        .filter_map(|b| ttf_parser::Face::parse(b, 0).ok())
        .filter(|f| {
            let mut names = f.names().into_iter();
            names.any(|n| n.name_id == name_id::FAMILY && n.to_string().as_deref() == Some(SERIF))
        })
        .map(|f| {
            let weight = FontWeight(f32::from(f.weight().to_number()));
            (face(SERIF, weight, f.is_italic()), f)
        })
        .collect()
});

pub(crate) fn serif_face_with(c: char, own: &Font) -> &Font {
    let regular = FontWeight::NORMAL;
    let upright = FontStyle::Normal;
    let choices = [
        (own.weight, own.style),
        (regular, own.style),
        (own.weight, upright),
        (regular, upright),
    ];
    let shipped = choices.iter().find_map(|&choice| {
        let mut faces = SERIF_FACES.iter();
        faces.find(|(f, file)| (f.weight, f.style) == choice && file.glyph_index(c).is_some())
    });
    shipped.map_or(own, |(f, _)| f)
}

pub(crate) fn card() -> gpui::Div {
    use gpui::Styled;
    ui_kit::raised(gpui::div(), &palette())
        .font_family(SANS)
        .text_size(gpui::px(13.))
        .text_color(ink())
}
