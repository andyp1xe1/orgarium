use super::pills::{pill_rects_sized, span_rects};
use super::view::TextPage;
use gpui::{Bounds, Hsla, Pixels, Point, point, px};

pub type PillPart = (Bounds<Pixels>, Hsla);

impl TextPage {
    pub fn rows(&self) -> Vec<(Pixels, Pixels)> {
        self.layout.rows().iter().map(|&(t, h, _)| (t, h)).collect()
    }

    pub fn selection_boxes(&self) -> Vec<[Pixels; 4]> {
        let all = px(f32::MIN)..px(f32::MAX);
        let rects = self.layout.selection(self.editor.sel.range(), &all);
        rects
            .into_iter()
            .map(|r| [r.left(), r.top(), r.right(), r.bottom()])
            .collect()
    }

    pub fn row_texts(&self) -> Vec<String> {
        let rows = self.layout.rows().into_iter();
        rows.map(|(_, _, row)| match row {
            super::layout::Row::Text { block, line, row } => {
                let b = &self.layout.blocks[block];
                let l = &b.lines[line];
                let r = &l.rows[row].range;
                b.shown.text[l.start + r.start..l.start + r.end].to_owned()
            }
            super::layout::Row::Gap(_) => String::new(),
        })
        .collect()
    }

    #[cfg(feature = "probes")]
    pub fn rows_looked_at(&self) -> usize {
        self.layout.looked.get()
    }

    pub fn row_lefts(&self) -> Vec<Pixels> {
        let rows = self.layout.rows().into_iter();
        rows.map(|(_, _, row)| match row {
            super::layout::Row::Text { block, line, row } => {
                let b = &self.layout.blocks[block];
                let l = &b.lines[line];
                b.left + l.x(row, l.rows[row].range.start)
            }
            super::layout::Row::Gap(k) => self.layout.gaps[k].left,
        })
        .collect()
    }

    pub fn margin_marker(&self, at: usize) -> Option<(String, Point<Pixels>)> {
        use crate::markers::Marker;
        let b = self.layout.blocks.iter().find(|b| b.source.contains(&at))?;
        let g = b.gutter.as_ref()?;
        let name = match &g.marker {
            Marker::Heading(level) => format!("heading {level}"),
            Marker::Bullet(depth) => format!("bullet {depth}"),
            Marker::Check(c) => format!("check {c}"),
            Marker::Number(label) => label.text.to_string(),
        };
        Some((name, self.to_window(g.center + point(px(0.), b.top))))
    }

    pub fn to_page_point(&self, p: Point<Pixels>) -> Point<Pixels> {
        self.to_page(p)
    }

    pub fn pills_drawn(&self) -> Vec<Bounds<Pixels>> {
        let blocks = self.layout.blocks.iter();
        let rects = blocks.flat_map(|b| {
            b.pills
                .iter()
                .flat_map(move |p| pill_rects_sized(b, p.range.clone(), p.chip_sized, p.pad))
        });
        rects
            .map(|r| Bounds::new(self.to_window(r.origin), r.size))
            .collect()
    }

    pub fn pill_parts(&self) -> Vec<(PillPart, Option<PillPart>)> {
        let mut out = Vec::new();
        for b in &self.layout.blocks {
            for p in &b.pills {
                let win = |r: Bounds<Pixels>| Bounds::new(self.to_window(r.origin), r.size);
                for seg in &p.segments {
                    match &seg.tail {
                        Some(tail) => {
                            let head = pill_rects_sized(b, seg.head.clone(), p.chip_sized, px(0.));
                            let tail = pill_rects_sized(b, tail.clone(), p.chip_sized, px(0.));
                            if let (Some(h), Some(t)) = (head.first(), tail.first()) {
                                out.push(((win(*h), p.bg), Some((win(*t), p.fg))));
                            }
                        }
                        None => {
                            for r in pill_rects_sized(b, seg.head.clone(), p.chip_sized, p.pad) {
                                out.push(((win(r), p.bg), None));
                            }
                        }
                    }
                }
            }
        }
        out
    }

    pub fn inline_code_boxes(&self) -> Vec<Bounds<Pixels>> {
        let mut out = Vec::new();
        for b in &self.layout.blocks {
            let sz = crate::style::code_size(b.style.family, b.style.size);
            for r in &b.code_bg {
                out.extend(span_rects(b, r.clone(), sz, px(super::pills::CODE_PAD)));
            }
        }
        out
    }

    pub fn quote_cards(&self) -> Vec<[Pixels; 4]> {
        let mut bars: Vec<[Pixels; 4]> = (self.layout.quotes.iter())
            .map(|q| [q.top.px(), q.bottom.px(), q.x, q.right])
            .collect();
        bars.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        bars
    }

    pub fn block_boxes(&self) -> Vec<(Pixels, Pixels)> {
        self.layout
            .blocks
            .iter()
            .map(|b| (b.top, b.height))
            .collect()
    }

    pub fn chip_point(&self, block: usize, n: usize) -> Option<Point<Pixels>> {
        let b = self.layout.blocks.get(block)?;
        let c = b.chips.get(n)?;
        Some(self.to_window(c.bounds.center() + point(px(0.), b.top)))
    }

    pub fn caret_row(&self) -> Option<usize> {
        let (p, h) = self.layout.caret_at(self.head())?;
        let y = p.y + h / 2.;
        self.rows()
            .iter()
            .position(|(t, rh)| y >= *t && y < *t + *rh)
    }

    pub fn row_point(&self, n: usize, x: Pixels) -> Option<Point<Pixels>> {
        let (t, h) = *self.rows().get(n)?;
        Some(self.to_window(point(x, t + h / 2.)))
    }

    pub fn shown_at(&self, at: usize) -> String {
        self.layout
            .blocks
            .iter()
            .find(|b| b.source.start <= at && at <= b.source.end)
            .map_or_else(String::new, |b| b.shown.text.clone())
    }

    pub fn point_of(&self, at: usize) -> Option<Point<Pixels>> {
        self.layout
            .caret(at)
            .map(|(p, h)| self.to_window(p + point(px(0.), h / 2.)))
    }
}

impl TextPage {
    pub fn chip_boxes(&self) -> Vec<Bounds<Pixels>> {
        let blocks = self.layout.blocks.iter();
        let chips =
            blocks.flat_map(|b| b.chips.iter().map(move |c| c.bounds + point(px(0.), b.top)));
        chips.collect()
    }

    pub fn hover_tint(&self) -> Option<Bounds<Pixels>> {
        self.painted_hover
    }
}

impl TextPage {
    fn run_at(&self, at: usize) -> Option<(&crate::layout::Block, usize, gpui::TextRun)> {
        let b = self.layout.blocks.iter().find(|b| b.source.contains(&at))?;
        let d = b.to_shown(at);
        let ctx = crate::runs::PillCtx {
            today: self.layout.today,
            code_block: b.place.look == org_text::Look::Code,
        };
        let runs = crate::runs::runs(&b.shown, &b.style, ctx);
        let mut end = 0;
        let run = runs.into_iter().find(|r| {
            end += r.len;
            d < end
        })?;
        Some((b, d, run))
    }

    pub fn face_at(&self, at: usize) -> Option<(String, Pixels)> {
        let (b, d, run) = self.run_at(at)?;
        let line = b.lines.iter().rfind(|l| l.start <= d)?;
        let i = d - line.start;
        let row = &line.rows[line.row_of(i, false)];
        let seg = row.segments.iter().find(|s| s.range.contains(&i))?;
        Some((run.font.family.to_string(), seg.shaped.font_size))
    }

    pub fn italic_at(&self, at: usize) -> bool {
        let (_, _, run) = self.run_at(at).expect("a run");
        run.font.style == gpui::FontStyle::Italic
    }
}

impl TextPage {
    pub fn setting_value_xs(&self) -> Vec<Pixels> {
        let settings =
            (self.layout.blocks.iter()).filter(|b| b.place.look == org_text::Look::Setting);
        settings
            .filter_map(|b| {
                let key = b.shown.pieces.iter().find_map(|p| match p {
                    org_text::Piece::Widget {
                        widget: org_text::Widget::Key(_),
                        shown,
                        ..
                    } => Some(shown.end),
                    _ => None,
                });
                let d = b.shown.hangs.first().map(|h| h.end).or(key)?;
                let l = b.lines.iter().rfind(|l| l.start <= d)?;
                Some(b.left + l.x(l.row_of(d - l.start, false), d - l.start))
            })
            .collect()
    }

    pub fn heading_tag_ends(&self) -> Vec<Pixels> {
        let headings = (self.layout.blocks.iter())
            .filter(|b| matches!(b.place.look, org_text::Look::Heading(_)));
        let mut out = Vec::new();
        for b in headings {
            let mut rows: Vec<(Pixels, Pixels)> = Vec::new();
            let tags = b
                .chips
                .iter()
                .filter(|c| matches!(c.kind, crate::chips::ChipKind::Tags(_)));
            for c in tags {
                let (y, right) = (c.bounds.origin.y, c.bounds.right());
                match rows.iter_mut().find(|r| r.0 == y) {
                    Some(r) => r.1 = r.1.max(right),
                    None => rows.push((y, right)),
                }
            }
            out.extend(rows.into_iter().map(|r| r.1));
        }
        out
    }

    pub fn column_width(&self) -> Pixels {
        self.layout.width
    }
}

impl TextPage {
    pub fn scrolled(&self) -> Pixels {
        self.scroll
    }

    pub fn scroll_to(&mut self, y: Pixels, cx: &mut gpui::Context<Self>) {
        self.scroll = y;
        self.follow = false;
        cx.notify();
    }
}

impl TextPage {
    fn row_at(&self, at: usize) -> Option<(&crate::layout::Block, &crate::line::Line, usize)> {
        let b = self
            .layout
            .blocks
            .iter()
            .find(|b| b.source.start <= at && at <= b.source.end)?;
        let d = b.to_shown(at);
        let line = b.lines.iter().rfind(|l| l.start <= d)?;
        Some((b, line, line.row_of(d - line.start, false)))
    }

    pub fn baselines_at(&self, at: usize) -> Vec<Pixels> {
        let Some((b, line, r)) = self.row_at(at) else {
            return Vec::new();
        };
        let lh = b.style.line_height;
        let top = b.top + line.top + lh * r as f32;
        (line.rows[r].segments.iter())
            .map(|s| {
                let pad = (lh - s.shaped.ascent - s.shaped.descent) / 2.;
                self.to_window(point(px(0.), top + s.drop + pad + s.shaped.ascent))
                    .y
            })
            .collect()
    }

    pub fn underlines_at(&self, at: usize) -> Vec<[Pixels; 3]> {
        let Some((b, line, r)) = self.row_at(at) else {
            return Vec::new();
        };
        let lh = b.style.line_height;
        let row = &line.rows[r];
        let top = b.top + line.top + lh * r as f32;
        let y = row.stroke_y(lh, true);
        (row.strokes.iter().filter(|s| s.underline.is_some()))
            .flat_map(|s| row.stroke_spans(s))
            .map(|(a, z)| {
                let p = self.to_window(point(b.left + a, top + y));
                [p.x, self.to_window(point(b.left + z, top)).x, p.y]
            })
            .collect()
    }
}

impl TextPage {
    pub fn glyph_x(&self, at: usize) -> Option<Pixels> {
        let (b, line, r) = self.row_at(at)?;
        let i = b.to_shown(at) - line.start;
        let seg = (line.rows[r].segments.iter()).find(|s| s.range.contains(&i))?;
        let layout: &gpui::LineLayout = &seg.shaped;
        let glyph = (layout.runs.iter().flat_map(|run| run.glyphs.iter()))
            .find(|g| g.index == i - seg.range.start)?;
        let x = b.left + seg.x + glyph.position.x;
        Some(self.to_window(point(x, px(0.))).x)
    }

    pub fn grapheme_box(&self, at: usize) -> Option<gpui::Bounds<Pixels>> {
        let (b, line, r) = self.row_at(at)?;
        let d = b.to_shown(at) - line.start;
        let c = line.rows[r]
            .clusters
            .iter()
            .find(|c| c.range.start == d && c.w > px(0.))?;
        let lh = b.style.line_height;
        let top = b.top + line.top + lh * r as f32;
        let origin = self.to_window(point(b.left + c.x, top));
        Some(gpui::Bounds::new(origin, gpui::size(c.w, lh)))
    }
}

impl TextPage {
    pub fn overlay(&self) -> Option<&'static str> {
        if self.menu.is_some() {
            Some("menu")
        } else if self.picker.is_some() {
            Some("picker")
        } else if self.context.is_some() {
            Some("edit menu")
        } else {
            None
        }
    }

    pub(crate) fn take_records(&mut self) -> (Option<super::view::Painted>, Option<Inks>) {
        let mut chips = self.painted_chips.take();
        let mut text = self.painted_text.take();
        chips.iter_mut().for_each(Vec::clear);
        text.iter_mut().for_each(Vec::clear);
        (chips, text)
    }
}

pub(crate) type Inks = Vec<(gpui::SharedString, gpui::Hsla)>;

pub(crate) fn inks(seg: &crate::line::Segment, out: &mut Inks) {
    #[cfg(feature = "probes")]
    {
        let text = &seg.shaped.text;
        let mut at = 0;
        for &(len, color) in &seg.inks {
            let piece = text.get(at..(at + len).min(text.len())).unwrap_or_default();
            at += len;
            if !piece.trim().is_empty() {
                out.push((piece.to_owned().into(), color));
            }
        }
    }
    #[cfg(not(feature = "probes"))]
    let _ = (seg, out);
}
