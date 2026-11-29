//! Comparing two versions of a document and showing the differences as
//! tracked changes (ADR 0009, "5. Compare").

use std::path::PathBuf;
use std::time::{Duration, Instant};

use docs_engine::compare::{BlockChange, DocDiff, FormatDelta, Op, RowChange, compare, redline};
use docs_engine::{Document, OBJECT, Paragraph, Position, RevKind, RunProps, Selection};

const AUTHOR: &str = "Comparison";
const DATE: &str = "2026-11-29T10:00:00Z";

fn doc(paras: &[&str]) -> Document {
    Document::from_paragraphs(paras.iter().map(|t| Paragraph::new(*t)).collect())
}

/// Paragraph texts without object characters (bookmarks and other
/// markers in deleted text aren't carried into a redline).
fn texts(d: &Document) -> Vec<String> {
    d.paragraphs()
        .iter()
        .map(|p| p.text.replace(OBJECT, ""))
        .collect()
}

fn caret(p: usize, o: usize) -> Selection {
    Selection::caret(Position::new(p, o))
}

/// A document with a paragraph, a table of `rows`, and a paragraph.
fn table_doc(rows: &[&[&str]]) -> Document {
    let mut d = doc(&["Intro", "Outro"]);
    d.insert_table(caret(0, 5), rows.len(), rows[0].len())
        .unwrap();
    let cells: Vec<(usize, usize, usize)> = d
        .paragraphs()
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.cell.map(|c| (i, c.row as usize, c.cell as usize)))
        .collect();
    for (i, r, c) in cells {
        d.insert_text(caret(i, 0), rows[r][c], None);
    }
    d
}

fn redlined(old: &Document, new: &Document) -> (DocDiff, Document) {
    let diff = compare(old, new);
    let red = redline(old, new, &diff, AUTHOR, DATE).unwrap();
    (diff, red)
}

/// Save the redline, open it again: Accept All gives the new text, Reject
/// All the old one. Returns the reopened redline.
fn round_trip(old: &Document, new: &Document) -> Document {
    let (_, mut red) = redlined(old, new);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("redline.docx");
    red.save_as(&path).unwrap();
    let back = Document::open(&path).unwrap();
    assert!(back.has_changes(), "the differences are tracked changes");
    assert!(
        back.changes().iter().all(|c| c.author == AUTHOR),
        "all by the author passed in"
    );
    let mut accepted = back.clone();
    accepted.resolve_all(true, Selection::default());
    assert_eq!(
        texts(&accepted),
        texts(new),
        "Accept All gives the new text"
    );
    let mut rejected = back.clone();
    rejected.resolve_all(false, Selection::default());
    assert_eq!(
        texts(&rejected),
        texts(old),
        "Reject All gives the old text"
    );
    back
}

#[test]
fn identical_documents_have_no_differences() {
    let a = doc(&["One paragraph.", "", "Another one, with words."]);
    let b = a.clone();
    let diff = compare(&a, &b);
    assert!(diff.is_empty(), "{diff:?}");
    assert_eq!(diff.summary(), "No differences");
    let (_, red) = redlined(&a, &b);
    assert!(!red.has_changes());
    assert_eq!(texts(&red), texts(&b));
}

#[test]
fn one_word_changed_is_tracked_alone() {
    let old = doc(&["Intro.", "The quick brown fox jumps.", "End."]);
    let new = doc(&["Intro.", "The quick red fox jumps.", "End."]);
    let (diff, red) = redlined(&old, &new);
    assert_eq!(diff.body.len(), 1, "{diff:?}");
    let BlockChange::ParagraphChanged {
        old: 1,
        new: 1,
        words,
        ..
    } = &diff.body[0]
    else {
        panic!("{diff:?}");
    };
    let ops: Vec<(Op, &str)> = words.iter().map(|w| (w.op, w.text.as_str())).collect();
    assert_eq!(
        ops,
        [
            (Op::Equal, "The quick "),
            (Op::Delete, "brown"),
            (Op::Insert, "red"),
            (Op::Equal, " fox jumps."),
        ]
    );
    assert_eq!(diff.summary(), "1 paragraph changed");
    let changes: Vec<(RevKind, String)> = red
        .changes()
        .into_iter()
        .map(|c| (c.kind, c.text))
        .collect();
    assert_eq!(
        changes,
        [
            (RevKind::Delete, "brown".to_owned()),
            (RevKind::Insert, "red".to_owned())
        ]
    );
    assert_eq!(red.paragraph(1).text, "The quick brownred fox jumps.");
    round_trip(&old, &new);
}

#[test]
fn inserted_and_deleted_paragraphs() {
    let old = doc(&["Alpha one", "Beta two", "Gamma three"]);
    let new = doc(&["Alpha one", "Gamma three", "Delta four"]);
    let diff = compare(&old, &new);
    assert_eq!(
        diff.body,
        [
            BlockChange::ParagraphDeleted {
                old: 1,
                text: "Beta two".into(),
                moved: false
            },
            BlockChange::ParagraphInserted {
                new: 2,
                text: "Delta four".into(),
                moved: false
            },
        ]
    );
    assert_eq!(diff.summary(), "1 paragraph inserted, 1 deleted");
    round_trip(&old, &new);
    // At the start, and everything replaced.
    round_trip(&doc(&["Old first", "Same"]), &doc(&["Same"]));
    round_trip(&doc(&["Same"]), &doc(&["New first", "Same"]));
    round_trip(
        &doc(&["Same", "Old last"]),
        &doc(&["Same", "New last", "Newer"]),
    );
    round_trip(
        &doc(&["Apples", "Pears"]),
        &doc(&["Kiwis", "Plums", "Figs"]),
    );
}

#[test]
fn moved_paragraph_is_a_deletion_and_an_insertion() {
    let old = doc(&["One a", "Two b", "Three c"]);
    let new = doc(&["Two b", "Three c", "One a"]);
    let diff = compare(&old, &new);
    assert!(
        diff.body
            .iter()
            .any(|c| matches!(c, BlockChange::ParagraphDeleted { moved: true, .. }))
    );
    assert!(
        diff.body
            .iter()
            .any(|c| matches!(c, BlockChange::ParagraphInserted { moved: true, .. }))
    );
    assert_eq!(diff.stats.paragraphs_moved, 1);
    assert_eq!(diff.summary(), "1 paragraph moved");
    round_trip(&old, &new);
}

#[test]
fn bold_added_to_a_word_is_a_formatting_change() {
    let old = doc(&["make this bold please"]);
    let mut p = Paragraph::new("make this ");
    let bold = RunProps {
        bold: Some(true),
        ..RunProps::default()
    };
    p.push("bold", bold);
    p.push(" please", RunProps::default());
    let new = Document::from_paragraphs(vec![p]);
    let (diff, red) = redlined(&old, &new);
    let BlockChange::ParagraphChanged { words, formats, .. } = &diff.body[0] else {
        panic!("{diff:?}");
    };
    assert!(words.iter().all(|w| w.op == Op::Equal));
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].text, "bold");
    assert_eq!(formats[0].new, 10..14);
    assert_eq!(formats[0].changes, [FormatDelta::Bold { on: true }]);
    assert_eq!(diff.summary(), "1 paragraph reformatted");
    let formats: Vec<String> = red
        .changes()
        .into_iter()
        .filter(|c| c.kind == RevKind::Format)
        .map(|c| c.text)
        .collect();
    assert_eq!(formats, ["bold"]);
    let back = round_trip(&old, &new);
    let bold_at = |d: &Document| {
        d.paragraph(0)
            .run_ranges()
            .any(|(r, run)| r.start == 10 && run.props.bold == Some(true))
    };
    let mut accepted = back.clone();
    accepted.resolve_all(true, Selection::default());
    assert!(bold_at(&accepted));
    let mut rejected = back;
    rejected.resolve_all(false, Selection::default());
    assert!(!bold_at(&rejected));
}

#[test]
fn paragraph_style_change_is_reported() {
    let old = doc(&["Title", "Body"]);
    let mut new = old.clone();
    new.set_style(caret(0, 0), Some("Heading1"));
    let (diff, red) = redlined(&old, &new);
    let BlockChange::ParagraphChanged { style: Some(s), .. } = &diff.body[0] else {
        panic!("{diff:?}");
    };
    assert_eq!(s.new.as_deref(), Some("Heading1"));
    assert!(
        red.changes()
            .iter()
            .any(|c| c.para && c.kind == RevKind::Format)
    );
    let mut rejected = red;
    rejected.resolve_all(false, Selection::default());
    assert_eq!(rejected.paragraph(0).props.style, None);
}

#[test]
fn table_row_inserted_and_cell_changed() {
    let old = table_doc(&[&["Name", "Qty"], &["Apple", "3"], &["Kiwi", "7"]]);
    let new = table_doc(&[
        &["Name", "Qty"],
        &["Pear", "5"],
        &["Apple", "3"],
        &["Kiwi", "8"],
    ]);
    let (diff, red) = redlined(&old, &new);
    assert_eq!(diff.body.len(), 1, "{diff:?}");
    let BlockChange::TableChanged(t) = &diff.body[0] else {
        panic!("{diff:?}");
    };
    assert!(
        matches!(t.rows[0], RowChange::Inserted { new: 1, .. }),
        "{t:?}"
    );
    let RowChange::Changed {
        old: 2,
        new: 3,
        cells,
    } = &t.rows[1]
    else {
        panic!("{t:?}");
    };
    assert_eq!(cells.len(), 1);
    assert_eq!(cells[0].cell, 1);
    assert_eq!(diff.summary(), "1 table changed, 1 row inserted");
    assert!(
        red.changes()
            .iter()
            .any(|c| c.row && c.kind == RevKind::Insert)
    );
    round_trip(&old, &new);
    // Rows deleted.
    round_trip(&new, &old);
}

#[test]
fn tables_inserted_and_deleted_whole() {
    let old = doc(&["Intro", "Outro"]);
    let new = table_doc(&[&["Fresh", "table"]]);
    let diff = compare(&old, &new);
    assert!(
        diff.body
            .iter()
            .any(|c| matches!(c, BlockChange::TableInserted { rows: 1, .. }))
    );
    round_trip(&old, &new);
    round_trip(&new, &old);
}

#[test]
fn diff_serializes_to_json_and_back() {
    let old = doc(&["The quick brown fox.", "Gone"]);
    let new = doc(&["The quick red fox.", "New"]);
    let diff = compare(&old, &new);
    let json = serde_json::to_string(&diff).unwrap();
    assert!(json.contains("\"kind\":\"paragraph_changed\""), "{json}");
    let back: DocDiff = serde_json::from_str(&json).unwrap();
    assert_eq!(back, diff);
}

#[test]
fn a_diff_of_other_documents_is_refused() {
    let a = doc(&["One", "Two"]);
    let b = doc(&["One", "Three", "Four"]);
    let diff = compare(&a, &b);
    let c = doc(&["Unrelated"]);
    assert!(redline(&c, &b, &diff, AUTHOR, DATE).is_err());
}

#[test]
fn edited_corpus_letter_round_trips() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/docx/letter.docx");
    let old = Document::open(&path).unwrap();
    assert!(compare(&old, &Document::open(&path).unwrap()).is_empty());
    let mut new = old.clone();
    // Change the first paragraph with words, delete the next one's text.
    let words: Vec<usize> = (0..new.len())
        .filter(|&i| {
            let p = new.paragraph(i);
            p.cell.is_none() && p.text.split_whitespace().count() >= 3
        })
        .collect();
    assert!(words.len() >= 2, "letter.docx has paragraphs of words");
    new.insert_text(caret(words[0], 0), "Revised: ", None);
    let n = new.paragraph(words[1]).text.len();
    new.delete_selection(Selection {
        anchor: Position::new(words[1], 0),
        head: Position::new(words[1], n),
    });
    let diff = compare(&old, &new);
    assert!(!diff.is_empty());
    round_trip(&old, &new);
}

#[test]
fn long_documents_compare_fast() {
    let paras: Vec<String> = (0..4000)
        .map(|i| format!("Paragraph number {i} has a few words in it, like most do."))
        .collect();
    let refs: Vec<&str> = paras.iter().map(String::as_str).collect();
    let old = doc(&refs);
    let mut edited: Vec<String> = paras.clone();
    edited[10] = "Paragraph number 10 has many words in it, like most do.".into();
    edited.remove(2000);
    edited.insert(3000, "A new paragraph in the middle.".into());
    edited[3500].push_str(" And more.");
    let refs: Vec<&str> = edited.iter().map(String::as_str).collect();
    let new = doc(&refs);
    let t = Instant::now();
    let diff = compare(&old, &new);
    let red = redline(&old, &new, &diff, AUTHOR, DATE).unwrap();
    let took = t.elapsed();
    assert!(took < Duration::from_secs(10), "took {took:?}");
    assert!(!diff.approximate);
    assert_eq!(diff.stats.paragraphs_changed, 2, "{}", diff.summary());
    assert_eq!(diff.stats.paragraphs_inserted, 1);
    assert_eq!(diff.stats.paragraphs_deleted, 1);
    let mut accepted = red;
    accepted.resolve_all(true, Selection::default());
    assert_eq!(texts(&accepted), texts(&new));

    // Nothing in common: still bounded.
    let other: Vec<String> = (0..4000)
        .map(|i| format!("Completely different text {} here.", i * 7919))
        .collect();
    let refs: Vec<&str> = other.iter().map(String::as_str).collect();
    let other = doc(&refs);
    let t = Instant::now();
    let diff = compare(&old, &other);
    redline(&old, &other, &diff, AUTHOR, DATE).unwrap();
    let took = t.elapsed();
    assert!(took < Duration::from_secs(20), "took {took:?}");
}
