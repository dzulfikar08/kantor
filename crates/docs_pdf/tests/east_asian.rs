//! East Asian text in PDFs: the fonts the layout measured with are the ones
//! embedded, and no character is lost to a font that lacks it.

use std::sync::Arc;

use docs_engine::{Document, Fonts, Paragraph, RunProps};
use docs_layout::Engine;
use docs_layout::parley::FontContext;
use docs_layout::parley::fontique::{
    Blob, Collection, CollectionOptions, FontInfoOverride, Script, SourceCache,
};

/// Fonts named as on Windows, the system falling back to the Japanese one
/// (which has no 销 or 报) for Han.
fn engine() -> Engine {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: false,
    });
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fonts");
    for (family, file) in [
        ("Calibri", "KantorVarTest.ttf"),
        ("Yu Gothic", "KantorHanJa.ttf"),
        ("Microsoft YaHei", "KantorHanSc.ttf"),
        ("Microsoft JhengHei", "KantorHanTc.ttf"),
        ("Malgun Gothic", "KantorHanKo.ttf"),
    ] {
        let data = std::fs::read(dir.join(file)).unwrap();
        collection.register_fonts(
            Blob::new(Arc::new(data)),
            Some(FontInfoOverride {
                family_name: Some(family),
                ..FontInfoOverride::default()
            }),
        );
    }
    let ja = collection.family_id("Yu Gothic");
    collection.set_fallbacks(Script::from_bytes(*b"Hani"), ja.into_iter());
    Engine::with_fonts(FontContext {
        collection,
        source_cache: SourceCache::default(),
    })
}

#[test]
fn every_language_reaches_the_pdf_in_the_layouts_fonts() {
    let lines = [
        "中文 销售报告",
        "銷售報告",
        "日本語テスト",
        "한국어 보고서",
        "销售, 銷售, テスト, 한국어",
    ];
    let doc = Document::from_paragraphs(lines.iter().map(|t| Paragraph::new(*t)).collect());
    let mut engine = engine();
    let laid = docs_pdf::lay_out(&doc, &mut engine);
    let scene = docs_pdf::scene(&doc, &laid);
    let runs = &scene.pages[0].runs;
    assert!(!runs.is_empty());
    for r in runs {
        assert!(r.glyphs.iter().all(|g| g.id != 0), "a box in {:?}", r.text);
    }
    // The PDF draws the layout's own runs: same files, same widths.
    let screen = laid.paged.glyph_runs(0);
    assert_eq!(screen.len(), runs.len());
    for (a, b) in screen.iter().zip(runs) {
        assert_eq!(a.font.data.id(), b.font.data.id());
        assert_eq!(a.advance, b.advance);
    }
    let pdf = docs_pdf::write(&scene).unwrap();
    let pdf = pdf_engine::PdfDoc::open(Arc::new(pdf), "").unwrap();
    let text: String = pdf.text(0).text.split_whitespace().collect();
    for line in lines {
        let want: String = line.split_whitespace().collect();
        assert!(text.contains(&want), "{want} not in {text}");
    }
}

#[test]
fn the_documents_east_asian_font_is_used() {
    let mut p = Paragraph::new("Halo 中文");
    p.runs[0].props = RunProps {
        fonts: Fonts {
            ascii: Some("Calibri".into()),
            east_asia: Some("Malgun Gothic".into()),
            ..Fonts::default()
        },
        ..RunProps::default()
    };
    let doc = Document::from_paragraphs(vec![p]);
    let mut engine = engine();
    let laid = docs_pdf::lay_out(&doc, &mut engine);
    let want = engine
        .fonts
        .collection
        .family_by_name("Malgun Gothic")
        .unwrap();
    let mut cache = SourceCache::default();
    let want = want.fonts()[0].load(Some(&mut cache)).unwrap();
    let runs = laid.paged.glyph_runs(0);
    let han = runs.last().unwrap();
    assert_eq!(han.font.data.data(), want.data());
    assert_ne!(runs[0].font.data.data(), want.data(), "Latin text stays");
}
