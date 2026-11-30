//! Retrieval and the tables of a Bab 4: every segment of a code with its
//! source, participant and line; code × case and code × transcript
//! counts; co-occurrence of codes; word frequencies.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::model::{Id, Project, Segment};
use crate::stopwords;

/// A segment as a quote: where it is and who said it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Quote {
    pub segment: Id,
    pub code: Id,
    pub code_name: String,
    pub source: Id,
    pub source_name: String,
    pub case: Option<Id>,
    pub case_name: Option<String>,
    /// 1-based lines (paragraphs) the segment starts and ends on.
    pub line: usize,
    pub line_end: usize,
    pub coder: String,
    pub text: String,
    /// The 1-based PDF page the segment starts on (or its region is on).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<usize>,
    /// A coded area of a PDF page or a picture (`text` is empty).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<crate::model::Region>,
    /// Seconds into the recording (the transcript's last timestamp
    /// before the segment).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<u32>,
}

impl Project {
    pub fn quote(&self, s: &Segment) -> Quote {
        let src = self.source(s.source);
        let case = src.and_then(|x| x.case_at(s.start));
        Quote {
            segment: s.id,
            code: s.code,
            code_name: self
                .code(s.code)
                .map(|c| c.name.clone())
                .unwrap_or_default(),
            source: s.source,
            source_name: src.map(|x| x.name.clone()).unwrap_or_default(),
            case,
            case_name: case.and_then(|c| self.case(c)).map(|c| c.name.clone()),
            line: src.map_or(0, |x| x.line_of(s.start)),
            line_end: src.map_or(0, |x| x.line_of(s.end.saturating_sub(1).max(s.start))),
            coder: self.coder_name(s.coder).to_owned(),
            text: src
                .map(|x| x.slice(s.range()).trim().to_owned())
                .unwrap_or_default(),
            page: match (s.region, src) {
                (Some(r), Some(x)) if x.kind == crate::model::SourceKind::Pdf => Some(r.page + 1),
                (Some(_), _) => None,
                (None, x) => x.and_then(|x| x.page_of(s.start)),
            },
            region: s.region,
            time: match (s.region, src) {
                (None, Some(x)) => x.time_at(s.start),
                _ => None,
            },
        }
    }

    /// Every segment of `code` (and the codes under it when `with_sub`),
    /// in transcript and text order.
    pub fn retrieve(&self, code: Id, with_sub: bool) -> Vec<Quote> {
        let codes = if with_sub {
            self.subtree(code)
        } else {
            vec![code]
        };
        self.segments_of_all(&codes)
            .into_iter()
            .map(|s| self.quote(s))
            .collect()
    }

    /// Segments of a code's subtree.
    fn subtree_segments(&self, code: Id) -> Vec<&Segment> {
        self.segments_of_all(&self.subtree(code))
    }
}

/// A table of counts with row and column labels.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Matrix {
    pub rows: Vec<String>,
    pub row_ids: Vec<Id>,
    /// Depth of each row's code in the tree (for indenting).
    pub depth: Vec<usize>,
    pub cols: Vec<String>,
    pub col_ids: Vec<Id>,
    pub cells: Vec<Vec<usize>>,
}

impl Matrix {
    pub fn row_total(&self, r: usize) -> usize {
        self.cells.get(r).map_or(0, |row| row.iter().sum())
    }

    pub fn col_total(&self, c: usize) -> usize {
        self.cells
            .iter()
            .map(|row| row.get(c).copied().unwrap_or(0))
            .sum()
    }
}

/// What the columns of a code matrix are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum By {
    Case,
    Source,
}

/// The rows of a code matrix: every code in tree order, or the codes
/// asked for.
fn rows(p: &Project, codes: Option<&[Id]>) -> Vec<(Id, usize)> {
    p.tree()
        .into_iter()
        .filter(|(c, _)| codes.is_none_or(|v| v.contains(c)))
        .collect()
}

impl Project {
    /// Segments per code (with the codes under it) and case or
    /// transcript. A segment counts once in a cell.
    pub fn code_matrix(&self, by: By, codes: Option<&[Id]>) -> Matrix {
        let rows = rows(self, codes);
        let (cols, col_ids): (Vec<String>, Vec<Id>) = match by {
            By::Case => self.cases.iter().map(|c| (c.name.clone(), c.id)).unzip(),
            By::Source => self.sources.iter().map(|s| (s.name.clone(), s.id)).unzip(),
        };
        let index: HashMap<Id, usize> = col_ids.iter().enumerate().map(|(i, &c)| (c, i)).collect();
        let mut m = Matrix {
            cols,
            col_ids,
            ..Matrix::default()
        };
        for (code, depth) in rows {
            let mut row = vec![0; m.cols.len()];
            for s in self.subtree_segments(code) {
                let key = match by {
                    By::Case => self.case_of(s),
                    By::Source => Some(s.source),
                };
                if let Some(i) = key.and_then(|k| index.get(&k)) {
                    row[*i] += 1;
                }
            }
            m.rows
                .push(self.code(code).map(|c| c.name.clone()).unwrap_or_default());
            m.row_ids.push(code);
            m.depth.push(depth);
            m.cells.push(row);
        }
        m
    }

    /// How often two codes are applied to overlapping text: for codes A
    /// and B, the pairs of an A segment and a B segment that share
    /// characters in one transcript. The diagonal is each code's number
    /// of segments. Codes' own segments only (not the codes under them).
    pub fn cooccurrence(&self, codes: Option<&[Id]>) -> Matrix {
        // Without a list: the codes that have segments of their own (themes
        // that only group codes would be empty rows).
        let mut rows = rows(self, codes);
        if codes.is_none() {
            rows.retain(|(c, _)| self.segments.iter().any(|s| s.code == *c));
        }
        let ids: Vec<Id> = rows.iter().map(|r| r.0).collect();
        let index: HashMap<Id, usize> = ids.iter().enumerate().map(|(i, &c)| (c, i)).collect();
        let n = ids.len();
        let mut cells = vec![vec![0usize; n]; n];
        let mut by_source: BTreeMap<Id, Vec<&Segment>> = BTreeMap::new();
        let mut regions: BTreeMap<Id, Vec<&Segment>> = BTreeMap::new();
        for s in &self.segments {
            if index.contains_key(&s.code) {
                if s.is_text() {
                    by_source.entry(s.source).or_default().push(s);
                } else {
                    regions.entry(s.source).or_default().push(s);
                }
            }
        }
        // Regions: two codes on areas of one page that overlap.
        for segs in regions.values() {
            for (i, a) in segs.iter().enumerate() {
                let ia = index[&a.code];
                cells[ia][ia] += 1;
                for b in &segs[i + 1..] {
                    if b.code == a.code {
                        continue;
                    }
                    if let (Some(ra), Some(rb)) = (a.region, b.region)
                        && ra.overlaps(&rb)
                    {
                        let ib = index[&b.code];
                        cells[ia][ib] += 1;
                        cells[ib][ia] += 1;
                    }
                }
            }
        }
        for segs in by_source.values_mut() {
            segs.sort_by_key(|s| (s.start, s.end));
            for (i, a) in segs.iter().enumerate() {
                let ia = index[&a.code];
                cells[ia][ia] += 1;
                for b in &segs[i + 1..] {
                    if b.start >= a.end {
                        break;
                    }
                    if b.code == a.code {
                        continue;
                    }
                    let ib = index[&b.code];
                    cells[ia][ib] += 1;
                    cells[ib][ia] += 1;
                }
            }
        }
        let names: Vec<String> = ids
            .iter()
            .map(|&c| self.code(c).map(|c| c.name.clone()).unwrap_or_default())
            .collect();
        Matrix {
            rows: names.clone(),
            row_ids: ids.clone(),
            depth: rows.iter().map(|r| r.1).collect(),
            cols: names,
            col_ids: ids,
            cells,
        }
    }

    /// The most frequent words of a code's segments (with the codes
    /// under it), or of every transcript with `code` `None`; Indonesian
    /// and English stop words and interview fillers left out.
    pub fn word_frequencies(&self, code: Option<Id>, limit: usize) -> Vec<(String, usize)> {
        self.word_frequencies_where(code, limit, &crate::filter::Filter::default())
    }

    /// [`Self::word_frequencies`] of what `f` keeps: the chosen coders'
    /// segments of the cases meeting its conditions, or (without a code)
    /// the text those cases said.
    pub fn word_frequencies_where(
        &self,
        code: Option<Id>,
        limit: usize,
        f: &crate::filter::Filter,
    ) -> Vec<(String, usize)> {
        let filtered;
        let this = if f.is_empty() {
            self
        } else {
            filtered = self.filtered(f);
            &filtered
        };
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut add = |text: &str| {
            for w in words(text) {
                if !stopwords::is_stop(&w) {
                    *counts.entry(w).or_default() += 1;
                }
            }
        };
        match code {
            Some(c) => {
                // Overlapping segments of one subtree count their words once.
                let mut spans: BTreeMap<Id, Vec<(usize, usize)>> = BTreeMap::new();
                for s in this.subtree_segments(c) {
                    spans.entry(s.source).or_default().push((s.start, s.end));
                }
                for (src, mut v) in spans {
                    let Some(source) = this.source(src) else {
                        continue;
                    };
                    v.sort_unstable();
                    let mut merged: Vec<(usize, usize)> = Vec::new();
                    for (a, b) in v {
                        match merged.last_mut() {
                            Some(last) if a <= last.1 => last.1 = last.1.max(b),
                            _ => merged.push((a, b)),
                        }
                    }
                    for (a, b) in merged {
                        add(source.slice(a..b));
                    }
                }
            }
            None => {
                for s in &self.sources {
                    for r in self.passing_text(s.id, f) {
                        add(&s.text[r]);
                    }
                }
            }
        }
        let mut v: Vec<(String, usize)> = counts.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        v.truncate(limit);
        v
    }

    /// Per code: segments, transcripts and cases with it (its subtree).
    pub fn code_counts(&self, code: Id) -> CodeCounts {
        let segs = self.subtree_segments(code);
        let mut sources: Vec<Id> = segs.iter().map(|s| s.source).collect();
        sources.sort_unstable();
        sources.dedup();
        let mut cases: Vec<Id> = segs.iter().filter_map(|s| self.case_of(s)).collect();
        cases.sort_unstable();
        cases.dedup();
        CodeCounts {
            segments: segs.len(),
            own: self.segments_of(code).count(),
            sources: sources.len(),
            cases: cases.len(),
        }
    }

    /// Share of a transcript's characters coded with anything.
    pub fn coverage(&self, source: Id) -> f64 {
        let Some(src) = self.source(source) else {
            return 0.0;
        };
        let mut v: Vec<(usize, usize)> = self
            .segments
            .iter()
            .filter(|s| s.source == source)
            .map(|s| (s.start, s.end))
            .collect();
        v.sort_unstable();
        let mut covered = 0;
        let mut at = 0;
        for (a, b) in v {
            let a = a.max(at);
            if b > a {
                covered += src.text[a..b].chars().count();
                at = b;
            }
        }
        let total = src.text.chars().count();
        if total == 0 {
            0.0
        } else {
            covered as f64 / total as f64
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CodeCounts {
    /// Segments of the code and the codes under it.
    pub segments: usize,
    /// Segments of the code itself.
    pub own: usize,
    pub sources: usize,
    pub cases: usize,
}

/// Lower-case words of a text: letters and digits, with inner hyphens and
/// apostrophes (`kupu-kupu`, `don't`); numbers alone are left out.
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        let w = cur.trim_matches(|c| c == '-' || c == '\'').to_lowercase();
        if w.chars().count() >= 2 && w.chars().any(char::is_alphabetic) {
            out.push(w);
        }
        cur.clear();
    };
    for (i, &c) in chars.iter().enumerate() {
        let inner = (c == '-' || c == '\'' || c == '’')
            && i > 0
            && chars[i - 1].is_alphanumeric()
            && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric());
        if c.is_alphanumeric() {
            cur.push(c);
        } else if inner {
            cur.push(if c == '’' { '\'' } else { c });
        } else if !cur.is_empty() {
            flush(&mut cur, &mut out);
        }
    }
    if !cur.is_empty() {
        flush(&mut cur, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceKind;

    fn project() -> (Project, Id, Id, Id, Id) {
        let mut p = Project::new("t", "A");
        let s1 = p.add_source(
            "Informan 1",
            SourceKind::Text,
            "Saya merasa beban kerja sangat berat.\nAtasan jarang memberi dukungan.".into(),
        );
        let s2 = p.add_source(
            "Informan 2",
            SourceKind::Text,
            "Beban kerja berat, tapi rekan kerja membantu.".into(),
        );
        let c1 = p.case_named("Informan 1");
        let c2 = p.case_named("Informan 2");
        p.set_source_case(s1, Some(c1)).unwrap();
        p.set_source_case(s2, Some(c2)).unwrap();
        let theme = p.add_code("Tekanan kerja", None).unwrap();
        let beban = p.add_code("Beban kerja", Some(theme)).unwrap();
        let dukungan = p.add_code("Dukungan", None).unwrap();
        p.apply_code(s1, 12..37, beban).unwrap();
        p.apply_code(s1, 38..69, dukungan).unwrap();
        p.apply_code(s2, 0..17, beban).unwrap();
        p.apply_code(s2, 0..45, dukungan).unwrap();
        (p, theme, beban, dukungan, s1)
    }

    #[test]
    fn matrices_count_subtrees_and_overlaps() {
        let (p, theme, beban, dukungan, _) = project();
        let m = p.code_matrix(By::Case, None);
        assert_eq!(m.rows, ["Tekanan kerja", "Beban kerja", "Dukungan"]);
        assert_eq!(m.depth, [0, 1, 0]);
        assert_eq!(m.cells, [[1, 1], [1, 1], [1, 1]]);
        let co = p.cooccurrence(Some(&[beban, dukungan]));
        assert_eq!(co.cells, [[2, 1], [1, 2]]);
        assert_eq!(p.code_counts(theme).segments, 2);
        assert_eq!(p.code_counts(theme).own, 0);
        let q = p.retrieve(beban, false);
        assert_eq!(q[0].text, "beban kerja sangat berat.");
        assert_eq!(q[0].case_name.as_deref(), Some("Informan 1"));
        assert_eq!(q[0].line, 1);
        let q = p.retrieve(dukungan, false);
        assert_eq!(q[0].line, 2);
    }

    #[test]
    fn word_frequencies_skip_stop_words() {
        let (p, theme, ..) = project();
        let w = p.word_frequencies(Some(theme), 10);
        assert_eq!(w[0], ("beban".to_owned(), 2));
        assert!(w.iter().all(|(x, _)| x != "sangat" && x != "tapi"));
        assert_eq!(words("Kupu-kupu, don’t 2026 a"), ["kupu-kupu", "don't"]);
    }

    #[test]
    fn coverage_counts_overlaps_once() {
        let (p, _, _, _, s1) = project();
        let c = p.coverage(s1);
        assert!(c > 0.8 && c <= 1.0, "{c}");
    }
}
