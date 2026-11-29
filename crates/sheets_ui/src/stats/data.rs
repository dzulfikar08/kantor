//! The data an analysis runs on, read from the workbook (no GPUI): the
//! first row of the range names the columns, each row below is a case.
//! Numbers stay numbers and text stays text (group names, Likert answers),
//! empty cells are missing. Rows that are empty everywhere are left out.

use anyhow::{Result, bail};
use kantor_stats::{Cell, Table};
use sheets_engine::{CellRange, Workbook};

use crate::pls::data::col_name;

/// The data read, and where from.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub table: Table,
    pub sheet: String,
    /// The cells read, `A1:K251`.
    pub range: String,
    /// The sheet's index and the range (cut to the used area).
    pub at: (u32, CellRange),
    /// The sheet row (0-based) of each case.
    pub row_at: Vec<u32>,
}

impl Loaded {
    /// `Data!A1:K251`.
    pub fn source(&self) -> String {
        format!("{}!{}", self.sheet, self.range)
    }
}

/// Read `range` of `sheet` (cut to the sheet's used area).
pub fn read(book: &Workbook, sheet: u32, range: CellRange) -> Result<Loaded> {
    let (rows, cols) = book.used_size(sheet);
    let (top, left) = (range.top, range.left);
    let bottom = range.bottom.min(rows.saturating_sub(1));
    let right = range.right.min(cols.saturating_sub(1));
    if rows == 0 || bottom <= top || right < left {
        bail!("the data needs a header row and at least one row below it");
    }
    let mut names: Vec<String> = Vec::new();
    for c in left..=right {
        let mut name = book.display_value(sheet, top, c).trim().to_owned();
        if name.is_empty() {
            name = col_name(c);
        }
        if names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            bail!("two columns are called {name}: column names must differ");
        }
        names.push(name);
    }
    let mut out = Vec::new();
    let mut row_at = Vec::new();
    for r in top + 1..=bottom {
        let mut row = Vec::with_capacity(names.len());
        let mut empty = true;
        for c in left..=right {
            let cell = match book.number_at(sheet, r, c) {
                Some((n, _)) => Cell::Num(n),
                None => {
                    let text = book.display_value(sheet, r, c).trim().to_owned();
                    if text.is_empty() {
                        Cell::Missing
                    } else {
                        Cell::Text(text)
                    }
                }
            };
            if !matches!(cell, Cell::Missing) {
                empty = false;
            }
            row.push(cell);
        }
        if !empty {
            out.push(row);
            row_at.push(r);
        }
    }
    let sheet_name = book
        .sheet_names()
        .get(sheet as usize)
        .cloned()
        .unwrap_or_default();
    let cut = CellRange {
        top,
        left,
        bottom,
        right,
    };
    Ok(Loaded {
        table: Table::from_rows(names, out),
        sheet: sheet_name,
        range: format!(
            "{}{}:{}{}",
            col_name(left),
            top + 1,
            col_name(right),
            bottom + 1
        ),
        at: (sheet, cut),
        row_at,
    })
}

/// What a column holds, for the variable lists.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnInfo {
    pub name: String,
    /// More text than numbers (answers to recode, group names).
    pub text: bool,
    /// Its distinct values (category keys) in SPSS's order, up to 50.
    pub values: Vec<String>,
}

/// The columns of `table` as the dialogs list them.
pub fn columns(table: &Table) -> Vec<ColumnInfo> {
    table
        .columns
        .iter()
        .map(|c| {
            let mut nums = 0;
            let mut texts = 0;
            let mut num_keys: Vec<f64> = Vec::new();
            let mut text_keys: Vec<String> = Vec::new();
            for cell in &c.cells {
                match cell {
                    Cell::Num(x) => {
                        nums += 1;
                        if num_keys.len() < 50 && !num_keys.contains(x) {
                            num_keys.push(*x);
                        }
                    }
                    Cell::Text(s) if !s.trim().is_empty() => {
                        texts += 1;
                        let s = s.trim().to_owned();
                        if text_keys.len() < 50 && !text_keys.contains(&s) {
                            text_keys.push(s);
                        }
                    }
                    _ => {}
                }
            }
            num_keys.sort_by(f64::total_cmp);
            text_keys.sort();
            let values = num_keys
                .into_iter()
                .map(kantor_stats::number_key)
                .chain(text_keys)
                .take(50)
                .collect();
            ColumnInfo {
                name: c.name.clone(),
                text: texts > nums,
                values,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn reads_numbers_text_and_blanks() {
        let mut b = Workbook::new_empty().unwrap();
        let cells: Vec<(u32, u32, String)> = [
            (0, 0, "X1_1"),
            (0, 1, "gender"),
            (0, 2, ""),
            (1, 0, "Sangat Setuju"),
            (1, 1, "Perempuan"),
            (1, 2, "3"),
            (2, 0, "4"),
            (2, 1, "Laki-laki"),
            (3, 0, "2"),
            (3, 1, "Perempuan"),
            (3, 2, "5"),
        ]
        .iter()
        .map(|(r, c, v)| (*r, *c, (*v).to_owned()))
        .collect();
        b.set_inputs(0, &cells).unwrap();
        let r = CellRange {
            top: 0,
            left: 0,
            bottom: 200,
            right: 10,
        };
        let l = read(&b, 0, r).unwrap();
        assert_eq!(l.range, "A1:C4");
        assert_eq!(l.source(), format!("{}!A1:C4", l.sheet));
        assert_eq!(l.table.rows(), 3);
        assert_eq!(l.row_at, [1, 2, 3]);
        let names: Vec<&str> = l.table.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["X1_1", "gender", "C"]);
        assert_eq!(
            l.table.columns[0].cells[0],
            Cell::Text("Sangat Setuju".into())
        );
        assert_eq!(l.table.columns[0].cells[1], Cell::Num(4.0));
        assert_eq!(l.table.columns[2].cells[1], Cell::Missing);
        let info = columns(&l.table);
        assert!(info[1].text);
        assert_eq!(info[1].values, ["Laki-laki", "Perempuan"]);
        assert!(!info[2].text);
        assert_eq!(info[2].values, ["3", "5"]);
    }
}
