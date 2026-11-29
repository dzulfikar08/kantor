//! Shared by the integration tests: reading CSV files into a Table.

use std::path::Path;

use kantor_stats::{Cell, Table};

/// Split a CSV line, honouring double quotes.
fn split_csv(line: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => {
                quoted = !quoted;
                was_quoted = true;
            }
            ',' if !quoted => {
                out.push((std::mem::take(&mut cur), was_quoted));
                was_quoted = false;
            }
            c => cur.push(c),
        }
    }
    out.push((cur, was_quoted));
    out
}

/// A CSV as the Sheets reader gives it: numbers, text, empty = missing.
pub fn read_csv(path: &Path) -> Table {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let names: Vec<String> = split_csv(lines.next().expect("header"))
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    let rows = lines
        .map(|l| {
            split_csv(l)
                .into_iter()
                .map(|(s, quoted)| {
                    if s.is_empty() || (!quoted && s == "NA") {
                        Cell::Missing
                    } else if let (false, Ok(x)) = (quoted, s.parse::<f64>()) {
                        Cell::Num(x)
                    } else {
                        Cell::Text(s)
                    }
                })
                .collect()
        })
        .collect();
    Table::from_rows(names, rows)
}
