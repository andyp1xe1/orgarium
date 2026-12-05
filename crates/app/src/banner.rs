//! The banner at the top of the launch screen: SVG layers on one viewBox, each filled with a colour the theme
//! gives its role, so the banner suits a light or a dark ground as text and chips do. Another banner, such as
//! one a user names later, is another list of layers.
use gpui::{Hsla, IntoElement, ParentElement, Styled, div, px, svg};
use note_page::style;
use std::sync::Arc;

/// The woven O of the logo, and the letters that continue it, from `assets/logo/draw.py`.
const WIRES: &[u8] = include_bytes!("../../../assets/logo/banner-wires.svg");
const LETTERS: &[u8] = include_bytes!("../../../assets/logo/banner-letters.svg");
/// The woven O and r at icon weight, for the header's way to the dashboard: the ring and the r, which never overlap.
pub const MARK_WIRES: &[u8] = include_bytes!("../../../assets/logo/mark-wires.svg");
pub const MARK_LETTER: &[u8] = include_bytes!("../../../assets/logo/mark-letter.svg");

/// What a layer is filled with: a role, which the theme gives a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// The accent, as links and the main button.
    Accent,
    /// The text's ink.
    Text,
}

impl Ink {
    pub fn color(self) -> Hsla {
        match self {
            Ink::Accent => style::accent(),
            Ink::Text => style::ink(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Banner {
    /// The width over the height of the viewBox every layer shares.
    ratio: f32,
    /// Each layer's SVG, drawn by its shape alone, and its fill. Layers stack in order.
    layers: Vec<(Arc<[u8]>, Ink)>,
}

impl Banner {
    /// Orgarium's own: the logo's woven O and r begin the name, in the accent and the ink.
    pub fn orgarium() -> Self {
        Self::from_layers(vec![
            (WIRES.into(), Ink::Accent),
            (LETTERS.into(), Ink::Text),
        ])
        .expect("the built-in banner has a viewBox")
    }

    /// A banner of `layers`, shaped by the first layer's viewBox; none without one.
    pub fn from_layers(layers: Vec<(Arc<[u8]>, Ink)>) -> Option<Self> {
        let (w, h) = view_box(layers.first()?.0.as_ref())?;
        Some(Banner {
            ratio: w / h,
            layers,
        })
    }

    /// The banner as wide as its parent allows, up to `max_width` px, keeping its shape.
    pub fn draw(&self, max_width: f32) -> impl IntoElement {
        let layer = |(bytes, ink): &(Arc<[u8]>, Ink)| {
            let shape = svg().data(bytes).absolute().top_0().left_0().size_full();
            shape.text_color(ink.color())
        };
        div()
            .relative()
            .w_full()
            .max_w(px(max_width))
            .aspect_ratio(self.ratio)
            .children(self.layers.iter().map(layer))
    }
}

/// The width and height of the `viewBox` on an SVG's root.
fn view_box(svg: &[u8]) -> Option<(f32, f32)> {
    let text = std::str::from_utf8(svg).ok()?;
    let start = text.find("viewBox=\"")? + "viewBox=\"".len();
    let numbers: Vec<f32> = text[start..]
        .split('"')
        .next()?
        .split([' ', ','])
        .filter(|n| !n.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    match numbers[..] {
        [_, _, w, h] if w > 0. && h > 0. => Some((w, h)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_banner_is_wires_in_the_accent_over_letters_in_the_ink() {
        let banner = Banner::orgarium();
        let inks: Vec<Ink> = banner.layers.iter().map(|(_, ink)| *ink).collect();
        assert_eq!(inks, [Ink::Accent, Ink::Text]);
        assert!(banner.ratio > 2., "a banner is wide: {}", banner.ratio);
    }

    #[test]
    fn every_layer_shares_the_first_layers_view_box() {
        assert_eq!(view_box(WIRES), view_box(LETTERS));
    }

    #[test]
    fn a_view_box_reads_with_spaces_or_commas_and_a_bad_one_is_none() {
        let svg = |b: &str| format!("<svg viewBox=\"{b}\" width=\"9\">").into_bytes();
        assert_eq!(view_box(&svg("58 75 1546 478")), Some((1546., 478.)));
        assert_eq!(view_box(&svg("0,0,20,10")), Some((20., 10.)));
        assert_eq!(view_box(&svg("0 0 0 10")), None);
        assert_eq!(view_box(&svg("0 0 ten 10")), None);
        assert_eq!(view_box(b"<svg width=\"9\">"), None);
        assert!(Banner::from_layers(vec![(Arc::from(&b"<svg/>"[..]), Ink::Text)]).is_none());
    }
}
