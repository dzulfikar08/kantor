//! Comparing two versions of a presentation (ADR 0009 §5, Slides).
//!
//! [`compare`] matches the slides of an older and a newer deck and lists
//! what changed:
//!
//! - **Slides** are matched by slide ID (`p:sldId/@id`) first, then the
//!   rest by title and content similarity (Jaccard over word shingles and
//!   picture hashes, at least [`MATCH_THRESHOLD`]). An ID match whose
//!   content has nothing in common is held back (IDs are reused when the
//!   last slide is deleted and a new one added): it is paired only if
//!   nothing else matches either slide and both use the same layout.
//!   Matched slides out of order (not in the longest run kept in order)
//!   are reported as moved; the others as added or removed.
//! - **Shapes** of a matched slide are matched by shape ID
//!   (`p:cNvPr/@id`), then placeholder, name, picture bytes and position;
//!   for each pair: moved, resized or turned (beyond [`MOVE_TOLERANCE`]),
//!   text (a word-level diff per paragraph: paragraphs aligned by an LCS,
//!   words by an LCS), a replaced picture (different bytes), a changed
//!   chart part, and formatting (fill, outline, run formatting when the
//!   text is the same).
//! - Per slide also the layout (by name), background, hidden flag and
//!   speaker notes.
//!
//! [`comparison_deck`] turns a comparison into a presentation: the newer
//! deck with labels on changed and added slides, the removed slides put
//! back where they were (copied from the older deck), and a summary slide
//! first.

use std::collections::{HashMap, HashSet};

use anyhow::bail;
use docs_engine::{LINE_BREAK, Rgb};
use serde::{Deserialize, Serialize};

use crate::author::{
    Autofit, BulletSpec, Color, Element, ElementKind, FillSpec, GeomSpec, LineSpec, ParaSpec,
    RunSpec, RunStyle, ShapeSpec, TextSpec, round_rect_adj,
};
use crate::model::*;
use crate::presentation::{Presentation, Slide};

/// Position and size changes smaller than this are ignored (1 pt).
pub const MOVE_TOLERANCE: Emu = 12_700;

/// The similarity two slides need to be matched by content (0–1).
pub const MATCH_THRESHOLD: f64 = 0.5;

/// Name of the label shapes [`comparison_deck`] adds.
pub const LABEL_NAME: &str = "Kantor Compare Label";

/// Word LCS tables bigger than this are not built (the middle of the two
/// texts is then reported as replaced).
const LCS_CELLS: usize = 4_000_000;

// ── diff types ─────────────────────────────────────────────────────────────

/// What happened to a slide.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideStatus {
    Unchanged,
    /// Matched, and changed or moved.
    Changed,
    Added,
    Removed,
}

/// How two slides were matched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchedBy {
    /// The same slide ID.
    Id,
    /// Title and content similarity.
    Content,
}

/// The comparison of two presentations.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeckDiff {
    /// Slide counts of the older and the newer deck.
    pub old_slides: usize,
    pub new_slides: usize,
    /// Every slide of both decks, aligned: in the newer deck's order, with
    /// removed slides after the slide that preceded them in the older one.
    pub slides: Vec<SlideDiff>,
}

/// An old value and a new one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValueChange {
    pub old: String,
    pub new: String,
}

/// One slide of the comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlideDiff {
    pub status: SlideStatus,
    /// 0-based indices in the older and the newer deck.
    pub old_index: Option<usize>,
    pub new_index: Option<usize>,
    /// `p:sldId/@id` in each deck.
    pub old_id: Option<u32>,
    pub new_id: Option<u32>,
    /// The slide's title (the newer one's, or the older one's if removed).
    pub title: String,
    pub matched_by: Option<MatchedBy>,
    /// Out of order compared with the older deck.
    pub moved: bool,
    /// The layout (by name) changed.
    pub layout: Option<ValueChange>,
    /// The background changed.
    pub background: bool,
    /// The slide was hidden (`Some(true)`) or shown again (`Some(false)`).
    pub hidden: Option<bool>,
    /// Speaker notes changed (one paragraph per line).
    pub notes: Option<TextDiff>,
    /// Shapes added, removed or changed (unchanged ones aren't listed).
    pub shapes: Vec<ShapeDiff>,
}

/// What happened to a shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeStatus {
    Added,
    Removed,
    Changed,
}

/// What a shape is, for the words of a summary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeRole {
    Title,
    /// A text box or a text placeholder.
    Text,
    /// A drawn shape (rectangle, arrow, line...).
    Shape,
    Picture,
    Table,
    Chart,
    SmartArt,
    Group,
    /// Anything else Kantor keeps (ink, embedded objects...).
    Object,
}

/// A shape's box on the slide (EMU; `rot` in 60 000ths of a degree).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bounds {
    pub x: Emu,
    pub y: Emu,
    pub cx: Emu,
    pub cy: Emu,
    pub rot: i32,
}

impl From<Xfrm> for Bounds {
    fn from(x: Xfrm) -> Self {
        Self {
            x: x.x,
            y: x.y,
            cx: x.cx,
            cy: x.cy,
            rot: x.rot,
        }
    }
}

/// One shape of a slide comparison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeDiff {
    pub status: ShapeStatus,
    pub role: ShapeRole,
    /// `p:cNvPr/@name` (the newer one's, unless removed).
    pub name: String,
    pub old_id: Option<u32>,
    pub new_id: Option<u32>,
    /// Indices in the slides' shape lists (z-order).
    pub old_index: Option<usize>,
    pub new_index: Option<usize>,
    /// Where the shape is (inherited positions resolved).
    pub old_box: Option<Bounds>,
    pub new_box: Option<Bounds>,
    pub moved: bool,
    pub resized: bool,
    /// Rotation or flips changed.
    pub turned: bool,
    pub picture_replaced: bool,
    /// A chart's data or formatting (its part) changed.
    pub content_changed: bool,
    /// Fill, outline or text formatting changed.
    pub formatting: bool,
    /// The text changed (tables: one paragraph per row, cells joined by
    /// ` | `; groups and SmartArt: their shapes' paragraphs).
    pub text: Option<TextDiff>,
}

/// A text comparison: the paragraphs that differ.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextDiff {
    pub paras: Vec<ParaDiff>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParaStatus {
    Added,
    Removed,
    Changed,
}

/// A paragraph that differs, as a sequence of word runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParaDiff {
    pub status: ParaStatus,
    pub old_index: Option<usize>,
    pub new_index: Option<usize>,
    pub words: Vec<WordOp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordKind {
    Same,
    Inserted,
    Deleted,
}

/// Consecutive words of one kind, joined by single spaces.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordOp {
    pub kind: WordKind,
    pub text: String,
}

impl TextDiff {
    /// Runs of inserted words, in order.
    pub fn inserted(&self) -> Vec<&str> {
        self.of(WordKind::Inserted)
    }

    /// Runs of deleted words, in order.
    pub fn deleted(&self) -> Vec<&str> {
        self.of(WordKind::Deleted)
    }

    fn of(&self, kind: WordKind) -> Vec<&str> {
        self.paras
            .iter()
            .flat_map(|p| &p.words)
            .filter(|w| w.kind == kind)
            .map(|w| w.text.as_str())
            .collect()
    }
}

impl ShapeDiff {
    fn changed_anything(&self) -> bool {
        self.moved
            || self.resized
            || self.turned
            || self.picture_replaced
            || self.content_changed
            || self.formatting
            || self.text.is_some()
    }
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl SlideDiff {
    /// The slide's number (1-based) in the newer deck, or in the older one
    /// if it was removed.
    pub fn number(&self) -> usize {
        self.new_index.or(self.old_index).map_or(0, |i| i + 1)
    }

    /// What changed, in English (`title text`, `1 picture replaced`...);
    /// a move isn't included (see [`Self::moved`]).
    pub fn what(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.layout.is_some() {
            out.push("layout".to_owned());
        }
        if self.background {
            out.push("background".to_owned());
        }
        match self.hidden {
            Some(true) => out.push("hidden".to_owned()),
            Some(false) => out.push("shown".to_owned()),
            None => {}
        }
        let changed = || {
            self.shapes
                .iter()
                .filter(|s| s.status == ShapeStatus::Changed)
        };
        let n = |f: &dyn Fn(&ShapeDiff) -> bool| changed().filter(|s| f(s)).count();
        if n(&|s| s.role == ShapeRole::Title && s.text.is_some()) > 0 {
            out.push("title text".to_owned());
        }
        let text =
            n(&|s| !matches!(s.role, ShapeRole::Title | ShapeRole::Table) && s.text.is_some());
        if text > 0 {
            out.push(format!("text in {}", count(text, "shape", "shapes")));
        }
        let tables = n(&|s| s.role == ShapeRole::Table && s.text.is_some());
        if tables > 0 {
            out.push(count(tables, "table", "tables"));
        }
        let charts = n(&|s| s.content_changed);
        if charts > 0 {
            out.push(count(charts, "chart", "charts"));
        }
        let pictures = n(&|s| s.picture_replaced);
        if pictures > 0 {
            out.push(format!(
                "{} replaced",
                count(pictures, "picture", "pictures")
            ));
        }
        for (status, verb) in [
            (ShapeStatus::Added, "added"),
            (ShapeStatus::Removed, "removed"),
        ] {
            let (pics, others): (Vec<&ShapeDiff>, Vec<&ShapeDiff>) = self
                .shapes
                .iter()
                .filter(|s| s.status == status)
                .partition(|s| s.role == ShapeRole::Picture);
            if !pics.is_empty() {
                out.push(format!(
                    "{} {verb}",
                    count(pics.len(), "picture", "pictures")
                ));
            }
            if !others.is_empty() {
                out.push(format!("{} {verb}", count(others.len(), "shape", "shapes")));
            }
        }
        for (k, verb) in [
            (n(&|s| s.moved), "moved"),
            (n(&|s| s.resized), "resized"),
            (n(&|s| s.turned), "turned"),
        ] {
            if k > 0 {
                out.push(format!("{} {verb}", count(k, "shape", "shapes")));
            }
        }
        let fmt = n(&|s| s.formatting);
        if fmt > 0 {
            out.push(format!("formatting of {}", count(fmt, "shape", "shapes")));
        }
        if self.notes.is_some() {
            out.push("speaker notes".to_owned());
        }
        out
    }

    /// One line about this slide (empty when unchanged), e.g. `Slide 3
    /// changed (title text, 1 picture replaced)`.
    pub fn line(&self) -> String {
        let n = self.number();
        match self.status {
            SlideStatus::Unchanged => String::new(),
            SlideStatus::Added => format!("Slide {n} added"),
            SlideStatus::Removed => format!("Slide {n} removed"),
            SlideStatus::Changed => {
                let mut what = self.what();
                let was = self.old_index.map_or(0, |i| i + 1);
                if self.moved && what.is_empty() {
                    return format!("Slide {n} moved (was slide {was})");
                }
                if self.moved {
                    what.insert(0, format!("moved from slide {was}"));
                }
                format!("Slide {n} changed ({})", what.join(", "))
            }
        }
    }

    /// The text of the label [`comparison_deck`] puts on the slide.
    pub fn label(&self) -> String {
        match self.status {
            SlideStatus::Unchanged => String::new(),
            SlideStatus::Added => "Added".to_owned(),
            SlideStatus::Removed => format!("Removed (was slide {})", self.number()),
            SlideStatus::Changed => {
                let was = self.old_index.map_or(0, |i| i + 1);
                let what = self.what();
                if what.is_empty() {
                    return format!("Moved from slide {was}");
                }
                let mut s = format!("Changed: {}", what.join(", "));
                if self.moved {
                    s.push_str(&format!("; moved from slide {was}"));
                }
                shorten(&s, 64)
            }
        }
    }
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut t: String = s.chars().take(max - 1).collect();
    t.push('…');
    t
}

impl DeckDiff {
    /// No slide added, removed, moved or changed.
    pub fn is_empty(&self) -> bool {
        self.slides
            .iter()
            .all(|s| s.status == SlideStatus::Unchanged)
    }

    /// The slides that aren't unchanged.
    pub fn changes(&self) -> impl Iterator<Item = &SlideDiff> {
        self.slides
            .iter()
            .filter(|s| s.status != SlideStatus::Unchanged)
    }

    /// One line per added, removed, moved or changed slide.
    pub fn summary_lines(&self) -> Vec<String> {
        self.changes().map(SlideDiff::line).collect()
    }

    /// A one-paragraph English summary, e.g. `Slide 3 changed (title
    /// text, 1 picture replaced); slide 5 added; slide 7 removed`.
    pub fn summary(&self) -> String {
        let lines = self.summary_lines();
        if lines.is_empty() {
            return "No changes".to_owned();
        }
        let mut out = String::new();
        for (i, l) in lines.iter().enumerate() {
            if i == 0 {
                out.push_str(l);
            } else {
                out.push_str("; s");
                out.push_str(&l[1..]);
            }
        }
        out
    }
}

// ── reading the slides ─────────────────────────────────────────────────────

/// FNV-1a: a stable hash of picture and chart bytes.
fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

fn clean(s: &str) -> String {
    s.replace([LINE_BREAK, '\n', '\t'], " ")
}

/// A shape's text as paragraphs (see [`ShapeDiff::text`]); empty when
/// it has none. Slide numbers and dates aren't compared.
fn shape_paras(s: &Shape) -> Vec<String> {
    if s.ph
        .as_ref()
        .is_some_and(|p| matches!(p.ty(), "sldNum" | "dt"))
    {
        return Vec::new();
    }
    let paras: Vec<String> = if let Some(t) = s.table() {
        t.rows
            .iter()
            .map(|r| {
                r.cells
                    .iter()
                    .map(|c| {
                        c.text
                            .as_ref()
                            .map(|t| clean(&t.plain_text()))
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .collect()
    } else if let Some(g) = s.inner_shapes() {
        g.children.iter().flat_map(shape_paras).collect()
    } else {
        s.text
            .as_ref()
            .map(|t| t.paras.iter().map(|p| clean(&p.text)).collect())
            .unwrap_or_default()
    };
    if paras.iter().all(|p| p.trim().is_empty()) {
        Vec::new()
    } else {
        paras
    }
}

fn role(s: &Shape) -> ShapeRole {
    if s.ph.as_ref().is_some_and(Placeholder::is_title) {
        return ShapeRole::Title;
    }
    match &s.kind {
        ShapeKind::Picture { .. } => ShapeRole::Picture,
        ShapeKind::Shape { text_box, .. } => {
            if *text_box || s.ph.is_some() {
                ShapeRole::Text
            } else {
                ShapeRole::Shape
            }
        }
        ShapeKind::Other { .. } => {
            if s.table().is_some() {
                ShapeRole::Table
            } else if s.is_chart() {
                ShapeRole::Chart
            } else if s.is_smartart() {
                ShapeRole::SmartArt
            } else if s.is_group() {
                ShapeRole::Group
            } else {
                ShapeRole::Object
            }
        }
    }
}

struct ShapeInfo<'a> {
    shape: &'a Shape,
    role: ShapeRole,
    xfrm: Option<Xfrm>,
    paras: Vec<String>,
    picture: Option<u64>,
    chart: Option<u64>,
}

struct SlideInfo<'a> {
    slide: &'a Slide,
    title: String,
    layout: String,
    tokens: HashSet<String>,
    shapes: Vec<ShapeInfo<'a>>,
    notes: Vec<String>,
}

fn words(s: &str) -> impl Iterator<Item = String> + '_ {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

fn slide_info(p: &Presentation, i: usize) -> SlideInfo<'_> {
    let slide = p.slide(i);
    let mut parts: HashMap<String, Option<u64>> = HashMap::new();
    let mut hash = |part: &str| {
        *parts
            .entry(part.to_owned())
            .or_insert_with(|| p.part_bytes(part).map(|b| fnv(&b)))
    };
    let shapes: Vec<ShapeInfo> = slide
        .shapes
        .iter()
        .map(|s| ShapeInfo {
            shape: s,
            role: role(s),
            xfrm: p.effective_xfrm(i, s),
            paras: shape_paras(s),
            picture: match &s.kind {
                ShapeKind::Picture {
                    part: Some(part), ..
                } => hash(part.as_str()),
                _ => None,
            },
            chart: s.chart_part().and_then(&mut hash),
        })
        .collect();
    let title = shapes
        .iter()
        .find(|s| s.role == ShapeRole::Title)
        .map(|s| s.paras.join(" ").trim().to_owned())
        .unwrap_or_default();
    let mut tokens = HashSet::new();
    for s in &shapes {
        for para in &s.paras {
            let w: Vec<String> = words(para).collect();
            for pair in w.windows(2) {
                tokens.insert(format!("{} {}", pair[0], pair[1]));
            }
            tokens.extend(w);
        }
        if let Some(h) = s.picture {
            tokens.insert(format!("\u{0}picture {h:x}"));
        }
    }
    let notes = p.notes_text(i);
    SlideInfo {
        slide,
        title,
        layout: p.layout_of(i).name.clone(),
        tokens,
        shapes,
        notes: if notes.trim().is_empty() {
            Vec::new()
        } else {
            notes.lines().map(clean).collect()
        },
    }
}

fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 0.0;
    }
    let common = a.intersection(b).count();
    common as f64 / (a.len() + b.len() - common) as f64
}

fn same_title(a: &SlideInfo, b: &SlideInfo) -> bool {
    !a.title.is_empty() && a.title.to_lowercase() == b.title.to_lowercase()
}

fn similarity(a: &SlideInfo, b: &SlideInfo) -> f64 {
    let bonus = if same_title(a, b) { 0.25 } else { 0.0 };
    (jaccard(&a.tokens, &b.tokens) + bonus).min(1.0)
}

/// Whether an ID match is believable (see the module docs).
fn plausible(a: &SlideInfo, b: &SlideInfo) -> bool {
    (a.tokens.is_empty() && b.tokens.is_empty())
        || same_title(a, b)
        || jaccard(&a.tokens, &b.tokens) >= 0.2
}

// ── diffs ──────────────────────────────────────────────────────────────────

/// Index pairs of a longest common subsequence of `a` and `b`.
#[allow(clippy::needless_range_loop)]
fn lcs_pairs<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let ma = &a[pre..a.len() - suf];
    let mb = &b[pre..b.len() - suf];
    let mut out: Vec<(usize, usize)> = (0..pre).map(|i| (i, i)).collect();
    let (n, m) = (ma.len(), mb.len());
    if n > 0 && m > 0 && n.saturating_mul(m) <= LCS_CELLS {
        let w = m + 1;
        let mut t = vec![0u32; (n + 1) * w];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i * w + j] = if ma[i] == mb[j] {
                    t[(i + 1) * w + j + 1] + 1
                } else {
                    t[(i + 1) * w + j].max(t[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if ma[i] == mb[j] {
                out.push((pre + i, pre + j));
                i += 1;
                j += 1;
            } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    out.extend((0..suf).map(|k| (a.len() - suf + k, b.len() - suf + k)));
    out
}

fn push_word(ops: &mut Vec<WordOp>, kind: WordKind, w: &str) {
    match ops.last_mut() {
        Some(last) if last.kind == kind => {
            last.text.push(' ');
            last.text.push_str(w);
        }
        _ => ops.push(WordOp {
            kind,
            text: w.to_owned(),
        }),
    }
}

/// A word-level diff of two paragraphs.
pub fn word_diff(old: &str, new: &str) -> Vec<WordOp> {
    let a: Vec<&str> = old.split_whitespace().collect();
    let b: Vec<&str> = new.split_whitespace().collect();
    let mut ops = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (pi, pj) in lcs_pairs(&a, &b)
        .into_iter()
        .chain(std::iter::once((a.len(), b.len())))
    {
        while i < pi {
            push_word(&mut ops, WordKind::Deleted, a[i]);
            i += 1;
        }
        while j < pj {
            push_word(&mut ops, WordKind::Inserted, b[j]);
            j += 1;
        }
        if pi < a.len() {
            push_word(&mut ops, WordKind::Same, a[pi]);
            i += 1;
            j += 1;
        }
    }
    ops
}

/// The paragraphs that differ between `old` and `new` (`None` if none).
pub fn text_diff(old: &[String], new: &[String]) -> Option<TextDiff> {
    if old == new {
        return None;
    }
    let mut paras = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (pi, pj) in lcs_pairs(old, new)
        .into_iter()
        .chain(std::iter::once((old.len(), new.len())))
    {
        // Paragraphs between two kept ones: edited in place where both
        // sides have one, else added or removed.
        while i < pi && j < pj {
            paras.push(ParaDiff {
                status: ParaStatus::Changed,
                old_index: Some(i),
                new_index: Some(j),
                words: word_diff(&old[i], &new[j]),
            });
            i += 1;
            j += 1;
        }
        while i < pi {
            paras.push(ParaDiff {
                status: ParaStatus::Removed,
                old_index: Some(i),
                new_index: None,
                words: word_diff(&old[i], ""),
            });
            i += 1;
        }
        while j < pj {
            paras.push(ParaDiff {
                status: ParaStatus::Added,
                old_index: None,
                new_index: Some(j),
                words: word_diff("", &new[j]),
            });
            j += 1;
        }
        i = pi + 1;
        j = pj + 1;
    }
    Some(TextDiff { paras })
}

fn same_kind(a: &ShapeInfo, b: &ShapeInfo) -> bool {
    std::mem::discriminant(&a.shape.kind) == std::mem::discriminant(&b.shape.kind)
        && a.shape.ph.as_ref().map(Placeholder::ty) == b.shape.ph.as_ref().map(Placeholder::ty)
        && (a.role == b.role || !matches!(a.shape.kind, ShapeKind::Other { .. }))
}

fn distance(a: Option<Xfrm>, b: Option<Xfrm>) -> i64 {
    match (a, b) {
        (Some(a), Some(b)) => (a.x - b.x).abs() + (a.y - b.y).abs(),
        _ => i64::MAX / 4,
    }
}

fn near(a: Emu, b: Emu) -> bool {
    (a - b).abs() <= MOVE_TOLERANCE
}

/// Pairs of matched shape indices (see the module docs).
fn match_shapes(a: &[ShapeInfo], b: &[ShapeInfo]) -> Vec<(usize, usize)> {
    let mut used_a = vec![false; a.len()];
    let mut used_b = vec![false; b.len()];
    let mut pairs = Vec::new();
    type Rule = fn(&ShapeInfo, &ShapeInfo) -> bool;
    let rules: [Rule; 5] = [
        |x, y| x.shape.id == y.shape.id,
        |x, y| {
            x.shape.ph.is_some()
                && x.shape.ph.as_ref().map(|p| (p.ty(), p.idx))
                    == y.shape.ph.as_ref().map(|p| (p.ty(), p.idx))
        },
        |x, y| !x.shape.name.is_empty() && x.shape.name == y.shape.name,
        |x, y| x.picture.is_some() && x.picture == y.picture,
        |x, y| match (x.xfrm, y.xfrm) {
            (Some(p), Some(q)) => {
                near(p.x, q.x) && near(p.y, q.y) && near(p.cx, q.cx) && near(p.cy, q.cy)
            }
            _ => false,
        },
    ];
    for rule in rules {
        for (i, x) in a.iter().enumerate() {
            if used_a[i] {
                continue;
            }
            let best = b
                .iter()
                .enumerate()
                .filter(|(j, y)| !used_b[*j] && same_kind(x, y) && rule(x, y))
                .min_by_key(|(_, y)| distance(x.xfrm, y.xfrm))
                .map(|(j, _)| j);
            if let Some(j) = best {
                used_a[i] = true;
                used_b[j] = true;
                pairs.push((i, j));
            }
        }
    }
    pairs
}

/// A paragraph's alignment, level and runs (length, formatting).
type ParaFormat = (Option<Align>, u8, Vec<(usize, RunProps)>);

/// Run formatting and paragraph settings that count as "formatting".
fn text_format(s: &Shape) -> Vec<ParaFormat> {
    let Some(t) = &s.text else {
        return Vec::new();
    };
    t.paras
        .iter()
        .map(|p| {
            (
                p.props.align,
                p.props.level,
                p.runs
                    .iter()
                    .map(|r| {
                        (
                            r.len,
                            RunProps {
                                bold: r.props.bold,
                                italic: r.props.italic,
                                underline: r.props.underline,
                                size: r.props.size,
                                color: r.props.color,
                                ..RunProps::default()
                            },
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

fn shape_diff(
    status: ShapeStatus,
    a: Option<(usize, &ShapeInfo)>,
    b: Option<(usize, &ShapeInfo)>,
) -> ShapeDiff {
    let main = b.or(a).map(|(_, s)| s).expect("a shape");
    let mut d = ShapeDiff {
        status,
        role: main.role,
        name: main.shape.name.clone(),
        old_id: a.map(|(_, s)| s.shape.id),
        new_id: b.map(|(_, s)| s.shape.id),
        old_index: a.map(|(i, _)| i),
        new_index: b.map(|(i, _)| i),
        old_box: a.and_then(|(_, s)| s.xfrm).map(Bounds::from),
        new_box: b.and_then(|(_, s)| s.xfrm).map(Bounds::from),
        moved: false,
        resized: false,
        turned: false,
        picture_replaced: false,
        content_changed: false,
        formatting: false,
        text: None,
    };
    if let (Some((_, x)), Some((_, y))) = (a, b) {
        if let (Some(p), Some(q)) = (x.xfrm, y.xfrm) {
            d.moved = !near(p.x, q.x) || !near(p.y, q.y);
            d.resized = !near(p.cx, q.cx) || !near(p.cy, q.cy);
            d.turned = p.rot != q.rot || p.flip_h != q.flip_h || p.flip_v != q.flip_v;
        }
        d.picture_replaced = x.picture.is_some() && y.picture.is_some() && x.picture != y.picture;
        d.content_changed = x.chart.is_some() && y.chart.is_some() && x.chart != y.chart;
        d.text = text_diff(&x.paras, &y.paras);
        d.formatting = x.shape.look != y.shape.look
            || x.shape.paint != y.shape.paint
            || (d.text.is_none() && text_format(x.shape) != text_format(y.shape));
    }
    d
}

fn diff_slides(a: &SlideInfo, b: &SlideInfo) -> Vec<ShapeDiff> {
    let pairs = match_shapes(&a.shapes, &b.shapes);
    let mut out = Vec::new();
    for (j, y) in b.shapes.iter().enumerate() {
        match pairs.iter().find(|(_, pj)| *pj == j) {
            Some(&(i, _)) => {
                let d = shape_diff(ShapeStatus::Changed, Some((i, &a.shapes[i])), Some((j, y)));
                if d.changed_anything() {
                    out.push(d);
                }
            }
            None => out.push(shape_diff(ShapeStatus::Added, None, Some((j, y)))),
        }
    }
    for (i, x) in a.shapes.iter().enumerate() {
        if !pairs.iter().any(|(pi, _)| *pi == i) {
            out.push(shape_diff(ShapeStatus::Removed, Some((i, x)), None));
        }
    }
    out
}

/// Which items of `seq` are in its longest increasing subsequence.
fn longest_increasing(seq: &[usize]) -> Vec<bool> {
    let mut tails: Vec<usize> = Vec::new();
    let mut prev = vec![None; seq.len()];
    for (i, &v) in seq.iter().enumerate() {
        let pos = tails.partition_point(|&t| seq[t] < v);
        if pos > 0 {
            prev[i] = Some(tails[pos - 1]);
        }
        if pos == tails.len() {
            tails.push(i);
        } else {
            tails[pos] = i;
        }
    }
    let mut keep = vec![false; seq.len()];
    let mut k = tails.last().copied();
    while let Some(i) = k {
        keep[i] = true;
        k = prev[i];
    }
    keep
}

/// Compare an older and a newer version of a presentation (see the
/// module docs).
pub fn compare(old: &Presentation, new: &Presentation) -> DeckDiff {
    let a: Vec<SlideInfo> = (0..old.len()).map(|i| slide_info(old, i)).collect();
    let b: Vec<SlideInfo> = (0..new.len()).map(|i| slide_info(new, i)).collect();
    let mut a_to_b: Vec<Option<(usize, MatchedBy)>> = vec![None; a.len()];
    let mut b_taken = vec![false; b.len()];

    // 1. Slide IDs.
    let by_id: HashMap<u32, usize> = b
        .iter()
        .enumerate()
        .map(|(j, s)| (s.slide.sld_id, j))
        .collect();
    let mut held = Vec::new();
    for (i, x) in a.iter().enumerate() {
        if let Some(&j) = by_id.get(&x.slide.sld_id) {
            if plausible(x, &b[j]) {
                a_to_b[i] = Some((j, MatchedBy::Id));
                b_taken[j] = true;
            } else {
                held.push((i, j));
            }
        }
    }
    // 2. Content.
    let mut cands: Vec<(f64, usize, usize)> = Vec::new();
    for (i, x) in a.iter().enumerate() {
        if a_to_b[i].is_some() {
            continue;
        }
        for (j, y) in b.iter().enumerate() {
            if b_taken[j] {
                continue;
            }
            let s = similarity(x, y);
            if s >= MATCH_THRESHOLD {
                cands.push((s, i, j));
            }
        }
    }
    cands.sort_by(|p, q| {
        q.0.total_cmp(&p.0)
            .then_with(|| p.1.abs_diff(p.2).cmp(&q.1.abs_diff(q.2)))
            .then_with(|| (p.1, p.2).cmp(&(q.1, q.2)))
    });
    for (_, i, j) in cands {
        if a_to_b[i].is_none() && !b_taken[j] {
            a_to_b[i] = Some((j, MatchedBy::Content));
            b_taken[j] = true;
        }
    }
    // 3. Held-back ID matches with the same layout.
    for (i, j) in held {
        if a_to_b[i].is_none() && !b_taken[j] && a[i].layout == b[j].layout {
            a_to_b[i] = Some((j, MatchedBy::Id));
            b_taken[j] = true;
        }
    }

    // Moves: matched slides outside the longest run kept in order.
    let mut b_to_a: Vec<Option<(usize, MatchedBy)>> = vec![None; b.len()];
    for (i, m) in a_to_b.iter().enumerate() {
        if let Some((j, by)) = *m {
            b_to_a[j] = Some((i, by));
        }
    }
    let order: Vec<usize> = b_to_a.iter().flatten().map(|(i, _)| *i).collect();
    let keep = longest_increasing(&order);
    let moved: HashSet<usize> = order
        .iter()
        .zip(&keep)
        .filter(|(_, k)| !**k)
        .map(|(i, _)| *i)
        .collect();

    // Removed slides go after the nearest earlier old slide that was kept.
    let mut removed_after: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    let mut anchor: Option<usize> = None;
    for (i, m) in a_to_b.iter().enumerate() {
        match m {
            Some((j, _)) => anchor = Some(*j),
            None => removed_after.entry(anchor).or_default().push(i),
        }
    }

    let removed = |i: usize| {
        let x = &a[i];
        SlideDiff {
            status: SlideStatus::Removed,
            old_index: Some(i),
            new_index: None,
            old_id: Some(x.slide.sld_id),
            new_id: None,
            title: x.title.clone(),
            matched_by: None,
            moved: false,
            layout: None,
            background: false,
            hidden: None,
            notes: None,
            shapes: Vec::new(),
        }
    };
    let mut slides = Vec::new();
    slides.extend(
        removed_after
            .get(&None)
            .into_iter()
            .flatten()
            .map(|&i| removed(i)),
    );
    for (j, y) in b.iter().enumerate() {
        let mut d = SlideDiff {
            status: SlideStatus::Added,
            old_index: None,
            new_index: Some(j),
            old_id: None,
            new_id: Some(y.slide.sld_id),
            title: y.title.clone(),
            matched_by: None,
            moved: false,
            layout: None,
            background: false,
            hidden: None,
            notes: None,
            shapes: Vec::new(),
        };
        if let Some((i, by)) = b_to_a[j] {
            let x = &a[i];
            d.old_index = Some(i);
            d.old_id = Some(x.slide.sld_id);
            d.matched_by = Some(by);
            d.moved = moved.contains(&i);
            d.layout = (x.layout != y.layout).then(|| ValueChange {
                old: x.layout.clone(),
                new: y.layout.clone(),
            });
            d.background = x.slide.bg != y.slide.bg || x.slide.background != y.slide.background;
            d.hidden = (x.slide.hidden != y.slide.hidden).then_some(y.slide.hidden);
            d.notes = text_diff(&x.notes, &y.notes);
            d.shapes = diff_slides(x, y);
            let changed = d.moved
                || d.layout.is_some()
                || d.background
                || d.hidden.is_some()
                || d.notes.is_some()
                || !d.shapes.is_empty();
            d.status = if changed {
                SlideStatus::Changed
            } else {
                SlideStatus::Unchanged
            };
        }
        slides.push(d);
        // Removed slides that followed this slide's old position.
        slides.extend(
            removed_after
                .get(&Some(j))
                .into_iter()
                .flatten()
                .map(|&k| removed(k)),
        );
    }
    DeckDiff {
        old_slides: a.len(),
        new_slides: b.len(),
        slides,
    }
}

// ── the comparison deck ────────────────────────────────────────────────────

const AMBER: Rgb = Rgb([0xFB, 0xBF, 0x24]);
const AMBER_INK: Rgb = Rgb([0x3B, 0x26, 0x00]);
const GREEN: Rgb = Rgb([0x15, 0x80, 0x3D]);
const RED: Rgb = Rgb([0xB9, 0x1C, 0x1C]);
const WHITE: Rgb = Rgb([0xFF, 0xFF, 0xFF]);

/// EMU per inch.
const INCH: Emu = 914_400;

fn text_element(name: &str, xfrm: Xfrm, paras: Vec<ParaSpec>, style: RunStyle) -> Element {
    Element {
        kind: ElementKind::Shape(ShapeSpec {
            geom: GeomSpec::preset("rect"),
            text_box: true,
            fill: None,
            line: None,
            text: Some(TextSpec {
                paras,
                anchor: Some(Anchor::Top),
                insets: None,
                autofit: Autofit::Shrink,
                wrap: true,
                vertical: None,
            }),
            style,
            placeholder: None,
        }),
        name: Some(name.to_owned()),
        xfrm,
    }
}

fn para(text: &str) -> ParaSpec {
    ParaSpec {
        runs: vec![RunSpec {
            text: text.to_owned(),
            ..RunSpec::default()
        }],
        ..ParaSpec::default()
    }
}

/// A rounded label in the top right corner of slide `slide`.
fn add_label(out: &mut Presentation, slide: usize, text: &str, fill: Rgb, ink: Rgb) {
    let size = out.size;
    let h: Emu = 320_040;
    let margin: Emu = 137_160;
    let chars = text.chars().count() as Emu;
    let w = (chars * 76_200 + 228_600).clamp(INCH, (size.cx / 2).max(INCH));
    let el = Element {
        kind: ElementKind::Shape(ShapeSpec {
            geom: GeomSpec {
                preset: "roundRect".to_owned(),
                adjust: vec![("adj".to_owned(), round_rect_adj(h / 3, w, h))],
                custom: None,
            },
            text_box: false,
            fill: Some(FillSpec::Solid(Color::rgb(fill))),
            line: Some(LineSpec::none()),
            text: Some(TextSpec {
                paras: vec![ParaSpec {
                    align: Some(Align::Center),
                    ..para(text)
                }],
                anchor: Some(Anchor::Middle),
                insets: Some([91_440, 0, 91_440, 0]),
                autofit: Autofit::None,
                wrap: false,
                vertical: None,
            }),
            style: RunStyle {
                size: Some(1100),
                bold: Some(true),
                color: Some(Color::rgb(ink)),
                ..RunStyle::default()
            },
            placeholder: None,
        }),
        name: Some(LABEL_NAME.to_owned()),
        xfrm: Xfrm::new(size.cx - w - margin, margin, w, h),
    };
    // A slide Kantor can't edit keeps no label (the summary still lists it).
    let _ = out.add_element(slide, &el);
}

fn clear_slide(out: &mut Presentation, slide: usize) -> anyhow::Result<()> {
    let n = out.slide(slide).shapes.len();
    if n > 0 {
        out.delete_shapes(slide, &(0..n).collect::<Vec<_>>())?;
    }
    Ok(())
}

fn layout_of_kind(p: &Presentation, kinds: &[&str]) -> Option<usize> {
    kinds
        .iter()
        .find_map(|k| p.layouts.iter().position(|l| l.kind.as_deref() == Some(*k)))
}

/// Put old slide `i` back into `out` at `at`: its shapes copied when
/// Kantor can copy them, else its text.
fn insert_removed(
    out: &mut Presentation,
    old: &Presentation,
    i: usize,
    at: usize,
) -> anyhow::Result<()> {
    let name = &old.layout_of(i).name;
    let layout = out
        .layouts
        .iter()
        .position(|l| &l.name == name)
        .or_else(|| layout_of_kind(out, &["blank", "titleOnly"]));
    let k = out.new_slide_with_layout(at.checked_sub(1), layout)?;
    clear_slide(out, k)?;
    let src = old.slide(i);
    let copyable: Vec<usize> = (0..src.shapes.len())
        .filter(|&s| old.copy_shapes(i, &[s]).is_ok())
        .collect();
    let copied = !copyable.is_empty()
        && old
            .copy_shapes(i, &copyable)
            .and_then(|clip| out.paste_shapes(k, &clip))
            .is_ok();
    if !copied || copyable.len() < src.shapes.len() {
        let mut lines = vec![format!(
            "Removed: slide {} “{}”",
            i + 1,
            slide_info(old, i).title
        )];
        if copied {
            lines.push("Some objects of this slide could not be copied.".to_owned());
        } else {
            lines.extend(
                src.shapes
                    .iter()
                    .flat_map(shape_paras)
                    .filter(|l| !l.trim().is_empty()),
            );
        }
        let size = out.size;
        let el = text_element(
            "Kantor Compare Removed Text",
            Xfrm::new(INCH / 2, INCH, size.cx - INCH, size.cy - INCH * 3 / 2),
            lines.iter().map(|l| para(l.as_str())).collect(),
            RunStyle {
                size: Some(1600),
                ..RunStyle::default()
            },
        );
        out.add_element(k, &el)?;
    }
    let notes = old.notes_text(i);
    if !notes.trim().is_empty() {
        let _ = out.set_notes_text(k, &notes);
    }
    Ok(())
}

/// The first slide: what changed, one line per slide.
fn add_summary(out: &mut Presentation, diff: &DeckDiff) -> anyhow::Result<()> {
    const MAX_LINES: usize = 14;
    let layout = layout_of_kind(out, &["blank", "titleOnly"]);
    let k = out.new_slide_with_layout(None, layout)?;
    clear_slide(out, k)?;
    let size = out.size;
    let title = text_element(
        "Kantor Compare Title",
        Xfrm::new(INCH / 2, INCH * 2 / 5, size.cx - INCH, INCH * 4 / 5),
        vec![para("Comparison")],
        RunStyle {
            size: Some(3200),
            bold: Some(true),
            ..RunStyle::default()
        },
    );
    out.add_element(k, &title)?;
    let mut lines: Vec<String> = diff
        .changes()
        .map(|s| match s.title.as_str() {
            "" => s.line(),
            t => format!("{} “{}”", s.line(), shorten(t, 40)),
        })
        .collect();
    if lines.len() > MAX_LINES {
        let more = lines.len() - (MAX_LINES - 1);
        lines.truncate(MAX_LINES - 1);
        lines.push(format!("… and {more} more"));
    }
    let mut paras = vec![para(&format!(
        "Older version: {} · newer version: {}. Labels on the slides mark what changed.",
        count(diff.old_slides, "slide", "slides"),
        count(diff.new_slides, "slide", "slides"),
    ))];
    if lines.is_empty() {
        paras.push(para("No differences found."));
    }
    for l in &lines {
        paras.push(ParaSpec {
            bullet: Some(BulletSpec::Char("•".to_owned())),
            margin_left: Some(285_750),
            indent: Some(-285_750),
            space_before: Some(Spacing::Pts(600)),
            ..para(l)
        });
    }
    let body = text_element(
        "Kantor Compare Summary",
        Xfrm::new(
            INCH / 2,
            INCH * 13 / 10,
            size.cx - INCH,
            size.cy - INCH * 18 / 10,
        ),
        paras,
        RunStyle {
            size: Some(1600),
            ..RunStyle::default()
        },
    );
    out.add_element(k, &body)?;
    Ok(())
}

/// A copy of the newer deck that shows `diff` (made by [`compare`] from
/// `old` and `new`): a summary slide first, a label on each changed
/// (amber) and added (green) slide, and each removed slide put back where
/// it was, copied from `old`, with a red label. Save it with
/// [`Presentation::save_as`] or [`Presentation::to_bytes`].
pub fn comparison_deck(
    old: &Presentation,
    new: &Presentation,
    diff: &DeckDiff,
) -> anyhow::Result<Presentation> {
    if diff.old_slides != old.len() || diff.new_slides != new.len() {
        bail!("This comparison was made from other presentations");
    }
    let mut out = Presentation::from_bytes(new.to_bytes()?)?;
    let mut inserted = 0;
    let mut next_at = 0;
    for s in &diff.slides {
        match (s.new_index, s.old_index) {
            (Some(j), _) => {
                let at = j + inserted;
                next_at = at + 1;
                match s.status {
                    SlideStatus::Added => add_label(&mut out, at, &s.label(), GREEN, WHITE),
                    SlideStatus::Changed => add_label(&mut out, at, &s.label(), AMBER, AMBER_INK),
                    _ => {}
                }
            }
            (None, Some(i)) => {
                insert_removed(&mut out, old, i, next_at)?;
                add_label(&mut out, next_at, &s.label(), RED, WHITE);
                inserted += 1;
                next_at += 1;
            }
            (None, None) => {}
        }
    }
    add_summary(&mut out, diff)?;
    out.seal_history();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_diff_reports_only_the_changed_word() {
        let ops = word_diff("Backlog down 31 %", "Backlog down 35 %");
        let kinds: Vec<(WordKind, &str)> = ops.iter().map(|o| (o.kind, o.text.as_str())).collect();
        assert_eq!(
            kinds,
            [
                (WordKind::Same, "Backlog down"),
                (WordKind::Deleted, "31"),
                (WordKind::Inserted, "35"),
                (WordKind::Same, "%"),
            ]
        );
    }

    #[test]
    fn paragraphs_align_by_lcs() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let d = text_diff(&s(&["a b", "c d", "e f"]), &s(&["a b", "x", "c d", "e g"])).unwrap();
        let st: Vec<_> = d
            .paras
            .iter()
            .map(|p| (p.status, p.old_index, p.new_index))
            .collect();
        assert_eq!(
            st,
            [
                (ParaStatus::Added, None, Some(1)),
                (ParaStatus::Changed, Some(2), Some(3)),
            ]
        );
        assert_eq!(d.inserted(), ["x", "g"]);
        assert_eq!(d.deleted(), ["f"]);
        assert!(text_diff(&s(&["a"]), &s(&["a"])).is_none());
    }

    #[test]
    fn longest_increasing_finds_the_one_moved_item() {
        let keep = longest_increasing(&[0, 7, 1, 2, 3, 4, 5, 6, 8, 9]);
        assert_eq!(keep.iter().filter(|k| !**k).count(), 1);
        assert!(!keep[1]);
    }

    #[test]
    fn summary_wording() {
        let mut d = DeckDiff {
            old_slides: 3,
            new_slides: 3,
            slides: Vec::new(),
        };
        assert_eq!(d.summary(), "No changes");
        let base = SlideDiff {
            status: SlideStatus::Changed,
            old_index: Some(2),
            new_index: Some(2),
            old_id: None,
            new_id: None,
            title: String::new(),
            matched_by: Some(MatchedBy::Id),
            moved: false,
            layout: None,
            background: false,
            hidden: None,
            notes: None,
            shapes: Vec::new(),
        };
        let shape = ShapeDiff {
            status: ShapeStatus::Changed,
            role: ShapeRole::Title,
            name: "Title 1".into(),
            old_id: Some(2),
            new_id: Some(2),
            old_index: Some(0),
            new_index: Some(0),
            old_box: None,
            new_box: None,
            moved: false,
            resized: false,
            turned: false,
            picture_replaced: false,
            content_changed: false,
            formatting: false,
            text: Some(TextDiff::default()),
        };
        let pic = ShapeDiff {
            role: ShapeRole::Picture,
            text: None,
            picture_replaced: true,
            ..shape.clone()
        };
        d.slides.push(SlideDiff {
            shapes: vec![shape, pic],
            ..base.clone()
        });
        d.slides.push(SlideDiff {
            status: SlideStatus::Added,
            old_index: None,
            new_index: Some(4),
            ..base.clone()
        });
        d.slides.push(SlideDiff {
            status: SlideStatus::Removed,
            old_index: Some(6),
            new_index: None,
            ..base
        });
        assert_eq!(
            d.summary(),
            "Slide 3 changed (title text, 1 picture replaced); slide 5 added; slide 7 removed"
        );
        assert_eq!(
            d.slides[0].label(),
            "Changed: title text, 1 picture replaced"
        );
    }
}
