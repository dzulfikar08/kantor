// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// The file format knowledge here (block, chunk and property ids and their
// layout) is ported from libmspub (https://github.com/LibreOffice/libmspub),
// Copyright the libmspub contributors, MPL-2.0.
//! The Escher streams: OfficeArt drawings with Publisher's own anchors
//! (page positions from the page's centre, in EMU) and shape numbers.

use std::collections::HashMap;

use crate::ppt::draw::Props;
use crate::ppt::rec::{Cur, Rec, rt};

/// A rectangle in EMU: left, top, right, bottom.
pub(super) type Rect = [f64; 4];

#[derive(Clone, Debug, Default)]
pub(super) struct Shape<'a> {
    pub seq: u32,
    pub kind: u16,
    pub flags: u32,
    pub props: Props<'a>,
    /// On the page (0, 0 = top left), before rotation.
    pub rect: Rect,
    pub kids: Vec<Shape<'a>>,
    pub is_group: bool,
    /// The table this is a line or a cell of, and which.
    part: Option<(u32, Part)>,
}

/// Tables keep their lines and cell colours as shapes of their own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    /// Along these grid lines: from row and column to row and column.
    Line([u32; 4]),
    /// The look of a cell, by its number.
    Cell(usize),
}

#[derive(Default)]
pub(super) struct Drawings<'a> {
    /// Top-level shapes of every page, bottom to top.
    pub shapes: Vec<Shape<'a>>,
    pub backgrounds: Vec<Shape<'a>>,
    /// The lines and cells of tables, by the table's number.
    pub tables: HashMap<u32, Vec<(Part, Props<'a>)>>,
    /// Which picture of the delay stream each BStore entry is.
    pub pictures: Vec<Option<usize>>,
}

/// Records one after another; the drawing containers have four more bytes
/// after them.
fn records(buf: &[u8]) -> impl Iterator<Item = Rec<'_>> {
    let mut pos = 0usize;
    std::iter::from_fn(move || {
        let r = Rec::at(buf, pos)?;
        let tail = if matches!(r.ty, rt::DGG_CONTAINER | rt::DG_CONTAINER) {
            4
        } else {
            0
        };
        pos += 8 + r.data.len() + tail;
        Some(r)
    })
}

/// The pictures, in order.
pub(super) fn pictures(delay: &[u8]) -> Vec<Rec<'_>> {
    records(delay).collect()
}

/// `(id, value)` pairs of a client anchor or client data (whose length is
/// given twice).
fn values(r: &Rec) -> HashMap<u16, u32> {
    let mut c = Cur::new(r.data.get(4..).unwrap_or_default());
    let mut m = HashMap::new();
    while let (Some(k), Some(v)) = (c.u16(), c.u32()) {
        m.insert(k, v);
    }
    m
}

/// A property table read over `into`. A boolean set (its id ends in 0x3F)
/// only changes the flags it says it uses.
fn read_props<'a>(into: &mut Props<'a>, r: &Rec<'a>) {
    let mut one = Props::default();
    one.read(r);
    for (id, (v, d)) in one.map {
        let v = match into.map.get(&id) {
            Some((old, _)) if id & 0x3F == 0x3F => merge_flags(*old, v),
            _ => v,
        };
        into.map.insert(id, (v, d));
    }
}

fn merge_flags(old: u32, new: u32) -> u32 {
    let used = new >> 16;
    let value = (old & !used & 0xFFFF) | (new & used);
    ((old | new) & 0xFFFF_0000) | value
}

pub(super) fn read<'a>(stream: &'a [u8], page: (i64, i64)) -> Drawings<'a> {
    let mut out = Drawings::default();
    let mut defaults = Props::default();
    let mut next = 0usize;
    for r in records(stream) {
        match r.ty {
            rt::DGG_CONTAINER => {
                for k in r.children() {
                    match k.ty {
                        rt::FOPT | rt::SECONDARY_FOPT | rt::TERTIARY_FOPT => {
                            read_props(&mut defaults, &k)
                        }
                        rt::BSTORE => {
                            out.pictures = k
                                .children()
                                .map(|f| {
                                    // An entry without a picture has no hash.
                                    let used = f
                                        .data
                                        .get(2..18)
                                        .is_some_and(|u| u.iter().any(|b| *b != 0));
                                    used.then(|| {
                                        next += 1;
                                        next - 1
                                    })
                                })
                                .collect();
                        }
                        _ => {}
                    }
                }
            }
            rt::DG_CONTAINER => {
                let cx = Cx {
                    defaults: &defaults,
                    centre: (page.0 as f64 / 2.0, page.1 as f64 / 2.0),
                };
                for k in r.children() {
                    match k.ty {
                        rt::SPGR_CONTAINER => {
                            for s in k.children().skip(1) {
                                match cx.shape(&s, None, 0) {
                                    Some(Shape {
                                        part: Some((table, part)),
                                        props,
                                        ..
                                    }) => {
                                        out.tables.entry(table).or_default().push((part, props));
                                    }
                                    Some(s) => out.shapes.push(s),
                                    None => {}
                                }
                            }
                        }
                        rt::SP_CONTAINER => {
                            if let Some(s) = cx.shape(&k, None, 0) {
                                out.backgrounds.push(s);
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out
}

struct Cx<'d, 'a> {
    defaults: &'d Props<'a>,
    centre: (f64, f64),
}

impl<'a> Cx<'_, 'a> {
    /// A shape or group; `parent` maps the parent group's own coordinates
    /// to the page: (its space, its rectangle).
    fn shape(&self, r: &Rec<'a>, parent: Option<(Rect, Rect)>, depth: u32) -> Option<Shape<'a>> {
        let is_group = r.ty == rt::SPGR_CONTAINER;
        let own = if is_group {
            r.child(rt::SP_CONTAINER)?
        } else {
            Some(*r).filter(|r| r.ty == rt::SP_CONTAINER)?
        };
        let mut s = Shape {
            is_group,
            props: self.defaults.clone(),
            ..Shape::default()
        };
        let mut space = None;
        for c in own.children() {
            match c.ty {
                rt::FSP => {
                    s.kind = c.inst;
                    let mut cur = c.cur();
                    cur.skip(4);
                    s.flags = cur.u32().unwrap_or(0);
                }
                rt::FSPGR => space = rect4(&c),
                rt::FOPT | rt::SECONDARY_FOPT | rt::TERTIARY_FOPT => read_props(&mut s.props, &c),
                rt::CLIENT_DATA => {
                    s.seq = values(&c).get(&0x6801).copied().unwrap_or(0);
                }
                rt::CLIENT_ANCHOR => {
                    let v = values(&c);
                    if let Some(table) = v.get(&0x6802) {
                        let at = |id| v.get(&id).copied().unwrap_or(0);
                        let part = match v.get(&0x2001) {
                            Some(_) => Part::Line([0x2004, 0x2005, 0x2006, 0x2007].map(at)),
                            None => Part::Cell(at(0x2003) as usize),
                        };
                        s.part = Some((*table, part));
                        continue;
                    }
                    let at = |id| v.get(&id).copied().unwrap_or(0) as i32 as f64;
                    let (cx, cy) = self.centre;
                    s.rect = arrange([
                        at(0x2001) + cx,
                        at(0x2002) + cy,
                        at(0x2003) + cx,
                        at(0x2004) + cy,
                    ]);
                }
                rt::CHILD_ANCHOR => {
                    if let (Some(r), Some((sp, to))) = (rect4(&c), parent) {
                        let map = |v: f64, i: usize| {
                            let size = sp[i + 2] - sp[i];
                            let k = if size == 0.0 {
                                1.0
                            } else {
                                (to[i + 2] - to[i]) / size
                            };
                            to[i] + (v - sp[i]) * k
                        };
                        s.rect = arrange([map(r[0], 0), map(r[1], 1), map(r[2], 0), map(r[3], 1)]);
                    }
                }
                _ => {}
            }
        }
        if s.part.is_some() {
            // The document's defaults are for shapes, not for table lines.
            s.props = Props::default();
            for c in own.children() {
                if matches!(c.ty, rt::FOPT | rt::SECONDARY_FOPT | rt::TERTIARY_FOPT) {
                    read_props(&mut s.props, &c);
                }
            }
            return Some(s);
        }
        // Shapes turned near a quarter have the turned bounds.
        let turn = s.rotation();
        if (45.0..135.0).contains(&turn) || (225.0..315.0).contains(&turn) {
            let [l, t, r, b] = s.rect;
            let (cx, cy, w, h) = ((l + r) / 2.0, (t + b) / 2.0, r - l, b - t);
            s.rect = [cx - h / 2.0, cy - w / 2.0, cx + h / 2.0, cy + w / 2.0];
        }
        if is_group && depth < 24 {
            let to = (space.map(arrange).unwrap_or(s.rect), s.rect);
            let mut first = true;
            for c in r.children() {
                if std::mem::take(&mut first) && c.ty == rt::SP_CONTAINER {
                    continue;
                }
                s.kids.extend(self.shape(&c, Some(to), depth + 1));
            }
        }
        Some(s)
    }
}

fn rect4(r: &Rec) -> Option<Rect> {
    let mut c = r.cur();
    Some([
        c.i32()? as f64,
        c.i32()? as f64,
        c.i32()? as f64,
        c.i32()? as f64,
    ])
}

fn arrange([l, t, r, b]: Rect) -> Rect {
    [l.min(r), t.min(b), l.max(r), t.max(b)]
}

impl Shape<'_> {
    /// Clockwise, 0..360.
    pub fn rotation(&self) -> f64 {
        self.props
            .get(4)
            .map_or(0.0, |v| (v as i32 as f64 / 65_536.0).rem_euclid(360.0))
    }

    /// Left, top, right, bottom text margins (EMU).
    pub fn insets(&self) -> [f64; 4] {
        [0x81, 0x82, 0x83, 0x84].map(|id| {
            self.props
                .get(id)
                .map_or(36_576.0, |v| (v as i32 as f64).clamp(0.0, 5e6))
        })
    }

    /// The box objects around it keep clear of, with its wrapping margins.
    pub fn keep_out(&self) -> Rect {
        let m = [0x384, 0x385, 0x386, 0x387].map(|id| {
            self.props
                .get(id)
                .map_or(36_576.0, |v| (v as i32 as f64).clamp(0.0, 5e6))
        });
        let [mut l, mut t, mut r, mut b] = self.rect;
        // The bounds of the turned box.
        let a = self.rotation().to_radians();
        if a != 0.0 {
            let (w, h) = (r - l, b - t);
            let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
            let hw = (w * a.cos().abs() + h * a.sin().abs()) / 2.0;
            let hh = (w * a.sin().abs() + h * a.cos().abs()) / 2.0;
            [l, t, r, b] = [cx - hw, cy - hh, cx + hw, cy + hh];
        }
        [l - m[0], t - m[1], r + m[2], b + m[3]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(ver: u16, ty: u16, data: &[u8]) -> Vec<u8> {
        let mut v = ver.to_le_bytes().to_vec();
        v.extend(ty.to_le_bytes());
        v.extend((data.len() as u32).to_le_bytes());
        v.extend(data);
        v
    }

    #[test]
    fn table_lines_and_cells_go_to_their_table() {
        let shape = |anchor: &[(u16, u32)]| {
            let mut a = 0u32.to_le_bytes().to_vec();
            for (k, v) in anchor {
                a.extend(k.to_le_bytes());
                a.extend(v.to_le_bytes());
            }
            // Its fill is the line's colour.
            let mut fopt = 0x181u16.to_le_bytes().to_vec();
            fopt.extend(0x00FFu32.to_le_bytes());
            let mut d = rec(0x13, rt::FOPT, &fopt);
            d.extend(rec(0, rt::CLIENT_ANCHOR, &a));
            rec(0xF, rt::SP_CONTAINER, &d)
        };
        let mut group = rec(0xF, rt::SP_CONTAINER, &[]);
        // Along the second grid line, across columns 2 and 3; a cell; and a
        // shape on the page.
        group.extend(shape(&[
            (0x2001, 1),
            (0x6802, 7),
            (0x2004, 1),
            (0x2005, 1),
            (0x2006, 1),
            (0x2007, 3),
        ]));
        group.extend(shape(&[(0x6802, 7), (0x2003, 4)]));
        group.extend(shape(&[(0x2001, 10), (0x2002, 20)]));
        let drawing = rec(0xF, rt::SPGR_CONTAINER, &group);
        // The document's shapes have 2 pt lines; table lines don't.
        let mut width = 0x1CBu16.to_le_bytes().to_vec();
        width.extend(25_400u32.to_le_bytes());
        let mut stream = rec(0xF, rt::DGG_CONTAINER, &rec(0x13, rt::FOPT, &width));
        stream.extend([0; 4]);
        stream.extend(rec(0xF, rt::DG_CONTAINER, &drawing));
        stream.extend([0; 4]);
        let d = read(&stream, (1000, 1000));
        assert_eq!(d.shapes.len(), 1);
        assert_eq!(d.shapes[0].props.get(0x1CB), Some(25_400));
        let parts = &d.tables[&7];
        assert_eq!(parts[0].0, Part::Line([1, 1, 1, 3]));
        assert_eq!(parts[1].0, Part::Cell(4));
        assert_eq!(parts[0].1.get(0x181), Some(0xFF));
        assert_eq!(parts[0].1.get(0x1CB), None);
    }

    #[test]
    fn boolean_sets_merge_only_used_flags() {
        // "Has a line", then a later table that only sets another flag.
        assert_eq!(merge_flags(0x0008_0008, 0x0040_0040), 0x0048_0048);
        // Turned off again.
        assert_eq!(merge_flags(0x0008_0008, 0x0008_0000), 0x0008_0000);
    }
}
