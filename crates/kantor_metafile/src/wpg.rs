// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// The record types and their layout, the bitmap compression and the
// default colours are ported from libwpg (https://libwpg.sourceforge.net),
// Copyright Ariya Hidayat, Fridrich Strba, Marc Oude Kotte and the libwpg
// contributors, MPL-2.0. "This product is not manufactured, approved, or
// supported by Corel Corporation or Corel Corporation Limited."

//! WordPerfect Graphics (`.wpg`, versions 1 and 2): the pictures inside
//! WordPerfect documents. Lines, polygons, curves, rectangles, ellipses and
//! arcs, compound shapes, bitmaps, embedded pictures, two-colour gradients
//! and simple text. Charts, brush patterns and PostScript are left out.

use crate::Picture;
use crate::canvas::{Paint, Path, Pt, Seg, Stroke, Svg, Text, Xf, arc_points};
use crate::dib::Rgba;
use crate::rd::{i16_at, i32_at, u8_at, u16_at, u32_at};

/// Most pixels in a bitmap (as for other formats: a damaged size must not
/// fill the memory).
const MAX_PIXELS: usize = 64 << 20;
/// Most groups inside each other.
const MAX_GROUPS: usize = 64;

pub(crate) fn is_wpg(b: &[u8]) -> bool {
    b.starts_with(b"\xFFWPC") && u8_at(b, 9) == 0x16
}

/// Text in WordPerfect's own code page: only ASCII is taken as it is.
fn ascii(c: u8) -> char {
    if (0x20..0x7F).contains(&c) {
        c as char
    } else {
        ' '
    }
}

pub(crate) fn play(b: &[u8]) -> Option<Picture> {
    if u16_at(b, 12) != 0 {
        return None; // Protected with a password.
    }
    let start = u32_at(b, 4) as usize;
    let body = b.get(start..)?;
    let mut p = Player::new(if u8_at(b, 10) == 1 {
        &PALETTE1
    } else {
        &PALETTE2
    });
    match u8_at(b, 10) {
        1 => p.version1(body),
        2 => p.version2(body),
        _ => return None,
    }
    let (w, h) = (p.size.0.abs(), p.size.1.abs());
    if p.svg.drawn == 0 || w < 1.0 || h < 1.0 {
        return None;
    }
    let px = |v: f64, res: f64| (v / res * 96.0).clamp(1.0, 20_000.0);
    Some(Picture {
        svg: p
            .svg
            .finish([0.0, 0.0, w, h], px(w, p.res.0), px(h, p.res.1)),
        width: px(w, p.res.0),
        height: px(h, p.res.1),
        drawn: p.svg.drawn,
        has_text: p.svg.has_text,
    })
}

/// A record's length or extension count: 8, 16 or 32 bits.
fn varint(b: &[u8], at: &mut usize) -> usize {
    let v = u8_at(b, *at) as usize;
    *at += 1;
    if v != 0xFF {
        return v;
    }
    let hi = u16_at(b, *at) as usize;
    *at += 2;
    if hi & 0x8000 == 0 {
        return hi;
    }
    let lo = u16_at(b, *at) as usize;
    *at += 2;
    (hi & 0x7FFF) << 16 | lo
}

#[derive(Clone, Debug)]
enum Fill {
    Solid([u8; 3], f64),
    /// Two colours and an angle (degrees).
    Gradient([u8; 3], [u8; 3], f64),
}

struct Group {
    /// The record that started it.
    kind: u8,
    left: usize,
    compound: Option<Compound>,
}

struct Compound {
    path: Path,
    at: Xf,
    look: Shape,
}

/// What an object's flags say.
#[derive(Clone, Copy, Debug, Default)]
struct Shape {
    filled: bool,
    framed: bool,
    closed: bool,
    winding: bool,
}

struct Player {
    svg: Svg,
    /// Units per inch across and down.
    res: Pt,
    size: Pt,
    /// The picture's corner in its own units.
    corner: Pt,
    double: bool,
    colors: Vec<[u8; 4]>,
    pen: [u8; 3],
    pen_alpha: f64,
    pen_width: f64,
    pen_on: bool,
    dash: Vec<f64>,
    dashes: std::collections::HashMap<u16, Vec<f64>>,
    fill: Fill,
    fill_on: bool,
    angle: f64,
    groups: Vec<Group>,
    /// Where the next bitmap, embedded picture or text goes.
    bitmap: Option<Xf>,
    capsule: Option<Xf>,
    text: Option<(Pt, u8)>,
    font: (f64, [u8; 3], u8, f64),
}

/// Reads one record's fields.
struct Rec<'a> {
    b: &'a [u8],
    at: usize,
    double: bool,
}

impl Rec<'_> {
    fn u8(&mut self) -> u8 {
        self.at += 1;
        u8_at(self.b, self.at - 1)
    }
    fn u16(&mut self) -> u16 {
        self.at += 2;
        u16_at(self.b, self.at - 2)
    }
    fn i16(&mut self) -> f64 {
        self.at += 2;
        f64::from(i16_at(self.b, self.at - 2))
    }
    fn i32(&mut self) -> f64 {
        self.at += 4;
        f64::from(i32_at(self.b, self.at - 4))
    }
    /// A coordinate in the picture's precision.
    fn num(&mut self) -> f64 {
        if self.double {
            self.i32() / 65536.0
        } else {
            self.i16()
        }
    }
    fn pt(&mut self) -> Pt {
        (self.num(), self.num())
    }
    fn left(&self) -> usize {
        self.b.len().saturating_sub(self.at)
    }
    fn rest(&self) -> &[u8] {
        self.b.get(self.at..).unwrap_or_default()
    }
}

impl Player {
    fn new(palette: &[u32; 256]) -> Self {
        Self {
            // Hairlines are a pixel wide at 1200 units to the inch.
            svg: Svg::new(1200.0 / 96.0),
            res: (1200.0, 1200.0),
            size: (0.0, 0.0),
            corner: (0.0, 0.0),
            double: false,
            colors: palette
                .iter()
                .map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8, 255])
                .collect(),
            pen: [0; 3],
            pen_alpha: 1.0,
            pen_width: 0.0,
            pen_on: true,
            dash: Vec::new(),
            dashes: std::collections::HashMap::new(),
            fill: Fill::Solid([0; 3], 1.0),
            fill_on: true,
            angle: 0.0,
            groups: Vec::new(),
            bitmap: None,
            capsule: None,
            text: None,
            font: (0.0, [0; 3], 0, 0.0),
        }
    }

    /// The picture's units (y up) to the drawing's (y down).
    fn page(&self) -> Xf {
        Xf([
            1.0,
            0.0,
            0.0,
            -1.0,
            -self.corner.0,
            self.size.1 + self.corner.1,
        ])
    }

    fn draw(&mut self, path: &Path, look: Shape) {
        let stroke = (look.framed && self.pen_on).then(|| Stroke {
            color: self.pen,
            alpha: self.pen_alpha,
            width: self.pen_width,
            dash: self.dash.clone(),
            cap: "butt",
            join: "round",
            miter: 0.0,
        });
        let fill = (look.filled && self.fill_on).then(|| match self.fill {
            Fill::Solid(c, a) => Paint::Color(c, a),
            Fill::Gradient(a, b, angle) => {
                let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
                let mut see = |p: Pt| {
                    lo = (lo.0.min(p.0), lo.1.min(p.1));
                    hi = (hi.0.max(p.0), hi.1.max(p.1));
                };
                for s in &path.segs {
                    match *s {
                        Seg::M(p) | Seg::L(p) => see(p),
                        Seg::C(p, q, r) => {
                            see(p);
                            see(q);
                            see(r);
                        }
                        Seg::Z => {}
                    }
                }
                let mid = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
                let (s, c) = angle.to_radians().sin_cos();
                // Top to bottom at 0 degrees.
                let half = ((hi.0 - lo.0) * s.abs() + (hi.1 - lo.1) * c.abs()) / 2.0;
                let rgba = |c: [u8; 3]| [c[0], c[1], c[2], 255];
                Paint::Linear(
                    (mid.0 - s * half, mid.1 - c * half),
                    (mid.0 + s * half, mid.1 + c * half),
                    rgba(b),
                    rgba(a),
                )
            }
        });
        self.svg
            .path(path, fill.as_ref(), !look.winding, stroke.as_ref());
    }

    fn image(&mut self, img: &Rgba, at: Xf) {
        if let Some(png) = img.png() {
            self.svg.image(&png, &at, None, 1.0);
        }
    }

    /// The unit square (y down) onto the box between two corners.
    fn boxed(a: Pt, b: Pt) -> Xf {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Xf([x1 - x0, 0.0, 0.0, y1 - y0, x0, y0])
    }

    fn line(
        &mut self,
        text: &str,
        at: Pt,
        anchor: &'static str,
        size: f64,
        bold: bool,
        rgb: [u8; 3],
        turn: f64,
    ) {
        self.svg.text(&Text {
            pos: at,
            xs: None,
            anchor,
            rotate: turn,
            pivot: at,
            size,
            family: "Times New Roman",
            weight: if bold { 700 } else { 400 },
            italic: false,
            underline: false,
            strike: false,
            color: rgb,
            alpha: 1.0,
            text,
            stretch: 1.0,
        });
    }

    // ── version 1 ────────────────────────────────────────────────────────

    fn version1(&mut self, b: &[u8]) {
        let mut at = 0;
        let mut started = false;
        let solid = Shape {
            filled: true,
            framed: true,
            closed: true,
            winding: false,
        };
        let open = Shape {
            filled: false,
            framed: true,
            ..solid
        };
        while at < b.len() {
            let ty = u8_at(b, at);
            at += 1;
            if ty == 0 {
                break;
            }
            let len = varint(b, &mut at);
            let end = at.saturating_add(len).min(b.len());
            let mut r = Rec {
                b: b.get(at..end).unwrap_or_default(),
                at: 0,
                double: false,
            };
            at = end;
            if ty == 0x0F {
                if started {
                    break;
                }
                started = true;
                r.at = 2;
                self.size = (f64::from(r.u16()), f64::from(r.u16()));
                continue;
            }
            if !started {
                continue;
            }
            let m = self.page();
            match ty {
                0x01 => {
                    let (style, c) = (r.u8(), r.u8());
                    self.fill_on = style != 0;
                    let c = self.colors[usize::from(c)];
                    self.fill = Fill::Solid([c[0], c[1], c[2]], 1.0);
                }
                0x02 => {
                    let (style, c, w) = (r.u8(), r.u8(), r.u16());
                    self.pen_on = style != 0 && w != 0;
                    self.pen_width = f64::from(w);
                    let c = self.colors[usize::from(c)];
                    self.pen = [c[0], c[1], c[2]];
                    // Lengths on screen: 85 are a tenth of an inch.
                    let d: &[u8] = match style {
                        2 => &[20, 5],
                        3 => &[4, 4],
                        4 => &[12, 5, 4, 5],
                        5 => &[12, 12],
                        6 => &[9, 4, 2, 4, 2, 4],
                        7 => &[7, 7],
                        8 => &[12, 4, 5, 4],
                        9 => &[22, 4],
                        10 => &[2, 2],
                        11 => &[2, 4],
                        12 => &[6, 6],
                        13 => &[13, 4, 5, 4],
                        14 => &[16, 4, 2, 4],
                        15 => &[13, 3, 3, 3],
                        _ => &[],
                    };
                    self.dash = d.iter().map(|v| f64::from(*v) * 120.0 / 85.0).collect();
                }
                0x05 => {
                    let p = [r.pt(), r.pt()];
                    self.draw(&Path::poly(&p, &m, false), open);
                }
                0x06 | 0x08 => {
                    let n = usize::from(r.u16()).min(r.left() / 4);
                    let p: Vec<Pt> = (0..n).map(|_| r.pt()).collect();
                    let closed = ty == 8;
                    self.draw(
                        &Path::poly(&p, &m, closed),
                        if closed { solid } else { open },
                    );
                }
                0x07 => {
                    let (x, y, w, h) = (r.i16(), r.i16(), r.i16(), r.i16());
                    self.draw(&Path::rect((x, y, x + w, y + h), &m), solid);
                }
                0x09 => {
                    let (c, rx, ry) = (r.pt(), r.i16(), r.i16());
                    let turn = r.i16();
                    let (from, to) = (r.i16(), r.i16());
                    let m = turn_about(c, turn).then(&m);
                    let mut p = Path::default();
                    let mut sweep = (to - from).rem_euclid(360.0);
                    if sweep == 0.0 {
                        sweep = 360.0;
                    }
                    let whole = sweep >= 360.0;
                    arc_points(
                        &mut p,
                        c,
                        (rx, ry),
                        from.to_radians(),
                        sweep.to_radians(),
                        &m,
                        true,
                    );
                    if whole {
                        p.close();
                    }
                    self.draw(&p, if whole { solid } else { open });
                }
                0x0B | 0x14 => {
                    let place = (ty == 0x14).then(|| {
                        r.at = 2;
                        (r.pt(), r.pt())
                    });
                    let (w, h, depth) = (r.u16(), r.u16(), r.u16());
                    let (hres, vres) = (f64::from(r.u16().max(1)), f64::from(r.u16().max(1)));
                    let Some(img) = self.bitmap1(w.into(), h.into(), depth, r.rest()) else {
                        continue;
                    };
                    let size = (f64::from(w) / hres * 1200.0, f64::from(h) / vres * 1200.0);
                    let at = match place {
                        // These positions are in the bitmap's resolution.
                        Some((a, b)) => {
                            let k = |p: Pt| m.apply((p.0 / hres * 1200.0, p.1 / vres * 1200.0));
                            let fit = Self::boxed(k(a), k(b));
                            if fit.det().abs() < 1.0 {
                                Self::boxed((0.0, 0.0), size)
                            } else {
                                fit
                            }
                        }
                        None => Self::boxed((0.0, 0.0), size),
                    };
                    self.image(&img, at);
                }
                0x0C => {
                    let n = usize::from(r.u16());
                    let pos = r.pt();
                    let s: String = r.rest().iter().take(n).map(|c| ascii(*c)).collect();
                    let (size, rgb, align, _) = self.font;
                    let anchor = ["start", "middle", "end"][usize::from(align.min(2))];
                    let size = if size > 0.0 { size } else { 200.0 };
                    self.line(&s, m.apply(pos), anchor, size, false, rgb, 0.0);
                }
                0x0D => {
                    let width = f64::from(r.u16());
                    let size = f64::from(r.u16());
                    r.at = 17;
                    let align = r.u8();
                    r.at = 19;
                    let c = self.colors[usize::from(r.u8())];
                    self.font = (size, [c[0], c[1], c[2]], align, width);
                }
                0x0E => {
                    let (from, n) = (usize::from(r.u16()), usize::from(r.u16()));
                    for k in 0..n.min(r.left() / 3) {
                        let c = [r.u8(), r.u8(), r.u8(), 255];
                        if let Some(slot) = self.colors.get_mut(from + k) {
                            *slot = c;
                        }
                    }
                }
                0x10 => break,
                0x13 => {
                    r.at = 4;
                    let n = usize::from(r.u16()).min(r.left() / 4);
                    let p: Vec<Pt> = (0..n).map(|_| r.pt()).collect();
                    self.draw(&Path::bezier(&p, &m, None), solid);
                }
                _ => {}
            }
        }
    }

    fn bitmap1(&self, w: usize, h: usize, depth: u16, d: &[u8]) -> Option<Rgba> {
        if !matches!(depth, 1 | 2 | 4 | 8) || w == 0 || h == 0 || w * h > MAX_PIXELS {
            return None;
        }
        let row = (w * usize::from(depth)).div_ceil(8);
        let want = row * h;
        // At most 255 bytes, or as many rows, from two or three.
        let mut px = Vec::new();
        let mut i = 0;
        while px.len() < want && i < d.len() {
            let op = d[i];
            i += 1;
            let n = usize::from(op & 0x7F);
            if op & 0x80 != 0 {
                let (n, v) = if n == 0 {
                    (usize::from(u8_at(d, i)), 0xFF)
                } else {
                    (n, u8_at(d, i))
                };
                i += 1;
                px.resize(px.len() + n, v);
            } else if n > 0 {
                px.extend_from_slice(d.get(i..(i + n).min(d.len())).unwrap_or_default());
                i += n;
            } else {
                let n = usize::from(u8_at(d, i));
                i += 1;
                let Some(from) = px.len().checked_sub(row) else {
                    break;
                };
                for _ in 0..n {
                    if px.len() >= want {
                        break;
                    }
                    px.extend_from_within(from..from + row);
                }
            }
        }
        if px.is_empty() {
            return None;
        }
        px.resize(want, 0);
        if depth == 1 {
            return Some(indexed(w, h, 1, row, &px, |i| {
                if i == 0 { [0, 0, 0, 255] } else { [255; 4] }
            }));
        }
        Some(indexed(w, h, depth, row, &px, |i| self.colors[i]))
    }

    // ── version 2 ────────────────────────────────────────────────────────

    fn version2(&mut self, b: &[u8]) {
        let mut at = 0;
        let mut started = false;
        while at + 2 < b.len() {
            let ty = u8_at(b, at + 1);
            at += 2;
            if ty == 0 || ty > 0x3F {
                break;
            }
            let children = varint(b, &mut at);
            let len = varint(b, &mut at);
            let end = at.saturating_add(len).min(b.len());
            let mut r = Rec {
                b: b.get(at..end).unwrap_or_default(),
                at: 0,
                double: self.double,
            };
            at = end;
            if let Some(g) = self.groups.last_mut() {
                g.left = g.left.saturating_sub(1);
            }
            let mut compound = None;
            match ty {
                0x01 if started => break,
                0x01 => {
                    started = true;
                    if !self.start2(&mut r) {
                        return;
                    }
                }
                0x02 => break,
                _ if !started => {}
                0x1A => {
                    let (look, m) = object(&mut r);
                    compound = Some(Compound {
                        path: Path::default(),
                        at: m,
                        look,
                    });
                }
                _ => self.record2(ty, &mut r),
            }
            while self.groups.last().is_some_and(|g| g.left == 0) {
                if let Some(Group {
                    compound: Some(mut c),
                    ..
                }) = self.groups.pop()
                {
                    if c.look.closed {
                        c.path.close();
                    }
                    self.draw(&c.path, c.look);
                }
            }
            if children > 0 {
                if self.groups.len() >= MAX_GROUPS {
                    return;
                }
                self.groups.push(Group {
                    kind: ty,
                    left: children,
                    compound,
                });
            }
        }
    }

    fn start2(&mut self, r: &mut Rec) -> bool {
        let (x, y) = (r.u16(), r.u16());
        if x != 0 && y != 0 {
            self.res = (f64::from(x), f64::from(y));
        }
        self.svg.unit = self.res.0 / 96.0;
        let precision = r.u8();
        if precision > 1 {
            return false;
        }
        self.double = precision == 1;
        r.double = self.double;
        // The viewport comes first.
        r.at += if self.double { 16 } else { 8 };
        let (a, b) = (r.pt(), r.pt());
        self.corner = (a.0.min(b.0), a.1.min(b.1));
        self.size = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
        // Default line styles: dash and gap lengths.
        let styles: [&[u16]; 16] = [
            &[],
            &[218, 73],
            &[145, 73],
            &[73, 73],
            &[36, 36],
            &[18, 18],
            &[18, 55],
            &[18, 55, 18, 55, 18, 127],
            &[164, 55, 18, 55],
            &[145, 36, 18, 36, 18, 36],
            &[91, 55, 91, 55, 18, 55],
            &[91, 36, 91, 36, 18, 36, 18, 36],
            &[182, 73, 73, 73],
            &[182, 36, 55, 36, 55, 36],
            &[255, 73, 266, 73, 73, 73],
            &[273, 36, 273, 36, 55, 36, 55, 36],
        ];
        for (k, s) in styles.iter().enumerate() {
            let s = s.iter().map(|v| f64::from(*v)).collect();
            self.dashes.insert(k as u16, s);
        }
        true
    }

    /// Whether pen and brush records are the picture's (not a compound
    /// shape's parts' or the page's).
    fn takes_style(&self) -> bool {
        self.groups
            .last()
            .is_none_or(|g| g.kind != 0x01 && g.compound.is_none())
    }

    /// Red, green, blue and transparency, 8 or 16 bits each.
    fn color(r: &mut Rec, wide: bool) -> ([u8; 3], f64) {
        let mut c = [0u8; 4];
        for v in &mut c {
            *v = if wide { (r.u16() >> 8) as u8 } else { r.u8() };
        }
        ([c[0], c[1], c[2]], 1.0 - f64::from(c[3]) / 255.0)
    }

    fn record2(&mut self, ty: u8, r: &mut Rec) {
        let page = self.page();
        match ty {
            0x08 => {
                let id = r.u16();
                let n = usize::from(r.u16()).min(r.left() / 4).min(32);
                let d = (0..2 * n).map(|_| r.num().abs()).collect();
                self.dashes.insert(id, d);
            }
            0x0C | 0x0D => {
                let (from, n) = (usize::from(r.u16()), usize::from(r.u16()));
                let wide = ty == 0x0D;
                for k in 0..n.min(r.left() / if wide { 8 } else { 4 }) {
                    let (c, a) = Self::color(r, wide);
                    if let Some(slot) = self.colors.get_mut(from + k) {
                        *slot = [c[0], c[1], c[2], (a * 255.0) as u8];
                    }
                }
            }
            0x25 | 0x26 if self.takes_style() => {
                (self.pen, self.pen_alpha) = Self::color(r, ty == 0x26 && self.double);
            }
            0x29 if self.takes_style() => {
                self.dash = self.dashes.get(&r.u16()).cloned().unwrap_or_default();
            }
            0x2B if self.takes_style() => self.pen_width = f64::from(r.u16()),
            0x2C if self.takes_style() => self.pen_width = r.i32().abs() / 256.0,
            0x2F | 0x30 if self.takes_style() => {
                let fraction = f64::from(r.u16()) / 65536.0;
                self.angle = f64::from(r.u16()) + fraction;
            }
            0x31 | 0x32 if self.takes_style() => {
                let wide = ty == 0x32 && self.double;
                if r.u8() == 0 {
                    let (c, a) = Self::color(r, wide);
                    self.fill = Fill::Solid(c, a);
                } else if r.u16() >= 2 {
                    let (a, b) = (Self::color(r, wide).0, Self::color(r, wide).0);
                    self.fill = Fill::Gradient(a, b, self.angle);
                }
            }
            0x15 | 0x16 | 0x17 => {
                let (look, mut m) = object(r);
                let curve = ty == 0x17;
                let per = if curve { 3 } else { 1 };
                let n = usize::from(r.u16()).min(r.left() / per / if self.double { 8 } else { 4 });
                let parent = self.groups.last().and_then(|g| g.compound.as_ref());
                if let Some(c) = parent {
                    m = m.then(&c.at);
                }
                let m = m.then(&page);
                let mut p = Path::default();
                if curve {
                    let mut out = (0.0, 0.0);
                    for k in 0..n {
                        // The control point before, the point, the one after.
                        let (a, q, z) = (m.apply(r.pt()), m.apply(r.pt()), m.apply(r.pt()));
                        if k == 0 {
                            p.move_to(q);
                        } else {
                            p.cubic(out, a, q);
                        }
                        out = z;
                    }
                } else {
                    let pts: Vec<Pt> = (0..n).map(|_| r.pt()).collect();
                    p = Path::poly(&pts, &m, false);
                }
                let group = self.groups.last_mut();
                if let Some(c) = group.and_then(|g| g.compound.as_mut()) {
                    // Holes: every part is a figure of its own.
                    if c.look.filled {
                        p.close();
                    }
                    c.path.append(&p);
                    return;
                }
                if look.closed || look.filled {
                    p.close();
                }
                self.draw(&p, look);
            }
            0x18 => {
                let (look, m) = object(r);
                let (a, b) = (r.pt(), r.pt());
                let round = r.pt();
                let bx = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
                let m = m.then(&page);
                let p = if round.0 > 0.0 && round.1 > 0.0 {
                    Path::round_rect(bx, (round.0 * 2.0, round.1 * 2.0), &m)
                } else {
                    Path::rect(bx, &m)
                };
                self.draw(&p, look);
            }
            0x19 => {
                let (look, m) = object(r);
                let (c, rad) = (r.pt(), r.pt());
                let (from, to) = (r.pt(), r.pt());
                let m = m.then(&page);
                let ang = |p: Pt| (p.1 / rad.1.max(1e-6)).atan2(p.0 / rad.0.max(1e-6));
                let mut sweep = (ang(to) - ang(from)).rem_euclid(std::f64::consts::TAU);
                let whole = sweep < 1e-6;
                if whole {
                    sweep = std::f64::consts::TAU;
                }
                let mut p = Path::default();
                arc_points(&mut p, c, rad, ang(from), sweep, &m, true);
                if whole {
                    p.close();
                } else if look.filled || look.closed {
                    p.line_to(m.apply(c));
                    p.close();
                }
                self.draw(&p, look);
            }
            0x1B => {
                let (_, m) = object(r);
                let (a, b) = (r.pt(), r.pt());
                // The first corner is the bitmap's lower left one: turns
                // and flips are in the matrix.
                let bx = Self::boxed(a, b).0;
                let up = Xf([bx[0], 0.0, 0.0, -bx[3], bx[4], bx[5] + bx[3]]);
                self.bitmap = Some(up.then(&m).then(&page));
            }
            0x0E => {
                if let Some(at) = self.bitmap.take()
                    && let Some(img) = self.bitmap2(r)
                {
                    self.image(&img, at);
                }
            }
            0x21 => {
                let (_, m) = object(r);
                let (a, b) = (r.pt(), r.pt());
                let m = m.then(&page);
                self.capsule = Some(Self::boxed(m.apply(a), m.apply(b)));
            }
            0x12 => {
                let skip = usize::from(r.u16());
                r.at += skip;
                let d = r.rest();
                // The same picture may follow in several formats.
                if let Some(at) = self.capsule {
                    let bytes = if crate::raster_mime(d).is_some() {
                        Some(d.to_vec())
                    } else if crate::kind(d).is_some_and(|k| k != crate::Kind::Wpg) {
                        crate::to_png(d, 2000)
                    } else {
                        None
                    };
                    if let Some(bytes) = bytes {
                        self.svg.image(&bytes, &at, None, 1.0);
                        self.capsule = None;
                    }
                }
            }
            0x1C => {
                let (_, m) = object(r);
                r.at += 2;
                let p = r.pt();
                self.text = Some((m.then(&page).apply(p), r.u8()));
            }
            0x1D => {
                let (_, m) = object(r);
                let (a, b) = (r.pt(), r.pt());
                let bx = Self::boxed(m.then(&page).apply(a), m.then(&page).apply(b)).0;
                self.text = Some(((bx[4], bx[5]), 0xFF));
            }
            0x0F => {
                if let Some((at, align)) = self.text.take() {
                    self.text2(r.b, at, align);
                }
            }
            _ => {}
        }
    }

    /// Text is a WordPerfect 6 text stream: its lines, with the size,
    /// colour and weight each one starts with.
    fn text2(&mut self, d: &[u8], at: Pt, align: u8) {
        let mut lines: Vec<(String, f64, bool, [u8; 3])> = Vec::new();
        let (mut size, mut bold, mut rgb) = (12.0, false, [0u8; 3]);
        let mut cur = (String::new(), size, bold, rgb);
        let mut i = 0;
        while let Some(&c) = d.get(i) {
            let mut put = |ch: char| {
                if cur.0.is_empty() {
                    cur = (String::new(), size, bold, rgb);
                }
                cur.0.push(ch);
            };
            let mut n = 1;
            match c {
                0x21..=0x7E => put(c as char),
                0x20 | 0x80 | 0x81 => put(' '),
                0x84 => put('-'),
                0xD0..=0xEF => {
                    let len = usize::from(u16_at(d, i + 2));
                    if len >= 10 && u8_at(d, i + len - 1) == c {
                        let ids = if u8_at(d, i + 4) & 0x80 != 0 {
                            1 + 2 * usize::from(u8_at(d, i + 5))
                        } else {
                            0
                        };
                        let v = i + 7 + ids;
                        match (c, u8_at(d, i + 1)) {
                            (0xD0, 0x04..=0x06) => {
                                lines.push(std::mem::take(&mut cur));
                            }
                            (0xD0, 0x01) => put(' '),
                            (0xD4, 0x1B) => size = f64::from(u16_at(d, v)) / 50.0,
                            (0xD4, 0x1A) => size = f64::from(u16_at(d, v + 6)) / 50.0,
                            (0xD4, 0x18) => rgb = [u8_at(d, v), u8_at(d, v + 1), u8_at(d, v + 2)],
                            (0xE0, _) => put(' '),
                            _ => {}
                        }
                        n = len;
                    }
                }
                0xF0..=0xFE => {
                    let len = [4, 5, 3, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 8, 8][usize::from(c - 0xF0)];
                    if u8_at(d, i + len - 1) == c {
                        match (c, u8_at(d, i + 1)) {
                            (0xF0, ch) => put(match (u8_at(d, i + 2), ch) {
                                (0, _) => ascii(ch),
                                (4, 0) => '\u{2022}',
                                (4, 27) => '\u{2018}',
                                (4, 28) => '\u{2019}',
                                (4, 31) => '\u{201D}',
                                (4, 32) => '\u{201C}',
                                (4, 33) => '\u{2013}',
                                (4, 34) => '\u{2014}',
                                (6, 36) => '\u{B0}',
                                _ => ' ',
                            }),
                            (0xF2, 12) => bold = true,
                            (0xF3, 12) => bold = false,
                            _ => {}
                        }
                        n = len;
                    }
                }
                0xCC | 0x87 | 0xB9 => lines.push(std::mem::take(&mut cur)),
                0xCD..=0xCF => put(' '),
                _ => {}
            }
            i += n;
        }
        lines.push(cur);
        let line_at = align != 0xFF;
        let anchor = match align {
            1 => "middle",
            2 => "end",
            _ => "start",
        };
        let mut y = at.1;
        for (text, points, bold, rgb) in lines {
            let size = if points > 0.5 { points } else { 12.0 } / 72.0 * self.res.1;
            // A block's lines go down from its top; a line has its baseline.
            let base = if line_at { y } else { y + size * 0.9 };
            self.line(text.trim_end(), (at.0, base), anchor, size, bold, rgb, 0.0);
            y += size * 1.17;
        }
    }

    fn bitmap2(&self, r: &mut Rec) -> Option<Rgba> {
        let (w, h) = (usize::from(r.u16()), usize::from(r.u16()));
        let (format, packed) = (r.u8(), r.u8());
        if w == 0 || h == 0 || w * h > MAX_PIXELS {
            return None;
        }
        let bits: u16 = match format {
            1 => 1,
            2 => 2,
            3 => 4,
            4 | 12 => 8,
            5..=7 => 16,
            8 => 24,
            9 => 32,
            _ => return None,
        };
        let row = (w * usize::from(bits)).div_ceil(8);
        let want = row * h;
        let px = match packed {
            0 => {
                let mut px = r.rest().to_vec();
                px.resize(want, 0);
                px
            }
            1 => unpack2(r.rest(), row, want)?,
            _ => return None,
        };
        if bits <= 8 && format != 12 {
            return Some(indexed(w, h, bits, row, &px, |i| self.colors[i]));
        }
        let five = |v: u16| ((v & 0x1F) * 255 / 31) as u8;
        let four = |v: u16| ((v & 0xF) * 17) as u8;
        let out = px
            .chunks_exact(usize::from(bits / 8))
            .take(w * h)
            .map(|p| match format {
                12 => [p[0], p[0], p[0], 255],
                5 => [p[1], p[1], p[1], 255],
                6 => {
                    let v = u16::from_le_bytes([p[0], p[1]]);
                    [five(v >> 10), five(v >> 5), five(v), 255]
                }
                7 => {
                    let v = u16::from_le_bytes([p[0], p[1]]);
                    [four(v), four(v >> 4), four(v >> 8), 255]
                }
                8 => [p[0], p[1], p[2], 255],
                _ => [p[0], p[1], p[2], 255 - p[3]],
            })
            .collect();
        Some(Rgba {
            w: w as u32,
            h: h as u32,
            px: out,
        })
    }
}

/// Rotation (degrees, counterclockwise with y up) about a point.
fn turn_about(c: Pt, degrees: f64) -> Xf {
    let (s, k) = degrees.to_radians().sin_cos();
    Xf::translate(-c.0, -c.1)
        .then(&Xf([k, s, -s, k, 0.0, 0.0]))
        .then(&Xf::translate(c.0, c.1))
}

/// An object's flags and its matrix.
fn object(r: &mut Rec) -> (Shape, Xf) {
    let f = r.u16();
    let on = |bit: u16| f >> bit & 1 == 1;
    if on(7) {
        r.at += 4;
    }
    if on(5) && r.u16() & 0x8000 != 0 {
        r.at += 2;
    }
    if on(4) {
        r.at += 4; // The angle; the matrix has it too.
    }
    let mut m = Xf::ID.0;
    let k = |v: f64| v / 65536.0;
    if on(4) || on(3) {
        (m[0], m[3]) = (k(r.i32()), k(r.i32()));
    }
    if on(4) || on(2) {
        (m[2], m[1]) = (k(r.i32()), k(r.i32()));
    }
    if on(1) {
        let x = f64::from(r.u16()) / 65536.0 + r.i32();
        let y = f64::from(r.u16()) / 65536.0 + r.i32();
        (m[4], m[5]) = (x, y);
    }
    if on(0) {
        r.at += 8;
    }
    let look = Shape {
        winding: on(12),
        filled: on(13),
        closed: on(14),
        framed: on(15),
    };
    let m = Xf(m);
    (look, if m.is_finite() { m } else { Xf::ID })
}

/// Pixels of 1, 2, 4 or 8 bits as colours.
fn indexed(
    w: usize,
    h: usize,
    bits: u16,
    row: usize,
    px: &[u8],
    color: impl Fn(usize) -> [u8; 4],
) -> Rgba {
    let bits = usize::from(bits);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let line = &px[y * row..(y + 1) * row];
        for x in 0..w {
            let at = x * bits;
            let v = line[at / 8] >> (8 - bits - at % 8) & (0xFFu16 >> (8 - bits)) as u8;
            out.push(color(usize::from(v)));
        }
    }
    Rgba {
        w: w as u32,
        h: h as u32,
        px: out,
    }
}

/// Version 2 run-length data: runs of items (of 1 byte unless set), rows
/// repeated, and rows stored as the difference from the one above.
fn unpack2(d: &[u8], row: usize, want: usize) -> Option<Vec<u8>> {
    let mut px: Vec<u8> = Vec::new();
    let mut item = vec![0u8; 1];
    let mut xor_at = None;
    let mut i = 0;
    while px.len() < want && i < d.len() {
        let op = d[i];
        i += 1;
        let more = |i: &mut usize| {
            *i += 1;
            usize::from(u8_at(d, *i - 1)) + 1
        };
        match op {
            0x7D => {
                let n = more(&mut i) - 1;
                if n == 0 {
                    return None;
                }
                item = vec![0; n];
            }
            0x7F => px.resize(px.len() + more(&mut i) * item.len(), 0),
            0xFF => px.resize(px.len() + more(&mut i) * item.len(), 0xFF),
            0xFD => {
                for _ in 0..more(&mut i) {
                    px.extend_from_slice(&item);
                }
            }
            0xFE => {
                let n = more(&mut i);
                let from = px.len().checked_sub(row)?;
                for _ in 0..n {
                    if px.len() >= want {
                        break;
                    }
                    px.extend_from_within(from..from + row);
                }
            }
            0x7E => xor_at = Some(px.len() + row),
            0x80.. => {
                for (k, v) in item.iter_mut().enumerate() {
                    *v = u8_at(d, i + k);
                }
                i += item.len();
                for _ in 0..=(op & 0x7F) {
                    px.extend_from_slice(&item);
                }
            }
            _ => {
                let n = (usize::from(op) + 1) * item.len();
                px.extend_from_slice(d.get(i..(i + n).min(d.len())).unwrap_or_default());
                i += n;
            }
        }
        if let Some(end) = xor_at
            && px.len() >= end
        {
            xor_at = None;
            let above = end.checked_sub(2 * row)?;
            for k in 0..row {
                px[end - row + k] ^= px[above + k];
            }
        }
    }
    if px.is_empty() {
        return None;
    }
    px.resize(want, 0);
    Some(px)
}

/// WordPerfect Graphics 1 default colours, `0xRRGGBB`.
#[rustfmt::skip]
const PALETTE1: [u32; 256] = [
    0x000000, 0x00007f, 0x007f00, 0x007f7f, 0x7f0000, 0x7f007f, 0x7f3f00, 0x7f7f7f,
    0xc0c0c0, 0x0000ff, 0x00ff00, 0x00ffff, 0xff0000, 0xff00ff, 0xffff00, 0xffffff,
    0x000000, 0x141414, 0x202020, 0x2c2c2c, 0x383838, 0x454545, 0x515151, 0x616161,
    0x717171, 0x828282, 0x929292, 0xa2a2a2, 0xb6b6b6, 0xcbcbcb, 0xe3e3e3, 0xffffff,
    0x0000ff, 0x4100ff, 0x7d00ff, 0xbe00ff, 0xff00ff, 0xff00be, 0xff007d, 0xff0041,
    0xff0000, 0xff4100, 0xff7d00, 0xffbe00, 0xffff00, 0xbeff00, 0x7dff00, 0x41ff00,
    0x00ff00, 0x00ff41, 0x00ff7d, 0x00ffbe, 0x00ffff, 0x00beff, 0x007dff, 0x0041ff,
    0x7d7dff, 0x9e7dff, 0xbe7dff, 0xdf7dff, 0xff7dff, 0xff7ddf, 0xff7dbe, 0xff7d9e,
    0xff7d7d, 0xff9e7d, 0xffbe7d, 0xffdf7d, 0xffff7d, 0xdfff7d, 0xbeff7d, 0x9eff7d,
    0x7dff7d, 0x7dff9e, 0x7dffbe, 0x7dffdf, 0x7dffff, 0x7ddfff, 0x7dbeff, 0x7d9eff,
    0xb6b6ff, 0xc7b6ff, 0xdbb6ff, 0xebb6ff, 0xffb6ff, 0xffb6eb, 0xffb6db, 0xffb6c7,
    0xffb6b6, 0xffc7b6, 0xffdbb6, 0xffebb6, 0xffffb6, 0xebffb6, 0xdbffb6, 0xc7ffb6,
    0xb6dfb6, 0xb6ffc7, 0xb6ffdb, 0xb6ffeb, 0xb6ffff, 0xb6ebff, 0xb6dbff, 0xb6c7ff,
    0x000071, 0x1c0071, 0x380071, 0x550071, 0x710071, 0x710055, 0x710038, 0x71001c,
    0x710000, 0x711c00, 0x713800, 0x715500, 0x717100, 0x557100, 0x387100, 0x1c7100,
    0x007100, 0x00711c, 0x007138, 0x007155, 0x007171, 0x005571, 0x003871, 0x001c71,
    0x383871, 0x453871, 0x553871, 0x613871, 0x713871, 0x713861, 0x713855, 0x713845,
    0x713838, 0x714538, 0x715538, 0x716138, 0x717138, 0x617138, 0x557138, 0x457138,
    0x387138, 0x387145, 0x387155, 0x387161, 0x387171, 0x386171, 0x385571, 0x384571,
    0x515171, 0x595171, 0x615171, 0x695171, 0x715171, 0x715169, 0x715161, 0x715159,
    0x715151, 0x715951, 0x716151, 0x716951, 0x717151, 0x697151, 0x617151, 0x597151,
    0x517151, 0x517159, 0x517161, 0x517169, 0x517171, 0x516971, 0x516171, 0x515971,
    0x000041, 0x100041, 0x200041, 0x300041, 0x410041, 0x410030, 0x410020, 0x410010,
    0x410000, 0x411000, 0x412000, 0x413000, 0x414100, 0x304100, 0x204100, 0x104100,
    0x004100, 0x004110, 0x004120, 0x004130, 0x004141, 0x003041, 0x002041, 0x001041,
    0x202041, 0x282041, 0x302041, 0x382041, 0x412041, 0x412038, 0x412030, 0x412028,
    0x412020, 0x412820, 0x413020, 0x413820, 0x414120, 0x384120, 0x304120, 0x284120,
    0x204120, 0x204128, 0x204130, 0x204138, 0x204141, 0x203841, 0x203041, 0x202841,
    0x3c3c41, 0x303c41, 0x343c41, 0x3c3c41, 0x413c41, 0x413c3c, 0x413c34, 0x413c30,
    0x413c3c, 0x41303c, 0x41343c, 0x413c3c, 0x41413c, 0x3c413c, 0x34413c, 0x30413c,
    0x2c412c, 0x2c4130, 0x2c4134, 0x2c413c, 0x2c4141, 0x2c3c41, 0x2c3441, 0x2c3041,
    0x000000, 0x000000, 0x000000, 0x000000, 0x000000, 0x000000, 0x000000, 0x000000,
];

/// WordPerfect Graphics 2 default colours, `0xRRGGBB`.
#[rustfmt::skip]
const PALETTE2: [u32; 256] = [
    0x000000, 0xffffff, 0x7f7f7f, 0xbfbfbf, 0x00007f, 0x007f00, 0x007f7f, 0x7f0000,
    0x7f007f, 0x7f7f00, 0x0000ff, 0x00ff00, 0x00ffff, 0xff0000, 0xff00ff, 0xffff00,
    0x000000, 0x111111, 0x222222, 0x333333, 0x444444, 0x555555, 0x666666, 0x777777,
    0x888888, 0x999999, 0xaaaaaa, 0xbbbbbb, 0xcccccc, 0xdddddd, 0xeeeeee, 0xffffff,
    0x7b0000, 0x910000, 0xa70000, 0xbd0000, 0xd30000, 0xe90000, 0xff0000, 0xff1616,
    0xff2c2c, 0xff4242, 0xff5858, 0xff6e6e, 0xff8484, 0xff9a9a, 0xffb0b0, 0xffc6c6,
    0x7b3d00, 0x914800, 0xa75300, 0xbd5e00, 0xd36900, 0xe97400, 0xff7f00, 0xff8a16,
    0xff952c, 0xffa042, 0xffab58, 0xffb66e, 0xffc184, 0xffcc9a, 0xffd7b0, 0xffe2c6,
    0x7b7b00, 0x919100, 0xa7a700, 0xbdbd00, 0xd3d300, 0xe9e900, 0xffff00, 0xffff16,
    0xffff2c, 0xffff42, 0xffff58, 0xffff6e, 0xffff84, 0xffff9a, 0xffffb0, 0xffffc6,
    0x3d7b00, 0x489100, 0x53a700, 0x5ebd00, 0x69d300, 0x74e900, 0x7fff00, 0x8aff16,
    0x95ff2c, 0xa0ff42, 0xabff58, 0xb6ff6e, 0xc1ff84, 0xccff9a, 0xd7ffb0, 0xe2ffc6,
    0x007b00, 0x009100, 0x00a700, 0x00bd00, 0x00d300, 0x00e900, 0x00ff00, 0x16ff16,
    0x2cff2c, 0x42ff42, 0x58ff58, 0x6eff6e, 0x84ff84, 0x9aff9a, 0xb0ffb0, 0xc6ffc6,
    0x007b3d, 0x009148, 0x00a753, 0x00bd5e, 0x00d369, 0x00e974, 0x00ff7f, 0x16ff8a,
    0x2cff95, 0x42ffa0, 0x58ffab, 0x6effb6, 0x84ffc1, 0x9affcc, 0xb0ffd7, 0xc6ffe2,
    0x007b7b, 0x009191, 0x00a7a7, 0x00bdbd, 0x00d3d3, 0x00e9e9, 0x00ffff, 0x16ffff,
    0x2cffff, 0x42ffff, 0x58ffff, 0x6effff, 0x84ffff, 0x9affff, 0xb0ffff, 0xc6ffff,
    0x00567b, 0x006491, 0x0072a7, 0x0080b0, 0x008ed3, 0x009ce4, 0x00aaff, 0x16b1ff,
    0x2cb8ff, 0x42bfff, 0x58c6ff, 0x6ecdff, 0x84d4ff, 0x9adbff, 0xb0e2ff, 0xc6e9ff,
    0x002b7b, 0x003291, 0x0039a7, 0x0040bd, 0x0047d3, 0x004ee4, 0x0055ff, 0x1663ff,
    0x2c71ff, 0x427fff, 0x588dff, 0x6e9bff, 0x84a9ff, 0x9ab7ff, 0xb0c5ff, 0xc6d3ff,
    0x00007b, 0x000091, 0x0000a7, 0x0000bd, 0x0000d3, 0x0000e4, 0x0000ff, 0x1616ff,
    0x2c2cff, 0x4242ff, 0x5858ff, 0x6e6eff, 0x8484ff, 0x9a9aff, 0xb0b0ff, 0xc6c6ff,
    0x3d007b, 0x480091, 0x5300a7, 0x5e00bd, 0x6900d3, 0x7400e4, 0x7f00ff, 0x8a16ff,
    0x952cff, 0xa042ff, 0xab58ff, 0xb66eff, 0xc184ff, 0xcc9aff, 0xd7b0ff, 0xe2c6ff,
    0x7b007b, 0x910091, 0xa700a7, 0xbd00bd, 0xd300d3, 0xe400e4, 0xff00ff, 0xff16ff,
    0xff2cff, 0xff42ff, 0xff58ff, 0xff6eff, 0xff84ff, 0xff9aff, 0xffb0ff, 0xffc6ff,
    0x7b003d, 0x910048, 0xa70053, 0xbd005e, 0xd30069, 0xe40074, 0xff007f, 0xff168a,
    0xff2c95, 0xff42a0, 0xff58ab, 0xff6eb6, 0xff84c1, 0xff9acc, 0xffb0d7, 0xffc6e2,
    0x332911, 0x473817, 0x61451c, 0x734f24, 0x875c29, 0x9c632b, 0xb0692b, 0xc7d430,
    0xcc8747, 0xd48f57, 0xdb9c69, 0xe3a878, 0xe8b38c, 0xf0c49c, 0xf7cfb0, 0xffe0c7,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn file(version: u8, body: &[u8]) -> Vec<u8> {
        let mut f = b"\xFFWPC\x10\0\0\0\x01\x16".to_vec();
        f.extend([version, 0, 0, 0, 0, 0]);
        f.extend_from_slice(body);
        f
    }

    #[test]
    fn version_1_shapes_and_bitmap() {
        let mut b = vec![0x0F, 6, 1, 0, 0xB0, 4, 0x58, 2]; // 1 × 0.5 inch
        b.extend([0x01, 2, 1, 4]); // solid fill, red
        b.extend([0x07, 8, 0, 0, 0, 0, 0x58, 2, 0x2C, 1]); // a rectangle
        // A 8 × 2 one-bit bitmap at 8 dpi: a white row, a black one.
        b.extend([0x0B, 14, 8, 0, 2, 0, 1, 0, 8, 0, 8, 0, 0x81, 0xFF, 0x81, 0]);
        b.push(0x10);
        let p = play(&file(1, &b)).expect("drawn");
        assert_eq!(p.size(), (96.0, 48.0));
        assert_eq!(p.drawn, 2);
        assert!(p.png(200).is_some());
    }

    #[test]
    fn packed_rows() {
        // Two pixels, the row again, then a row XORed with it.
        let d = [0x01, 1, 2, 0xFE, 0, 0x7E, 0x01, 3, 3];
        assert_eq!(unpack2(&d, 2, 6), Some(vec![1, 2, 1, 2, 2, 1]));
        // Nothing to repeat, and an item size of zero.
        assert_eq!(unpack2(&[0xFE, 9], 2, 6), None);
        assert_eq!(unpack2(&[0x7D, 0, 0x80], 2, 6), None);
    }

    #[test]
    fn damage_ends_quietly() {
        let whole = file(2, &[1, 1, 0, 29, 0xB0, 4, 0xB0, 4, 0, 0, 0, 0, 0]);
        for n in 0..whole.len() {
            let _ = play(&whole[..n]);
        }
        for seed in 0..4000u32 {
            let mut x = seed.wrapping_mul(0x9E37_79B9) | 1;
            let noise: Vec<u8> = (0..200)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    x as u8
                })
                .collect();
            let _ = play(&file(1 + (seed % 2) as u8, &noise));
        }
    }
}
