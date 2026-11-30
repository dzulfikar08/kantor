//! Timestamps of transcribed recordings: sync markers such as
//! `[00:12:30]`, `(12:30)` or `00:12:30` at a line's start, as
//! transcription tools (oTranscribe, Express Scribe, Word's Transcribe,
//! Whisper exports) write them. The recording isn't played: a marker
//! tells where in it a passage is, so citations and the segment list can
//! give the time, and a click on a marker selects the passage up to the
//! next one.

use std::ops::Range;

use serde::Serialize;

use crate::model::{Id, Project, Source};

/// A marker in a transcript's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Stamp {
    /// Byte range of the marker (brackets included).
    pub start: usize,
    pub end: usize,
    /// Seconds from the recording's start.
    pub seconds: u32,
}

/// `h:mm:ss` or `mm:ss` (fractions of a second ignored) → seconds.
fn clock(s: &str) -> Option<u32> {
    let s = s.split(['.', ',']).next()?;
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut total = 0u32;
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || p.len() > 2 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let v: u32 = p.parse().ok()?;
        // Minutes and seconds under 60 (not the first field).
        if i > 0 && v >= 60 {
            return None;
        }
        total = total * 60 + v;
    }
    Some(total)
}

/// `00:12:30` (hours when there are any).
pub fn format(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{h:02}:{m:02}:{s:02}")
}

/// The markers of a text: bracketed (`[…]`, `(…)`) anywhere, bare at a
/// line's start.
pub fn stamps(text: &str) -> Vec<Stamp> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let line_start = i == 0 || b[i - 1] == b'\n';
        if c == b'[' || c == b'(' {
            let close = if c == b'[' { b']' } else { b')' };
            if let Some(len) = b[i + 1..].iter().take(14).position(|&x| x == close)
                && let Some(sec) = std::str::from_utf8(&b[i + 1..i + 1 + len])
                    .ok()
                    .and_then(|s| clock(s.trim()))
            {
                out.push(Stamp {
                    start: i,
                    end: i + len + 2,
                    seconds: sec,
                });
                i += len + 2;
                continue;
            }
        } else if line_start && c.is_ascii_digit() {
            let len = b[i..]
                .iter()
                .take(12)
                .position(|&x| !(x.is_ascii_digit() || x == b':' || x == b'.'))
                .unwrap_or_else(|| (b.len() - i).min(12));
            if let Some(sec) = std::str::from_utf8(&b[i..i + len]).ok().and_then(clock) {
                out.push(Stamp {
                    start: i,
                    end: i + len,
                    seconds: sec,
                });
                i += len;
                continue;
            }
        }
        i += 1;
    }
    out
}

impl Source {
    /// The time of `at`: the last marker at or before it.
    pub fn time_at(&self, at: usize) -> Option<u32> {
        stamps(&self.text)
            .into_iter()
            .take_while(|s| s.start <= at)
            .last()
            .map(|s| s.seconds)
    }
}

impl Project {
    /// The markers of a source.
    pub fn stamps(&self, source: Id) -> Vec<Stamp> {
        self.source(source)
            .map(|s| stamps(&s.text))
            .unwrap_or_default()
    }

    /// The passage a marker starts: from after it to the next marker (or
    /// the text's end), spaces left out.
    pub fn stamp_passage(&self, source: Id, stamp: &Stamp) -> Option<Range<usize>> {
        let src = self.source(source)?;
        let all = stamps(&src.text);
        let end = all
            .iter()
            .find(|s| s.start >= stamp.end)
            .map_or(src.text.len(), |s| s.start);
        let t = &src.text[stamp.end..end];
        let a = stamp.end + (t.len() - t.trim_start().len());
        let b = end - (t.len() - t.trim_end().len());
        (a < b).then_some(a..b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceKind;

    #[test]
    fn markers_are_found_and_read() {
        let t = "[00:00:05] P: Halo.\n(01:10) I: Saya guru.\n00:12:30 I: Lanjut.\nJam 10:30 bukan penanda. [99:99] juga bukan.";
        let s = stamps(t);
        assert_eq!(
            s.iter().map(|x| x.seconds).collect::<Vec<_>>(),
            [5, 70, 750]
        );
        assert_eq!(&t[s[0].start..s[0].end], "[00:00:05]");
        assert_eq!(format(750), "00:12:30");
        assert_eq!(clock("1:02:03.4"), Some(3723));
        let mut p = Project::new("t", "A");
        let id = p.add_source("W", SourceKind::Text, t.into());
        let r = p.stamp_passage(id, &s[1]).unwrap();
        assert_eq!(&t[r], "I: Saya guru.");
        let src = p.source(id).unwrap();
        assert_eq!(src.time_at(t.find("Lanjut").unwrap()), Some(750));
        assert_eq!(src.time_at(0), Some(5));
    }
}
