//! Text search over every transcript and coding all its hits at once
//! (NVivo's text search query with "spread to", auto-coding): a word or
//! a phrase, any case, optionally whole words only, no stemming. A hit
//! can be coded as itself, its sentence or its paragraph.

use std::ops::Range;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::model::{Id, Project};

/// What of the text around a hit gets coded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spread {
    /// The words found.
    #[default]
    Hit,
    /// The sentence holding them.
    Sentence,
    /// The paragraph (line) holding them, without its speaker label.
    Paragraph,
}

impl Spread {
    pub fn parse(s: &str) -> Result<Spread> {
        Ok(match s.trim().to_ascii_lowercase().as_str() {
            "" | "hit" | "hits" | "word" | "words" | "kata" => Spread::Hit,
            "sentence" | "kalimat" => Spread::Sentence,
            "paragraph" | "line" | "paragraf" | "baris" => Spread::Paragraph,
            other => bail!("spread {other}: give hit, sentence or paragraph"),
        })
    }
}

/// One place the words were found.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hit {
    pub source: Id,
    pub source_name: String,
    /// Byte range of the words found.
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub case_name: Option<String>,
    /// The words before, the hit and the words after (keyword in context).
    pub before: String,
    pub found: String,
    pub after: String,
}

impl Hit {
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

/// A character folded for matching: lower case, curly quotes and
/// apostrophes straight; whitespace (any run) is one space.
fn fold_char(c: char) -> char {
    match c {
        '’' | '‘' | '`' => '\'',
        '“' | '”' => '"',
        c if c.is_whitespace() => ' ',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// `text` folded, with each folded character's byte range in `text`
/// (whitespace runs are one space).
fn folded(text: &str) -> Vec<(char, usize, usize)> {
    let mut out: Vec<(char, usize, usize)> = Vec::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        let f = fold_char(c);
        let end = i + c.len_utf8();
        if f == ' '
            && let Some(last) = out.last_mut()
            && last.0 == ' '
        {
            last.2 = end;
            continue;
        }
        out.push((f, i, end));
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Project {
    /// Every place `query` is in the transcripts (`sources`: only those),
    /// in transcript and text order. `whole_word`: the hit must not start
    /// or end inside a word.
    pub fn search(&self, query: &str, whole_word: bool, sources: Option<&[Id]>) -> Vec<Hit> {
        let q: Vec<char> = folded(query.trim()).into_iter().map(|x| x.0).collect();
        let mut out = Vec::new();
        if q.is_empty() {
            return out;
        }
        for src in &self.sources {
            if sources.is_some_and(|v| !v.contains(&src.id)) || !src.has_text() {
                continue;
            }
            let f = folded(&src.text);
            let mut i = 0;
            while i + q.len() <= f.len() {
                if f[i..i + q.len()].iter().map(|x| x.0).eq(q.iter().copied()) {
                    let before_ok = i == 0 || !is_word(f[i - 1].0) || !is_word(q[0]);
                    let last = q[q.len() - 1];
                    let after_ok =
                        i + q.len() == f.len() || !is_word(f[i + q.len()].0) || !is_word(last);
                    if !whole_word || (before_ok && after_ok) {
                        let (a, b) = (f[i].1, f[i + q.len() - 1].2);
                        out.push(self.hit(src.id, a..b));
                        i += q.len();
                        continue;
                    }
                }
                i += 1;
            }
        }
        out
    }

    fn hit(&self, source: Id, r: Range<usize>) -> Hit {
        let src = self.source(source).expect("source of a hit");
        let text = &src.text;
        let line = src
            .lines()
            .into_iter()
            .find(|l| l.start <= r.start && r.start <= l.end)
            .unwrap_or(0..text.len());
        // Up to about 40 characters before and 60 after, within the line,
        // at a word.
        let before = &text[line.start..r.start];
        let before: String = {
            let n = before.chars().count();
            let cut: String = before.chars().skip(n.saturating_sub(40)).collect();
            if n > 40 {
                match cut.find(' ') {
                    Some(i) => format!("…{}", &cut[i + 1..]),
                    None => format!("…{cut}"),
                }
            } else {
                cut
            }
        };
        let after = &text[r.end..line.end.max(r.end)];
        let after: String = {
            let cut: String = after.chars().take(60).collect();
            if after.chars().count() > 60 {
                match cut.rfind(' ') {
                    Some(i) => format!("{}…", &cut[..i]),
                    None => format!("{cut}…"),
                }
            } else {
                cut
            }
        };
        Hit {
            source,
            source_name: src.name.clone(),
            start: r.start,
            end: r.end,
            line: src.line_of(r.start),
            case_name: src
                .case_at(r.start)
                .and_then(|c| self.case(c))
                .map(|c| c.name.clone()),
            before,
            found: text[r.clone()].to_owned(),
            after,
        }
    }

    /// The text a hit spreads to: itself, its sentence or its paragraph.
    pub fn spread(&self, source: Id, r: Range<usize>, spread: Spread) -> Range<usize> {
        let Some(src) = self.source(source) else {
            return r;
        };
        let text = &src.text;
        let line = src
            .lines()
            .into_iter()
            .find(|l| l.start <= r.start && r.start <= l.end)
            .unwrap_or(0..text.len());
        let body_start = match crate::import::speaker_of(&text[line.clone()]) {
            Some((_, at)) if line.start + at <= r.start => line.start + at,
            _ => line.start,
        };
        let out = match spread {
            Spread::Hit => r.clone(),
            Spread::Paragraph => body_start..line.end.max(r.end),
            Spread::Sentence => {
                // A sentence ends at . ! ? … followed by a space or the
                // line's end.
                let ends = |i: usize| -> bool {
                    let prev = text[..i].chars().next_back();
                    let next = text[i..].chars().next();
                    matches!(prev, Some('.' | '!' | '?' | '…'))
                        && next.is_none_or(|c| c.is_whitespace())
                };
                let mut a = r.start;
                while a > body_start && !ends(a) {
                    a -= text[..a].chars().next_back().map_or(1, char::len_utf8);
                }
                let mut b = r.end.min(line.end.max(r.end));
                let limit = line.end.max(r.end);
                while b < limit && !ends(b) {
                    b += text[b..].chars().next().map_or(1, char::len_utf8);
                }
                a..b
            }
        };
        // Without spaces at the ends.
        let s = &text[out.clone()];
        let lead = s.len() - s.trim_start().len();
        let trail = s.len() - s.trim_end().len();
        let (a, b) = (out.start + lead, out.end - trail);
        if a < b { a..b } else { r }
    }

    /// Code every hit (spread as asked) with `code`; returns the
    /// segments made or grown. One edit: the caller's undo step.
    pub fn code_hits(&mut self, hits: &[Hit], spread: Spread, code: Id) -> Result<usize> {
        if self.code(code).is_none() {
            bail!("no code {code}");
        }
        let mut n = 0;
        for h in hits {
            let r = self.spread(h.source, h.range(), spread);
            if r.start < r.end {
                self.apply_code(h.source, r, code)?;
                n += 1;
            }
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceKind;

    fn project() -> Project {
        let mut p = Project::new("t", "Ani");
        p.add_source(
            "Informan 1",
            SourceKind::Text,
            "P: Bagaimana?\nI: Beban kerja berat. Saya   beban\nkerja lagi! Bebannya banyak."
                .into(),
        );
        p.add_source(
            "Informan 2",
            SourceKind::Text,
            "Tidak ada BEBAN kerja. Semua baik.".into(),
        );
        p
    }

    #[test]
    fn finds_phrases_any_case_and_whole_words() {
        let p = project();
        let hits = p.search("beban kerja", false, None);
        // Across a line break and a run of spaces too.
        assert_eq!(hits.len(), 3, "{hits:?}");
        assert_eq!(hits[0].found, "Beban kerja");
        assert_eq!(hits[1].found, "beban\nkerja");
        assert_eq!(hits[2].source_name, "Informan 2");
        assert_eq!(p.search("beban", false, None).len(), 4);
        assert_eq!(p.search("beban", true, None).len(), 3);
        assert!(p.search("  ", false, None).is_empty());
    }

    #[test]
    fn spreads_and_codes_all_hits_once() {
        let mut p = project();
        let s1 = p.sources[0].id;
        let hits = p.search("berat", false, None);
        let r = p.spread(s1, hits[0].range(), Spread::Sentence);
        assert_eq!(&p.sources[0].text[r], "Beban kerja berat.");
        let r = p.spread(s1, hits[0].range(), Spread::Paragraph);
        assert_eq!(&p.sources[0].text[r], "Beban kerja berat. Saya   beban");
        let code = p.add_code("Beban", None).unwrap();
        let hits = p.search("beban", true, None);
        let n = p.code_hits(&hits, Spread::Sentence, code).unwrap();
        assert_eq!(n, 3);
        assert_eq!(p.segments.len(), 3);
        // Coding the same hits again grows nothing.
        p.code_hits(&hits, Spread::Sentence, code).unwrap();
        assert_eq!(p.segments.len(), 3);
        assert_eq!(Spread::parse("kalimat").unwrap(), Spread::Sentence);
    }
}
