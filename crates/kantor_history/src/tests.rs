use std::io::{Cursor, Read, Write as _};
use std::sync::mpsc;
use std::time::Duration;

use zip::write::SimpleFileOptions;

use crate::hook::HistoryHook;
use crate::retention::{self, Policy};
use crate::stamp::{self, Link, Stamp};
use crate::store::{Added, Kind, NewVersion, Store, Version};
use crate::{Recognition, id, recognize, zipsplit};

const CT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
const DOC_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/></Relationships>"#;

fn document_xml(text: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#
    )
}

/// Bytes that don't compress, so the picture is a shared blob.
fn picture() -> Vec<u8> {
    let mut x: u32 = 12345;
    (0..20_000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn package(parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in parts {
        w.start_file(*name, opts).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

pub(crate) fn docx(text: &str) -> Vec<u8> {
    package(&[
        ("[Content_Types].xml", CT.into()),
        ("_rels/.rels", ROOT_RELS.into()),
        ("word/document.xml", document_xml(text).into_bytes()),
        ("word/_rels/document.xml.rels", DOC_RELS.into()),
        ("word/media/image1.png", picture()),
    ])
}

fn part(bytes: &[u8], name: &str) -> Option<String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut f = z.by_name(name).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).unwrap();
    Some(s)
}

fn names(bytes: &[u8]) -> Vec<String> {
    let z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    z.file_names().map(|n| n.unwrap().into_owned()).collect()
}

#[test]
fn days() {
    assert_eq!(id::day_of(0), "1970-01-01");
    assert_eq!(id::day_of(951_782_400), "2000-02-29");
    assert_eq!(id::day_of(1_795_910_400), "2026-11-29");
}

#[test]
fn stamp_round_trip() {
    let bytes = docx("Halo");
    assert_eq!(stamp::read(&bytes), None);
    let s1 = Stamp::next(None, "2026-11-29");
    let stamped = stamp::write(&bytes, &s1).unwrap();
    assert_eq!(stamp::read(&stamped), Some(s1.clone()));

    // The parts are linked the standard way.
    let ct = part(&stamped, "[Content_Types].xml").unwrap();
    assert!(ct.contains("PartName=\"/docProps/custom.xml\""));
    assert!(ct.contains("PartName=\"/customXml/itemProps1.xml\""));
    assert!(
        part(&stamped, "_rels/.rels")
            .unwrap()
            .contains("docProps/custom.xml")
    );
    let rels = part(&stamped, "word/_rels/document.xml.rels").unwrap();
    assert!(rels.contains("Target=\"../customXml/item1.xml\""));
    assert!(
        rels.contains("media/image1.png"),
        "existing relationships kept"
    );
    let custom = part(&stamped, "docProps/custom.xml").unwrap();
    assert!(custom.contains(&s1.lineage));
    assert!(
        part(&stamped, "customXml/itemProps1.xml")
            .unwrap()
            .contains(stamp::NAMESPACE)
    );

    // Untouched parts are copied as they are.
    assert_eq!(
        part(&stamped, "word/document.xml"),
        part(&bytes, "word/document.xml")
    );

    // A second stamp replaces the first in place: no second part.
    let s2 = Stamp::next(Some(&s1), "2026-11-30");
    let again = stamp::write(&stamped, &s2).unwrap();
    assert_eq!(stamp::read(&again), Some(s2.clone()));
    assert_eq!(s2.chain.len(), 2);
    assert_eq!(
        s2.chain[1].parent.as_deref(),
        Some(s1.chain[0].version.as_str())
    );
    assert_eq!(names(&again).len(), names(&stamped).len());
    let custom = part(&again, "docProps/custom.xml").unwrap();
    assert_eq!(custom.matches(stamp::PROP_DOCUMENT).count(), 1);
    assert!(custom.contains(stamp::PROP_PARENT));
}

#[test]
fn existing_custom_properties_are_kept() {
    let custom = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="2" name="Client"><vt:lpwstr>Dinas &amp; Co</vt:lpwstr></property><property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="7" name="Year"><vt:i4>2026</vt:i4></property></Properties>"#;
    let rels = ROOT_RELS.replace(
        "</Relationships>",
        r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties" Target="docProps/custom.xml"/></Relationships>"#,
    );
    let ct = CT.replace(
        "</Types>",
        r#"<Override PartName="/docProps/custom.xml" ContentType="application/vnd.openxmlformats-officedocument.custom-properties+xml"/></Types>"#,
    );
    let bytes = package(&[
        ("[Content_Types].xml", ct.into_bytes()),
        ("_rels/.rels", rels.into_bytes()),
        ("word/document.xml", document_xml("x").into_bytes()),
        ("docProps/custom.xml", custom.into()),
    ]);
    let s = Stamp::next(None, "2026-11-29");
    let out = stamp::write(&bytes, &s).unwrap();
    let c = part(&out, "docProps/custom.xml").unwrap();
    assert!(c.contains("Dinas &amp; Co") && c.contains("<vt:i4>2026</vt:i4>"));
    assert!(c.contains("pid=\"8\""), "new pids after the highest: {c}");
    assert!(roxmltree::Document::parse(&c).is_ok());
    // No second relationship or override for the existing part.
    assert_eq!(
        part(&out, "_rels/.rels")
            .unwrap()
            .matches("custom-properties")
            .count(),
        1
    );
    assert_eq!(
        part(&out, "[Content_Types].xml")
            .unwrap()
            .matches("/docProps/custom.xml")
            .count(),
        1
    );
    // The main part had no relationships file: one is made.
    assert!(
        part(&out, "word/_rels/document.xml.rels")
            .unwrap()
            .contains("customXml/item1.xml")
    );
    assert_eq!(stamp::read(&out), Some(s));
}

#[test]
fn chain_falls_back_to_properties_when_the_part_is_gone() {
    let s = Stamp::next(Some(&Stamp::next(None, "2026-11-28")), "2026-11-29");
    let stamped = stamp::write(&docx("a"), &s).unwrap();
    // Another program dropped the custom XML part, kept the properties.
    let mut z = zip::ZipArchive::new(Cursor::new(&stamped[..])).unwrap();
    let mut parts = Vec::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().into_owned();
        if name.starts_with("customXml/") {
            continue;
        }
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        parts.push((name, data));
    }
    let refs: Vec<(&str, Vec<u8>)> = parts.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let dropped = package(&refs);
    let read = stamp::read(&dropped).unwrap();
    assert_eq!(read.lineage, s.lineage);
    assert_eq!(read.chain.len(), 1);
    assert_eq!(
        read.head(),
        Some(&Link {
            day: String::new(),
            ..s.head().unwrap().clone()
        })
    );
}

#[test]
fn signed_packages_and_non_zips_are_refused() {
    let signed = package(&[
        ("[Content_Types].xml", CT.into()),
        ("_rels/.rels", ROOT_RELS.into()),
        ("word/document.xml", document_xml("x").into_bytes()),
        ("_xmlsignatures/sig1.xml", b"<Signature/>".to_vec()),
    ]);
    let s = Stamp::next(None, "2026-11-29");
    assert!(stamp::write(&signed, &s).is_err());
    assert!(stamp::write(b"\xD0\xCF\x11\xE0 encrypted", &s).is_err());
    assert_eq!(stamp::read(b"\xD0\xCF\x11\xE0"), None);
}

#[test]
fn chain_is_capped() {
    let mut s = Stamp::next(None, "d");
    for _ in 0..80 {
        s = Stamp::next(Some(&s), "d");
    }
    assert_eq!(s.chain.len(), stamp::MAX_CHAIN);
}

#[test]
fn split_covers_the_file_and_finds_the_picture() {
    let bytes = docx("Halo");
    let pieces = zipsplit::split(&bytes);
    let mut at = 0;
    for p in &pieces {
        assert_eq!(p.range.start, at);
        at = p.range.end;
    }
    assert_eq!(at, bytes.len());
    let blobs: Vec<_> = pieces.iter().filter(|p| p.blob).collect();
    assert_eq!(blobs.len(), 1, "only the picture is big enough: {pieces:?}");
    // Not a zip: one piece.
    assert_eq!(zipsplit::split(b"plain text").len(), 1);
}

fn new_version(kind: Kind, time: u64) -> NewVersion {
    NewVersion {
        id: None,
        parent: None,
        time,
        author: Some("Dewi".into()),
        label: None,
        kind,
        path: None,
    }
}

#[test]
fn store_keeps_versions_byte_for_byte_and_shares_pictures() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let lineage = id::new_lineage();
    let a = docx("first");
    let b = docx("second");
    let va = match store
        .add(&lineage, "a.docx", &a, new_version(Kind::Auto, 100))
        .unwrap()
    {
        Added::New(v) => v,
        other => panic!("{other:?}"),
    };
    let vb = match store
        .add(&lineage, "a.docx", &b, new_version(Kind::Auto, 200))
        .unwrap()
    {
        Added::New(v) => v,
        other => panic!("{other:?}"),
    };
    assert_eq!(store.read(&lineage, &va.id).unwrap(), a);
    assert_eq!(store.read(&lineage, &vb.id).unwrap(), b);
    // The picture is stored once.
    let blobs = std::fs::read_dir(dir.path().join("blobs"))
        .unwrap()
        .flat_map(|d| std::fs::read_dir(d.unwrap().path()).unwrap())
        .count();
    assert_eq!(blobs, 1);
    // Same bytes again: not a new version; a label names it.
    let mut again = new_version(Kind::Auto, 300);
    again.label = Some("Sent to client".into());
    match store.add(&lineage, "a.docx", &b, again).unwrap() {
        Added::Existing(v) => {
            assert_eq!(v.id, vb.id);
            assert_eq!(v.kind, Kind::Named);
        }
        other => panic!("{other:?}"),
    }
    let m = store.manifest(&lineage).unwrap().unwrap();
    assert_eq!(m.versions.len(), 2);
    assert_eq!(m.title, "a.docx");
    assert_eq!(store.lineages().unwrap(), vec![lineage.clone()]);
    assert_eq!(
        store.find_sha(&id::sha256(&a)).unwrap().unwrap().1.id,
        va.id
    );

    // A damaged blob is reported, not returned.
    let blob = std::fs::read_dir(dir.path().join("blobs"))
        .unwrap()
        .flat_map(|d| std::fs::read_dir(d.unwrap().path()).unwrap())
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::write(&blob, b"broken").unwrap();
    assert!(store.read(&lineage, &va.id).is_err());

    store.forget(&lineage).unwrap();
    assert!(store.manifest(&lineage).unwrap().is_none());
}

fn v(id: &str, time: u64, kind: Kind) -> Version {
    Version {
        id: id.into(),
        parent: None,
        time,
        author: None,
        label: None,
        kind,
        path: None,
        len: 0,
        sha256: String::new(),
    }
}

#[test]
fn thinning() {
    const D: u64 = 86_400;
    let now = 1000 * D + D / 2;
    let versions = vec![
        v("a0000001", now - 3600, Kind::Auto),       // last 24 h: kept
        v("a0000002", now - 7200, Kind::Auto),       // kept
        v("a0000003", now - 3 * D, Kind::Auto),      // newest of its day
        v("a0000004", now - 3 * D - 60, Kind::Auto), // same day: dropped
        v("a0000005", now - 3 * D - 120, Kind::Named), // named: kept
        v("a0000006", now - 98 * D, Kind::Auto),     // newest of its week
        v("a0000007", now - 99 * D, Kind::Auto),     // same week: dropped
        v("a0000008", now - 100 * D - 60, Kind::Imported), // kept
    ];
    let mut dropped = retention::thin(&versions, now);
    dropped.sort();
    assert_eq!(dropped, vec!["a0000004".to_owned(), "a0000007".to_owned()]);
    // The newest is never thinned, however old.
    let lone = vec![v("b0000001", 0, Kind::Auto), v("b0000002", 1, Kind::Auto)];
    assert_eq!(retention::thin(&lone, now), vec!["b0000001".to_owned()]);
}

#[test]
fn per_document_cap_drops_oldest_automatic_versions() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let lineage = id::new_lineage();
    let now = id::now_secs();
    let mut named = new_version(Kind::Named, now - 300);
    named.label = Some("v1".into());
    store.add(&lineage, "x.bin", &[1u8; 5000], named).unwrap();
    store
        .add(
            &lineage,
            "x.bin",
            &[2u8; 5000],
            new_version(Kind::Auto, now - 200),
        )
        .unwrap();
    store
        .add(
            &lineage,
            "x.bin",
            &[3u8; 5000],
            new_version(Kind::Auto, now - 100),
        )
        .unwrap();
    let policy = Policy {
        per_document: 11_000,
        total: u64::MAX,
    };
    let report = retention::enforce_document(&store, &lineage, &policy, now).unwrap();
    assert_eq!(report.over_cap, 1);
    let m = store.manifest(&lineage).unwrap().unwrap();
    let times: Vec<u64> = m.versions.iter().map(|v| v.time).collect();
    assert_eq!(times, vec![now - 300, now - 100]);
}

#[test]
fn recognising_files() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path());
    let s1 = Stamp::next(None, "2026-11-28");
    let f1 = stamp::write(&docx("one"), &s1).unwrap();
    let s2 = Stamp::next(Some(&s1), "2026-11-29");
    let f2 = stamp::write(&docx("two"), &s2).unwrap();
    for (s, f, t) in [(&s1, &f1, 100), (&s2, &f2, 200)] {
        let head = s.head().unwrap();
        store
            .add(
                &s.lineage,
                "r.docx",
                f,
                NewVersion {
                    id: Some(head.version.clone()),
                    parent: head.parent.clone(),
                    ..new_version(Kind::Auto, t)
                },
            )
            .unwrap();
    }
    assert!(matches!(
        recognize(&store, &f2).unwrap(),
        Recognition::Current { .. }
    ));
    match recognize(&store, &f1).unwrap() {
        Recognition::Older { newest, .. } => assert_eq!(newest.id, s2.head().unwrap().version),
        other => panic!("{other:?}"),
    }
    // Word changed the text, kept the stamp.
    let edited = stamp::write(&docx("two, edited in Word"), &s2).unwrap();
    match recognize(&store, &edited).unwrap() {
        Recognition::EditedElsewhere { since, .. } => {
            assert_eq!(since.id, s2.head().unwrap().version)
        }
        other => panic!("{other:?}"),
    }
    // A colleague's Kantor saved on from version 2.
    let s3 = Stamp::next(Some(&s2), "2026-11-30");
    let theirs = stamp::write(&docx("three"), &s3).unwrap();
    match recognize(&store, &theirs).unwrap() {
        Recognition::NewerCopy { base, .. } => {
            assert_eq!(base.unwrap().id, s2.head().unwrap().version)
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        recognize(&store, &docx("stranger")).unwrap(),
        Recognition::Unknown
    );
}

#[test]
fn hook_stamps_saves_and_keeps_versions() {
    use kantor_core::save_hook::SaveHook as _;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("history"));
    let hook = HistoryHook::new(store.clone(), Policy::default());
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    hook.on_saved(move |s| {
        let _ = tx.lock().unwrap().send(s.clone());
    });
    let path = dir.path().join("Laporan.pptx");

    // First save of an unstamped package: a new lineage.
    let save = |bytes: Vec<u8>| {
        let out = hook.before_write(&path, bytes);
        std::fs::write(&path, &out).unwrap();
        hook.after_write(&path);
        rx.recv_timeout(Duration::from_secs(10)).unwrap()
    };
    let first = save(docx("v1"));
    let s1 = stamp::read_file(&path).unwrap();
    assert_eq!(first.lineage, s1.lineage);
    assert_eq!(first.version.id, s1.head().unwrap().version);

    // The app saves again from the package it opened (no stamp, like
    // Slides): the chain goes on.
    hook.label_next_save(&path, "Draft for review".into());
    let second = save(docx("v2"));
    let s2 = stamp::read_file(&path).unwrap();
    assert_eq!(s2.lineage, s1.lineage);
    assert_eq!(s2.chain.len(), 2);
    assert_eq!(
        second.version.parent.as_deref(),
        Some(s1.head().unwrap().version.as_str())
    );
    assert_eq!(second.version.label.as_deref(), Some("Draft for review"));

    // A package carrying the opened stamp (version 1) while the file is
    // at version 2: continues from version 2.
    let stale = stamp::write(&docx("v3"), &s1).unwrap();
    save(stale);
    let s3 = stamp::read_file(&path).unwrap();
    assert_eq!(s3.chain.len(), 3);

    let m = store.manifest(&s1.lineage).unwrap().unwrap();
    assert_eq!(m.versions.len(), 3);
    assert_eq!(
        store.read(&s1.lineage, &m.newest().unwrap().id).unwrap(),
        std::fs::read(&path).unwrap()
    );

    // Saving a different, unstamped document over the file: a new lineage,
    // not the old file's.
    let other = dir.path().join("Other.pptx");
    std::fs::copy(&path, &other).unwrap();
    let out = hook.before_write(&other, docx("unrelated"));
    assert_ne!(stamp::read(&out).unwrap().lineage, s1.lineage);

    // Ignored folders: bytes untouched.
    let skip = dir.path().join("versions");
    hook.ignore_under(skip.clone());
    let plain = docx("compared");
    assert_eq!(
        hook.before_write(&skip.join("a.docx"), plain.clone()),
        plain
    );

    // Turned off: bytes untouched.
    hook.set_enabled(false);
    let plain = docx("off");
    assert_eq!(hook.before_write(&path, plain.clone()), plain);
}

#[test]
fn documents_from_templates_start_their_own_history() {
    use kantor_core::save_hook::SaveHook as _;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("history"));
    let hook = HistoryHook::new(store, Policy::default());

    // Saving a template marks its stamp.
    let template = dir.path().join("Surat.dotx");
    let out = hook.before_write(&template, docx("letterhead"));
    std::fs::write(&template, &out).unwrap();
    hook.after_write(&template);
    let t = stamp::read(&out).unwrap();
    assert!(t.template);
    assert!(
        part(&out, "customXml/item1.xml")
            .unwrap()
            .contains("template=\"1\"")
    );

    // Saving it again as a template continues its history.
    let again = hook.before_write(&template, out.clone());
    let t2 = stamp::read(&again).unwrap();
    assert_eq!(t2.lineage, t.lineage);
    assert_eq!(t2.chain.len(), 2);

    // A document saved from the template: a new history, no template mark.
    let letter = dir.path().join("Surat untuk PT Maju.docx");
    let doc = hook.before_write(&letter, out.clone());
    let d = stamp::read(&doc).unwrap();
    assert_ne!(d.lineage, t.lineage);
    assert!(!d.template);
    assert_eq!(d.chain.len(), 1);
    assert!(
        !part(&doc, "customXml/item1.xml")
            .unwrap()
            .contains("template")
    );

    // Its next save continues the document's own history.
    std::fs::write(&letter, &doc).unwrap();
    hook.after_write(&letter);
    let next = stamp::read(&hook.before_write(&letter, doc)).unwrap();
    assert_eq!(next.lineage, d.lineage);
    assert_eq!(next.chain.len(), 2);
}
