//! Import Questionnaire (no GPUI): the answers read from a sheet or a file
//! (a Google Forms or Microsoft Forms export) as a grid of cells, the
//! dialog's state and edits over a [`Plan`], and the sheets
//! `kantor_stats::survey` lays out turned into workbook inputs or sheets
//! JSON. The dialog itself is `survey_ui`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use kantor_stats::Cell;
use kantor_stats::survey::{self, Construct, Imported, Kind, Lang, OutSheet, Plan};
use serde::{Deserialize, Serialize};
use sheets_engine::Workbook;

use kantor_ui::i18n::tk;

use crate::pls::data::col_name;

/// The interface language as the import's.
pub fn ui_lang() -> Lang {
    match kantor_ui::i18n::lang() {
        kantor_ui::i18n::Lang::Id => Lang::Id,
        kantor_ui::i18n::Lang::En => Lang::En,
    }
}

/// The used area of `sheet` from A1 as a grid. Numbers stay numbers;
/// dates and times are read as the text they show.
pub fn read_grid(book: &Workbook, sheet: u32) -> Vec<Vec<Cell>> {
    let (rows, cols) = book.used_size(sheet);
    (0..rows)
        .map(|r| {
            (0..cols)
                .map(|c| match book.number_at(sheet, r, c) {
                    Some((n, false)) => Cell::Num(n),
                    _ => {
                        let t = book.display_value(sheet, r, c);
                        let t = t.trim();
                        if t.is_empty() {
                            Cell::Missing
                        } else {
                            Cell::Text(t.to_owned())
                        }
                    }
                })
                .collect()
        })
        .collect()
}

/// A CSV field as a cell: plain numbers as numbers (not ids with leading
/// zeros such as phone numbers), the rest as text.
fn csv_cell(field: &str) -> Cell {
    let t = field.trim();
    if t.is_empty() {
        return Cell::Missing;
    }
    let leading_zero = t.len() > 1 && t.starts_with('0') && !t.starts_with("0.");
    match t.parse::<f64>() {
        Ok(x) if x.is_finite() && !leading_zero && !t.starts_with('+') => Cell::Num(x),
        _ => Cell::Text(t.to_owned()),
    }
}

/// A questionnaire export read as it is: `.csv`/`.tsv` (encoding, byte
/// order mark and delimiter detected, no conversion of the answers), or
/// the first sheet of a workbook holding the most rows.
pub fn read_file(path: &Path) -> Result<Vec<Vec<Cell>>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let grid = if matches!(ext.as_str(), "csv" | "tsv" | "txt") {
        let bytes =
            std::fs::read(path).with_context(|| format!("can't read {}", path.display()))?;
        let text = sheets_engine::csv::decode(&bytes);
        let delim = if ext == "tsv" {
            b'\t'
        } else {
            sheets_engine::csv::detect_delimiter(&text)
        };
        sheets_engine::csv::parse(&text, delim)
            .into_iter()
            .map(|r| r.iter().map(|f| csv_cell(f)).collect())
            .collect()
    } else {
        let book =
            Workbook::open(path).with_context(|| format!("can't read {}", path.display()))?;
        let sheet = (0..book.sheet_names().len() as u32)
            .max_by_key(|&s| (book.used_size(s).0, std::cmp::Reverse(s)))
            .unwrap_or(0);
        read_grid(&book, sheet)
    };
    check_grid(&grid)?;
    Ok(grid)
}

/// The answers need a header row and at least one response.
pub fn check_grid(grid: &[Vec<Cell>]) -> Result<()> {
    if survey::case_rows(grid, 1).is_empty() {
        bail!("the answers need a header row and at least one response below it");
    }
    Ok(())
}

/// A cell as a workbook input (`None` when empty).
pub fn input_of(cell: &Cell) -> Option<String> {
    super::prep::input_of(cell)
}

/// A sheet's cells as `(row, column, input)`.
pub fn sheet_inputs(rows: &[Vec<Cell>]) -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if let Some(s) = input_of(cell) {
                out.push((r as u32, c as u32, s));
            }
        }
    }
    out
}

/// Column widths in pixels (at 100 %) from widths in characters.
pub fn width_px(chars: f64) -> f64 {
    (chars * 7.0 + 10.0).round()
}

/// `base`, or `base 2`, `base 3`… the first name `free` accepts.
pub fn free_name(base: &str, free: impl Fn(&str) -> bool) -> String {
    let base: String = base.chars().take(28).collect();
    (1..200)
        .map(|n| {
            if n == 1 {
                base.clone()
            } else {
                format!("{base} {n}")
            }
        })
        .find(|n| free(n))
        .unwrap_or(base)
}

/// What the import leaves for the Analyze dialogs, kept with the
/// statistics output: the coded data's sheet, its constructs and value
/// labels.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SurveyInfo {
    pub sheet: String,
    #[serde(default)]
    pub constructs: Vec<Construct>,
    #[serde(default)]
    pub value_labels: BTreeMap<String, BTreeMap<String, String>>,
}

impl SurveyInfo {
    pub fn of(imp: &Imported, sheet: &str) -> Self {
        Self {
            sheet: sheet.to_owned(),
            constructs: imp.constructs.clone(),
            value_labels: imp.value_labels.clone(),
        }
    }

    /// The constructs whose items are all among `names` (ignoring case),
    /// as `(name, items)`.
    pub fn groups_in(&self, names: &[String]) -> Vec<(String, Vec<String>)> {
        let has = |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n));
        self.constructs
            .iter()
            .filter(|c| c.items.len() >= 2 && c.items.iter().all(|i| has(i)))
            .map(|c| (c.name.clone(), c.items.clone()))
            .collect()
    }
}

/// The open dialog's state: the answers, the plan and what is selected.
#[derive(Clone, Debug)]
pub struct SurveyState {
    pub grid: Vec<Vec<Cell>>,
    /// Where the answers are: a sheet of this workbook, or a file.
    pub source: Source,
    pub plan: Plan,
    /// Selected rows (indexes into `plan.columns`).
    pub selected: BTreeSet<usize>,
    /// The row a Shift+click extends from.
    pub anchor: Option<usize>,
    /// Only the questions (Likert items) are listed, or every column.
    pub items_only: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Sheet { index: u32, name: String },
    File { path: std::path::PathBuf },
}

impl Source {
    pub fn label(&self) -> String {
        match self {
            Source::Sheet { name, .. } => name.clone(),
            Source::File { path } => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }
}

impl SurveyState {
    pub fn new(grid: Vec<Vec<Cell>>, source: Source, lang: Lang) -> Self {
        let plan = survey::detect(&grid, lang);
        // Start on the first item that needs a look, else the first item.
        let first = plan
            .columns
            .iter()
            .position(|c| c.kind == Kind::Likert && c.construct.is_none())
            .or_else(|| plan.columns.iter().position(|c| c.kind == Kind::Likert))
            .unwrap_or(0);
        Self {
            grid,
            source,
            plan,
            selected: BTreeSet::from([first]),
            anchor: Some(first),
            items_only: false,
        }
    }

    /// The rows listed.
    pub fn shown(&self) -> Vec<usize> {
        (0..self.plan.columns.len())
            .filter(|&i| !self.items_only || self.plan.columns[i].kind == Kind::Likert)
            .collect()
    }

    /// A click on row `i`: alone, with Ctrl (toggle) or Shift (a range of
    /// the rows shown).
    pub fn click(&mut self, i: usize, ctrl: bool, shift: bool) {
        if shift && let Some(a) = self.anchor {
            let shown = self.shown();
            let (Some(pa), Some(pi)) = (
                shown.iter().position(|&x| x == a),
                shown.iter().position(|&x| x == i),
            ) else {
                return;
            };
            let (lo, hi) = (pa.min(pi), pa.max(pi));
            if !ctrl {
                self.selected.clear();
            }
            self.selected.extend(shown[lo..=hi].iter().copied());
            return;
        }
        if ctrl {
            if !self.selected.remove(&i) {
                self.selected.insert(i);
            }
        } else {
            self.selected = BTreeSet::from([i]);
        }
        self.anchor = Some(i);
    }

    /// Select the next (or previous) row shown.
    pub fn step(&mut self, down: bool) {
        let shown = self.shown();
        let cur = self.anchor.and_then(|a| shown.iter().position(|&x| x == a));
        let next = match (cur, down) {
            (None, _) => 0,
            (Some(p), true) => (p + 1).min(shown.len().saturating_sub(1)),
            (Some(p), false) => p.saturating_sub(1),
        };
        if let Some(&i) = shown.get(next) {
            self.selected = BTreeSet::from([i]);
            self.anchor = Some(i);
        }
    }

    pub fn selection(&self) -> Vec<usize> {
        self.selected.iter().copied().collect()
    }

    /// The selected Likert items.
    pub fn selected_items(&self) -> Vec<usize> {
        self.selected
            .iter()
            .copied()
            .filter(|&i| {
                self.plan
                    .columns
                    .get(i)
                    .is_some_and(|c| c.kind == Kind::Likert)
            })
            .collect()
    }

    pub fn set_kind(&mut self, kind: Kind) {
        let sel = self.selection();
        survey::set_kind(&self.grid, &mut self.plan, &sel, kind);
        survey::refresh(&self.grid, &mut self.plan);
    }

    /// Put the selected items in construct `name` (renumbered).
    pub fn set_construct(&mut self, name: &str) {
        let sel = self.selected_items();
        survey::set_construct(&mut self.plan, &sel, name);
        survey::refresh(&self.grid, &mut self.plan);
    }

    /// Rename the one selected column.
    pub fn rename(&mut self, name: &str) -> Result<(), &'static str> {
        let name = name.trim();
        let [i] = self.selection()[..] else {
            return Err(tk("Select one column to rename it"));
        };
        if name.is_empty() || name.contains(char::is_whitespace) {
            return Err(tk("A variable name has no spaces"));
        }
        if self
            .plan
            .columns
            .iter()
            .enumerate()
            .any(|(k, c)| k != i && c.kind.written() && c.name.eq_ignore_ascii_case(name))
        {
            return Err(tk("Another column has that name"));
        }
        self.plan.columns[i].name = name.to_owned();
        survey::refresh(&self.grid, &mut self.plan);
        Ok(())
    }

    /// Reverse-code the selected items (or not).
    pub fn set_reverse(&mut self, on: bool) {
        for i in self.selected_items() {
            self.plan.columns[i].reverse = on;
        }
        survey::refresh(&self.grid, &mut self.plan);
    }

    /// Put the selected items on `scale`.
    pub fn set_scale(&mut self, scale: survey::ScaleSpec) {
        for i in self.selected_items() {
            self.plan.columns[i].scale = Some(scale.clone());
        }
        survey::refresh(&self.grid, &mut self.plan);
    }

    /// The scales the selected items can be put on: the family's forms
    /// (four to seven points), or numbers 1–4 … 1–10.
    pub fn scale_choices(&self) -> Vec<survey::ScaleSpec> {
        let Some(s) = self
            .selected_items()
            .first()
            .and_then(|&i| self.plan.columns[i].scale.clone())
        else {
            return Vec::new();
        };
        if s.family == survey::Family::Numbers {
            return [4.0, 5.0, 6.0, 7.0, 10.0]
                .into_iter()
                .map(|max| survey::ScaleSpec::numbers(s.min, max))
                .collect();
        }
        let mut out: Vec<survey::ScaleSpec> = Vec::new();
        for form in survey::scales::forms_of(s.family) {
            // One choice per number of points: the form used, else the first.
            let spec = survey::ScaleSpec::words(s.family, form);
            if spec.rungs == s.rungs {
                out.retain(|o| o.points() != spec.points());
                out.push(spec);
            } else if !out.iter().any(|o| o.points() == spec.points()) {
                out.push(spec);
            }
        }
        out.sort_by_key(survey::ScaleSpec::points);
        out
    }
}

/// The import as sheets JSON for the sheets builder (`kantor stats
/// import-survey`): the answers as they were, then the coded data, the
/// codebook and the checks.
pub fn book_json(grid: &[Vec<Cell>], imp: &Imported) -> (serde_json::Value, String) {
    use serde_json::{Value, json};
    let lang = imp.lang;
    let value = |c: &Cell| -> Value {
        match c {
            Cell::Num(x) if x.is_finite() => json!(x),
            Cell::Text(s) if !s.trim().is_empty() => {
                json!(input_of(c).unwrap_or_else(|| s.clone()))
            }
            _ => Value::Null,
        }
    };
    let answers = lang.pick("Answers", "Jawaban").to_owned();
    let mut sheets = vec![json!({
        "name": answers,
        "rows": grid.iter().map(|r| r.iter().map(value).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "formats": [{"range": "1:1", "bold": true}],
        "freeze": "A2",
    })];
    let mut taken = vec![answers];
    let mut data_name = String::new();
    for s in survey::sheets(imp) {
        let name = free_name(&s.name, |n| {
            !taken.iter().any(|t| t.eq_ignore_ascii_case(n))
        });
        taken.push(name.clone());
        if s.role == survey::Role::Data {
            data_name = name.clone();
        }
        sheets.push(out_sheet_json(&s, &name, value));
    }
    (json!({"sheets": sheets, "active": data_name}), data_name)
}

fn out_sheet_json(
    s: &OutSheet,
    name: &str,
    value: impl Fn(&Cell) -> serde_json::Value,
) -> serde_json::Value {
    use serde_json::json;
    let cols = s.rows.iter().map(Vec::len).max().unwrap_or(1).max(1) as u32;
    let mut formats: Vec<serde_json::Value> = s
        .header_rows
        .iter()
        .map(|r| {
            json!({"range": format!("A{}:{}{}", r + 1, col_name(cols - 1), r + 1), "bold": true})
        })
        .collect();
    if s.role == survey::Role::Codebook {
        formats.push(json!({"range": format!("A1:{}{}", col_name(cols - 1), s.rows.len().max(1)), "valign": "top"}));
        formats.push(json!({"range": "B:B", "wrap": true}));
        formats.push(json!({"range": "F:F", "wrap": true}));
    }
    let widths: serde_json::Map<String, serde_json::Value> = s
        .widths
        .iter()
        .enumerate()
        .map(|(c, w)| (col_name(c as u32), json!(w.round())))
        .collect();
    let mut v = json!({
        "name": name,
        "rows": s.rows.iter().map(|r| r.iter().map(&value).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "formats": formats,
        "widths": widths,
    });
    if s.role != survey::Role::Codebook {
        v["freeze"] = json!(if s.role == survey::Role::Data {
            "B2"
        } else {
            "A2"
        });
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> Vec<Vec<Cell>> {
        let mut g = vec![
            [
                "Timestamp",
                "X1.1 Saya suka",
                "X1.2 Saya senang",
                "X1.3 Saya puas",
                "Usia",
            ]
            .iter()
            .map(|s| Cell::Text((*s).into()))
            .collect::<Vec<_>>(),
        ];
        let w = ["STS", "TS", "N", "S", "SS"];
        for i in 0..12usize {
            g.push(vec![
                Cell::Text(format!("2025/03/05 10:{i:02}:00")),
                Cell::Text(w[i % 5].into()),
                Cell::Text(w[(i + 1) % 5].into()),
                Cell::Text(w[i % 5].into()),
                Cell::Num(18.0 + i as f64),
            ]);
        }
        g
    }

    #[std::prelude::v1::test]
    fn selection_and_edits() {
        let src = Source::Sheet {
            index: 0,
            name: "Form Responses 1".into(),
        };
        let mut s = SurveyState::new(grid(), src, Lang::En);
        assert_eq!(s.selection(), vec![1]);
        s.click(3, false, true);
        assert_eq!(s.selection(), vec![1, 2, 3]);
        s.click(2, true, false);
        assert_eq!(s.selection(), vec![1, 3]);
        s.set_construct("KP");
        let names: Vec<&str> = s.plan.columns.iter().map(|c| c.name.as_str()).collect();
        // X1 keeps one item, numbered again.
        assert_eq!(names[1..4], ["KP.1", "X1.1", "KP.2"]);
        s.click(2, false, false);
        assert!(s.rename("bad name").is_err());
        assert!(s.rename("KP.1").is_err());
        s.rename("X1.9").unwrap();
        assert_eq!(s.plan.columns[2].name, "X1.9");
        s.set_reverse(true);
        assert!(s.plan.columns[2].reverse);
        let choices = s.scale_choices();
        assert_eq!(
            choices.iter().map(|c| c.points()).collect::<Vec<_>>(),
            [4, 5, 6, 7]
        );
        s.items_only = true;
        assert_eq!(s.shown(), vec![1, 2, 3]);
        s.step(true);
        assert_eq!(s.selection(), vec![3]);
        s.click(4, false, false);
        s.set_kind(Kind::Skip);
        assert_eq!(s.plan.columns[4].kind, Kind::Skip);
    }

    #[std::prelude::v1::test]
    fn sheets_json_and_names() {
        let g = grid();
        let plan = survey::detect(&g, Lang::Id);
        let imp = survey::import(&g, &plan).unwrap();
        let (book, data) = book_json(&g, &imp);
        assert_eq!(data, "Data");
        let names: Vec<&str> = book["sheets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert_eq!(names[..3], ["Jawaban", "Data", "Buku Kode"]);
        assert_eq!(book["sheets"][1]["rows"][0][2], "X1.1");
        assert_eq!(free_name("Data", |n| n != "Data"), "Data 2");
        assert_eq!(csv_cell("08123"), Cell::Text("08123".into()));
        assert_eq!(csv_cell("4"), Cell::Num(4.0));
        let info = SurveyInfo::of(&imp, "Data");
        let cols: Vec<String> = ["No", "X1.1", "x1.2", "X1.3"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(info.groups_in(&cols)[0].0, "X1");
        assert!(info.groups_in(&cols[..2]).is_empty());
    }
}
