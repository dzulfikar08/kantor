//! The window's frame: the toolbar (import, code, tabs, export), the left
//! panel (transcripts, the code tree with drag and drop) and the middle.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogDescription, DialogFooter};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::components::section_label;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::{metrics::*, tokens};
use qual_engine::Id;

use crate::{Field, KEY_CONTEXT, PickMode, QualEvent, QualView, Tab};

/// A code dragged in the tree.
#[derive(Clone)]
pub(crate) struct CodeDrag {
    pub id: Id,
    pub label: SharedString,
}

impl Render for CodeDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        div()
            .px(SPACE_4)
            .py(SPACE_2)
            .rounded(RADIUS_SM)
            .bg(t.elevated)
            .border_1()
            .border_color(t.border_strong)
            .text_size(FONT_SMALL)
            .child(self.label.clone())
    }
}

impl Render for QualView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let middle = match self.tab {
            Tab::Transcript => self.render_transcript(window, cx),
            Tab::Search => self.render_search(window, cx),
            Tab::Segments => self.render_segments(window, cx),
            Tab::Cases => self.render_cases(window, cx),
            Tab::Matrix => self.render_matrix(window, cx),
            Tab::Cooccurrence => self.render_cooccurrence(window, cx),
            Tab::Words => self.render_words(window, cx),
            Tab::Agreement => self.render_agreement(window, cx),
            Tab::Map => self.render_map(window, cx),
        };
        // The picker shows over any tab (merge, move, find).
        let picker = if self.tab != Tab::Transcript {
            self.render_picker(cx)
        } else {
            None
        };
        v_flex()
            .id("qual-view")
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_text_key))
            .on_action(cx.listener(|this, _: &crate::Undo, w, cx| this.undo_doc(w, cx)))
            .on_action(cx.listener(|this, _: &crate::Redo, w, cx| this.redo_doc(w, cx)))
            .on_action(cx.listener(|this, _: &crate::Copy, w, cx| this.copy_doc(w, cx)))
            .on_action(cx.listener(|this, _: &crate::Save, w, cx| this.save_doc(w, cx)))
            .on_action(cx.listener(|this, _: &crate::SaveAs, w, cx| this.save_doc_as(w, cx)))
            .size_full()
            .bg(t.bg)
            .text_color(t.fg)
            .text_size(FONT_BODY)
            .child(self.render_toolbar(cx))
            .children(self.filter_open.then(|| self.render_filter_bar(cx)))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_left(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .relative()
                            .child(middle)
                            .children(picker),
                    )
                    .child(self.render_detail(window, cx)),
            )
    }
}

impl QualView {
    pub(crate) fn import_button(
        &self,
        id: &'static str,
        primary: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let b = Button::new(id)
            .icon(Lucide::FilePlus)
            .label(tr("Import", "Impor"))
            .xsmall()
            .dropdown_caret(true);
        let b = if primary { b.primary() } else { b.ghost() };
        b.dropdown_menu(move |menu, _, _| {
            let (a, b, c, d) = (view.clone(), view.clone(), view.clone(), view.clone());
            menu.item(
                PopupMenuItem::new(tr(
                    "Transcripts, PDFs and Pictures…",
                    "Transkrip, PDF, dan Gambar…",
                ))
                .on_click(move |_, window, cx| {
                    let _ = a.update(cx, |v, cx| v.import_files(false, window, cx));
                }),
            )
            .item(
                PopupMenuItem::new(tr(
                    "FGD Transcripts (Speakers as Cases)…",
                    "Transkrip FGD (Pembicara sebagai Kasus)…",
                ))
                .on_click(move |_, window, cx| {
                    let _ = b.update(cx, |v, cx| v.import_files(true, window, cx));
                }),
            )
            .item(
                PopupMenuItem::new(tr(
                    "Open Answers of a Questionnaire (.xlsx, .csv)…",
                    "Jawaban Terbuka Kuesioner (.xlsx, .csv)…",
                ))
                .on_click(move |_, window, cx| {
                    let _ = c.update(cx, |v, cx| v.import_survey(window, cx));
                }),
            )
            .separator()
            .item(
                PopupMenuItem::new(tr(
                    "Merge a Coder’s Copy (.kqual, .qdpx)…",
                    "Gabungkan Salinan Pengode Lain (.kqual, .qdpx)…",
                ))
                .on_click(move |_, window, cx| {
                    let _ = d.update(cx, |v, cx| v.merge_copy(window, cx));
                }),
            )
        })
    }

    fn render_toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let mut tabs = h_flex()
            .gap(SPACE_1)
            .p(SPACE_1)
            .rounded(RADIUS_MD)
            .bg(t.surface);
        let mut all = vec![
            Tab::Transcript,
            Tab::Search,
            Tab::Segments,
            Tab::Cases,
            Tab::Matrix,
            Tab::Cooccurrence,
            Tab::Words,
        ];
        if self.project.coders.len() > 1 {
            all.push(Tab::Agreement);
        }
        all.push(Tab::Map);
        for (i, tab) in all.into_iter().enumerate() {
            let active = self.tab == tab;
            tabs = tabs.child(
                div()
                    .id(("qual-tab", i))
                    .px(SPACE_5)
                    .h(CONTROL_SM)
                    .flex()
                    .items_center()
                    .rounded(RADIUS_SM)
                    .text_size(FONT_SMALL)
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(t.elevated).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| {
                        d.text_color(t.fg_muted).hover(|s| s.bg(t.hover))
                    })
                    .child(tab.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = tab;
                        cx.notify();
                    })),
            );
        }
        let has_sel = self.has_selection();
        let view = cx.entity().downgrade();
        let export = Button::new("qual-export")
            .icon(Lucide::FileDown)
            .label(tr("Export", "Ekspor"))
            .xsmall()
            .ghost()
            .dropdown_caret(true)
            .disabled(self.project.sources.is_empty())
            .dropdown_menu(move |menu, _, _| {
                let (a, b, c, d) = (view.clone(), view.clone(), view.clone(), view.clone());
                menu.item(
                    PopupMenuItem::new(tr(
                        "Report for Chapter 4, Indonesian (.docx)…",
                        "Laporan Bab 4, Bahasa Indonesia (.docx)…",
                    ))
                    .on_click(move |_, window, cx| {
                        let _ = a.update(cx, |v, cx| {
                            v.export_report(qual_engine::Lang::Id, window, cx)
                        });
                    }),
                )
                .item(
                    PopupMenuItem::new(tr(
                        "Report for Chapter 4, English (.docx)…",
                        "Laporan Bab 4, Bahasa Inggris (.docx)…",
                    ))
                    .on_click(move |_, window, cx| {
                        let _ = b.update(cx, |v, cx| {
                            v.export_report(qual_engine::Lang::En, window, cx)
                        });
                    }),
                )
                .item(
                    PopupMenuItem::new(tr(
                        "Codebook and Matrices (.xlsx)…",
                        "Buku Kode dan Matriks (.xlsx)…",
                    ))
                    .on_click(move |_, window, cx| {
                        let _ = c.update(cx, |v, cx| v.export_workbook(window, cx));
                    }),
                )
                .separator()
                .item(
                    PopupMenuItem::new(tr(
                        "REFI-QDA Project for NVivo, ATLAS.ti, MAXQDA (.qdpx)…",
                        "Proyek REFI-QDA untuk NVivo, ATLAS.ti, MAXQDA (.qdpx)…",
                    ))
                    .on_click(move |_, window, cx| {
                        let _ = d.update(cx, |v, cx| v.export_qdpx(window, cx));
                    }),
                )
            });
        h_flex()
            .h(px(44.))
            .px(SPACE_5)
            .gap(SPACE_4)
            .border_b_1()
            .border_color(t.border)
            .bg(t.chrome)
            .child(self.import_button("qual-import", false, cx))
            .child(
                Button::new("qual-code-btn")
                    .icon(Lucide::Highlighter)
                    .label(tr("Code", "Beri Kode"))
                    .xsmall()
                    .when(has_sel, |b| b.primary())
                    .when(!has_sel, |b| b.ghost())
                    .disabled(!has_sel)
                    .tooltip(tr(
                        "Code the selected text (C)",
                        "Beri kode pada teks terpilih (C)",
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.tab = Tab::Transcript;
                        this.open_picker(PickMode::Apply, window, cx)
                    })),
            )
            .child(
                Button::new("qual-highlight")
                    .label(tr("Highlight", "Sorot"))
                    .xsmall()
                    .ghost()
                    .selected(self.highlight)
                    .tooltip(tr(
                        "Tint coded text with its code’s colour",
                        "Warnai teks berkode dengan warna kodenya",
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.highlight = !this.highlight;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("qual-suggest")
                    .icon(Lucide::Sparkles)
                    .label(tr("Suggest Codes", "Sarankan Kode"))
                    .xsmall()
                    .ghost()
                    .disabled(self.project.sources.is_empty())
                    .tooltip(tr(
                        "Paparan AI suggests codes for this transcript (or the selection); you accept or reject each",
                        "Paparan AI menyarankan kode untuk transkrip ini (atau pilihan); Anda menerima atau menolak tiap saran",
                    ))
                    .on_click(cx.listener(|this, _, window, cx| this.suggest_codes(window, cx))),
            )
            .child(
                Button::new("qual-filter")
                    .icon(Lucide::Funnel)
                    .label(if self.filter.is_empty() {
                        tr("Filter", "Filter").to_owned()
                    } else {
                        fill(
                            tr("Filter ({})", "Filter ({})"),
                            &[&(self.filter.conditions.len()
                                + usize::from(!self.filter.coders.is_empty())
                                + self.filter.sets.len())],
                        )
                    })
                    .xsmall()
                    .ghost()
                    .selected(self.filter_open || !self.filter.is_empty())
                    .tooltip(tr(
                        "Show some coders’ coding or some cases only",
                        "Tampilkan pengodean pengode atau kasus tertentu saja",
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.filter_open = !this.filter_open;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(tabs)
            .child(div().flex_1())
            .child(export)
    }

    /// Coders to show and case conditions, under the toolbar.
    fn render_filter_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let mut coders = h_flex().gap(SPACE_2);
        for (i, c) in self.project.coders.iter().enumerate() {
            let id = c.id;
            let on = self.filter.coders.is_empty() || self.filter.coders.contains(&id);
            coders = coders.child(
                Button::new(("qual-filter-coder", i))
                    .label(c.name.clone())
                    .xsmall()
                    .ghost()
                    .selected(on)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_coder(id, cx))),
            );
        }
        let mut sets = h_flex().gap(SPACE_2);
        for (i, s) in self.project.sets.iter().enumerate() {
            let id = s.id;
            sets = sets.child(
                Button::new(("qual-filter-set", i))
                    .label(s.name.clone())
                    .xsmall()
                    .ghost()
                    .selected(self.filter.sets.contains(&id))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_set_filter(id, cx))),
            );
        }
        let has_sets = !self.project.sets.is_empty();
        let attrs = self.project.attributes.join(", ");
        h_flex()
            .h(px(40.))
            .px(SPACE_5)
            .gap(SPACE_4)
            .border_b_1()
            .border_color(t.border)
            .bg(t.surface)
            .text_size(FONT_SMALL)
            .child(div().text_color(t.fg_muted).child(tr("Coders", "Pengode")))
            .child(coders)
            .child(div().w(px(1.)).h(px(20.)).bg(t.border))
            .when(has_sets, |d| {
                d.child(div().text_color(t.fg_muted).child(tr("Sets", "Himpunan")))
                    .child(sets)
                    .child(div().w(px(1.)).h(px(20.)).bg(t.border))
            })
            .child(div().text_color(t.fg_muted).child(tr("Cases", "Kasus")))
            .child(
                div()
                    .w(px(320.))
                    .child(Input::new(&self.filter_input).xsmall()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(FONT_CAPTION)
                    .text_color(t.fg_dim)
                    .child(if attrs.is_empty() {
                        tr(
                            "Give cases attributes in the Cases tab to filter by them.",
                            "Beri atribut pada kasus di tab Kasus untuk menyaring menurutnya.",
                        )
                        .to_owned()
                    } else {
                        fill(tr("Attributes: {}", "Atribut: {}"), &[&attrs])
                    }),
            )
            .child(
                Button::new("qual-filter-clear")
                    .label(tr("Show All", "Tampilkan Semua"))
                    .xsmall()
                    .ghost()
                    .disabled(self.filter.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.clear_filter(window, cx))),
            )
            .into_any_element()
    }

    fn render_left(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        // Transcripts.
        let mut sources = v_flex().gap(px(1.));
        for (i, s) in self.project.sources.iter().enumerate() {
            let id = s.id;
            let active = self.source == Some(id) && self.tab == Tab::Transcript;
            let n = self
                .project
                .segments
                .iter()
                .filter(|x| x.source == id)
                .count();
            let icon = match s.kind {
                qual_engine::SourceKind::Survey => Lucide::ListChecks,
                qual_engine::SourceKind::Picture => Lucide::ImagePlus,
                _ => Lucide::FileText,
            };
            let renaming = self
                .renaming
                .as_ref()
                .filter(|f| f.target == id)
                .map(|f| f.input.clone());
            let view = cx.entity().downgrade();
            let row = h_flex()
                .id(("qual-src", i))
                .h(px(28.))
                .px(SPACE_4)
                .gap(SPACE_3)
                .rounded(RADIUS_SM)
                .cursor_pointer()
                .when(active, |d| d.bg(t.selected))
                .when(!active, |d| d.hover(|s| s.bg(t.hover)))
                .child(
                    gpui_kit::component::Icon::new(icon)
                        .with_size(ICON_SM)
                        .text_color(t.fg_muted),
                )
                .child(match renaming {
                    Some(input) => div()
                        .flex_1()
                        .child(Input::new(&input).xsmall())
                        .into_any_element(),
                    None => div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(FONT_SMALL)
                        .child(s.name.clone())
                        .into_any_element(),
                })
                .child(
                    div()
                        .text_size(FONT_CAPTION)
                        .text_color(t.fg_dim)
                        .child(n.to_string()),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.select_source(id, cx)))
                .context_menu(move |menu, window, cx| source_menu(menu, &view, id, window, cx));
            sources = sources.child(row);
        }
        // Codes.
        let mut tree = v_flex().gap(px(1.));
        let rows = self.project.tree();
        let mut hidden_below: Option<usize> = None;
        for (i, (id, depth)) in rows.into_iter().enumerate() {
            if let Some(d) = hidden_below {
                if depth > d {
                    continue;
                }
                hidden_below = None;
            }
            let Some(code) = self.project.code(id) else {
                continue;
            };
            let kids = !self.project.children(Some(id)).is_empty();
            let collapsed = self.collapsed.contains(&id);
            if kids && collapsed {
                hidden_below = Some(depth);
            }
            let n = self.project.code_counts(id).segments;
            let active = self.code == Some(id) && self.segment.is_none();
            let color = crate::hex_color(&code.color);
            let name: SharedString = code.name.clone().into();
            let renaming = self
                .renaming
                .as_ref()
                .filter(|f| f.target == id)
                .map(|f| f.input.clone());
            let view = cx.entity().downgrade();
            let drag = CodeDrag {
                id,
                label: name.clone(),
            };
            let border = t.accent;
            let row = h_flex()
                .id(("qual-code", i))
                .h(px(28.))
                .pl(px(6. + 16. * depth as f32))
                .pr(SPACE_4)
                .gap(SPACE_2)
                .rounded(RADIUS_SM)
                .cursor_pointer()
                .when(active, |d| d.bg(t.selected))
                .when(!active, |d| d.hover(|s| s.bg(t.hover)))
                .child(
                    div()
                        .id(("qual-code-fold", i))
                        .w(px(14.))
                        .flex()
                        .justify_center()
                        .when(kids, |d| {
                            d.child(
                                gpui_kit::component::Icon::new(if collapsed {
                                    Lucide::ChevronRight
                                } else {
                                    Lucide::ChevronDown
                                })
                                .with_size(ICON_SM)
                                .text_color(t.fg_muted),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if !this.collapsed.remove(&id) {
                                        this.collapsed.insert(id);
                                    }
                                    cx.stop_propagation();
                                    cx.notify();
                                },
                            ))
                        }),
                )
                .child(div().size(px(10.)).flex_shrink_0().rounded_full().bg(color))
                .child(match renaming {
                    Some(input) => div()
                        .flex_1()
                        .child(Input::new(&input).xsmall())
                        .into_any_element(),
                    None => div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(FONT_SMALL)
                        .when(depth == 0, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(name.clone())
                        .into_any_element(),
                })
                .child(
                    div()
                        .text_size(FONT_CAPTION)
                        .text_color(t.fg_dim)
                        .child(n.to_string()),
                )
                .on_drag(drag, |d: &CodeDrag, _, _, cx| cx.new(|_| d.clone()))
                .drag_over::<CodeDrag>(move |s, _, _, _| s.border_1().border_color(border))
                .on_drop(cx.listener(move |this, d: &CodeDrag, _, cx| {
                    if d.id != id {
                        this.edit(cx, |p| p.move_code(d.id, Some(id), None));
                        this.collapsed.remove(&id);
                    }
                }))
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    this.code = Some(id);
                    this.segment = None;
                    if ev.click_count() >= 2 {
                        this.start_rename(id, window, cx);
                    } else {
                        this.select_code_fields(window, cx);
                    }
                    cx.notify();
                }))
                .context_menu(move |menu, window, cx| code_menu(menu, &view, id, window, cx));
            tree = tree.child(row);
        }
        if self.project.codes.is_empty() {
            tree = tree.child(
                div()
                    .px(SPACE_4)
                    .py(SPACE_3)
                    .text_size(FONT_SMALL)
                    .text_color(t.fg_dim)
                    .child(tr(
                        "No codes yet. Select text in a transcript and press C, or add a code with +.",
                        "Belum ada kode. Pilih teks di transkrip lalu tekan C, atau tambah kode dengan +.",
                    )),
            );
        }
        let border = t.accent;
        v_flex()
            .id("qual-left")
            .w(px(260.))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(t.border)
            .bg(t.surface)
            .overflow_y_scroll()
            .track_scroll(&self.left_scroll)
            .p(SPACE_4)
            .gap(SPACE_3)
            .child(
                h_flex()
                    .child(div().flex_1().child(section_label(tr("Transcripts", "Transkrip"), cx)))
                    .child(
                        div()
                            .text_size(FONT_CAPTION)
                            .text_color(t.fg_dim)
                            .child(self.project.sources.len().to_string()),
                    ),
            )
            .child(sources)
            .child(
                h_flex()
                    .id("qual-codes-head")
                    .mt(SPACE_5)
                    .rounded(RADIUS_SM)
                    .child(div().flex_1().child(section_label(tr("Codes and themes", "Kode dan tema"), cx)))
                    .child(
                        Button::new("qual-find-code")
                            .icon(Lucide::Search)
                            .xsmall()
                            .ghost()
                            .tooltip(tr("Find a code", "Cari kode"))
                            .on_click(cx.listener(|this, _, window, cx| this.open_picker(PickMode::Find, window, cx))),
                    )
                    .child(
                        Button::new("qual-new-code")
                            .icon(Lucide::Plus)
                            .xsmall()
                            .ghost()
                            .tooltip(tr("New code", "Kode baru"))
                            .on_click(cx.listener(|this, _, window, cx| this.new_code(None, window, cx))),
                    )
                    // Dropped on the heading: back to the top level.
                    .drag_over::<CodeDrag>(move |s, _, _, _| s.bg(border.opacity(0.15)))
                    .on_drop(cx.listener(|this, d: &CodeDrag, _, cx| {
                        this.edit(cx, |p| p.move_code(d.id, None, None));
                    })),
            )
            .child(tree)
            .child(
                div()
                    .mt(SPACE_3)
                    .text_size(FONT_CAPTION)
                    .text_color(t.fg_dim)
                    .child(tr(
                        "Drag a code onto another to group it; onto the heading to make it a theme.",
                        "Seret kode ke kode lain untuk mengelompokkan; ke judul untuk menjadikannya tema.",
                    )),
            )
            .child(self.sets_section(cx))
    }

    /// Add a code (under `parent`) and rename it in place.
    pub(crate) fn new_code(
        &mut self,
        parent: Option<Id>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let base = tr("New code", "Kode baru");
        let name = (1..)
            .map(|n| {
                if n == 1 {
                    base.to_owned()
                } else {
                    format!("{base} {n}")
                }
            })
            .find(|n| {
                !self.project.codes.iter().any(|c| {
                    c.parent == parent
                        && qual_engine::model::fold(&c.name) == qual_engine::model::fold(n)
                })
            })
            .unwrap_or_default();
        if let Some(id) = self.edit(cx, |p| p.add_code(&name, parent)) {
            if let Some(p) = parent {
                self.collapsed.remove(&p);
            }
            self.code = Some(id);
            self.segment = None;
            self.start_rename(id, window, cx);
        }
    }

    /// Rename a code (or a transcript) in the left panel.
    pub(crate) fn start_rename(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let name = self
            .project
            .code(id)
            .map(|c| c.name.clone())
            .or_else(|| self.project.source(id).map(|s| s.name.clone()))
            .unwrap_or_default();
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(name, window, cx);
            s
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            move |this, input, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let v = input.read(cx).value().to_string();
                    this.renaming = None;
                    if this.project.code(id).is_some_and(|c| c.name != v.trim()) {
                        this.edit(cx, |p| p.rename_code(id, &v));
                        this.name_field = None;
                        this.select_code_fields(window, cx);
                    } else if this.project.source(id).is_some_and(|s| s.name != v.trim()) {
                        this.edit(cx, |p| p.rename_source(id, &v));
                    }
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        window.focus(&this.focus, cx);
                    }
                    cx.notify();
                }
            },
        );
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        self.renaming = Some(Field {
            target: id,
            input,
            _sub: sub,
        });
        cx.notify();
    }

    pub(crate) fn confirm_delete_code(
        &mut self,
        id: Id,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(code) = self.project.code(id) else {
            return;
        };
        let tree = self.project.subtree(id);
        let segs = self
            .project
            .segments
            .iter()
            .filter(|s| tree.contains(&s.code))
            .count();
        let title: SharedString = fill(tr("Delete “{}”?", "Hapus “{}”?"), &[&code.name]).into();
        let detail: SharedString = fill(
            tr(
                "Its {} sub-codes and {} coded segments go too. Undo brings them back.",
                "{} sub-kode dan {} segmen berkodenya ikut terhapus. Urungkan mengembalikannya.",
            ),
            &[&(tree.len() - 1), &segs],
        )
        .into();
        let view = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let v = view.clone();
            dialog
                .w(px(420.))
                .title(title.clone())
                .child(DialogDescription::new().child(detail.clone()))
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("qual-del-cancel")
                                .label(tr("Cancel", "Batal"))
                                .ghost()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("qual-del-ok")
                                .label(tr("Delete", "Hapus"))
                                .danger()
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    let _ = v.update(cx, |this, cx| {
                                        this.edit(cx, |p| p.delete_code(id));
                                    });
                                }),
                        ),
                )
        });
    }
}

fn source_menu(
    menu: gpui_kit::component::menu::PopupMenu,
    view: &WeakEntity<QualView>,
    id: Id,
    _: &mut Window,
    cx: &mut Context<gpui_kit::component::menu::PopupMenu>,
) -> gpui_kit::component::menu::PopupMenu {
    let file = view
        .upgrade()
        .and_then(|v| {
            let v = v.read(cx);
            let src = v.project.source(id)?;
            match &v.path {
                Some(p) => qual_engine::source_file(p, src),
                None => src.path.as_ref().map(std::path::PathBuf::from),
            }
        })
        .filter(|p| p.exists());
    let (a, b, c, d, e) = (
        view.clone(),
        view.clone(),
        view.clone(),
        view.clone(),
        view.clone(),
    );
    let mut menu = menu
        .item(
            PopupMenuItem::new(tr("Rename", "Ganti Nama")).on_click(move |_, window, cx| {
                let _ = a.update(cx, |v, cx| v.start_rename(id, window, cx));
            }),
        )
        .item(
            PopupMenuItem::new(tr(
                "Speakers as Cases (FGD)",
                "Pembicara sebagai Kasus (FGD)",
            ))
            .on_click(move |_, _, cx| {
                let _ = b.update(cx, |v, cx| {
                    let n = v.edit(cx, |p| Ok(p.speakers_to_cases(id))).unwrap_or(0);
                    v.status = if n == 0 {
                        tr(
                            "No speaker labels found (lines starting with “Name:”)",
                            "Label pembicara tidak ditemukan (baris diawali “Nama:”)",
                        )
                        .into()
                    } else {
                        fill(
                            tr(
                                "{} speakers are now cases",
                                "{} pembicara kini menjadi kasus",
                            ),
                            &[&n],
                        )
                        .into()
                    };
                });
            }),
        )
        .item(
            PopupMenuItem::new(tr("Memo on Transcript…", "Memo pada Transkrip…")).on_click(
                move |_, window, cx| {
                    let _ = c.update(cx, |v, cx| {
                        v.code = None;
                        v.segment = None;
                        v.start_memo(qual_engine::MemoTarget::Source(id), window, cx)
                    });
                },
            ),
        );
    let (f1, f2, f3, f4) = (view.clone(), view.clone(), view.clone(), view.clone());
    let has_media = view.upgrade().is_some_and(|v| {
        v.read(cx)
            .project
            .source(id)
            .is_some_and(|s| s.media.is_some())
    });
    menu = menu
        .item(
            PopupMenuItem::new(tr("Add to Set…", "Masukkan ke Himpunan…")).on_click(
                move |_, window, cx| {
                    let _ = f1.update(cx, |v, cx| {
                        v.open_picker(PickMode::ToSet(qual_engine::Item::Source(id)), window, cx)
                    });
                },
            ),
        )
        .item(
            PopupMenuItem::new(tr("Link…", "Tautkan…")).on_click(move |_, window, cx| {
                let _ = f2.update(cx, |v, cx| {
                    v.open_picker(PickMode::Link(qual_engine::Item::Source(id)), window, cx)
                });
            }),
        )
        .item(
            PopupMenuItem::new(if has_media {
                tr("Link Another Recording…", "Tautkan Rekaman Lain…")
            } else {
                tr(
                    "Link a Recording (Audio, Video)…",
                    "Tautkan Rekaman (Audio, Video)…",
                )
            })
            .on_click(move |_, window, cx| {
                let _ = f3.update(cx, |v, cx| v.link_recording(id, window, cx));
            }),
        );
    if has_media {
        menu = menu.item(
            PopupMenuItem::new(tr("Forget the Recording", "Lupakan Rekaman")).on_click(
                move |_, _, cx| {
                    let _ = f4.update(cx, |v, cx| {
                        v.edit(cx, |p| p.set_media(id, None));
                    });
                },
            ),
        );
    }
    if let Some(f) = file {
        let f2 = f.clone();
        let w = view.clone();
        menu = menu
            .item(
                PopupMenuItem::new(tr("Read the File Again", "Baca Ulang Berkas")).on_click(
                    move |_, _, cx| {
                        let _ = w.update(cx, |v, cx| v.reread_source(id, &f2, cx));
                    },
                ),
            )
            .item(
                PopupMenuItem::new(tr("Open the Original File", "Buka Berkas Asli")).on_click(
                    move |_, _, cx| {
                        let _ = d.update(cx, |_, cx| cx.emit(QualEvent::Open(f.clone())));
                    },
                ),
            );
    }
    menu.separator().item(
        PopupMenuItem::new(tr("Remove from Project", "Keluarkan dari Proyek")).on_click(
            move |_, _, cx| {
                let _ = e.update(cx, |v, cx| {
                    v.edit(cx, |p| {
                        p.remove_source(id);
                        Ok(())
                    });
                });
            },
        ),
    )
}

fn code_menu(
    menu: gpui_kit::component::menu::PopupMenu,
    view: &WeakEntity<QualView>,
    id: Id,
    _: &mut Window,
    _: &mut Context<gpui_kit::component::menu::PopupMenu>,
) -> gpui_kit::component::menu::PopupMenu {
    let v = |f: fn(&mut QualView, Id, &mut Window, &mut Context<QualView>)| {
        let w = view.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = w.update(cx, |this, cx| f(this, id, window, cx));
        }
    };
    menu.item(
        PopupMenuItem::new(tr("New Sub-code", "Sub-kode Baru"))
            .on_click(v(|this, id, w, cx| this.new_code(Some(id), w, cx))),
    )
    .item(
        PopupMenuItem::new(tr("Rename", "Ganti Nama"))
            .on_click(v(|this, id, w, cx| this.start_rename(id, w, cx))),
    )
    .item(
        PopupMenuItem::new(tr("Segments", "Segmen")).on_click(v(|this, id, w, cx| {
            this.code = Some(id);
            this.segment = None;
            this.tab = Tab::Segments;
            this.select_code_fields(w, cx);
            cx.notify();
        })),
    )
    .item(
        PopupMenuItem::new(tr("Memo on Code…", "Memo pada Kode…")).on_click(v(
            |this, id, w, cx| {
                this.code = Some(id);
                this.segment = None;
                this.select_code_fields(w, cx);
                this.start_memo(qual_engine::MemoTarget::Code(id), w, cx);
            },
        )),
    )
    .item(
        PopupMenuItem::new(tr("Link…", "Tautkan…")).on_click(v(|this, id, w, cx| {
            this.code = Some(id);
            this.segment = None;
            this.open_picker(PickMode::Link(qual_engine::Item::Code(id)), w, cx)
        })),
    )
    .item(
        PopupMenuItem::new(tr(
            "Show on the Map with Related Items",
            "Tampilkan di Peta dengan Item Terkait",
        ))
        .on_click(v(|this, id, _, cx| {
            this.map_put(qual_engine::Item::Code(id), true, cx);
        })),
    )
    .separator()
    .item(
        PopupMenuItem::new(tr("Merge Into…", "Gabung ke…")).on_click(v(|this, id, w, cx| {
            this.tab = Tab::Transcript;
            this.open_picker(PickMode::MergeInto(id), w, cx)
        })),
    )
    .item(
        PopupMenuItem::new(tr("Move Under…", "Pindah ke…")).on_click(v(|this, id, w, cx| {
            this.tab = Tab::Transcript;
            this.open_picker(PickMode::MoveUnder(id), w, cx)
        })),
    )
    .item(
        PopupMenuItem::new(tr("Move Up", "Naikkan"))
            .on_click(v(|this, id, _, cx| this.shift_code(id, -1, cx))),
    )
    .item(
        PopupMenuItem::new(tr("Move Down", "Turunkan"))
            .on_click(v(|this, id, _, cx| this.shift_code(id, 1, cx))),
    )
    .item(
        PopupMenuItem::new(tr(
            "Make a Theme (Top Level)",
            "Jadikan Tema (Tingkat Teratas)",
        ))
        .on_click(v(|this, id, _, cx| {
            this.edit(cx, |p| p.move_code(id, None, None));
        })),
    )
    .separator()
    .item(
        PopupMenuItem::new(tr("Delete…", "Hapus…"))
            .on_click(v(|this, id, w, cx| this.confirm_delete_code(id, w, cx))),
    )
}

impl QualView {
    /// Move a code up or down among its siblings.
    fn shift_code(&mut self, id: Id, by: i32, cx: &mut Context<Self>) {
        let Some(parent) = self.project.code(id).map(|c| c.parent) else {
            return;
        };
        let sib = self.project.children(parent);
        let Some(i) = sib.iter().position(|&c| c == id) else {
            return;
        };
        let j = i as i32 + by;
        if j < 0 || j as usize >= sib.len() {
            return;
        }
        // Siblings without this code: the new index is j.
        self.edit(cx, |p| p.move_code(id, parent, Some(j as usize)));
    }
}
