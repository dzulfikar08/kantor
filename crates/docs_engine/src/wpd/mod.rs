// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// The file format knowledge here (function codes, packets and their layout)
// is ported from libwpd (https://libwpd.sourceforge.net), Copyright William
// Lachance, Marc Maurer, Fridrich Strba and the libwpd contributors,
// MPL-2.0. "This product is not manufactured, approved, or supported by
// Corel Corporation or Corel Corporation Limited."

//! Reading WordPerfect documents (`.wpd`, `.wp`), import only: WordPerfect
//! 5.0 and 5.1 ([`wp5`]) and 6 to X ([`wp6`]).
//!
//! The codes are read into the document tree RTF imports use ([`build`]),
//! written as a `.docx` package that the `.docx` reader opens like any
//! other file. The source is never changed: Save writes a `.docx`.
//!
//! What is read:
//! * text with WordPerfect's character sets; bold, italic, underline,
//!   double underline, redline, strikeout, small caps, relative sizes,
//!   super- and subscript, fonts, sizes, colours, highlighting;
//! * margins, indents, first lines, tabs (at the position each one had),
//!   centred and flush right text, justification, line and paragraph
//!   spacing, paragraph numbers (as text);
//! * tables: column widths, spans, lines, shading, alignment, header rows;
//! * paper size, page margins, columns, page breaks, headers and footers
//!   (odd, even and left out on a page), page numbers;
//! * footnotes and endnotes; text boxes; pictures
//!   (WordPerfect's own WPG, PNG, JPEG, BMP, WMF and EMF).
//!
//! Left out (and listed in [`Import::notes`]): comments, equations and
//! drawn lines. A damaged code is skipped and
//! reading goes on after it; no file can panic or hang.

mod build;
#[rustfmt::skip]
mod chars;
mod font;
mod rd;
mod wp5;
mod wp6;

use anyhow::{Result, bail};

use crate::msdoc::Compound;
use crate::rtf::Import;

/// File names WordPerfect documents have.
pub const EXTENSIONS: [&str; 4] = ["wpd", "wp", "wp5", "wp6"];

const MAGIC: &[u8] = b"\xFFWPC";
/// The document's stream in the compound files WordPerfect 7 and later
/// write for documents with embedded objects.
const OLE_STREAM: &str = "PerfectOffice_MAIN";

/// Whether `bytes` are a WordPerfect file: a document of version 5 or
/// later, on its own or inside a compound file.
pub fn is_wpd(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
        || (crate::msdoc::is_compound(bytes)
            && Compound::open(bytes).is_ok_and(|c| c.has_stream(OLE_STREAM)))
}

/// Convert a WordPerfect document to a `.docx` package.
pub fn to_docx(bytes: &[u8]) -> Result<Import> {
    let inner;
    let mut bytes = bytes;
    if crate::msdoc::is_compound(bytes) {
        match Compound::open(bytes)?.stream(OLE_STREAM)? {
            Some(b) => {
                inner = b;
                bytes = &inner;
            }
            None => bail!("this isn't a WordPerfect document"),
        }
    }
    if !bytes.starts_with(MAGIC) {
        bail!(
            "this isn't a WordPerfect 5 to X document. \
             Files from WordPerfect 4.2 and older can't be opened"
        );
    }
    let (Some(start), Some(kind), Some(major), Some(locked)) = (
        rd::u32_at(bytes, 4),
        bytes.get(9).copied(),
        bytes.get(10).copied(),
        rd::u16_at(bytes, 12),
    ) else {
        bail!("the file is damaged (it ends inside its header)");
    };
    match kind {
        0x0A => {}
        0x2C => bail!(
            "this document is from WordPerfect for the Mac (1 to 3.5), which \
             Kantor can't read. Documents from WordPerfect 5 to X for DOS and Windows can be opened"
        ),
        _ => bail!("this is a WordPerfect file, but not a document"),
    }
    if !matches!(major, 0 | 2) {
        bail!("this WordPerfect version isn't supported (Kantor reads WordPerfect 5 to X)");
    }
    if locked != 0 {
        bail!(
            "this WordPerfect document is password-protected, which Kantor can't open. \
             Remove the password in WordPerfect and save it again"
        );
    }
    let start = start as usize;
    if start < 16 || start > bytes.len() {
        bail!("the file is damaged (its text is missing)");
    }
    let parsed = if major == 0 {
        wp5::read(bytes, start)
    } else {
        wp6::read(bytes, start)
    };
    let notes = parsed.notes.iter().map(|n| (*n).to_owned()).collect();
    Ok(Import {
        docx: crate::rtf::ooxml::package(&parsed)?,
        notes,
    })
}

const LEFT_OUT_PICTURES: &str = "pictures in formats Kantor can't show were left out";
const LEFT_OUT_COMMENTS: &str = "comments were left out";
const LEFT_OUT_BOXES: &str = "text boxes and drawings were left out";

/// A picture's bytes as PNG or JPEG.
fn picture(d: &[u8]) -> Option<crate::rtf::parse::FrameBody> {
    use crate::rtf::parse::FrameBody;
    if d.starts_with(b"\x89PNG") || d.starts_with(b"\xFF\xD8") {
        return Some(FrameBody::Picture {
            png: d[0] == 0x89,
            data: d.to_vec(),
        });
    }
    kantor_metafile::kind(d)?;
    Some(FrameBody::Picture {
        png: true,
        data: kantor_metafile::to_png(d, 2400)?,
    })
}

/// A character of WordPerfect's character set `set`.
fn wp_char(set: u8, ch: u8, five: bool) -> &'static str {
    use chars::*;
    let multi: &[(u8, &str)] = match (set, five) {
        (1, _) => &MULTINATIONAL_WP6_MULTI,
        (10, true) => &CYRILLIC_WP5_MULTI,
        (13, true) => &ARABIC_WP5_MULTI,
        _ => &[],
    };
    multi.iter().find(|(c, _)| *c == ch).map_or("", |(_, s)| *s)
}

/// Put a character of a WordPerfect character set into the text.
fn put_char(b: &mut build::Builder, set: u8, ch: u8, five: bool) {
    use chars::*;
    let table: &[u32] = match (set, five) {
        (0, _) => {
            b.text(if (0x20..0x7F).contains(&ch) {
                ch as char
            } else {
                ' '
            });
            return;
        }
        (1, _) => &MULTINATIONAL_WP6,
        (2, false) => &PHONETIC_WP6,
        (2, true) => &INTERNATIONAL2_WP5,
        (3, _) => &BOXDRAWING_WP6,
        (4, _) => &TYPOGRAPHIC_WP6,
        (5, false) => &ICONIC_WP6,
        (5, true) => &ICONIC_WP5,
        (6, _) => &MATH_WP6,
        (7, _) => &MATHEXT_WP6,
        (8, false) => &GREEK_WP6,
        (8, true) => &GREEK_WP5,
        (9, false) => &HEBREW_WP6,
        (9, true) => &HEBREW_WP5,
        (10, false) => &CYRILLIC_WP6,
        (10, true) => &CYRILLIC_WP5,
        (11, false) => &JAPANESE_WP6,
        (11, true) => &JAPANESE_WP5,
        (13, false) => &ARABIC_WP6,
        (13, true) => &ARABIC_WP5,
        (14, false) => &ARABICSCRIPT_WP6,
        (14, true) => &ARABICSCRIPT_WP5,
        _ => &[],
    };
    match table
        .get(usize::from(ch))
        .filter(|c| **c != 0)
        .and_then(|c| char::from_u32(*c))
    {
        Some(c) => b.text(c),
        None => match wp_char(set, ch, five) {
            // As WordPerfect shows a character it has no glyph for.
            "" => b.text(' '),
            s => b.str(s),
        },
    }
}

/// A note's text with its number at the start, which some files leave out.
fn with_note_ref(mut blocks: Vec<crate::rtf::parse::Block>) -> Vec<crate::rtf::parse::Block> {
    use crate::rtf::parse::{Block, CFmt, Inline, Para};
    let has = blocks.iter().any(|b| match b {
        Block::Para(p) => p.inl.iter().any(|i| matches!(i, Inline::NoteRef(_))),
        Block::Table(_) => false,
    });
    if !has {
        if !matches!(blocks.first(), Some(Block::Para(_))) {
            blocks.insert(0, Block::Para(Para::default()));
        }
        if let Some(Block::Para(p)) = blocks.first_mut() {
            let c = p.mark.as_deref().cloned().unwrap_or_default();
            p.inl.insert(0, Inline::NoteRef(CFmt { valign: 1, ..c }));
        }
    }
    blocks
}
