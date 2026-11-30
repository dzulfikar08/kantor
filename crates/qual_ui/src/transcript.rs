//! The transcript: paragraphs shaped with GPUI's text system (soft wrap),
//! line numbers in the gutter, coded text tinted, the selection, and the
//! coding stripes in the right margin (one lane per overlapping segment,
//! the code's name beside each stripe's start), as NVivo and MAXQDA show
//! them.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::*;
use qual_engine::{Id, Project};

/// Gutter (line numbers) and stripe margin widths.
pub const GUTTER: f32 = 44.;
pub const LANE: f32 = 9.;
pub const LABELS: f32 = 128.;
pub const PAD_TOP: f32 = 16.;
pub const PARA_GAP: f32 = 0.45;

/// One paragraph, shaped.
pub struct Para {
    /// Byte range in the source text (without its `\n`).
    pub range: Range<usize>,
    /// Top, relative to the content's top.
    pub y: Pixels,
    /// Its line height (headings are larger).
    pub lh: Pixels,
    /// A PDF page starts here (1-based).
    pub page: Option<usize>,
    pub rows: usize,
    pub wrapped: Option<WrappedLine>,
    /// Offsets (in the paragraph) where each visual row starts.
    pub row_starts: Vec<usize>,
}

impl Para {
    fn x_of(&self, i: usize) -> Pixels {
        match &self.wrapped {
            Some(w) => w.unwrapped_layout.x_for_index(i),
            None => px(0.),
        }
    }

    fn row_of(&self, i: usize) -> usize {
        match self.row_starts.binary_search(&i) {
            Ok(r) => r,
            Err(r) => r.saturating_sub(1),
        }
    }

    fn row_end(&self, row: usize) -> usize {
        self.row_starts
            .get(row + 1)
            .copied()
            .unwrap_or(self.range.len())
    }
}

/// A source laid out at a width.
pub struct Layout {
    pub source: Id,
    pub width: Pixels,
    pub size: Pixels,
    pub line_height: Pixels,
    pub fingerprint: String,
    pub paras: Vec<Para>,
    pub height: Pixels,
}

/// The colours a layout needs besides the text's.
#[derive(Clone, Copy)]
pub struct Ink {
    pub text: Hsla,
    /// Timestamps (`[00:12:30]`).
    pub stamp: Hsla,
}

/// The runs of a paragraph: bold, italic, underline from the source's
/// marks, timestamps in their colour.
fn runs(
    src: &qual_engine::Source,
    r: Range<usize>,
    stamps: &[qual_engine::time::Stamp],
    font: &Font,
    ink: Ink,
    heading: bool,
) -> Vec<TextRun> {
    let mut cuts = vec![r.start, r.end];
    for m in &src.marks {
        if m.end > r.start && m.start < r.end {
            cuts.push(m.start.clamp(r.start, r.end));
            cuts.push(m.end.clamp(r.start, r.end));
        }
    }
    for st in stamps {
        if st.end > r.start && st.start < r.end {
            cuts.push(st.start.clamp(r.start, r.end));
            cuts.push(st.end.clamp(r.start, r.end));
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        if a >= b {
            continue;
        }
        let mark = src.marks.iter().find(|m| m.start <= a && b <= m.end);
        let stamp = stamps.iter().any(|st| st.start <= a && b <= st.end);
        let mut f = font.clone();
        if heading || mark.is_some_and(|m| m.bold) {
            f.weight = FontWeight::BOLD;
        }
        if mark.is_some_and(|m| m.italic) {
            f.style = FontStyle::Italic;
        }
        let color = if stamp { ink.stamp } else { ink.text };
        out.push(TextRun {
            len: b - a,
            font: f,
            color,
            background_color: None,
            underline: (mark.is_some_and(|m| m.underline) || stamp).then_some(UnderlineStyle {
                thickness: px(1.),
                color: Some(color),
                wavy: false,
            }),
            strikethrough: None,
        });
    }
    out
}

impl Layout {
    pub fn build(
        p: &Project,
        source: Id,
        width: Pixels,
        size: Pixels,
        font: Font,
        ink: Ink,
        window: &Window,
    ) -> Option<Self> {
        let src = p.source(source)?;
        let line_height = (size * 1.55).round();
        let ts = window.text_system();
        let stamps = qual_engine::time::stamps(&src.text);
        let mut paras = Vec::new();
        let mut y = px(PAD_TOP);
        let mut page_at = 0;
        for r in src.lines() {
            // A PDF page starting at (or inside, for an empty page) this line.
            let mut page = None;
            while page_at < src.pages.len() && src.pages[page_at] <= r.end {
                page = Some(page_at + 1);
                page_at += 1;
            }
            if page.is_some() && !paras.is_empty() {
                y += line_height;
            }
            let heading = src
                .marks
                .iter()
                .find(|m| m.start <= r.start && r.start < m.end.max(m.start + 1))
                .map_or(0, |m| m.heading);
            let psize = match heading {
                0 => size,
                1 => (size * 1.3).round(),
                2 => (size * 1.18).round(),
                _ => (size * 1.08).round(),
            };
            let lh = (psize * 1.55).round();
            let gap = (lh * PARA_GAP).round();
            // Tabs (table rows, typed indents) as spaces: one byte each, so
            // offsets stay the text's.
            let display: String = src.text[r.clone()]
                .chars()
                .map(|c| if c == '\t' { ' ' } else { c })
                .collect();
            let wrapped = if display.is_empty() {
                None
            } else {
                let runs = runs(src, r.clone(), &stamps, &font, ink, heading > 0);
                ts.shape_text(display.into(), psize, &runs, Some(width.max(px(80.))), None)
                    .ok()
                    .and_then(|v| v.into_iter().next())
            };
            let row_starts: Vec<usize> = match &wrapped {
                Some(w) => std::iter::once(0)
                    .chain(
                        w.wrap_boundaries
                            .iter()
                            .map(|b| w.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix].index),
                    )
                    .collect(),
                None => vec![0],
            };
            let rows = row_starts.len().max(1);
            paras.push(Para {
                range: r,
                y,
                lh,
                page,
                rows,
                wrapped,
                row_starts,
            });
            y += lh * rows as f32 + gap;
        }
        Some(Self {
            source,
            width,
            size,
            line_height,
            fingerprint: src.fingerprint.clone(),
            paras,
            height: y + px(PAD_TOP),
        })
    }

    fn para_at_y(&self, y: Pixels) -> usize {
        let i = self.paras.partition_point(|p| p.y <= y);
        i.saturating_sub(1)
    }

    fn para_of(&self, at: usize) -> usize {
        let i = self.paras.partition_point(|p| p.range.start <= at);
        i.saturating_sub(1)
    }

    /// The text offset nearest to a point (content coordinates: x from the
    /// text's left, y from the content's top).
    pub fn hit(&self, pt: Point<Pixels>) -> usize {
        let Some(first) = self.paras.first() else {
            return 0;
        };
        if pt.y < first.y {
            return 0;
        }
        let p = &self.paras[self.para_at_y(pt.y)];
        let Some(w) = &p.wrapped else {
            return p.range.start;
        };
        let row = (((pt.y - p.y) / p.lh).floor().max(0.) as usize).min(p.rows - 1);
        if pt.y >= p.y + p.lh * p.rows as f32 {
            // In the gap below the paragraph: its end.
            return p.range.end;
        }
        let start = p.row_starts[row];
        let end = p.row_end(row);
        let x = pt.x.max(px(0.)) + p.x_of(start);
        let mut i = w.unwrapped_layout.closest_index_for_x(x).clamp(start, end);
        if row + 1 < p.rows && i >= end {
            // The end of a wrapped row is the next row's start.
            i = end.saturating_sub(1).max(start);
            while i > start && !w.text.is_char_boundary(i) {
                i -= 1;
            }
        }
        p.range.start + i
    }

    /// Rectangles covering `r` (content coordinates, x from the text's
    /// left).
    pub fn rects(&self, r: Range<usize>) -> Vec<Bounds<Pixels>> {
        let mut out = Vec::new();
        if r.start >= r.end {
            return out;
        }
        let first = self.para_of(r.start);
        for p in &self.paras[first..] {
            if p.range.start > r.end || (p.range.start == r.end && r.end > r.start) {
                break;
            }
            let a = r.start.max(p.range.start) - p.range.start;
            let b = r.end.min(p.range.end) - p.range.start;
            if p.wrapped.is_none() || a > b {
                continue;
            }
            for row in 0..p.rows {
                let (rs, re) = (p.row_starts[row], p.row_end(row));
                let (s, e) = (a.max(rs), b.min(re));
                if s >= e {
                    continue;
                }
                let x0 = p.x_of(s) - p.x_of(rs);
                let x1 = p.x_of(e) - p.x_of(rs);
                let y = p.y + p.lh * row as f32;
                if x1 > x0 {
                    out.push(Bounds::new(point(x0, y), size(x1 - x0, p.lh)));
                }
            }
        }
        out
    }

    /// Top and bottom of the rows `r` covers.
    pub fn y_span(&self, r: Range<usize>) -> (Pixels, Pixels) {
        let row_top = |at: usize, end: bool| {
            let p = &self.paras[self.para_of(at)];
            let local = at.saturating_sub(p.range.start).min(p.range.len());
            let mut row = p.row_of(local);
            if end && row > 0 && p.row_starts.get(row) == Some(&local) {
                row -= 1;
            }
            (p.y + p.lh * row as f32, p.lh)
        };
        if self.paras.is_empty() {
            return (px(0.), px(0.));
        }
        let (top, lh) = row_top(r.start, false);
        let (end, end_lh) = row_top(r.end, true);
        let bottom = end + end_lh;
        (top, bottom.max(top + lh))
    }

    /// The top of the paragraph holding `at`.
    pub fn y_of(&self, at: usize) -> Pixels {
        self.y_span(at..at).0
    }
}

/// A coding stripe: one segment in one lane.
#[derive(Clone)]
pub struct Stripe {
    pub segment: Id,
    pub code: Id,
    pub lane: usize,
    pub top: Pixels,
    pub bottom: Pixels,
    pub color: Hsla,
    pub label: SharedString,
}

/// Lanes for the segments of a source: a segment takes the first lane
/// free at its top (greedy interval colouring), so overlapping segments
/// sit side by side.
pub fn stripes(
    p: &Project,
    layout: &Layout,
    color_of: &dyn Fn(Id) -> Hsla,
    hidden: &dyn Fn(Id) -> bool,
) -> Vec<Stripe> {
    let mut segs: Vec<(Pixels, Pixels, Id, Id)> = p
        .segments
        .iter()
        .filter(|s| s.source == layout.source && s.is_text() && !hidden(s.code))
        .map(|s| {
            let (a, b) = layout.y_span(s.range());
            (a, b, s.id, s.code)
        })
        .collect();
    segs.sort_by(|a, b| {
        a.0.partial_cmp(&b.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    let mut lane_end: Vec<Pixels> = Vec::new();
    let mut out = Vec::new();
    for (top, bottom, seg, code) in segs {
        let lane = match lane_end.iter().position(|&e| e <= top) {
            Some(l) => l,
            None => {
                lane_end.push(px(0.));
                lane_end.len() - 1
            }
        };
        lane_end[lane] = bottom + px(2.);
        out.push(Stripe {
            segment: seg,
            code,
            lane,
            top,
            bottom,
            color: color_of(code),
            label: p
                .code(code)
                .map(|c| c.name.clone())
                .unwrap_or_default()
                .into(),
        });
    }
    out
}

/// Labels beside the stripes: the code's name at its stripe's top, moved
/// down when it would cover the one above.
pub fn label_positions(stripes: &[Stripe], line_height: Pixels) -> Vec<(usize, Pixels)> {
    let mut order: Vec<usize> = (0..stripes.len()).collect();
    order.sort_by(|&a, &b| {
        stripes[a]
            .top
            .partial_cmp(&stripes[b].top)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(stripes[a].lane.cmp(&stripes[b].lane))
    });
    let step = (line_height * 0.8).max(px(13.));
    let mut next = px(f32::MIN);
    let mut out = Vec::new();
    for i in order {
        let y = stripes[i].top.max(next);
        // Past the stripe's end: no room for a label.
        if y > stripes[i].bottom {
            continue;
        }
        out.push((i, y));
        next = y + step;
    }
    out
}

/// Everything the paint pass needs, taken from the view.
pub struct Frame {
    pub layout: Rc<Layout>,
    pub scroll: Pixels,
    pub selection: Option<Range<usize>>,
    /// Tinted coded text: (range, colour).
    pub tints: Vec<(Range<usize>, Hsla)>,
    /// Text of the segment or code in focus, outlined.
    pub focus: Vec<Range<usize>>,
    pub stripes: Vec<Stripe>,
    pub active_segment: Option<Id>,
    pub active_code: Option<Id>,
    pub font: Font,
    pub fg: Hsla,
    pub dim: Hsla,
    pub selection_color: Hsla,
    pub focus_color: Hsla,
    pub rule: Hsla,
    pub paper: Hsla,
    pub lanes: usize,
    /// Suggested codes waiting for the user: (range, colour).
    pub suggestions: Vec<(Range<usize>, Hsla)>,
    /// "p." / "hlm." before PDF page numbers.
    pub page_word: &'static str,
}

/// Where the text column starts and how wide it is in a viewport.
pub fn columns(view_w: Pixels, lanes: usize) -> (Pixels, Pixels) {
    let margin = px(LANE) * lanes.max(1) as f32 + px(LABELS) + px(16.);
    let text_w = (view_w - px(GUTTER) - margin - px(24.)).max(px(160.));
    (px(GUTTER) + px(12.), text_w.min(px(760.)))
}

pub fn paint(f: &Frame, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (left, text_w) = columns(bounds.size.width, f.lanes);
    let origin = bounds.origin;
    let lh = f.layout.line_height;
    let top = f.scroll;
    let bottom = f.scroll + bounds.size.height;
    let to_screen = |b: Bounds<Pixels>| {
        Bounds::new(
            point(origin.x + left + b.origin.x, origin.y + b.origin.y - top),
            b.size,
        )
    };
    window.paint_quad(fill(bounds, f.paper));
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        // Coded text, then the focused segment, then the selection.
        for (r, c) in &f.tints {
            for b in f.layout.rects(r.clone()) {
                if b.origin.y + b.size.height < top || b.origin.y > bottom {
                    continue;
                }
                window.paint_quad(fill(to_screen(b), *c));
            }
        }
        for r in &f.focus {
            for b in f.layout.rects(r.clone()) {
                if b.origin.y + b.size.height < top || b.origin.y > bottom {
                    continue;
                }
                let sb = to_screen(b);
                window.paint_quad(fill(sb, f.focus_color.opacity(0.22)));
                window.paint_quad(fill(
                    Bounds::new(
                        point(sb.origin.x, sb.origin.y + sb.size.height - px(2.)),
                        size(sb.size.width, px(2.)),
                    ),
                    f.focus_color,
                ));
            }
        }
        // Suggested codes: a dotted line under the passage in the code's
        // colour (not coded until accepted).
        for (r, c) in &f.suggestions {
            for b in f.layout.rects(r.clone()) {
                if b.origin.y + b.size.height < top || b.origin.y > bottom {
                    continue;
                }
                let sb = to_screen(b);
                let y = sb.origin.y + sb.size.height - px(2.);
                let mut x = sb.origin.x;
                while x < sb.origin.x + sb.size.width {
                    let w = px(4.).min(sb.origin.x + sb.size.width - x);
                    window.paint_quad(fill(Bounds::new(point(x, y), size(w, px(2.))), *c));
                    x += px(7.);
                }
            }
        }
        if let Some(sel) = &f.selection {
            for b in f.layout.rects(sel.clone()) {
                window.paint_quad(fill(to_screen(b), f.selection_color));
            }
        }
        // Text and line numbers.
        let ts = window.text_system().clone();
        let small = (f.layout.size * 0.8).round();
        for (n, p) in f.layout.paras.iter().enumerate() {
            let h = p.lh * p.rows as f32;
            if p.y + h < top - lh || p.y > bottom {
                continue;
            }
            let y = origin.y + p.y - top;
            // A PDF page's start: a rule and its number above the line.
            if let Some(page) = p.page.filter(|_| n > 0) {
                let ry = y - lh / 2.;
                window.paint_quad(fill(
                    Bounds::new(point(origin.x + left, ry), size(text_w, px(1.))),
                    f.rule,
                ));
                let label: SharedString = format!("{} {page}", f.page_word).into();
                let run = TextRun {
                    len: label.len(),
                    font: f.font.clone(),
                    color: f.dim,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = ts.shape_line(label, small, &[run], None);
                let _ = line.paint(
                    point(origin.x + left + text_w - line.width, ry - small - px(2.)),
                    small,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
            if let Some(w) = &p.wrapped {
                let _ = w.paint(
                    point(origin.x + left, y),
                    p.lh,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
                let label: SharedString = (n + 1).to_string().into();
                let run = TextRun {
                    len: label.len(),
                    font: f.font.clone(),
                    color: f.dim,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = ts.shape_line(label, small, &[run], None);
                let x = origin.x + px(GUTTER) - line.width - px(4.);
                let _ = line.paint(
                    point(x, y + (p.lh - small) / 2. - px(1.)),
                    small,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }
        // The gutter rule and the stripe margin.
        window.paint_quad(fill(
            Bounds::new(
                point(origin.x + px(GUTTER), origin.y),
                size(px(1.), bounds.size.height),
            ),
            f.rule,
        ));
        let lane0 = origin.x + left + text_w + px(18.);
        for s in &f.stripes {
            if s.bottom < top || s.top > bottom {
                continue;
            }
            let active = f.active_segment == Some(s.segment) || f.active_code == Some(s.code);
            let w = if active { px(5.) } else { px(3.) };
            let x = lane0 + px(LANE) * s.lane as f32;
            window.paint_quad(
                fill(
                    Bounds::new(
                        point(x, origin.y + s.top - top + px(2.)),
                        size(w, (s.bottom - s.top - px(4.)).max(px(4.))),
                    ),
                    s.color,
                )
                .corner_radii(Corners::all(px(1.5))),
            );
        }
        let labels_x = lane0 + px(LANE) * f.lanes.max(1) as f32 + px(8.);
        let label_size = (f.layout.size * 0.78).round();
        for (i, y) in label_positions(&f.stripes, lh) {
            let s = &f.stripes[i];
            if y < top - lh || y > bottom {
                continue;
            }
            let active = f.active_segment == Some(s.segment) || f.active_code == Some(s.code);
            let text = truncate(&s.label, 22);
            let run = TextRun {
                len: text.len(),
                font: if active {
                    Font {
                        weight: FontWeight::SEMIBOLD,
                        ..f.font.clone()
                    }
                } else {
                    f.font.clone()
                },
                color: s.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = ts.shape_line(text.into(), label_size, &[run], None);
            let _ = line.paint(
                point(labels_x, origin.y + y - top + px(2.)),
                label_size,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    });
}

/// `s` cut to `n` characters with "…".
pub fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        let mut t: String = s.chars().take(n.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

/// Which stripe (segment) is under a point of the margin, if any
/// (content coordinates).
pub fn stripe_at(
    stripes: &[Stripe],
    view_w: Pixels,
    lanes: usize,
    pt: Point<Pixels>,
    line_height: Pixels,
) -> Option<Id> {
    let (left, text_w) = columns(view_w, lanes);
    let lane0 = left + text_w + px(18.);
    let labels_x = lane0 + px(LANE) * lanes.max(1) as f32 + px(8.);
    if pt.x >= lane0 - px(3.) && pt.x < labels_x {
        let lane = ((pt.x - lane0 + px(3.)) / px(LANE)).floor().max(0.) as usize;
        return stripes
            .iter()
            .find(|s| s.lane == lane && s.top <= pt.y && pt.y <= s.bottom)
            .map(|s| s.segment);
    }
    if pt.x >= labels_x {
        return label_positions(stripes, line_height)
            .into_iter()
            .find(|&(_, y)| y <= pt.y && pt.y <= y + line_height * 0.8)
            .map(|(i, _)| stripes[i].segment);
    }
    None
}
