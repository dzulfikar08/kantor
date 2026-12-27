//! Story text: resolved paragraphs, and their flow through columns, around
//! objects and along chains of linked text boxes. A slide's text boxes
//! have none of these, so each part of a story gets the text that fits it.

use std::ops::Range;

use docs_engine::Rgb;

use super::escher::Rect;
use crate::model::{Align, Anchor, EMU_PER_PX};
use crate::render::{LineSpacing, RenderMarker, RenderPara, RenderRun, RenderText};

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Run {
    pub text: String,
    pub size_pt: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub color: [u8; 3],
    pub font: String,
    pub script: u32,
    pub caps: bool,
    pub small_caps: bool,
    pub page_number: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Bullet {
    Char(char),
    /// DrawingML scheme, start.
    Number(&'static str, u32),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Par {
    pub runs: Vec<Run>,
    pub align: Align,
    pub line: Option<LineSpacing>,
    pub before_pt: f32,
    pub after_pt: f32,
    pub left_pt: f32,
    pub first_pt: f32,
    pub bullet: Option<Bullet>,
}

impl Par {
    fn len(&self) -> usize {
        self.runs.iter().map(|r| r.text.len()).sum()
    }

    fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    /// The bytes `range` of the paragraph, as one of its own.
    fn part(&self, range: Range<usize>) -> Par {
        let mut at = 0;
        let mut runs = Vec::new();
        for r in &self.runs {
            let (s, e) = (at, at + r.text.len());
            at = e;
            let (a, b) = (range.start.max(s), range.end.min(e));
            if a < b {
                runs.push(Run {
                    text: r.text[a - s..b - s].to_owned(),
                    ..r.clone()
                });
            }
        }
        if runs.is_empty()
            && let Some(r) = self.runs.first()
        {
            runs.push(Run {
                text: String::new(),
                ..r.clone()
            });
        }
        let first = range.start == 0;
        let last = range.end >= self.len();
        Par {
            runs,
            before_pt: if first { self.before_pt } else { 0.0 },
            after_pt: if last { self.after_pt } else { 0.0 },
            // The rest of a paragraph isn't its first line.
            first_pt: if first { self.first_pt } else { 0.0 },
            bullet: self.bullet.clone().filter(|_| first),
            ..self.clone()
        }
    }

    fn scaled(&self, k: f32) -> Par {
        let mut p = self.clone();
        for r in &mut p.runs {
            r.size_pt = (r.size_pt * k * 2.0).round() / 2.0;
        }
        p.before_pt *= k;
        p.after_pt *= k;
        if let Some(LineSpacing::Points(v)) = &mut p.line {
            *v *= k;
        }
        p
    }

    fn render(&self) -> RenderPara {
        let run = |r: &Run, range| RenderRun {
            range,
            size_pt: r.size_pt,
            bold: r.bold,
            italic: r.italic,
            underline: r.underline,
            strike: false,
            color: Rgb(r.color),
            font: r.font.clone(),
            ea_font: None,
            lang: None,
        };
        let mut at = 0;
        let runs: Vec<RenderRun> = self
            .runs
            .iter()
            .map(|r| {
                at += r.text.len();
                run(r, at - r.text.len()..at)
            })
            .collect();
        let base = self.runs.first().map(|r| run(r, 0..0));
        let base = base.unwrap_or(RenderRun {
            range: 0..0,
            size_pt: 10.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            color: Rgb([0, 0, 0]),
            font: "Arial".into(),
            ea_font: None,
            lang: None,
        });
        RenderPara {
            text: self.text(),
            align: self.align,
            level: 0,
            marker: self.bullet.as_ref().map(|_| RenderMarker {
                text: "•".into(),
                size_pt: base.size_pt,
                color: base.color,
                font: base.font.clone(),
                bold: false,
                italic: false,
            }),
            runs,
            base,
            indent_pt: self.left_pt,
            first_line_pt: self.first_pt,
            space_before_pt: self.before_pt,
            space_after_pt: self.after_pt,
            line: self.line,
            maths: Vec::new(),
        }
    }
}

/// The height (EMU) of `paras` laid out `width` EMU wide.
fn height(paras: &[Par], width: f64) -> f64 {
    if paras.is_empty() {
        return 0.0;
    }
    let mut paras: Vec<RenderPara> = paras.iter().map(Par::render).collect();
    // Space after the last line may stick out.
    if let Some(l) = paras.last_mut() {
        l.space_after_pt = 0.0;
    }
    let t = RenderText {
        paras,
        insets: [0; 4],
        anchor: Anchor::Top,
        wrap: true,
        prompt: false,
        vert: crate::frame::Vert::Horz,
    };
    let px = EMU_PER_PX as f64;
    crate::smartart_fit::measure(&t, (width / px).max(1.0) as f32).0 as f64 * px
}

/// Rounding and a line's empty descent may stick out this much (EMU).
const SLACK: f64 = 19_050.0;

/// The text that fits each of `frames` in turn, and what's left over.
pub(super) fn flow(story: &[Par], frames: &[Rect]) -> (Vec<Vec<Par>>, Vec<Par>) {
    let mut rest: Vec<Par> = story.to_vec();
    let mut out = Vec::with_capacity(frames.len());
    for f in frames {
        let (w, h) = (f[2] - f[0], f[3] - f[1] + SLACK);
        // Empty paragraphs aren't carried to the top of the next frame.
        if !out.is_empty() {
            let blank = rest.iter().take_while(|p| p.len() == 0).count();
            rest.drain(..blank);
        }
        let fits = |ps: &[Par]| height(ps, w) <= h;
        // How many whole paragraphs fit.
        let (mut lo, mut hi) = (0, rest.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if fits(&rest[..mid]) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let mut here: Vec<Par> = rest.drain(..lo).collect();
        // Then as many words of the next as fit.
        if let Some(p) = rest.first().filter(|p| p.len() > 0) {
            let text = p.text();
            let cuts: Vec<usize> = text
                .char_indices()
                .filter(|(_, c)| c.is_whitespace() || *c == '-')
                .map(|(i, c)| i + c.len_utf8())
                .filter(|i| *i < text.len())
                .collect();
            let (mut lo, mut hi) = (0, cuts.len());
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                here.push(p.part(0..cuts[mid - 1]));
                if fits(&here) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
                here.pop();
            }
            if lo > 0 {
                let cut = cuts[lo - 1];
                let (a, b) = (p.part(0..cut), p.part(cut..text.len()));
                here.push(a);
                rest[0] = b;
            }
        }
        out.push(here);
    }
    if rest.iter().all(|p| p.text().trim().is_empty()) {
        rest.clear();
    }
    (out, rest)
}

/// [`flow`], with the text a little smaller when it doesn't fit: a font
/// that isn't installed is replaced by one that may be wider.
pub(super) fn fit(story: &[Par], frames: &[Rect]) -> (Vec<Vec<Par>>, Vec<Par>) {
    let first = flow(story, frames);
    if first.1.is_empty() {
        return first;
    }
    for k in [0.95, 0.9, 0.85, 0.8, 0.75, 0.7] {
        let small: Vec<Par> = story.iter().map(|p| p.scaled(k)).collect();
        let (parts, rest) = flow(&small, frames);
        if rest.is_empty() {
            return (parts, rest);
        }
    }
    first
}

/// Where text goes in `area`: its columns, less the bands `blocks` take
/// (the widest free stretch beside an object).
pub(super) fn frames(area: Rect, columns: usize, gap: f64, blocks: &[Rect]) -> Vec<Rect> {
    let [l, t, r, b] = area;
    let n = columns.clamp(1, 63);
    let w = (r - l - gap * (n - 1) as f64) / n as f64;
    let mut out = Vec::new();
    for i in 0..n {
        let x = l + i as f64 * (w + gap);
        let col = [x, t, x + w, b];
        let hits: Vec<&Rect> = blocks
            .iter()
            .filter(|k| k[0] < col[2] && k[2] > col[0] && k[1] < b && k[3] > t)
            .collect();
        let mut ys: Vec<f64> = hits
            .iter()
            .flat_map(|k| [k[1], k[3]])
            .filter(|y| *y > t && *y < b)
            .chain([t, b])
            .collect();
        ys.sort_by(f64::total_cmp);
        let mut bands: Vec<Rect> = Vec::new();
        for y in ys.windows(2) {
            let mid = (y[0] + y[1]) / 2.0;
            let mut taken: Vec<(f64, f64)> = hits
                .iter()
                .filter(|k| k[1] < mid && k[3] > mid)
                .map(|k| (k[0], k[2]))
                .collect();
            taken.sort_by(|a, b| a.0.total_cmp(&b.0));
            taken.push((col[2], col[2]));
            let (mut from, mut best) = (col[0], (0.0, 0.0));
            for (a, z) in taken {
                if a - from > best.1 - best.0 {
                    best = (from, a);
                }
                from = from.max(z);
            }
            // Too narrow for words.
            if best.1 - best.0 < (w / 4.0).min(457_200.0) {
                continue;
            }
            match bands.last_mut() {
                Some(p) if p[3] == y[0] && p[0] == best.0 && p[2] == best.1 => p[3] = y[1],
                _ => bands.push([best.0, y[0], best.1, y[1]]),
            }
        }
        // A sliver holds no line.
        bands.retain(|f| f[3] - f[1] > 100_000.0);
        out.extend(bands);
    }
    if out.is_empty() {
        out.push(area);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn par(text: &str) -> Par {
        Par {
            runs: vec![Run {
                text: text.into(),
                size_pt: 12.0,
                bold: false,
                italic: false,
                underline: false,
                color: [0; 3],
                font: "Arial".into(),
                script: 0,
                caps: false,
                small_caps: false,
                page_number: false,
            }],
            align: Align::Left,
            line: None,
            before_pt: 0.0,
            after_pt: 0.0,
            left_pt: 0.0,
            first_pt: 0.0,
            bullet: None,
        }
    }

    #[test]
    fn a_story_runs_through_linked_boxes_once() {
        let words: Vec<String> = (0..200).map(|i| format!("word{i}")).collect();
        let story = [par(&words[..120].join(" ")), par(&words[120..].join(" "))];
        let f = [0.0, 0.0, 1_828_800.0, 1_371_600.0];
        let (parts, rest) = flow(&story, &[f, f, f]);
        let text = |ps: &[Par]| ps.iter().map(|p| p.text()).collect::<Vec<_>>().join(" ");
        let mut all: Vec<String> = parts.iter().map(|p| text(p)).collect();
        assert!(all.iter().all(|t| !t.is_empty()));
        all.push(text(&rest));
        let got = all.join(" ");
        assert_eq!(got.split_whitespace().collect::<Vec<_>>(), words);
    }

    #[test]
    fn text_keeps_clear_of_objects() {
        let area = [0.0, 0.0, 3_000_000.0, 6_000_000.0];
        // Across the whole column: above and below it.
        let across = [-10.0, 2_000_000.0, 3_000_010.0, 3_000_000.0];
        assert_eq!(
            frames(area, 1, 0.0, &[across]),
            vec![
                [0.0, 0.0, 3_000_000.0, 2_000_000.0],
                [0.0, 3_000_000.0, 3_000_000.0, 6_000_000.0]
            ]
        );
        // At its right: narrower beside it.
        let right = [2_000_000.0, -10.0, 4_000_000.0, 1_000_000.0];
        assert_eq!(
            frames(area, 1, 0.0, &[right]),
            vec![
                [0.0, 0.0, 2_000_000.0, 1_000_000.0],
                [0.0, 1_000_000.0, 3_000_000.0, 6_000_000.0]
            ]
        );
        assert_eq!(frames(area, 3, 0.0, &[]).len(), 3);
    }
}
