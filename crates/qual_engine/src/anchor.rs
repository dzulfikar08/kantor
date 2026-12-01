//! Keeping coded segments on their words when a transcript's text changes
//! (the student corrected a typo or added a paragraph in Word and the
//! project reads the file again).
//!
//! The old and new texts are compared line by line (common lines at both
//! ends, then the longest common subsequence of the lines between, when
//! that is small enough); each changed block is then compared character
//! by character from both of its ends. A position in an unchanged line
//! moves with it; a position in a changed block keeps its place in the
//! block's unchanged start or end, else moves to the edge of the new
//! text (a segment's start to the start, its end to the end). A segment
//! whose text is gone entirely is dropped.

use std::ops::Range;

use crate::model::{Id, MemoTarget, Project, fingerprint, line_ranges};

/// Line pairs above which the middle is one changed block (no LCS).
const LCS_LIMIT: usize = 4_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Chunk {
    old: Range<usize>,
    new: Range<usize>,
    /// For changed chunks: the common start and end (bytes).
    prefix: usize,
    suffix: usize,
    same: bool,
}

/// Maps byte offsets of an old text to the new one.
#[derive(Clone, Debug)]
pub struct OffsetMap {
    chunks: Vec<Chunk>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bias {
    /// A segment's start: inside replaced text, go to the replacement's
    /// start.
    Start,
    /// A segment's end: go to the replacement's end.
    End,
}

fn common_prefix(a: &str, b: &str) -> usize {
    let mut n = 0;
    for ((i, x), y) in a.char_indices().zip(b.chars()) {
        if x != y {
            return i;
        }
        n = i + x.len_utf8();
    }
    n
}

fn common_suffix(a: &str, b: &str) -> usize {
    let mut n = 0;
    for (x, y) in a.chars().rev().zip(b.chars().rev()) {
        if x != y {
            break;
        }
        n += x.len_utf8();
    }
    n
}

impl OffsetMap {
    pub fn new(old: &str, new: &str) -> Self {
        let mut chunks = Vec::new();
        let (a, b) = (line_spans(old), line_spans(new));
        align(
            old,
            new,
            &a,
            &b,
            0..old.len(),
            0..new.len(),
            true,
            &mut chunks,
        );
        Self { chunks }
    }

    /// Where byte `at` of the old text is in the new one.
    pub fn map(&self, at: usize, bias: Bias) -> usize {
        // A start at a chunk's end belongs to the next chunk, an end to
        // this one: text inserted exactly there stays out of a segment.
        let i = match bias {
            Bias::Start => self.chunks.partition_point(|c| c.old.end <= at),
            Bias::End => self.chunks.partition_point(|c| c.old.end < at),
        };
        let Some(c) = self.chunks.get(i).or(self.chunks.last()) else {
            return at;
        };
        if at >= c.old.end {
            return c.new.end;
        }
        let off = at.saturating_sub(c.old.start);
        if c.same {
            return c.new.start + off;
        }
        let old_len = c.old.len();
        if off <= c.prefix {
            return c.new.start + off.min(c.new.len());
        }
        if old_len - off <= c.suffix {
            return c.new.end - (old_len - off);
        }
        match bias {
            Bias::Start => c.new.start + c.prefix,
            Bias::End => c.new.end - c.suffix,
        }
    }

    /// Whether the old text was kept as it is.
    pub fn unchanged(&self) -> bool {
        self.chunks.iter().all(|c| c.same)
    }
}

/// Lines with their `\n`, covering the text exactly (none for "").
fn line_spans(t: &str) -> Vec<Range<usize>> {
    let mut v = line_ranges(t);
    let last = v.len() - 1;
    for (i, r) in v.iter_mut().enumerate() {
        if i < last {
            r.end += 1;
        }
    }
    v.retain(|r| !r.is_empty());
    v
}

/// Words, runs of spaces and single other characters of `t[r]`.
fn token_spans(t: &str, r: Range<usize>) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut prev: Option<u8> = None;
    for (i, ch) in t[r.clone()].char_indices() {
        let class = if ch.is_alphanumeric() {
            1
        } else if ch.is_whitespace() && ch != '\n' {
            2
        } else {
            3
        };
        let at = r.start + i;
        match out.last_mut() {
            Some(last) if prev == Some(class) && class != 3 => last.end = at + ch.len_utf8(),
            _ => out.push(at..at + ch.len_utf8()),
        }
        prev = Some(class);
    }
    out
}

/// Turn the spans `a` (covering `or` of `old`) and `b` (covering `nr` of
/// `new`) into chunks: equal spans are kept, the gaps between them are
/// compared again by words (`by_lines`) or by their ends.
#[allow(clippy::too_many_arguments)]
fn align(
    old: &str,
    new: &str,
    a: &[Range<usize>],
    b: &[Range<usize>],
    or: Range<usize>,
    nr: Range<usize>,
    by_lines: bool,
    chunks: &mut Vec<Chunk>,
) {
    let ta: Vec<&str> = a.iter().map(|r| &old[r.clone()]).collect();
    let tb: Vec<&str> = b.iter().map(|r| &new[r.clone()]).collect();
    let span = |v: &[Range<usize>], from: usize, to: usize, end: usize| -> Range<usize> {
        if from >= to {
            let at = v.get(from).map_or(end, |r| r.start);
            at..at
        } else {
            v[from].start..v[to - 1].end
        }
    };
    let (mut i, mut j) = (0usize, 0usize);
    for (pi, pj) in matching(&ta, &tb)
        .into_iter()
        .chain(std::iter::once((a.len(), b.len())))
    {
        if pi > i || pj > j {
            let o = span(a, i, pi, or.end);
            let n = span(b, j, pj, nr.end);
            if by_lines && !o.is_empty() && !n.is_empty() {
                let (wa, wb) = (token_spans(old, o.clone()), token_spans(new, n.clone()));
                align(old, new, &wa, &wb, o, n, false, chunks);
            } else if !o.is_empty() || !n.is_empty() {
                let (os, ns) = (&old[o.clone()], &new[n.clone()]);
                let prefix = common_prefix(os, ns);
                let suffix = common_suffix(&os[prefix..], &ns[prefix..]);
                chunks.push(Chunk {
                    old: o,
                    new: n,
                    prefix,
                    suffix,
                    same: false,
                });
            }
        }
        if pi < a.len() && pj < b.len() {
            chunks.push(Chunk {
                old: a[pi].clone(),
                new: b[pj].clone(),
                prefix: 0,
                suffix: 0,
                same: true,
            });
        }
        i = pi + 1;
        j = pj + 1;
    }
}

/// Index pairs of equal items: common ends, then a longest common
/// subsequence of the middle (when it is small enough).
fn matching(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf]
    {
        suf += 1;
    }
    let mut out: Vec<(usize, usize)> = (0..pre).map(|i| (i, i)).collect();
    let (ma, mb) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    if !ma.is_empty() && !mb.is_empty() && ma.len() * mb.len() <= LCS_LIMIT {
        let (n, m) = (ma.len(), mb.len());
        let mut t = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i * (m + 1) + j] = if ma[i] == mb[j] {
                    t[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    t[(i + 1) * (m + 1) + j].max(t[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if ma[i] == mb[j] {
                out.push((pre + i, pre + j));
                i += 1;
                j += 1;
            } else if t[(i + 1) * (m + 1) + j] >= t[i * (m + 1) + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    out.extend((0..suf).map(|k| (a.len() - suf + k, b.len() - suf + k)));
    out
}

/// What reading a transcript again did to its segments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reanchored {
    /// Segments whose text is the same.
    pub kept: usize,
    /// Segments whose text changed (a typo fixed inside it).
    pub changed: usize,
    /// Segments whose text was deleted (dropped).
    pub lost: Vec<Id>,
}

impl Project {
    /// Replace a source's text with `new` (its file was edited), moving
    /// segments and turns with their words.
    pub fn update_source_text(&mut self, source: Id, new: String) -> anyhow::Result<Reanchored> {
        let Some(si) = self.sources.iter().position(|s| s.id == source) else {
            anyhow::bail!("no transcript {source}");
        };
        let old = self.sources[si].text.clone();
        let map = OffsetMap::new(&old, &new);
        let mut out = Reanchored::default();
        for s in &mut self.segments {
            if s.source != source || s.region.is_some() {
                continue;
            }
            let (a, b) = (map.map(s.start, Bias::Start), map.map(s.end, Bias::End));
            if a >= b {
                out.lost.push(s.id);
                continue;
            }
            if old[s.start..s.end] == new[a..b] {
                out.kept += 1;
            } else {
                out.changed += 1;
            }
            s.start = a;
            s.end = b;
        }
        for g in &mut self.suggestions {
            if g.source == source {
                g.start = map.map(g.start, Bias::Start);
                g.end = map.map(g.end, Bias::End);
            }
        }
        self.suggestions
            .retain(|g| g.source != source || g.start < g.end);
        let lost = out.lost.clone();
        self.segments.retain(|s| !lost.contains(&s.id));
        self.memos.retain(|m| match m.target {
            MemoTarget::Segment(s) => !lost.contains(&s),
            _ => true,
        });
        if !lost.is_empty() {
            self.prune_refs();
        }
        let src = &mut self.sources[si];
        for t in &mut src.turns {
            t.start = map.map(t.start, Bias::Start);
        }
        src.turns.dedup_by_key(|t| t.start);
        src.fingerprint = fingerprint(&new);
        // Formatting and pages belong to the old text until read again.
        src.marks.clear();
        src.pages = src.pages.iter().map(|&p| map.map(p, Bias::Start)).collect();
        src.text = new.into();
        Ok(out)
    }

    /// [`Self::update_source_text`] with the file's formatting, pages and
    /// sizes as read again.
    pub fn update_source_read(
        &mut self,
        source: Id,
        read: crate::import::ReadSource,
    ) -> anyhow::Result<Reanchored> {
        let out = self.update_source_text(source, read.text)?;
        if let Some(s) = self.sources.iter_mut().find(|s| s.id == source) {
            s.marks = read.marks;
            if !read.pages.is_empty() {
                s.pages = read.pages;
            }
            if !read.sizes.is_empty() {
                s.sizes = read.sizes;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(old: &str, new: &str, word: &str) -> String {
        let s = old.find(word).unwrap();
        let m = OffsetMap::new(old, new);
        let (a, b) = (m.map(s, Bias::Start), m.map(s + word.len(), Bias::End));
        new[a..b].to_owned()
    }

    #[test]
    fn words_follow_inserted_lines_and_edits() {
        let old = "P: Apa kabar?\nI: Saya capek karena beban kerja.\nP: Lalu?\n";
        let new =
            "Transkrip 1\nP: Apa kabar?\nI: Saya sangat capek karena beban kerja.\nP: Lalu?\n";
        assert_eq!(moved(old, new, "beban kerja"), "beban kerja");
        assert_eq!(moved(old, new, "Lalu?"), "Lalu?");
        assert_eq!(moved(old, new, "Apa kabar?"), "Apa kabar?");
        // A segment across the edit takes in the inserted word.
        assert_eq!(
            moved(old, new, "Saya capek karena"),
            "Saya sangat capek karena"
        );
    }

    #[test]
    fn unicode_and_empty_texts() {
        let old = "Café — “kutipan” ✓\nbaris dua";
        let new = "Café — “kutipan” ✓✓\nbaris dua";
        assert_eq!(moved(old, new, "baris"), "baris");
        assert_eq!(moved(old, new, "“kutipan”"), "“kutipan”");
        let m = OffsetMap::new("abc", "");
        assert_eq!(m.map(2, Bias::End), 0);
        assert!(OffsetMap::new("a\nb", "a\nb").unchanged());
    }

    #[test]
    fn deleted_text_drops_its_segment() {
        let mut p = Project::new("t", "A");
        let s = p.add_source(
            "w1",
            crate::model::SourceKind::Text,
            "satu\ndua tiga\nempat".into(),
        );
        let c = p.add_code("Kode", None).unwrap();
        p.apply_code(s, 5..8, c).unwrap(); // "dua"
        p.apply_code(s, 14..19, c).unwrap(); // "empat"
        let r = p.update_source_text(s, "satu\nempat lima".into()).unwrap();
        assert_eq!(r.lost.len(), 1);
        assert_eq!(r.kept, 1);
        let seg = &p.segments[0];
        assert_eq!(&p.sources[0].text[seg.range()], "empat");
    }
}
