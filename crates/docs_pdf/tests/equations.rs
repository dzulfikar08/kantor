//! Equations in Word files: LibreOffice's public math test documents
//! (`tests/corpus/docx/math`, see the corpus README) and documents Kantor
//! writes. Every equation reads, converts to LaTeX that reads back, lays
//! out and draws; unedited equations are saved as they were; new ones
//! reopen as the same equations.

use std::io::Read as _;
use std::path::PathBuf;

use docs_engine::{Document, Position, Selection};
use docs_layout::{Engine, RunSource};

fn fixtures() -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/docx/math");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "docx"))
        .collect();
    v.sort();
    assert!(v.len() >= 10, "{dir:?}");
    v
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

/// The top-level `m:oMathPara` / `m:oMath` elements of a part, as written.
fn math_fragments(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<m:oMath") {
        let tail = &rest[i..];
        let para = tail.starts_with("<m:oMathPara");
        let close = if para { "</m:oMathPara>" } else { "</m:oMath>" };
        let Some(j) = tail.find(close) else { break };
        out.push(tail[..j + close.len()].to_owned());
        rest = &tail[j + close.len()..];
    }
    out
}

#[test]
fn every_equation_reads_lays_out_and_draws() {
    let mut engine = Engine::new();
    for f in fixtures() {
        let doc = Document::open(&f).unwrap();
        let eqs = doc.equations();
        assert!(!eqs.is_empty(), "{f:?}: no equations");
        for (pos, display, latex) in &eqs {
            kantor_math::latex::parse(latex, *display)
                .unwrap_or_else(|e| panic!("{f:?} {pos:?}: {latex}: {e}"));
        }
        let laid = docs_pdf::lay_out(&doc, &mut engine);
        let math_runs: usize = (0..laid.paged.pages.len())
            .map(|p| {
                laid.paged
                    .glyph_runs(p)
                    .iter()
                    .filter(|r| matches!(r.source, RunSource::Math(_)))
                    .count()
            })
            .sum();
        assert!(math_runs > 0, "{f:?}: no equation drawn");
        let pdf = docs_pdf::export(&doc, &mut engine).unwrap();
        assert!(pdf.starts_with(b"%PDF"), "{f:?}");
    }
}

#[test]
fn unedited_equations_are_saved_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    for f in fixtures() {
        let original = std::fs::read(&f).unwrap();
        let before = math_fragments(&part(&original, "word/document.xml"));
        assert!(!before.is_empty(), "{f:?}");
        let mut doc = Document::open(&f).unwrap();
        let out = dir.path().join(f.file_name().unwrap());
        doc.save_as(&out).unwrap();
        let after = part(&std::fs::read(&out).unwrap(), "word/document.xml");
        for m in &before {
            assert!(after.contains(m.as_str()), "{f:?}: changed on save:\n{m}");
        }
    }
}

#[test]
fn new_equations_reopen_as_written() {
    let samples = [
        (r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}", true),
        (r"\sum_{i=1}^{n} x_i", false),
        (r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}", true),
        (r"\int_0^1 f(x)\,dx", false),
        (
            r"\lim_{n \to \infty} \left(1 + \frac{1}{n}\right)^n = e",
            true,
        ),
    ];
    let mut doc = Document::new();
    let mut sel = Selection::caret(Position::new(0, 0));
    let mut want = Vec::new();
    for (src, display) in samples {
        let eq = kantor_math::latex::parse(src, display).unwrap();
        want.push(kantor_math::latex::write(&eq));
        sel = doc.insert_equation(sel, &eq);
    }
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("equations.docx");
    doc.save_as(&out).unwrap();
    let xml = part(&std::fs::read(&out).unwrap(), "word/document.xml");
    assert!(xml.contains("xmlns:m=\"http://schemas.openxmlformats.org/officeDocument/2006/math\""));
    assert_eq!(math_fragments(&xml).len(), samples.len());
    let back = Document::open(&out).unwrap();
    let got: Vec<String> = back.equations().into_iter().map(|e| e.2).collect();
    assert_eq!(got, want);
}

/// The centre y (page space, y down) of the character `c` in a PDF page's
/// text.
fn char_y(t: &pdf_engine::PageText, c: char) -> f32 {
    let at = t
        .text
        .find(c)
        .unwrap_or_else(|| panic!("{c:?} not in {:?}", t.text));
    let b = t
        .boxes
        .iter()
        .find(|b| b.start as usize == at)
        .unwrap_or_else(|| panic!("no box for {c:?}"));
    (b.rect[1] + b.rect[3]) / 2.0
}

/// Glyph offsets in the PDF go the right way (they once went down, and
/// exported equations came out upside down): a superscript and a
/// numerator above the base line, a subscript and a denominator below it.
#[test]
fn exported_equations_are_the_right_way_up() {
    let mut doc = Document::new();
    let sel = Selection::caret(Position::new(0, 0));
    let sel = doc.insert_text(sel, "Line ", None);
    let eq = kantor_math::latex::parse(r"x^2 + y_k + \frac{a}{b}", false).unwrap();
    doc.insert_equation(sel, &eq);
    let mut engine = Engine::new();
    let pdf = docs_pdf::export(&doc, &mut engine).unwrap();
    let pdf = pdf_engine::PdfDoc::open(std::sync::Arc::new(pdf), "").unwrap();
    let t = pdf.text(0);
    // Letters are math italic: 𝑥 𝑦 𝑘 𝑎 𝑏.
    let base = char_y(&t, 'L');
    let x = char_y(&t, '𝑥');
    assert!((x - base).abs() < 2.0, "x on the line: {x} vs {base}");
    let sup = char_y(&t, '2');
    let sub = char_y(&t, '𝑘');
    assert!(sup < x - 1.0, "superscript above: {sup} vs {x}");
    assert!(sub > x + 1.0, "subscript below: {sub} vs {x}");
    let num = char_y(&t, '𝑎');
    let den = char_y(&t, '𝑏');
    assert!(
        num < x - 1.0 && den > x + 1.0,
        "fraction: {num} {den} vs {x}"
    );
}

/// A numbered display equation, opened in the equation popover and
/// updated unchanged, is saved as the same Office Math (the number in
/// its own field, the LaTeX without `\tag`); the caret after it stands
/// at the equation's end, not at the margin past its number.
#[test]
fn numbered_equations_edit_back_to_the_same_xml() {
    let mut doc = Document::new();
    let sel = Selection::caret(Position::new(0, 0));
    let src = r"\rho_c = \frac{\left(\sum_{i=1}^{n}\lambda_i\right)^2}{\sum_{i=1}^{n}\operatorname{var}(\varepsilon_i)}";
    let mut eq = kantor_math::latex::parse(src, true).unwrap();
    eq.set_number(Some("3.1"));
    doc.insert_equation(sel, &eq);
    let (at, display, _) = doc.equations().into_iter().next().unwrap();
    assert!(display);
    let (xml, opened) = doc.equation_at(at).unwrap();
    assert!(xml.contains("<m:eqArr>") && xml.contains("#(3.1)"), "{xml}");
    // What the popover shows.
    let mut plain = opened.clone();
    assert_eq!(plain.take_number().as_deref(), Some("3.1"));
    let shown = kantor_math::latex::write(&plain);
    assert!(
        !shown.contains("tag") && !shown.contains("aligned") && !shown.contains("{}_"),
        "{shown}"
    );
    // Update.
    let mut edited = kantor_math::latex::parse(&shown, true).unwrap();
    edited.set_number(Some("3.1"));
    doc.set_equation(at, &edited).unwrap();
    assert_eq!(doc.equation_at(at).unwrap().0, xml);

    // The caret after it.
    let mut engine = Engine::new();
    let laid = docs_pdf::lay_out(&doc, &mut engine);
    let o = laid
        .paged
        .objects(0)
        .into_iter()
        .find(|o| o.para == at.para && o.index == at.offset)
        .unwrap();
    let [x, _, w, _] = o.rect;
    let c = laid
        .paged
        .caret(at.para, at.offset + docs_engine::OBJECT.len_utf8())
        .unwrap();
    assert!(
        c.x > x + w * 0.4 && c.x < x + w * 0.85,
        "caret at {} on an equation from {x} to {}",
        c.x,
        x + w
    );
    // Before it: at its start, left of the middle (it is centred).
    let b = laid.paged.caret(at.para, at.offset).unwrap();
    assert!(
        b.x > x + w * 0.1 && b.x < c.x - w * 0.1,
        "caret before at {} (after at {}) on an equation from {x} to {}",
        b.x,
        c.x,
        x + w
    );
}
