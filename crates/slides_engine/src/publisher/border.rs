// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// How border art is laid out follows libmspub
// (https://github.com/LibreOffice/libmspub), Copyright the libmspub
// contributors, MPL-2.0.

//! Border art: eight little pictures (corners and sides, clockwise from the
//! top left) repeated around a box. Drawn as four strips, each one SVG.

use std::fmt::Write as _;

use super::contents::BorderArt;

/// Tiles on one side; more is a damaged file.
const MAX_TILES: f64 = 4000.0;

/// A strip: its place in the box (left, top, right, bottom) in EMU, and
/// the picture.
pub(super) struct Strip {
    pub rect: [f64; 4],
    pub svg: String,
}

/// The art `t` thick inside a box of `w` × `h` (EMU). `ink` and `paper`
/// take the place of the pictures' black and white.
pub(super) fn strips(
    art: &BorderArt,
    (w, h): (f64, f64),
    t: f64,
    spaced: bool,
    ink: Option<([u8; 3], [u8; 3])>,
) -> Option<Vec<Strip>> {
    if t <= 0.0 || w < 2.0 * t || h < 2.0 * t || art.thickness <= 0.0 {
        return None;
    }
    // Each picture once, as a symbol.
    let mut symbols: Vec<Option<String>> = Vec::new();
    for (i, wmf) in art.pictures.iter().enumerate() {
        let s = kantor_metafile::render(wmf).filter(|p| !p.is_empty());
        let s = s.and_then(|p| p.symbol(&format!("t{i}")));
        symbols.push(s.map(|s| match ink {
            Some((ink, paper)) => recolor(&s, ink, paper),
            None => s,
        }));
    }
    let side = |i: usize| {
        let n = *art.sides.get(i)?;
        symbols.get(n)?.is_some().then_some(n)
    };
    (0..8).find_map(side)?;

    let k = t / art.thickness;
    // Where the tiles of a side `len` long go: (start, length).
    let along = |len: f64, tile: f64| -> Vec<(f64, f64)> {
        let tile = tile * k;
        if len <= 0.0 || tile <= 0.0 {
            return Vec::new();
        }
        if spaced {
            let n = (len / tile).floor().min(MAX_TILES);
            let gap = (len - n * tile) / (n + 1.0);
            let at = |i| gap + i as f64 * (tile + gap);
            return (0..n as usize).map(|i| (at(i), tile)).collect();
        }
        let n = (len / tile).round().clamp(1.0, MAX_TILES);
        (0..n as usize)
            .map(|i| (i as f64 * len / n, len / n))
            .collect()
    };
    let strip = |rect: [f64; 4], tiles: Vec<(Option<usize>, [f64; 4])>| {
        // Points, as numbers a reader can take in.
        let pt = |v: f64| (v / 12.7).round() / 1000.0;
        let (w, h) = (pt(rect[2] - rect[0]), pt(rect[3] - rect[1]));
        let mut used: Vec<usize> = tiles.iter().filter_map(|t| t.0).collect();
        used.sort_unstable();
        used.dedup();
        let defs: String = used.iter().filter_map(|i| symbols[*i].as_deref()).collect();
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{w}pt\" height=\"{h}pt\" viewBox=\"0 0 {w} {h}\"><defs>{defs}</defs>"
        );
        for (n, [x, y, w, h]) in tiles {
            if let Some(n) = n {
                let _ = write!(
                    svg,
                    "<use xlink:href=\"#t{n}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/>",
                    pt(x),
                    pt(y),
                    pt(w),
                    pt(h)
                );
            }
        }
        svg.push_str("</svg>");
        Strip { rect, svg }
    };
    let across = |rect: [f64; 4], first, middle, last| {
        let mut tiles = vec![(side(first), [0.0, 0.0, t, t])];
        for (x, len) in along(w - 2.0 * t, art.tile_w) {
            tiles.push((side(middle), [t + x, 0.0, len, t]));
        }
        tiles.push((side(last), [w - t, 0.0, t, t]));
        strip(rect, tiles)
    };
    let mut out = vec![
        across([0.0, 0.0, w, t], 0, 1, 2),
        across([0.0, h - t, w, h], 6, 5, 4),
    ];
    let inner = h - 2.0 * t;
    if inner >= 12_700.0 {
        for (x, s) in [(0.0, 7), (w - t, 3)] {
            let tiles = along(inner, art.tile_h);
            let tiles = tiles.into_iter().map(|(y, l)| (side(s), [0.0, y, t, l]));
            out.push(strip([x, t, x + t, h - t], tiles.collect()));
        }
    }
    Some(out)
}

/// `svg` with every `#rrggbb` moved from the black-white scale to the one
/// from `ink` to `paper`.
fn recolor(svg: &str, ink: [u8; 3], paper: [u8; 3]) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(i) = rest.find("\"#") {
        let (before, from) = rest.split_at(i + 2);
        out.push_str(before);
        let hex = from
            .get(..6)
            .filter(|_| from.as_bytes().get(6) == Some(&b'"'));
        match hex.and_then(|h| u32::from_str_radix(h, 16).ok()) {
            Some(v) => {
                let [_, r, g, b] = v.to_be_bytes();
                let light = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0;
                for (i, p) in ink.iter().zip(paper) {
                    let v = *i as f32 + (p as f32 - *i as f32) * light;
                    let _ = write!(out, "{:02x}", v.round() as u8);
                }
                rest = &from[6..];
            }
            None => rest = from,
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_run_from_ink_to_paper() {
        let s = "<path fill=\"#000000\" stroke=\"#ffffff\"/><use href=\"#t1\"/>";
        assert_eq!(
            recolor(s, [0x10, 0x60, 0], [0xFF, 0xFF, 0xF0]),
            "<path fill=\"#106000\" stroke=\"#fffff0\"/><use href=\"#t1\"/>"
        );
    }

    /// A filled square as a metafile: window 100 × 100.
    fn square() -> Vec<u8> {
        let mut recs: Vec<Vec<u16>> = vec![
            vec![0x020B, 0, 0],
            vec![0x020C, 100, 100],
            // A black brush, selected; a rectangle.
            vec![0x02FC, 0, 0, 0, 0],
            vec![0x012D, 0],
            vec![0x041B, 90, 90, 10, 10],
            vec![0],
        ];
        let mut out: Vec<u16> = vec![1, 9, 0x0300, 0, 0, 1, 8, 0, 0];
        for r in &mut recs {
            let n = r.len() as u16 + 2;
            out.extend([n, 0]);
            out.append(r);
        }
        out.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    #[test]
    fn tiles_fill_every_side_and_long_ones_stretch() {
        let mut art = BorderArt {
            thickness: 10.0,
            tile_w: 20.0,
            tile_h: 1000.0,
            pictures: vec![square()],
            sides: vec![0; 8],
        };
        let pt = 12_700.0;
        let size = (120.0 * pt, 70.0 * pt);
        let s = strips(&art, size, 10.0 * pt, false, None).unwrap();
        assert_eq!(s.len(), 4);
        // 100 pt between the corners: five tiles of 20.
        assert_eq!(s[0].svg.matches("<use").count(), 7);
        assert!(
            s[0].svg
                .contains("x=\"30\" y=\"0\" width=\"20\" height=\"10\"")
        );
        // A tile longer than the side is one, stretched to it.
        assert_eq!(s[2].svg.matches("<use").count(), 1);
        assert_eq!(s[3].rect, [110.0 * pt, 10.0 * pt, 120.0 * pt, 60.0 * pt]);
        assert!(kantor_metafile::svg_to_png(s[0].svg.as_bytes(), 200).is_some());
        // Too small a box, or art without pictures.
        assert!(strips(&art, (15.0 * pt, 70.0 * pt), 10.0 * pt, false, None).is_none());
        art.pictures.clear();
        assert!(strips(&art, size, 10.0 * pt, false, None).is_none());
    }
}
