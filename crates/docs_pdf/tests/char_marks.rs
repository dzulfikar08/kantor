//! Strikethrough and highlight are drawn: in the body, headers and text
//! boxes, on screen (the layout's rules) and in the PDF.

use std::path::PathBuf;

use docs_engine::{BoxRef, CharChange, Document, HfKind, HfType, Paragraph, Position, Rgb};
use docs_engine::{Selection, float::Float};
use docs_layout::{Engine, Rgba};

const YELLOW: Rgb = Rgb([255, 255, 0]);
const FILL: Rgba = Rgba([255, 255, 0, 255]);
const RED: Rgb = Rgb([192, 0, 0]);
const INK: Rgba = Rgba([192, 0, 0, 255]);

fn sel(para: usize, a: usize, b: usize) -> Selection {
    Selection {
        anchor: Position::new(para, a),
        head: Position::new(para, b),
    }
}

/// Red, struck through and highlighted.
fn mark(doc: &mut Document, s: Selection) {
    for c in [
        CharChange::Color(Some(RED)),
        CharChange::Strike(true),
        CharChange::Highlight(Some(YELLOW)),
    ] {
        assert!(doc.change_chars(s, &c));
    }
}

/// Where the first rule of `color` is among `rules`.
fn at(rules: &[([f32; 4], Rgba)], color: Rgba) -> Option<usize> {
    rules.iter().position(|(_, c)| *c == color)
}

#[test]
fn body_marks_are_drawn_and_exported() {
    let mut doc = Document::from_paragraphs(vec![
        Paragraph::new("keep this text"),
        Paragraph::new("two"),
    ]);
    let mut engine = Engine::new();
    let plain = docs_pdf::lay_out(&doc, &mut engine);
    assert!(plain.strikes.is_empty() && plain.shade_rects(0).is_empty());
    mark(&mut doc, sel(0, 5, 9));
    let laid = docs_pdf::lay_out(&doc, &mut engine);
    let (strikes, shades) = (laid.strike_rules(0), laid.shade_rects(0));
    assert_eq!((strikes.len(), shades.len()), (1, 1));
    assert_eq!((strikes[0].color, shades[0].color), (INK, FILL));
    let ([sx, sy, sw, sh], [hx, hy, hw, hh]) = (strikes[0].rect, shades[0].rect);
    assert!((sx - hx).abs() < 1.0 && (sw - hw).abs() < 1.0);
    assert!(sy > hy && sy + sh < hy + hh, "the line is in the highlight");
    // The text sits where it was.
    assert_eq!(
        plain.paged.caret(0, 9).unwrap().x,
        laid.paged.caret(0, 9).unwrap().x
    );
    // The PDF: the highlight first, then the line.
    let scene = docs_pdf::scene(&doc, &laid);
    let rules = &scene.pages[0].rules;
    assert!(at(rules, FILL).unwrap() < at(rules, INK).unwrap());
    assert!(docs_pdf::write(&scene).unwrap().starts_with(b"%PDF"));
    // Shading (`w:shd`) shows where there is no highlight.
    doc.format(sel(1, 0, 3), |p| {
        p.extras
            .push("<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"FFFF00\"/>");
    });
    let laid = docs_pdf::lay_out(&doc, &mut engine);
    assert_eq!(laid.shade_rects(0).len(), 2);
}

#[test]
fn a_struck_style_and_a_deleted_struck_text() {
    let mut doc = Document::from_paragraphs(vec![Paragraph::new("heading")]);
    for s in &mut doc.styles.styles {
        if s.id == "Heading1" {
            s.run.extras.push("<w:dstrike/>");
        }
    }
    doc.set_style(sel(0, 0, 7), Some("Heading1"));
    let mut engine = Engine::new();
    let laid = docs_pdf::lay_out(&doc, &mut engine);
    assert_eq!(laid.strike_rules(0).len(), 2, "a double line");
    // Deleted with Track Changes on: the deletion's line only.
    doc.set_track_changes(true, Selection::default());
    doc.delete_selection(sel(0, 0, 7));
    let laid = docs_pdf::lay_out(&doc, &mut engine);
    assert_eq!(laid.strike_rules(0).len(), 1);
}

#[test]
fn header_marks_are_drawn() {
    let mut doc = Document::from_paragraphs(vec![Paragraph::new("body")]);
    let (edit, mut h) = doc.edit_hf(0, HfKind::Header, HfType::Default).unwrap();
    h.insert_text(Selection::default(), "Header text", None);
    mark(&mut h, sel(0, 0, 6));
    doc.finish_part(edit, h, Selection::default());
    let laid = docs_pdf::lay_out(&doc, &mut Engine::new());
    let header = &laid.furniture[0][0];
    assert_eq!(header.layout.shade_rects().len(), 1);
    assert_eq!(header.layout.strike_rules().len(), 1);
    let scene = docs_pdf::scene(&doc, &laid);
    let rules = &scene.pages[0].rules;
    let (r, _) = rules[at(rules, FILL).unwrap()];
    assert!((r[0] - header.x).abs() < 1.0 && r[1] >= header.y - 0.5);
    assert!(at(rules, INK).is_some());
}

#[test]
fn text_box_marks_are_drawn() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/docx/floats.docx");
    let mut doc = Document::open(&path).unwrap();
    let is_box = |f: &&Float| f.name == "Text Box 1";
    let (para, index) = doc
        .paragraphs()
        .iter()
        .enumerate()
        .find_map(|(i, p)| {
            p.objects()
                .find_map(|(at, o)| o.float().filter(is_box).map(|_| (i, at)))
        })
        .unwrap();
    let b = BoxRef {
        story: None,
        para,
        index,
        which: None,
    };
    let (edit, mut part) = doc.edit_text_box(b).unwrap();
    mark(&mut part, sel(0, 0, 4));
    assert!(doc.finish_part(edit, part, Selection::default()));
    let laid = docs_pdf::lay_out(&doc, &mut Engine::new());
    let scene = docs_pdf::scene(&doc, &laid);
    let drawn = scene
        .pages
        .iter()
        .flat_map(|p| p.behind.iter().chain(&p.front))
        .any(|f| at(&f.content.rules, FILL).is_some() && at(&f.content.rules, INK).is_some());
    assert!(drawn, "in the text box");
}
