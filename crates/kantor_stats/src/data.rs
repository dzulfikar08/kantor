//! The data: named columns of cells (numbers, text or missing), as a sheet
//! holds them. Numeric analyses read numbers and treat text and the
//! spec's missing-value codes as missing; grouping variables and crosstabs
//! read numbers and text alike as categories.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Error, codes};

/// One cell: a number, text, or nothing (`null` in JSON).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Cell {
    Num(f64),
    Text(String),
    Missing,
}

impl Cell {
    /// The number in the cell; text that reads as a number counts.
    pub fn number(&self) -> Option<f64> {
        match self {
            Cell::Num(x) if x.is_finite() => Some(*x),
            Cell::Text(s) => s.trim().parse::<f64>().ok().filter(|x| x.is_finite()),
            _ => None,
        }
    }

    /// The cell as a category key: numbers without trailing zeros, text
    /// trimmed; `None` when empty.
    pub fn key(&self) -> Option<String> {
        match self {
            Cell::Num(x) if x.is_finite() => Some(number_key(*x)),
            Cell::Text(s) => {
                let s = s.trim();
                if s.is_empty() {
                    None
                } else if let Ok(x) = s.parse::<f64>() {
                    Some(number_key(x))
                } else {
                    Some(s.to_owned())
                }
            }
            _ => None,
        }
    }
}

/// `1`, `2.5`, `-3`: how a numeric category is written.
pub fn number_key(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e15 {
        format!("{}", x as i64)
    } else {
        format!("{x}")
    }
}

/// A named column.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    #[serde(rename = "values")]
    pub cells: Vec<Cell>,
}

/// Columns of equal length; row `i` is case `i`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub columns: Vec<Column>,
}

impl Table {
    /// A table from column names and rows (short rows are padded with
    /// missing cells).
    pub fn from_rows(names: Vec<String>, rows: Vec<Vec<Cell>>) -> Self {
        let mut columns: Vec<Column> = names
            .into_iter()
            .map(|name| Column {
                name,
                cells: Vec::with_capacity(rows.len()),
            })
            .collect();
        for row in rows {
            let mut row = row.into_iter();
            for c in &mut columns {
                c.cells.push(row.next().unwrap_or(Cell::Missing));
            }
        }
        Self { columns }
    }

    /// The number of rows (the longest column).
    pub fn rows(&self) -> usize {
        self.columns
            .iter()
            .map(|c| c.cells.len())
            .max()
            .unwrap_or(0)
    }

    /// The column called `name`: exactly, else ignoring case and outer spaces.
    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.name == name).or_else(|| {
            let n = name.trim();
            self.columns
                .iter()
                .find(|c| c.name.trim().eq_ignore_ascii_case(n))
        })
    }

    pub(crate) fn column_mut(&mut self, name: &str) -> Option<&mut Column> {
        let i = self
            .columns
            .iter()
            .position(|c| c.name == name)
            .or_else(|| {
                let n = name.trim();
                self.columns
                    .iter()
                    .position(|c| c.name.trim().eq_ignore_ascii_case(n))
            })?;
        self.columns.get_mut(i)
    }

    /// The column's cell in row `i` (missing past its end).
    pub fn cell<'a>(col: &'a Column, i: usize) -> &'a Cell {
        col.cells.get(i).unwrap_or(&Cell::Missing)
    }
}

/// Settings every analysis shares: user-missing codes, value labels and
/// the significance level for intervals.
#[derive(Clone, Debug, Default)]
pub struct Context {
    pub missing_values: Vec<f64>,
    pub value_labels: BTreeMap<String, BTreeMap<String, String>>,
    /// Significance level: intervals are (1 − alpha) × 100 %.
    pub alpha: f64,
}

impl Context {
    pub fn new() -> Self {
        Self {
            alpha: 0.05,
            ..Self::default()
        }
    }

    fn is_user_missing(&self, x: f64) -> bool {
        self.missing_values.iter().any(|m| (m - x).abs() < 1e-12)
    }

    /// The label of category `key` of `var`, or the key.
    pub fn label(&self, var: &str, key: &str) -> String {
        self.value_labels
            .iter()
            .find(|(v, _)| v.trim().eq_ignore_ascii_case(var.trim()))
            .and_then(|(_, m)| m.get(key))
            .cloned()
            .unwrap_or_else(|| key.to_owned())
    }

    pub(crate) fn find<'a>(&self, table: &'a Table, name: &str) -> Result<&'a Column, Error> {
        table
            .column(name)
            .ok_or_else(|| Error::new(codes::UNKNOWN_COLUMN, &[name]))
    }

    /// A column as numbers, NaN where missing, text or a missing code.
    /// Also returns how many cells held (non-numeric) text.
    pub(crate) fn numbers(&self, table: &Table, name: &str) -> Result<Numeric, Error> {
        let col = self.find(table, name)?;
        let n = table.rows();
        let mut values = Vec::with_capacity(n);
        let mut text = 0;
        for i in 0..n {
            let c = Table::cell(col, i);
            let x = match c.number() {
                Some(x) if !self.is_user_missing(x) => x,
                Some(_) => f64::NAN,
                None => {
                    if matches!(c, Cell::Text(s) if !s.trim().is_empty()) {
                        text += 1;
                    }
                    f64::NAN
                }
            };
            values.push(x);
        }
        Ok(Numeric {
            name: col.name.clone(),
            values,
            text,
        })
    }

    /// A column as category keys (`None` where missing or a missing code).
    pub(crate) fn categories(
        &self,
        table: &Table,
        name: &str,
    ) -> Result<(String, Vec<Option<String>>), Error> {
        let col = self.find(table, name)?;
        let keys = (0..table.rows())
            .map(|i| {
                let c = Table::cell(col, i);
                match c.number() {
                    Some(x) if self.is_user_missing(x) => None,
                    _ => c.key(),
                }
            })
            .collect();
        Ok((col.name.clone(), keys))
    }
}

/// A numeric column read for an analysis.
pub(crate) struct Numeric {
    pub name: String,
    pub values: Vec<f64>,
    pub text: usize,
}

/// Category keys in SPSS's order: numbers ascending, then text in
/// alphabetical order.
pub(crate) fn sort_keys(keys: &mut [String]) {
    keys.sort_by(|a, b| match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => x.total_cmp(&y),
        (Ok(_), Err(_)) => std::cmp::Ordering::Less,
        (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_from_json() {
        let t: Table = serde_json::from_str(
            r#"{"columns": [{"name": "x", "values": [1, "2", null, "n/a", 9]},
                            {"name": "g", "values": ["a", "b", 1.0, 2.5, " "]}]}"#,
        )
        .unwrap();
        let mut ctx = Context::new();
        ctx.missing_values = vec![9.0];
        let x = ctx.numbers(&t, "X").unwrap();
        assert_eq!(x.values[..2], [1.0, 2.0]);
        assert!(x.values[2].is_nan() && x.values[3].is_nan() && x.values[4].is_nan());
        assert_eq!(x.text, 1);
        let (_, g) = ctx.categories(&t, "g").unwrap();
        assert_eq!(
            g,
            vec![
                Some("a".into()),
                Some("b".into()),
                Some("1".into()),
                Some("2.5".into()),
                None
            ]
        );
        let mut k = vec!["b".to_owned(), "10".into(), "2".into(), "a".into()];
        sort_keys(&mut k);
        assert_eq!(k, ["2", "10", "a", "b"]);
    }
}
