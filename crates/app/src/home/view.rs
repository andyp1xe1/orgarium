//! How the dashboard looks: the banner, the actions, the recent notes, and the notebooks.
use super::notebook::{NotebookPage, matches};
use super::{Ask, Home, name_of, shown};
use crate::shell::{drag_area, framed, header};
use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, Styled, Window, div, px,
};
use note_page::style;
use ui_kit::{Button, Icon};

impl Home {
    /// The header every window has. Here the mark does nothing, Forward has nowhere to go, and Back leaves a
    /// notebook's page for the dashboard.
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .child(
                        header::button("back", Icon::ChevronLeft, "Back", self.in_notebook())
                            .on_click(cx.listener(|home, _, window, cx| {
                                home.close_notebook(window, cx);
                            })),
                    )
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
        let rows = self.recent.iter().enumerate().map(|(i, (note, title))| {
            let folder = note.parent().map(shown).unwrap_or_default();
            let path = note.clone();
            Button::new(
                SharedString::from(format!("recent-{i}")),
                title.clone(),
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

    fn notebook_rows(&self, window: &Window, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let pal = style::palette();
        let rows = self.notebooks.iter().enumerate().map(|(i, dir)| {
            let (name, folder, listed) = (name_of(dir), dir.clone(), dir.clone());
            div()
                .id(SharedString::from(format!("notebook-{i}")))
                .flex()
                .items_center()
                .gap_2()
                .h(px(32.))
                .text_size(px(13.))
                .child(
                    Button::new(
                        SharedString::from(format!("notebook-{i}")),
                        name.clone(),
                        pal,
                    )
                    .detail(shown(dir))
                    .flex_1()
                    .on_click(cx.listener({
                        let dir = dir.clone();
                        move |home, _, window, cx| home.open_notebook(dir.clone(), window, cx)
                    })),
                )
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
        let mut rows: Vec<_> = rows.collect();
        // The new note's name is asked for under the notebook whose + was pressed.
        let at =
            (self.naming.as_ref()).and_then(|n| self.notebooks.iter().position(|d| *d == n.dir));
        if let (Some(at), Some(field)) = (at, self.naming_view(window, cx)) {
            rows.insert(at + 1, field.into_any_element());
        }
        rows
    }

    /// The field asking for the new note's name, with where it goes and why a name was not taken.
    fn naming_view(&self, window: &Window, cx: &gpui::App) -> Option<Div> {
        let naming = self.naming.as_ref()?;
        let note = |text: String, ink| div().text_size(px(12.)).text_color(ink).child(text);
        let label = format!("New note in {}", name_of(&naming.dir));
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .px_2()
                .pb_2()
                .child(note(label, style::muted()))
                .child(ui_kit::field(&naming.field, &style::palette(), window, cx))
                .children(
                    naming
                        .problem
                        .clone()
                        .map(|p| note(p.to_string(), style::warn())),
                ),
        )
    }
}

impl Home {
    /// A notebook's page: its name, a field that narrows its notes by title, and its notes, newest first.
    fn notebook_page(&self, page: &NotebookPage, window: &Window, cx: &mut Context<Self>) -> Div {
        let pal = style::palette();
        let filter = page.filter.read(cx).value().to_string();
        let shown_notes = page.entries.iter().filter(|e| matches(&e.title, &filter));
        let rows: Vec<AnyElement> =
            (shown_notes.enumerate())
                .map(|(i, note)| {
                    let detail = match note.place.as_str() {
                        "" => note.when.clone(),
                        place => format!("{place} · {}", note.when),
                    };
                    let path = note.path.clone();
                    Button::new(
                        SharedString::from(format!("note-{i}")),
                        note.title.clone(),
                        pal,
                    )
                    .detail(detail)
                    .w_full()
                    .on_click(cx.listener(move |home, _, window, cx| {
                        home.open(vec![path.clone()], window, cx)
                    }))
                    .into_any_element()
                })
                .collect();
        let empty = match (page.ready, page.entries.is_empty()) {
            (false, true) => "Reading the notebook…",
            (true, true) => "No notes yet.",
            _ => "No title holds that.",
        };
        let (name, dir) = (name_of(&page.dir), page.dir.clone());
        let heading = div()
            .flex()
            .items_end()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .font_family(style::SERIF)
                            .text_size(px(30.))
                            .text_color(style::ink())
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(style::muted())
                            .child(shown(&page.dir)),
                    ),
            )
            .child(
                Button::new("new-in-page", "", pal)
                    .icon(Icon::Plus)
                    .label(format!("New note in {name}"))
                    .about(format!("New note in {name}"))
                    .on_click(cx.listener(move |home, _, window, cx| {
                        home.new_note(dir.clone(), window, cx)
                    })),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(heading)
            .children(
                (self.naming.as_ref())
                    .filter(|n| n.dir == page.dir)
                    .and_then(|_| self.naming_view(window, cx)),
            )
            .child(ui_kit::field(&page.filter, &pal, window, cx))
            .child(Self::section("Notes", empty, rows))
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
            .children(self.error.clone().map(|e| {
                div()
                    .id("home-error")
                    .text_color(gpui::rgb(0xb3261e))
                    .child(e)
            }));
        let column = match &self.notebook {
            Some(page) => column.child(self.notebook_page(page, window, cx)),
            None => column
                .child(self.banner.draw(520.))
                .child(self.actions(cx))
                .children(
                    // A folder picked with New note, not a listed notebook, gets its field here.
                    (self.naming.as_ref())
                        .filter(|n| !self.notebooks.contains(&n.dir))
                        .and_then(|_| self.naming_view(window, cx)),
                )
                .child(Self::section(
                    "Recent notes",
                    "The notes you open show up here.",
                    self.recent_rows(cx),
                ))
                .child(Self::section(
                    "Notebooks",
                    "Open a folder of notes to list it here.",
                    self.notebook_rows(window, cx),
                )),
        };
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
                .on_action(
                    cx.listener(|h, _: &ui_kit::field::Escape, w, cx| h.cancel_naming(w, cx)),
                )
                .size_full()
                .flex()
                .flex_col()
                .child(page);
        }
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.header(cx))
            .child(page);
        framed(body, window)
            .key_context("Home")
            .track_focus(&self.focus)
            .on_action(cx.listener(|h, _: &ui_kit::field::Escape, w, cx| h.cancel_naming(w, cx)))
    }
}
