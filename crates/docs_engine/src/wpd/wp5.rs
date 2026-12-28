// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// The function codes and their layout are ported from libwpd
// (https://libwpd.sourceforge.net), Copyright the libwpd contributors,
// MPL-2.0. Page number positions and automatic paragraph numbers, which
// libwpd leaves out, were worked out from documents.

//! WordPerfect 5.0 and 5.1 documents.

use super::build::{Builder, CellSpec, Column, INCH, Occurs, Stop, TabKind, emu};
use super::rd::{Cur, u16_at, u32_at};
use super::{LEFT_OUT_BOXES, LEFT_OUT_PICTURES, font, put_char};
use crate::rtf::parse::{Frame, FrameBody, FramePos, Inline, Parsed};

/// Lengths of the fixed-length functions 0xC0–0xCF.
const FIXED: [usize; 16] = [4, 9, 11, 3, 3, 5, 6, 7, 4, 5, 6, 6, 8, 10, 10, 12];

/// Length of a box's definition; a text box's text comes after it.
const BOX: usize = 117;

/// A numbering level: text before the number, its kind, text after it.
type Level = (String, u8, String);

struct Reader<'a> {
    b: Builder,
    /// Font names by their number in the document: name and points.
    fonts: Vec<FontEntry<'a>>,
    /// The packet with the document's pictures.
    pictures: &'a [u8],
    levels: Vec<Level>,
    counts: [u32; 8],
}

pub fn read(bytes: &[u8], start: usize) -> Parsed {
    let (fonts, pictures) = packets(bytes);
    let (name, size) = fonts
        .first()
        .map_or((String::new(), 12.0), |(n, s)| (latin(n), *s));
    let (name, bold, italic) = font::clean(&name);
    let mut b = Builder::new(&name, if size > 0.0 { size } else { 12.0 });
    b.font(&name, bold, italic);
    let mut r = Reader {
        b,
        fonts,
        pictures,
        levels: default_levels(),
        counts: [0; 8],
    };
    r.run(&bytes[start..], false);
    r.b.finish()
}

fn latin(b: &[u8]) -> String {
    b.iter().map(|c| *c as char).collect()
}

/// A font's name and its size in points.
type FontEntry<'a> = (&'a [u8], f64);

/// The document's font list (packets 15 or 2) with names from packet 7,
/// and its pictures (packet 8).
fn packets(bytes: &[u8]) -> (Vec<FontEntry<'_>>, &[u8]) {
    let mut at = 16usize;
    let mut names: &[u8] = &[];
    let mut pictures: &[u8] = &[];
    let mut list: (&[u8], bool) = (&[], false);
    let mut seen = std::collections::HashSet::new();
    while seen.insert(at)
        && u16_at(bytes, at) == Some(0xFFFB)
        && u16_at(bytes, at + 2) == Some(5)
        && u16_at(bytes, at + 4) == Some(50)
    {
        for k in 1..5 {
            let p = at + 10 * k;
            let (Some(ty), Some(len), Some(off)) =
                (u16_at(bytes, p), u32_at(bytes, p + 2), u32_at(bytes, p + 6))
            else {
                break;
            };
            let end = (off as usize).saturating_add(len as usize);
            let Some(data) = bytes.get(off as usize..end) else {
                continue;
            };
            match ty {
                7 => names = data,
                // Its length only counts the list, not the pictures after it.
                8 => pictures = bytes.get(off as usize..).unwrap_or_default(),
                15 => list = (data, true),
                2 if list.0.is_empty() => list = (data, false),
                _ => {}
            }
        }
        at = match u32_at(bytes, at + 6) {
            Some(next) if next != 0 => next as usize,
            _ => break,
        };
    }
    let (data, v51) = list;
    let fonts = data
        .as_chunks::<86>()
        .0
        .iter()
        .map(|f| {
            let name = usize::from(u16::from_le_bytes([f[18], f[19]]));
            let name = names.get(name..).unwrap_or_default();
            let name = name.split(|c| *c == 0).next().unwrap_or_default();
            let s = if v51 { 47 } else { 22 };
            let size = f64::from(u16::from_le_bytes([f[s], f[s + 1]])) / 50.0;
            (name, size)
        })
        .collect();
    (fonts, pictures)
}

/// WordPerfect's outline numbers: I. A. 1. a. (1) (a) i) a)
fn default_levels() -> Vec<Level> {
    [
        ("", b'I', "."),
        ("", b'A', "."),
        ("", b'1', "."),
        ("", b'a', "."),
        ("(", b'1', ")"),
        ("(", b'a', ")"),
        ("", b'i', ")"),
        ("", b'a', ")"),
    ]
    .iter()
    .map(|(a, k, z)| ((*a).to_owned(), *k, (*z).to_owned()))
    .collect()
}

fn roman(mut n: u32) -> String {
    const R: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut s = String::new();
    n = n.min(3999);
    for (v, t) in R {
        while n >= v {
            s.push_str(t);
            n -= v;
        }
    }
    s
}

fn number(kind: u8, n: u32) -> String {
    let letter = |from: u8| {
        let k = (n.max(1) - 1) % 26;
        char::from(from + k as u8)
            .to_string()
            .repeat(((n.max(1) - 1) / 26 + 1).min(8) as usize)
    };
    match kind {
        b'I' => roman(n),
        b'i' => roman(n).to_lowercase(),
        b'A' => letter(b'A'),
        b'a' => letter(b'a'),
        _ => n.to_string(),
    }
}

impl Reader<'_> {
    fn run(&mut self, d: &[u8], note: bool) {
        let mut i = 0;
        while let Some(&c) = d.get(i) {
            if self.b.full() {
                return;
            }
            match c {
                0x0A | 0x8C | 0x90 | 0x99 => self.b.end_line(),
                0x0B | 0x0D => self.b.text(' '),
                0x0C => self.b.page_break(),
                0x02 => self.b.field("PAGE"),
                0x20..=0x7E => self.b.text(c as char),
                0x8D if note => self.b.push(Inline::NoteRef),
                0xA0 => self.b.text('\u{A0}'),
                0xA9..=0xAB => self.b.text('-'),
                // Soft hyphens (0xAC–0xAE) belong to the old line breaks;
                // the other single bytes switch printer and editor modes.
                0xC0..=0xCF => {
                    let n = FIXED[usize::from(c - 0xC0)];
                    if let Some(f) = d.get(i..i + n)
                        && f[n - 1] == c
                    {
                        self.fixed(f);
                        i += n;
                        continue;
                    }
                }
                0xD0..=0xFE => {
                    if let Some(n) = u16_at(d, i + 2).map(|n| usize::from(n) + 4)
                        && n >= 8
                        && let Some(f) = d.get(i..i + n)
                        && f[n - 1] == c
                        && f[n - 2] == f[1]
                        && f[n - 4..n - 2] == f[2..4]
                    {
                        self.group(c, f[1], &f[4..n - 4]);
                        i += n;
                        continue;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    fn fixed(&mut self, f: &[u8]) {
        match f[0] {
            0xC0 => put_char(&mut self.b, f[2], f[1], true),
            0xC1 => {
                let pos = u16_at(f, 4).map(i32::from);
                let leader = (f[1] & 0x10 != 0).then_some("dot");
                let kind = match (f[1] & 0xE8) >> 3 {
                    0x00 => TabKind::Left,
                    0x08 => TabKind::Decimal,
                    0x09 => TabKind::Right,
                    0x0C => TabKind::FlushRight,
                    0x10 => return self.b.back_tab(pos),
                    0x18 | 0x19 => TabKind::Center,
                    0x1C => TabKind::CenterMargins,
                    _ => return,
                };
                self.b.tab(kind, pos, leader);
            }
            0xC2 => {
                let pos = u16_at(f, 6).map(i32::from);
                self.b.indent(f[1] & 1 == 1, pos);
            }
            0xC3 => self.b.attr(f[1], true),
            0xC4 => self.b.attr(f[1], false),
            _ => {}
        }
    }

    fn group(&mut self, group: u8, sub: u8, d: &[u8]) {
        // A short group (from damage) changes nothing.
        let _ = self.group_opt(group, sub, d);
    }

    fn group_opt(&mut self, group: u8, sub: u8, d: &[u8]) -> Option<()> {
        let mut c = Cur::new(d);
        match (group, sub) {
            (0xD0, 0x01) => {
                c.skip(4);
                let (l, r) = (i32::from(c.u16()?), i32::from(c.u16()?));
                self.b.set_layout(false, |y| {
                    (y.left, y.right) = (l.min(20_000), r.min(20_000))
                });
            }
            (0xD0, 0x02) => {
                c.skip(2);
                let v = c.u16()?;
                let s = f64::from(v >> 8) + f64::from(v & 0xFF) / 255.0;
                if s > 0.0 {
                    self.b.set_layout(false, |y| y.spacing = s);
                }
            }
            (0xD0, 0x04) => self.tabs(d)?,
            (0xD0, 0x05) => {
                c.skip(4);
                let (t, b) = (i32::from(c.u16()?), i32::from(c.u16()?));
                self.b.set_page(|p| (p.top, p.bottom) = (t, b));
            }
            (0xD0, 0x06) => {
                c.skip(1);
                let j = c.u8()?;
                self.b.justify(j);
            }
            (0xD0, 0x07) => {
                c.skip(1);
                let s = c.u8()?;
                self.b.suppress(s);
            }
            (0xD0, 0x08) => {
                c.skip(3);
                let pos = c.u8()?;
                self.b.set_page(|p| p.number_pos = pos);
            }
            (0xD0, 0x0B) => {
                c.skip(95);
                let (h, w) = (i32::from(c.u16()?), i32::from(c.u16()?));
                c.skip(90);
                let landscape = c.u8() == Some(1);
                self.b.set_page(|p| p.paper(w, h, landscape));
            }
            (0xD1, 0x00) => {
                c.skip(3);
                let rgb = c.rgb()?;
                self.b.look().color = Some(rgb);
            }
            (0xD1, 0x01) => {
                c.skip(25);
                let n = usize::from(c.u8()?);
                let (name, mut size) = *self.fonts.get(n)?;
                if d.len() >= 28 + 4 {
                    c.skip(2);
                    size = f64::from(c.u16()?) / 50.0;
                }
                let (name, bold, italic) = font::clean(&latin(name));
                self.b.font(&name, bold, italic);
                if (1.0..=400.0).contains(&size) {
                    self.b.look().size = size;
                }
            }
            (0xD2, 0x02) => self.define_levels(d.get(40..64)?),
            (0xD2, 0x0B) => self.define_table(c)?,
            (0xD5, 0..=3) => {
                c.skip(7);
                let occurs = match c.u8()? {
                    0 => None,
                    b if b & 1 != 0 => Some(Occurs::All),
                    b if b & 4 != 0 => Some(Occurs::Even),
                    _ => Some(Occurs::Odd),
                };
                let set = match occurs {
                    None => None,
                    Some(o) => {
                        let text = d.get(18..).unwrap_or_default();
                        if !self.b.start_sub(false) {
                            return None;
                        }
                        self.run(text, false);
                        Some((o, self.b.end_sub()))
                    }
                };
                self.b.set_page(|p| p.hf[usize::from(sub)] = set);
            }
            (0xD6, 0 | 1) => {
                // Flags, number, then for a footnote its line counts per page.
                let from = if sub == 0 {
                    3 + 1 + 2 * (usize::from(*d.get(3)?) + 1) + 9
                } else {
                    7
                };
                let text = d.get(from..)?;
                if !self.b.start_sub(false) {
                    return None;
                }
                self.run(text, true);
                let blocks = super::with_note_ref(self.b.end_sub());
                self.b.push(|_| Inline::Note {
                    end: sub == 1,
                    blocks,
                });
            }
            (0xD8, 0x01) => self.paragraph_number(d)?,
            (0xDA, 0x00) if d.get(48) == Some(&0x80) => {
                if self.figure(d).is_none() {
                    self.b.notes.insert(LEFT_OUT_PICTURES);
                }
            }
            // A box with text: it follows the box's definition.
            (0xDA, 0x00..=0x03) if d.get(48) == Some(&0x10) && d.len() > BOX => {
                if !self.b.start_sub(true) {
                    return None;
                }
                self.run(&d[BOX..], false);
                let body = FrameBody::Text(self.b.end_sub());
                self.place(d, body)?;
            }
            (0xDA, 0x00..=0x04) => {
                self.b.notes.insert(LEFT_OUT_BOXES);
            }
            (0xDC, 0x00) => {
                let flags = c.u8()?;
                c.skip(1);
                let span = c.u8()?;
                let rows = c.u8()?;
                c.skip(4);
                let attrs = c.u16()?;
                let just = c.u8()?;
                // Cells covered from above are placed by the table itself.
                if span & 0x80 == 0 {
                    self.b.cell(CellSpec {
                        col_span: usize::from(span & 0x7F),
                        row_span: usize::from(rows),
                        attrs: (flags & 2 != 0).then_some(u32::from(attrs)),
                        just: (flags & 1 != 0).then_some(just & 7),
                        valign: match flags >> 2 & 3 {
                            1 => Some("bottom"),
                            2 => Some("center"),
                            _ => None,
                        },
                        ..CellSpec::default()
                    });
                }
            }
            (0xDC, 0x01) | (0xDD, 0x01 | 0x03) => self.b.row(0, true, false),
            (0xDC | 0xDD, 0x02) => self.b.end_table(),
            _ => {}
        }
        Some(())
    }

    /// A figure box with a picture of the document's picture packet.
    fn figure(&mut self, d: &[u8]) -> Option<()> {
        let index = usize::from(u16_at(d, 109)?);
        let n = usize::from(u16_at(self.pictures, 0)?);
        if index >= n {
            return None;
        }
        let size = |k: usize| u32_at(self.pictures, 2 + 4 * k).map(|v| v as usize);
        let mut at = 2 + 4 * n;
        for k in 0..index {
            at = at.checked_add(size(k)?)?;
        }
        let data = self.pictures.get(at..at.checked_add(size(index)?)?)?;
        let body = if data.starts_with(b"\xFFWPC") {
            super::picture(data)
        } else {
            // Some are stored without their file header.
            let mut file = b"\xFFWPC\x10\0\0\0\x01\x16\x01\0\0\0\0\0".to_vec();
            file.extend_from_slice(data);
            super::picture(&file)
        }?;
        self.place(d, body)
    }

    /// Put a box where its definition says.
    fn place(&mut self, d: &[u8], body: FrameBody) -> Option<()> {
        let (kind, align) = (*d.get(2)?, *d.get(3)?);
        let v = |i: usize| u16_at(d, i).map(i32::from);
        let (mut w, mut h, x, y) = (v(4)?, v(6)?, v(8)?, v(10)?);
        let room = self.b.text_width();
        if align & 3 == 3 || w == 0 {
            w = room;
        }
        if h == 0 {
            h = w * 3 / 4;
        }
        let place = (kind & 3 != 2).then(|| {
            let across = match (align & 3, x) {
                (0, 0) => FramePos::Align("left"),
                (1, 0) => FramePos::Align("right"),
                (1, x) => FramePos::Offset(emu(room - w + x)),
                (2, 0) => FramePos::Align("center"),
                (2, x) => FramePos::Offset(emu((room - w) / 2 + x)),
                (3, _) => FramePos::Align("center"),
                (_, x) => FramePos::Offset(emu(x)),
            };
            let down = if kind & 3 == 0 {
                ("paragraph", FramePos::Offset(emu(y)))
            } else {
                match kind >> 2 & 7 {
                    2 => ("margin", FramePos::Align("center")),
                    3 => ("margin", FramePos::Align("bottom")),
                    4 => ("page", FramePos::Offset(emu(y))),
                    _ => ("margin", FramePos::Offset(emu(y))),
                }
            };
            [("margin", across), down]
        });
        let frame = Frame {
            cx: emu(w.min(48 * INCH)),
            cy: emu(h.min(48 * INCH)),
            place,
            wrap: align & 0x80 != 0,
            border: false,
            body,
        };
        self.b.push(|_| Inline::Frame(Box::new(frame)));
        Some(())
    }

    /// Up to 40 tab stops: positions, then two alignments to a byte.
    fn tabs(&mut self, d: &[u8]) -> Option<()> {
        let relative = if d.len() + 8 - 4 == 0xD0 {
            u16_at(d, 202).filter(|o| *o != 0xFFFF)
        } else {
            None
        };
        let base = i32::from(relative.unwrap_or(0));
        let mut stops = Vec::new();
        for k in 0..40 {
            let pos = u16_at(d, 100 + 2 * k)?;
            if pos == 0xFFFF {
                break;
            }
            let pair = *d.get(180 + k / 2)?;
            let ty = if k % 2 == 0 { pair >> 4 } else { pair & 0xF };
            stops.push(Stop {
                pos: i32::from(pos) - base,
                kind: match ty & 3 {
                    1 => TabKind::Center,
                    2 => TabKind::Right,
                    3 => TabKind::Decimal,
                    _ => TabKind::Left,
                },
                leader: (ty & 4 != 0).then_some("dot"),
            });
        }
        self.b.set_layout(false, |y| {
            y.tabs = stops;
            y.tabs_relative = relative.is_some();
        });
        Some(())
    }

    fn define_table(&mut self, mut c: Cur) -> Option<()> {
        c.skip(2);
        let old = usize::from(c.u16()?);
        c.skip(20 + 5 * old);
        let position = c.u8()? & 7;
        c.skip(1);
        let n = usize::from(c.u16()?);
        c.skip(4 + 4 + 10);
        let offset = i32::from(c.u16()?);
        if n == 0 || n > 32 {
            return None;
        }
        let mut cols = vec![Column::default(); n];
        for col in &mut cols {
            col.width = i32::from(c.u16()?);
        }
        for col in &mut cols {
            col.attrs = u32::from(c.u16()?);
        }
        for col in &mut cols {
            col.just = c.u8()? & 7;
        }
        self.b.start_table(position, offset, cols);
        Some(())
    }

    /// Eight levels of three characters: before, kind, after.
    fn define_levels(&mut self, d: &[u8]) {
        let part = |c: u8| {
            if c > b' ' && c < 0x7F {
                (c as char).to_string()
            } else {
                String::new()
            }
        };
        self.levels = d
            .as_chunks::<3>()
            .0
            .iter()
            .map(|l| (part(l[0]), l[1], part(l[2])))
            .collect();
        self.counts = [0; 8];
    }

    /// An automatic paragraph number: its level, the count at each level,
    /// and in some files the number as it was shown.
    fn paragraph_number(&mut self, d: &[u8]) -> Option<()> {
        let level = usize::from(*d.first()? & 7);
        self.counts[level] += 1;
        self.counts[level + 1..].fill(0);
        let shown = d.get(17..).unwrap_or_default();
        let text = if shown.first().is_some_and(|c| (b' '..0x7F).contains(c)) {
            latin(shown.split(|c| !(b' '..0x7F).contains(c)).next()?)
        } else {
            let (before, kind, after) = self.levels.get(level)?;
            format!("{before}{}{after}", number(*kind, self.counts[level]))
        };
        self.b.str(text.trim());
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn numbers() {
        assert_eq!(number(b'I', 4), "IV");
        assert_eq!(number(b'i', 19), "xix");
        assert_eq!(number(b'a', 2), "b");
        assert_eq!(number(b'A', 28), "BB");
        assert_eq!(number(b'1', 12), "12");
    }
}
