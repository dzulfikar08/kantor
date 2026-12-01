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
use qual_engine::{Id, Item};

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
    /// Link this item to the chosen one.
    Link(Item),
    /// Put the chosen transcript or case in this set.
    AddToSet(Id),
    /// Put this transcript or case in the chosen set (or a new one).
    ToSet(Item),
    /// Put the chosen item on the open concept map (with the items
    /// related to it).
    MapAdd { related: bool },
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
    Item(Item),
    Set(Id),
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
            PickMode::Link(_) => tr(
                "Link to a code, segment, case, memo or transcript…",
                "Tautkan ke kode, segmen, kasus, memo, atau transkrip…",
            ),
            PickMode::AddToSet(_) => tr(
                "Add a transcript or case…",
                "Tambahkan transkrip atau kasus…",
            ),
            PickMode::ToSet(_) => tr(
                "Add to a set, or a new set’s name",
                "Masukkan ke himpunan, atau nama himpunan baru",
            ),
            PickMode::MapAdd { .. } => tr(
                "Put a code, case, memo or segment on the map…",
                "Letakkan kode, kasus, memo, atau segmen di peta…",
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

    /// Items a link, a set or a map can take, best first.
    fn item_rows(&self, mode: PickMode, query: &str) -> Vec<Row> {
        let p = &self.project;
        let mut items: Vec<Item> = Vec::new();
        match mode {
            PickMode::AddToSet(set) => {
                let have = p.set(set).map(|s| s.members.clone()).unwrap_or_default();
                items.extend(p.sources.iter().map(|s| Item::Source(s.id)));
                items.extend(p.cases.iter().map(|c| Item::Case(c.id)));
                items.retain(|i| !have.contains(i));
            }
            PickMode::ToSet(item) => {
                let mut rows: Vec<Row> = p
                    .sets
                    .iter()
                    .filter(|s| !s.members.contains(&item))
                    .map(|s| Row::Set(s.id))
                    .collect();
                if !query.is_empty() {
                    let names: Vec<&str> = p.sets.iter().map(|s| s.name.as_str()).collect();
                    let ranked = kantor_core::fuzzy::rank(query, names.iter().copied());
                    rows = ranked.into_iter().map(|i| Row::Set(p.sets[i].id)).collect();
                    if p.find_set(query).is_none() {
                        rows.push(Row::Create(query.to_owned()));
                    }
                }
                return rows;
            }
            _ => {
                items.extend(p.tree().into_iter().map(|(c, _)| Item::Code(c)));
                items.extend(p.cases.iter().map(|c| Item::Case(c.id)));
                items.extend(p.memos.iter().map(|m| Item::Memo(m.id)));
                items.extend(p.sources.iter().map(|s| Item::Source(s.id)));
                // Segments of the code in focus first, then the rest.
                let mut segs: Vec<&qual_engine::Segment> = p.segments.iter().collect();
                segs.sort_by_key(|s| (Some(s.code) != self.code, s.source, s.start));
                items.extend(segs.into_iter().map(|s| Item::Segment(s.id)));
                if let PickMode::Link(from) = mode {
                    items.retain(|&i| i != from);
                }
                if let PickMode::MapAdd { .. } = mode
                    && let Some(m) = self.map.and_then(|m| p.map(m))
                {
                    items.retain(|i| !m.nodes.iter().any(|n| n.item == *i));
                }
            }
        }
        if query.is_empty() {
            return items.into_iter().take(200).map(Row::Item).collect();
        }
        let lang = crate::report_lang();
        let labels: Vec<String> = items
            .iter()
            .map(|&i| {
                format!(
                    "{} {}",
                    qual_engine::Project::item_kind(i, lang),
                    p.item_label(i, lang, 90)
                )
            })
            .collect();
        kantor_core::fuzzy::rank(query, labels.iter().map(String::as_str))
            .into_iter()
            .take(200)
            .map(|i| Row::Item(items[i]))
            .collect()
    }

    fn picker_rows(&self, cx: &App) -> Vec<Row> {
        let Some(p) = &self.picker else {
            return Vec::new();
        };
        let query = p.input.read(cx).value().trim().to_owned();
        if matches!(
            p.mode,
            PickMode::Link(_)
                | PickMode::AddToSet(_)
                | PickMode::ToSet(_)
                | PickMode::MapAdd { .. }
        ) {
            return self.item_rows(p.mode, &query);
        }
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
            (PickMode::Link(from), Row::Item(to)) => {
                if self.edit(cx, |p| p.add_link(from, to, "", "")).is_some() {
                    self.status = tr(
                        "Linked: choose the relation on the right",
                        "Ditautkan: pilih relasinya di panel kanan",
                    )
                    .into();
                }
            }
            (PickMode::AddToSet(set), Row::Item(i)) => {
                self.edit(cx, |p| p.add_to_set(set, &[i]));
            }
            (PickMode::ToSet(item), Row::Set(set)) => {
                self.edit(cx, |p| p.add_to_set(set, &[item]));
            }
            (PickMode::ToSet(item), Row::Create(name)) => {
                let made = self.edit(cx, |p| {
                    let s = p.add_set(&name)?;
                    p.add_to_set(s, &[item])
                });
                if made.is_some() {
                    self.status =
                        fill(tr("Set “{}” made", "Himpunan “{}” dibuat"), &[&name]).into();
                }
            }
            (PickMode::MapAdd { related }, Row::Item(i)) => self.map_put(i, related, cx),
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
                    if matches!(p.mode, PickMode::ToSet(_)) {
                        fill(tr("New set “{}”", "Himpunan baru “{}”"), &[name])
                    } else {
                        fill(tr("Create code “{}”", "Buat kode “{}”"), &[name])
                    },
                    String::new(),
                ),
                Row::TopLevel => (
                    None,
                    tr("Top level", "Tingkat teratas").to_owned(),
                    String::new(),
                ),
                Row::Item(i) => {
                    let lang = crate::report_lang();
                    let dot = match i {
                        Item::Code(c) => Some(self.color_of(*c)),
                        Item::Segment(s) => self.project.segment(*s).map(|s| self.color_of(s.code)),
                        _ => Some(t.fg_dim),
                    };
                    (
                        dot,
                        self.project.item_label(*i, lang, 90),
                        qual_engine::Project::item_kind(*i, lang).to_owned(),
                    )
                }
                Row::Set(id) => (
                    Some(t.fg_dim),
                    self.project
                        .set(*id)
                        .map(|s| s.name.clone())
                        .unwrap_or_default(),
                    fill(
                        tr("{} members", "{} anggota"),
                        &[&self.project.set(*id).map_or(0, |s| s.members.len())],
                    ),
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
                    .child(match p.mode {
                        PickMode::ToSet(_) => {
                            tr("No sets yet: type a name", "Belum ada himpunan: ketik nama")
                        }
                        PickMode::Link(_) | PickMode::AddToSet(_) | PickMode::MapAdd { .. } => {
                            tr("Nothing to choose", "Tidak ada yang bisa dipilih")
                        }
                        _ => tr("No codes yet: type a name", "Belum ada kode: ketik nama"),
                    }),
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
