//! The right panel: the selected segment (its quote, where it is, recode,
//! uncode, its memos), the selected code (name, colour, codebook
//! description, counts, memos, merge, move), the selected case (name and
//! attributes) or the project (counts, coder, memos).

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::components::section_label;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::{metrics::*, tokens};
use qual_engine::{Id, Item, MemoTarget, PALETTE};

use crate::{Field, PickMode, QualView, Tab};

impl QualView {
    /// Make the right panel's fields for the selected code (or case).
    pub(crate) fn select_code_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(code) = self.code.and_then(|c| self.project.code(c)).cloned() else {
            self.name_field = None;
            self.desc_field = None;
            return;
        };
        if self
            .name_field
            .as_ref()
            .is_some_and(|f| f.target == code.id)
        {
            return;
        }
        let name = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(code.name.clone(), window, cx);
            s
        });
        let id = code.id;
        let sub = cx.subscribe_in(&name, window, move |this, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let v = input.read(cx).value().to_string();
                if this.project.code(id).is_some_and(|c| c.name != v.trim()) {
                    this.edit(cx, |p| p.rename_code(id, &v));
                }
            }
        });
        self.name_field = Some(Field {
            target: id,
            input: name,
            _sub: sub,
        });
        let desc = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx)
                .auto_grow(3, 10)
                .placeholder(tr(
                    "What the code means and when to use it (codebook)",
                    "Arti kode dan kapan dipakai (buku kode)",
                ));
            s.set_value(code.description.clone(), window, cx);
            s
        });
        let sub = cx.subscribe_in(&desc, window, move |this, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Blur) {
                let v = input.read(cx).value().to_string();
                if this
                    .project
                    .code(id)
                    .is_some_and(|c| c.description != v.trim())
                {
                    this.edit(cx, |p| p.set_code_description(id, &v));
                }
            }
        });
        self.desc_field = Some(Field {
            target: id,
            input: desc,
            _sub: sub,
        });
        self.memo_field = None;
    }

    /// Open a memo editor for `target` in the right panel.
    pub(crate) fn start_memo(
        &mut self,
        target: MemoTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 12)
                .placeholder(tr(
                    "Write a memo (Ctrl+Enter to add)",
                    "Tulis memo (Ctrl+Enter untuk menambah)",
                ))
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            move |this, input, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter {
                    secondary: true, ..
                } = ev
                {
                    let text = input.read(cx).value().to_string();
                    this.add_memo(target, text, cx);
                    this.memo_field = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }
            },
        );
        input.update(cx, |s, cx| s.focus(window, cx));
        let id = match target {
            MemoTarget::Code(c)
            | MemoTarget::Segment(c)
            | MemoTarget::Source(c)
            | MemoTarget::Case(c) => c,
            MemoTarget::Project => 0,
        };
        self.memo_field = Some(Field {
            target: id,
            input,
            _sub: sub,
        });
        self.memo_target = Some(target);
        cx.notify();
    }

    fn save_memo_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(f), Some(target)) = (self.memo_field.take(), self.memo_target) else {
            return;
        };
        let text = f.input.read(cx).value().to_string();
        self.add_memo(target, text, cx);
        window.focus(&self.focus, cx);
    }

    /// Fields for a case's name and attributes.
    pub(crate) fn select_case(&mut self, case: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.case = Some(case);
        self.code = None;
        self.segment = None;
        let Some(c) = self.project.case(case).cloned() else {
            return;
        };
        let name = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(c.name.clone(), window, cx);
            s
        });
        let sub = cx.subscribe_in(&name, window, move |this, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let v = input.read(cx).value().to_string();
                if this.project.case(case).is_some_and(|c| c.name != v.trim()) {
                    this.edit(cx, |p| p.rename_case(case, &v));
                }
            }
        });
        self.name_field = Some(Field {
            target: case,
            input: name,
            _sub: sub,
        });
        self.attr_fields.clear();
        for key in self.project.attributes.clone() {
            let value = c.attrs.get(&key).cloned().unwrap_or_default();
            let input = cx.new(|cx| {
                let mut s = InputState::new(window, cx);
                s.set_value(value, window, cx);
                s
            });
            let k = key.clone();
            let sub = cx.subscribe_in(
                &input,
                window,
                move |this, input, ev: &InputEvent, _, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        let v = input.read(cx).value().to_string();
                        let old = this
                            .project
                            .case(case)
                            .and_then(|c| c.attrs.get(&k).cloned())
                            .unwrap_or_default();
                        if old != v.trim() {
                            this.edit(cx, |p| p.set_attr(case, &k, &v));
                        }
                    }
                },
            );
            self.attr_fields.push((
                key,
                Field {
                    target: case,
                    input,
                    _sub: sub,
                },
            ));
        }
        self.new_attr = Some(cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("New attribute (e.g. Role)", "Atribut baru (mis. Peran)"))
        }));
        cx.notify();
    }

    fn add_attribute(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(case), Some(input)) = (self.case, self.new_attr.clone()) else {
            return;
        };
        let name = input.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        // An attribute every case has (empty until filled in).
        if self
            .edit(cx, |p| {
                if !p
                    .attributes
                    .iter()
                    .any(|a| qual_engine::model::fold(a) == qual_engine::model::fold(&name))
                {
                    p.attributes.push(name.clone());
                }
                Ok(())
            })
            .is_some()
        {
            self.select_case(case, window, cx);
        }
    }

    pub(crate) fn render_detail(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A code chosen by a command that had no window (a new code from
        // the picker): its fields now.
        let case_view = matches!(self.tab, Tab::Cases | Tab::Map) && self.case.is_some();
        if !case_view
            && self.segment.is_none()
            && let Some(code) = self.code
            && self.name_field.as_ref().is_none_or(|f| f.target != code)
        {
            self.select_code_fields(window, cx);
        }
        let t = tokens(cx);
        let body = if self.set.is_some() && self.segment.is_none() && self.code.is_none() {
            self.render_set_detail(cx)
        } else if let Some(seg) = self.segment.and_then(|s| self.project.segment(s)).cloned() {
            self.render_segment_detail(seg.id, cx)
        } else if case_view {
            self.render_case_detail(cx)
        } else if self.code.is_some() {
            self.render_code_detail(cx)
        } else {
            self.render_project_detail(cx)
        };
        let suggestions = self.render_suggestions(cx);
        div()
            .id("qual-detail")
            .w(px(300.))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(t.border)
            .bg(t.surface)
            .overflow_y_scroll()
            .track_scroll(&self.right_scroll)
            .children(suggestions)
            .child(body)
            .into_any_element()
    }

    /// Accept (code) or reject suggestions; `None`: all of them.
    pub(crate) fn decide_suggestions(
        &mut self,
        ids: Option<Vec<Id>>,
        accept: bool,
        cx: &mut Context<Self>,
    ) {
        let ids = ids.unwrap_or_else(|| self.project.suggestions.iter().map(|g| g.id).collect());
        let n = ids.len();
        let done = self.edit(cx, |p| {
            let mut segs = Vec::new();
            for id in &ids {
                if accept {
                    segs.push(p.accept_suggestion(*id)?);
                } else {
                    p.reject_suggestion(*id)?;
                }
            }
            Ok(segs)
        });
        let Some(segs) = done else { return };
        let (accepted, rejected) = if accept {
            (ids.clone(), Vec::new())
        } else {
            (Vec::new(), ids.clone())
        };
        cx.emit(crate::QualEvent::Reviewed { accepted, rejected });
        // The last segment coded is the one in focus.
        if let Some(&seg) = segs.last() {
            self.segment = Some(seg);
            self.code = self.project.segment(seg).map(|s| s.code);
            self.selection = None;
        }
        self.status = match (accept, n) {
            (true, 1) => tr("Suggestion coded", "Saran diberi kode").to_owned(),
            (false, 1) => tr("Suggestion rejected", "Saran ditolak").to_owned(),
            (true, _) => fill(tr("{} suggestions coded", "{} saran diberi kode"), &[&n]),
            (false, _) => fill(tr("{} suggestions rejected", "{} saran ditolak"), &[&n]),
        }
        .into();
    }

    /// Code suggestions waiting for the user, at the panel's top.
    fn render_suggestions(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.project.suggestions.is_empty() {
            return None;
        }
        let t = tokens(cx);
        let mut list: Vec<&qual_engine::suggest::Suggestion> =
            self.project.suggestions.iter().collect();
        // This transcript's first.
        list.sort_by_key(|g| (Some(g.source) != self.source, g.source, g.start));
        let mut col = v_flex().gap(SPACE_3);
        for (i, g) in list.iter().enumerate().take(30) {
            let id = g.id;
            let (src, range) = (g.source, g.range());
            let text: String = self
                .project
                .source(g.source)
                .map(|s| s.slice(g.range()).chars().take(140).collect())
                .unwrap_or_default();
            let color = self
                .project
                .find_code(&g.code)
                .map_or(t.accent, |c| self.color_of(c));
            let new_code = self.project.find_code(&g.code).is_none();
            col = col.child(
                v_flex()
                    .id(("qual-sugg", i))
                    .gap(SPACE_2)
                    .p(SPACE_4)
                    .rounded(RADIUS_MD)
                    .bg(t.elevated)
                    .border_1()
                    .border_color(t.border)
                    .cursor_pointer()
                    .child(
                        h_flex()
                            .gap(SPACE_3)
                            .text_size(FONT_SMALL)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(color))
                            .child(div().flex_1().min_w_0().truncate().child(g.code.clone()))
                            .when(new_code, |d| {
                                d.child(
                                    div()
                                        .text_size(FONT_CAPTION)
                                        .text_color(t.fg_dim)
                                        .child(tr("new code", "kode baru")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_size(FONT_SMALL)
                            .child(qual_engine::report::quoted(&text, 140)),
                    )
                    .when(!g.reason.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(FONT_CAPTION)
                                .text_color(t.fg_muted)
                                .child(g.reason.clone()),
                        )
                    })
                    .child(
                        h_flex()
                            .gap(SPACE_2)
                            .child(
                                Button::new(("qual-sugg-ok", i))
                                    .label(tr("Accept", "Terima"))
                                    .xsmall()
                                    .primary()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.decide_suggestions(Some(vec![id]), true, cx)
                                    })),
                            )
                            .child(
                                Button::new(("qual-sugg-no", i))
                                    .label(tr("Reject", "Tolak"))
                                    .xsmall()
                                    .ghost()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.decide_suggestions(Some(vec![id]), false, cx)
                                    })),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_source(src, cx);
                        this.pages_mode = false;
                        this.segment = None;
                        this.selection = Some(range.clone());
                        this.pending_reveal = Some(range.start);
                        cx.notify();
                    })),
            );
        }
        let n = self.project.suggestions.len();
        Some(
            v_flex()
                .p(SPACE_6)
                .gap(SPACE_4)
                .border_b_1()
                .border_color(t.border)
                .child(section_label(
                    fill(tr("Suggested codes ({})", "Saran kode ({})"), &[&n]),
                    cx,
                ))
                .child(div().text_size(FONT_CAPTION).text_color(t.fg_dim).child(tr(
                    "From Paparan AI. Nothing is coded until you accept it.",
                    "Dari Paparan AI. Tidak ada yang diberi kode sebelum Anda menerimanya.",
                )))
                .child(
                    h_flex()
                        .gap(SPACE_2)
                        .child(
                            Button::new("qual-sugg-all")
                                .label(tr("Accept All", "Terima Semua"))
                                .xsmall()
                                .ghost()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.decide_suggestions(None, true, cx)
                                })),
                        )
                        .child(
                            Button::new("qual-sugg-none")
                                .label(tr("Reject All", "Tolak Semua"))
                                .xsmall()
                                .ghost()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.decide_suggestions(None, false, cx)
                                })),
                        ),
                )
                .child(col)
                .into_any_element(),
        )
    }

    /// The items a memo is linked to (besides the one it is on).
    fn memo_links(&self, memo: Id, cx: &mut Context<Self>) -> Option<Div> {
        let links = self.project.links_of(Item::Memo(memo));
        if links.is_empty() {
            return None;
        }
        let t = tokens(cx);
        let lang = crate::report_lang();
        let mut row = h_flex().gap(SPACE_2).flex_wrap();
        for l in links {
            let other = if l.from == Item::Memo(memo) {
                l.to
            } else {
                l.from
            };
            let lid = l.id;
            row = row.child(
                h_flex()
                    .id(("qual-memo-linked", lid as usize))
                    .px(SPACE_2)
                    .h(px(20.))
                    .gap(SPACE_1)
                    .rounded(RADIUS_SM)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .text_size(FONT_CAPTION)
                    .text_color(t.fg_muted)
                    .cursor_pointer()
                    .max_w(px(240.))
                    .child(
                        gpui_kit::component::Icon::new(Lucide::Link)
                            .with_size(px(10.))
                            .text_color(t.fg_dim),
                    )
                    .child(
                        div()
                            .truncate()
                            .child(self.project.item_label(other, lang, 40)),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.go_to_item(other, window, cx)),
                    ),
            );
        }
        Some(row)
    }

    fn memo_list(&self, target: MemoTarget, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        let mut col = v_flex().gap(SPACE_3);
        // Memos on the item, then memos linked to it.
        let item = match target {
            MemoTarget::Code(i) => Some(Item::Code(i)),
            MemoTarget::Segment(i) => Some(Item::Segment(i)),
            MemoTarget::Case(i) => Some(Item::Case(i)),
            MemoTarget::Source(i) => Some(Item::Source(i)),
            MemoTarget::Project => None,
        };
        let linked: Vec<&qual_engine::Memo> = item
            .map(|i| {
                self.project
                    .memos_about(i)
                    .into_iter()
                    .filter_map(|m| self.project.memo(m))
                    .filter(|m| m.target != target)
                    .collect()
            })
            .unwrap_or_default();
        for m in self.project.memos_on(target).into_iter().chain(linked) {
            let id = m.id;
            let when = m.modified.get(..10).unwrap_or("").to_owned();
            let who = self.project.coder_name(m.coder).to_owned();
            col = col.child(
                v_flex()
                    .p(SPACE_4)
                    .gap(SPACE_2)
                    .rounded(RADIUS_MD)
                    .bg(t.elevated)
                    .border_1()
                    .border_color(t.border)
                    .when(!m.title.is_empty(), |d| {
                        d.child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(m.title.clone()),
                        )
                    })
                    .child(div().text_size(FONT_SMALL).child(m.text.clone()))
                    .children(self.memo_links(id, cx))
                    .child(
                        h_flex()
                            .text_size(FONT_CAPTION)
                            .text_color(t.fg_dim)
                            .child(div().flex_1().child(format!("{who} · {when}")))
                            .child(
                                Button::new(("qual-memo-link", id as usize))
                                    .icon(Lucide::Link)
                                    .xsmall()
                                    .ghost()
                                    .tooltip(tr(
                                        "Link the memo to a code, segment, case or transcript",
                                        "Tautkan memo ke kode, segmen, kasus, atau transkrip",
                                    ))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_picker(PickMode::Link(Item::Memo(id)), window, cx)
                                    })),
                            )
                            .child(
                                Button::new(("qual-memo-del", id as usize))
                                    .icon(Lucide::Trash)
                                    .xsmall()
                                    .ghost()
                                    .tooltip(tr("Delete memo", "Hapus memo"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.edit(cx, |p| {
                                            p.remove_memo(id);
                                            Ok(())
                                        });
                                    })),
                            ),
                    ),
            );
        }
        let editing = self.memo_target == Some(target) && self.memo_field.is_some();
        if editing && let Some(f) = &self.memo_field {
            col = col.child(Textarea::new(&f.input).small()).child(
                h_flex()
                    .gap(SPACE_3)
                    .child(
                        Button::new("qual-memo-add")
                            .label(tr("Add Memo", "Tambah Memo"))
                            .xsmall()
                            .primary()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_memo_field(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("qual-memo-cancel")
                            .label(tr("Cancel", "Batal"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.memo_field = None;
                                window.focus(&this.focus, cx);
                                cx.notify();
                            })),
                    ),
            );
        } else {
            col = col.child(
                Button::new("qual-memo-new")
                    .icon(Lucide::StickyNote)
                    .label(tr("New Memo", "Memo Baru"))
                    .xsmall()
                    .ghost()
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.start_memo(target, window, cx)),
                    ),
            );
        }
        col
    }

    fn render_segment_detail(&mut self, seg: Id, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let Some(s) = self.project.segment(seg).cloned() else {
            return div().into_any_element();
        };
        let q = self.project.quote(&s);
        let lang = crate::report_lang();
        let color = self.color_of(s.code);
        v_flex()
            .p(SPACE_6)
            .gap(SPACE_5)
            .child(section_label(tr("Segment", "Segmen"), cx))
            .child(
                h_flex()
                    .gap(SPACE_3)
                    .child(div().size(px(10.)).rounded_full().bg(color))
                    .child(
                        div()
                            .id("qual-seg-code")
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .child(self.project.path(s.code).join(" / "))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.segment = None;
                                this.code = Some(s.code);
                                this.select_code_fields(window, cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .pl(SPACE_5)
                    .border_l_2()
                    .border_color(color)
                    .text_size(FONT_BODY)
                    .child(if q.region.is_some() {
                        qual_engine::report::region_label(&q, lang)
                    } else {
                        qual_engine::report::quoted(&q.text, 1200)
                    }),
            )
            .child(
                div()
                    .text_size(FONT_SMALL)
                    .text_color(t.fg_muted)
                    .child(qual_engine::report::citation(&q, lang)),
            )
            .child(
                div()
                    .text_size(FONT_CAPTION)
                    .text_color(t.fg_dim)
                    .child(fill(tr("Coded by {}", "Dikode oleh {}"), &[&q.coder])),
            )
            .child(
                h_flex()
                    .gap(SPACE_3)
                    .flex_wrap()
                    .child(
                        Button::new("qual-seg-recode")
                            .label(tr("Recode…", "Ganti Kode…"))
                            .xsmall()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_picker(PickMode::Recode(seg), window, cx)
                            })),
                    )
                    .child(
                        Button::new("qual-seg-uncode")
                            .label(tr("Uncode", "Hapus Kode"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.segment = Some(seg);
                                this.selection = None;
                                this.uncode_selected(cx);
                            })),
                    )
                    .child(
                        Button::new("qual-seg-copy")
                            .label(tr("Copy as Quote", "Salin sebagai Kutipan"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(|this, _, window, cx| this.copy_doc(window, cx))),
                    ),
            )
            .children(self.play_button(&q, cx))
            .child(section_label(tr("Links", "Tautan"), cx))
            .child(self.links_list(Item::Segment(seg), cx))
            .child(section_label(tr("Memos", "Memo"), cx))
            .child(self.memo_list(MemoTarget::Segment(seg), cx))
            .into_any_element()
    }

    fn render_code_detail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let Some(code) = self.code.and_then(|c| self.project.code(c)).cloned() else {
            return div().into_any_element();
        };
        let id = code.id;
        let n = self.project.code_counts(id);
        let path = self.project.path(id);
        let parent = if path.len() > 1 {
            path[..path.len() - 1].join(" / ")
        } else {
            tr("Top level (theme)", "Tingkat teratas (tema)").to_owned()
        };
        let mut swatches = h_flex().gap(SPACE_2).flex_wrap();
        for (i, c) in PALETTE.iter().enumerate() {
            let chosen = code.color.eq_ignore_ascii_case(c);
            let col = crate::hex_color(c);
            let hex = (*c).to_owned();
            swatches = swatches.child(
                div()
                    .id(("qual-swatch", i))
                    .size(px(18.))
                    .rounded_full()
                    .bg(col)
                    .cursor_pointer()
                    .when(chosen, |d| d.border_2().border_color(t.fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |p| p.set_code_color(id, &hex));
                    })),
            );
        }
        let stat = |label: &'static str, v: usize| {
            v_flex()
                .flex_1()
                .p(SPACE_3)
                .rounded(RADIUS_MD)
                .bg(t.elevated)
                .border_1()
                .border_color(t.border)
                .child(
                    div()
                        .text_size(FONT_TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(v.to_string()),
                )
                .child(
                    div()
                        .text_size(FONT_CAPTION)
                        .text_color(t.fg_muted)
                        .child(label),
                )
        };
        v_flex()
            .p(SPACE_6)
            .gap(SPACE_5)
            .child(section_label(tr("Code", "Kode"), cx))
            .children(
                self.name_field
                    .as_ref()
                    .filter(|f| f.target == id)
                    .map(|f| Input::new(&f.input).small()),
            )
            .child(
                div()
                    .text_size(FONT_CAPTION)
                    .text_color(t.fg_muted)
                    .child(fill(tr("Under: {}", "Induk: {}"), &[&parent])),
            )
            .child(swatches)
            .child(
                h_flex()
                    .gap(SPACE_3)
                    .child(stat(tr("segments", "segmen"), n.segments))
                    .child(stat(tr("transcripts", "transkrip"), n.sources))
                    .child(stat(tr("cases", "kasus"), n.cases)),
            )
            .child(section_label(tr("Description", "Deskripsi"), cx))
            .children(
                self.desc_field
                    .as_ref()
                    .filter(|f| f.target == id)
                    .map(|f| Textarea::new(&f.input).small()),
            )
            .child(
                h_flex()
                    .gap(SPACE_3)
                    .flex_wrap()
                    .child(
                        Button::new("qual-code-segments")
                            .icon(Lucide::TextQuote)
                            .label(tr("Segments", "Segmen"))
                            .xsmall()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.tab = Tab::Segments;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("qual-code-sub")
                            .icon(Lucide::Plus)
                            .label(tr("Sub-code", "Sub-kode"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.new_code(Some(id), window, cx)
                            })),
                    )
                    .child(
                        Button::new("qual-code-merge")
                            .label(tr("Merge Into…", "Gabung ke…"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.tab = Tab::Transcript;
                                this.open_picker(PickMode::MergeInto(id), window, cx)
                            })),
                    )
                    .child(
                        Button::new("qual-code-move")
                            .label(tr("Move Under…", "Pindah ke…"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.tab = Tab::Transcript;
                                this.open_picker(PickMode::MoveUnder(id), window, cx)
                            })),
                    )
                    .child(
                        Button::new("qual-code-delete")
                            .icon(Lucide::Trash)
                            .label(tr("Delete", "Hapus"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_delete_code(id, window, cx)
                            })),
                    ),
            )
            .child(section_label(tr("Links", "Tautan"), cx))
            .child(self.links_list(Item::Code(id), cx))
            .child(section_label(tr("Memos", "Memo"), cx))
            .child(self.memo_list(MemoTarget::Code(id), cx))
            .into_any_element()
    }

    fn render_case_detail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let Some(case) = self.case.and_then(|c| self.project.case(c)).cloned() else {
            return div().into_any_element();
        };
        let id = case.id;
        let segs = self
            .project
            .segments
            .iter()
            .filter(|s| self.project.case_of(s) == Some(id))
            .count();
        let mut attrs = v_flex().gap(SPACE_3);
        for (key, f) in &self.attr_fields {
            if f.target != id {
                continue;
            }
            attrs = attrs.child(
                v_flex()
                    .gap(SPACE_1)
                    .child(
                        div()
                            .text_size(FONT_CAPTION)
                            .text_color(t.fg_muted)
                            .child(key.clone()),
                    )
                    .child(Input::new(&f.input).small()),
            );
        }
        v_flex()
            .p(SPACE_6)
            .gap(SPACE_5)
            .child(section_label(tr("Case", "Kasus"), cx))
            .children(
                self.name_field
                    .as_ref()
                    .filter(|f| f.target == id)
                    .map(|f| Input::new(&f.input).small()),
            )
            .child(
                div()
                    .text_size(FONT_SMALL)
                    .text_color(t.fg_muted)
                    .child(fill(tr("{} coded segments", "{} segmen berkode"), &[&segs])),
            )
            .child(section_label(tr("Attributes", "Atribut"), cx))
            .child(attrs)
            .children(self.new_attr.as_ref().map(|input| {
                h_flex()
                    .gap(SPACE_3)
                    .child(div().flex_1().child(Input::new(input).small()))
                    .child(
                        Button::new("qual-attr-add")
                            .icon(Lucide::Plus)
                            .xsmall()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add_attribute(window, cx)),
                            ),
                    )
            }))
            .child(
                Button::new("qual-case-delete")
                    .icon(Lucide::Trash)
                    .label(tr("Delete Case", "Hapus Kasus"))
                    .xsmall()
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |p| {
                            p.remove_case(id);
                            Ok(())
                        });
                        this.case = None;
                    })),
            )
            .child(section_label(tr("Sets", "Himpunan"), cx))
            .child(self.set_membership(Item::Case(id), cx))
            .child(section_label(tr("Links", "Tautan"), cx))
            .child(self.links_list(Item::Case(id), cx))
            .child(section_label(tr("Memos", "Memo"), cx))
            .child(self.memo_list(MemoTarget::Case(id), cx))
            .into_any_element()
    }

    fn render_project_detail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let p = &self.project;
        let rows = [
            (tr("Transcripts", "Transkrip"), p.sources.len()),
            (tr("Cases", "Kasus"), p.cases.len()),
            (tr("Codes", "Kode"), p.codes.len()),
            (
                tr("Themes (top level)", "Tema (tingkat teratas)"),
                p.children(None).len(),
            ),
            (tr("Coded segments", "Segmen berkode"), p.segments.len()),
            (tr("Memos", "Memo"), p.memos.len()),
        ];
        let mut list = v_flex().gap(SPACE_2);
        for (label, n) in rows {
            list = list.child(
                h_flex()
                    .text_size(FONT_SMALL)
                    .child(div().flex_1().text_color(t.fg_muted).child(label))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(n.to_string())),
            );
        }
        let coders: Vec<String> = p.coders.iter().map(|c| c.name.clone()).collect();
        let me = p.coder_name(p.coder).to_owned();
        v_flex()
            .p(SPACE_6)
            .gap(SPACE_5)
            .child(section_label(tr("Project", "Proyek"), cx))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(p.name.clone()))
            .child(list)
            .child(section_label(tr("Coders", "Pengode"), cx))
            .child(
                div()
                    .text_size(FONT_SMALL)
                    .child(fill(tr("You code as {}", "Anda mengode sebagai {}"), &[&me])),
            )
            .when(coders.len() > 1, |d| {
                d.child(div().text_size(FONT_SMALL).text_color(t.fg_muted).child(coders.join(", ")))
            })
            .child(
                div().text_size(FONT_CAPTION).text_color(t.fg_dim).child(tr(
                    "Select text in a transcript and press C to code it. Codes at the top level of the tree are the themes of the report.",
                    "Pilih teks di transkrip lalu tekan C untuk memberi kode. Kode di tingkat teratas pohon menjadi tema dalam laporan.",
                )),
            )
            .child(section_label(tr("Project memos", "Memo proyek"), cx))
            .child(self.memo_list(MemoTarget::Project, cx))
            .into_any_element()
    }
}
