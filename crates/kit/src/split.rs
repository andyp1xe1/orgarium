//! A side panel beside the main view, with a divider that drags to resize it, on GPUI Kit's resizable panels.
use crate::Palette;
use gpui::{
    AnyElement, App, Entity, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
    div, px,
};
use gpui_base::{h_resizable, resizable_panel};
use std::rc::Rc;

type OnResize = Rc<dyn Fn(f32, &mut App)>;

/// The panels' widths, kept while the split is drawn again.
pub type SplitState = gpui_base::ResizableState;

#[derive(IntoElement)]
pub struct Split {
    id: SharedString,
    state: Entity<SplitState>,
    side: AnyElement,
    main: AnyElement,
    p: Palette,
    width: f32,
    min: f32,
    max: f32,
    on_resize: Option<OnResize>,
}

/// `side` on the left of `main`, 260 px wide to start.
pub fn split(
    id: impl Into<SharedString>,
    state: &Entity<SplitState>,
    side: impl IntoElement,
    main: impl IntoElement,
    p: Palette,
) -> Split {
    Split {
        id: id.into(),
        state: state.clone(),
        side: side.into_any_element(),
        main: main.into_any_element(),
        p,
        width: 260.,
        min: 180.,
        max: 480.,
        on_resize: None,
    }
}

impl Split {
    /// Tell `f` the side panel's width once a drag changes it.
    pub fn on_resize(mut self, f: impl Fn(f32, &mut App) + 'static) -> Self {
        self.on_resize = Some(Rc::new(f));
        self
    }

    /// The side panel starts `width` px wide, and drags between `min` and `max`.
    pub fn width(mut self, width: f32, min: f32, max: f32) -> Self {
        (self.width, self.min, self.max) = (width, min, max);
        self
    }
}

impl RenderOnce for Split {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let edge = self.p.edge;
        let line = Rc::new(
            move |_: &gpui_base::ResizeHandleContext, _: &mut Window, _: &mut App| {
                Some(
                    div()
                        .flex_none()
                        .h_full()
                        .w(px(1.))
                        .bg(edge)
                        .into_any_element(),
                )
            },
        );
        let on_resize = self.on_resize;
        h_resizable(self.id)
            .with_state(&self.state)
            .with_handle_appearance(line)
            .on_resize(move |state, _, cx| {
                if let (Some(f), Some(w)) = (&on_resize, state.read(cx).sizes().first().copied()) {
                    f(f32::from(w), cx);
                }
            })
            .child(
                resizable_panel()
                    .size(px(self.width))
                    .size_range(px(self.min)..px(self.max))
                    .child(self.side),
            )
            .child(resizable_panel().child(self.main))
    }
}
