//! Thesis format: checking a messy thesis, Apply Thesis Format (one undo
//! step, idempotent), fixes, and the profile and styles through a save.

use std::io::{Cursor, Read as _};

use chrono::{FixedOffset, NaiveDate};
use std::sync::Arc;

use docs_engine::thesis::{AppendixNumbers, Category, Fix, Profile, Role, check, detect};
use docs_engine::{
    Document, FieldContext, HfKind, HfType, Image, Level, OBJECT, Object, Opaque, PAGE_BREAK,
    PageLookup, Paragraph, Position, ResolvedLine, RunProps, Selection,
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
    Document::from_paragraphs(messy_paras())
}

fn messy_paras() -> Vec<Paragraph> {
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
    paras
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

fn has(issues: &[check::Issue], code: &str) -> bool {
    issues.iter().any(|i| i.code == code)
}

/// A running title in the header stays; only the page number is placed.
#[test]
fn apply_keeps_a_running_header() {
    let mut doc = messy();
    assert!(doc.set_hf_text(
        0,
        HfKind::Header,
        HfType::Default,
        "Pengaruh Kualitas Layanan",
        None,
        SEL
    ));
    assert!(doc.set_hf_text(
        0,
        HfKind::Footer,
        HfType::Default,
        "Universitas Contoh",
        None,
        SEL
    ));
    let p = Profile::skripsi();
    let s = doc.apply_thesis_format(&p, SEL, &cx(), &mut lay_out);
    assert!(s.page_numbers);
    assert!(
        s.kept
            .iter()
            .any(|k| !k.footer && k.text.contains("Pengaruh") && !k.number_in_text),
        "{s:?}"
    );
    assert!(
        s.kept
            .iter()
            .any(|k| k.footer && k.text.contains("Universitas"))
    );
    let o = detect::analyze(&doc, &p);
    let secs = doc.sections();
    let si = doc.section_of(o.body_start.unwrap());
    let text_of = |kind, ty| {
        let k = doc.story_index_for(&secs, si, kind, ty).expect("a story");
        let paras = doc.stories()[k].doc.paragraphs();
        let text: Vec<String> = paras.iter().map(detect::line_text).collect();
        (text.join("|"), Document::page_fields_in(paras))
    };
    // Other pages: the title and the number (top right).
    let (t, n) = text_of(HfKind::Header, HfType::Default);
    assert!(t.contains("Pengaruh Kualitas Layanan"), "{t}");
    assert_eq!(n, 1);
    // The chapter's first page: the title kept, its number in the footer.
    let (t, n) = text_of(HfKind::Header, HfType::First);
    assert!(t.contains("Pengaruh"), "{t}");
    assert_eq!(n, 0);
    let (t, n) = text_of(HfKind::Footer, HfType::First);
    assert!(t.contains("Universitas Contoh"), "{t}");
    assert_eq!(n, 1);
    let left = check::check(&doc, &p);
    for gone in [
        "numbers_missing",
        "numbers_front",
        "numbers_restart",
        "numbers_chapter_first",
        "numbers_body",
    ] {
        assert!(!has(&left, gone), "{gone}: {left:#?}");
    }
    let paras = doc.paragraphs().to_vec();
    assert!(
        !doc.apply_thesis_format(&p, SEL, &cx(), &mut lay_out)
            .changed
    );
    assert_eq!(doc.paragraphs(), paras.as_slice());
}

/// A number typed in its text ("Halaman 3") stays where it is.
#[test]
fn a_number_inside_footer_text_is_left() {
    let mut doc = messy();
    assert!(doc.set_hf_text(
        0,
        HfKind::Footer,
        HfType::Default,
        "Halaman {PAGE}",
        None,
        SEL
    ));
    let s = doc.apply_thesis_format(&Profile::skripsi(), SEL, &cx(), &mut lay_out);
    assert!(s.kept.iter().any(|k| k.footer && k.number_in_text), "{s:?}");
}

fn picture(cm_wide: f64, cm_high: f64) -> Paragraph {
    let (cx, cy) = ((cm_wide * 360000.0) as i64, (cm_high * 360000.0) as i64);
    let mut p = Paragraph::default();
    p.push_object(
        Object::Image(Arc::new(Image {
            rel_id: "rIdPic1".into(),
            cx,
            cy,
            descr: String::new(),
            xml: Some(
                format!(
                    "<w:drawing><wp:inline><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></wp:inline></w:drawing>"
                )
                .into(),
            ),
            doc_pr: 7,
            part: "word/media/pic1.png".into(),
        })),
        RunProps::default(),
        None,
    );
    p
}

/// The messy thesis with a table as wide as Word's default text area
/// (15.92 cm: wider than the skripsi's 14 cm), its caption typed under it,
/// and a 16 cm picture with its caption above it.
fn messy_wide() -> Document {
    let mut paras = messy_paras();
    // Before "Tabel 1.2 Hasil Uji" in Bab II: a picture, captioned above.
    let at = paras
        .iter()
        .position(|p| p.text.starts_with("Tabel 1.2"))
        .unwrap();
    paras.insert(at, Paragraph::new("Gambar 2.1 Kerangka Pemikiran"));
    paras.insert(at + 1, picture(16.0, 8.0));
    let mut doc = Document::from_paragraphs(paras);
    // After "1.3 Rumusan Masalah"'s text, before "Tabel 1.1 Data Responden".
    let k = doc
        .paragraphs()
        .iter()
        .position(|p| p.text.starts_with("Tabel 1.1"))
        .unwrap();
    doc.insert_table(Selection::caret(Position::new(k - 1, 0)), 2, 3)
        .unwrap();
    doc
}

fn table_grid(doc: &Document) -> Vec<u32> {
    let id = doc
        .paragraphs()
        .iter()
        .find_map(|p| p.cell.map(|c| c.table))
        .unwrap();
    doc.table(id).unwrap().column_widths(1)
}

#[test]
fn wide_tables_and_pictures_fit_and_captions_move() {
    let p = Profile::skripsi();
    let doc = messy_wide();
    let issues = check::check(&doc, &p);
    for want in [
        "table_too_wide",
        "figure_too_wide",
        "caption_table_below",
        "caption_figure_above",
    ] {
        assert!(has(&issues, want), "{want}: {issues:#?}");
    }
    let wide = issues.iter().find(|i| i.code == "table_too_wide").unwrap();
    assert_eq!(wide.args[1], "14");
    // Each fix on its own.
    let mut one = messy_wide();
    for code in ["table_too_wide", "caption_table_below"] {
        let fix = check::check(&one, &p)
            .into_iter()
            .find(|i| i.code == code)
            .and_then(|i| i.fix)
            .unwrap();
        assert!(matches!(fix, Fix::FitWidth(_) | Fix::MoveCaption(_)));
        assert_eq!(
            one.fix_thesis(&p, &[fix], SEL, &cx(), &mut lay_out),
            1,
            "{code}"
        );
        assert!(!has(&check::check(&one, &p), code), "{code}");
    }
    // The caption is right above the table now, kept with it.
    let cap = one
        .paragraphs()
        .iter()
        .position(|q| q.text.starts_with("Tabel 1.1"))
        .unwrap();
    assert!(one.paragraphs()[cap + 1].cell.is_some());
    assert!(
        one.paragraphs()[cap]
            .props
            .extras
            .iter()
            .any(|x| x.contains("keepNext"))
    );
    // Apply does all of it, once.
    let mut doc = messy_wide();
    let before = table_grid(&doc);
    let s = doc.apply_thesis_format(&p, SEL, &cx(), &mut lay_out);
    assert_eq!(s.fitted, 2, "{s:?}");
    assert_eq!(s.moved, 2, "{s:?}");
    let after = table_grid(&doc);
    let width = p.text_width(None);
    assert!(after.iter().sum::<u32>() <= width, "{after:?}");
    assert!(after.iter().sum::<u32>() + 10 >= width, "{after:?}");
    // Columns keep their proportions.
    let r = |v: &[u32]| v[0] as f64 / v.iter().sum::<u32>() as f64;
    assert!((r(&before) - r(&after)).abs() < 0.01);
    let pic = doc
        .paragraphs()
        .iter()
        .find_map(|q| {
            q.objects().find_map(|(_, o)| match o {
                Object::Image(i) => Some(i.clone()),
                _ => None,
            })
        })
        .unwrap();
    assert!(pic.cx <= width as i64 * 635);
    assert!((pic.cx as f64 / pic.cy as f64 - 2.0).abs() < 0.01);
    assert!(
        pic.xml
            .as_deref()
            .unwrap()
            .contains(&format!("cx=\"{}\"", pic.cx))
    );
    // The figure's caption is below it now.
    let fig = doc.paragraphs().iter().position(detect::is_figure).unwrap();
    assert!(detect::line_text(&doc.paragraphs()[fig + 1]).starts_with("Gambar 2.1"));
    let left = check::check(&doc, &p);
    for gone in [
        "table_too_wide",
        "figure_too_wide",
        "caption_table_below",
        "caption_figure_above",
    ] {
        assert!(!has(&left, gone), "{gone}: {left:#?}");
    }
    let paras = doc.paragraphs().to_vec();
    assert!(
        !doc.apply_thesis_format(&p, SEL, &cx(), &mut lay_out)
            .changed
    );
    assert_eq!(doc.paragraphs(), paras.as_slice());
    // Only chapter and back matter headings start pages: no stray page
    // break before a table, caption or text (a page holding only a table).
    for (i, q) in doc.paragraphs().iter().enumerate() {
        let rp = doc.resolve_para(q);
        if rp.page_break_before || q.text.contains(PAGE_BREAK) {
            assert_eq!(
                q.props.style.as_deref(),
                Some("Heading1"),
                "{i}: {:?}",
                q.text
            );
        }
    }
}

/// Body spacing only in body text: the title page, table cells and the
/// bibliography keep theirs.
#[test]
fn title_page_tables_and_bibliography_keep_single_spacing() {
    let p = Profile::skripsi();
    let mut doc = messy_wide();
    doc.apply_thesis_format(&p, SEL, &cx(), &mut lay_out);
    let line = |q: &Paragraph| match doc.resolve_para(q).line {
        ResolvedLine::Multiple(m) => m,
        other => panic!("{other:?}"),
    };
    let paras = doc.paragraphs();
    let title = &paras[0];
    assert!(detect::line_text(title).starts_with("PENGARUH"));
    assert!((line(title) - 1.0).abs() < 0.01, "{}", line(title));
    assert!(doc.resolve_para(title).first_line_pt.abs() < 0.1);
    let cell = paras.iter().find(|q| q.cell.is_some()).unwrap();
    assert!((line(cell) - 1.0).abs() < 0.01);
    assert!(doc.resolve_para(cell).first_line_pt.abs() < 0.1);
    let entry = paras
        .iter()
        .find(|q| detect::line_text(q).starts_with("Sugiyono. (2019)"))
        .unwrap();
    assert!((line(entry) - 1.0).abs() < 0.01);
    assert!((doc.resolve_para(entry).space_after_pt - 12.0).abs() < 0.1);
    // Body text is double spaced.
    let body = paras
        .iter()
        .find(|q| detect::line_text(q).starts_with("Penelitian ini membahas") && q.cell.is_none())
        .unwrap();
    assert!((line(body) - 2.0).abs() < 0.01);
    // A profile with no blank line between entries.
    let mut q = Profile::skripsi();
    q.bibliography.space_after_pt = 0.0;
    let mut doc2 = messy();
    doc2.apply_thesis_format(&q, SEL, &cx(), &mut lay_out);
    let entry = doc2
        .paragraphs()
        .iter()
        .find(|x| detect::line_text(x).starts_with("Sugiyono. (2019)"))
        .unwrap();
    assert!(doc2.resolve_para(entry).space_after_pt.abs() < 0.1);
}

fn equation(text: &str) -> Object {
    Object::Opaque(Arc::new(Opaque {
        level: Level::Para,
        xml: format!("<m:oMathPara><m:oMath><m:r><m:t>{text}</m:t></m:r></m:oMath></m:oMathPara>"),
        label: text.into(),
    }))
}

#[test]
fn equations_appendices_and_bibliography_order() {
    let p = Profile::skripsi();
    let mut paras = messy_paras();
    let at = paras
        .iter()
        .position(|q| q.text.starts_with("1.3 Rumusan"))
        .unwrap();
    // (1.1) as Word numbers it; then (1.3) typed with spaces, not a tab.
    let mut e1 = Paragraph::default();
    e1.push_object(equation("Y=a+bX#(1.1)"), RunProps::default(), None);
    let mut e2 = Paragraph::default();
    e2.push_object(equation("Z=c"), RunProps::default(), None);
    e2.push("   (1.3)", RunProps::default());
    paras.insert(at, e1);
    paras.insert(at + 1, e2);
    // Appendices after the bibliography: 1 then 3.
    paras.push(bold("LAMPIRAN 1 KUESIONER"));
    paras.push(Paragraph::new("Daftar pertanyaan."));
    paras.push(bold("LAMPIRAN 3 DATA MENTAH"));
    let mut doc = Document::from_paragraphs(paras);
    let issues = check::check(&doc, &p);
    let n = issues.iter().find(|i| i.code == "equation_number").unwrap();
    assert_eq!(n.args, ["(1.3)", "(1.2)"]);
    let n = issues
        .iter()
        .find(|i| i.code == "equation_number_place")
        .unwrap();
    assert_eq!(n.args, ["(1.3)"]);
    assert_eq!(
        issues
            .iter()
            .filter(|i| i.code == "equation_number_place")
            .count(),
        1
    );
    let a = issues.iter().find(|i| i.code == "appendix_number").unwrap();
    assert_eq!(a.args[1], "2");
    // The bibliography: Sugiyono before Arikunto.
    let b = issues.iter().find(|i| i.code == "bib_unsorted").unwrap();
    assert!(b.message.contains("Arikunto"), "{}", b.message);
    let fixes: Vec<Fix> = issues
        .iter()
        .filter(|i| matches!(i.code, "appendix_number" | "bib_unsorted"))
        .filter_map(|i| i.fix)
        .collect();
    assert_eq!(doc.fix_thesis(&p, &fixes, SEL, &cx(), &mut lay_out), 2);
    let left = check::check(&doc, &p);
    assert!(
        !has(&left, "appendix_number") && !has(&left, "bib_unsorted"),
        "{left:#?}"
    );
    let texts: Vec<String> = doc.paragraphs().iter().map(detect::line_text).collect();
    let a = texts
        .iter()
        .position(|t| t.starts_with("Arikunto"))
        .unwrap();
    let s = texts
        .iter()
        .position(|t| t.starts_with("Sugiyono."))
        .unwrap();
    assert!(a < s);
    assert!(texts.iter().any(|t| t == "LAMPIRAN 2 DATA MENTAH"));
    // Appendix A, B for a profile that letters them.
    let mut q = Profile::skripsi();
    q.parts.appendix_numbers = AppendixNumbers::Letter;
    let a = check::check(&doc, &q)
        .into_iter()
        .find(|i| i.code == "appendix_number")
        .unwrap();
    assert_eq!(a.args[1], "A");
}

#[test]
fn english_plurals_in_messages() {
    assert_eq!(check::plurals("1 time{s}"), "1 time");
    assert_eq!(
        check::plurals("3 time{s}, 1 section{s} changed"),
        "3 times, 1 section changed"
    );
    assert_eq!(check::plurals("11 time{s}"), "11 times");
    assert_eq!(
        check::plurals("A4 paper (1 section{s} changed), (13 style{s} set)"),
        "A4 paper (1 section changed), (13 styles set)"
    );
    assert_eq!(
        check::fill(
            "Decimals are written with a comma {} time{s} and with a point {} time{s} (for example {})",
            &["1".into(), "4".into(), "2.5".into()]
        ),
        "Decimals are written with a comma 1 time and with a point 4 times (for example 2.5)"
    );
}
