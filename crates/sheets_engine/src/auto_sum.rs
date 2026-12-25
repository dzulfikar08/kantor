//! AutoSum: which cells Excel's Σ button would add up.
//!
//! For one cell it guesses the numbers right above, else those right to the
//! left; with blank cells between, the nearest numbers above, else to the
//! left (the blank cells are part of the range, so numbers typed there later
//! count). A run of numbers ends at text (a header), at a blank cell and
//! where dates and plain numbers meet.
//!
//! For a selection it totals each column under it, or each row beside it,
//! in the selection's own last row or column when that is blank.

use anyhow::{Result, bail};

use crate::{CellRange, MAX_COLS, MAX_ROWS, ValueKind, Workbook};

/// The functions of the AutoSum menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoFn {
    Sum,
    Average,
    /// Count Numbers.
    Count,
    Max,
    Min,
}

impl AutoFn {
    pub const ALL: [AutoFn; 5] = [Self::Sum, Self::Average, Self::Count, Self::Max, Self::Min];

    /// The function's name in formulas.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sum => "SUM",
            Self::Average => "AVERAGE",
            Self::Count => "COUNT",
            Self::Max => "MAX",
            Self::Min => "MIN",
        }
    }

    fn formula(self, range: CellRange) -> String {
        format!("={}({})", self.name(), range.name())
    }
}

/// What a cell is to AutoSum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Empty,
    Number,
    Date,
    /// An error doesn't end a run: leaving it out would hide it.
    Error,
    /// Text, TRUE or FALSE.
    Other,
}

/// The run of numbers before position `at` (above or left of it, nearest
/// first): its first and last position, blank cells next to `at` included.
/// `kind` tells what is at a position; `used`: nothing is at or after it.
/// `adjacent`: only a run that touches `at`.
fn run_before(
    at: u32,
    used: u32,
    adjacent: bool,
    kind: impl Fn(u32) -> Kind,
) -> Option<(u32, u32)> {
    if adjacent && at > used {
        return None;
    }
    let mut start = None;
    let mut of = None;
    for i in (0..at.min(used)).rev() {
        match kind(i) {
            Kind::Empty if start.is_none() && !adjacent => {}
            Kind::Empty | Kind::Other => break,
            Kind::Error => start = Some(i),
            k => {
                if of.is_some_and(|of| of != k) {
                    break;
                }
                of = Some(k);
                start = Some(i);
            }
        }
    }
    start.map(|s| (s, at - 1))
}

impl Workbook {
    fn auto_kind(&self, sheet: u32, row: u32, col: u32) -> Kind {
        if !self.is_filled(sheet, row, col) {
            return Kind::Empty;
        }
        match self.value_kind(sheet, row, col) {
            ValueKind::Number if self.is_date_format(sheet, row, col) => Kind::Date,
            ValueKind::Number => Kind::Number,
            ValueKind::Error => Kind::Error,
            _ => Kind::Other,
        }
    }

    fn numbers_above(
        &self,
        sheet: u32,
        (row, col): (u32, u32),
        adjacent: bool,
    ) -> Option<CellRange> {
        let used = self.used_size(sheet).0;
        let (a, b) = run_before(row, used, adjacent, |r| self.auto_kind(sheet, r, col))?;
        Some(CellRange::from_corners((a, col), (b, col)))
    }

    fn numbers_left(
        &self,
        sheet: u32,
        (row, col): (u32, u32),
        adjacent: bool,
    ) -> Option<CellRange> {
        let used = self.used_size(sheet).1;
        let (a, b) = run_before(col, used, adjacent, |c| self.auto_kind(sheet, row, c))?;
        Some(CellRange::from_corners((row, a), (row, b)))
    }

    /// The cells AutoSum offers for the one cell `cell` `(row, col)`.
    pub fn auto_sum_guess(&self, sheet: u32, cell: (u32, u32)) -> Option<CellRange> {
        self.numbers_above(sheet, cell, true)
            .or_else(|| self.numbers_left(sheet, cell, true))
            .or_else(|| self.numbers_above(sheet, cell, false))
            .or_else(|| self.numbers_left(sheet, cell, false))
    }

    /// The formulas AutoSum writes for the selection `range`: `(row, col,
    /// formula)`, all in blank cells. An error when it has nothing to total.
    pub fn auto_sum_cells(
        &self,
        sheet: u32,
        range: CellRange,
        f: AutoFn,
    ) -> Result<Vec<(u32, u32, String)>> {
        let cells = self
            .auto_sum_block(sheet, range)
            .map(|b| self.auto_totals(sheet, b, f))
            .transpose()?
            .unwrap_or_default();
        if cells.is_empty() {
            bail!("no numbers to total in or next to the selection");
        }
        Ok(cells)
    }

    /// `range` cut down to where the sheet has cells: whole columns end at
    /// their last value, so their totals go right under it.
    fn auto_sum_block(&self, sheet: u32, range: CellRange) -> Option<CellRange> {
        let (whole_cols, whole_rows) = (range.is_whole_columns(), range.is_whole_rows());
        if !whole_cols && !whole_rows {
            return Some(range);
        }
        let (rows, cols) = self.used_size(sheet);
        let mut r = range.clip(rows, cols)?;
        while whole_cols && r.bottom > r.top && self.blank_row(sheet, r.bottom, &r) {
            r.bottom -= 1;
        }
        while whole_rows && r.right > r.left && self.blank_col(sheet, r.right, &r) {
            r.right -= 1;
        }
        Some(r)
    }

    fn blank_row(&self, sheet: u32, row: u32, r: &CellRange) -> bool {
        !(r.left..=r.right).any(|c| self.is_filled(sheet, row, c))
    }

    fn blank_col(&self, sheet: u32, col: u32, r: &CellRange) -> bool {
        !(r.top..=r.bottom).any(|row| self.is_filled(sheet, row, col))
    }

    fn auto_totals(&self, sheet: u32, r: CellRange, f: AutoFn) -> Result<Vec<(u32, u32, String)>> {
        let (tall, wide) = (r.rows_count() > 1, r.cols_count() > 1);
        if (r.top..=r.bottom).all(|row| self.blank_row(sheet, row, &r)) {
            return Ok(self.auto_blank(sheet, r, f));
        }
        // Totals go in a blank last row or column of the selection, else in
        // the first blank row under it (beside it, for one row).
        let own_row = tall && self.blank_row(sheet, r.bottom, &r);
        let own_col = wide && self.blank_col(sheet, r.right, &r);
        let data = CellRange {
            bottom: r.bottom - u32::from(own_row),
            right: r.right - u32::from(own_col),
            ..r
        };
        let row_totals = own_col || !tall;
        let col_totals = own_row || (tall && !own_col);
        let mut out = Vec::new();
        if row_totals {
            let at = if own_col {
                r.right
            } else {
                let next = (r.right + 1..MAX_COLS).find(|c| self.blank_col(sheet, *c, &r));
                match next {
                    Some(c) => c,
                    None => bail!("there is no room beside the selection for a total"),
                }
            };
            for row in data.top..=data.bottom {
                let first = self.first_number(f, wide && tall, data.left..=data.right, |c| {
                    self.auto_kind(sheet, row, c)
                });
                if let Some(c) = first {
                    let of = CellRange::from_corners((row, c), (row, data.right));
                    out.push((row, at, f.formula(of)));
                }
            }
        }
        if col_totals {
            let at = if own_row {
                r.bottom
            } else {
                let next = (r.bottom + 1..MAX_ROWS).find(|row| self.blank_row(sheet, *row, &r));
                match next {
                    Some(row) => row,
                    None => bail!("there is no room under the selection for a total"),
                }
            };
            // The corner totals the row totals.
            let corner = out.first().map(|t| t.0).filter(|_| row_totals);
            for col in data.left..=data.right {
                let first = self.first_number(f, wide && tall, data.top..=data.bottom, |row| {
                    self.auto_kind(sheet, row, col)
                });
                if let Some(row) = first {
                    let of = CellRange::from_corners((row, col), (data.bottom, col));
                    out.push((at, col, f.formula(of)));
                }
            }
            if let Some(top) = corner {
                let of = CellRange::from_corners((top, r.right), (data.bottom, r.right));
                out.push((at, r.right, f.formula(of)));
            }
        }
        Ok(out)
    }

    /// Where the numbers of a column or row start: past headers and, in a
    /// table (`block`), past dates, which a sum has no use for.
    fn first_number(
        &self,
        f: AutoFn,
        block: bool,
        mut at: std::ops::RangeInclusive<u32>,
        kind: impl Fn(u32) -> Kind,
    ) -> Option<u32> {
        let dates = !(block && f == AutoFn::Sum);
        let mut date = None;
        let number = at.find(|&i| match kind(i) {
            Kind::Number | Kind::Error => true,
            Kind::Date => {
                date = date.or(Some(i));
                false
            }
            _ => false,
        });
        number.or(date.filter(|_| dates))
    }

    /// A blank selection: a row under numbers gets each column's total, a
    /// column beside them each row's.
    fn auto_blank(&self, sheet: u32, r: CellRange, f: AutoFn) -> Vec<(u32, u32, String)> {
        let mut out = Vec::new();
        if r.rows_count() == 1 {
            for col in r.left..=r.right {
                let of = self.numbers_above(sheet, (r.top, col), false);
                out.extend(of.map(|of| (r.top, col, f.formula(of))));
            }
        } else if r.cols_count() == 1 {
            for row in r.top..=r.bottom {
                let of = self.numbers_left(sheet, (row, r.left), false);
                out.extend(of.map(|of| (row, r.left, f.formula(of))));
            }
        }
        if out.is_empty()
            && let Some(of) = self.auto_sum_guess(sheet, (r.bottom, r.right))
        {
            out.push((r.bottom, r.right, f.formula(of)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{NumberFormat, StyleChange, formula::parse_range};

    /// A workbook with `rows` from A1, `|` between cells.
    fn book(rows: &[&str]) -> Workbook {
        let mut wb = Workbook::new_empty().unwrap();
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.split('|').enumerate() {
                if !v.trim().is_empty() {
                    wb.set_input(0, r as u32, c as u32, v.trim()).unwrap();
                }
            }
        }
        wb
    }

    fn guess(wb: &Workbook, cell: &str) -> Option<String> {
        let c = parse_range(cell).unwrap();
        wb.auto_sum_guess(0, (c.top, c.left)).map(|r| r.name())
    }

    fn cells(wb: &Workbook, range: CellRange, f: AutoFn) -> Vec<String> {
        wb.auto_sum_cells(0, range, f)
            .unwrap()
            .into_iter()
            .map(|(r, c, f)| format!("{}{f}", crate::cell_name(r, c)))
            .collect()
    }

    fn sums(wb: &Workbook, range: &str) -> Vec<String> {
        cells(wb, parse_range(range).unwrap(), AutoFn::Sum)
    }

    #[test]
    fn one_cell_takes_the_numbers_above_first() {
        let wb = book(&["Sales|Cost", "1|4", "2|5", "3|6", "|"]);
        assert_eq!(guess(&wb, "A5").as_deref(), Some("A2:A4"));
        assert_eq!(guess(&wb, "B5").as_deref(), Some("B2:B4"));
        // Nothing above C3: the row to its left.
        assert_eq!(guess(&wb, "C3").as_deref(), Some("A3:B3"));
        assert_eq!(guess(&wb, "A1"), None);
        assert_eq!(guess(&wb, "A2"), None, "only the header above");
    }

    #[test]
    fn gaps_and_text_end_the_run() {
        // A blank inside the numbers ends the run; blanks next to the cell
        // are part of it.
        let wb = book(&["1", "2", "", "3", "4", "", ""]);
        assert_eq!(guess(&wb, "A6").as_deref(), Some("A4:A5"));
        assert_eq!(guess(&wb, "A7").as_deref(), Some("A4:A6"));
        assert_eq!(guess(&wb, "A3").as_deref(), Some("A1:A2"));
        // Far below the used range.
        assert_eq!(guess(&wb, "A50").as_deref(), Some("A4:A49"));
        let wb = book(&["1|2", "note|7", "|"]);
        assert_eq!(guess(&wb, "A3"), None, "text right above");
        // Numbers right beside win over numbers above a gap.
        let wb = book(&["9||", "||", "|5|6"]);
        assert_eq!(guess(&wb, "D3").as_deref(), Some("B3:C3"));
        let wb = book(&["||9", "||", "4|5|"]);
        assert_eq!(guess(&wb, "C3").as_deref(), Some("A3:B3"));
    }

    #[test]
    fn dates_and_errors() {
        let mut wb = book(&["46333", "10", "=1/0", "20", ""]);
        wb.set_range_style(
            0,
            parse_range("A1").unwrap(),
            StyleChange::NumberFormat(NumberFormat::Date),
        )
        .unwrap();
        assert_eq!(guess(&wb, "A5").as_deref(), Some("A2:A4"));
        assert_eq!(guess(&wb, "A2").as_deref(), Some("A1"));
    }

    #[test]
    fn a_column_is_totalled_under_it() {
        let wb = book(&["Head", "1", "2", "3"]);
        assert_eq!(sums(&wb, "A2:A4"), ["A5=SUM(A2:A4)"]);
        assert_eq!(sums(&wb, "A1:A4"), ["A5=SUM(A2:A4)"], "not the header");
        // The selection's own blank last cell.
        assert_eq!(sums(&wb, "A2:A6"), ["A6=SUM(A2:A5)"]);
        // The cell below is taken: the next blank one.
        let wb = book(&["1", "2", "3"]);
        assert_eq!(sums(&wb, "A1:A2"), ["A4=SUM(A1:A2)"]);
        let max = cells(&wb, parse_range("A1:A3").unwrap(), AutoFn::Max);
        assert_eq!(max, ["A4=MAX(A1:A3)"]);
    }

    #[test]
    fn a_row_is_totalled_beside_it() {
        let wb = book(&["Q1|1|2|3"]);
        assert_eq!(sums(&wb, "A1:D1"), ["E1=SUM(B1:D1)"]);
        assert_eq!(sums(&wb, "B1:E1"), ["E1=SUM(B1:D1)"]);
    }

    #[test]
    fn a_block_gets_totals_where_it_has_room() {
        let wb = book(&["|Jan|Feb", "x|1|2", "y|3|4"]);
        assert_eq!(sums(&wb, "A1:C3"), ["B4=SUM(B2:B3)", "C4=SUM(C2:C3)"]);
        assert_eq!(sums(&wb, "B2:C4"), ["B4=SUM(B2:B3)", "C4=SUM(C2:C3)"]);
        assert_eq!(sums(&wb, "B2:D3"), ["D2=SUM(B2:C2)", "D3=SUM(B3:C3)"]);
        assert_eq!(
            sums(&wb, "A1:D4"),
            [
                "D2=SUM(B2:C2)",
                "D3=SUM(B3:C3)",
                "B4=SUM(B2:B3)",
                "C4=SUM(C2:C3)",
                "D4=SUM(D2:D3)"
            ]
        );
    }

    #[test]
    fn a_blank_selection_totals_what_is_next_to_it() {
        let wb = book(&["|Jan|Feb", "x|1|2", "y|3|4"]);
        assert_eq!(sums(&wb, "B4:C4"), ["B4=SUM(B2:B3)", "C4=SUM(C2:C3)"]);
        assert_eq!(sums(&wb, "D2:D3"), ["D2=SUM(B2:C2)", "D3=SUM(B3:C3)"]);
        let far = parse_range("H20:J30").unwrap();
        assert!(wb.auto_sum_cells(0, far, AutoFn::Sum).is_err());
    }

    #[test]
    fn whole_columns_end_at_their_last_value() {
        let wb = book(&["Head|", "1|", "2|", "|", "|9"]);
        let a = cells(&wb, CellRange::columns(0, 0), AutoFn::Average);
        assert_eq!(a, ["A4=AVERAGE(A2:A3)"]);
        assert!(
            wb.auto_sum_cells(0, CellRange::columns(5, 5), AutoFn::Sum)
                .is_err()
        );
    }

    #[test]
    fn totals_are_one_undo_step() {
        let mut wb = book(&["1|2", "3|4"]);
        let cells = wb
            .auto_sum_cells(0, parse_range("A1:C3").unwrap(), AutoFn::Sum)
            .unwrap();
        wb.set_inputs(0, &cells).unwrap();
        assert_eq!(wb.display_value(0, 2, 2), "10");
        assert!(wb.undo().unwrap());
        assert_eq!(wb.input(0, 2, 2), "");
        assert_eq!(wb.input(0, 0, 2), "");
    }
}
