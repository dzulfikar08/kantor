//! Thesis format: checking a messy thesis, Apply Thesis Format (one undo
//! step, idempotent), fixes, and the profile and styles through a save.

use std::io::{Cursor, Read as _};

use chrono::{FixedOffset, NaiveDate};
use docs_engine::thesis::{Category, Fix, Profile, Role, check, detect};
use docs_engine::{
    Document, FieldContext, OBJECT, PAGE_BREAK, PageLookup, Paragraph, Position, RunProps,
    Selection,
};

fn cx() -> FieldContext {
    FieldContext {
        now: NaiveDate::from_ymd_opt(2026, 11, 29)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap(),
        offset: FixedOffset::east_opt(7 * 3600).unwrap(),
    }
}

struct OnePage;

impl PageLookup for OnePage {
    fn page_of(&self, _: Position) -> Option<usize> {
        Some(0)
    }
    fn page_number(&self, page: usize) -> u32 {
        page as u32 + 1
    }
    fn page_label(&self, page: usize) -> String {
        (page + 1).to_string()
    }
}

fn lay_out(_: &Document) -> Box<dyn PageLookup> {
    Box::new(OnePage)
}

const SEL: Selection = Selection::caret(Position::new(0, 0));

fn bold(t: &str) -> Paragraph {
    Paragraph::styled(
        t,
        RunProps {
            bold: Some(true),
            ..RunProps::default()
        },
    )
}

/// A thesis typed without styles: Word's defaults (Calibri 11, 2.54 cm
/// margins), headings as bold text, captions typed by hand, no table of
/// contents, page breaks typed before chapters.
fn messy() -> Document {
    let body = "Penelitian ini membahas pengaruh kualitas layanan terhadap kepuasan pelanggan pada usaha kecil di Kota Malang.";
    let paras = vec![
        Paragraph::new("PENGARUH KUALITAS LAYANAN TERHADAP KEPUASAN"),
        Paragraph::new("[Nama Mahasiswa]"),
        Paragraph::new("\u{c}"),
        bold("KATA PENGANTAR"),
        Paragraph::new(body),
        Paragraph::new("\u{c}"),
        bold("DAFTAR ISI"),
        Paragraph::new(""),
        Paragraph::new("\u{c}"),
        bold("BAB I"),
        bold("PENDAHULUAN"),
        bold("1.1 Latar Belakang"),
        Paragraph::new(format!(
            "{body} Menurut Sugiyono (2019), sampel  diambil secara acak."
        )),
        bold("1.3 Rumusan Masalah"),
        Paragraph::new(body),
        Paragraph::new("Tabel 1.1 Data Responden"),
        Paragraph::new("\u{c}"),
        bold("BAB II TINJAUAN PUSTAKA"),
        bold("2.1 Landasan Teori"),
        Paragraph::new(format!("{body} Hasilnya sejalan dengan (Kotler, 2016).")),
        Paragraph::new("Tabel 1.2 Hasil Uji"),
        Paragraph::new("\u{c}"),
        bold("DAFTAR PUSTAKA"),
        Paragraph::new("Sugiyono. (2019). Metode Penelitian Kuantitatif. Bandung: Alfabeta."),
        Paragraph::new("Arikunto, S. (2010). Prosedur Penelitian. Jakarta: Rineka Cipta."),
    ];
    assert!(paras.iter().any(|p| p.text == PAGE_BREAK.to_string()));
    Document::from_paragraphs(paras)
}

fn codes(issues: &[check::Issue]) -> Vec<&'static str> {
    let mut v: Vec<&str> = issues.iter().map(|i| i.code).collect();
    v.sort();
    v.dedup();
    v
}

#[test]
fn messy_thesis_findings() {
    let doc = messy();
    let p = Profile::skripsi();
    let o = detect::analyze(&doc, &p);
    assert_eq!(o.roles[9], Role::ChapterNumber { number: 1 });
    assert_eq!(o.roles[10], Role::ChapterTitle);
    let issues = check::check(&doc, &p);
    let c = codes(&issues);
    for want in [
        "no_profile",
        "margins",
        "font",
        "font_size",
        "line_spacing",
        "first_line",
        "heading_unstyled",
        "heading_number",
        "caption_typed",
        "caption_number",
        "caption_style",
        "not_referenced",
        "toc_missing",
        "numbers_missing",
        "cite_no_entry",
        "entry_not_cited",
        "double_space",
        "placeholder",
    ] {
        assert!(c.contains(&want), "{want} not found in {c:?}");
    }
    // "1.3" after "1.1": should be 1.2.
    let n = issues.iter().find(|i| i.code == "heading_number").unwrap();
    assert_eq!(n.args[1], "1.2");
    // Tabel 1.2 in Bab II should be 2.1.
    let n = issues.iter().find(|i| i.code == "caption_number").unwrap();
    assert_eq!(n.args, ["Tabel 1.2", "2.1"]);
    // Kotler (2016) isn't listed; Arikunto (2010) isn't cited.
    let n = issues.iter().find(|i| i.code == "cite_no_entry").unwrap();
    assert!(n.message.contains("Kotler"), "{}", n.message);
    let n = issues.iter().find(|i| i.code == "entry_not_cited").unwrap();
    assert!(n.message.contains("Arikunto"), "{}", n.message);
    let counts = check::counts(&issues);
    assert!(counts[&Category::Headings] >= 5);
}

#[test]
fn apply_formats_in_one_step_and_again_changes_nothing() {
    let mut doc = messy();
    let before: Vec<Paragraph> = doc.paragraphs().to_vec();
    let p = Profile::skripsi();
    let s = doc.apply_thesis_format(&p, SEL, &cx(), &mut lay_out);
    assert!(s.changed);
    assert!(s.headings >= 6, "{s:?}");
    assert_eq!(s.captions, 2);
    assert!(s.page_numbers);
    assert_eq!(s.contents, 1);
    let after = check::check(&doc, &p);
    let c = codes(&after);
    for gone in [
        "no_profile",
        "margins",
        "font",
        "font_size",
        "line_spacing",
        "first_line",
        "heading_unstyled",
        "chapter_new_page",
        "chapter_format",
        "caption_typed",
        "caption_number",
        "caption_style",
        "toc_missing",
        "toc_stale",
        "numbers_missing",
        "numbers_front",
        "numbers_restart",
        "numbers_chapter_first",
        "numbers_body",
    ] {
        assert!(!c.contains(&gone), "{gone} still found: {after:#?}");
    }
    // "BAB I" and its title are one heading now, on two lines.
    // (The table of contents' bookmark is at its start.)
    let ch = doc
        .paragraphs()
        .iter()
        .find(|q| q.props.style.as_deref() == Some("Heading1") && q.text.contains("BAB I\u{2028}"))
        .expect("chapter heading");
    assert_eq!(ch.text.replace(OBJECT, ""), "BAB I\u{2028}PENDAHULUAN");
    // Captions are numbered by fields, per chapter.
    let cap = doc
        .paragraphs()
        .iter()
        .find(|q| detect::line_text(q).starts_with("Tabel 2."))
        .expect("caption in Bab II");
    assert_eq!(detect::line_text(cap), "Tabel 2.1 Hasil Uji");
    assert!(doc.thesis_profile().is_some());
    // Again: nothing to do, no undo step.
    let paras = doc.paragraphs().to_vec();
    let s2 = doc.apply_thesis_format(&p, SEL, &cx(), &mut lay_out);
    assert!(!s2.changed, "{s2:?}");
    assert_eq!(doc.paragraphs(), paras.as_slice());
    // One undo step back to the original.
    doc.undo();
    assert_eq!(doc.paragraphs(), before.as_slice());
    assert!(!doc.can_undo());
    assert!(doc.thesis_profile().is_none());
    assert_eq!(doc.page, docs_engine::PageGeometry::default());
}

#[test]
fn fixes_one_at_a_time() {
    let mut doc = messy();
    let p = Profile::skripsi();
    let issues = check::check(&doc, &p);
    let ds = issues.iter().find(|i| i.code == "double_space").unwrap();
    let Some(Fix::DoubleSpace(i)) = ds.fix else {
        panic!("{ds:?}")
    };
    assert_eq!(
        doc.fix_thesis(&p, &[Fix::DoubleSpace(i)], SEL, &cx(), &mut lay_out),
        1
    );
    assert!(!doc.paragraphs()[i].text.contains("  "));
    // Every heading fix at once: one undo step.
    let fixes: Vec<Fix> = issues
        .iter()
        .filter(|i| i.code == "heading_unstyled")
        .filter_map(|i| i.fix)
        .collect();
    let n = doc.paragraphs().len();
    assert!(doc.fix_thesis(&p, &fixes, SEL, &cx(), &mut lay_out) >= 5);
    // BAB I and PENDAHULUAN merged.
    assert_eq!(doc.paragraphs().len(), n - 1);
    let left = check::check(&doc, &p);
    assert!(!codes(&left).contains(&"heading_unstyled"), "{left:#?}");
    doc.undo();
    assert_eq!(doc.paragraphs().len(), n);
}

#[test]
fn profile_and_styles_survive_a_save() {
    let first = messy().to_docx_bytes().unwrap();
    let mut doc = Document::open_recovered(first, None, Vec::new()).unwrap();
    let p = Profile::tesis();
    doc.apply_thesis_format(&p, SEL, &cx(), &mut lay_out);
    let bytes = doc.to_docx_bytes().unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes.clone())).unwrap();
    let mut styles = String::new();
    zip.by_name("word/styles.xml")
        .unwrap()
        .read_to_string(&mut styles)
        .unwrap();
    assert!(styles.contains("Times New Roman"), "{styles}");
    // Tesis: 1.5 lines.
    assert!(styles.contains("w:line=\"360\""), "{styles}");
    let back = Document::open_recovered(bytes, None, Vec::new()).unwrap();
    assert_eq!(back.thesis_profile().as_deref(), Some(&p));
    let h1 = back
        .paragraphs()
        .iter()
        .find(|q| {
            q.props.style.as_deref() == Some("Heading1")
                && detect::line_text(q).starts_with("BAB II")
        })
        .unwrap();
    let rp = back.resolve_para(h1);
    assert_eq!(rp.align, docs_engine::Align::Center);
    assert!(rp.page_break_before);
    let left = check::check(&back, &p);
    for gone in ["margins", "font", "heading_unstyled", "numbers_restart"] {
        assert!(!codes(&left).contains(&gone), "{gone}: {left:#?}");
    }
}
