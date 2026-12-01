//! Links and sets in the panels: the links of the item on the right
//! (relation, the other end, a note), going to a linked item, the sets
//! in the left panel, a set's detail and the sets an item is in.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::components::section_label;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::{metrics::*, tokens};
use qual_engine::links::{Direction, RELATIONS, relation_label};
use qual_engine::{Id, Item, MemoTarget, Project};

use crate::{Field, PickMode, QualView, Tab};

impl QualView {
    /// Show an item: a code or segment on the right (and the segment in
    /// its transcript), a case in the Cases tab, a transcript, a memo's
    /// item.
    pub(crate) fn go_to_item(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        self.set = None;
        match item {
            Item::Code(c) => {
                self.code = Some(c);
                self.segment = None;
                self.case = None;
                self.select_code_fields(window, cx);
            }
            Item::Segment(s) => self.reveal_segment(s, window, cx),
            Item::Case(c) => {
                self.tab = Tab::Cases;
                self.select_case(c, window, cx);
            }
            Item::Source(s) => self.select_source(s, cx),
            Item::Memo(m) => match self.project.memo(m).map(|m| m.target) {
                Some(MemoTarget::Code(c)) => self.go_to_item(Item::Code(c), window, cx),
                Some(MemoTarget::Segment(s)) => self.go_to_item(Item::Segment(s), window, cx),
                Some(MemoTarget::Case(c)) => self.go_to_item(Item::Case(c), window, cx),
                Some(MemoTarget::Source(s)) => self.go_to_item(Item::Source(s), window, cx),
                _ => {
                    self.code = None;
                    self.segment = None;
                }
            },
        }
        cx.notify();
    }

    fn start_link_note(&mut self, link: Id, window: &mut Window, cx: &mut Context<Self>) {
        let note = self
            .project
            .link(link)
            .map(|l| l.note.clone())
            .unwrap_or_default();
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx)
                .placeholder(tr("A note on the link (Enter)", "Catatan tautan (Enter)"));
            s.set_value(note, window, cx);
            s
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            move |this, input, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let v = input.read(cx).value().to_string();
                    this.link_note = None;
                    if this.project.link(link).is_some_and(|l| l.note != v.trim()) {
                        this.edit(cx, |p| p.set_link(link, None, Some(&v), None));
                    }
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        window.focus(&this.focus, cx);
                    }
                    cx.notify();
                }
            },
        );
        input.update(cx, |s, cx| s.focus(window, cx));
        self.link_note = Some(Field {
            target: link,
            input,
            _sub: sub,
        });
        cx.notify();
    }

    /// The links of `item`, and Link… to make one.
    pub(crate) fn links_list(&self, item: Item, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        let lang = crate::report_lang();
        let mut col = v_flex().gap(SPACE_3);
        for l in self.project.links_of(item) {
            let id = l.id;
            let other = if l.from == item { l.to } else { l.from };
            // The arrow as seen from this item.
            let arrow = match (l.direction, l.from == item) {
                (Direction::Both, _) => "↔",
                (Direction::None, _) => "—",
                (Direction::OneWay, true) => "→",
                (Direction::OneWay, false) => "←",
            };
            let rel = relation_label(&l.relation, lang);
            let view = cx.entity().downgrade();
            let relation = Button::new(("qual-link-rel", id as usize))
                .label(format!("{arrow} {rel}"))
                .xsmall()
                .ghost()
                .dropdown_caret(true)
                .dropdown_menu(move |menu, _, _| {
                    let mut menu = menu;
                    for (en, idn, _) in RELATIONS {
                        let w = view.clone();
                        let label = if matches!(kantor_ui::i18n::lang(), kantor_ui::i18n::Lang::Id)
                        {
                            idn
                        } else {
                            en
                        };
                        // Stored in English so the report translates it.
                        let r = if en == "see also" { "" } else { en };
                        menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                            let _ = w.update(cx, |v, cx| {
                                v.edit(cx, |p| p.set_link(id, Some(r), None, None));
                            });
                        }));
                    }
                    let w = view.clone();
                    menu.separator().item(
                        PopupMenuItem::new(tr("Turn Around", "Balik Arah")).on_click(
                            move |_, _, cx| {
                                let _ = w.update(cx, |v, cx| {
                                    v.edit(cx, |p| {
                                        let Some(l) = p.links.iter_mut().find(|l| l.id == id)
                                        else {
                                            anyhow::bail!("no link {id}");
                                        };
                                        std::mem::swap(&mut l.from, &mut l.to);
                                        Ok(())
                                    });
                                });
                            },
                        ),
                    )
                });
            let note_editing = self
                .link_note
                .as_ref()
                .filter(|f| f.target == id)
                .map(|f| f.input.clone());
            let label = self.project.item_label(other, lang, 120);
            let kind = Project::item_kind(other, lang);
            col = col.child(
                v_flex()
                    .p(SPACE_3)
                    .gap(SPACE_2)
                    .rounded(RADIUS_MD)
                    .bg(t.elevated)
                    .border_1()
                    .border_color(t.border)
                    .child(
                        h_flex()
                            .gap(SPACE_2)
                            .child(div().flex_1().min_w_0().child(relation))
                            .child(
                                Button::new(("qual-link-note", id as usize))
                                    .icon(Lucide::StickyNote)
                                    .xsmall()
                                    .ghost()
                                    .tooltip(tr("Note on the link", "Catatan tautan"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.start_link_note(id, window, cx)
                                    })),
                            )
                            .child(
                                Button::new(("qual-link-del", id as usize))
                                    .icon(Lucide::Trash)
                                    .xsmall()
                                    .ghost()
                                    .tooltip(tr("Remove the link", "Hapus tautan"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.edit(cx, |p| p.remove_link(id));
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id(("qual-link-to", id as usize))
                            .text_size(FONT_SMALL)
                            .cursor_pointer()
                            .hover(|s| s.text_color(t.accent))
                            .child(format!("{kind}: {label}"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.go_to_item(other, window, cx)
                            })),
                    )
                    .children(note_editing.map(|input| Input::new(&input).xsmall()))
                    .when(
                        self.link_note.as_ref().is_none_or(|f| f.target != id),
                        |d| {
                            d.when(!l.note.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(FONT_CAPTION)
                                        .text_color(t.fg_muted)
                                        .child(l.note.clone()),
                                )
                            })
                        },
                    ),
            );
        }
        col.child(
            Button::new(("qual-link-new", item_key(item)))
                .icon(Lucide::Link)
                .label(tr("Link…", "Tautkan…"))
                .xsmall()
                .ghost()
                .tooltip(tr(
                    "Link to another code, segment, case, memo or transcript",
                    "Tautkan ke kode, segmen, kasus, memo, atau transkrip lain",
                ))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_picker(PickMode::Link(item), window, cx)
                })),
        )
    }

    // ── sets ──────────────────────────────────────────────────────────────

    pub(crate) fn select_set(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.set = Some(id);
        self.code = None;
        self.segment = None;
        let name = self
            .project
            .set(id)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(name, window, cx);
            s
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            move |this, input, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let v = input.read(cx).value().to_string();
                    if this.project.set(id).is_some_and(|s| s.name != v.trim()) {
                        this.edit(cx, |p| p.rename_set(id, &v));
                    }
                }
            },
        );
        self.set_field = Some(Field {
            target: id,
            input,
            _sub: sub,
        });
        cx.notify();
    }

    /// Count a set's text in the tables, or stop.
    pub(crate) fn toggle_set_filter(&mut self, id: Id, cx: &mut Context<Self>) {
        if let Some(i) = self.filter.sets.iter().position(|&s| s == id) {
            self.filter.sets.remove(i);
        } else {
            self.filter.sets.push(id);
        }
        self.layout = None;
        self.status = self.filter_status().into();
        cx.notify();
    }

    pub(crate) fn new_set(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let base = tr("New set", "Himpunan baru");
        let name = (1..)
            .map(|n| {
                if n == 1 {
                    base.to_owned()
                } else {
                    format!("{base} {n}")
                }
            })
            .find(|n| self.project.find_set(n).is_none())
            .unwrap_or_default();
        if let Some(id) = self.edit(cx, |p| p.add_set(&name)) {
            self.select_set(id, window, cx);
            if let Some(f) = &self.set_field {
                f.input.update(cx, |s, cx| {
                    s.focus(window, cx);
                    s.select_all(window, cx);
                });
            }
        }
    }

    /// The Sets part of the left panel.
    pub(crate) fn sets_section(&self, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        let mut rows = v_flex().gap(px(1.));
        for (i, s) in self.project.sets.iter().enumerate() {
            let id = s.id;
            let active = self.set == Some(id);
            let filtering = self.filter.sets.contains(&id);
            rows = rows.child(
                h_flex()
                    .id(("qual-set", i))
                    .h(px(28.))
                    .px(SPACE_4)
                    .gap(SPACE_3)
                    .rounded(RADIUS_SM)
                    .cursor_pointer()
                    .when(active, |d| d.bg(t.selected))
                    .when(!active, |d| d.hover(|s| s.bg(t.hover)))
                    .child(
                        gpui_kit::component::Icon::new(Lucide::Layers)
                            .with_size(ICON_SM)
                            .text_color(if filtering { t.accent } else { t.fg_muted }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(FONT_SMALL)
                            .when(filtering, |d| d.font_weight(FontWeight::SEMIBOLD))
                            .child(s.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(FONT_CAPTION)
                            .text_color(t.fg_dim)
                            .child(s.members.len().to_string()),
                    )
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.select_set(id, window, cx)),
                    ),
            );
        }
        if self.project.sets.is_empty() {
            rows = rows.child(
                div()
                    .px(SPACE_4)
                    .py(SPACE_2)
                    .text_size(FONT_CAPTION)
                    .text_color(t.fg_dim)
                    .child(tr(
                        "Group transcripts or cases (teachers, students…) to filter by them.",
                        "Kelompokkan transkrip atau kasus (guru, siswa…) untuk menyaring menurutnya.",
                    )),
            );
        }
        v_flex()
            .gap(SPACE_2)
            .child(
                h_flex()
                    .mt(SPACE_5)
                    .child(
                        div()
                            .flex_1()
                            .child(section_label(tr("Sets", "Himpunan"), cx)),
                    )
                    .child(
                        Button::new("qual-new-set")
                            .icon(Lucide::Plus)
                            .xsmall()
                            .ghost()
                            .tooltip(tr("New set", "Himpunan baru"))
                            .on_click(cx.listener(|this, _, window, cx| this.new_set(window, cx))),
                    ),
            )
            .child(rows)
    }

    /// The sets `item` is in, and Add to Set….
    pub(crate) fn set_membership(&self, item: Item, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        let mut row = h_flex().gap(SPACE_2).flex_wrap();
        for s in self
            .project
            .sets
            .iter()
            .filter(|s| s.members.contains(&item))
        {
            let id = s.id;
            row = row.child(
                h_flex()
                    .id(("qual-in-set", id as usize))
                    .px(SPACE_3)
                    .h(px(22.))
                    .gap(SPACE_1)
                    .rounded(RADIUS_SM)
                    .bg(t.elevated)
                    .border_1()
                    .border_color(t.border)
                    .text_size(FONT_CAPTION)
                    .cursor_pointer()
                    .child(s.name.clone())
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.select_set(id, window, cx)),
                    ),
            );
        }
        row.child(
            Button::new(("qual-to-set", item_key(item)))
                .icon(Lucide::Layers)
                .label(tr("Add to Set…", "Masukkan ke Himpunan…"))
                .xsmall()
                .ghost()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_picker(PickMode::ToSet(item), window, cx)
                })),
        )
    }

    /// A set on the right: its name, members, filter and delete.
    pub(crate) fn render_set_detail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let Some(set) = self.set.and_then(|s| self.project.set(s)).cloned() else {
            return div().into_any_element();
        };
        let id = set.id;
        let lang = crate::report_lang();
        let filtering = self.filter.sets.contains(&id);
        let mut members = v_flex().gap(SPACE_1);
        for (i, &m) in set.members.iter().enumerate() {
            members = members.child(
                h_flex()
                    .id(("qual-set-member", i))
                    .h(px(26.))
                    .px(SPACE_3)
                    .gap(SPACE_3)
                    .rounded(RADIUS_SM)
                    .hover(|s| s.bg(t.hover))
                    .child(
                        div()
                            .text_size(FONT_CAPTION)
                            .text_color(t.fg_dim)
                            .w(px(64.))
                            .child(Project::item_kind(m, lang)),
                    )
                    .child(
                        div()
                            .id(("qual-set-member-go", i))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(FONT_SMALL)
                            .cursor_pointer()
                            .child(self.project.item_label(m, lang, 60))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.go_to_item(m, window, cx)
                            })),
                    )
                    .child(
                        Button::new(("qual-set-member-del", i))
                            .icon(Lucide::X)
                            .xsmall()
                            .ghost()
                            .tooltip(tr("Take out of the set", "Keluarkan dari himpunan"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |p| p.remove_from_set(id, &[m]));
                            })),
                    ),
            );
        }
        if set.members.is_empty() {
            members = members.child(div().text_size(FONT_SMALL).text_color(t.fg_dim).child(tr(
                "No transcripts or cases yet.",
                "Belum ada transkrip atau kasus.",
            )));
        }
        v_flex()
            .p(SPACE_6)
            .gap(SPACE_5)
            .child(section_label(tr("Set", "Himpunan"), cx))
            .children(
                self.set_field
                    .as_ref()
                    .filter(|f| f.target == id)
                    .map(|f| Input::new(&f.input).small()),
            )
            .child(div().text_size(FONT_CAPTION).text_color(t.fg_muted).child(tr(
                "Text of these transcripts, or said by these cases, counts when the set is a filter.",
                "Teks dari transkrip ini, atau yang diucapkan kasus ini, dihitung saat himpunan menjadi filter.",
            )))
            .child(
                h_flex()
                    .gap(SPACE_3)
                    .flex_wrap()
                    .child(
                        Button::new("qual-set-filter")
                            .icon(Lucide::Funnel)
                            .label(if filtering {
                                tr("Filtering by This Set", "Menyaring dengan Himpunan Ini")
                            } else {
                                tr("Filter by This Set", "Saring dengan Himpunan Ini")
                            })
                            .xsmall()
                            .selected(filtering)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_set_filter(id, cx)
                            })),
                    )
                    .child(
                        Button::new("qual-set-add")
                            .icon(Lucide::Plus)
                            .label(tr("Add Transcripts or Cases…", "Tambah Transkrip atau Kasus…"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_picker(PickMode::AddToSet(id), window, cx)
                            })),
                    ),
            )
            .child(section_label(
                fill(tr("Members ({})", "Anggota ({})"), &[&set.members.len()]),
                cx,
            ))
            .child(members)
            .child(
                Button::new("qual-set-delete")
                    .icon(Lucide::Trash)
                    .label(tr("Delete Set", "Hapus Himpunan"))
                    .xsmall()
                    .ghost()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit(cx, |p| {
                            p.remove_set(id);
                            Ok(())
                        });
                        this.set = None;
                        this.filter.sets.retain(|&s| s != id);
                    })),
            )
            .into_any_element()
    }
}

/// A number for element ids of an item's buttons.
pub(crate) fn item_key(item: Item) -> usize {
    let kind = match item {
        Item::Code(_) => 1,
        Item::Segment(_) => 2,
        Item::Case(_) => 3,
        Item::Memo(_) => 4,
        Item::Source(_) => 5,
    };
    (item.id() as usize) * 8 + kind
}
