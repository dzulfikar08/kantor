//! Concept maps (NVivo's concept and project maps, ATLAS.ti's networks):
//! codes, cases, transcripts, memos and segments placed on a canvas,
//! with the lines between them drawn from the project: its links (with
//! their relation), a code's sub-codes, a memo's item, a segment's code,
//! and how many segments of a code a case has.
//!
//! A map keeps only the items and where they are; the lines are the
//! project's, so a link made anywhere shows on every map holding both
//! ends. [`Project::map_layout`] gives the boxes and lines the app paints
//! and [`svg`] writes (PNG through resvg, [`png`]).

use std::collections::HashMap;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::links::{Direction, Item};
use crate::model::{Id, MemoTarget, Project, fold};
use crate::report::Lang;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Map {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub nodes: Vec<Node>,
}

/// An item on a map: its centre in map units (pixels at 100 %).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub item: Item,
    pub x: f32,
    pub y: f32,
}

/// What a line between two boxes stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    /// A link (its id).
    Link(Id),
    /// A code and one of its sub-codes.
    Parent,
    /// A memo and the item it is written on.
    Memo,
    /// A segment and its code (or its case).
    Coded,
    /// A code and a case: the case's segments of the code (and its
    /// sub-codes).
    Cases(usize),
    /// A transcript and its case.
    Source,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    /// Indices into the map's nodes.
    pub from: usize,
    pub to: usize,
    pub kind: EdgeKind,
    pub label: String,
    pub direction: Direction,
}

/// A node's box.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeBox {
    pub item: Item,
    /// Top left and size, map units.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// "Code", "Kasus"…
    pub kind: String,
    pub lines: Vec<String>,
    /// The code's colour (codes and segments).
    pub color: Option<String>,
}

impl NodeBox {
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }

    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[0] <= self.x + self.w && p[1] >= self.y && p[1] <= self.y + self.h
    }

    /// Where the line from the centre towards `to` leaves the box.
    pub fn exit(&self, to: [f32; 2]) -> [f32; 2] {
        let c = self.center();
        let (dx, dy) = (to[0] - c[0], to[1] - c[1]);
        if dx.abs() < 1e-3 && dy.abs() < 1e-3 {
            return c;
        }
        let sx = if dx.abs() > 1e-3 {
            (self.w / 2.0) / dx.abs()
        } else {
            f32::INFINITY
        };
        let sy = if dy.abs() > 1e-3 {
            (self.h / 2.0) / dy.abs()
        } else {
            f32::INFINITY
        };
        let s = sx.min(sy).min(1.0);
        [c[0] + dx * s, c[1] + dy * s]
    }
}

/// A map ready to draw.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub boxes: Vec<NodeBox>,
    pub edges: Vec<Edge>,
    /// Left, top, right, bottom of everything (map units).
    pub bounds: [f32; 4],
}

/// Characters per line and lines of a box's label.
const LINE_CHARS: usize = 26;
/// Average width of a character of the 12 px label font.
pub const CHAR_W: f32 = 7.2;
pub const LINE_H: f32 = 16.0;
/// Height of the kind caption above the label.
pub const CAPTION_H: f32 = 14.0;
pub const PAD: f32 = 10.0;

/// `text` wrapped at words into at most `lines` lines of `width`
/// characters (the last cut with "…").
pub fn wrap(text: &str, width: usize, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut cut = false;
    for (i, w) in words.iter().enumerate() {
        let len = cur.chars().count();
        if len > 0 && len + 1 + w.chars().count() > width {
            out.push(std::mem::take(&mut cur));
            if out.len() == lines {
                cut = i < words.len();
                break;
            }
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        // A word longer than a line is cut.
        if w.chars().count() > width {
            cur.push_str(&w.chars().take(width - 1).collect::<String>());
            cur.push('…');
        } else {
            cur.push_str(w);
        }
    }
    if !cur.is_empty() && out.len() < lines {
        out.push(cur);
    }
    if cut && let Some(last) = out.last_mut() {
        let keep: String = last.chars().take(width.saturating_sub(1)).collect();
        *last = format!("{}…", keep.trim_end_matches([',', '.', ';', ':', ' ']));
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

impl Project {
    pub fn map(&self, id: Id) -> Option<&Map> {
        self.maps.iter().find(|m| m.id == id)
    }

    pub fn find_map(&self, name: &str) -> Option<Id> {
        let want = fold(name);
        self.maps
            .iter()
            .find(|m| fold(&m.name) == want)
            .map(|m| m.id)
    }

    fn map_mut(&mut self, id: Id) -> Result<&mut Map> {
        self.maps
            .iter_mut()
            .find(|m| m.id == id)
            .ok_or_else(|| anyhow::anyhow!("no map {id}"))
    }

    pub fn add_map(&mut self, name: &str) -> Result<Id> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a map needs a name");
        }
        if self.find_map(name).is_some() {
            bail!("there is already a map named {name}");
        }
        let id = self.alloc();
        self.maps.push(Map {
            id,
            name: name.to_owned(),
            nodes: Vec::new(),
        });
        Ok(id)
    }

    pub fn rename_map(&mut self, id: Id, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a map needs a name");
        }
        if self
            .maps
            .iter()
            .any(|m| m.id != id && fold(&m.name) == fold(name))
        {
            bail!("there is already a map named {name}");
        }
        self.map_mut(id)?.name = name.to_owned();
        Ok(())
    }

    pub fn remove_map(&mut self, id: Id) {
        self.maps.retain(|m| m.id != id);
    }

    /// The size of an item's box (map units).
    pub fn node_size(&self, item: Item, lang: Lang) -> [f32; 2] {
        let lines = self.node_lines(item, lang);
        let chars = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let w =
            (chars as f32 * CHAR_W + 2.0 * PAD).clamp(96.0, LINE_CHARS as f32 * CHAR_W + 2.0 * PAD);
        let h = CAPTION_H + lines.len() as f32 * LINE_H + 2.0 * PAD - 4.0;
        [w, h]
    }

    fn node_lines(&self, item: Item, lang: Lang) -> Vec<String> {
        let (label, lines) = match item {
            Item::Code(c) => (self.code(c).map(|c| c.name.clone()).unwrap_or_default(), 2),
            Item::Segment(_) | Item::Memo(_) => (self.item_label(item, lang, 120), 4),
            _ => (self.item_label(item, lang, 80), 2),
        };
        wrap(&label, LINE_CHARS, lines)
    }

    /// Put `item` on a map at `at` (its centre), else in a free place
    /// near the map's middle. `false` when it was already there.
    pub fn map_add(&mut self, map: Id, item: Item, at: Option<[f32; 2]>) -> Result<bool> {
        if !self.has_item(item) {
            bail!("no {item:?} to put on the map");
        }
        let m = self
            .map(map)
            .ok_or_else(|| anyhow::anyhow!("no map {map}"))?;
        if m.nodes.iter().any(|n| n.item == item) {
            return Ok(false);
        }
        let [x, y] = match at {
            Some(p) => p,
            None => {
                let mid = if m.nodes.is_empty() {
                    [0.0, 0.0]
                } else {
                    let n = m.nodes.len() as f32;
                    [
                        m.nodes.iter().map(|n| n.x).sum::<f32>() / n,
                        m.nodes.iter().map(|n| n.y).sum::<f32>() / n,
                    ]
                };
                self.free_spot(map, item, mid, Lang::En)
            }
        };
        self.map_mut(map)?.nodes.push(Node { item, x, y });
        Ok(true)
    }

    /// A place near `near` where `item`'s box overlaps no other (a
    /// spiral outwards).
    fn free_spot(&self, map: Id, item: Item, near: [f32; 2], lang: Lang) -> [f32; 2] {
        let Some(m) = self.map(map) else { return near };
        let [w, h] = self.node_size(item, lang);
        let others: Vec<(f32, f32, f32, f32)> = m
            .nodes
            .iter()
            .map(|n| {
                let [nw, nh] = self.node_size(n.item, lang);
                (n.x - nw / 2.0, n.y - nh / 2.0, nw, nh)
            })
            .collect();
        let free = |x: f32, y: f32| {
            let gap = 28.0;
            others.iter().all(|&(ox, oy, ow, oh)| {
                x - w / 2.0 >= ox + ow + gap
                    || x + w / 2.0 + gap <= ox
                    || y - h / 2.0 >= oy + oh + gap
                    || y + h / 2.0 + gap <= oy
            })
        };
        if free(near[0], near[1]) {
            return near;
        }
        for ring in 1..60 {
            let r = ring as f32 * 60.0;
            let steps = 8 * ring;
            for k in 0..steps {
                let a = k as f32 / steps as f32 * std::f32::consts::TAU;
                let (x, y) = (near[0] + r * a.cos(), near[1] + r * 0.7 * a.sin());
                if free(x, y) {
                    return [x.round(), y.round()];
                }
            }
        }
        [near[0], near[1] + 80.0 * others.len() as f32]
    }

    /// Items related to `item`: linked items, memos about it, and for a
    /// code its parent, sub-codes and the cases with most of its
    /// segments; for a case the codes it has most of; for a segment its
    /// code and case; for a memo the item it is on.
    pub fn related_items(&self, item: Item) -> Vec<Item> {
        let mut out: Vec<Item> = Vec::new();
        let push = |i: Item, out: &mut Vec<Item>| {
            if i != item && !out.contains(&i) {
                out.push(i);
            }
        };
        match item {
            Item::Code(c) => {
                if let Some(p) = self.code(c).and_then(|x| x.parent) {
                    push(Item::Code(p), &mut out);
                }
                for k in self.children(Some(c)) {
                    push(Item::Code(k), &mut out);
                }
                let tree = self.subtree(c);
                let mut by_case: HashMap<Id, usize> = HashMap::new();
                for s in self.segments.iter().filter(|s| tree.contains(&s.code)) {
                    if let Some(k) = self.case_of(s) {
                        *by_case.entry(k).or_default() += 1;
                    }
                }
                let mut cases: Vec<(Id, usize)> = by_case.into_iter().collect();
                cases.sort_by_key(|&(k, n)| (std::cmp::Reverse(n), k));
                for (k, _) in cases.into_iter().take(8) {
                    push(Item::Case(k), &mut out);
                }
            }
            Item::Case(k) => {
                let mut by_code: HashMap<Id, usize> = HashMap::new();
                for s in self.segments.iter().filter(|s| self.case_of(s) == Some(k)) {
                    *by_code.entry(s.code).or_default() += 1;
                }
                let mut codes: Vec<(Id, usize)> = by_code.into_iter().collect();
                codes.sort_by_key(|&(c, n)| (std::cmp::Reverse(n), c));
                for (c, _) in codes.into_iter().take(8) {
                    push(Item::Code(c), &mut out);
                }
            }
            Item::Segment(s) => {
                if let Some(seg) = self.segment(s) {
                    push(Item::Code(seg.code), &mut out);
                    if let Some(k) = self.case_of(seg) {
                        push(Item::Case(k), &mut out);
                    }
                }
            }
            Item::Memo(m) => {
                if let Some(t) = self.memo(m).map(|m| m.target) {
                    match t {
                        MemoTarget::Code(i) => push(Item::Code(i), &mut out),
                        MemoTarget::Segment(i) => push(Item::Segment(i), &mut out),
                        MemoTarget::Case(i) => push(Item::Case(i), &mut out),
                        MemoTarget::Source(i) => push(Item::Source(i), &mut out),
                        MemoTarget::Project => {}
                    }
                }
            }
            Item::Source(s) => {
                if let Some(src) = self.source(s) {
                    if let Some(k) = src.case {
                        push(Item::Case(k), &mut out);
                    }
                    for t in &src.turns {
                        if let Some(k) = t.case {
                            push(Item::Case(k), &mut out);
                        }
                    }
                }
            }
        }
        for l in self.links_of(item) {
            push(if l.from == item { l.to } else { l.from }, &mut out);
        }
        for m in self.memos_about(item) {
            push(Item::Memo(m), &mut out);
        }
        out
    }

    /// Put `item` and the items related to it on a map, around it.
    /// Returns how many were added.
    pub fn map_add_related(&mut self, map: Id, item: Item) -> Result<usize> {
        let mut n = usize::from(self.map_add(map, item, None)?);
        let Some(c) = self
            .map(map)
            .and_then(|m| m.nodes.iter().find(|x| x.item == item))
            .map(|x| [x.x, x.y])
        else {
            return Ok(n);
        };
        let rel: Vec<Item> = self
            .related_items(item)
            .into_iter()
            .filter(|i| {
                self.map(map)
                    .is_some_and(|m| !m.nodes.iter().any(|x| x.item == *i))
            })
            .take(16)
            .collect();
        let count = rel.len().max(1) as f32;
        for (k, i) in rel.into_iter().enumerate() {
            let a = k as f32 / count * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            let want = [
                (c[0] + 260.0 * a.cos()).round(),
                (c[1] + 170.0 * a.sin()).round(),
            ];
            let at = self.free_spot(map, i, want, Lang::En);
            if self.map_add(map, i, Some(at))? {
                n += 1;
            }
        }
        Ok(n)
    }

    /// Move an item on a map (its centre).
    pub fn map_move(&mut self, map: Id, item: Item, x: f32, y: f32) -> Result<()> {
        let m = self.map_mut(map)?;
        match m.nodes.iter_mut().find(|n| n.item == item) {
            Some(n) => {
                n.x = x.round();
                n.y = y.round();
                Ok(())
            }
            None => bail!("that item isn't on the map"),
        }
    }

    pub fn map_remove(&mut self, map: Id, item: Item) -> Result<()> {
        self.map_mut(map)?.nodes.retain(|n| n.item != item);
        Ok(())
    }

    /// The lines between a map's items.
    pub fn map_edges(&self, map: Id, lang: Lang) -> Vec<Edge> {
        let Some(m) = self.map(map) else {
            return Vec::new();
        };
        let at: HashMap<Item, usize> = m
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.item, i))
            .collect();
        let mut out: Vec<Edge> = Vec::new();
        let mut add = |a: Item, b: Item, kind: EdgeKind, label: String, d: Direction| {
            if let (Some(&from), Some(&to)) = (at.get(&a), at.get(&b))
                && from != to
            {
                out.push(Edge {
                    from,
                    to,
                    kind,
                    label,
                    direction: d,
                });
            }
        };
        for l in &self.links {
            add(
                l.from,
                l.to,
                EdgeKind::Link(l.id),
                crate::links::relation_label(&l.relation, lang),
                l.direction,
            );
        }
        for n in &m.nodes {
            match n.item {
                Item::Code(c) => {
                    if let Some(p) = self.code(c).and_then(|x| x.parent) {
                        add(
                            Item::Code(p),
                            n.item,
                            EdgeKind::Parent,
                            String::new(),
                            Direction::None,
                        );
                    }
                    // Code × case counts: the code's own segments and
                    // those of sub-codes that aren't on the map (their
                    // own lines count them).
                    let tree: Vec<Id> = self
                        .subtree(c)
                        .into_iter()
                        .filter(|&k| k == c || !at.contains_key(&Item::Code(k)))
                        .collect();
                    for other in &m.nodes {
                        if let Item::Case(k) = other.item {
                            let count = self
                                .segments
                                .iter()
                                .filter(|s| tree.contains(&s.code) && self.case_of(s) == Some(k))
                                .count();
                            if count > 0 {
                                add(
                                    other.item,
                                    n.item,
                                    EdgeKind::Cases(count),
                                    format!("{count}"),
                                    Direction::None,
                                );
                            }
                        }
                    }
                }
                Item::Segment(s) => {
                    if let Some(seg) = self.segment(s) {
                        add(
                            n.item,
                            Item::Code(seg.code),
                            EdgeKind::Coded,
                            String::new(),
                            Direction::None,
                        );
                        if let Some(k) = self.case_of(seg) {
                            add(
                                Item::Case(k),
                                n.item,
                                EdgeKind::Coded,
                                String::new(),
                                Direction::None,
                            );
                        }
                    }
                }
                Item::Memo(i) => {
                    let target = self.memo(i).and_then(|m| match m.target {
                        MemoTarget::Code(x) => Some(Item::Code(x)),
                        MemoTarget::Segment(x) => Some(Item::Segment(x)),
                        MemoTarget::Case(x) => Some(Item::Case(x)),
                        MemoTarget::Source(x) => Some(Item::Source(x)),
                        MemoTarget::Project => None,
                    });
                    if let Some(t) = target {
                        add(n.item, t, EdgeKind::Memo, String::new(), Direction::None);
                    }
                }
                Item::Source(s) => {
                    if let Some(src) = self.source(s) {
                        let mut cases: Vec<Id> = src.case.into_iter().collect();
                        cases.extend(src.turns.iter().filter_map(|t| t.case));
                        cases.dedup();
                        for k in cases {
                            add(
                                n.item,
                                Item::Case(k),
                                EdgeKind::Source,
                                String::new(),
                                Direction::None,
                            );
                        }
                    }
                }
                Item::Case(_) => {}
            }
        }
        // A pair joined by a link needn't show a structural line too.
        let linked: Vec<(usize, usize)> = out
            .iter()
            .filter(|e| matches!(e.kind, EdgeKind::Link(_)))
            .map(|e| (e.from.min(e.to), e.from.max(e.to)))
            .collect();
        out.retain(|e| {
            matches!(e.kind, EdgeKind::Link(_) | EdgeKind::Cases(_))
                || !linked.contains(&(e.from.min(e.to), e.from.max(e.to)))
        });
        let mut seen: Vec<(usize, usize, String)> = Vec::new();
        out.retain(|e| {
            let k = (e.from.min(e.to), e.from.max(e.to), e.label.clone());
            let new = !seen.contains(&k);
            seen.push(k);
            new
        });
        out
    }

    /// A map's boxes and lines.
    pub fn map_layout(&self, map: Id, lang: Lang) -> Layout {
        let Some(m) = self.map(map) else {
            return Layout::default();
        };
        let mut boxes = Vec::new();
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for n in &m.nodes {
            let [w, h] = self.node_size(n.item, lang);
            let color = match n.item {
                Item::Code(c) => self.code(c).map(|c| c.color.clone()),
                Item::Segment(s) => self
                    .segment(s)
                    .and_then(|s| self.code(s.code))
                    .map(|c| c.color.clone()),
                _ => None,
            };
            let nb = NodeBox {
                item: n.item,
                x: n.x - w / 2.0,
                y: n.y - h / 2.0,
                w,
                h,
                kind: Project::item_kind(n.item, lang).to_owned(),
                lines: self.node_lines(n.item, lang),
                color,
            };
            b = [
                b[0].min(nb.x),
                b[1].min(nb.y),
                b[2].max(nb.x + w),
                b[3].max(nb.y + h),
            ];
            boxes.push(nb);
        }
        if boxes.is_empty() {
            b = [0.0; 4];
        }
        Layout {
            boxes,
            edges: self.map_edges(map, lang),
            bounds: b,
        }
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Fill and border of a box (`#RRGGBB`), and its corner radius.
pub fn node_look(b: &NodeBox) -> (String, String, f32) {
    match b.item {
        Item::Code(_) => {
            let c = b.color.clone().unwrap_or_else(|| "#5C6BC0".into());
            (tint(&c, 0.16), c, 8.0)
        }
        Item::Segment(_) => (
            "#FFFFFF".into(),
            b.color.clone().unwrap_or_else(|| "#888888".into()),
            3.0,
        ),
        Item::Case(_) => ("#EEF2F7".into(), "#7A8699".into(), 16.0),
        Item::Memo(_) => ("#FFF6D6".into(), "#D9B23A".into(), 2.0),
        Item::Source(_) => ("#F3F3F1".into(), "#9A9A93".into(), 2.0),
    }
}

/// `color` mixed with white (`amount` of the colour).
pub fn tint(color: &str, amount: f32) -> String {
    let v = u32::from_str_radix(color.trim_start_matches('#'), 16).unwrap_or(0x5C6BC0);
    let mix = |c: u32| {
        let c = c as f32;
        (255.0 - (255.0 - c) * amount).round().clamp(0.0, 255.0) as u32
    };
    format!(
        "#{:02X}{:02X}{:02X}",
        mix((v >> 16) & 0xff),
        mix((v >> 8) & 0xff),
        mix(v & 0xff)
    )
}

/// Dash pattern of a line (`None`: solid).
pub fn edge_dash(k: EdgeKind) -> Option<&'static str> {
    match k {
        EdgeKind::Link(_) | EdgeKind::Cases(_) => None,
        EdgeKind::Parent | EdgeKind::Source => Some("6 4"),
        EdgeKind::Memo | EdgeKind::Coded => Some("2 3"),
    }
}

/// An arrow head at `tip` pointing away from `from`.
pub fn arrow_head(from: [f32; 2], tip: [f32; 2], size: f32) -> [[f32; 2]; 3] {
    let (dx, dy) = (tip[0] - from[0], tip[1] - from[1]);
    let len = (dx * dx + dy * dy).sqrt().max(1e-3);
    let (ux, uy) = (dx / len, dy / len);
    let back = [tip[0] - ux * size, tip[1] - uy * size];
    let side = [-uy * size * 0.5, ux * size * 0.5];
    [
        tip,
        [back[0] + side[0], back[1] + side[1]],
        [back[0] - side[0], back[1] - side[1]],
    ]
}

/// A map as SVG (the same drawing as the app's, for the report and
/// export).
pub fn svg(p: &Project, map: Id, lang: Lang) -> String {
    let l = p.map_layout(map, lang);
    let margin = 24.0;
    let (x0, y0) = (l.bounds[0] - margin, l.bounds[1] - margin);
    let w = (l.bounds[2] - l.bounds[0] + 2.0 * margin).max(200.0);
    let h = (l.bounds[3] - l.bounds[1] + 2.0 * margin).max(120.0);
    let mut s = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.0}\" height=\"{h:.0}\" viewBox=\"{x0:.1} {y0:.1} {w:.1} {h:.1}\" font-family=\"Inter, 'Segoe UI', Helvetica, Arial, sans-serif\">\n<rect x=\"{x0:.1}\" y=\"{y0:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" fill=\"#FFFFFF\"/>\n"
    );
    // Lines under the boxes, their labels over them.
    let mut labels = String::new();
    for e in &l.edges {
        let (a, b) = (&l.boxes[e.from], &l.boxes[e.to]);
        let (pa, pb) = (a.exit(b.center()), b.exit(a.center()));
        let color = if matches!(e.kind, EdgeKind::Link(_)) {
            "#4A5568"
        } else {
            "#A0A7B4"
        };
        let dash = edge_dash(e.kind)
            .map(|d| format!(" stroke-dasharray=\"{d}\""))
            .unwrap_or_default();
        s.push_str(&format!(
            "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"{color}\" stroke-width=\"1.4\"{dash}/>\n",
            pa[0], pa[1], pb[0], pb[1]
        ));
        let mut heads = Vec::new();
        if matches!(e.kind, EdgeKind::Link(_)) {
            if e.direction != Direction::None {
                heads.push((pa, pb));
            }
            if e.direction == Direction::Both {
                heads.push((pb, pa));
            }
        }
        for (from, tip) in heads {
            let [t, l1, r1] = arrow_head(from, tip, 9.0);
            s.push_str(&format!(
                "<polygon points=\"{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}\" fill=\"{color}\"/>\n",
                t[0], t[1], l1[0], l1[1], r1[0], r1[1]
            ));
        }
        if !e.label.is_empty() {
            let mid = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0];
            let lw = e.label.chars().count() as f32 * 5.8 + 10.0;
            labels.push_str(&format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{lw:.1}\" height=\"16\" rx=\"8\" fill=\"#FFFFFF\" stroke=\"#D5D9E0\"/>\n<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"10.5\" fill=\"#4A5568\" text-anchor=\"middle\">{}</text>\n",
                mid[0] - lw / 2.0,
                mid[1] - 8.0,
                mid[0],
                mid[1] + 3.8,
                esc(&e.label)
            ));
        }
    }
    for b in &l.boxes {
        let (fill, stroke, r) = node_look(b);
        s.push_str(&format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"{r}\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1.4\"/>\n",
            b.x, b.y, b.w, b.h
        ));
        if matches!(b.item, Item::Segment(_)) {
            s.push_str(&format!(
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"4\" height=\"{:.1}\" fill=\"{stroke}\"/>\n",
                b.x, b.y, b.h
            ));
        }
        s.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9.5\" fill=\"#6B7280\">{}</text>\n",
            b.x + PAD,
            b.y + PAD + 6.0,
            esc(&b.kind.to_uppercase())
        ));
        for (i, line) in b.lines.iter().enumerate() {
            let weight = if matches!(b.item, Item::Code(_)) {
                " font-weight=\"600\""
            } else {
                ""
            };
            s.push_str(&format!(
                "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"12\" fill=\"#1F2430\"{weight}>{}</text>\n",
                b.x + PAD,
                b.y + PAD + CAPTION_H + 6.0 + i as f32 * LINE_H,
                esc(line)
            ));
        }
    }
    // Line labels over everything, so a short line between two close
    // boxes still shows its relation.
    s.push_str(&labels);
    s.push_str("</svg>\n");
    s
}

/// A map as PNG (2× the map's size, at most `max_side` pixels).
pub fn png(p: &Project, map: Id, lang: Lang, max_side: u32) -> Option<Vec<u8>> {
    let b = p.map_layout(map, lang).bounds;
    let side = ((b[2] - b[0]).max(b[3] - b[1]).max(200.0) + 48.0) * 2.0;
    kantor_metafile::svg_to_png(svg(p, map, lang).as_bytes(), (side as u32).min(max_side))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceKind;

    #[test]
    fn maps_place_items_and_draw_the_project_lines() {
        let mut p = Project::new("t", "Ani");
        let text = "Sinyal sering putus.\nDosen membantu.";
        let s = p.add_source("Rara", SourceKind::Text, text.into());
        let rara = p.case_named("Rara");
        p.set_source_case(s, Some(rara)).unwrap();
        let theme = p.add_code("Hambatan", None).unwrap();
        let k = p.add_code("Jaringan", Some(theme)).unwrap();
        let d = p.add_code("Dukungan", None).unwrap();
        p.apply_code(s, 0..20, k).unwrap();
        p.apply_code(s, 21..36, d).unwrap();
        p.add_link(Item::Code(d), Item::Code(k), "contradicts", "")
            .unwrap();
        let memo = p.add_memo(MemoTarget::Code(k), "Catatan", "Sinyal di desa");
        let map = p.add_map("Model awal").unwrap();
        assert!(p.add_map("model AWAL").is_err());
        let added = p.map_add_related(map, Item::Code(k)).unwrap();
        // The code, its theme, the case, the linked code and the memo.
        assert_eq!(added, 5, "{:?}", p.map(map));
        assert!(!p.map_add(map, Item::Code(k), None).unwrap());
        let l = p.map_layout(map, Lang::Id);
        // No two boxes overlap.
        for (i, a) in l.boxes.iter().enumerate() {
            for b in &l.boxes[i + 1..] {
                let apart =
                    a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{a:?} {b:?}");
            }
        }
        let kinds: Vec<EdgeKind> = l.edges.iter().map(|e| e.kind).collect();
        assert!(kinds.contains(&EdgeKind::Parent));
        assert!(kinds.contains(&EdgeKind::Memo));
        assert!(kinds.contains(&EdgeKind::Cases(1)));
        let link = l
            .edges
            .iter()
            .find(|e| matches!(e.kind, EdgeKind::Link(_)))
            .unwrap();
        assert_eq!(link.label, "bertentangan dengan");
        let svg = svg(&p, map, Lang::Id);
        assert!(svg.contains("bertentangan dengan") && svg.contains("Jaringan"));
        assert!(svg.starts_with("<svg"));
        // Gone items leave the map; maps survive the file.
        p.remove_memo(memo);
        assert_eq!(p.map(map).unwrap().nodes.len(), 4);
        p.map_move(map, Item::Code(k), 10.4, 20.6).unwrap();
        let q = Project::from_json(&p.to_json()).unwrap();
        assert_eq!(q.maps, p.maps);
        assert_eq!(
            q.map(map)
                .unwrap()
                .nodes
                .iter()
                .find(|n| n.item == Item::Code(k))
                .unwrap()
                .x,
            10.0
        );
    }

    #[test]
    fn labels_wrap_at_words() {
        assert_eq!(wrap("satu dua tiga", 8, 2), ["satu dua", "tiga"]);
        let w = wrap("satu dua tiga empat lima enam", 9, 2);
        assert_eq!(w.len(), 2);
        assert!(w[1].ends_with('…'), "{w:?}");
        assert_eq!(wrap("", 9, 2), [""]);
    }
}
