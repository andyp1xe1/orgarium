use org_model::{Block, BlockKind, DrawerBody, Keyword, LiteralKind};

pub fn keywords(blocks: &[Block], wanted: fn(&Keyword) -> bool) -> Vec<Keyword> {
    let mut out = Vec::new();
    for b in blocks {
        match &b.kind {
            BlockKind::Keyword(k) if wanted(k) => out.push(k.clone()),
            BlockKind::Literal(l) if l.kind == LiteralKind::Dynamic => {
                let body = l.text.split_once('\n').map_or("", |(_, rest)| rest);
                let body = body.trim_end_matches('\n');
                let body = &body[..body.rfind('\n').map_or(0, |n| n + 1)];
                inside(body, wanted, &mut out);
            }
            BlockKind::Drawer(d) => {
                if let DrawerBody::Lines(lines) = &d.body {
                    inside(lines, wanted, &mut out);
                }
            }
            _ => {}
        }
    }
    out
}

fn inside(text: &str, wanted: fn(&Keyword) -> bool, out: &mut Vec<Keyword>) {
    if !text.contains("#+") {
        return;
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let cx = crate::parse::Context {
        todo: None,
        top_level: false,
    };
    let doc = crate::parse::blocks(&lines, &cx);
    out.extend(keywords(&doc.blocks, wanted));
}
