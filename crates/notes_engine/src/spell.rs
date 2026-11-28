//! What spell checking looks at in a note.
//!
//! The checker itself (dictionaries, word splitting, suggestions) is
//! `kantor_spell`, shared with Docs, Slides and Sheets. This module only
//! says which bytes of a line are prose: [`check_text`] gives the line with
//! everything else blanked out (each skipped character becomes spaces of
//! the same byte length, so word offsets are still offsets in the line).
//!
//! Skipped: markup (`**`, `## `, `](url)`…), code spans and code blocks,
//! link destinations and bare addresses (the word splitter leaves URLs
//! alone), wiki-link targets (`[[Note#Heading]]`; an `|alias` is checked),
//! pictures, inline HTML, footnote references, `#tags`, front matter, HTML
//! blocks and link reference definitions.

use std::ops::Range;

use crate::buffer::Buffer;
use crate::parse::{LineKind, LinkKind, Parsed, SpanKind};

/// Line `line` with only its prose left (other bytes blanked), or `None`
/// when there's nothing to check on it.
pub fn check_text(buf: &Buffer, parsed: &Parsed, line: usize) -> Option<String> {
    let info = parsed.lines.get(line)?;
    match info.kind {
        LineKind::Paragraph | LineKind::Heading(_) | LineKind::TableRow { .. } => {}
        _ => return None,
    }
    let lr = buf.line_range(line);
    let text = buf.text();
    let mut keep = vec![false; lr.len()];
    let mut set = |r: &Range<usize>, on: bool| {
        let (a, b) = (r.start.max(lr.start), r.end.min(lr.end));
        for k in keep
            .iter_mut()
            .take(b.saturating_sub(lr.start))
            .skip(a.saturating_sub(lr.start))
        {
            *k = on;
        }
    };
    for v in &info.visible {
        set(v, true);
    }
    for s in &info.spans {
        match s.kind {
            SpanKind::Code
            | SpanKind::Html
            | SpanKind::Footnote
            | SpanKind::Image(_)
            | SpanKind::Tag(_) => set(&s.range, false),
            SpanKind::Link(i) => {
                let Some(link) = parsed.links.get(i) else {
                    continue;
                };
                if link.kind == LinkKind::Wiki {
                    set(&s.range, false);
                    // `[[Note|shown text]]`: the shown text is prose.
                    if let Some(alias) =
                        crate::vault::wiki_parts(text, link.range.clone()).and_then(|p| p.alias)
                    {
                        set(&alias, true);
                    }
                }
            }
            SpanKind::Strong | SpanKind::Emphasis | SpanKind::Strike => {}
        }
    }
    let src = &text[lr.clone()];
    let mut out = String::with_capacity(src.len());
    let mut any = false;
    for (i, c) in src.char_indices() {
        if keep[i] {
            out.push(c);
            any |= !c.is_whitespace();
        } else {
            out.extend(std::iter::repeat_n(' ', c.len_utf8()));
        }
    }
    any.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    fn checked(src: &str) -> Vec<Option<String>> {
        let b = Buffer::new(src);
        let p = parse(&b);
        (0..b.line_count())
            .map(|l| {
                check_text(&b, &p, l).map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            })
            .collect()
    }

    #[test]
    fn prose_is_kept_markup_is_not() {
        let src = "## A **bold** wrod\n";
        let b = Buffer::new(src);
        let p = parse(&b);
        let t = check_text(&b, &p, 0).unwrap();
        // Same byte length: offsets in the check text are offsets in the line.
        assert_eq!(t.len(), b.line(0).len());
        assert_eq!(&t[14..18], "wrod");
        assert_eq!(checked(src)[0].as_deref(), Some("A bold wrod"));
    }

    #[test]
    fn code_links_tags_and_wiki_targets_are_skipped() {
        let c = checked(
            "See `codez` and [the sitte](https://exmaple.com/pth) #tagg [[Notte#Hedding]] [[Nmae|shwon]]\n",
        );
        assert_eq!(c[0].as_deref(), Some("See and the sitte shwon"));
    }

    #[test]
    fn blocks_that_are_not_prose() {
        let c = checked(
            "---\ntitle: Somthing\n---\n```\nlet wrod = 1;\n```\n\n<div>htmll</div>\n\n[ref]: https://x.y\n\n|a|b|\n|-|-|\n|cel|two|\n",
        );
        assert!(c[..10].iter().all(Option::is_none), "{c:?}");
        assert_eq!(c[11].as_deref(), Some("a b"));
        assert_eq!(c[12], None);
        assert_eq!(c[13].as_deref(), Some("cel two"));
    }

    #[test]
    fn pictures_footnotes_and_html_are_skipped() {
        let c = checked("Text ![alt txt](a.png) note[^1] <b>bold</b>\n\n[^1]: Foot\n");
        assert_eq!(c[0].as_deref(), Some("Text note bold"));
    }
}
