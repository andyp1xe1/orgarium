use super::layout::Block;
use super::pills::pill_rects_sized;
use super::rows::Spot;
use super::runs::PillAction;
use super::view::TextPage;
use crate::chips::{Chip, ChipKind};
use crate::menu::MenuKind;
use crate::picker::PickTarget;
use gpui::{Context, Pixels, Point, Window, point, px};
use org_model::Timestamp;
use org_text::{DecoKind, Widget};

enum Target {
    Menu {
        block: usize,
        kind: MenuKind,
    },
    Date {
        target: PickTarget,
        stamp: Timestamp,
        anchor: Point<Pixels>,
    },
    Checkbox(usize),
}

impl TextPage {
    pub(crate) fn target_press(
        &mut self,
        p: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(hit) = self.hit_target(self.to_page(p)) else {
            return false;
        };
        match hit {
            Target::Menu { block, kind } => self.open_menu(block, kind, window, cx),
            Target::Date {
                target,
                stamp,
                anchor,
            } => {
                self.picker_anchor = anchor;
                self.open_picker(target, stamp, window, cx);
            }
            Target::Checkbox(i) => self.edit(cx, |e| _ = e.toggle_checkbox(i)),
        }
        true
    }

    fn hit_target(&self, p: Point<Pixels>) -> Option<Target> {
        let (i, b, local) = self.block_under(p)?;
        for c in &b.chips {
            if !c.bounds.contains(&local) {
                continue;
            }
            if let Some(kind) = MenuKind::from_chip(&c.kind) {
                return Some(Target::Menu { block: i, kind });
            }
        }
        for pill in &b.pills {
            let Some(action) = &pill.action else {
                continue;
            };
            let Some(r) = pill_rects_sized(b, pill.range.clone(), pill.chip_sized, pill.pad)
                .into_iter()
                .find(|r| r.contains(&p))
            else {
                continue;
            };
            let (target, stamp) = match action {
                PillAction::Date(stamp) => (
                    PickTarget::Source {
                        start: b.source.start + pill.source.start,
                        end: b.source.start + pill.source.end,
                    },
                    stamp.clone(),
                ),
                PillAction::Planning(kind, stamp) => (
                    PickTarget::Planning {
                        heading: self.editor.heading_of(i)?,
                        kind: *kind,
                    },
                    stamp.clone(),
                ),
            };
            return Some(Target::Date {
                target,
                stamp,
                anchor: point(r.left(), r.bottom() + px(4.)),
            });
        }
        if let Some(g) = &b.gutter
            && g.checkbox
            && (local.x - g.center.x).abs() <= px(12.)
            && (local.y - g.center.y).abs() <= px(12.)
        {
            return Some(Target::Checkbox(i));
        }
        None
    }

    fn block_under(&self, p: Point<Pixels>) -> Option<(usize, &Block, Point<Pixels>)> {
        let blocks = &self.layout.blocks;
        let i = blocks.partition_point(|b| b.top + b.height <= p.y);
        let b = blocks.get(i).filter(|b| b.top <= p.y)?;
        Some((i, b, p - point(px(0.), b.top)))
    }

    pub(crate) fn spot_at(&self, p: Point<Pixels>) -> Spot {
        self.label_at(p)
            .map_or_else(|| self.layout.hit_spot(p), Spot::at)
    }

    fn label_at(&self, p: Point<Pixels>) -> Option<usize> {
        let (i, b, local) = self.block_under(p)?;
        let base = b.source.start;
        let over = |c: &&Chip| c.bounds.contains(&local);
        for c in b.chips.iter().filter(over) {
            match c.kind {
                ChipKind::Tags(n) => return tag_start(&self.editor.note, i, n),
                ChipKind::Key => {
                    let key = c.source.clone()?;
                    let x = local.x - c.bounds.origin.x - px(crate::chips::text_pad());
                    let name = key_name(key.clone(), self.text(), base);
                    let rest = self.text()[base + name..base + key.end].trim_end();
                    let len = rest.strip_suffix(':').unwrap_or(rest).len();
                    return Some(base + name + shown_letter(&c.label, x).min(len));
                }
                ChipKind::Todo | ChipKind::Priority => {}
            }
        }
        let key = (b.chips.iter()).find(|c| b.shown.text.is_empty() && c.kind == ChipKind::Key)?;
        Some(base + key.source.as_ref()?.end)
    }
}

fn shown_letter(label: &gpui::ShapedLine, x: Pixels) -> usize {
    let i = label.closest_index_for_x(x);
    let text = label.text.as_ref();
    match text.strip_suffix('\u{2026}') {
        Some(cut) if i > cut.len() => usize::MAX,
        _ => i,
    }
}

fn key_name(key: std::ops::Range<usize>, text: &str, base: usize) -> usize {
    let line = &text[base + key.start..base + key.end];
    key.start + line.len() - line.trim_start_matches([' ', '\t']).len() + 2
}

fn tag_start(note: &org_text::Note, block: usize, n: usize) -> Option<usize> {
    let decos = note.decorations(block).into_iter();
    let (range, name) = decos
        .filter_map(|d| match d.kind {
            DecoKind::Widget {
                widget: Widget::Tag(name),
                ..
            } => Some((d.range, name)),
            _ => None,
        })
        .nth(n)?;
    Some(range.start + note.text()[range].find(name.as_str())?)
}
