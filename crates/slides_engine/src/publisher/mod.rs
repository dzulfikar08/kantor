// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// The file format knowledge here (block, chunk and property ids and their
// layout) is ported from libmspub (https://github.com/LibreOffice/libmspub),
// Copyright the libmspub contributors, MPL-2.0.

//! Microsoft Publisher (`.pub`, 2002 and later) import, read-only.
//!
//! As with [`crate::ppt`], the binary file is written out as an equivalent
//! `.pptx` package: one slide per page, the page's size, and a layout per
//! master page. What Publisher keeps apart is joined here: the pages and
//! shape numbers ([`contents`]), the text ([`quill`]) and the drawings
//! ([`escher`]).
//!
//! A story can run through several linked text boxes, in columns and around
//! pictures. Slides have no such thing, so the text is laid out while
//! importing and each box (or part of one) gets the text that fits it
//! ([`flow`]); that needs the app's text measure
//! ([`crate::smartart_fit::set_text_measure`]), else sizes are estimated.
//!
//! Not read: form controls, embedded fonts, and files of
//! Publisher 2000 and older (whose format is another one).

mod border;
mod contents;
mod escher;
mod flow;
mod quill;

use std::collections::HashMap;
use std::io::{Cursor, Write as _};

use anyhow::{Context as _, anyhow, bail};

use crate::model::Align;
use crate::ppt::draw::{self, Props};
use crate::ppt::{CLR_MAP, CT, DECL, GRP, Imported, NS, REL, esc, is_compound_file, rels_xml};
use crate::render::LineSpacing;
use contents::Contents;
use escher::{Part, Rect, Shape};
use flow::{Bullet, Par, Run};
use quill::{List, Quill, Spacing, TextPara};

pub const EXTENSIONS: [&str; 1] = ["pub"];

/// Whether `path` names a Publisher file (by extension).
pub fn is_publisher_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

type Cfb<'a> = cfb::CompoundFile<Cursor<&'a [u8]>>;

/// Whether `bytes` are a Publisher file (by its streams).
pub fn is_publisher(bytes: &[u8]) -> bool {
    is_compound_file(bytes)
        && Cfb::open(Cursor::new(bytes))
            .is_ok_and(|cf| cf.is_stream("Contents") && cf.exists("Quill"))
}

fn damaged() -> anyhow::Error {
    anyhow!("it is damaged or not a Publisher document")
}

/// Convert a `.pub` file's bytes into a `.pptx` package.
pub fn convert(bytes: &[u8]) -> anyhow::Result<Imported> {
    if !is_compound_file(bytes) {
        bail!("it is not a Publisher document");
    }
    let mut cf = Cfb::open(Cursor::new(bytes)).map_err(|_| damaged())?;
    let mut stream = |name: &str| crate::ppt::read_stream(&mut cf, name).map_err(|_| damaged());
    let Some(contents) = stream("Contents")? else {
        bail!("it is not a Publisher document (no pages inside)");
    };
    let Some(escher) = stream("Escher/EscherStm")? else {
        bail!(
            "it was saved by Publisher 2000 or older, which Kantor can't read; open it in a newer Publisher and save it again"
        );
    };
    let quill = stream("Quill/QuillSub/CONTENTS")?.unwrap_or_default();
    let delay = stream("Escher/EscherDelayStm")?.unwrap_or_default();
    convert_streams(&contents, &quill, &escher, &delay)
}

/// [`convert`] from the four streams (for tests that damage them).
#[doc(hidden)]
pub fn convert_streams(
    contents: &[u8],
    quill: &[u8],
    escher: &[u8],
    delay: &[u8],
) -> anyhow::Result<Imported> {
    let doc = contents::read(contents).ok_or_else(damaged)?;
    // Slides are 1 to 56 inches.
    let size = |v: i64| (914_400..=51_206_400).contains(&v);
    if !size(doc.width) || !size(doc.height) {
        bail!("its page size is not one Kantor can show");
    }
    if doc.pages.is_empty() {
        return Err(damaged());
    }
    let drawings = escher::read(escher, (doc.width, doc.height));
    let quill = quill::read(quill).unwrap_or_default();
    let mut imp = Import {
        doc: &doc,
        quill: &quill,
        drawings: &drawings,
        blips: escher::pictures(delay),
        art: HashMap::new(),
        boxes: HashMap::new(),
        media: Vec::new(),
        by_picture: HashMap::new(),
        notes: Vec::new(),
        page: 1,
        next_id: 1,
        rels: Vec::new(),
    };
    imp.lay_out_stories();
    imp.write()
}

/// A part of a text box and its text.
struct Placed {
    /// `None`: the whole box, with its own margins and anchoring.
    frame: Option<Rect>,
    text: Vec<Par>,
}

/// Place in the box (EMU), and the names of the PNG and the SVG.
type DrawnStrip = (Rect, String, String);

struct Import<'p, 'a> {
    doc: &'p Contents,
    quill: &'p Quill,
    drawings: &'p escher::Drawings<'a>,
    blips: Vec<crate::ppt::rec::Rec<'a>>,
    /// Border art already drawn: where its strips go, their PNG and SVG.
    art: HashMap<String, Option<Vec<DrawnStrip>>>,
    /// Laid-out text by shape number.
    boxes: HashMap<u32, Vec<Placed>>,
    media: Vec<(String, Vec<u8>)>,
    by_picture: HashMap<usize, Option<String>>,
    notes: Vec<String>,
    // The part being written.
    page: usize,
    next_id: u32,
    rels: Vec<(&'static str, String)>,
}

fn walk<'s, 'a>(shapes: &'s [Shape<'a>], f: &mut impl FnMut(&'s Shape<'a>)) {
    for s in shapes {
        f(s);
        walk(&s.kids, f);
    }
}

fn is_word_art(s: &Shape) -> bool {
    (136..=175).contains(&s.kind) && s.props.data(0xC0).is_some()
}

impl<'a> Import<'_, 'a> {
    // ── text ───────────────────────────────────────────────────────────

    fn par(&self, p: &TextPara) -> Par {
        self.par_in(p, false)
    }

    /// A paragraph. One that names no style has the first, but in a table
    /// only for its letters: Publisher leaves out that style's spacing.
    fn par_in(&self, p: &TextPara, in_table: bool) -> Par {
        let props = &p.props;
        let i = props.style.unwrap_or(0) as usize;
        let none = quill::Para::default();
        let base = self
            .quill
            .para_styles
            .get(i)
            .filter(|_| !in_table || props.style.is_some())
            .unwrap_or(&none);
        let plain = quill::Char::default();
        let cs = self.quill.char_styles.get(i).unwrap_or(&plain);
        let pt = |v: Option<i32>, d: Option<i32>| v.or(d).unwrap_or(0) as f32 / 12_700.0;
        let font = |c: Option<u32>| {
            c.and_then(|f| self.quill.fonts.get(f as usize))
                .filter(|f| !f.is_empty())
        };
        let runs = p
            .runs
            .iter()
            .map(|(t, c)| {
                let color = c
                    .color
                    .or(cs.color)
                    .and_then(|i| self.quill.colors.get(i as usize))
                    .and_then(|v| self.color(*v, None))
                    .unwrap_or([0, 0, 0]);
                Run {
                    text: if c.page_number {
                        self.page.to_string()
                    } else {
                        t.replace(['\u{b}', '\n', '\u{c}', '\u{e}'], "\u{2028}")
                            .replace('\0', "")
                    },
                    size_pt: c.size.or(cs.size).unwrap_or(DEFAULT_SIZE) as f32 / 12_700.0,
                    // Formatting switches the style's.
                    bold: c.bold ^ cs.bold,
                    italic: c.italic ^ cs.italic,
                    underline: c.underline.or(cs.underline).unwrap_or(0) != 0,
                    color,
                    font: font(c.font)
                        .or_else(|| font(cs.font))
                        .or(self.quill.fonts.first())
                        .cloned()
                        .unwrap_or_else(|| "Times New Roman".into()),
                    script: c.script,
                    caps: c.all_caps ^ cs.all_caps,
                    small_caps: c.small_caps ^ cs.small_caps,
                    page_number: c.page_number,
                }
            })
            .collect();
        Par {
            runs,
            align: match props.align.or(base.align) {
                Some(1) => Align::Right,
                Some(2) => Align::Center,
                Some(6) => Align::Justify,
                _ => Align::Left,
            },
            line: match props.line.or(base.line) {
                Some(Spacing::Points(p)) => Some(LineSpacing::Points(p)),
                Some(Spacing::Lines(m)) if m > 0.0 => Some(LineSpacing::Multiple(m)),
                _ => None,
            },
            before_pt: pt(props.before, base.before),
            after_pt: pt(props.after, base.after),
            left_pt: pt(props.left, base.left).max(0.0),
            first_pt: pt(props.first, base.first),
            bullet: props.list.or(base.list).map(|l| match l {
                List::Bullet(c) => Bullet::Char(c),
                List::Number(t) => Bullet::Number(
                    match t {
                        1 => "romanUcPeriod",
                        2 => "romanLcPeriod",
                        3 => "alphaUcPeriod",
                        4 => "alphaLcPeriod",
                        _ => "arabicPeriod",
                    },
                    props.list_start.unwrap_or(1).clamp(1, 32_767),
                ),
            }),
        }
    }

    /// Give every text box its text: a story's boxes in the order they are
    /// linked, each in its columns and clear of the objects it wraps.
    fn lay_out_stories(&mut self) {
        let mut shapes: HashMap<u32, &Shape> = HashMap::new();
        walk(&self.drawings.shapes, &mut |s| {
            shapes.insert(s.seq, s);
        });
        let mut chains: HashMap<u32, Vec<u32>> = HashMap::new();
        for (seq, info) in &self.doc.shapes {
            if let Some(id) = info.story
                && info.table.is_none()
                && shapes.contains_key(seq)
            {
                chains.entry(id).or_default().push(*seq);
            }
        }
        // The page a box is on, for its page number.
        let mut page_of: HashMap<u32, usize> = HashMap::new();
        let mut roots: HashMap<u32, usize> = HashMap::new();
        for (i, p) in self.doc.pages.iter().enumerate() {
            roots.extend(p.shapes.iter().map(|s| (*s, i + 1)));
        }
        for s in &self.drawings.shapes {
            if let Some(n) = roots.get(&s.seq) {
                walk(std::slice::from_ref(s), &mut |k| {
                    page_of.insert(k.seq, *n);
                });
            }
        }
        let mut left_over = 0;
        for (id, mut chain) in chains {
            chain.sort_by_key(|s| (self.doc.shapes[s].link, *s));
            let Some(story) = self.quill.stories.get(&id) else {
                continue;
            };
            self.page = page_of.get(&chain[0]).copied().unwrap_or(1);
            let story: Vec<Par> = story.iter().map(|p| self.par(p)).collect();
            let mut frames: Vec<Rect> = Vec::new();
            // For each box: how many frames, and whether they are its own.
            let mut parts: Vec<(u32, usize, bool)> = Vec::new();
            for seq in &chain {
                let s = shapes[seq];
                let info = &self.doc.shapes[seq];
                let m = self.text_insets(s);
                let [l, t, r, b] = s.rect;
                let area = [l + m[0], t + m[1], r - m[2], b - m[3]];
                if area[2] - area[0] < 12_700.0 || area[3] - area[1] < 12_700.0 {
                    continue;
                }
                let columns = s.props.get(0x8C).unwrap_or(1).max(1) as usize;
                let gap = s.props.get(0x8D).unwrap_or(0) as f64;
                let blocks: Vec<Rect> = info
                    .wraps
                    .iter()
                    .filter_map(|w| shapes.get(w).map(|w| w.keep_out()))
                    .collect();
                let turned = s.rotation() != 0.0 || s.props.get(0x88).unwrap_or(0) != 0;
                let own = if turned {
                    vec![area]
                } else {
                    flow::frames(area, columns, gap, &blocks)
                };
                let whole = own == [area];
                // Turned a quarter, lines run along the box's height.
                let vertical = matches!(s.props.get(0x88), Some(1..=3));
                parts.push((*seq, own.len(), whole));
                frames.extend(own.into_iter().map(|[l, t, r, b]| {
                    if vertical {
                        [l, t, l + (b - t), t + (r - l)]
                    } else {
                        [l, t, r, b]
                    }
                }));
            }
            if frames.is_empty() {
                continue;
            }
            let (mut texts, rest) = flow::fit(&story, &frames);
            if !rest.is_empty() {
                left_over += 1;
                // Shown past the end of the last box rather than lost.
                if let Some(l) = texts.last_mut() {
                    l.extend(rest);
                }
            }
            let mut it = frames.into_iter().zip(texts);
            for (seq, n, whole) in parts {
                let placed = it
                    .by_ref()
                    .take(n)
                    .map(|(f, text)| Placed {
                        frame: (!whole).then_some(f),
                        text,
                    })
                    .collect();
                self.boxes.insert(seq, placed);
            }
        }
        if left_over > 0 {
            self.notes.push(format!(
                "{left_over} text{} longer than {} box",
                if left_over == 1 { "" } else { "s" },
                if left_over == 1 { "its" } else { "their" }
            ));
        }
    }

    // ── look ───────────────────────────────────────────────────────────

    /// A colour value; `props` resolves colours made from the shape's fill.
    fn color(&self, v: u32, props: Option<&Props>) -> Option<[u8; 3]> {
        let [r, g, b, kind] = v.to_le_bytes();
        match kind {
            0x00 | 0x02 | 0x04 | 0x05 => Some([r, g, b]),
            0x08 => self.doc.palette.get(r as usize).copied(),
            // The fill colour (or another) made darker or lighter.
            0x10 => {
                let base = match r {
                    0xF1 | 0xF2 => 0x1C0,
                    _ => 0x181,
                };
                let from = props?.get(base).filter(|c| c >> 24 != 0x10)?;
                let c = self.color(from, None)?;
                let k = b as f32 / 255.0;
                Some(match g & 0xF {
                    1 => c.map(|v| (v as f32 * k) as u8),
                    2 => c.map(|v| (255.0 - (255.0 - v as f32) * k) as u8),
                    _ => c,
                })
            }
            _ => None,
        }
    }

    fn hex(&self, p: &Props, id: u16) -> Option<String> {
        let [r, g, b] = self.color(p.get(id)?, Some(p))?;
        Some(format!("{r:02X}{g:02X}{b:02X}"))
    }

    fn solid(&self, p: &Props) -> String {
        let c = self.hex(p, 0x181).unwrap_or_else(|| "FFFFFF".into());
        let alpha = p
            .get(0x182)
            .filter(|a| *a < 0x10000)
            .map(|a| format!("<a:alpha val=\"{}\"/>", a as u64 * 100_000 / 65_536))
            .unwrap_or_default();
        format!("<a:solidFill><a:srgbClr val=\"{c}\">{alpha}</a:srgbClr></a:solidFill>")
    }

    fn fill(&mut self, p: &Props<'a>) -> String {
        if p.flag(0x1BF, 4) != Some(true) {
            return "<a:noFill/>".into();
        }
        match p.get(0x180).unwrap_or(0) {
            kind @ 1..=3 => {
                if kind == 1
                    && let Some(fill) = p.get(0x186).and_then(|b| self.pattern(p, b))
                {
                    return fill;
                }
                // A pattern that isn't Office's: its main colour.
                let rid = p
                    .get(0x186)
                    .filter(|_| kind != 1)
                    .and_then(|b| self.picture(b));
                if let Some(rid) = rid {
                    let how = if kind == 3 {
                        "<a:stretch><a:fillRect/></a:stretch>"
                    } else {
                        "<a:tile tx=\"0\" ty=\"0\" sx=\"100000\" sy=\"100000\" flip=\"none\" algn=\"tl\"/>"
                    };
                    return format!(
                        "<a:blipFill dpi=\"0\" rotWithShape=\"1\"><a:blip r:embed=\"{rid}\"/>{how}</a:blipFill>"
                    );
                }
                self.solid(p)
            }
            4..=8 => self.gradient(p),
            9 => "<a:noFill/>".into(),
            _ => self.solid(p),
        }
    }

    fn gradient(&self, p: &Props) -> String {
        let hex = |c: Option<[u8; 3]>| {
            let [r, g, b] = c.unwrap_or([255; 3]);
            format!("{r:02X}{g:02X}{b:02X}")
        };
        // Colours and places (0..1) from the first colour to the second.
        let mut stops: Vec<(f64, String)> = Vec::new();
        if let Some(d) = p.data(0x197) {
            for e in d
                .get(6..)
                .unwrap_or_default()
                .as_chunks::<8>()
                .0
                .iter()
                .take(64)
            {
                let c = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
                let at = i32::from_le_bytes([e[4], e[5], e[6], e[7]]);
                stops.push((
                    (at as f64 / 65_536.0).clamp(0.0, 1.0),
                    hex(self.color(c, Some(p))),
                ));
            }
        }
        if stops.len() < 2 {
            let c = |id| hex(p.get(id).and_then(|c| self.color(c, Some(p))));
            stops = vec![(0.0, c(0x181)), (1.0, c(0x183))];
        }
        // The focus: where the blend ends and turns back.
        let focus = (p.get(0x18C).unwrap_or(0) as i32 as f64 / 100.0).clamp(-1.0, 1.0);
        let turn = focus.abs();
        let mut out: Vec<(f64, String)> = if turn == 0.0 || turn == 1.0 {
            stops
        } else {
            let up = stops.iter().map(|(a, c)| (a * turn, c.clone()));
            let down = stops
                .iter()
                .map(|(a, c)| (1.0 - a * (1.0 - turn), c.clone()));
            up.chain(down).collect()
        };
        if focus > 0.0 && turn < 1.0 {
            // Starts from the second colour.
            let first = p.get(0x181);
            let second = p.get(0x183);
            if p.data(0x197).is_none() {
                let c = |v: Option<u32>| hex(v.and_then(|c| self.color(c, Some(p))));
                out = vec![(0.0, c(second)), (turn, c(first)), (1.0, c(second))];
            }
        } else if turn == 1.0 {
            for s in &mut out {
                s.0 = 1.0 - s.0;
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
        let gs: String = out
            .iter()
            .map(|(a, c)| {
                format!(
                    "<a:gs pos=\"{}\"><a:srgbClr val=\"{c}\"/></a:gs>",
                    (a * 100_000.0) as u32
                )
            })
            .collect();
        let angle = p.get(0x18B).map_or(0, |a| (a as i32) >> 16);
        let shape = match p.get(0x180) {
            Some(5 | 6) => {
                let at = |id| {
                    (p.get(id).unwrap_or(0) as i32 as f64 / 65_536.0 * 100_000.0)
                        .clamp(0.0, 100_000.0) as i64
                };
                format!(
                    "<a:path path=\"rect\"><a:fillToRect l=\"{}\" t=\"{}\" r=\"{}\" b=\"{}\"/></a:path>",
                    at(0x18D),
                    at(0x18E),
                    100_000 - at(0x18F),
                    100_000 - at(0x190)
                )
            }
            _ => format!(
                "<a:lin ang=\"{}\" scaled=\"0\"/>",
                (90 - angle).rem_euclid(360) as i64 * 60_000
            ),
        };
        format!("<a:gradFill rotWithShape=\"1\"><a:gsLst>{gs}</a:gsLst>{shape}</a:gradFill>")
    }

    fn line(&self, p: &Props) -> String {
        const NONE: &str = "<a:ln><a:noFill/></a:ln>";
        if p.flag(0x1FF, 3) != Some(true) {
            return NONE.into();
        }
        let Some(color) = self.hex(p, 0x1C0) else {
            return NONE.into();
        };
        let w = p.get(0x1CB).unwrap_or(9525).min(20_116_800);
        if w == 0 {
            return NONE.into();
        }
        let dash = match p.get(0x1CE).unwrap_or(0) {
            1 => "sysDash",
            2 => "sysDot",
            3 => "sysDashDot",
            4 => "sysDashDotDot",
            5 => "dot",
            6 => "dash",
            7 => "lgDash",
            8 => "dashDot",
            9 => "lgDashDot",
            10 => "lgDashDotDot",
            _ => "solid",
        };
        let end = |name: &str, ty: u16, w: u16, l: u16| {
            let t = match p.get(ty).unwrap_or(0) {
                1 => "triangle",
                2 => "stealth",
                3 => "diamond",
                4 => "oval",
                5 => "arrow",
                _ => return String::new(),
            };
            let size = |id| match p.get(id).unwrap_or(1) {
                0 => "sm",
                2 => "lg",
                _ => "med",
            };
            format!(
                "<a:{name} type=\"{t}\" w=\"{}\" len=\"{}\"/>",
                size(w),
                size(l)
            )
        };
        format!(
            "<a:ln w=\"{w}\"><a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill><a:prstDash val=\"{dash}\"/>{}{}</a:ln>",
            end("headEnd", 0x1D0, 0x1D2, 0x1D3),
            end("tailEnd", 0x1D1, 0x1D4, 0x1D5)
        )
    }

    fn shadow(&self, p: &Props) -> String {
        if p.flag(0x23F, 1) != Some(true) {
            return String::new();
        }
        let off = |id| p.get(id).map_or(25_400.0, |v| v as i32 as f64);
        let (dx, dy) = (off(0x205), off(0x206));
        let dir = dy.atan2(dx).to_degrees().rem_euclid(360.0) * 60_000.0;
        let color = self.hex(p, 0x201).unwrap_or_else(|| "808080".into());
        let alpha = p.get(0x204).unwrap_or(0x10000).min(0x10000) as u64 * 100_000 / 65_536;
        format!(
            "<a:effectLst><a:outerShdw dist=\"{}\" dir=\"{}\" algn=\"ctr\" rotWithShape=\"0\"><a:srgbClr val=\"{color}\"><a:alpha val=\"{alpha}\"/></a:srgbClr></a:outerShdw></a:effectLst>",
            dx.hypot(dy) as i64,
            dir as i64
        )
    }

    /// The relationship of picture `n` (1-based BStore index).
    fn picture(&mut self, n: u32) -> Option<String> {
        let i = (*self.drawings.pictures.get((n as usize).checked_sub(1)?)?)?;
        if !self.by_picture.contains_key(&i) {
            let r = self.blips.get(i)?;
            let blip = kantor_metafile::office_art_blip(r.ty, r.inst, r.data);
            let name = blip.map(|b| {
                let name = format!("image{}.{}", self.media.len() + 1, b.ext);
                self.media.push((name.clone(), b.data));
                name
            });
            self.by_picture.insert(i, name);
        }
        let name = self.by_picture.get(&i)?.clone()?;
        Some(self.rel("image", format!("../media/{name}")))
    }

    /// A pattern fill from two-colour picture `n`, if it is one of Office's.
    fn pattern(&self, p: &Props, n: u32) -> Option<String> {
        let i = (*self.drawings.pictures.get((n as usize).checked_sub(1)?)?)?;
        let r = self.blips.get(i)?;
        let blip = kantor_metafile::office_art_blip(r.ty, r.inst, r.data)?;
        let bits = kantor_ooxml::pattern::from_bmp(&blip.data)?;
        let (preset, swapped) = kantor_ooxml::pattern::from_bits(&bits)?;
        let color = |id| self.hex(p, id).unwrap_or_else(|| "FFFFFF".into());
        let (mut fg, mut bg) = (color(0x181), color(0x183));
        if swapped {
            std::mem::swap(&mut fg, &mut bg);
        }
        Some(format!(
            "<a:pattFill prst=\"{}\"><a:fgClr><a:srgbClr val=\"{fg}\"/></a:fgClr><a:bgClr><a:srgbClr val=\"{bg}\"/></a:bgClr></a:pattFill>",
            preset.prst
        ))
    }

    fn rel(&mut self, ty: &'static str, target: String) -> String {
        if let Some(i) = self.rels.iter().position(|(t, g)| *t == ty && *g == target) {
            return format!("rId{}", i + 1);
        }
        self.rels.push((ty, target));
        format!("rId{}", self.rels.len())
    }

    // ── shapes ─────────────────────────────────────────────────────────

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// The border art around `s`, and whether its pictures are spaced.
    fn art_of(&self, s: &Shape) -> Option<(usize, bool)> {
        let info = self.doc.shapes.get(&s.seq)?;
        let shown = !s.is_group && s.props.flag(0x1FF, 3) == Some(true);
        Some((info.border_art.filter(|_| shown)?, info.art_spaced))
    }

    /// The margins of a text box: text stays inside border art.
    fn text_insets(&self, s: &Shape) -> [f64; 4] {
        let [w, h] = [s.rect[2] - s.rect[0], s.rect[3] - s.rect[1]];
        let art = self
            .art_of(s)
            .and_then(|_| s.props.get(0x1CB))
            .map_or(0.0, |t| (t as f64).min(w.min(h) / 4.0));
        s.insets().map(|m| m + art)
    }

    /// A shape, with its border art around it.
    fn shape(&mut self, s: &Shape<'a>) -> String {
        let Some((n, spaced)) = self.art_of(s) else {
            return self.plain_shape(s, s.insets());
        };
        // The art is in place of the line.
        let mut bare = s.clone();
        let line = bare.props.map.entry(0x1FF).or_insert((0, &[]));
        line.0 = (line.0 | 1 << 19) & !(1 << 3);
        let mut out = self.plain_shape(&bare, self.text_insets(s));
        match self.border_art(s, n, spaced) {
            Some(xml) => out.push_str(&xml),
            None if self.notes.iter().any(|n| n == BORDER_ART) => {}
            None => self.notes.push(BORDER_ART.into()),
        }
        out
    }

    fn border_art(&mut self, s: &Shape<'a>, n: usize, spaced: bool) -> Option<String> {
        let p = &s.props;
        let art = self.doc.border_art.get(n)?;
        let [l, t, r, b] = s.rect;
        let (w, h) = (r - l, b - t);
        let thick = p.get(0x1CB).unwrap_or(9525) as f64;
        // Without colours of its own, the art keeps the design's.
        let ink = self
            .color(p.get(0x1C2).unwrap_or(u32::MAX), Some(p))
            .map(|ink| {
                let paper = p.get(0x1C0).and_then(|c| self.color(c, Some(p)));
                (ink, paper.unwrap_or([255; 3]))
            });
        let key = format!("{n} {w} {h} {thick} {spaced} {ink:?}");
        if !self.art.contains_key(&key) {
            let strips = border::strips(art, (w, h), thick, spaced, ink);
            let drawn = strips.and_then(|strips| {
                strips
                    .into_iter()
                    .map(|s| {
                        let long = (s.rect[2] - s.rect[0]).max(s.rect[3] - s.rect[1]);
                        // 300 dots an inch.
                        let px = (long / 914_400.0 * 300.0).clamp(16.0, 4096.0);
                        let png = kantor_metafile::svg_to_png(s.svg.as_bytes(), px as u32)?;
                        let n = self.media.len() + 1;
                        let names = (format!("image{n}.png"), format!("image{}.svg", n + 1));
                        self.media.push((names.0.clone(), png));
                        self.media.push((names.1.clone(), s.svg.into_bytes()));
                        Some((s.rect, names.0, names.1))
                    })
                    .collect::<Option<Vec<_>>>()
            });
            self.art.insert(key.clone(), drawn);
        }
        let strips = self.art.get(&key)?.clone()?;
        let group = self.id();
        let mut kids = String::new();
        for (at, png, svg) in strips {
            let id = self.id();
            let png = self.rel("image", format!("../media/{png}"));
            let svg = self.rel("image", format!("../media/{svg}"));
            let (off, ext) = off_ext([at[0] + l, at[1] + t, at[2] + l, at[3] + t], "");
            kids.push_str(&format!(
                "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {}\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>\
                 <p:blipFill><a:blip r:embed=\"{png}\"><a:extLst><a:ext uri=\"{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}\">\
                 <asvg:svgBlip xmlns:asvg=\"http://schemas.microsoft.com/office/drawing/2016/SVG/main\" r:embed=\"{svg}\"/></a:ext></a:extLst></a:blip>\
                 <a:stretch><a:fillRect/></a:stretch></p:blipFill>\
                 <p:spPr><a:xfrm>{off}{ext}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
                id - 1
            ));
        }
        let (off, ext) = off_ext(s.rect, "");
        let (choff, chext) = off_ext(s.rect, "ch");
        Some(format!(
            "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{group}\" name=\"Border {}\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
             <p:grpSpPr><a:xfrm{}>{off}{ext}{choff}{chext}</a:xfrm></p:grpSpPr>{kids}</p:grpSp>",
            group - 1,
            turns(s)
        ))
    }

    fn plain_shape(&mut self, s: &Shape<'a>, insets: [f64; 4]) -> String {
        if s.is_group {
            let id = self.id();
            let kids: String = s.kids.iter().map(|k| self.shape(k)).collect();
            let (off, ext) = off_ext(s.rect, "");
            let (choff, chext) = off_ext(s.rect, "ch");
            return format!(
                "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{id}\" name=\"Group {}\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>\
                 <p:grpSpPr><a:xfrm{}>{off}{ext}{choff}{chext}</a:xfrm></p:grpSpPr>{kids}</p:grpSp>",
                id - 1,
                turns(s)
            );
        }
        let p = &s.props;
        let info = self.doc.shapes.get(&s.seq);
        if let Some(t) = info.and_then(|i| i.table.as_ref()) {
            return self.table(s, t);
        }
        let id = self.id();
        let xfrm = xfrm(s);
        if is_word_art(s) {
            return self.word_art(s, id, &xfrm);
        }
        let geom = if p.data(0x145).is_some() {
            draw::custom_geometry(p)
        } else {
            None
        }
        .unwrap_or_else(|| {
            format!(
                "<a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>",
                draw::preset(s.kind).unwrap_or("rect")
            )
        });
        let pic = p.get(0x104).and_then(|b| self.picture(b));
        if let Some(rid) = pic {
            let f = |id| p.get(id).map_or(0, |v| v as i32 as i64 * 100_000 / 65_536);
            let (t, b, l, r) = (f(0x100), f(0x101), f(0x102), f(0x103));
            let crop = if t | b | l | r != 0 {
                format!("<a:srcRect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/>")
            } else {
                String::new()
            };
            let fill = self.fill(p);
            return format!(
                "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"Picture {}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr>\
                 <p:blipFill><a:blip r:embed=\"{rid}\"/>{crop}<a:stretch><a:fillRect/></a:stretch></p:blipFill>\
                 <p:spPr>{xfrm}{geom}{fill}{}{}</p:spPr></p:pic>",
                id - 1,
                self.line(p),
                self.shadow(p)
            );
        }
        let line_shape = s.kind == 20 || (32..=40).contains(&s.kind);
        let fill = if line_shape {
            "<a:noFill/>".to_owned()
        } else {
            self.fill(p)
        };
        let line = self.line(p);
        let shadow = self.shadow(p);
        let placed = self.boxes.remove(&s.seq).unwrap_or_default();
        let whole = placed.len() == 1 && placed[0].frame.is_none();
        let empty = fill == "<a:noFill/>" && line.contains("noFill");
        let body = if whole {
            let anchor = info.map_or(0, |i| i.anchor);
            let ins = insets.map(|v| v as i64);
            format!(
                "<p:txBody>{}<a:lstStyle/>{}</p:txBody>",
                body_pr(ins, anchor, p.get(0x88).unwrap_or(0)),
                paras_xml(&placed[0].text)
            )
        } else {
            String::new()
        };
        let mut out = String::new();
        if whole || !empty {
            let tb = if whole && empty { " txBox=\"1\"" } else { "" };
            out = format!(
                "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{} {}\"/><p:cNvSpPr{tb}/><p:nvPr/></p:nvSpPr>\
                 <p:spPr>{xfrm}{geom}{fill}{line}{shadow}</p:spPr>{body}</p:sp>",
                if whole { "Text Box" } else { "Shape" },
                id - 1
            );
        }
        if !whole {
            for part in placed.iter().filter(|p| !p.text.is_empty()) {
                let Some(f) = part.frame else { continue };
                let id = self.id();
                let (off, ext) = off_ext(f, "");
                out.push_str(&format!(
                    "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Text Box {}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr>\
                     <p:spPr><a:xfrm>{off}{ext}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>\
                     <p:txBody>{}<a:lstStyle/>{}</p:txBody></p:sp>",
                    id - 1,
                    body_pr([0; 4], 0, 0),
                    paras_xml(&part.text)
                ));
            }
        }
        out
    }

    fn word_art(&self, s: &Shape, id: u32, xfrm: &str) -> String {
        let p = &s.props;
        let string = |id| {
            contents::utf16(p.data(id).unwrap_or_default())
                .trim_end_matches('\0')
                .to_owned()
        };
        let text = string(0xC0);
        let font = Some(string(0xC5)).filter(|f| !f.is_empty());
        let flag = |bit| p.flag(0xFF, bit) == Some(true);
        let size = p.get(0xC3).unwrap_or(36 << 16) as f64 / 65_536.0;
        let ln = self.line(p);
        let ln = if ln.contains("noFill") { "" } else { &ln };
        let rpr = format!(
            " lang=\"en-US\" sz=\"{}\" b=\"{}\" i=\"{}\">{ln}{}{}</a:",
            (size.clamp(1.0, 400.0) * 100.0) as u32,
            flag(5) as u8,
            flag(4) as u8,
            self.solid(p),
            latin(font.as_deref().unwrap_or("Arial"))
        );
        // Lines are aligned in the shape by "gtextAlign".
        let algn = match p.get(0xC2).unwrap_or(1) {
            2 => "l",
            3 => "r",
            _ => "ctr",
        };
        let paras: String = text
            .replace("\r\n", "\n")
            .split(['\r', '\n'])
            .map(|l| {
                format!(
                    "<a:p><a:pPr algn=\"{algn}\"/><a:r><a:rPr{rpr}rPr><a:t>{}</a:t></a:r></a:p>",
                    esc(l)
                )
            })
            .collect();
        format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"WordArt {}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr>\
             <p:spPr>{xfrm}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/>{}</p:spPr>\
             <p:txBody><a:bodyPr wrap=\"none\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" rtlCol=\"0\"><a:prstTxWarp prst=\"{}\"><a:avLst/></a:prstTxWarp></a:bodyPr><a:lstStyle/>{paras}</p:txBody></p:sp>",
            id - 1,
            self.shadow(p),
            warp(s.kind)
        )
    }

    fn table(&mut self, s: &Shape<'a>, t: &contents::Table) -> String {
        let id = self.id();
        let (rows, cols) = (t.rows.len(), t.cols.len());
        let (t_rows, t_cols) = (&t.rows, &t.cols);
        let info = self.doc.shapes.get(&s.seq);
        // The table's story, cut into its cells.
        let mut texts: Vec<Vec<Par>> = Vec::new();
        if let Some(sid) = info.and_then(|i| i.story)
            && let Some(story) = self.quill.stories.get(&sid)
        {
            let ends = self.quill.cell_ends.get(&sid).cloned().unwrap_or_default();
            let mut at = 1usize;
            let mut cell = Vec::new();
            for p in story {
                at += p.units;
                cell.push(self.par_in(p, true));
                if ends.get(texts.len()).is_none_or(|e| at >= *e) {
                    texts.push(std::mem::take(&mut cell));
                }
            }
        }
        // Which cell covers each slot.
        let mut grid: Vec<Option<usize>> = vec![None; rows * cols];
        for (i, [r0, r1, c0, c1]) in t
            .cells
            .iter()
            .map(|c| c.span.map(|v| v as usize))
            .enumerate()
        {
            if r1 < rows && c1 < cols && r0 <= r1 && c0 <= c1 {
                for r in r0..=r1 {
                    for c in c0..=c1 {
                        grid[r * cols + c].get_or_insert(i);
                    }
                }
            }
        }
        // Row heights may have been stretched with the table.
        let (off, ext) = off_ext(s.rect, "");
        // Lines by the grid line they are on, and the cells' own fills.
        let mut across: Vec<Option<String>> = vec![None; (rows + 1) * cols];
        let mut down: Vec<Option<String>> = vec![None; rows * (cols + 1)];
        let mut fills: HashMap<usize, String> = HashMap::new();
        let drawings = self.drawings;
        for (part, p) in drawings.tables.get(&s.seq).into_iter().flatten() {
            match part {
                Part::Cell(i) => {
                    let f = self.fill(p);
                    fills.insert(*i, f);
                }
                Part::Line(at) => {
                    let w = p.get(0x1CB).unwrap_or(9525).min(20_116_800);
                    let color = self.hex(p, 0x181);
                    let Some(color) = color.filter(|_| w > 0 && p.flag(0x1BF, 4) == Some(true))
                    else {
                        continue;
                    };
                    let line = Some(format!(
                        " w=\"{w}\"><a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill>"
                    ));
                    let [r0, c0, r1, c1] = at.map(|v| v as usize);
                    if r0 == r1 && r0 <= rows {
                        for c in c0..c1.min(cols) {
                            across[r0 * cols + c] = line.clone();
                        }
                    } else if c0 == c1 && c0 <= cols {
                        for r in r0..r1.min(rows) {
                            down[r * (cols + 1) + c0] = line.clone();
                        }
                    }
                }
            }
        }
        // One side of a cell. Where only part of it has a line, the cells
        // on the other side draw that part.
        let edge = |mut lines: Vec<&Option<String>>, outer: bool| -> Option<String> {
            lines.dedup();
            match lines[..] {
                [l] => l.clone(),
                _ if outer => lines.into_iter().flatten().next().cloned(),
                _ => None,
            }
        };
        let grid_xml: String = t
            .cols
            .iter()
            .map(|w| format!("<a:gridCol w=\"{w}\"/>"))
            .collect();
        let mut body = String::new();
        for (r, h) in t.rows.iter().enumerate() {
            body.push_str(&format!("<a:tr h=\"{h}\">"));
            for c in 0..cols {
                let cell = grid[r * cols + c].map(|i| (i, t.cells[i].span.map(|v| v as usize)));
                let mut attrs = String::new();
                let mut text = None;
                let mut borders = String::new();
                if let Some((i, [r0, r1, c0, c1])) = cell {
                    if (r, c) == (r0, c0) {
                        if c1 > c0 {
                            attrs.push_str(&format!(" gridSpan=\"{}\"", c1 - c0 + 1));
                        }
                        if r1 > r0 {
                            attrs.push_str(&format!(" rowSpan=\"{}\"", r1 - r0 + 1));
                        }
                        text = texts.get(i);
                        let v = |c: usize| (r0..=r1).map(|r| &down[r * (cols + 1) + c]).collect();
                        let h = |r: usize| (c0..=c1).map(|c| &across[r * cols + c]).collect();
                        for (tag, line) in [
                            ("lnL", edge(v(c0), c0 == 0)),
                            ("lnR", edge(v(c1 + 1), c1 + 1 == cols)),
                            ("lnT", edge(h(r0), r0 == 0)),
                            ("lnB", edge(h(r1 + 1), r1 + 1 == rows)),
                        ] {
                            if let Some(l) = line {
                                borders.push_str(&format!("<a:{tag}{l}</a:{tag}>"));
                            }
                        }
                    }
                    if c > c0 {
                        attrs.push_str(" hMerge=\"1\"");
                    }
                    if r > r0 {
                        attrs.push_str(" vMerge=\"1\"");
                    }
                }
                let own = cell.map(|(i, _)| t.cells[i]).unwrap_or_default();
                // An empty cell mustn't make its row grow: Publisher's row
                // heights already fit the text.
                let room = (*h as f32 - (own.margins[2] + own.margins[3]) as f32) / 12_700.0;
                let blank = |t: &[Par]| {
                    t.iter()
                        .flat_map(|p| &p.runs)
                        .all(|r| r.text.trim().is_empty())
                };
                let text = match text {
                    Some(t) if !blank(t) => {
                        // Fonts here may be a little wider or taller; a
                        // cell must still fit the rows it had.
                        let [r0, r1, c0, c1] = cell.map_or([r, r, c, c], |(_, s)| s);
                        let sum = |v: &[u32]| v.iter().map(|v| *v as f64).sum::<f64>();
                        let m = own.margins.map(|m| m as f64);
                        let w = sum(&t_cols[c0..=c1]) - m[0] - m[1];
                        let h = sum(&t_rows[r0..=r1]) - m[2] - m[3] + ROW_SLACK;
                        let (mut fitted, rest) = flow::fit(t, &[[0.0, 0.0, w, h]]);
                        match fitted.pop() {
                            Some(f) if rest.is_empty() && w > 0.0 => paras_xml(&f),
                            _ => paras_xml(t),
                        }
                    }
                    _ => {
                        let mut p = text
                            .and_then(|t| t.first().cloned())
                            .unwrap_or_else(|| self.par_in(&TextPara::default(), true));
                        p.before_pt = 0.0;
                        p.after_pt = 0.0;
                        p.line = None;
                        for r in &mut p.runs {
                            r.size_pt = r.size_pt.min((room / 1.3).max(1.0));
                        }
                        paras_xml(&[p])
                    }
                };
                let anchor = match own.anchor {
                    1 => " anchor=\"ctr\"",
                    2 => " anchor=\"b\"",
                    _ => "",
                };
                let fill = cell.and_then(|(i, _)| fills.get(&i));
                let fill = fill.map_or("<a:noFill/>", |f| f);
                let m = own.margins;
                body.push_str(&format!(
                    "<a:tc{attrs}><a:txBody><a:bodyPr/><a:lstStyle/>{text}</a:txBody>\
                     <a:tcPr marL=\"{}\" marR=\"{}\" marT=\"{}\" marB=\"{}\"{anchor}>{borders}{fill}</a:tcPr></a:tc>",
                    m[0], m[1], m[2], m[3]
                ));
            }
            body.push_str("</a:tr>");
        }
        format!(
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"Table {}\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>\
             <p:xfrm>{off}{ext}</p:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\">\
             <a:tbl><a:tblPr/><a:tblGrid>{grid_xml}</a:tblGrid>{body}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>",
            id - 1
        )
    }

    /// A page's background and shapes, and their relationships.
    fn page(&mut self, page: &contents::Page) -> (String, String) {
        self.next_id = 1;
        let drawings = self.drawings;
        let bg = page
            .background
            .and_then(|b| {
                let all = drawings.backgrounds.iter().chain(&drawings.shapes);
                all.into_iter().find(|s| s.seq == b)
            })
            .map(|s| self.fill(&s.props))
            .filter(|f| f != "<a:noFill/>")
            .map(|f| format!("<p:bg><p:bgPr>{f}<a:effectLst/></p:bgPr></p:bg>"))
            .unwrap_or_default();
        let shapes = drawings
            .shapes
            .iter()
            .filter(|s| page.shapes.contains(&s.seq))
            .map(|s| self.shape(s))
            .collect();
        (bg, shapes)
    }

    // ── package ────────────────────────────────────────────────────────

    fn write(mut self) -> anyhow::Result<Imported> {
        let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
        let mut types = String::new();
        let mut add = |parts: &mut Vec<(String, Vec<u8>)>, name: &str, ty: &str, xml: String| {
            types.push_str(&format!(
                "<Override PartName=\"/{name}\" ContentType=\"{ty}\"/>"
            ));
            parts.push((name.to_owned(), xml.into_bytes()));
        };
        let white = "<p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>";

        // Layouts: a blank one, then one per master page.
        let mut masters: Vec<&contents::Page> = self.doc.masters.values().collect();
        masters.sort_by_key(|p| p.id);
        let n_layouts = masters.len() + 1;
        for i in 0..n_layouts {
            self.rels = vec![("slideMaster", "../slideMasters/slideMaster1.xml".into())];
            let (name, (bg, shapes)) = match i.checked_sub(1) {
                None => ("Blank".to_owned(), Default::default()),
                Some(m) => (format!("Master Page {}", m + 1), self.page(masters[m])),
            };
            add(
                &mut parts,
                &format!("ppt/slideLayouts/slideLayout{}.xml", i + 1),
                &format!("{CT}.slideLayout+xml"),
                format!(
                    "{DECL}<p:sldLayout {NS} type=\"blank\" preserve=\"1\"><p:cSld name=\"{name}\">{bg}<p:spTree>{GRP}{shapes}</p:spTree></p:cSld>\
                     <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"
                ),
            );
            parts.push((
                format!("ppt/slideLayouts/_rels/slideLayout{}.xml.rels", i + 1),
                rels_xml(&self.rels).into_bytes(),
            ));
        }

        // The slide master and theme (the palette's colours).
        let mut mrels: Vec<(&str, String)> = (1..=n_layouts)
            .map(|i| ("slideLayout", format!("../slideLayouts/slideLayout{i}.xml")))
            .collect();
        mrels.push(("theme", "../theme/theme1.xml".into()));
        let ids: String = (1..=n_layouts)
            .map(|i| {
                format!(
                    "<p:sldLayoutId id=\"{}\" r:id=\"rId{i}\"/>",
                    2_147_483_648u64 + i as u64
                )
            })
            .collect();
        add(
            &mut parts,
            "ppt/slideMasters/slideMaster1.xml",
            &format!("{CT}.slideMaster+xml"),
            format!(
                "{DECL}<p:sldMaster {NS}><p:cSld>{white}<p:spTree>{GRP}</p:spTree></p:cSld>{CLR_MAP}\
                 <p:sldLayoutIdLst>{ids}</p:sldLayoutIdLst><p:txStyles><p:titleStyle/><p:bodyStyle/><p:otherStyle/></p:txStyles></p:sldMaster>"
            ),
        );
        parts.push((
            "ppt/slideMasters/_rels/slideMaster1.xml.rels".into(),
            rels_xml(&mrels).into_bytes(),
        ));
        let pal = |i: usize| self.doc.palette.get(i).copied().unwrap_or([0x80; 3]);
        // Publisher's scheme: main, accents 1-5, links, followed links.
        let scheme = [
            [0xFF; 3],
            pal(0),
            [0xEE; 3],
            pal(0),
            pal(1),
            pal(2),
            pal(3),
            pal(4),
        ];
        let font = self.quill.fonts.first().map_or("Arial", |f| f.as_str());
        add(
            &mut parts,
            "ppt/theme/theme1.xml",
            "application/vnd.openxmlformats-officedocument.theme+xml",
            crate::ppt::theme_xml(&scheme, font, font),
        );

        // Pages.
        let mut prels: Vec<(&str, String)> =
            vec![("slideMaster", "slideMasters/slideMaster1.xml".into())];
        let mut slide_ids = String::new();
        let pages = &self.doc.pages;
        for (i, page) in pages.iter().enumerate() {
            let n = i + 1;
            let layout = page
                .master
                .and_then(|m| masters.iter().position(|p| p.id == m))
                .map_or(1, |m| m + 2);
            self.rels = vec![(
                "slideLayout",
                format!("../slideLayouts/slideLayout{layout}.xml"),
            )];
            let (bg, shapes) = self.page(page);
            add(
                &mut parts,
                &format!("ppt/slides/slide{n}.xml"),
                &format!("{CT}.slide+xml"),
                format!(
                    "{DECL}<p:sld {NS}><p:cSld>{bg}<p:spTree>{GRP}{shapes}</p:spTree></p:cSld>\
                     <p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
                ),
            );
            parts.push((
                format!("ppt/slides/_rels/slide{n}.xml.rels"),
                rels_xml(&self.rels).into_bytes(),
            ));
            prels.push(("slide", format!("slides/slide{n}.xml")));
            slide_ids.push_str(&format!(
                "<p:sldId id=\"{}\" r:id=\"rId{}\"/>",
                256 + i,
                prels.len()
            ));
        }
        add(
            &mut parts,
            "ppt/presentation.xml",
            &format!("{CT}.presentation.main+xml"),
            format!(
                "{DECL}<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst>\
                 <p:sldIdLst>{slide_ids}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>",
                self.doc.width, self.doc.height
            ),
        );
        parts.push((
            "ppt/_rels/presentation.xml.rels".into(),
            rels_xml(&prels).into_bytes(),
        ));
        for (name, data) in std::mem::take(&mut self.media) {
            parts.push((format!("ppt/media/{name}"), data));
        }
        let defaults: String = [
            (
                "rels",
                "application/vnd.openxmlformats-package.relationships+xml",
            ),
            ("xml", "application/xml"),
            ("png", "image/png"),
            ("svg", "image/svg+xml"),
            ("jpeg", "image/jpeg"),
            ("bmp", "image/bmp"),
            ("tiff", "image/tiff"),
            ("emf", "image/x-emf"),
            ("wmf", "image/x-wmf"),
            ("pict", "image/pict"),
        ]
        .iter()
        .map(|(e, t)| format!("<Default Extension=\"{e}\" ContentType=\"{t}\"/>"))
        .collect();
        parts.push((
            "[Content_Types].xml".into(),
            format!(
                "{DECL}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">{defaults}{types}</Types>"
            )
            .into_bytes(),
        ));
        parts.push((
            "_rels/.rels".into(),
            format!(
                "{DECL}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
                 <Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"ppt/presentation.xml\"/></Relationships>"
            )
            .into_bytes(),
        ));

        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in parts {
            zip.start_file(name, opts).context("writing the package")?;
            zip.write_all(&data).context("writing the package")?;
        }
        Ok(Imported {
            pptx: zip.finish().context("writing the package")?.into_inner(),
            notes: self.notes,
        })
    }
}

/// The text size (EMU) Publisher leaves out: 12 pt.
const DEFAULT_SIZE: u32 = 152_400;

/// How much taller than its row (EMU) a cell's text may measure before it
/// is made smaller.
const ROW_SLACK: f64 = 25_400.0;

const BORDER_ART: &str = "decorative border art left out";

/// The DrawingML warp of a WordArt shape type (MSOSPT 136..=175).
fn warp(kind: u16) -> &'static str {
    match kind {
        137 => "textStop",
        138 => "textTriangle",
        139 => "textTriangleInverted",
        140 => "textChevron",
        141 => "textChevronInverted",
        142 => "textRingInside",
        143 => "textRingOutside",
        144 => "textArchUp",
        145 => "textArchDown",
        146 => "textCircle",
        147 => "textButton",
        148 => "textArchUpPour",
        149 => "textArchDownPour",
        150 => "textCirclePour",
        151 => "textButtonPour",
        152 => "textCurveUp",
        153 => "textCurveDown",
        154 => "textCascadeUp",
        155 => "textCascadeDown",
        156 => "textWave1",
        157 => "textWave2",
        158 => "textDoubleWave1",
        159 => "textWave4",
        160 => "textInflate",
        161 => "textDeflate",
        162 => "textInflateBottom",
        163 => "textDeflateBottom",
        164 => "textInflateTop",
        165 => "textDeflateTop",
        166 => "textDeflateInflate",
        167 => "textDeflateInflateDeflate",
        168 => "textFadeRight",
        169 => "textFadeLeft",
        170 => "textFadeUp",
        171 => "textFadeDown",
        172 => "textSlantUp",
        173 => "textSlantDown",
        174 => "textCanUp",
        175 => "textCanDown",
        _ => "textPlain",
    }
}

fn off_ext([l, t, r, b]: Rect, ch: &str) -> (String, String) {
    let name = |s: &str| {
        if ch.is_empty() {
            s.to_owned()
        } else {
            format!("{ch}{}{}", s[..1].to_uppercase(), &s[1..])
        }
    };
    (
        format!("<a:{} x=\"{}\" y=\"{}\"/>", name("off"), l as i64, t as i64),
        format!(
            "<a:{} cx=\"{}\" cy=\"{}\"/>",
            name("ext"),
            (r - l) as i64,
            (b - t) as i64
        ),
    )
}

fn turns(s: &Shape) -> String {
    let mut a = String::new();
    let rot = (s.rotation() * 60_000.0).round() as i64 % 21_600_000;
    if rot != 0 {
        a.push_str(&format!(" rot=\"{rot}\""));
    }
    if s.flags & draw::F_FLIP_H != 0 {
        a.push_str(" flipH=\"1\"");
    }
    if s.flags & draw::F_FLIP_V != 0 {
        a.push_str(" flipV=\"1\"");
    }
    a
}

fn xfrm(s: &Shape) -> String {
    let (off, ext) = off_ext(s.rect, "");
    format!("<a:xfrm{}>{off}{ext}</a:xfrm>", turns(s))
}

fn body_pr([l, t, r, b]: [i64; 4], anchor: u32, flow: u32) -> String {
    let vert = match flow {
        1 | 3 => " vert=\"vert\"",
        2 => " vert=\"vert270\"",
        _ => "",
    };
    let anchor = match anchor {
        1 => "ctr",
        2 => "b",
        _ => "t",
    };
    format!(
        "<a:bodyPr{vert} wrap=\"square\" lIns=\"{l}\" tIns=\"{t}\" rIns=\"{r}\" bIns=\"{b}\" rtlCol=\"0\" anchor=\"{anchor}\"><a:noAutofit/></a:bodyPr>"
    )
}

fn latin(font: &str) -> String {
    let f = esc(font);
    format!("<a:latin typeface=\"{f}\"/><a:cs typeface=\"{f}\"/>")
}

fn paras_xml(ps: &[Par]) -> String {
    if ps.is_empty() {
        return "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>".into();
    }
    ps.iter().map(par_xml).collect()
}

fn par_xml(p: &Par) -> String {
    let emu = |pt: f32| (pt * 12_700.0).round() as i64;
    let algn = match p.align {
        Align::Left => "l",
        Align::Center => "ctr",
        Align::Right => "r",
        Align::Justify => "just",
    };
    let spacing = |name: &str, v: String| format!("<a:{name}>{v}</a:{name}>");
    let pts = |v: f32| format!("<a:spcPts val=\"{}\"/>", (v * 100.0).round() as i64);
    let line = match p.line {
        Some(LineSpacing::Multiple(m)) => spacing(
            "lnSpc",
            format!("<a:spcPct val=\"{}\"/>", (m * 100_000.0) as i64),
        ),
        Some(LineSpacing::Points(v)) => spacing("lnSpc", pts(v)),
        None => String::new(),
    };
    let bullet = match &p.bullet {
        Some(Bullet::Char(c)) => format!("<a:buChar char=\"{}\"/>", esc(&c.to_string())),
        Some(Bullet::Number(t, 1)) => format!("<a:buAutoNum type=\"{t}\"/>"),
        Some(Bullet::Number(t, n)) => format!("<a:buAutoNum type=\"{t}\" startAt=\"{n}\"/>"),
        None => "<a:buNone/>".into(),
    };
    let mut s = format!(
        "<a:p><a:pPr marL=\"{}\" indent=\"{}\" algn=\"{algn}\">{line}{}{}{bullet}</a:pPr>",
        emu(p.left_pt),
        emu(p.first_pt),
        spacing("spcBef", pts(p.before_pt.max(0.0))),
        spacing("spcAft", pts(p.after_pt.max(0.0)))
    );
    let rpr = |r: &Run, tag: &str| {
        let [cr, cg, cb] = r.color;
        let mut a = format!(
            "<a:{tag} lang=\"en-US\" sz=\"{}\" b=\"{}\" i=\"{}\"",
            (r.size_pt.clamp(1.0, 4000.0) * 100.0).round() as i64,
            r.bold as u8,
            r.italic as u8
        );
        if r.underline {
            a.push_str(" u=\"sng\"");
        }
        if r.caps {
            a.push_str(" cap=\"all\"");
        } else if r.small_caps {
            a.push_str(" cap=\"small\"");
        }
        match r.script {
            1 => a.push_str(" baseline=\"30000\""),
            2 => a.push_str(" baseline=\"-25000\""),
            _ => {}
        }
        format!(
            "{a}><a:solidFill><a:srgbClr val=\"{cr:02X}{cg:02X}{cb:02X}\"/></a:solidFill>{}</a:{tag}>",
            latin(&r.font)
        )
    };
    for r in p.runs.iter().filter(|r| !r.text.is_empty()) {
        if r.page_number {
            s.push_str(&format!(
                "<a:fld id=\"{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}\" type=\"slidenum\">{}<a:t>{}</a:t></a:fld>",
                rpr(r, "rPr"),
                esc(&r.text)
            ));
            continue;
        }
        for (i, t) in r.text.split('\u{2028}').enumerate() {
            if i > 0 {
                s.push_str(&format!("<a:br>{}</a:br>", rpr(r, "rPr")));
            }
            if !t.is_empty() {
                s.push_str(&format!(
                    "<a:r>{}<a:t>{}</a:t></a:r>",
                    rpr(r, "rPr"),
                    esc(t)
                ));
            }
        }
    }
    if let Some(r) = p.runs.last() {
        s.push_str(&rpr(r, "endParaRPr"));
    }
    s.push_str("</a:p>");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Page numbers stay fields, so that each page shows its own.
    #[test]
    fn page_numbers_are_fields() {
        let run = |text: &str, page_number| Run {
            text: text.into(),
            size_pt: 10.0,
            bold: false,
            italic: false,
            underline: false,
            color: [0; 3],
            font: "Arial".into(),
            script: 0,
            caps: false,
            small_caps: false,
            page_number,
        };
        let xml = par_xml(&Par {
            runs: vec![run("Page ", false), run("1", true)],
            align: Align::Left,
            line: None,
            before_pt: 0.0,
            after_pt: 0.0,
            left_pt: 0.0,
            first_pt: 0.0,
            bullet: None,
        });
        assert!(xml.contains("<a:t>Page </a:t></a:r><a:fld "), "{xml}");
        assert!(xml.contains("type=\"slidenum\">"));
    }
}
