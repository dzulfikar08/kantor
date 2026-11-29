//! Cutting a zip file into pieces that deduplicate across versions.
//!
//! A version is kept as a list of byte ranges that, put back together, are
//! the file byte for byte: each entry's still-compressed data is one piece
//! (a picture that didn't change is the same bytes in every version), and
//! the bytes between them (local headers, data descriptors, the central
//! directory) are the others. Anything unexpected (zip64, overlapping
//! entries, not a zip) gives one piece: the whole file.

use std::ops::Range;

/// Entry data shorter than this stays inline with the headers around it.
pub const MIN_BLOB: usize = 2048;

/// One piece of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub range: Range<usize>,
    /// Entry data worth keeping as a shared blob (else: inline bytes).
    pub blob: bool,
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The pieces of `bytes`, covering it exactly, in order.
pub fn split(bytes: &[u8]) -> Vec<Piece> {
    match entries(bytes) {
        Some(data) => pieces(bytes.len(), data),
        None => vec![Piece {
            range: 0..bytes.len(),
            blob: true,
        }],
    }
}

/// Each entry's compressed data range, sorted, non-overlapping; `None` when
/// the zip isn't one this module understands.
fn entries(b: &[u8]) -> Option<Vec<Range<usize>>> {
    const EOCD: u32 = 0x0605_4b50;
    const CEN: u32 = 0x0201_4b50;
    const LOC: u32 = 0x0403_4b50;
    if b.len() < 22 || u32_at(b, 0)? != LOC {
        return None;
    }
    let lowest = b.len().saturating_sub(22 + 0xFFFF);
    let eocd = (lowest..=b.len() - 22)
        .rev()
        .find(|&i| u32_at(b, i) == Some(EOCD))?;
    let count = u16_at(b, eocd + 10)?;
    let cd_size = u32_at(b, eocd + 12)?;
    let cd_offset = u32_at(b, eocd + 16)?;
    if count == 0xFFFF || cd_size == u32::MAX || cd_offset == u32::MAX {
        return None; // zip64
    }
    let mut at = cd_offset as usize;
    let mut data = Vec::with_capacity(count);
    for _ in 0..count {
        if u32_at(b, at)? != CEN {
            return None;
        }
        let csize = u32_at(b, at + 20)?;
        let name = u16_at(b, at + 28)?;
        let extra = u16_at(b, at + 30)?;
        let comment = u16_at(b, at + 32)?;
        let local = u32_at(b, at + 42)?;
        if csize == u32::MAX || local == u32::MAX {
            return None;
        }
        let local = local as usize;
        if u32_at(b, local)? != LOC {
            return None;
        }
        let start = local + 30 + u16_at(b, local + 26)? + u16_at(b, local + 28)?;
        let end = start.checked_add(csize as usize)?;
        if end > b.len() {
            return None;
        }
        data.push(start..end);
        at += 46 + name + extra + comment;
    }
    data.sort_by_key(|r| r.start);
    if data.windows(2).any(|w| w[0].end > w[1].start) {
        return None;
    }
    Some(data)
}

fn pieces(len: usize, data: Vec<Range<usize>>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut push = |range: Range<usize>, blob: bool| {
        if range.is_empty() {
            return;
        }
        match out.last_mut() {
            Some(last) if !blob && !last.blob => last.range.end = range.end,
            _ => out.push(Piece { range, blob }),
        }
    };
    let mut cursor = 0;
    for r in data {
        push(cursor..r.start, false);
        let blob = r.len() >= MIN_BLOB;
        push(r.clone(), blob);
        cursor = r.end;
    }
    push(cursor..len, false);
    out
}
