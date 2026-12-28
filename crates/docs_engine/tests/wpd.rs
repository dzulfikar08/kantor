//! WordPerfect import, on documents written here code by code.

use std::path::Path;

use docs_engine::Document;

/// A WordPerfect 5.1 variable-length function.
fn v5(group: u8, sub: u8, data: &[u8]) -> Vec<u8> {
    let n = (data.len() as u16 + 4).to_le_bytes();
    let mut f = vec![group, sub, n[0], n[1]];
    f.extend_from_slice(data);
    f.extend([n[0], n[1], sub, group]);
    f
}

/// A WordPerfect 6 variable-length function with packet numbers.
fn v6(group: u8, sub: u8, ids: &[u16], data: &[u8]) -> Vec<u8> {
    let mut f = vec![group, sub, 0, 0, if ids.is_empty() { 0 } else { 0x80 }];
    if !ids.is_empty() {
        f.push(ids.len() as u8);
        f.extend(ids.iter().flat_map(|i| i.to_le_bytes()));
    }
    f.extend((data.len() as u16).to_le_bytes());
    f.extend_from_slice(data);
    let n = (f.len() as u16 + 3).to_le_bytes();
    f[2..4].copy_from_slice(&n);
    f.extend([n[0], n[1], group]);
    f
}

fn header(start: u32, major: u8, minor: u8) -> Vec<u8> {
    let mut h = b"\xFFWPC".to_vec();
    h.extend(start.to_le_bytes());
    h.extend([1, 0x0A, major, minor, 0, 0, 0, 0]);
    h
}

fn wp5(body: &[Vec<u8>]) -> Vec<u8> {
    let mut f = header(16, 0, 1);
    f.extend(body.concat());
    f
}

/// A WordPerfect 6 file with `packets` (type, flags, data) numbered from 1.
fn wp6(packets: &[(u8, u8, Vec<u8>)], body: &[Vec<u8>]) -> Vec<u8> {
    let mut at = 16 + 14 * (packets.len() + 1);
    let mut index = vec![2, 0];
    index.extend((packets.len() as u16 + 1).to_le_bytes());
    index.resize(14, 0);
    let mut data = Vec::new();
    for (ty, flags, d) in packets {
        index.extend([*flags, *ty, 1, 0, 0, 0]);
        index.extend((d.len() as u32).to_le_bytes());
        index.extend((at as u32).to_le_bytes());
        at += d.len();
        data.extend_from_slice(d);
    }
    let mut f = header(at as u32, 2, 1);
    f[14] = 16;
    f.extend(index);
    f.extend(data);
    f.extend(body.concat());
    f
}

/// A packet of text.
fn text_packet(text: &[u8]) -> (u8, u8, Vec<u8>) {
    let mut d = vec![1, 0, 0, 0, 0, 0];
    d.extend((text.len() as u32).to_le_bytes());
    d.extend_from_slice(text);
    (0x08, 0, d)
}

fn open(bytes: &[u8]) -> Document {
    Document::import_wpd(bytes, Path::new("letter.wpd")).expect("opens")
}

fn refused(bytes: &[u8]) -> String {
    match Document::import_wpd(bytes, Path::new("letter.wpd")) {
        Ok(_) => panic!("opened"),
        Err(e) => format!("{e:#}"),
    }
}

fn texts(d: &Document) -> Vec<&str> {
    d.paragraphs().iter().map(|p| p.text.as_str()).collect()
}

fn t(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

fn u(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A WordPerfect 5.1 letter with most of what the reader knows.
fn letter5() -> Vec<u8> {
    let mut header = vec![0; 18];
    header[7] = 1; // on all pages
    header.extend(b"Head \x02");
    let mut note = vec![0, 1, 0, 0];
    note.extend([0; 11]);
    note.extend(b"\xC3\x05\xC3\x8D\xC4\x05\xC4A note.");
    let margins = u(&[1200, 1200, 1800, 600]);
    let mut table = u(&[0, 2]);
    table.extend([0; 20 + 10]);
    table.extend([0, 0]);
    table.extend(u(&[2, 0, 0, 100, 100, 0, 0, 0, 0, 0, 1200]));
    table.extend(u(&[2400, 3600, 0, 0]));
    table.extend([0, 3]);
    let cell = |span: u8, rows: u8| v5(0xDC, 0, &[0, 0, span, rows, 0, 0, 0, 0, 0, 0, 0]);
    wp5(&[
        v5(0xD0, 0x01, &margins),
        v5(0xD5, 0x00, &header),
        // Centred, bold.
        t("\u{0}"),
        vec![0xC1, 0xE0, 0, 0, 0, 0, 0, 0, 0xC1],
        vec![0xC3, 12, 0xC3],
        t("Title"),
        vec![0xC4, 12, 0xC4],
        vec![0x0A],
        // Text over a soft line end, an accent, a note.
        t("one\rtwo"),
        vec![0xC0, 41, 1, 0xC0],
        v5(0xD6, 0x00, &note),
        vec![0x0A],
        // Automatic numbers: I. and A., then II.
        v5(0xD8, 0x01, &[0; 17]),
        t(" first\n"),
        v5(
            0xD8,
            0x01,
            &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ),
        t(" inner\n"),
        v5(0xD8, 0x01, &[0; 17]),
        t(" second\n"),
        v5(0xD2, 0x0B, &table),
        v5(0xDC, 0x01, &[0]),
        cell(1, 2),
        t("tall"),
        cell(1, 1),
        t("b1"),
        v5(0xDC, 0x01, &[0]),
        cell(0x81, 1),
        cell(1, 1),
        t("b2"),
        v5(0xDC, 0x02, &[0]),
        t("after"),
        vec![0x0C],
        t("page two"),
    ])
}

#[test]
fn wordperfect_5_letter() {
    let d = open(&letter5());
    let text = texts(&d);
    assert_eq!(text[0], "Title");
    assert!(d.paragraphs()[0].runs[0].props.bold == Some(true));
    assert!(text[1].starts_with("one twoé"), "{text:?}");
    assert_eq!(&text[2..5], ["I. first", "A. inner", "II. second"]);
    for t in ["tall", "b1", "b2", "after", "page two"] {
        assert!(text.contains(&t), "{t} in {text:?}");
    }
    // 1800 and 600 units are 1.5 and 0.5 inches.
    assert_eq!((d.page.margin_left, d.page.margin_right), (2160, 720));
    let notes: Vec<_> = d.notes().iter().filter(|n| !n.separator).collect();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].doc.paragraphs()[0].text.ends_with("A note."));
    let head: Vec<String> = d
        .stories()
        .iter()
        .map(|s| s.doc.paragraphs()[0].text.clone())
        .collect();
    assert!(head.iter().any(|h| h.starts_with("Head ")), "{head:?}");
    // Saved as .docx, opened again: the same text.
    let dir = tempfile::tempdir().expect("temp folder");
    let path = dir.path().join("letter.docx");
    let mut d = d;
    d.save_as(&path).expect("saves");
    let again = Document::open(&path).expect("opens again");
    assert_eq!(texts(&d), texts(&again));
}

/// A WordPerfect 6 document with most of what the reader knows.
fn report6() -> Vec<u8> {
    let mut font = vec![0; 22];
    let name: Vec<u8> = "Univers Regular\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    font.extend((name.len() as u16).to_le_bytes());
    font.extend(name);
    let mut note = v6(0xDD, 0x0A, &[], &[0, 0, 36]);
    note.extend(b"1");
    note.extend(v6(0xDD, 0x0B, &[], &[0]));
    note.extend(b"Deep\x80note");
    let packets = [
        (0x55, 0, font),
        text_packet(&note),
        text_packet(b"Running\x80head"),
        (0x25, 0, u(&[1, 1, 550])),
    ];
    let column = |w: u16| {
        let mut c = vec![0];
        c.extend(u(&[w, 100, 100, 0, 0]));
        c.push(0);
        c.extend([0; 5]);
        v6(0xD4, 0x2C, &[], &c)
    };
    wp6(
        &packets,
        &[
            v6(0xD6, 0x00, &[3], &[3]),
            v6(0xD3, 0x05, &[], &[2]),
            t("Report"),
            vec![0xCC],
            v6(0xD3, 0x05, &[], &[0]),
            // A hyphenated line end, then a deleted word.
            t("hyphen"),
            vec![0x83, 0xCF],
            t("ated"),
            vec![0x80, 0xF1, 0, 0, 0, 0xF1],
            t("gone"),
            vec![0xF1, 1, 0, 0, 0xF1],
            t("kept"),
            v6(0xD7, 0x00, &[2], &[0]),
            t("1"),
            v6(0xD7, 0x01, &[], &[0]),
            vec![0xCC],
            t("Page"),
            vec![0x80],
            v6(0xDA, 0x04, &[], &[1]),
            t("9"),
            v6(0xDA, 0x05, &[], &[0]),
            vec![0xCC],
            v6(0xD4, 0x2A, &[], &[0, 0, 0, 0]),
            column(3000),
            column(3000),
            v6(0xD4, 0x2B, &[], &[0]),
            vec![0xC5],
            t("a1"),
            vec![0xC6],
            t("a2"),
            vec![0xC5],
            t("b1"),
            vec![0xC6],
            t("b2"),
            vec![0xBF],
            t("end"),
        ],
    )
}

#[test]
fn wordperfect_6_report() {
    let d = open(&report6());
    let text = texts(&d);
    assert_eq!(text[0], "Report");
    // One word again, the deleted one gone.
    assert!(text[1].starts_with("hyphenated kept"), "{text:?}");
    assert!(!text.iter().any(|t| t.contains("gone")));
    assert!(!text[2].contains('9'), "the page number is a field");
    for t in ["a1", "a2", "b1", "b2", "end"] {
        assert!(text.contains(&t), "{t} in {text:?}");
    }
    let title = &d.paragraphs()[0];
    let look = d.resolve_run(title, &title.runs[0].props);
    assert_eq!((look.font.as_str(), look.size_pt), ("Arial", 11.0));
    let notes: Vec<_> = d.notes().iter().filter(|n| !n.separator).collect();
    assert!(notes[0].doc.paragraphs()[0].text.ends_with("Deep note"));
    assert!(!notes[0].doc.paragraphs()[0].text.contains('1'));
}

#[test]
fn a_missing_end_code_keeps_the_text() {
    // The note's number never ends: the text comes back.
    let long = "word ".repeat(2000).replace(' ', "\u{80}");
    let body: Vec<u8> = long.chars().map(|c| c as u8).collect();
    let d = open(&wp6(
        &[text_packet(b"note")],
        &[v6(0xD7, 0x00, &[1], &[0]), body],
    ));
    assert!(texts(&d)[0].len() > 4000);
}

#[test]
fn what_cannot_be_opened_says_why() {
    let mut locked = letter5();
    locked[12] = 7;
    assert!(refused(&locked).contains("password-protected"));
    let mut mac = letter5();
    (mac[9], mac[10]) = (0x2C, 3);
    assert!(refused(&mac).contains("for the Mac"));
    let mut picture = letter5();
    picture[9] = 0x16;
    assert!(refused(&picture).contains("not a document"));
    let mut newer = letter5();
    newer[10] = 9;
    assert!(refused(&newer).contains("version"));
    assert!(refused(b"just some text").contains("4.2"));
    assert!(refused(&letter5()[..12]).contains("damaged"));
    let mut far = letter5();
    far[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(refused(&far).contains("damaged"));
}

#[test]
fn files_are_told_apart_by_content() {
    let dir = tempfile::tempdir().expect("temp folder");
    let at = |name: &str, bytes: &[u8]| {
        let p = dir.path().join(name);
        std::fs::write(&p, bytes).expect("writes");
        p
    };
    // Old files often have no extension, or .doc.
    for name in ["LETTER", "letter.doc", "letter.wpd"] {
        let p = at(name, &letter5());
        assert!(docs_engine::is_import_path(&p), "{name}");
        let d = Document::open(&p).expect(name);
        assert_eq!(texts(&d)[0], "Title");
        assert!(d.path().is_none(), "saving never writes over the original");
    }
    // An RTF file under a WordPerfect name.
    let p = at("rich.wpd", b"{\\rtf1 hello\\par}");
    assert_eq!(texts(&Document::open(&p).expect("opens"))[0], "hello");
    let p = at("old.wpd", b"\xCB\x0A\x01plain");
    let e = format!("{:#}", Document::open(&p).err().expect("refused"));
    assert!(e.contains("WordPerfect 4.2"), "{e}");
}

/// Damaged files: cut short, bytes changed, blocks repeated. They open or
/// are refused; they never panic or take long.
#[test]
fn damage_never_panics() {
    let start = std::time::Instant::now();
    let mut x = 0x2545_F491u32;
    let mut next = |n: usize| {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as usize % n.max(1)
    };
    for whole in [letter5(), report6()] {
        for n in (0..whole.len()).step_by(3) {
            let _ = Document::import_wpd(&whole[..n], Path::new("x.wpd"));
        }
        for _ in 0..400 {
            let mut b = whole.clone();
            for _ in 0..1 + next(6) {
                let i = 16 + next(b.len() - 16);
                b[i] = [0, 0xFF, 0x7F, 0x80, next(256) as u8][next(5)];
            }
            if next(4) == 0 {
                let from = 16 + next(b.len() - 16);
                let block = b[from..].to_vec();
                b.extend(block);
            }
            let _ = Document::import_wpd(&b, Path::new("x.wpd"));
        }
    }
    assert!(start.elapsed().as_secs() < 60);
}

#[test]
fn notes_inside_themselves_end() {
    // Text packet 1 holds a header that is packet 1 again, many times.
    let mut own = Vec::new();
    for _ in 0..40 {
        own.extend(v6(0xD6, 0x00, &[1], &[3]));
        own.extend(v6(0xD7, 0x00, &[1], &[0]));
        own.extend(v6(0xD7, 0x01, &[], &[0]));
    }
    let start = std::time::Instant::now();
    let _ = open(&wp6(&[text_packet(&own)], &[own.clone(), t("end")]));
    assert!(start.elapsed().as_secs() < 20);
}
