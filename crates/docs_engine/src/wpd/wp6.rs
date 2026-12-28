// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// The function codes, packets and their layout are ported from libwpd
// (https://libwpd.sourceforge.net), Copyright the libwpd contributors,
// MPL-2.0.

//! WordPerfect 6 to X documents.
//!
//! After the header come packets (fonts, texts of notes and headers, box
//! styles, pictures) that the codes in the text refer to by number.

use super::build::{Builder, CellSpec, Column, INCH, Occurs, Stop, TabKind, emu};
use super::rd::{Cur, u16_at, u32_at};
use super::{LEFT_OUT_COMMENTS, LEFT_OUT_WPG, font, put_char};
use crate::rtf::parse::{Frame, FrameBody, FramePos, Inline, Parsed};

/// Lengths of the fixed-length functions 0xF0–0xFE.
const FIXED: [usize; 15] = [4, 5, 3, 3, 3, 3, 4, 4, 4, 5, 5, 6, 6, 8, 8];

/// Bytes 0x01–0x20 of the text: common accented letters.
const INTERNATIONAL: [char; 32] = [
    'å', 'Å', 'æ', 'Æ', 'ä', 'Ä', 'á', 'à', 'â', 'ã', 'Ã', 'ç', 'Ç', 'ë', 'é', 'É', 'è', 'ê', 'í',
    'ñ', 'Ñ', 'ø', 'Ø', 'õ', 'Õ', 'ö', 'Ö', 'ü', 'Ü', 'ú', 'ù', 'ß',
];

/// How far a hidden number (a note's own) may run before the text is taken
/// for real again: a file with a missing end code keeps its text.
const HIDDEN_MAX: usize = 4000;

mod packet {
    pub const TEXT: u8 = 0x08;
    pub const INITIAL_FONT: u8 = 0x25;
    pub const GRAPHICS_FILE: u8 = 0x40;
    pub const BOX_STYLE: u8 = 0x41;
    pub const FILL_STYLE: u8 = 0x43;
    pub const FONT: u8 = 0x55;
    pub const GRAPHICS_DATA: u8 = 0x6F;
}

struct Reader<'a> {
    b: Builder,
    /// Packet type, flags and data by number (the first is 1).
    packets: Vec<(u8, u8, &'a [u8])>,
    /// Bytes of notes, headers and boxes still read: they can be used many
    /// times over, in a damaged file without end.
    budget: usize,
    /// A tab ruler's stops with the leader set elsewhere in the document.
    leader: &'static str,
    /// A table being defined: position, offset, columns.
    table: Option<(u8, i32, Vec<Column>)>,
}

/// State of one text stream.
#[derive(Default)]
struct Stream {
    /// Text deleted but kept for Undo.
    undo: bool,
    /// A note's number is running (from this offset): it isn't text.
    hidden: Option<usize>,
    /// The last thing was a hyphen at a line end.
    hyphen: bool,
    note: bool,
}

pub fn read(bytes: &[u8], start: usize) -> Parsed {
    let mut r = Reader {
        b: Builder::new("Times New Roman", 12.0),
        packets: packets(bytes),
        budget: (bytes.len() * 8).max(4 << 20),
        leader: "dot",
        table: None,
    };
    if let Some(d) = r
        .packets
        .iter()
        .find(|p| p.0 == packet::INITIAL_FONT)
        .map(|p| p.2)
    {
        r.set_font(u16_at(d, 2), u16_at(d, 4));
        r.b.set_default_look();
    }
    r.run(&bytes[start..], false);
    r.b.finish()
}

fn packets(bytes: &[u8]) -> Vec<(u8, u8, &[u8])> {
    let at = usize::from(u16_at(bytes, 14).unwrap_or(16).max(16));
    let n = usize::from(u16_at(bytes, at + 2).unwrap_or(0));
    let mut out = vec![(0u8, 0u8, &[][..])];
    for k in 1..n {
        let p = at + 14 * k;
        let (Some(flags), Some(ty), Some(len), Some(off)) = (
            bytes.get(p).copied(),
            bytes.get(p + 1).copied(),
            u32_at(bytes, p + 6),
            u32_at(bytes, p + 10),
        ) else {
            break;
        };
        let end = (off as usize).saturating_add(len as usize);
        let data = bytes.get(off as usize..end).unwrap_or_default();
        out.push((ty, flags, data));
    }
    out
}

/// A string of WordPerfect characters.
fn wp_string(d: &[u8]) -> String {
    d.as_chunks::<2>()
        .0
        .iter()
        .take_while(|c| **c != [0, 0])
        .map(|c| if c[1] == 0 { c[0] as char } else { ' ' })
        .collect()
}

/// A colour with its strength in percent, on white.
fn shade(rgb: [u8; 3], percent: u8) -> [u8; 3] {
    let k = f64::from(percent.min(100)) / 100.0;
    rgb.map(|c| (f64::from(c) * k + 255.0 * (1.0 - k)).round() as u8)
}

impl<'a> Reader<'a> {
    fn packet(&self, id: u16, ty: u8) -> Option<&'a [u8]> {
        self.packets
            .get(usize::from(id))
            .filter(|p| p.0 == ty)
            .map(|p| p.2)
    }

    fn first_packet(&self, ids: &[u16], ty: u8) -> Option<&'a [u8]> {
        ids.iter().find_map(|id| self.packet(*id, ty))
    }

    /// The text of a packet of texts (its blocks in one piece).
    fn packet_text(&self, id: u16) -> Option<Vec<u8>> {
        let d = self.packet(id, packet::TEXT)?;
        let n = usize::from(u16_at(d, 0)?);
        let mut at = 6 + 4 * n;
        let mut out = Vec::new();
        for k in 0..n {
            let len = u32_at(d, 6 + 4 * k)? as usize;
            let Some(block) = d.get(at..at.checked_add(len)?) else {
                out.extend_from_slice(d.get(at..).unwrap_or_default());
                break;
            };
            out.extend_from_slice(block);
            at += len;
        }
        Some(out)
    }

    /// Read a packet's text as a header, note or box.
    fn sub_text(
        &mut self,
        id: u16,
        boxed: bool,
        note: bool,
    ) -> Option<Vec<crate::rtf::parse::Block>> {
        let text = self.packet_text(id)?;
        if text.len() > self.budget || !self.b.start_sub(boxed) {
            return None;
        }
        self.budget -= text.len();
        self.run(&text, note);
        Some(self.b.end_sub())
    }

    fn set_font(&mut self, id: Option<u16>, size: Option<u16>) {
        if let Some(size) = size.filter(|s| (50..=20_000).contains(s)) {
            self.b.look().size = (f64::from(size) / 25.0).round() / 2.0;
        }
        if let Some(d) = id.and_then(|id| self.packet(id, packet::FONT)) {
            let len = usize::from(u16_at(d, 22).unwrap_or(0));
            let name = d.get(24..(24 + len).min(d.len())).unwrap_or_default();
            let (name, bold, italic) = font::clean(&wp_string(name));
            self.b.font(&name, bold, italic);
        }
    }

    fn run(&mut self, d: &[u8], note: bool) {
        let mut st = Stream {
            note,
            ..Stream::default()
        };
        let mut i = 0;
        while let Some(&c) = d.get(i) {
            if self.b.full() {
                return;
            }
            if st.hidden.is_some_and(|from| i - from > HIDDEN_MAX) {
                st.hidden = None;
            }
            let quiet = st.undo || st.hidden.is_some();
            let hyphen = std::mem::take(&mut st.hyphen);
            match c {
                0x00 | 0xFF => {}
                0xD0..=0xEF => {
                    if let Some(n) = u16_at(d, i + 2).map(usize::from)
                        && n >= 10
                        && let Some(f) = d.get(i..i + n)
                        && f[n - 1] == c
                        && f[n - 3..n - 1] == f[2..4]
                    {
                        self.group(c, f, i, &mut st);
                        i += n;
                        continue;
                    }
                }
                0xF0..=0xFE => {
                    let n = FIXED[usize::from(c - 0xF0)];
                    if let Some(f) = d.get(i..i + n)
                        && f[n - 1] == c
                    {
                        self.fixed(f, &mut st, quiet);
                        i += n;
                        continue;
                    }
                }
                _ if quiet => {}
                0x01..=0x20 => self.b.text(INTERNATIONAL[usize::from(c - 1)]),
                0x21..=0x7F => self.b.text(c as char),
                0x80 => self.b.text(' '),
                0x81 => self.b.text('\u{A0}'),
                // Soft hyphens belong to the old line breaks.
                0x82 | 0x83 | 0x85 | 0x86 => st.hyphen = true,
                0x84 => {
                    self.b.text('-');
                    st.hyphen = true;
                }
                0xCD..=0xCF if !hyphen => self.b.text(' '),
                0x87 | 0xB7..=0xB9 | 0xCA..=0xCC => self.b.end_line(),
                0xB4 | 0xC7 => self.b.page_break(),
                0xB5 | 0xB6 | 0xC8 | 0xC9 => self.b.column_break(),
                0xBD..=0xBF => self.b.end_table(),
                0xC0..=0xC5 => {
                    self.b.row(0, true, false);
                    self.b.cell(CellSpec::default());
                }
                0xC6 => self.b.cell(CellSpec::default()),
                _ => {}
            }
            i += 1;
        }
    }

    fn fixed(&mut self, f: &[u8], st: &mut Stream, quiet: bool) {
        match f[0] {
            // Text between 0 and 1 was deleted; it is only there for Undo.
            0xF1 => match f[1] {
                0 => st.undo = true,
                1 => st.undo = false,
                _ => {}
            },
            _ if st.undo => {}
            0xF0 if !quiet => put_char(&mut self.b, f[2], f[1], false),
            0xF2 => self.b.attr(f[1], true),
            0xF3 => self.b.attr(f[1], false),
            0xFB => self.b.look().highlight = Some(shade([f[1], f[2], f[3]], f[4])),
            0xFC => self.b.look().highlight = None,
            _ => {}
        }
    }

    fn group(&mut self, group: u8, f: &[u8], at: usize, st: &mut Stream) {
        if st.undo {
            return;
        }
        // Damaged groups change nothing.
        let _ = self.group_opt(group, f, at, st);
    }

    fn group_opt(&mut self, group: u8, f: &[u8], at: usize, st: &mut Stream) -> Option<()> {
        let sub = f[1];
        let ignore = f[4] & 0x40 != 0;
        let mut c = Cur::new(&f[..f.len() - 3]);
        c.i = 5;
        let mut ids = Vec::new();
        if f[4] & 0x80 != 0 {
            for _ in 0..c.u8()? {
                ids.push(c.u16()?);
            }
        }
        let fixed_len = usize::from(c.u16()?);
        let mut c = Cur::new(c.b.get(c.i..)?);
        match (group, sub) {
            // The ends of hidden numbers.
            (0xD7, 0x01 | 0x03) => {
                st.hidden = None;
                return Some(());
            }
            // The live number's end (its place in the text is taken).
            (0xDA, 0x05 | 0x15) => {
                st.hidden = None;
                return Some(());
            }
            (0xDD, 0x0B) => {
                if st.note {
                    st.hidden = None;
                }
                return Some(());
            }
            _ if st.hidden.is_some() => return Some(()),
            (0xD0, _) => self.line_end(sub, c, fixed_len, &ids)?,
            (0xD1, 0x00 | 0x01) => {
                let m = i32::from(c.u16()?);
                self.b.set_page(|p| {
                    if sub == 0 {
                        p.top = m;
                    } else {
                        p.bottom = m;
                    }
                });
            }
            (0xD1, 0x02) => {
                let s = c.u8()?;
                self.b.suppress(s);
            }
            (0xD1, 0x03) => {
                c.skip(7);
                let pos = c.u8()?;
                self.b.set_page(|p| p.number_pos = pos);
            }
            (0xD1, 0x11) => {
                c.skip(3);
                let (h, w) = (i32::from(c.u16()?), i32::from(c.u16()?));
                c.skip(1);
                let landscape = c.u8() == Some(1);
                self.b.set_page(|p| p.paper(w, h, landscape));
            }
            (0xD2, 0x00 | 0x01) if !ignore => {
                let m = i32::from(c.u16()?).min(20_000);
                // In columns these are the columns' own edges.
                if self.b.columns() <= 1 {
                    self.b.set_layout(false, |y| {
                        if sub == 0 {
                            y.left = m;
                        } else {
                            y.right = m;
                        }
                    });
                }
            }
            (0xD2, 0x02) if !ignore => {
                c.skip(5);
                let n = i32::from(c.u8()?);
                let mut gaps = Vec::new();
                for k in 0..(2 * n - 1).max(0) {
                    let (fixed, width) = (c.u8()? & 1 == 1, i32::from(c.u16()?));
                    if k % 2 == 1 {
                        let room = i64::from(self.b.text_width());
                        gaps.push(if fixed {
                            width
                        } else {
                            (room * i64::from(width) / 0x1_0000) as i32
                        });
                    }
                }
                let gap = gaps.iter().sum::<i32>() / (gaps.len().max(1) as i32);
                self.b.set_page(|p| {
                    p.columns = n.clamp(1, 24);
                    p.column_gap = gap.clamp(0, 3 * INCH);
                });
            }
            (0xD3, _) => self.paragraph(sub, c)?,
            (0xD4, _) => self.character(sub, c, &ids)?,
            (0xD6, 0..=3) => {
                let set = match c.u8()? & 3 {
                    0 => None,
                    b => {
                        let occurs = match b {
                            3 => Occurs::All,
                            2 => Occurs::Even,
                            _ => Occurs::Odd,
                        };
                        Some((occurs, self.sub_text(*ids.first()?, false, false)?))
                    }
                };
                self.b.set_page(|p| p.hf[usize::from(sub)] = set);
            }
            (0xD7, 0x00 | 0x02) => {
                // The number follows, up to the group's end code.
                st.hidden = Some(at);
                let text = self.sub_text(*ids.first()?, false, true);
                let blocks = super::with_note_ref(text.unwrap_or_default());
                self.b.push(|_| Inline::Note {
                    end: sub == 2,
                    blocks,
                });
            }
            (0xD8, 0x02) => {
                c.skip(2);
                let n = i32::from(c.u16()?);
                self.b.set_page(|p| p.number_start = Some(n));
            }
            (0xD9, 0x02) => {
                c.skip(1);
                let fmt = match c.u8()? {
                    1 => Some("lowerLetter"),
                    2 => Some("upperLetter"),
                    3 => Some("lowerRoman"),
                    4 => Some("upperRoman"),
                    _ => None,
                };
                self.b.set_page(|p| p.number_fmt = fmt);
            }
            // A live number: its characters follow up to the "off" code.
            (0xDA, 0x04 | 0x14) => {
                self.b.field(if sub == 4 { "PAGE" } else { "NUMPAGES" });
                st.hidden = Some(at);
            }
            (0xDD, 0x0A) if st.note => {
                c.skip(2);
                // The system styles of footnotes and endnotes: the number.
                if matches!(c.u8()?, 36 | 37) {
                    self.b.push(|c| {
                        Inline::NoteRef(crate::rtf::parse::CFmt { valign: 1, ..c })
                    });
                    st.hidden = Some(at);
                }
            }
            (0xDF, 0..=2) if !ignore => self.graphics_box(sub, c, &ids)?,
            (0xE0, _) if !ignore => self.tab(sub, c, f.len()),
            _ => {}
        }
        Some(())
    }

    /// Line, page and cell ends with details.
    fn line_end(&mut self, sub: u8, c: Cur, fixed_len: usize, ids: &[u16]) -> Option<()> {
        let mut spec = CellSpec::default();
        let (mut height, mut at_least, mut header) = (0, true, false);
        let (mut covered, mut keep_paragraph) = (false, false);
        let details = c.b.get(..fixed_len).unwrap_or(c.b);
        let mut c = Cur::new(details);
        let skip = usize::from(c.u16().unwrap_or(0));
        c.skip(skip);
        while let Some(what) = c.u8() {
            // Each detail ends with its own code; lengths count that byte.
            let len = match what {
                0x80 => 5,
                0x82 | 0x83 | 0x85 => 4,
                0x84 => 9,
                0x86 => 10,
                0x87 | 0x88 => 6,
                0x89 => 11,
                0x8B | 0x8C => 3,
                0x8D => 1,
                0x81 | 0x8E | 0x8F => usize::from(u16_at(c.b, c.i).unwrap_or(0)).max(3),
                _ => break,
            };
            let d = c.b.get(c.i..(c.i + len - 1).min(c.b.len()))?;
            c.skip(len - 1);
            let g = |k: usize| d.get(k).copied().unwrap_or(0);
            match what {
                0x80 => {
                    header = g(0) & 4 != 0;
                    if g(0) & 2 != 0 {
                        at_least = g(0) & 0x10 != 0;
                        height = i32::from(u16_at(d, 1).unwrap_or(0));
                    }
                }
                0x84 => {
                    if g(0) & 1 != 0 {
                        spec.attrs = Some(
                            u32::from(u16_at(d, 3).unwrap_or(0))
                                | u32::from(u16_at(d, 5).unwrap_or(0) & 3) << 16,
                        );
                    }
                    if g(0) & 2 != 0 {
                        spec.just = Some(g(1) & 7);
                    }
                    spec.valign = match g(2) & 3 {
                        1 => Some("center"),
                        2 => Some("bottom"),
                        _ => None,
                    };
                }
                0x85 => {
                    covered = g(0) >= 128;
                    spec.col_span = usize::from(g(0) & 0x7F);
                    spec.row_span = usize::from(g(1));
                }
                0x86 => spec.fill = Some(shade([g(0), g(1), g(2)], g(3))),
                0x8B => spec.no_border = g(0),
                0x8D => keep_paragraph = true,
                _ => {}
            }
        }
        if spec.fill.is_none()
            && let Some(d) = self.first_packet(ids, packet::FILL_STYLE)
        {
            spec.fill = fill_style(d);
        }
        let b = &mut self.b;
        match sub {
            0x01..=0x03 => b.text(' '),
            0x04..=0x06 | 0x17..=0x19 => b.end_line(),
            0x1C | 0x09 => b.page_break(),
            0x07 | 0x08 | 0x1A | 0x1B => b.column_break(),
            0x14 if keep_paragraph => b.line_break(),
            0x0A..=0x10 => {
                if sub != 0x0A {
                    b.row(height, at_least, header);
                }
                if !covered {
                    b.cell(spec);
                }
            }
            0x11..=0x13 => b.end_table(),
            _ => {}
        }
        Some(())
    }

    fn paragraph(&mut self, sub: u8, mut c: Cur) -> Option<()> {
        // 16.16 fixed point.
        let fixed = |v: u32| f64::from((v >> 16) as i16) + f64::from(v & 0xFFFF) / 65535.0;
        match sub {
            0x01 => {
                let s = fixed(c.u32()?);
                if s > 0.0 {
                    self.b.set_layout(false, |y| y.spacing = s);
                }
            }
            0x04 => self.ruler(c)?,
            0x05 => {
                let j = c.u8()?;
                self.b.justify(j);
            }
            0x0A => {
                let lines = fixed(c.u32()?);
                let units = c.u16().map_or(0, i32::from);
                self.b.set_layout(false, |y| {
                    y.after_lines = lines;
                    y.after = units;
                });
            }
            0x0B => {
                let v = i32::from(c.i16()?);
                self.b.set_layout(false, |y| y.first_line = v);
            }
            0x0C | 0x0D => {
                let v = i32::from(c.i16()?);
                self.b.set_layout(true, |y| {
                    if sub == 0x0C {
                        y.adjust_left = v;
                    } else {
                        y.adjust_right = v;
                    }
                });
            }
            _ => {}
        }
        Some(())
    }

    fn ruler(&mut self, mut c: Cur) -> Option<()> {
        let relative = c.u8()? != 0;
        let base = if relative { i32::from(c.u16()?) } else { c.u16().map(|_| 0)? };
        let n = c.u8()?;
        let mut stops: Vec<Stop> = Vec::new();
        let mut last = Stop {
            pos: 0,
            kind: TabKind::Left,
            leader: None,
        };
        let mut repeat = 0;
        for _ in 0..n {
            let ty = c.u8()?;
            if ty & 0x80 != 0 {
                repeat = ty & 0x7F;
            } else {
                last.kind = match ty & 0xF {
                    1 => TabKind::Center,
                    2 => TabKind::Right,
                    3 => TabKind::Decimal,
                    _ => TabKind::Left,
                };
                last.leader = (ty & 0x10 != 0).then_some(match ty >> 5 & 3 {
                    0 => self.leader,
                    1 => "dot",
                    2 => "hyphen",
                    _ => "underscore",
                });
            }
            let pos = i32::from(c.u16()?);
            if repeat == 0 {
                if pos != 0xFFFF {
                    last.pos = pos - base;
                    stops.push(last);
                }
            } else {
                for _ in 0..std::mem::take(&mut repeat) {
                    last.pos += pos;
                    stops.push(last);
                }
            }
        }
        // Wide rulers run on past the paper.
        stops.retain(|s| s.pos < 20 * INCH);
        stops.truncate(64);
        self.b.set_layout(false, |y| {
            y.tabs = stops;
            y.tabs_relative = relative;
        });
        Some(())
    }

    fn character(&mut self, sub: u8, mut c: Cur, ids: &[u16]) -> Option<()> {
        match sub {
            0x18 => {
                let rgb = c.rgb()?;
                self.b.look().color = Some(rgb);
            }
            0x1A => {
                c.skip(6);
                let size = c.u16();
                self.set_font(ids.first().copied(), size);
            }
            0x1B => {
                let size = c.u16();
                self.set_font(ids.first().copied(), size);
            }
            0x1D => {
                self.b.notes.insert(LEFT_OUT_COMMENTS);
            }
            0x1E => {
                self.leader = match c.u16()? {
                    0x2D => "hyphen",
                    0x5F => "underscore",
                    _ => "dot",
                };
            }
            // A table: its definition, its columns, then the end code.
            0x2A => {
                c.skip(1);
                let position = c.u8()?;
                let offset = i32::from(c.u16()?);
                self.table = Some((position, offset, Vec::new()));
            }
            0x2C => {
                c.skip(1);
                let width = i32::from(c.u16()?);
                c.skip(4);
                let attrs = c.u32()? & 0x3_FFFF;
                let just = c.u8()? & 7;
                if let Some((_, _, cols)) = &mut self.table
                    && cols.len() < 64
                {
                    cols.push(Column { width, attrs, just });
                }
            }
            0x2B => {
                if let Some((position, offset, cols)) = self.table.take() {
                    self.b.start_table(position, offset, cols);
                }
            }
            _ => {}
        }
        Some(())
    }

    fn tab(&mut self, sub: u8, mut c: Cur, size: usize) {
        // Worked out by libwpd: where the position is depends on the size.
        let pos = if sub & 0xC0 == 0 {
            c.u16()
        } else if (12..=18).contains(&size) {
            c.skip(size - 12);
            c.u16()
        } else {
            c.skip(6);
            c.u16()
        };
        let pos = pos.map(i32::from);
        let kind = match (sub & 0xF8) >> 3 {
            0x00 => return self.b.back_tab(pos),
            0x06 => return self.b.indent(false, pos),
            0x07 => return self.b.indent(true, pos),
            0x01 | 0x02 | 0x04 => TabKind::Left,
            0x08 => TabKind::CenterMargins,
            0x09 | 0x0A => TabKind::Center,
            0x10 => TabKind::FlushRight,
            0x12 => TabKind::Right,
            0x1A => TabKind::Decimal,
            _ => return,
        };
        self.b.tab(kind, pos, None);
    }

    fn graphics_box(&mut self, sub: u8, mut c: Cur, ids: &[u16]) -> Option<()> {
        let mut s = self
            .first_packet(ids, packet::BOX_STYLE)
            .and_then(BoxStyle::read)
            .unwrap_or_default();
        c.skip(18);
        let flags = c.u16()?;
        // What this box changes from its style.
        if flags & 0x8000 != 0 {
            c.sized()?;
        }
        if flags & 0x4000 != 0 {
            let mut p = c.sized()?;
            let has = p.u16()?;
            if has & 0x8000 != 0 {
                p.skip(2);
            }
            if has & 0x4000 != 0 {
                let (mask, data) = (p.u8()?, p.u8()?);
                s.general = s.general & !mask | data & mask;
            }
            if has & 0x2000 != 0 {
                s.h = (p.u8()?, i32::from(p.i16()?));
                p.skip(2);
            }
            if has & 0x1000 != 0 {
                s.v = (p.u8()?, i32::from(p.i16()?));
            }
            if has & 0x0800 != 0 {
                s.width = (p.u8()? & 1 != 0, i32::from(p.u16()?));
            }
            if has & 0x0400 != 0 {
                s.height = (p.u8()? & 1 != 0, i32::from(p.u16()?));
            }
        }
        if flags & 0x2000 != 0 {
            let mut p = c.sized()?;
            let has = p.u16()?;
            if has & 0x8000 != 0 {
                p.skip(2);
            }
            if has & 0x4000 != 0 {
                s.content = p.u8()?;
            }
            if has & 0x2000 != 0
                && s.content == 3
                && let Some(mut q) = p.sized()
            {
                let has = q.u16()?;
                if has & 0x8000 != 0 {
                    q.skip(2);
                }
                if has & 0x4000 != 0 {
                    s.native = (i32::from(q.u16()?), i32::from(q.u16()?));
                }
            }
        }
        let body = match s.content {
            1 => {
                let id = *ids.iter().find(|i| self.packet(**i, packet::TEXT).is_some())?;
                FrameBody::Text(self.sub_text(id, true, false)?)
            }
            3 => self.picture(ids)?,
            _ => return Some(()),
        };
        // An automatic size follows the picture's shape.
        let (nw, nh) = s.native;
        let auto = |size: (bool, i32), other: (bool, i32), n: i32, o: i32| {
            if !size.0 && size.1 > 0 {
                size.1
            } else if !other.0 && other.1 > 0 && n > 0 && o > 0 {
                (i64::from(other.1) * i64::from(n) / i64::from(o)) as i32
            } else if n > 0 {
                n
            } else {
                size.1
            }
        };
        let mut w = auto(s.width, s.height, nw, nh);
        let mut h = auto(s.height, s.width, nh, nw);
        let room = self.b.text_width();
        if w <= 0 {
            w = room / 2;
        }
        if h <= 0 {
            h = INCH / 4;
        }
        // Full width: between the margins.
        if s.h.0 >> 2 & 7 == 3 && s.h.0 & 3 != 0 {
            if matches!(body, FrameBody::Picture { .. }) && !s.height.0 {
                h = (i64::from(h) * i64::from(room) / i64::from(w)) as i32;
            }
            w = room;
        }
        let place = (sub != 0).then(|| {
            let across = match (s.h.0 & 3, s.h.0 >> 2 & 7) {
                (0, _) => ("page", FramePos::Offset(emu(s.h.1))),
                (_, 1) => ("margin", FramePos::Align("right")),
                (_, 2) => ("margin", FramePos::Align("center")),
                _ if s.h.1 != 0 => ("margin", FramePos::Offset(emu(s.h.1))),
                _ => ("margin", FramePos::Align("left")),
            };
            let from = if sub == 1 { "paragraph" } else { "margin" };
            let down = match (s.v.0 & 3, s.v.0 >> 2 & 7) {
                (0, _) => ("page", FramePos::Offset(emu(s.v.1))),
                (_, 1) if sub == 2 => (from, FramePos::Align("bottom")),
                (_, 2) if sub == 2 => (from, FramePos::Align("center")),
                _ => (from, FramePos::Offset(emu(s.v.1))),
            };
            [across, down]
        });
        let frame = Frame {
            cx: emu(w.min(48 * INCH)),
            cy: emu(h.min(48 * INCH)),
            place,
            wrap: true,
            border: false,
            body,
        };
        self.b.push(|_| Inline::Frame(Box::new(frame)));
        Some(())
    }

    /// The picture a box shows, as PNG or JPEG.
    fn picture(&mut self, ids: &[u16]) -> Option<FrameBody> {
        let file = ids.iter().find_map(|id| {
            self.packets
                .get(usize::from(*id))
                .filter(|p| p.0 == packet::GRAPHICS_FILE && p.1 & 1 != 0)
                .map(|p| p.2)
        })?;
        let n = usize::from(u16_at(file, 0)?);
        for k in 0..n {
            let Some(id) = u16_at(file, 2 + 2 * k) else {
                break;
            };
            let Some(d) = self.packet(id, packet::GRAPHICS_DATA) else {
                continue;
            };
            if d.starts_with(b"\x89PNG") || d.starts_with(b"\xFF\xD8") {
                return Some(FrameBody::Picture {
                    png: d[0] == 0x89,
                    data: d.to_vec(),
                });
            }
            if kantor_metafile::kind(d).is_some()
                && let Some(png) = kantor_metafile::to_png(d, 2000)
            {
                return Some(FrameBody::Picture {
                    png: true,
                    data: png,
                });
            }
        }
        self.b.notes.insert(LEFT_OUT_WPG);
        None
    }
}

/// A box style packet: where a box goes and what is in it.
#[derive(Clone, Copy, Debug, Default)]
struct BoxStyle {
    general: u8,
    /// Position flags and offset.
    h: (u8, i32),
    v: (u8, i32),
    /// Set automatically, and the size.
    width: (bool, i32),
    height: (bool, i32),
    /// 1 text, 3 picture.
    content: u8,
    native: (i32, i32),
}

impl BoxStyle {
    fn read(d: &[u8]) -> Option<Self> {
        let mut c = Cur::new(d);
        let children = usize::from(c.u16()?);
        c.skip(2 * children + 2);
        c.sized()?; // name
        c.sized()?; // counter
        let mut p = c.sized()?;
        p.skip(1);
        let mut s = Self {
            general: p.u8()?,
            h: (p.u8()?, i32::from(p.i16()?)),
            ..Self::default()
        };
        p.skip(2);
        s.v = (p.u8()?, i32::from(p.i16()?));
        s.width = (p.u8()? & 1 != 0, i32::from(p.u16()?));
        s.height = (p.u8()? & 1 != 0, i32::from(p.u16()?));
        let mut p = c.sized()?;
        p.skip(1);
        s.content = p.u8()?;
        p.skip(1);
        if s.content == 3
            && let Some(mut q) = p.sized()
            && q.u8() == Some(1)
        {
            s.native = (i32::from(q.u16()?), i32::from(q.u16()?));
        }
        Some(s)
    }
}

/// A fill style's colour.
fn fill_style(d: &[u8]) -> Option<[u8; 3]> {
    let mut c = Cur::new(d);
    let children = usize::from(c.u16()?);
    c.skip(2 * children + 6);
    let name = c.i16()?;
    c.skip(usize::try_from(name).unwrap_or(0) + 3);
    let rgb = c.rgb()?;
    Some(shade(rgb, c.u8()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn shades() {
        assert_eq!(shade([0, 0, 0], 10), [230, 230, 230]);
        assert_eq!(shade([255, 0, 0], 100), [255, 0, 0]);
    }
}
