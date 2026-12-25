//! Home: the start screen shown when no tab is active.

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::components::{kbd, section_label};
use kantor_ui::i18n;
use kantor_ui::metrics::*;
use kantor_ui::tokens;

use super::{AppKind, Workspace};

/// Cards per row, and a card's widest size.
const CARD_COLUMNS: u16 = 3;
const CARD_WIDTH: Pixels = px(208.);

impl Workspace {
    pub(super) fn render_card(
        &self,
        id: &'static str,
        app: AppKind,
        subtitle: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = tokens(cx);
        let (accent, ready) = match app {
            AppKind::Docs => (t.docs, true),
            AppKind::Sheets => (t.sheets, true),
            AppKind::Slides => (t.slides, true),
            AppKind::Pdf => (t.danger, true),
            AppKind::Notes => (t.info, true),
            AppKind::Qual => (t.warning, true),
        };
        let entity = cx.entity().downgrade();
        v_flex()
            .id(id)
            .min_w_0()
            .p(SPACE_7)
            .gap(SPACE_4)
            .rounded(RADIUS_XL)
            .bg(t.surface)
            .border_1()
            .border_color(t.border)
            .when(ready, |d| {
                d.cursor_pointer()
                    .hover(|s| s.border_color(t.border_strong).bg(t.elevated))
            })
            .child(div().w(px(28.)).h(px(4.)).rounded(px(2.)).bg(accent))
            .child(
                div()
                    .text_size(FONT_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg)
                    .child(app.name()),
            )
            .child(
                div()
                    .text_size(FONT_SMALL)
                    .text_color(t.fg_muted)
                    .child(subtitle),
            )
            .child(
                div()
                    .text_size(FONT_CAPTION)
                    .text_color(if ready { accent } else { t.fg_dim })
                    .child(match (ready, app) {
                        // There's no new PDF: the card opens one.
                        (true, AppKind::Pdf) => i18n::t("Open  →"),
                        (true, _) => i18n::t("New  →"),
                        (false, _) => i18n::t("Coming soon"),
                    }),
            )
            .on_click(move |_, window, cx| {
                let _ = entity.update(cx, |ws, cx| match app {
                    AppKind::Pdf => ws.open_file(&crate::actions::OpenFile, window, cx),
                    _ => ws.launch(app, None, window, cx),
                });
            })
    }

    pub(super) fn render_home(&mut self, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        let docs = self.render_card(
            "home-docs",
            AppKind::Docs,
            i18n::t("Write .docx documents"),
            cx,
        );
        let sheets = self.render_card(
            "home-sheets",
            AppKind::Sheets,
            i18n::t("Edit .xlsx spreadsheets"),
            cx,
        );
        let slides = self.render_card(
            "home-slides",
            AppKind::Slides,
            i18n::t("Present .pptx decks"),
            cx,
        );
        let pdf = self.render_card(
            "home-pdf",
            AppKind::Pdf,
            i18n::t("Read and sign .pdf files"),
            cx,
        );
        let notes = self.render_card("home-notes", AppKind::Notes, i18n::t("Take .md notes"), cx);
        let qual = self.render_card(
            "home-qual",
            AppKind::Qual,
            i18n::tr("Code interviews and FGDs", "Kode wawancara dan FGD"),
            cx,
        );
        let hints: Vec<Div> = [
            ("Ctrl N", i18n::t("New spreadsheet")),
            ("Ctrl Shift N", i18n::t("New document")),
            ("Ctrl Alt N", i18n::t("New presentation")),
            ("Ctrl O", i18n::t("Open file")),
            ("Ctrl K", i18n::t("All commands")),
        ]
        .into_iter()
        .map(|(keys, label)| h_flex().gap(SPACE_3).child(kbd(keys, cx)).child(label))
        .collect();
        let create = section_label(i18n::t("Create"), cx);

        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(SPACE_9)
            .bg(t.bg)
            .child(img(self.logo.clone()).size(px(88.)))
            .child(
                v_flex()
                    .items_center()
                    .gap(SPACE_2)
                    .child(
                        div()
                            .text_size(FONT_DISPLAY)
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.fg)
                            .child("Kantor"),
                    )
                    .child(
                        div()
                            .text_size(FONT_BODY)
                            .text_color(t.fg_muted)
                            .child(i18n::t(
                                "Docs, Sheets, Slides, PDF and Notes — native, fast, yours.",
                            )),
                    ),
            )
            .child(
                // Just as wide as its cards, so the label lines up with the
                // first one; narrow windows get narrower cards.
                v_flex()
                    .w_full()
                    .max_w(
                        CARD_WIDTH * f32::from(CARD_COLUMNS)
                            + SPACE_6 * f32::from(CARD_COLUMNS - 1)
                            + SPACE_7 * 2.,
                    )
                    .px(SPACE_7)
                    .gap(SPACE_4)
                    .child(create)
                    .child(
                        div()
                            .grid()
                            .grid_cols(CARD_COLUMNS)
                            .gap(SPACE_6)
                            .child(docs)
                            .child(sheets)
                            .child(slides)
                            .child(pdf)
                            .child(notes)
                            .child(qual),
                    ),
            )
            .child(
                h_flex()
                    .gap(SPACE_8)
                    .text_size(FONT_SMALL)
                    .text_color(t.fg_muted)
                    .children(hints),
            )
            .child({
                // New thesis: Skripsi, Tesis or an English thesis; the
                // interface language's is the default (the label opens it).
                let default = if i18n::lang() == i18n::Lang::Id {
                    "skripsi"
                } else {
                    "thesis"
                };
                let open = |id: &'static str| {
                    let entity = cx.entity().downgrade();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        let _ = entity.update(cx, |ws, cx| ws.new_thesis(id, window, cx));
                    }
                };
                let chip = |id: &'static str, label: &'static str| {
                    let on = id == default;
                    div()
                        .id(SharedString::from(format!("home-thesis-{id}")))
                        .px(SPACE_3)
                        .py(SPACE_1)
                        .rounded(RADIUS_SM)
                        .border_1()
                        .border_color(if on { t.docs } else { t.border })
                        .text_color(if on { t.fg } else { t.fg_muted })
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover).text_color(t.fg))
                        .child(i18n::t(label))
                        .on_click(open(id))
                };
                h_flex()
                    .id("home-thesis")
                    .gap(SPACE_3)
                    .px(SPACE_5)
                    .py(SPACE_2)
                    .rounded(RADIUS_MD)
                    .border_1()
                    .border_color(t.border)
                    .text_size(FONT_SMALL)
                    .text_color(t.fg)
                    .child(
                        h_flex()
                            .id("home-thesis-open")
                            .gap(SPACE_3)
                            .cursor_pointer()
                            .hover(|s| s.text_color(t.fg_muted))
                            .child(
                                gpui_kit::component::Icon::new(
                                    gpui_kit::assets::IconName::FileText,
                                )
                                .with_size(ICON_MD)
                                .text_color(t.docs),
                            )
                            .child(i18n::t("New thesis from the template:"))
                            .on_click(open(default)),
                    )
                    .child(chip("skripsi", i18n::tk("Skripsi")))
                    .child(chip("tesis", i18n::tk("Tesis")))
                    .child(chip("thesis", i18n::tk("Thesis (English)")))
            })
            .child({
                let entity = cx.entity().downgrade();
                h_flex()
                    .id("home-cloud")
                    .gap(SPACE_3)
                    .px(SPACE_5)
                    .py(SPACE_3)
                    .rounded(RADIUS_MD)
                    .border_1()
                    .border_color(t.border)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.hover).border_color(t.border_strong))
                    .text_size(FONT_SMALL)
                    .text_color(t.fg)
                    .child(
                        gpui_kit::component::Icon::new(gpui_kit::assets::IconName::Cloud)
                            .with_size(ICON_MD)
                            .text_color(t.accent),
                    )
                    .child(kantor_ui::i18n::tr("Open from Cloud…", "Buka dari Cloud…"))
                    .on_click(move |_, window, cx| {
                        let _ = entity.update(cx, |ws, cx| {
                            ws.open_from_cloud(&crate::actions::OpenFromCloud, window, cx)
                        });
                    })
            })
            .child(
                div()
                    .h(px(18.))
                    .text_size(FONT_SMALL)
                    .text_color(t.fg_muted)
                    .child(self.message.clone()),
            )
    }
}
