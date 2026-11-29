//! The identity Kantor writes into every package it saves (ADR 0010 §1).
//!
//! Two places, both standard OOXML that Office keeps and ignores:
//!
//! * **Custom document properties** (`docProps/custom.xml`):
//!   `KantorDocumentId` (the lineage), `KantorVersion` (this version),
//!   `KantorParentVersion` (the version it was saved from).
//! * **A custom XML part** (`customXml/itemN.xml` with its `itemPropsN.xml`,
//!   linked from the main part), holding the last [`MAX_CHAIN`] versions:
//!
//! ```xml
//! <history xmlns="https://kantor.paparanai.id/2026/history" document="…">
//!   <version id="…" parent="…" day="2026-11-29"/>
//! </history>
//! ```
//!
//! Nothing else: no labels, authors or content, so a file sent out leaks
//! nothing about its drafts. Packages with an OOXML digital signature are
//! never touched (a new part would break the signature).
//!
//! Untouched parts are copied as they are (still compressed), so stamping
//! costs a copy of the zip, not a recompression.

use std::io::{Cursor, Read, Seek, Write as _};

use anyhow::{Context, Result, bail};
use zip::write::SimpleFileOptions;

use crate::id;

pub const NAMESPACE: &str = "https://kantor.paparanai.id/2026/history";
pub const PROP_DOCUMENT: &str = "KantorDocumentId";
pub const PROP_VERSION: &str = "KantorVersion";
pub const PROP_PARENT: &str = "KantorParentVersion";
/// Versions kept in the custom XML part.
pub const MAX_CHAIN: usize = 50;

const CUSTOM_PROPS_FMTID: &str = "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}";
const NS_CUSTOM_PROPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties";
const NS_VT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes";
const NS_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const REL_OFFICE_DOCUMENT: &str = "/officeDocument";
const REL_CUSTOM_PROPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties";
const REL_CUSTOM_XML: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
const REL_CUSTOM_XML_PROPS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps";
const CT_CUSTOM_PROPS: &str = "application/vnd.openxmlformats-officedocument.custom-properties+xml";
const CT_CUSTOM_XML_PROPS: &str =
    "application/vnd.openxmlformats-officedocument.customXmlProperties+xml";
const NS_DS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/customXml";
const CONTENT_TYPES: &str = "[Content_Types].xml";
const ROOT_RELS: &str = "_rels/.rels";
const MAX_PART: u64 = 64 * 1024 * 1024;
const REL_SIGNATURE_ORIGIN: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin";

/// One version in a document's chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub version: String,
    pub parent: Option<String>,
    /// UTC day it was saved, `YYYY-MM-DD`.
    pub day: String,
}

/// A document's identity as written in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub lineage: String,
    /// Oldest first; the last one is the file's own version.
    pub chain: Vec<Link>,
    /// Written into a template (.dotx, .xltx, .potx…): a document saved from
    /// it starts a history of its own (`template="1"` on the history part).
    pub template: bool,
}

impl Stamp {
    /// The version the file is.
    pub fn head(&self) -> Option<&Link> {
        self.chain.last()
    }

    /// The stamp of the next save of a document stamped `prior` (a new
    /// lineage when there is none), saved on `day`.
    pub fn next(prior: Option<&Stamp>, day: &str) -> Stamp {
        let (lineage, mut chain) = match prior {
            Some(p) => (p.lineage.clone(), p.chain.clone()),
            None => (id::new_lineage(), Vec::new()),
        };
        let parent = chain.last().map(|l| l.version.clone());
        chain.push(Link {
            version: id::new_version(),
            parent,
            day: day.to_owned(),
        });
        if chain.len() > MAX_CHAIN {
            chain.drain(..chain.len() - MAX_CHAIN);
        }
        Stamp {
            lineage,
            chain,
            template: false,
        }
    }
}

/// Whether `bytes` look like a zip package (OOXML, not an encrypted CFB file).
pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// The stamp in a package, if any. The chain comes from the custom XML part
/// when it belongs to the same lineage as the properties; otherwise (Office
/// dropped the part) from the properties alone.
pub fn read(bytes: &[u8]) -> Option<Stamp> {
    if !is_zip(bytes) {
        return None;
    }
    read_from(Cursor::new(bytes))
}

/// [`read`] from a file without loading all of it (only the central
/// directory and two small parts are read).
pub fn read_file(path: &std::path::Path) -> Option<Stamp> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).ok()?;
    if !is_zip(&magic) {
        return None;
    }
    f.rewind().ok()?;
    read_from(std::io::BufReader::new(f))
}

fn read_from<R: Read + Seek>(r: R) -> Option<Stamp> {
    let mut zip = zip::ZipArchive::new(r).ok()?;
    let pkg = Package::scan(&mut zip).ok()?;
    let props = pkg
        .custom_props_part
        .as_deref()
        .and_then(|p| read_text(&mut zip, p))
        .and_then(|xml| props_stamp(&xml));
    let part = pkg
        .history_item
        .as_deref()
        .and_then(|p| read_text(&mut zip, p))
        .and_then(|xml| part_stamp(&xml));
    match (props, part) {
        (Some(props), Some(part)) if part.lineage == props.lineage => {
            // The part's chain, if it ends where the properties say.
            if part.head().map(|l| &l.version) == props.head().map(|l| &l.version) {
                Some(part)
            } else {
                Some(props)
            }
        }
        (Some(props), _) => Some(props),
        (None, part) => part,
    }
}

/// Write `stamp` into the package `bytes`. A signed package, or bytes that
/// aren't a package, are an error (the caller keeps the original bytes).
pub fn write(bytes: &[u8], stamp: &Stamp) -> Result<Vec<u8>> {
    if !is_zip(bytes) {
        bail!("not a zip package");
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).context("not a zip package")?;
    let pkg = Package::scan(&mut zip)?;
    if pkg.signed {
        bail!("the package is digitally signed");
    }
    let main = pkg.main_part.clone().context("package has no main part")?;
    // Part names are case-insensitive (OPC): replace the entries that are
    // there, under their own names, rather than add a second one.
    let ct_name = pkg.entry(CONTENT_TYPES).context("no [Content_Types].xml")?;
    let root_rels_name = pkg.entry(ROOT_RELS).context("no _rels/.rels")?;
    let mut ct = read_text(&mut zip, &ct_name).context("can't read [Content_Types].xml")?;
    let mut root_rels = read_text(&mut zip, &root_rels_name).context("can't read _rels/.rels")?;
    let main_rels_name = pkg
        .entry(&rels_name(&main))
        .unwrap_or_else(|| rels_name(&main));
    let mut main_rels = match pkg.entry(&main_rels_name) {
        Some(n) => {
            Some(read_text(&mut zip, &n).context("can't read the main part's relationships")?)
        }
        None => None,
    };

    let mut out: Vec<(String, Vec<u8>)> = Vec::new();

    // Custom properties.
    // An unlinked `docProps/custom.xml` is linked and kept, not replaced.
    let linked = pkg.custom_props_part.is_some();
    let custom_part = pkg
        .custom_props_part
        .clone()
        .or_else(|| pkg.entry("docProps/custom.xml"));
    let custom_part = match custom_part {
        Some(p) => {
            // Properties Kantor can't read are left alone: not stamped
            // rather than lost.
            let xml = read_text(&mut zip, &p).context("can't read the custom properties")?;
            out.push((p.clone(), set_props(&xml, stamp)?.into_bytes()));
            p
        }
        None => {
            let p = "docProps/custom.xml".to_owned();
            out.push((p.clone(), set_props("", stamp)?.into_bytes()));
            p
        }
    };
    if !linked {
        root_rels = add_rel(
            &root_rels,
            "rIdKantorCustomProps",
            REL_CUSTOM_PROPS,
            &custom_part,
        );
    }
    ct = ensure_override(&ct, &custom_part, CT_CUSTOM_PROPS);

    // The history part.
    let item = match &pkg.history_item {
        Some(p) => p.clone(),
        None => {
            let n = pkg.free_item_number();
            let item = format!("customXml/item{n}.xml");
            let props = format!("customXml/itemProps{n}.xml");
            out.push((props.clone(), item_props_xml().into_bytes()));
            out.push((
                rels_name(&item),
                rels_xml(&[("rId1", REL_CUSTOM_XML_PROPS, &format!("itemProps{n}.xml"))])
                    .into_bytes(),
            ));
            ct = ensure_override(&ct, &props, CT_CUSTOM_XML_PROPS);
            if !has_default(&ct, "xml") {
                ct = ensure_override(&ct, &item, "application/xml");
            }
            let target = relative_target(&main, &item);
            main_rels = Some(match main_rels {
                Some(r) => add_rel(&r, "rIdKantorHistory", REL_CUSTOM_XML, &target),
                None => rels_xml(&[("rIdKantorHistory", REL_CUSTOM_XML, &target)]),
            });
            item
        }
    };
    out.push((item, part_xml(stamp).into_bytes()));
    out.push((ct_name, ct.into_bytes()));
    out.push((root_rels_name, root_rels.into_bytes()));
    if let Some(r) = main_rels {
        out.push((main_rels_name, r.into_bytes()));
    }
    rewrite(&mut zip, bytes.len(), out)
}

/// Copy the package with `parts` replaced or added (new ones at the end).
fn rewrite<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    size_hint: usize,
    mut parts: Vec<(String, Vec<u8>)>,
) -> Result<Vec<u8>> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::with_capacity(size_hint + 4096)));
    let deflate = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for i in 0..zip.len() {
        let name = zip.by_index_raw(i)?.name()?.into_owned();
        match parts.iter().position(|(n, _)| *n == name) {
            Some(k) => {
                let (name, data) = parts.remove(k);
                out.start_file(name, deflate)?;
                out.write_all(&data)?;
            }
            None => out.raw_copy_file(zip.by_index_raw(i)?)?,
        }
    }
    for (name, data) in parts {
        out.start_file(name, deflate)?;
        out.write_all(&data)?;
    }
    Ok(out.finish()?.into_inner())
}

/// What [`write`] and [`read`] need to know about a package.
struct Package {
    names: Vec<String>,
    main_part: Option<String>,
    custom_props_part: Option<String>,
    history_item: Option<String>,
    signed: bool,
}

impl Package {
    fn scan<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Result<Package> {
        let names: Vec<String> = zip
            .file_names()
            .filter_map(|n| n.ok().map(|n| n.into_owned()))
            .collect();
        let entry = |name: &str| names.iter().find(|n| n.eq_ignore_ascii_case(name)).cloned();
        let mut signed = names.iter().any(|n| {
            n.get(..15)
                .is_some_and(|p| p.eq_ignore_ascii_case("_xmlsignatures/"))
        });
        let mut main_part = None;
        let mut custom_props_part = None;
        if let Some(rels) = entry(ROOT_RELS).and_then(|n| read_text(zip, &n)) {
            for (_, ty, target) in parse_rels(&rels) {
                // Targets name entries up to case; a missing one keeps its
                // name (and reading it fails).
                let target = target.trim_start_matches('/');
                let target = target.strip_prefix("./").unwrap_or(target);
                let target = entry(target).unwrap_or_else(|| target.to_owned());
                if ty == REL_SIGNATURE_ORIGIN {
                    signed = true;
                } else if ty.ends_with(REL_OFFICE_DOCUMENT) && main_part.is_none() {
                    main_part = Some(target);
                } else if ty == REL_CUSTOM_PROPS {
                    custom_props_part = Some(target);
                }
            }
        }
        let mut history_item = None;
        for n in &names {
            if item_number(n).is_some()
                && let Some(xml) = read_text(zip, n)
                && root_namespace(&xml).as_deref() == Some(NAMESPACE)
            {
                history_item = Some(n.clone());
                break;
            }
        }
        Ok(Package {
            names,
            main_part,
            custom_props_part,
            history_item,
            signed,
        })
    }

    /// The entry named `name` up to ASCII case.
    fn entry(&self, name: &str) -> Option<String> {
        self.names
            .iter()
            .find(|n| n.eq_ignore_ascii_case(name))
            .cloned()
    }

    /// The first `N` with neither `customXml/itemN.xml` nor `itemPropsN.xml`.
    fn free_item_number(&self) -> u32 {
        (1..)
            .find(|n| {
                !self.names.iter().any(|x| {
                    x.eq_ignore_ascii_case(&format!("customXml/item{n}.xml"))
                        || x.eq_ignore_ascii_case(&format!("customXml/itemProps{n}.xml"))
                })
            })
            .unwrap_or(1)
    }
}

/// `N` of `customXml/itemN.xml`.
fn item_number(name: &str) -> Option<u32> {
    name.strip_prefix("customXml/item")?
        .strip_suffix(".xml")?
        .parse()
        .ok()
}

/// A part as UTF-8 text; `None` when missing, bigger than [`MAX_PART`] or
/// not UTF-8.
fn read_text<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, name: &str) -> Option<String> {
    let f = zip.by_name(name).ok()?;
    if f.size() > MAX_PART {
        return None;
    }
    let mut s = String::new();
    f.take(MAX_PART).read_to_string(&mut s).ok()?;
    Some(s)
}

fn root_namespace(xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    doc.root_element()
        .tag_name()
        .namespace()
        .map(|s| s.to_owned())
}

/// `(Id, Type, Target)` of each relationship.
fn parse_rels(xml: &str) -> Vec<(String, String, String)> {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return Vec::new();
    };
    doc.root_element()
        .children()
        .filter(|n| n.has_tag_name((NS_RELS, "Relationship")))
        .map(|n| {
            (
                n.attribute("Id").unwrap_or_default().to_owned(),
                n.attribute("Type").unwrap_or_default().to_owned(),
                n.attribute("Target").unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

/// `word/document.xml` → `word/_rels/document.xml.rels`.
fn rels_name(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// `target` relative to the folder of `from` (`word/document.xml`,
/// `customXml/item1.xml` → `../customXml/item1.xml`).
fn relative_target(from: &str, target: &str) -> String {
    let depth = from.matches('/').count();
    format!("{}{target}", "../".repeat(depth))
}

/// Insert `xml` before the root element's end tag.
fn insert_before_end(doc: &str, xml: &str) -> String {
    match doc.rfind("</") {
        Some(i) => format!("{}{xml}{}", &doc[..i], &doc[i..]),
        None => doc.to_owned(),
    }
}

fn add_rel(rels: &str, id: &str, ty: &str, target: &str) -> String {
    let rels_parsed = parse_rels(rels);
    if rels_parsed
        .iter()
        .any(|(_, t, tg)| t == ty && tg.trim_start_matches('/') == target)
    {
        return rels.to_owned();
    }
    let mut id = id.to_owned();
    while rels_parsed.iter().any(|(i, _, _)| *i == id) {
        id.push('X');
    }
    if !rels.contains("</") {
        // `<Relationships …/>`: written anew.
        return rels_xml(&[(&id, ty, target)]);
    }
    insert_before_end(
        rels,
        &format!("<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{target}\"/>"),
    )
}

fn rels_xml(rels: &[(&str, &str, &str)]) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{NS_RELS}\">"
    );
    for (id, ty, target) in rels {
        s.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{target}\"/>"
        ));
    }
    s.push_str("</Relationships>");
    s
}

fn has_default(ct: &str, ext: &str) -> bool {
    let Ok(doc) = roxmltree::Document::parse(ct) else {
        return false;
    };
    doc.root_element().children().any(|n| {
        n.tag_name().name() == "Default"
            && n.attribute("Extension")
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    })
}

fn ensure_override(ct: &str, part: &str, content_type: &str) -> String {
    let name = format!("/{part}");
    if let Ok(doc) = roxmltree::Document::parse(ct)
        && doc.root_element().children().any(|n| {
            n.tag_name().name() == "Override"
                && n.attribute("PartName")
                    .is_some_and(|p| p.eq_ignore_ascii_case(&name))
        })
    {
        return ct.to_owned();
    }
    insert_before_end(
        ct,
        &format!("<Override PartName=\"{name}\" ContentType=\"{content_type}\"/>"),
    )
}

fn item_props_xml() -> String {
    let h = id::new_lineage().to_ascii_uppercase();
    let guid = format!(
        "{{{}-{}-{}-{}-{}}}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    );
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<ds:datastoreItem ds:itemID=\"{guid}\" xmlns:ds=\"{NS_DS}\"><ds:schemaRefs><ds:schemaRef ds:uri=\"{NAMESPACE}\"/></ds:schemaRefs></ds:datastoreItem>"
    )
}

/// IDs and days are hex digits and dashes, but files come from anywhere.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn part_xml(stamp: &Stamp) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<history xmlns=\"{NAMESPACE}\" document=\"{}\">",
        esc(&stamp.lineage)
    );
    if stamp.template {
        s.insert_str(s.len() - 1, " template=\"1\"");
    }
    for l in &stamp.chain {
        s.push_str(&format!("<version id=\"{}\"", esc(&l.version)));
        if let Some(p) = &l.parent {
            s.push_str(&format!(" parent=\"{}\"", esc(p)));
        }
        s.push_str(&format!(" day=\"{}\"/>", esc(&l.day)));
    }
    s.push_str("</history>");
    s
}

fn part_stamp(xml: &str) -> Option<Stamp> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name((NAMESPACE, "history")) {
        return None;
    }
    let lineage = root
        .attribute("document")
        .filter(|s| id::is_id(s))?
        .to_owned();
    let chain: Vec<Link> = root
        .children()
        .filter(|n| n.has_tag_name((NAMESPACE, "version")))
        .filter_map(|n| {
            Some(Link {
                version: n.attribute("id").filter(|s| id::is_id(s))?.to_owned(),
                parent: n
                    .attribute("parent")
                    .filter(|s| id::is_id(s))
                    .map(str::to_owned),
                day: n.attribute("day").unwrap_or_default().to_owned(),
            })
        })
        .collect();
    let template = matches!(root.attribute("template"), Some("1" | "true"));
    (!chain.is_empty()).then_some(Stamp {
        lineage,
        chain,
        template,
    })
}

/// The three properties' string values in a `custom.xml`.
fn custom_props(xml: &str) -> Vec<(String, String)> {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return Vec::new();
    };
    doc.root_element()
        .children()
        .filter(|n| n.tag_name().name() == "property")
        .filter_map(|n| {
            let name = n.attribute("name")?;
            let value = n.children().find(|c| c.is_element())?.text().unwrap_or("");
            Some((name.to_owned(), value.trim().to_owned()))
        })
        .collect()
}

fn props_stamp(xml: &str) -> Option<Stamp> {
    let props = custom_props(xml);
    let get = |k: &str| {
        props
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .filter(|v| id::is_id(v))
    };
    let lineage = get(PROP_DOCUMENT)?;
    let version = get(PROP_VERSION)?;
    Some(Stamp {
        lineage,
        chain: vec![Link {
            version,
            parent: get(PROP_PARENT),
            day: String::new(),
        }],
        template: false,
    })
}

/// `custom.xml` with Kantor's three properties set (others kept as they
/// are). `xml` empty: a new part. A part that isn't well-formed or whose
/// root isn't an unprefixed `<Properties>` in the custom properties
/// namespace is an error (it would be lost or broken).
fn set_props(xml: &str, stamp: &Stamp) -> Result<String> {
    let head = stamp.head();
    let values = [
        (PROP_DOCUMENT, Some(stamp.lineage.clone())),
        (PROP_VERSION, head.map(|l| l.version.clone())),
        (PROP_PARENT, head.and_then(|l| l.parent.clone())),
    ];
    if !xml.trim().is_empty() {
        let doc = roxmltree::Document::parse(xml).context("the custom properties are damaged")?;
        let root = doc.root_element();
        if !root.has_tag_name((NS_CUSTOM_PROPS, "Properties"))
            || root.lookup_namespace_uri(None) != Some(NS_CUSTOM_PROPS)
        {
            bail!("custom properties written in an unexpected form");
        }
        return Ok(edit_props(xml, &doc, &values));
    }
    {
        // A new part.
        let mut s = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Properties xmlns=\"{NS_CUSTOM_PROPS}\" xmlns:vt=\"{NS_VT}\">"
        );
        let mut pid = 2;
        for (name, value) in &values {
            if let Some(v) = value {
                s.push_str(&prop_xml(name, v, pid, "vt"));
                pid += 1;
            }
        }
        s.push_str("</Properties>");
        Ok(s)
    }
}

/// [`set_props`] on an existing part.
fn edit_props(
    xml: &str,
    doc: &roxmltree::Document,
    values: &[(&str, Option<String>); 3],
) -> String {
    let root = doc.root_element();
    let vt = root
        .namespaces()
        .find(|n| n.uri() == NS_VT)
        .and_then(|n| n.name())
        .unwrap_or("vt")
        .to_owned();
    let needs_vt_decl = !root.namespaces().any(|n| n.uri() == NS_VT);
    let mut max_pid = root
        .children()
        .filter_map(|n| n.attribute("pid")?.parse::<u32>().ok())
        .max()
        .unwrap_or(1);
    // Replace existing ones (back to front, so ranges stay valid), remove a
    // stale parent, add missing ones before the end tag.
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut added = String::new();
    for (name, value) in values {
        let existing = root
            .children()
            .find(|n| n.tag_name().name() == "property" && n.attribute("name") == Some(*name));
        match (existing, value) {
            (Some(n), Some(v)) => {
                let pid = n
                    .attribute("pid")
                    .and_then(|p| p.parse().ok())
                    .unwrap_or_else(|| {
                        max_pid += 1;
                        max_pid
                    });
                edits.push((n.range(), prop_xml(name, v, pid, &vt)));
            }
            (Some(n), None) => edits.push((n.range(), String::new())),
            (None, Some(v)) => {
                max_pid += 1;
                added.push_str(&prop_xml(name, v, max_pid, &vt));
            }
            (None, None) => {}
        }
    }
    let mut s = xml.to_owned();
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    for (r, text) in edits {
        s.replace_range(r, &text);
    }
    if !added.is_empty() {
        if s.trim_end().ends_with("/>") && !s.contains("</") {
            // `<Properties …/>`: open it.
            let end = s.rfind("/>").unwrap_or(s.len());
            s = format!("{}>{added}</Properties>", &s[..end]);
        } else {
            s = insert_before_end(&s, &added);
        }
    }
    if needs_vt_decl && let Some(i) = s.find("<Properties") {
        let at = i + "<Properties".len();
        s.insert_str(at, &format!(" xmlns:vt=\"{NS_VT}\""));
    }
    s
}

fn prop_xml(name: &str, value: &str, pid: u32, vt: &str) -> String {
    format!(
        "<property fmtid=\"{CUSTOM_PROPS_FMTID}\" pid=\"{pid}\" name=\"{name}\"><{vt}:lpwstr>{}</{vt}:lpwstr></property>",
        esc(value)
    )
}
