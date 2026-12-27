//! WordArt: text bent into a shape (`a:prstTxWarp`). The text is laid out
//! on its natural lines, its glyph outlines are taken from the fonts, and
//! their points are moved: either stretched between a top and a bottom
//! curve across the shape, or set along a path (arches and circles). The
//! presets' default adjustments are used.

use docs_layout::parley::FontData;
use skrifa::instance::{LocationRef, NormalizedCoord, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::FontRef;
use skrifa::{GlyphId, MetadataProvider as _};

use crate::geom::{P, Path, Seg, p};
use crate::{Rgba, TextRun};

/// The letters of one colour.
pub struct Letters {
    pub path: Path,
    pub color: Rgba,
}

struct Pen {
    path: Path,
    at: P,
    /// Horizontal shift per unit of height (synthetic italics).
    skew: f32,
}

impl Pen {
    fn p(&self, x: f32, y: f32) -> P {
        p(self.at.x + x + y * self.skew, self.at.y - y)
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.p(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.p(x, y));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.path.quad_to(self.p(cx, cy), self.p(x, y));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.path
            .cubic_to(self.p(ax, ay), self.p(bx, by), self.p(x, y));
    }
    fn close(&mut self) {
        self.path.close();
    }
}

fn glyph(font: &FontData, run: &docs_layout::GlyphRun, id: u32, at: P) -> Option<Path> {
    let face = FontRef::from_index(font.data.data(), font.index).ok()?;
    let coords: Vec<NormalizedCoord> = run
        .normalized_coords
        .iter()
        .map(|c| NormalizedCoord::from_bits(*c))
        .collect();
    let outline = face.outline_glyphs().get(GlyphId::new(id))?;
    let mut pen = Pen {
        path: Path::default(),
        at,
        skew: run.skew_deg.map_or(0.0, |d| d.to_radians().tan()),
    };
    let how = DrawSettings::unhinted(Size::new(run.font_size), LocationRef::new(&coords));
    outline.draw(how, &mut pen).ok()?;
    Some(pen.path)
}

/// `path` with every curve cut into short pieces, so that a warp bends it,
/// and its points moved by `f`.
fn bent(path: &Path, step: f32, f: &impl Fn(P) -> P) -> Path {
    let mut out = Path::default();
    let mut cur = P::default();
    let mut start = P::default();
    let mix = |a: P, b: P, t: f32| a.scale(1.0 - t).plus(b.scale(t));
    let n = |len: f32| ((len / step).ceil() as usize).clamp(1, 64);
    for s in &path.segs {
        match *s {
            Seg::Move(q) => {
                out.move_to(f(q));
                (cur, start) = (q, q);
            }
            Seg::Line(q) => {
                let k = n(q.minus(cur).len());
                for i in 1..=k {
                    out.line_to(f(mix(cur, q, i as f32 / k as f32)));
                }
                cur = q;
            }
            Seg::Quad(c, q) => {
                let k = n(c.minus(cur).len() + q.minus(c).len()).max(4);
                for i in 1..=k {
                    let t = i as f32 / k as f32;
                    out.line_to(f(mix(mix(cur, c, t), mix(c, q, t), t)));
                }
                cur = q;
            }
            Seg::Cubic(a, b, q) => {
                let k = n(a.minus(cur).len() + b.minus(a).len() + q.minus(b).len()).max(4);
                for i in 1..=k {
                    let t = i as f32 / k as f32;
                    let (x, y, z) = (mix(cur, a, t), mix(a, b, t), mix(b, q, t));
                    out.line_to(f(mix(mix(x, y, t), mix(y, z, t), t)));
                }
                cur = q;
            }
            Seg::Close => {
                let k = n(start.minus(cur).len());
                for i in 1..k {
                    out.line_to(f(mix(cur, start, i as f32 / k as f32)));
                }
                out.close();
                cur = start;
            }
        }
    }
    out
}

fn points(path: &Path) -> impl Iterator<Item = P> + '_ {
    path.segs.iter().flat_map(|s| match *s {
        Seg::Move(q) | Seg::Line(q) => vec![q],
        Seg::Quad(a, q) => vec![a, q],
        Seg::Cubic(a, b, q) => vec![a, b, q],
        Seg::Close => vec![],
    })
}

/// Where the top and bottom of the text are at `u` (0..1) across the
/// shape, as fractions of its height.
fn envelope(warp: &str, u: f32) -> (f32, f32) {
    // 0 at the sides, 1 in the middle: a tent and a bow.
    let tent = 1.0 - (2.0 * u - 1.0).abs();
    let bow = (std::f32::consts::PI * u).sin();
    let wave = (std::f32::consts::TAU * u).sin();
    match warp {
        "textTriangle" => (0.5 - 0.5 * tent, 1.0),
        "textTriangleInverted" => (0.0, 0.5 + 0.5 * tent),
        "textChevron" => (0.25 - 0.25 * tent, 1.0 - 0.25 * tent),
        "textChevronInverted" => (0.25 * tent, 0.75 + 0.25 * tent),
        "textStop" => {
            let k = (tent * 2.0).min(1.0) * 0.25;
            (0.25 - k, 0.75 + k)
        }
        "textCurveUp" => (0.46 * (1.0 - u) * (1.0 - u), 1.0 - 0.35 * u),
        "textCurveDown" => (0.46 * u * u, 1.0 - 0.35 * (1.0 - u)),
        "textCanUp" => (0.14 * bow, 0.86 + 0.14 * bow),
        "textCanDown" => (0.14 - 0.14 * bow, 1.0 - 0.14 * bow),
        "textWave1" => (0.125 - 0.125 * wave, 0.875 - 0.125 * wave),
        "textWave2" => (0.125 + 0.125 * wave, 0.875 + 0.125 * wave),
        "textDoubleWave1" => {
            let w = (2.0 * std::f32::consts::TAU * u).sin() * 0.0625;
            (0.0625 - w, 0.9375 - w)
        }
        "textWave4" => {
            let w = (2.0 * std::f32::consts::TAU * u).sin() * 0.0625;
            (0.0625 + w, 0.9375 + w)
        }
        "textInflate" => (0.1875 * (1.0 - bow), 1.0 - 0.1875 * (1.0 - bow)),
        "textDeflate" => (0.1875 * bow, 1.0 - 0.1875 * bow),
        "textInflateBottom" => (0.0, 0.625 + 0.375 * bow),
        "textDeflateBottom" => (0.0, 1.0 - 0.5 * bow),
        "textInflateTop" => (0.375 * (1.0 - bow), 1.0),
        "textDeflateTop" => (0.5 * bow, 1.0),
        "textFadeRight" => (0.333 * u, 1.0 - 0.333 * u),
        "textFadeLeft" => (0.333 * (1.0 - u), 1.0 - 0.333 * (1.0 - u)),
        "textSlantUp" => (0.556 * (1.0 - u), 1.0 - 0.556 * u),
        "textSlantDown" => (0.444 * u, 0.556 + 0.444 * u),
        "textCascadeUp" => (0.556 * (1.0 - u), 1.0),
        "textCascadeDown" => (0.0, 0.444 + 0.556 * u),
        _ => (0.0, 1.0),
    }
}

/// The path text runs along: an arc of the ellipse in a `w` × `h` box,
/// from an angle through a sweep (degrees clockwise, 0 = right).
fn arc(warp: &str) -> Option<(f32, f32)> {
    Some(match warp {
        "textArchUp" | "textArchUpPour" => (180.0, 180.0),
        "textArchDown" | "textArchDownPour" => (180.0, -180.0),
        "textCircle" | "textCirclePour" | "textButton" | "textButtonPour" => (180.0, 359.0),
        _ => return None,
    })
}

/// The glyph outlines of `runs` (laid out unwrapped) bent into `warp`
/// filling a `w` × `h` box.
pub fn bend(runs: &[TextRun], warp: &str, w: f32, h: f32) -> Vec<Letters> {
    // Each glyph's outline, colour, pen position, advance and baseline.
    let mut glyphs = Vec::new();
    for r in runs {
        for g in &r.run.glyphs {
            let path = glyph(&r.run.font, &r.run, g.id, p(g.x, g.y));
            glyphs.push((path.unwrap_or_default(), r.run.color, g.x, g.advance, g.y));
        }
    }
    let left = glyphs.iter().map(|g| g.2).fold(f32::INFINITY, f32::min);
    let right = glyphs
        .iter()
        .map(|g| g.2 + g.3)
        .fold(f32::NEG_INFINITY, f32::max);
    let (mut top, mut bottom) = (f32::INFINITY, f32::NEG_INFINITY);
    for q in glyphs.iter().flat_map(|g| points(&g.0)) {
        top = top.min(q.y);
        bottom = bottom.max(q.y);
    }
    if !(right > left && bottom > top && w > 0.0 && h > 0.0) {
        return Vec::new();
    }
    let step = ((right - left) / 200.0).max(0.2);
    let mut out: Vec<Letters> = Vec::new();
    let mut add = |path: Path, color: Rgba| match out.last_mut() {
        Some(l) if l.color == color => l.path.segs.extend(path.segs),
        _ => out.push(Letters { path, color }),
    };
    let Some((from, sweep)) = arc(warp) else {
        for (path, color, ..) in &glyphs {
            let path = bent(path, step, &|q| {
                let u = (q.x - left) / (right - left);
                let v = (q.y - top) / (bottom - top);
                let (a, b) = envelope(warp, u);
                // Narrower at the top or the bottom.
                let side = match warp {
                    "textFadeUp" => 0.333 * (1.0 - v),
                    "textFadeDown" => 0.333 * v,
                    _ => 0.0,
                };
                p((side + u * (1.0 - 2.0 * side)) * w, (a + (b - a) * v) * h)
            });
            add(path, *color);
        }
        return out;
    };
    // The arc as points with the distance to each.
    let mut line: Vec<(f32, P)> = Vec::new();
    for i in 0..=256 {
        let a = (from + sweep * i as f32 / 256.0).to_radians();
        let q = p(w / 2.0 * (1.0 + a.cos()), h / 2.0 * (1.0 + a.sin()));
        let d = line.last().map_or(0.0, |(d, l)| d + q.minus(*l).len());
        line.push((d, q));
    }
    let length = line.last().map_or(0.0, |l| l.0);
    let place = |d: f32| -> (P, P) {
        let i = line.partition_point(|l| l.0 < d).clamp(1, line.len() - 1);
        let ((da, a), (db, b)) = (line[i - 1], line[i]);
        let dir = b.minus(a).unit();
        let t = if db > da { d - da } else { 0.0 };
        (a.plus(dir.scale(t)), dir)
    };
    // The text's length becomes the arc's.
    let k = length / (right - left);
    let base = glyphs.iter().map(|g| g.4).fold(f32::NEG_INFINITY, f32::max);
    for (path, color, x, adv, _) in &glyphs {
        // Each letter stands upright on the arc at its middle.
        let mid = x + adv / 2.0;
        let (at, dir) = place((mid - left) * k);
        let path = bent(path, step.max(1.0), &|q| {
            let (dx, dy) = ((q.x - mid) * k, (q.y - base) * k);
            p(
                at.x + dir.x * dx - dir.y * dy,
                at.y + dir.y * dx + dir.x * dy,
            )
        });
        add(path, *color);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelopes_stay_in_the_shape() {
        for w in [
            "textPlain",
            "textStop",
            "textTriangle",
            "textChevron",
            "textCurveUp",
            "textCurveDown",
            "textCanUp",
            "textWave1",
            "textWave2",
            "textDoubleWave1",
            "textInflate",
            "textDeflate",
            "textSlantUp",
            "textSlantDown",
            "textCascadeUp",
            "textCascadeDown",
        ] {
            for i in 0..=20 {
                let (a, b) = envelope(w, i as f32 / 20.0);
                assert!(a >= -1e-4 && b <= 1.0001 && a < b, "{w} {i}: {a} {b}");
            }
        }
    }
}
