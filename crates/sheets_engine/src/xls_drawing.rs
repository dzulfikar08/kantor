//! Pictures and charts of Excel 97-2003 (`.xls`, BIFF8) files.
//!
//! [`crate::xls`] collects, per sheet, the OfficeArt drawing (`MSODRAWING`
//! records joined) and the `OBJ` records with the chart substream (BOF type
//! `0x0020`) that follows a chart's `OBJ`; the workbook's
//! `MSODRAWINGGROUP` holds the pictures (the BLIP store). This module reads
//! them:
//!
//! * **Shapes**: each shape container with client data in the drawing pairs
//!   with the next `OBJ` (MS-XLS 2.4.181). Its client anchor gives the
//!   corners as cells plus offsets in 1/1024 of the column width and 1/256
//!   of the row height, turned into EMU from the sheet's column widths and
//!   row heights ([`Geometry`]); `fMove`/`fSize` become `editAs`. Pictures
//!   take their BLIP (`pib`), name, alternative text and cropping from the
//!   shape's properties. PNG, JPEG, EMF, WMF, PICT and DIB (as BMP) pictures
//!   are kept; TIFF is left out with an import note.
//! * **Charts** ([`Chart`]): `SERIES` with their `AI` references (formula
//!   tokens decompiled by [`crate::xls_formula`]) and names, the chart group
//!   types (`BAR` vertical, horizontal, stacked and 100%, `LINE`, `AREA`,
//!   `PIE` and doughnut, `SCATTER`), the chart and axis titles (`TEXT` with
//!   `OBJECTLINK`), the legend, gridlines and series colours set in the
//!   file. Radar, surface, bubble and bar-of-pie charts are left out with an
//!   import note; 3-D charts are shown flat. Chart sheets (`BOUNDSHEET` type
//!   2) are read the same way.
//!
//! [`package`] writes what was read as a small `.xlsx` package (a worksheet
//! part per sheet with its drawing, chart and media parts, and chart sheet
//! parts) that becomes the import's original: [`crate::drawing`] shows the
//! objects from it and `preserve` carries them into the first `.xlsx` save,
//! as for an `.xlsx` that was opened.

use std::collections::HashMap;
use std::io::Write as _;

use ironcalc_base::types::Worksheet;

use kantor_ooxml::officeart::{arrowhead, color, cust_geom, preset};

use crate::drawing::{Anchor, EMU_PER_PX, EditAs, Marker, RefData, RefValue};
use crate::xls::{Bytes, Records};
use crate::xls_formula::{Context, decompile};

/// An `OBJ` record of a sheet: its type (`ftCmo.ot`; `None` if unreadable)
/// and, for a chart, the records of its substream.
pub(crate) struct RawObj {
    pub ot: Option<u16>,
    pub chart: Option<Vec<(u16, Vec<u8>)>>,
    /// The `TXO` after a text box's or shape's `OBJ`.
    pub text: Option<ObjText>,
}

/// A text box's text (`TXO`) and its alignment: horizontal 1 left,
/// 2 centre, 3 right, 4 justify; vertical 1 top, 2 middle, 3 bottom.
pub(crate) struct ObjText {
    pub text: String,
    pub h_align: u8,
    pub v_align: u8,
}

/// A sheet's column widths and row heights in Excel's pixels.
#[derive(Default)]
pub(crate) struct Geometry {
    /// By 0-based column; columns past the end have `default_col`.
    cols: Vec<f64>,
    default_col: f64,
    /// Rows that aren't the default height, by 0-based row.
    rows: HashMap<u32, f64>,
    default_row: f64,
}

/// Pixels of a column `width` characters wide as stored (with padding),
/// in the default font (7 px digits): Excel's
/// `trunc((256 * width + trunc(128 / 7)) / 256 * 7)`.
fn width_px(width: f64) -> f64 {
    ((256.0 * width + 18.0) / 256.0 * 7.0).trunc().max(0.0)
}

/// Stored width of Excel's default column (8 digits with padding).
const DEFAULT_WIDTH: f64 = 9.140625;

impl Geometry {
    /// The geometry of `ws` once its columns and rows are set.
    pub(crate) fn of(ws: &Worksheet, default_points: f64) -> Self {
        let mut cols = vec![width_px(DEFAULT_WIDTH); 256];
        for c in &ws.cols {
            let px = if c.hidden { 0.0 } else { width_px(c.width) };
            for col in c.min.max(1)..=c.max.min(256) {
                cols[col as usize - 1] = px;
            }
        }
        let rows = ws
            .rows
            .iter()
            .map(|r| {
                let px = if r.hidden { 0.0 } else { r.height * 4.0 / 3.0 };
                (r.r.max(1) as u32 - 1, px)
            })
            .collect();
        Self {
            cols,
            default_col: width_px(DEFAULT_WIDTH),
            rows,
            default_row: default_points * 4.0 / 3.0,
        }
    }

    fn col_px(&self, col: u32) -> f64 {
        if self.cols.is_empty() {
            return width_px(DEFAULT_WIDTH);
        }
        self.cols
            .get(col as usize)
            .copied()
            .unwrap_or(self.default_col)
    }

    fn row_px(&self, row: u32) -> f64 {
        match self.rows.get(&row) {
            Some(px) => *px,
            None if self.default_row > 0.0 => self.default_row,
            None => 20.0,
        }
    }

    /// An `OfficeArtClientAnchorSheet` (flags, then column, 1/1024 of its
    /// width, row, 1/256 of its height for the top left and bottom right).
    fn anchor(&self, a: &[u16; 9]) -> Anchor {
        let [flags, c1, dx1, r1, dy1, c2, dx2, r2, dy2] = *a;
        let marker = |col: u16, dx: u16, row: u16, dy: u16| {
            let (col, row) = (u32::from(col.min(255)), u32::from(row));
            let x = f64::from(dx.min(1024)) / 1024.0 * self.col_px(col);
            let y = f64::from(dy.min(256)) / 256.0 * self.row_px(row);
            Marker {
                col,
                col_off: (x * EMU_PER_PX).round() as i64,
                row,
                row_off: (y * EMU_PER_PX).round() as i64,
            }
        };
        let from = marker(c1, dx1, r1, dy1);
        let mut to = marker(c2, dx2, r2, dy2);
        if (to.row, to.col) < (from.row, from.col) {
            to = from;
        }
        // fMove (bit 0): stays put when cells move; fSize (bit 1): keeps
        // its size when they are resized.
        let edit_as = match flags & 0x3 {
            0 => EditAs::TwoCell,
            2 => EditAs::OneCell,
            _ => EditAs::Absolute,
        };
        Anchor::TwoCell { from, to, edit_as }
    }
}

/// Excel's grid of the sheet in its own px (scale 1), for turning anchors
/// (`.xls` sheets have 256 columns and 65 536 rows).
impl crate::drawing::SheetGeometry for Geometry {
    fn col_left(&self, col: u32) -> f64 {
        (0..col).map(|c| self.col_px(c)).sum()
    }
    fn col_width(&self, col: u32) -> f64 {
        self.col_px(col)
    }
    fn row_top(&self, row: u32) -> f64 {
        let fallback = self.row_px(u32::MAX);
        let custom: f64 = self
            .rows
            .iter()
            .filter(|(r, _)| **r < row)
            .map(|(_, px)| px - fallback)
            .sum();
        f64::from(row) * fallback + custom
    }
    fn row_height(&self, row: u32) -> f64 {
        self.row_px(row)
    }
    fn col_at(&self, x: f64) -> u32 {
        let mut left = 0.0;
        for c in 0..255 {
            left += self.col_px(c);
            if x < left {
                return c;
            }
        }
        255
    }
    fn row_at(&self, y: f64) -> u32 {
        let mut top = 0.0;
        for r in 0..65_535 {
            top += self.row_px(r);
            if y < top {
                return r;
            }
        }
        65_535
    }
    fn scale(&self) -> (f64, f64) {
        (1.0, 1.0)
    }
}

/// One OfficeArt record: instance, type and body.
struct Art<'a> {
    inst: u16,
    typ: u16,
    body: &'a [u8],
}

/// The records of one level of an OfficeArt stream. A body running past
/// the end (a drawing split oddly) is cut at the end.
fn art(mut b: &[u8]) -> Vec<Art<'_>> {
    let mut out = Vec::new();
    while b.len() >= 8 {
        let vi = u16::from_le_bytes([b[0], b[1]]);
        let typ = u16::from_le_bytes([b[2], b[3]]);
        let len = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
        let end = 8usize.saturating_add(len).min(b.len());
        out.push(Art {
            inst: vi >> 4,
            typ,
            body: &b[8..end],
        });
        b = &b[end..];
    }
    out
}

/// A picture of the BLIP store.
pub(crate) enum Blip {
    /// A picture Kantor draws: its extension and bytes.
    Image { ext: &'static str, data: Vec<u8> },
    /// A format Kantor doesn't show (TIFF).
    Unsupported,
}

/// The BLIP store of the drawing group, by `pib - 1`. `None`: an empty
/// slot or a picture kept outside the store.
pub(crate) fn blip_store(group: &[u8]) -> Vec<Option<Blip>> {
    let mut out = Vec::new();
    for dgg in art(group).into_iter().filter(|r| r.typ == 0xF000) {
        for store in art(dgg.body).into_iter().filter(|r| r.typ == 0xF001) {
            for fbse in art(store.body) {
                out.push(if fbse.typ == 0xF007 {
                    fbse_blip(fbse.body)
                } else {
                    None
                });
            }
        }
    }
    out
}

/// The picture embedded in an `OfficeArtFBSE` (36 bytes, a name, then the
/// BLIP record).
fn fbse_blip(body: &[u8]) -> Option<Blip> {
    let name_len = *body.get(33)? as usize;
    let rest = body.get(36 + name_len..)?;
    let blip = art(rest).into_iter().next()?;
    if !(0xF018..=0xF117).contains(&blip.typ) {
        return None;
    }
    // Metafiles and DIBs are kept as they are (EMF, WMF, PICT, BMP parts)
    // and drawn through kantor_metafile; TIFF isn't drawn.
    match kantor_metafile::office_art_blip(blip.typ, blip.inst, blip.body) {
        Some(b) if b.ext != "tiff" => Some(Blip::Image {
            ext: b.ext,
            data: b.data,
        }),
        Some(_) => Some(Blip::Unsupported),
        None => None,
    }
}

/// A shape of a sheet's drawing that has client data (an `OBJ`).
#[derive(Default)]
struct Shape {
    anchor: Option<[u16; 9]>,
    pib: Option<u32>,
    name: Option<String>,
    descr: Option<String>,
    /// Left, top, right, bottom, as fractions.
    crop: [f32; 4],
    hidden: bool,
    /// The group it is inside (an index into the list of shapes), placed
    /// in that group's coordinates by `child`.
    parent: Option<usize>,
    /// A group's own coordinates (`OfficeArtFSPGR`: left, top, right,
    /// bottom).
    group: Option<[i32; 4]>,
    /// Where a shape inside a group is (`OfficeArtChildAnchor`, in the
    /// group's coordinates: left, top, right, bottom).
    child: Option<[i32; 4]>,
    /// The shape type (`msosptX`, the `FSP`'s instance) and its flags.
    typ: u16,
    flags: u32,
    /// Simple properties by id (fill, line, rotation…) and complex ones'
    /// data (name, vertices…).
    props: HashMap<u16, u32>,
    complex: HashMap<u16, Vec<u8>>,
}

/// Four `i32`s (a rectangle) from the start of `body`.
fn rect(body: &[u8]) -> Option<[i32; 4]> {
    let mut out = [0i32; 4];
    for (i, v) in out.iter_mut().enumerate() {
        *v = i32::from_le_bytes(body.get(i * 4..i * 4 + 4)?.try_into().ok()?);
    }
    Some(out)
}

/// The shapes with client data in the order of their `OBJ`s, each with
/// the group it is in.
fn shapes(drawing: &[u8]) -> Vec<Shape> {
    /// One `OfficeArtSpContainer`; pushed when it has client data.
    fn shape(r: &Art<'_>, parent: Option<usize>, out: &mut Vec<Shape>) -> Option<usize> {
        let mut s = Shape {
            parent,
            ..Default::default()
        };
        let mut data = false;
        for c in art(r.body) {
            match c.typ {
                0xF00A => {
                    s.typ = c.inst;
                    s.flags = u32::from_le_bytes(
                        c.body
                            .get(4..8)
                            .and_then(|b| b.try_into().ok())
                            .unwrap_or([0; 4]),
                    );
                }
                0xF009 => s.group = rect(c.body),
                0xF00F => s.child = rect(c.body),
                0xF00B | 0xF122 => properties(&c, &mut s),
                0xF010 => {
                    let mut b = Bytes::new(c.body);
                    let mut a = [0u16; 9];
                    if a.iter_mut().all(|v| b.u16().map(|x| *v = x).is_some()) {
                        s.anchor = Some(a);
                    }
                }
                0xF011 => data = true,
                _ => {}
            }
        }
        data.then(|| {
            out.push(s);
            out.len() - 1
        })
    }
    /// The records of a level: shapes, and groups (`OfficeArtSpgrContainer`,
    /// whose first shape is the group itself). `patriarch`: the sheet's
    /// own group, whose shapes are the sheet's.
    fn walk(records: Vec<Art<'_>>, parent: Option<usize>, patriarch: bool, out: &mut Vec<Shape>) {
        for r in records {
            match r.typ {
                0xF002 => walk(art(r.body), parent, true, out),
                0xF003 if patriarch => {
                    let mut inner = art(r.body).into_iter();
                    // The patriarch's own shape (no client data).
                    if let Some(first) = inner.next() {
                        shape(&first, parent, out);
                    }
                    walk(inner.collect(), parent, false, out);
                }
                0xF003 => {
                    let mut inner = art(r.body).into_iter();
                    let Some(first) = inner.next() else {
                        continue;
                    };
                    let group = shape(&first, parent, out);
                    // A group without an `OBJ` of its own: its shapes
                    // still need theirs, as orphans of an unknown group.
                    let rest: Vec<Art<'_>> = inner.collect();
                    match group {
                        Some(g) => {
                            if out[g].group.is_none() {
                                out[g].group = Some([0, 0, 1, 1]);
                            }
                            walk(rest, Some(g), false, out)
                        }
                        None => walk(rest, Some(usize::MAX), false, out),
                    }
                }
                0xF004 => {
                    shape(&r, parent, out);
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(art(drawing), None, true, &mut out);
    out
}

/// What `shape` takes from an `OfficeArtFOPT`: the picture, cropping,
/// name, description and whether it is hidden.
fn properties(r: &Art<'_>, shape: &mut Shape) {
    kantor_ooxml::officeart::read_fopt(
        r.inst as usize,
        r.body,
        &mut shape.props,
        &mut shape.complex,
    );
    let text = |id: u16| {
        let units: Vec<u16> = shape
            .complex
            .get(&id)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&u| u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units)).filter(|s| !s.trim().is_empty())
    };
    shape.name = text(0x0380);
    shape.descr = text(0x0381);
    let prop = |id: u16| shape.props.get(&id).copied();
    let frac = |id: u16| prop(id).map_or(0.0, |op| (op as i32) as f32 / 65536.0);
    shape.crop = [frac(0x0102), frac(0x0100), frac(0x0103), frac(0x0101)];
    shape.pib = prop(0x0104);
    // Group shape booleans: fHidden with its "use" bit.
    shape.hidden = prop(0x03BF).is_some_and(|op| op & 0x0002_0000 != 0 && op & 0x2 != 0);
}

impl Shape {
    /// Its turn (`rotation`, 0x0004) and flips (`fFlipH`, `fFlipV` of the
    /// `OfficeArtFSP`).
    fn turn(&self) -> crate::drawing::Turn {
        crate::drawing::Turn::from_officeart(
            self.props.get(&0x04).copied(),
            self.flags & 0x40 != 0,
            self.flags & 0x80 != 0,
        )
    }
}

/// An object of a sheet, read.
pub(crate) struct Object {
    pub anchor: Anchor,
    pub name: Option<String>,
    pub descr: Option<String>,
    pub hidden: bool,
    pub kind: ObjectKind,
}

pub(crate) enum ObjectKind {
    /// Index into the BLIP store, and its turn and flips.
    Picture {
        blip: usize,
        crop: [f32; 4],
        turn: crate::drawing::Turn,
    },
    Chart(Box<Chart>),
    /// A shape, line or text box (`.ods`).
    Shape(Box<crate::ods_drawing::Shape>),
    /// A group: its own coordinates (`[x, y, w, h]`, which its members'
    /// rectangles are in), members, and its turn and flips.
    Group {
        ch: [i64; 4],
        members: Vec<Member>,
        turn: crate::drawing::Turn,
    },
}

/// An object inside a group.
pub(crate) struct Member {
    pub name: Option<String>,
    pub descr: Option<String>,
    pub hidden: bool,
    /// `[x, y, w, h]` in the group's coordinates.
    pub rect: [i64; 4],
    pub kind: ObjectKind,
}

/// What could not be brought in, for the import notes.
#[derive(Default)]
pub(crate) struct Skipped {
    /// Pictures in a format Kantor doesn't show, or missing.
    pub pictures: usize,
    /// Charts of a type Kantor doesn't draw (or unreadable).
    pub charts: usize,
    /// 3-D charts shown flat.
    pub flat: usize,
    /// Shapes, text boxes, controls, grouped objects.
    pub shapes: usize,
}

impl Skipped {
    pub(crate) fn notes(&self) -> Vec<crate::ImportNote> {
        use crate::ImportNote as N;
        let mut out = Vec::new();
        if self.pictures > 0 {
            out.push(N::PicturesSkipped(self.pictures));
        }
        if self.charts > 0 {
            out.push(N::ChartsSkipped(self.charts));
        }
        if self.flat > 0 {
            out.push(N::ChartsShownFlat(self.flat));
        }
        if self.shapes > 0 {
            out.push(N::ShapesSkipped(self.shapes));
        }
        out
    }
}

/// The objects of a sheet from its drawing and `OBJ`s. `own_boxes`: the
/// file anchors turned objects by their own box (LibreOffice's `.xls`),
/// not by OfficeArt's turned box (Excel's).
pub(crate) fn sheet_objects(
    drawing: &[u8],
    objs: Vec<RawObj>,
    geometry: &Geometry,
    blips: &[Option<Blip>],
    ctx: &Context,
    own_boxes: bool,
    skipped: &mut Skipped,
) -> Vec<Object> {
    let pairs: Vec<(Shape, RawObj)> = shapes(drawing).into_iter().zip(objs).collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); pairs.len()];
    for (i, (shape, obj)) in pairs.iter().enumerate() {
        // Notes are read with their NOTE records.
        if obj.ot == Some(0x19) {
            continue;
        }
        match shape.parent {
            Some(p) if p < pairs.len() => children[p].push(i),
            // Inside a group that has no `OBJ`.
            Some(_) => skipped.shapes += 1,
            None => {}
        }
    }
    let b = Build {
        pairs: &pairs,
        children: &children,
        blips,
        ctx,
        own_boxes,
    };
    let mut out = Vec::new();
    for (i, (shape, obj)) in pairs.iter().enumerate() {
        if shape.parent.is_some() || obj.ot == Some(0x19) {
            continue;
        }
        let Some(anchor) = shape.anchor else {
            skipped.shapes += 1;
            continue;
        };
        let Some(kind) = b.kind(i, skipped) else {
            continue;
        };
        // Charts are written upright: they carry no turn.
        let file_rot = shape.turn().rot;
        let carried = match kind {
            ObjectKind::Chart(_) => 0,
            _ => file_rot,
        };
        out.push(Object {
            anchor: drawingml_anchor(
                geometry.anchor(&anchor),
                !own_boxes && crate::drawing::officeart_swaps_box(file_rot),
                carried,
                geometry,
            ),
            name: shape.name.clone(),
            descr: shape.descr.clone(),
            hidden: shape.hidden,
            kind,
        });
    }
    out
}

/// What [`sheet_objects`] reads objects from.
struct Build<'a> {
    pairs: &'a [(Shape, RawObj)],
    /// The shapes inside each group, by index.
    children: &'a [Vec<usize>],
    blips: &'a [Option<Blip>],
    ctx: &'a Context<'a>,
    /// See [`sheet_objects`].
    own_boxes: bool,
}

impl Build<'_> {
    /// `s` with the pattern fill of `shape` (OfficeArt `fillType` 1 with
    /// its 8 × 8 bitmap, or a texture that is one), as the DrawingML
    /// preset it is.
    fn with_pattern(
        &self,
        s: crate::ods_drawing::Shape,
        shape: &Shape,
    ) -> crate::ods_drawing::Shape {
        let prop = |id: u16| shape.props.get(&id).copied();
        if !matches!(prop(0x180), Some(1 | 2)) {
            return s;
        }
        let bits = prop(0x186)
            .and_then(|p| (p as usize).checked_sub(1))
            .and_then(|b| match self.blips.get(b)? {
                Some(Blip::Image { data, .. }) => kantor_ooxml::pattern::from_bmp(data),
                _ => None,
            });
        let Some((preset, swapped)) = bits.and_then(|b| kantor_ooxml::pattern::from_bits(&b))
        else {
            return s;
        };
        let fg = prop(0x181).and_then(color).unwrap_or(0xFFFFFF);
        let bg = prop(0x183).and_then(color).unwrap_or(0xFFFFFF);
        let (fg, bg) = if swapped { (bg, fg) } else { (fg, bg) };
        s.with_pattern(preset.prst, fg, bg)
    }

    /// Shape `i` as an object (`None`: left out and counted in `skipped`).
    fn kind(&self, i: usize, skipped: &mut Skipped) -> Option<ObjectKind> {
        let (shape, obj) = &self.pairs[i];
        if let Some(ch) = shape.group {
            let mut members = Vec::new();
            for &c in &self.children[i] {
                let (cs, _) = &self.pairs[c];
                let Some(rect) = cs.child.map(|r| child_rect(r, cs, self.own_boxes)) else {
                    skipped.shapes += 1;
                    continue;
                };
                let Some(kind) = self.kind(c, skipped) else {
                    continue;
                };
                members.push(Member {
                    name: cs.name.clone(),
                    descr: cs.descr.clone(),
                    hidden: cs.hidden,
                    rect,
                    kind,
                });
            }
            if members.is_empty() {
                return None;
            }
            let [l, t, r, b] = ch.map(i64::from);
            return Some(ObjectKind::Group {
                ch: [l, t, (r - l).max(1), (b - t).max(1)],
                members,
                turn: shape.turn(),
            });
        }
        let ot = obj.ot.unwrap_or(u16::MAX);
        Some(match ot {
            0x08 => {
                let blip = shape.pib.and_then(|p| (p as usize).checked_sub(1));
                match blip.and_then(|b| self.blips.get(b)?.as_ref().map(|x| (b, x))) {
                    Some((b, Blip::Image { .. })) => ObjectKind::Picture {
                        blip: b,
                        crop: shape.crop,
                        turn: shape.turn(),
                    },
                    _ => {
                        skipped.pictures += 1;
                        return None;
                    }
                }
            }
            0x05 => match obj.chart.as_deref().map(|c| parse_chart(c, self.ctx)) {
                Some(Ok(c)) => {
                    skipped.flat += usize::from(c.three_d);
                    ObjectKind::Chart(Box::new(c))
                }
                _ => {
                    skipped.charts += 1;
                    return None;
                }
            },
            // Line, rectangle, oval, arc, text box, AutoShape.
            0x01..=0x04 | 0x06 | 0x1E => match office_shape(shape, ot, obj.text.as_ref())
                .map(|s| self.with_pattern(s, shape))
            {
                Some(s) => ObjectKind::Shape(Box::new(s)),
                None => {
                    skipped.shapes += 1;
                    return None;
                }
            },
            _ => {
                skipped.shapes += 1;
                return None;
            }
        })
    }
}

/// A sheet object's anchor as DrawingML has it. OfficeArt anchors an
/// object turned from 45° up to 135° (or 225° up to 315°) by its box turned
/// a quarter (`file_swaps`; LibreOffice's `.xls` never does); DrawingML,
/// which the object is written as, more than 45° and less than 135° by the
/// turn it `carried` into the drawing. Where the two differ (exactly 45°
/// and 225°, an object written without its turn, LibreOffice's), the box
/// is turned.
fn drawingml_anchor(anchor: Anchor, file_swaps: bool, carried: i32, g: &Geometry) -> Anchor {
    if file_swaps == crate::drawing::swaps_box(carried) {
        return anchor;
    }
    anchor.with_rect(crate::drawing::quarter_turned(anchor.rect(g)), g)
}

/// A child anchor (left, top, right, bottom) as `[x, y, w, h]`. OfficeArt
/// stores a shape turned by 45° to 135° (or 225° to 315°) by the box it
/// covers turned, DrawingML by its own box: the sides swap about the
/// centre. `own_boxes`: the file stores its own box (LibreOffice's).
fn child_rect(r: [i32; 4], shape: &Shape, own_boxes: bool) -> [i64; 4] {
    let [l, t, rr, b] = r.map(i64::from);
    let (w, h) = ((rr - l).max(0), (b - t).max(0));
    if !own_boxes && crate::drawing::officeart_swaps_box(shape.turn().rot) {
        let (cx, cy) = (l + w / 2, t + h / 2);
        [cx - h / 2, cy - w / 2, h, w]
    } else {
        [l, t, w, h]
    }
}

/// A drawing object (`OBJ` type `ot`) as a DrawingML shape: its
/// geometry from the object type (or the AutoShape's type), its fill,
/// outline, flips, turn and text from the OfficeArt properties and `TXO`.
fn office_shape(
    shape: &Shape,
    ot: u16,
    text: Option<&ObjText>,
) -> Option<crate::ods_drawing::Shape> {
    let prop = |id: u16| shape.props.get(&id).copied();
    // A boolean property set: the value bit and its "use" bit 16 above.
    let flag = |id: u16, bit: u32| {
        prop(id).and_then(|v| (v & (1 << (bit + 16)) != 0).then_some(v & (1 << bit) != 0))
    };
    let custom;
    let prst = match ot {
        0x01 => "line",
        0x02 | 0x06 => "rect",
        0x03 => "ellipse",
        0x04 => "arc",
        _ => match preset(shape.typ) {
            Some(p) => p,
            // Freeforms (LibreOffice writes all its shapes that way): their
            // path as `a:custGeom`.
            None => {
                custom = cust_geom(&shape.props, &shape.complex)?;
                custom.as_str()
            }
        },
    };
    let line_shape = prst == "line" || prst == "straightConnector1";
    let tx_box = ot == 0x06 || shape.typ == 202;
    let filled = flag(0x1BF, 4).unwrap_or(!line_shape && prst != "arc");
    let fill = filled.then(|| prop(0x181).and_then(color).unwrap_or(0xFFFFFF));
    let lined = flag(0x1FF, 3).unwrap_or(true);
    let line = lined.then(|| crate::ods_drawing::SimpleLine {
        color: prop(0x1C0).and_then(color).unwrap_or(0),
        width: prop(0x1CB).map_or(9525, i64::from),
        dash: prop(0x1CE).is_some_and(|d| d != 0),
        head: prop(0x1D0).and_then(arrowhead),
        tail: prop(0x1D1).and_then(arrowhead),
    });
    let rot = prop(0x04).map_or(0.0, |v| f64::from(v as i32) / 65536.0);
    let (align, anchor) = match text {
        Some(t) => (
            match t.h_align {
                2 => Some("ctr"),
                3 => Some("r"),
                4 => Some("just"),
                _ => None,
            },
            match t.v_align {
                2 => "ctr",
                3 => "b",
                _ => "t",
            },
        ),
        None => (None, "t"),
    };
    Some(crate::ods_drawing::Shape::simple(
        prst,
        line_shape,
        (shape.flags & 0x40 != 0, shape.flags & 0x80 != 0),
        tx_box,
        fill,
        line,
        text.map_or("", |t| t.text.as_str()),
        align,
        anchor,
        rot,
    ))
}

/// The records of the substream starting at `offset` (a chart sheet's),
/// from its `BOF` to its `EOF`.
pub(crate) fn substream(stream: &[u8], offset: usize) -> Vec<(u16, Vec<u8>)> {
    let mut rec = Records::at(stream, offset);
    let mut out = Vec::new();
    let mut depth = 0;
    while let Some((typ, d)) = rec.next() {
        out.push((typ, d.to_vec()));
        match typ {
            0x0809 => depth += 1,
            0x000A => {
                depth -= 1;
                if depth <= 0 {
                    break;
                }
            }
            _ if depth == 0 => break,
            _ => {}
        }
    }
    out
}

/// A chart, read from its substream.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Chart {
    /// The chart groups that have series, in drawing order.
    pub plots: Vec<Plot>,
    pub title: Option<String>,
    /// Titles of the category (or X) axis and the value axis.
    pub cat_title: Option<String>,
    pub val_title: Option<String>,
    /// `legendPos`; `None`: no legend.
    pub legend: Option<&'static str>,
    /// Major gridlines on the category and value axes.
    pub gridlines: [bool; 2],
    pub three_d: bool,
    /// Scaling of the category (or X) axis and the value axis.
    pub scales: [Scale; 2],
    /// What `.ods` charts don't have.
    pub extra: ChartExtra,
}

/// More of a chart: axes' number formats and a date axis.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ChartExtra {
    /// The category (or X) and value axes' number formats (`IFMT`).
    pub axis_fmts: [Option<String>; 2],
    /// The category axis is a date axis (`AXCEXT` `fDateAxis`).
    pub date_axis: Option<DateAxis>,
}

/// A date axis' bounds and units (`AXCEXT`); dates are serials of the
/// workbook's date system, units 0 days, 1 months, 2 years.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct DateAxis {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major: Option<(u16, u16)>,
    pub minor: Option<(u16, u16)>,
    pub base: Option<u16>,
}

/// `c:baseTimeUnit` / `c:majorTimeUnit` for an `AXCEXT` unit.
fn time_unit(du: u16) -> &'static str {
    match du {
        1 => "months",
        2 => "years",
        _ => "days",
    }
}

/// An axis' scaling (`VALUERANGE`, `CATSERRANGE`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Scale {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major: Option<f64>,
    pub log: bool,
    pub reverse: bool,
}

/// A series' data labels (`ATTACHEDLABEL` flags, `TEXT` `dlp`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Labels {
    pub value: bool,
    pub percent: bool,
    pub category: bool,
    pub series: bool,
    /// `c:dLblPos` code.
    pub pos: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plot {
    pub kind: PlotKind,
    /// On the secondary axes (`AXISPARENT` 1).
    pub secondary: bool,
    /// Each point its own colour (pie charts).
    pub varied: bool,
    pub series: Vec<Series>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PlotKind {
    Bar {
        horizontal: bool,
        grouping: &'static str,
        gap: u16,
        overlap: i16,
    },
    Line {
        grouping: &'static str,
    },
    Area {
        grouping: &'static str,
    },
    /// `hole`: a doughnut's hole in percent (0: a pie).
    Pie {
        hole: u16,
        first_angle: u16,
    },
    Scatter,
    /// Bubbles: a scatter chart with sizes.
    Bubble,
    /// `filled`: the area under each series filled (`RADARAREA`).
    Radar {
        filled: bool,
    },
    /// A 3-D surface (`SURF`), shown in Kantor as its contour view.
    Surface,
    /// Pie of pie or bar of pie (`BOPPOP`).
    OfPie {
        bar: bool,
    },
    /// High-low-close (or open-high-low-close) series (`.ods` stock
    /// charts).
    Stock,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Series {
    pub name: Option<Text>,
    /// The values (Y values of a scatter chart): a reference.
    pub values: String,
    /// The categories (X values of a scatter chart).
    pub cats: Option<String>,
    pub fill: Option<u32>,
    pub line: Option<u32>,
    pub no_line: bool,
    pub no_marker: bool,
    pub labels: Option<Labels>,
    /// Points with their own fill (`DATAFORMAT` with a point index).
    pub points: Vec<(u16, u32)>,
    /// A bubble chart's sizes: a reference.
    pub bubbles: Option<String>,
    /// Its data labels' own number format.
    pub label_fmt: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Text {
    Literal(String),
    Ref(String),
}

/// A series while its records are read.
#[derive(Default)]
struct RawSeries {
    s: Series,
    values: Option<String>,
    group: u16,
    /// A trendline or error bars (`SERPARENT`, `SERAUXTREND`...).
    aux: bool,
    /// Its formatting applies to the whole series (`DATAFORMAT` `xi`
    /// 0xFFFF).
    whole: bool,
    /// Or to this point.
    point: Option<u16>,
}

/// A `TEXT` block while its records are read.
#[derive(Default)]
struct TextBlock {
    literal: Option<String>,
    link: u16,
    /// `ObjectLink` series index (data labels).
    series: u16,
    /// `ObjectLink` point index (0xFFFF: the whole series).
    point: u16,
    /// Data label position (`Text.dlp`).
    dlp: u16,
    /// Its own number format (`AI` with `fCustomIfmt`).
    fmt: Option<String>,
}

/// `c:dLblPos` for a `Text.dlp` value.
fn dlp_code(dlp: u16) -> Option<&'static str> {
    Some(match dlp {
        1 => "outEnd",
        2 => "inEnd",
        3 => "ctr",
        4 => "inBase",
        5 => "t",
        6 => "b",
        7 => "l",
        8 => "r",
        9 => "bestFit",
        _ => return None,
    })
}

/// Why a chart isn't brought in.
#[derive(Debug, PartialEq)]
pub(crate) struct Unsupported;

/// A `LongRGB` as `0xRRGGBB`.
fn rgb(b: &mut Bytes) -> Option<u32> {
    let c = b.take(4)?;
    Some(u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2]))
}

/// A reference of a chart (`ChartParsedFormula`), absolute, as `c:f`
/// text.
fn chart_ref(d: &[u8], ctx: &Context) -> Option<String> {
    let mut b = Bytes::new(d);
    let cce = b.u16()? as usize;
    let rgce = absolute(b.take(cce)?);
    let f = decompile(&rgce, ctx)?;
    // A union is written in parentheses in `c:f`.
    Some(if f.contains(',') && !f.starts_with('(') {
        format!("({f})")
    } else {
        f
    })
}

/// Formula tokens with the relative flags of references cleared (a series
/// stores `Sheet1!B2:B5` that means `$B$2:$B$5`). Tokens other than
/// references, unions and parentheses are left as they are.
fn absolute(rgce: &[u8]) -> Vec<u8> {
    let mut out = rgce.to_vec();
    let mut pos = 0;
    let clear = |out: &mut Vec<u8>, at: usize| {
        if let Some(b) = out.get_mut(at + 1) {
            *b &= 0x3F;
        }
    };
    while pos < out.len() {
        let raw = out[pos];
        let ptg = if raw >= 0x20 {
            (raw & 0x1F) | 0x20
        } else {
            raw
        };
        match ptg {
            0x24 => {
                clear(&mut out, pos + 3);
                pos += 5;
            }
            0x25 => {
                clear(&mut out, pos + 5);
                clear(&mut out, pos + 7);
                pos += 9;
            }
            0x3A => {
                clear(&mut out, pos + 5);
                pos += 7;
            }
            0x3B => {
                clear(&mut out, pos + 7);
                clear(&mut out, pos + 9);
                pos += 11;
            }
            0x10 | 0x15 => pos += 1,
            _ => return rgce.to_vec(),
        }
    }
    out
}

const BEGIN: u16 = 0x1033;
const END: u16 = 0x1034;
const SERIES: u16 = 0x1003;
const TEXT: u16 = 0x1025;
const CHARTFORMAT: u16 = 0x1014;
const AXIS: u16 = 0x101D;
const DATAFORMAT: u16 = 0x1006;

/// A chart from the records of its substream.
pub(crate) fn parse_chart(recs: &[(u16, Vec<u8>)], ctx: &Context) -> Result<Chart, Unsupported> {
    let mut stack: Vec<u16> = Vec::new();
    let mut last = 0u16;
    let mut series: Vec<RawSeries> = Vec::new();
    // (icrt, kind, varied); `None` kind: a type Kantor doesn't draw.
    // (icrt, kind, varied, secondary).
    let mut groups: Vec<(u16, Option<PlotKind>, bool, bool)> = Vec::new();
    // The axis group (`AXISPARENT`) being read: 1 for the secondary.
    let mut axis_parent = 0u16;
    let mut text: Option<TextBlock> = None;
    let mut axis: Option<u16> = None;
    let mut chart = Chart {
        plots: Vec::new(),
        title: None,
        cat_title: None,
        val_title: None,
        legend: None,
        gridlines: [false; 2],
        three_d: false,
        scales: [Scale::default(); 2],
        extra: ChartExtra::default(),
    };
    // Number formats of data labels by series index.
    let mut label_fmt: Vec<(u16, String)> = Vec::new();
    // Label positions by series index, from TEXT blocks linked to them.
    let mut label_pos: Vec<(u16, &'static str)> = Vec::new();
    // The primary axes come first; a secondary axis group's are skipped.
    let mut scaled = [false; 2];
    let mut scaled_fmt = [false; 2];
    let mut date_read = false;
    let mut in_chart = false;
    for (typ, d) in recs {
        let mut b = Bytes::new(d);
        let top = stack.last().copied();
        let in_series = stack.contains(&SERIES);
        match *typ {
            BEGIN => {
                stack.push(last);
                continue;
            }
            END => {
                match stack.pop() {
                    Some(TEXT) => {
                        if let Some(t) = text.take() {
                            let lit = t.literal.filter(|s| !s.trim().is_empty());
                            match t.link {
                                1 => chart.title = lit,
                                2 => chart.val_title = lit,
                                3 => chart.cat_title = lit,
                                4 if t.point == 0xFFFF => {
                                    if let Some(c) = dlp_code(t.dlp) {
                                        label_pos.push((t.series, c));
                                    }
                                    if let Some(f) = t.fmt {
                                        label_fmt.push((t.series, f));
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    Some(AXIS) => axis = None,
                    _ => {}
                }
                continue;
            }
            0x1002 => in_chart = true,
            0x1041 => axis_parent = b.u16().unwrap_or(0),
            SERIES if stack.len() == 1 => series.push(RawSeries::default()),
            0x104A | 0x104B | 0x105B if in_series => {
                if let Some(s) = series.last_mut() {
                    s.aux = true;
                }
            }
            0x1051 => {
                // AI: id, rt, flags, ifmt, formula.
                let (Some(id), Some(rt)) = (b.u8(), b.u8()) else {
                    continue;
                };
                let custom = b.u16().is_some_and(|f| f & 1 != 0);
                let ifmt = b.u16();
                let formula = b.take(d.len().saturating_sub(6));
                // A text's (data labels') own number format.
                if top == Some(TEXT)
                    && custom
                    && let (Some(tb), Some(ifmt)) = (text.as_mut(), ifmt)
                {
                    tb.fmt = Some(ironcalc_base::number_format::get_num_fmt(
                        i32::from(ifmt),
                        ctx.formats,
                    ));
                }
                if top == Some(SERIES)
                    && let Some(s) = series.last_mut()
                    && rt == 2
                {
                    // Errors (`#N/A`, `#REF!`) stand for no reference.
                    let f = formula
                        .and_then(|f| chart_ref(f, ctx))
                        .filter(|f| !f.starts_with('#'));
                    match id {
                        0 => {
                            if let Some(f) = f {
                                s.s.name = Some(match f.strip_prefix('"') {
                                    Some(t) => Text::Literal(
                                        t.strip_suffix('"').unwrap_or(t).replace("\"\"", "\""),
                                    ),
                                    None => Text::Ref(f),
                                });
                            }
                        }
                        1 => s.values = f,
                        2 => s.s.cats = f,
                        3 => s.s.bubbles = f,
                        _ => {}
                    }
                }
            }
            0x100D => {
                // SERIESTEXT: id, then a short string.
                let t = b.skip(2).and_then(|_| b.string8());
                if let Some(tb) = text.as_mut() {
                    tb.literal = t;
                } else if top == Some(SERIES)
                    && let Some(s) = series.last_mut()
                    && let Some(t) = t
                {
                    s.s.name = Some(Text::Literal(t));
                }
            }
            TEXT => {
                // at, vat, wBkgMode, rgbText, x, y, dx, dy, grbit, icvText,
                // then grbit2 whose low 4 bits are `dlp`.
                let dlp = b.skip(28).and_then(|_| b.u16()).map_or(0, |g| g & 0xF);
                text = Some(TextBlock {
                    dlp,
                    ..TextBlock::default()
                });
            }
            0x1027 => {
                if let Some(tb) = text.as_mut()
                    && let Some(link) = b.u16()
                {
                    tb.link = link;
                    tb.series = b.u16().unwrap_or(0);
                    tb.point = b.u16().unwrap_or(0xFFFF);
                }
            }
            // ATTACHEDLABEL of a whole series.
            0x100C if top == Some(DATAFORMAT) && in_series => {
                if let (Some(s), Some(f)) = (series.last_mut().filter(|s| s.whole), b.u16()) {
                    s.s.labels = Some(Labels {
                        value: f & 0x01 != 0,
                        percent: f & 0x06 != 0,
                        category: f & 0x14 != 0,
                        series: f & 0x40 != 0,
                        pos: None,
                    });
                }
            }
            // VALUERANGE: min, max, major, minor, cross, flags.
            0x101F if top == Some(AXIS) => {
                let r = (|| Some((b.f64()?, b.f64()?, b.f64()?, b.skip(16)?, b.u16()?)))();
                if let (Some((min, max, major, _, f)), Some(a @ 0..=1)) = (r, axis)
                    && !std::mem::replace(&mut scaled[a as usize], true)
                {
                    let log = f & 0x20 != 0;
                    // A log axis stores powers of ten.
                    let v = |x: f64| if log { 10f64.powf(x) } else { x };
                    chart.scales[a as usize] = Scale {
                        min: (f & 0x01 == 0).then(|| v(min)),
                        max: (f & 0x02 == 0).then(|| v(max)),
                        major: (f & 0x04 == 0 && major > 0.0).then(|| v(major)),
                        log,
                        reverse: f & 0x40 != 0,
                    };
                }
            }
            // IFMT: an axis' number format.
            0x104E if top == Some(AXIS) => {
                if let (Some(f), Some(a @ 0..=1)) = (b.u16(), axis)
                    && !scaled_fmt[a as usize]
                {
                    scaled_fmt[a as usize] = true;
                    chart.extra.axis_fmts[a as usize] = Some(
                        ironcalc_base::number_format::get_num_fmt(i32::from(f), ctx.formats),
                    );
                }
            }
            // AXCEXT: a category axis' date settings.
            0x1062 if top == Some(AXIS) && axis == Some(0) && !date_read => {
                date_read = true;
                let mut v = [0u16; 9];
                if v.iter_mut().all(|x| b.u16().map(|y| *x = y).is_some()) {
                    let [min, max, major, du_major, minor, du_minor, base, _, f] = v;
                    if f & 0x10 != 0 {
                        chart.extra.date_axis = Some(DateAxis {
                            min: (f & 0x01 == 0).then_some(f64::from(min)),
                            max: (f & 0x02 == 0).then_some(f64::from(max)),
                            major: (f & 0x04 == 0 && major > 0).then_some((major, du_major)),
                            minor: (f & 0x08 == 0 && minor > 0).then_some((minor, du_minor)),
                            base: (f & 0x20 == 0).then_some(base),
                        });
                    }
                }
            }
            // CATSERRANGE: catCross, catLabel, catMark, flags.
            0x1020 if top == Some(AXIS) => {
                if let (Some(f), Some(a @ 0..=1)) = (b.skip(6).and_then(|_| b.u16()), axis)
                    && !std::mem::replace(&mut scaled[a as usize], true)
                {
                    chart.scales[a as usize].reverse = f & 0x04 != 0;
                }
            }
            0x1045 if in_series => {
                if let (Some(s), Some(g)) = (series.last_mut(), b.u16()) {
                    s.group = g;
                }
            }
            DATAFORMAT if top == Some(SERIES) => {
                if let Some(s) = series.last_mut() {
                    let xi = b.u16();
                    s.whole = xi == Some(0xFFFF);
                    s.point = xi.filter(|&x| x != 0xFFFF);
                }
            }
            // AREAFORMAT, LINEFORMAT, MARKERFORMAT of a series.
            // A point's own fill.
            0x100A
                if top == Some(DATAFORMAT)
                    && in_series
                    && series.last().is_some_and(|s| s.point.is_some()) =>
            {
                let r = (|| Some((rgb(&mut b)?, b.skip(4)?, b.u16()?, b.u16()?)))();
                if let (Some(s), Some((fore, _, fls, flags))) = (series.last_mut(), r)
                    && flags & 1 == 0
                    && fls == 1
                    && let Some(i) = s.point
                    && s.s.points.len() < 4096
                {
                    s.s.points.push((i, fore));
                }
            }
            0x100A | 0x1007 | 0x1009 if top == Some(DATAFORMAT) && in_series => {
                let Some(s) = series.last_mut().filter(|s| s.whole) else {
                    continue;
                };
                match *typ {
                    0x100A => {
                        let r = (|| Some((rgb(&mut b)?, b.skip(4)?, b.u16()?, b.u16()?)))();
                        if let Some((fore, _, fls, flags)) = r
                            && flags & 1 == 0
                            && fls == 1
                        {
                            s.s.fill = Some(fore);
                        }
                    }
                    0x1007 => {
                        let r = (|| Some((rgb(&mut b)?, b.u16()?, b.u16()?, b.u16()?)))();
                        if let Some((c, lns, _, flags)) = r
                            && flags & 1 == 0
                        {
                            if lns == 5 {
                                s.s.no_line = true;
                            } else {
                                s.s.line = Some(c);
                            }
                        }
                    }
                    _ => {
                        let r = (|| Some((b.skip(8)?, b.u16()?, b.u16()?)))();
                        if let Some((_, imk, flags)) = r
                            && flags & 1 == 0
                            && imk == 0
                        {
                            s.s.no_marker = true;
                        }
                    }
                }
            }
            CHARTFORMAT => {
                let r = (|| Some((b.skip(16)?, b.u16()?, b.u16()?)))();
                let (flags, icrt) = r.map_or((0, groups.len() as u16), |(_, f, i)| (f, i));
                groups.push((icrt, None, flags & 1 != 0, axis_parent == 1));
            }
            0x1017..=0x101B | 0x103E | 0x103F | 0x1040 | 0x1061 if top == Some(CHARTFORMAT) => {
                let Some(g) = groups.last_mut() else {
                    continue;
                };
                let grouping = |stacked: bool, pct: bool, clustered: &'static str| {
                    if pct {
                        "percentStacked"
                    } else if stacked {
                        "stacked"
                    } else {
                        clustered
                    }
                };
                g.1 = match *typ {
                    0x1017 => (|| {
                        let (overlap, gap, flags) = (b.i16()?, b.u16()?, b.u16()?);
                        Some(PlotKind::Bar {
                            horizontal: flags & 1 != 0,
                            grouping: grouping(flags & 2 != 0, flags & 4 != 0, "clustered"),
                            gap,
                            overlap: -overlap,
                        })
                    })(),
                    0x1018 | 0x101A => b.u16().map(|flags| {
                        let grouping = grouping(flags & 1 != 0, flags & 2 != 0, "standard");
                        if *typ == 0x1018 {
                            PlotKind::Line { grouping }
                        } else {
                            PlotKind::Area { grouping }
                        }
                    }),
                    0x1019 => (|| {
                        let (first_angle, hole) = (b.u16()?, b.u16()?);
                        Some(PlotKind::Pie {
                            hole: hole.min(90),
                            first_angle: first_angle % 360,
                        })
                    })(),
                    0x101B => {
                        let bubbles = b.skip(4).and_then(|_| b.u16()).is_some_and(|f| f & 1 != 0);
                        Some(if bubbles {
                            PlotKind::Bubble
                        } else {
                            PlotKind::Scatter
                        })
                    }
                    0x103E => Some(PlotKind::Radar { filled: false }),
                    0x1040 => Some(PlotKind::Radar { filled: true }),
                    0x103F => Some(PlotKind::Surface),
                    // BOPPOP: pst 1 pie of pie, 2 bar of pie.
                    0x1061 => b.u8().map(|pst| PlotKind::OfPie { bar: pst == 2 }),
                    _ => None,
                };
            }
            0x103A => chart.three_d = true,
            0x1015 => {
                chart.legend = Some(match b.skip(16).and_then(|_| b.u8()) {
                    Some(0) => "b",
                    Some(2) => "t",
                    Some(4) => "l",
                    _ => "r",
                });
            }
            AXIS => axis = b.u16(),
            // AXISLINEFORMAT: id 1 is the major gridlines.
            0x1021 if top == Some(AXIS) => {
                if b.u16() == Some(1)
                    && let Some(a @ 0..=1) = axis
                {
                    chart.gridlines[a as usize] = true;
                }
            }
            _ => {}
        }
        last = *typ;
    }
    if !in_chart || groups.is_empty() {
        return Err(Unsupported);
    }
    for (i, f) in label_fmt {
        if let Some(s) = series.get_mut(i as usize) {
            s.s.label_fmt = Some(f);
        }
    }
    for (i, pos) in label_pos {
        if let Some(l) = series.get_mut(i as usize).and_then(|s| s.s.labels.as_mut()) {
            l.pos = Some(pos);
        }
    }
    groups.sort_by_key(|g| g.0);
    for (icrt, kind, varied, secondary) in &groups {
        let list: Vec<Series> = series
            .iter()
            .filter(|s| s.group == *icrt && !s.aux)
            .filter_map(|s| {
                Some(Series {
                    values: s.values.clone()?,
                    ..s.s.clone()
                })
            })
            .collect();
        if list.is_empty() {
            continue;
        }
        chart.plots.push(Plot {
            kind: kind.ok_or(Unsupported)?,
            secondary: *secondary,
            varied: *varied,
            series: list,
        });
    }
    // One plot, or columns, lines, areas, scatter and pies together.
    let combinable = |p: &Plot| {
        matches!(
            p.kind,
            PlotKind::Line { .. }
                | PlotKind::Area { .. }
                | PlotKind::Scatter
                | PlotKind::Pie { .. }
                | PlotKind::Bar {
                    horizontal: false,
                    ..
                }
        )
    };
    if chart.plots.is_empty() || chart.plots.len() > 1 && !chart.plots.iter().all(combinable) {
        return Err(Unsupported);
    }
    Ok(chart)
}

pub(crate) fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `c:strRef` for `f` with the text its cells show now.
fn str_ref(f: &str, data: &dyn Fn(&str) -> Option<RefData>) -> String {
    let d = data(f).unwrap_or_default();
    let mut x = format!(
        "<c:strRef><c:f>{}</c:f><c:strCache><c:ptCount val=\"{}\"/>",
        esc(f),
        d.shown.len()
    );
    for (i, s) in d.shown.iter().enumerate() {
        x.push_str(&format!("<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(s)));
    }
    x + "</c:strCache></c:strRef>"
}

/// `c:numRef` for `f` with the numbers its cells hold now.
fn num_ref(f: &str, data: &dyn Fn(&str) -> Option<RefData>) -> String {
    let d = data(f).unwrap_or_default();
    let fmt = d.format.clone().unwrap_or_else(|| "General".into());
    let mut x = format!(
        "<c:numRef><c:f>{}</c:f><c:numCache><c:formatCode>{}</c:formatCode><c:ptCount val=\"{}\"/>",
        esc(f),
        esc(&fmt),
        d.values.len()
    );
    for (i, v) in d.values.iter().enumerate() {
        if let RefValue::Number(n) = v {
            x.push_str(&format!("<c:pt idx=\"{i}\"><c:v>{n}</c:v></c:pt>"));
        }
    }
    x + "</c:numCache></c:numRef>"
}

fn rich(text: &str) -> String {
    format!(
        "<c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/>",
        esc(text)
    )
}

fn solid(c: u32) -> String {
    format!("<a:solidFill><a:srgbClr val=\"{c:06X}\"/></a:solidFill>")
}

/// The `c:chartSpace` part of `chart`, its references with the values
/// `data` reads for them.
pub(crate) fn chart_xml(chart: &Chart, data: &dyn Fn(&str) -> Option<RefData>) -> String {
    let mut plots = String::new();
    let mut idx = 0;
    let mut horizontal = false;
    let mut surface = false;
    // Combinations: plots with categories on the primary axes (ids 1 and
    // 2) or the secondary ones (5, hidden, and 4 on the right); a scatter
    // plot beside them on a hidden X axis (3) spanning the categories, as
    // Excel places it; pies over the plot area.
    let xy = |p: &Plot| matches!(p.kind, PlotKind::Scatter | PlotKind::Bubble);
    let is_pie = |p: &Plot| matches!(p.kind, PlotKind::Pie { .. } | PlotKind::OfPie { .. });
    let with_cats = |p: &Plot| !xy(p) && !is_pie(p);
    let any_cats = chart.plots.iter().any(with_cats);
    let pie = chart.plots.iter().all(is_pie);
    let scatter = !any_cats && chart.plots.iter().any(xy);
    let has_primary = chart.plots.iter().any(|p| !is_pie(p) && !p.secondary);
    let second = |p: &Plot| p.secondary && has_primary && !is_pie(p) && any_cats;
    let side_scatter = any_cats && chart.plots.iter().any(xy);
    let second_cats = chart.plots.iter().any(|p| with_cats(p) && second(p));
    let second_any = chart.plots.iter().any(second);
    let ids = |a: u8, b: u8| format!("<c:axId val=\"50000000{a}\"/><c:axId val=\"50000000{b}\"/>");
    for p in &chart.plots {
        let axes_ids = match (xy(p) && any_cats, second(p)) {
            (true, true) => ids(3, 4),
            (true, false) => ids(3, 2),
            (false, true) => ids(5, 4),
            (false, false) => ids(1, 2),
        };
        let mut sers = String::new();
        let is_pie = matches!(p.kind, PlotKind::Pie { .. } | PlotKind::OfPie { .. });
        let lines = matches!(
            p.kind,
            PlotKind::Line { .. } | PlotKind::Scatter | PlotKind::Radar { filled: false }
        );
        for s in &p.series {
            sers.push_str(&format!(
                "<c:ser><c:idx val=\"{idx}\"/><c:order val=\"{idx}\"/>"
            ));
            idx += 1;
            match &s.name {
                Some(Text::Literal(t)) => {
                    sers.push_str(&format!("<c:tx><c:v>{}</c:v></c:tx>", esc(t)))
                }
                Some(Text::Ref(f)) => sers.push_str(&format!("<c:tx>{}</c:tx>", str_ref(f, data))),
                None => {}
            }
            let line = if s.no_line || p.kind == PlotKind::Stock {
                Some("<a:ln w=\"28575\"><a:noFill/></a:ln>".to_owned())
            } else {
                s.line.filter(|_| lines).map(|c| {
                    format!(
                        "<a:ln w=\"28575\" cap=\"rnd\">{}<a:round/></a:ln>",
                        solid(c)
                    )
                })
            };
            let fill = s
                .fill
                .filter(|_| !lines && !(is_pie && p.varied))
                .map(solid);
            if fill.is_some() || line.is_some() {
                sers.push_str(&format!(
                    "<c:spPr>{}{}</c:spPr>",
                    fill.unwrap_or_default(),
                    line.unwrap_or_default()
                ));
            }
            if lines && s.no_marker {
                sers.push_str("<c:marker><c:symbol val=\"none\"/></c:marker>");
            }
            let dlbls = s
                .labels
                .filter(|l| l.value || l.percent || l.category || l.series)
                .map(|l| dlbls(&l, p.kind, s.label_fmt.as_deref()))
                .unwrap_or_default();
            // Points with their own colour come before the labels.
            let mut dpts = String::new();
            for (i, c) in &s.points {
                dpts.push_str(&format!("<c:dPt><c:idx val=\"{i}\"/>"));
                match p.kind {
                    PlotKind::Bar { .. } => dpts.push_str("<c:invertIfNegative val=\"0\"/>"),
                    PlotKind::Bubble => dpts.push_str("<c:bubble3D val=\"0\"/>"),
                    _ => {}
                }
                dpts.push_str(&format!("<c:spPr>{}</c:spPr></c:dPt>", solid(*c)));
            }
            let dlbls = format!("{dpts}{dlbls}");
            match p.kind {
                PlotKind::Scatter | PlotKind::Bubble => {
                    if p.kind == PlotKind::Bubble {
                        sers.push_str("<c:invertIfNegative val=\"0\"/>");
                    }
                    sers.push_str(&dlbls);
                    if let Some(x) = &s.cats {
                        sers.push_str(&format!("<c:xVal>{}</c:xVal>", num_ref(x, data)));
                    }
                    sers.push_str(&format!("<c:yVal>{}</c:yVal>", num_ref(&s.values, data)));
                    if p.kind == PlotKind::Bubble {
                        // Without sizes every bubble is the same.
                        let size = match &s.bubbles {
                            Some(b) => num_ref(b, data),
                            None => num_ref(&s.values, data),
                        };
                        sers.push_str(&format!(
                            "<c:bubbleSize>{size}</c:bubbleSize><c:bubble3D val=\"0\"/>"
                        ));
                    } else {
                        sers.push_str("<c:smooth val=\"0\"/>");
                    }
                }
                _ => {
                    if matches!(p.kind, PlotKind::Bar { .. }) {
                        sers.push_str("<c:invertIfNegative val=\"0\"/>");
                    }
                    sers.push_str(&dlbls);
                    if let Some(c) = &s.cats {
                        let numeric = data(c).is_some_and(|d| {
                            d.values.iter().any(|v| matches!(v, RefValue::Number(_)))
                                && d.values.iter().all(|v| !matches!(v, RefValue::Text(_)))
                        });
                        let r = if numeric {
                            num_ref(c, data)
                        } else {
                            str_ref(c, data)
                        };
                        sers.push_str(&format!("<c:cat>{r}</c:cat>"));
                    }
                    sers.push_str(&format!("<c:val>{}</c:val>", num_ref(&s.values, data)));
                    if matches!(p.kind, PlotKind::Line { .. }) {
                        sers.push_str("<c:smooth val=\"0\"/>");
                    }
                }
            }
            sers.push_str("</c:ser>");
        }
        let varied = u8::from(p.varied);
        plots.push_str(&match p.kind {
            PlotKind::Bar {
                horizontal: h,
                grouping,
                gap,
                overlap,
            } => {
                horizontal = h;
                let dir = if h { "bar" } else { "col" };
                let overlap = if grouping == "clustered" && overlap == 0 {
                    String::new()
                } else {
                    format!("<c:overlap val=\"{}\"/>", overlap.clamp(-100, 100))
                };
                format!(
                    "<c:barChart><c:barDir val=\"{dir}\"/><c:grouping val=\"{grouping}\"/><c:varyColors val=\"{varied}\"/>{sers}<c:gapWidth val=\"{}\"/>{overlap}{axes_ids}</c:barChart>",
                    gap.min(500)
                )
            }
            PlotKind::Line { grouping } => format!(
                "<c:lineChart><c:grouping val=\"{grouping}\"/><c:varyColors val=\"{varied}\"/>{sers}<c:marker val=\"1\"/>{axes_ids}</c:lineChart>"
            ),
            PlotKind::Area { grouping } => format!(
                "<c:areaChart><c:grouping val=\"{grouping}\"/><c:varyColors val=\"{varied}\"/>{sers}{axes_ids}</c:areaChart>"
            ),
            PlotKind::Pie { hole, first_angle } => {
                if hole > 0 {
                    format!(
                        "<c:doughnutChart><c:varyColors val=\"{varied}\"/>{sers}<c:firstSliceAng val=\"{first_angle}\"/><c:holeSize val=\"{}\"/></c:doughnutChart>",
                        hole.max(10)
                    )
                } else {
                    format!(
                        "<c:pieChart><c:varyColors val=\"{varied}\"/>{sers}<c:firstSliceAng val=\"{first_angle}\"/></c:pieChart>"
                    )
                }
            }
            PlotKind::Scatter => {
                format!(
                    "<c:scatterChart><c:scatterStyle val=\"lineMarker\"/><c:varyColors val=\"{varied}\"/>{sers}{axes_ids}</c:scatterChart>"
                )
            }
            PlotKind::Bubble => {
                format!(
                    "<c:bubbleChart><c:varyColors val=\"{varied}\"/>{sers}<c:bubbleScale val=\"100\"/><c:showNegBubbles val=\"0\"/>{axes_ids}</c:bubbleChart>"
                )
            }
            PlotKind::Radar { filled } => {
                let style = if filled { "filled" } else { "marker" };
                format!(
                    "<c:radarChart><c:radarStyle val=\"{style}\"/><c:varyColors val=\"{varied}\"/>{sers}{axes_ids}</c:radarChart>"
                )
            }
            PlotKind::Surface => {
                surface = true;
                format!(
                    "<c:surfaceChart><c:wireframe val=\"0\"/>{sers}{axes_ids}<c:axId val=\"500000003\"/></c:surfaceChart>"
                )
            }
            PlotKind::Stock => format!(
                "<c:stockChart>{sers}<c:hiLowLines/>{}{axes_ids}</c:stockChart>",
                if p.series.len() >= 4 {
                    "<c:upDownBars><c:gapWidth val=\"150\"/><c:upBars/><c:downBars/></c:upDownBars>"
                } else {
                    ""
                }
            ),
            PlotKind::OfPie { bar } => {
                let ty = if bar { "bar" } else { "pie" };
                format!(
                    "<c:ofPieChart><c:ofPieType val=\"{ty}\"/><c:varyColors val=\"{varied}\"/>{sers}<c:gapWidth val=\"100\"/><c:secondPieSize val=\"75\"/><c:serLines/></c:ofPieChart>"
                )
            }
        });
    }
    let title = |t: &Option<String>| {
        t.as_deref()
            .map(|t| format!("<c:title>{}</c:title>", rich(t)))
            .unwrap_or_default()
    };
    let grid = |on: bool| if on { "<c:majorGridlines/>" } else { "" };
    let tail_of = |fmt: &Option<String>| {
        let num = match fmt {
            Some(c) => format!("<c:numFmt formatCode=\"{}\" sourceLinked=\"0\"/>", esc(c)),
            None => "<c:numFmt formatCode=\"General\" sourceLinked=\"1\"/>".to_owned(),
        };
        format!(
            "{num}<c:majorTickMark val=\"out\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/>"
        )
    };
    let (cat_tail, val_tail) = (
        tail_of(&chart.extra.axis_fmts[0]),
        tail_of(&chart.extra.axis_fmts[1]),
    );
    let (cat_pos, val_pos) = if horizontal { ("l", "b") } else { ("b", "l") };
    let (cat_title, val_title) = (title(&chart.cat_title), title(&chart.val_title));
    let (cat_grid, val_grid) = (grid(chart.gridlines[0]), grid(chart.gridlines[1]));
    let (cat_scaling, val_scaling) = (
        scaling(&chart.scales[0], scatter),
        scaling(&chart.scales[1], true),
    );
    let unit = |s: &Scale| {
        s.major
            .map(|u| format!("<c:majorUnit val=\"{u}\"/>"))
            .unwrap_or_default()
    };
    let (cat_unit, val_unit) = (
        if scatter {
            unit(&chart.scales[0])
        } else {
            String::new()
        },
        unit(&chart.scales[1]),
    );
    let cat_axis = match chart.extra.date_axis {
        // A date axis: its bounds and time units.
        Some(d) => {
            let num = |name: &str, v: Option<f64>| {
                v.map(|v| format!("<c:{name} val=\"{v}\"/>"))
                    .unwrap_or_default()
            };
            let orient = if chart.scales[0].reverse {
                "maxMin"
            } else {
                "minMax"
            };
            let base = d
                .base
                .map(|u| format!("<c:baseTimeUnit val=\"{}\"/>", time_unit(u)))
                .unwrap_or_default();
            let unit = |name: &str, u: Option<(u16, u16)>| {
                u.map(|(n, du)| {
                    format!(
                        "<c:{name}Unit val=\"{n}\"/><c:{name}TimeUnit val=\"{}\"/>",
                        time_unit(du)
                    )
                })
                .unwrap_or_default()
            };
            format!(
                "<c:dateAx><c:axId val=\"500000001\"/><c:scaling><c:orientation val=\"{orient}\"/>{}{}</c:scaling><c:delete val=\"0\"/><c:axPos val=\"{cat_pos}\"/>{cat_grid}{cat_title}{cat_tail}<c:crossAx val=\"500000002\"/><c:crosses val=\"autoZero\"/><c:auto val=\"0\"/><c:lblOffset val=\"100\"/>{base}{}{}</c:dateAx>",
                num("max", d.max),
                num("min", d.min),
                unit("major", d.major),
                unit("minor", d.minor),
            )
        }
        None => format!(
            "<c:catAx><c:axId val=\"500000001\"/>{cat_scaling}<c:delete val=\"0\"/><c:axPos val=\"{cat_pos}\"/>{cat_grid}{cat_title}{cat_tail}<c:crossAx val=\"500000002\"/><c:crosses val=\"autoZero\"/><c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/></c:catAx>"
        ),
    };
    let axes = if pie {
        String::new()
    } else if scatter {
        format!(
            "<c:valAx><c:axId val=\"500000001\"/>{cat_scaling}<c:delete val=\"0\"/><c:axPos val=\"b\"/>{cat_grid}{cat_title}{cat_tail}<c:crossAx val=\"500000002\"/><c:crosses val=\"autoZero\"/><c:crossBetween val=\"midCat\"/>{cat_unit}</c:valAx>\
<c:valAx><c:axId val=\"500000002\"/>{val_scaling}<c:delete val=\"0\"/><c:axPos val=\"l\"/>{val_grid}{val_title}{val_tail}<c:crossAx val=\"500000001\"/><c:crosses val=\"autoZero\"/><c:crossBetween val=\"midCat\"/>{val_unit}</c:valAx>"
        )
    } else {
        format!(
            "{cat_axis}\
<c:valAx><c:axId val=\"500000002\"/>{val_scaling}<c:delete val=\"0\"/><c:axPos val=\"{val_pos}\"/>{val_grid}{val_title}{val_tail}<c:crossAx val=\"500000001\"/><c:crosses val=\"autoZero\"/><c:crossBetween val=\"between\"/>{val_unit}</c:valAx>{}",
            // A surface chart's series axis.
            if surface {
                "<c:serAx><c:axId val=\"500000003\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:majorTickMark val=\"out\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"500000002\"/><c:crosses val=\"autoZero\"/></c:serAx>"
            } else {
                ""
            }
        ) + &combo_axes(chart, side_scatter, second_cats, second_any, data)
    };
    let title = match &chart.title {
        Some(t) => format!(
            "<c:title>{}</c:title><c:autoTitleDeleted val=\"0\"/>",
            rich(t)
        ),
        None => "<c:autoTitleDeleted val=\"1\"/>".to_owned(),
    };
    let legend = chart
        .legend
        .map(|p| format!("<c:legend><c:legendPos val=\"{p}\"/><c:overlay val=\"0\"/></c:legend>"))
        .unwrap_or_default();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<c:roundedCorners val=\"0\"/><c:chart>{title}<c:plotArea><c:layout/>{plots}{axes}</c:plotArea>{legend}<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart></c:chartSpace>"
    )
}

/// The extra axes of a combination chart (see [`chart_xml`]).
fn combo_axes(
    chart: &Chart,
    side_scatter: bool,
    second_cats: bool,
    second_any: bool,
    data: &dyn Fn(&str) -> Option<RefData>,
) -> String {
    let marks = "<c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"out\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/>";
    let mut out = String::new();
    if side_scatter {
        // Category k (1-based) at x = k, between ticks.
        let n = chart
            .plots
            .iter()
            .filter(|p| !matches!(p.kind, PlotKind::Scatter | PlotKind::Bubble))
            .flat_map(|p| p.series.iter())
            .filter_map(|s| data(&s.values).map(|d| d.values.len()))
            .max()
            .unwrap_or(1)
            .max(1);
        let y = if second_any && !second_cats { 4 } else { 2 };
        out.push_str(&format!(
            "<c:valAx><c:axId val=\"500000003\"/><c:scaling><c:orientation val=\"minMax\"/><c:max val=\"{}\"/><c:min val=\"0.5\"/></c:scaling><c:delete val=\"1\"/><c:axPos val=\"b\"/>{marks}<c:crossAx val=\"50000000{y}\"/><c:crosses val=\"autoZero\"/><c:crossBetween val=\"midCat\"/></c:valAx>",
            n as f64 + 0.5
        ));
    }
    if second_cats {
        out.push_str(&format!(
            "<c:catAx><c:axId val=\"500000005\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"1\"/><c:axPos val=\"b\"/>{marks}<c:crossAx val=\"500000004\"/><c:crosses val=\"autoZero\"/><c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/></c:catAx>"
        ));
    }
    if second_any {
        let x = if second_cats { 5 } else { 3 };
        out.push_str(&format!(
            "<c:valAx><c:axId val=\"500000004\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"r\"/>{marks}<c:crossAx val=\"50000000{x}\"/><c:crosses val=\"max\"/><c:crossBetween val=\"between\"/></c:valAx>"
        ));
    }
    out
}

/// `c:scaling` of an axis (bounds and log scale for value axes).
fn scaling(s: &Scale, value: bool) -> String {
    let orient = if s.reverse { "maxMin" } else { "minMax" };
    if !value {
        return format!("<c:scaling><c:orientation val=\"{orient}\"/></c:scaling>");
    }
    let num = |name: &str, v: Option<f64>| {
        v.map(|v| format!("<c:{name} val=\"{v}\"/>"))
            .unwrap_or_default()
    };
    format!(
        "<c:scaling>{}<c:orientation val=\"{orient}\"/>{}{}</c:scaling>",
        if s.log { "<c:logBase val=\"10\"/>" } else { "" },
        num("max", s.max),
        num("min", s.min)
    )
}

/// A series' `c:dLbls` (positions the plot type doesn't have left out).
fn dlbls(l: &Labels, kind: PlotKind, fmt: Option<&str>) -> String {
    let (tag, stacked, pie) = match kind {
        PlotKind::Bar { grouping, .. } => ("barChart", grouping != "clustered", false),
        PlotKind::Line { grouping } => ("lineChart", grouping != "standard", false),
        PlotKind::Area { .. } => ("areaChart", false, false),
        PlotKind::Pie { hole, .. } => (
            if hole > 0 {
                "doughnutChart"
            } else {
                "pieChart"
            },
            false,
            true,
        ),
        PlotKind::Scatter => ("scatterChart", false, false),
        PlotKind::Bubble => ("bubbleChart", false, false),
        PlotKind::Radar { .. } => ("radarChart", false, false),
        PlotKind::Surface => ("surfaceChart", false, false),
        PlotKind::OfPie { .. } => ("ofPieChart", false, true),
        PlotKind::Stock => ("stockChart", false, false),
    };
    let ok = crate::chart_options::LabelPos::for_group(tag, stacked);
    let pos = l
        .pos
        .and_then(crate::chart_options::LabelPos::from_code)
        .filter(|p| ok.contains(p))
        .map(|p| format!("<c:dLblPos val=\"{}\"/>", p.code()))
        .unwrap_or_default();
    let f = |v: bool| u8::from(v);
    let num = fmt
        .map(|c| format!("<c:numFmt formatCode=\"{}\" sourceLinked=\"0\"/>", esc(c)))
        .unwrap_or_default();
    format!(
        "<c:dLbls>{num}{pos}<c:showLegendKey val=\"0\"/><c:showVal val=\"{}\"/><c:showCatName val=\"{}\"/><c:showSerName val=\"{}\"/><c:showPercent val=\"{}\"/><c:showBubbleSize val=\"0\"/></c:dLbls>",
        f(l.value),
        f(l.category),
        f(l.series),
        f(l.percent && pie)
    )
}

/// A chart sheet of the file.
pub(crate) struct ChartSheet {
    pub name: String,
    pub hidden: bool,
    pub chart: Chart,
}

/// Everything drawn in an `.xls`, by sheet name.
#[derive(Default)]
pub(crate) struct XlsDrawings {
    /// Worksheets with objects.
    pub sheets: Vec<(String, Vec<Object>)>,
    pub chart_sheets: Vec<ChartSheet>,
    /// Every sheet's name in tab order, and whether it's a chart sheet.
    pub order: Vec<(String, bool)>,
    /// The BLIP store.
    pub blips: Vec<Option<Blip>>,
}

impl XlsDrawings {
    pub(crate) fn is_empty(&self) -> bool {
        self.sheets.is_empty() && self.chart_sheets.is_empty()
    }

    /// Moves date axes' bounds by `days` (a 1904 workbook's dates read
    /// into the 1900 system, as its cells are).
    pub(crate) fn shift_dates(&mut self, days: f64) {
        let charts = self
            .sheets
            .iter_mut()
            .flat_map(|(_, o)| o.iter_mut())
            .filter_map(|o| match &mut o.kind {
                ObjectKind::Chart(c) => Some(c.as_mut()),
                _ => None,
            })
            .chain(self.chart_sheets.iter_mut().map(|c| &mut c.chart));
        for c in charts {
            if let Some(d) = &mut c.extra.date_axis {
                d.min = d.min.map(|v| v + days);
                d.max = d.max.map(|v| v + days);
            }
        }
    }
}

const NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_PKG: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub(crate) const XDR: &str = "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"";

pub(crate) fn rels(list: &[(String, &str, String)]) -> String {
    let mut x = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{NS_PKG}\">"
    );
    for (id, kind, target) in list {
        x.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"{REL}/{kind}\" Target=\"{}\"/>",
            esc(target)
        ));
    }
    x + "</Relationships>"
}

/// A drawing part and what it links to, for `objects`.
struct DrawingPart {
    xml: String,
    rels: Vec<(String, &'static str, String)>,
}

/// How an object is written: its name, description, whether it's hidden,
/// its number (for a default name) and, inside a group, its `[x, y, w, h]`.
struct Element<'a> {
    name: Option<&'a str>,
    descr: Option<&'a str>,
    hidden: bool,
    number: usize,
    rect: Option<[i64; 4]>,
}

/// The package parts being written.
#[derive(Default)]
struct Parts {
    files: Vec<(String, Vec<u8>)>,
    overrides: Vec<(String, &'static str)>,
    charts: usize,
    /// Media part by BLIP index (each picture written once).
    media: HashMap<usize, String>,
}

impl Parts {
    fn chart(&mut self, chart: &Chart, data: &dyn Fn(&str) -> Option<RefData>) -> String {
        self.charts += 1;
        let part = format!("xl/charts/chart{}.xml", self.charts);
        self.files
            .push((part.clone(), chart_xml(chart, data).into_bytes()));
        self.overrides.push((
            part.clone(),
            "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
        ));
        part
    }

    fn drawing(
        &mut self,
        objects: &[Object],
        blips: &[Option<Blip>],
        data: &dyn Fn(&str) -> Option<RefData>,
    ) -> DrawingPart {
        let mut xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr {XDR}>"
        );
        let mut rels = Vec::new();
        // cNvPr ids, unique across the drawing (groups' members too).
        let mut next_id = 2;
        for (i, o) in objects.iter().enumerate() {
            let edit_as = match o.anchor {
                Anchor::TwoCell {
                    edit_as: EditAs::OneCell,
                    ..
                } => " editAs=\"oneCell\"",
                Anchor::TwoCell {
                    edit_as: EditAs::Absolute,
                    ..
                } => " editAs=\"absolute\"",
                _ => "",
            };
            let el = Element {
                name: o.name.as_deref(),
                descr: o.descr.as_deref(),
                hidden: o.hidden,
                number: i + 1,
                rect: None,
            };
            let Some(body) = self.element(&o.kind, &el, &mut next_id, &mut rels, blips, data)
            else {
                continue;
            };
            xml.push_str(&format!(
                "<xdr:twoCellAnchor{edit_as}>{}{body}<xdr:clientData/></xdr:twoCellAnchor>",
                o.anchor.position_xml("xdr:")
            ));
        }
        xml.push_str("</xdr:wsDr>");
        DrawingPart { xml, rels }
    }

    /// The element of one object (`xdr:pic`, `xdr:graphicFrame`, `xdr:sp`,
    /// `xdr:grpSp`…); `None` for a picture that isn't there.
    fn element(
        &mut self,
        kind: &ObjectKind,
        el: &Element<'_>,
        next_id: &mut usize,
        rels: &mut Vec<(String, &'static str, String)>,
        blips: &[Option<Blip>],
        data: &dyn Fn(&str) -> Option<RefData>,
    ) -> Option<String> {
        let id = *next_id;
        *next_id += 1;
        let i = el.number;
        let hidden = if el.hidden { " hidden=\"1\"" } else { "" };
        let descr = el
            .descr
            .map(|d| format!(" descr=\"{}\"", esc(d)))
            .unwrap_or_default();
        let xfrm = |r: Option<[i64; 4]>| {
            let [x, y, w, h] = r.unwrap_or_default();
            format!(
                "<a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>",
                w.max(0),
                h.max(0)
            )
        };
        let turned_xfrm = |r: Option<[i64; 4]>, turn: &crate::drawing::Turn| {
            xfrm(r).replacen(
                "<a:xfrm>",
                &format!("<a:xfrm{}>", turn.xfrm_attributes()),
                1,
            )
        };
        Some(match kind {
            ObjectKind::Picture { blip, crop, turn } => {
                let Some(Some(Blip::Image { ext, data: bytes })) = blips.get(*blip) else {
                    return None;
                };
                let rid = format!("rId{}", rels.len() + 1);
                let n = self.media.len() + 1;
                let media = self
                    .media
                    .entry(*blip)
                    .or_insert_with(|| format!("xl/media/image{n}.{ext}"))
                    .clone();
                if !self.files.iter().any(|(p, _)| *p == media) {
                    self.files.push((media.clone(), bytes.clone()));
                }
                rels.push((
                    rid.clone(),
                    "image",
                    format!("../media/{}", media.rsplit('/').next().unwrap_or_default()),
                ));
                let name = el
                    .name
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Picture {i}"));
                let src = if crop.iter().any(|c| *c != 0.0) {
                    let v = |f: f32| (f64::from(f) * 100_000.0).round() as i64;
                    format!(
                        "<a:srcRect l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\"/>",
                        v(crop[0]),
                        v(crop[1]),
                        v(crop[2]),
                        v(crop[3])
                    )
                } else {
                    String::new()
                };
                format!(
                    "<xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"{id}\" name=\"{}\"{descr}{hidden}/><xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip xmlns:r=\"{NS_R}\" r:embed=\"{rid}\"/>{src}<a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>",
                    esc(&name),
                    turned_xfrm(el.rect, turn)
                )
            }
            ObjectKind::Chart(chart) => {
                let rid = format!("rId{}", rels.len() + 1);
                let part = self.chart(chart, data);
                rels.push((
                    rid.clone(),
                    "chart",
                    format!("../charts/{}", part.rsplit('/').next().unwrap_or_default()),
                ));
                let name = el
                    .name
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Chart {i}"));
                let f = frame(id, &name, &descr, hidden, &rid);
                // Inside a group its place is its own (a sheet's is the anchor's).
                match el.rect {
                    Some(_) => f.replacen(
                        "<xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>",
                        &xfrm(el.rect)
                            .replacen("<a:xfrm>", "<xdr:xfrm>", 1)
                            .replacen("</a:xfrm>", "</xdr:xfrm>", 1),
                        1,
                    ),
                    None => f,
                }
            }
            ObjectKind::Shape(shape) => {
                let name = el
                    .name
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Shape {i}"));
                match el.rect {
                    Some(r) => shape
                        .as_ref()
                        .clone()
                        .placed(r)
                        .xml(id, &name, &descr, hidden),
                    None => shape.xml(id, &name, &descr, hidden),
                }
            }
            ObjectKind::Group { ch, members, turn } => {
                let name = el
                    .name
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Group {i}"));
                let [cx, cy, cw, chh] = *ch;
                // A sheet's group is placed by its anchor: its own box is
                // its child space.
                let [x, y, w, h] = el.rect.unwrap_or(*ch);
                let mut out = format!(
                    "<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"{id}\" name=\"{}\"{descr}{hidden}/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm{}><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{}\" cy=\"{}\"/><a:chOff x=\"{cx}\" y=\"{cy}\"/><a:chExt cx=\"{}\" cy=\"{}\"/></a:xfrm></xdr:grpSpPr>",
                    esc(&name),
                    turn.xfrm_attributes(),
                    w.max(0),
                    h.max(0),
                    cw.max(0),
                    chh.max(0)
                );
                for (n, m) in members.iter().enumerate() {
                    let inner = Element {
                        name: m.name.as_deref(),
                        descr: m.descr.as_deref(),
                        hidden: m.hidden,
                        number: n + 1,
                        rect: Some(m.rect),
                    };
                    if let Some(x) = self.element(&m.kind, &inner, next_id, rels, blips, data) {
                        out.push_str(&x);
                    }
                }
                out.push_str("</xdr:grpSp>");
                out
            }
        })
    }

    /// Adds `d` as drawing number `n`; returns its part name.
    fn add_drawing(&mut self, n: usize, d: DrawingPart) -> String {
        let part = format!("xl/drawings/drawing{n}.xml");
        self.files.push((part.clone(), d.xml.into_bytes()));
        if !d.rels.is_empty() {
            self.files.push((
                format!("xl/drawings/_rels/drawing{n}.xml.rels"),
                rels(&d.rels).into_bytes(),
            ));
        }
        self.overrides.push((
            part.clone(),
            "application/vnd.openxmlformats-officedocument.drawing+xml",
        ));
        part
    }
}

pub(crate) fn frame(id: usize, name: &str, descr: &str, hidden: &str, rid: &str) -> String {
    format!(
        "<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"{}\"{descr}{hidden}/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"{NS_R}\" r:id=\"{rid}\"/></a:graphicData></a:graphic></xdr:graphicFrame>",
        esc(name)
    )
}

/// The size of a chart sheet's chart (Excel's for a letter page), EMU.
pub(crate) const CHART_SHEET_SIZE: (i64, i64) = (8_670_925, 6_292_850);

/// The `.xlsx` package of `d`: a workbook listing every worksheet (by the
/// `sheetId` `sheet_id` gives its name; sheets it doesn't know are left
/// out) and chart sheet in tab order, each worksheet with its drawing.
/// `data` reads the cells of chart references for their caches.
pub(crate) fn package(
    d: &XlsDrawings,
    sheet_id: &dyn Fn(&str) -> Option<u32>,
    data: &dyn Fn(&str) -> Option<RefData>,
) -> Vec<u8> {
    let mut p = Parts::default();
    let mut sheets_xml = String::new();
    let mut wb_rels: Vec<(String, &str, String)> = Vec::new();
    let mut drawings = 0;
    let mut next_id = d
        .order
        .iter()
        .filter_map(|(n, chart)| (!chart).then(|| sheet_id(n)).flatten())
        .max()
        .unwrap_or(0)
        + 1;
    let (mut worksheets, mut chartsheets) = (0, 0);
    let mut chart_sheets = d.chart_sheets.iter();
    for (name, is_chart) in &d.order {
        let rid = format!("rId{}", wb_rels.len() + 1);
        let (id, part, state) = if *is_chart {
            let Some(cs) = chart_sheets.find(|c| c.name == *name) else {
                continue;
            };
            chartsheets += 1;
            drawings += 1;
            let (cx, cy) = CHART_SHEET_SIZE;
            let chart = p.chart(&cs.chart, data);
            let dxml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr {XDR}><xdr:absoluteAnchor><xdr:pos x=\"0\" y=\"0\"/><xdr:ext cx=\"{cx}\" cy=\"{cy}\"/>{}<xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>",
                frame(2, "Chart 1", "", "", "rId1")
            );
            let dpart = p.add_drawing(
                drawings,
                DrawingPart {
                    xml: dxml,
                    rels: vec![(
                        "rId1".into(),
                        "chart",
                        format!("../charts/{}", chart.rsplit('/').next().unwrap_or_default()),
                    )],
                },
            );
            let part = format!("xl/chartsheets/sheet{chartsheets}.xml");
            p.files.push((
                part.clone(),
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<chartsheet xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_R}\"><sheetPr/><sheetViews><sheetView workbookViewId=\"0\"/></sheetViews><pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/><drawing r:id=\"rId1\"/></chartsheet>"
                )
                .into_bytes(),
            ));
            p.files.push((
                format!("xl/chartsheets/_rels/sheet{chartsheets}.xml.rels"),
                rels(&[(
                    "rId1".into(),
                    "drawing",
                    format!(
                        "../drawings/{}",
                        dpart.rsplit('/').next().unwrap_or_default()
                    ),
                )])
                .into_bytes(),
            ));
            p.overrides.push((
                part.clone(),
                "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml",
            ));
            wb_rels.push((
                rid.clone(),
                "chartsheet",
                format!("chartsheets/sheet{chartsheets}.xml"),
            ));
            let id = next_id;
            next_id += 1;
            (id, part, if cs.hidden { " state=\"hidden\"" } else { "" })
        } else {
            let Some(id) = sheet_id(name) else {
                continue;
            };
            worksheets += 1;
            let part = format!("xl/worksheets/sheet{worksheets}.xml");
            let objects = d
                .sheets
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, o)| o.as_slice())
                .unwrap_or_default();
            let mut body = String::from("<sheetData/>");
            if !objects.is_empty() {
                drawings += 1;
                let dp = p.drawing(objects, &d.blips, data);
                let dpart = p.add_drawing(drawings, dp);
                body.push_str("<drawing r:id=\"rId1\"/>");
                p.files.push((
                    format!("xl/worksheets/_rels/sheet{worksheets}.xml.rels"),
                    rels(&[(
                        "rId1".into(),
                        "drawing",
                        format!(
                            "../drawings/{}",
                            dpart.rsplit('/').next().unwrap_or_default()
                        ),
                    )])
                    .into_bytes(),
                ));
            }
            p.files.push((
                part.clone(),
                format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_R}\">{body}</worksheet>"
                )
                .into_bytes(),
            ));
            p.overrides.push((
                part.clone(),
                "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml",
            ));
            wb_rels.push((
                rid.clone(),
                "worksheet",
                format!("worksheets/sheet{worksheets}.xml"),
            ));
            (id, part, "")
        };
        let _ = part;
        sheets_xml.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{id}\"{state} r:id=\"{rid}\"/>",
            esc(name)
        ));
    }
    p.files.push((
        "xl/workbook.xml".into(),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_R}\"><sheets>{sheets_xml}</sheets></workbook>"
        )
        .into_bytes(),
    ));
    p.files.push((
        "xl/_rels/workbook.xml.rels".into(),
        rels(&wb_rels).into_bytes(),
    ));
    p.files.push((
        "_rels/.rels".into(),
        rels(&[("rId1".into(), "officeDocument", "xl/workbook.xml".into())]).into_bytes(),
    ));
    let mut types = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Default Extension=\"emf\" ContentType=\"image/x-emf\"/><Default Extension=\"wmf\" ContentType=\"image/x-wmf\"/><Default Extension=\"pict\" ContentType=\"image/pict\"/><Default Extension=\"bmp\" ContentType=\"image/bmp\"/><Default Extension=\"gif\" ContentType=\"image/gif\"/><Default Extension=\"svg\" ContentType=\"image/svg+xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>",
    );
    for (part, kind) in &p.overrides {
        types.push_str(&format!(
            "<Override PartName=\"/{part}\" ContentType=\"{kind}\"/>"
        ));
    }
    types.push_str("</Types>");
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    let mut ok = zip.start_file("[Content_Types].xml", opts).is_ok()
        && zip.write_all(types.as_bytes()).is_ok();
    for (name, bytes) in &p.files {
        ok &= zip.start_file(name.as_str(), opts).is_ok() && zip.write_all(bytes).is_ok();
    }
    match zip.finish() {
        Ok(c) if ok => c.into_inner(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_pixels() {
        assert_eq!(width_px(DEFAULT_WIDTH), 64.0);
        assert_eq!(width_px(0.0), 0.0);
    }

    #[test]
    fn relative_flags_cleared() {
        // PtgArea3d Data!B2:B5 with relative rows and columns.
        let rgce = [0x3B, 0, 0, 1, 0, 4, 0, 0x01, 0xC0, 0x01, 0xC0];
        let sheets = ["Data".to_owned()];
        let xti = [Some((0, 0))];
        let ctx = Context {
            base: (0, 0),
            sheets: &sheets,
            xti: &xti,
            own_book: &[],
            names: &[],
            formats: &[],
        };
        assert_eq!(
            decompile(&absolute(&rgce), &ctx).as_deref(),
            Some("Data!$B$2:$B$5")
        );
        let mut f = vec![11, 0];
        f.extend(rgce);
        assert_eq!(chart_ref(&f, &ctx).as_deref(), Some("Data!$B$2:$B$5"));
    }

    /// A bubble chart with its sizes, and a point with its own fill.
    #[test]
    fn bubbles_and_point_colours() {
        let sheets = ["Data".to_owned()];
        let xti = [Some((0, 0))];
        let ctx = Context {
            base: (0, 0),
            sheets: &sheets,
            xti: &xti,
            own_book: &[],
            names: &[],
            formats: &[],
        };
        let u16s = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let ai = |id: u8, col: u8| {
            let mut a = vec![id, 2, 0, 0, 0, 0, 11, 0];
            a.extend([0x3B, 0, 0, 1, 0, 4, 0, col, 0xC0, col, 0xC0]);
            a
        };
        // AREAFORMAT: fore 0xC00000, back, solid (fls 1), not automatic.
        let mut area = vec![0xC0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0];
        area.extend(u16s(&[1, 0, 0, 0]));
        let mut cf = vec![0u8; 16];
        cf.extend(u16s(&[0, 0]));
        let recs: Vec<(u16, Vec<u8>)> = vec![
            (0x1002, vec![0; 16]),
            (BEGIN, vec![]),
            (SERIES, vec![0; 12]),
            (BEGIN, vec![]),
            (0x1051, ai(1, 1)),
            (0x1051, ai(2, 0)),
            (0x1051, ai(3, 2)),
            (DATAFORMAT, u16s(&[2, 0, 0, 0])),
            (BEGIN, vec![]),
            (0x100A, area),
            (END, vec![]),
            (END, vec![]),
            (CHARTFORMAT, cf),
            (BEGIN, vec![]),
            (0x101B, u16s(&[100, 1, 1])),
            (END, vec![]),
            (END, vec![]),
        ];
        let chart = parse_chart(&recs, &ctx).unwrap();
        assert_eq!(chart.plots[0].kind, PlotKind::Bubble);
        let s = &chart.plots[0].series[0];
        assert_eq!(s.bubbles.as_deref(), Some("Data!$C$2:$C$5"));
        assert_eq!(s.points, [(2, 0xC00000)]);
        let xml = chart_xml(&chart, &|_| None);
        assert!(xml.contains("<c:bubbleChart>"), "{xml}");
        assert!(xml.contains("<c:bubbleSize>"), "{xml}");
        assert!(xml.contains("<c:dPt><c:idx val=\"2\"/><c:bubble3D val=\"0\"/><c:spPr><a:solidFill><a:srgbClr val=\"C00000\"/>"), "{xml}");
    }

    #[test]
    fn chart_labels_and_scaling() {
        let sheets = ["Data".to_owned()];
        let xti = [Some((0, 0))];
        let ctx = Context {
            base: (0, 0),
            sheets: &sheets,
            xti: &xti,
            own_book: &[],
            names: &[],
            formats: &[],
        };
        let u16s = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let mut ai = vec![1u8, 2, 0, 0, 0, 0, 11, 0];
        ai.extend([0x3B, 0, 0, 1, 0, 4, 0, 0x01, 0xC0, 0x01, 0xC0]);
        let mut text = vec![0u8; 28];
        text.extend(u16s(&[1, 0])); // dlp 1: outside end
        let mut range = Vec::new();
        // Log axis from 10^1 to 10^3, reversed; major and minor automatic.
        for v in [1.0f64, 3.0, 0.0, 0.0, 0.0] {
            range.extend(v.to_le_bytes());
        }
        range.extend(u16s(&[0x04 | 0x08 | 0x10 | 0x20 | 0x40]));
        let mut cf = vec![0u8; 16];
        cf.extend(u16s(&[0, 0]));
        let recs: Vec<(u16, Vec<u8>)> = vec![
            (0x1002, vec![0; 16]),
            (BEGIN, vec![]),
            (SERIES, vec![0; 12]),
            (BEGIN, vec![]),
            (0x1051, ai),
            (DATAFORMAT, u16s(&[0xFFFF, 0, 0, 0])),
            (BEGIN, vec![]),
            (0x100C, u16s(&[0x01 | 0x10])),
            (END, vec![]),
            (END, vec![]),
            (TEXT, text),
            (BEGIN, vec![]),
            (0x1027, u16s(&[4, 0, 0xFFFF])),
            (END, vec![]),
            (AXIS, u16s(&[1])),
            (BEGIN, vec![]),
            (0x101F, range),
            (END, vec![]),
            (AXIS, u16s(&[0])),
            (BEGIN, vec![]),
            (0x1020, u16s(&[1, 1, 1, 0x05])),
            (END, vec![]),
            (CHARTFORMAT, cf),
            (BEGIN, vec![]),
            (0x1017, u16s(&[0, 150, 0])),
            (END, vec![]),
            (END, vec![]),
        ];
        let chart = parse_chart(&recs, &ctx).unwrap();
        let l = chart.plots[0].series[0].labels.unwrap();
        assert!(l.value && l.category && !l.series && !l.percent);
        assert_eq!(l.pos, Some("outEnd"));
        assert_eq!(chart.scales[1].min, Some(10.0));
        assert_eq!(chart.scales[1].max, Some(1000.0));
        assert!(chart.scales[1].log && chart.scales[1].reverse);
        assert!(chart.scales[0].reverse);
        let xml = chart_xml(&chart, &|_| None);
        for want in [
            "<c:dLbls><c:dLblPos val=\"outEnd\"/><c:showLegendKey val=\"0\"/><c:showVal val=\"1\"/><c:showCatName val=\"1\"/>",
            "<c:scaling><c:logBase val=\"10\"/><c:orientation val=\"maxMin\"/><c:max val=\"1000\"/><c:min val=\"10\"/></c:scaling>",
            "<c:catAx><c:axId val=\"500000001\"/><c:scaling><c:orientation val=\"maxMin\"/></c:scaling>",
        ] {
            assert!(xml.contains(want), "{want} in {xml}");
        }
        // The panel reads them back.
        let style = crate::chart_style::read(&xml).unwrap();
        assert!(style.labels[0].value);
        assert_eq!(style.axes[1].0.log_base, Some(10.0));
    }

    #[test]
    fn turned_anchors_follow_drawingml() {
        use crate::drawing::SheetGeometry as _;
        let g = Geometry::default();
        // Rows are 20 px, columns 64 px.
        assert_eq!((g.col_left(3), g.row_top(5)), (192.0, 100.0));
        assert_eq!((g.col_at(191.0), g.row_at(100.0)), (2, 5));
        let tall = [64.0, 100.0, 80.0, 160.0];
        let anchor = Anchor::TwoCell {
            from: Marker::default(),
            to: Marker::default(),
            edit_as: EditAs::OneCell,
        }
        .with_rect(tall, &g);
        let rect = |rot_deg: i32, carried_deg: i32| {
            let file_swaps = crate::drawing::officeart_swaps_box(rot_deg * 60_000);
            drawingml_anchor(anchor, file_swaps, carried_deg * 60_000, &g).rect(&g)
        };
        let close = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.5);
        let wide = [24.0, 140.0, 160.0, 80.0];
        // Both rules swap (90°, 270°) or neither does (30°): as read.
        for deg in [90, 270, 30, 0] {
            assert!(close(rect(deg, deg), tall), "{deg}°: {:?}", rect(deg, deg));
        }
        // OfficeArt swaps exactly 45° and 225°, DrawingML doesn't.
        for deg in [45, 225] {
            assert!(close(rect(deg, deg), wide), "{deg}°: {:?}", rect(deg, deg));
        }
        // A chart turned 90° in the file is written upright.
        assert!(close(rect(90, 0), wide), "{:?}", rect(90, 0));
        // 135° and 315°: neither rule swaps.
        assert!(close(rect(135, 135), tall));
        // LibreOffice's own box of a shape turned 90° becomes the turned
        // box; at 30° it stays.
        let lo = |deg: i32| drawingml_anchor(anchor, false, deg * 60_000, &g).rect(&g);
        assert!(close(lo(90), wide), "{:?}", lo(90));
        assert!(close(lo(30), tall), "{:?}", lo(30));
    }

    /// An OfficeArt record: version and instance, type, body.
    fn record(ver: u16, inst: u16, typ: u16, body: &[u8]) -> Vec<u8> {
        let mut out = (ver | inst << 4).to_le_bytes().to_vec();
        out.extend(typ.to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    fn container(typ: u16, parts: &[Vec<u8>]) -> Vec<u8> {
        record(0xF, 0, typ, &parts.concat())
    }

    /// A sheet's drawing with one group turned 90° (OfficeArt: its anchor
    /// is its box turned, 2 columns × 8 rows from B2) holding a rectangle
    /// that fills it.
    fn turned_group_drawing() -> Vec<u8> {
        let fsp = |typ: u16, flags: u32| {
            record(
                2,
                typ,
                0xF00A,
                &[1024u32.to_le_bytes(), flags.to_le_bytes()].concat(),
            )
        };
        let rect4 = |r: [i32; 4]| r.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        // rotation (0x0004) = 90° in 16.16 fixed point.
        let rot = record(
            3,
            1,
            0xF00B,
            &[&4u16.to_le_bytes()[..], &(90u32 << 16).to_le_bytes()].concat(),
        );
        // Columns 1..3, rows 1..9, no offsets (flags 2: move, don't size).
        let anchor: Vec<u8> = [2u16, 1, 0, 1, 0, 3, 0, 9, 0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let patriarch = container(
            0xF004,
            &[record(1, 0, 0xF009, &rect4([0, 0, 0, 0])), fsp(0, 0x5)],
        );
        let group = container(
            0xF004,
            &[
                record(1, 0, 0xF009, &rect4([0, 0, 1000, 500])),
                fsp(0, 0x201),
                rot,
                record(0, 0, 0xF010, &anchor),
                record(0, 0, 0xF011, &[]),
            ],
        );
        let member = container(
            0xF004,
            &[
                fsp(1, 0x202),
                record(0, 0, 0xF00F, &rect4([0, 0, 1000, 500])),
                record(0, 0, 0xF011, &[]),
            ],
        );
        let groups = container(0xF003, &[group, member]);
        container(0xF002, &[container(0xF003, &[patriarch, groups])])
    }

    #[test]
    fn turned_groups_keep_their_turn() {
        let sheets = ["Sheet1".to_owned()];
        let ctx = Context {
            base: (0, 0),
            sheets: &sheets,
            xti: &[],
            own_book: &[],
            names: &[],
            formats: &[],
        };
        let g = Geometry::default();
        let objs = || {
            vec![
                RawObj {
                    ot: Some(0x00),
                    chart: None,
                    text: None,
                },
                RawObj {
                    ot: Some(0x02),
                    chart: None,
                    text: None,
                },
            ]
        };
        let drawing = turned_group_drawing();
        let mut skipped = Skipped::default();
        let objects = sheet_objects(&drawing, objs(), &g, &[], &ctx, false, &mut skipped);
        assert_eq!(objects.len(), 1);
        let ObjectKind::Group { turn, members, .. } = &objects[0].kind else {
            panic!("a group")
        };
        assert_eq!(turn.rot, 5_400_000);
        assert_eq!(members.len(), 1);
        // Excel's turned box is DrawingML's too: the anchor stays 128 × 160.
        let r = objects[0].anchor.rect(&g);
        assert!(
            (r[2] - 128.0).abs() < 0.5 && (r[3] - 160.0).abs() < 0.5,
            "{r:?}"
        );
        // Written with its turn on the group's own transform.
        let part = Parts::default().drawing(&objects, &[], &|_: &str| None);
        assert!(
            part.xml.contains("<xdr:grpSpPr><a:xfrm rot=\"5400000\">"),
            "{}",
            part.xml
        );
        // The same records from LibreOffice (own boxes): the anchor is
        // turned into DrawingML's.
        let objects = sheet_objects(&drawing, objs(), &g, &[], &ctx, true, &mut skipped);
        let r = objects[0].anchor.rect(&g);
        assert!(
            (r[2] - 160.0).abs() < 0.5 && (r[3] - 128.0).abs() < 0.5,
            "{r:?}"
        );
    }

    #[test]
    fn officeart_turns() {
        use crate::drawing::Turn;
        // 16.16 fixed point, clockwise; negative turns wrap.
        let t = Turn::from_officeart(Some(90 << 16), true, false);
        assert_eq!((t.rot, t.flip_h, t.flip_v), (5_400_000, true, false));
        assert_eq!(
            Turn::from_officeart(Some((-90i32 << 16) as u32), false, true).rot,
            16_200_000
        );
        assert!(Turn::from_officeart(None, false, false).is_none());
    }

    #[test]
    fn anchor_offsets() {
        let g = Geometry::default();
        // From B2 a quarter in, to D5 half way.
        let a = g.anchor(&[2, 1, 256, 1, 64, 3, 512, 4, 128]);
        let Anchor::TwoCell { from, to, edit_as } = a else {
            panic!("{a:?}")
        };
        assert_eq!(edit_as, EditAs::OneCell);
        assert_eq!((from.col, from.row), (1, 1));
        assert_eq!(from.col_off, (16.0 * EMU_PER_PX) as i64);
        assert_eq!(from.row_off, (5.0 * EMU_PER_PX) as i64);
        assert_eq!(to.col_off, (32.0 * EMU_PER_PX) as i64);
    }
}
