//! The Map tab: a concept map of codes, cases, transcripts, memos and
//! segments with the project's lines between them ([`qual_engine::map`]).
//! Drag a box to move it, Shift-drag from one box to another to link
//! them, drag the background to pan, scroll to zoom, double-click a box
//! to go to its item.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::{metrics::*, tokens};
use qual_engine::map::{
    CAPTION_H, EdgeKind, LINE_H, Layout, PAD, arrow_head, edge_dash, node_look,
};
use qual_engine::{Direction, Id, Item};

use crate::{PickMode, QualView, Tab, hex_color};

#[derive(Clone, Copy, Debug)]
pub(crate) enum MapDrag {
    Node {
        item: Item,
        from: Point<Pixels>,
        start: [f32; 2],
        now: [f32; 2],
        moved: bool,
    },
    Pan {
        from: Point<Pixels>,
        pan0: Point<Pixels>,
    },
    Link {
        from: Item,
        at: Point<Pixels>,
    },
}

/// How the open map is viewed.
pub(crate) struct MapState {
    pub pan: Point<Pixels>,
    pub zoom: f32,
    /// The map last fitted to the view (fit once when it opens).
    pub fitted: Option<Id>,
    pub drag: Option<MapDrag>,
    pub selected: Option<Item>,
    pub bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Default for MapState {
    fn default() -> Self {
        Self {
            pan: point(px(0.), px(0.)),
            zoom: 1.,
            fitted: None,
            drag: None,
            selected: None,
            bounds: Rc::default(),
        }
    }
}

impl QualView {
    /// Put `item` (and with `related` the items related to it) on the open
    /// map, making a map when there is none, and show it.
    pub(crate) fn map_put(&mut self, item: Item, related: bool, cx: &mut Context<Self>) {
        let map = self.map.filter(|m| self.project.map(*m).is_some());
        let made = self.edit(cx, |p| {
            let id = match map {
                Some(m) => m,
                None => {
                    let base = tr("Map", "Peta");
                    let name = (1..)
                        .map(|n| format!("{base} {n}"))
                        .find(|n| p.find_map(n).is_none())
                        .unwrap_or_default();
                    p.add_map(&name)?
                }
            };
            let n = if related {
                p.map_add_related(id, item)?
            } else {
                usize::from(p.map_add(id, item, None)?)
            };
            Ok((id, n))
        });
        if let Some((id, n)) = made {
            if self.map != Some(id) {
                self.map_state.fitted = None;
            }
            self.map = Some(id);
            self.tab = Tab::Map;
            self.map_state.selected = Some(item);
            self.status = if n == 0 {
                tr("Already on the map", "Sudah ada di peta").into()
            } else {
                fill(
                    tr("{} items put on the map", "{} item diletakkan di peta"),
                    &[&n],
                )
                .into()
            };
            // Show the new items.
            self.map_state.fitted = None;
        }
        cx.notify();
    }

    fn new_map(&mut self, cx: &mut Context<Self>) {
        let base = tr("Map", "Peta");
        let name = (1..)
            .map(|n| format!("{base} {n}"))
            .find(|n| self.project.find_map(n).is_none())
            .unwrap_or_default();
        if let Some(id) = self.edit(cx, |p| p.add_map(&name)) {
            self.map = Some(id);
            self.map_state.fitted = None;
            self.map_state.selected = None;
        }
    }

    fn map_layout(&self) -> Option<(Id, Layout)> {
        let id = self.map.filter(|m| self.project.map(*m).is_some())?;
        let mut l = self.project.map_layout(id, crate::report_lang());
        // A box being dragged is drawn where it is now.
        if let Some(MapDrag::Node { item, now, .. }) = self.map_state.drag
            && let Some(b) = l.boxes.iter_mut().find(|b| b.item == item)
        {
            b.x = now[0] - b.w / 2.;
            b.y = now[1] - b.h / 2.;
        }
        Some((id, l))
    }

    /// Screen point → map point.
    fn to_map(&self, s: Point<Pixels>) -> [f32; 2] {
        let b = self.map_state.bounds.get();
        let z = self.map_state.zoom;
        [
            f32::from(s.x - b.origin.x - self.map_state.pan.x) / z,
            f32::from(s.y - b.origin.y - self.map_state.pan.y) / z,
        ]
    }

    fn box_at(&self, s: Point<Pixels>) -> Option<(Item, [f32; 2])> {
        let (_, l) = self.map_layout()?;
        let p = self.to_map(s);
        l.boxes
            .iter()
            .rev()
            .find(|b| b.contains(p))
            .map(|b| (b.item, b.center()))
    }

    /// Zoom and pan so the whole map is in view.
    fn fit_map(&mut self) {
        let b = self.map_state.bounds.get();
        let Some((id, l)) = self.map_layout() else {
            return;
        };
        if b.size.width <= px(10.) {
            return;
        }
        self.map_state.fitted = Some(id);
        if l.boxes.is_empty() {
            self.map_state.zoom = 1.;
            self.map_state.pan = point(b.size.width / 2., b.size.height / 2.);
            return;
        }
        let [x0, y0, x1, y1] = l.bounds;
        let margin = 40.;
        let z = (f32::from(b.size.width) / (x1 - x0 + 2. * margin))
            .min(f32::from(b.size.height) / (y1 - y0 + 2. * margin))
            .clamp(0.25, 1.4);
        self.map_state.zoom = z;
        let mid = [(x0 + x1) / 2., (y0 + y1) / 2.];
        self.map_state.pan = point(
            b.size.width / 2. - px(mid[0] * z),
            b.size.height / 2. - px(mid[1] * z),
        );
    }

    fn on_map_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        match self.box_at(ev.position) {
            Some((item, _)) if ev.click_count >= 2 => {
                self.map_state.drag = None;
                self.go_to_item(item, window, cx);
            }
            Some((item, _)) if ev.modifiers.shift => {
                self.map_state.drag = Some(MapDrag::Link {
                    from: item,
                    at: ev.position,
                });
            }
            Some((item, c)) => {
                self.map_state.selected = Some(item);
                self.select_map_item(item, window, cx);
                self.map_state.drag = Some(MapDrag::Node {
                    item,
                    from: ev.position,
                    start: c,
                    now: c,
                    moved: false,
                });
            }
            None => {
                self.map_state.selected = None;
                self.map_state.drag = Some(MapDrag::Pan {
                    from: ev.position,
                    pan0: self.map_state.pan,
                });
            }
        }
        cx.notify();
    }

    /// Show a map item's detail on the right (codes, segments, cases).
    fn select_map_item(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        self.set = None;
        match item {
            Item::Code(c) => {
                self.code = Some(c);
                self.segment = None;
                self.case = None;
                self.select_code_fields(window, cx);
            }
            Item::Segment(s) => {
                self.segment = Some(s);
                self.code = self.project.segment(s).map(|s| s.code);
            }
            Item::Case(c) => self.select_case(c, window, cx),
            _ => {}
        }
    }

    fn on_map_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if ev.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let z = self.map_state.zoom;
        match &mut self.map_state.drag {
            Some(MapDrag::Pan { from, pan0 }) => {
                self.map_state.pan = point(
                    pan0.x + ev.position.x - from.x,
                    pan0.y + ev.position.y - from.y,
                );
            }
            Some(MapDrag::Node {
                from,
                start,
                now,
                moved,
                ..
            }) => {
                let dx = f32::from(ev.position.x - from.x);
                let dy = f32::from(ev.position.y - from.y);
                if dx.abs() + dy.abs() > 3. || *moved {
                    *moved = true;
                    *now = [start[0] + dx / z, start[1] + dy / z];
                }
            }
            Some(MapDrag::Link { at, .. }) => *at = ev.position,
            None => return,
        }
        cx.notify();
    }

    fn on_map_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(map) = self.map else {
            self.map_state.drag = None;
            return;
        };
        match self.map_state.drag.take() {
            Some(MapDrag::Node {
                item,
                now,
                moved: true,
                ..
            }) => {
                self.edit(cx, |p| p.map_move(map, item, now[0], now[1]));
            }
            Some(MapDrag::Link { from, .. }) => {
                if let Some((to, _)) = self.box_at(ev.position)
                    && to != from
                    && self.edit(cx, |p| p.add_link(from, to, "", "")).is_some()
                {
                    self.map_state.selected = Some(from);
                    self.status = tr(
                        "Linked: choose the relation on the right",
                        "Ditautkan: pilih relasinya di panel kanan",
                    )
                    .into();
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn on_map_scroll(&mut self, ev: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let dy = f32::from(ev.delta.pixel_delta(window.line_height()).y);
        if dy == 0. {
            return;
        }
        let before = self.to_map(ev.position);
        let z = (self.map_state.zoom * 1.0015f32.powf(dy)).clamp(0.2, 3.);
        self.map_state.zoom = z;
        let b = self.map_state.bounds.get();
        self.map_state.pan = point(
            ev.position.x - b.origin.x - px(before[0] * z),
            ev.position.y - b.origin.y - px(before[1] * z),
        );
        cx.notify();
    }

    fn export_map(&mut self, svg: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(map) = self.map.and_then(|m| self.project.map(m)) else {
            return;
        };
        let (id, name) = (map.id, map.name.clone());
        let file = format!("{name}.{}", if svg { "svg" } else { "png" });
        self.pick_target(file, window, cx, move |this, path, _, cx| {
            let lang = crate::report_lang();
            let bytes = if svg {
                Some(qual_engine::map::svg(&this.project, id, lang).into_bytes())
            } else {
                qual_engine::map::png(&this.project, id, lang, 4000)
            };
            this.status = match bytes.map(|b| kantor_core::fsx::write_atomic(&path, &b)) {
                Some(Ok(())) => fill(
                    tr("Map written to {}", "Peta ditulis ke {}"),
                    &[&path.display()],
                )
                .into(),
                Some(Err(e)) => kantor_core::fsx::save_error(&path, &e).to_string().into(),
                None => tr("The map couldn’t be drawn", "Peta tidak bisa digambar").into(),
            };
            cx.notify();
        });
    }

    fn map_toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let view = cx.entity().downgrade();
        let current = self
            .map
            .and_then(|m| self.project.map(m))
            .map(|m| m.name.clone());
        let maps: Vec<(Id, String)> = self
            .project
            .maps
            .iter()
            .map(|m| (m.id, m.name.clone()))
            .collect();
        let has_map = current.is_some();
        let chooser = Button::new("qual-map-choose")
            .icon(Lucide::Network)
            .label(
                current
                    .clone()
                    .unwrap_or_else(|| tr("No map", "Belum ada peta").to_owned()),
            )
            .xsmall()
            .ghost()
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu;
                for (id, name) in &maps {
                    let (w, id) = (view.clone(), *id);
                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, _, cx| {
                        let _ = w.update(cx, |v, cx| {
                            v.map = Some(id);
                            v.map_state.fitted = None;
                            v.map_state.selected = None;
                            cx.notify();
                        });
                    }));
                }
                let (a, b, c) = (view.clone(), view.clone(), view.clone());
                menu =
                    menu.separator()
                        .item(PopupMenuItem::new(tr("New Map", "Peta Baru")).on_click(
                            move |_, _, cx| {
                                let _ = a.update(cx, |v, cx| v.new_map(cx));
                            },
                        ));
                if has_map {
                    menu = menu
                        .item(PopupMenuItem::new(tr("Rename…", "Ganti Nama…")).on_click(
                            move |_, window, cx| {
                                let _ = b.update(cx, |v, cx| v.rename_map_dialog(window, cx));
                            },
                        ))
                        .item(PopupMenuItem::new(tr("Delete Map", "Hapus Peta")).on_click(
                            move |_, _, cx| {
                                let _ = c.update(cx, |v, cx| {
                                    if let Some(m) = v.map {
                                        v.edit(cx, |p| {
                                            p.remove_map(m);
                                            Ok(())
                                        });
                                        v.map = v.project.maps.first().map(|m| m.id);
                                        v.map_state.fitted = None;
                                    }
                                });
                            },
                        ));
                }
                menu
            });
        let view = cx.entity().downgrade();
        let export = Button::new("qual-map-export")
            .icon(Lucide::FileDown)
            .label(tr("Export", "Ekspor"))
            .xsmall()
            .ghost()
            .dropdown_caret(true)
            .disabled(!has_map)
            .dropdown_menu(move |menu, _, _| {
                let (a, b) = (view.clone(), view.clone());
                menu.item(
                    PopupMenuItem::new(tr("Picture (.png)…", "Gambar (.png)…")).on_click(
                        move |_, window, cx| {
                            let _ = a.update(cx, |v, cx| v.export_map(false, window, cx));
                        },
                    ),
                )
                .item(
                    PopupMenuItem::new(tr("Drawing (.svg)…", "Gambar vektor (.svg)…")).on_click(
                        move |_, window, cx| {
                            let _ = b.update(cx, |v, cx| v.export_map(true, window, cx));
                        },
                    ),
                )
            });
        let selected = self.map_state.selected.filter(|i| {
            self.map
                .and_then(|m| self.project.map(m))
                .is_some_and(|m| m.nodes.iter().any(|n| n.item == *i))
        });
        h_flex()
            .h(px(40.))
            .px(SPACE_5)
            .gap(SPACE_3)
            .border_b_1()
            .border_color(t.border)
            .bg(t.chrome)
            .child(chooser)
            .child(
                Button::new("qual-map-add")
                    .icon(Lucide::Plus)
                    .label(tr("Add…", "Tambah…"))
                    .xsmall()
                    .ghost()
                    .tooltip(tr(
                        "Put a code, case, memo, segment or transcript on the map",
                        "Letakkan kode, kasus, memo, segmen, atau transkrip di peta",
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_picker(PickMode::MapAdd { related: false }, window, cx)
                    })),
            )
            .child(
                Button::new("qual-map-add-related")
                    .label(tr("Add with Related…", "Tambah dengan yang Terkait…"))
                    .xsmall()
                    .ghost()
                    .tooltip(tr(
                        "An item with its sub-codes, links, memos and the cases that have it",
                        "Satu item beserta sub-kode, tautan, memo, dan kasus yang memilikinya",
                    ))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_picker(PickMode::MapAdd { related: true }, window, cx)
                    })),
            )
            .when_some(selected, |d, item| {
                d.child(div().w(px(1.)).h(px(20.)).bg(t.border))
                    .child(
                        Button::new("qual-map-sel-related")
                            .label(tr("Related", "Terkait"))
                            .xsmall()
                            .ghost()
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.map_put(item, true, cx)),
                            ),
                    )
                    .child(
                        Button::new("qual-map-sel-link")
                            .icon(Lucide::Link)
                            .label(tr("Link…", "Tautkan…"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_picker(PickMode::Link(item), window, cx)
                            })),
                    )
                    .child(
                        Button::new("qual-map-sel-remove")
                            .icon(Lucide::X)
                            .label(tr("Take Off the Map", "Lepas dari Peta"))
                            .xsmall()
                            .ghost()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(m) = this.map {
                                    this.edit(cx, |p| p.map_remove(m, item));
                                    this.map_state.selected = None;
                                }
                            })),
                    )
            })
            .child(div().flex_1())
            .child(
                Button::new("qual-map-fit")
                    .label(tr("Fit", "Pas"))
                    .xsmall()
                    .ghost()
                    .disabled(!has_map)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fit_map();
                        cx.notify();
                    })),
            )
            .child(export)
    }

    fn rename_map_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        use gpui_kit::component::dialog::DialogFooter;
        use gpui_kit::component::input::{Input, InputState};
        let Some(m) = self.map.and_then(|m| self.project.map(m)) else {
            return;
        };
        let (id, name) = (m.id, m.name.clone());
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(name, window, cx);
            s
        });
        input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        let view = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let (v, i) = (view.clone(), input.clone());
            dialog
                .w(px(380.))
                .title(tr("Rename the map", "Ganti nama peta"))
                .child(Input::new(&input))
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("qual-map-rename-cancel")
                                .label(tr("Cancel", "Batal"))
                                .ghost()
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("qual-map-rename-ok")
                                .label(tr("Rename", "Ganti Nama"))
                                .primary()
                                .on_click(move |_, window, cx| {
                                    let name = i.read(cx).value().to_string();
                                    window.close_dialog(cx);
                                    let _ = v.update(cx, |this, cx| {
                                        this.edit(cx, |p| p.rename_map(id, &name));
                                    });
                                }),
                        ),
                )
        });
    }

    pub(crate) fn render_map(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let toolbar = self.map_toolbar(cx).into_any_element();
        let Some((id, layout)) = self.map_layout() else {
            return v_flex()
                .size_full()
                .child(toolbar)
                .child(
                    v_flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap(SPACE_4)
                        .text_color(t.fg_muted)
                        .child(
                            div()
                                .max_w(px(460.))
                                .text_center()
                                .child(tr(
                                    "A concept map lays out codes, cases, memos and passages with the links between them. Make one, then add a code with its related items.",
                                    "Peta konsep menata kode, kasus, memo, dan kutipan beserta tautan di antaranya. Buat peta, lalu tambahkan kode dengan item terkaitnya.",
                                )),
                        )
                        .child(
                            Button::new("qual-map-new")
                                .icon(Lucide::Network)
                                .label(tr("New Map", "Peta Baru"))
                                .small()
                                .primary()
                                .on_click(cx.listener(|this, _, _, cx| this.new_map(cx))),
                        ),
                )
                .into_any_element();
        };
        // Fit once when a map opens (after the area is measured).
        if self.map_state.fitted != Some(id) && self.map_state.bounds.get().size.width > px(10.) {
            self.fit_map();
        }
        let (pan, zoom) = (self.map_state.pan, self.map_state.zoom);
        let selected = self.map_state.selected;
        let link_drag = match self.map_state.drag {
            Some(MapDrag::Link { from, at }) => layout
                .boxes
                .iter()
                .find(|b| b.item == from)
                .map(|b| (b.center(), at)),
            _ => None,
        };
        let empty = layout.boxes.is_empty();
        let colors = (
            t.fg_muted,
            t.border_strong,
            t.elevated,
            t.fg,
            t.accent,
            t.border,
        );
        let bounds_cell = self.map_state.bounds.clone();
        let entity = cx.entity().downgrade();
        let canvas = canvas(
            move |bounds, _, cx| {
                let old = bounds_cell.replace(bounds);
                if old.size != bounds.size {
                    let entity = entity.clone();
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            move |bounds, _, window, cx| {
                let (link_c, line_c, label_bg, fg, accent, border) = colors;
                let at = |p: [f32; 2]| {
                    point(
                        bounds.origin.x + pan.x + px(p[0] * zoom),
                        bounds.origin.y + pan.y + px(p[1] * zoom),
                    )
                };
                let font = window.text_style().font();
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    // Lines.
                    let mut labels: Vec<([f32; 2], String)> = Vec::new();
                    for e in &layout.edges {
                        let (a, b) = (&layout.boxes[e.from], &layout.boxes[e.to]);
                        let (pa, pb) = (a.exit(b.center()), b.exit(a.center()));
                        let is_link = matches!(e.kind, EdgeKind::Link(_));
                        let color = if is_link { link_c } else { line_c };
                        let width = px((1.4 * zoom).clamp(0.8, 2.4));
                        let mut pathb = PathBuilder::stroke(width);
                        match edge_dash(e.kind) {
                            None => {
                                pathb.move_to(at(pa));
                                pathb.line_to(at(pb));
                            }
                            Some(d) => {
                                let (on, off) = if d == "2 3" { (2., 3.) } else { (6., 4.) };
                                dashes(&mut pathb, at(pa), at(pb), on * zoom, off * zoom);
                            }
                        }
                        if let Ok(path) = pathb.build() {
                            window.paint_path(path, color);
                        }
                        if is_link {
                            let mut heads = Vec::new();
                            if e.direction != Direction::None {
                                heads.push((pa, pb));
                            }
                            if e.direction == Direction::Both {
                                heads.push((pb, pa));
                            }
                            for (from, tip) in heads {
                                let tri = arrow_head(from, tip, 9.);
                                let mut f = PathBuilder::fill();
                                f.move_to(at(tri[0]));
                                f.line_to(at(tri[1]));
                                f.line_to(at(tri[2]));
                                f.close();
                                if let Ok(path) = f.build() {
                                    window.paint_path(path, color);
                                }
                            }
                        }
                        if !e.label.is_empty() {
                            labels.push((
                                [(pa[0] + pb[0]) / 2., (pa[1] + pb[1]) / 2.],
                                e.label.clone(),
                            ));
                        }
                    }
                    if let Some((from, to)) = link_drag {
                        let mut pathb = PathBuilder::stroke(px(1.6));
                        pathb.move_to(at(from));
                        pathb.line_to(to);
                        if let Ok(path) = pathb.build() {
                            window.paint_path(path, accent);
                        }
                    }
                    let ts = window.text_system().clone();
                    let shape = |text: &str, size: Pixels, color: Hsla, weight: FontWeight| {
                        let run = TextRun {
                            len: text.len(),
                            font: Font {
                                weight,
                                ..font.clone()
                            },
                            color,
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        ts.shape_line(SharedString::from(text.to_owned()), size, &[run], None)
                    };
                    // Boxes.
                    for b in &layout.boxes {
                        let (fill_hex, stroke_hex, radius) = node_look(b);
                        let o = at([b.x, b.y]);
                        let r = Bounds::new(o, size(px(b.w * zoom), px(b.h * zoom)));
                        let on = selected == Some(b.item);
                        window.paint_quad(quad(
                            r,
                            px(radius * zoom),
                            hex_color(&fill_hex),
                            px(if on { 2.5 } else { 1.4 }),
                            if on { accent } else { hex_color(&stroke_hex) },
                            BorderStyle::default(),
                        ));
                        if matches!(b.item, Item::Segment(_)) {
                            window.paint_quad(gpui_kit::fill(
                                Bounds::new(o, size(px(4. * zoom), px(b.h * zoom))),
                                hex_color(&stroke_hex),
                            ));
                        }
                        if zoom < 0.35 {
                            continue;
                        }
                        let ink = hex_color("#1F2430");
                        let kind = shape(
                            &b.kind.to_uppercase(),
                            px(9.5 * zoom),
                            hex_color("#6B7280"),
                            FontWeight::SEMIBOLD,
                        );
                        let _ = kind.paint(
                            point(o.x + px(PAD * zoom), o.y + px((PAD - 4.) * zoom)),
                            px(CAPTION_H * zoom),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                        let weight = if matches!(b.item, Item::Code(_)) {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        };
                        for (i, text) in b.lines.iter().enumerate() {
                            let line = shape(text, px(12. * zoom), ink, weight);
                            let _ = line.paint(
                                point(
                                    o.x + px(PAD * zoom),
                                    o.y + px((PAD - 4. + CAPTION_H + i as f32 * LINE_H) * zoom),
                                ),
                                px(LINE_H * zoom),
                                TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    }
                    // Line labels over the boxes.
                    for (mid, text) in labels {
                        let line = shape(
                            &text,
                            px(10.5 * zoom.clamp(0.7, 1.3)),
                            fg,
                            FontWeight::NORMAL,
                        );
                        let c = at(mid);
                        let w = line.width + px(10.);
                        let h = px(16. * zoom.clamp(0.7, 1.3));
                        let r = Bounds::new(point(c.x - w / 2., c.y - h / 2.), size(w, h));
                        window.paint_quad(quad(
                            r,
                            h / 2.,
                            label_bg,
                            px(1.),
                            border,
                            BorderStyle::default(),
                        ));
                        let _ = line.paint(
                            point(r.origin.x + px(5.), r.origin.y),
                            h,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                });
            },
        )
        .size_full();
        let hint = div()
            .absolute()
            .bottom(SPACE_5)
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
                    .text_size(FONT_CAPTION)
                    .text_color(t.fg_muted)
                    .child(if empty {
                        tr(
                            "Add a code with its related items to start the map.",
                            "Tambahkan kode beserta item terkaitnya untuk memulai peta.",
                        )
                    } else {
                        tr(
                            "Drag to move · Shift+drag from one box to another to link them · double-click to open",
                            "Seret untuk memindah · Shift+seret dari satu kotak ke kotak lain untuk menautkan · klik ganda untuk membuka",
                        )
                    }),
            );
        v_flex()
            .size_full()
            .child(toolbar)
            .child(
                div()
                    .id("qual-map")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .bg(t.bg)
                    .cursor(match self.map_state.drag {
                        Some(MapDrag::Pan { .. }) => CursorStyle::ClosedHand,
                        Some(MapDrag::Link { .. }) => CursorStyle::Crosshair,
                        _ => CursorStyle::Arrow,
                    })
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_map_down))
                    .on_mouse_move(cx.listener(Self::on_map_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_map_up))
                    .on_scroll(cx.listener(Self::on_map_scroll))
                    .child(canvas)
                    .child(hint),
            )
            .into_any_element()
    }
}

/// A dashed line from `a` to `b` into `pb`.
fn dashes(pb: &mut PathBuilder, a: Point<Pixels>, b: Point<Pixels>, on: f32, off: f32) {
    let (dx, dy) = (f32::from(b.x - a.x), f32::from(b.y - a.y));
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.5 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let step = (on + off).max(1.);
    let mut d = 0.;
    while d < len {
        let e = (d + on).min(len);
        pb.move_to(point(a.x + px(ux * d), a.y + px(uy * d)));
        pb.line_to(point(a.x + px(ux * e), a.y + px(uy * e)));
        d += step;
    }
}
