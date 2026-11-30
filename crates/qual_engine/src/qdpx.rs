//! REFI-QDA project exchange (`.qdpx`): the open standard NVivo,
//! ATLAS.ti, MAXQDA, QDA Miner and Taguette read and write. A `.qdpx` is
//! a zip holding `project.qde` (XML in `urn:QDA-XML:project:1.0`) and the
//! sources' plain text under `sources/`.
//!
//! What is exchanged: coders (users), the code tree with colours and
//! descriptions, case attributes (variables), cases and their
//! transcripts, text sources, coded selections (character positions) and
//! memos (notes) on the project, codes, transcripts and segments. Memos
//! on cases go as project notes named after the case. Other source kinds
//! in a `.qdpx` (PDF, pictures, audio) are skipped and counted.

use std::collections::HashMap;
use std::io::{Cursor, Read as _, Write as _};

use anyhow::{Context as _, Result, bail};

use crate::model::{Id, MemoTarget, Project, SourceKind, fingerprint};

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

/// The project as a `.qdpx` file.
pub fn export(p: &Project) -> Result<Vec<u8>> {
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
    let when = |s: &str| {
        if s.is_empty() {
            String::new()
        } else {
            format!(" creationDateTime=\"{}\"", esc(s))
        }
    };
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
    let mut files: Vec<(String, String)> = Vec::new();
    x.push_str("  <Sources>\n");
    for s in &p.sources {
        let sg = g(K_SOURCE, s.id);
        x.push_str(&format!(
            "    <TextSource guid=\"{sg}\" name=\"{}\" plainTextPath=\"internal://{sg}.txt\"{}>\n",
            esc(&s.name),
            when(&s.added)
        ));
        let mut segs: Vec<_> = p.segments.iter().filter(|x| x.source == s.id).collect();
        segs.sort_by_key(|x| (x.start, x.end, x.id));
        for seg in segs {
            let name: String = s.slice(seg.range()).chars().take(60).collect();
            x.push_str(&format!(
                "      <PlainTextSelection guid=\"{}\" name=\"{}\" startPosition=\"{}\" endPosition=\"{}\" creatingUser=\"{}\"{}>\n",
                g(K_SEL, seg.id),
                esc(name.trim()),
                char_pos(&s.text, seg.start),
                char_pos(&s.text, seg.end),
                g(K_USER, seg.coder),
                when(&seg.created)
            ));
            x.push_str(&format!(
                "        <Coding guid=\"{}\" creatingUser=\"{}\">\n          <CodeRef targetGUID=\"{}\"/>\n        </Coding>\n",
                g(K_CODING, seg.id),
                g(K_USER, seg.coder),
                g(K_CODE, seg.code)
            ));
            for m in p.memos_on(MemoTarget::Segment(seg.id)) {
                x.push_str(&format!(
                    "        <NoteRef targetGUID=\"{}\"/>\n",
                    g(K_NOTE, m.id)
                ));
            }
            x.push_str("      </PlainTextSelection>\n");
        }
        for m in p.memos_on(MemoTarget::Source(s.id)) {
            x.push_str(&format!(
                "      <NoteRef targetGUID=\"{}\"/>\n",
                g(K_NOTE, m.id)
            ));
        }
        x.push_str("    </TextSource>\n");
        files.push((format!("sources/{sg}.txt"), s.text.to_string()));
    }
    x.push_str("  </Sources>\n");
    // Notes (memos).
    if !p.memos.is_empty() {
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
        x.push_str("  </Notes>\n");
    }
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
    for (name, text) in files {
        zip.start_file(name, opts)?;
        zip.write_all(text.as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
}

/// What an import skipped.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Imported {
    /// Sources that aren't text (PDF, pictures, audio, video).
    pub skipped_sources: usize,
    /// Selections in them, or outside their text.
    pub skipped_selections: usize,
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

/// Read a `.qdpx` (or a bare `project.qde`) into a new project.
pub fn import(bytes: &[u8], coder: &str) -> Result<(Project, Imported)> {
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
    let user = |p: &Project, n: roxmltree::Node| -> Id {
        n.attribute("creatingUser")
            .and_then(|g| users.get(g).copied())
            .unwrap_or(p.coder)
    };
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
    // Sources.
    let mut sources: HashMap<String, Id> = HashMap::new();
    if let Some(ss) = child(root, "Sources") {
        for s in ss.children().filter(|c| c.is_element()) {
            if s.tag_name().name() != "TextSource" {
                out.skipped_sources += 1;
                out.skipped_selections += s
                    .descendants()
                    .filter(|d| d.is_element() && d.tag_name().name().ends_with("Selection"))
                    .count();
                continue;
            }
            let sg = s.attribute("guid").unwrap_or("").to_owned();
            let text = if let Some(c) = child(s, "PlainTextContent") {
                text_of(Some(c))
            } else {
                let path = s.attribute("plainTextPath").unwrap_or("");
                let file = path.rsplit('/').next().unwrap_or(path);
                match files.get(file) {
                    Some(b) => crate::import::decode(b),
                    None => {
                        out.skipped_sources += 1;
                        continue;
                    }
                }
            };
            // Keep the text as exchanged (positions count its characters),
            // only line ends made `\n`.
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            let id = p.add_source(
                s.attribute("name").unwrap_or("Transcript"),
                SourceKind::Text,
                text.clone(),
            );
            sources.insert(sg, id);
            for r in children(s, "NoteRef") {
                if let Some(t) = r.attribute("targetGUID") {
                    note_targets.insert(t.to_owned(), MemoTarget::Source(id));
                }
            }
            for sel in children(s, "PlainTextSelection") {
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
                let mut first_seg = None;
                for coding in children(sel, "Coding") {
                    let Some(code) = child(coding, "CodeRef")
                        .and_then(|r| r.attribute("targetGUID"))
                        .and_then(|g| codes.get(g).copied())
                    else {
                        continue;
                    };
                    let coder = user(&p, coding);
                    let seg = p.apply_code_as(id, a..b, code, coder)?;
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
                    for r in children(sel, "NoteRef") {
                        if let Some(t) = r.attribute("targetGUID") {
                            note_targets.insert(t.to_owned(), MemoTarget::Segment(seg));
                        }
                    }
                } else {
                    out.skipped_selections += 1;
                }
            }
        }
    }
    // Cases.
    if let Some(cs) = child(root, "Cases") {
        for c in children(cs, "Case") {
            let id = p.case_named(c.attribute("name").unwrap_or("Case"));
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
    // Notes.
    if let Some(ns) = child(root, "Notes") {
        for n in children(ns, "Note") {
            let g = n.attribute("guid").unwrap_or("");
            let target = note_targets.get(g).copied().unwrap_or(MemoTarget::Project);
            let text = text_of(child(n, "PlainTextContent"));
            let id = p.add_memo(target, n.attribute("name").unwrap_or(""), &text);
            let coder = user(&p, n);
            if let Some(m) = p.memos.iter_mut().find(|m| m.id == id) {
                m.coder = coder;
                if let Some(t) = n.attribute("creationDateTime") {
                    m.created = t.to_owned();
                }
            }
        }
    }
    Ok((p, out))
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
}
