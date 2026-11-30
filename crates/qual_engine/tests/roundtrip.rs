//! Transcripts stay the user's files: importing reads them and never
//! writes; the project saves and opens with its codes; an edited
//! transcript is read again with the segments on their words.

use docs_engine::{Document, Paragraph};
use qual_engine::{By, Lang, Project, ReportOptions};

fn write_docx(path: &std::path::Path, lines: &[&str]) {
    let mut doc = Document::from_paragraphs(lines.iter().map(|l| Paragraph::new(*l)).collect());
    doc.save_as(path).unwrap();
}

#[test]
fn docx_transcript_is_read_not_written_and_codes_survive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let docx = dir.path().join("Informan 1.docx");
    write_docx(
        &docx,
        &[
            "Peneliti: Bagaimana pengalaman Ibu mengajar daring?",
            "Informan 1: Awalnya bingung, sinyal sering putus dan siswa tidak menyalakan kamera.",
            "Peneliti: Apa yang membantu?",
            "Informan 1: Grup WhatsApp kelas. Orang tua ikut mengingatkan tugas.",
        ],
    );
    let before = std::fs::read(&docx).unwrap();
    let mut p = Project::new("Guru daring", "Ani");
    let s = p.import_file(&docx, false).unwrap();
    assert_eq!(
        std::fs::read(&docx).unwrap(),
        before,
        "the transcript was written"
    );
    // The file still opens as it was (a plain .docx reader sees the same text).
    let again = Document::open(&docx).unwrap();
    assert_eq!(again.paragraphs().len(), 4);
    let text = p.source(s).unwrap().text.clone();
    assert_eq!(text.lines().count(), 4);
    let code = p.add_code("Kendala teknis", None).unwrap();
    let a = text.find("sinyal").unwrap();
    let b = text.find(" dan siswa").unwrap();
    p.apply_code(s, a..b, code).unwrap();
    let support = p.add_code("Dukungan orang tua", None).unwrap();
    let c = text.find("Orang tua").unwrap();
    p.apply_code(s, c..text.len(), support).unwrap();

    let file = dir.path().join("Analisis.kqual");
    qual_engine::save(&p, &file).unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("\"path\": \"Informan 1.docx\""), "{saved}");
    let q = qual_engine::load(&file, "Ani").unwrap();
    assert_eq!(q.segments, p.segments);
    assert_eq!(q.codes, p.codes);
    let quote = q.retrieve(code, false);
    assert_eq!(quote[0].text, "sinyal sering putus");
    assert_eq!(quote[0].case_name.as_deref(), Some("Informan 1"));
    assert_eq!(quote[0].line, 2);

    // The student edits the transcript in Word; the project reads it again.
    write_docx(
        &docx,
        &[
            "Transkrip wawancara, 12 Maret 2026",
            "Peneliti: Bagaimana pengalaman Ibu mengajar daring?",
            "Informan 1: Awalnya bingung, sinyal internet sering putus dan siswa tidak menyalakan kamera.",
            "Peneliti: Apa yang membantu?",
            "Informan 1: Grup WhatsApp kelas. Orang tua ikut mengingatkan tugas.",
        ],
    );
    let mut q = q;
    let refreshed = q.refresh_sources(&file);
    assert_eq!(refreshed.len(), 1);
    assert_eq!(refreshed[0].lost, 0);
    let quote = q.retrieve(code, false);
    assert_eq!(quote[0].text, "sinyal internet sering putus");
    assert_eq!(quote[0].line, 3);
    let quote = q.retrieve(support, false);
    assert_eq!(quote[0].text, "Orang tua ikut mengingatkan tugas.");
    // Nothing changed the second time.
    assert!(q.refresh_sources(&file).is_empty());
}

#[test]
fn text_and_qdpx_and_reports() {
    let dir = tempfile::tempdir().unwrap();
    let txt = dir.path().join("fgd.txt");
    std::fs::write(
        &txt,
        "Moderator: Apa kendala belajar daring?\r\nSiswa A: Kuota mahal.\r\nSiswa B: Sinyal susah di desa.\r\nSiswa A: Iya, harus ke balai desa.\r\n",
    )
    .unwrap();
    let mut p = Project::new("FGD", "Ani");
    let s = p.import_file(&txt, true).unwrap();
    assert_eq!(p.cases.len(), 2);
    let k = p.add_code("Akses internet", None).unwrap();
    let text = p.source(s).unwrap().text.clone();
    for w in [
        "Kuota mahal.",
        "Sinyal susah di desa.",
        "harus ke balai desa.",
    ] {
        let a = text.find(w).unwrap();
        p.apply_code(s, a..a + w.len(), k).unwrap();
    }
    let m = p.code_matrix(By::Case, None);
    assert_eq!(m.cols, ["Siswa A", "Siswa B"]);
    assert_eq!(m.cells, [[2, 1]]);
    // REFI-QDA out and back.
    let bytes = qual_engine::qdpx::export(&p).unwrap();
    let path = dir.path().join("fgd.qdpx");
    std::fs::write(&path, &bytes).unwrap();
    let back = qual_engine::load(&path, "Ani").unwrap();
    assert_eq!(back.segments.len(), 3);
    assert_eq!(back.sources[0].text, p.sources[0].text);
    // Report and workbook JSON.
    let doc = qual_engine::report::report_doc(
        &p,
        &ReportOptions {
            lang: Lang::En,
            ..ReportOptions::default()
        },
    );
    let s = doc.to_string();
    assert!(s.contains("Theme 1: Akses internet"), "{s}");
    assert!(s.contains("(Siswa A, fgd, line 2)"), "{s}");
    let book = qual_engine::report::workbook(&p, Lang::Id);
    assert_eq!(book["sheets"][1]["name"], "Kode x Informan");
    assert_eq!(book["sheets"][1]["rows"][1][3], 3);
}
