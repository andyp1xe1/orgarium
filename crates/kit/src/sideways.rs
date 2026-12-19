//! GPUI lays text out only across, so turned text is drawn from the font's outlines as an SVG path.
use gpui::{AnyElement, Hsla, IntoElement, Styled, px, svg};
use std::fmt::Write;
use ttf_parser::{Face, OutlineBuilder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Down,
    Up,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Turned {
    pub svg: Vec<u8>,
    pub width: f32,
    pub height: f32,
}

pub fn turn(font: &[u8], text: &str, size: f32, room: f32, reading: Reading) -> Option<Turned> {
    let face = Face::parse(font, 0).ok()?;
    let scale = size / face.units_per_em() as f32;
    let advance = |c: char| {
        let glyph = face.glyph_index(c)?;
        Some((glyph, face.glyph_hor_advance(glyph)? as f32 * scale))
    };
    let glyphs = cut(
        text.chars().filter_map(advance).collect(),
        advance('…')?,
        room,
    );
    if glyphs.is_empty() {
        return None;
    }
    let (ascent, descent) = (face.ascender() as f32, face.descender() as f32);
    let width = (ascent - descent) * scale;
    let mut path = Turn {
        out: String::new(),
        scale,
        ascent,
        descent,
        pen: 0.,
        length: length(&glyphs),
        reading,
    };
    for (glyph, step) in &glyphs {
        face.outline_glyph(*glyph, &mut path);
        path.pen += step;
    }
    let height = path.pen;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}"><path fill="#000" d="{}"/></svg>"##,
        path.out
    );
    Some(Turned {
        svg: svg.into_bytes(),
        width,
        height,
    })
}

pub fn cut<T: Copy>(mut glyphs: Vec<(T, f32)>, ellipsis: (T, f32), room: f32) -> Vec<(T, f32)> {
    if length(&glyphs) <= room {
        return glyphs;
    }
    let budget = room - ellipsis.1;
    let ahead = budget * (2. / 3.);
    let front = fitting(glyphs.iter(), ahead);
    let back = fitting(glyphs.iter().rev(), budget - ahead);
    let end = glyphs.len() - back;
    glyphs.splice(front..end, [ellipsis]);
    glyphs
}

fn fitting<'a, T: 'a>(glyphs: impl Iterator<Item = &'a (T, f32)>, room: f32) -> usize {
    let mut used = 0f32;
    glyphs
        .take_while(|(_, a)| {
            used += *a;
            used <= room
        })
        .count()
}

fn length<T>(glyphs: &[(T, f32)]) -> f32 {
    glyphs.iter().map(|(_, a)| a).sum()
}

pub fn sideways(
    font: &[u8],
    text: &str,
    size: f32,
    room: f32,
    reading: Reading,
    color: Hsla,
) -> Option<AnyElement> {
    let t = turn(font, text, size, room, reading)?;
    Some(
        svg()
            .data(&t.svg)
            .w(px(t.width))
            .h(px(t.height))
            .flex_none()
            .text_color(color)
            .into_any_element(),
    )
}

struct Turn {
    out: String,
    scale: f32,
    ascent: f32,
    descent: f32,
    pen: f32,
    length: f32,
    reading: Reading,
}

impl Turn {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let along = self.pen + x * self.scale;
        match self.reading {
            Reading::Down => ((y - self.descent) * self.scale, along),
            Reading::Up => ((self.ascent - y) * self.scale, self.length - along),
        }
    }

    fn point(&mut self, x: f32, y: f32) {
        let (a, b) = self.at(x, y);
        let _ = write!(self.out, " {a:.2} {b:.2}");
    }
}

impl OutlineBuilder for Turn {
    fn move_to(&mut self, x: f32, y: f32) {
        self.out.push('M');
        self.point(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.out.push('L');
        self.point(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.out.push('Q');
        self.point(x1, y1);
        self.point(x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.out.push('C');
        self.point(x1, y1);
        self.point(x2, y2);
        self.point(x, y);
    }

    fn close(&mut self) {
        self.out.push('Z');
    }
}
