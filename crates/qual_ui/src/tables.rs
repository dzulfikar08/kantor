//! The tabs besides the transcript: every segment of a code (retrieval,
//! with splitting off ticked segments), the cases and their attributes,
//! the code × case (or transcript) matrix, co-occurrence, word
//! frequencies with a word cloud, and two coders' agreement.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::{metrics::*, tokens};
use qual_engine::{By, Id, Matrix};

use crate::QualView;

impl QualView {
    fn page(&self, title: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = tokens(cx);
        let filtered = (!self.filter.is_empty()).then(|| {
            h_flex()
                .gap(SPACE_3)
                .px(SPACE_4)
                .py(SPACE_2)
                .rounded(RADIUS_MD)
                .bg(t.accent.opacity(0.1))
                .text_size(FONT_SMALL)
                .child(
                    gpui_kit::component::Icon::new(Lucide::Funnel)
                        .with_size(ICON_SM)
                        .text_color(t.accent),
                )
                .child(self.filter_status())
        });
        v_flex()
            .id("qual-page")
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
                    .child(title),
            )
            .children(filtered)
    }

    fn note(&self, text: &str, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        div()
            .text_size(FONT_SMALL)
            .text_color(t.fg_muted)
            .child(text.to_owned())
    }

    pub(crate) fn render_segments(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let Some(code) = self.code.and_then(|c| self.project.code(c)).cloned() else {
            return self
                .page(tr("Segments", "Segmen").to_owned(), cx)
                .child(self.note(
                    tr(
                        "Choose a code in the tree to see every segment coded with it.",
                        "Pilih kode di pohon untuk melihat semua segmen berkode tersebut.",
                    ),
                    cx,
                ))
                .into_any_element();
        };
        let lang = crate::report_lang();
        let mut quotes = self.shown().retrieve(code.id, self.with_sub);
        if let Some(case) = self.filter_case {
            quotes.retain(|q| q.case == Some(case));
        }
        let color = crate::hex_color(&code.color);
        let checked = self.checked.len();
        let mut list = v_flex().gap(SPACE_4);
        let mut last_source: Option<Id> = None;
        for q in &quotes {
            if last_source != Some(q.source) {
                last_source = Some(q.source);
                list = list.child(
                    div()
                        .mt(SPACE_3)
                        .text_size(FONT_SMALL)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg_muted)
                        .child(q.source_name.clone()),
                );
            }
            let seg = q.segment;
            let is_checked = self.checked.contains(&seg);
            let own = q.code == code.id;
            let seg_color = self.color_of(q.code);
            list = list.child(
                h_flex()
                    .id(("qual-quote", seg as usize))
                    .items_start()
                    .gap(SPACE_4)
                    .p(SPACE_5)
                    .rounded(RADIUS_MD)
                    .bg(t.surface)
                    .border_1()
                    .border_color(if self.segment == Some(seg) {
                        seg_color
                    } else {
                        t.border
                    })
                    .child(
                        Checkbox::new(("qual-quote-check", seg as usize))
                            .checked(is_checked)
                            .disabled(!own)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.checked.remove(&seg) {
                                    this.checked.insert(seg);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .w(px(3.))
                            .h_full()
                            .min_h(px(36.))
                            .rounded(px(1.5))
                            .bg(seg_color),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(SPACE_2)
                            .child(
                                div()
                                    .text_size(FONT_BODY)
                                    .when(q.region.is_some(), |d| d.text_color(t.fg_muted))
                                    .child(if q.region.is_some() {
                                        qual_engine::report::region_label(q, lang)
                                    } else {
                                        qual_engine::report::quoted(&q.text, 900)
                                    }),
                            )
                            .child(
                                h_flex()
                                    .gap(SPACE_3)
                                    .text_size(FONT_CAPTION)
                                    .text_color(t.fg_muted)
                                    .child(qual_engine::report::citation(q, lang))
                                    .when(!own, |d| d.child(format!("· {}", q.code_name)))
                                    .child(format!("· {}", q.coder)),
                            ),
                    )
                    .child(
                        Button::new(("qual-quote-go", seg as usize))
                            .label(tr("Show", "Tampilkan"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.reveal_segment(seg, window, cx)
                            })),
                    ),
            );
        }
        if quotes.is_empty() {
            list = list.child(self.note(tr("No segments yet.", "Belum ada segmen."), cx));
        }
        let view = cx.entity().downgrade();
        let case_name = self
            .filter_case
            .and_then(|c| self.project.case(c))
            .map(|c| c.name.clone())
            .unwrap_or_else(|| tr("All cases", "Semua kasus").to_owned());
        let cases: Vec<(Id, String)> = self
            .project
            .cases
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        let filter = Button::new("qual-seg-case")
            .label(case_name)
            .xsmall()
            .ghost()
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                let w = view.clone();
                menu = menu.item(PopupMenuItem::new(tr("All cases", "Semua kasus")).on_click(
                    move |_, _, cx| {
                        let _ = w.update(cx, |v, cx| {
                            v.filter_case = None;
                            cx.notify();
                        });
                    },
                ));
                for (id, name) in &cases {
                    let w = view.clone();
                    let id = *id;
                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, _, cx| {
                        let _ = w.update(cx, |v, cx| {
                            v.filter_case = Some(id);
                            cx.notify();
                        });
                    }));
                }
                menu
            });
        let code_id = code.id;
        self.page(fill(tr("Segments of {}", "Segmen {}"), &[&code.name]), cx)
            .child(
                h_flex()
                    .gap(SPACE_4)
                    .child(div().size(px(10.)).rounded_full().bg(color))
                    .child(self.note(&fill(tr("{} segments", "{} segmen"), &[&quotes.len()]), cx))
                    .child(
                        Button::new("qual-seg-sub")
                            .label(tr("Include sub-codes", "Termasuk sub-kode"))
                            .xsmall()
                            .ghost()
                            .selected(self.with_sub)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.with_sub = !this.with_sub;
                                cx.notify();
                            })),
                    )
                    .child(filter)
                    .child(div().flex_1())
                    .child(
                        Button::new("qual-split")
                            .label(fill(
                                tr(
                                    "Move {} Ticked to a New Code",
                                    "Pindahkan {} Tercentang ke Kode Baru",
                                ),
                                &[&checked],
                            ))
                            .xsmall()
                            .disabled(checked == 0)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.split_checked(code_id, window, cx)
                            })),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    fn split_checked(&mut self, code: Id, window: &mut Window, cx: &mut Context<Self>) {
        let segs: Vec<Id> = self
            .project
            .segments
            .iter()
            .filter(|s| s.code == code && self.checked.contains(&s.id))
            .map(|s| s.id)
            .collect();
        let base = self
            .project
            .code(code)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        let name = (2..)
            .map(|n| format!("{base} ({n})"))
            .find(|n| self.project.find_code(n).is_none())
            .unwrap_or_default();
        if let Some(new) = self.edit(cx, |p| p.split_code(code, &segs, &name)) {
            self.checked.clear();
            self.code = Some(new);
            self.start_rename(new, window, cx);
        }
    }

    pub(crate) fn render_cases(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let attrs = self.project.attributes.clone();
        let mut header = h_flex()
            .px(SPACE_4)
            .h(px(30.))
            .border_b_1()
            .border_color(t.border_strong)
            .text_size(FONT_SMALL)
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().w(px(160.)).child(tr("Case", "Kasus")));
        for a in &attrs {
            header = header.child(div().w(px(130.)).truncate().child(a.clone()));
        }
        header = header.child(div().w(px(80.)).child(tr("Segments", "Segmen")));
        let mut rows = v_flex().child(header);
        for (i, c) in self.project.cases.iter().enumerate() {
            let id = c.id;
            let n = self
                .project
                .segments
                .iter()
                .filter(|s| self.project.case_of(s) == Some(id))
                .count();
            let active = self.case == Some(id);
            let mut row = h_flex()
                .id(("qual-case", i))
                .px(SPACE_4)
                .h(px(30.))
                .border_b_1()
                .border_color(t.border)
                .text_size(FONT_SMALL)
                .cursor_pointer()
                .when(active, |d| d.bg(t.selected))
                .when(!active, |d| d.hover(|s| s.bg(t.hover)))
                .child(div().w(px(160.)).truncate().child(c.name.clone()));
            for a in &attrs {
                row = row.child(
                    div()
                        .w(px(130.))
                        .truncate()
                        .child(c.attrs.get(a).cloned().unwrap_or_default()),
                );
            }
            row = row
                .child(div().w(px(80.)).child(n.to_string()))
                .on_click(cx.listener(move |this, _, window, cx| this.select_case(id, window, cx)));
            rows = rows.child(row);
        }
        let mut page = self.page(tr("Cases and attributes", "Kasus dan atribut").to_owned(), cx).child(self.note(
            tr(
                "A case is a participant (informant). Click one to edit its attributes; a transcript belongs to the case named after it, an FGD's lines to their speakers.",
                "Kasus adalah partisipan (informan). Klik untuk mengubah atributnya; transkrip menjadi milik kasus bernama sama, baris FGD milik pembicaranya.",
            ),
            cx,
        ));
        page = page.child(rows).child(
            Button::new("qual-case-new")
                .icon(Lucide::Plus)
                .label(tr("New Case", "Kasus Baru"))
                .xsmall()
                .ghost()
                .on_click(cx.listener(|this, _, window, cx| {
                    let base = tr("Informant", "Informan");
                    let name = (1..)
                        .map(|n| format!("{base} {n}"))
                        .find(|n| this.project.find_case(n).is_none())
                        .unwrap_or_default();
                    if let Some(id) = this.edit(cx, |p| Ok(p.case_named(&name))) {
                        this.select_case(id, window, cx);
                    }
                })),
        );
        // Which case each transcript belongs to.
        let mut assign = v_flex().gap(SPACE_2);
        for (i, s) in self.project.sources.iter().enumerate() {
            let sid = s.id;
            let current = if !s.turns.is_empty() {
                tr("Speakers (FGD)", "Pembicara (FGD)").to_owned()
            } else {
                s.case
                    .and_then(|c| self.project.case(c))
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| tr("No case", "Tanpa kasus").to_owned())
            };
            let view = cx.entity().downgrade();
            let cases: Vec<(Id, String)> = self
                .project
                .cases
                .iter()
                .map(|c| (c.id, c.name.clone()))
                .collect();
            assign = assign.child(
                h_flex()
                    .gap(SPACE_4)
                    .text_size(FONT_SMALL)
                    .child(div().w(px(220.)).truncate().child(s.name.clone()))
                    .child(
                        Button::new(("qual-src-case", i))
                            .label(current)
                            .xsmall()
                            .ghost()
                            .dropdown_caret(true)
                            .dropdown_menu(move |mut menu, _, _| {
                                for (id, name) in &cases {
                                    let w = view.clone();
                                    let id = *id;
                                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                                        move |_, _, cx| {
                                            let _ = w.update(cx, |v, cx| {
                                                v.edit(cx, |p| {
                                                    if let Some(s) =
                                                        p.sources.iter_mut().find(|s| s.id == sid)
                                                    {
                                                        s.turns.clear();
                                                    }
                                                    p.set_source_case(sid, Some(id))
                                                });
                                            });
                                        },
                                    ));
                                }
                                menu
                            }),
                    ),
            );
        }
        page.child(
            div()
                .mt(SPACE_6)
                .text_size(FONT_BODY)
                .font_weight(FontWeight::SEMIBOLD)
                .child(tr("Transcripts", "Transkrip")),
        )
        .child(assign)
        .into_any_element()
    }

    /// A table of counts, cells shaded by their value.
    fn matrix_table(&self, m: &Matrix, diagonal: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let max = m
            .cells
            .iter()
            .enumerate()
            .flat_map(|(r, row)| {
                row.iter()
                    .enumerate()
                    .filter(move |(c, _)| !diagonal || *c != r)
                    .map(|(_, v)| *v)
            })
            .max()
            .unwrap_or(0)
            .max(1);
        let cell_w = px(84.);
        let mut header = h_flex()
            .h(px(54.))
            .items_end()
            .border_b_1()
            .border_color(t.border_strong)
            .child(div().w(px(240.)).flex_shrink_0());
        for c in &m.cols {
            header = header.child(
                div()
                    .w(cell_w)
                    .flex_shrink_0()
                    .px(SPACE_2)
                    .pb(SPACE_2)
                    .text_size(FONT_CAPTION)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg_muted)
                    .child(crate::transcript::truncate(c, 22)),
            );
        }
        let mut body = v_flex().child(header);
        for (r, name) in m.rows.iter().enumerate() {
            let code = m.row_ids[r];
            let color = self.color_of(code);
            let mut row = h_flex()
                .h(px(28.))
                .border_b_1()
                .border_color(t.border)
                .child(
                    h_flex()
                        .w(px(240.))
                        .flex_shrink_0()
                        .pl(px(6. + 14. * m.depth[r] as f32))
                        .gap(SPACE_3)
                        .text_size(FONT_SMALL)
                        .child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(color))
                        .child(
                            div()
                                .truncate()
                                .when(m.depth[r] == 0, |d| d.font_weight(FontWeight::SEMIBOLD))
                                .child(name.clone()),
                        ),
                );
            for (c, v) in m.cells[r].iter().enumerate() {
                let diag = diagonal && c == r;
                let share = *v as f32 / max as f32;
                row = row.child(
                    div()
                        .w(cell_w)
                        .h_full()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(FONT_SMALL)
                        .when(*v > 0 && !diag, |d| {
                            d.bg(t.accent.opacity(0.08 + 0.5 * share))
                        })
                        .when(diag, |d| d.text_color(t.fg_dim))
                        .when(*v == 0, |d| d.text_color(t.fg_dim))
                        .child(if *v == 0 && !diag {
                            "·".to_owned()
                        } else {
                            v.to_string()
                        }),
                );
            }
            body = body.child(row);
        }
        div()
            .id("qual-matrix")
            .overflow_x_scroll()
            .child(body)
            .into_any_element()
    }

    pub(crate) fn render_matrix(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let m = self.shown().code_matrix(self.matrix_by, None);
        let by = self.matrix_by;
        let table = if m.rows.is_empty() || m.cols.is_empty() {
            self.note(
                tr(
                    "Code some text first: the matrix counts segments.",
                    "Beri kode pada teks lebih dulu: matriks menghitung segmen.",
                ),
                cx,
            )
            .into_any_element()
        } else {
            self.matrix_table(&m, false, cx)
        };
        self.page(tr("Code matrix", "Matriks kode").to_owned(), cx)
            .child(
                h_flex()
                    .gap(SPACE_3)
                    .child(
                        Button::new("qual-by-case")
                            .label(tr("Code × case", "Kode × kasus"))
                            .xsmall()
                            .ghost()
                            .selected(by == By::Case)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.matrix_by = By::Case;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("qual-by-source")
                            .label(tr("Code × transcript", "Kode × transkrip"))
                            .xsmall()
                            .ghost()
                            .selected(by == By::Source)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.matrix_by = By::Source;
                                cx.notify();
                            })),
                    ),
            )
            .child(self.note(
                tr(
                    "Segments coded per code (sub-codes included) and participant. Export the workbook for Excel.",
                    "Jumlah segmen per kode (termasuk sub-kode) dan partisipan. Ekspor buku kerja untuk Excel.",
                ),
                cx,
            ))
            .child(table)
            .into_any_element()
    }

    pub(crate) fn render_cooccurrence(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let m = self.shown().cooccurrence(None);
        let table = if m.rows.len() < 2 {
            self.note(
                tr("Needs at least two codes.", "Perlu sedikitnya dua kode."),
                cx,
            )
            .into_any_element()
        } else {
            self.matrix_table(&m, true, cx)
        };
        // The pairs that occur together most, as a list (the matrix is wide).
        let t = tokens(cx);
        let mut pairs: Vec<(usize, usize, usize)> = Vec::new();
        for (i, row) in m.cells.iter().enumerate() {
            for (j, &n) in row.iter().enumerate().skip(i + 1) {
                if n > 0 {
                    pairs.push((n, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut top = h_flex().flex_wrap().gap(SPACE_3);
        for &(n, i, j) in pairs.iter().take(12) {
            let (a, b) = (self.color_of(m.row_ids[i]), self.color_of(m.row_ids[j]));
            top = top.child(
                h_flex()
                    .gap(SPACE_3)
                    .px(SPACE_4)
                    .py(SPACE_2)
                    .rounded(RADIUS_MD)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .text_size(FONT_SMALL)
                    .child(div().size(px(8.)).rounded_full().bg(a))
                    .child(m.rows[i].clone())
                    .child(div().text_color(t.fg_dim).child("×"))
                    .child(div().size(px(8.)).rounded_full().bg(b))
                    .child(m.rows[j].clone())
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(n.to_string())),
            );
        }
        self.page(tr("Co-occurrence", "Ko-okurensi").to_owned(), cx)
            .child(self.note(
                tr(
                    "How often two codes cover overlapping text. The diagonal is each code’s own segments.",
                    "Seberapa sering dua kode menandai teks yang tumpang tindih. Diagonal adalah jumlah segmen tiap kode.",
                ),
                cx,
            ))
            .when(!pairs.is_empty(), |d| d.child(top))
            .child(table)
            .into_any_element()
    }

    pub(crate) fn render_words(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let words = self
            .project
            .word_frequencies_where(self.code, 60, &self.filter);
        let title = match self.code.and_then(|c| self.project.code(c)) {
            Some(c) => fill(tr("Words in {}", "Kata dalam {}"), &[&c.name]),
            None => tr("Words in every transcript", "Kata dalam semua transkrip").to_owned(),
        };
        let max = words.first().map_or(1, |w| w.1).max(1) as f32;
        let min = words.last().map_or(1, |w| w.1) as f32;
        let color = self.code.map_or(t.accent, |c| self.color_of(c));
        let mut cloud = h_flex()
            .flex_wrap()
            .gap_x(SPACE_6)
            .gap_y(SPACE_3)
            .items_center()
            .justify_center()
            .p(SPACE_7)
            .rounded(RADIUS_LG)
            .bg(t.surface)
            .border_1()
            .border_color(t.border);
        // Alphabetical, sized by count (a word cloud without overlap).
        let mut sorted = words.clone();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        for (w, n) in &sorted {
            let share = if max > min {
                (*n as f32 - min) / (max - min)
            } else {
                1.0
            };
            let size = 12.0 + 26.0 * share.sqrt();
            cloud = cloud.child(
                div()
                    .text_size(px(size))
                    .when(share > 0.5, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .text_color(if share > 0.25 { color } else { t.fg_muted })
                    .child(w.clone()),
            );
        }
        let mut list = v_flex().gap(px(1.));
        for (i, (w, n)) in words.iter().take(25).enumerate() {
            let share = *n as f32 / max;
            list = list.child(
                h_flex()
                    .gap(SPACE_4)
                    .text_size(FONT_SMALL)
                    .child(
                        div()
                            .w(px(24.))
                            .text_color(t.fg_dim)
                            .child(format!("{}.", i + 1)),
                    )
                    .child(div().w(px(140.)).truncate().child(w.clone()))
                    .child(
                        div()
                            .w(px(200. * share))
                            .h(px(8.))
                            .rounded(px(2.))
                            .bg(color.opacity(0.7)),
                    )
                    .child(div().text_color(t.fg_muted).child(n.to_string())),
            );
        }
        let body = if words.is_empty() {
            self.note(tr("No words yet.", "Belum ada kata."), cx)
                .into_any_element()
        } else {
            v_flex()
                .gap(SPACE_6)
                .child(cloud)
                .child(list)
                .into_any_element()
        };
        self.page(title, cx)
            .child(self.note(
                tr(
                    "Most frequent words of the selected code’s segments (or of every transcript when no code is selected); Indonesian and English stop words and fillers (eh, ya, gitu) left out.",
                    "Kata paling sering dalam segmen kode terpilih (atau semua transkrip bila tidak ada kode terpilih); kata henti bahasa Indonesia dan Inggris serta pengisi (eh, ya, gitu) tidak dihitung.",
                ),
                cx,
            ))
            .child(body)
            .into_any_element()
    }

    pub(crate) fn render_agreement(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = tokens(cx);
        let coders: Vec<(Id, String)> = self
            .project
            .coders
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        let first = self.coders.0.or(coders.first().map(|c| c.0));
        let second = self
            .coders
            .1
            .or(coders.iter().map(|c| c.0).find(|&c| Some(c) != first));
        let pick = |which: usize, current: Option<Id>, cx: &mut Context<Self>| {
            let view = cx.entity().downgrade();
            let list = coders.clone();
            let label = current
                .and_then(|c| list.iter().find(|x| x.0 == c))
                .map(|x| x.1.clone())
                .unwrap_or_default();
            Button::new(("qual-coder", which))
                .label(label)
                .xsmall()
                .ghost()
                .dropdown_caret(true)
                .dropdown_menu(move |mut menu, _, _| {
                    for (id, name) in &list {
                        let w = view.clone();
                        let id = *id;
                        menu = menu.item(PopupMenuItem::new(name.clone()).on_click(
                            move |_, _, cx| {
                                let _ = w.update(cx, |v, cx| {
                                    if which == 0 {
                                        v.coders.0 = Some(id);
                                    } else {
                                        v.coders.1 = Some(id);
                                    }
                                    cx.notify();
                                });
                            },
                        ));
                    }
                    menu
                })
        };
        let a = pick(0, first, cx);
        let b = pick(1, second, cx);
        let mut table = v_flex().child(
            h_flex()
                .h(px(30.))
                .border_b_1()
                .border_color(t.border_strong)
                .text_size(FONT_SMALL)
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().w(px(260.)).child(tr("Code", "Kode")))
                .child(div().w(px(120.)).child(tr("Agreement", "Kesepakatan")))
                .child(div().w(px(80.)).child("Kappa"))
                .child(div().w(px(80.)).child("Alpha"))
                .child(div().w(px(120.)).child(tr("Segments", "Segmen")))
                .child(div().w(px(220.)).child(tr(
                    "Characters: both / only 1 / only 2",
                    "Karakter: keduanya / hanya 1 / hanya 2",
                ))),
        );
        if let (Some(a), Some(b)) = (first, second)
            && a != b
        {
            for ag in self.project.agreement(a, b) {
                let total = ag.code.is_none();
                let kappa = ag.kappa.map_or("–".to_owned(), |k| format!("{k:.2}"));
                let warn = ag.kappa.is_some_and(|k| k < 0.6);
                let alpha = ag.alpha.map_or("–".to_owned(), |k| format!("{k:.2}"));
                let alpha_warn = ag.alpha.is_some_and(|k| k < 0.667);
                let segs = ag.segment_agreement().map_or("–".to_owned(), |k| {
                    format!("{:.0}% ({}/{})", k * 100.0, ag.segments_agreed, ag.segments)
                });
                table = table.child(
                    h_flex()
                        .h(px(28.))
                        .border_b_1()
                        .border_color(t.border)
                        .text_size(FONT_SMALL)
                        .when(total, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(div().w(px(260.)).truncate().child(if total {
                            tr("All codes", "Semua kode").to_owned()
                        } else {
                            ag.name.clone()
                        }))
                        .child(
                            div()
                                .w(px(120.))
                                .child(format!("{:.1}%", ag.agreement * 100.0)),
                        )
                        .child(
                            div()
                                .w(px(80.))
                                .when(warn, |d| d.text_color(t.warning))
                                .child(kappa),
                        )
                        .child(
                            div()
                                .w(px(80.))
                                .when(alpha_warn, |d| d.text_color(t.warning))
                                .child(alpha),
                        )
                        .child(div().w(px(120.)).child(segs))
                        .child(div().w(px(220.)).text_color(t.fg_muted).child(format!(
                            "{} / {} / {}",
                            ag.both, ag.first_only, ag.second_only
                        ))),
                );
            }
        }
        self.page(tr("Agreement between coders", "Kesepakatan antar pengode").to_owned(), cx)
            .child(self.note(
                tr(
                    "Percentage agreement, Cohen’s kappa and Krippendorff’s alpha per code, counted over characters of the transcripts both coders coded (as NVivo’s coding comparison), and segment agreement: segments the other coder coded alike, over at least 90% of the two segments together (as MAXQDA). Kappa under 0.60 and alpha under 0.667 are marked: discuss those codes’ definitions.",
                    "Persentase kesepakatan, kappa Cohen, dan alfa Krippendorff per kode, dihitung per karakter pada transkrip yang dikode kedua pengode (seperti coding comparison NVivo), serta kesepakatan segmen: segmen yang juga dikode sama oleh pengode lain, minimal 90% dari gabungan kedua segmen (seperti MAXQDA). Kappa di bawah 0,60 dan alfa di bawah 0,667 ditandai: diskusikan definisi kode tersebut.",
                ),
                cx,
            ))
            .child(h_flex().gap(SPACE_4).child(a).child(div().child("×")).child(b))
            .child(table)
            .into_any_element()
    }
}
