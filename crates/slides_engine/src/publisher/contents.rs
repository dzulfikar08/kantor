// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// The file format knowledge here (block, chunk and property ids and their
// layout) is ported from libmspub (https://github.com/LibreOffice/libmspub),
// Copyright the libmspub contributors, MPL-2.0.

//! The `Contents` stream: a directory of numbered chunks (document, pages,
//! shapes, tables, palette), each a list of typed blocks.

use std::collections::HashMap;

use crate::ppt::rec::Cur;

/// A block: an id, a type (which gives its size) and a value or children.
#[derive(Clone, Copy, Debug)]
pub(super) struct Block<'a> {
    pub id: u8,
    pub ty: u8,
    /// The value of fixed-size blocks up to four bytes.
    pub val: u32,
    /// The children of a container, or a string's bytes.
    pub data: &'a [u8],
}

pub(super) const CONTAINER: u8 = 0x88;
const STRING: u8 = 0xC0;

impl<'a> Block<'a> {
    pub fn kids(&self) -> Blocks<'a> {
        Blocks::new(self.data)
    }

    pub fn text(&self) -> String {
        if self.ty == STRING {
            utf16(self.data).trim_end_matches('\0').to_owned()
        } else {
            String::new()
        }
    }
}

pub(super) fn utf16(b: &[u8]) -> String {
    let v: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    String::from_utf16_lossy(&v)
}

/// Blocks one after another; stops at the first that doesn't fit.
#[derive(Clone, Copy)]
pub(super) struct Blocks<'a> {
    c: Cur<'a>,
}

impl<'a> Blocks<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        Self { c: Cur::new(b) }
    }

    /// The blocks at `at` of `buf`, after their total length.
    pub fn sized(buf: &'a [u8], at: usize) -> Self {
        let body = (|| {
            let mut c = Cur::new(buf.get(at..)?);
            let len = (c.u32()? as usize).max(4);
            let rest = c.rest();
            Some(&rest[..(len - 4).min(rest.len())])
        })();
        Self::new(body.unwrap_or_default())
    }
}

impl<'a> Iterator for Blocks<'a> {
    type Item = Block<'a>;

    fn next(&mut self) -> Option<Block<'a>> {
        let id = self.c.u8()?;
        let ty = self.c.u8()?;
        let size = match ty {
            0x07 | 0x10 | 0x12 | 0x18 | 0x1A => 2,
            0x20 | 0x22 | 0x58 | 0x68 | 0x70 | 0xB8 => 4,
            0x28 => 8,
            0x38 => 16,
            0x48 => 24,
            STRING | 0x80 | 0x82 | CONTAINER | 0x8A | 0x90 | 0x98 | 0xA0 => {
                let len = (self.c.u32()? as usize).max(4);
                let data = self.c.bytes(len - 4)?;
                return Some(Block {
                    id,
                    ty,
                    val: 0,
                    data,
                });
            }
            _ => 0,
        };
        let d = self.c.bytes(size)?;
        let val = match d.len() {
            2 => u16::from_le_bytes([d[0], d[1]]) as u32,
            0 => 0,
            _ => u32::from_le_bytes([d[0], d[1], d[2], d[3]]),
        };
        Some(Block {
            id,
            ty,
            val,
            data: if size > 4 { d } else { &[] },
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Chunk {
    ty: u32,
    offset: usize,
}

mod chunk {
    pub const TABLE: u32 = 0x10;
    pub const SHAPES: [u32; 4] = [0x01, 0x20, 0x30, 0x31];
    pub const PAGE: u32 = 0x43;
    pub const BORDER_ART: u32 = 0x46;
    pub const DOCUMENT: u32 = 0x44;
    pub const PALETTE: u32 = 0x5C;
    pub const CELLS: u32 = 0x63;
}

/// The scratch page kept beside the real ones.
const SCRATCH_PAGE: u32 = 0x10D;

#[derive(Clone, Debug, Default)]
pub(super) struct Page {
    pub id: u32,
    pub shapes: Vec<u32>,
    pub background: Option<u32>,
    pub master: Option<u32>,
}

/// What `Contents` says about a shape (its look is in the Escher stream).
#[derive(Clone, Debug, Default)]
pub(super) struct ShapeInfo {
    /// The story shown in the shape, and the shape's place in the chain of
    /// linked text boxes that story runs through.
    pub story: Option<u32>,
    pub link: u32,
    /// Objects the shape's text wraps around.
    pub wraps: Vec<u32>,
    /// 0 top, 1 middle, 2 bottom.
    pub anchor: u32,
    /// Which of the document's border art runs around the shape, and
    /// whether its pictures keep their length (with space between them).
    pub border_art: Option<usize>,
    pub art_spaced: bool,
    pub table: Option<Table>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Table {
    pub cols: Vec<u32>,
    pub rows: Vec<u32>,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Cell {
    /// First and last row, first and last column.
    pub span: [u32; 4],
    /// Left, right, top, bottom (EMU).
    pub margins: [u32; 4],
    /// 0 top, 1 middle, 2 bottom.
    pub anchor: u32,
}

/// A border art design. Sizes are for art as thick as `thickness`.
#[derive(Clone, Debug, Default)]
pub(super) struct BorderArt {
    pub thickness: f64,
    /// The length of the tiles along the top and bottom, and along the
    /// sides (a kilometre long: one, stretched).
    pub tile_w: f64,
    pub tile_h: f64,
    /// Metafiles.
    pub pictures: Vec<Vec<u8>>,
    /// The pictures clockwise from the top left corner.
    pub sides: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Contents {
    pub width: i64,
    pub height: i64,
    /// Pages in order, without masters.
    pub pages: Vec<Page>,
    pub masters: HashMap<u32, Page>,
    pub shapes: HashMap<u32, ShapeInfo>,
    pub palette: Vec<[u8; 3]>,
    pub border_art: Vec<BorderArt>,
}

pub(super) fn read(buf: &[u8]) -> Option<Contents> {
    let trailer = Cur::new(buf.get(0x1A..)?).u32()? as usize;
    let mut chunks: HashMap<u32, Chunk> = HashMap::new();
    let mut order: Vec<u32> = Vec::new();
    let mut seq = 0u32;
    for part in Blocks::sized(buf, trailer) {
        if part.ty != 0x90 {
            continue;
        }
        for b in part.kids() {
            let id = seq;
            seq += 1;
            if b.ty != CONTAINER {
                continue;
            }
            let (mut ty, mut offset) = (None, None);
            for k in b.kids() {
                match k.id {
                    2 => ty = Some(k.val),
                    4 => offset = Some(k.val as usize),
                    _ => {}
                }
            }
            if let (Some(ty), Some(offset)) = (ty, offset) {
                chunks.insert(id, Chunk { ty, offset });
                order.push(id);
            }
        }
    }
    let of = |ty: u32| {
        let chunks = &chunks;
        order
            .iter()
            .filter_map(move |id| chunks.get(id).filter(|c| c.ty == ty).map(|c| (*id, *c)))
    };
    let mut out = Contents::default();

    let mut listed = Vec::new();
    let (_, doc) = of(chunk::DOCUMENT).next()?;
    for b in Blocks::sized(buf, doc.offset) {
        match b.id {
            0x12 => {
                for k in b.kids() {
                    match k.id {
                        1 => out.width = k.val as i64,
                        2 => out.height = k.val as i64,
                        _ => {}
                    }
                }
            }
            0x02 => listed.extend(b.kids().map(|k| k.val)),
            _ => {}
        }
    }

    for (id, c) in of(chunk::PAGE) {
        let mut page = Page {
            id,
            ..Page::default()
        };
        let mut is_master = false;
        let mut placed = true;
        for b in Blocks::sized(buf, c.offset) {
            match b.id {
                0x02 => page.shapes.extend(b.kids().map(|k| k.val)),
                // Its place in the document: zero for unused pages.
                0x06 => placed = b.data.iter().any(|v| *v != 0),
                0x0A => page.background = Some(b.val),
                0x0D => page.master = Some(b.val),
                0x0E => is_master = !b.text().is_empty(),
                _ => {}
            }
        }
        if is_master {
            out.masters.insert(id, page);
        } else if id != SCRATCH_PAGE && (placed || !page.shapes.is_empty()) {
            out.pages.push(page);
        }
    }
    let place = |p: &Page| listed.iter().position(|l| *l == p.id).unwrap_or(usize::MAX);
    out.pages.sort_by_key(place);

    for (_, c) in of(chunk::PALETTE) {
        for list in Blocks::sized(buf, c.offset).filter(|b| b.ty == 0xA0) {
            for e in list.kids() {
                let v = e.kids().find(|k| k.id == 1).map_or(0, |k| k.val);
                let [r, g, b, _] = v.to_le_bytes();
                out.palette.push([r, g, b]);
            }
        }
    }
    if out.palette.len() < 8 {
        out.palette.insert(0, [0, 0, 0]);
    }

    for (_, c) in of(chunk::BORDER_ART) {
        for list in Blocks::sized(buf, c.offset).filter(|b| b.ty == 0xA0) {
            out.border_art.extend(list.kids().map(|e| border_art(&e)));
        }
    }

    for ty in chunk::SHAPES {
        for (id, c) in of(ty) {
            out.shapes.insert(id, shape(buf, c.offset));
        }
    }
    for (id, c) in of(chunk::TABLE) {
        let mut s = shape(buf, c.offset);
        s.table = table(buf, c.offset, &chunks);
        out.shapes.insert(id, s);
    }
    Some(out)
}

fn shape(buf: &[u8], at: usize) -> ShapeInfo {
    let mut s = ShapeInfo::default();
    for b in Blocks::sized(buf, at) {
        match b.id {
            0x07 => s.art_spaced = true,
            0x09 => s.border_art = Some(b.val as usize),
            0x27 => s.story = Some(b.val),
            0x28 => s.link = b.val,
            0x35 => s.anchor = b.val,
            0x47 => s.wraps.extend(b.kids().map(|k| k.val)),
            _ => {}
        }
    }
    s
}

fn border_art(b: &Block) -> BorderArt {
    let mut art = BorderArt::default();
    let mut offsets = Vec::new();
    for k in b.kids() {
        match k.id {
            0x04 => art.thickness = k.val as f64,
            0x05 => art.tile_w = k.val as f64,
            0x06 => art.tile_h = k.val as f64,
            0x08 => offsets.extend(k.kids().map(|o| o.val)),
            0x0A => art.pictures.extend(
                k.kids()
                    .filter_map(|p| p.kids().find(|i| i.id == 1))
                    .map(|i| i.data.to_vec()),
            ),
            _ => {}
        }
    }
    // The pictures are stored in the order of their offsets, each once.
    let mut sorted = offsets.clone();
    sorted.sort_unstable();
    sorted.dedup();
    art.sides = offsets
        .iter()
        .map(|o| sorted.binary_search(o).unwrap_or(usize::MAX))
        .collect();
    art
}

fn table(buf: &[u8], at: usize, chunks: &HashMap<u32, Chunk>) -> Option<Table> {
    let (mut nr, mut nc, mut cells, mut sizes) = (0usize, 0usize, None, Vec::new());
    for b in Blocks::sized(buf, at) {
        match b.id {
            0x66 => nr = b.val as usize,
            0x67 => nc = b.val as usize,
            0x6B => cells = Some(b.val),
            // Columns, then rows.
            0x6D => sizes.extend(
                b.kids()
                    .filter(|k| k.id == 0)
                    .filter_map(|k| k.kids().find(|s| s.id == 2).map(|s| s.val)),
            ),
            _ => {}
        }
    }
    if nr == 0 || nc == 0 || nr > 4096 || nc > 1024 || sizes.len() < nr + nc {
        return None;
    }
    let mut t = Table {
        cols: sizes[..nc].to_vec(),
        rows: sizes[nc..nc + nr].to_vec(),
        cells: Vec::new(),
    };
    let c = chunks.get(&cells?).filter(|c| c.ty == chunk::CELLS)?;
    for list in Blocks::sized(buf, c.offset).filter(|b| b.id == 2) {
        for e in list.kids().filter(|k| k.id == 0) {
            let mut cell = Cell::default();
            for k in e.kids() {
                match k.id {
                    1..=4 => cell.span[k.id as usize - 1] = k.val,
                    0x07 => cell.anchor = k.val & 0xFF,
                    0x0A..=0x0D => cell.margins[k.id as usize - 0x0A] = k.val.min(5_000_000),
                    _ => {}
                }
            }
            t.cells.push(cell);
        }
    }
    Some(t)
}
