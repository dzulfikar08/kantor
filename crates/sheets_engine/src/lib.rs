//! Kantor Sheets engine.
//!
//! A thin, UI-agnostic wrapper over [IronCalc](https://github.com/ironcalc/IronCalc).
//! All coordinates in this API are **0-based** (`row 0, col 0` is `A1`);
//! IronCalc itself is 1-based, and the conversion happens only here.
//!
//! Files: `.xlsx` is the native format (open and save). CSV/TSV open and save
//! (one sheet, values only); `.ods` / `.xls` / `.xlsb` open read-only and save
//! as `.xlsx`. See [`SourceFormat`] and the `import` module docs.

mod author;
mod auto_sum;
mod batch;
mod cf_edit;
mod cf_x14;
mod chart_edit;
mod chart_options;
mod chart_sheet;
mod chart_style;
mod chartex_edit;
mod cond_format;
mod content_text;
pub mod csv;
pub mod drawing;
mod edits;
mod file_chart;
mod filter;
mod filter_by;
mod format_clip;
mod hide;
mod icons;
mod import;
mod look;
mod move_chart;
pub mod notes;
mod numfmt;
mod ods;
mod ods_drawing;
mod ods_geom;
mod ods_print;
mod pivot;
mod pivot_calc;
mod pivot_edit;
mod pivot_group;
mod pivot_tools;
mod preserve;
mod print;
mod recovery;
mod rows;
mod script_formats;
mod script_links;
mod script_pivots;
mod script_protection;
mod script_tables;
mod shape_edit;
pub mod shape_format;
mod sheet_tabs;
mod shift;
pub mod slicer;
pub mod slicer_edit;
mod sort;
mod sparkline;
mod sparkline_edit;
mod table;
mod table_edit;
mod table_style_edit;
mod validation;
mod validation_edit;
mod xls;
mod xls_drawing;
mod xls_formula;
mod xls_ftab;
mod xlsb;

pub use author::{BorderEdges, DefinedName};
pub use auto_sum::AutoFn;
pub use cf_edit::{
    AVERAGE_CHOICES, COLOR_SCALES, CfBarAxis, CfBarDirection, CfBarOptions, CfCompare, CfFormat,
    CfIconRef, CfIconStep, CfPeriod, CfRuleDef, CfRuleInfo, CfSpec, CfTextOp, CfValue, CfValueKind,
    DATA_BAR_COLORS, ICON_SETS, default_icon_steps, icon_choices, outline_border, sqref_of,
};
pub use chart_edit::{
    CHART_AREA_FILL, ChartInfo, ChartSpec, ChartType, LegendPos, NEW_CHART_BASE, SeriesColor,
    SeriesType,
};
pub use chart_options::{
    AxisOptions, AxisType, DataLabels, DisplayUnits, LabelFont, LabelPos, TimeUnit,
};
pub use chart_sheet::sheet_name_problem;
pub use chart_style::from_data::{
    DataCategory, DataChart, DataSeries, SeriesRefs, data_chart_part,
};
pub use drawing::Tab;
pub use format_clip::FormatClip;
pub use grid::{
    BREAK_PREVIEW_ZOOM, BUILTIN_LISTS, ColumnFitCell, NumberFit, SHEET_ZOOM_MAX, SHEET_ZOOM_MIN,
    fit_number, parse_custom_list,
};
pub use import::{ImportNote, SourceFormat};
/// The borders a conditional formatting rule draws.
pub use ironcalc_base::types::Border as CfBorder;
pub use move_chart::{ChartPlace, MovedChart};
pub use notes::{CellNote, NoteBox, NoteRun, SheetNotes};
pub use preserve::package_problems;
pub use recovery::{SaveJob, Saved, XlsxOutput, XlsxSnapshot, write_file_atomic};
pub use shape_edit::ShapePreset;
pub use shape_format::{OutlineEdit, ShadowPreset, ShapeFill, TextAnchor};
pub use sheet_tabs::{STANDARD_COLORS, TabColor, theme_tints};
pub use table_edit::{TableOptions, TotalFunc, table_style_names, valid_table_name};
pub use validation_edit::{
    list_source, list_source_text, validation_operand, validation_operand_text,
};

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Seek};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context as _, Result, anyhow, bail};
use ironcalc::export::save_xlsx_to_writer;
use ironcalc::import::{load_from_xlsx, load_from_xlsx_bytes};
use ironcalc_base::expressions::types::Area;
use ironcalc_base::expressions::utils::number_to_column;
use ironcalc_base::types::{Cell, Color, FormulaValue};
use ironcalc_base::{Model, UserModel};

pub mod check;
pub mod compare;
pub mod format;
pub mod formula;
pub mod grid;
pub mod pls_models;
pub mod script;
pub mod script_charts;
pub mod script_shapes;
pub mod scripts;
pub mod stats_output;
pub mod tsv;
pub mod web;

pub use cond_format::{CfIcon, Conditional, DataBar, IconShape};
pub use content_text::{Translate, set_content_translator};

static INPUT_ID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How typed dates are read and shown for editing: `"id"` reads
/// `16/11/2026 9:30` day first, knows Indonesian month names and shows
/// times on 24 hours; anything else is Excel's en-US. Set once by the app.
pub fn set_input_locale(locale: &str) {
    ironcalc_base::set_input_locale(locale);
    INPUT_ID.store(
        locale.eq_ignore_ascii_case("id") || locale.to_ascii_lowercase().starts_with("id-"),
        std::sync::atomic::Ordering::Relaxed,
    );
}
/// Which separators cells are displayed with (`1.234,5` in Indonesian), as
/// Excel takes them from the system's regional settings. Set once by the
/// app. Display only: files, CSV exports and formulas stay en-US.
pub fn set_number_locale(locale: kantor_numfmt::DisplayLocale) {
    kantor_numfmt::set_display_locale(locale);
}

/// Run `f` with cells displayed in en-US whatever the display locale: for
/// output that is data rather than what a person reads (CSV export, agent
/// tool results).
pub fn numbers_invariant<R>(f: impl FnOnce() -> R) -> R {
    kantor_numfmt::invariant(f)
}

/// A value typed in the cell editor or formula bar, with the display
/// locale's separators turned into the en-US ones the engine reads:
/// `1.234,5` → `1234.5`, `12,5%` → `12.5%`, `Rp1.250.000` → `Rp1250000`
/// in Indonesian. Formulas, text and anything that isn't a plain number in
/// the locale's form pass through unchanged (`16.11.2026` stays a date).
/// Only for what a person types: values from files, the clipboard and
/// agents are always en-US.
pub fn delocalize_typed(text: &str) -> Cow<'_, str> {
    delocalize_in(text, kantor_numfmt::display_locale())
}

fn delocalize_in(text: &str, locale: kantor_numfmt::DisplayLocale) -> Cow<'_, str> {
    let (dec, grp) = (locale.decimal(), locale.group());
    if dec == '.' || text.starts_with(['=', '\'']) || !text.contains([dec, grp]) {
        return Cow::Borrowed(text);
    }
    let trimmed = text.trim();
    // The number's span: from the first digit (or a decimal separator just
    // before it) to the last digit.
    let Some(first) = trimmed.find(|c: char| c.is_ascii_digit()) else {
        return Cow::Borrowed(text);
    };
    let last = trimmed.rfind(|c: char| c.is_ascii_digit()).unwrap_or(first);
    let mut start = first;
    if trimmed[..start].ends_with(dec) {
        start -= dec.len_utf8();
    }
    let (prefix, body, suffix) = (
        &trimmed[..start],
        &trimmed[start..=last],
        &trimmed[last + 1..],
    );
    // Around the number only a sign, brackets, `%` and a currency.
    let affix_ok = |s: &str| {
        let mut rest = s.trim().to_owned();
        for cur in ["rp", "idr", "usd", "eur"] {
            if rest.to_ascii_lowercase().starts_with(cur) {
                rest.drain(..cur.len());
            } else if rest.to_ascii_lowercase().ends_with(cur) {
                rest.truncate(rest.len() - cur.len());
            }
        }
        rest.chars()
            .all(|c| matches!(c, '-' | '+' | '%' | ' ' | '(' | ')' | '$' | '€' | '£' | '¥'))
    };
    if !affix_ok(prefix) || !affix_ok(suffix) {
        return Cow::Borrowed(text);
    }
    // `1.234.567,89`: a first group of one to three digits, then groups of
    // three, then the decimals.
    let (int, frac) = match body.split_once(dec) {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    if frac.is_some_and(|f| f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit())) {
        return Cow::Borrowed(text);
    }
    let groups: Vec<&str> = int.split(grp).collect();
    let digits = |g: &str| g.bytes().all(|b| b.is_ascii_digit());
    let ok = if groups.len() == 1 {
        digits(int)
    } else {
        groups.iter().enumerate().all(|(i, g)| {
            digits(g)
                && if i == 0 {
                    (1..=3).contains(&g.len())
                } else {
                    g.len() == 3
                }
        })
    };
    if !ok {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(prefix);
    out.push_str(&groups.concat());
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out.push_str(suffix);
    Cow::Owned(out)
}

#[cfg(test)]
mod delocalize_tests {
    use super::delocalize_in;
    use kantor_numfmt::DisplayLocale::{EnUs, Indonesian};

    #[test]
    fn typed_numbers_in_indonesian() {
        let id = |s: &str| delocalize_in(s, Indonesian).into_owned();
        assert_eq!(id("1.234,5"), "1234.5");
        assert_eq!(id("109.600.000"), "109600000");
        assert_eq!(id("-1.234,50"), "-1234.50");
        assert_eq!(id("12,5%"), "12.5%");
        assert_eq!(id("Rp1.250.000"), "Rp1250000");
        assert_eq!(id("Rp 1.250.000,00"), "Rp 1250000.00");
        assert_eq!(id(",5"), ".5");
        assert_eq!(id("1,5"), "1.5");
        // Not numbers in the locale's form: left alone.
        assert_eq!(id("16.11.2026"), "16.11.2026");
        assert_eq!(id("1.5"), "1.5");
        assert_eq!(id("1.2345"), "1.2345");
        assert_eq!(id("=SUM(A1,1.5)"), "=SUM(A1,1.5)");
        assert_eq!(id("'1.234"), "'1.234");
        assert_eq!(id("Bab 1.234 dan"), "Bab 1.234 dan");
        assert_eq!(id("9:30"), "9:30");
        assert_eq!(id("1,2,3"), "1,2,3");
        assert_eq!(id("halo"), "halo");
        // en-US: untouched.
        assert_eq!(delocalize_in("1,234.5", EnUs), "1,234.5");
    }
}

pub use filter::{
    ColumnFilter, ColumnKind, Condition, DateGroup, FilterInfo, FilterKind, FilterOp, FilterScope,
    FilterValue, SortState, checked_values, date_serial, ymd,
};
pub use filter_by::{ColumnLooks, SortLevel, SortOn};
pub use format::{
    AlignDetail, BorderLine, BorderPreset, Borders, CellStyle, HAlign, LineStyle, NumberFormat,
    Rgb, StyleChange, VAlign, ValueKind,
};
pub use grid::{Fill, FillDirection, RangeStats, Step};
pub use hide::Unhidden;
pub use icons::IconPath;
/// VBA projects (`Workbook::vba_project`).
pub use kantor_vba as vba;
pub use look::CellLook;
pub use notes::NoteClip;
pub use numfmt::Display;
pub use pivot::PivotInfo;
pub use pivot_calc::{
    FILTER_TYPES as PIVOT_FILTER_TYPES, FilterFamily, ShowAs, filter_arity, filter_family,
};
pub use pivot_edit::{
    AreaEntry, AxisEntry, FieldSubtotals, PivotBaseItem, PivotDestination, PivotFieldFilter,
    PivotFieldSettings, PivotFunc, PivotGrouping, PivotItem, PivotLayout, PivotSort,
    PivotSourceCheck, PivotSourceField, PivotStyleOptions, PivotValueField, ReportLayout,
    SubtotalPlace,
};
pub use pivot_group::DateLevel;
pub use pivot_tools::pivot_style_names;
pub use print::{
    ColumnScale, HEADER_FOOTER_PRESETS, HeaderFooter, HfPicture, Margins, PAPERS, PageSetup, Paper,
    PrintColumns, PrintComments, PrintOptions, SheetPrint, join_sections, split_sections,
};
pub use rows::{DEFAULT_ROW_POINTS, FitCell, MAX_ROW_POINTS, RowEntry, RowHeight, RowSpec};
pub use sort::SortKey;
pub use sparkline::{SparkGeometry, SparkKind, Sparkline};
pub use sparkline_edit::{SPARKLINE_ERRORS, SparkOptions};
pub use table::{Elem as TableElementFormat, FillPattern, TableCellLook, TableInfo};
pub use table_style_edit::{
    DEFAULT_PIVOT_STYLE, DEFAULT_TABLE_STYLE, TableElement, TableStyleSpec,
};
pub use validation::{
    ErrorStyle, IME_MODES, ListItem, Message, Validation, ValidationOperator, ValidationType,
};

const LOCALE: &str = "en";
const TIMEZONE: &str = "UTC";
const LANGUAGE: &str = "en";

/// Excel's limits.
pub const MAX_ROWS: u32 = 1_048_576;
pub const MAX_COLS: u32 = 16_384;

/// An open spreadsheet document.
///
/// Edits go through IronCalc's [`UserModel`], which records each one for
/// undo/redo. Whether there are unsaved changes is tracked as a position in
/// that history: every state gets an id, and the document is dirty when the
/// current id differs from the one last saved. So undoing back to the saved
/// state makes it clean again.
pub struct Workbook {
    model: UserModel<'static>,
    /// Where Save writes; `None` for new and imported workbooks.
    path: Option<PathBuf>,
    history: Revisions,
    origin: Origin,
    save_notes: Vec<String>,
    calc: Calc,
    /// Answers that take a walk over every cell, for the current state.
    cache: RefCell<Cache>,
    /// Conditional formatting evaluated for the current state.
    cond: cond_format::CondState,
    /// Data validation of the opened file.
    validation: validation::Validations,
    /// Sparklines of the opened file.
    sparklines: sparkline::Sparklines,
    /// The workbook's own table styles (`<tableStyles>` in `styles.xml`).
    table_styles: table::CustomStyles,
    /// Charts and pictures of the opened file (`drawing`).
    drawings: drawing::Drawings,
    /// Print settings of the opened file.
    prints: print::Prints,
    /// Pivot tables of the opened file (refreshes are kept in `history`).
    pivots: pivot::Pivots,
    /// Where the last `.xlsx` save put the charts made in Kantor, by id.
    saved_charts: HashMap<u32, preserve::SavedChart>,
    /// Sheet features edited in Kantor this session (see `edits::Touched`).
    touched: edits::Touched,
    /// Top-left cells of frozen panes frozen on a scrolled sheet, by
    /// `sheetId` (`grid::set_frozen_at`).
    panes: HashMap<u32, (u32, u32)>,
    /// Sheet views: which sheets are in Page Break Preview.
    views: SheetViews,
    /// Notes the opened file shows all the time, `(sheetId, row, col)`.
    note_extras: HashMap<(u32, u32, u32), notes::NoteExtra>,
    /// The opened file's Excel 2010 conditional format extras.
    cf_x14: cf_x14::CfX14,
    /// The user's custom lists (Kantor's settings), for fills.
    custom_lists: Vec<Vec<String>>,
    /// The password the file was opened with: `.xlsx` saves are encrypted
    /// with it (see `kantor_crypt`).
    password: Option<String>,
    /// JavaScript and Python scripts set in Kantor (`None`: the file's, see
    /// [`scripts`]).
    scripts: Option<Vec<scripts::Script>>,
    /// PLS-SEM models set in Kantor (`None`: the file's, see
    /// [`pls_models`]).
    pls_models: Option<Vec<pls_models::PlsModel>>,
    /// The statistics output set in Kantor (`None`: the file's; an empty
    /// text: none), see [`stats_output`].
    stats_output: Option<String>,
    /// The VBA project as edited in Kantor (`None`: the file's;
    /// `Some(None)`: removed), see [`Workbook::set_vba_project`].
    vba: Option<Option<std::sync::Arc<Vec<u8>>>>,
}

/// See [`Workbook::cached`].
#[derive(Default)]
struct Cache {
    /// `(history state, calculation epoch)` the entries belong to.
    key: (u64, u64),
    used: HashMap<u32, (u32, u32)>,
    stats: Option<(u32, CellRange, RangeStats)>,
    look: look::LookCache,
    /// Each sheet's tables with their styles (`table`).
    tables: HashMap<u32, std::sync::Arc<table::SheetTables>>,
    /// Each sheet's pivot tables where they are now (`pivot`).
    pivots: HashMap<u32, std::sync::Arc<Vec<pivot::Placed>>>,
    /// Each sheet's hidden rows (`grid::hidden_rows`).
    hidden_rows: HashMap<u32, std::sync::Arc<std::collections::HashSet<u32>>>,
    /// Each sheet's notes at the cells they are on now (`notes`).
    notes: HashMap<u32, std::sync::Arc<notes::SheetNotes>>,
    /// Slicers as they show, by `(sheetId, name)` (`slicer`).
    slicers: HashMap<(u32, String), Option<slicer::SlicerView>>,
}

/// When formulas are recalculated, like Excel's calculation options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalcMode {
    /// After every edit: the edited cells' dependents are recalculated
    /// (the whole workbook when IronCalc can't tell them, see
    /// `UserModel::kantor_evaluate_changes`).
    #[default]
    Automatic,
    /// Only on request ([`Workbook::recalculate`]). Edits leave other
    /// formulas' values as they were; a formula typed in is pending
    /// ([`Workbook::is_pending`]) until then. (Auto-fill is the exception:
    /// it recalculates what the fill and the edits before it changed, in
    /// any mode.)
    Manual,
}

/// Workbooks with more formula cells than this open in [`CalcMode::Manual`]:
/// an edit IronCalc can't trace recalculates everything, which takes seconds
/// to minutes at this size.
pub const MANUAL_CALC_FORMULAS: usize = 50_000;

/// Calculation state of a workbook.
struct Calc {
    mode: CalcMode,
    /// The history state whose formula values are up to date (the opened
    /// file's cached values count as up to date).
    fresh: u64,
    /// Formula cells when the workbook was opened.
    formulas: usize,
    /// Switched back to automatic with values out of date and not
    /// recalculated since (automatic mode only recalculates on the next edit).
    stale: bool,
    /// Counts recalculations (they can change spilled cells).
    epoch: u64,
}

impl Calc {
    fn new(formulas: usize) -> Self {
        Self {
            mode: if formulas > MANUAL_CALC_FORMULAS {
                CalcMode::Manual
            } else {
                CalcMode::Automatic
            },
            fresh: 0,
            formulas,
            stale: false,
            epoch: 0,
        }
    }
}

/// The file a workbook shows and how it got there.
#[derive(Default)]
struct Origin {
    format: SourceFormat,
    /// The file last opened or saved (for imports, the `.ods`/`.xls` itself).
    path: Option<PathBuf>,
    notes: Vec<ImportNote>,
    /// The last `.xlsx` opened or saved, whose parts IronCalc doesn't model
    /// are carried into the next `.xlsx` save (see the `preserve` module).
    xlsx: Option<XlsxSource>,
    /// Rows and columns moved between the opened file and the state `xlsx`
    /// was read or written in: what references carried from it follow.
    xlsx_layout: shift::Layout,
    /// When `xlsx` was written by a save of this session: how many dxfs
    /// the model had then (see `preserve::Patches::dxf_base`).
    dxf_base: Option<usize>,
}

/// Files up to this size are kept in memory for part preservation; larger
/// ones are read again at save time. (A 16 MB file of 1.5 million cells
/// parses to ~95 MB; keeping its bytes too added 17% for nothing until Save.)
const KEEP_IN_MEMORY: u64 = 4 * 1024 * 1024;

/// Where the original package for part preservation comes from.
#[derive(Clone)]
enum XlsxSource {
    Bytes(Vec<u8>),
    /// A large file, read again at save. `len` and `modified` are checked so a
    /// file changed by someone else is not mixed into ours.
    File {
        path: PathBuf,
        len: u64,
        modified: Option<SystemTime>,
    },
}

impl XlsxSource {
    /// The source after writing `bytes` to `path`: the bytes themselves, or
    /// for a large file the file.
    fn kept(path: &Path, bytes: Vec<u8>) -> Self {
        if bytes.len() as u64 <= KEEP_IN_MEMORY {
            return XlsxSource::Bytes(bytes);
        }
        match fs::metadata(path) {
            Ok(meta) => XlsxSource::file(path, &meta),
            Err(_) => XlsxSource::Bytes(bytes),
        }
    }

    fn file(path: &Path, meta: &fs::Metadata) -> Self {
        XlsxSource::File {
            path: path.to_path_buf(),
            len: meta.len(),
            modified: meta.modified().ok(),
        }
    }

    pub(crate) fn bytes(&self) -> Result<Cow<'_, [u8]>, String> {
        match self {
            XlsxSource::Bytes(b) => Ok(Cow::Borrowed(b)),
            XlsxSource::File {
                path,
                len,
                modified,
            } => {
                let meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
                if meta.len() != *len || meta.modified().ok() != *modified {
                    return Err(format!(
                        "{} changed on disk since it was opened",
                        path.display()
                    ));
                }
                fs::read(path)
                    .map(Cow::Owned)
                    .map_err(|e| format!("{}: {e}", path.display()))
            }
        }
    }
}

/// Ids of the states reachable by undo and redo, mirroring IronCalc's stacks.
///
/// One entry is usually one IronCalc history step; an edit made of several
/// IronCalc calls (see [`Workbook::insert_rows`]) records how many, so it
/// undoes as one. View changes that Excel doesn't undo (frozen panes) make
/// the workbook unsaved without a state of their own.
#[derive(Default)]
struct Revisions {
    current: u64,
    saved: u64,
    next: u64,
    /// `(state id, IronCalc steps to get back to it)`.
    undo: Vec<(u64, u32)>,
    redo: Vec<(u64, u32)>,
    /// Rows and columns inserted or deleted to reach each state.
    layouts: shift::Layouts,
    /// Drawing edits (moves, resizes, deletes) leading to each state.
    drawing_edits: HashMap<u64, std::sync::Arc<drawing::Edits>>,
    /// Pivot tables refreshed, in each state.
    pivot_states: HashMap<u64, std::sync::Arc<pivot::State>>,
    /// Sheet features edited in Kantor, in each state (`edits`).
    edits: HashMap<u64, std::sync::Arc<edits::Edits>>,
    /// A change outside the undo history (frozen panes) since the last save.
    view_changed: bool,
    /// Counts those changes, so a save only clears `view_changed` if none
    /// came after its snapshot.
    view_changes: u64,
}

impl Revisions {
    fn edited(&mut self) {
        self.edited_steps(1);
    }

    fn edited_steps(&mut self, steps: u32) {
        let layout = self.layout();
        let prev = self.current;
        self.next += 1;
        self.undo.push((self.current, steps));
        self.current = self.next;
        self.redo.clear();
        self.layouts.set(self.current, layout);
        if let Some(edits) = self.drawing_edits.get(&prev).cloned() {
            self.drawing_edits.insert(self.current, edits);
        }
        if let Some(state) = self.pivot_states.get(&prev).cloned() {
            self.pivot_states.insert(self.current, state);
        }
        if let Some(edits) = self.edits.get(&prev).cloned() {
            self.edits.insert(self.current, edits);
        }
    }

    /// The sheet features edited in the current state.
    fn edits(&self) -> std::sync::Arc<edits::Edits> {
        self.edits.get(&self.current).cloned().unwrap_or_default()
    }

    fn set_edits(&mut self, edits: std::sync::Arc<edits::Edits>) {
        self.edits.insert(self.current, edits);
    }

    /// The pivot refreshes of the current state.
    fn pivot_state(&self) -> std::sync::Arc<pivot::State> {
        self.pivot_states
            .get(&self.current)
            .cloned()
            .unwrap_or_default()
    }

    fn set_pivot_state(&mut self, state: std::sync::Arc<pivot::State>) {
        self.pivot_states.insert(self.current, state);
    }

    /// The drawing edits leading to the current state.
    fn drawing_edits(&self) -> std::sync::Arc<drawing::Edits> {
        self.drawing_edits
            .get(&self.current)
            .cloned()
            .unwrap_or_default()
    }

    fn set_drawing_edits(&mut self, edits: std::sync::Arc<drawing::Edits>) {
        self.drawing_edits.insert(self.current, edits);
    }

    /// Whether the next undo / redo is a drawing edit (no IronCalc step).
    fn undo_is_own(&self) -> bool {
        self.undo.last().is_some_and(|e| e.1 == 0)
    }

    fn redo_is_own(&self) -> bool {
        self.redo.last().is_some_and(|e| e.1 == 0)
    }

    /// An edit that inserted or deleted rows or columns.
    fn moved(&mut self, op: shift::Op) {
        self.moved_steps(op, 1);
    }

    /// [`Self::moved`] spanning `steps` IronCalc steps.
    fn moved_steps(&mut self, op: shift::Op, steps: u32) {
        self.edited_steps(steps);
        let layout = self.layout().with(op);
        self.layouts.set(self.current, layout);
    }

    /// The rows and columns moved to reach the current state.
    fn layout(&self) -> shift::Layout {
        self.layouts.get(self.current)
    }

    /// IronCalc steps the next undo spans.
    fn undo_steps(&self) -> u32 {
        self.undo.last().map_or(1, |e| e.1)
    }

    fn redo_steps(&self) -> u32 {
        self.redo.last().map_or(1, |e| e.1)
    }

    fn undone(&mut self) {
        if let Some((prev, steps)) = self.undo.pop() {
            self.redo.push((self.current, steps));
            self.current = prev;
        }
    }

    fn redone(&mut self) {
        if let Some((next, steps)) = self.redo.pop() {
            self.undo.push((self.current, steps));
            self.current = next;
        }
    }

    fn is_dirty(&self) -> bool {
        self.current != self.saved || self.view_changed
    }
}

/// Conditional formatting is evaluated by `cond_format`, for the cells on
/// screen; IronCalc's pass over every rule's whole range after each
/// recalculation is turned off.
fn lazy_conditional_formatting() {
    ironcalc_base::set_eager_conditional_formatting(false);
}

impl Workbook {
    /// A new, empty workbook with one sheet.
    pub fn new_empty() -> Result<Self> {
        lazy_conditional_formatting();
        let mut model = UserModel::new_empty("Untitled", LOCALE, TIMEZONE, LANGUAGE)
            .map_err(|e| anyhow!("creating workbook: {e}"))?;
        model.kantor_stop_send_queue();
        let table_styles = table::CustomStyles::default();
        Ok(Self {
            model,
            path: None,
            history: Revisions::default(),
            origin: Origin::default(),
            save_notes: Vec::new(),
            calc: Calc::new(0),
            cache: RefCell::default(),
            cond: Default::default(),
            validation: Default::default(),
            sparklines: Default::default(),
            table_styles,
            drawings: Default::default(),
            prints: Default::default(),
            pivots: Default::default(),
            saved_charts: HashMap::new(),
            touched: Default::default(),
            panes: HashMap::new(),
            views: SheetViews::default(),
            note_extras: Default::default(),
            cf_x14: Default::default(),
            custom_lists: Vec::new(),
            password: None,
            scripts: None,
            pls_models: None,
            stats_output: None,
            vba: None,
        })
    }

    /// Open a spreadsheet, by extension: `.xlsx`/`.xlsm`, `.csv`/`.tsv`
    /// (delimiter detected for `.csv`), or a read-only import of
    /// `.ods`/`.xls`/`.xlsb`. The workbook starts clean with no undo history.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with_password(path, None)
    }

    /// [`Self::open`] for a password-protected file: `password` decrypts it
    /// (an encrypted `.xlsx`/`.xlsm`/`.xlsb` or `.ods`), and the workbook
    /// keeps it so `.xlsx` saves are encrypted again. A protected file opened
    /// with no password fails with [`kantor_crypt::Error::PasswordNeeded`],
    /// a wrong password with [`kantor_crypt::Error::WrongPassword`] (both
    /// reachable with `err.downcast_ref::<kantor_crypt::Error>()`). An
    /// `.xlsx` encrypted with Excel's default password opens without one.
    pub fn open_with_password(path: impl AsRef<Path>, password: Option<&str>) -> Result<Self> {
        let path = path.as_ref();
        let Some(kind) = kantor_crypt::file_protection(path) else {
            return Self::open_file(path, None);
        };
        let bytes = fs::read(path).with_context(|| format!("opening {}", path.display()))?;
        let unlocked = kantor_crypt::unlock(bytes, password)
            .map_err(|e| anyhow::Error::new(e).context(format!("opening {}", path.display())))?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let mut book = if kind == kantor_crypt::Protection::Ooxml
            && SourceFormat::from_extension(&ext) == Some(SourceFormat::Xlsx)
        {
            // Read from memory: the plain package never touches the disk.
            Self::open_file(path, Some(unlocked.bytes))?
        } else {
            // The importers (.ods, .xlsb) read files: a private temporary
            // copy, removed as soon as it's read.
            let suffix = match kind {
                kantor_crypt::Protection::Odf => ".ods".to_owned(),
                kantor_crypt::Protection::Ooxml => format!(".{ext}"),
            };
            let mut tmp = tempfile::Builder::new()
                .prefix("kantor-")
                .suffix(&suffix)
                .tempfile()
                .context("making a temporary copy")?;
            std::io::Write::write_all(&mut tmp, &unlocked.bytes)
                .and_then(|()| std::io::Write::flush(&mut tmp))
                .context("making a temporary copy")?;
            let mut book = Self::open_file(tmp.path(), None)?;
            drop(tmp);
            book.origin.path = Some(path.to_path_buf());
            if book.path.is_some() {
                book.path = Some(path.to_path_buf());
            }
            book
        };
        if unlocked.protected {
            book.password = password.map(str::to_owned);
        }
        Ok(book)
    }

    /// The password `.xlsx` saves are encrypted with (the one the file was
    /// opened with), if any.
    pub fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    /// Encrypt `.xlsx` saves with `password` from now on (`None`: save
    /// unencrypted).
    pub fn set_password(&mut self, password: Option<String>) {
        self.password = password.filter(|p| !p.is_empty());
    }

    /// Open `path`, or with `plain` the decrypted package of the `.xlsx` at
    /// `path`.
    fn open_file(path: &Path, plain: Option<Vec<u8>>) -> Result<Self> {
        lazy_conditional_formatting();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        let Some(format) = SourceFormat::from_extension(ext) else {
            bail!("unsupported file type: .{ext}");
        };
        let mut imported = import::Imported::default();
        let mut xlsx = None;
        // The file asked for a recalculation that wasn't done (too big).
        let mut stale = false;
        // What IronCalc doesn't model is read from the package on another
        // thread meanwhile: each of these walks every sheet's XML outside
        // the cells, which took ~0.9 s of a 90k-row file's open.
        // A Strict Open XML package is read (and later saved) as the
        // Transitional package it maps to.
        let strict = match (format, plain) {
            (SourceFormat::Xlsx, Some(plain)) => Some(no_panic(path, || transitional(plain))?),
            (SourceFormat::Xlsx, None) => no_panic(path, || strict_as_transitional(path))?,
            _ => None,
        };
        let extras = (format == SourceFormat::Xlsx).then(|| {
            let path = path.to_path_buf();
            let strict = strict.clone();
            std::thread::spawn(move || match strict.map_or_else(|| fs::read(&path), Ok) {
                Ok(bytes) => Extras::read(&bytes),
                Err(e) => {
                    log::warn!("{}: {e}", path.display());
                    Extras::default()
                }
            })
        });
        let (model, format) = match format {
            SourceFormat::Xlsx => {
                // Excel saved every formula's value; show those rather than
                // recalculating (which can take minutes for big workbooks),
                // unless the file asks for a recalculation and is small.
                let (mut model, source, full_calc) =
                    no_panic(path, || open_xlsx(path, strict.clone()))?;
                xlsx = Some(source);
                if full_calc && count_formulas(&model) <= MANUAL_CALC_FORMULAS {
                    model.evaluate();
                } else {
                    stale = full_calc;
                    model.evaluate_conditional_formatting();
                }
                (model, format)
            }
            SourceFormat::Csv { delimiter } => {
                let forced = (delimiter == b'\t').then_some(delimiter);
                let (mut model, delimiter) = import::read_csv(path, forced)?;
                model.evaluate();
                (model, SourceFormat::Csv { delimiter })
            }
            _ => {
                // Evaluated by the import, which compares with the file's values.
                let (model, i) = no_panic(path, || import::read_calamine(path, format))?;
                imported = i;
                (model, format)
            }
        };
        let mut calc = Calc::new(count_formulas(&model));
        if stale {
            // No history state is up to date: F9 is due, and a save asks
            // Excel to recalculate again.
            calc.fresh = u64::MAX;
        }
        let table_styles = match format {
            SourceFormat::Xlsx => match &strict {
                Some(bytes) => {
                    table::read_custom_styles(Cursor::new(&bytes[..]), &model.workbook.theme)
                }
                None => fs::File::open(path).map_or_else(
                    |_| table::CustomStyles::default(),
                    |f| {
                        table::read_custom_styles(std::io::BufReader::new(f), &model.workbook.theme)
                    },
                ),
            },
            _ => table::CustomStyles {
                patterns: std::mem::take(&mut imported.patterns),
                ..Default::default()
            },
        };
        let mut model = UserModel::from_model(model);
        model.kantor_stop_send_queue();
        if calc.mode == CalcMode::Manual {
            model.pause_evaluation();
        }
        let Extras {
            validation,
            sparklines,
            drawings,
            mut prints,
            pivots,
            panes,
            views,
            note_extras,
            mut cf_x14,
            pictures,
            macros,
        } = extras
            .map(|h| h.join().unwrap_or_default())
            .unwrap_or_default();
        // An import's page setup: saved like an edit (there is no original
        // package to carry it from).
        let mut touched = edits::Touched::default();
        if !imported.prints.is_empty() || !imported.print_names.is_empty() {
            let id = |sheet: u32| {
                model
                    .get_model()
                    .workbook
                    .worksheet(sheet)
                    .map_or(sheet + 1, |ws| ws.sheet_id)
            };
            let default = print::SheetPrint {
                header_footer: print::HeaderFooter {
                    scale_with_doc: true,
                    align_with_margins: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut sheets = Vec::new();
            for (sheet, p) in imported.prints.iter().enumerate() {
                let sheet = sheet as u32;
                if *p != default || imported.print_names.contains_key(&sheet) {
                    touched.prints.insert(id(sheet));
                }
                sheets.push((id(sheet), p.clone()));
            }
            let names = imported
                .print_names
                .iter()
                .map(|(&sheet, n)| {
                    touched.prints.insert(id(sheet));
                    (id(sheet), n.clone())
                })
                .collect();
            prints = print::Prints::imported(sheets, names);
        }
        if let Some(sheet) = imported.active_sheet {
            let _ = model.set_selected_sheet(sheet);
        }
        // An import's data validation: saved like an edit.
        let mut validation = validation;
        if !imported.validations.is_empty() {
            let mut rules = Vec::new();
            for (sheet, list) in std::mem::take(&mut imported.validations) {
                let Ok(ws) = model.get_model().workbook.worksheet(sheet) else {
                    continue;
                };
                touched.validations.insert(ws.sheet_id);
                rules.extend(list.into_iter().map(|v| (ws.sheet_id, v)));
            }
            validation = validation::Validations::imported(rules);
        }
        let xls_drawings = std::mem::take(&mut imported.drawings);
        {
            let wb = &model.get_model().workbook;
            cf_x14.bind(
                wb.worksheets
                    .iter()
                    .map(|ws| (ws.sheet_id, ws.conditional_formatting.as_slice())),
            );
            for (sheet, range, look) in std::mem::take(&mut imported.cf_looks) {
                let Ok(ws) = wb.worksheet(sheet) else {
                    continue;
                };
                cf_x14.add_imported(ws.sheet_id, &range, look, &ws.conditional_formatting);
                touched.cf.insert(ws.sheet_id);
            }
        }
        if macros {
            imported.notes.push(ImportNote::MacrosNotRun);
        }
        let mut book = Self {
            calc,
            model,
            path: (!format.is_imported()).then(|| path.to_path_buf()),
            history: Revisions::default(),
            origin: Origin {
                format,
                path: Some(path.to_path_buf()),
                notes: imported.notes,
                xlsx,
                xlsx_layout: shift::Layout::default(),
                dxf_base: None,
            },
            save_notes: Vec::new(),
            cache: RefCell::default(),
            cond: Default::default(),
            validation,
            sparklines,
            table_styles,
            drawings,
            prints,
            pivots,
            saved_charts: HashMap::new(),
            touched,
            panes: HashMap::new(),
            views: SheetViews {
                break_preview: views.0,
                set: Default::default(),
                zoom: views.1,
            },
            note_extras,
            cf_x14,
            custom_lists: Vec::new(),
            password: None,
            scripts: None,
            pls_models: None,
            stats_output: None,
            vba: None,
        };
        book.apply_read_panes(&panes);
        book.set_saved_pictures(pictures);
        if !xls_drawings.is_empty() {
            book.import_drawings(&xls_drawings);
        }
        if format == SourceFormat::Xlsb {
            book.import_xlsb_drawings(path);
        }
        // The file's cached values are right: no recalculation.
        book.sync_pivot_grids(false);
        Ok(book)
    }

    /// An import's pictures and charts (`.xls`): written as a package
    /// that the drawings are shown from and the first `.xlsx` save carries
    /// them from, as for an opened `.xlsx` (see [`xls_drawing::package`]).
    fn import_drawings(&mut self, d: &xls_drawing::XlsDrawings) {
        let names = self.sheet_names();
        let ids: HashMap<String, u32> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.clone(), self.sheet_id(i as u32)))
            .collect();
        let bytes = xls_drawing::package(d, &|n| ids.get(n).copied(), &|f| {
            self.chart_reference_now(f)
        });
        if bytes.is_empty() {
            self.origin.notes.push(ImportNote::DrawingsNotImported);
            return;
        }
        self.drawings = drawing::Drawings::read(&bytes);
        self.origin.xlsx = Some(XlsxSource::Bytes(bytes));
    }

    /// An `.xlsb`'s drawings and charts (XML parts in `.xlsb` too): shown
    /// and saved from a package made of them, as for `.xls`.
    fn import_xlsb_drawings(&mut self, path: &Path) {
        let names = self.sheet_names();
        let ids: HashMap<String, u32> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.clone(), self.sheet_id(i as u32)))
            .collect();
        if let Some(bytes) = xlsb::drawings_package(path, &|n| ids.get(n).copied()) {
            self.drawings = drawing::Drawings::read(&bytes);
            self.origin.xlsx = Some(XlsxSource::Bytes(bytes));
        }
    }

    /// Where Save writes. `None` for new workbooks and for imports
    /// (`.ods`/`.xls`/`.xlsb`), so Save turns into Save As and an imported file
    /// is never overwritten with xlsx bytes.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The file this workbook was opened from or last saved to, including
    /// imports (unlike [`Workbook::path`]). Use it to identify the document.
    pub fn source_path(&self) -> Option<&Path> {
        self.origin.path.as_deref()
    }

    /// The format of [`Workbook::source_path`].
    pub fn source_format(&self) -> SourceFormat {
        self.origin.format
    }

    /// What an import could not bring over faithfully, e.g.
    /// `"2 formulas kept as values"` (English). Empty for xlsx and CSV.
    pub fn import_notes(&self) -> Vec<String> {
        self.origin.notes.iter().map(ToString::to_string).collect()
    }

    /// [`Workbook::import_notes`] as data, for wording them in the
    /// interface language.
    pub fn import_note_list(&self) -> &[ImportNote] {
        &self.origin.notes
    }

    /// Whether the workbook has macros (a VBA project) that a save as
    /// `.xlsm` keeps and a save as `.xlsx` drops (as Excel warns). Reads the
    /// file the workbook was opened from or last saved to.
    pub fn has_macros(&self) -> bool {
        if let Some(edited) = &self.vba {
            return edited.is_some();
        }
        self.origin
            .xlsx
            .as_ref()
            .and_then(|s| s.bytes().ok())
            .is_some_and(|b| preserve::has_macros(&b))
    }

    /// The workbook's VBA project, read from the file it was opened from or
    /// last saved to (the project a save as `.xlsm` keeps). `None`: no
    /// macros; `Some(Err)`: a project Kantor can't read (opening and saving
    /// the workbook don't depend on it: the project is kept byte for byte).
    /// Parsed on each call: callers keep what they need.
    pub fn vba_project(&self) -> Option<Result<kantor_vba::VbaProject, String>> {
        if let Some(edited) = &self.vba {
            let bytes = edited.as_ref()?;
            return Some(kantor_vba::VbaProject::read(bytes).map_err(|e| e.to_string()));
        }
        let bytes = self.origin_bytes()?;
        let project = preserve::vba_project_bytes(&bytes)?;
        Some(kantor_vba::VbaProject::read(&project).map_err(|e| e.to_string()))
    }

    /// The workbook's JavaScript and Python scripts (see [`scripts`]): the
    /// ones set with [`Workbook::set_scripts`], else the ones of the file it
    /// was opened from or last saved to. Unlike VBA they are kept in `.xlsx`
    /// and `.xlsm` alike.
    pub fn scripts(&self) -> Result<Vec<scripts::Script>, String> {
        if let Some(s) = &self.scripts {
            return Ok(s.clone());
        }
        match self.origin_bytes() {
            Some(bytes) => preserve::read_scripts(&bytes),
            None => Ok(Vec::new()),
        }
    }

    /// Whether the workbook has scripts (a file whose scripts can't be read
    /// counts: it has some).
    pub fn has_scripts(&self) -> bool {
        match self.scripts() {
            Ok(s) => !s.is_empty(),
            Err(_) => true,
        }
    }

    /// Replaces the workbook's scripts (written by the next `.xlsx`/`.xlsm`
    /// save). Not an undo step; the workbook becomes unsaved.
    pub fn set_scripts(&mut self, scripts: Vec<scripts::Script>) {
        self.scripts = Some(scripts);
        self.history.view_changed = true;
        self.history.view_changes += 1;
    }

    /// The workbook's PLS-SEM models (see [`pls_models`]): the ones set
    /// with [`Workbook::set_pls_models`], else the file's.
    pub fn pls_models(&self) -> Result<Vec<pls_models::PlsModel>, String> {
        if let Some(m) = &self.pls_models {
            return Ok(m.clone());
        }
        match self.origin_bytes() {
            Some(bytes) => preserve::read_pls_models(&bytes),
            None => Ok(Vec::new()),
        }
    }

    /// Replaces the workbook's PLS-SEM models (written by the next
    /// `.xlsx`/`.xlsm` save). Not an undo step (the editor has its own);
    /// the workbook becomes unsaved.
    pub fn set_pls_models(&mut self, models: Vec<pls_models::PlsModel>) {
        if self.pls_models.as_ref() == Some(&models) {
            return;
        }
        self.pls_models = Some(models);
        self.history.view_changed = true;
        self.history.view_changes += 1;
    }

    /// The workbook's statistics output (the JSON text of Sheets' Output
    /// tab, see [`stats_output`]): the one set with
    /// [`Workbook::set_stats_output`], else the file's; `None` when there
    /// is none.
    pub fn stats_output(&self) -> Result<Option<String>, String> {
        if let Some(text) = &self.stats_output {
            return Ok((!text.is_empty()).then(|| text.clone()));
        }
        match self.origin_bytes() {
            Some(bytes) => preserve::read_stats_output(&bytes),
            None => Ok(None),
        }
    }

    /// Replaces the workbook's statistics output (written by the next
    /// `.xlsx`/`.xlsm` save; `None` removes it). Not an undo step; the
    /// workbook becomes unsaved.
    pub fn set_stats_output(&mut self, json: Option<String>) {
        let text = json.unwrap_or_default();
        if self.stats_output.as_ref() == Some(&text) {
            return;
        }
        self.stats_output = Some(text);
        self.history.view_changed = true;
        self.history.view_changes += 1;
    }

    /// Replaces the workbook's VBA project (`vbaProject.bin` bytes, e.g.
    /// from [`kantor_vba::VbaProject::with_modules`]; `None` removes it).
    /// A save as `.xlsm` writes it, giving worksheets without a code name
    /// the names of the project's document modules (in sheet order, as
    /// macros map them). Not an undo step; the workbook becomes unsaved.
    pub fn set_vba_project(&mut self, bytes: Option<Vec<u8>>) {
        self.vba = Some(bytes.map(std::sync::Arc::new));
        self.history.view_changed = true;
        self.history.view_changes += 1;
    }

    /// Whether the VBA project was changed in Kantor since the workbook
    /// was opened.
    pub fn vba_edited(&self) -> bool {
        self.vba.is_some()
    }

    /// What a save writes for a VBA project edited in Kantor.
    fn vba_save(&self) -> Option<preserve::VbaSave> {
        let edited = self.vba.as_ref()?;
        let mut save = preserve::VbaSave {
            bytes: edited.clone(),
            ..Default::default()
        };
        let Some(bytes) = edited else {
            return Some(save);
        };
        let Ok(project) = kantor_vba::VbaProject::read(bytes) else {
            return Some(save);
        };
        let docs: Vec<&kantor_vba::Module> = project
            .modules()
            .iter()
            .filter(|m| m.kind == kantor_vba::ModuleKind::Document)
            .collect();
        let is_book = |m: &kantor_vba::Module| {
            m.name.eq_ignore_ascii_case("ThisWorkbook")
                || m.attribute("VB_Base")
                    .is_some_and(|b| b.contains("00020819"))
        };
        save.workbook_code_name = docs.iter().find(|m| is_book(m)).map(|m| m.name.clone());
        // Sheets without a code name take the sheet modules no sheet has,
        // in order (as `sheets_script` maps them when the file has none).
        let named = self.sheet_code_names();
        let mut free = docs
            .iter()
            .filter(|m| !is_book(m))
            .filter(|m| !named.iter().any(|(_, c)| c.eq_ignore_ascii_case(&m.name)));
        for name in self.sheet_names() {
            if named.iter().any(|(n, _)| *n == name) {
                continue;
            }
            let Some(m) = free.next() else {
                break;
            };
            save.sheet_code_names.push((name, m.name.clone()));
        }
        Some(save)
    }

    /// What the last save could not carry over from the original `.xlsx`
    /// (e.g. `sheet "Data": tableParts not kept`), or error values it had to
    /// rewrite. Empty when everything was kept.
    pub fn save_notes(&self) -> &[String] {
        &self.save_notes
    }

    /// File name to suggest in a Save As prompt: the current name, or for
    /// imports the same name with `.xlsx` (`budget.ods` → `budget.xlsx`).
    pub fn suggested_file_name(&self) -> String {
        match (&self.path, &self.origin.path) {
            (Some(_), _) => self.title(),
            (None, Some(src)) => {
                let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned());
                format!("{}.xlsx", stem.as_deref().unwrap_or("Untitled"))
            }
            (None, None) => "Untitled.xlsx".to_owned(),
        }
    }

    /// The sheet CSV export writes (IronCalc's selected sheet). Not an edit:
    /// it doesn't touch undo history or the dirty state.
    pub fn active_sheet(&self) -> u32 {
        self.model.get_selected_sheet()
    }

    pub fn set_active_sheet(&mut self, sheet: u32) -> Result<()> {
        self.model
            .set_selected_sheet(sheet)
            .map_err(|e| anyhow!("{e}"))
    }

    pub fn is_dirty(&self) -> bool {
        self.history.is_dirty()
    }

    pub fn can_undo(&self) -> bool {
        self.history.undo_is_own() || self.model.can_undo()
    }

    /// Whether there is something to redo. A drawing edit after an undo
    /// clears the redo list, but not IronCalc's: only our list counts.
    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty() && (self.history.redo_is_own() || self.model.can_redo())
    }

    /// Undo the last edit (recalculates). Returns `false` if there was none.
    pub fn undo(&mut self) -> Result<bool> {
        if !self.can_undo() {
            return Ok(false);
        }
        let steps = self.history.undo_steps();
        // A step made of many edits (a macro run) recalculates once.
        let pause = steps > 1 && self.calc.mode == CalcMode::Automatic;
        if pause {
            self.model.pause_evaluation();
        }
        let mut result = Ok(());
        for _ in 0..steps {
            if !self.model.can_undo() {
                break;
            }
            if let Err(e) = self.model.undo() {
                result = Err(anyhow!("undo: {e}"));
                break;
            }
        }
        if pause {
            self.model.resume_evaluation();
            self.model.kantor_evaluate_changes();
        }
        result?;
        self.history.undone();
        self.sync_pivot_grids(true);
        Ok(true)
    }

    /// Redo the last undone edit (recalculates). Returns `false` if there was none.
    pub fn redo(&mut self) -> Result<bool> {
        if !self.can_redo() {
            return Ok(false);
        }
        let steps = self.history.redo_steps();
        let pause = steps > 1 && self.calc.mode == CalcMode::Automatic;
        if pause {
            self.model.pause_evaluation();
        }
        let mut result = Ok(());
        for _ in 0..steps {
            if !self.model.can_redo() {
                break;
            }
            if let Err(e) = self.model.redo() {
                result = Err(anyhow!("redo: {e}"));
                break;
            }
        }
        if pause {
            self.model.resume_evaluation();
            self.model.kantor_evaluate_changes();
        }
        result?;
        self.history.redone();
        self.sync_pivot_grids(true);
        Ok(true)
    }

    /// File name for window titles, e.g. `budget.xlsx`, `data.ods` or `Untitled.xlsx`.
    pub fn title(&self) -> String {
        self.origin
            .path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled.xlsx".to_owned())
    }

    /// Save to the current path.
    pub fn save(&mut self) -> Result<()> {
        let path = self
            .path
            .clone()
            .context("workbook has no path yet; use save_as")?;
        self.save_as(path)
    }

    /// Save to `path` atomically (write a temp file, then rename), so a crash
    /// mid-save never destroys the previous file. The format follows the
    /// extension:
    /// * `.xlsx` / `.xlsm`: the whole workbook.
    /// * `.csv` / `.tsv`: **only the active sheet's displayed values**
    ///   ([`Workbook::active_sheet`]); formulas, formats and other sheets are not
    ///   written. `.tsv` uses tab; `.csv` keeps the delimiter the file was opened
    ///   with (else `,`). Use [`Workbook::sheets_lost_in_csv`] to warn first.
    /// * anything else (including `.ods` / `.xls`) is refused.
    ///
    /// For `.xlsx`, parts of the original `.xlsx` that IronCalc doesn't write
    /// (comments, custom properties, drawings, print setup...) are carried
    /// over; see [`Workbook::save_notes`] for what could not be.
    pub fn save_as(&mut self, path: impl AsRef<Path>) -> Result<()> {
        let saved = self.prepare_save(path)?.run()?;
        self.finish_save(saved);
        Ok(())
    }

    /// How many sheets a save to CSV would leave out (all but the active one).
    pub fn sheets_lost_in_csv(&self) -> usize {
        self.model
            .get_worksheets_properties()
            .len()
            .saturating_sub(1)
    }

    /// Names of all sheets, in order.
    pub fn sheet_names(&self) -> Vec<String> {
        self.model
            .get_worksheets_properties()
            .into_iter()
            .map(|p| p.name)
            .collect()
    }

    /// `(rows, cols)` spanned by data on `sheet`, counted from `A1`. Cached:
    /// working it out visits every cell of the sheet.
    pub fn used_size(&self, sheet: u32) -> (u32, u32) {
        if let Some(size) = self.cached(|c| c.used.get(&sheet).copied()) {
            return size;
        }
        let size = match self.model.get_model().workbook.worksheet(sheet) {
            Ok(ws) => {
                let d = ws.dimension();
                (d.max_row.max(0) as u32, d.max_column.max(0) as u32)
            }
            Err(_) => (0, 0),
        };
        self.cached(|c| c.used.insert(sheet, size));
        size
    }

    /// Identifies the workbook's current state (edits, undo/redo and
    /// recalculation change it), for callers that memoise answers.
    pub fn revision(&self) -> (u64, u64) {
        (self.history.current, self.calc.epoch)
    }

    /// Run `f` on the cache, emptied first if the workbook changed since.
    fn cached<R>(&self, f: impl FnOnce(&mut Cache) -> R) -> R {
        let mut cache = self.cache.borrow_mut();
        let key = self.revision();
        if cache.key != key {
            *cache = Cache {
                key,
                ..Cache::default()
            };
        }
        f(&mut cache)
    }

    /// Cells of `sheet` that have content, `(row, col)` in reading order
    /// (row by row). Cells that only carry a style are left out.
    pub fn filled_cells(&self, sheet: u32) -> Vec<(u32, u32)> {
        let Ok(ws) = self.model.get_model().workbook.worksheet(sheet) else {
            return Vec::new();
        };
        let mut cells: Vec<(u32, u32)> = ws
            .sheet_data
            .cells()
            .filter(|(row, col, cell)| *row >= 1 && *col >= 1 && self.has_input(cell))
            .map(|(row, col, _)| (row as u32 - 1, col as u32 - 1))
            .collect();
        cells.sort_unstable();
        cells
    }

    /// The columns of `row` whose cells show something (a value, a formula's
    /// result, an array's spilled value; empty text from a formula counts,
    /// as in Excel), in ascending order: what stops text overflowing into
    /// its neighbours. Cells that only carry a style are left out.
    pub fn content_columns_in_row(&self, sheet: u32, row: u32) -> Vec<u32> {
        let Ok(ws) = self.model.get_model().workbook.worksheet(sheet) else {
            return Vec::new();
        };
        ws.sheet_data
            .cells_in_row(row as i32 + 1)
            .into_iter()
            .filter(|(col, cell)| *col >= 1 && !matches!(**cell, Cell::EmptyCell { .. }))
            .map(|(col, _)| col as u32 - 1)
            .collect()
    }

    /// The cells of `sheet` holding typed text (not formulas, numbers,
    /// dates or booleans), with their text, in reading order: what
    /// Spelling checks.
    pub fn text_cells(&self, sheet: u32) -> Vec<(u32, u32, String)> {
        let model = self.model.get_model();
        let Ok(ws) = model.workbook.worksheet(sheet) else {
            return Vec::new();
        };
        let strings = &model.workbook.shared_strings;
        let mut cells: Vec<(u32, u32, String)> = ws
            .sheet_data
            .cells()
            .filter(|(row, col, _)| *row >= 1 && *col >= 1)
            .filter_map(|(row, col, cell)| match *cell {
                Cell::SharedString { si, .. } => strings
                    .get(si as usize)
                    .filter(|s| !s.is_empty())
                    .map(|s| (row as u32 - 1, col as u32 - 1, s.clone())),
                _ => None,
            })
            .collect();
        cells.sort_unstable_by_key(|c| (c.0, c.1));
        cells
    }

    /// Whether `cell` has something typed in (a value or a formula; not just
    /// a style or a spilled value). Cheaper than `input` (no formula text).
    fn has_input(&self, cell: &Cell) -> bool {
        match cell {
            Cell::EmptyCell { .. } | Cell::SpillCell { .. } => false,
            Cell::SharedString { si, .. } => self
                .model
                .get_model()
                .workbook
                .shared_strings
                .get(*si as usize)
                .is_some_and(|s| !s.is_empty()),
            _ => true,
        }
    }

    /// The value as displayed in the grid (number formats applied, as
    /// Excel shows them). Blank for a formula still waiting for a
    /// recalculation (see [`Workbook::is_pending`]).
    pub fn display_value(&self, sheet: u32, row: u32, col: u32) -> String {
        self.display(sheet, row, col).text
    }

    /// [`Self::display_value`] with the colour (`[Red]`) and repeat fill
    /// (`* `) its number format asks for.
    pub fn display(&self, sheet: u32, row: u32, col: u32) -> Display {
        if self.calc.mode == CalcMode::Manual && self.is_pending(sheet, row, col) {
            return Display::default();
        }
        let fmt = self.number_format_by_index(self.style_index(sheet, row, col));
        numfmt::display_cell(
            self.model.get_model(),
            sheet,
            row as i32 + 1,
            col as i32 + 1,
            &fmt,
        )
    }

    /// The number a cell shows (a formula's numeric result counts) and
    /// whether its number format shows a date or time (mail merge's `\#`
    /// and `\@` pictures). `None` for text, booleans, errors and blanks.
    pub fn number_at(&self, sheet: u32, row: u32, col: u32) -> Option<(f64, bool)> {
        if self.value_kind(sheet, row, col) != ValueKind::Number {
            return None;
        }
        let model = self.model.get_model();
        let ironcalc_base::cell::CellValue::Number(n) = model
            .get_cell_value_by_index(sheet, row as i32 + 1, col as i32 + 1)
            .ok()?
        else {
            return None;
        };
        let date = self
            .number_format_by_index(self.style_index(sheet, row, col))
            .is_date();
        Some((n, date))
    }

    /// What the user typed: the formula (`=SUM(A1:A3)`) or the raw value.
    pub fn input(&self, sheet: u32, row: u32, col: u32) -> String {
        if let Some(text) = self.time_input(sheet, row as i32 + 1, col as i32 + 1) {
            return text;
        }
        self.model
            .get_cell_content(sheet, row as i32 + 1, col as i32 + 1)
            .unwrap_or_default()
    }

    /// [`Self::input`] as the formula bar and cell editor show it: a typed
    /// number with the display locale's decimal separator (`1234,5` in
    /// Indonesian), so pressing Enter stores the same value again (see
    /// [`delocalize_typed`]). Formulas stay as they are.
    pub fn input_for_editing(&self, sheet: u32, row: u32, col: u32) -> String {
        let input = self.input(sheet, row, col);
        let dec = kantor_numfmt::display_locale().decimal();
        if dec == '.' || !input.contains('.') || input.starts_with('=') {
            return input;
        }
        let number = matches!(
            self.model
                .get_cell_type(sheet, row as i32 + 1, col as i32 + 1),
            Ok(ironcalc_base::types::CellType::Number)
        );
        let plain = input
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'E' | 'e' | '%'));
        if number && plain {
            input.replace('.', dec.encode_utf8(&mut [0; 4]))
        } else {
            input
        }
    }

    /// A value whose format shows a date or a time, as Excel's formula bar
    /// shows it (`9:30:00 AM`, `12/15/2026`, `11/16/2026 2:05:00 PM`;
    /// `15/12/2026`, `16/11/2026 14:05:00` in Indonesian), so editing and
    /// pressing Enter gives the same value. A date whose format writes the
    /// month as a name (`d mmmm yyyy`, `d-mmm-yy`, `mmmm d, yyyy`) shows
    /// the whole date with the month's name in the interface language
    /// (`15 Desember 2026`; `15 December 2026` or `December 15, 2026` in
    /// English, following the format's order); any other date shows as the
    /// input locale's short date.
    fn time_input(&self, sheet: u32, row: i32, col: i32) -> Option<String> {
        let model = self.model.get_model();
        let cell = model.workbook.worksheet(sheet).ok()?.cell(row, col)?;
        if cell.get_formula().is_some() {
            return None;
        }
        let ironcalc_base::cell::CellValue::Number(n) =
            cell.value(&model.workbook.shared_strings, numfmt::language())
        else {
            return None;
        };
        let code = numfmt::compile(model, cell.get_style());
        // A date format on a number under 1 (no calendar day) keeps the
        // engine's text.
        if !code.is_date() || n < 0.0 || (n < 1.0 && matches!(code.date_shape(n), Some((_, false))))
        {
            return None;
        }
        let id = INPUT_ID.load(std::sync::atomic::Ordering::Relaxed);
        // Month names in the interface language when the format writes
        // them; the input parser reads both forms back.
        let (date, time) = match (id, code.month_name_first(n)) {
            (true, Some(_)) => ("d mmmm yyyy", "h:mm:ss"),
            (true, None) => ("dd/mm/yyyy", "h:mm:ss"),
            (false, Some(true)) => ("mmmm d, yyyy", "h:mm:ss AM/PM"),
            (false, Some(false)) => ("d mmmm yyyy", "h:mm:ss AM/PM"),
            (false, None) => ("m/d/yyyy", "h:mm:ss AM/PM"),
        };
        let names = if id {
            kantor_numfmt::DisplayLocale::Indonesian
        } else {
            kantor_numfmt::DisplayLocale::EnUs
        };
        let shown = |f: &str| {
            kantor_numfmt::NumberFormat::parse(f)
                .display_number_in(n, kantor_numfmt::DateSystem::D1900, names)
                .text
        };
        let seconds = (n.fract() * 86_400.0).round();
        Some(if n < 1.0 {
            shown(time)
        } else if seconds == 0.0 || seconds == 86_400.0 {
            shown(date)
        } else {
            shown(&format!("{date} {time}"))
        })
    }

    /// Set a cell from user input (value or `=formula`) and recalculate.
    pub fn set_input(&mut self, sheet: u32, row: u32, col: u32, value: &str) -> Result<()> {
        if row >= MAX_ROWS || col >= MAX_COLS {
            bail!("cell out of range");
        }
        // A value typed just under a table extends it (Excel's AutoCorrect
        // "include new rows"), with its calculated columns.
        if let Some(t) = self.table_growth(sheet, row, col, value) {
            return self.grow_table(sheet, t, row, col, value);
        }
        // A table's header cell names its column: renaming it renames the
        // column and the references to it.
        if let Some(t) = self.table_at(sheet, row, col)
            && t.header_row() == Some(row)
        {
            return self.edit_table_header(sheet, &t, row, col, value);
        }
        self.model
            .set_user_input(sheet, row as i32 + 1, col as i32 + 1, value)
            .map_err(|e| anyhow!("{e}"))?;
        self.history.edited();
        Ok(())
    }

    /// Set many cells from user input, as one undo step (Replace All).
    /// Recalculates once at the end. Stops at the first error; the cells
    /// set until then still undo as one step.
    pub fn set_inputs(&mut self, sheet: u32, cells: &[(u32, u32, String)]) -> Result<()> {
        if cells.is_empty() {
            return Ok(());
        }
        self.model.pause_evaluation();
        let mut done = 0;
        let mut result = Ok(());
        for (row, col, value) in cells {
            if *row >= MAX_ROWS || *col >= MAX_COLS {
                result = Err(anyhow!("cell out of range"));
                break;
            }
            if let Err(e) =
                self.model
                    .set_user_input(sheet, *row as i32 + 1, *col as i32 + 1, value)
            {
                result = Err(anyhow!("{e}"));
                break;
            }
            done += 1;
        }
        if self.calc.mode == CalcMode::Automatic {
            self.model.resume_evaluation();
            self.model.kantor_evaluate_changes();
        }
        if done > 0 {
            self.history.edited_steps(done);
        }
        result
    }

    /// The inputs of `range` (formulas as typed) as tab-separated text, the
    /// way spreadsheets copy cells to the clipboard.
    pub fn range_tsv(&self, sheet: u32, range: CellRange) -> String {
        let rows: Vec<Vec<String>> = (range.top..=range.bottom)
            .map(|row| {
                (range.left..=range.right)
                    .map(|col| self.input(sheet, row, col))
                    .collect()
            })
            .collect();
        tsv::format(&rows)
    }

    /// Clear the contents of `range` (styles stay), as one undo step.
    pub fn clear_range(&mut self, sheet: u32, range: CellRange) -> Result<()> {
        if range.bottom >= MAX_ROWS || range.right >= MAX_COLS {
            bail!("range out of bounds");
        }
        self.model
            .range_clear_contents(&range.area(sheet))
            .map_err(|e| anyhow!("{e}"))?;
        self.history.edited();
        Ok(())
    }

    /// Paste tab-separated text with its top-left cell at `(row, col)`, as one
    /// undo step. Each cell is taken as user input, so `=formulas` stay
    /// formulas (their references are not shifted). Short rows are padded with
    /// empty cells, so the whole pasted rectangle is replaced. Returns the
    /// pasted range, or `None` if the text had no cells.
    pub fn paste_tsv(
        &mut self,
        sheet: u32,
        row: u32,
        col: u32,
        text: &str,
    ) -> Result<Option<CellRange>> {
        let rows = tsv::parse(text);
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        if rows.is_empty() || width == 0 {
            return Ok(None);
        }
        let range = CellRange {
            top: row,
            left: col,
            bottom: row + rows.len() as u32 - 1,
            right: col + width as u32 - 1,
        };
        if range.bottom >= MAX_ROWS || range.right >= MAX_COLS {
            bail!(
                "pasting {} × {} cells at {} goes past the sheet's edge",
                rows.len(),
                width,
                cell_name(row, col)
            );
        }
        // IronCalc parses this back with a strict reader; see `format_rect_quoted`.
        let csv = tsv::format_rect_quoted(&rows, width);
        // `paste_csv_string` ends by selecting the pasted range in IronCalc's
        // own view state, which fails (after recording the history entry) if
        // that view's sheet and cell are elsewhere. Point the view at the
        // target first.
        self.model
            .set_selected_sheet(sheet)
            .and_then(|()| self.model.set_selected_cell(row as i32 + 1, col as i32 + 1))
            .map_err(|e| anyhow!("{e}"))?;
        self.model
            .paste_csv_string(&range.area(sheet), &csv)
            .map_err(|e| anyhow!("{e}"))?;
        self.history.edited();
        Ok(Some(range))
    }
}

/// A rectangle of cells, 0-based and inclusive (`top..=bottom`, `left..=right`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRange {
    pub top: u32,
    pub left: u32,
    pub bottom: u32,
    pub right: u32,
}

impl CellRange {
    /// The range spanned by two corner cells `(row, col)`, in either order.
    pub fn from_corners(a: (u32, u32), b: (u32, u32)) -> Self {
        Self {
            top: a.0.min(b.0),
            left: a.1.min(b.1),
            bottom: a.0.max(b.0),
            right: a.1.max(b.1),
        }
    }

    /// Whether the two ranges share a cell.
    pub fn intersects(&self, other: &CellRange) -> bool {
        self.left <= other.right
            && other.left <= self.right
            && self.top <= other.bottom
            && other.top <= self.bottom
    }

    pub fn contains(&self, row: u32, col: u32) -> bool {
        (self.top..=self.bottom).contains(&row) && (self.left..=self.right).contains(&col)
    }

    pub fn is_single(&self) -> bool {
        self.top == self.bottom && self.left == self.right
    }

    /// Whole columns `left..=right` (every row).
    pub fn columns(left: u32, right: u32) -> Self {
        Self::from_corners((0, left), (MAX_ROWS - 1, right))
    }

    /// Whole rows `top..=bottom` (every column).
    pub fn rows(top: u32, bottom: u32) -> Self {
        Self::from_corners((top, 0), (bottom, MAX_COLS - 1))
    }

    /// The whole sheet.
    pub fn all() -> Self {
        Self::from_corners((0, 0), (MAX_ROWS - 1, MAX_COLS - 1))
    }

    /// Spans every row (one or more whole columns).
    pub fn is_whole_columns(&self) -> bool {
        self.top == 0 && self.bottom == MAX_ROWS - 1
    }

    /// Spans every column (one or more whole rows).
    pub fn is_whole_rows(&self) -> bool {
        self.left == 0 && self.right == MAX_COLS - 1
    }

    pub fn rows_count(&self) -> u32 {
        self.bottom - self.top + 1
    }

    pub fn cols_count(&self) -> u32 {
        self.right - self.left + 1
    }

    /// The part of the range inside the first `rows` × `cols` cells, if any
    /// (to keep whole-column selections to the used area).
    pub fn clip(&self, rows: u32, cols: u32) -> Option<Self> {
        (self.top < rows && self.left < cols).then(|| Self {
            bottom: self.bottom.min(rows - 1),
            right: self.right.min(cols - 1),
            ..*self
        })
    }

    /// `A1` for one cell, `A1:C4` for a range, `B:D` for whole columns and
    /// `2:5` for whole rows, like Excel's name box.
    pub fn name(&self) -> String {
        let start = cell_name(self.top, self.left);
        if self.is_single() {
            start
        } else if self.is_whole_columns() && !self.is_whole_rows() {
            format!("{}:{}", column_name(self.left), column_name(self.right))
        } else if self.is_whole_rows() && !self.is_whole_columns() {
            format!("{}:{}", self.top + 1, self.bottom + 1)
        } else {
            format!("{start}:{}", cell_name(self.bottom, self.right))
        }
    }

    pub(crate) fn area(&self, sheet: u32) -> Area {
        Area {
            sheet,
            row: self.top as i32 + 1,
            column: self.left as i32 + 1,
            width: (self.right - self.left) as i32 + 1,
            height: (self.bottom - self.top) as i32 + 1,
        }
    }
}

impl Workbook {
    /// The package last opened or saved (`None`: none, or it can't be read
    /// any more).
    pub(crate) fn origin_bytes(&self) -> Option<Cow<'_, [u8]>> {
        self.origin.xlsx.as_ref()?.bytes().ok()
    }
}

impl Workbook {
    /// The `sheetId` of the sheet at index `sheet`.
    pub fn sheet_id(&self, sheet: u32) -> u32 {
        self.model
            .get_model()
            .workbook
            .worksheets
            .get(sheet as usize)
            .map_or(u32::MAX, |w| w.sheet_id)
    }

    /// Each sheet's tab colour as `<tabColor>` attributes, by `sheetId`.
    fn tab_colors(&self) -> preserve::TabColors {
        self.model
            .get_model()
            .workbook
            .worksheets
            .iter()
            .map(|ws| {
                let attrs = match &ws.color {
                    Color::Rgb(hex) => hex
                        .strip_prefix('#')
                        .filter(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()))
                        .map(|h| format!("rgb=\"FF{}\"", h.to_ascii_uppercase())),
                    Color::Theme(slot, tint) if *tint == 0.0 => Some(format!("theme=\"{slot}\"")),
                    Color::Theme(slot, tint) => Some(format!("theme=\"{slot}\" tint=\"{tint}\"")),
                    Color::None => None,
                };
                (ws.sheet_id, attrs)
            })
            .collect()
    }
}

/// Calculation: mode and staleness.
impl Workbook {
    pub fn calc_mode(&self) -> CalcMode {
        self.calc.mode
    }

    /// Switch between automatic and manual calculation. Doesn't recalculate:
    /// after switching to automatic, [`Workbook::needs_recalc`] says whether
    /// a recalculation is due.
    pub fn set_calc_mode(&mut self, mode: CalcMode) {
        if self.calc.mode == CalcMode::Automatic && mode == CalcMode::Manual && !self.calc.stale {
            // Automatic mode kept every value up to date so far.
            self.calc.fresh = self.history.current;
        }
        if self.calc.mode == CalcMode::Manual && mode == CalcMode::Automatic {
            self.calc.stale = self.history.current != self.calc.fresh;
        }
        self.calc.mode = mode;
        match mode {
            CalcMode::Automatic => self.model.resume_evaluation(),
            CalcMode::Manual => self.model.pause_evaluation(),
        }
    }

    /// Formula cells the workbook had when it was opened.
    pub fn formula_count(&self) -> usize {
        self.calc.formulas
    }

    /// Whether formula values may be out of date: edits were made since the
    /// last recalculation (always `false` in automatic mode once calculated).
    pub fn needs_recalc(&self) -> bool {
        match self.calc.mode {
            CalcMode::Automatic => self.calc.stale,
            CalcMode::Manual => self.history.current != self.calc.fresh,
        }
    }

    /// Recalculate every formula. Slow for big workbooks (minutes): a UI
    /// should move the workbook to another thread for it (it is `Send`).
    pub fn recalculate(&mut self) {
        self.model.evaluate();
        self.calc.fresh = self.history.current;
        self.calc.stale = false;
        self.calc.epoch += 1;
    }

    /// A formula entered in manual mode that has no value yet.
    pub fn is_pending(&self, sheet: u32, row: u32, col: u32) -> bool {
        let Ok(ws) = self.model.get_model().workbook.worksheet(sheet) else {
            return false;
        };
        matches!(
            ws.cell(row as i32 + 1, col as i32 + 1).as_deref(),
            Some(
                Cell::CellFormula {
                    v: FormulaValue::Unevaluated,
                    ..
                } | Cell::ArrayFormula {
                    v: FormulaValue::Unevaluated,
                    ..
                }
            )
        )
    }

    /// What an `.xlsx` save reads from the workbook besides its cells.
    /// `pending`: formulas without a value (manual calculation).
    fn xlsx_parts(&self, pending: bool) -> XlsxParts {
        let layout = self.history.layout();
        XlsxParts {
            pivots: self.pivot_save(),
            tabs: self.tab_colors(),
            // Values left stale by manual calculation: Excel recalculates.
            full_calc: self.needs_recalc() || pending,
            moves: self.origin.xlsx_layout.moves_to(&layout),
            drawings: self.drawings.save_edits(
                &self.history.drawing_edits(),
                &layout,
                &self.edits().shape_texts,
                &self.touched.shape_texts,
            ),
            patches: {
                let mut p = preserve::Patches::default();
                self.print_patches(&mut p);
                self.pane_patches(&mut p);
                self.view_patches(&mut p);
                self.table_patches(&mut p);
                self.cf_patches(&mut p);
                self.validation_patches(&mut p);
                self.sparkline_patches(&mut p);
                self.chart_patches(&mut p);
                self.file_chart_patches(&mut p);
                self.note_patches(&mut p);
                self.chart_sheet_tab_patches(&mut p);
                self.chart_sheet_zoom_patches(&mut p);
                self.table_style_patches(&mut p);
                self.shape_picture_patches(&mut p);
                p
            },
            chart_sheets: self.chart_sheet_plans(),
            pictures: self.cell_pictures(),
            slicers: self.slicer_plan(),
            // A save as `.xlsx` drops them (see `prepare_save`).
            keep_macros: true,
            macro_enabled: false,
            scripts: self.scripts.clone(),
            pls_models: self.pls_models.clone(),
            stats_output: self.stats_output.clone(),
            vba: self.vba_save(),
        }
    }
}

/// Whether any formula cell has no value yet.
fn any_unevaluated(workbook: &ironcalc_base::types::Workbook) -> bool {
    workbook.worksheets.iter().any(|ws| {
        ws.sheet_data.cells().any(|(_, _, cell)| {
            matches!(
                *cell,
                Cell::CellFormula {
                    v: FormulaValue::Unevaluated,
                    ..
                } | Cell::ArrayFormula {
                    v: FormulaValue::Unevaluated,
                    ..
                }
            )
        })
    })
}

/// See [`Workbook::xlsx_parts`].
struct XlsxParts {
    pivots: preserve::PivotSave,
    tabs: preserve::TabColors,
    full_calc: bool,
    moves: shift::Moves,
    drawings: HashMap<u32, Vec<drawing::SaveEdit>>,
    patches: preserve::Patches,
    chart_sheets: Option<Vec<preserve::ChartSheetPlan>>,
    /// The pictures cells show (saved as rich values).
    pictures: Vec<preserve::CellPicture>,
    slicers: preserve::SlicerPlan,
    /// Keep the original's macros (a save as `.xlsm`, a recovery copy).
    keep_macros: bool,
    /// A macro-enabled workbook (a save as `.xlsm`).
    macro_enabled: bool,
    /// The scripts set in Kantor (`None`: the original's are carried).
    scripts: Option<Vec<scripts::Script>>,
    /// The PLS-SEM models set in Kantor (`None`: the original's are carried).
    pls_models: Option<Vec<pls_models::PlsModel>>,
    /// The statistics output set in Kantor (`None`: the original's is
    /// carried; empty: none).
    stats_output: Option<String>,
    /// The VBA project edited in Kantor (`None`: the original's is carried).
    vba: Option<preserve::VbaSave>,
}

/// IronCalc's `.xlsx` of `model`, with the parts of `original` it doesn't
/// write carried over (see the `preserve` module).
fn build_xlsx(
    model: &Model,
    original: Option<&[u8]>,
    parts: &XlsxParts,
) -> Result<preserve::Finished> {
    let written = save_xlsx_to_writer(model, Cursor::new(Vec::new()))
        .map_err(|e| anyhow!("writing xlsx: {e}"))?
        .into_inner();
    let cell_text = |sheet_id: u32, row: u32, col: u32| {
        model
            .workbook
            .worksheets
            .iter()
            .position(|w| w.sheet_id == sheet_id)
            .and_then(|i| {
                model
                    .get_formatted_cell_value(i as u32, row as i32 + 1, col as i32 + 1)
                    .ok()
            })
            .unwrap_or_default()
    };
    let table_now = |name: &str| {
        let t = ironcalc_base::kantor_tables::find_table_pub(&model.workbook.tables, name)?;
        let sheet_id = model
            .workbook
            .worksheets
            .iter()
            .find(|w| w.name == t.sheet_name)?
            .sheet_id;
        Some(preserve::TableNow {
            sheet_id,
            reference: t.reference.clone(),
            auto_filter: t.kantor_auto_filter.clone(),
            totals_rows: t.totals_row_count,
            columns: t.columns.iter().map(|c| (c.id, c.name.clone())).collect(),
        })
    };
    let ctx = preserve::Context {
        pivots: &parts.pivots,
        tabs: &parts.tabs,
        full_calc: parts.full_calc,
        moves: &parts.moves,
        cell_text: &cell_text,
        tables: &table_now,
        drawings: &parts.drawings,
        patches: &parts.patches,
        chart_sheets: parts.chart_sheets.as_deref(),
        pictures: &parts.pictures,
        slicers: &parts.slicers,
        keep_macros: parts.keep_macros,
        macro_enabled: parts.macro_enabled,
        scripts: parts.scripts.as_deref(),
        pls_models: parts.pls_models.as_deref(),
        stats_output: parts.stats_output.as_deref(),
        vba: parts.vba.as_ref(),
    };
    Ok(preserve::finish(written, original, &ctx))
}

/// Per-sheet view settings Kantor keeps (by `sheetId`).
#[derive(Default)]
struct SheetViews {
    /// Sheets in Page Break Preview.
    break_preview: std::collections::HashSet<u32>,
    /// Sheets whose view was changed (written on save even when Normal).
    set: std::collections::HashSet<u32>,
    /// Each sheet view's zooms (from the file, then as set).
    zoom: HashMap<u32, grid::SheetZoom>,
}

/// What an `.xlsx` has besides what IronCalc reads, for showing and saving it.
#[derive(Default)]
struct Extras {
    validation: validation::Validations,
    sparklines: sparkline::Sparklines,
    drawings: drawing::Drawings,
    prints: print::Prints,
    pivots: pivot::Pivots,
    /// Top-left cells of frozen panes (`grid::read_panes`).
    panes: HashMap<u32, (u32, u32)>,
    /// Sheets in Page Break Preview and zooms (`grid::read_views`).
    views: grid::ReadViews,
    /// Notes' shown state, boxes and formatted text (`preserve::note_extras`).
    note_extras: HashMap<(u32, u32, u32), notes::NoteExtra>,
    /// Excel 2010 conditional format extras (`cf_x14`).
    cf_x14: cf_x14::CfX14,
    /// Pictures Excel saved for IMAGE cells, by `(sheetId, row, col)`.
    pictures: HashMap<(u32, u32, u32), preserve::RichPicture>,
    /// The package has a VBA project (macros).
    macros: bool,
}

impl Extras {
    fn read(bytes: &[u8]) -> Self {
        // Every sheet's XML without its cells, inflated once for all readers.
        let skeletons = preserve::worksheet_skeletons(bytes);
        Extras {
            validation: validation::Validations::read(&skeletons),
            sparklines: sparkline::Sparklines::read(&skeletons),
            drawings: drawing::Drawings::read(bytes),
            prints: print::Prints::read(bytes, &skeletons),
            pivots: pivot::Pivots::read(bytes),
            panes: grid::read_panes(&skeletons),
            views: grid::read_views(&skeletons),
            note_extras: preserve::note_extras(bytes),
            cf_x14: cf_x14::read(&skeletons),
            pictures: preserve::rich_pictures(bytes),
            macros: preserve::has_macros(bytes),
        }
    }
}

/// Formula cells in all sheets (one pass over the cells, no evaluation).
fn count_formulas(model: &Model) -> usize {
    model
        .workbook
        .worksheets
        .iter()
        .map(|ws| {
            ws.sheet_data
                .cells()
                .filter(|(_, _, cell)| {
                    matches!(**cell, Cell::CellFormula { .. } | Cell::ArrayFormula { .. })
                })
                .count()
        })
        .sum()
}

/// Load an `.xlsx`, keeping what part preservation needs: the bytes for small
/// files (read once, so the model and the kept bytes are the same file), the
/// path and its size/mtime for large ones. Also says whether the workbook asks
/// to be recalculated when opened (`fullCalcOnLoad`).
/// `strict` is the Transitional package of a Strict file (always kept in
/// memory: it isn't the file on disk).
fn open_xlsx(path: &Path, strict: Option<Vec<u8>>) -> Result<(Model<'static>, XlsxSource, bool)> {
    let meta = fs::metadata(path).with_context(|| format!("opening {}", path.display()))?;
    if strict.is_some() || meta.len() <= KEEP_IN_MEMORY {
        let bytes = match strict {
            Some(bytes) => bytes,
            None => fs::read(path).with_context(|| format!("opening {}", path.display()))?,
        };
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let workbook = load_from_xlsx_bytes(&bytes, &name, LOCALE, TIMEZONE)
            .map_err(|e| anyhow!("opening {}: {e}", path.display()))?;
        let model = Model::from_workbook(workbook, LANGUAGE)
            .map_err(|e| anyhow!("opening {}: {e}", path.display()))?;
        let full_calc = preserve::asks_full_calc(Cursor::new(&bytes[..]));
        Ok((model, XlsxSource::Bytes(bytes), full_calc))
    } else {
        let name = path.to_str().context("path is not valid UTF-8")?;
        let model = load_from_xlsx(name, LOCALE, TIMEZONE, LANGUAGE)
            .map_err(|e| anyhow!("opening {}: {e}", path.display()))?;
        let full_calc = fs::File::open(path).is_ok_and(preserve::asks_full_calc);
        Ok((model, XlsxSource::file(path, &meta), full_calc))
    }
}

/// Write a file via a temp file in the same directory and a rename. The new
/// file gets the old one's permissions; a read-only file is refused (the
/// rename would replace it anyway).
fn write_atomic(path: &Path, write: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path.file_name().context("save path has no file name")?;
    let old = fs::metadata(path).ok();
    if old.as_ref().is_some_and(|m| m.permissions().readonly()) {
        bail!("{} is read-only", path.display());
    }
    let tmp = dir.join(format!(".{}.kantor-tmp", file_name.to_string_lossy()));
    let mut write = Some(write);
    let result = (|| {
        let mut file = match fs::File::create(&tmp) {
            Ok(f) => f,
            // Sandbox: only the workbook itself may be written (kantor_core::fsx).
            Err(e) if kantor_core::fsx::no_folder_access(&e) => {
                let mut file = fs::File::create(path)
                    .with_context(|| format!("writing {}", path.display()))?;
                let write = write.take().context("written twice")?;
                write(&mut file).with_context(|| format!("writing {}", path.display()))?;
                return file
                    .sync_all()
                    .with_context(|| format!("writing {}", path.display()));
            }
            Err(e) => return Err(e).with_context(|| format!("writing {}", path.display())),
        };
        let write = write.take().context("written twice")?;
        write(&mut file).with_context(|| format!("writing {}", path.display()))?;
        file.sync_all()
            .with_context(|| format!("writing {}", path.display()))?;
        if let Some(old) = &old {
            fs::set_permissions(&tmp, old.permissions())
                .with_context(|| format!("writing {}", path.display()))?;
        }
        fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// `0 -> "A"`, `25 -> "Z"`, `26 -> "AA"`.
/// A sheet name as a reference writes it (quoted when it needs to be).
pub fn quote_sheet_name(name: &str) -> String {
    print::quote_sheet(name)
}

pub fn column_name(col: u32) -> String {
    number_to_column(col as i32 + 1).unwrap_or_default()
}

/// `(0, 0) -> "A1"`.
pub fn cell_name(row: u32, col: u32) -> String {
    format!("{}{}", column_name(col), row + 1)
}

/// The package as IronCalc and the readers here read it, when that isn't
/// the file as it is: a Strict Open XML package (ISO/IEC 29500 Strict, its
/// main part related with a `purl.oclc.org` type) as Transitional, and a
/// package whose workbook, styles or shared strings aren't at Excel's part
/// names (or whose names use backslashes) moved there. `None` for any other
/// file.
fn strict_as_transitional(path: &Path) -> Result<Option<Vec<u8>>> {
    let Ok(file) = fs::File::open(path) else {
        return Ok(None);
    };
    let mut file = std::io::BufReader::new(file);
    let strict = kantor_ooxml::is_strict_package(&mut file);
    let layout = file.rewind().is_ok() && kantor_ooxml::needs_spreadsheet_layout(&mut file);
    if !strict && !layout {
        return Ok(None);
    }
    let read = || -> Result<Option<Vec<u8>>> {
        let mut bytes = fs::read(path)?;
        if strict {
            bytes = kantor_ooxml::to_transitional(&bytes)?;
        }
        if layout && let Some(moved) = kantor_ooxml::spreadsheet_layout(&bytes)? {
            bytes = moved;
        }
        Ok(Some(bytes))
    };
    read().with_context(|| format!("opening {}", path.display()))
}

/// A decrypted package as [`strict_as_transitional`] would give it: always
/// the bytes (there is no file to read them from).
fn transitional(mut bytes: Vec<u8>) -> Result<Vec<u8>> {
    let strict = kantor_ooxml::is_strict_package(Cursor::new(&bytes[..]));
    let layout = kantor_ooxml::needs_spreadsheet_layout(Cursor::new(&bytes[..]));
    if strict {
        bytes = kantor_ooxml::to_transitional(&bytes)?;
    }
    if layout && let Some(moved) = kantor_ooxml::spreadsheet_layout(&bytes)? {
        bytes = moved;
    }
    Ok(bytes)
}

/// Run a file reader, turning a panic in it (a parser that didn't expect
/// what a damaged or unusual file holds) into an error: the file can't be
/// opened, and Kantor keeps running.
fn no_panic<T>(path: &Path, read: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or_else(|p| {
        let msg = p
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| p.downcast_ref::<&str>().copied())
            .unwrap_or("unknown error");
        Err(anyhow!(
            "{} could not be read (the reader stopped: {msg})",
            path.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn text_cells_are_typed_text_only() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_input(0, 3, 0, "Teh end").unwrap();
        wb.set_input(0, 0, 1, "12").unwrap();
        wb.set_input(0, 0, 0, "Hello wrld").unwrap();
        wb.set_input(0, 1, 0, "=\"formula text\"").unwrap();
        wb.set_input(0, 1, 1, "TRUE").unwrap();
        wb.set_input(0, 2, 0, "2026-11-14").unwrap();
        wb.set_input(0, 2, 1, "'123").unwrap();
        let cells = wb.text_cells(0);
        let got: Vec<(u32, u32, &str)> =
            cells.iter().map(|(r, c, t)| (*r, *c, t.as_str())).collect();
        assert_eq!(
            got,
            [(0, 0, "Hello wrld"), (2, 1, "123"), (3, 0, "Teh end")]
        );
        // The formula bar shows a quoted number with its quote.
        assert_eq!(wb.input(0, 2, 1), "'123");
    }

    #[test]
    fn set_inputs_undoes_as_one_step() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_input(0, 0, 0, "cat").unwrap();
        wb.set_input(0, 2, 1, "a cat").unwrap();
        assert_eq!(wb.filled_cells(0), vec![(0, 0), (2, 1)]);
        let cells = vec![(0, 0, "dog".to_owned()), (2, 1, "a dog".to_owned())];
        wb.set_inputs(0, &cells).unwrap();
        assert_eq!(wb.input(0, 2, 1), "a dog");
        assert!(wb.undo().unwrap());
        assert_eq!(wb.input(0, 0, 0), "cat");
        assert_eq!(wb.input(0, 2, 1), "a cat");
        assert!(wb.redo().unwrap());
        assert_eq!(wb.input(0, 0, 0), "dog");
        assert_eq!(wb.input(0, 2, 1), "a dog");
        // Undo all the way back to the first edit, one step at a time.
        assert!(wb.undo().unwrap());
        assert!(wb.undo().unwrap());
        assert_eq!(wb.input(0, 2, 1), "");
        assert_eq!(wb.input(0, 0, 0), "cat");
        assert!(wb.undo().unwrap());
        assert!(!wb.is_dirty());
    }

    #[test]
    fn names() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(25), "Z");
        assert_eq!(column_name(26), "AA");
        assert_eq!(cell_name(9, 1), "B10");
    }

    #[test]
    fn formulas_recalculate() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_input(0, 0, 0, "2").unwrap();
        wb.set_input(0, 0, 1, "=A1*3").unwrap();
        assert_eq!(wb.display_value(0, 0, 1), "6");
        assert_eq!(wb.input(0, 0, 1), "=A1*3");
        wb.set_input(0, 0, 0, "5").unwrap();
        assert_eq!(wb.display_value(0, 0, 1), "15");
        assert!(wb.is_dirty());
        assert_eq!(wb.used_size(0), (1, 2));
    }

    #[test]
    fn xlsx_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rt.xlsx");
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_input(0, 0, 0, "Item").unwrap();
        wb.set_input(0, 1, 0, "10").unwrap();
        wb.set_input(0, 2, 0, "32").unwrap();
        wb.set_input(0, 3, 0, "=SUM(A2:A3)").unwrap();
        wb.save_as(&path).unwrap();
        assert!(!wb.is_dirty());

        // Saving again over an existing file must work (atomic replace).
        wb.set_input(0, 1, 0, "11").unwrap();
        wb.save().unwrap();

        let back = Workbook::open(&path).unwrap();
        assert_eq!(back.display_value(0, 0, 0), "Item");
        assert_eq!(back.display_value(0, 3, 0), "43");
        assert_eq!(back.input(0, 3, 0), "=SUM(A2:A3)");
        assert_eq!(back.sheet_names(), vec!["Sheet1".to_owned()]);
        assert_eq!(back.title(), "rt.xlsx");
    }

    fn corpus(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/corpus/xlsx")
            .join(name)
    }

    fn zip_names(path: &Path) -> Vec<String> {
        let zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        let mut names: Vec<String> = zip
            .file_names()
            .map(|n| n.unwrap().into_owned())
            .filter(|n| !n.ends_with('/'))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn xlsx_extras_survive_edit_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rich.xlsx");
        fs::write(&path, preserve::rich_fixture("")).unwrap();
        let mut wb = Workbook::open(&path).unwrap();
        wb.set_input(0, 2, 0, "new").unwrap();
        wb.save().unwrap();
        assert_eq!(wb.save_notes(), &[] as &[String]);
        let bytes = fs::read(&path).unwrap();
        assert_eq!(package_problems(&bytes), Vec::<String>::new());
        let names = zip_names(&path);
        for p in [
            "docProps/custom.xml",
            "xl/comments1.xml",
            "xl/charts/chart1.xml",
        ] {
            assert!(names.iter().any(|n| n == p), "{p} dropped: {names:?}");
        }
        let sheet1 = preserve::parts_of(&bytes)["xl/worksheets/sheet1.xml"].clone();
        let sheet1 = String::from_utf8(sheet1).unwrap();
        // The tab colour comes from the model (IronCalc itself never writes it).
        assert!(
            sheet1.contains(r#"<sheetPr codeName="Sheet1"><tabColor rgb="FF00FF00"/><pageSetUpPr fitToPage="1"/></sheetPr>"#),
            "{sheet1}"
        );

        // Save As elsewhere, then save again: still everything.
        let other = dir.path().join("copy.xlsx");
        wb.save_as(&other).unwrap();
        wb.set_input(0, 3, 0, "again").unwrap();
        wb.save().unwrap();
        assert_eq!(zip_names(&other), names);
        let back = Workbook::open(&other).unwrap();
        assert_eq!(back.display_value(0, 3, 0), "again");
    }

    #[test]
    fn unknown_error_codes_are_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("multi.xlsx");
        let mut wb = Workbook::open(corpus("02_multi_sheet.xlsx")).unwrap();
        // Opening shows Excel's cached values; IronCalc's own come with a recalculation.
        wb.recalculate();
        // Q1 Summary!B6 is a 3-D reference (`SUM(Jan:Mar!B2:B4)`), worked out
        // as Excel does; B5 adds the same cells one by one.
        assert_eq!(wb.display_value(3, 5, 1), wb.display_value(3, 4, 1));
        // A formula IronCalc can't read evaluates to #ERROR!.
        wb.set_input(3, 7, 1, "=1+*2").unwrap();
        assert_eq!(wb.display_value(3, 7, 1), "#ERROR!");
        wb.save_as(&path).unwrap();
        let parts = preserve::parts_of(&fs::read(&path).unwrap());
        assert!(
            parts
                .values()
                .all(|p| !String::from_utf8_lossy(p).contains("#ERROR!"))
        );
        let workbook = String::from_utf8(parts["xl/workbook.xml"].clone()).unwrap();
        assert!(workbook.contains(r#"<calcPr fullCalcOnLoad="1"/>"#));
        assert!(wb.save_notes().iter().any(|n| n.contains("error value")));
        // Every sheet is readable by a strict reader.
        let mut xlsx: calamine::Xlsx<_> = calamine::open_workbook(&path).unwrap();
        use calamine::Reader as _;
        for name in xlsx.sheet_names() {
            xlsx.worksheet_range(&name)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        // And the formula is still there.
        let back = Workbook::open(&path).unwrap();
        let q1 = back
            .sheet_names()
            .iter()
            .position(|n| n == "Q1 Summary")
            .unwrap();
        assert_eq!(back.input(q1 as u32, 5, 1), wb.input(q1 as u32, 5, 1));
    }

    #[test]
    fn changed_source_is_not_mixed_in() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.xlsx");
        fs::write(&path, preserve::rich_fixture("")).unwrap();
        let meta = fs::metadata(&path).unwrap();
        let source = XlsxSource::file(&path, &meta);
        assert!(source.bytes().is_ok());
        fs::write(&path, b"something else entirely").unwrap();
        assert!(source.bytes().unwrap_err().contains("changed on disk"));
        fs::remove_file(&path).unwrap();
        assert!(source.bytes().is_err());

        // A workbook whose large source vanished still saves, without extras.
        let mut wb = Workbook::open(corpus("12_comments_links_props.xlsx")).unwrap();
        wb.origin.xlsx = Some(source);
        let out = dir.path().join("out.xlsx");
        wb.save_as(&out).unwrap();
        assert!(wb.save_notes()[0].contains("not kept"));
        assert!(!zip_names(&out).iter().any(|n| n == "xl/comments1.xml"));
    }

    #[test]
    fn undo_redo() {
        let mut wb = Workbook::new_empty().unwrap();
        assert!(!wb.can_undo());
        wb.set_input(0, 0, 0, "2").unwrap();
        wb.set_input(0, 0, 1, "=A1*3").unwrap();
        wb.set_input(0, 0, 0, "5").unwrap();
        assert_eq!(wb.display_value(0, 0, 1), "15");

        assert!(wb.undo().unwrap());
        assert_eq!(wb.input(0, 0, 0), "2");
        assert_eq!(wb.display_value(0, 0, 1), "6");
        assert!(wb.can_redo());

        assert!(wb.redo().unwrap());
        assert_eq!(wb.display_value(0, 0, 1), "15");
        assert!(!wb.redo().unwrap());

        assert!(wb.undo().unwrap());
        assert!(wb.undo().unwrap());
        assert!(wb.undo().unwrap());
        assert_eq!(wb.input(0, 0, 0), "");
        assert!(!wb.undo().unwrap());
    }

    #[test]
    fn dirty_follows_history() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("d.xlsx");
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_input(0, 0, 0, "1").unwrap();
        assert!(wb.is_dirty());
        wb.save_as(&path).unwrap();
        assert!(!wb.is_dirty());

        wb.set_input(0, 0, 0, "2").unwrap();
        assert!(wb.is_dirty());
        wb.undo().unwrap();
        assert!(!wb.is_dirty(), "undo back to the saved state is clean");
        wb.undo().unwrap();
        assert!(wb.is_dirty(), "undo past the save is dirty");
        wb.redo().unwrap();
        assert!(!wb.is_dirty());

        // A new edit after undo drops the redo branch; the saved state stays reachable only by undo.
        wb.undo().unwrap();
        wb.set_input(0, 0, 0, "3").unwrap();
        assert!(wb.is_dirty());
        assert!(!wb.can_redo());
    }

    #[test]
    fn ranges() {
        let r = CellRange::from_corners((3, 2), (0, 0));
        assert_eq!(r.name(), "A1:C4");
        assert!(r.contains(3, 2) && r.contains(0, 0) && !r.contains(4, 0));
        assert_eq!(CellRange::from_corners((1, 1), (1, 1)).name(), "B2");
        assert_eq!(CellRange::columns(3, 1).name(), "B:D");
        assert_eq!(CellRange::rows(4, 4).name(), "5:5");
        assert_eq!(CellRange::all().name(), "A1:XFD1048576");
        let col = CellRange::columns(2, 2);
        assert_eq!(
            col.clip(10, 26),
            Some(CellRange::from_corners((0, 2), (9, 2)))
        );
        assert_eq!(col.clip(10, 2), None);
    }

    #[test]
    fn copy_range_as_tsv() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_input(0, 0, 0, "Item").unwrap();
        wb.set_input(0, 0, 1, "2").unwrap();
        wb.set_input(0, 1, 1, "=B1*2").unwrap();
        wb.set_input(0, 1, 0, "two\nlines").unwrap();
        let r = CellRange::from_corners((0, 0), (1, 2));
        assert_eq!(wb.range_tsv(0, r), "Item\t2\t\n\"two\nlines\"\t=B1*2\t");
    }

    #[test]
    fn paste_is_one_undo_step() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.xlsx");
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_input(0, 5, 5, "old").unwrap();
        wb.set_input(0, 6, 6, "keep?").unwrap();
        wb.save_as(&path).unwrap();

        // Ragged rows, CRLF, a quoted multi-line cell and a formula.
        let text = "1\t2\r\n\"a\nb\"\r\n=F6+F7\t\t\"x\"\"y\"\r\n";
        let pasted = wb.paste_tsv(0, 5, 5, text).unwrap().unwrap();
        assert_eq!(pasted, CellRange::from_corners((5, 5), (7, 7)));
        assert_eq!(wb.input(0, 5, 5), "1");
        assert_eq!(wb.input(0, 5, 6), "2");
        assert_eq!(wb.input(0, 6, 5), "a\nb");
        assert_eq!(
            wb.input(0, 6, 6),
            "",
            "short rows clear the rest of the rectangle"
        );
        assert_eq!(wb.input(0, 7, 5), "=F6+F7");
        assert_eq!(wb.input(0, 7, 7), "x\"y");
        assert!(wb.is_dirty());

        assert!(wb.undo().unwrap());
        assert_eq!(wb.input(0, 5, 5), "old");
        assert_eq!(wb.input(0, 6, 6), "keep?");
        assert_eq!(wb.input(0, 7, 5), "");
        assert!(!wb.is_dirty(), "one undo returns to the saved state");
        assert!(wb.redo().unwrap());
        assert_eq!(wb.input(0, 6, 5), "a\nb");

        assert_eq!(wb.paste_tsv(0, 0, 0, "").unwrap(), None);
        assert!(wb.paste_tsv(0, MAX_ROWS - 1, 0, "a\nb").is_err());
    }

    #[test]
    fn paste_formula_recalculates() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.paste_tsv(0, 0, 0, "2\t3\n=A1*B1").unwrap();
        assert_eq!(wb.display_value(0, 1, 0), "6");
    }

    #[test]
    fn clear_range_is_one_undo_step() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.paste_tsv(0, 0, 0, "1\t2\n3\t4").unwrap();
        wb.set_input(0, 0, 2, "=A1+B2").unwrap();
        wb.clear_range(0, CellRange::from_corners((0, 0), (1, 1)))
            .unwrap();
        assert_eq!(wb.input(0, 1, 1), "");
        assert_eq!(wb.display_value(0, 0, 2), "0");
        assert!(wb.undo().unwrap());
        assert_eq!(wb.input(0, 1, 1), "4");
        assert_eq!(wb.display_value(0, 0, 2), "5");
        assert!(wb.undo().unwrap()); // the formula
        assert!(wb.undo().unwrap()); // the paste
        assert!(!wb.can_undo());
        assert!(!wb.is_dirty());
    }

    /// Rewrite parts of the `.xlsx` at `path`: `edit(name, text)` returns new text.
    fn rewrite_xlsx(path: &Path, edit: impl Fn(&str, String) -> String) {
        use std::io::Read as _;
        let bytes = fs::read(path).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            if name.ends_with(".xml") {
                data = edit(&name, String::from_utf8(data).unwrap()).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(&data).unwrap();
        }
        fs::write(path, out.finish().unwrap().into_inner()).unwrap();
    }

    fn sum_fixture(dir: &Path) -> PathBuf {
        let path = dir.join("sum.xlsx");
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_input(0, 0, 0, "10").unwrap();
        wb.set_input(0, 1, 0, "32").unwrap();
        wb.set_input(0, 2, 0, "=SUM(A1:A2)").unwrap();
        wb.save_as(&path).unwrap();
        // Pretend Excel computed something else: opening must show it as saved.
        rewrite_xlsx(&path, |_, xml| xml.replace("<v>42</v>", "<v>99</v>"));
        path
    }

    #[test]
    fn xlsx_opens_with_cached_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = sum_fixture(dir.path());
        let mut wb = Workbook::open(&path).unwrap();
        assert_eq!(wb.display_value(0, 2, 0), "99");
        assert_eq!(wb.calc_mode(), CalcMode::Automatic);
        assert_eq!(wb.formula_count(), 1);
        assert!(!wb.needs_recalc());
        // The first edit recalculates (automatic mode).
        wb.set_input(0, 0, 0, "11").unwrap();
        assert_eq!(wb.display_value(0, 2, 0), "43");

        // A file asking for a recalculation on load gets one.
        rewrite_xlsx(&path, |name, xml| {
            if name == "xl/workbook.xml" {
                xml.replace("<calcPr/>", "<calcPr fullCalcOnLoad=\"1\"/>")
            } else {
                xml
            }
        });
        assert_eq!(Workbook::open(&path).unwrap().display_value(0, 2, 0), "42");
    }

    #[test]
    fn manual_calculation() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_input(0, 0, 0, "2").unwrap();
        wb.set_input(0, 0, 1, "=A1*3").unwrap();
        wb.set_calc_mode(CalcMode::Manual);
        assert!(!wb.needs_recalc(), "automatic mode kept it up to date");

        wb.set_input(0, 0, 0, "5").unwrap();
        assert_eq!(wb.display_value(0, 0, 1), "6", "not recalculated yet");
        assert!(wb.needs_recalc());
        wb.set_input(0, 1, 1, "=A1+1").unwrap();
        assert!(wb.is_pending(0, 1, 1));
        assert_eq!(wb.display_value(0, 1, 1), "");
        wb.set_inputs(0, &[(0, 0, "7".to_owned())]).unwrap();
        assert_eq!(wb.display_value(0, 0, 1), "6");

        wb.recalculate();
        assert_eq!(wb.display_value(0, 0, 1), "21");
        assert_eq!(wb.display_value(0, 1, 1), "8");
        assert!(!wb.is_pending(0, 1, 1));
        assert!(!wb.needs_recalc());

        // Back to automatic with a stale value: a recalculation is due.
        wb.set_calc_mode(CalcMode::Manual);
        wb.set_input(0, 0, 0, "3").unwrap();
        wb.set_calc_mode(CalcMode::Automatic);
        assert!(wb.needs_recalc());
        wb.recalculate();
        assert!(!wb.needs_recalc());
        // Edits recalculate again.
        wb.set_input(0, 0, 0, "1").unwrap();
        assert_eq!(wb.display_value(0, 0, 1), "3");
    }

    #[test]
    fn calculation_runs_on_another_thread() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_calc_mode(CalcMode::Manual);
        wb.set_input(0, 0, 0, "4").unwrap();
        wb.set_input(0, 0, 1, "=A1*A1").unwrap();
        let wb = std::thread::spawn(move || {
            wb.recalculate();
            wb
        })
        .join()
        .unwrap();
        assert_eq!(wb.display_value(0, 0, 1), "16");
        assert!(!wb.needs_recalc());
        assert_eq!(wb.calc_mode(), CalcMode::Manual);
    }

    #[test]
    fn stale_save_asks_for_recalculation() {
        let dir = tempfile::tempdir().unwrap();
        let path = sum_fixture(dir.path());
        let mut wb = Workbook::open(&path).unwrap();
        wb.set_calc_mode(CalcMode::Manual);
        wb.set_input(0, 0, 0, "1").unwrap();
        let out = dir.path().join("stale.xlsx");
        wb.save_as(&out).unwrap();
        let parts = preserve::parts_of(&fs::read(&out).unwrap());
        let workbook = String::from_utf8(parts["xl/workbook.xml"].clone()).unwrap();
        assert!(workbook.contains(r#"fullCalcOnLoad="1""#), "{workbook}");
        let sheet = String::from_utf8(parts["xl/worksheets/sheet1.xml"].clone()).unwrap();
        assert!(
            sheet.contains("<v>99</v>"),
            "the cached value is kept: {sheet}"
        );

        // Recalculated: nothing to ask for.
        wb.recalculate();
        wb.save_as(&out).unwrap();
        let parts = preserve::parts_of(&fs::read(&out).unwrap());
        let workbook = String::from_utf8(parts["xl/workbook.xml"].clone()).unwrap();
        assert!(!workbook.contains("fullCalcOnLoad"), "{workbook}");
    }

    /// Opening a big private workbook, for timing and memory:
    /// `KANTOR_BIG_XLSX=/path/file.xlsx cargo test --release -p sheets_engine big_open -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn big_open() {
        let Some(path) = std::env::var_os("KANTOR_BIG_XLSX") else {
            return;
        };
        let rss = |key: &str| {
            fs::read_to_string("/proc/self/status")
                .unwrap_or_default()
                .lines()
                .find(|l| l.starts_with(key))
                .map(|l| l.trim_start_matches(key).trim().to_owned())
                .unwrap_or_default()
        };
        let t = std::time::Instant::now();
        let wb = Workbook::open(&path).unwrap();
        let opened = t.elapsed();
        let sheet = (0..wb.sheet_names().len() as u32)
            .max_by_key(|&s| wb.used_size(s).0)
            .unwrap_or(0);
        let (rows, cols) = wb.used_size(sheet);
        // What the grid asks for to draw one screen (60 rows) at `top`.
        let screen = |top: u32| {
            let t = std::time::Instant::now();
            for row in top..top + 60 {
                for col in 0..cols {
                    std::hint::black_box(wb.display_value(sheet, row, col));
                    std::hint::black_box(wb.cell_style(sheet, row, col));
                    std::hint::black_box(wb.display_align(sheet, row, col));
                }
            }
            t.elapsed()
        };
        let (first, middle) = (screen(0), screen(rows / 2));
        let t = std::time::Instant::now();
        wb.used_size(sheet);
        let used = t.elapsed();
        let t = std::time::Instant::now();
        let stats = wb.range_stats(sheet, CellRange::columns(0, 0));
        let column_stats = t.elapsed();
        let t = std::time::Instant::now();
        let filled = wb.filled_cells(sheet).len();
        let filled_time = t.elapsed();
        eprintln!(
            "opened in {opened:.2?}: {} formula cells, {:?}; biggest sheet {rows}x{cols}\n\
             screen of cells: first {first:.2?}, middle {middle:.2?}\n\
             used_size (cached) {used:.2?}; column A stats {column_stats:.2?} ({stats:?}); \
             filled_cells {filled} in {filled_time:.2?}\n\
             VmHWM {} VmRSS {}",
            wb.formula_count(),
            wb.calc_mode(),
            rss("VmHWM:"),
            rss("VmRSS:"),
        );
    }

    #[test]
    fn rejects_unknown_extension() {
        assert!(Workbook::open("notes.txt").is_err());
    }
}
