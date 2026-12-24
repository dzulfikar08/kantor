//! Two coders: merging a colleague's copy of the project into this one,
//! and how far their coding agrees (percentage agreement and Cohen's
//! kappa per code, counted over characters as NVivo's coding comparison
//! does).

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::model::{Id, MemoTarget, Project, fold};

/// What merging another copy brought in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Merged {
    pub coder: String,
    pub sources_matched: usize,
    pub sources_added: usize,
    pub codes_added: usize,
    pub cases_added: usize,
    pub segments_added: usize,
    pub memos_added: usize,
    pub links_added: usize,
}

impl Project {
    /// Merge `other` (a colleague's copy, or a copy coded separately):
    /// transcripts with the same text are one, codes are matched by
    /// their path in the tree, cases by name; the other copy's segments
    /// and memos come in under its coders. `as_coder` renames the other
    /// copy's current coder (when both copies use the same name).
    pub fn merge_from(&mut self, other: &Project, as_coder: Option<&str>) -> Result<Merged> {
        let mut out = Merged::default();
        // Coders.
        let mut coders: HashMap<Id, Id> = HashMap::new();
        for c in &other.coders {
            let name = match as_coder {
                Some(n) if c.id == other.coder && !n.trim().is_empty() => n.trim().to_owned(),
                _ => c.name.clone(),
            };
            if c.id == other.coder
                && as_coder.is_none()
                && fold(&name) == fold(self.coder_name(self.coder))
                && other.segments.iter().any(|s| s.coder == c.id)
                && self.segments.iter().any(|s| s.coder == self.coder)
            {
                bail!(
                    "both copies were coded as \"{name}\": give the other coder a different name"
                );
            }
            coders.insert(c.id, self.add_coder(&name));
            if c.id == other.coder {
                out.coder = name;
            }
        }
        // Cases.
        let mut cases: HashMap<Id, Id> = HashMap::new();
        for c in &other.cases {
            let existed = self.find_case(&c.name).is_some();
            let id = self.case_named(&c.name);
            if !existed {
                out.cases_added += 1;
            }
            for (k, v) in &c.attrs {
                let has = self
                    .case(id)
                    .is_some_and(|x| x.attrs.keys().any(|key| fold(key) == fold(k)));
                if !has {
                    self.set_attr(id, k, v)?;
                }
            }
            cases.insert(c.id, id);
        }
        // Sources: the same text is the same transcript.
        let mut sources: HashMap<Id, Id> = HashMap::new();
        for s in &other.sources {
            // Pictures have no text: the same file name is the same picture.
            let same = |x: &&crate::model::Source| {
                if s.kind == crate::model::SourceKind::Picture {
                    x.kind == s.kind && fold(&x.name) == fold(&s.name)
                } else {
                    x.kind != crate::model::SourceKind::Picture && x.text == s.text
                }
            };
            if let Some(mine) = self.sources.iter().find(same) {
                sources.insert(s.id, mine.id);
                out.sources_matched += 1;
                continue;
            }
            let id = self.add_source(&s.name, s.kind, s.text.to_string());
            let turns = s
                .turns
                .iter()
                .map(|t| crate::model::Turn {
                    start: t.start,
                    case: t.case.and_then(|c| cases.get(&c).copied()),
                })
                .collect();
            if let Some(x) = self.sources.iter_mut().find(|x| x.id == id) {
                x.marks = s.marks.clone();
                x.pages = s.pages.clone();
                x.sizes = s.sizes.clone();
                x.path = s.path.clone();
                x.media = s.media.clone();
                x.case = s.case.and_then(|c| cases.get(&c).copied());
                x.turns = turns;
            }
            sources.insert(s.id, id);
            out.sources_added += 1;
        }
        // Codes by path, parents first (tree order).
        let mut codes: HashMap<Id, Id> = HashMap::new();
        for (cid, _) in other.tree() {
            let Some(c) = other.code(cid) else { continue };
            let parent = c.parent.and_then(|p| codes.get(&p).copied());
            let found = self
                .codes
                .iter()
                .find(|x| x.parent == parent && fold(&x.name) == fold(&c.name))
                .map(|x| x.id);
            let id = match found {
                Some(id) => {
                    if self.code(id).is_some_and(|x| x.description.is_empty())
                        && !c.description.is_empty()
                    {
                        self.set_code_description(id, &c.description)?;
                    }
                    id
                }
                None => {
                    let id = self.add_code(&c.name, parent)?;
                    let _ = self.set_code_color(id, &c.color);
                    self.set_code_description(id, &c.description)?;
                    out.codes_added += 1;
                    id
                }
            };
            codes.insert(cid, id);
        }
        // Segments, without duplicates.
        let mut segs: HashMap<Id, Id> = HashMap::new();
        for s in &other.segments {
            let (Some(&src), Some(&code), Some(&coder)) = (
                sources.get(&s.source),
                codes.get(&s.code),
                coders.get(&s.coder),
            ) else {
                continue;
            };
            if let Some(same) = self.segments.iter().find(|x| {
                x.source == src
                    && x.code == code
                    && x.coder == coder
                    && x.range() == s.range()
                    && x.region == s.region
            }) {
                segs.insert(s.id, same.id);
                continue;
            }
            let id = self.alloc();
            self.segments.push(crate::model::Segment {
                id,
                source: src,
                start: s.start,
                end: s.end,
                code,
                coder,
                created: s.created.clone(),
                region: s.region,
            });
            segs.insert(s.id, id);
            out.segments_added += 1;
        }
        // Memos.
        let mut memos: HashMap<Id, Id> = HashMap::new();
        for m in &other.memos {
            let target = match m.target {
                MemoTarget::Project => Some(MemoTarget::Project),
                MemoTarget::Code(c) => codes.get(&c).map(|&c| MemoTarget::Code(c)),
                MemoTarget::Segment(s) => segs.get(&s).map(|&s| MemoTarget::Segment(s)),
                MemoTarget::Source(s) => sources.get(&s).map(|&s| MemoTarget::Source(s)),
                MemoTarget::Case(c) => cases.get(&c).map(|&c| MemoTarget::Case(c)),
            };
            let Some(target) = target else { continue };
            if let Some(same) = self
                .memos
                .iter()
                .find(|x| x.target == target && x.text == m.text)
            {
                memos.insert(m.id, same.id);
                continue;
            }
            let id = self.alloc();
            memos.insert(m.id, id);
            let mut memo = m.clone();
            memo.id = id;
            memo.target = target;
            memo.coder = coders.get(&m.coder).copied().unwrap_or(self.coder);
            self.memos.push(memo);
            out.memos_added += 1;
        }
        // Links, sets (by name) and maps (by name, when new).
        let item = |i: crate::links::Item| -> Option<crate::links::Item> {
            use crate::links::Item;
            Some(match i {
                Item::Code(x) => Item::Code(*codes.get(&x)?),
                Item::Segment(x) => Item::Segment(*segs.get(&x)?),
                Item::Case(x) => Item::Case(*cases.get(&x)?),
                Item::Memo(x) => Item::Memo(*memos.get(&x)?),
                Item::Source(x) => Item::Source(*sources.get(&x)?),
            })
        };
        for l in &other.links {
            let (Some(a), Some(b)) = (item(l.from), item(l.to)) else {
                continue;
            };
            let before = self.links.len();
            let Ok(id) = self.add_link(a, b, &l.relation, &l.note) else {
                continue;
            };
            if self.links.len() > before
                && let Some(x) = self.links.iter_mut().find(|x| x.id == id)
            {
                x.direction = l.direction;
                x.coder = coders.get(&l.coder).copied().unwrap_or(self.coder);
                x.created = l.created.clone();
                out.links_added += 1;
            }
        }
        for set in &other.sets {
            let id = self.set_named(&set.name)?;
            let members: Vec<_> = set.members.iter().filter_map(|&m| item(m)).collect();
            self.add_to_set(id, &members)?;
        }
        for map in &other.maps {
            if self.find_map(&map.name).is_some() {
                continue;
            }
            let id = self.add_map(&map.name)?;
            for n in &map.nodes {
                if let Some(i) = item(n.item) {
                    self.map_add(id, i, Some([n.x, n.y]))?;
                }
            }
        }
        Ok(out)
    }
}

/// Agreement of two coders on one code (or all codes together).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Agreement {
    pub code: Option<Id>,
    pub name: String,
    /// Characters coded by both, by the first only, by the second only,
    /// by neither.
    pub both: u64,
    pub first_only: u64,
    pub second_only: u64,
    pub neither: u64,
    /// Share of characters on which they agree (0–1).
    pub agreement: f64,
    /// Cohen's kappa; `None` when neither coded anything (no variance).
    pub kappa: Option<f64>,
    /// Krippendorff's alpha (nominal, over the same characters); `None`
    /// as kappa.
    pub alpha: Option<f64>,
    /// Segments of either coder (text and regions) and how many of them
    /// the other coder coded alike: the same code over at least
    /// [`SEGMENT_OVERLAP`] of the two segments' union.
    pub segments: usize,
    pub segments_agreed: usize,
}

/// How much two coders' segments must overlap (shared ÷ union) to agree
/// at the segment level (MAXQDA's default).
pub const SEGMENT_OVERLAP: f64 = 0.9;

impl Agreement {
    /// Share of segments the other coder coded alike (0–1).
    pub fn segment_agreement(&self) -> Option<f64> {
        (self.segments > 0).then_some(self.segments_agreed as f64 / self.segments as f64)
    }
}

impl Agreement {
    fn finish(mut self) -> Self {
        let n = (self.both + self.first_only + self.second_only + self.neither) as f64;
        if n == 0.0 {
            return self;
        }
        let po = (self.both + self.neither) as f64 / n;
        let a1 = (self.both + self.first_only) as f64 / n;
        let b1 = (self.both + self.second_only) as f64 / n;
        let pe = a1 * b1 + (1.0 - a1) * (1.0 - b1);
        self.agreement = po;
        self.kappa = if (1.0 - pe).abs() < 1e-12 {
            (po >= 1.0 - 1e-12 && self.both > 0).then_some(1.0)
        } else {
            Some((po - pe) / (1.0 - pe))
        };
        // Krippendorff's alpha for two coders, binary values, no missing
        // data: the coincidence matrix has o11 = 2·both, o00 = 2·neither,
        // o01 = o10 = disagreements; α = 1 − (n − 1)·o01 / (n0·n1).
        let d = (self.first_only + self.second_only) as f64;
        let n1 = 2.0 * self.both as f64 + d;
        let n0 = 2.0 * self.neither as f64 + d;
        let pairs = 2.0 * n;
        self.alpha = if n0 * n1 == 0.0 {
            (d == 0.0 && self.both > 0).then_some(1.0)
        } else {
            Some(1.0 - (pairs - 1.0) * d / (n0 * n1))
        };
        self
    }

    fn add(&mut self, o: &Agreement) {
        self.both += o.both;
        self.first_only += o.first_only;
        self.second_only += o.second_only;
        self.neither += o.neither;
        self.segments += o.segments;
        self.segments_agreed += o.segments_agreed;
    }
}

/// Union of ranges, sorted.
fn union(mut v: Vec<Range<usize>>) -> Vec<Range<usize>> {
    v.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in v {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// Characters of `text` in `a ∩ b` (both unions).
fn overlap_chars(text: &str, a: &[Range<usize>], b: &[Range<usize>]) -> u64 {
    let (mut i, mut j, mut n) = (0, 0, 0u64);
    while i < a.len() && j < b.len() {
        let s = a[i].start.max(b[j].start);
        let e = a[i].end.min(b[j].end);
        if s < e {
            n += text[s..e].chars().count() as u64;
        }
        if a[i].end < b[j].end {
            i += 1;
        } else {
            j += 1;
        }
    }
    n
}

fn chars(text: &str, v: &[Range<usize>]) -> u64 {
    v.iter()
        .map(|r| text[r.clone()].chars().count() as u64)
        .sum()
}

impl Project {
    /// Agreement of `first` and `second` per code (every code either
    /// used, in tree order) and over all codes (last, `code` `None`).
    /// Only transcripts both coded are compared.
    pub fn agreement(&self, first: Id, second: Id) -> Vec<Agreement> {
        let coded = |coder: Id| -> Vec<Id> {
            let mut v: Vec<Id> = self
                .segments
                .iter()
                .filter(|s| s.coder == coder)
                .map(|s| s.source)
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let (fa, fb) = (coded(first), coded(second));
        let shared: Vec<Id> = fa.into_iter().filter(|s| fb.contains(s)).collect();
        let mut used: Vec<Id> = self
            .segments
            .iter()
            .filter(|s| (s.coder == first || s.coder == second) && shared.contains(&s.source))
            .map(|s| s.code)
            .collect();
        used.sort_unstable();
        used.dedup();
        let mut ranges: BTreeMap<(Id, Id, Id), Vec<Range<usize>>> = BTreeMap::new();
        for s in &self.segments {
            if s.is_text() && (s.coder == first || s.coder == second) && shared.contains(&s.source)
            {
                ranges
                    .entry((s.code, s.source, s.coder))
                    .or_default()
                    .push(s.range());
            }
        }
        let mut out = Vec::new();
        let mut total = Agreement::default();
        for (code, _) in self.tree() {
            if !used.contains(&code) {
                continue;
            }
            let mut ag = Agreement {
                code: Some(code),
                name: self.code(code).map(|c| c.name.clone()).unwrap_or_default(),
                ..Agreement::default()
            };
            for &src in &shared {
                let Some(text) = self.source(src).map(|s| s.text.clone()) else {
                    continue;
                };
                let a = union(ranges.get(&(code, src, first)).cloned().unwrap_or_default());
                let b = union(
                    ranges
                        .get(&(code, src, second))
                        .cloned()
                        .unwrap_or_default(),
                );
                let both = overlap_chars(&text, &a, &b);
                let (ca, cb) = (chars(&text, &a), chars(&text, &b));
                let all = text.chars().count() as u64;
                ag.both += both;
                ag.first_only += ca - both;
                ag.second_only += cb - both;
                ag.neither += all - (ca + cb - both);
            }
            let (n, agreed) = self.segment_units(code, first, second, &shared);
            ag.segments = n;
            ag.segments_agreed = agreed;
            total.add(&ag);
            out.push(ag.finish());
        }
        out.push(total.finish());
        out
    }
}

impl Project {
    /// Segment-level agreement on `code`: every segment of either coder in
    /// the `shared` sources, and how many of them the other coder has a
    /// segment of the same code over (text: shared characters ÷ union;
    /// regions: shared area ÷ union) at least [`SEGMENT_OVERLAP`].
    fn segment_units(&self, code: Id, first: Id, second: Id, shared: &[Id]) -> (usize, usize) {
        let of = |coder: Id| -> Vec<&crate::model::Segment> {
            self.segments
                .iter()
                .filter(|s| s.code == code && s.coder == coder && shared.contains(&s.source))
                .collect()
        };
        let (a, b) = (of(first), of(second));
        let alike = |x: &crate::model::Segment, y: &crate::model::Segment| -> bool {
            if x.source != y.source {
                return false;
            }
            match (x.region, y.region) {
                (Some(r), Some(q)) => {
                    if r.page != q.page {
                        return false;
                    }
                    let w = (r.x + r.w).min(q.x + q.w) - r.x.max(q.x);
                    let h = (r.y + r.h).min(q.y + q.h) - r.y.max(q.y);
                    let inter = f64::from(w.max(0.0) * h.max(0.0));
                    let union = f64::from(r.w * r.h + q.w * q.h) - inter;
                    union > 0.0 && inter / union >= SEGMENT_OVERLAP
                }
                (None, None) => {
                    let inter = x.end.min(y.end).saturating_sub(x.start.max(y.start));
                    let union = x.end.max(y.end) - x.start.min(y.start);
                    union > 0 && inter as f64 / union as f64 >= SEGMENT_OVERLAP
                }
                _ => false,
            }
        };
        let agreed = a.iter().filter(|x| b.iter().any(|y| alike(x, y))).count()
            + b.iter().filter(|y| a.iter().any(|x| alike(y, x))).count();
        (a.len() + b.len(), agreed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceKind;

    #[test]
    fn kappa_matches_a_worked_example() {
        // 100 characters: both 20, first only 10, second only 5, neither 65.
        let ag = Agreement {
            both: 20,
            first_only: 10,
            second_only: 5,
            neither: 65,
            ..Agreement::default()
        }
        .finish();
        // po = .85, pe = .3*.25 + .7*.75 = .6, kappa = .25/.4 = .625
        assert!((ag.agreement - 0.85).abs() < 1e-12);
        assert!((ag.kappa.unwrap() - 0.625).abs() < 1e-12);
        // n = 200 values, 15 disagreements, n1 = 55, n0 = 145:
        // alpha = 1 − 199·15 / (145·55).
        assert!((ag.alpha.unwrap() - (1.0 - 199.0 * 15.0 / (145.0 * 55.0))).abs() < 1e-12);
        // Perfect agreement.
        let all = Agreement {
            both: 5,
            neither: 5,
            ..Agreement::default()
        }
        .finish();
        assert_eq!((all.kappa, all.alpha), (Some(1.0), Some(1.0)));
    }

    #[test]
    fn krippendorff_alpha_matches_the_textbook_example() {
        // Krippendorff (2011), "Computing Krippendorff's alpha-reliability",
        // binary data, two observers, ten units: A = 0 1 0 0 0 0 0 0 1 0,
        // B = 1 1 1 0 0 1 0 0 0 0, alpha = 0.095.
        let ag = Agreement {
            both: 1,
            first_only: 1,
            second_only: 3,
            neither: 5,
            ..Agreement::default()
        }
        .finish();
        assert!((ag.alpha.unwrap() - 0.095).abs() < 0.001, "{:?}", ag.alpha);
    }

    #[test]
    fn two_copies_merge_and_compare() {
        let text = "a".repeat(100);
        let mut mine = Project::new("p", "Ani");
        let s = mine.add_source("T1", SourceKind::Text, text.clone());
        let c = mine.add_code("Kode", None).unwrap();
        mine.apply_code(s, 0..30, c).unwrap();
        let mut theirs = Project::new("p", "Budi");
        let s2 = theirs.add_source("T1 copy", SourceKind::Text, text);
        let c2 = theirs.add_code("kode", None).unwrap();
        theirs.apply_code(s2, 10..35, c2).unwrap();
        let m = mine.merge_from(&theirs, None).unwrap();
        assert_eq!(m.sources_matched, 1);
        assert_eq!(m.codes_added, 0);
        assert_eq!(m.segments_added, 1);
        let budi = mine.coders.iter().find(|x| x.name == "Budi").unwrap().id;
        let ag = mine.agreement(mine.coder, budi);
        assert_eq!(ag.len(), 2);
        assert_eq!(
            (
                ag[0].both,
                ag[0].first_only,
                ag[0].second_only,
                ag[0].neither
            ),
            (20, 10, 5, 65)
        );
        // Segment level: 0..30 and 10..35 share 20 of 35 characters.
        assert_eq!((ag[0].segments, ag[0].segments_agreed), (2, 0));
        // Merging again adds nothing.
        let again = mine.merge_from(&theirs, None).unwrap();
        assert_eq!(again.segments_added, 0);
        // Same coder name on both sides is refused.
        let mut twin = Project::new("p", "Ani");
        let t = twin.add_source("T1", SourceKind::Text, "a".repeat(100));
        let k = twin.add_code("Kode", None).unwrap();
        twin.apply_code(t, 50..60, k).unwrap();
        assert!(mine.merge_from(&twin, None).is_err());
        assert!(mine.merge_from(&twin, Some("Ani (2)")).is_ok());
    }
}
