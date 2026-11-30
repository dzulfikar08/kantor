//! The Search tab: a word or phrase in every transcript, the hits with
//! their context, and "Code All Hits" (as the hit, its sentence or its
//! paragraph) in one undo step.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::{metrics::*, tokens};
use qual_engine::{Id, Spread};

use crate::{PickMode, QualView};

/// Hits listed at most (all of them are coded).
const SHOWN: usize = 400;

fn spread_label(s: Spread) -> &'static str {
    match s {
        Spread::Hit => tr("Code the words found", "Beri kode pada kata yang ditemukan"),
        Spread::Sentence => tr("Code their sentences", "Beri kode pada kalimatnya"),
        Spread::Paragraph => tr("Code their paragraphs", "Beri kode pada paragrafnya"),
    }
}

impl QualView {
    /// Search every transcript for `query`.
    pub(crate) fn run_search(&mut self, query: &str, cx: &mut Context<Self>) {
        self.searched = query.trim().to_owned();
        self.hits = self.project.search(query, self.whole_word, None);
        self.status = fill(
            tr("{} hits for “{}”", "{} hasil untuk “{}”"),
            &[&self.hits.len(), &self.searched],
        )
        .into();
        cx.notify();
    }

    /// Code every hit with `code` (one undo step).
    pub(crate) fn code_all_hits(&mut self, code: Id, cx: &mut Context<Self>) {
        let hits = self.hits.clone();
        let spread = self.spread;
        if let Some(n) = self.edit(cx, |p| p.code_hits(&hits, spread, code)) {
            let name = self
                .project
                .code(code)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            self.code = Some(code);
            self.recent.retain(|c| *c != code);
            self.recent.insert(0, code);
            self.recent.truncate(9);
            self.status = fill(
                tr("{} hits coded with {}", "{} hasil diberi kode {}"),
                &[&n, &name],
            )
            .into();
            // The places moved: search again so the list matches.
            let q = self.searched.clone();
            self.hits = self.project.search(&q, self.whole_word, None);
        }
    }

    /// Show a hit in its transcript, selected (to code it alone).
    fn reveal_hit(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(h) = self.hits.get(i).cloned() else {
            return;
        };
        self.select_source(h.source, cx);
        self.pages_mode = false;
        self.segment = None;
        self.selection = Some(h.range());
        self.pending_reveal = Some(h.start);
        cx.notify();
    }

    pub(crate) fn render_search(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let n = self.hits.len();
        let view = cx.entity().downgrade();
        let spread = Button::new("qual-search-spread")
            .label(spread_label(self.spread))
            .xsmall()
            .ghost()
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for s in [Spread::Hit, Spread::Sentence, Spread::Paragraph] {
                    let w = view.clone();
                    menu = menu.item(PopupMenuItem::new(spread_label(s)).on_click(
                        move |_, _, cx| {
                            let _ = w.update(cx, |v, cx| {
                                v.spread = s;
                                cx.notify();
                            });
                        },
                    ));
                }
                menu
            });
        let bar = h_flex()
            .gap(SPACE_4)
            .child(
                div()
                    .w(px(380.))
                    .child(Input::new(&self.search_input).small()),
            )
            .child(
                Button::new("qual-search-go")
                    .label(tr("Search", "Cari"))
                    .small()
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| {
                        let q = this.search_input.read(cx).value().to_string();
                        this.run_search(&q, cx);
                    })),
            )
            .child(
                Button::new("qual-search-whole")
                    .label(tr("Whole words", "Kata utuh"))
                    .xsmall()
                    .ghost()
                    .selected(self.whole_word)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.whole_word = !this.whole_word;
                        if !this.searched.is_empty() {
                            let q = this.searched.clone();
                            this.run_search(&q, cx);
                        }
                        cx.notify();
                    })),
            );
        let actions = h_flex()
            .gap(SPACE_4)
            .child(self.note_text(&fill(tr("{} hits", "{} hasil"), &[&n]), cx))
            .child(div().flex_1())
            .child(spread)
            .child(
                Button::new("qual-search-code")
                    .label(tr("Code All Hits…", "Beri Kode Semua Hasil…"))
                    .xsmall()
                    .when(n > 0, |b| b.primary())
                    .disabled(n == 0)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_picker(PickMode::CodeHits, window, cx)
                    })),
            );
        let mut list = v_flex().gap(px(1.));
        let mut last: Option<Id> = None;
        for (i, h) in self.hits.iter().enumerate().take(SHOWN) {
            if last != Some(h.source) {
                last = Some(h.source);
                list = list.child(
                    div()
                        .mt(SPACE_4)
                        .mb(SPACE_2)
                        .text_size(FONT_SMALL)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg_muted)
                        .child(h.source_name.clone()),
                );
            }
            let coded = self
                .project
                .segments_in(h.source, h.range())
                .iter()
                .filter_map(|s| self.project.code(s.code).map(|c| (c.id, c.name.clone())))
                .fold(Vec::<(Id, String)>::new(), |mut v, x| {
                    if !v.iter().any(|y| y.0 == x.0) {
                        v.push(x);
                    }
                    v
                });
            let mut row = h_flex()
                .id(("qual-hit", i))
                .gap(SPACE_4)
                .px(SPACE_4)
                .py(SPACE_2)
                .rounded(RADIUS_SM)
                .text_size(FONT_SMALL)
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .child(
                    div()
                        .w(px(48.))
                        .flex_shrink_0()
                        .text_color(t.fg_dim)
                        .child(fill(tr("l. {}", "b. {}"), &[&h.line])),
                )
                .child(
                    div().flex_1().min_w_0().truncate().child(
                        h_flex()
                            .child(div().text_color(t.fg_muted).child(h.before.clone()))
                            .child(
                                div()
                                    .px(px(2.))
                                    .rounded(px(2.))
                                    .bg(t.accent.opacity(0.22))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(h.found.replace('\n', " ")),
                            )
                            .child(div().text_color(t.fg_muted).child(h.after.clone())),
                    ),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.reveal_hit(i, cx)));
            for (c, name) in coded.into_iter().take(3) {
                row = row.child(
                    h_flex()
                        .gap(SPACE_2)
                        .flex_shrink_0()
                        .text_size(FONT_CAPTION)
                        .text_color(t.fg_muted)
                        .child(div().size(px(8.)).rounded_full().bg(self.color_of(c)))
                        .child(name),
                );
            }
            list = list.child(row);
        }
        if n > SHOWN {
            list = list.child(self.note_text(
                &fill(
                    tr(
                        "{} more hits not listed (Code All Hits codes them too).",
                        "{} hasil lain tidak ditampilkan (Beri Kode Semua Hasil juga mengodenya).",
                    ),
                    &[&(n - SHOWN)],
                ),
                cx,
            ));
        }
        if n == 0 && !self.searched.is_empty() {
            list = list.child(self.note_text(tr("No hits.", "Tidak ada hasil."), cx));
        }
        v_flex()
            .id("qual-search")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.middle_scroll)
            .p(SPACE_8)
            .gap(SPACE_5)
            .bg(t.bg)
            .child(
                div()
                    .text_size(FONT_TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr("Search the transcripts", "Cari di transkrip")),
            )
            .child(self.note_text(
                tr(
                    "Finds a word or phrase in every transcript, any case and across line breaks (no word forms: search “kerja” and “bekerja” separately). Code All Hits codes each one, its sentence or its paragraph; Undo takes it back in one step.",
                    "Mencari kata atau frasa di semua transkrip, tanpa membedakan huruf besar dan melintasi baris (tanpa bentuk kata: cari “kerja” dan “bekerja” terpisah). Beri Kode Semua Hasil mengodekan tiap hasil, kalimatnya, atau paragrafnya; Urungkan membatalkannya sekaligus.",
                ),
                cx,
            ))
            .child(bar)
            .child(actions)
            .child(list)
            .into_any_element()
    }

    pub(crate) fn note_text(&self, text: &str, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        div()
            .text_size(FONT_SMALL)
            .text_color(t.fg_muted)
            .child(text.to_owned())
    }
}
