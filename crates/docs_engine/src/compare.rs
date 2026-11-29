//! Comparing two versions of a document (ADR 0009, "5. Compare").
//!
//! [`compare`] lists what changed from an older document to a newer one;
//! [`redline`] turns that list into a copy of the newer document in which
//! the differences are tracked changes (by the author passed in), so the
//! existing Track Changes code draws them, and Accept All gives the newer
//! text, Reject All the older one.
//!
//! **Matching.** Body blocks (paragraphs, and whole tables) are matched by
//! their text, patience-diff style: the common start and end first, then
//! blocks found exactly once in both as anchors, then an exact longest
//! common subsequence between anchors while a stretch is small (at most
//! [`DP_LIMIT`] pairs; larger stretches without anchors stay unmatched and
//! the diff is marked [`DocDiff::approximate`]). So a 1,000-page document
//! with a few edits costs about one pass over its text. In what's left
//! between matches, a paragraph is paired with a similar one nearby (half
//! its words shared) as "changed", and a table with a table of the same
//! width; the rest are inserted or deleted. Inside a changed paragraph,
//! words, spaces and punctuation are diffed the same way; on the text both
//! versions have, run formatting (bold, italic, underline, font, size,
//! colour, character style, other run properties) is compared. Paragraph
//! styles and other paragraph properties are compared per paragraph.
//! Tables: rows matched by their text the same way, then each cell's
//! paragraphs. Headers, footers and notes: part by part, paired by order.
//!
//! **What counts as the same.** Pictures by their bytes (not their
//! relationship ids); fields by their instruction; bookmarks and comment
//! marks are ignored; note references match any note reference.
//!
//! **Not compared:** table, row and cell properties (widths, borders,
//! shading, merges), section and page settings, comments, floating objects'
//! placement and the text inside text boxes, and list numbering beyond the
//! paragraph's list properties. Tracked changes already in either version
//! are compared as the text they show (deleted text included).
//!
//! **Redline.** Built from the newer document: its inserted text is a
//! tracked insertion, the older document's removed text comes back at its
//! place as a tracked deletion, formatting changes are `w:rPrChange` /
//! `w:pPrChange` records holding the old formatting, inserted and deleted
//! table rows are tracked rows. Deleted text keeps its pictures when they
//! are PNG or JPEG (added to the package again); other objects in deleted
//! text (floating shapes, charts, bookmarks, comment marks, hyperlinks'
//! targets) are dropped from it. Moved paragraphs are shown as a deletion
//! and an insertion (and flagged `moved` in the diff).

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation as _;

use crate::document::{Document, NewMedia};
use crate::model::{
    CellRef, Image, ImageFormat, OBJECT, Object, ParaProps, Paragraph, Run, RunProps,
};
use crate::notes::NoteKind;
use crate::review::{RevKind, Revision};
use crate::section::HfKind;
use crate::table::Tables;
use crate::xml;

/// Largest stretch (old × new items) diffed with an exact LCS table.
pub const DP_LIMIT: usize = 4_000_000;

/// How far ahead an unmatched block looks for a similar one to pair with.
const WINDOW: usize = 16;

// ── the diff ───────────────────────────────────────────────────────────────

/// Everything that changed from an older document to a newer one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DocDiff {
    /// Changed, inserted and deleted body blocks, in document order
    /// (blocks not listed are the same in both).
    pub body: Vec<BlockChange>,
    /// Headers, footers, footnotes and endnotes that differ.
    pub parts: Vec<PartDiff>,
    /// Pictures (inline and floating objects) only one version has.
    pub pictures: PictureDiff,
    pub stats: DiffStats,
    /// A stretch was too long and too different to diff exactly: its
    /// blocks are paired by similarity only (the diff is still correct,
    /// just not minimal).
    pub approximate: bool,
}

/// A body (or cell, or part) block that differs. Paragraph indices are
/// into [`Document::paragraphs`] of the old and new document; a table is
/// identified by its id and its first paragraph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BlockChange {
    /// A paragraph both have, with text, formatting or properties changed.
    ParagraphChanged {
        old: usize,
        new: usize,
        /// The word-level diff, covering both texts end to end.
        words: Vec<WordOp>,
        /// Formatting changes on text both versions have.
        formats: Vec<FormatChange>,
        /// The paragraph style changed.
        style: Option<StyleChange>,
        /// Other paragraph properties changed (alignment, spacing,
        /// indents, lists…).
        props: bool,
    },
    ParagraphInserted {
        new: usize,
        text: String,
        /// The same text was deleted elsewhere.
        moved: bool,
    },
    ParagraphDeleted {
        old: usize,
        text: String,
        /// The same text was inserted elsewhere.
        moved: bool,
    },
    TableChanged(TableDiff),
    TableInserted {
        new_table: u32,
        /// First paragraph.
        new: usize,
        rows: usize,
    },
    TableDeleted {
        old_table: u32,
        /// First paragraph.
        old: usize,
        rows: usize,
    },
}

impl BlockChange {
    /// First paragraph in the old and in the new document.
    fn positions(&self) -> (Option<usize>, Option<usize>) {
        match self {
            Self::ParagraphChanged { old, new, .. } => (Some(*old), Some(*new)),
            Self::ParagraphInserted { new, .. } => (None, Some(*new)),
            Self::ParagraphDeleted { old, .. } => (Some(*old), None),
            Self::TableChanged(t) => (Some(t.old), Some(t.new)),
            Self::TableInserted { new, .. } => (None, Some(*new)),
            Self::TableDeleted { old, .. } => (Some(*old), None),
        }
    }
}

/// A table both versions have, with rows changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TableDiff {
    pub old_table: u32,
    pub new_table: u32,
    /// First paragraph in the old and in the new document.
    pub old: usize,
    pub new: usize,
    /// Rows that differ, in order (rows not listed are the same).
    pub rows: Vec<RowChange>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RowChange {
    /// Row `old` of the old table is row `new` of the new one, with these
    /// cells' text changed.
    Changed {
        old: usize,
        new: usize,
        cells: Vec<CellDiff>,
    },
    /// Cells' text joined with tabs.
    Inserted {
        new: usize,
        text: String,
    },
    Deleted {
        old: usize,
        text: String,
    },
}

impl RowChange {
    fn positions(&self) -> (Option<usize>, Option<usize>) {
        match self {
            Self::Changed { old, new, .. } => (Some(*old), Some(*new)),
            Self::Inserted { new, .. } => (None, Some(*new)),
            Self::Deleted { old, .. } => (Some(*old), None),
        }
    }
}

/// The paragraphs of cell `cell` (index in the row) that differ.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellDiff {
    pub cell: usize,
    pub changes: Vec<BlockChange>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Equal,
    Insert,
    Delete,
}

/// One step of a paragraph's word diff: byte ranges in the old and new
/// paragraph text (an insertion's old range and a deletion's new range are
/// empty, at the place they apply).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WordOp {
    pub op: Op,
    pub old: Range<usize>,
    pub new: Range<usize>,
    /// The text (the new one's for equal text).
    pub text: String,
}

/// Formatting changed on text both versions have.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormatChange {
    /// Byte range in the new paragraph's text.
    pub new: Range<usize>,
    pub text: String,
    pub changes: Vec<FormatDelta>,
}

/// What a formatting change did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum FormatDelta {
    Bold {
        on: bool,
    },
    Italic {
        on: bool,
    },
    Underline {
        on: bool,
    },
    Font {
        old: Option<String>,
        new: Option<String>,
    },
    /// Half-points.
    Size {
        old: Option<u32>,
        new: Option<u32>,
    },
    /// `RRGGBB`; `None` is automatic.
    Color {
        old: Option<String>,
        new: Option<String>,
    },
    CharStyle {
        old: Option<String>,
        new: Option<String>,
    },
    /// Other run properties (highlight, strikethrough, effects…).
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleChange {
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartKind {
    Header,
    Footer,
    Footnote,
    Endnote,
}

/// A header, footer or note that differs. Headers and footers are paired
/// by their order among the document's headers (footers); notes by their
/// order among the footnotes (endnotes). `old`/`new` index the
/// documents' lists of headers and footers (or of notes); a part only one
/// version has is added or removed (`changes` is then empty).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartDiff {
    pub kind: PartKind,
    /// The part's name (`word/header1.xml`) or the note's (`Footnote 2`).
    pub name: String,
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub changes: Vec<BlockChange>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PictureDiff {
    pub added: Vec<PictureRef>,
    pub removed: Vec<PictureRef>,
}

/// A picture (or other drawing) in one version.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PictureRef {
    /// The paragraph holding it.
    pub para: usize,
    /// Alt text or name.
    pub name: String,
    /// Hash of its bytes (of its XML when the bytes aren't available).
    pub hash: String,
}

/// Counts for the summary (body only, except `parts_changed`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffStats {
    /// Paragraphs whose text changed.
    pub paragraphs_changed: usize,
    pub paragraphs_inserted: usize,
    pub paragraphs_deleted: usize,
    /// Inserted paragraphs whose text was deleted elsewhere.
    pub paragraphs_moved: usize,
    /// Paragraphs whose text is the same but formatting, style or
    /// properties changed.
    pub paragraphs_reformatted: usize,
    pub format_changes: usize,
    pub style_changes: usize,
    pub tables_changed: usize,
    pub tables_inserted: usize,
    pub tables_deleted: usize,
    pub rows_changed: usize,
    pub rows_inserted: usize,
    pub rows_deleted: usize,
    pub pictures_added: usize,
    pub pictures_removed: usize,
    pub parts_changed: usize,
}

impl DocDiff {
    /// No differences at all.
    pub fn is_empty(&self) -> bool {
        self.body.is_empty()
            && self.parts.is_empty()
            && self.pictures.added.is_empty()
            && self.pictures.removed.is_empty()
    }

    /// One line in English, e.g. `12 paragraphs changed, 3 inserted,
    /// 1 deleted, 2 tables changed`.
    pub fn summary(&self) -> String {
        let s = &self.stats;
        let mut out: Vec<String> = Vec::new();
        let mut group = |items: &[(usize, &str)], one: &str, many: &str| {
            let mut first = true;
            for &(n, what) in items {
                if n == 0 {
                    continue;
                }
                if first {
                    out.push(format!("{n} {} {what}", if n == 1 { one } else { many }));
                    first = false;
                } else {
                    out.push(format!("{n} {what}"));
                }
            }
        };
        group(
            &[
                (s.paragraphs_changed, "changed"),
                (s.paragraphs_inserted, "inserted"),
                (s.paragraphs_deleted, "deleted"),
                (s.paragraphs_moved, "moved"),
                (s.paragraphs_reformatted, "reformatted"),
            ],
            "paragraph",
            "paragraphs",
        );
        group(
            &[
                (s.tables_changed, "changed"),
                (s.tables_inserted, "inserted"),
                (s.tables_deleted, "deleted"),
            ],
            "table",
            "tables",
        );
        group(
            &[(s.rows_inserted, "inserted"), (s.rows_deleted, "deleted")],
            "row",
            "rows",
        );
        group(
            &[(s.pictures_added, "added"), (s.pictures_removed, "removed")],
            "picture",
            "pictures",
        );
        let (hf, notes) = self.parts.iter().fold((0, 0), |(h, n), p| match p.kind {
            PartKind::Header | PartKind::Footer => (h + 1, n),
            _ => (h, n + 1),
        });
        group(&[(hf, "changed")], "header or footer", "headers or footers");
        group(&[(notes, "changed")], "note", "notes");
        if out.is_empty() {
            "No differences".to_owned()
        } else {
            out.join(", ")
        }
    }
}

// ── compare ────────────────────────────────────────────────────────────────

/// What changed from `old` to `new`: body, headers, footers and notes,
/// pictures. See the module docs.
pub fn compare(old: &Document, new: &Document) -> DocDiff {
    let mut approximate = false;
    let mut body = diff_docs(old, new, &mut approximate);
    mark_moves(&mut body);
    let parts = diff_parts(old, new, &mut approximate);
    let mut diff = DocDiff {
        body,
        parts,
        pictures: picture_diff(old, new),
        stats: DiffStats::default(),
        approximate,
    };
    diff.stats = stats(&diff);
    diff
}

/// A body block: a paragraph, or a whole table (its paragraphs
/// `start..end`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Block {
    Para(usize),
    Table { id: u32, start: usize, end: usize },
}

impl Block {
    fn first(self) -> usize {
        match self {
            Self::Para(i) => i,
            Self::Table { start, .. } => start,
        }
    }
}

fn body_blocks(paras: &[Paragraph]) -> Vec<Block> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < paras.len() {
        match paras[i].cell {
            None => {
                out.push(Block::Para(i));
                i += 1;
            }
            Some(c) => {
                let start = i;
                while i < paras.len() && paras[i].cell.is_some_and(|x| x.table == c.table) {
                    i += 1;
                }
                out.push(Block::Table {
                    id: c.table,
                    start,
                    end: i,
                });
            }
        }
    }
    out
}

/// A table's paragraphs by row and cell.
fn cell_grid(paras: &[Paragraph], range: Range<usize>) -> Vec<Vec<Vec<usize>>> {
    let mut rows: Vec<Vec<Vec<usize>>> = Vec::new();
    for i in range {
        let Some(c) = paras[i].cell else { continue };
        let (r, k) = (c.row as usize, c.cell as usize);
        if rows.len() <= r {
            rows.resize(r + 1, Vec::new());
        }
        if rows[r].len() <= k {
            rows[r].resize(k + 1, Vec::new());
        }
        rows[r][k].push(i);
    }
    rows
}

fn hash<T: Hash + ?Sized>(t: &T) -> u64 {
    let mut s = DefaultHasher::new();
    t.hash(&mut s);
    s.finish()
}

/// Objects left out of the comparison: bookmarks and other position
/// markers, comment marks and references.
fn ignorable(o: &Object) -> bool {
    o.is_marker() || crate::review::comment_id(o).is_some()
}

/// An object's identity across documents.
fn object_key(doc: &Document, obj: &Object) -> u64 {
    match obj {
        Object::Image(i) => match doc.image_bytes(&i.rel_id) {
            Some(b) => hash(&*b),
            None => hash(&(&i.part, i.cx, i.cy)),
        },
        Object::Float(f) => match blip_bytes(doc, &f.xml) {
            Some(b) => hash(&*b),
            None => hash(&*strip_ids(&f.xml)),
        },
        Object::Field(m) => match &**m {
            crate::object::FieldMark::Begin { instr, .. } => hash(&("field", instr.trim())),
            crate::object::FieldMark::End { .. } => hash("field end"),
        },
        Object::Opaque(o) => {
            if crate::notes::reference_of(obj).is_some() {
                hash("note reference")
            } else {
                hash(&*strip_ids(&o.xml))
            }
        }
    }
}

/// The first picture an object's XML embeds.
fn blip_bytes(doc: &Document, xml: &str) -> Option<Arc<[u8]>> {
    let i = xml.find("r:embed=\"")? + "r:embed=\"".len();
    let e = xml[i..].find('"')?;
    doc.image_bytes(&xml[i..i + e])
}

/// XML without the attributes that differ between saves of the same
/// content (ids, rsids).
fn strip_ids(x: &str) -> String {
    let mut out = String::with_capacity(x.len());
    let mut rest = x;
    while let Some(q) = rest.find("=\"") {
        let name_start = rest[..q]
            .rfind(|c: char| c.is_whitespace())
            .map_or(0, |s| s + 1);
        let name = &rest[name_start..q];
        let local = name.rsplit_once(':').map_or(name, |(_, l)| l);
        let Some(end) = rest[q + 2..].find('"').map(|e| q + 2 + e + 1) else {
            break;
        };
        let noisy = local == "id"
            || local.ends_with("Id")
            || local.starts_with("rsid")
            || local == "embed"
            || local == "name";
        if noisy {
            out.push_str(rest[..name_start].trim_end_matches(' '));
        } else {
            out.push_str(&rest[..end]);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// A paragraph's identity: its text without ignorable objects, and its
/// other objects' identities.
fn para_key(doc: &Document, p: &Paragraph) -> u64 {
    if !p.text.contains(OBJECT) {
        return hash(&p.text);
    }
    let mut s = DefaultHasher::new();
    let mut text = String::with_capacity(p.text.len());
    for (r, run) in p.run_ranges() {
        match &run.object {
            Some(o) if ignorable(o) => {}
            Some(o) => {
                text.push(OBJECT);
                object_key(doc, o).hash(&mut s);
            }
            None => text.push_str(&p.text[r]),
        }
    }
    text.hash(&mut s);
    s.finish()
}

/// Shown text: without object characters.
fn shown(text: &str) -> String {
    text.chars().filter(|&c| c != OBJECT).collect()
}

/// A paragraph's tokens (words, spaces, punctuation, objects) covering its
/// text end to end, and their identities. Ignorable objects ride on the
/// token before them (or the first one).
fn tokens(doc: &Document, p: &Paragraph) -> (Vec<Range<usize>>, Vec<u64>) {
    let mut ignore: BTreeSet<usize> = BTreeSet::new();
    if p.text.contains(OBJECT) {
        for (r, run) in p.run_ranges() {
            if run.object.as_ref().is_some_and(ignorable) {
                ignore.insert(r.start);
            }
        }
    }
    let mut toks: Vec<Range<usize>> = Vec::new();
    let mut keys: Vec<u64> = Vec::new();
    let mut lead: Option<usize> = None;
    let mut push = |start: usize, s: &str| {
        if s.starts_with(OBJECT) && ignore.contains(&start) {
            match toks.last_mut() {
                Some(last) => last.end = start + s.len(),
                None => {
                    lead.get_or_insert(start);
                }
            }
            return;
        }
        let key = if s.starts_with(OBJECT) {
            p.object_at(start)
                .map_or_else(|| hash(s), |o| object_key(doc, o))
        } else {
            hash(s)
        };
        toks.push(lead.take().unwrap_or(start)..start + s.len());
        keys.push(key);
    };
    for (i, w) in p.text.split_word_bound_indices() {
        if w.contains(OBJECT) && w.len() > OBJECT.len_utf8() {
            for (k, ch) in w.char_indices() {
                push(i + k, &w[k..k + ch.len_utf8()]);
            }
        } else {
            push(i, w);
        }
    }
    // Only ignorable objects: one token for them all, the same everywhere.
    if toks.is_empty() && lead.is_some() {
        toks.push(0..p.text.len());
        keys.push(hash("markers"));
    }
    (toks, keys)
}

/// Sorted identities of a paragraph's words (and objects), for similarity.
fn word_set(doc: &Document, p: &Paragraph) -> Vec<u64> {
    let (toks, keys) = tokens(doc, p);
    let mut out: Vec<u64> = toks
        .iter()
        .zip(keys)
        .filter(|(r, _)| {
            p.text[r.start..r.end]
                .chars()
                .any(|c| c.is_alphanumeric() || c == OBJECT)
        })
        .map(|(_, k)| k)
        .collect();
    out.sort_unstable();
    out
}

/// Dice coefficient of two sorted multisets.
fn dice(a: &[u64], b: &[u64]) -> f32 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    let (mut i, mut j, mut common) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Equal => {
                common += 1;
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    2.0 * common as f32 / (a.len() + b.len()) as f32
}

/// Matched index pairs (increasing in both) of two key sequences: common
/// ends, unique anchors (patience diff), exact LCS in small stretches.
fn align(a: &[u64], b: &[u64], approx: &mut bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut stack = vec![(0, a.len(), 0, b.len())];
    while let Some((mut a0, mut a1, mut b0, mut b1)) = stack.pop() {
        while a0 < a1 && b0 < b1 && a[a0] == b[b0] {
            out.push((a0, b0));
            a0 += 1;
            b0 += 1;
        }
        while a0 < a1 && b0 < b1 && a[a1 - 1] == b[b1 - 1] {
            a1 -= 1;
            b1 -= 1;
            out.push((a1, b1));
        }
        if a0 == a1 || b0 == b1 {
            continue;
        }
        if (a1 - a0).saturating_mul(b1 - b0) <= DP_LIMIT {
            lcs(&a[a0..a1], &b[b0..b1], (a0, b0), &mut out);
            continue;
        }
        let anchors = unique_lis(&a[a0..a1], &b[b0..b1]);
        if anchors.is_empty() {
            *approx = true;
            continue;
        }
        let (mut pa, mut pb) = (a0, b0);
        for (i, j) in anchors {
            let (i, j) = (a0 + i, b0 + j);
            out.push((i, j));
            stack.push((pa, i, pb, j));
            pa = i + 1;
            pb = j + 1;
        }
        stack.push((pa, a1, pb, b1));
    }
    out.sort_unstable();
    out
}

/// Exact longest common subsequence (small inputs: see [`DP_LIMIT`]).
fn lcs(a: &[u64], b: &[u64], (a0, b0): (usize, usize), out: &mut Vec<(usize, usize)>) {
    let (n, m) = (a.len(), b.len());
    let w = m + 1;
    // The LCS is at most min(n, m) ≤ √DP_LIMIT, so it fits in a u16.
    let mut t = vec![0u16; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i * w + j] = if a[i] == b[j] {
                t[(i + 1) * w + j + 1] + 1
            } else {
                t[(i + 1) * w + j].max(t[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push((a0 + i, b0 + j));
            i += 1;
            j += 1;
        } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
}

/// Keys found exactly once in both, as pairs, longest increasing run.
fn unique_lis(a: &[u64], b: &[u64]) -> Vec<(usize, usize)> {
    let mut seen: HashMap<u64, (u32, usize, u32, usize)> = HashMap::new();
    for (i, k) in a.iter().enumerate() {
        let e = seen.entry(*k).or_insert((0, 0, 0, 0));
        e.0 += 1;
        e.1 = i;
    }
    for (j, k) in b.iter().enumerate() {
        if let Some(e) = seen.get_mut(k) {
            e.2 += 1;
            e.3 = j;
        }
    }
    let mut pairs: Vec<(usize, usize)> = seen
        .values()
        .filter(|e| e.0 == 1 && e.2 == 1)
        .map(|e| (e.1, e.3))
        .collect();
    pairs.sort_unstable();
    let mut tails: Vec<usize> = Vec::new();
    let mut prev = vec![usize::MAX; pairs.len()];
    for (k, &(_, j)) in pairs.iter().enumerate() {
        let pos = tails.partition_point(|&t| pairs[t].1 < j);
        if pos > 0 {
            prev[k] = tails[pos - 1];
        }
        if pos == tails.len() {
            tails.push(k);
        } else {
            tails[pos] = k;
        }
    }
    let mut out = Vec::new();
    let mut k = tails.last().copied();
    while let Some(x) = k {
        out.push(pairs[x]);
        k = (prev[x] != usize::MAX).then_some(prev[x]);
    }
    out.reverse();
    out
}

/// One step of an alignment with its gaps filled.
#[derive(Clone, Copy, Debug)]
enum Step {
    Pair(usize, usize),
    Del(usize),
    Ins(usize),
}

/// `pairs` (exact matches) plus, in each gap between them, items paired
/// with a similar one up to [`WINDOW`] ahead; the rest deleted or
/// inserted.
fn with_gaps(
    pairs: &[(usize, usize)],
    na: usize,
    nb: usize,
    similar: &mut dyn FnMut(usize, usize) -> bool,
) -> Vec<Step> {
    let mut out = Vec::new();
    let (mut a, mut b) = (0, 0);
    for &(i, j) in pairs.iter().chain(std::iter::once(&(na, nb))) {
        let mut k = b;
        for x in a..i {
            match (k..j.min(k + WINDOW)).find(|&y| similar(x, y)) {
                Some(y) => {
                    out.extend((k..y).map(Step::Ins));
                    out.push(Step::Pair(x, y));
                    k = y + 1;
                }
                None => out.push(Step::Del(x)),
            }
        }
        out.extend((k..j).map(Step::Ins));
        if i < na {
            out.push(Step::Pair(i, j));
        }
        a = i + 1;
        b = j + 1;
    }
    out
}

/// One document's side of a comparison.
struct Side<'a> {
    doc: &'a Document,
    keys: Vec<u64>,
    words: HashMap<usize, Vec<u64>>,
}

impl<'a> Side<'a> {
    fn new(doc: &'a Document) -> Self {
        Self {
            doc,
            keys: doc.paragraphs.iter().map(|p| para_key(doc, p)).collect(),
            words: HashMap::new(),
        }
    }

    fn p(&self, i: usize) -> &'a Paragraph {
        &self.doc.paragraphs[i]
    }

    fn words(&mut self, i: usize) -> &[u64] {
        let doc = self.doc;
        self.words
            .entry(i)
            .or_insert_with(|| word_set(doc, &doc.paragraphs[i]))
    }

    fn words_of(&mut self, paras: impl Iterator<Item = usize>) -> Vec<u64> {
        let mut out: Vec<u64> = Vec::new();
        for i in paras {
            out.extend_from_slice(self.words(i));
        }
        out.sort_unstable();
        out
    }

    fn block_key(&self, b: Block) -> u64 {
        match b {
            Block::Para(i) => self.keys[i],
            Block::Table { start, end, .. } => {
                let grid = cell_grid(&self.doc.paragraphs, start..end);
                let first: Vec<Vec<u64>> = grid
                    .first()
                    .map(|r| {
                        r.iter()
                            .map(|c| c.iter().map(|&i| self.keys[i]).collect())
                            .collect()
                    })
                    .unwrap_or_default();
                hash(&("table", first))
            }
        }
    }

    fn row_key(&self, row: &[Vec<usize>]) -> u64 {
        let keys: Vec<Vec<u64>> = row
            .iter()
            .map(|c| c.iter().map(|&i| self.keys[i]).collect())
            .collect();
        hash(&("row", keys))
    }

    fn row_text(&self, row: &[Vec<usize>]) -> String {
        row.iter()
            .map(|c| {
                c.iter()
                    .map(|&i| shown(&self.p(i).text))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect::<Vec<_>>()
            .join("\t")
    }
}

struct Cmp<'a> {
    o: Side<'a>,
    n: Side<'a>,
    approx: bool,
}

fn diff_docs(old: &Document, new: &Document, approx: &mut bool) -> Vec<BlockChange> {
    let mut c = Cmp {
        o: Side::new(old),
        n: Side::new(new),
        approx: false,
    };
    let out = c.blocks(&body_blocks(&old.paragraphs), &body_blocks(&new.paragraphs));
    *approx |= c.approx;
    out
}

impl Cmp<'_> {
    fn blocks(&mut self, ob: &[Block], nb: &[Block]) -> Vec<BlockChange> {
        let ok: Vec<u64> = ob.iter().map(|&b| self.o.block_key(b)).collect();
        let nk: Vec<u64> = nb.iter().map(|&b| self.n.block_key(b)).collect();
        let pairs = align(&ok, &nk, &mut self.approx);
        let steps = with_gaps(&pairs, ob.len(), nb.len(), &mut |a, b| {
            self.similar(ob[a], nb[b])
        });
        let mut out = Vec::new();
        for s in steps {
            match s {
                Step::Pair(a, b) => self.pair(ob[a], nb[b], &mut out),
                Step::Del(a) => out.push(self.deleted(ob[a])),
                Step::Ins(b) => out.push(self.inserted(nb[b])),
            }
        }
        out
    }

    fn similar(&mut self, a: Block, b: Block) -> bool {
        match (a, b) {
            (Block::Para(i), Block::Para(j)) => {
                let wa = self.o.words(i).to_vec();
                dice(&wa, self.n.words(j)) >= 0.5
            }
            (
                Block::Table {
                    start: s0, end: e0, ..
                },
                Block::Table {
                    start: s1, end: e1, ..
                },
            ) => {
                let g0 = cell_grid(&self.o.doc.paragraphs, s0..e0);
                let g1 = cell_grid(&self.n.doc.paragraphs, s1..e1);
                let width = |g: &Vec<Vec<Vec<usize>>>| g.first().map_or(0, Vec::len);
                if width(&g0) == width(&g1) {
                    return true;
                }
                let wa = self.o.words_of(s0..e0);
                let wb = self.n.words_of(s1..e1);
                dice(&wa, &wb) >= 0.3
            }
            _ => false,
        }
    }

    fn pair(&mut self, a: Block, b: Block, out: &mut Vec<BlockChange>) {
        match (a, b) {
            (Block::Para(i), Block::Para(j)) => out.extend(self.para_change(i, j)),
            (
                Block::Table {
                    id: oid,
                    start: s0,
                    end: e0,
                },
                Block::Table {
                    id: nid,
                    start: s1,
                    end: e1,
                },
            ) => {
                if let Some(t) = self.table_diff((oid, s0..e0), (nid, s1..e1)) {
                    out.push(BlockChange::TableChanged(t));
                }
            }
            _ => {
                out.push(self.deleted(a));
                out.push(self.inserted(b));
            }
        }
    }

    fn deleted(&self, b: Block) -> BlockChange {
        match b {
            Block::Para(i) => BlockChange::ParagraphDeleted {
                old: i,
                text: shown(&self.o.p(i).text),
                moved: false,
            },
            Block::Table { id, start, end } => BlockChange::TableDeleted {
                old_table: id,
                old: start,
                rows: cell_grid(&self.o.doc.paragraphs, start..end).len(),
            },
        }
    }

    fn inserted(&self, b: Block) -> BlockChange {
        match b {
            Block::Para(i) => BlockChange::ParagraphInserted {
                new: i,
                text: shown(&self.n.p(i).text),
                moved: false,
            },
            Block::Table { id, start, end } => BlockChange::TableInserted {
                new_table: id,
                new: start,
                rows: cell_grid(&self.n.doc.paragraphs, start..end).len(),
            },
        }
    }

    /// The change between paragraph `i` (old) and `j` (new), if any.
    fn para_change(&mut self, i: usize, j: usize) -> Option<BlockChange> {
        let (op, np) = (self.o.p(i), self.n.p(j));
        let same_text = self.o.keys[i] == self.n.keys[j];
        let words = if same_text {
            vec![WordOp {
                op: Op::Equal,
                old: 0..op.text.len(),
                new: 0..np.text.len(),
                text: np.text.clone(),
            }]
        } else {
            word_ops(self.o.doc, op, self.n.doc, np, &mut self.approx)
        };
        let text_changed = words.iter().any(|w| w.op != Op::Equal);
        let mut formats = Vec::new();
        for w in words.iter().filter(|w| w.op == Op::Equal) {
            for (r, was, now) in format_segments(op, w.old.clone(), np, w.new.clone()) {
                let changes = deltas(&was, &now);
                match formats.last_mut() {
                    Some(FormatChange {
                        new,
                        text,
                        changes: c,
                    }) if new.end == r.start && *c == changes => {
                        new.end = r.end;
                        text.push_str(&np.text[r]);
                    }
                    _ => formats.push(FormatChange {
                        text: np.text[r.clone()].to_owned(),
                        new: r,
                        changes,
                    }),
                }
            }
        }
        let style = (op.props.style != np.props.style).then(|| StyleChange {
            old: op.props.style.clone(),
            new: np.props.style.clone(),
        });
        let props = para_rest(&op.props) != para_rest(&np.props);
        if !text_changed && formats.is_empty() && style.is_none() && !props {
            return None;
        }
        Some(BlockChange::ParagraphChanged {
            old: i,
            new: j,
            words,
            formats,
            style,
            props,
        })
    }

    fn table_diff(
        &mut self,
        (oid, orange): (u32, Range<usize>),
        (nid, nrange): (u32, Range<usize>),
    ) -> Option<TableDiff> {
        let og = cell_grid(&self.o.doc.paragraphs, orange.clone());
        let ng = cell_grid(&self.n.doc.paragraphs, nrange.clone());
        let ok: Vec<u64> = og.iter().map(|r| self.o.row_key(r)).collect();
        let nk: Vec<u64> = ng.iter().map(|r| self.n.row_key(r)).collect();
        let pairs = align(&ok, &nk, &mut self.approx);
        let steps = with_gaps(&pairs, og.len(), ng.len(), &mut |a, b| {
            if og[a].len() != ng[b].len() {
                return false;
            }
            let wa = self.o.words_of(og[a].iter().flatten().copied());
            let wb = self.n.words_of(ng[b].iter().flatten().copied());
            dice(&wa, &wb) >= 0.5
        });
        let mut rows = Vec::new();
        for s in steps {
            match s {
                Step::Pair(a, b) if og[a].len() == ng[b].len() => {
                    let mut cells = Vec::new();
                    for (c, (op, np)) in og[a].iter().zip(&ng[b]).enumerate() {
                        let ob: Vec<Block> = op.iter().map(|&i| Block::Para(i)).collect();
                        let nb: Vec<Block> = np.iter().map(|&i| Block::Para(i)).collect();
                        let changes = self.blocks(&ob, &nb);
                        if !changes.is_empty() {
                            cells.push(CellDiff { cell: c, changes });
                        }
                    }
                    if !cells.is_empty() {
                        rows.push(RowChange::Changed {
                            old: a,
                            new: b,
                            cells,
                        });
                    }
                }
                Step::Pair(a, b) => {
                    rows.push(RowChange::Deleted {
                        old: a,
                        text: self.o.row_text(&og[a]),
                    });
                    rows.push(RowChange::Inserted {
                        new: b,
                        text: self.n.row_text(&ng[b]),
                    });
                }
                Step::Del(a) => rows.push(RowChange::Deleted {
                    old: a,
                    text: self.o.row_text(&og[a]),
                }),
                Step::Ins(b) => rows.push(RowChange::Inserted {
                    new: b,
                    text: self.n.row_text(&ng[b]),
                }),
            }
        }
        (!rows.is_empty()).then_some(TableDiff {
            old_table: oid,
            new_table: nid,
            old: orange.start,
            new: nrange.start,
            rows,
        })
    }
}

/// A stretch of a word diff: equal or not, old range, new range.
type Piece = (bool, Range<usize>, Range<usize>);

/// Append a stretch, merged with the last one when of the same kind.
fn push(raw: &mut Vec<Piece>, eq: bool, o: Range<usize>, n: Range<usize>) {
    if let Some(last) = raw.last_mut()
        && last.0 == eq
        && last.1.end == o.start
        && last.2.end == n.start
    {
        last.1.end = o.end;
        last.2.end = n.end;
    } else {
        raw.push((eq, o, n));
    }
}

/// The word diff of two paragraphs.
fn word_ops(
    od: &Document,
    op: &Paragraph,
    nd: &Document,
    np: &Paragraph,
    approx: &mut bool,
) -> Vec<WordOp> {
    let (ot, ok) = tokens(od, op);
    let (nt, nk) = tokens(nd, np);
    let (olen, nlen) = (op.text.len(), np.text.len());
    if ot.is_empty() && nt.is_empty() {
        return vec![WordOp {
            op: Op::Equal,
            old: 0..olen,
            new: 0..nlen,
            text: np.text.clone(),
        }];
    }
    let pairs = align(&ok, &nk, approx);
    let ostart = |k: usize| ot.get(k).map_or(olen, |r| r.start);
    let nstart = |k: usize| nt.get(k).map_or(nlen, |r| r.start);
    // (equal, old range, new range), neighbours of one kind merged.
    let mut raw: Vec<Piece> = Vec::new();
    let (mut a, mut b) = (0, 0);
    for &(i, j) in pairs.iter().chain(std::iter::once(&(ot.len(), nt.len()))) {
        if a < i || b < j {
            push(&mut raw, false, ostart(a)..ostart(i), nstart(b)..nstart(j));
        }
        if i < ot.len() {
            push(&mut raw, true, ot[i].clone(), nt[j].clone());
        }
        a = i + 1;
        b = j + 1;
    }
    // Spaces alone between two changes join them (one change, not two).
    let spaces: Vec<usize> = (1..raw.len().saturating_sub(1))
        .filter(|&k| {
            raw[k].0
                && !raw[k - 1].0
                && !raw[k + 1].0
                && op.text[raw[k].1.clone()].trim().is_empty()
        })
        .collect();
    for k in spaces {
        raw[k].0 = false;
    }
    let mut merged: Vec<Piece> = Vec::new();
    for (eq, o, n) in raw {
        push(&mut merged, eq, o, n);
    }
    let mut out = Vec::new();
    for (eq, o, n) in merged {
        if eq {
            out.push(WordOp {
                op: Op::Equal,
                text: np.text[n.clone()].to_owned(),
                old: o,
                new: n,
            });
            continue;
        }
        if !o.is_empty() {
            out.push(WordOp {
                op: Op::Delete,
                text: op.text[o.clone()].to_owned(),
                new: n.start..n.start,
                old: o.clone(),
            });
        }
        if !n.is_empty() {
            out.push(WordOp {
                op: Op::Insert,
                text: np.text[n.clone()].to_owned(),
                old: o.end..o.end,
                new: n,
            });
        }
    }
    out
}

/// Run properties without revision records.
fn plain_run(p: &RunProps) -> RunProps {
    let mut p = p.clone();
    for n in ["rPrChange", "ins", "del", "moveFrom", "moveTo"] {
        p.extras.remove(n);
    }
    p
}

/// Run formatting as it shows: off and unset are the same, proofing
/// language and font hints left out.
fn visible(p: &RunProps) -> RunProps {
    let mut p = plain_run(p);
    for b in [&mut p.bold, &mut p.italic, &mut p.underline] {
        if *b == Some(false) {
            *b = None;
        }
    }
    p.fonts.hint = None;
    for n in ["lang", "noProof"] {
        p.extras.remove(n);
    }
    p
}

/// Paragraph properties compared besides the style: without the mark's
/// run properties, section properties and revision records.
fn para_rest(p: &ParaProps) -> ParaProps {
    let mut p = plain_para(p);
    p.style = None;
    p
}

fn plain_para(p: &ParaProps) -> ParaProps {
    let mut p = p.clone();
    for n in ["rPr", "sectPr", "pPrChange"] {
        p.extras.remove(n);
    }
    p
}

/// Pieces of `old[orange]` and `new[nrange]` (the same text, but for
/// ignorable objects) whose formatting differs: byte ranges in the new
/// text with the old and new run properties.
fn format_segments(
    op: &Paragraph,
    orange: Range<usize>,
    np: &Paragraph,
    nrange: Range<usize>,
) -> Vec<(Range<usize>, RunProps, RunProps)> {
    // Characters that aren't ignorable objects, with their run.
    fn chars(p: &Paragraph, range: Range<usize>) -> Vec<(usize, usize, char, usize)> {
        let runs: Vec<(Range<usize>, &Run)> = p.run_ranges().collect();
        let mut k = 0;
        let mut out = Vec::new();
        for (i, ch) in p.text[range.clone()].char_indices() {
            let at = range.start + i;
            while k + 1 < runs.len() && runs[k].0.end <= at {
                k += 1;
            }
            let Some((_, run)) = runs.get(k) else { break };
            if ch == OBJECT && run.object.as_ref().is_some_and(ignorable) {
                continue;
            }
            out.push((at, ch.len_utf8(), ch, k));
        }
        out
    }
    let oc = chars(op, orange);
    let nc = chars(np, nrange);
    if oc.len() != nc.len() {
        return Vec::new();
    }
    let mut out: Vec<(Range<usize>, RunProps, RunProps)> = Vec::new();
    let mut last: Option<(usize, usize, usize)> = None; // old run, new run, end
    for (o, n) in oc.iter().zip(&nc) {
        if n.2 == OBJECT {
            last = None;
            continue;
        }
        let (or, nr) = (&op.runs[o.3], &np.runs[n.3]);
        let (was, now) = (visible(&or.props), visible(&nr.props));
        if was == now {
            last = None;
            continue;
        }
        match (last, out.last_mut()) {
            (Some((a, b, end)), Some(seg)) if a == o.3 && b == n.3 && end == n.0 => {
                seg.0.end = n.0 + n.1;
            }
            _ => out.push((n.0..n.0 + n.1, plain_run(&or.props), plain_run(&nr.props))),
        }
        last = Some((o.3, n.3, n.0 + n.1));
    }
    out
}

/// What changed between two run formattings.
fn deltas(was: &RunProps, now: &RunProps) -> Vec<FormatDelta> {
    let (a, b) = (visible(was), visible(now));
    let mut out = Vec::new();
    let on = |v: Option<bool>| v.unwrap_or(false);
    if on(a.bold) != on(b.bold) {
        out.push(FormatDelta::Bold { on: on(b.bold) });
    }
    if on(a.italic) != on(b.italic) {
        out.push(FormatDelta::Italic { on: on(b.italic) });
    }
    if on(a.underline) != on(b.underline) {
        out.push(FormatDelta::Underline {
            on: on(b.underline),
        });
    }
    let face = |p: &RunProps| {
        p.fonts
            .ascii
            .clone()
            .or_else(|| p.fonts.ascii_theme.clone())
    };
    if face(&a) != face(&b) {
        out.push(FormatDelta::Font {
            old: face(&a),
            new: face(&b),
        });
    }
    if a.size != b.size {
        out.push(FormatDelta::Size {
            old: a.size,
            new: b.size,
        });
    }
    if a.color != b.color {
        out.push(FormatDelta::Color {
            old: a.color.map(|c| c.hex()),
            new: b.color.map(|c| c.hex()),
        });
    }
    if a.style != b.style {
        out.push(FormatDelta::CharStyle {
            old: a.style.clone(),
            new: b.style.clone(),
        });
    }
    if out.is_empty() {
        out.push(FormatDelta::Other);
    }
    out
}

/// Flag deleted and inserted paragraphs with the same text as moved.
fn mark_moves(body: &mut [BlockChange]) {
    let key = |t: &str| {
        let t = t.trim();
        t.chars().any(char::is_alphanumeric).then(|| t.to_owned())
    };
    let mut deleted: HashMap<String, usize> = HashMap::new();
    let mut inserted: HashMap<String, usize> = HashMap::new();
    for c in body.iter() {
        match c {
            BlockChange::ParagraphDeleted { text, .. } => {
                if let Some(k) = key(text) {
                    *deleted.entry(k).or_default() += 1;
                }
            }
            BlockChange::ParagraphInserted { text, .. } => {
                if let Some(k) = key(text) {
                    *inserted.entry(k).or_default() += 1;
                }
            }
            _ => {}
        }
    }
    for c in body.iter_mut() {
        match c {
            BlockChange::ParagraphDeleted { text, moved, .. } => {
                *moved = key(text).is_some_and(|k| inserted.contains_key(&k));
            }
            BlockChange::ParagraphInserted { text, moved, .. } => {
                *moved = key(text).is_some_and(|k| deleted.contains_key(&k));
            }
            _ => {}
        }
    }
}

fn diff_parts(old: &Document, new: &Document, approx: &mut bool) -> Vec<PartDiff> {
    let mut out = Vec::new();
    for (kind, hf) in [
        (PartKind::Header, HfKind::Header),
        (PartKind::Footer, HfKind::Footer),
    ] {
        let of: Vec<usize> = (0..old.stories.len())
            .filter(|&i| old.stories[i].kind == hf)
            .collect();
        let nf: Vec<usize> = (0..new.stories.len())
            .filter(|&i| new.stories[i].kind == hf)
            .collect();
        for k in 0..of.len().max(nf.len()) {
            let (a, b) = (of.get(k).copied(), nf.get(k).copied());
            let name = b
                .map(|b| new.stories[b].part.clone())
                .or_else(|| a.map(|a| old.stories[a].part.clone()))
                .unwrap_or_default();
            let changes = match (a, b) {
                (Some(a), Some(b)) => {
                    let c = diff_docs(&old.stories[a].doc, &new.stories[b].doc, approx);
                    if c.is_empty() {
                        continue;
                    }
                    c
                }
                _ => Vec::new(),
            };
            out.push(PartDiff {
                kind,
                name,
                old: a,
                new: b,
                changes,
            });
        }
    }
    for (kind, nk) in [
        (PartKind::Footnote, NoteKind::Footnote),
        (PartKind::Endnote, NoteKind::Endnote),
    ] {
        let of: Vec<usize> = (0..old.notes.len())
            .filter(|&i| old.notes[i].kind == nk && !old.notes[i].separator)
            .collect();
        let nf: Vec<usize> = (0..new.notes.len())
            .filter(|&i| new.notes[i].kind == nk && !new.notes[i].separator)
            .collect();
        for k in 0..of.len().max(nf.len()) {
            let (a, b) = (of.get(k).copied(), nf.get(k).copied());
            let id = b
                .map(|b| new.notes[b].id.clone())
                .or_else(|| a.map(|a| old.notes[a].id.clone()))
                .unwrap_or_default();
            let changes = match (a, b) {
                (Some(a), Some(b)) => {
                    let c = diff_docs(&old.notes[a].doc, &new.notes[b].doc, approx);
                    if c.is_empty() {
                        continue;
                    }
                    c
                }
                _ => Vec::new(),
            };
            out.push(PartDiff {
                kind,
                name: format!("{} {id}", nk.label()),
                old: a,
                new: b,
                changes,
            });
        }
    }
    out
}

fn pictures(doc: &Document) -> Vec<(u64, PictureRef)> {
    let mut out = Vec::new();
    for (i, p) in doc.paragraphs.iter().enumerate() {
        if !p.text.contains(OBJECT) {
            continue;
        }
        for (_, o) in p.objects() {
            let name = match o {
                Object::Image(img) if img.descr.is_empty() => {
                    img.part.rsplit('/').next().unwrap_or_default().to_owned()
                }
                Object::Image(img) => img.descr.clone(),
                Object::Float(f) => f.label().to_owned(),
                _ => continue,
            };
            let key = object_key(doc, o);
            out.push((
                key,
                PictureRef {
                    para: i,
                    name,
                    hash: format!("{key:016x}"),
                },
            ));
        }
    }
    out
}

fn picture_diff(old: &Document, new: &Document) -> PictureDiff {
    let (op, np) = (pictures(old), pictures(new));
    let only = |a: &[(u64, PictureRef)], b: &[(u64, PictureRef)]| {
        let mut left: HashMap<u64, usize> = HashMap::new();
        for (k, _) in b {
            *left.entry(*k).or_default() += 1;
        }
        a.iter()
            .filter(|(k, _)| match left.get_mut(k) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    false
                }
                _ => true,
            })
            .map(|(_, p)| p.clone())
            .collect::<Vec<_>>()
    };
    PictureDiff {
        added: only(&np, &op),
        removed: only(&op, &np),
    }
}

fn stats(d: &DocDiff) -> DiffStats {
    let mut s = DiffStats {
        pictures_added: d.pictures.added.len(),
        pictures_removed: d.pictures.removed.len(),
        parts_changed: d.parts.len(),
        ..DiffStats::default()
    };
    for c in &d.body {
        match c {
            BlockChange::ParagraphChanged {
                words,
                formats,
                style,
                ..
            } => {
                if words.iter().any(|w| w.op != Op::Equal) {
                    s.paragraphs_changed += 1;
                } else {
                    s.paragraphs_reformatted += 1;
                }
                s.format_changes += formats.len();
                s.style_changes += usize::from(style.is_some());
            }
            BlockChange::ParagraphInserted { moved, .. } => {
                if *moved {
                    s.paragraphs_moved += 1;
                } else {
                    s.paragraphs_inserted += 1;
                }
            }
            BlockChange::ParagraphDeleted { moved, .. } => {
                if !*moved {
                    s.paragraphs_deleted += 1;
                }
            }
            BlockChange::TableChanged(t) => {
                s.tables_changed += 1;
                for r in &t.rows {
                    match r {
                        RowChange::Changed { .. } => s.rows_changed += 1,
                        RowChange::Inserted { .. } => s.rows_inserted += 1,
                        RowChange::Deleted { .. } => s.rows_deleted += 1,
                    }
                }
            }
            BlockChange::TableInserted { .. } => s.tables_inserted += 1,
            BlockChange::TableDeleted { .. } => s.tables_deleted += 1,
        }
    }
    s
}

// ── redline ────────────────────────────────────────────────────────────────

/// A copy of `new` in which `diff` (from [`compare`]`(old, new)`) is
/// tracked changes by `author` dated `date` (ISO 8601, e.g.
/// `2026-11-29T10:00:00Z`): Accept All gives `new`'s text, Reject All
/// `old`'s. It has no path (save it with [`Document::save_as`]). Fails
/// when `diff` doesn't fit these two documents.
pub fn redline(
    old: &Document,
    new: &Document,
    diff: &DocDiff,
    author: &str,
    date: &str,
) -> Result<Document> {
    let mut next_id = new.max_rev_id();
    for s in &new.stories {
        next_id = next_id.max(s.doc.max_rev_id());
    }
    for n in &new.notes {
        next_id = next_id.max(n.doc.max_rev_id());
    }
    next_id += 1;
    let mut out = new.snapshot(new.paragraphs.clone());
    let who = Who {
        author: author.to_owned(),
        date: date.to_owned(),
    };
    {
        let mut r = Redline::new(old, new, &who, &mut next_id, true);
        r.body(&diff.body)?;
        let Redline {
            out: paras,
            tables,
            media,
            ..
        } = r;
        out.paragraphs = paras;
        out.tables = tables;
        for (m, nm) in media {
            out.media.insert(nm.rel_id.clone(), m);
            out.new_media.push(nm);
        }
    }
    for part in &diff.parts {
        let (Some(a), Some(b)) = (part.old, part.new) else {
            continue;
        };
        if part.changes.is_empty() {
            continue;
        }
        match part.kind {
            PartKind::Header | PartKind::Footer => {
                let (Some(os), Some(ns)) = (old.stories.get(a), new.stories.get(b)) else {
                    bail!("the diff doesn't fit these documents (part {})", part.name);
                };
                if ns.locked.is_some() {
                    continue;
                }
                let mut r = Redline::new(&os.doc, &ns.doc, &who, &mut next_id, false);
                r.body(&part.changes)?;
                let st = &mut out.stories[b];
                st.doc.paragraphs = r.out;
                st.doc.tables = r.tables;
                st.modified = true;
            }
            PartKind::Footnote | PartKind::Endnote => {
                let (Some(on), Some(nn)) = (old.notes.get(a), new.notes.get(b)) else {
                    bail!("the diff doesn't fit these documents (part {})", part.name);
                };
                let mut r = Redline::new(&on.doc, &nn.doc, &who, &mut next_id, false);
                r.body(&part.changes)?;
                let note = &mut out.notes[b];
                note.doc.paragraphs = r.out;
                note.doc.tables = r.tables;
                note.xml = None;
            }
        }
    }
    out.set_path_none();
    out.mark_modified();
    Ok(out)
}

struct Who {
    author: String,
    date: String,
}

/// What a paragraph of the result is: in both versions, only the newer,
/// only the older.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Keep,
    Ins,
    Del,
}

/// Steps through two sequences given the changes' positions: equal items
/// (old, new) between them, and the changes by index.
#[derive(Clone, Copy, Debug)]
enum Walk {
    Equal(usize, usize),
    Change(usize),
}

fn walk(n_old: usize, n_new: usize, pos: &[(Option<usize>, Option<usize>)]) -> Result<Vec<Walk>> {
    let bad = || anyhow::anyhow!("the diff doesn't fit these documents");
    let (mut o, mut n) = (0, 0);
    let mut out = Vec::new();
    for (k, &(po, pn)) in pos.iter().enumerate() {
        if po.is_none() && pn.is_none() {
            return Err(bad());
        }
        while po.is_none_or(|t| o < t) && pn.is_none_or(|t| n < t) {
            if o >= n_old || n >= n_new {
                return Err(bad());
            }
            out.push(Walk::Equal(o, n));
            o += 1;
            n += 1;
        }
        if po.is_some_and(|t| t != o) || pn.is_some_and(|t| t != n) {
            return Err(bad());
        }
        out.push(Walk::Change(k));
        o += usize::from(po.is_some());
        n += usize::from(pn.is_some());
    }
    while o < n_old && n < n_new {
        out.push(Walk::Equal(o, n));
        o += 1;
        n += 1;
    }
    if o != n_old || n != n_new {
        return Err(bad());
    }
    Ok(out)
}

struct Redline<'a> {
    old: &'a Document,
    new: &'a Document,
    who: &'a Who,
    next_id: &'a mut u64,
    /// Pictures in deleted text are added to the package again (body only).
    carry_media: bool,
    media: Vec<(crate::docx::Media, NewMedia)>,
    /// Old relationship id → the carried picture's relationship id and part.
    carried: HashMap<String, (String, String)>,
    next_media: u32,
    doc_pr: u32,
    next_table: u32,
    out: Vec<Paragraph>,
    tables: Tables,
    /// Paragraphs of the container being built (body stretch or cell),
    /// whose marks are tracked when it's done.
    seg: Vec<(Paragraph, Status)>,
}

impl<'a> Redline<'a> {
    fn new(
        old: &'a Document,
        new: &'a Document,
        who: &'a Who,
        next_id: &'a mut u64,
        carry_media: bool,
    ) -> Self {
        Self {
            old,
            new,
            who,
            next_id,
            carry_media,
            media: Vec::new(),
            carried: HashMap::new(),
            next_media: 1,
            doc_pr: if carry_media { new.max_doc_pr() } else { 0 },
            next_table: new.tables.keys().max().map_or(1, |m| m + 1),
            out: Vec::new(),
            tables: Tables::new(),
            seg: Vec::new(),
        }
    }

    fn id(&mut self) -> u64 {
        let id = *self.next_id;
        *self.next_id += 1;
        id
    }

    fn attrs(&mut self) -> String {
        let id = self.id();
        format!(
            "w:id=\"{id}\" w:author=\"{}\" w:date=\"{}\"",
            xml::escape(&self.who.author),
            xml::escape(&self.who.date)
        )
    }

    /// A text revision.
    fn rev(&mut self, kind: RevKind) -> Arc<Revision> {
        let name = if kind == RevKind::Insert {
            "ins"
        } else {
            "del"
        };
        let attrs = self.attrs();
        Arc::new(Revision {
            kind,
            tag: format!("<w:{name} {attrs}>"),
            author: self.who.author.clone(),
            date: self.who.date.clone(),
        })
    }

    /// A paragraph mark's or row's revision element.
    fn mark_el(&mut self, kind: RevKind) -> String {
        let name = if kind == RevKind::Insert {
            "ins"
        } else {
            "del"
        };
        let attrs = self.attrs();
        format!("<w:{name} {attrs}/>")
    }

    fn body(&mut self, changes: &[BlockChange]) -> Result<()> {
        let ob = body_blocks(&self.old.paragraphs);
        let nb = body_blocks(&self.new.paragraphs);
        self.blocks(&ob, &nb, changes, None)?;
        self.flush();
        if self.out.is_empty() {
            self.out.push(Paragraph::default());
        }
        Ok(())
    }

    fn blocks(
        &mut self,
        ob: &[Block],
        nb: &[Block],
        changes: &[BlockChange],
        cell: Option<CellRef>,
    ) -> Result<()> {
        let bad = || anyhow::anyhow!("the diff doesn't fit these documents");
        let oi: HashMap<usize, usize> =
            ob.iter().enumerate().map(|(k, b)| (b.first(), k)).collect();
        let ni: HashMap<usize, usize> =
            nb.iter().enumerate().map(|(k, b)| (b.first(), k)).collect();
        let mut pos = Vec::with_capacity(changes.len());
        for c in changes {
            let (o, n) = c.positions();
            let o = match o {
                Some(i) => Some(*oi.get(&i).ok_or_else(bad)?),
                None => None,
            };
            let n = match n {
                Some(i) => Some(*ni.get(&i).ok_or_else(bad)?),
                None => None,
            };
            pos.push((o, n));
        }
        for step in walk(ob.len(), nb.len(), &pos)? {
            match step {
                Walk::Equal(a, b) => match (ob[a], nb[b]) {
                    (Block::Para(_), Block::Para(j)) => {
                        let mut p = self.new.paragraphs[j].clone();
                        if cell.is_some() {
                            p.cell = cell;
                        }
                        self.seg.push((p, Status::Keep));
                    }
                    (Block::Table { .. }, Block::Table { id, start, end }) => {
                        self.flush();
                        let t = self.new.tables.get(&id).ok_or_else(bad)?;
                        self.tables.insert(id, t.clone());
                        self.out
                            .extend(self.new.paragraphs[start..end].iter().cloned());
                    }
                    _ => return Err(bad()),
                },
                Walk::Change(k) => {
                    let (o, n) = pos[k];
                    let (ob_k, nb_k) = (o.map(|o| ob[o]), n.map(|n| nb[n]));
                    match (&changes[k], ob_k, nb_k) {
                        (
                            BlockChange::ParagraphChanged {
                                old, new, words, ..
                            },
                            Some(Block::Para(_)),
                            Some(Block::Para(_)),
                        ) => {
                            let p = self.changed_para(*old, *new, words, cell)?;
                            self.seg.push((p, Status::Keep));
                        }
                        (BlockChange::ParagraphInserted { new, .. }, _, Some(Block::Para(_))) => {
                            let p = self.inserted_para(*new, cell);
                            self.seg.push((p, Status::Ins));
                        }
                        (BlockChange::ParagraphDeleted { old, .. }, Some(Block::Para(_)), _) => {
                            let p = self.deleted_para(*old, cell);
                            self.seg.push((p, Status::Del));
                        }
                        (
                            BlockChange::TableChanged(t),
                            Some(Block::Table {
                                start: s0, end: e0, ..
                            }),
                            Some(Block::Table {
                                start: s1, end: e1, ..
                            }),
                        ) => {
                            self.flush();
                            self.table_changed(t, s0..e0, s1..e1)?;
                        }
                        (
                            BlockChange::TableInserted { .. },
                            _,
                            Some(Block::Table { id, start, end }),
                        ) => {
                            self.flush();
                            self.table_inserted(id, start..end)?;
                        }
                        (
                            BlockChange::TableDeleted { .. },
                            Some(Block::Table { id, start, end }),
                            _,
                        ) => {
                            self.flush();
                            self.table_deleted(id, start..end)?;
                        }
                        _ => return Err(bad()),
                    }
                }
            }
        }
        Ok(())
    }

    /// Track the paragraph marks of the container just built, so that
    /// Accept All drops the deleted paragraphs and Reject All the inserted
    /// ones: a paragraph that goes joins the next one that stays (its mark
    /// is removed); after the last one that stays, that one's mark is.
    fn flush(&mut self) {
        let mut seg = std::mem::take(&mut self.seg);
        let n = seg.len();
        if n >= 2 {
            for accept in [true, false] {
                let gone = |s: Status| {
                    if accept {
                        s == Status::Del
                    } else {
                        s == Status::Ins
                    }
                };
                let last = (0..n).rev().find(|&i| !gone(seg[i].1));
                let mut remove = vec![false; n - 1];
                match last {
                    Some(l) => {
                        for (i, r) in remove.iter_mut().enumerate() {
                            *r = (i < l && gone(seg[i].1)) || i >= l;
                        }
                    }
                    None => remove.fill(true),
                }
                let kind = if accept {
                    RevKind::Delete
                } else {
                    RevKind::Insert
                };
                for (i, r) in remove.into_iter().enumerate() {
                    if r {
                        let el = self.mark_el(kind);
                        crate::track::set_mark_rev(&mut seg[i].0, &el);
                    }
                }
            }
        }
        self.out.extend(seg.into_iter().map(|(p, _)| p));
    }

    fn changed_para(
        &mut self,
        o: usize,
        n: usize,
        words: &[WordOp],
        cell: Option<CellRef>,
    ) -> Result<Paragraph> {
        let bad = || anyhow::anyhow!("the diff doesn't fit these documents");
        let (old, new) = (self.old, self.new);
        let op = old.paragraphs.get(o).ok_or_else(bad)?;
        let np = new.paragraphs.get(n).ok_or_else(bad)?;
        let mut r = Paragraph {
            text: String::new(),
            runs: Vec::new(),
            props: np.props.clone(),
            cell: if cell.is_some() { cell } else { np.cell },
        };
        // Formatting records to add: byte ranges in `r`, old properties.
        let mut fmt: Vec<(Range<usize>, RunProps)> = Vec::new();
        for w in words {
            if op.text.get(w.old.clone()).is_none() || np.text.get(w.new.clone()).is_none() {
                return Err(bad());
            }
            match w.op {
                Op::Equal => {
                    let at = r.text.len();
                    for (range, was, _) in format_segments(op, w.old.clone(), np, w.new.clone()) {
                        let shift = |x: usize| at + x - w.new.start;
                        fmt.push((shift(range.start)..shift(range.end), was));
                    }
                    push_pieces(&mut r, slice(np, w.new.clone()));
                }
                Op::Insert => {
                    let rev = self.rev(RevKind::Insert);
                    let mut pieces = slice(np, w.new.clone());
                    for (_, run) in &mut pieces {
                        if !run.object.as_ref().is_some_and(Object::is_marker) {
                            run.rev = Some(rev.clone());
                        }
                    }
                    push_pieces(&mut r, pieces);
                }
                Op::Delete => {
                    let rev = self.rev(RevKind::Delete);
                    let pieces = self.carry(op, w.old.clone(), &rev);
                    push_pieces(&mut r, pieces);
                }
            }
        }
        if r.runs.is_empty() {
            let props = np.runs.first().map(|r| r.props.clone()).unwrap_or_default();
            r.runs.push(Run::text(0, props));
        }
        for (range, was) in fmt {
            let mut x = crate::docx::rpr_xml(&was);
            if x.is_empty() {
                x = "<w:rPr/>".to_owned();
            }
            let attrs = self.attrs();
            let record = format!("<w:rPrChange {attrs}>{x}</w:rPrChange>");
            let a = r.split_run_at(range.start);
            let b = r.split_run_at(range.end);
            for run in &mut r.runs[a..b] {
                if run.object.is_none() && crate::fmt_track::run_change(&run.props).is_none() {
                    run.props.extras.push(&record);
                }
            }
        }
        if plain_para(&op.props) != plain_para(&np.props)
            && crate::fmt_track::para_change(&r.props).is_none()
        {
            let attrs = self.attrs();
            let was = Paragraph {
                props: plain_para(&op.props),
                ..Paragraph::new("x")
            };
            let mut x = crate::docx::ppr_xml(&was);
            if x.is_empty() {
                x = "<w:pPr/>".to_owned();
            }
            r.props
                .extras
                .push(&format!("<w:pPrChange {attrs}>{x}</w:pPrChange>"));
        }
        r.normalize();
        Ok(r)
    }

    fn inserted_para(&mut self, n: usize, cell: Option<CellRef>) -> Paragraph {
        let mut p = self.new.paragraphs[n].clone();
        if cell.is_some() {
            p.cell = cell;
        }
        let rev = self.rev(RevKind::Insert);
        for run in &mut p.runs {
            if run.len > 0 && !run.object.as_ref().is_some_and(Object::is_marker) {
                run.rev = Some(rev.clone());
            }
        }
        p.normalize();
        p
    }

    fn deleted_para(&mut self, o: usize, cell: Option<CellRef>) -> Paragraph {
        let old = self.old;
        let op = &old.paragraphs[o];
        let rev = self.rev(RevKind::Delete);
        let pieces = self.carry(op, 0..op.text.len(), &rev);
        let mut props = op.props.clone();
        // Its section break and list belong to the old document.
        props.extras.remove("sectPr");
        props.extras.remove("pPrChange");
        if let Some(num) = props.num
            && num.id != 0
            && !self.new.numbering.nums.contains_key(&num.id)
        {
            props.num = None;
        }
        let mut p = Paragraph {
            text: String::new(),
            runs: Vec::new(),
            props,
            cell,
        };
        push_pieces(&mut p, pieces);
        if p.runs.is_empty() {
            let props = op
                .runs
                .first()
                .map(|r| plain_run(&r.props))
                .unwrap_or_default();
            p.runs.push(Run::text(0, props));
        }
        crate::track::strip_mark(&mut p, &["ins", "del", "moveTo", "moveFrom"]);
        p.normalize();
        p
    }

    /// Old text `range` of `p` as deleted pieces for the result: objects
    /// the result can't hold dropped, hyperlinks to old relationships
    /// unlinked.
    fn carry(
        &mut self,
        p: &Paragraph,
        range: Range<usize>,
        rev: &Arc<Revision>,
    ) -> Vec<(String, Run)> {
        let mut out = Vec::new();
        for (t, mut run) in slice(p, range) {
            if let Some(o) = run.object.take() {
                match self.carry_object(&o) {
                    Some(o) => run.object = Some(o),
                    None => continue,
                }
            }
            run.props = plain_run(&run.props);
            if run.link.as_deref().is_some_and(|l| l.contains("r:id")) {
                run.link = None;
            }
            run.rev = Some(rev.clone());
            out.push((t, run));
        }
        out
    }

    fn carry_object(&mut self, o: &Object) -> Option<Object> {
        match o {
            Object::Field(m) => {
                let s = format!("{m:?}");
                (!s.contains("r:id") && !s.contains("r:embed")).then(|| o.clone())
            }
            Object::Image(img) if self.carry_media => {
                let (rel_id, part) = match self.carried.get(&img.rel_id) {
                    Some(x) => x.clone(),
                    None => {
                        let bytes = self.old.image_bytes(&img.rel_id)?;
                        let format = ImageFormat::sniff(&bytes);
                        if format == ImageFormat::Other {
                            return None;
                        }
                        let new = self.new;
                        let n = (self.next_media..).find(|n| {
                            let id = format!("rIdKantorCompare{n}");
                            !new.media.contains_key(&id)
                                && !new.package.as_ref().is_some_and(|p| p.has_rel(&id))
                        })?;
                        self.next_media = n + 1;
                        let rel_id = format!("rIdKantorCompare{n}");
                        let part = format!("word/media/kantor_compare{n}.{}", format.extension());
                        self.media.push((
                            crate::docx::Media {
                                part: part.clone(),
                                bytes: Some(bytes.clone()),
                            },
                            NewMedia {
                                rel_id: rel_id.clone(),
                                part: part.clone(),
                                bytes,
                            },
                        ));
                        self.carried
                            .insert(img.rel_id.clone(), (rel_id.clone(), part.clone()));
                        (rel_id, part)
                    }
                };
                self.doc_pr += 1;
                Some(Object::Image(Arc::new(Image {
                    rel_id,
                    cx: img.cx,
                    cy: img.cy,
                    descr: img.descr.clone(),
                    xml: None,
                    doc_pr: self.doc_pr,
                    part,
                })))
            }
            _ => None,
        }
    }

    fn table_changed(
        &mut self,
        t: &TableDiff,
        orange: Range<usize>,
        nrange: Range<usize>,
    ) -> Result<()> {
        let bad = || anyhow::anyhow!("the diff doesn't fit these documents");
        let (old, new) = (self.old, self.new);
        let ot = old.tables.get(&t.old_table).ok_or_else(bad)?;
        let nt = new.tables.get(&t.new_table).ok_or_else(bad)?;
        let og = cell_grid(&old.paragraphs, orange);
        let ng = cell_grid(&new.paragraphs, nrange);
        let id = t.new_table;
        let mut table = nt.clone();
        table.rows.clear();
        let pos: Vec<_> = t.rows.iter().map(RowChange::positions).collect();
        for step in walk(og.len(), ng.len(), &pos)? {
            match step {
                Walk::Equal(a, b) => self.row_from_new(&mut table, id, b, &ng, None, a, &og)?,
                Walk::Change(k) => match &t.rows[k] {
                    RowChange::Changed { old, new, cells } => {
                        self.row_from_new(&mut table, id, *new, &ng, Some(cells), *old, &og)?
                    }
                    RowChange::Inserted { new, .. } => {
                        let ri = table.rows.len() as u32;
                        let mut row = nt.rows.get(*new).cloned().unwrap_or_default();
                        let el = self.mark_el(RevKind::Insert);
                        crate::track_table::set_row_rev(&mut row, &el);
                        table.rows.push(row);
                        for (c, paras) in ng[*new].iter().enumerate() {
                            let cref = CellRef {
                                table: id,
                                row: ri,
                                cell: c as u32,
                            };
                            for &i in paras {
                                let p = self.inserted_para(i, Some(cref));
                                self.out.push(p);
                            }
                        }
                    }
                    RowChange::Deleted { old, .. } => {
                        let ri = table.rows.len() as u32;
                        let mut row = ot.rows.get(*old).cloned().unwrap_or_default();
                        let el = self.mark_el(RevKind::Delete);
                        crate::track_table::set_row_rev(&mut row, &el);
                        table.rows.push(row);
                        for (c, paras) in og[*old].iter().enumerate() {
                            let cref = CellRef {
                                table: id,
                                row: ri,
                                cell: c as u32,
                            };
                            for &i in paras {
                                let p = self.deleted_para(i, Some(cref));
                                self.out.push(p);
                            }
                        }
                    }
                },
            }
        }
        self.tables.insert(id, table);
        Ok(())
    }

    /// Row `n` of the new table (as row `table.rows.len()`), with cell
    /// changes against row `o` of the old one.
    #[allow(clippy::too_many_arguments)]
    fn row_from_new(
        &mut self,
        table: &mut crate::table::Table,
        id: u32,
        n: usize,
        ng: &[Vec<Vec<usize>>],
        cells: Option<&[CellDiff]>,
        o: usize,
        og: &[Vec<Vec<usize>>],
    ) -> Result<()> {
        let bad = || anyhow::anyhow!("the diff doesn't fit these documents");
        let new = self.new;
        let nt = new.tables.get(&id).ok_or_else(bad)?;
        let ri = table.rows.len() as u32;
        table.rows.push(nt.rows.get(n).cloned().unwrap_or_default());
        let row = ng.get(n).ok_or_else(bad)?;
        for (c, paras) in row.iter().enumerate() {
            let cref = CellRef {
                table: id,
                row: ri,
                cell: c as u32,
            };
            match cells.and_then(|cs| cs.iter().find(|d| d.cell == c)) {
                Some(d) => {
                    let op = og.get(o).and_then(|r| r.get(c)).ok_or_else(bad)?;
                    let ob: Vec<Block> = op.iter().map(|&i| Block::Para(i)).collect();
                    let nb: Vec<Block> = paras.iter().map(|&i| Block::Para(i)).collect();
                    self.blocks(&ob, &nb, &d.changes, Some(cref))?;
                    self.flush();
                }
                None => {
                    for &i in paras {
                        let mut p = new.paragraphs[i].clone();
                        p.cell = Some(cref);
                        self.out.push(p);
                    }
                }
            }
        }
        Ok(())
    }

    fn table_inserted(&mut self, id: u32, range: Range<usize>) -> Result<()> {
        let mut table = self
            .new
            .tables
            .get(&id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("the diff doesn't fit these documents"))?;
        for row in &mut table.rows {
            let el = self.mark_el(RevKind::Insert);
            crate::track_table::set_row_rev(row, &el);
        }
        for i in range {
            let p = self.inserted_para(i, None);
            self.out.push(p);
        }
        self.tables.insert(id, table);
        Ok(())
    }

    fn table_deleted(&mut self, old_id: u32, range: Range<usize>) -> Result<()> {
        let mut table = self
            .old
            .tables
            .get(&old_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("the diff doesn't fit these documents"))?;
        let id = self.next_table;
        self.next_table += 1;
        for row in &mut table.rows {
            let el = self.mark_el(RevKind::Delete);
            crate::track_table::set_row_rev(row, &el);
        }
        for i in range {
            let cell = self.old.paragraphs[i]
                .cell
                .map(|c| CellRef { table: id, ..c });
            let p = self.deleted_para(i, cell);
            self.out.push(p);
        }
        self.tables.insert(id, table);
        Ok(())
    }
}

/// The runs of `p` over `range`, cut to it, with their text.
fn slice(p: &Paragraph, range: Range<usize>) -> Vec<(String, Run)> {
    let mut out = Vec::new();
    for (r, run) in p.run_ranges() {
        let (a, b) = (r.start.max(range.start), r.end.min(range.end));
        if a >= b {
            continue;
        }
        if run.object.is_some() && (a, b) != (r.start, r.end) {
            continue;
        }
        out.push((
            p.text[a..b].to_owned(),
            Run {
                len: b - a,
                ..run.clone()
            },
        ));
    }
    out
}

fn push_pieces(p: &mut Paragraph, pieces: Vec<(String, Run)>) {
    for (t, run) in pieces {
        p.text.push_str(&t);
        p.runs.push(run);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_finds_the_lcs() {
        let mut approx = false;
        let a = [1, 2, 3, 4, 5];
        let b = [1, 3, 9, 4, 5, 6];
        assert_eq!(
            align(&a, &b, &mut approx),
            vec![(0, 0), (2, 1), (3, 3), (4, 4)]
        );
        assert!(!approx);
    }

    #[test]
    fn unique_anchors_are_increasing() {
        let a = [5, 1, 2, 3];
        let b = [1, 2, 5, 3];
        let lis = unique_lis(&a, &b);
        assert_eq!(lis, vec![(1, 0), (2, 1), (3, 3)]);
    }

    #[test]
    fn strip_ids_keeps_other_attributes() {
        assert_eq!(
            strip_ids("<w:bookmarkStart w:id=\"3\" w:col=\"2\"/>"),
            "<w:bookmarkStart w:col=\"2\"/>"
        );
    }

    #[test]
    fn walk_fills_equal_steps() {
        let steps = walk(3, 3, &[(Some(1), Some(1))]).unwrap();
        assert_eq!(steps.len(), 3);
        assert!(walk(3, 2, &[]).is_err());
    }
}
