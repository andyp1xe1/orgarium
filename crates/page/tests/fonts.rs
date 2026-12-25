mod common;
use gpui::{Font, FontStyle, FontWeight, font, px};
use note_page::style::{self, BUNDLED, MONO, SANS, SERIF};
use unicode_segmentation::UnicodeSegmentation;

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}

fn i16_at(b: &[u8], at: usize) -> i16 {
    i16::from_be_bytes([b[at], b[at + 1]])
}

fn table(b: &[u8], tag: &[u8; 4]) -> usize {
    (0..u16_at(b, 4) as usize)
        .map(|n| 12 + 16 * n)
        .find(|&r| &b[r..r + 4] == tag)
        .map(|r| u32::from_be_bytes([b[r + 8], b[r + 9], b[r + 10], b[r + 11]]) as usize)
        .expect("table")
}

#[derive(Debug, PartialEq)]
struct Face {
    family: String,
    weight: u16,
    italic: bool,
    units_per_em: u16,
    metrics: [i16; 4],
}

/// As Windows names it: typographic family first.
fn face_of(b: &[u8]) -> Face {
    let name = table(b, b"name");
    let strings = name + u16_at(b, name + 4) as usize;
    let records = (0..u16_at(b, name + 2) as usize).map(|n| name + 6 + 12 * n);
    let named = |id: u16| {
        let mut found = records
            .clone()
            .filter(|&r| u16_at(b, r) == 3 && u16_at(b, r + 6) == id);
        found.next().map(|r| {
            let at = strings + u16_at(b, r + 10) as usize;
            let units: Vec<u16> = (0..u16_at(b, r + 8) as usize / 2)
                .map(|k| u16_at(b, at + 2 * k))
                .collect();
            String::from_utf16_lossy(&units)
        })
    };
    let (os2, head, hhea) = (table(b, b"OS/2"), table(b, b"head"), table(b, b"hhea"));
    Face {
        family: named(16).or_else(|| named(1)).expect("a family name"),
        weight: u16_at(b, os2 + 4),
        italic: u16_at(b, os2 + 62) & 1 == 1,
        units_per_em: u16_at(b, head + 18),
        metrics: [
            i16_at(b, hhea + 4),
            i16_at(b, hhea + 6),
            i16_at(b, os2 + 86),
            i16_at(b, os2 + 88),
        ],
    }
}

fn shipped() -> Vec<Face> {
    note_page::FONTS.iter().map(|b| face_of(b)).collect()
}

#[test]
fn every_family_weight_and_slant_the_page_asks_for_is_a_shipped_face() {
    let faces = shipped();
    for family in [SERIF, MONO, SANS] {
        for w in (100..=900).step_by(100) {
            for italic in [false, true] {
                let f = style::face(family, FontWeight(w as f32), italic);
                let want = (family, f.weight.0 as u16, f.style == FontStyle::Italic);
                let found = faces
                    .iter()
                    .any(|s| (s.family.as_str(), s.weight, s.italic) == want);
                assert!(
                    found,
                    "{family} {w} italic {italic} asks for {want:?}, which is not shipped"
                );
            }
        }
    }
    for (family, weights, italics) in BUNDLED {
        let f = style::face(family, FontWeight(400.), true);
        assert_eq!(f.style == FontStyle::Italic, *italics, "{family} italics");
        for w in *weights {
            let f = style::face(family, FontWeight(f32::from(*w)), false);
            assert_eq!(f.weight.0 as u16, *w, "{family} ships {w}");
        }
    }
}

#[test]
fn the_page_registers_every_font_file_it_ships_with_its_license() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/fonts");
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "ttf" || e == "otf"))
        .collect();
    files.sort();
    for f in &files {
        let bytes = std::fs::read(f).unwrap();
        assert!(
            note_page::FONTS.contains(&bytes.as_slice()),
            "{f:?} is not registered"
        );
        let stem = f.file_stem().unwrap().to_string_lossy();
        let license = format!("{}-LICENSE", stem.split('-').next().unwrap());
        assert!(
            std::path::Path::new(dir).join(&license).exists(),
            "{license} ships"
        );
    }
    assert_eq!(files.len(), note_page::FONTS.len());
}

#[test]
fn gpui_draws_each_shipped_face_from_the_bundled_bytes() {
    let cx = common::app();
    cx.update(note_page::init);
    for s in shipped() {
        let family: &'static str = [SERIF, MONO, SANS]
            .into_iter()
            .find(|f| *f == s.family)
            .unwrap();
        let slant = if s.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        };
        let f = Font {
            weight: FontWeight(f32::from(s.weight)),
            style: slant,
            ..font(family)
        };
        let (units, drawn) = cx.update(|cx| {
            let ts = cx.text_system();
            let id = ts.resolve_font(&f);
            let units = ts.units_per_em(id);
            let u = px(units as f32);
            let m = [
                ts.ascent(id, u),
                ts.descent(id, u),
                ts.x_height(id, u),
                ts.cap_height(id, u),
            ];
            (units, m.map(|v| f32::from(v).round() as i16))
        });
        assert_eq!(units, u32::from(s.units_per_em), "{s:?}");
        assert_eq!(drawn, s.metrics, "{s:?} is drawn from its own bytes");
    }
}

#[test]
fn the_x_heights_the_page_sizes_code_by_are_the_shipped_faces_own() {
    for s in shipped().iter().filter(|s| s.weight == 400 && !s.italic) {
        let family = [SERIF, MONO, SANS]
            .into_iter()
            .find(|f| *f == s.family)
            .unwrap();
        let x = f32::from(s.metrics[2]) / f32::from(s.units_per_em);
        assert_eq!(style::x_height(family), x, "{family}");
    }
}

fn serif_faces() -> Vec<(&'static str, Font, ttf_parser::Face<'static>)> {
    let files = note_page::FONTS.into_iter().map(|b| (face_of(b), b));
    files
        .filter(|(f, _)| f.family == SERIF)
        .map(|(f, b)| {
            let name = match (f.weight, f.italic) {
                (400, false) => "Regular",
                (400, true) => "Italic",
                (_, false) => "Bold",
                (_, true) => "Bold Italic",
            };
            let font = style::face(SERIF, FontWeight(f32::from(f.weight)), f.italic);
            (name, font, ttf_parser::Face::parse(b, 0).unwrap())
        })
        .collect()
}

const DRAWN_FROM: [(&str, &str, &str); 7] = [
    ("bold", "→", "Regular"),
    ("italic", "→", "Regular"),
    ("bold italic", "→", "Regular"),
    ("bold", "ș", "Bold"),
    ("bold italic", "ș", "Italic"),
    ("bold italic", "ƒ", "Bold"),
    ("bold italic", "é", "Bold Italic"),
];

#[test]
fn a_character_a_prose_face_lacks_is_drawn_from_another_prose_face() {
    let faces = serif_faces();
    let has = |file: &ttf_parser::Face, c: char| file.glyph_index(c).is_some_and(|g| g.0 != 0);
    let (_, _, regular) = faces.iter().find(|f| f.0 == "Regular").unwrap();
    let words: Vec<String> = ('\u{80}'..=char::MAX)
        .filter(|c| !c.is_whitespace() && !c.is_control() && has(regular, *c))
        .map(|c| format!("n{c}"))
        .collect();
    let words = words.join(" ");
    let mut org = String::new();
    let texts = [
        ("heading", "* ", ""),
        ("bold", "*", "*"),
        ("italic", "/", "/"),
        ("bold italic", "*/", "/*"),
    ]
    .map(|(style, open, close)| {
        let start = org.len() + open.len();
        org.push_str(&format!("{open}{words}{close}\n\n"));
        (style, start)
    });
    org.push_str("End.\n");
    let mut cx = common::app();
    let (view, cx) = common::open(&mut cx, &org);
    common::put_caret(&view, cx, org.len());
    let ids: Vec<gpui::FontId> = cx.update(|_, cx| {
        let ts = cx.text_system();
        faces.iter().map(|(_, f, _)| ts.resolve_font(f)).collect()
    });
    let mut wrong = Vec::new();
    for (style, start) in texts {
        for (i, g) in words.grapheme_indices(true).filter(|(_, g)| !g.is_ascii()) {
            let id = view.read_with(cx, |v, _| v.glyph_font(start + i));
            let face = ids.iter().position(|own| Some(*own) == id);
            let drawn = face
                .map(|k| &faces[k])
                .filter(|(_, _, file)| g.chars().all(|c| has(file, c)))
                .map(|(name, _, _)| *name);
            let want = DRAWN_FROM.iter().find(|d| (d.0, d.1) == (style, g));
            if drawn.is_none() || want.is_some_and(|d| drawn != Some(d.2)) {
                wrong.push((style, g, drawn));
            }
        }
    }
    assert!(wrong.is_empty(), "not drawn as they should be: {wrong:?}");
}
