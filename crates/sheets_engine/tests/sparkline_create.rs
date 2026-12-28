//! Sparklines made, changed and cleared in Kantor: what they show, undo,
//! what a save writes (read back the same), renamed and copied sheets.

#[path = "support/pivot_check.rs"]
mod pivot_check;

use std::path::{Path, PathBuf};

use pivot_check::parts;
use sheets_engine::{CellRange, SparkKind, SparkOptions, Workbook, package_problems};

const SHEET1: &str = "xl/worksheets/sheet1.xml";

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/xlsx")
        .join(name)
}

fn r(a: (u32, u32), b: (u32, u32)) -> CellRange {
    CellRange::from_corners(a, b)
}

/// Three rows of four numbers from B2, a workbook of Kantor's own.
fn book() -> Workbook {
    let mut wb = Workbook::new_empty().unwrap();
    let cells: Vec<_> = (0..12u32)
        .map(|i| (1 + i / 4, 1 + i % 4, (i * i).to_string()))
        .collect();
    wb.set_inputs(0, &cells).unwrap();
    wb
}

fn save(wb: &mut Workbook, dir: &Path, name: &str) -> (Workbook, String) {
    let path = dir.join(name);
    wb.save_as(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(package_problems(&bytes), Vec::<String>::new());
    // For the Office validator: KANTOR_SPARKLINES_OUT=/folder.
    if let Ok(out) = std::env::var("KANTOR_SPARKLINES_OUT") {
        std::fs::copy(&path, Path::new(&out).join(name)).unwrap();
    }
    let xml = parts(&path).remove(SHEET1).unwrap();
    (Workbook::open(&path).unwrap(), xml)
}

fn columns() -> SparkOptions {
    SparkOptions {
        kind: SparkKind::Column,
        color: Some(0x00B050),
        high: true,
        same_scale: true,
        ..SparkOptions::default()
    }
}

#[test]
fn inserted_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut wb = book();
    let (data, at) = (r((1, 1), (3, 4)), r((1, 5), (3, 5)));
    wb.insert_sparklines(0, at, 0, data, &columns()).unwrap();
    let first = wb.sparkline(0, 1, 5).unwrap();
    assert_eq!(
        first.values,
        [Some(0.0), Some(1.0), Some(4.0), Some(9.0)],
        "its own row"
    );
    assert_eq!((first.min, first.max), (0.0, 121.0), "the group's scale");
    assert_eq!(first.series, 0x00B050);
    assert!(first.high.is_some() && first.low.is_none());

    let (mut back, xml) = save(&mut wb, dir.path(), "new.xlsx");
    assert_eq!(xml.matches("<x14:sparkline>").count(), 3, "{xml}");
    for row in 1..=3 {
        assert_eq!(back.sparkline(0, row, 5), wb.sparkline(0, row, 5));
    }
    let o = back.sparkline_options(0, 2, 5).unwrap();
    assert_eq!(
        o,
        SparkOptions {
            color: None,
            ..columns()
        }
    );
    // Saved, then undone: gone from the next file too.
    wb.undo().unwrap();
    assert!(!wb.has_sparklines(0));
    let (_, xml) = save(&mut wb, dir.path(), "undone.xlsx");
    assert!(!xml.contains("sparkline"), "{xml}");
    wb.redo().unwrap();
    assert!(wb.has_sparklines(0));
}

#[test]
fn a_group_is_changed_and_cleared() {
    let mut wb = book();
    let (data, at) = (r((1, 1), (3, 4)), r((1, 5), (3, 5)));
    let line = SparkOptions::default();
    wb.insert_sparklines(0, at, 0, data, &line).unwrap();
    wb.set_sparkline_options(0, 2, 5, &columns()).unwrap();
    assert_eq!(wb.sparkline(0, 1, 5).unwrap().kind, SparkKind::Column);
    assert!(wb.set_sparkline_options(0, 9, 9, &columns()).is_err());
    // One cell, then the whole group.
    assert!(wb.clear_sparklines(0, &[r((1, 5), (1, 5))], false));
    assert!(wb.sparkline(0, 1, 5).is_none() && wb.sparkline(0, 2, 5).is_some());
    assert!(wb.clear_sparklines(0, &[r((2, 5), (2, 5))], true));
    assert!(!wb.has_sparklines(0));
    assert!(!wb.clear_sparklines(0, &[at], false), "nothing left");
    // One undo step each.
    wb.undo().unwrap();
    assert!(wb.sparkline(0, 3, 5).is_some());
}

#[test]
fn renamed_moved_and_copied_with_their_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let mut wb = book();
    let (data, at) = (r((1, 1), (1, 4)), r((1, 5), (1, 5)));
    wb.insert_sparklines(0, at, 0, data, &SparkOptions::default())
        .unwrap();
    let before = wb.sparkline(0, 1, 5).unwrap().values.clone();
    wb.rename_sheet(0, "Sales & Costs").unwrap();
    assert_eq!(wb.sparkline(0, 1, 5).unwrap().values, before);
    wb.insert_rows(0, 0, 2).unwrap();
    assert!(wb.sparkline(0, 1, 5).is_none());
    assert_eq!(wb.sparkline(0, 3, 5).unwrap().values, before);
    let (mut back, xml) = save(&mut wb, dir.path(), "renamed.xlsx");
    assert!(
        xml.contains("<xm:f>'Sales &amp; Costs'!B4:E4</xm:f><xm:sqref>F4</xm:sqref>"),
        "{xml}"
    );
    assert_eq!(back.sparkline(0, 3, 5).unwrap().values, before);
    // The copy's draws the copy's cells.
    let copy = wb.copy_sheet(0, 1).unwrap();
    wb.set_inputs(copy, &[(3, 1, "77".into())]).unwrap();
    assert_eq!(
        wb.sparkline(copy, 3, 5).unwrap().values[0],
        Some(77.0),
        "its own data"
    );
    assert_eq!(wb.sparkline(0, 3, 5).unwrap().values, before);
}

#[test]
fn the_files_other_extensions_and_groups_stay() {
    let dir = tempfile::tempdir().unwrap();
    let mut wb = Workbook::open(corpus("15_sparklines_cf_dv.xlsx")).unwrap();
    let s = wb
        .sheet_names()
        .iter()
        .position(|n| n == "Metrics")
        .unwrap() as u32;
    let kept: Vec<_> = (1..5).map(|row| wb.sparkline(s, row, 5)).collect();
    let (data, at) = (r((1, 1), (1, 4)), r((20, 5), (20, 5)));
    wb.insert_sparklines(s, at, s, data, &columns()).unwrap();
    let (mut back, xml) = save(&mut wb, dir.path(), "added.xlsx");
    assert!(back.sparkline(s, 20, 5).is_some());
    for (row, k) in (1..5).zip(kept) {
        assert_eq!(back.sparkline(s, row, 5), k, "row {row}");
    }
    // The sheet's own list (a data bar rule has one inside it too).
    let doc = roxmltree::Document::parse(&xml).unwrap();
    assert_eq!(pivot_check::els(doc.root_element(), "extLst").count(), 1);
    assert_eq!(xml.matches("{05C60535").count(), 1, "one extension: {xml}");
    assert!(xml.contains("{78C0D931"), "the data bars' stays: {xml}");
}
