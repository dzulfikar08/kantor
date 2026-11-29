//! Comparing two versions of a deck (`slides_engine::compare`): the
//! corpus deck against copies changed through the engine's own edits.

use std::path::PathBuf;

use slides_engine::compare::*;
use slides_engine::*;

fn deck() -> Presentation {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/pptx/deck.pptx");
    Presentation::open(&path).unwrap()
}

/// A 1×1 blue PNG.
const BLUE: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60, 0x60, 0xF8, 0x0F,
    0x00, 0x01, 0x03, 0x01, 0x00, 0x08, 0x89, 0xC2, 0xEC, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// A 2×1 red PNG.
const RED: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x7B, 0x40, 0xE8,
    0xDD, 0x00, 0x00, 0x00, 0x0F, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0,
    0x1F, 0x00, 0x05, 0x00, 0x01, 0xFF, 0x56, 0xC7, 0x2F, 0x0D, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

fn shape_named(p: &Presentation, slide: usize, name: &str) -> usize {
    p.slide(slide)
        .shapes
        .iter()
        .position(|s| s.name == name)
        .unwrap_or_else(|| panic!("no shape {name} on slide {slide}"))
}

fn title_of(p: &Presentation, slide: usize) -> usize {
    p.slide(slide)
        .shapes
        .iter()
        .position(|s| s.ph.as_ref().is_some_and(|ph| ph.is_title()))
        .expect("title placeholder")
}

/// Replace the first `from` in a shape's text with `to`.
fn replace_text(p: &mut Presentation, slide: usize, shape: usize, from: &str, to: &str) {
    let (para, at) = p
        .text_paras((slide, shape))
        .unwrap()
        .iter()
        .enumerate()
        .find_map(|(i, para)| para.text.find(from).map(|o| (i, o)))
        .unwrap_or_else(|| panic!("no {from:?}"));
    let sel = Selection {
        anchor: Position::new(para, at),
        head: Position::new(para, at + from.len()),
    };
    p.insert_text((slide, shape), sel, to, None).unwrap();
}

fn texts(p: &Presentation, slide: usize) -> Vec<String> {
    p.slide(slide)
        .shapes
        .iter()
        .filter_map(|s| s.text.as_ref().map(|t| t.plain_text()))
        .collect()
}

fn label(p: &Presentation, slide: usize) -> Option<String> {
    p.slide(slide)
        .shapes
        .iter()
        .find(|s| s.name == LABEL_NAME)
        .and_then(|s| s.text.as_ref().map(|t| t.plain_text()))
}

#[test]
fn identical_decks_have_no_changes() {
    let d = compare(&deck(), &deck());
    assert!(d.is_empty(), "{:#?}", d.changes().collect::<Vec<_>>());
    assert_eq!(d.slides.len(), 10);
    assert!(
        d.slides
            .iter()
            .all(|s| s.matched_by == Some(MatchedBy::Id) && s.old_index == s.new_index)
    );
    assert_eq!(d.summary(), "No changes");
    // The diff serialises (CLI/MCP output).
    let json = serde_json::to_string(&d).unwrap();
    assert!(json.contains("\"status\":\"unchanged\""));
}

#[test]
fn one_word_changed_reports_that_word() {
    let old = deck();
    let mut new = deck();
    let body = shape_named(&new, 2, "Content Placeholder 2");
    replace_text(&mut new, 2, body, "31", "35");
    let d = compare(&old, &new);
    let ch: Vec<&SlideDiff> = d.changes().collect();
    assert_eq!(ch.len(), 1, "{ch:#?}");
    let s = ch[0];
    assert_eq!((s.old_index, s.new_index), (Some(2), Some(2)));
    assert_eq!(s.status, SlideStatus::Changed);
    assert_eq!(s.shapes.len(), 1);
    let shape = &s.shapes[0];
    assert_eq!(shape.name, "Content Placeholder 2");
    assert!(!shape.moved && !shape.resized && !shape.formatting);
    let t = shape.text.as_ref().unwrap();
    assert_eq!(t.paras.len(), 1);
    assert_eq!(t.deleted(), ["31"]);
    assert_eq!(t.inserted(), ["35"]);
    assert_eq!(d.summary(), "Slide 3 changed (text in 1 shape)");
}

#[test]
fn title_change_is_named() {
    let old = deck();
    let mut new = deck();
    let t = title_of(&new, 8);
    replace_text(&mut new, 8, t, "Next steps", "Next actions");
    let d = compare(&old, &new);
    assert_eq!(d.summary(), "Slide 9 changed (title text)");
}

#[test]
fn added_slide() {
    let old = deck();
    let mut new = deck();
    let i = new.new_slide(Some(3)).unwrap();
    assert_eq!(i, 4);
    let t = title_of(&new, i);
    new.insert_text((i, t), Selection::default(), "Hiring plan", None)
        .unwrap();
    let d = compare(&old, &new);
    let ch: Vec<&SlideDiff> = d.changes().collect();
    assert_eq!(ch.len(), 1, "{ch:#?}");
    assert_eq!(ch[0].status, SlideStatus::Added);
    assert_eq!(ch[0].new_index, Some(4));
    assert_eq!(ch[0].title, "Hiring plan");
    assert_eq!(d.summary(), "Slide 5 added");
}

#[test]
fn removed_slide() {
    let old = deck();
    let mut new = deck();
    new.delete_slide(6).unwrap();
    let d = compare(&old, &new);
    let ch: Vec<&SlideDiff> = d.changes().collect();
    assert_eq!(ch.len(), 1, "{ch:#?}");
    assert_eq!(ch[0].status, SlideStatus::Removed);
    assert_eq!(ch[0].old_index, Some(6));
    assert_eq!(ch[0].title, "Budget split");
    // Listed where it was: after old slide 6 (index 5).
    assert_eq!(d.slides[6].status, SlideStatus::Removed);
    assert_eq!(d.slides[5].old_index, Some(5));
    assert_eq!(d.summary(), "Slide 7 removed");
}

#[test]
fn reordered_slide_is_the_only_move() {
    let old = deck();
    let mut new = deck();
    new.move_slide(7, 1).unwrap();
    let d = compare(&old, &new);
    let ch: Vec<&SlideDiff> = d.changes().collect();
    assert_eq!(ch.len(), 1, "{ch:#?}");
    assert!(ch[0].moved);
    assert_eq!((ch[0].old_index, ch[0].new_index), (Some(7), Some(1)));
    assert_eq!(d.summary(), "Slide 2 moved (was slide 8)");
}

#[test]
fn moved_shape() {
    let old = deck();
    let mut new = deck();
    let t = title_of(&new, 1);
    let x = new.effective_xfrm(1, &new.slide(1).shapes[t]).unwrap();
    new.set_xfrm(
        (1, t),
        Xfrm {
            x: x.x + 914_400,
            ..x
        },
        false,
    )
    .unwrap();
    let d = compare(&old, &new);
    let ch: Vec<&SlideDiff> = d.changes().collect();
    assert_eq!(ch.len(), 1, "{ch:#?}");
    let s = &ch[0].shapes;
    assert_eq!(s.len(), 1);
    assert!(s[0].moved && !s[0].resized && s[0].text.is_none());
    assert_eq!(s[0].role, ShapeRole::Title);
    assert_eq!(d.summary(), "Slide 2 changed (1 shape moved)");
}

#[test]
fn slides_with_new_ids_match_by_content() {
    let old = deck();
    let mut new = deck();
    // The copy has a new slide ID; the original goes.
    new.duplicate_slide(2).unwrap();
    new.delete_slide(2).unwrap();
    assert_ne!(new.slide(2).sld_id, old.slide(2).sld_id);
    let d = compare(&old, &new);
    assert_eq!(d.slides[2].matched_by, Some(MatchedBy::Content));
    assert!(d.is_empty(), "{:#?}", d.changes().collect::<Vec<_>>());
}

#[test]
fn replaced_picture() {
    let mut base = deck();
    let pic = base.add_picture(2, RED.to_vec()).unwrap();
    let bytes = base.to_bytes().unwrap();
    let old = Presentation::from_bytes(bytes.clone()).unwrap();
    let mut new = Presentation::from_bytes(bytes).unwrap();
    let x = new.slide(2).shapes[pic].xfrm.unwrap();
    new.delete_shape((2, pic)).unwrap();
    let pic = new.add_picture(2, BLUE.to_vec()).unwrap();
    new.set_xfrm((2, pic), x, false).unwrap();
    let d = compare(&old, &new);
    let ch: Vec<&SlideDiff> = d.changes().collect();
    assert_eq!(ch.len(), 1, "{ch:#?}");
    assert_eq!(ch[0].shapes.len(), 1, "{:#?}", ch[0].shapes);
    assert!(ch[0].shapes[0].picture_replaced);
    assert_eq!(d.summary(), "Slide 3 changed (1 picture replaced)");
}

#[test]
fn speaker_notes_change() {
    let old = deck();
    let mut new = deck();
    new.set_notes_text(4, "Say the numbers slowly").unwrap();
    let d = compare(&old, &new);
    let ch: Vec<&SlideDiff> = d.changes().collect();
    assert_eq!(ch.len(), 1, "{ch:#?}");
    assert!(ch[0].notes.is_some());
    assert_eq!(d.summary(), "Slide 5 changed (speaker notes)");
}

#[test]
fn comparison_deck_saves_and_reopens() {
    let old = deck();
    let mut new = deck();
    let body = shape_named(&new, 2, "Content Placeholder 2");
    replace_text(&mut new, 2, body, "31", "35");
    new.delete_slide(6).unwrap();
    let i = new.new_slide(Some(3)).unwrap();
    let t = title_of(&new, i);
    new.insert_text((i, t), Selection::default(), "Hiring plan", None)
        .unwrap();
    let d = compare(&old, &new);
    assert_eq!(
        d.summary(),
        "Slide 3 changed (text in 1 shape); slide 5 added; slide 7 removed"
    );

    let mut out = comparison_deck(&old, &new, &d).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("compare.pptx");
    out.save_as(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let problems = package_problems(&bytes);
    assert!(problems.is_empty(), "{problems:#?}");

    let p = Presentation::open(&path).unwrap();
    // Summary + the newer deck + the removed slide put back.
    assert_eq!(p.len(), new.len() + 2);
    let summary = texts(&p, 0).join("\n");
    assert!(summary.contains("Comparison"), "{summary}");
    assert!(
        summary.contains("Slide 3 changed (text in 1 shape)"),
        "{summary}"
    );
    assert!(summary.contains("Slide 7 removed"), "{summary}");

    // After the summary slide: newer slide 3 (changed) is at index 3,
    // the added one at 5, and the removed one is back after its old
    // neighbour (old slide 6, newer slide 7), at 8.
    assert_eq!(label(&p, 3).as_deref(), Some("Changed: text in 1 shape"));
    assert!(texts(&p, 3).iter().any(|t| t.contains("Backlog down 35 %")));
    assert_eq!(label(&p, 5).as_deref(), Some("Added"));
    assert_eq!(label(&p, 8).as_deref(), Some("Removed (was slide 7)"));
    assert!(
        texts(&p, 8).iter().any(|t| t.contains("Budget split")),
        "{:?}",
        texts(&p, 8)
    );
    assert!(p.slide(8).shapes.iter().any(|s| s.is_chart()));
    // Unchanged slides have no label.
    for i in [1, 2, 4, 6, 7, 9, 10, 11] {
        assert_eq!(label(&p, i), None, "slide {i}");
    }
}
