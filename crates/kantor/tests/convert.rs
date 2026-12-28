//! `kantor convert` end to end: runs the real binary (no window is opened,
//! so this works headless in CI).

use std::path::Path;
use std::process::{Command, Output};

use docs_engine::{Document, Selection};

fn kantor(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kantor"))
        .current_dir(dir)
        .arg("convert")
        .args(args)
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .output()
        .expect("kantor runs")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn docx(dir: &Path, name: &str, text: &str) {
    let mut doc = Document::new();
    doc.insert_text(Selection::default(), text, None);
    doc.save_as(&dir.join(name)).unwrap();
}

#[test]
fn rtf_to_pdf_and_docx() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    std::fs::write(
        d.join("memo.rtf"),
        r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\f0 Rapat dimulai pukul \b sembilan\b0 .{\footnote x}\par}",
    )
    .unwrap();
    let out = kantor(d, &["memo.rtf", "memo.pdf"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        std::fs::read(d.join("memo.pdf"))
            .unwrap()
            .starts_with(b"%PDF-")
    );
    assert!(stderr(&out).contains("note: memo.rtf: footnotes were left out"));
    let out = kantor(d, &["memo.rtf", "memo.docx"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 paragraph"));
    let doc = Document::open(&d.join("memo.docx")).unwrap();
    assert_eq!(doc.paragraphs()[0].text, "Rapat dimulai pukul sembilan.");
    assert!(!doc.is_imported());
}

#[test]
fn wordperfect_to_pdf_and_docx() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    // A WordPerfect 5.1 file: its header, then text with a bold word.
    let mut wpd = b"\xFFWPC\x10\0\0\0\x01\x0A\0\x01\0\0\0\0".to_vec();
    wpd.extend(b"Rapat dimulai pukul \xC3\x0C\xC3sembilan\xC4\x0C\xC4.\n");
    std::fs::write(d.join("memo.wpd"), &wpd).unwrap();
    for to in ["memo.pdf", "memo.docx"] {
        let out = kantor(d, &["memo.wpd", to]);
        assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    }
    let doc = Document::open(&d.join("memo.docx")).unwrap();
    assert_eq!(doc.paragraphs()[0].text, "Rapat dimulai pukul sembilan.");
    // The original is untouched; a locked file says what's wrong.
    assert_eq!(std::fs::read(d.join("memo.wpd")).unwrap(), wpd);
    wpd[12] = 1;
    std::fs::write(d.join("locked.wpd"), &wpd).unwrap();
    let out = kantor(d, &["locked.wpd", "locked.pdf"]);
    assert_ne!(out.status.code(), Some(0));
    assert!(stderr(&out).contains("password-protected"));
}

#[test]
fn docx_to_pdf_and_refusing_to_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    docx(d, "memo.docx", "Rapat dimulai pukul sembilan.");
    let out = kantor(d, &["memo.docx", "memo.pdf"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let pdf = std::fs::read(d.join("memo.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 page"));

    // Exists: refused without -f, the file is left alone.
    std::fs::write(d.join("memo.pdf"), b"keep").unwrap();
    let out = kantor(d, &["memo.docx", "memo.pdf"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("use -f to overwrite"),
        "{}",
        stderr(&out)
    );
    assert_eq!(std::fs::read(d.join("memo.pdf")).unwrap(), b"keep");
    let out = kantor(d, &["-f", "memo.docx", "memo.pdf"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        std::fs::read(d.join("memo.pdf"))
            .unwrap()
            .starts_with(b"%PDF-")
    );
}

/// The refusal reaches the terminal even when stdout goes nowhere
/// (`kantor convert a.docx a.pdf > /dev/null`): the hint is on stderr.
#[test]
fn refusal_hint_is_on_stderr_with_stdout_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    docx(d, "memo.docx", "Rapat.");
    std::fs::write(d.join("memo.pdf"), b"keep").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_kantor"))
        .current_dir(d)
        .args(["convert", "memo.docx", "memo.pdf"])
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("kantor runs");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("memo.pdf exists (use -f to overwrite)"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn several_inputs_into_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    docx(d, "a.docx", "satu");
    docx(d, "b.docx", "dua");
    std::fs::create_dir(d.join("out")).unwrap();
    let out = kantor(
        d,
        &["-o", "out", "--to", "pdf", "a.docx", "b.docx", "c.docx"],
    );
    // c.docx is missing: the others still convert, the exit status says 1.
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("c.docx: no such file"),
        "{}",
        stderr(&out)
    );
    assert!(d.join("out/a.pdf").is_file() && d.join("out/b.pdf").is_file());
}

#[test]
fn spreadsheets_convert_between_csv_tsv_and_xlsx() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    std::fs::write(d.join("data.csv"), "Item,Qty\nPompa,3\nKompresor,5\n").unwrap();
    let out = kantor(d, &["data.csv", "data.xlsx"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let out = kantor(d, &["--sheet", "1", "data.xlsx", "data.tsv"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let tsv = std::fs::read_to_string(d.join("data.tsv")).unwrap();
    assert_eq!(tsv.lines().next(), Some("Item\tQty"));
    assert!(tsv.contains("Kompresor\t5"));

    let out = kantor(d, &["--sheet", "Nope", "data.xlsx", "x.csv"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("no sheet \"Nope\""),
        "{}",
        stderr(&out)
    );
}

#[test]
fn usage_errors_exit_2_with_the_supported_list() {
    let dir = tempfile::tempdir().unwrap();
    let out = kantor(dir.path(), &["book.pdf", "book.png"]);
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(err.contains(".pdf to .png is not supported yet"), "{err}");
    assert!(err.contains("Supported conversions"), "{err}");

    let out = kantor(dir.path(), &["--help"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("usage: kantor convert"));

    let top = Command::new(env!("CARGO_BIN_EXE_kantor"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&top.stdout).contains("kantor convert"));
}

#[test]
fn xlsx_to_pdf_as_excel_prints() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/corpus/print/print.xlsx"
        ),
        d.join("print.xlsx"),
    )
    .unwrap();
    // Every visible sheet (the hidden one is left out).
    let out = kantor(d, &["print.xlsx", "all.pdf"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(String::from_utf8_lossy(&out.stdout).contains("pages"));
    let pdf = std::fs::read(d.join("all.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    // One sheet, fitted on one landscape F4 page.
    let out = kantor(
        d,
        &[
            "--sheet",
            "Report",
            "--fit-page",
            "--landscape",
            "--paper",
            "f4",
            "print.xlsx",
            "one.pdf",
        ],
    );
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(String::from_utf8_lossy(&out.stdout).contains("(1 page,"));
    let out = kantor(d, &["--sheet", "Nope", "print.xlsx", "x.pdf"]);
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn pptx_to_pdf_one_page_per_slide() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut p = slides_engine::Presentation::new();
    p.new_slide(Some(0)).unwrap();
    p.new_slide(Some(1)).unwrap();
    p.save_as(&d.join("deck.pptx")).unwrap();
    let out = kantor(d, &["deck.pptx", "deck.pdf"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("3 pages"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let pdf = std::fs::read(d.join("deck.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/MediaBox[0 0 960 540]"), "16:9 slide size");
    // Other pairs from a presentation are still refused.
    let out = kantor(d, &["deck.pptx", "deck.xlsx"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains(".pptx to .xlsx is not supported"));
    // Slides as pictures.
    let out = kantor(
        d,
        &["-o", ".", "--to", "png", "--width", "320", "deck.pptx"],
    );
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    for n in 1..=3 {
        let png = std::fs::read(d.join(format!("deck-0{n}.png"))).unwrap();
        assert_eq!(&png[16..24], &[0, 0, 1, 64, 0, 0, 0, 180]);
    }
    let out = kantor(d, &["--contact-sheet", "deck.pptx", "sheet.png"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert!(d.join("sheet.png").is_file());
}
