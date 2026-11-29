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

/// Every kept version's bytes carry its own version ID.
fn versions_match_their_stamps(store: &Store, lineage: &str) {
    let m = store.manifest(lineage).unwrap().unwrap();
    for v in &m.versions {
        let bytes = store.read(lineage, &v.id).unwrap();
        if let Some(s) = stamp::read(&bytes) {
            assert_eq!(s.head().unwrap().version, v.id, "{m:#?}");
        }
    }
}

#[test]
fn quick_saves_keep_each_version_under_its_own_stamp() {
    use kantor_core::save_hook::SaveHook as _;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("history"));
    let hook = HistoryHook::new(store.clone(), Policy::default());
    let path = dir.path().join("Laporan.docx");
    for i in 0..6 {
        let out = hook.before_write(&path, docx(&format!("v{i}")));
        std::fs::write(&path, &out).unwrap();
        hook.after_write(&path);
    }
    hook.flush();
    let s = stamp::read_file(&path).unwrap();
    versions_match_their_stamps(&store, &s.lineage);
    // The last save is always kept, as itself.
    let m = store.manifest(&s.lineage).unwrap().unwrap();
    let last = m.version(&s.head().unwrap().version).unwrap();
    assert_eq!(
        store.read(&s.lineage, &last.id).unwrap(),
        std::fs::read(&path).unwrap()
    );

    // Saved over by something else before its job ran: not kept under
    // this save's stamp.
    let out = hook.before_write(&path, docx("v6"));
    std::fs::write(&path, &out).unwrap();
    let other = stamp::write(&docx("restored"), &Stamp::next(Some(&s), "d")).unwrap();
    std::fs::write(&path, &other).unwrap();
    hook.after_write(&path);
    hook.flush();
    versions_match_their_stamps(&store, &s.lineage);
    let n = store.manifest(&s.lineage).unwrap().unwrap().versions.len();
    assert_eq!(n, m.versions.len());
}

#[test]
fn encrypted_saves_keep_what_was_written() {
    use kantor_core::save_hook::SaveHook as _;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("history"));
    let hook = HistoryHook::new(store.clone(), Policy::default());
    let path = dir.path().join("Rahasia.docx");
    let out = hook.before_write(&path, docx("secret"));
    let lineage = stamp::read(&out).unwrap().lineage;
    // The engine encrypts the stamped package (a CFB file, not a zip).
    let written = [b"\xD0\xCF\x11\xE0".as_slice(), out.as_slice()].concat();
    std::fs::write(&path, &written).unwrap();
    hook.after_write(&path);
    // Saved over at once: the version is still what this save wrote.
    std::fs::write(&path, b"\xD0\xCF\x11\xE0 later").unwrap();
    hook.flush();
    let m = store.manifest(&lineage).unwrap().unwrap();
    assert_eq!(m.versions.len(), 1);
    assert_eq!(store.read(&lineage, &m.versions[0].id).unwrap(), written);
}

#[test]
fn derived_saves_start_their_own_history_and_keep_nothing() {
    use kantor_core::save_hook::SaveHook as _;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("history"));
    let hook = HistoryHook::new(store.clone(), Policy::default());
    let source = dir.path().join("Surat.docx");
    let src = hook.before_write(&source, docx("Dear {{Name}}"));
    std::fs::write(&source, &src).unwrap();
    hook.after_write(&source);
    hook.flush();
    let s = stamp::read(&src).unwrap();

    let mut lineages = Vec::new();
    for i in 0..3 {
        let letter = dir.path().join(format!("Surat {i}.docx"));
        let out = kantor_core::save_hook::derived(|| {
            let out = hook.before_write(&letter, src.clone());
            std::fs::write(&letter, &out).unwrap();
            hook.after_write(&letter);
            out
        });
        let d = stamp::read(&out).unwrap();
        assert_ne!(d.lineage, s.lineage);
        assert_eq!(d.chain.len(), 1);
        lineages.push(d.lineage);
    }
    assert!(!kantor_core::save_hook::is_derived());
    hook.flush();
    assert_eq!(store.lineages().unwrap(), vec![s.lineage.clone()]);
    assert_eq!(
        store.manifest(&s.lineage).unwrap().unwrap().versions.len(),
        1
    );
    lineages.sort();
    lineages.dedup();
    assert_eq!(lineages.len(), 3);
}

#[test]
fn restore_keeps_a_file_edited_elsewhere_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("history"));
    let s1 = Stamp::next(None, "d");
    let v1 = stamp::write(&docx("v1"), &s1).unwrap();
    store
        .add(
            &s1.lineage,
            "a.docx",
            &v1,
            NewVersion {
                id: Some(s1.head().unwrap().version.clone()),
                ..new_version(Kind::Auto, 1)
            },
        )
        .unwrap();
    let path = dir.path().join("a.docx");
    // Already a version: nothing to do.
    assert!(
        crate::hook::keep_unkept(&store, &s1.lineage, &path, &v1, Some(&s1), None)
            .unwrap()
            .is_none()
    );
    // Edited in Word: the stamp stays, the content changed.
    let word = stamp::write(&docx("edited in Word"), &s1).unwrap();
    let kept = crate::hook::keep_unkept(
        &store,
        &s1.lineage,
        &path,
        &word,
        stamp::read(&word).as_ref(),
        None,
    )
    .unwrap()
    .unwrap();
    assert_eq!(kept.kind, Kind::Imported);
    assert_ne!(kept.id, s1.head().unwrap().version, "a new ID: v1 is taken");
    assert_eq!(store.read(&s1.lineage, &kept.id).unwrap(), word);
    // Saved with the history off (a stamp the history never saw).
    let s2 = Stamp::next(Some(&s1), "d");
    let off = stamp::write(&docx("history off"), &s2).unwrap();
    let kept = crate::hook::keep_unkept(&store, &s1.lineage, &path, &off, Some(&s2), None)
        .unwrap()
        .unwrap();
    assert_eq!(kept.id, s2.head().unwrap().version);
    assert_eq!(kept.parent, s2.head().unwrap().parent);
}

fn package_with_custom(rels_target: &str, entry: &str, custom: &[u8]) -> Vec<u8> {
    let rels = ROOT_RELS.replace(
        "</Relationships>",
        &format!(
            r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties" Target="{rels_target}"/></Relationships>"#
        ),
    );
    package(&[
        ("[Content_Types].xml", CT.into()),
        ("_rels/.rels", rels.into_bytes()),
        ("word/document.xml", document_xml("x").into_bytes()),
        (entry, custom.to_vec()),
    ])
}

const CUSTOM: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="2" name="Client"><vt:lpwstr>Dinas</vt:lpwstr></property></Properties>"#;

#[test]
fn unreadable_custom_properties_are_never_replaced() {
    let s = Stamp::next(None, "d");
    // UTF-16.
    let utf16: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain(CUSTOM.encode_utf16().flat_map(|u| u.to_le_bytes()))
        .collect();
    let p = package_with_custom("docProps/custom.xml", "docProps/custom.xml", &utf16);
    assert!(stamp::write(&p, &s).is_err());
    // A prefixed root.
    let prefixed = CUSTOM
        .replace("<Properties xmlns=", "<op:Properties xmlns:op=")
        .replace("</Properties>", "</op:Properties>")
        .replace("<property ", "<op:property ")
        .replace("</property>", "</op:property>");
    let p = package_with_custom(
        "docProps/custom.xml",
        "docProps/custom.xml",
        prefixed.as_bytes(),
    );
    assert!(stamp::write(&p, &s).is_err());
    // Not well-formed.
    let p = package_with_custom("docProps/custom.xml", "docProps/custom.xml", b"<Properties");
    assert!(stamp::write(&p, &s).is_err());
}

#[test]
fn part_names_are_matched_up_to_case() {
    let s = Stamp::next(None, "d");
    let p = package_with_custom(
        "./docProps/Custom.xml",
        "docProps/custom.xml",
        CUSTOM.as_bytes(),
    );
    let out = stamp::write(&p, &s).unwrap();
    let all = names(&out);
    let customs = all
        .iter()
        .filter(|n| n.eq_ignore_ascii_case("docProps/custom.xml"))
        .count();
    assert_eq!(customs, 1, "{all:?}");
    let c = part(&out, "docProps/custom.xml").unwrap();
    assert!(c.contains("Dinas") && c.contains(stamp::PROP_DOCUMENT));
    assert_eq!(stamp::read(&out), Some(s.clone()));

    // An unlinked custom.xml is linked and kept.
    let p = package(&[
        ("[Content_Types].xml", CT.into()),
        ("_rels/.rels", ROOT_RELS.into()),
        ("word/document.xml", document_xml("x").into_bytes()),
        ("docProps/custom.xml", CUSTOM.into()),
    ]);
    let out = stamp::write(&p, &s).unwrap();
    assert_eq!(
        names(&out)
            .iter()
            .filter(|n| n.eq_ignore_ascii_case("docProps/custom.xml"))
            .count(),
        1
    );
    assert!(part(&out, "docProps/custom.xml").unwrap().contains("Dinas"));
    assert_eq!(stamp::read(&out), Some(s));
}

#[test]
fn signatures_are_found_by_relationship_and_any_case() {
    let s = Stamp::next(None, "d");
    let upper = package(&[
        ("[Content_Types].xml", CT.into()),
        ("_rels/.rels", ROOT_RELS.into()),
        ("word/document.xml", document_xml("x").into_bytes()),
        ("_XmlSignatures/sig1.xml", b"<Signature/>".to_vec()),
    ]);
    assert!(stamp::write(&upper, &s).is_err());
    let rels = ROOT_RELS.replace(
        "</Relationships>",
        r#"<Relationship Id="rId5" Type="http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin" Target="sigs/origin.sigs"/></Relationships>"#,
    );
    let by_rel = package(&[
        ("[Content_Types].xml", CT.into()),
        ("_rels/.rels", rels.into_bytes()),
        ("word/document.xml", document_xml("x").into_bytes()),
        ("sigs/origin.sigs", Vec::new()),
    ]);
    assert!(stamp::write(&by_rel, &s).is_err());
}

#[test]
fn garbage_collection_spares_reused_blobs_and_stops_on_damaged_recipes() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("history"));
    let s = Stamp::next(None, "d");
    let a = stamp::write(&docx("a"), &s).unwrap();
    let Added::New(va) = store
        .add(&s.lineage, "", &a, new_version(Kind::Auto, 1))
        .unwrap()
    else {
        panic!()
    };
    store
        .delete(&s.lineage, std::slice::from_ref(&va.id))
        .unwrap();
    // The picture's blob, now unused, made long ago.
    let blobs: Vec<_> = walk(&dir.path().join("history/blobs"))
        .into_iter()
        .filter(|p| p.metadata().unwrap().len() > 10_000)
        .collect();
    assert!(!blobs.is_empty());
    let old = std::time::SystemTime::now() - Duration::from_secs(7200);
    for b in &blobs {
        std::fs::File::options()
            .write(true)
            .open(b)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    // Another version reuses it: it is touched, so collection spares it.
    let b = stamp::write(&docx("b"), &s).unwrap();
    store
        .add(&s.lineage, "", &b, new_version(Kind::Auto, 2))
        .unwrap();
    for p in &blobs {
        let t = p.metadata().unwrap().modified().unwrap();
        assert!(t > old + Duration::from_secs(3600), "{}", p.display());
    }

    // A recipe that can't be read: no collection at all.
    let m = store.manifest(&s.lineage).unwrap().unwrap();
    let recipe = dir
        .path()
        .join("history/docs")
        .join(&s.lineage)
        .join("recipes")
        .join(format!("{}.json", m.versions[0].id));
    std::fs::write(&recipe, b"{damaged").unwrap();
    assert!(store.collect_garbage_now().is_err());
    for p in &blobs {
        assert!(p.is_file());
    }
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}
