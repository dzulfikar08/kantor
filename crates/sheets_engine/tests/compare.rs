//! `sheets_engine::compare`: workbook differences and the comparison
//! workbook.

use sheets_engine::compare::{
    self, ADDED_FILL, Alignment, CHANGED_FILL, ChangeKind, ContentKind, FORMULA_FILL, ObjectKind,
    SheetStatus,
};
use sheets_engine::{CellRange, StyleChange, Workbook};

/// Ten rows: `A` names, `B` numbers, `C` a formula on the row.
fn base() -> Workbook {
    let mut wb = Workbook::new_empty().unwrap();
    for r in 0..10u32 {
        wb.set_input(0, r, 0, &format!("item {}", r + 1)).unwrap();
        wb.set_input(0, r, 1, &((r + 1) * 10).to_string()).unwrap();
        wb.set_input(0, r, 2, &format!("=B{}*2", r + 1)).unwrap();
    }
    wb
}

#[test]
fn identical_workbooks_have_no_differences() {
    let d = compare::compare(&base(), &base());
    assert!(d.is_empty(), "{d:?}");
    assert_eq!(d.summary(), "No differences.");
    assert_eq!(d.sheets.len(), 1);
    assert_eq!(d.sheets[0].alignment, Alignment::Lcs);
}

#[test]
fn one_value_change() {
    let old = base();
    let mut new = base();
    new.set_input(0, 4, 1, "55").unwrap();
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert!(
        s.inserted_rows.is_empty() && s.deleted_rows.is_empty(),
        "{s:?}"
    );
    // B5 typed, C5 its formula's result.
    let b5 = s.cells.iter().find(|c| c.cell() == "B5").unwrap();
    let ch = b5.content.as_ref().unwrap();
    assert_eq!(ch.kind, ContentKind::Value);
    assert_eq!((ch.old_value.as_str(), ch.new_value.as_str()), ("50", "55"));
    let c5 = s.cells.iter().find(|c| c.cell() == "C5").unwrap();
    assert_eq!(c5.content.as_ref().unwrap().kind, ContentKind::Result);
    assert_eq!(s.cells.len(), 2, "{:?}", s.cells);
    assert_eq!(d.summary(), "Sheet1: 2 cells changed");
}

#[test]
fn a_formula_change() {
    let old = base();
    let mut new = base();
    new.set_input(0, 2, 2, "=B3*3").unwrap();
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert_eq!(s.cells.len(), 1, "{:?}", s.cells);
    let c = &s.cells[0];
    assert_eq!(c.cell(), "C3");
    let ch = c.content.as_ref().unwrap();
    assert_eq!(ch.kind, ContentKind::Formula);
    assert_eq!(ch.old_formula.as_deref(), Some("=B3*2"));
    assert_eq!(ch.new_formula.as_deref(), Some("=B3*3"));
}

#[test]
fn an_inserted_row_near_the_top_shifts_nothing_else() {
    let old = base();
    let mut new = base();
    new.insert_rows(0, 2, 1).unwrap();
    new.set_input(0, 2, 0, "new item").unwrap();
    new.set_input(0, 2, 1, "999").unwrap();
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert_eq!(s.alignment, Alignment::Lcs);
    assert_eq!(s.inserted_rows, vec![2]);
    assert!(s.deleted_rows.is_empty());
    assert!(s.inserted_columns.is_empty() && s.deleted_columns.is_empty());
    // The formulas below moved with their rows: not changes.
    assert!(s.cells.is_empty(), "{:?}", s.cells);
    assert_eq!(d.summary(), "Sheet1: 1 row inserted (row 3)");
}

#[test]
fn an_inserted_row_and_a_change_below_it() {
    let old = base();
    let mut new = base();
    new.insert_rows(0, 1, 1).unwrap();
    new.set_input(0, 1, 0, "new item").unwrap();
    // Old row 6 (B6 = 60) is row 7 now.
    new.set_input(0, 6, 1, "61").unwrap();
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert_eq!(s.inserted_rows, vec![1]);
    let b7 = s.cells.iter().find(|c| c.cell() == "B7").unwrap();
    assert_eq!((b7.old_row, b7.old_col), (5, 1));
    assert_eq!(b7.content.as_ref().unwrap().kind, ContentKind::Value);
}

#[test]
fn a_deleted_column() {
    let old = base();
    let mut new = base();
    new.delete_columns(0, 0, 0).unwrap();
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert_eq!(s.deleted_columns.len(), 1, "{s:?}");
    assert_eq!(s.deleted_columns[0].index, 0);
    assert!(s.deleted_columns[0].content.starts_with("item 1 | item 2"));
    assert!(s.inserted_columns.is_empty() && s.inserted_rows.is_empty());
    assert!(s.deleted_rows.is_empty());
    assert!(s.cells.is_empty(), "{:?}", s.cells);
    assert_eq!(d.summary(), "Sheet1: 1 column deleted (old column A)");
}

#[test]
fn added_removed_and_renamed_sheets() {
    // Added.
    let old = base();
    let mut new = base();
    let added = new.insert_sheet(1).unwrap();
    new.set_input(added, 0, 0, "x").unwrap();
    let d = compare::compare(&old, &new);
    assert_eq!(d.sheets.len(), 2);
    assert_eq!(d.sheets[1].status, SheetStatus::Added);
    assert_eq!(d.sheets[1].name, "Sheet2");
    assert!(d.sheets[0].is_empty());
    assert_eq!(d.summary(), "Sheet2: sheet added");

    // Removed: the reverse.
    let d = compare::compare(&new, &old);
    assert_eq!(d.sheets.len(), 2);
    let removed = d
        .sheets
        .iter()
        .find(|s| s.status == SheetStatus::Removed)
        .unwrap();
    assert_eq!(removed.name, "Sheet2");
    assert_eq!(removed.old_index, Some(1));

    // Renamed: matched by sheet id.
    let mut renamed = base();
    renamed.rename_sheet(0, "Data").unwrap();
    let d = compare::compare(&old, &renamed);
    assert_eq!(d.sheets.len(), 1);
    let s = &d.sheets[0];
    assert_eq!(s.status, SheetStatus::Matched);
    assert_eq!(s.name, "Data");
    assert_eq!(s.old_name.as_deref(), Some("Sheet1"));
    assert!(s.cells.is_empty(), "{:?}", s.cells);
    assert_eq!(d.summary(), "Data: renamed from Sheet1");
}

#[test]
fn a_number_format_change() {
    let old = base();
    let mut new = base();
    new.set_range_style_value(
        0,
        CellRange::from_corners((3, 1), (3, 1)),
        "num_fmt",
        "0.00%",
    )
    .unwrap();
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert_eq!(s.cells.len(), 1, "{:?}", s.cells);
    let c = &s.cells[0];
    assert_eq!(c.cell(), "B4");
    assert!(c.content.is_none());
    let (o, n) = c.number_format.clone().unwrap();
    assert_eq!(n, "0.00%");
    assert_ne!(o, n);
}

#[test]
fn a_style_change() {
    let old = base();
    let mut new = base();
    new.set_range_style(
        0,
        CellRange::from_corners((0, 0), (0, 0)),
        StyleChange::Bold(true),
    )
    .unwrap();
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert_eq!(s.cells.len(), 1, "{:?}", s.cells);
    let st = &s.cells[0].style;
    assert_eq!(st.len(), 1);
    assert_eq!(
        (
            st[0].property.as_str(),
            st[0].old.as_str(),
            st[0].new.as_str()
        ),
        ("bold", "no", "yes")
    );
}

#[test]
fn a_defined_name_change() {
    let mut old = base();
    old.set_defined_name("Rate", None, "Sheet1!$B$2").unwrap();
    old.set_defined_name("Gone", None, "Sheet1!$A$1").unwrap();
    let mut new = base();
    new.set_defined_name("Rate", None, "Sheet1!$B$3").unwrap();
    new.set_defined_name("Fresh", None, "Sheet1!$B$1").unwrap();
    let d = compare::compare(&old, &new);
    let find = |n: &str| d.names.iter().find(|c| c.name == n).unwrap();
    let rate = find("Rate");
    assert_eq!(rate.kind, ChangeKind::Changed);
    assert_eq!(rate.old_formula.as_deref(), Some("Sheet1!$B$2"));
    assert_eq!(rate.new_formula.as_deref(), Some("Sheet1!$B$3"));
    assert_eq!(find("Gone").kind, ChangeKind::Removed);
    assert_eq!(find("Fresh").kind, ChangeKind::Added);
    assert_eq!(d.names.len(), 3);
    assert!(
        d.summary()
            .contains("Defined names: 1 added, 1 removed, 1 changed")
    );
}

#[test]
fn notes_follow_the_alignment() {
    let mut old = base();
    old.set_note(0, 5, 0, "check this", "me").unwrap();
    let mut new = base();
    new.insert_rows(0, 0, 1).unwrap();
    new.set_input(0, 0, 0, "header").unwrap();
    new.set_note(0, 6, 0, "check this", "me").unwrap();
    new.set_note(0, 8, 0, "new note", "me").unwrap();
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert_eq!(s.inserted_rows, vec![0]);
    assert_eq!(s.objects.len(), 1, "{:?}", s.objects);
    assert_eq!(s.objects[0].object, ObjectKind::Note);
    assert_eq!(s.objects[0].kind, ChangeKind::Added);
    assert_eq!(s.objects[0].name, "A9");
}

#[test]
fn the_diff_serializes() {
    let old = base();
    let mut new = base();
    new.set_input(0, 0, 0, "first").unwrap();
    let d = compare::compare(&old, &new);
    let json = serde_json::to_string(&d).unwrap();
    assert!(json.contains("\"kind\":\"value\""), "{json}");
    let back: compare::WorkbookDiff = serde_json::from_str(&json).unwrap();
    assert_eq!(back, d);
}

#[test]
fn the_comparison_workbook_marks_changes_and_saves() {
    let old = base();
    let mut new = base();
    new.set_input(0, 0, 1, "11").unwrap(); // B1 value
    new.set_input(0, 1, 2, "=B2+1").unwrap(); // C2 formula
    new.set_input(0, 0, 4, "added").unwrap(); // E1 added
    new.insert_rows(0, 5, 1).unwrap(); // row 6 inserted
    new.set_input(0, 5, 0, "inserted").unwrap();
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert_eq!(s.inserted_rows, vec![5], "{s:?}");

    let mut cmp = compare::comparison_workbook(&new, &d).unwrap();
    assert_eq!(cmp.sheet_names(), vec!["Changes", "Sheet1"]);
    let fill = |wb: &Workbook, r, c| wb.cell_style(1, r, c).fill;
    let check = |wb: &Workbook| {
        assert_eq!(fill(wb, 0, 1), Some(CHANGED_FILL));
        assert_eq!(fill(wb, 1, 2), Some(FORMULA_FILL));
        assert_eq!(fill(wb, 0, 4), Some(ADDED_FILL));
        assert_eq!(fill(wb, 5, 0), Some(ADDED_FILL));
        assert_eq!(fill(wb, 3, 0), None);
        // The list: header, then one row per change.
        assert_eq!(wb.display_value(0, 0, 0), "Sheet");
        assert_eq!(wb.display_value(0, 0, 3), "Old value");
        let changes: Vec<String> = (1..10).map(|r| wb.display_value(0, r, 2)).collect();
        assert!(changes.contains(&"Row inserted".to_owned()), "{changes:?}");
        assert!(changes.contains(&"Value changed".to_owned()), "{changes:?}");
        assert!(
            changes.contains(&"Formula changed".to_owned()),
            "{changes:?}"
        );
        assert!(changes.contains(&"Added".to_owned()), "{changes:?}");
        let formula_row = (1..10)
            .find(|&r| wb.display_value(0, r, 2) == "Formula changed")
            .unwrap();
        assert_eq!(wb.display_value(0, formula_row, 3), "=B2*2");
        assert_eq!(wb.display_value(0, formula_row, 4), "=B2+1");
    };
    check(&cmp);
    // The old value in a note.
    assert_eq!(cmp.note_at(1, 0, 1).unwrap().text, "Was: 10");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("comparison.xlsx");
    cmp.save_as(&path).unwrap();
    let problems = sheets_engine::package_problems(&std::fs::read(&path).unwrap());
    assert!(problems.is_empty(), "{problems:?}");
    let back = Workbook::open(&path).unwrap();
    assert_eq!(back.sheet_names(), vec!["Changes", "Sheet1"]);
    check(&back);
    // The newer workbook itself is untouched.
    assert_eq!(new.sheet_names(), vec!["Sheet1"]);
    assert_eq!(new.cell_style(0, 0, 1).fill, None);
}

#[test]
fn the_changes_sheet_name_avoids_a_taken_one() {
    let old = base();
    let mut new = base();
    new.rename_sheet(0, "Changes").unwrap();
    new.set_input(0, 0, 0, "x").unwrap();
    let d = compare::compare(&old, &new);
    let cmp = compare::comparison_workbook(&new, &d).unwrap();
    assert_eq!(cmp.sheet_names(), vec!["Changes 2", "Changes"]);
}

#[test]
fn identical_rows_everywhere_still_align() {
    // Many equal rows: the LCS must still find the one inserted.
    let mut old = Workbook::new_empty().unwrap();
    for r in 0..300u32 {
        old.set_input(0, r, 0, "same").unwrap();
    }
    let mut new = Workbook::new_empty().unwrap();
    for r in 0..301u32 {
        new.set_input(0, r, 0, if r == 150 { "other" } else { "same" })
            .unwrap();
    }
    let d = compare::compare(&old, &new);
    let s = &d.sheets[0];
    assert_eq!(s.inserted_rows.len(), 1, "{s:?}");
    assert!(s.cells.is_empty());
}

#[test]
fn unrelated_sheets_with_the_same_id_are_not_paired() {
    // Two workbooks that both number their first sheet 1: one has a "Budget"
    // sheet, the other a "Staff" list and the same "Budget" second.
    let mut old = Workbook::new_empty().unwrap();
    old.rename_sheet(0, "Budget").unwrap();
    old.set_input(0, 0, 0, "Rent").unwrap();
    old.set_input(0, 0, 1, "1200").unwrap();
    let mut new = Workbook::new_empty().unwrap();
    new.rename_sheet(0, "Staff").unwrap();
    for r in 0..5u32 {
        new.set_input(0, r, 0, &format!("person {r}")).unwrap();
    }
    let budget = new.insert_sheet(1).unwrap();
    new.rename_sheet(budget, "Budget").unwrap();
    new.set_input(budget, 0, 0, "Rent").unwrap();
    new.set_input(budget, 0, 1, "1300").unwrap();

    let d = compare::compare(&old, &new);
    let budget = d.sheets.iter().find(|s| s.name == "Budget").unwrap();
    assert_eq!(budget.status, SheetStatus::Matched);
    assert_eq!(budget.old_name, None);
    assert_eq!(budget.cells.len(), 1, "{:?}", budget.cells);
    let staff = d.sheets.iter().find(|s| s.name == "Staff").unwrap();
    assert_eq!(staff.status, SheetStatus::Added);

    // Renamed with nothing in common: added and removed, not "renamed".
    let mut other = Workbook::new_empty().unwrap();
    other.rename_sheet(0, "Staff").unwrap();
    other.set_input(0, 0, 0, "person 0").unwrap();
    let d = compare::compare(&old, &other);
    assert_eq!(d.sheets.len(), 2, "{:?}", d.sheets);
    assert!(d.sheets.iter().any(|s| s.status == SheetStatus::Added));
    assert!(d.sheets.iter().any(|s| s.status == SheetStatus::Removed));
}
