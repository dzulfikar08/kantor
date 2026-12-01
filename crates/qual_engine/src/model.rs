//! The project: sources (transcripts), cases, the code tree, coded
//! segments and memos, and the edits on them.
//!
//! Offsets are byte offsets into a source's text (always on character
//! boundaries); REFI-QDA's character positions are converted at the
//! exchange boundary ([`crate::qdpx`]). A source's text is a copy taken
//! when it was imported, so the original file is never written.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

/// An id, unique within a project across every kind of item.
pub type Id = u32;

/// The format written in `format`; files from a newer Kantor are refused.
pub const FORMAT: u32 = 1;

/// Code colours, in the order new codes take them (readable on white and
/// on dark backgrounds, told apart in stripes).
pub const PALETTE: [&str; 12] = [
    "#E4572E", "#2E86AB", "#76B041", "#F2A541", "#8E5DB4", "#17A398", "#D64291", "#5C6BC0",
    "#C0883A", "#3FA34D", "#B5485D", "#3D7EA6",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(default = "format_one")]
    pub format: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub coders: Vec<Coder>,
    /// The coder new segments and memos are made by.
    #[serde(default)]
    pub coder: Id,
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub cases: Vec<Case>,
    /// Case attribute names in column order (informant code, role,
    /// gender, age…).
    #[serde(default)]
    pub attributes: Vec<String>,
    /// The code tree: each code names its parent; siblings keep the order
    /// they have here.
    #[serde(default)]
    pub codes: Vec<Code>,
    #[serde(default)]
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub memos: Vec<Memo>,
    /// Codes suggested (by Paparan AI) and not yet accepted or rejected:
    /// they code nothing until accepted ([`crate::suggest`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<crate::suggest::Suggestion>,
    /// Links between items (relations, see-also links, memo links).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<crate::links::Link>,
    /// Named groups of transcripts and cases (filters).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<crate::links::Set>,
    /// Concept maps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub maps: Vec<crate::map::Map>,
    #[serde(default)]
    pub next_id: Id,
}

fn format_one() -> u32 {
    FORMAT
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coder {
    pub id: Id,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// A Word document (.docx, .doc, .rtf).
    Word,
    /// An OpenDocument text (.odt).
    Odt,
    /// A plain text file.
    Text,
    /// One open-ended question of a questionnaire export: a paragraph per
    /// respondent.
    Survey,
    /// A PDF: its text (pages one after another, see [`Source::pages`]) is
    /// coded as text, and areas of its pages as regions.
    Pdf,
    /// A picture (.png, .jpg): coded by regions only (no text).
    Picture,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: Id,
    pub name: String,
    pub kind: SourceKind,
    /// The text coded: paragraphs joined by `\n`.
    pub text: Arc<str>,
    /// The file it came from, relative to the project file when it is
    /// beside it (else absolute).
    #[serde(default)]
    pub path: Option<String>,
    /// The recording the transcript was made from (audio or video),
    /// relative to the project file as `path`: its timestamps open it at
    /// their time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<String>,
    /// SHA-like fingerprint of the text at import ([`fingerprint`]), to
    /// see that the file changed.
    #[serde(default)]
    pub fingerprint: String,
    /// The case (participant) the whole source belongs to.
    #[serde(default)]
    pub case: Option<Id>,
    /// Who speaks from where (FGD speakers, survey respondents): each
    /// turn runs to the next one's start.
    #[serde(default)]
    pub turns: Vec<Turn>,
    #[serde(default)]
    pub added: String,
    /// Bold, italic, underlined and heading text of the source file
    /// (shown, never coded: segments are ranges of the plain text).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    /// A PDF's pages: where each page's text starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<usize>,
    /// A PDF's page sizes in points, or a picture's size in pixels (one
    /// entry): what regions are fractions of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<[f32; 2]>,
}

/// Formatting of a stretch of a source's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub start: usize,
    pub end: usize,
    #[serde(default, rename = "b", skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, rename = "i", skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, rename = "u", skip_serializing_if = "is_false")]
    pub underline: bool,
    /// Heading level (1–6), 0 for body text.
    #[serde(default, rename = "h", skip_serializing_if = "is_zero")]
    pub heading: u8,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// An area of a PDF page or a picture, as fractions (0–1) of its width
/// and height from the top left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Region {
    /// The page (0-based; 0 for a picture).
    #[serde(default)]
    pub page: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Region {
    /// Whether two regions of one page share area.
    pub fn overlaps(&self, o: &Region) -> bool {
        self.page == o.page
            && self.x < o.x + o.w
            && o.x < self.x + self.w
            && self.y < o.y + o.h
            && o.y < self.y + self.h
    }

    /// The region clamped to the page, its sides at least a little apart.
    pub fn clamped(self) -> Region {
        let x = self.x.clamp(0.0, 1.0);
        let y = self.y.clamp(0.0, 1.0);
        Region {
            page: self.page,
            x,
            y,
            w: self.w.clamp(0.0, 1.0 - x),
            h: self.h.clamp(0.0, 1.0 - y),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub start: usize,
    /// `None`: the interviewer or moderator (no case).
    pub case: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Case {
    pub id: Id,
    /// The informant code as the thesis writes it: "Informan 1", "P3".
    pub name: String,
    #[serde(default)]
    pub attrs: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Code {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub parent: Option<Id>,
    /// `#RRGGBB`.
    pub color: String,
    /// The codebook entry: what the code means, when to use it.
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub id: Id,
    pub source: Id,
    pub start: usize,
    pub end: usize,
    pub code: Id,
    pub coder: Id,
    #[serde(default)]
    pub created: String,
    /// A region of a PDF page or a picture (`start` = `end` = 0): coded
    /// area instead of text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<Region>,
}

impl Segment {
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }

    /// Coded text (not a region).
    pub fn is_text(&self) -> bool {
        self.region.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum MemoTarget {
    Project,
    Code(Id),
    Segment(Id),
    Source(Id),
    Case(Id),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Memo {
    pub id: Id,
    #[serde(default)]
    pub title: String,
    pub text: String,
    pub target: MemoTarget,
    #[serde(default)]
    pub coder: Id,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub modified: String,
}

/// Now, as RFC 3339 in UTC to the second.
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// A short fingerprint of a text (FNV-1a 64, hex): enough to notice a
/// changed transcript, not a security hash.
pub fn fingerprint(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Fold a name for matching: lower case, single spaces.
pub fn fold(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl Source {
    /// The case a position belongs to: its turn's, else the source's.
    pub fn case_at(&self, at: usize) -> Option<Id> {
        let i = self.turns.partition_point(|t| t.start <= at);
        if i > 0 {
            self.turns[i - 1].case
        } else {
            self.case
        }
    }

    /// The 1-based page of a PDF holding byte `at` (`None` for other
    /// sources).
    pub fn page_of(&self, at: usize) -> Option<usize> {
        if self.pages.is_empty() {
            return None;
        }
        Some(self.pages.partition_point(|&p| p <= at).max(1))
    }

    /// Whether the source has text to code (a picture or a scanned PDF
    /// has none).
    pub fn has_text(&self) -> bool {
        self.kind != SourceKind::Picture && !self.is_scanned()
    }

    /// A PDF without any text: scanned pages (only areas can be coded).
    pub fn is_scanned(&self) -> bool {
        self.kind == SourceKind::Pdf && self.text.trim().is_empty()
    }

    /// The 0-based pages of a PDF that have no text (scanned pages).
    pub fn pages_without_text(&self) -> Vec<usize> {
        if self.kind != SourceKind::Pdf {
            return Vec::new();
        }
        let len = self.text.len();
        (0..self.sizes.len().max(self.pages.len()))
            .filter(|&i| {
                let start = self.pages.get(i).copied().unwrap_or(len).min(len);
                let end = self.pages.get(i + 1).copied().unwrap_or(len).min(len);
                self.text
                    [floor_boundary(&self.text, start)..floor_boundary(&self.text, end.max(start))]
                    .trim()
                    .is_empty()
            })
            .collect()
    }

    /// Whether areas of it can be coded.
    pub fn has_regions(&self) -> bool {
        matches!(self.kind, SourceKind::Pdf | SourceKind::Picture)
    }

    /// The 1-based line (paragraph) holding byte `at`.
    pub fn line_of(&self, at: usize) -> usize {
        let at = at.min(self.text.len());
        self.text.as_bytes()[..at]
            .iter()
            .filter(|&&b| b == b'\n')
            .count()
            + 1
    }

    /// Byte ranges of the lines (paragraphs), without their `\n`.
    pub fn lines(&self) -> Vec<Range<usize>> {
        line_ranges(&self.text)
    }

    /// The text of `r`, clamped to the text and to character boundaries.
    pub fn slice(&self, r: Range<usize>) -> &str {
        let s = floor_boundary(&self.text, r.start);
        let e = floor_boundary(&self.text, r.end.max(r.start));
        &self.text[s..e]
    }
}

/// Byte ranges of the `\n`-separated lines of `text`.
pub fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            out.push(start..i);
            start = i + 1;
        }
    }
    out.push(start..text.len());
    out
}

/// The largest character boundary at or before `i`.
pub fn floor_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The smallest character boundary at or after `i`.
pub fn ceil_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// What a coding edit did, for undo labels and the status bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    pub added: usize,
    pub removed: usize,
    pub trimmed: usize,
}

impl Project {
    pub fn new(name: &str, coder: &str) -> Self {
        let mut p = Self {
            format: FORMAT,
            name: name.to_owned(),
            description: String::new(),
            created: now(),
            coders: Vec::new(),
            coder: 0,
            sources: Vec::new(),
            cases: Vec::new(),
            attributes: Vec::new(),
            codes: Vec::new(),
            segments: Vec::new(),
            memos: Vec::new(),
            suggestions: Vec::new(),
            links: Vec::new(),
            sets: Vec::new(),
            maps: Vec::new(),
            next_id: 1,
        };
        p.coder = p.add_coder(coder);
        p
    }

    /// Read a `.kqual` project (JSON).
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        let mut p: Project = serde_json::from_slice(bytes)
            .map_err(|e| anyhow::anyhow!("not a Kantor qualitative project: {e}"))?;
        if p.format > FORMAT {
            bail!(
                "this project was saved by a newer Kantor (format {}); update Kantor to open it",
                p.format
            );
        }
        p.repair();
        Ok(p)
    }

    /// The project as written to disk: pretty JSON, so two coders' copies
    /// can be compared by eye.
    pub fn to_json(&self) -> Vec<u8> {
        let mut v = serde_json::to_vec_pretty(self).unwrap_or_default();
        v.push(b'\n');
        v
    }

    /// Make a hand-edited or older file consistent: ids above `next_id`,
    /// a coder, segments inside their text, references that exist.
    pub fn repair(&mut self) {
        let max = self
            .coders
            .iter()
            .map(|c| c.id)
            .chain(self.sources.iter().map(|s| s.id))
            .chain(self.cases.iter().map(|c| c.id))
            .chain(self.codes.iter().map(|c| c.id))
            .chain(self.segments.iter().map(|s| s.id))
            .chain(self.memos.iter().map(|m| m.id))
            .chain(self.suggestions.iter().map(|m| m.id))
            .chain(self.links.iter().map(|m| m.id))
            .chain(self.sets.iter().map(|m| m.id))
            .chain(self.maps.iter().map(|m| m.id))
            .max()
            .unwrap_or(0);
        self.next_id = self.next_id.max(max + 1);
        if self.coders.is_empty() {
            let id = self.alloc();
            self.coders.push(Coder {
                id,
                name: "Coder 1".into(),
            });
        }
        if !self.coders.iter().any(|c| c.id == self.coder) {
            self.coder = self.coders[0].id;
        }
        let codes: Vec<Id> = self.codes.iter().map(|c| c.id).collect();
        for c in &mut self.codes {
            if c.parent.is_some_and(|p| p == c.id || !codes.contains(&p)) {
                c.parent = None;
            }
        }
        // A parent loop (hand edits): cut it at the code that closes it.
        for id in codes.clone() {
            let mut seen = vec![id];
            let mut at = self.code(id).and_then(|c| c.parent);
            let mut cut = false;
            while let Some(p) = at {
                if seen.contains(&p) {
                    cut = true;
                    break;
                }
                seen.push(p);
                at = self.code(p).and_then(|c| c.parent);
            }
            if cut && let Ok(c) = self.code_mut(id) {
                c.parent = None;
            }
        }
        let sources: BTreeMap<Id, usize> =
            self.sources.iter().map(|s| (s.id, s.text.len())).collect();
        self.segments.retain(|s| {
            codes.contains(&s.code) && sources.get(&s.source).is_some_and(|&len| s.end <= len)
        });
        for s in &mut self.segments {
            if let Some(r) = &mut s.region {
                *r = r.clamped();
                s.start = 0;
                s.end = 0;
                continue;
            }
            if let Some(src) = self.sources.iter().find(|x| x.id == s.source) {
                s.start = floor_boundary(&src.text, s.start);
                s.end = ceil_boundary(&src.text, s.end);
            }
        }
        self.segments
            .retain(|s| s.start < s.end || s.region.is_some_and(|r| r.w > 0.0 && r.h > 0.0));
        self.suggestions.retain(|g| {
            sources
                .get(&g.source)
                .is_some_and(|&len| g.start < g.end && g.end <= len)
        });
        for s in &mut self.sources {
            s.turns.sort_by_key(|t| t.start);
            let len = s.text.len();
            s.marks.retain(|m| m.start < m.end && m.end <= len);
            for m in &mut s.marks {
                m.start = floor_boundary(&s.text, m.start);
                m.end = ceil_boundary(&s.text, m.end);
            }
            s.pages.retain(|&p| p <= len);
        }
        self.prune_refs();
    }

    pub fn alloc(&mut self) -> Id {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }

    // --- lookups -------------------------------------------------------

    pub fn code(&self, id: Id) -> Option<&Code> {
        self.codes.iter().find(|c| c.id == id)
    }

    fn code_mut(&mut self, id: Id) -> Result<&mut Code> {
        self.codes
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| anyhow::anyhow!("no code {id}"))
    }

    pub fn source(&self, id: Id) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn case(&self, id: Id) -> Option<&Case> {
        self.cases.iter().find(|c| c.id == id)
    }

    pub fn segment(&self, id: Id) -> Option<&Segment> {
        self.segments.iter().find(|s| s.id == id)
    }

    pub fn memo(&self, id: Id) -> Option<&Memo> {
        self.memos.iter().find(|m| m.id == id)
    }

    pub fn coder_name(&self, id: Id) -> &str {
        self.coders
            .iter()
            .find(|c| c.id == id)
            .map_or("", |c| c.name.as_str())
    }

    /// A code by name (any case, spaces folded), or by its path
    /// `Theme/Category/Code`.
    pub fn find_code(&self, name: &str) -> Option<Id> {
        let want = fold(name);
        if let Some(c) = self.codes.iter().find(|c| fold(&c.name) == want) {
            return Some(c.id);
        }
        self.codes
            .iter()
            .find(|c| fold(&self.path(c.id).join("/")) == want)
            .map(|c| c.id)
    }

    pub fn find_case(&self, name: &str) -> Option<Id> {
        let want = fold(name);
        self.cases
            .iter()
            .find(|c| fold(&c.name) == want)
            .map(|c| c.id)
    }

    pub fn find_source(&self, name: &str) -> Option<Id> {
        let want = fold(name);
        self.sources
            .iter()
            .find(|s| fold(&s.name) == want)
            .map(|s| s.id)
    }

    /// Children of `parent` (`None`: the top level), in order.
    pub fn children(&self, parent: Option<Id>) -> Vec<Id> {
        self.codes
            .iter()
            .filter(|c| c.parent == parent)
            .map(|c| c.id)
            .collect()
    }

    /// `id` and every code under it, depth first.
    pub fn subtree(&self, id: Id) -> Vec<Id> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            let kids = self.children(Some(out[i]));
            out.splice(i + 1..i + 1, kids);
            i += 1;
        }
        out
    }

    /// Every code in tree order with its depth (0 = top level).
    pub fn tree(&self) -> Vec<(Id, usize)> {
        fn walk(p: &Project, parent: Option<Id>, depth: usize, out: &mut Vec<(Id, usize)>) {
            for c in p.children(parent) {
                out.push((c, depth));
                walk(p, Some(c), depth + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(self, None, 0, &mut out);
        out
    }

    /// Names from the top of the tree down to `id`.
    pub fn path(&self, id: Id) -> Vec<&str> {
        let mut out = Vec::new();
        let mut at = Some(id);
        while let Some(i) = at {
            let Some(c) = self.code(i) else { break };
            out.push(c.name.as_str());
            at = c.parent;
            if out.len() > self.codes.len() {
                break;
            }
        }
        out.reverse();
        out
    }

    pub fn is_ancestor(&self, ancestor: Id, of: Id) -> bool {
        let mut at = self.code(of).and_then(|c| c.parent);
        let mut steps = 0;
        while let Some(p) = at {
            if p == ancestor {
                return true;
            }
            steps += 1;
            if steps > self.codes.len() {
                return false;
            }
            at = self.code(p).and_then(|c| c.parent);
        }
        false
    }

    /// Segments of `code` only (not of the codes under it).
    pub fn segments_of(&self, code: Id) -> impl Iterator<Item = &Segment> {
        self.segments.iter().filter(move |s| s.code == code)
    }

    /// Segments of the codes in `codes`, in source then text order.
    pub fn segments_of_all(&self, codes: &[Id]) -> Vec<&Segment> {
        let mut v: Vec<&Segment> = self
            .segments
            .iter()
            .filter(|s| codes.contains(&s.code))
            .collect();
        let order: BTreeMap<Id, usize> = self
            .sources
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id, i))
            .collect();
        v.sort_by_key(|s| (order.get(&s.source).copied(), s.start, s.end, s.id));
        v
    }

    /// Segments of `source` that overlap `r` (or touch an empty `r`).
    pub fn segments_in(&self, source: Id, r: Range<usize>) -> Vec<&Segment> {
        self.segments
            .iter()
            .filter(|s| {
                s.source == source
                    && s.is_text()
                    && if r.is_empty() {
                        s.start <= r.start && r.start < s.end
                    } else {
                        s.start < r.end && r.start < s.end
                    }
            })
            .collect()
    }

    /// The case a segment belongs to (its first character's).
    pub fn case_of(&self, seg: &Segment) -> Option<Id> {
        self.source(seg.source).and_then(|s| s.case_at(seg.start))
    }

    // --- coders --------------------------------------------------------

    pub fn add_coder(&mut self, name: &str) -> Id {
        if let Some(c) = self.coders.iter().find(|c| fold(&c.name) == fold(name)) {
            return c.id;
        }
        let id = self.alloc();
        self.coders.push(Coder {
            id,
            name: name.trim().to_owned(),
        });
        id
    }

    /// Rename the current coder (the name the merge of two coders' work
    /// tells them apart by).
    pub fn rename_coder(&mut self, id: Id, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a coder needs a name");
        }
        if self
            .coders
            .iter()
            .any(|c| c.id != id && fold(&c.name) == fold(name))
        {
            bail!("there is already a coder named {name}");
        }
        match self.coders.iter_mut().find(|c| c.id == id) {
            Some(c) => c.name = name.to_owned(),
            None => bail!("no coder {id}"),
        }
        Ok(())
    }

    // --- sources and cases --------------------------------------------

    pub fn add_source(&mut self, name: &str, kind: SourceKind, text: String) -> Id {
        let id = self.alloc();
        let name = self.unique_source_name(name);
        self.sources.push(Source {
            id,
            name,
            kind,
            fingerprint: fingerprint(&text),
            text: text.into(),
            path: None,
            media: None,
            case: None,
            turns: Vec::new(),
            added: now(),
            marks: Vec::new(),
            pages: Vec::new(),
            sizes: Vec::new(),
        });
        id
    }

    fn unique_source_name(&self, name: &str) -> String {
        let base = name.trim();
        let base = if base.is_empty() { "Transcript" } else { base };
        if self.find_source(base).is_none() {
            return base.to_owned();
        }
        (2..)
            .map(|n| format!("{base} ({n})"))
            .find(|n| self.find_source(n).is_none())
            .unwrap_or_default()
    }

    pub fn rename_source(&mut self, id: Id, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a transcript needs a name");
        }
        if self
            .sources
            .iter()
            .any(|s| s.id != id && fold(&s.name) == fold(name))
        {
            bail!("there is already a transcript named {name}");
        }
        match self.sources.iter_mut().find(|s| s.id == id) {
            Some(s) => s.name = name.to_owned(),
            None => bail!("no transcript {id}"),
        }
        Ok(())
    }

    /// Take a source out with its segments and memos.
    pub fn remove_source(&mut self, id: Id) {
        let gone: Vec<Id> = self
            .segments
            .iter()
            .filter(|s| s.source == id)
            .map(|s| s.id)
            .collect();
        self.segments.retain(|s| s.source != id);
        self.memos.retain(|m| match m.target {
            MemoTarget::Source(s) => s != id,
            MemoTarget::Segment(s) => !gone.contains(&s),
            _ => true,
        });
        self.suggestions.retain(|g| g.source != id);
        self.sources.retain(|s| s.id != id);
        self.prune_refs();
    }

    /// The case named `name`, made if there is none.
    pub fn case_named(&mut self, name: &str) -> Id {
        if let Some(id) = self.find_case(name) {
            return id;
        }
        let id = self.alloc();
        self.cases.push(Case {
            id,
            name: name.trim().to_owned(),
            attrs: BTreeMap::new(),
        });
        id
    }

    pub fn rename_case(&mut self, id: Id, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a case needs a name");
        }
        if self
            .cases
            .iter()
            .any(|c| c.id != id && fold(&c.name) == fold(name))
        {
            bail!("there is already a case named {name}");
        }
        match self.cases.iter_mut().find(|c| c.id == id) {
            Some(c) => c.name = name.to_owned(),
            None => bail!("no case {id}"),
        }
        Ok(())
    }

    pub fn remove_case(&mut self, id: Id) {
        self.cases.retain(|c| c.id != id);
        for s in &mut self.sources {
            if s.case == Some(id) {
                s.case = None;
            }
            for t in &mut s.turns {
                if t.case == Some(id) {
                    t.case = None;
                }
            }
        }
        self.memos.retain(|m| m.target != MemoTarget::Case(id));
        self.prune_refs();
    }

    /// Set (or, with an empty value, clear) a case attribute; a new
    /// attribute name joins the columns.
    pub fn set_attr(&mut self, case: Id, key: &str, value: &str) -> Result<()> {
        let key = key.trim();
        if key.is_empty() {
            bail!("an attribute needs a name");
        }
        let key = match self.attributes.iter().find(|a| fold(a) == fold(key)) {
            Some(k) => k.clone(),
            None => {
                self.attributes.push(key.to_owned());
                key.to_owned()
            }
        };
        let Some(c) = self.cases.iter_mut().find(|c| c.id == case) else {
            bail!("no case {case}");
        };
        if value.trim().is_empty() {
            c.attrs.remove(&key);
        } else {
            c.attrs.insert(key, value.trim().to_owned());
        }
        Ok(())
    }

    pub fn set_source_case(&mut self, source: Id, case: Option<Id>) -> Result<()> {
        match self.sources.iter_mut().find(|s| s.id == source) {
            Some(s) => s.case = case,
            None => bail!("no transcript {source}"),
        }
        Ok(())
    }

    // --- codes ---------------------------------------------------------

    /// Add a code under `parent` (at the end of its children); its colour
    /// is the next one of the [`PALETTE`].
    pub fn add_code(&mut self, name: &str, parent: Option<Id>) -> Result<Id> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a code needs a name");
        }
        if let Some(p) = parent
            && self.code(p).is_none()
        {
            bail!("no code {p}");
        }
        if self
            .codes
            .iter()
            .any(|c| c.parent == parent && fold(&c.name) == fold(name))
        {
            bail!("there is already a code named {name} there");
        }
        let id = self.alloc();
        let color = PALETTE[self.codes.len() % PALETTE.len()].to_owned();
        self.codes.push(Code {
            id,
            name: name.to_owned(),
            parent,
            color,
            description: String::new(),
        });
        Ok(id)
    }

    pub fn rename_code(&mut self, id: Id, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a code needs a name");
        }
        let parent = self
            .code(id)
            .ok_or_else(|| anyhow::anyhow!("no code {id}"))?
            .parent;
        if self
            .codes
            .iter()
            .any(|c| c.id != id && c.parent == parent && fold(&c.name) == fold(name))
        {
            bail!("there is already a code named {name} there");
        }
        self.code_mut(id)?.name = name.to_owned();
        Ok(())
    }

    pub fn set_code_color(&mut self, id: Id, color: &str) -> Result<()> {
        let c = color.trim();
        let ok =
            c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit());
        if !ok {
            bail!("colours are #RRGGBB");
        }
        self.code_mut(id)?.color = c.to_ascii_uppercase();
        Ok(())
    }

    pub fn set_code_description(&mut self, id: Id, text: &str) -> Result<()> {
        self.code_mut(id)?.description = text.trim().to_owned();
        Ok(())
    }

    /// Move `id` under `parent` (`None`: top level), before the sibling
    /// now at `index` among the new parent's children (`None`: last).
    pub fn move_code(&mut self, id: Id, parent: Option<Id>, index: Option<usize>) -> Result<()> {
        let Some(pos) = self.codes.iter().position(|c| c.id == id) else {
            bail!("no code {id}");
        };
        if let Some(p) = parent {
            if p == id || self.is_ancestor(id, p) {
                bail!("a code can't go under itself");
            }
            if self.code(p).is_none() {
                bail!("no code {p}");
            }
        }
        let name = self.codes[pos].name.clone();
        if self
            .codes
            .iter()
            .any(|c| c.id != id && c.parent == parent && fold(&c.name) == fold(&name))
        {
            bail!("there is already a code named {name} there");
        }
        let mut code = self.codes.remove(pos);
        code.parent = parent;
        let siblings: Vec<usize> = self
            .codes
            .iter()
            .enumerate()
            .filter(|(_, c)| c.parent == parent)
            .map(|(i, _)| i)
            .collect();
        let at = match index.and_then(|i| siblings.get(i)) {
            Some(&i) => i,
            None => match siblings.last() {
                Some(&last) => last + 1,
                None => self.codes.len(),
            },
        };
        self.codes.insert(at, code);
        Ok(())
    }

    /// Delete a code, the codes under it, their segments and memos.
    pub fn delete_code(&mut self, id: Id) -> Result<()> {
        if self.code(id).is_none() {
            bail!("no code {id}");
        }
        let tree = self.subtree(id);
        let segs: Vec<Id> = self
            .segments
            .iter()
            .filter(|s| tree.contains(&s.code))
            .map(|s| s.id)
            .collect();
        self.segments.retain(|s| !tree.contains(&s.code));
        self.memos.retain(|m| match m.target {
            MemoTarget::Code(c) => !tree.contains(&c),
            MemoTarget::Segment(s) => !segs.contains(&s),
            _ => true,
        });
        self.codes.retain(|c| !tree.contains(&c.id));
        self.prune_refs();
        Ok(())
    }

    /// Merge `from` into `into`: its segments are recoded (overlapping
    /// ones of one coder joined), the codes under it move under `into`,
    /// its memos follow and its description is added to `into`'s.
    pub fn merge_codes(&mut self, from: Id, into: Id) -> Result<()> {
        if from == into {
            bail!("a code can't merge into itself");
        }
        if self.is_ancestor(from, into) {
            bail!("a code can't merge into one of its own sub-codes");
        }
        let src = self
            .code(from)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no code {from}"))?;
        if self.code(into).is_none() {
            bail!("no code {into}");
        }
        for c in &mut self.codes {
            if c.parent == Some(from) {
                c.parent = Some(into);
            }
        }
        for s in &mut self.segments {
            if s.code == from {
                s.code = into;
            }
        }
        for m in &mut self.memos {
            if m.target == MemoTarget::Code(from) {
                m.target = MemoTarget::Code(into);
            }
        }
        if !src.description.is_empty() {
            let dst = self.code_mut(into)?;
            if dst.description.is_empty() {
                dst.description = src.description;
            } else if !dst.description.contains(&src.description) {
                dst.description = format!("{}\n\n{}", dst.description, src.description);
            }
        }
        self.codes.retain(|c| c.id != from);
        self.retarget(
            crate::links::Item::Code(from),
            crate::links::Item::Code(into),
        );
        self.coalesce_code(into);
        Ok(())
    }

    /// Split `code`: the segments in `segs` go to a new code `name`
    /// placed just after it. Returns the new code.
    pub fn split_code(&mut self, code: Id, segs: &[Id], name: &str) -> Result<Id> {
        let parent = self
            .code(code)
            .ok_or_else(|| anyhow::anyhow!("no code {code}"))?
            .parent;
        if segs.is_empty() {
            bail!("choose the segments that go to the new code");
        }
        if let Some(s) = segs
            .iter()
            .find(|s| self.segment(**s).is_none_or(|x| x.code != code))
        {
            bail!("segment {s} isn't coded with this code");
        }
        let new = self.add_code(name, parent)?;
        // Place it right after the code it came from.
        let idx = self
            .children(parent)
            .iter()
            .position(|&c| c == code)
            .map(|i| i + 1);
        self.move_code(new, parent, idx)?;
        for s in &mut self.segments {
            if segs.contains(&s.id) {
                s.code = new;
            }
        }
        Ok(new)
    }

    // --- coding --------------------------------------------------------

    fn check_range(&self, source: Id, r: &Range<usize>) -> Result<()> {
        let Some(s) = self.source(source) else {
            bail!("no transcript {source}");
        };
        if r.start >= r.end || r.end > s.text.len() {
            bail!("select some text to code");
        }
        if !s.text.is_char_boundary(r.start) || !s.text.is_char_boundary(r.end) {
            bail!("the selection splits a character");
        }
        Ok(())
    }

    /// Code `r` of `source` with `code` as the current coder. Text this
    /// coder already coded with the code is joined into one segment
    /// (overlapping or touching). Returns the segment holding `r`.
    pub fn apply_code(&mut self, source: Id, r: Range<usize>, code: Id) -> Result<Id> {
        let coder = self.coder;
        self.apply_code_as(source, r, code, coder)
    }

    pub fn apply_code_as(
        &mut self,
        source: Id,
        r: Range<usize>,
        code: Id,
        coder: Id,
    ) -> Result<Id> {
        self.check_range(source, &r)?;
        if self.code(code).is_none() {
            bail!("no code {code}");
        }
        let id = self.alloc();
        self.segments.push(Segment {
            id,
            source,
            start: r.start,
            end: r.end,
            code,
            coder,
            created: now(),
            region: None,
        });
        Ok(self.coalesce(source, code, coder, id))
    }

    /// Code an area of a PDF page or a picture with `code` as the current
    /// coder. Returns the new segment.
    pub fn apply_region(&mut self, source: Id, region: Region, code: Id) -> Result<Id> {
        let coder = self.coder;
        self.apply_region_as(source, region, code, coder)
    }

    pub fn apply_region_as(
        &mut self,
        source: Id,
        region: Region,
        code: Id,
        coder: Id,
    ) -> Result<Id> {
        let Some(src) = self.source(source) else {
            bail!("no transcript {source}");
        };
        if !src.has_regions() {
            bail!("only areas of PDFs and pictures can be coded as regions");
        }
        let pages = src.sizes.len().max(1);
        if region.page >= pages {
            bail!("there is no page {} here", region.page + 1);
        }
        let region = region.clamped();
        if region.w < 0.002 || region.h < 0.002 {
            bail!("draw a larger area to code");
        }
        if self.code(code).is_none() {
            bail!("no code {code}");
        }
        // The same area coded twice with one code by one coder is one.
        if let Some(same) = self.segments.iter().find(|s| {
            s.source == source
                && s.code == code
                && s.coder == coder
                && s.region.is_some_and(|r| {
                    r.page == region.page
                        && (r.x - region.x).abs() < 1e-4
                        && (r.y - region.y).abs() < 1e-4
                        && (r.w - region.w).abs() < 1e-4
                        && (r.h - region.h).abs() < 1e-4
                })
        }) {
            return Ok(same.id);
        }
        let id = self.alloc();
        self.segments.push(Segment {
            id,
            source,
            start: 0,
            end: 0,
            code,
            coder,
            created: now(),
            region: Some(region),
        });
        Ok(id)
    }

    /// Join overlapping or touching segments of one source, code and
    /// coder; the oldest id survives and memos on the others move to it.
    /// Returns what `keep` became.
    fn coalesce(&mut self, source: Id, code: Id, coder: Id, keep: Id) -> Id {
        let mut idx: Vec<usize> = (0..self.segments.len())
            .filter(|&i| {
                let s = &self.segments[i];
                s.source == source && s.code == code && s.coder == coder && s.is_text()
            })
            .collect();
        idx.sort_by_key(|&i| (self.segments[i].start, self.segments[i].end));
        let mut groups: Vec<(Range<usize>, Vec<Id>)> = Vec::new();
        for i in idx {
            let s = &self.segments[i];
            match groups.last_mut() {
                Some((r, ids)) if s.start <= r.end => {
                    r.end = r.end.max(s.end);
                    ids.push(s.id);
                }
                _ => groups.push((s.range(), vec![s.id])),
            }
        }
        let mut result = keep;
        for (r, ids) in groups {
            if ids.len() < 2 {
                continue;
            }
            let survivor = *ids.iter().min().unwrap_or(&ids[0]);
            if ids.contains(&keep) {
                result = survivor;
            }
            for m in &mut self.memos {
                if let MemoTarget::Segment(s) = m.target
                    && ids.contains(&s)
                {
                    m.target = MemoTarget::Segment(survivor);
                }
            }
            for &i in &ids {
                if i != survivor {
                    self.retarget(
                        crate::links::Item::Segment(i),
                        crate::links::Item::Segment(survivor),
                    );
                }
            }
            self.segments
                .retain(|s| s.id == survivor || !ids.contains(&s.id));
            if let Some(s) = self.segments.iter_mut().find(|s| s.id == survivor) {
                s.start = r.start;
                s.end = r.end;
            }
        }
        result
    }

    fn coalesce_code(&mut self, code: Id) {
        let keys: std::collections::BTreeSet<(Id, Id)> = self
            .segments
            .iter()
            .filter(|s| s.code == code && s.is_text())
            .map(|s| (s.source, s.coder))
            .collect();
        for (source, coder) in keys {
            self.coalesce(source, code, coder, 0);
        }
    }

    /// Take `code` off `r` of `source` (every coder's coding with it, or
    /// only `coder`'s): segments inside go, segments across an edge are
    /// trimmed, a segment around `r` is split in two.
    pub fn uncode(&mut self, source: Id, r: Range<usize>, code: Id, coder: Option<Id>) -> Changed {
        let mut ch = Changed::default();
        if r.start >= r.end {
            return ch;
        }
        let mut add = Vec::new();
        let mut gone = Vec::new();
        for s in &mut self.segments {
            if s.source != source
                || s.code != code
                || s.region.is_some()
                || coder.is_some_and(|c| c != s.coder)
                || s.end <= r.start
                || r.end <= s.start
            {
                continue;
            }
            if r.start <= s.start && s.end <= r.end {
                gone.push(s.id);
                ch.removed += 1;
            } else if s.start < r.start && r.end < s.end {
                add.push((r.end, s.end, s.clone()));
                s.end = r.start;
                ch.trimmed += 1;
                ch.added += 1;
            } else if s.start < r.start {
                s.end = r.start;
                ch.trimmed += 1;
            } else {
                s.start = r.end;
                ch.trimmed += 1;
            }
        }
        self.segments.retain(|s| !gone.contains(&s.id));
        self.memos.retain(|m| match m.target {
            MemoTarget::Segment(s) => !gone.contains(&s),
            _ => true,
        });
        for (start, end, mut s) in add {
            s.id = self.alloc();
            s.start = start;
            s.end = end;
            self.segments.push(s);
        }
        if !gone.is_empty() {
            self.prune_refs();
        }
        ch
    }

    /// Remove one segment (and its memos).
    pub fn remove_segment(&mut self, id: Id) -> Result<()> {
        if self.segment(id).is_none() {
            bail!("no segment {id}");
        }
        self.segments.retain(|s| s.id != id);
        self.memos.retain(|m| m.target != MemoTarget::Segment(id));
        self.prune_refs();
        Ok(())
    }

    /// Give a segment another code. Returns the segment (it may join one
    /// already coded with `code`).
    pub fn recode(&mut self, id: Id, code: Id) -> Result<Id> {
        if self.code(code).is_none() {
            bail!("no code {code}");
        }
        let Some(s) = self.segments.iter_mut().find(|s| s.id == id) else {
            bail!("no segment {id}");
        };
        s.code = code;
        let (source, coder) = (s.source, s.coder);
        Ok(self.coalesce(source, code, coder, id))
    }

    /// Change a segment's range (dragging its ends).
    pub fn resize_segment(&mut self, id: Id, r: Range<usize>) -> Result<Id> {
        let s = self
            .segment(id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no segment {id}"))?;
        if s.region.is_some() {
            bail!("a region is resized by drawing it again");
        }
        self.check_range(s.source, &r)?;
        if let Some(x) = self.segments.iter_mut().find(|x| x.id == id) {
            x.start = r.start;
            x.end = r.end;
        }
        Ok(self.coalesce(s.source, s.code, s.coder, id))
    }

    // --- memos ---------------------------------------------------------

    pub fn add_memo(&mut self, target: MemoTarget, title: &str, text: &str) -> Id {
        let id = self.alloc();
        let t = now();
        self.memos.push(Memo {
            id,
            title: title.trim().to_owned(),
            text: text.to_owned(),
            target,
            coder: self.coder,
            created: t.clone(),
            modified: t,
        });
        id
    }

    pub fn set_memo(&mut self, id: Id, title: &str, text: &str) -> Result<()> {
        let Some(m) = self.memos.iter_mut().find(|m| m.id == id) else {
            bail!("no memo {id}");
        };
        m.title = title.trim().to_owned();
        m.text = text.to_owned();
        m.modified = now();
        Ok(())
    }

    pub fn remove_memo(&mut self, id: Id) {
        self.memos.retain(|m| m.id != id);
        self.prune_refs();
    }

    /// Memos about `target`, oldest first.
    pub fn memos_on(&self, target: MemoTarget) -> Vec<&Memo> {
        self.memos.iter().filter(|m| m.target == target).collect()
    }
}
