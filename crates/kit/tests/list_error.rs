mod list_support;
mod support;
use gpui::Bounds;
use list_support::*;
use support::bounds;

const PAD: f32 = 40.;
const HEADER: f32 = 34.;
const LINE: f32 = 18.;

#[derive(Clone, Copy, Debug)]
enum Side {
    Above,
    Below,
}

fn resize(width: f32, body: f32, cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(width), px(body + HEADER + 2. * PAD)));
    cx.run_until_parked();
}

fn painted_error(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    let at = bounds(cx, "prompt-field-error")?.dilate(px(1.));
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        let quad = quads.iter().find(|q| q.bounds == at.scale(scale))?;
        let painted = quad.bounds.intersect(&quad.content_mask.bounds);
        Some(painted.map(|v| px(v.0 / scale)))
    })
}

#[gpui::test]
fn an_error_at_a_name_typed_in_place_stays_in_the_list_and_off_the_field(cx: &mut TestAppContext) {
    use Side::*;
    let long = "A name cannot hold any of these characters. ".repeat(6);
    let (short, long) = ("taken", long.as_str());
    let cases = [
        ("room below", 700., 270., "2", 0., long, Some(Below)),
        ("more above", 700., 270., "6", 0., short, Some(Below)),
        ("last row", 700., 270., "8", 0., short, Some(Above)),
        ("last row, long", 700., 270., "8", 0., long, Some(Above)),
        ("scrolled", 700., 270., "19", -330., long, Some(Above)),
        ("row cut short", 700., 270., "20", -350., long, Some(Above)),
        ("too long above", 700., 150., "3", 0., long, Some(Above)),
        ("too long below", 700., 150., "1", 0., long, Some(Below)),
        ("one row high", 700., 40., "0", 0., short, None),
        ("lower than a row", 700., 20., "0", 0., short, None),
        ("narrower than it", 160., 270., "8", 0., short, None),
        ("row out of view", 700., 90., "0", -300., long, None),
    ];
    for (what, width, body, id, by, message, want) in cases {
        let (h, cx) = open(cx, (0..40).map(|i| leaf(&i.to_string())).collect());
        h.update(cx, |h, _| h.pad = px(PAD));
        resize(width, 1100., cx);
        edit(&h, id, cx);
        h.update_in(cx, |h, window, cx| {
            h.list.update(cx, |l, cx| {
                l.answer(id, Err(message.to_owned().into()), window, cx)
            })
        });
        let roomy = painted_error(cx).unwrap_or_else(|| panic!("{what}: no error with room"));
        resize(width, body, cx);
        scroll(by, cx);
        let list = bounds(cx, "body").unwrap();
        assert_eq!(list.size.height, px(body), "{what}: the list's height");
        let error = painted_error(cx).unwrap_or_else(|| panic!("{what}: no error"));
        assert_eq!(error.intersect(&list), error, "{what}: inside the list");
        assert!(error.size.height >= px(LINE), "{what}: a line can be read");
        let Some(side) = want else { continue };
        let field = bounds(cx, "prompt-field").unwrap().dilate(px(1.));
        let (clear, room) = match side {
            Above => (error.bottom() <= field.top(), field.top() - list.top()),
            Below => (
                error.top() >= field.bottom(),
                list.bottom() - field.bottom(),
            ),
        };
        assert!(clear, "{what}: {error:?} is not {side:?} {field:?}");
        assert_eq!(
            (error.left(), error.size.width),
            (field.left(), field.size.width),
            "{what}: as wide as the field"
        );
        match (side, roomy.size.height < room) {
            (Below, true) => assert_eq!(error, roomy, "{what}: whole, unmoved"),
            (Above, true) => assert_eq!(error.size, roomy.size, "{what}: whole"),
            (_, false) => assert!(
                error.size.height + px(LINE) >= room,
                "{what}: as many lines as fit"
            ),
        }
    }
}
