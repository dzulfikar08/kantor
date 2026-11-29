//! Comparing two workbooks (ADR 0009, "5. Compare"): what changed from
//! `old` to `new`, as a [`WorkbookDiff`] the app draws and the CLI prints
//! (it is serde-serializable), and a [`comparison_workbook`]: the newer
//! workbook with changed cells marked and a `Changes` sheet listing them.
//!
//! How it works:
//!
//! - Sheets are matched by name (case-insensitive), then a renamed sheet
//!   by `sheetId` when the two share content (unrelated workbooks number
//!   their sheets alike): added, removed, renamed and moved sheets.
//! - In each matched pair, rows and columns are aligned with a longest
//!   common subsequence over row (column) signatures, a hash of the cells'
//!   contents, so one row inserted near the top doesn't make every row
//!   below it look changed. Rows left over between two matched rows are
//!   paired by how many cell contents they share; the rest are inserted or
//!   deleted. Rows are aligned first and columns over them, and the other
//!   way round; the alignment that leaves more cells equal wins.
//! - Formulas are compared in IronCalc's relative R1C1 form, so a formula
//!   that only moved with an inserted row is unchanged. A reference that
//!   *grew* (`SUM(A1:A10)` → `SUM(A1:A11)` after a row went in inside it)
//!   or an absolute one that moved (`$A$5` → `$A$6`) is a formula change.
//! - Per aligned cell: content added, removed, value changed, formula
//!   changed, formula result changed (same formula, other result), number
//!   format and style (font bold/italic/underline/strikethrough, colour,
//!   size, typeface, fill, borders, alignment, wrap, indent, rotation,
//!   shrink). Styles are compared on cells either side stores; a style
//!   given to a whole row or column of empty cells isn't seen.
//! - Per sheet also: tables (by name), data validation (by range) and
//!   notes (by cell, through the alignment).
//! - Workbook: defined names, matched by name and scope.
//!
//! Big sheets: when the two sheets together store more than
//! [`MAX_ALIGN_CELLS`] cells, or the LCS takes more than its budget (very
//! many inserted/deleted rows), rows and columns are aligned by position
//! and [`SheetDiff::alignment`] says so; cells are still compared one by
//! one. A sheet lists at most [`MAX_CELL_CHANGES`] cells (the rest are
//! counted in [`SheetDiff::omitted_cells`]).
//!
//! Not compared: charts, pictures and shapes, conditional formats, pivot
//! tables, slicers, sparklines, merged cells, row heights and column
//! widths, hidden rows/columns/sheets, frozen panes, tab colours, print
//! settings, sheet protection, macros and scripts.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use anyhow::{Context as _, Result};
use ironcalc_base::cell::CellValue;
use ironcalc_base::expressions::parser::stringify::to_rc_format;
use ironcalc_base::types::Cell;
use serde::{Deserialize, Serialize};

use crate::format::{BorderLine, Borders, CellStyle, Rgb, StyleChange};
use crate::{CellRange, Workbook, cell_name, column_name};

/// Above this many stored cells (both sheets together), rows and columns
/// are aligned by position instead of by LCS.
pub const MAX_ALIGN_CELLS: usize = 2_000_000;
/// Cell changes listed per sheet; the rest are only counted.
pub const MAX_CELL_CHANGES: usize = 50_000;
/// Most edits (inserted plus deleted lines) the LCS looks for before giving
/// up on a sheet.
const MAX_EDITS: usize = 2_000;
/// Steps the LCS may take on one axis.
const LCS_BUDGET: usize = 50_000_000;
/// Gaps of at most this many `old × new` lines are paired by similarity;
/// bigger ones by position.
const MAX_GAP_PAIRS: usize = 4_000;

/// Fill of cells whose content was added (light green).
pub const ADDED_FILL: Rgb = 0xC6EFCE;
/// Fill of cells whose value changed or was removed (light yellow).
pub const CHANGED_FILL: Rgb = 0xFFF2CC;
/// Fill of cells whose formula changed (light orange).
pub const FORMULA_FILL: Rgb = 0xF8CBAD;

/// Everything that changed between two workbooks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkbookDiff {
    /// The newer workbook's sheets in its order (matched and added), then
    /// the removed ones. Sheets without changes are included (with
    /// [`SheetDiff::is_empty`]).
    pub sheets: Vec<SheetDiff>,
    /// Defined names added, removed or changed.
    pub names: Vec<NameChange>,
}

/// How a sheet of one workbook relates to the other's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetStatus {
    /// In both workbooks.
    Matched,
    /// Only in the newer workbook.
    Added,
    /// Only in the older workbook.
    Removed,
}

/// How a sheet's rows and columns were lined up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alignment {
    /// By longest common subsequence: inserted and deleted rows and columns
    /// are found.
    Lcs,
    /// By position, because the sheets are too big.
    PositionalTooBig,
    /// By position, because too many rows or columns moved for the LCS.
    PositionalTooManyEdits,
}

/// The changes of one sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetDiff {
    /// Its name in the newer workbook (in the older one when removed).
    pub name: String,
    /// Its name in the older workbook, when it was renamed.
    pub old_name: Option<String>,
    pub status: SheetStatus,
    /// Index in the older workbook (`None` when added).
    pub old_index: Option<u32>,
    /// Index in the newer workbook (`None` when removed).
    pub new_index: Option<u32>,
    /// It changed place among the sheets both workbooks have.
    pub moved: bool,
    pub alignment: Alignment,
    /// Rows of the newer sheet that weren't in the older one (0-based).
    pub inserted_rows: Vec<u32>,
    /// Rows of the older sheet that are gone (0-based, older numbering).
    pub deleted_rows: Vec<DeletedLine>,
    /// Columns of the newer sheet that weren't in the older one (0-based).
    pub inserted_columns: Vec<u32>,
    /// Columns of the older sheet that are gone (0-based, older numbering).
    pub deleted_columns: Vec<DeletedLine>,
    /// Changed cells of aligned rows and columns, in reading order of the
    /// newer sheet. Cells of inserted or deleted rows and columns aren't
    /// listed.
    pub cells: Vec<CellChange>,
    /// Changed cells left out of [`Self::cells`] (over [`MAX_CELL_CHANGES`]).
    pub omitted_cells: usize,
    /// Tables, data validation and notes added, removed or changed.
    pub objects: Vec<ObjectChange>,
}

/// A deleted row or column, with what it held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedLine {
    /// 0-based, in the older sheet.
    pub index: u32,
    /// Its non-empty cells' inputs joined with ` | ` (shortened).
    pub content: String,
}

/// One changed cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellChange {
    /// Where it is in the newer sheet (0-based).
    pub row: u32,
    pub col: u32,
    /// Where it was in the older sheet (0-based).
    pub old_row: u32,
    pub old_col: u32,
    /// What happened to its content, if anything.
    pub content: Option<ContentChange>,
    /// Number format codes, older and newer, when they differ.
    pub number_format: Option<(String, String)>,
    /// Other formatting that differs.
    pub style: Vec<StyleDiff>,
}

impl CellChange {
    /// `B7`: the cell in the newer sheet.
    pub fn cell(&self) -> String {
        cell_name(self.row, self.col)
    }
}

/// What happened to a cell's content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    /// Empty before.
    Added,
    /// Empty now.
    Removed,
    /// Another typed value.
    Value,
    /// Another formula, or a formula replaced by a value or the reverse.
    Formula,
    /// The same formula with another result.
    Result,
}

/// A cell's content before and after.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentChange {
    pub kind: ContentKind,
    /// As displayed (number formats applied).
    pub old_value: String,
    pub new_value: String,
    /// The formulas (`=SUM(A1:A3)`), for formula cells.
    pub old_formula: Option<String>,
    pub new_formula: Option<String>,
}

/// One formatting property that differs (`bold`: `no` → `yes`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleDiff {
    pub property: String,
    pub old: String,
    pub new: String,
}

/// Added, removed or changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
}

/// A defined name that differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameChange {
    pub name: String,
    /// The sheet of a sheet-level name (its newer name when it has one).
    pub scope: Option<String>,
    pub kind: ChangeKind,
    /// What it refers to, without `=`.
    pub old_formula: Option<String>,
    pub new_formula: Option<String>,
}

/// What kind of sheet object an [`ObjectChange`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    Table,
    Validation,
    Note,
}

/// A table, data validation rule or note that differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectChange {
    pub object: ObjectKind,
    pub kind: ChangeKind,
    /// The table's name, the rule's ranges, the note's cell (newer place).
    pub name: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

impl SheetDiff {
    /// Nothing changed in this sheet (it may still have been matched by id
    /// or name only).
    pub fn is_empty(&self) -> bool {
        self.status == SheetStatus::Matched
            && self.old_name.is_none()
            && !self.moved
            && self.inserted_rows.is_empty()
            && self.deleted_rows.is_empty()
            && self.inserted_columns.is_empty()
            && self.deleted_columns.is_empty()
            && self.cells.is_empty()
            && self.omitted_cells == 0
            && self.objects.is_empty()
    }

    /// Changed cells, listed or not.
    pub fn changed_cells(&self) -> usize {
        self.cells.len() + self.omitted_cells
    }
}

impl WorkbookDiff {
    /// No differences at all.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.sheets.iter().all(SheetDiff::is_empty)
    }

    /// The changes in English, one line per sheet that changed, e.g.
    /// `Sheet1: 3 cells changed, 1 row inserted (row 5)`; `No differences.`
    /// when there are none.
    pub fn summary(&self) -> String {
        let mut lines = Vec::new();
        for s in &self.sheets {
            if s.is_empty() {
                continue;
            }
            let mut parts: Vec<String> = Vec::new();
            match s.status {
                SheetStatus::Added => parts.push("sheet added".into()),
                SheetStatus::Removed => parts.push("sheet removed".into()),
                SheetStatus::Matched => {}
            }
            if let Some(old) = &s.old_name
                && s.status == SheetStatus::Matched
            {
                parts.push(format!("renamed from {old}"));
            }
            if s.moved {
                parts.push(format!(
                    "moved from position {} to {}",
                    s.old_index.unwrap_or(0) + 1,
                    s.new_index.unwrap_or(0) + 1
                ));
            }
            let n = s.changed_cells();
            if n > 0 {
                parts.push(plural(n, "cell changed", "cells changed"));
            }
            let rows = |v: &[u32]| list(v.iter().map(|r| (r + 1).to_string()));
            let cols = |v: &[u32]| list(v.iter().map(|c| column_name(*c)));
            if !s.inserted_rows.is_empty() {
                parts.push(format!(
                    "{} ({} {})",
                    plural(s.inserted_rows.len(), "row inserted", "rows inserted"),
                    if s.inserted_rows.len() == 1 {
                        "row"
                    } else {
                        "rows"
                    },
                    rows(&s.inserted_rows)
                ));
            }
            if !s.deleted_rows.is_empty() {
                let v: Vec<u32> = s.deleted_rows.iter().map(|d| d.index).collect();
                parts.push(format!(
                    "{} (old {} {})",
                    plural(v.len(), "row deleted", "rows deleted"),
                    if v.len() == 1 { "row" } else { "rows" },
                    rows(&v)
                ));
            }
            if !s.inserted_columns.is_empty() {
                parts.push(format!(
                    "{} ({} {})",
                    plural(
                        s.inserted_columns.len(),
                        "column inserted",
                        "columns inserted"
                    ),
                    if s.inserted_columns.len() == 1 {
                        "column"
                    } else {
                        "columns"
                    },
                    cols(&s.inserted_columns)
                ));
            }
            if !s.deleted_columns.is_empty() {
                let v: Vec<u32> = s.deleted_columns.iter().map(|d| d.index).collect();
                parts.push(format!(
                    "{} (old {} {})",
                    plural(v.len(), "column deleted", "columns deleted"),
                    if v.len() == 1 { "column" } else { "columns" },
                    cols(&v)
                ));
            }
            for (kind, one, many) in [
                (ObjectKind::Table, "table", "tables"),
                (
                    ObjectKind::Validation,
                    "validation rule",
                    "validation rules",
                ),
                (ObjectKind::Note, "note", "notes"),
            ] {
                let n = s.objects.iter().filter(|o| o.object == kind).count();
                if n > 0 {
                    parts.push(format!("{} changed", plural(n, one, many)));
                }
            }
            if s.alignment != Alignment::Lcs {
                parts.push("rows and columns compared by position".into());
            }
            lines.push(format!("{}: {}", s.name, parts.join(", ")));
        }
        if !self.names.is_empty() {
            let count = |k: ChangeKind| self.names.iter().filter(|n| n.kind == k).count();
            let mut parts = Vec::new();
            for (k, word) in [
                (ChangeKind::Added, "added"),
                (ChangeKind::Removed, "removed"),
                (ChangeKind::Changed, "changed"),
            ] {
                let n = count(k);
                if n > 0 {
                    parts.push(format!("{n} {word}"));
                }
            }
            lines.push(format!("Defined names: {}", parts.join(", ")));
        }
        if lines.is_empty() {
            "No differences.".into()
        } else {
            lines.join("\n")
        }
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `5, 6, 9` (at most ten, then `…`).
fn list(items: impl Iterator<Item = String>) -> String {
    let all: Vec<String> = items.collect();
    let mut out = all.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
    if all.len() > 10 {
        out.push_str(", …");
    }
    out
}

// ---------------------------------------------------------------------------
// Comparing

/// What changed from `old` to `new`.
pub fn compare(old: &Workbook, new: &Workbook) -> WorkbookDiff {
    let old_names = old.sheet_names();
    let new_names = new.sheet_names();
    let old_ids: Vec<u32> = (0..old_names.len() as u32)
        .map(|i| old.sheet_id(i))
        .collect();
    let new_ids: Vec<u32> = (0..new_names.len() as u32)
        .map(|i| new.sheet_id(i))
        .collect();

    // new index → old index. Sheets with the same name pair first (same
    // `sheetId` first among equal names); then a renamed sheet pairs by
    // `sheetId`, but only when the two share content: two unrelated
    // workbooks both number their first sheet 1.
    let mut pair_of_new: Vec<Option<u32>> = vec![None; new_names.len()];
    let mut used_old = vec![false; old_names.len()];
    let same_name = |o: usize, n: usize| old_names[o].eq_ignore_ascii_case(&new_names[n]);
    for pass in 0..2 {
        for n in 0..new_names.len() {
            if pair_of_new[n].is_some() {
                continue;
            }
            if let Some(o) = (0..old_names.len()).find(|&o| {
                !used_old[o] && same_name(o, n) && (pass == 1 || old_ids[o] == new_ids[n])
            }) {
                used_old[o] = true;
                pair_of_new[n] = Some(o as u32);
            }
        }
    }
    for (n, id) in new_ids.iter().enumerate() {
        if pair_of_new[n].is_some() {
            continue;
        }
        if let Some(o) = (0..old_ids.len()).find(|&o| !used_old[o] && old_ids[o] == *id)
            && shares_content(old, o as u32, new, n as u32)
        {
            used_old[o] = true;
            pair_of_new[n] = Some(o as u32);
        }
    }

    // Moved: matched sheets outside the longest run kept in order.
    let matched: Vec<(u32, u32)> = pair_of_new
        .iter()
        .enumerate()
        .filter_map(|(n, o)| o.map(|o| (o, n as u32)))
        .collect();
    let olds: Vec<u64> = matched.iter().map(|(o, _)| u64::from(*o)).collect();
    let mut sorted = olds.clone();
    sorted.sort_unstable();
    let kept: HashSet<usize> = lcs_dp(&olds, &sorted).into_iter().map(|(i, _)| i).collect();

    let mut sheets = Vec::new();
    for (n, name) in new_names.iter().enumerate() {
        match pair_of_new[n] {
            Some(o) => {
                let k = matched
                    .iter()
                    .position(|&(_, nn)| nn == n as u32)
                    .unwrap_or(0);
                let mut d = compare_sheet(old, o, new, n as u32);
                d.name = name.clone();
                d.old_name =
                    (old_names[o as usize] != *name).then(|| old_names[o as usize].clone());
                d.moved = !kept.contains(&k);
                sheets.push(d);
            }
            None => sheets.push(SheetDiff {
                status: SheetStatus::Added,
                new_index: Some(n as u32),
                ..SheetDiff::empty(name)
            }),
        }
    }
    for (o, name) in old_names.iter().enumerate() {
        if !used_old[o] {
            sheets.push(SheetDiff {
                status: SheetStatus::Removed,
                old_index: Some(o as u32),
                ..SheetDiff::empty(name)
            });
        }
    }

    // Defined names, keyed by name and scope (scopes by newer sheet name).
    let scope_old = |s: Option<u32>| {
        s.map(|o| {
            pair_of_new.iter().position(|p| *p == Some(o)).map_or_else(
                || old_names.get(o as usize).cloned().unwrap_or_default(),
                |n| new_names[n].clone(),
            )
        })
    };
    let scope_new =
        |s: Option<u32>| s.map(|n| new_names.get(n as usize).cloned().unwrap_or_default());
    let key = |name: &str, scope: &Option<String>| {
        (
            name.to_lowercase(),
            scope.as_ref().map(|s| s.to_lowercase()),
        )
    };
    let old_defs: Vec<(String, Option<String>, String)> = old
        .defined_names()
        .into_iter()
        .map(|d| (d.name, scope_old(d.scope), d.formula))
        .collect();
    let new_defs: Vec<(String, Option<String>, String)> = new
        .defined_names()
        .into_iter()
        .map(|d| (d.name, scope_new(d.scope), d.formula))
        .collect();
    let old_by: HashMap<_, _> = old_defs
        .iter()
        .map(|(n, s, f)| (key(n, s), f.clone()))
        .collect();
    let new_keys: HashSet<_> = new_defs.iter().map(|(n, s, _)| key(n, s)).collect();
    let mut names = Vec::new();
    for (n, s, f) in &new_defs {
        match old_by.get(&key(n, s)) {
            None => names.push(NameChange {
                name: n.clone(),
                scope: s.clone(),
                kind: ChangeKind::Added,
                old_formula: None,
                new_formula: Some(f.clone()),
            }),
            Some(of) if of != f => names.push(NameChange {
                name: n.clone(),
                scope: s.clone(),
                kind: ChangeKind::Changed,
                old_formula: Some(of.clone()),
                new_formula: Some(f.clone()),
            }),
            Some(_) => {}
        }
    }
    for (n, s, f) in &old_defs {
        if !new_keys.contains(&key(n, s)) {
            names.push(NameChange {
                name: n.clone(),
                scope: s.clone(),
                kind: ChangeKind::Removed,
                old_formula: Some(f.clone()),
                new_formula: None,
            });
        }
    }

    WorkbookDiff { sheets, names }
}

impl SheetDiff {
    fn empty(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            old_name: None,
            status: SheetStatus::Matched,
            old_index: None,
            new_index: None,
            moved: false,
            alignment: Alignment::Lcs,
            inserted_rows: Vec::new(),
            deleted_rows: Vec::new(),
            inserted_columns: Vec::new(),
            deleted_columns: Vec::new(),
            cells: Vec::new(),
            omitted_cells: 0,
            objects: Vec::new(),
        }
    }
}

/// A cell's content as compared: `None` when empty.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Content {
    Value(u64),
    Formula(u64),
}

impl Content {
    fn hash(self) -> u64 {
        match self {
            Self::Value(h) => h,
            Self::Formula(h) => h ^ 0x9E37_79B9_7F4A_7C15,
        }
    }
}

/// One sheet's cells, read once.
struct Grid {
    /// `(row, col)` → content, for cells with content.
    content: HashMap<(u32, u32), Content>,
    /// Every stored cell (styled empty ones too).
    present: Vec<(u32, u32)>,
    rows: u32,
    cols: u32,
}

fn hash_of(v: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl Grid {
    fn read(wb: &Workbook, sheet: u32) -> Self {
        let model = wb.model.get_model();
        let mut grid = Grid {
            content: HashMap::new(),
            present: Vec::new(),
            rows: 0,
            cols: 0,
        };
        let Ok(ws) = model.workbook.worksheet(sheet) else {
            return grid;
        };
        let strings = &model.workbook.shared_strings;
        let formulas = model.parsed_formulas.get(sheet as usize);
        for (row, col, cell) in ws.sheet_data.cells() {
            if row < 1 || col < 1 {
                continue;
            }
            let (r, c) = (row as u32 - 1, col as u32 - 1);
            grid.present.push((r, c));
            grid.rows = grid.rows.max(r + 1);
            grid.cols = grid.cols.max(c + 1);
            let content = match &*cell {
                Cell::EmptyCell { .. } | Cell::SpillCell { .. } => None,
                Cell::BooleanCell { v, .. } => Some(Content::Value(hash_of(("b", v)))),
                Cell::NumberCell { v, .. } => Some(Content::Value(hash_of(("n", v.to_bits())))),
                Cell::ErrorCell { ei, .. } => {
                    Some(Content::Value(hash_of(("e", format!("{ei:?}")))))
                }
                Cell::SharedString { si, .. } => strings
                    .get(*si as usize)
                    .filter(|s| !s.is_empty())
                    .map(|s| Content::Value(hash_of(("s", s)))),
                Cell::CellFormula { f, .. } | Cell::ArrayFormula { f, .. } => {
                    let text = formulas
                        .and_then(|list| list.get(*f as usize))
                        .map_or_else(|| format!("#{f}"), |(node, _)| to_rc_format(node));
                    Some(Content::Formula(hash_of(("f", text))))
                }
            };
            if let Some(content) = content {
                grid.content.insert((r, c), content);
            }
        }
        grid.present.sort_unstable();
        grid
    }

    /// Per row (`by_row`) or column: the content hashes of its cells,
    /// `(other index, hash)` in order.
    fn lines(&self, by_row: bool) -> Vec<Vec<(u32, u64)>> {
        let n = if by_row { self.rows } else { self.cols };
        let mut lines = vec![Vec::new(); n as usize];
        for (&(r, c), content) in &self.content {
            let (line, other) = if by_row { (r, c) } else { (c, r) };
            lines[line as usize].push((other, content.hash()));
        }
        for l in &mut lines {
            l.sort_unstable();
        }
        lines
    }
}

/// A line pairing: `(old, new)`, `None` on the side it is missing from.
type Pairs = Vec<(Option<u32>, Option<u32>)>;

/// Signatures of `lines`: with `map` (other index → pair number) only the
/// cells in paired lines of the other axis count, by pair; without it the
/// cells' contents in order.
fn signatures(lines: &[Vec<(u32, u64)>], map: Option<&HashMap<u32, u32>>) -> Vec<u64> {
    lines
        .iter()
        .map(|cells| {
            let mut h = DefaultHasher::new();
            for &(other, v) in cells {
                match map {
                    Some(m) => {
                        if let Some(p) = m.get(&other) {
                            (p, v).hash(&mut h);
                        }
                    }
                    None => v.hash(&mut h),
                }
            }
            h.finish()
        })
        .collect()
}

/// Line contents sorted, for similarity.
fn bags(lines: &[Vec<(u32, u64)>]) -> Vec<Vec<u64>> {
    lines
        .iter()
        .map(|l| {
            let mut v: Vec<u64> = l.iter().map(|&(_, h)| h).collect();
            v.sort_unstable();
            v
        })
        .collect()
}

/// Whether two sheets look like the same sheet renamed: both empty, or
/// at least a third of the smaller one's cell contents found in the other.
fn shares_content(old: &Workbook, os: u32, new: &Workbook, ns: u32) -> bool {
    let bag = |wb: &Workbook, sheet: u32| {
        let mut v: Vec<u64> = Grid::read(wb, sheet)
            .content
            .values()
            .map(|c| c.hash())
            .collect();
        v.sort_unstable();
        v
    };
    let (a, b) = (bag(old, os), bag(new, ns));
    let smaller = a.len().min(b.len());
    if smaller == 0 {
        return a.len() == b.len();
    }
    similarity(&a, &b) * 3 >= smaller
}

/// How many contents two lines share (multiset intersection).
fn similarity(a: &[u64], b: &[u64]) -> usize {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    n
}

/// Align old and new lines: equal signatures by LCS, then the lines left
/// between two matches paired by similarity. `None` when the LCS is too
/// costly.
fn align(
    old_sig: &[u64],
    new_sig: &[u64],
    old_bag: &[Vec<u64>],
    new_bag: &[Vec<u64>],
) -> Option<Pairs> {
    let matches = lcs(old_sig, new_sig)?;
    let mut out = Vec::with_capacity(old_sig.len().max(new_sig.len()));
    let (mut i, mut j) = (0usize, 0usize);
    let ends = matches
        .iter()
        .copied()
        .chain(std::iter::once((old_sig.len(), new_sig.len())));
    for (mi, mj) in ends {
        pair_gap(i..mi, j..mj, old_bag, new_bag, &mut out);
        if mi < old_sig.len() && mj < new_sig.len() {
            out.push((Some(mi as u32), Some(mj as u32)));
        }
        i = mi + 1;
        j = mj + 1;
    }
    Some(out)
}

/// Pair the old lines `a` with the new lines `b` (no exact matches among
/// them): as many pairs as possible, chosen by shared contents; the rest
/// deleted / inserted.
fn pair_gap(
    a: std::ops::Range<usize>,
    b: std::ops::Range<usize>,
    old_bag: &[Vec<u64>],
    new_bag: &[Vec<u64>],
    out: &mut Pairs,
) {
    let (k, m) = (a.len(), b.len());
    if k == 0 || m == 0 || k * m > MAX_GAP_PAIRS {
        let n = k.max(m);
        for t in 0..n {
            let o = (t < k).then(|| (a.start + t) as u32);
            let nn = (t < m).then(|| (b.start + t) as u32);
            out.push((o, nn));
        }
        return;
    }
    // dp[x][y]: best score pairing a[..x] with b[..y]; a pair scores
    // 1 + 2 × shared contents, so the most pairs win, then the likest.
    let w = m + 1;
    let mut dp = vec![0usize; (k + 1) * w];
    for x in 1..=k {
        for y in 1..=m {
            let pair = dp[(x - 1) * w + y - 1]
                + 1
                + 2 * similarity(&old_bag[a.start + x - 1], &new_bag[b.start + y - 1]);
            dp[x * w + y] = pair.max(dp[(x - 1) * w + y]).max(dp[x * w + y - 1]);
        }
    }
    let mut rev = Vec::new();
    let (mut x, mut y) = (k, m);
    while x > 0 || y > 0 {
        if x > 0 && y > 0 {
            let pair = dp[(x - 1) * w + y - 1]
                + 1
                + 2 * similarity(&old_bag[a.start + x - 1], &new_bag[b.start + y - 1]);
            if dp[x * w + y] == pair {
                rev.push((
                    Some((a.start + x - 1) as u32),
                    Some((b.start + y - 1) as u32),
                ));
                x -= 1;
                y -= 1;
                continue;
            }
        }
        if x > 0 && (y == 0 || dp[x * w + y] == dp[(x - 1) * w + y]) {
            rev.push((Some((a.start + x - 1) as u32), None));
            x -= 1;
        } else {
            rev.push((None, Some((b.start + y - 1) as u32)));
            y -= 1;
        }
    }
    out.extend(rev.into_iter().rev());
}

/// Matched index pairs of a longest common subsequence of `a` and `b`
/// (common start and end trimmed, then Myers' O(ND) search). `None` when
/// more than [`MAX_EDITS`] edits or [`LCS_BUDGET`] steps are needed.
fn lcs(a: &[u64], b: &[u64]) -> Option<Vec<(usize, usize)>> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let mut out: Vec<(usize, usize)> = (0..pre).map(|i| (i, i)).collect();
    if !ma.is_empty() && !mb.is_empty() {
        out.extend(myers(ma, mb)?.into_iter().map(|(i, j)| (i + pre, j + pre)));
    }
    out.extend((0..suf).map(|t| (a.len() - suf + t, b.len() - suf + t)));
    Some(out)
}

fn myers(a: &[u64], b: &[u64]) -> Option<Vec<(usize, usize)>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max_d = (MAX_EDITS as isize).min(n + m);
    let off = max_d + 2;
    let mut v = vec![0isize; (2 * off + 1) as usize];
    // trace[d]: v[k] for k in -(d+1)..=(d+1) at the start of step d.
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut work = 0usize;
    for d in 0..=max_d {
        trace.push(v[(off - d - 1) as usize..=(off + d + 1) as usize].to_vec());
        let mut k = -d;
        while k <= d {
            let i = (off + k) as usize;
            let mut x = if k == -d || (k != d && v[i - 1] < v[i + 1]) {
                v[i + 1]
            } else {
                v[i - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
                work += 1;
            }
            work += 1;
            if work > LCS_BUDGET {
                return None;
            }
            v[i] = x;
            if x >= n && y >= m {
                return Some(backtrack(&trace, n, m));
            }
            k += 2;
        }
    }
    None
}

fn backtrack(trace: &[Vec<isize>], n: isize, m: isize) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..trace.len() as isize).rev() {
        let v = &trace[d as usize];
        let get = |k: isize| v[(k + d + 1) as usize];
        let k = x - y;
        let prev_k = if k == -d || (k != d && get(k - 1) < get(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = get(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            pairs.push(((x - 1) as usize, (y - 1) as usize));
            x -= 1;
            y -= 1;
        }
        if d > 0 {
            x = prev_x;
            y = prev_y;
        }
    }
    pairs.reverse();
    pairs
}

/// LCS by dynamic programming, for short sequences (sheet order).
fn lcs_dp(a: &[u64], b: &[u64]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let w = m + 1;
    let mut dp = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * w + j] = if a[i] == b[j] {
                dp[(i + 1) * w + j + 1] + 1
            } else {
                dp[(i + 1) * w + j].max(dp[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        if a[i] == b[j] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Pair number by old index and by new index, for both-sided pairs.
fn pair_maps(pairs: &Pairs) -> (HashMap<u32, u32>, HashMap<u32, u32>) {
    let mut by_old = HashMap::new();
    let mut by_new = HashMap::new();
    for (p, &(o, n)) in pairs.iter().enumerate() {
        if let (Some(o), Some(n)) = (o, n) {
            by_old.insert(o, p as u32);
            by_new.insert(n, p as u32);
        }
    }
    (by_old, by_new)
}

/// Lines in their own order with no other-axis information, for a first pass.
struct Axis {
    old_lines: Vec<Vec<(u32, u64)>>,
    new_lines: Vec<Vec<(u32, u64)>>,
    old_bag: Vec<Vec<u64>>,
    new_bag: Vec<Vec<u64>>,
}

impl Axis {
    fn new(old: &Grid, new: &Grid, by_row: bool) -> Self {
        let old_lines = old.lines(by_row);
        let new_lines = new.lines(by_row);
        let old_bag = bags(&old_lines);
        let new_bag = bags(&new_lines);
        Self {
            old_lines,
            new_lines,
            old_bag,
            new_bag,
        }
    }

    /// Align this axis given the other's pairing (`None`: first pass).
    fn align(&self, other: Option<&Pairs>) -> Option<Pairs> {
        let (old_sig, new_sig) = match other {
            Some(pairs) => {
                let (by_old, by_new) = pair_maps(pairs);
                (
                    signatures(&self.old_lines, Some(&by_old)),
                    signatures(&self.new_lines, Some(&by_new)),
                )
            }
            None => (
                signatures(&self.old_lines, None),
                signatures(&self.new_lines, None),
            ),
        };
        align(&old_sig, &new_sig, &self.old_bag, &self.new_bag)
    }
}

/// `old → new` index maps of a pairing, sized `old_n` / `new_n`.
fn index_maps(pairs: &Pairs, old_n: u32, new_n: u32) -> (Vec<Option<u32>>, Vec<Option<u32>>) {
    let mut fwd = vec![None; old_n as usize];
    let mut back = vec![None; new_n as usize];
    for &(o, n) in pairs {
        if let (Some(o), Some(n)) = (o, n) {
            if let Some(slot) = fwd.get_mut(o as usize) {
                *slot = Some(n);
            }
            if let Some(slot) = back.get_mut(n as usize) {
                *slot = Some(o);
            }
        }
    }
    (fwd, back)
}

/// How many old cells' contents are equal at their new place.
fn equal_cells(old: &Grid, new: &Grid, rows: &Pairs, cols: &Pairs) -> usize {
    let (rf, _) = index_maps(rows, old.rows, new.rows);
    let (cf, _) = index_maps(cols, old.cols, new.cols);
    old.content
        .iter()
        .filter(|&(&(r, c), v)| {
            match (
                rf.get(r as usize).copied().flatten(),
                cf.get(c as usize).copied().flatten(),
            ) {
                (Some(nr), Some(nc)) => new.content.get(&(nr, nc)) == Some(v),
                _ => false,
            }
        })
        .count()
}

/// Identity pairing of `0..max(a, b)`.
fn positional(a: u32, b: u32) -> Pairs {
    (0..a.max(b))
        .map(|i| ((i < a).then_some(i), (i < b).then_some(i)))
        .collect()
}

/// Row and column pairings of two sheets.
fn align_sheet(old: &Grid, new: &Grid) -> (Pairs, Pairs, Alignment) {
    if old.present.len() + new.present.len() > MAX_ALIGN_CELLS {
        return (
            positional(old.rows, new.rows),
            positional(old.cols, new.cols),
            Alignment::PositionalTooBig,
        );
    }
    let rows = Axis::new(old, new, true);
    let cols = Axis::new(old, new, false);
    let rows_first = || -> Option<(Pairs, Pairs)> {
        let r1 = rows.align(None)?;
        let c = cols.align(Some(&r1))?;
        let r = rows.align(Some(&c))?;
        Some((r, c))
    };
    let cols_first = || -> Option<(Pairs, Pairs)> {
        let c1 = cols.align(None)?;
        let r = rows.align(Some(&c1))?;
        let c = cols.align(Some(&r))?;
        Some((r, c))
    };
    let a = rows_first();
    // Skip the second order when the first already leaves every cell equal.
    let all_equal = a.as_ref().is_some_and(|(r, c)| {
        equal_cells(old, new, r, c) == old.content.len().max(new.content.len())
    });
    let best = if all_equal {
        a
    } else {
        match (a, cols_first()) {
            (Some(a), Some(b)) => {
                if equal_cells(old, new, &b.0, &b.1) > equal_cells(old, new, &a.0, &a.1) {
                    Some(b)
                } else {
                    Some(a)
                }
            }
            (a, b) => a.or(b),
        }
    };
    match best {
        Some((r, c)) => (r, c, Alignment::Lcs),
        None => (
            positional(old.rows, new.rows),
            positional(old.cols, new.cols),
            Alignment::PositionalTooManyEdits,
        ),
    }
}

fn compare_sheet(old: &Workbook, os: u32, new: &Workbook, ns: u32) -> SheetDiff {
    let mut og = Grid::read(old, os);
    let mut ng = Grid::read(new, ns);
    // Both sheets get as many rows and columns as the bigger one: data
    // typed past the other's end is added cells, not inserted rows. The
    // padding lines left unpaired are dropped.
    let (own_rows, own_cols) = ((og.rows, ng.rows), (og.cols, ng.cols));
    og.rows = og.rows.max(ng.rows);
    ng.rows = og.rows;
    og.cols = og.cols.max(ng.cols);
    ng.cols = og.cols;
    let (mut rows, mut cols, alignment) = align_sheet(&og, &ng);
    let padding = |(o, n): (Option<u32>, Option<u32>), (old_n, new_n): (u32, u32)| match (o, n) {
        (Some(o), None) => o >= old_n,
        (None, Some(n)) => n >= new_n,
        _ => false,
    };
    rows.retain(|&p| !padding(p, own_rows));
    cols.retain(|&p| !padding(p, own_cols));
    let (rf, rb) = index_maps(&rows, og.rows, ng.rows);
    let (cf, cb) = index_maps(&cols, og.cols, ng.cols);
    let positional = alignment != Alignment::Lcs;

    let mut d = SheetDiff {
        old_index: Some(os),
        new_index: Some(ns),
        alignment,
        ..SheetDiff::empty("")
    };
    if !positional {
        // The old cells of deleted rows and columns, in one walk.
        let gone_rows: HashSet<u32> = rows
            .iter()
            .filter_map(|p| match p {
                (Some(o), None) => Some(*o),
                _ => None,
            })
            .collect();
        let gone_cols: HashSet<u32> = cols
            .iter()
            .filter_map(|p| match p {
                (Some(o), None) => Some(*o),
                _ => None,
            })
            .collect();
        let mut row_cells: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        let mut col_cells: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for &(r, c) in og.content.keys() {
            if gone_rows.contains(&r) {
                row_cells.entry(r).or_default().push((r, c));
            }
            if gone_cols.contains(&c) {
                col_cells.entry(c).or_default().push((r, c));
            }
        }
        let line_text = |by_row: bool, i: u32| {
            let lists = if by_row { &row_cells } else { &col_cells };
            let mut cells = lists.get(&i).cloned().unwrap_or_default();
            cells.sort_unstable();
            shorten(
                &cells
                    .iter()
                    .take(50)
                    .map(|&(r, c)| old.input(os, r, c))
                    .collect::<Vec<_>>()
                    .join(" | "),
                200,
            )
        };
        for &(o, n) in &rows {
            match (o, n) {
                (None, Some(n)) => d.inserted_rows.push(n),
                (Some(o), None) => d.deleted_rows.push(DeletedLine {
                    index: o,
                    content: line_text(true, o),
                }),
                _ => {}
            }
        }
        for &(o, n) in &cols {
            match (o, n) {
                (None, Some(n)) => d.inserted_columns.push(n),
                (Some(o), None) => d.deleted_columns.push(DeletedLine {
                    index: o,
                    content: line_text(false, o),
                }),
                _ => {}
            }
        }
        d.inserted_rows.sort_unstable();
        d.inserted_columns.sort_unstable();
    }

    // Cells either side stores, at aligned places.
    let map = |v: &[Option<u32>], i: u32| -> Option<u32> {
        if positional {
            Some(i)
        } else {
            v.get(i as usize).copied().flatten()
        }
    };
    let mut places: Vec<((u32, u32), (u32, u32))> = Vec::new();
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    for &(r, c) in &ng.present {
        if let (Some(or), Some(oc)) = (map(&rb, r), map(&cb, c))
            && seen.insert((r, c))
        {
            places.push(((r, c), (or, oc)));
        }
    }
    for &(r, c) in &og.present {
        if let (Some(nr), Some(nc)) = (map(&rf, r), map(&cf, c))
            && seen.insert((nr, nc))
        {
            places.push(((nr, nc), (r, c)));
        }
    }
    places.sort_unstable();

    let om = old.model.get_model();
    let nm = new.model.get_model();
    for ((r, c), (or, oc)) in places {
        let oc_content = og.content.get(&(or, oc)).copied();
        let nc_content = ng.content.get(&(r, c)).copied();
        let content = match (oc_content, nc_content) {
            (None, None) => None,
            (None, Some(_)) => Some(ContentKind::Added),
            (Some(_), None) => Some(ContentKind::Removed),
            (Some(Content::Formula(a)), Some(Content::Formula(b))) => {
                if a != b {
                    Some(ContentKind::Formula)
                } else {
                    let ov = om.get_cell_value_by_index(os, or as i32 + 1, oc as i32 + 1);
                    let nv = nm.get_cell_value_by_index(ns, r as i32 + 1, c as i32 + 1);
                    (value_key(ov.ok()) != value_key(nv.ok())).then_some(ContentKind::Result)
                }
            }
            (Some(Content::Formula(_)), Some(Content::Value(_)))
            | (Some(Content::Value(_)), Some(Content::Formula(_))) => Some(ContentKind::Formula),
            (Some(Content::Value(a)), Some(Content::Value(b))) => {
                (a != b).then_some(ContentKind::Value)
            }
        };
        let os_style = old.cell_style(os, or, oc);
        let ns_style = new.cell_style(ns, r, c);
        let number_format = (os_style.num_fmt != ns_style.num_fmt)
            .then(|| (os_style.num_fmt.clone(), ns_style.num_fmt.clone()));
        let style = style_diffs(&os_style, &ns_style);
        if content.is_none() && number_format.is_none() && style.is_empty() {
            continue;
        }
        if d.cells.len() >= MAX_CELL_CHANGES {
            d.omitted_cells += 1;
            continue;
        }
        let content = content.map(|kind| {
            let formula = |wb: &Workbook, s: u32, r: u32, c: u32| {
                let input = wb.input(s, r, c);
                input.starts_with('=').then_some(input)
            };
            ContentChange {
                kind,
                old_value: old.display_value(os, or, oc),
                new_value: new.display_value(ns, r, c),
                old_formula: formula(old, os, or, oc),
                new_formula: formula(new, ns, r, c),
            }
        });
        d.cells.push(CellChange {
            row: r,
            col: c,
            old_row: or,
            old_col: oc,
            content,
            number_format,
            style,
        });
    }

    d.objects = compare_objects(old, os, new, ns, &|r, c| Some((map(&rf, r)?, map(&cf, c)?)));
    d
}

fn value_key(v: Option<CellValue>) -> String {
    match v {
        None | Some(CellValue::None) => String::new(),
        Some(CellValue::String(s)) => format!("s{s}"),
        Some(CellValue::Number(n)) => format!("n{}", n.to_bits()),
        Some(CellValue::Boolean(b)) => format!("b{b}"),
    }
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push('…');
        out
    }
}

fn color_text(c: Option<Rgb>, none: &str) -> String {
    c.map_or_else(|| none.to_owned(), |c| format!("#{:06X}", c & 0xFF_FFFF))
}

fn border_text(b: &Borders) -> String {
    let edge = |name: &str, l: &Option<BorderLine>| {
        l.map(|l| {
            format!(
                "{name} {} {}",
                l.style.xml(),
                color_text(l.color, "automatic")
            )
        })
    };
    let parts: Vec<String> = [
        edge("left", &b.left),
        edge("right", &b.right),
        edge("top", &b.top),
        edge("bottom", &b.bottom),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        "none".into()
    } else {
        parts.join(", ")
    }
}

fn style_diffs(a: &CellStyle, b: &CellStyle) -> Vec<StyleDiff> {
    let mut out = Vec::new();
    let mut push = |property: &str, old: String, new: String| {
        if old != new {
            out.push(StyleDiff {
                property: property.to_owned(),
                old,
                new,
            });
        }
    };
    let yes = |v: bool| (if v { "yes" } else { "no" }).to_owned();
    push("bold", yes(a.bold), yes(b.bold));
    push("italic", yes(a.italic), yes(b.italic));
    push("underline", yes(a.underline), yes(b.underline));
    push("strikethrough", yes(a.strikethrough), yes(b.strikethrough));
    push(
        "font colour",
        color_text(a.font_color, "automatic"),
        color_text(b.font_color, "automatic"),
    );
    push(
        "font size",
        a.font_size.to_string(),
        b.font_size.to_string(),
    );
    let font = |s: &CellStyle| s.font_name.as_deref().unwrap_or("default").to_owned();
    push("font", font(a), font(b));
    push(
        "fill",
        color_text(a.fill, "none"),
        color_text(b.fill, "none"),
    );
    push("borders", border_text(&a.borders), border_text(&b.borders));
    push(
        "horizontal alignment",
        format!("{:?}", a.align).to_lowercase(),
        format!("{:?}", b.align).to_lowercase(),
    );
    push(
        "vertical alignment",
        format!("{:?}", a.valign).to_lowercase(),
        format!("{:?}", b.valign).to_lowercase(),
    );
    push("wrap text", yes(a.wrap), yes(b.wrap));
    push("indent", a.indent.to_string(), b.indent.to_string());
    push("rotation", a.rotation.to_string(), b.rotation.to_string());
    push("shrink to fit", yes(a.shrink), yes(b.shrink));
    out
}

/// Tables (by name), validation rules (by ranges) and notes (by cell,
/// through `place`: old `(row, col)` → new).
fn compare_objects(
    old: &Workbook,
    os: u32,
    new: &Workbook,
    ns: u32,
    place: &dyn Fn(u32, u32) -> Option<(u32, u32)>,
) -> Vec<ObjectChange> {
    let mut out = Vec::new();
    let diff = |object: ObjectKind,
                olds: Vec<(String, String)>,
                news: Vec<(String, String)>,
                out: &mut Vec<ObjectChange>| {
        let old_by: HashMap<String, (String, String)> = olds
            .into_iter()
            .map(|(k, v)| (k.to_lowercase(), (k, v)))
            .collect();
        let mut new_keys = HashSet::new();
        for (k, v) in news {
            new_keys.insert(k.to_lowercase());
            match old_by.get(&k.to_lowercase()) {
                None => out.push(ObjectChange {
                    object,
                    kind: ChangeKind::Added,
                    name: k,
                    old: None,
                    new: Some(v),
                }),
                Some((_, ov)) if *ov != v => out.push(ObjectChange {
                    object,
                    kind: ChangeKind::Changed,
                    name: k,
                    old: Some(ov.clone()),
                    new: Some(v),
                }),
                Some(_) => {}
            }
        }
        let mut removed: Vec<_> = old_by
            .into_iter()
            .filter(|(key, _)| !new_keys.contains(key))
            .map(|(_, (k, v))| (k, v))
            .collect();
        removed.sort();
        for (k, v) in removed {
            out.push(ObjectChange {
                object,
                kind: ChangeKind::Removed,
                name: k,
                old: Some(v),
                new: None,
            });
        }
    };

    let tables = |wb: &Workbook, s: u32| -> Vec<(String, String)> {
        wb.tables(s)
            .into_iter()
            .map(|t| {
                let desc = format!(
                    "{} ({}){}",
                    t.area.name(),
                    t.columns.join(", "),
                    t.style.map(|s| format!(", style {s}")).unwrap_or_default()
                );
                (t.name, desc)
            })
            .collect()
    };
    diff(
        ObjectKind::Table,
        tables(old, os),
        tables(new, ns),
        &mut out,
    );

    let rules = |wb: &Workbook, s: u32| -> Vec<(String, String)> {
        wb.sheet_validations(s)
            .into_iter()
            .map(|v| {
                let ranges: Vec<String> = v.ranges.iter().map(CellRange::name).collect();
                let mut desc = format!("{:?} {:?}", v.kind, v.operator).to_lowercase();
                if let Some(f) = &v.formula1 {
                    desc.push_str(&format!(" {f}"));
                }
                if let Some(f) = &v.formula2 {
                    desc.push_str(&format!(" and {f}"));
                }
                (ranges.join(" "), desc)
            })
            .collect()
    };
    diff(
        ObjectKind::Validation,
        rules(old, os),
        rules(new, ns),
        &mut out,
    );

    // Where the notes are now (moved with edited rows, Kantor's edits in).
    let old_notes: Vec<(String, String)> = old
        .notes_now(os)
        .values()
        .map(|n| {
            let at = place(n.row, n.col).unwrap_or((n.row, n.col));
            (cell_name(at.0, at.1), n.text.clone())
        })
        .collect();
    let new_notes: Vec<(String, String)> = new
        .notes_now(ns)
        .values()
        .map(|n| (cell_name(n.row, n.col), n.text.clone()))
        .collect();
    diff(ObjectKind::Note, old_notes, new_notes, &mut out);
    out
}

// ---------------------------------------------------------------------------
// The comparison workbook

/// The name of the list sheet: `Changes`, or `Changes 2`… when taken.
fn changes_sheet_name(wb: &Workbook) -> String {
    let mut name = "Changes".to_owned();
    let mut n = 2;
    while wb.sheet_name_taken(&name, None).is_err() {
        name = format!("Changes {n}");
        n += 1;
    }
    name
}

/// Most fill operations (runs of cells) and notes per sheet.
const MAX_FILL_RUNS: usize = 20_000;
const MAX_NOTES: usize = 1_000;

/// A copy of `new` (the workbook `diff` was made against) with changed
/// cells filled ([`ADDED_FILL`] added content and inserted rows/columns,
/// [`CHANGED_FILL`] changed or removed values, [`FORMULA_FILL`] changed
/// formulas; cells whose only change is formatting keep their look and get
/// a note), a note with the old content on changed cells (unless they have
/// a note), and a first sheet `Changes` listing every change: sheet,
/// cell/range, change, old value, new value. Deleted rows, columns and
/// sheets are only listed there. The copy has no file (Save As) and
/// saves as an `.xlsx` through the normal save path.
pub fn comparison_workbook(new: &Workbook, diff: &WorkbookDiff) -> Result<Workbook> {
    let bytes = new.xlsx_snapshot().render()?.bytes;
    let mut tmp = tempfile::Builder::new()
        .prefix("kantor-compare-")
        .suffix(".xlsx")
        .tempfile()
        .context("making a temporary copy")?;
    std::io::Write::write_all(&mut tmp, &bytes)
        .and_then(|()| std::io::Write::flush(&mut tmp))
        .context("making a temporary copy")?;
    let mut wb = Workbook::open_recovered(tmp.path(), None, None)?;
    drop(tmp);

    for s in &diff.sheets {
        let Some(sheet) = s.new_index else { continue };
        if s.status != SheetStatus::Matched {
            continue;
        }
        mark_sheet(&mut wb, sheet, s);
    }

    // The list.
    let mut rows: Vec<[String; 5]> = vec![[
        "Sheet".into(),
        "Cell".into(),
        "Change".into(),
        "Old value".into(),
        "New value".into(),
    ]];
    for s in &diff.sheets {
        list_sheet_changes(s, &mut rows);
    }
    for n in &diff.names {
        rows.push([
            n.scope.clone().unwrap_or_else(|| "(workbook)".into()),
            n.name.clone(),
            match n.kind {
                ChangeKind::Added => "Name added",
                ChangeKind::Removed => "Name removed",
                ChangeKind::Changed => "Name changed",
            }
            .into(),
            n.old_formula.clone().unwrap_or_default(),
            n.new_formula.clone().unwrap_or_default(),
        ]);
    }
    if rows.len() == 1 {
        rows.push([
            String::new(),
            String::new(),
            "No differences".into(),
            String::new(),
            String::new(),
        ]);
    }

    let name = changes_sheet_name(&wb);
    let sheet = wb.insert_sheet(0)?;
    wb.rename_sheet(sheet, &name)?;
    let cells: Vec<(u32, u32, String)> = rows
        .iter()
        .enumerate()
        .flat_map(|(r, row)| {
            row.iter()
                .enumerate()
                .filter(|(_, t)| !t.is_empty())
                .map(move |(c, t)| {
                    // As text, whatever it looks like (`=A1`, `12`, `TRUE`).
                    (r as u32, c as u32, format!("'{t}"))
                })
        })
        .collect();
    wb.set_inputs(sheet, &cells)?;
    wb.set_range_style(
        sheet,
        CellRange::from_corners((0, 0), (0, 4)),
        StyleChange::Bold(true),
    )?;
    for (col, width) in [(0, 120.0), (1, 90.0), (2, 140.0), (3, 240.0), (4, 240.0)] {
        wb.set_column_width(sheet, col, col, width)?;
    }
    wb.set_frozen(sheet, 1, 0)?;
    wb.set_active_sheet(sheet)?;
    Ok(wb)
}

/// The rows of the `Changes` list for one sheet.
fn list_sheet_changes(s: &SheetDiff, rows: &mut Vec<[String; 5]>) {
    let row = |cell: String, change: &str, old: String, new: String| {
        [s.name.clone(), cell, change.to_owned(), old, new]
    };
    match s.status {
        SheetStatus::Added => {
            rows.push(row(
                String::new(),
                "Sheet added",
                String::new(),
                String::new(),
            ));
            return;
        }
        SheetStatus::Removed => {
            rows.push(row(
                String::new(),
                "Sheet removed",
                String::new(),
                String::new(),
            ));
            return;
        }
        SheetStatus::Matched => {}
    }
    if let Some(old) = &s.old_name {
        rows.push(row(
            String::new(),
            "Sheet renamed",
            old.clone(),
            s.name.clone(),
        ));
    }
    if s.moved {
        rows.push(row(
            String::new(),
            "Sheet moved",
            format!("position {}", s.old_index.unwrap_or(0) + 1),
            format!("position {}", s.new_index.unwrap_or(0) + 1),
        ));
    }
    if s.alignment != Alignment::Lcs {
        rows.push(row(
            String::new(),
            "Compared by position",
            String::new(),
            "Rows and columns were compared by position (sheet too big to look for inserted rows)"
                .into(),
        ));
    }
    for &r in &s.inserted_rows {
        rows.push(row(
            format!("{0}:{0}", r + 1),
            "Row inserted",
            String::new(),
            String::new(),
        ));
    }
    for d in &s.deleted_rows {
        rows.push(row(
            format!("{0}:{0} (old)", d.index + 1),
            "Row deleted",
            d.content.clone(),
            String::new(),
        ));
    }
    for &c in &s.inserted_columns {
        rows.push(row(
            format!("{0}:{0}", column_name(c)),
            "Column inserted",
            String::new(),
            String::new(),
        ));
    }
    for d in &s.deleted_columns {
        rows.push(row(
            format!("{0}:{0} (old)", column_name(d.index)),
            "Column deleted",
            d.content.clone(),
            String::new(),
        ));
    }
    for c in &s.cells {
        let at = c.cell();
        if let Some(ch) = &c.content {
            let label = match ch.kind {
                ContentKind::Added => "Added",
                ContentKind::Removed => "Removed",
                ContentKind::Value => "Value changed",
                ContentKind::Formula => "Formula changed",
                ContentKind::Result => "Result changed",
            };
            let show = |f: &Option<String>, v: &str| match f {
                Some(f) if ch.kind == ContentKind::Formula => f.clone(),
                _ => v.to_owned(),
            };
            rows.push(row(
                at.clone(),
                label,
                show(&ch.old_formula, &ch.old_value),
                show(&ch.new_formula, &ch.new_value),
            ));
        }
        if let Some((o, n)) = &c.number_format {
            rows.push(row(
                at.clone(),
                "Number format changed",
                o.clone(),
                n.clone(),
            ));
        }
        if !c.style.is_empty() {
            let side = |old: bool| {
                c.style
                    .iter()
                    .map(|d| format!("{}: {}", d.property, if old { &d.old } else { &d.new }))
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            rows.push(row(at, "Format changed", side(true), side(false)));
        }
    }
    if s.omitted_cells > 0 {
        rows.push(row(
            String::new(),
            "More cells changed",
            String::new(),
            format!("{} more changed cells not listed", s.omitted_cells),
        ));
    }
    for o in &s.objects {
        let what = match o.object {
            ObjectKind::Table => "Table",
            ObjectKind::Validation => "Data validation",
            ObjectKind::Note => "Note",
        };
        let kind = match o.kind {
            ChangeKind::Added => "added",
            ChangeKind::Removed => "removed",
            ChangeKind::Changed => "changed",
        };
        rows.push(row(
            o.name.clone(),
            &format!("{what} {kind}"),
            o.old.clone().unwrap_or_default(),
            o.new.clone().unwrap_or_default(),
        ));
    }
}

/// Fill `range` with `rgb`; a range too big to format stays as it is.
fn fill(wb: &mut Workbook, sheet: u32, range: CellRange, rgb: Rgb) {
    if let Err(e) = wb.set_range_style(sheet, range, StyleChange::Fill(Some(rgb))) {
        log::warn!("comparison: not marking {}: {e}", range.name());
    }
}

/// Fill and annotate one sheet's changes in the copy.
fn mark_sheet(wb: &mut Workbook, sheet: u32, s: &SheetDiff) {
    let (used_rows, used_cols) = wb.used_size(sheet);
    let (used_rows, used_cols) = (used_rows.max(1), used_cols.max(1));
    let mut runs = 0usize;
    for &r in &s.inserted_rows {
        if runs >= MAX_FILL_RUNS {
            break;
        }
        let range = CellRange::from_corners((r, 0), (r, used_cols - 1));
        fill(wb, sheet, range, ADDED_FILL);
        runs += 1;
    }
    for &c in &s.inserted_columns {
        if runs >= MAX_FILL_RUNS {
            break;
        }
        let range = CellRange::from_corners((0, c), (used_rows - 1, c));
        fill(wb, sheet, range, ADDED_FILL);
        runs += 1;
    }

    // Cells by colour, merged into runs along each row.
    let colour = |c: &CellChange| {
        c.content.as_ref().and_then(|ch| match ch.kind {
            ContentKind::Added => Some(ADDED_FILL),
            ContentKind::Removed | ContentKind::Value => Some(CHANGED_FILL),
            ContentKind::Formula => Some(FORMULA_FILL),
            ContentKind::Result => None,
        })
    };
    let mut cells: Vec<(u32, u32, Rgb)> = s
        .cells
        .iter()
        .filter_map(|c| colour(c).map(|f| (c.row, c.col, f)))
        .collect();
    cells.sort_unstable();
    let mut i = 0;
    while i < cells.len() && runs < MAX_FILL_RUNS {
        let (r, c0, f) = cells[i];
        let mut c1 = c0;
        let mut j = i + 1;
        while j < cells.len() && cells[j].0 == r && cells[j].1 == c1 + 1 && cells[j].2 == f {
            c1 += 1;
            j += 1;
        }
        let range = CellRange::from_corners((r, c0), (r, c1));
        fill(wb, sheet, range, f);
        runs += 1;
        i = j;
    }

    // Notes with what was there.
    let mut notes = 0usize;
    for c in &s.cells {
        if notes >= MAX_NOTES {
            break;
        }
        let mut lines = Vec::new();
        if let Some(ch) = &c.content {
            match ch.kind {
                ContentKind::Added => {}
                ContentKind::Formula => lines.push(format!(
                    "Was: {}",
                    ch.old_formula
                        .clone()
                        .unwrap_or_else(|| ch.old_value.clone())
                )),
                ContentKind::Result => {
                    lines.push(format!("Result was: {}", ch.old_value));
                }
                ContentKind::Removed | ContentKind::Value => {
                    lines.push(format!("Was: {}", ch.old_value));
                }
            }
        }
        if let Some((o, _)) = &c.number_format {
            lines.push(format!("Number format was: {o}"));
        }
        for d in &c.style {
            lines.push(format!("{} was: {}", d.property, d.old));
        }
        if lines.is_empty() || wb.note_at(sheet, c.row, c.col).is_some() {
            continue;
        }
        if let Err(e) = wb.set_note(sheet, c.row, c.col, &lines.join("\n"), "Kantor") {
            log::warn!("comparison: no note on {}: {e}", c.cell());
            continue;
        }
        notes += 1;
    }
}
