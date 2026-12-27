// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// The file format knowledge here (block, chunk and property ids and their
// layout) is ported from libmspub (https://github.com/LibreOffice/libmspub),
// Copyright the libmspub contributors, MPL-2.0.

//! The `Quill` stream: the stories (text), their paragraph and character
//! formatting, styles, fonts and text colours.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::contents::{Block, Blocks, utf16};
use crate::ppt::rec::Cur;

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Char {
    pub bold: bool,
    pub italic: bool,
    pub underline: Option<u32>,
    /// EMU.
    pub size: Option<u32>,
    /// Index into [`Quill::colors`].
    pub color: Option<u32>,
    /// Font index of Latin text.
    pub font: Option<u32>,
    /// 1 super, 2 sub.
    pub script: u32,
    pub small_caps: bool,
    pub all_caps: bool,
    /// The character stands for the page number.
    pub page_number: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Spacing {
    /// A multiple of single spacing.
    Lines(f32),
    Points(f32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Para {
    pub style: Option<u32>,
    /// 0 left, 1 right, 2 centre, 6 justified.
    pub align: Option<u32>,
    pub line: Option<Spacing>,
    /// EMU.
    pub before: Option<i32>,
    pub after: Option<i32>,
    pub first: Option<i32>,
    pub left: Option<i32>,
    pub right: Option<i32>,
    pub list: Option<List>,
    pub list_start: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum List {
    Bullet(char),
    Number(u32),
}

#[derive(Clone, Debug, Default)]
pub(super) struct TextPara {
    /// The text without its paragraph mark.
    pub runs: Vec<(String, Arc<Char>)>,
    pub props: Para,
    /// UTF-16 units in the file, with the mark.
    pub units: usize,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Quill {
    pub stories: HashMap<u32, Vec<TextPara>>,
    /// Where each table cell's text ends in its story.
    pub cell_ends: HashMap<u32, Vec<usize>>,
    pub fonts: Vec<String>,
    pub colors: Vec<u32>,
    pub char_styles: Vec<Char>,
    pub para_styles: Vec<Para>,
}

struct Chunk {
    name: [u8; 4],
    id: u16,
    offset: usize,
}

pub(super) fn read(q: &[u8]) -> Option<Quill> {
    let mut chunks = Vec::new();
    let mut at = 0x18usize;
    let mut seen = HashSet::new();
    while at != 0xFFFF_FFFF && seen.insert(at) {
        let Some(b) = q.get(at..) else { break };
        let mut c = Cur::new(b);
        c.skip(2)?;
        let n = c.u16()?;
        at = c.u32()? as usize;
        for _ in 0..n {
            c.skip(2)?;
            let name = c.bytes(4)?;
            let id = c.u16()?;
            c.skip(8)?;
            let offset = c.u32()? as usize;
            c.skip(4)?;
            chunks.push(Chunk {
                name: [name[0], name[1], name[2], name[3]],
                id,
                offset,
            });
        }
    }
    let of = |name: &'static [u8; 4]| chunks.iter().filter(move |c| c.name == *name);
    let cur = |c: &Chunk| q.get(c.offset..).map(Cur::new);

    let mut out = Quill::default();
    if let Some(c) = of(b"FONT").next().and_then(cur) {
        out.fonts = fonts(c).unwrap_or_default();
    }
    for c in of(b"PL  ").filter_map(cur) {
        colors(c, &mut out.colors);
    }
    if let Some(ch) = of(b"STSH").nth(1) {
        styles(q, ch.offset, &mut out);
    }

    let text = of(b"TEXT").next()?;
    let lengths: Vec<usize> = of(b"STRS")
        .next()
        .and_then(cur)
        .and_then(|mut c| {
            let n = c.u32()? as usize;
            let skip = c.u32()? as usize;
            // The offset counts from after the first field.
            c.skip(skip.checked_sub(4)?)?;
            Some((0..n).map_while(|_| c.u32()).map(|v| v as usize).collect())
        })
        .unwrap_or_default();
    let ids: Vec<u32> = of(b"SYID")
        .next()
        .and_then(cur)
        .and_then(|mut c| {
            c.skip(4)?;
            let n = c.u32()? as usize;
            Some((0..n).map_while(|_| c.u32()).collect())
        })
        .unwrap_or_default();
    // Formatting runs: where they end in the stream, and their properties.
    let mut chars: Vec<(usize, Arc<Char>)> = Vec::new();
    for c in of(b"FDPC") {
        runs(q, c.offset, |end, b| {
            chars.push((end, Arc::new(char_props(b))))
        });
    }
    let mut paras: Vec<(usize, Para)> = Vec::new();
    for c in of(b"FDPP") {
        runs(q, c.offset, |end, b| paras.push((end, para_props(b))));
    }

    let mut pos = text.offset;
    let (mut ci, mut pi) = (0usize, 0usize);
    let plain = Arc::new(Char::default());
    for (j, (id, len)) in ids.iter().zip(&lengths).enumerate() {
        let end = pos.saturating_add(len.saturating_mul(2)).min(q.len());
        let mut story = Vec::new();
        while pos < end {
            while pi < paras.len() && paras[pi].0 <= pos {
                pi += 1;
            }
            let (pend, props) = match paras.get(pi) {
                Some((e, p)) => ((*e).min(end), p.clone()),
                None => (end, Para::default()),
            };
            let units = (pend - pos).div_ceil(2);
            let mut runs: Vec<(String, Arc<Char>)> = Vec::new();
            while pos < pend {
                while ci < chars.len() && chars[ci].0 <= pos {
                    ci += 1;
                }
                let (cend, ch) = match chars.get(ci) {
                    Some((e, c)) => ((*e).min(pend), c.clone()),
                    None => (pend, plain.clone()),
                };
                runs.push((utf16(&q[pos..cend]), ch));
                pos = cend;
            }
            if let Some((t, _)) = runs.last_mut()
                && t.ends_with('\r')
            {
                t.pop();
            }
            runs.retain(|r| !r.0.is_empty() || Arc::ptr_eq(&r.1, &plain));
            if runs.is_empty() {
                let c = chars.get(ci).map_or(&plain, |c| &c.1);
                runs.push((String::new(), c.clone()));
            }
            story.push(TextPara { runs, props, units });
        }
        if let Some(c) = of(b"TCD ").find(|c| c.id as usize == j).and_then(cur) {
            out.cell_ends.insert(*id, cell_ends(c).unwrap_or_default());
        }
        out.stories.insert(*id, story);
    }
    Some(out)
}

fn fonts(mut c: Cur) -> Option<Vec<String>> {
    c.skip(4)?;
    let n = c.u32()? as usize;
    c.skip(n.checked_mul(4)?.checked_add(12)?)?;
    let mut out = Vec::new();
    for _ in 0..n {
        let Some(len) = c.u16() else { break };
        let Some(b) = c.bytes(len as usize * 2) else {
            break;
        };
        out.push(utf16(b).trim_end_matches('\0').to_owned());
        c.skip(4)?;
    }
    Some(out)
}

fn colors(mut c: Cur, out: &mut Vec<u32>) {
    let Some(n) = c.u32() else { return };
    if c.skip(8).is_none() {
        return;
    }
    for _ in 0..n {
        let Some(len) = c.u32() else { return };
        let Some(b) = c.bytes((len as usize).saturating_sub(4)) else {
            return;
        };
        out.push(
            Blocks::new(b)
                .find(|b| b.id == 1)
                .map_or(0x0800_0000, |b| b.val),
        );
    }
}

/// Styles: character and paragraph properties by turns.
fn styles(q: &[u8], at: usize, out: &mut Quill) {
    let Some(b) = q.get(at..) else { return };
    let mut c = Cur::new(b);
    let _ = c.skip(4);
    let n = c.u32().unwrap_or(0) as usize;
    let _ = c.skip(12);
    let offsets: Vec<usize> = (0..n).map_while(|_| c.u32()).map(|v| v as usize).collect();
    for (i, o) in offsets.into_iter().enumerate() {
        let props = Blocks::sized(q, at.saturating_add(o).saturating_add(22));
        if i % 2 == 0 {
            out.char_styles.push(char_props(props));
        } else {
            out.para_styles.push(para_props(props));
        }
    }
}

/// The runs of a formatting page: their end in the stream and properties.
fn runs<'a>(q: &'a [u8], at: usize, mut push: impl FnMut(usize, Blocks<'a>)) {
    let Some(b) = q.get(at..) else { return };
    let mut c = Cur::new(b);
    let n = c.u16().unwrap_or(0);
    let _ = c.skip(6);
    let ends: Vec<usize> = (0..n).map_while(|_| c.u32()).map(|v| v as usize).collect();
    for end in ends {
        let Some(o) = c.u16() else { return };
        push(end, Blocks::sized(q, at + o as usize));
    }
}

fn cell_ends(mut c: Cur) -> Option<Vec<usize>> {
    let n = c.u32()? as usize + 1;
    c.skip(8)?;
    let mut v: Vec<usize> = (0..n)
        .map_while(|_| c.u32())
        .map(|v| v as usize + 2)
        .collect();
    if let Some(l) = v.last_mut() {
        *l -= 2;
    }
    Some(v)
}

/// The font for Latin text: fonts are given per script (id 2 = Latin).
fn latin_font(b: &Block) -> Option<u32> {
    b.kids()
        .filter(|k| k.id == 2)
        .find_map(|k| k.kids().next())
        .map(|k| k.val)
}

fn char_props(blocks: Blocks) -> Char {
    let mut p = Char::default();
    for b in blocks {
        match b.id {
            0x00 => p.page_number = b.val & 0xFF == 5,
            // Another page's number ("continued from page #"): not known here.
            0x22 => p.page_number &= b.val == u32::MAX,
            0x02 => p.bold = true,
            0x03 => p.italic = true,
            0x0C => p.size = Some(b.val),
            0x0F => p.script = b.val,
            0x13 => p.small_caps = true,
            0x14 => p.all_caps = true,
            0x1E => p.underline = Some(b.val),
            0x24 => p.font = latin_font(&b),
            0x2E => p.color = Some(b.val),
            0x44 => p.color = b.kids().find(|k| k.id == 0).map(|k| k.val).or(p.color),
            _ => {}
        }
    }
    p
}

fn para_props(blocks: Blocks) -> Para {
    let mut p = Para::default();
    for b in blocks {
        let emu = Some(b.val as i32);
        match b.id {
            0x04 => p.align = Some(b.val & 0xFF),
            0x0C => p.first = emu,
            0x0D => p.left = emu,
            0x0E => p.right = emu,
            0x12 => p.before = emu,
            0x13 => p.after = emu,
            0x15 => p.list_start = Some(b.val),
            0x19 => p.style = Some(b.val),
            0x34 => {
                p.line = if b.val & 1 != 0 {
                    // Eighths of an EMU.
                    Some(Spacing::Points((b.val - 1) as f32 / 8.0 / 12_700.0))
                } else if b.val & 2 != 0 {
                    // EMU for text of 96 pt.
                    Some(Spacing::Lines((b.val - 2) as f32 / 914_400.0 * 72.0 / 96.0))
                } else {
                    None
                }
            }
            0x57 => {
                let get = |id| b.kids().find(|k| k.id == id).map_or(0, |k| k.val);
                p.list = Some(match char::from_u32(get(1)).filter(|c| *c != '\0') {
                    Some(c) => List::Bullet(c),
                    None => List::Number(get(0)),
                });
            }
            _ => {}
        }
    }
    p
}
