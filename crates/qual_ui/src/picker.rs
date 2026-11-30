//! The quick code picker: type to filter the codes (letters in order, as
//! the command palette), Up/Down, Enter to apply; Enter on "Create …"
//! makes the code. The same list recodes a segment, merges a code into
//! another, moves a code under another, or finds a code.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::{metrics::*, tokens};
use qual_engine::Id;

use crate::{PICKER_CONTEXT, PickerClose, PickerDown, PickerUp, QualView, Tab};

/// What choosing a code does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickMode {
    /// Code the selection.
    Apply,
    /// Give this segment another code.
    Recode(Id),
    /// Merge this code into the chosen one.
    MergeInto(Id),
    /// Put this code under the chosen one.
    MoveUnder(Id),
    /// Select the chosen code.
    Find,
    /// Code every hit of the text search.
    CodeHits,
}

pub struct Picker {
    pub mode: PickMode,
    pub input: Entity<InputState>,
    pub selected: usize,
    _sub: Subscription,
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq)]
enum Row {
    Code(Id),
    Create(String),
    TopLevel,
}

impl QualView {
    pub fn open_picker(&mut self, mode: PickMode, window: &mut Window, cx: &mut Context<Self>) {
        if mode == PickMode::Apply && !self.has_selection() {
            self.status = tr(
                "Select some text in the transcript first",
                "Pilih teks di transkrip lebih dulu",
            )
            .into();
            cx.notify();
            return;
        }
        let placeholder = match mode {
            PickMode::Apply => tr(
                "Code to apply, or a new code’s name",
                "Kode yang dipakai, atau nama kode baru",
            ),
            PickMode::Recode(_) => tr("Recode as…", "Ganti kode menjadi…"),
            PickMode::MergeInto(_) => tr("Merge into…", "Gabungkan ke…"),
            PickMode::MoveUnder(_) => tr("Move under…", "Pindahkan ke bawah…"),
            PickMode::Find => tr("Find a code", "Cari kode"),
            PickMode::CodeHits => tr(
                "Code every hit with…, or a new code’s name",
                "Beri kode semua hasil dengan…, atau nama kode baru",
            ),
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    if let Some(p) = &mut this.picker {
                        p.selected = 0;
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.accept_picker(None, window, cx),
                _ => {}
            },
        );
        input.update(cx, |s, cx| s.focus(window, cx));
        self.picker = Some(Picker {
            mode,
            input,
            selected: 0,
            _sub: sub,
        });
        cx.notify();
    }

    pub(crate) fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn picker_rows(&self, cx: &App) -> Vec<Row> {
        let Some(p) = &self.picker else {
            return Vec::new();
        };
        let query = p.input.read(cx).value().trim().to_owned();
        let skip: Vec<Id> = match p.mode {
            PickMode::MergeInto(c) | PickMode::MoveUnder(c) => self.project.subtree(c),
            _ => Vec::new(),
        };
        let tree: Vec<Id> = self
            .project
            .tree()
            .into_iter()
            .map(|(c, _)| c)
            .filter(|c| !skip.contains(c))
            .collect();
        let mut rows: Vec<Row> = Vec::new();
        if query.is_empty() {
            // Recent codes first, then the tree.
            if matches!(p.mode, PickMode::Apply | PickMode::CodeHits) {
                rows.extend(self.recent.iter().map(|&c| Row::Code(c)));
            }
            if matches!(p.mode, PickMode::MoveUnder(_)) {
                rows.push(Row::TopLevel);
            }
            for c in tree {
                if !rows.contains(&Row::Code(c)) {
                    rows.push(Row::Code(c));
                }
            }
            return rows;
        }
        let names: Vec<String> = tree
            .iter()
            .map(|&c| self.project.path(c).join(" / "))
            .collect();
        let ranked = kantor_core::fuzzy::rank(&query, names.iter().map(String::as_str));
        rows.extend(ranked.into_iter().map(|i| Row::Code(tree[i])));
        let exact = self
            .project
            .codes
            .iter()
            .any(|c| qual_engine::model::fold(&c.name) == qual_engine::model::fold(&query));
        if !exact
            && matches!(
                p.mode,
                PickMode::Apply | PickMode::Recode(_) | PickMode::CodeHits
            )
        {
            rows.push(Row::Create(query));
        }
        rows
    }

    pub(crate) fn picker_move(&mut self, down: bool, cx: &mut Context<Self>) {
        let n = self.picker_rows(cx).len();
        if let Some(p) = &mut self.picker
            && n > 0
        {
            p.selected = if down {
                (p.selected + 1) % n
            } else {
                (p.selected + n - 1) % n
            };
        }
        cx.notify();
    }

    /// Choose row `i` (or the highlighted one).
    pub(crate) fn accept_picker(
        &mut self,
        i: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.picker_rows(cx);
        let Some(p) = &self.picker else { return };
        let mode = p.mode;
        let Some(row) = rows.get(i.unwrap_or(p.selected)).cloned() else {
            return;
        };
        self.close_picker(window, cx);
        match (mode, row) {
            (PickMode::Apply, Row::Code(c)) => self.apply_to_selection(c, cx),
            (PickMode::Apply, Row::Create(name)) => self.create_and_apply(&name, cx),
            (PickMode::Recode(seg), Row::Code(c)) => {
                if let Some(s) = self.edit(cx, |p| p.recode(seg, c)) {
                    self.segment = Some(s);
                    self.code = Some(c);
                }
            }
            (PickMode::Recode(seg), Row::Create(name)) => {
                if let Some((c, s)) = self.edit(cx, |p| {
                    let c = p.add_code(&name, None)?;
                    Ok((c, p.recode(seg, c)?))
                }) {
                    self.segment = Some(s);
                    self.code = Some(c);
                }
            }
            (PickMode::MergeInto(from), Row::Code(into)) => {
                let name = self
                    .project
                    .code(from)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                if self.edit(cx, |p| p.merge_codes(from, into)).is_some() {
                    self.code = Some(into);
                    let to = self
                        .project
                        .code(into)
                        .map(|c| c.name.clone())
                        .unwrap_or_default();
                    self.status =
                        fill(tr("Merged {} into {}", "{} digabung ke {}"), &[&name, &to]).into();
                    self.select_code_fields(window, cx);
                }
            }
            (PickMode::MoveUnder(code), Row::Code(parent)) => {
                self.edit(cx, |p| p.move_code(code, Some(parent), None));
                self.collapsed.remove(&parent);
            }
            (PickMode::MoveUnder(code), Row::TopLevel) => {
                self.edit(cx, |p| p.move_code(code, None, None));
            }
            (PickMode::CodeHits, Row::Code(c)) => self.code_all_hits(c, cx),
            (PickMode::CodeHits, Row::Create(name)) => {
                if let Some(c) = self.edit(cx, |p| p.add_code(&name, None)) {
                    self.code_all_hits(c, cx);
                }
            }
            (PickMode::Find, Row::Code(c)) => {
                self.code = Some(c);
                self.segment = None;
                self.tab = Tab::Segments;
                self.select_code_fields(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    pub(crate) fn render_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.picker.as_ref()?;
        let t = tokens(cx);
        let rows = self.picker_rows(cx);
        let selected = p.selected.min(rows.len().saturating_sub(1));
        let mut list = v_flex().p(SPACE_2).gap(px(1.));
        for (i, row) in rows.iter().enumerate().take(60) {
            let (dot, label, hint): (Option<Hsla>, String, String) = match row {
                Row::Code(c) => {
                    let path = self.project.path(*c);
                    let name = path.last().copied().unwrap_or("").to_owned();
                    let parent = if path.len() > 1 {
                        path[..path.len() - 1].join(" / ")
                    } else {
                        String::new()
                    };
                    let key = self
                        .recent
                        .iter()
                        .position(|r| r == c)
                        .filter(|_| p.mode == PickMode::Apply)
                        .map(|k| format!("{}", k + 1))
                        .unwrap_or_default();
                    (
                        Some(self.color_of(*c)),
                        name,
                        if key.is_empty() {
                            parent
                        } else {
                            format!("{parent}  {key}")
                        },
                    )
                }
                Row::Create(name) => (
                    None,
                    fill(tr("Create code “{}”", "Buat kode “{}”"), &[name]),
                    String::new(),
                ),
                Row::TopLevel => (
                    None,
                    tr("Top level", "Tingkat teratas").to_owned(),
                    String::new(),
                ),
            };
            let active = i == selected;
            list = list.child(
                h_flex()
                    .id(("qual-pick", i))
                    .h(CONTROL_MD)
                    .px(SPACE_4)
                    .gap(SPACE_4)
                    .rounded(RADIUS_SM)
                    .when(active, |d| d.bg(t.selected))
                    .hover(|s| s.bg(t.hover))
                    .cursor_pointer()
                    .child(match dot {
                        Some(c) => div().size(px(10.)).rounded_full().bg(c).into_any_element(),
                        None => gpui_kit::component::Icon::new(gpui_kit::assets::IconName::Plus)
                            .with_size(ICON_SM)
                            .text_color(t.fg_muted)
                            .into_any_element(),
                    })
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(
                        div()
                            .max_w(px(160.))
                            .truncate()
                            .text_size(FONT_CAPTION)
                            .text_color(t.fg_muted)
                            .child(hint),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.accept_picker(Some(i), window, cx)
                    })),
            );
        }
        if rows.is_empty() {
            list = list.child(
                div()
                    .px(SPACE_4)
                    .h(CONTROL_MD)
                    .flex()
                    .items_center()
                    .text_color(t.fg_dim)
                    .child(tr(
                        "No codes yet: type a name",
                        "Belum ada kode: ketik nama",
                    )),
            );
        }
        Some(
            div()
                .absolute()
                .top(px(40.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    v_flex()
                        .id("qual-picker")
                        .key_context(PICKER_CONTEXT)
                        .on_action(
                            cx.listener(|this, _: &PickerUp, _, cx| this.picker_move(false, cx)),
                        )
                        .on_action(
                            cx.listener(|this, _: &PickerDown, _, cx| this.picker_move(true, cx)),
                        )
                        .on_action(cx.listener(|this, _: &PickerClose, window, cx| {
                            this.close_picker(window, cx)
                        }))
                        .w(px(420.))
                        .max_h(px(380.))
                        .rounded(RADIUS_LG)
                        .bg(t.elevated)
                        .border_1()
                        .border_color(t.border_strong)
                        .shadow_lg()
                        .overflow_hidden()
                        .occlude()
                        .child(
                            div()
                                .p(SPACE_3)
                                .border_b_1()
                                .border_color(t.border)
                                .child(Input::new(&p.input).small()),
                        )
                        .child(div().id("qual-pick-list").overflow_y_scroll().child(list))
                        .child(
                            h_flex()
                                .px(SPACE_4)
                                .py(SPACE_2)
                                .gap(SPACE_4)
                                .bg(t.chrome)
                                .border_t_1()
                                .border_color(t.border)
                                .text_size(FONT_CAPTION)
                                .text_color(t.fg_muted)
                                .child(tr(
                                    "↑↓ choose · ↵ apply · Esc close",
                                    "↑↓ pilih · ↵ terapkan · Esc tutup",
                                )),
                        ),
                )
                .into_any_element(),
        )
    }
}
