//! Relayout after an edit ([`docs_pdf::LayoutCache::relayout`]) draws
//! exactly what a full layout of the edited document draws, whether it
//! took the quick path (one paragraph's layout replaced) or not. Both
//! layouts use the same fonts, so this holds whatever fonts are installed.

use docs_engine::{CharChange, Document, ListKind, Position, Rgb, Selection};
use docs_layout::Engine;
use docs_pdf::LayoutCache;
use docs_pdf::cache::{Outcome, difference};

/// A document of several pages: paragraphs of different lengths, a
/// numbered list and a table.
fn long_document() -> Document {
    let words = [
        "the",
        "contractor",
        "shall",
        "provide",
        "notice",
        "within",
        "thirty",
        "days",
        "of",
        "any",
        "material",
        "change",
        "to",
        "works",
    ];
    let paras: Vec<String> = (0..90)
        .map(|i| {
            let n = 4 + (i * 7) % 40;
            (0..n)
                .map(|k| words[(i + k * 3) % words.len()])
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let mut doc = Document::new();
    doc.insert_text(Selection::default(), &paras.join("\n"), None);
    doc.toggle_list(
        Selection {
            anchor: Position::new(10, 0),
            head: Position::new(14, 0),
        },
        ListKind::Numbered,
    );
    doc.insert_table(Selection::caret(Position::new(30, 0)), 3, 3);
    doc
}

struct Check {
    cache: LayoutCache,
    engine: Engine,
    full: Engine,
    laid: Option<docs_pdf::Layout>,
    quick: usize,
}

impl Check {
    fn new(doc: &Document) -> Self {
        let mut c = Self {
            cache: LayoutCache::default(),
            engine: Engine::new(),
            full: Engine::new(),
            laid: None,
            quick: 0,
        };
        c.relayout(doc, "the first layout");
        c
    }

    fn relayout(&mut self, doc: &Document, what: &str) {
        let laid = self.cache.relayout(doc, &mut self.engine, self.laid.take());
        if matches!(self.cache.outcome, Outcome::Quick { .. }) {
            self.quick += 1;
        }
        let full = docs_pdf::lay_out(doc, &mut self.full);
        assert_eq!(difference(&laid, &full), None, "after {what}");
        self.laid = Some(laid);
    }
}

#[test]
fn edits_relay_out_as_a_full_layout_does() {
    let mut doc = long_document();
    let mut c = Check::new(&doc);
    assert!(c.laid.as_ref().unwrap().paged.pages.len() >= 2);
    let cell = doc
        .paragraphs()
        .iter()
        .position(|p| p.cell.is_some())
        .expect("a table");
    let last = doc.len() - 1;
    for para in [0, 11, cell, 45, last] {
        let mut at = doc.clamp(Position::new(para, 3));
        // Typing: mostly the same lines (quick), now and then one more.
        for k in 0..30 {
            let ch = if k % 5 == 4 { " " } else { "m" };
            at = doc.insert_text(Selection::caret(at), ch, None).head;
            c.relayout(&doc, &format!("typing {k} in paragraph {para}"));
        }
        for k in 0..8 {
            at = doc.backspace(Selection::caret(at)).head;
            c.relayout(&doc, &format!("backspace {k} in paragraph {para}"));
        }
        doc.undo();
        c.relayout(&doc, &format!("undo in paragraph {para}"));
        doc.redo();
        c.relayout(&doc, &format!("redo in paragraph {para}"));
        // A new paragraph, and joining it again (full layouts).
        at = doc.insert_text(Selection::caret(at), "\n", None).head;
        c.relayout(&doc, &format!("Enter in paragraph {para}"));
        doc.backspace(Selection::caret(at));
        c.relayout(&doc, &format!("joining paragraph {para}"));
    }
    // Pasting paragraphs, deleting across paragraphs, Enter in a numbered
    // list (the items after it renumbered), undo and redo of those.
    let at = doc.clamp(Position::new(20, 2));
    let pasted = doc.insert_text(Selection::caret(at), "one\ntwo words\nthree", None);
    c.relayout(&doc, "pasting paragraphs");
    let sel = Selection {
        anchor: doc.clamp(Position::new(30, 1)),
        head: doc.clamp(Position::new(33, 4)),
    };
    doc.insert_text(sel, "", None);
    c.relayout(&doc, "deleting across paragraphs");
    let item = doc.clamp(Position::new(11, 2));
    doc.insert_text(Selection::caret(item), "\n", None);
    c.relayout(&doc, "Enter in a list item");
    for k in 0..3 {
        doc.undo();
        c.relayout(&doc, &format!("undo {k}"));
    }
    for k in 0..3 {
        doc.redo();
        c.relayout(&doc, &format!("redo {k}"));
    }
    let _ = pasted;
    // Tracked changes: insertions and struck-through deletions.
    doc.set_track_changes(true, Selection::default());
    c.relayout(&doc, "track changes on");
    let mut at = doc.clamp(Position::new(5, 6));
    for k in 0..10 {
        at = doc.insert_text(Selection::caret(at), "q", None).head;
        c.relayout(&doc, &format!("tracked typing {k}"));
    }
    for k in 0..12 {
        at = doc.backspace(Selection::caret(at)).head;
        c.relayout(&doc, &format!("tracked backspace {k}"));
    }
    assert!(c.quick >= 100, "only {} quick updates", c.quick);
}

/// Struck-through and highlighted text while typing around and in it.
#[test]
fn marked_text_relays_out_as_a_full_layout_does() {
    let mut doc = long_document();
    let mut c = Check::new(&doc);
    let sel = |para: usize, a: usize, b: usize| Selection {
        anchor: Position::new(para, a),
        head: Position::new(para, b),
    };
    let yellow = CharChange::Highlight(Some(Rgb([255, 255, 0])));
    doc.change_chars(sel(2, 2, 12), &yellow);
    c.relayout(&doc, "the first highlight");
    doc.change_chars(sel(45, 1, 9), &CharChange::Strike(true));
    c.relayout(&doc, "a strikethrough");
    let marked = |l: &docs_pdf::Layout| {
        (0..l.paged.pages.len()).fold((0, 0), |(h, s), p| {
            (h + l.shade_rects(p).len(), s + l.strike_rules(p).len())
        })
    };
    let (h, s) = marked(c.laid.as_ref().unwrap());
    assert!(h > 0 && s > 0, "{h} {s}");
    let quick = c.quick;
    for para in [2, 45, 60] {
        let mut at = Position::new(para, 6);
        for k in 0..12 {
            at = doc.insert_text(Selection::caret(at), "i", None).head;
            c.relayout(&doc, &format!("typing {k} in paragraph {para}"));
        }
    }
    assert!(c.quick > quick, "typing in marked text is quick");
    let len = doc.paragraph(2).text.len();
    doc.change_chars(sel(2, 0, len), &CharChange::Highlight(None));
    c.relayout(&doc, "the highlight taken off");
    let len = doc.paragraph(45).text.len();
    doc.change_chars(sel(45, 0, len), &CharChange::Clear);
    c.relayout(&doc, "the strikethrough cleared");
    assert_eq!(marked(c.laid.as_ref().unwrap()), (0, 0));
    for k in 0..3 {
        doc.undo();
        c.relayout(&doc, &format!("undo {k}"));
    }
}

/// A paragraph growing by a line moves the pages after it only up to a
/// page break: the pages after that are the last layout's.
#[test]
fn pages_after_a_page_break_are_kept() {
    let mut doc = long_document();
    let end = doc.paragraph(20).text.len();
    doc.insert_text(Selection::caret(Position::new(20, end)), "\u{000C}", None);
    let mut c = Check::new(&doc);
    let pages = c.laid.as_ref().unwrap().paged.pages.len();
    let mut at = doc.clamp(Position::new(2, 4));
    let mut kept = 0;
    for k in 0..60 {
        at = doc.insert_text(Selection::caret(at), "word ", None).head;
        c.relayout(&doc, &format!("typing {k}"));
        if c.cache.reused.is_some() {
            kept += 1;
        }
    }
    assert!(c.laid.as_ref().unwrap().paged.pages.len() >= pages);
    assert!(kept > 0, "no full relayout kept pages");
}

/// An edit the cache can't see as one paragraph's (another document in
/// the same view, a style change) lays everything out again.
#[test]
fn other_changes_lay_everything_out() {
    let mut doc = long_document();
    let mut c = Check::new(&doc);
    doc.set_style(Selection::caret(Position::new(3, 0)), Some("Heading1"));
    c.relayout(&doc, "a heading style");
    assert_eq!(c.cache.outcome, Outcome::Full);
    let other = long_document();
    c.relayout(&other, "another document");
    assert_eq!(c.cache.outcome, Outcome::Full);
}
