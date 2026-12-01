//! The transcript pane: the drawn text with its stripes, selecting with
//! the mouse, the coding keys and the right-click menu.

use std::rc::Rc;

use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::{metrics::*, tokens};
use qual_engine::{Id, MemoTarget};

use crate::transcript::{self, Frame, Layout};
use crate::{PickMode, QualView};

impl QualView {
    /// Lay the current source out again when the width, text or size
    /// changed.
    fn ensure_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Rc<Layout>> {
        let src = self.source?;
        let view = self.viewport.get();
        let (_, text_w) = transcript::columns(view.size.width.max(px(360.)), self.lanes());
        let size = px(14.);
        let fresh = self.layout.as_ref().is_some_and(|l| {
            l.source == src
                && (l.width - text_w).abs() < px(0.5)
                && l.size == size
                && self
                    .project
                    .source(src)
                    .is_some_and(|s| s.fingerprint == l.fingerprint)
        });
        if !fresh {
            let t = tokens(cx);
            let font = window.text_style().font();
            let ink = transcript::Ink {
                text: t.paper_ink,
                stamp: t.accent,
            };
            self.layout =
                Layout::build(&self.project, src, text_w, size, font, ink, window).map(Rc::new);
        }
        if let (Some(at), Some(l)) = (self.pending_reveal.take(), &self.layout) {
            let y = l.y_of(at);
            let h = view.size.height.max(px(300.));
            self.scroll = (y - h / 3.).clamp(px(0.), (l.height - h).max(px(0.)));
        }
        self.layout.clone()
    }

    /// Stripe lanes the current source needs.
    pub(crate) fn lanes(&self) -> usize {
        let Some(src) = self.source else { return 1 };
        let mut v: Vec<(usize, i32)> = Vec::new();
        let shown = self.shown();
        for s in shown
            .segments
            .iter()
            .filter(|s| s.source == src && s.is_text())
        {
            v.push((s.start, 1));
            v.push((s.end, -1));
        }
        v.sort();
        let (mut cur, mut max) = (0i32, 0i32);
        for (_, d) in v {
            cur += d;
            max = max.max(cur);
        }
        (max.max(1) as usize).min(12)
    }

    fn frame(&self, layout: Rc<Layout>, window: &Window, cx: &App) -> Frame {
        let t = tokens(cx);
        let shown = self.shown();
        let p: &qual_engine::Project = &shown;
        let stripes = transcript::stripes(p, &layout, &|c| self.color_of(c), &|_| false);
        let suggestions = p
            .suggestions
            .iter()
            .filter(|g| g.source == layout.source)
            .map(|g| {
                let color = p.find_code(&g.code).map_or(t.accent, |c| self.color_of(c));
                (g.range(), color)
            })
            .collect();
        let tints = if self.highlight {
            p.segments
                .iter()
                .filter(|s| s.source == layout.source && s.is_text())
                .map(|s| {
                    (
                        s.range(),
                        self.color_of(s.code)
                            .opacity(if t.dark { 0.22 } else { 0.16 }),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let focus: Vec<_> = match (self.segment, self.code) {
            (Some(seg), _) => p
                .segment(seg)
                .filter(|s| s.source == layout.source)
                .map(|s| vec![s.range()])
                .unwrap_or_default(),
            (None, Some(code)) => p
                .segments
                .iter()
                .filter(|s| s.source == layout.source && s.code == code)
                .map(|s| s.range())
                .collect(),
            _ => Vec::new(),
        };
        let focus_color = self
            .segment
            .and_then(|s| p.segment(s))
            .map(|s| s.code)
            .or(self.code)
            .map_or(t.accent, |c| self.color_of(c));
        Frame {
            layout,
            scroll: self.scroll,
            selection: self.selection.clone(),
            tints,
            focus,
            stripes,
            active_segment: self.segment,
            active_code: self.code,
            font: window.text_style().font(),
            fg: t.paper_ink,
            dim: t.paper_ink.opacity(0.4),
            selection_color: t.paper_selection,
            focus_color,
            rule: t.border,
            paper: t.paper,
            lanes: self.lanes(),
            suggestions,
            page_word: tr("p.", "hlm."),
        }
    }

    /// A window point in content coordinates (x from the text's left).
    fn content_point(&self, pos: Point<Pixels>) -> Point<Pixels> {
        let b = self.viewport.get();
        let (left, _) = transcript::columns(b.size.width, self.lanes());
        point(pos.x - b.origin.x - left, pos.y - b.origin.y + self.scroll)
    }

    fn on_text_mouse_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let Some(layout) = self.layout.clone() else {
            return;
        };
        let b = self.viewport.get();
        let local = point(
            ev.position.x - b.origin.x,
            ev.position.y - b.origin.y + self.scroll,
        );
        let stripes =
            transcript::stripes(&self.shown(), &layout, &|c| self.color_of(c), &|_| false);
        if let Some(seg) = transcript::stripe_at(
            &stripes,
            b.size.width,
            self.lanes(),
            local,
            layout.line_height,
        ) {
            self.segment = Some(seg);
            self.code = self.project.segment(seg).map(|s| s.code);
            self.selection = None;
            self.select_code_fields(window, cx);
            cx.notify();
            return;
        }
        let at = layout.hit(self.content_point(ev.position));
        let Some(src) = self.source.and_then(|s| self.project.source(s)) else {
            return;
        };
        let text = src.text.clone();
        match ev.click_count {
            2 => {
                let r = word_at(&text, at);
                self.selection = (!r.is_empty()).then_some(r);
                self.anchor = None;
            }
            n if n >= 3 => {
                let r = src
                    .lines()
                    .into_iter()
                    .find(|l| l.start <= at && at <= l.end)
                    .unwrap_or(at..at);
                self.selection = (!r.is_empty()).then_some(r);
                self.anchor = None;
            }
            _ => {
                if ev.modifiers.shift
                    && let Some(sel) = self.selection.clone()
                {
                    let a = if at < sel.start { sel.end } else { sel.start };
                    self.selection = Some(a.min(at)..a.max(at));
                    self.anchor = Some(a);
                } else if let Some(st) = self
                    .project
                    .stamps(src.id)
                    .into_iter()
                    .find(|st| st.start <= at && at < st.end)
                {
                    // A timestamp: its passage, up to the next one.
                    self.selection = self.project.stamp_passage(src.id, &st);
                    self.anchor = None;
                    self.segment = None;
                    self.status = fill(
                        tr("Passage from {}", "Bagian sejak {}"),
                        &[&qual_engine::time::format(st.seconds)],
                    )
                    .into();
                    // With a recording: play it from there.
                    let sid = src.id;
                    if self.project.source(sid).is_some_and(|s| s.media.is_some()) {
                        self.play_at(sid, st.seconds, cx);
                    }
                } else {
                    self.selection = None;
                    self.anchor = Some(at);
                    // A click on coded text selects its (innermost) segment.
                    let source_id = src.id;
                    let seg = {
                        let shown = self.shown();
                        let here = shown.segments_in(source_id, at..at);
                        here.iter().min_by_key(|s| s.end - s.start).map(|s| s.id)
                    };
                    if seg != self.segment {
                        self.segment = seg;
                        if let Some(s) = seg.and_then(|s| self.project.segment(s)) {
                            self.code = Some(s.code);
                        }
                        self.select_code_fields(window, cx);
                    }
                }
                self.dragging = true;
            }
        }
        cx.notify();
    }

    fn on_text_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.dragging || ev.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let (Some(layout), Some(anchor)) = (self.layout.clone(), self.anchor) else {
            return;
        };
        // Past the top or bottom edge: scroll with the drag.
        let b = self.viewport.get();
        if ev.position.y < b.origin.y {
            self.scroll = (self.scroll - px(18.)).max(px(0.));
        } else if ev.position.y > b.origin.y + b.size.height {
            self.scroll = (self.scroll + px(18.)).min((layout.height - b.size.height).max(px(0.)));
        }
        let at = layout.hit(self.content_point(ev.position));
        self.selection = (at != anchor).then(|| anchor.min(at)..anchor.max(at));
        if self.selection.is_some() {
            self.segment = None;
        }
        cx.notify();
    }

    pub(crate) fn on_text_key(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let m = &ev.keystroke.modifiers;
        // Keys typed into a field of the panels aren't commands.
        if m.control
            || m.alt
            || m.platform
            || self.picker.is_some()
            || !self.focus.is_focused(window)
            || self.tab != crate::Tab::Transcript
        {
            return;
        }
        let key = ev.keystroke.key.as_str();
        match key {
            "c" | "enter" => {
                if self.has_selection() {
                    self.open_picker(PickMode::Apply, window, cx);
                    cx.stop_propagation();
                }
            }
            "r" => {
                if let Some(seg) = self.segment {
                    self.open_picker(PickMode::Recode(seg), window, cx);
                    cx.stop_propagation();
                }
            }
            "m" => {
                if let Some(seg) = self.segment {
                    self.start_memo(MemoTarget::Segment(seg), window, cx);
                    cx.stop_propagation();
                }
            }
            "delete" | "backspace" => {
                self.uncode_selected(cx);
                cx.stop_propagation();
            }
            "escape" => {
                self.selection = None;
                self.region_sel = None;
                self.segment = None;
                cx.notify();
            }
            "pagedown" | "pageup" if self.showing_pages() => {
                self.turn_page(if key == "pagedown" { 1 } else { -1 }, cx);
            }
            "pagedown" | "pageup" | "down" | "up" | "home" | "end" => {
                let h = self.viewport.get().size.height;
                let max = self
                    .layout
                    .as_ref()
                    .map_or(px(0.), |l| (l.height - h).max(px(0.)));
                let step = match key {
                    "pagedown" => h * 0.9,
                    "pageup" => -h * 0.9,
                    "down" => px(40.),
                    "up" => px(-40.),
                    "home" => -max,
                    _ => max,
                };
                self.scroll = (self.scroll + step).clamp(px(0.), max);
                cx.notify();
            }
            k if k.len() == 1 && ('1'..='9').contains(&k.chars().next().unwrap_or('0')) => {
                let n = k.parse::<usize>().unwrap_or(1) - 1;
                if let Some(&code) = self.recent.get(n)
                    && self.has_selection()
                {
                    self.apply_to_selection(code, cx);
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }

    /// A dragged selection takes in the words its ends are in (a passage
    /// is coded in whole words).
    fn snap_selection(&mut self) {
        let (Some(r), Some(src)) = (
            self.selection.clone(),
            self.source.and_then(|s| self.project.source(s)),
        ) else {
            return;
        };
        let a = word_at(&src.text, r.start);
        let b = word_at(&src.text, r.end);
        let start = if a.start < r.start && r.start < a.end {
            a.start
        } else {
            r.start
        };
        let end = if b.start < r.end && r.end < b.end {
            b.end
        } else {
            r.end
        };
        self.selection = Some(start..end);
    }

    fn on_text_scroll(&mut self, ev: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = ev.delta.pixel_delta(window.line_height());
        let h = self.viewport.get().size.height;
        let max = self
            .layout
            .as_ref()
            .map_or(px(0.), |l| (l.height - h).max(px(0.)));
        self.scroll = (self.scroll - delta.y).clamp(px(0.), max);
        cx.notify();
    }

    /// The transcript tab.
    pub(crate) fn render_transcript(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = tokens(cx);
        let Some(src) = self.source.and_then(|s| self.project.source(s)).cloned() else {
            return self.render_empty(window, cx);
        };
        if self.showing_pages() {
            return self.render_pages(window, cx);
        }
        let layout = self.ensure_layout(window, cx);
        let header = {
            let case = src
                .case
                .and_then(|c| self.project.case(c))
                .map(|c| c.name.clone())
                .or_else(|| {
                    (!src.turns.is_empty())
                        .then(|| tr("speakers as cases", "pembicara sebagai kasus").to_owned())
                })
                .filter(|c| qual_engine::model::fold(c) != qual_engine::model::fold(&src.name))
                .unwrap_or_default();
            let n = self
                .project
                .segments
                .iter()
                .filter(|s| s.source == src.id)
                .count();
            let cov = (self.project.coverage(src.id) * 100.0).round();
            h_flex()
                .h(px(34.))
                .px(SPACE_6)
                .gap(SPACE_4)
                .border_b_1()
                .border_color(t.border)
                .bg(t.chrome)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(src.name.clone()),
                )
                .when(!case.is_empty(), |d| {
                    d.child(div().text_color(t.fg_muted).child(format!("· {case}")))
                })
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(FONT_SMALL)
                        .text_color(t.fg_muted)
                        .child(fill(
                            tr("{} segments · {}% coded", "{} segmen · {}% terkode"),
                            &[&n, &cov],
                        )),
                )
                .when(src.kind == qual_engine::SourceKind::Pdf, |d| {
                    d.child(self.pages_toggle(cx))
                })
        };
        let frame = layout.map(|l| self.frame(l, window, cx));
        let viewport = self.viewport.clone();
        let entity = cx.entity().downgrade();
        let canvas = canvas(
            move |bounds, _, cx| {
                let old = viewport.replace(bounds);
                if old.size != bounds.size {
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            move |bounds, _, window, cx| {
                if let Some(f) = &frame {
                    transcript::paint(f, bounds, window, cx);
                }
            },
        )
        .size_full();
        let hint = (self.selection.is_some() && self.picker.is_none()).then(|| {
            let keys = if self.recent.is_empty() {
                tr(
                    "C or Enter: code the selection",
                    "C atau Enter: beri kode pada pilihan",
                )
                .to_owned()
            } else {
                tr(
                    "C or Enter: code · 1–9: recent codes",
                    "C atau Enter: beri kode · 1–9: kode terakhir",
                )
                .to_owned()
            };
            div()
                .absolute()
                .bottom(SPACE_6)
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(SPACE_5)
                        .py(SPACE_2)
                        .rounded(RADIUS_MD)
                        .bg(t.elevated)
                        .border_1()
                        .border_color(t.border)
                        .text_size(FONT_SMALL)
                        .text_color(t.fg_muted)
                        .child(keys),
                )
        });
        let picker = self.render_picker(cx);
        let view = cx.entity().downgrade();
        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .id("qual-text")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .cursor(CursorStyle::IBeam)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_text_mouse_down))
                    .on_mouse_move(cx.listener(Self::on_text_mouse_move))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseUpEvent, _, cx| {
                            if this.dragging {
                                this.snap_selection();
                            }
                            this.dragging = false;
                            cx.notify();
                        }),
                    )
                    .on_scroll(cx.listener(Self::on_text_scroll))
                    .child(canvas)
                    .children(hint)
                    .children(picker)
                    .context_menu(move |menu, window, cx| text_menu(menu, &view, window, cx)),
            )
            .into_any_element()
    }

    pub(crate) fn render_empty(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(SPACE_5)
            .text_color(t.fg_muted)
            .child(
                div()
                    .text_size(FONT_TITLE)
                    .text_color(t.fg)
                    .child(tr("Start with your transcripts", "Mulai dengan transkrip Anda")),
            )
            .child(div().max_w(px(460.)).text_center().child(tr(
                "Import interview or FGD transcripts (.docx, .odt, .txt) or the open answers of a questionnaire. Kantor keeps a copy of the text: your files stay as they are.",
                "Impor transkrip wawancara atau FGD (.docx, .odt, .txt) atau jawaban terbuka kuesioner. Kantor menyimpan salinan teksnya: berkas Anda tetap seperti semula.",
            )))
            .child(self.import_button("qual-empty-import", true, cx))
            .into_any_element()
    }
}

/// Codes with their names.
type Named = Vec<(Id, String)>;

fn text_menu(
    mut menu: PopupMenu,
    view: &WeakEntity<QualView>,
    _: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let Some(v) = view.upgrade() else { return menu };
    let (has_sel, seg, recent, here): (bool, Option<Id>, Named, Named) = {
        let q = v.read(cx);
        let recent = q
            .recent
            .iter()
            .take(5)
            .filter_map(|&c| q.project.code(c).map(|x| (c, x.name.clone())))
            .collect();
        let here = match (q.source, q.selection.clone()) {
            (Some(s), Some(r)) => {
                let mut v: Vec<(Id, String)> = q
                    .project
                    .segments_in(s, r)
                    .iter()
                    .filter_map(|x| q.project.code(x.code).map(|c| (c.id, c.name.clone())))
                    .collect();
                v.sort();
                v.dedup();
                v
            }
            _ => Vec::new(),
        };
        (q.selection.is_some(), q.segment, recent, here)
    };
    if has_sel {
        let w = view.clone();
        menu = menu.item(
            PopupMenuItem::new(tr("Code Selection…", "Beri Kode pada Pilihan…")).on_click(
                move |_, window, cx| {
                    let _ = w.update(cx, |v, cx| v.open_picker(PickMode::Apply, window, cx));
                },
            ),
        );
        for (i, (code, name)) in recent.into_iter().enumerate() {
            let w = view.clone();
            menu = menu.item(PopupMenuItem::new(format!("{}  {name}", i + 1)).on_click(
                move |_, _, cx| {
                    let _ = w.update(cx, |v, cx| v.apply_to_selection(code, cx));
                },
            ));
        }
        for (code, name) in here {
            let w = view.clone();
            menu = menu.item(
                PopupMenuItem::new(fill(tr("Uncode {}", "Hapus Kode {}"), &[&name])).on_click(
                    move |_, _, cx| {
                        let _ = w.update(cx, |v, cx| {
                            v.code = Some(code);
                            v.uncode_selected(cx);
                        });
                    },
                ),
            );
        }
        let w = view.clone();
        menu = menu
            .separator()
            .item(
                PopupMenuItem::new(tr("Copy", "Salin")).on_click(move |_, window, cx| {
                    let _ = w.update(cx, |v, cx| v.copy_doc(window, cx));
                }),
            );
    } else if let Some(seg) = seg {
        let w = view.clone();
        menu = menu.item(PopupMenuItem::new(tr("Recode…", "Ganti Kode…")).on_click(
            move |_, window, cx| {
                let _ = w.update(cx, |v, cx| v.open_picker(PickMode::Recode(seg), window, cx));
            },
        ));
        let w = view.clone();
        menu = menu.item(PopupMenuItem::new(tr("Uncode", "Hapus Kode")).on_click(
            move |_, _, cx| {
                let _ = w.update(cx, |v, cx| {
                    v.segment = Some(seg);
                    v.selection = None;
                    v.uncode_selected(cx);
                });
            },
        ));
        let w = view.clone();
        menu = menu.item(
            PopupMenuItem::new(tr("Memo on Segment…", "Memo pada Segmen…")).on_click(
                move |_, window, cx| {
                    let _ = w.update(cx, |v, cx| {
                        v.start_memo(MemoTarget::Segment(seg), window, cx)
                    });
                },
            ),
        );
        let w = view.clone();
        menu = menu.separator().item(
            PopupMenuItem::new(tr("Copy as Quote", "Salin sebagai Kutipan")).on_click(
                move |_, window, cx| {
                    let _ = w.update(cx, |v, cx| v.copy_doc(window, cx));
                },
            ),
        );
    } else {
        menu = menu.item(
            PopupMenuItem::new(tr(
                "Select text to code it",
                "Pilih teks untuk memberi kode",
            ))
            .disabled(true),
        );
    }
    menu
}

/// The word around `at` (letters, digits, inner hyphens and apostrophes).
pub(crate) fn word_at(text: &str, at: usize) -> std::ops::Range<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '-' || c == '\'' || c == '’';
    let mut start = at.min(text.len());
    while start > 0 {
        let Some(c) = text[..start].chars().next_back() else {
            break;
        };
        if !is_word(c) {
            break;
        }
        start -= c.len_utf8();
    }
    let mut end = at.min(text.len());
    while end < text.len() {
        let Some(c) = text[end..].chars().next() else {
            break;
        };
        if !is_word(c) {
            break;
        }
        end += c.len_utf8();
    }
    start..end
}

#[cfg(test)]
mod tests {
    #[std::prelude::v1::test]
    fn words_for_double_click() {
        let t = "Saya kupu-kupu, “ya”.";
        assert_eq!(&t[super::word_at(t, 7)], "kupu-kupu");
        assert_eq!(&t[super::word_at(t, 1)], "Saya");
        assert!(super::word_at(t, 15).is_empty());
    }
}
