//! Slide sections (`p14:sectionLst` in `presentation.xml`) kept through
//! slides being added, deleted, copied and moved.
//!
//! A section is a run of slides listed by `p:sldId/@id`. Saving after the
//! slide order changed rewrites each section's list from the new order:
//! slides keep their section as long as the sections stay in order, and a
//! slide that no longer fits (it was moved into another section's run) or
//! is new joins the section of the slide before it, as PowerPoint does
//! when a slide is dragged or pasted there.

use std::collections::HashMap;
use std::ops::Range;

use roxmltree::Node;

use crate::xml::attr_i64;

/// The section of each slide, in slide order, from what each slide was in
/// (`None`: new, or listed in no section). The result never goes back to
/// an earlier section, so each section stays one run of slides.
pub(crate) fn assign(was: &[Option<usize>]) -> Vec<usize> {
    // Keep the longest run of slides whose sections don't go backwards
    // (the slides that weren't moved); the rest join their neighbours.
    let known: Vec<(usize, usize)> = was
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.map(|s| (i, s)))
        .collect();
    let mut len = vec![1usize; known.len()];
    let mut prev = vec![usize::MAX; known.len()];
    for j in 0..known.len() {
        for i in 0..j {
            if known[i].1 <= known[j].1 && len[i] + 1 > len[j] {
                len[j] = len[i] + 1;
                prev[j] = i;
            }
        }
    }
    let mut keep = vec![false; was.len()];
    // On a tie the run ending later wins: a slide moved to the front
    // joins the first section instead of pulling the others into its own.
    let best = (0..known.len()).max_by_key(|&j| (len[j], j));
    let mut at = best;
    while let Some(j) = at {
        keep[known[j].0] = true;
        at = (prev[j] != usize::MAX).then_some(prev[j]);
    }
    let first = (0..was.len())
        .find(|&i| keep[i])
        .and_then(|i| was[i])
        .unwrap_or(0);
    let mut cur = first;
    was.iter()
        .enumerate()
        .map(|(i, s)| {
            if keep[i] {
                cur = s.unwrap_or(cur);
            }
            cur
        })
        .collect()
}

/// The namespace prefix of `n` as written (`"p14:"`, or `""`).
fn prefix(xml: &str, n: Node) -> String {
    let t = &xml[n.range().start + 1..];
    let end = t
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(t.len());
    t[..end]
        .rsplit_once(':')
        .map(|(p, _)| format!("{p}:"))
        .unwrap_or_default()
}

fn named<'a, 'i: 'a>(
    n: Node<'a, 'i>,
    name: &'static str,
) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    n.children()
        .filter(move |c| c.is_element() && c.tag_name().name() == name)
}

/// Edits of `xml` that give the sections in `list` (a `sectionLst`) the
/// slides `ids` (`p:sldId/@id`, in slide order).
pub(crate) fn edits(xml: &str, list: Node, ids: &[u32]) -> Vec<(Range<usize>, String)> {
    let sections: Vec<Node> = named(list, "section").collect();
    if sections.is_empty() {
        return Vec::new();
    }
    let mut of: HashMap<u32, usize> = HashMap::new();
    for (k, s) in sections.iter().enumerate() {
        for l in named(*s, "sldIdLst") {
            for id in named(l, "sldId").filter_map(|d| attr_i64(d, "id")) {
                of.entry(id as u32).or_insert(k);
            }
        }
    }
    let was: Vec<Option<usize>> = ids.iter().map(|id| of.get(id).copied()).collect();
    let now = assign(&was);
    let mut out = Vec::new();
    for (k, s) in sections.iter().enumerate() {
        let mine: Vec<u32> = ids
            .iter()
            .zip(&now)
            .filter(|(_, n)| **n == k)
            .map(|(id, _)| *id)
            .collect();
        let old = named(*s, "sldIdLst").next();
        let p = prefix(xml, old.unwrap_or(*s));
        let body: String = mine
            .iter()
            .map(|id| format!("<{p}sldId id=\"{id}\"/>"))
            .collect();
        let new = format!("<{p}sldIdLst>{body}</{p}sldIdLst>");
        let r = s.range();
        let raw = &xml[r.clone()];
        match old {
            Some(l) => out.push((l.range(), new)),
            None if mine.is_empty() => {}
            None if raw.ends_with("/>") => {
                let open = raw[..raw.len() - 2].trim_end();
                out.push((r, format!("{open}>{new}</{p}section>")));
            }
            None => {
                let at = r.start + raw.rfind("</").unwrap_or(raw.len());
                out.push((at..at, new));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: &[Option<usize>]) -> Vec<usize> {
        assign(v)
    }

    #[test]
    fn unchanged_order_keeps_every_section() {
        let s = [Some(0), Some(0), Some(1), Some(2), Some(2)];
        assert_eq!(a(&s), [0, 0, 1, 2, 2]);
    }

    #[test]
    fn a_moved_slide_joins_the_section_it_lands_in() {
        // Slide 5 (section 2) moved to position 2, inside section 0.
        let s = [Some(0), Some(2), Some(0), Some(1), Some(1), Some(2)];
        assert_eq!(a(&s), [0, 0, 0, 1, 1, 2]);
        // Moved to the very front: it joins the first section.
        let s = [Some(1), Some(0), Some(0), Some(1)];
        assert_eq!(a(&s), [0, 0, 0, 1]);
    }

    #[test]
    fn new_slides_join_the_slide_before_them() {
        assert_eq!(a(&[Some(0), None, Some(1), None]), [0, 0, 1, 1]);
        assert_eq!(a(&[None, Some(1), Some(1)]), [1, 1, 1]);
        assert_eq!(a(&[None, None]), [0, 0]);
    }

    #[test]
    fn rewrites_the_lists_and_keeps_empty_sections() {
        let xml = r#"<p14:sectionLst xmlns:p14="urn:p14"><p14:section name="A" id="{1}"><p14:sldIdLst><p14:sldId id="256"/><p14:sldId id="257"/></p14:sldIdLst></p14:section><p14:section name="B" id="{2}"><p14:sldIdLst><p14:sldId id="258"/></p14:sldIdLst></p14:section><p14:section name="C" id="{3}"><p14:sldIdLst/></p14:section></p14:sectionLst>"#;
        let doc = roxmltree::Document::parse(xml).unwrap();
        // 258 moved first, 300 is new after 257.
        let mut e = edits(xml, doc.root_element(), &[258, 256, 257, 300]);
        e.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
        let mut out = xml.to_owned();
        for (r, t) in e {
            out.replace_range(r, &t);
        }
        assert!(out.contains(r#"name="A" id="{1}"><p14:sldIdLst><p14:sldId id="258"/><p14:sldId id="256"/><p14:sldId id="257"/><p14:sldId id="300"/></p14:sldIdLst>"#), "{out}");
        assert!(
            out.contains(r#"name="B" id="{2}"><p14:sldIdLst></p14:sldIdLst>"#),
            "{out}"
        );
        assert!(
            out.contains(r#"name="C" id="{3}"><p14:sldIdLst></p14:sldIdLst>"#),
            "{out}"
        );
    }
}
