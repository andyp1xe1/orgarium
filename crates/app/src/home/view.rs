//! How the dashboard looks: the banner, the actions, the recent notes, and the notebooks.
use super::{Ask, Home, name_of, shown};
use crate::shell::{drag_area, framed, header};
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, div, px,
};
use note_page::style;
use ui_kit::{Button, Icon};

impl Home {
    /// The header every window has: here the mark is lit, and Back and Forward have nowhere to go yet.
    fn header(&self) -> impl IntoElement {
        let control = |id, icon, name| header::button(id, icon, name, true);
        div()
            .h(px(40.))
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .child(header::mark(true))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(header::button("back", Icon::ChevronLeft, "Back", false))
                    .child(header::button(
                        "forward",
                        Icon::ChevronRight,
                        "Forward",
                        false,
                    )),
            )
            .child(drag_area().flex_1().h_full())
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        control("minimize", Icon::Minus, "Minimize")
                            .on_click(|_, window, _| window.minimize_window()),
                    )
                    .child(
                        control("maximize", Icon::Square, "Maximize")
                            .on_click(|_, window, _| window.zoom_window()),
                    )
                    .child(
                        control("close", Icon::X, "Close")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }

    fn actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = style::palette();
        let ask = |id: &'static str, text: &'static str, ask: Ask| {
            Button::new(id, text, pal)
                .on_click(cx.listener(move |home, _, window, cx| home.ask(ask, window, cx)))
        };
        div()
            .flex()
            .gap_2()
            .child(ask("new-note", "New note", Ask::NewNote).primary())
            .child(ask("open-file", "Open file…", Ask::OpenFiles))
            .child(ask("open-folder", "Open folder…", Ask::AddNotebook))
    }

    fn section(
        title: &'static str,
        empty: &'static str,
        rows: Vec<gpui::AnyElement>,
    ) -> impl IntoElement {
        let quiet = |text| div().px_2().text_color(style::muted()).child(text);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                quiet(title)
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .pb_1(),
            )
            .children(rows.is_empty().then(|| quiet(empty).text_size(px(13.))))
            .children(rows)
    }

    fn recent_rows(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let pal = style::palette();
        let rows = self.recent.iter().enumerate().map(|(i, note)| {
            let folder = note.parent().map(shown).unwrap_or_default();
            let path = note.clone();
            Button::new(
                SharedString::from(format!("recent-{i}")),
                name_of(note),
                pal,
            )
            .detail(folder)
            .w_full()
            .on_click(
                cx.listener(move |home, _, window, cx| home.open(vec![path.clone()], window, cx)),
            )
            .into_any_element()
        });
        rows.collect()
    }

    fn notebook_rows(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let pal = style::palette();
        let rows = self.notebooks.iter().enumerate().map(|(i, dir)| {
            let (name, folder, listed) = (name_of(dir), dir.clone(), dir.clone());
            div()
                .id(SharedString::from(format!("notebook-{i}")))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(32.))
                .text_size(px(13.))
                .child(div().flex_1().text_color(style::ink()).child(name.clone()))
                .child(div().text_color(style::muted()).child(shown(dir)))
                .child(
                    Button::new(SharedString::from(format!("new-in-{i}")), "", pal)
                        .icon(Icon::Plus)
                        .label(format!("New note in {name}"))
                        .about(format!("New note in {name}"))
                        .on_click(cx.listener(move |home, _, window, cx| {
                            home.new_note(folder.clone(), window, cx)
                        })),
                )
                .child(
                    Button::new(SharedString::from(format!("remove-{i}")), "", pal)
                        .icon(Icon::X)
                        .label(format!("Remove {name} from notebooks"))
                        .about("Remove from notebooks")
                        .on_click(cx.listener(move |home, _, window, cx| {
                            home.confirm_unlist(listed.clone(), window, cx)
                        })),
                )
                .into_any_element()
        });
        rows.collect()
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let column = div()
            .w_full()
            .max_w(px(560.))
            .flex()
            .flex_col()
            .gap(px(32.))
            .py(px(40.))
            .font_family(style::SANS)
            .text_size(px(14.))
            .child(self.banner.draw(520.))
            .child(self.actions(cx))
            .children(self.error.clone().map(|e| {
                div()
                    .id("home-error")
                    .text_color(gpui::rgb(0xb3261e))
                    .child(e)
            }))
            .child(Self::section(
                "Recent notes",
                "The notes you open show up here.",
                self.recent_rows(cx),
            ))
            .child(Self::section(
                "Notebooks",
                "Open a folder of notes to list it here.",
                self.notebook_rows(cx),
            ));
        let page = ui_kit::scrolling("home")
            .flex_1()
            .min_h_0()
            .flex()
            .justify_center()
            .px(px(32.))
            .child(column);
        // In a note window, the window's own header and frame are around it.
        if self.embedded {
            return div()
                .key_context("Home")
                .track_focus(&self.focus)
                .size_full()
                .flex()
                .flex_col()
                .child(page);
        }
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.header())
            .child(page);
        framed(body, window)
            .key_context("Home")
            .track_focus(&self.focus)
    }
}
