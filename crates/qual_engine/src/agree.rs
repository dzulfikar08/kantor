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
            if let Some(mine) = self.sources.iter().find(|x| x.text == s.text) {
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
                x.path = s.path.clone();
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
                x.source == src && x.code == code && x.coder == coder && x.range() == s.range()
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
            });
            segs.insert(s.id, id);
            out.segments_added += 1;
        }
        // Memos.
        for m in &other.memos {
            let target = match m.target {
                MemoTarget::Project => Some(MemoTarget::Project),
                MemoTarget::Code(c) => codes.get(&c).map(|&c| MemoTarget::Code(c)),
                MemoTarget::Segment(s) => segs.get(&s).map(|&s| MemoTarget::Segment(s)),
                MemoTarget::Source(s) => sources.get(&s).map(|&s| MemoTarget::Source(s)),
                MemoTarget::Case(c) => cases.get(&c).map(|&c| MemoTarget::Case(c)),
            };
            let Some(target) = target else { continue };
            if self
                .memos
                .iter()
                .any(|x| x.target == target && x.text == m.text)
            {
                continue;
            }
            let id = self.alloc();
            let mut memo = m.clone();
            memo.id = id;
            memo.target = target;
            memo.coder = coders.get(&m.coder).copied().unwrap_or(self.coder);
            self.memos.push(memo);
            out.memos_added += 1;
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
        self
    }

    fn add(&mut self, o: &Agreement) {
        self.both += o.both;
        self.first_only += o.first_only;
        self.second_only += o.second_only;
        self.neither += o.neither;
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
            if (s.coder == first || s.coder == second) && shared.contains(&s.source) {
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
            total.add(&ag);
            out.push(ag.finish());
        }
        out.push(total.finish());
        out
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
