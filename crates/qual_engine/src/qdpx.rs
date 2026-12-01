//! REFI-QDA project exchange (`.qdpx`): the open standard NVivo,
//! ATLAS.ti, MAXQDA, QDA Miner and Taguette read and write. A `.qdpx` is
//! a zip holding `project.qde` (XML in `urn:QDA-XML:project:1.0`) and the
//! sources' plain text under `sources/`.
//!
//! What is exchanged: coders (users), the code tree with colours and
//! descriptions, case attributes (variables), cases and their
//! transcripts, text, PDF and picture sources, coded selections and
//! memos (notes) on the project, codes, transcripts and segments. Memos
//! on cases go as project notes named after the case. Links go as
//! `Link`s (their note as a `NoteRef`), sets as `Set`s (transcripts as
//! `MemberSource`; cases, which the standard can't hold, named in the
//! set's description), concept maps as `Graph`s. Audio and video sources
//! are skipped and counted.

use std::collections::HashMap;
use std::io::{Cursor, Read as _, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

use crate::links::{Direction, Item};
use crate::model::{Id, MemoTarget, Project, Region, Segment, Source, SourceKind, fingerprint};

const NS: &str = "urn:QDA-XML:project:1.0";

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            c if c.is_control() && c != '\n' && c != '\t' && c != '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// A stable GUID for an item: the same project exports the same GUIDs.
fn guid(salt: u64, kind: u8, id: Id) -> String {
    let mix = |mut h: u64, x: u64| {
        for b in x.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    };
    let a = mix(mix(salt, u64::from(kind)), u64::from(id));
    let b = mix(a ^ 0x9e37_79b9_7f4a_7c15, u64::from(id).rotate_left(17));
    let hi = (a & 0xffff_ffff_ffff_0fff) | 0x4000; // version 4
    let lo = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000; // variant
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        hi >> 32,
        (hi >> 16) & 0xffff,
        hi & 0xffff,
        lo >> 48,
        lo & 0xffff_ffff_ffff
    )
}

/// Byte offset → character position in `text`.
fn char_pos(text: &str, byte: usize) -> usize {
    text[..byte.min(text.len())].chars().count()
}

/// Character position → byte offset in `text` (clamped).
fn byte_pos(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i)
}

const K_USER: u8 = 1;
const K_CODE: u8 = 2;
const K_VAR: u8 = 3;
const K_CASE: u8 = 4;
const K_SOURCE: u8 = 5;
const K_SEL: u8 = 6;
const K_CODING: u8 = 7;
const K_NOTE: u8 = 8;
const K_REPR: u8 = 9;
const K_LINK: u8 = 10;
const K_SET: u8 = 11;
const K_GRAPH: u8 = 12;
const K_LINK_NOTE: u8 = 13;
const K_VERTEX: u8 = 14;
const K_EDGE: u8 = 15;

/// The line a set's description gives its cases on (the standard's sets
/// hold codes, sources and notes only).
const CASES_LINE: &str = "Cases: ";

/// An item's GUID.
fn item_guid(g: &dyn Fn(u8, Id) -> String, i: Item) -> String {
    match i {
        Item::Code(x) => g(K_CODE, x),
        Item::Segment(x) => g(K_SEL, x),
        Item::Case(x) => g(K_CASE, x),
        Item::Memo(x) => g(K_NOTE, x),
        Item::Source(x) => g(K_SOURCE, x),
    }
}

fn direction_name(d: Direction) -> &'static str {
    match d {
        Direction::OneWay => "OneWay",
        Direction::Both => "Bidirectional",
        Direction::None => "Associative",
    }
}

/// The project as a `.qdpx` file (PDFs and pictures read from their
/// paths as they are; see [`export_from`]).
pub fn export(p: &Project) -> Result<Vec<u8>> {
    export_from(p, None)
}

/// The project as a `.qdpx` file; PDFs and pictures are read from their
/// paths resolved against `project` (the `.kqual` file) and put in it.
pub fn export_from(p: &Project, project: Option<&Path>) -> Result<Vec<u8>> {
    let salt = u64::from_str_radix(&fingerprint(&format!("{}\u{1}{}", p.name, p.created)), 16)
        .unwrap_or(0);
    let g = |k: u8, id: Id| guid(salt, k, id);
    let mut x = String::new();
    x.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    x.push_str(&format!(
        "<Project xmlns=\"{NS}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"{}\" origin=\"Kantor\" creatingUserGUID=\"{}\"{}>\n",
        esc(&p.name),
        g(K_USER, p.coder),
        if p.created.is_empty() {
            String::new()
        } else {
            format!(" creationDateTime=\"{}\"", esc(&p.created))
        }
    ));
    // Users.
    x.push_str("  <Users>\n");
    for c in &p.coders {
        x.push_str(&format!(
            "    <User guid=\"{}\" name=\"{}\"/>\n",
            g(K_USER, c.id),
            esc(&c.name)
        ));
    }
    x.push_str("  </Users>\n");
    // Code book.
    x.push_str("  <CodeBook>\n    <Codes>\n");
    fn code_xml(p: &Project, id: Id, depth: usize, g: &dyn Fn(u8, Id) -> String, x: &mut String) {
        let Some(c) = p.code(id) else { return };
        let pad = "  ".repeat(depth + 3);
        x.push_str(&format!(
            "{pad}<Code guid=\"{}\" name=\"{}\" isCodable=\"true\" color=\"{}\">\n",
            g(K_CODE, c.id),
            esc(&c.name),
            esc(&c.color)
        ));
        if !c.description.is_empty() {
            x.push_str(&format!(
                "{pad}  <Description>{}</Description>\n",
                esc(&c.description)
            ));
        }
        for m in p.memos_on(MemoTarget::Code(id)) {
            x.push_str(&format!(
                "{pad}  <NoteRef targetGUID=\"{}\"/>\n",
                g(K_NOTE, m.id)
            ));
        }
        for kid in p.children(Some(id)) {
            code_xml(p, kid, depth + 1, g, x);
        }
        x.push_str(&format!("{pad}</Code>\n"));
    }
    for top in p.children(None) {
        code_xml(p, top, 0, &g, &mut x);
    }
    x.push_str("    </Codes>\n  </CodeBook>\n");
    // Variables (case attributes).
    if !p.attributes.is_empty() {
        x.push_str("  <Variables>\n");
        for (i, a) in p.attributes.iter().enumerate() {
            x.push_str(&format!(
                "    <Variable guid=\"{}\" name=\"{}\" typeOfVariable=\"Text\"/>\n",
                g(K_VAR, i as Id + 1),
                esc(a)
            ));
        }
        x.push_str("  </Variables>\n");
    }
    // Cases.
    if !p.cases.is_empty() {
        x.push_str("  <Cases>\n");
        for c in &p.cases {
            x.push_str(&format!(
                "    <Case guid=\"{}\" name=\"{}\">\n",
                g(K_CASE, c.id),
                esc(&c.name)
            ));
            for (i, a) in p.attributes.iter().enumerate() {
                if let Some(v) = c.attrs.get(a) {
                    x.push_str(&format!(
                        "      <VariableValue>\n        <VariableRef targetGUID=\"{}\"/>\n        <TextValue>{}</TextValue>\n      </VariableValue>\n",
                        g(K_VAR, i as Id + 1),
                        esc(v)
                    ));
                }
            }
            for s in &p.sources {
                if s.case == Some(c.id) {
                    x.push_str(&format!(
                        "      <SourceRef targetGUID=\"{}\"/>\n",
                        g(K_SOURCE, s.id)
                    ));
                }
            }
            x.push_str("    </Case>\n");
        }
        x.push_str("  </Cases>\n");
    }
    // Sources with their coded selections.
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    x.push_str("  <Sources>\n");
    for s in &p.sources {
        let sg = g(K_SOURCE, s.id);
        let notes = |x: &mut String, pad: &str| {
            for m in p.memos_on(MemoTarget::Source(s.id)) {
                x.push_str(&format!(
                    "{pad}<NoteRef targetGUID=\"{}\"/>\n",
                    g(K_NOTE, m.id)
                ));
            }
        };
        let media = media_of(s, project).filter(|_| s.has_regions());
        match s.kind {
            SourceKind::Pdf | SourceKind::Picture => {
                let tag = if s.kind == SourceKind::Pdf {
                    "PDFSource"
                } else {
                    "PictureSource"
                };
                let path = match &media {
                    Some((ext, bytes)) => {
                        let name = format!("{sg}.{ext}");
                        files.push((format!("sources/{name}"), bytes.clone()));
                        format!("internal://{name}")
                    }
                    None => s.path.clone().unwrap_or_default(),
                };
                x.push_str(&format!(
                    "    <{tag} guid=\"{sg}\" name=\"{}\" path=\"{}\"{}>\n",
                    esc(&s.name),
                    esc(&path),
                    when(&s.added)
                ));
                region_selections(p, s, &g, &mut x);
                if s.kind == SourceKind::Pdf {
                    let rg = g(K_REPR, s.id);
                    x.push_str(&format!(
                        "      <Representation guid=\"{rg}\" name=\"{}\" plainTextPath=\"internal://{rg}.txt\">\n",
                        esc(&s.name)
                    ));
                    text_selections(p, s, &g, &mut x, "        ");
                    x.push_str("      </Representation>\n");
                    files.push((format!("sources/{rg}.txt"), s.text.as_bytes().to_vec()));
                }
                notes(&mut x, "      ");
                x.push_str(&format!("    </{tag}>\n"));
            }
            _ => {
                x.push_str(&format!(
                    "    <TextSource guid=\"{sg}\" name=\"{}\" plainTextPath=\"internal://{sg}.txt\"{}>\n",
                    esc(&s.name),
                    when(&s.added)
                ));
                text_selections(p, s, &g, &mut x, "      ");
                notes(&mut x, "      ");
                x.push_str("    </TextSource>\n");
                files.push((format!("sources/{sg}.txt"), s.text.as_bytes().to_vec()));
            }
        }
    }
    x.push_str("  </Sources>\n");
    // Notes (memos, and links' notes).
    let link_notes: Vec<&crate::links::Link> =
        p.links.iter().filter(|l| !l.note.is_empty()).collect();
    if !p.memos.is_empty() || !link_notes.is_empty() {
        x.push_str("  <Notes>\n");
        for m in &p.memos {
            let mut title = m.title.clone();
            if let MemoTarget::Case(c) = m.target
                && let Some(case) = p.case(c)
            {
                title = if title.is_empty() {
                    case.name.clone()
                } else {
                    format!("{}: {title}", case.name)
                };
            }
            x.push_str(&format!(
                "    <Note guid=\"{}\" name=\"{}\" creatingUser=\"{}\"{}>\n      <PlainTextContent>{}</PlainTextContent>\n    </Note>\n",
                g(K_NOTE, m.id),
                esc(&title),
                g(K_USER, m.coder),
                when(&m.created),
                esc(&m.text)
            ));
        }
        for l in &link_notes {
            x.push_str(&format!(
                "    <Note guid=\"{}\" name=\"{}\" creatingUser=\"{}\"{}>\n      <PlainTextContent>{}</PlainTextContent>\n    </Note>\n",
                g(K_LINK_NOTE, l.id),
                esc(&crate::links::relation_label(&l.relation, crate::report::Lang::En)),
                g(K_USER, l.coder),
                when(&l.created),
                esc(&l.note)
            ));
        }
        x.push_str("  </Notes>\n");
    }
    links_sets_graphs(p, &g, &mut x, salt);
    if !p.description.is_empty() {
        x.push_str(&format!(
            "  <Description>{}</Description>\n",
            esc(&p.description)
        ));
    }
    x.push_str("</Project>\n");

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    zip.start_file("project.qde", opts)?;
    zip.write_all(x.as_bytes())?;
    for (name, bytes) in files {
        zip.start_file(name, opts)?;
        zip.write_all(&bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// `Links`, `Sets` and `Graphs`.
fn links_sets_graphs(p: &Project, g: &dyn Fn(u8, Id) -> String, x: &mut String, salt: u64) {
    if !p.links.is_empty() {
        x.push_str("  <Links>\n");
        for l in &p.links {
            let name = if l.relation.is_empty() {
                "see also".to_owned()
            } else {
                l.relation.clone()
            };
            let open = format!(
                "    <Link guid=\"{}\" name=\"{}\" direction=\"{}\" originGUID=\"{}\" targetGUID=\"{}\"",
                g(K_LINK, l.id),
                esc(&name),
                direction_name(l.direction),
                item_guid(g, l.from),
                item_guid(g, l.to)
            );
            if l.note.is_empty() {
                x.push_str(&format!("{open}/>\n"));
            } else {
                x.push_str(&format!(
                    "{open}>\n      <NoteRef targetGUID=\"{}\"/>\n    </Link>\n",
                    g(K_LINK_NOTE, l.id)
                ));
            }
        }
        x.push_str("  </Links>\n");
    }
    if !p.sets.is_empty() {
        x.push_str("  <Sets>\n");
        for s in &p.sets {
            x.push_str(&format!(
                "    <Set guid=\"{}\" name=\"{}\">\n",
                g(K_SET, s.id),
                esc(&s.name)
            ));
            let cases: Vec<&str> = s
                .members
                .iter()
                .filter_map(|m| match m {
                    Item::Case(c) => p.case(*c).map(|c| c.name.as_str()),
                    _ => None,
                })
                .collect();
            let mut desc = s.description.clone();
            if !cases.is_empty() {
                if !desc.is_empty() {
                    desc.push('\n');
                }
                desc.push_str(CASES_LINE);
                desc.push_str(&cases.join("; "));
            }
            if !desc.is_empty() {
                x.push_str(&format!(
                    "      <Description>{}</Description>\n",
                    esc(&desc)
                ));
            }
            for m in &s.members {
                if let Item::Source(src) = m {
                    x.push_str(&format!(
                        "      <MemberSource targetGUID=\"{}\"/>\n",
                        g(K_SOURCE, *src)
                    ));
                }
            }
            x.push_str("    </Set>\n");
        }
        x.push_str("  </Sets>\n");
    }
    if !p.maps.is_empty() {
        x.push_str("  <Graphs>\n");
        for m in &p.maps {
            let l = p.map_layout(m.id, crate::report::Lang::En);
            let ms = salt ^ u64::from(m.id).wrapping_mul(0x9e37_79b9);
            x.push_str(&format!(
                "    <Graph guid=\"{}\" name=\"{}\">\n",
                g(K_GRAPH, m.id),
                esc(&m.name)
            ));
            for (i, b) in l.boxes.iter().enumerate() {
                let shape = match b.item {
                    Item::Code(_) => "RoundedRectangle",
                    Item::Case(_) => "Ellipse",
                    _ => "Rectangle",
                };
                let color = b
                    .color
                    .as_deref()
                    .map(|c| format!(" color=\"{}\"", esc(c)))
                    .unwrap_or_default();
                x.push_str(&format!(
                    "      <Vertex guid=\"{}\" representedGUID=\"{}\" name=\"{}\" firstX=\"{:.0}\" firstY=\"{:.0}\" secondX=\"{:.0}\" secondY=\"{:.0}\" shape=\"{shape}\"{color}/>\n",
                    guid(ms, K_VERTEX, i as Id),
                    item_guid(g, b.item),
                    esc(&b.lines.join(" ")),
                    b.x,
                    b.y,
                    b.x + b.w,
                    b.y + b.h
                ));
            }
            for (i, e) in l.edges.iter().enumerate() {
                let (rep, style) = match e.kind {
                    crate::map::EdgeKind::Link(id) => {
                        (format!(" representedGUID=\"{}\"", g(K_LINK, id)), "solid")
                    }
                    k => (
                        String::new(),
                        if crate::map::edge_dash(k) == Some("2 3") {
                            "dotted"
                        } else if crate::map::edge_dash(k).is_some() {
                            "dashed"
                        } else {
                            "solid"
                        },
                    ),
                };
                let name = if e.label.is_empty() {
                    String::new()
                } else {
                    format!(" name=\"{}\"", esc(&e.label))
                };
                x.push_str(&format!(
                    "      <Edge guid=\"{}\"{rep}{name} sourceVertex=\"{}\" targetVertex=\"{}\" direction=\"{}\" lineStyle=\"{style}\"/>\n",
                    guid(ms, K_EDGE, i as Id),
                    guid(ms, K_VERTEX, e.from as Id),
                    guid(ms, K_VERTEX, e.to as Id),
                    direction_name(e.direction)
                ));
            }
            x.push_str("    </Graph>\n");
        }
        x.push_str("  </Graphs>\n");
    }
}

fn when(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!(" creationDateTime=\"{}\"", esc(s))
    }
}

/// A PDF's or picture's file (its extension and bytes), when it can be
/// read: its path resolved against the project's file.
fn media_of(s: &Source, project: Option<&Path>) -> Option<(String, Vec<u8>)> {
    let file = match project {
        Some(p) => crate::source_file(p, s)?,
        None => PathBuf::from(s.path.as_deref()?),
    };
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or(if s.kind == SourceKind::Pdf {
            "pdf"
        } else {
            "png"
        })
        .to_ascii_lowercase();
    Some((ext, std::fs::read(&file).ok()?))
}

/// The `PlainTextSelection`s of a source's text segments.
fn text_selections(
    p: &Project,
    s: &Source,
    g: &dyn Fn(u8, Id) -> String,
    x: &mut String,
    pad: &str,
) {
    let mut segs: Vec<_> = p
        .segments
        .iter()
        .filter(|x| x.source == s.id && x.is_text())
        .collect();
    segs.sort_by_key(|x| (x.start, x.end, x.id));
    for seg in segs {
        let name: String = s.slice(seg.range()).chars().take(60).collect();
        x.push_str(&format!(
            "{pad}<PlainTextSelection guid=\"{}\" name=\"{}\" startPosition=\"{}\" endPosition=\"{}\" creatingUser=\"{}\"{}>\n",
            g(K_SEL, seg.id),
            esc(name.trim()),
            char_pos(&s.text, seg.start),
            char_pos(&s.text, seg.end),
            g(K_USER, seg.coder),
            when(&seg.created)
        ));
        coding_xml(p, seg, g, x, pad);
        x.push_str(&format!("{pad}</PlainTextSelection>\n"));
    }
}

fn coding_xml(p: &Project, seg: &Segment, g: &dyn Fn(u8, Id) -> String, x: &mut String, pad: &str) {
    x.push_str(&format!(
        "{pad}  <Coding guid=\"{}\" creatingUser=\"{}\">\n{pad}    <CodeRef targetGUID=\"{}\"/>\n{pad}  </Coding>\n",
        g(K_CODING, seg.id),
        g(K_USER, seg.coder),
        g(K_CODE, seg.code)
    ));
    for m in p.memos_on(MemoTarget::Segment(seg.id)) {
        x.push_str(&format!(
            "{pad}  <NoteRef targetGUID=\"{}\"/>\n",
            g(K_NOTE, m.id)
        ));
    }
}

/// The size regions are fractions of: a PDF page's (points) or the
/// picture's (pixels).
fn size_of(s: &Source, page: usize) -> [f32; 2] {
    s.sizes
        .get(page)
        .copied()
        .filter(|v| v[0] > 0.0 && v[1] > 0.0)
        .unwrap_or(if s.kind == SourceKind::Pdf {
            [612.0, 792.0]
        } else {
            [1000.0, 1000.0]
        })
}

/// `PDFSelection`s (points from the page's bottom left, as REFI-QDA
/// says; pages from 0) or `PictureSelection`s (pixels from the top left)
/// of a source's regions.
fn region_selections(p: &Project, s: &Source, g: &dyn Fn(u8, Id) -> String, x: &mut String) {
    let mut segs: Vec<_> = p
        .segments
        .iter()
        .filter(|x| x.source == s.id && x.region.is_some())
        .collect();
    segs.sort_by_key(|x| x.id);
    for seg in segs {
        let Some(r) = seg.region else { continue };
        let [w, h] = size_of(s, r.page);
        let (x0, x1) = ((r.x * w).round(), ((r.x + r.w) * w).round());
        let (tag, page, y0, y1) = if s.kind == SourceKind::Pdf {
            (
                "PDFSelection",
                format!(" page=\"{}\"", r.page),
                ((1.0 - r.y - r.h) * h).round(),
                ((1.0 - r.y) * h).round(),
            )
        } else {
            (
                "PictureSelection",
                String::new(),
                (r.y * h).round(),
                ((r.y + r.h) * h).round(),
            )
        };
        x.push_str(&format!(
            "      <{tag} guid=\"{}\"{page} firstX=\"{x0}\" firstY=\"{y0}\" secondX=\"{x1}\" secondY=\"{y1}\" creatingUser=\"{}\"{}>\n",
            g(K_SEL, seg.id),
            g(K_USER, seg.coder),
            when(&seg.created)
        ));
        coding_xml(p, seg, g, x, "      ");
        x.push_str(&format!("      </{tag}>\n"));
    }
}

/// What an import skipped.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Imported {
    /// Sources that aren't text (PDF, pictures, audio, video).
    pub skipped_sources: usize,
    /// Selections in them, or outside their text.
    pub skipped_selections: usize,
    /// Shapes of graphs that stand for nothing in the project (free text
    /// boxes, pictures) and links or set members whose items didn't come
    /// in.
    #[serde(skip_serializing_if = "is_zero")]
    pub skipped_other: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn children<'a, 'i>(
    n: roxmltree::Node<'a, 'i>,
    name: &'static str,
) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
    n.children()
        .filter(move |c| c.is_element() && c.tag_name().name() == name)
}

fn text_of(n: Option<roxmltree::Node>) -> String {
    n.map(|n| {
        n.descendants()
            .filter(|d| d.is_text())
            .filter_map(|d| d.text())
            .collect::<String>()
    })
    .unwrap_or_default()
}

fn user(p: &Project, users: &HashMap<String, Id>, n: roxmltree::Node) -> Id {
    n.attribute("creatingUser")
        .and_then(|g| users.get(g).copied())
        .unwrap_or(p.coder)
}

/// Where a selection is.
enum Place {
    Text(std::ops::Range<usize>),
    Region(Region),
}

/// Code a selection's place with each of its codings; its notes go on
/// the first segment.
#[allow(clippy::too_many_arguments)]
fn apply_codings(
    p: &mut Project,
    sel: roxmltree::Node,
    source: Id,
    place: Place,
    codes: &HashMap<String, Id>,
    users: &HashMap<String, Id>,
    note_targets: &mut HashMap<String, MemoTarget>,
    items: &mut HashMap<String, Item>,
    out: &mut Imported,
) -> Result<()> {
    let mut first_seg = None;
    for coding in children(sel, "Coding") {
        let Some(code) = child(coding, "CodeRef")
            .and_then(|r| r.attribute("targetGUID"))
            .and_then(|g| codes.get(g).copied())
        else {
            continue;
        };
        let coder = user(p, users, coding);
        let seg = match &place {
            Place::Text(r) => p.apply_code_as(source, r.clone(), code, coder)?,
            Place::Region(r) => match p.apply_region_as(source, *r, code, coder) {
                Ok(s) => s,
                Err(_) => continue,
            },
        };
        if let Some(t) = sel.attribute("creationDateTime")
            && let Some(x) = p.segments.iter_mut().find(|x| x.id == seg)
        {
            x.created = t.to_owned();
        }
        if first_seg.is_none() {
            first_seg = Some(seg);
        }
    }
    if let Some(seg) = first_seg {
        if let Some(g) = sel.attribute("guid") {
            items.insert(g.to_owned(), Item::Segment(seg));
        }
        for r in children(sel, "NoteRef") {
            if let Some(t) = r.attribute("targetGUID") {
                note_targets.insert(t.to_owned(), MemoTarget::Segment(seg));
            }
        }
    } else {
        out.skipped_selections += 1;
    }
    Ok(())
}

/// Write a PDF or picture from a `.qdpx` into `dir` (named after its
/// source; an existing different file gets a number).
fn save_media(dir: &Path, name: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let clean: String = name
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_matches('.');
    let base = if clean.is_empty() { "source" } else { clean };
    for n in 1.. {
        let file = if n == 1 {
            dir.join(format!("{base}.{ext}"))
        } else {
            dir.join(format!("{base} ({n}).{ext}"))
        };
        match std::fs::read(&file) {
            Ok(old) if old == bytes => return Ok(file),
            Ok(_) => continue,
            Err(_) => {
                kantor_core::fsx::write_atomic(&file, bytes)?;
                return Ok(file);
            }
        }
    }
    unreachable!()
}

/// Read a `.qdpx` (or a bare `project.qde`) into a new project; its PDFs
/// and pictures are skipped (counted).
pub fn import(bytes: &[u8], coder: &str) -> Result<(Project, Imported)> {
    import_with_media(bytes, coder, None)
}

/// [`import`], writing the `.qdpx`'s PDFs and pictures into `media_dir`
/// (their sources point there). Without a folder they still come in
/// (coding, text) but have no file to show.
pub fn import_with_media(
    bytes: &[u8],
    coder: &str,
    media_dir: Option<&Path>,
) -> Result<(Project, Imported)> {
    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    let qde: String = if bytes.starts_with(b"PK") {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).context("not a .qdpx file")?;
        let mut qde = None;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i)?;
            if f.is_dir() {
                continue;
            }
            let name = f.name().unwrap_or_default().into_owned();
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            if name.to_ascii_lowercase().ends_with(".qde") {
                qde = Some(crate::import::decode(&buf));
            } else {
                // Sources are addressed by file name (internal://name).
                let base = name.rsplit('/').next().unwrap_or(&name).to_owned();
                files.insert(base, buf);
            }
        }
        qde.context("the .qdpx has no project.qde")?
    } else {
        crate::import::decode(bytes)
    };
    let doc = roxmltree::Document::parse(&qde).context("project.qde isn't valid XML")?;
    let root = doc.root_element();
    if root.tag_name().name() != "Project" {
        bail!("not a REFI-QDA project");
    }
    let name = root.attribute("name").unwrap_or("Project");
    let mut p = Project::new(name, coder);
    p.coders.clear();
    p.coder = 0;
    if let Some(c) = root.attribute("creationDateTime") {
        p.created = c.to_owned();
    }
    p.description = text_of(child(root, "Description"));
    let mut out = Imported::default();
    // Users.
    let mut users: HashMap<String, Id> = HashMap::new();
    if let Some(us) = child(root, "Users") {
        for u in children(us, "User") {
            let id = p.add_coder(u.attribute("name").unwrap_or("Coder"));
            users.insert(u.attribute("guid").unwrap_or("").to_owned(), id);
        }
    }
    p.coder = p.add_coder(coder);
    // Codes.
    let mut codes: HashMap<String, Id> = HashMap::new();
    let mut note_targets: HashMap<String, MemoTarget> = HashMap::new();
    fn read_codes(
        p: &mut Project,
        n: roxmltree::Node,
        parent: Option<Id>,
        codes: &mut HashMap<String, Id>,
        notes: &mut HashMap<String, MemoTarget>,
    ) -> Result<()> {
        for c in children(n, "Code") {
            let mut name = c.attribute("name").unwrap_or("Code").trim().to_owned();
            if name.is_empty() {
                name = "Code".into();
            }
            // Two codes of one name under one parent: number the second.
            let mut unique = name.clone();
            let mut k = 2;
            while p.codes.iter().any(|x| {
                x.parent == parent && crate::model::fold(&x.name) == crate::model::fold(&unique)
            }) {
                unique = format!("{name} ({k})");
                k += 1;
            }
            let id = p.add_code(&unique, parent)?;
            if let Some(col) = c.attribute("color") {
                let _ = p.set_code_color(id, col);
            }
            p.set_code_description(id, &text_of(child(c, "Description")))?;
            for r in children(c, "NoteRef") {
                if let Some(t) = r.attribute("targetGUID") {
                    notes.insert(t.to_owned(), MemoTarget::Code(id));
                }
            }
            codes.insert(c.attribute("guid").unwrap_or("").to_owned(), id);
            read_codes(p, c, Some(id), codes, notes)?;
        }
        Ok(())
    }
    if let Some(cb) = child(root, "CodeBook")
        && let Some(cs) = child(cb, "Codes")
    {
        read_codes(&mut p, cs, None, &mut codes, &mut note_targets)?;
    }
    // Variables.
    let mut vars: HashMap<String, String> = HashMap::new();
    if let Some(vs) = child(root, "Variables") {
        for v in children(vs, "Variable") {
            let name = v.attribute("name").unwrap_or("").trim().to_owned();
            if !name.is_empty() {
                if !p.attributes.contains(&name) {
                    p.attributes.push(name.clone());
                }
                vars.insert(v.attribute("guid").unwrap_or("").to_owned(), name);
            }
        }
    }
    // Items by GUID (links, sets and graphs refer to them).
    let mut items: HashMap<String, Item> = codes
        .iter()
        .map(|(g, &c)| (g.clone(), Item::Code(c)))
        .collect();
    // Sources.
    let mut sources: HashMap<String, Id> = HashMap::new();
    if let Some(ss) = child(root, "Sources") {
        for s in ss.children().filter(|c| c.is_element()) {
            let kind = match s.tag_name().name() {
                "TextSource" => SourceKind::Text,
                "PDFSource" => SourceKind::Pdf,
                "PictureSource" => SourceKind::Picture,
                _ => {
                    out.skipped_sources += 1;
                    out.skipped_selections += s
                        .descendants()
                        .filter(|d| d.is_element() && d.tag_name().name().ends_with("Selection"))
                        .count();
                    continue;
                }
            };
            let sg = s.attribute("guid").unwrap_or("").to_owned();
            let name = s.attribute("name").unwrap_or("Transcript");
            // The PDF or picture inside the .qdpx.
            let media: Option<(String, &Vec<u8>)> = (kind != SourceKind::Text)
                .then(|| s.attribute("path").unwrap_or(""))
                .and_then(|path| {
                    let file = path.rsplit('/').next().unwrap_or(path);
                    let ext = file.rsplit_once('.').map(|x| x.1.to_ascii_lowercase())?;
                    files.get(file).map(|b| (ext, b))
                });
            let text_node = match kind {
                SourceKind::Pdf => child(s, "Representation"),
                SourceKind::Picture => None,
                _ => Some(s),
            };
            let mut text = match text_node {
                Some(n) => match child(n, "PlainTextContent") {
                    Some(c) => Some(text_of(Some(c))),
                    None => {
                        let path = n.attribute("plainTextPath").unwrap_or("");
                        let file = path.rsplit('/').next().unwrap_or(path);
                        files.get(file).map(|b| crate::import::decode(b))
                    }
                },
                None => None,
            };
            let (mut pages, mut sizes) = (Vec::new(), Vec::new());
            match (kind, &media) {
                (SourceKind::Pdf, Some((_, bytes))) => {
                    if let Ok(r) = crate::import::read_pdf((*bytes).clone()) {
                        if text
                            .as_ref()
                            .is_none_or(|t| t.trim().is_empty() || *t == r.text)
                        {
                            text = Some(r.text);
                            pages = r.pages;
                        }
                        sizes = r.sizes;
                    }
                }
                (SourceKind::Picture, Some((_, bytes))) => {
                    if let Ok(sz) = imagesize::blob_size(bytes) {
                        sizes.push([sz.width as f32, sz.height as f32]);
                    }
                }
                _ => {}
            }
            let usable = match kind {
                SourceKind::Picture => !sizes.is_empty(),
                SourceKind::Pdf => text.is_some() || !sizes.is_empty(),
                _ => text.is_some(),
            };
            if !usable {
                out.skipped_sources += 1;
                out.skipped_selections += s
                    .descendants()
                    .filter(|d| d.is_element() && d.tag_name().name().ends_with("Selection"))
                    .count();
                continue;
            }
            // Keep the text as exchanged (positions count its characters),
            // only line ends made `\n`.
            let text = text
                .unwrap_or_default()
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            let id = p.add_source(name, kind, text.clone());
            let path = match (media_dir, &media) {
                (Some(dir), Some((ext, bytes))) => save_media(dir, name, ext, bytes).ok(),
                _ => None,
            };
            if let Some(x) = p.sources.iter_mut().find(|x| x.id == id) {
                x.pages = pages;
                x.sizes = sizes.clone();
                x.path = path.map(|f| f.to_string_lossy().into_owned());
            }
            sources.insert(sg, id);
            for r in children(s, "NoteRef") {
                if let Some(t) = r.attribute("targetGUID") {
                    note_targets.insert(t.to_owned(), MemoTarget::Source(id));
                }
            }
            for sel in text_node
                .into_iter()
                .flat_map(|n| children(n, "PlainTextSelection"))
            {
                let (Some(a), Some(b)) = (
                    sel.attribute("startPosition")
                        .and_then(|v| v.parse::<usize>().ok()),
                    sel.attribute("endPosition")
                        .and_then(|v| v.parse::<usize>().ok()),
                ) else {
                    out.skipped_selections += 1;
                    continue;
                };
                let (a, b) = (byte_pos(&text, a.min(b)), byte_pos(&text, a.max(b)));
                if a >= b {
                    out.skipped_selections += 1;
                    continue;
                }
                apply_codings(
                    &mut p,
                    sel,
                    id,
                    Place::Text(a..b),
                    &codes,
                    &users,
                    &mut note_targets,
                    &mut items,
                    &mut out,
                )?;
            }
            for sel in s.children().filter(|c| {
                c.is_element() && matches!(c.tag_name().name(), "PDFSelection" | "PictureSelection")
            }) {
                let num = |k: &str| sel.attribute(k).and_then(|v| v.trim().parse::<f64>().ok());
                let (Some(x0), Some(y0), Some(x1), Some(y1)) =
                    (num("firstX"), num("firstY"), num("secondX"), num("secondY"))
                else {
                    out.skipped_selections += 1;
                    continue;
                };
                let page = num("page").map_or(0, |v| v.max(0.0) as usize);
                let Some(&[w, h]) = sizes.get(page) else {
                    out.skipped_selections += 1;
                    continue;
                };
                let (w, h) = (f64::from(w), f64::from(h));
                let (xa, xb) = (x0.min(x1) / w, x0.max(x1) / w);
                let (ya, yb) = if kind == SourceKind::Pdf {
                    // Points from the bottom left.
                    (1.0 - y0.max(y1) / h, 1.0 - y0.min(y1) / h)
                } else {
                    (y0.min(y1) / h, y0.max(y1) / h)
                };
                let r = Region {
                    page,
                    x: xa as f32,
                    y: ya as f32,
                    w: (xb - xa) as f32,
                    h: (yb - ya) as f32,
                };
                apply_codings(
                    &mut p,
                    sel,
                    id,
                    Place::Region(r),
                    &codes,
                    &users,
                    &mut note_targets,
                    &mut items,
                    &mut out,
                )?;
            }
        }
    }
    // Cases.
    if let Some(cs) = child(root, "Cases") {
        for c in children(cs, "Case") {
            let id = p.case_named(c.attribute("name").unwrap_or("Case"));
            if let Some(g) = c.attribute("guid") {
                items.insert(g.to_owned(), Item::Case(id));
            }
            for vv in children(c, "VariableValue") {
                let Some(var) = child(vv, "VariableRef")
                    .and_then(|r| r.attribute("targetGUID"))
                    .and_then(|g| vars.get(g))
                    .cloned()
                else {
                    continue;
                };
                let value = vv
                    .children()
                    .filter(|x| x.is_element() && x.tag_name().name().ends_with("Value"))
                    .map(|x| text_of(Some(x)))
                    .find(|v| !v.trim().is_empty())
                    .unwrap_or_default();
                if !value.is_empty() {
                    p.set_attr(id, &var, &value)?;
                }
            }
            for r in children(c, "SourceRef") {
                if let Some(&src) = r.attribute("targetGUID").and_then(|g| sources.get(g)) {
                    p.set_source_case(src, Some(id))?;
                }
            }
        }
    }
    for (g, &s) in &sources {
        items.insert(g.clone(), Item::Source(s));
    }
    // Notes that are links' notes.
    let mut link_notes: HashMap<String, String> = HashMap::new();
    if let Some(ls) = child(root, "Links") {
        for l in children(ls, "Link") {
            for r in children(l, "NoteRef") {
                if let Some(t) = r.attribute("targetGUID") {
                    link_notes.insert(t.to_owned(), String::new());
                }
            }
        }
    }
    // Notes.
    if let Some(ns) = child(root, "Notes") {
        for n in children(ns, "Note") {
            let g = n.attribute("guid").unwrap_or("");
            if let Some(slot) = link_notes.get_mut(g) {
                *slot = text_of(child(n, "PlainTextContent"));
                continue;
            }
            let target = note_targets.get(g).copied().unwrap_or(MemoTarget::Project);
            let text = text_of(child(n, "PlainTextContent"));
            let id = p.add_memo(target, n.attribute("name").unwrap_or(""), &text);
            items.insert(g.to_owned(), Item::Memo(id));
            let coder = user(&p, &users, n);
            if let Some(m) = p.memos.iter_mut().find(|m| m.id == id) {
                m.coder = coder;
                if let Some(t) = n.attribute("creationDateTime") {
                    m.created = t.to_owned();
                }
            }
        }
    }
    import_links_sets_graphs(&mut p, root, &items, &link_notes, &users, &mut out)?;
    Ok((p, out))
}

/// `Links`, `Sets` and `Graphs` of a project.qde.
fn import_links_sets_graphs(
    p: &mut Project,
    root: roxmltree::Node,
    items: &HashMap<String, Item>,
    link_notes: &HashMap<String, String>,
    users: &HashMap<String, Id>,
    out: &mut Imported,
) -> Result<()> {
    let item = |n: roxmltree::Node, k: &str| n.attribute(k).and_then(|g| items.get(g).copied());
    let mut links: HashMap<String, Id> = HashMap::new();
    if let Some(ls) = child(root, "Links") {
        for l in children(ls, "Link") {
            let (Some(a), Some(b)) = (item(l, "originGUID"), item(l, "targetGUID")) else {
                out.skipped_other += 1;
                continue;
            };
            let note: String = children(l, "NoteRef")
                .filter_map(|r| r.attribute("targetGUID"))
                .filter_map(|t| link_notes.get(t))
                .cloned()
                .collect::<Vec<_>>()
                .join("\n\n");
            let relation = l.attribute("name").unwrap_or("").trim();
            let relation = if relation.eq_ignore_ascii_case("see also") {
                ""
            } else {
                relation
            };
            let Ok(id) = p.add_link(a, b, relation, &note) else {
                out.skipped_other += 1;
                continue;
            };
            let dir = match l.attribute("direction") {
                Some("Bidirectional") => Some(Direction::Both),
                Some("Associative") => Some(Direction::None),
                Some("OneWay") => Some(Direction::OneWay),
                _ => None,
            };
            let coder = user(p, users, l);
            if let Some(x) = p.links.iter_mut().find(|x| x.id == id) {
                if let Some(d) = dir {
                    x.direction = d;
                }
                x.coder = coder;
            }
            if let Some(g) = l.attribute("guid") {
                links.insert(g.to_owned(), id);
            }
        }
    }
    if let Some(ss) = child(root, "Sets") {
        for s in children(ss, "Set") {
            let name = s.attribute("name").unwrap_or("Set").trim();
            let mut unique = if name.is_empty() {
                "Set".to_owned()
            } else {
                name.to_owned()
            };
            let mut k = 2;
            while p.find_set(&unique).is_some() {
                unique = format!("{name} ({k})");
                k += 1;
            }
            let id = p.add_set(&unique)?;
            let mut members: Vec<Item> = Vec::new();
            let mut desc: Vec<String> = Vec::new();
            for line in text_of(child(s, "Description")).lines() {
                match line.strip_prefix(CASES_LINE) {
                    Some(names) => {
                        for n in names.split(';') {
                            match p.find_case(n) {
                                Some(c) => members.push(Item::Case(c)),
                                None if !n.trim().is_empty() => out.skipped_other += 1,
                                None => {}
                            }
                        }
                    }
                    None => desc.push(line.to_owned()),
                }
            }
            for m in s.children().filter(|c| c.is_element()) {
                match (m.tag_name().name(), item(m, "targetGUID")) {
                    ("MemberSource", Some(i @ Item::Source(_))) => members.push(i),
                    ("MemberSource" | "MemberCode" | "MemberNote", _) => out.skipped_other += 1,
                    _ => {}
                }
            }
            p.add_to_set(id, &members)?;
            if let Some(x) = p.sets.iter_mut().find(|x| x.id == id) {
                x.description = desc.join("\n").trim().to_owned();
            }
        }
    }
    let ours = root.attribute("origin") == Some("Kantor");
    if let Some(gs) = child(root, "Graphs") {
        for gr in children(gs, "Graph") {
            let name = gr.attribute("name").unwrap_or("Map").trim();
            let mut unique = if name.is_empty() {
                "Map".to_owned()
            } else {
                name.to_owned()
            };
            let mut k = 2;
            while p.find_map(&unique).is_some() {
                unique = format!("{name} ({k})");
                k += 1;
            }
            let map = p.add_map(&unique)?;
            let mut vertices: HashMap<String, Item> = HashMap::new();
            for v in children(gr, "Vertex") {
                let Some(i) = item(v, "representedGUID") else {
                    out.skipped_other += 1;
                    continue;
                };
                let num = |k: &str| v.attribute(k).and_then(|x| x.trim().parse::<f32>().ok());
                let (x0, y0) = (num("firstX").unwrap_or(0.0), num("firstY").unwrap_or(0.0));
                let (x1, y1) = (num("secondX").unwrap_or(x0), num("secondY").unwrap_or(y0));
                p.map_add(
                    map,
                    i,
                    Some([((x0 + x1) / 2.0).round(), ((y0 + y1) / 2.0).round()]),
                )?;
                if let Some(g) = v.attribute("guid") {
                    vertices.insert(g.to_owned(), i);
                }
            }
            // Edges standing for links are the links; an edge another
            // program drew between two items becomes a link (Kantor's
            // own other lines are drawn from the project again).
            for e in children(gr, "Edge") {
                if e.attribute("representedGUID")
                    .is_some_and(|g| links.contains_key(g))
                    || ours
                {
                    continue;
                }
                let ends = (
                    e.attribute("sourceVertex").and_then(|g| vertices.get(g)),
                    e.attribute("targetVertex").and_then(|g| vertices.get(g)),
                );
                let (Some(&a), Some(&b)) = ends else {
                    out.skipped_other += 1;
                    continue;
                };
                let rel = e.attribute("name").unwrap_or("");
                if p.add_link(a, b, rel, "").is_err() {
                    out.skipped_other += 1;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_are_well_formed_and_stable() {
        let a = guid(7, K_CODE, 3);
        assert_eq!(a, guid(7, K_CODE, 3));
        assert_ne!(a, guid(7, K_CODE, 4));
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
        assert!(matches!(&a[19..20], "8" | "9" | "a" | "b"));
    }

    #[test]
    fn round_trip_keeps_codes_segments_cases_and_memos() {
        let mut p = Project::new("Skripsi", "Ani");
        let text = "Peneliti: Bagaimana rasanya?\nInforman: Capek — “beban kerja” berat sekali.";
        let s = p.add_source("Wawancara 1", SourceKind::Text, text.into());
        let case = p.case_named("Informan 1");
        p.set_attr(case, "Jenis kelamin", "Perempuan").unwrap();
        p.set_source_case(s, Some(case)).unwrap();
        let theme = p.add_code("Tekanan", None).unwrap();
        let code = p.add_code("Beban & tuntutan", Some(theme)).unwrap();
        p.set_code_description(code, "Tugas <terlalu> banyak")
            .unwrap();
        let a = text.find("“beban").unwrap();
        let b = text.find(" berat").unwrap();
        let seg = p.apply_code(s, a..b, code).unwrap();
        p.add_memo(MemoTarget::Segment(seg), "Catatan", "Kata kunci informan");
        p.add_memo(MemoTarget::Code(theme), "Tema", "Muncul di semua wawancara");
        let bytes = export(&p).unwrap();
        let (q, skipped) = import(&bytes, "Ani").unwrap();
        assert_eq!(skipped, Imported::default());
        assert_eq!(q.sources[0].text.as_ref(), text);
        let code2 = q.find_code("Tekanan/Beban & tuntutan").unwrap();
        assert_eq!(q.code(code2).unwrap().description, "Tugas <terlalu> banyak");
        let seg2 = &q.segments[0];
        assert_eq!(&q.sources[0].text[seg2.range()], "“beban kerja”");
        assert_eq!(q.coder_name(seg2.coder), "Ani");
        let c = q.case(q.sources[0].case.unwrap()).unwrap();
        assert_eq!(c.attrs["Jenis kelamin"], "Perempuan");
        assert_eq!(q.memos_on(MemoTarget::Segment(seg2.id)).len(), 1);
        assert_eq!(
            q.memos_on(MemoTarget::Code(q.find_code("Tekanan").unwrap()))
                .len(),
            1
        );
        // Exporting again gives the same file.
        assert_eq!(export(&p).unwrap(), bytes);
    }

    #[test]
    fn links_sets_and_maps_round_trip() {
        let mut p = Project::new("Skripsi", "Ani");
        let text = "Sinyal sering putus.\nDosen membantu.";
        let s = p.add_source("Wawancara Rara", SourceKind::Text, text.into());
        let s2 = p.add_source("Bimo", SourceKind::Text, "Saya senang.".into());
        let rara = p.case_named("Rara");
        p.set_source_case(s, Some(rara)).unwrap();
        let k = p.add_code("Hambatan", None).unwrap();
        let d = p.add_code("Dukungan", None).unwrap();
        let a = p.apply_code(s, 0..20, k).unwrap();
        let b = p.apply_code(s, 21..36, d).unwrap();
        p.add_link(
            Item::Segment(a),
            Item::Segment(b),
            "contradicts",
            "dua sisi",
        )
        .unwrap();
        p.add_link(Item::Code(k), Item::Code(d), "", "").unwrap();
        let memo = p.add_memo(MemoTarget::Project, "Ide", "Jaringan");
        p.add_link(Item::Memo(memo), Item::Code(k), "", "").unwrap();
        let set = p.add_set("Mahasiswa").unwrap();
        p.add_to_set(set, &[Item::Source(s2), Item::Case(rara)])
            .unwrap();
        let map = p.add_map("Model").unwrap();
        p.map_add_related(map, Item::Code(k)).unwrap();
        let bytes = export(&p).unwrap();
        let qde = {
            let mut z = zip::ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
            let mut s = String::new();
            z.by_name("project.qde")
                .unwrap()
                .read_to_string(&mut s)
                .unwrap();
            s
        };
        // The standard's element order: Notes, Links, Sets, Graphs.
        let at = |t: &str| qde.find(t).unwrap_or_else(|| panic!("{t}"));
        assert!(at("<Notes>") < at("<Links>") && at("<Links>") < at("<Sets>"));
        assert!(at("<Sets>") < at("<Graphs>"));
        assert!(qde.contains("direction=\"Bidirectional\""));
        let (q, skipped) = import(&bytes, "Ani").unwrap();
        assert_eq!(skipped, Imported::default());
        assert_eq!(q.links.len(), 3);
        let seg_link = q
            .links
            .iter()
            .find(|l| l.relation == "contradicts")
            .unwrap();
        assert_eq!(seg_link.note, "dua sisi");
        assert_eq!(seg_link.direction, Direction::Both);
        assert!(matches!(seg_link.from, Item::Segment(_)));
        // The link's note isn't a memo.
        assert_eq!(q.memos.len(), 1);
        let qs = &q.sets[0];
        assert_eq!(qs.name, "Mahasiswa");
        assert_eq!(qs.members.len(), 2);
        assert!(qs.description.is_empty());
        let qm = &q.maps[0];
        assert_eq!(qm.nodes.len(), p.maps[0].nodes.len());
        let (orig, back) = (&p.maps[0].nodes[0], &qm.nodes[0]);
        assert!((orig.x - back.x).abs() <= 1.0 && (orig.y - back.y).abs() <= 1.0);
        // Exporting what came in gives the same links again (no lines
        // made into links).
        let (r, _) = import(&export(&q).unwrap(), "Ani").unwrap();
        assert_eq!(r.links.len(), 3);
    }

    /// A PNG header of `w` × `h` pixels (enough for its size to be read).
    pub(crate) fn png(w: u32, h: u32) -> Vec<u8> {
        let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
        v.extend(13u32.to_be_bytes());
        v.extend(b"IHDR");
        v.extend(w.to_be_bytes());
        v.extend(h.to_be_bytes());
        v.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        v
    }

    #[test]
    fn pdfs_and_pictures_round_trip_with_regions() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("Notulen.pdf");
        std::fs::write(&pdf, kantor_pdf::testing::sample_pdf(2)).unwrap();
        let pic = dir.path().join("Foto kelas.png");
        std::fs::write(&pic, png(40, 20)).unwrap();
        let mut p = Project::new("P", "Ani");
        let a = p.import_file(&pdf, false).unwrap();
        let b = p.import_file(&pic, false).unwrap();
        let src = p.source(a).unwrap().clone();
        assert_eq!(src.kind, SourceKind::Pdf);
        assert_eq!(src.text.as_ref(), "Page 1\nPage 2");
        assert_eq!(src.pages, [0, 7]);
        assert_eq!(src.sizes.len(), 2);
        assert_eq!(p.source(b).unwrap().sizes, [[40.0, 20.0]]);
        let k = p.add_code("Bukti", None).unwrap();
        let seg = p.apply_code(a, 7..13, k).unwrap();
        assert_eq!(p.quote(p.segment(seg).unwrap()).page, Some(2));
        let r1 = Region {
            page: 1,
            x: 0.1,
            y: 0.2,
            w: 0.5,
            h: 0.25,
        };
        let ra = p.apply_region(a, r1, k).unwrap();
        assert_eq!(p.quote(p.segment(ra).unwrap()).page, Some(2));
        p.apply_region(
            b,
            Region {
                page: 0,
                x: 0.25,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
            k,
        )
        .unwrap();
        assert!(p.apply_region(a, Region { page: 5, ..r1 }, k).is_err());
        let bytes = export_from(&p, Some(&dir.path().join("p.kqual"))).unwrap();
        let media = dir.path().join("media");
        let (q, skipped) = import_with_media(&bytes, "Ani", Some(&media)).unwrap();
        assert_eq!(skipped, Imported::default());
        assert_eq!(q.sources[0].kind, SourceKind::Pdf);
        assert_eq!(q.sources[0].text.as_ref(), "Page 1\nPage 2");
        assert_eq!(q.sources[0].pages, [0, 7]);
        assert_eq!(q.sources[1].kind, SourceKind::Picture);
        assert!(std::path::Path::new(q.sources[1].path.as_deref().unwrap()).exists());
        let text_seg = q.segments.iter().find(|s| s.is_text()).unwrap();
        assert_eq!(&q.sources[0].text[text_seg.range()], "Page 2");
        let pdf_region = q
            .segments
            .iter()
            .find(|s| s.source == q.sources[0].id && s.region.is_some())
            .unwrap()
            .region
            .unwrap();
        assert_eq!(pdf_region.page, 1);
        assert!((pdf_region.x - 0.1).abs() < 0.005, "{pdf_region:?}");
        assert!((pdf_region.y - 0.2).abs() < 0.005, "{pdf_region:?}");
        assert!((pdf_region.h - 0.25).abs() < 0.005, "{pdf_region:?}");
        let pic_region = q
            .segments
            .iter()
            .find(|s| s.source == q.sources[1].id)
            .unwrap()
            .region
            .unwrap();
        assert_eq!((pic_region.x, pic_region.y, pic_region.w), (0.25, 0.5, 0.5));
        // Without a folder the picture still comes in, without a file.
        let (r, _) = import(&bytes, "Ani").unwrap();
        assert_eq!(r.segments.len(), 3);
        assert!(r.sources[1].path.is_none());
    }
}
