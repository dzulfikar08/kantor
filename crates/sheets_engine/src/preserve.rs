//! Round-trip safety for `.xlsx` (plan.md §5): saving never drops what we
//! don't understand.
//!
//! IronCalc writes a fresh package from its model and leaves out every part it
//! doesn't model (cell comments, custom document properties, drawings, print
//! settings, ...). After it has written the package to memory, [`finish`]
//! post-processes the zip:
//!
//! 1. **Error values.** IronCalc writes errors such as `#ERROR!` (e.g. 3-D
//!    references it can't evaluate) as `<c t="e"><v>#ERROR!</v>`, but OOXML only
//!    knows seven error codes, and Excel/calamine reject the sheet. Formula cells
//!    lose the bad cached value (Excel recalculates them); constant cells become
//!    `#VALUE!`.
//! 2. **Carrying parts.** When the workbook came from an `.xlsx`, parts of the
//!    original that IronCalc dropped are copied over with everything they link
//!    to, and the relationship and content-type entries are added:
//!    * package level (`_rels/.rels`): e.g. `docProps/custom.xml`, thumbnails;
//!    * workbook level: parts the workbook markup doesn't point to (custom XML,
//!      threaded-comment persons, connections); `calcChain` is always dropped;
//!    * sheet level: relationships the sheet markup doesn't point to (comments,
//!      threaded comments, pivot tables with their caches and records; the
//!      caches a kept pivot table uses are listed again in the workbook's
//!      `<pivotCaches>`, see [`carry_pivot_caches`]; slicers and timelines:
//!      their sheet and workbook extensions with the parts they link to, see
//!      [`LINKED_EXTENSIONS`] and [`carry_workbook_extensions`]), and a fixed set of sheet elements IronCalc doesn't
//!      write ([`CARRIED_ELEMENTS`]: data validation, print setup, drawings,
//!      `legacyDrawing` for comment boxes, `tableParts`, `extLst`...) with the
//!      parts they point to. Tables are checked against the saved cells: an
//!      edited header renames its column, an empty or duplicate one drops the
//!      table. Of `extLst`, the extensions IronCalc doesn't write itself are
//!      added (sparklines, Excel 2010 data validations...), with the namespace
//!      declarations they inherited;
//!    * conditional formats: the original's `<conditionalFormatting>`
//!      elements, its Excel 2010 conditional formatting extension and the
//!      `<dxfs>` of its styles replace what IronCalc writes from its model
//!      (which drops attributes such as icon order and "icon only", and
//!      rewrites text rules); see [`carry_conditional_formats`];
//!    * chart sheets (IronCalc has none): the part with its drawing and chart,
//!      put back into the sheet list after the sheet that preceded it, with
//!      `localSheetId` and `activeTab` renumbered; a chart sheet gets a new
//!      `sheetId` if a sheet added in Kantor took its id;
//!    * defined names: attributes IronCalc drops (`hidden` on
//!      `_xlnm._FilterDatabase`, comments...), and built-in or hidden names it
//!      didn't write.
//!
//!    Original sheets are matched to saved ones by `sheetId` (IronCalc keeps it;
//!    renames and reorders keep the match). Parts of a sheet that is gone are
//!    dropped. Caveat: IronCalc gives a new sheet `max(sheetId) + 1`, so
//!    deleting the *last-numbered* sheet and then adding one reuses its id and
//!    the new sheet would inherit the old one's extras; an add-sheet API in
//!    `sheets_engine` must pick ids above every id the original had.
//! 3. **Inserted and deleted rows and columns** (`crate::shift`): what is
//!    carried follows them, as Excel would move it: `sqref`/`ref` ranges of
//!    validations, filters, protected ranges and ignored errors, page breaks,
//!    validation formulas, conditional format ranges and formulas, table
//!    ranges, sparkline locations and data,
//!    comment cells and their boxes, drawing anchors, chart series on any
//!    sheet, pivot table locations and pivot cache source ranges. Something whose cells were all deleted goes (a note says so); a
//!    table with columns inserted or deleted inside it, or without its header
//!    row, is dropped rather than left for Excel to repair. A part that can't
//!    be read to move it (e.g. VML that isn't XML) is kept as it was, with a
//!    note. Not followed: sheet renames inside carried formulas (Kantor can't
//!    rename sheets yet), external links (never carried).
//!
//! Everything is conservative: anything ambiguous (unknown markup around a
//! reference, name collisions, broken links in the original) is skipped and
//! reported in the notes. The merged package is only used if it passes
//! [`package_problems`] (no worse than IronCalc's own output) and IronCalc can
//! read it back; otherwise IronCalc's output (with fixed error values) is saved.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::rc::Rc;

use roxmltree::{Document, Node};

use crate::shift::{Moves, parse_range};

mod chart_links;
mod rich_value;
mod slicer_parts;
pub(crate) use chart_links::{ChartLinks, LINKED_CHART, chart_links, package_chart_links};
pub(crate) use rich_value::{CellPicture, RichPicture, read as rich_pictures};
pub(crate) use slicer_parts::{
    CacheKind, CacheOut, SlicerOut, SlicerPlan, TimelineCacheOut, TimelineFilter, TimelineOut,
};

const NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_R_STRICT: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";
const NS_PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";
const CONTENT_TYPES: &str = "[Content_Types].xml";

/// The error codes OOXML defines for `<c t="e">` (ECMA-376 Part 1, 18.17.4.4).
const VALID_ERRORS: [&str; 7] = [
    "#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A",
];

/// Children of `<worksheet>` in schema order (CT_Worksheet).
const SHEET_ORDER: [&str; 39] = [
    "sheetPr",
    "dimension",
    "sheetViews",
    "sheetFormatPr",
    "cols",
    "sheetData",
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "drawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];

/// Sheet elements copied from the original when IronCalc's output lacks them.
/// All are self-contained apart from `r:id`s, which are carried with their
/// targets. `sheetPr` is carried without its `tabColor`: the tab colour is
/// written from the model ([`write_tab_colors`]). `sheetFormatPr` holds sheet
/// defaults (row height, column width) Kantor can't change. `tableParts` is
/// carried table by table ([`carry_tables`]: header cells must still match
/// the column names, or Excel repairs the file), `extLst` extension by
/// extension ([`carry_extensions`]). `autoFilter` is not carried: IronCalc
/// writes the filter state Kantor keeps in the model (`crate::filter`).
/// Conditional formats replace IronCalc's
/// own ([`carry_conditional_formats`]). Left out on purpose: what IronCalc
/// models (views, columns, merges, hyperlinks) and
/// `oleObjects`/`controls` (built on `mc:AlternateContent`).
pub(crate) const CARRIED_ELEMENTS: [&str; 18] = [
    "sheetPr",
    "sheetFormatPr",
    "sheetProtection",
    "protectedRanges",
    "dataValidations",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "ignoredErrors",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "picture",
    "tableParts",
    "extLst",
];

/// The `extLst` extension of Excel 2010 conditional formats (x14 data bars,
/// icon sets, rules with formulas on other sheets).
const CF_EXTENSION: &str = "{78C0D931-6437-407d-A8EE-F0AAD7539E65}";

/// Relationship types never carried, whatever level they're on: stale caches,
/// or parts that only work with markup IronCalc rewrites.
const NEVER_CARRY: [&str; 7] = [
    "calcChain",
    "worksheet",
    "chartsheet",
    "dialogsheet",
    "externalLink",
    "revisionHeaders",
    "vbaProject",
];

/// Sheet extensions that link to parts and are carried with them: slicer
/// lists (pivot table slicers, Excel 2010; table slicers, Excel 2013) and
/// timelines (Excel 2013). The caches they use are workbook extensions
/// ([`WORKBOOK_EXTENSIONS`]); the slicers' drawing anchors are carried with
/// the sheet's drawing.
const LINKED_EXTENSIONS: [&str; 3] = [
    "{A8765BA9-456A-4dab-B4F3-ACF838C121DE}",
    "{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}",
    "{7E03D99C-DC04-49d9-9315-930204A7B6E9}",
];

/// Workbook extensions carried with the parts they link to: slicer caches
/// (Excel 2010 pivot slicers, Excel 2013 table slicers) and timeline caches.
/// IronCalc writes no workbook `<extLst>`.
const WORKBOOK_EXTENSIONS: [&str; 3] = [
    "{BBE1A952-AA13-448e-AADC-164F8A28A991}",
    "{46BE6895-7355-4a93-B00E-2C351335B9C9}",
    "{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}",
];

/// `xml` (one element) with its relationship ids (`r:id`...) renamed by `map`.
fn rename_rel_ids(xml: &str, map: &HashMap<String, String>) -> Result<String, String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let mut edits = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        for a in n.attributes() {
            if matches!(a.namespace(), Some(NS_R) | Some(NS_R_STRICT)) {
                let new = map
                    .get(a.value())
                    .ok_or_else(|| format!("relationship {} is not planned", a.value()))?;
                edits.push((a.range_value(), esc_attr(new)));
            }
        }
    }
    Ok(apply_edits(xml, edits))
}

/// Largest part read from the original (guards against zip bombs).
const MAX_PART: u64 = 512 * 1024 * 1024;

/// The bytes to save and what preservation had to report.
pub(crate) struct Finished {
    pub bytes: Vec<u8>,
    pub notes: Vec<String>,
    pub pivots: PivotsSaved,
}

/// A sheet's tab colour as the model has it, by `sheetId`: the attributes of
/// `<tabColor>` (e.g. `rgb="FF4472C4"`), `None` for no colour.
pub(crate) type TabColors = HashMap<u32, Option<String>>;

/// What the workbook being saved tells the post-processing.
pub(crate) struct Context<'a> {
    pub tabs: &'a TabColors,
    /// Ask Excel to recalculate when it opens the file (`fullCalcOnLoad`),
    /// for workbooks saved with values that may be stale.
    pub full_calc: bool,
    /// Rows and columns inserted or deleted since `original` was read.
    pub moves: &'a Moves,
    /// The text a cell shows, by `(sheetId, row, column)` (0-based).
    pub cell_text: &'a dyn Fn(u32, u32, u32) -> String,
    /// The tables of the saved workbook, by name (any case): where a table
    /// carried from the original is now, and its filter.
    pub tables: &'a dyn Fn(&str) -> Option<TableNow>,
    /// Drawing objects moved, resized or deleted, by `sheetId`.
    pub drawings: &'a HashMap<u32, Vec<crate::drawing::SaveEdit>>,
    /// Pivot parts rewritten by an edit, pivot tables deleted and pivot
    /// tables made in Kantor.
    pub pivots: &'a PivotSave,
    /// Sheet features edited in Kantor, written over what the package has.
    pub patches: &'a Patches,
    /// The chart sheets to save, in order (`None`: the original's, as they
    /// are).
    pub chart_sheets: Option<&'a [ChartSheetPlan]>,
    /// The pictures cells show (IMAGE formulas', placed in cells), saved as
    /// Excel's rich values (see `rich_value`).
    pub pictures: &'a [CellPicture],
    /// Slicers and timelines as they should be saved (see `slicer_parts`).
    pub slicers: &'a SlicerPlan,
    /// Keep the original's macros (a save as `.xlsm`, a recovery copy),
    /// see [`with_macros`].
    pub keep_macros: bool,
    /// Write a macro-enabled workbook (`.xlsm`), macros or not: Excel
    /// refuses an `.xlsm` whose workbook part is an `.xlsx` one.
    pub macro_enabled: bool,
    /// The JavaScript and Python scripts to write in place of the
    /// original's (`None`: the original's, as they are).
    pub scripts: Option<&'a [crate::scripts::Script]>,
    /// The PLS-SEM models to write in place of the original's (`None`: the
    /// original's, as they are).
    pub pls_models: Option<&'a [crate::pls_models::PlsModel]>,
    /// The statistics output's JSON to write in place of the original's
    /// (`None`: the original's, as it is; empty: none).
    pub stats_output: Option<&'a str>,
    /// The VBA project as edited in Kantor (`None`: the original's).
    pub vba: Option<&'a VbaSave>,
}

/// A VBA project edited in Kantor, to save in place of the original's.
#[derive(Clone, Debug, Default)]
pub(crate) struct VbaSave {
    /// `vbaProject.bin`; `None`: the project was removed.
    pub bytes: Option<std::sync::Arc<Vec<u8>>>,
    /// The workbook's code name (`<workbookPr codeName>`), when the project
    /// has a module for it.
    pub workbook_code_name: Option<String>,
    /// `(sheet name, code name)`: code names to give worksheets that have
    /// none, so their document modules belong to them.
    pub sheet_code_names: Vec<(String, String)>,
}

/// A chart sheet to save (see `crate::chart_sheet`).
pub(crate) struct ChartSheetPlan {
    pub name: String,
    pub state: Option<String>,
    /// `sheetId`s of worksheets it goes after, nearest first.
    pub after: Vec<u32>,
    /// Its part, found by name in the package carried from.
    pub part: String,
    pub rel_kind: String,
    /// Its parts, put back when the package carried from has none of them.
    pub bundle: std::sync::Arc<Vec<BundlePart>>,
}

const RELS_CT: &str = "application/vnd.openxmlformats-package.relationships+xml";

/// What a save writes over the package for features edited in Kantor (see
/// [`apply_patches`]). Sheets and names not listed are left as they are.
#[derive(Default)]
pub(crate) struct Patches {
    /// Picture fills set in Kantor on shapes of the file: `sheetId`,
    /// `r:embed` id, image extension and bytes. The image and the
    /// drawing's relationship are added unless the drawing has the id.
    pub shape_pictures: Vec<(u32, String, String, std::sync::Arc<[u8]>)>,
    /// By `sheetId`.
    pub sheets: HashMap<u32, SheetPatch>,
    /// Built-in defined names `(sheetId, name, formula)`: written for that
    /// sheet in place of any the workbook has, or removed (`None`).
    pub names: Vec<(u32, &'static str, Option<String>)>,
    /// Tables made or changed in Kantor: their parts are written from the
    /// model (an existing part with one of their names is rewritten, else a
    /// new part is added).
    pub tables: Vec<TableSave>,
    /// Lower-case names of tables whose original parts aren't carried
    /// (converted to a range, or renamed: written again under the new name).
    pub removed_tables: HashSet<String>,
    /// Filled by the save: the original parts of tables not carried, by
    /// lower-case name, so a renamed table keeps what the model doesn't hold
    /// (calculated column formulas).
    pub removed_table_parts: RefCell<HashMap<String, String>>,
    /// Lower-case names of tables changed in Kantor: carried as they are and
    /// rewritten afterwards, without the checks of [`fit_table`].
    pub touched_tables: HashSet<String>,
    /// Sheets (`sheetId`) whose conditional formats were changed in Kantor:
    /// IronCalc's markup from the model is kept for them (and the dxfs it
    /// added are appended to the original's).
    pub cf_sheets: HashSet<u32>,
    /// For those sheets, the opened file's x14 rules to put back over
    /// IronCalc's markup (`cf_x14::patch_sheet`), by `sheetId`.
    pub cf_x14: Vec<(u32, Vec<crate::cf_x14::KeptX14>)>,
    /// Charts made in Kantor, added with their drawing.
    pub charts: Vec<ChartSave>,
    /// Chart sheet parts whose tab colour changed: `<tabColor>`'s
    /// attributes (`None`: no colour).
    pub chart_sheet_tabs: Vec<(String, Option<String>)>,
    /// Chart sheet parts zoomed this session, and their zoom.
    pub chart_sheet_zooms: Vec<(String, crate::drawing::ChartSheetZoom)>,
    /// Charts an earlier save of this session added that are gone since.
    pub removed_charts: Vec<SavedChart>,
    /// Filled by the save: where each chart made in Kantor went, by id.
    pub written: RefCell<Vec<(u32, SavedChart)>>,
    /// Charts of the file restyled in Kantor: their parts are rewritten.
    pub file_charts: Vec<crate::file_chart::FileChartSave>,
    /// Notes of an import, by `sheetId`: written with their VML boxes to
    /// sheets that have none.
    pub notes: Vec<(u32, Vec<crate::notes::NoteSave>)>,
    /// The workbook's `<tableStyles>` to write into the styles part, with
    /// the dxfs of styles made or changed in Kantor
    /// (`crate::table_style_edit`).
    pub table_styles: Option<crate::table_style_edit::StylesSave>,
    /// How many leading dxfs of the original line up with the model's:
    /// `None` when the original is the opened file (all of them); after a
    /// save of this session, the model's count then (the saved file has
    /// table style dxfs after them, which the model doesn't hold).
    pub dxf_base: Option<usize>,
}

/// Where a save put a chart made in Kantor (the next save of the same
/// session updates or removes it there: the saved file is its original).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SavedChart {
    pub drawing: String,
    pub cnvpr: u32,
    pub part: String,
    pub rid: String,
}

/// A chart made in Kantor, to add to its sheet's drawing.
pub(crate) struct ChartSave {
    pub id: u32,
    /// Where the last save put it, if it did.
    pub saved: Option<SavedChart>,
    pub sheet_id: u32,
    pub name: String,
    pub anchor: crate::drawing::Anchor,
    /// The `c:chartSpace` part (empty for a picture).
    pub xml: String,
    /// A picture (copied with its sheet) instead of a chart.
    pub picture: Option<PictureSave>,
    /// A shape or text box instead of a chart: its element (its `cNvPr
    /// id` is set here).
    pub shape: Option<String>,
    /// What the chart part links to (a moved chart's workbook and user
    /// shapes).
    pub links: Option<std::sync::Arc<ChartLinks>>,
    /// Pictures inside a copied group shape: its `r:embed` ids and their
    /// image (extension, bytes).
    pub media: Vec<(String, String, std::sync::Arc<[u8]>)>,
}

/// A picture to add to a drawing (see [`ChartSave::picture`]).
pub(crate) struct PictureSave {
    pub data: std::sync::Arc<Vec<u8>>,
    /// Its media part's extension (`png`).
    pub ext: String,
    pub crop: [f32; 4],
    pub descr: String,
    /// Its `a:prstGeom` / `a:custGeom` (`None`: a rectangle) and `a:ln`,
    /// each XML that parses on its own.
    pub shape: Option<std::sync::Arc<str>>,
    pub outline: Option<std::sync::Arc<str>>,
    /// Its turn and flips, written on its `a:xfrm`.
    pub turn: crate::drawing::Turn,
}

/// The content type of a picture part with extension `ext`.
fn image_ct(ext: &str) -> String {
    match ext.to_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg".into(),
        "gif" => "image/gif".into(),
        "bmp" => "image/bmp".into(),
        "tif" | "tiff" => "image/tiff".into(),
        "emf" => "image/x-emf".into(),
        "wmf" => "image/x-wmf".into(),
        "svg" => "image/svg+xml".into(),
        other => format!("image/{other}"),
    }
}

/// A table to write from the model.
pub(crate) struct TableSave {
    pub sheet_id: u32,
    /// Its name, then names it had before.
    pub names: Vec<String>,
    pub table: ironcalc_base::types::Table,
}

/// Changes to one worksheet part.
#[derive(Default)]
pub(crate) struct SheetPatch {
    /// Elements of `<worksheet>` to write in place of the package's (put in
    /// schema order when it has none), `None` to remove them.
    pub elements: Vec<(&'static str, Option<String>)>,
    /// `<sheetPr><pageSetUpPr fitToPage>`.
    pub fit_to_page: Option<bool>,
    /// `<pageSetup>`: the attributes Kantor models
    /// (`crate::print::PAGE_SETUP_ATTRS`) are set to these; others kept.
    pub page_setup: Option<Vec<(&'static str, String)>>,
    /// `extLst` extensions (by `uri`) to remove.
    pub remove_exts: Vec<&'static str>,
    /// `<ext>` elements to add to `extLst` (after the removals).
    pub add_exts: Vec<String>,
    /// Frozen panes frozen on a scrolled sheet: `(origin, split)`, the
    /// panes' top-left cell and the first unfrozen row and column, counted
    /// from A1 (`grid::set_frozen_at`). Written as the sheet view's
    /// `topLeftCell` and a pane whose splits count from it.
    pub frozen_view: Option<((u32, u32), (u32, u32))>,
    /// The sheet view's `view`: `Some(true)` Page Break Preview,
    /// `Some(false)` Normal (`view` removed; Page Layout is kept).
    pub break_preview: Option<bool>,
    /// Attributes of the sheet view to add where it has none (the file's
    /// zoom).
    pub view_attrs: Vec<(&'static str, String)>,
}

impl Patches {
    fn is_empty(&self) -> bool {
        self.shape_pictures.is_empty()
            && self.sheets.is_empty()
            && self.names.is_empty()
            && self.tables.is_empty()
            && self.charts.is_empty()
            && self.removed_charts.is_empty()
            && self.file_charts.is_empty()
            && self.notes.is_empty()
            && self.chart_sheet_tabs.is_empty()
            && self.chart_sheet_zooms.is_empty()
            && self.cf_x14.is_empty()
            && self.table_styles.is_none()
    }
}

/// The pivot parts of the workbook being saved, once pivot tables were
/// refreshed, made, rearranged or deleted.
#[derive(Default)]
pub(crate) struct PivotSave {
    /// Table definitions, cache definitions and records rewritten, by part
    /// name: saved instead of the original's, as they are (already placed
    /// where their cells are now).
    pub replaced: HashMap<String, Vec<u8>>,
    /// Pivot table parts of the original not to carry (deleted), lower case.
    pub dropped: HashSet<String>,
    /// Pivot tables whose parts the original doesn't have.
    pub added: Vec<NewPivot>,
}

/// A pivot table to add to the package with its cache (see
/// [`add_pivots`]). Part names are proposals: a name the package already
/// has gets the next free number.
pub(crate) struct NewPivot {
    pub sheet_id: u32,
    pub table_part: String,
    /// Its `cacheId` is set to the cache's.
    pub table_xml: String,
    /// Several new pivot tables may share a cache (same part).
    pub cache_part: String,
    /// Its root's `r:id` names the records.
    pub cache_xml: String,
    pub records_part: Option<String>,
    pub records_xml: Option<String>,
}

/// What a save did with pivot tables.
#[derive(Default, Debug)]
pub(crate) struct PivotsSaved {
    /// New pivot tables, with the names their parts got.
    pub added: Vec<AddedPivot>,
    /// Pivot table parts of the saved package, lower case.
    pub tables: HashSet<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct AddedPivot {
    pub proposed_table: String,
    pub table: String,
    pub proposed_cache: String,
    pub cache: String,
    pub records: Option<String>,
}

/// A table as the model has it at save time.
pub(crate) struct TableNow {
    pub sheet_id: u32,
    /// `A1:D10`.
    pub reference: String,
    /// The `<autoFilter>` element, its `ref` still to be set.
    pub auto_filter: Option<String>,
    pub totals_rows: u32,
    /// Column ids and names, in order.
    pub columns: Vec<(u32, String)>,
}

/// Post-process IronCalc's xlsx: carry over what the `original` package had
/// and IronCalc dropped, write tab colours, fix error values. Never fails: on
/// any problem the result falls back to IronCalc's own output (with tab
/// colours and error values fixed when possible).
pub(crate) fn finish(ironcalc: Vec<u8>, original: Option<&[u8]>, ctx: &Context) -> Finished {
    let (tabs, full_calc) = (ctx.tabs, ctx.full_calc);
    let mut notes = Vec::new();
    let new = match Package::read(&ironcalc) {
        Ok(p) => p,
        Err(e) => {
            notes.push(format!("could not post-process the saved package: {e}"));
            return Finished {
                bytes: ironcalc,
                notes,
                pivots: PivotsSaved::default(),
            };
        }
    };
    let new_pivots = &ctx.pivots.added;
    // The baseline: IronCalc's package with the fixes every save gets (and
    // the pivot tables made in Kantor). Made only if it is what gets saved
    // (from IronCalc's bytes again, so a big workbook's sheets are not held
    // twice).
    let baseline = |notes: &mut Vec<String>| -> (Vec<u8>, Vec<AddedPivot>) {
        let mut added = Vec::new();
        let polished = Package::read(&ironcalc).and_then(|mut b| {
            polish(&mut b, tabs, full_calc, notes)?;
            if let Err(e) = apply_patches(&mut b, ctx.patches) {
                notes.push(format!(
                    "Kantor's page setup and other sheet edits are not saved: {e}"
                ));
                b = Package::read(&ironcalc)?;
                polish(&mut b, tabs, full_calc, notes)?;
            }
            if !ctx.pictures.is_empty() {
                let before = b.clone();
                if let Err(e) = rich_value::write(&mut b, ctx.pictures) {
                    notes.push(format!("pictures of IMAGE formulas are not kept: {e}"));
                    b = before;
                }
            }
            if !new_pivots.is_empty() {
                let before = b.clone();
                match add_pivots(&mut b, new_pivots).and_then(|a| {
                    let problems = problems_of(&b);
                    if problems.is_empty() {
                        Ok(a)
                    } else {
                        Err(problems.join("; "))
                    }
                }) {
                    Ok(a) => added = a,
                    Err(e) => {
                        notes.push(format!("the new PivotTables are not saved: {e}"));
                        b = before;
                    }
                }
            }
            if ctx.slicers.active {
                let before = b.clone();
                if let Err(e) = slicer_parts::write(&mut b, ctx.slicers) {
                    notes.push(format!("slicer changes are not saved: {e}"));
                    b = before;
                }
            }
            keep_theme_or_note(&mut b, original, notes);
            b.write()
        });
        match polished {
            Ok(bytes) => (bytes, added),
            Err(e) => {
                notes.push(format!("could not post-process the saved package: {e}"));
                (ironcalc.clone(), Vec::new())
            }
        }
    };
    // The original's macros, put back in the end (a save as `.xlsm`).
    let vba_source = if ctx.keep_macros { original } else { None };
    let done = |bytes: Vec<u8>, mut notes: Vec<String>, added: Vec<AddedPivot>| {
        let edited = if ctx.keep_macros { ctx.vba } else { None };
        let bytes = match with_macros(&bytes, vba_source, ctx.macro_enabled, edited) {
            Ok(Some(with)) => {
                notes.retain(|n| !n.contains("vbaProject"));
                with
            }
            Err(e) => {
                notes.push(format!("the macros are not kept: {e}"));
                bytes
            }
            Ok(None) => bytes,
        };
        let bytes = match ctx.scripts {
            Some(scripts) => match with_scripts(&bytes, scripts) {
                Ok(with) => with,
                Err(e) => {
                    notes.push(format!("the scripts are not saved: {e}"));
                    bytes
                }
            },
            None => bytes,
        };
        let bytes = match ctx.pls_models {
            Some(models) => match with_pls_models(&bytes, models) {
                Ok(with) => with,
                Err(e) => {
                    notes.push(format!("the PLS-SEM models are not saved: {e}"));
                    bytes
                }
            },
            None => bytes,
        };
        let bytes = match ctx.stats_output {
            Some(json) => match with_stats_output(&bytes, json) {
                Ok(with) => with,
                Err(e) => {
                    notes.push(format!("the statistics output is not saved: {e}"));
                    bytes
                }
            },
            None => bytes,
        };
        let tables = Package::read(&bytes)
            .map(|p| {
                p.parts()
                    .map(str::to_lowercase)
                    .filter(|n| n.starts_with("xl/pivottables/") && !n.contains("/_rels/"))
                    .collect()
            })
            .unwrap_or_default();
        Finished {
            bytes,
            notes,
            pivots: PivotsSaved { added, tables },
        }
    };
    // Chart sheets made in Kantor in a workbook with no original: merged
    // into IronCalc's own package (they are put back from their parts).
    let own: Vec<u8>;
    let original = match original {
        Some(o) => Some(o),
        None if ctx.chart_sheets.is_some_and(|p| !p.is_empty()) => {
            own = ironcalc.clone();
            Some(&own[..])
        }
        None => None,
    };
    let Some(original) = original else {
        drop(new);
        let (bytes, added) = baseline(&mut notes);
        return done(bytes, notes, added);
    };

    // Polishing doesn't change the package structure.
    let before: HashSet<String> = problems_of(&new).into_iter().collect();
    let mut merged = new;
    let mut merge_notes = Vec::new();
    let mut polish_notes = Vec::new();
    let mut added = Vec::new();
    let polished = match merge(&mut merged, original, ctx, &mut merge_notes) {
        Ok(false) => {
            drop(merged);
            notes.extend(merge_notes);
            let (bytes, added) = baseline(&mut notes);
            return done(bytes, notes, added);
        }
        Ok(true) => polish(&mut merged, tabs, full_calc, &mut polish_notes).and_then(|()| {
            apply_patches(&mut merged, ctx.patches)?;
            added = add_pivots(&mut merged, new_pivots)?;
            slicer_parts::write(&mut merged, ctx.slicers).map_err(|e| format!("slicers: {e}"))?;
            // Pictures in cells (IMAGE formulas', placed ones): optional,
            // the rest is saved without them.
            let before = merged.clone();
            if let Err(e) = rich_value::write(&mut merged, ctx.pictures) {
                polish_notes.push(format!("pictures of IMAGE formulas are not kept: {e}"));
                merged = before;
            }
            keep_theme_or_note(&mut merged, Some(original), &mut polish_notes);
            Ok(())
        }),
        Err(e) => Err(e),
    };
    notes.extend(merge_notes);
    let checked = polished.and_then(|()| {
        let added: Vec<String> = problems_of(&merged)
            .into_iter()
            .filter(|p| !before.contains(p))
            .collect();
        if !added.is_empty() {
            return Err(format!("the result would be invalid: {}", added.join("; ")));
        }
        read_back(&merged, READ_BACK_FULL)
    });
    drop(merged);
    match checked {
        Ok(bytes) => {
            notes.extend(polish_notes);
            done(bytes, notes, added)
        }
        Err(e) => {
            notes.push(format!("not keeping the original's extra parts: {e}"));
            let (bytes, added) = baseline(&mut notes);
            done(bytes, notes, added)
        }
    }
}

const PIVOT_TABLE_CT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml";
const PIVOT_CACHE_CT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";
const PIVOT_RECORDS_CT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheRecords+xml";
const REL_BASE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

/// `wanted` if the package has no such part, else the next free name with
/// the same stem (`xl/pivotTables/pivotTable` + number + `.xml`).
fn free_part(pkg: &Package, wanted: &str, stem: &str) -> String {
    if !wanted.starts_with(crate::pivot::NEW_PREFIX) && !pkg.has(wanted) {
        return wanted.to_owned();
    }
    (1..)
        .map(|n| format!("{stem}{n}.xml"))
        .find(|n| !pkg.has(n))
        .expect("a free name")
}

/// `xml` with attribute `name` (no namespace) of its root element set to
/// `value`.
fn set_root_attr(xml: &str, name: &str, value: &str) -> Result<String, String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if let Some(a) = root
        .attributes()
        .find(|a| a.namespace().is_none() && a.name() == name)
    {
        return Ok(apply_edits(xml, vec![(a.range_value(), esc_attr(value))]));
    }
    let start = root.range().start;
    let at = start
        + 1
        + xml[start + 1..]
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .ok_or("root element not closed")?;
    Ok(apply_edits(
        xml,
        vec![(at..at, format!(" {name}=\"{}\"", esc_attr(value)))],
    ))
}

/// Add pivot tables made in Kantor with their caches: the parts, their
/// relationships (sheet → table → cache → records, workbook → cache), the
/// workbook's `<pivotCaches>` and the content types. Returns the names the
/// parts got.
fn add_pivots(pkg: &mut Package, adds: &[NewPivot]) -> Result<Vec<AddedPivot>, String> {
    if adds.is_empty() {
        return Ok(Vec::new());
    }
    let root_rels = parse_rels(pkg.text("_rels/.rels")?.ok_or("no _rels/.rels")?)?;
    let read = |p: &str| Ok(pkg.text(p)?.map(str::to_owned));
    let (wb, mut wb_rels, wb_xml, sheets) = workbook_sheets(&root_rels, &read)?;
    let mut wb_ids = IdAlloc::new(&wb_rels);
    let wb_doc = Document::parse(&wb_xml).map_err(|e| format!("{wb}: {e}"))?;
    let wb_root = wb_doc.root_element();
    if wb_root.lookup_namespace_uri(Some("r")) != Some(NS_R) {
        return Err("the workbook part has no r: prefix".into());
    }
    let list = wb_root.children().find(|c| is_main(*c, "pivotCaches"));
    let mut next_id = list
        .map(|l| {
            l.children()
                .filter(|c| is_main(*c, "pivotCache"))
                .filter_map(|c| c.attribute("cacheId")?.parse::<u32>().ok())
                .max()
                .map_or(0, |m| m + 1)
        })
        .unwrap_or(0);
    let mut ct = String::new();
    let mut caches_text = String::new();
    // Proposed cache part -> (cacheId, part, records part).
    let mut caches: HashMap<String, (u32, String, Option<String>)> = HashMap::new();
    let mut sheet_rels: HashMap<String, Vec<Rel>> = HashMap::new();
    let mut out = Vec::new();
    for a in adds {
        let sheet = sheets
            .iter()
            .find(|s| s.sheet_id == a.sheet_id && s.kind == SheetKind::Work)
            .ok_or_else(|| format!("PivotTable sheet {} is missing", a.sheet_id))?;
        // A cache the package already has (a new pivot table sharing the
        // cache of one from the file): its cacheId from `<pivotCaches>`.
        let existing = (!a.cache_part.starts_with(crate::pivot::NEW_PREFIX)
            && pkg.has(&a.cache_part))
        .then(|| {
            let rid = wb_rels
                .iter()
                .find(|r| resolve(&wb, &r.target).as_deref() == Some(a.cache_part.as_str()))?
                .id
                .clone();
            list?
                .children()
                .filter(|c| is_main(*c, "pivotCache"))
                .find(|c| c.attribute((NS_R, "id")) == Some(rid.as_str()))?
                .attribute("cacheId")?
                .parse::<u32>()
                .ok()
        })
        .flatten();
        let (cache_id, cache_part, records_part) = match caches.get(&a.cache_part) {
            Some(c) => c.clone(),
            None if existing.is_some() => {
                let entry = (
                    existing.unwrap_or_default(),
                    a.cache_part.clone(),
                    a.records_part.clone(),
                );
                caches.insert(a.cache_part.clone(), entry.clone());
                entry
            }
            None => {
                let cache_part =
                    free_part(pkg, &a.cache_part, "xl/pivotCache/pivotCacheDefinition");
                let mut cache_xml = a.cache_xml.clone();
                let mut records_part = None;
                if let Some(records) = &a.records_xml {
                    let doc = Document::parse(&cache_xml).map_err(|e| e.to_string())?;
                    let rid = doc
                        .root_element()
                        .attribute((NS_R, "id"))
                        .ok_or("the cache names no records")?
                        .to_owned();
                    drop(doc);
                    pkg.set(&cache_part, Vec::new());
                    let rp = free_part(
                        pkg,
                        a.records_part
                            .as_deref()
                            .unwrap_or(crate::pivot::NEW_PREFIX),
                        "xl/pivotCache/pivotCacheRecords",
                    );
                    pkg.set(&rp, records.clone().into_bytes());
                    pkg.set(
                        &rels_part(&cache_part),
                        write_rels(&[Rel {
                            id: rid,
                            kind: format!("{REL_BASE}pivotCacheRecords"),
                            target: relative(&cache_part, &rp),
                            external: false,
                        }])
                        .into_bytes(),
                    );
                    records_part = Some(rp);
                } else {
                    // No records: the cache must not point at any.
                    let doc = Document::parse(&cache_xml).map_err(|e| e.to_string())?;
                    if doc.root_element().attribute((NS_R, "id")).is_some() {
                        return Err("the cache's records are missing".into());
                    }
                }
                cache_xml = cache_xml.trim_start_matches('\u{feff}').to_owned();
                pkg.set(&cache_part, cache_xml.into_bytes());
                ct.push_str(&format!(
                    "<Override PartName=\"/{}\" ContentType=\"{PIVOT_CACHE_CT}\"/>",
                    esc_attr(&cache_part)
                ));
                // After the cache, as the next save carries them: saving
                // again gives the same package.
                if let Some(rp) = &records_part {
                    ct.push_str(&format!(
                        "<Override PartName=\"/{}\" ContentType=\"{PIVOT_RECORDS_CT}\"/>",
                        esc_attr(rp)
                    ));
                }
                let rid = wb_ids.next();
                wb_rels.push(Rel {
                    id: rid.clone(),
                    kind: format!("{REL_BASE}pivotCacheDefinition"),
                    target: relative(&wb, &cache_part),
                    external: false,
                });
                caches_text.push_str(&format!(
                    "<pivotCache cacheId=\"{next_id}\" r:id=\"{}\"/>",
                    esc_attr(&rid)
                ));
                let entry = (next_id, cache_part, records_part);
                next_id += 1;
                caches.insert(a.cache_part.clone(), entry.clone());
                entry
            }
        };
        let table = free_part(pkg, &a.table_part, "xl/pivotTables/pivotTable");
        let xml = set_root_attr(&a.table_xml, "cacheId", &cache_id.to_string())?;
        pkg.set(&table, xml.into_bytes());
        pkg.set(
            &rels_part(&table),
            write_rels(&[Rel {
                id: "rId1".into(),
                kind: format!("{REL_BASE}pivotCacheDefinition"),
                target: relative(&table, &cache_part),
                external: false,
            }])
            .into_bytes(),
        );
        ct.push_str(&format!(
            "<Override PartName=\"/{}\" ContentType=\"{PIVOT_TABLE_CT}\"/>",
            esc_attr(&table)
        ));
        let rels = match sheet_rels.get_mut(&sheet.part) {
            Some(r) => r,
            None => {
                let existing = match pkg.text(&rels_part(&sheet.part))? {
                    Some(x) => parse_rels(x)?,
                    None => Vec::new(),
                };
                sheet_rels.entry(sheet.part.clone()).or_insert(existing)
            }
        };
        let id = IdAlloc::new(rels).next();
        rels.push(Rel {
            id,
            kind: format!("{REL_BASE}pivotTable"),
            target: relative(&sheet.part, &table),
            external: false,
        });
        out.push(AddedPivot {
            proposed_table: a.table_part.clone(),
            table,
            proposed_cache: a.cache_part.clone(),
            cache: cache_part,
            records: records_part,
        });
    }
    for (part, rels) in sheet_rels {
        pkg.set(&rels_part(&part), write_rels(&rels).into_bytes());
    }
    pkg.set(&rels_part(&wb), write_rels(&wb_rels).into_bytes());
    // The workbook's cache list (CT_Workbook: after sheets, functionGroups,
    // externalReferences, definedNames, calcPr, oleSize,
    // customWorkbookViews).
    let edit = match list {
        Some(l) => {
            let at = l.range().end - "</pivotCaches>".len();
            if !wb_xml[..l.range().end].ends_with("</pivotCaches>") {
                return Err("the workbook's <pivotCaches> is not closed as expected".into());
            }
            (at..at, caches_text)
        }
        None => {
            let before = [
                "sheets",
                "functionGroups",
                "externalReferences",
                "definedNames",
                "calcPr",
                "oleSize",
                "customWorkbookViews",
            ];
            let last = wb_root
                .children()
                .rfind(|c| before.iter().any(|n| is_main(*c, n)))
                .ok_or("the workbook has no <sheets>")?
                .range()
                .end;
            (
                last..last,
                format!("<pivotCaches>{caches_text}</pivotCaches>"),
            )
        }
    };
    let new_wb = apply_edits(&wb_xml, vec![edit]);
    drop(wb_doc);
    pkg.set(&wb, new_wb.into_bytes());
    let types = pkg
        .text(CONTENT_TYPES)?
        .ok_or("no content types")?
        .to_owned();
    let at = types.rfind("</Types>").ok_or("content types not closed")?;
    let mut types = types;
    types.insert_str(at, &ct);
    pkg.set(CONTENT_TYPES, types.into_bytes());
    Ok(out)
}

/// Worksheet XML (uncompressed) above which [`read_back`] checks the
/// package without its cells.
const READ_BACK_FULL: usize = 16 * 1024 * 1024;

/// The bytes of `pkg`, once IronCalc has read them back. A big package is
/// read without the inside of `<sheetData>` (its cells are IronCalc's own
/// output, untouched by the merge apart from error values): reading 200 MB of
/// cells again costs seconds and hundreds of MB for nothing.
fn read_back(pkg: &Package, full_limit: usize) -> Result<Vec<u8>, String> {
    let is_sheet = |n: &str| {
        let n = n.to_lowercase();
        n.starts_with("xl/worksheets/") && n.ends_with(".xml")
    };
    let sheet_bytes: usize = pkg
        .entries
        .iter()
        .filter(|(n, _)| is_sheet(n))
        .map(|(_, d)| d.len())
        .sum();
    let bytes = pkg.write()?;
    let check = if sheet_bytes <= full_limit {
        ironcalc::import::load_from_xlsx_bytes(&bytes, "check", "en", "UTC").map(|_| ())
    } else {
        let mut light = pkg.clone();
        let names: Vec<String> = pkg
            .entries
            .iter()
            .map(|(n, _)| n.clone())
            .filter(|n| is_sheet(n))
            .collect();
        for name in names {
            let xml = light.text(&name)?.unwrap_or_default();
            let skeleton = Skeleton::new(xml).xml;
            light.set(&name, skeleton.into_bytes());
        }
        ironcalc::import::load_from_xlsx_bytes(&light.write()?, "check", "en", "UTC").map(|_| ())
    };
    check.map_err(|e| format!("IronCalc can't read the result: {e}"))?;
    Ok(bytes)
}

/// The fixes every save gets: tab colours and valid error values (and the
/// recalculation request, when asked for).
fn polish(
    pkg: &mut Package,
    tabs: &TabColors,
    full_calc: bool,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    write_tab_colors(pkg, tabs)?;
    fix_error_values(pkg, notes)?;
    if full_calc {
        request_full_calc(pkg)?;
    }
    Ok(())
}

/// The part a package's workbook relationship of type `kind` points at,
/// with the workbook part's name.
fn workbook_target(
    root_rels: Option<String>,
    read_rels: &dyn Fn(&str) -> Result<Option<String>, String>,
    kind: &str,
) -> Result<Option<String>, String> {
    let Some(root) = root_rels else {
        return Ok(None);
    };
    let Some(wb) = parse_rels(&root)?
        .iter()
        .find(|r| r.short_kind() == "officeDocument" && !r.external)
        .and_then(|r| resolve("", &r.target))
    else {
        return Ok(None);
    };
    let Some(wb_rels) = read_rels(&rels_part(&wb))? else {
        return Ok(None);
    };
    Ok(parse_rels(&wb_rels)?
        .iter()
        .find(|r| r.short_kind() == kind && !r.external)
        .and_then(|r| resolve(&wb, &r.target)))
}

/// Put the original's theme part back over IronCalc's, byte for byte, with
/// the pictures its fill styles use. IronCalc writes its own theme with only
/// the original's colours in it, so its fonts (Aptos), line, fill and effect
/// styles would replace the workbook's: cells in the body font, borders and
/// shapes taking their look from the theme would change in Excel, and in
/// Kantor after reopening. Nothing changes when the original has no theme
/// (new workbooks, `.xls`/`.ods`/`.xlsb` imports keep IronCalc's).
fn keep_theme(pkg: &mut Package, original: &[u8]) -> Result<(), String> {
    let orig = Original::new(original)?;
    let Some(orig_theme) = workbook_target(orig.text("_rels/.rels")?, &|p| orig.text(p), "theme")?
    else {
        return Ok(());
    };
    let Some(theme) = orig.get(&orig_theme)? else {
        return Ok(());
    };
    let new_root = pkg.text("_rels/.rels")?.map(str::to_owned);
    let new_read = |p: &str| Ok(pkg.text(p)?.map(str::to_owned));
    let Some(new_theme) = workbook_target(new_root, &new_read, "theme")? else {
        return Ok(());
    };
    if pkg.get(&new_theme) == Some(theme.as_slice()) && !orig.has(&rels_part(&orig_theme)) {
        return Ok(());
    }
    let text = std::str::from_utf8(strip_bom(&theme)).map_err(|_| "the theme is not UTF-8")?;
    let doc = Document::parse(text).map_err(|e| format!("{orig_theme}: {e}"))?;
    if doc.root_element().tag_name().name() != "theme" {
        return Err(format!("{orig_theme} is not a theme"));
    }
    // The theme's own relationships (pictures of blip fills), every target
    // copied first (renamed if the name is taken by something else).
    let orig_ct = ContentTypes::parse(
        &orig
            .text(CONTENT_TYPES)?
            .ok_or("original has no content types")?,
    )?;
    let new_ct = ContentTypes::parse(pkg.text(CONTENT_TYPES)?.ok_or("no content types")?)?;
    let mut copies: Vec<(String, Vec<u8>, String)> = Vec::new();
    let rels = match orig.text(&rels_part(&orig_theme))? {
        None => None,
        Some(xml) => {
            let mut rels = parse_rels(&xml)?;
            for r in rels.iter_mut().filter(|r| !r.external) {
                let part = resolve(&orig_theme, &r.target)
                    .ok_or_else(|| format!("can't follow the theme's {}", r.target))?;
                let data = orig
                    .get(&part)?
                    .ok_or_else(|| format!("the theme's {part} is missing"))?;
                if orig.has(&rels_part(&part)) {
                    return Err(format!("the theme's {part} has relationships"));
                }
                let kind = orig_ct
                    .of(&part)
                    .ok_or_else(|| format!("{part} has no content type"))?
                    .to_owned();
                let name = match pkg.get(&part) {
                    Some(have) if have != data.as_slice() => {
                        let stem = part.rsplit_once('.').map_or(part.as_str(), |(s, _)| s);
                        let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit());
                        let ext = extension(&part)
                            .map(|e| format!(".{e}"))
                            .unwrap_or_default();
                        (1..)
                            .map(|n| format!("{stem}{n}{ext}"))
                            .find(|n| !pkg.has(n) && !copies.iter().any(|(c, ..)| c == n))
                            .expect("a free name")
                    }
                    _ => part,
                };
                r.target = relative(&new_theme, &name);
                copies.push((name, data, kind));
            }
            Some(rels)
        }
    };
    let mut ct_entries = String::new();
    for (name, data, kind) in copies {
        if new_ct.of(&name) != Some(kind.as_str()) {
            ct_entries.push_str(&format!(
                "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
                esc_attr(&name),
                esc_attr(&kind)
            ));
        }
        pkg.set(&name, data);
    }
    if !ct_entries.is_empty() {
        let mut xml = pkg
            .text(CONTENT_TYPES)?
            .ok_or("missing content types")?
            .to_owned();
        let at = xml.rfind("</Types>").ok_or("content types not closed")?;
        xml.insert_str(at, &ct_entries);
        pkg.set(CONTENT_TYPES, xml.into_bytes());
    }
    match rels {
        Some(rels) => pkg.set(&rels_part(&new_theme), write_rels(&rels).into_bytes()),
        None => pkg.remove(&rels_part(&new_theme)),
    }
    pkg.set(&new_theme, theme);
    Ok(())
}

/// [`keep_theme`] as an optional step: on failure the package keeps
/// IronCalc's theme and a note says so.
fn keep_theme_or_note(pkg: &mut Package, original: Option<&[u8]>, notes: &mut Vec<String>) {
    let Some(original) = original else {
        return;
    };
    let before = pkg.clone();
    if let Err(e) = keep_theme(pkg, original) {
        notes.push(format!("the workbook's theme is not kept: {e}"));
        *pkg = before;
    }
}

/// Ask for a full recalculation when the workbook is opened.
fn request_full_calc(pkg: &mut Package) -> Result<(), String> {
    if let Some(wb) = pkg.text("xl/workbook.xml")?
        && wb.matches("<calcPr/>").count() == 1
    {
        let wb = wb.replace("<calcPr/>", "<calcPr fullCalcOnLoad=\"1\"/>");
        pkg.set("xl/workbook.xml", wb.into_bytes());
    }
    Ok(())
}

/// Whether an `.xlsx` asks to be recalculated when opened (`fullCalcOnLoad`
/// in `xl/workbook.xml`). Reads only that part; `false` on any problem.
pub(crate) fn asks_full_calc(reader: impl Read + std::io::Seek) -> bool {
    let Ok(mut zip) = zip::ZipArchive::new(reader) else {
        return false;
    };
    let Ok(entry) = zip.by_name("xl/workbook.xml") else {
        return false;
    };
    let mut xml = String::new();
    if entry.take(MAX_PART).read_to_string(&mut xml).is_err() {
        return false;
    }
    let Some(at) = xml.find("<calcPr") else {
        return false;
    };
    let tag = &xml[at..];
    let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
    tag.contains("fullCalcOnLoad=\"1\"") || tag.contains("fullCalcOnLoad=\"true\"")
}

// ------------------------------------------------------------------ macros

/// Content type of a macro-enabled workbook's main part (`.xlsm`).
const XLSM_MAIN_CT: &str = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";
const XLSX_MAIN_CT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const VBA_PROJECT_CT: &str = "application/vnd.ms-office.vbaProject";

/// Whether `bytes` (an `.xlsx`/`.xlsm` package) holds a VBA project.
pub(crate) fn has_macros(bytes: &[u8]) -> bool {
    vba_project(bytes).ok().flatten().is_some()
}

/// The bytes of the VBA project part (`xl/vbaProject.bin`) in `bytes` (an
/// `.xlsx`/`.xlsm` package), if it has one.
pub(crate) fn vba_project_bytes(bytes: &[u8]) -> Option<Vec<u8>> {
    let (_, part, orig) = vba_project(bytes).ok().flatten()?;
    orig.get(&part).ok().flatten()
}

/// The original's VBA project: its relationship (from the workbook) and
/// its part name.
fn vba_project(bytes: &[u8]) -> Result<Option<(Rel, String, Original<'_>)>, String> {
    let orig = Original::new(bytes)?;
    let Some(root) = orig.text("_rels/.rels")? else {
        return Ok(None);
    };
    let root_rels = parse_rels(&root)?;
    let Some(wb) = root_rels
        .iter()
        .find(|r| r.short_kind() == "officeDocument" && !r.external)
        .and_then(|r| resolve("", &r.target))
    else {
        return Ok(None);
    };
    let Some(xml) = orig.text(&rels_part(&wb))? else {
        return Ok(None);
    };
    let found = parse_rels(&xml)?
        .into_iter()
        .filter(|r| !r.external && r.short_kind() == "vbaProject")
        .find_map(|r| resolve(&wb, &r.target).map(|part| (r, part)));
    Ok(found.map(|(r, part)| (r, part, orig)))
}

/// `bytes` with the VBA project of `original` (if any) put back, as a
/// macro-enabled workbook (`.xlsm`), as Excel keeps macros in a workbook it
/// didn't run them in; with `enabled`, a macro-enabled workbook even without
/// one. The project's digital signature is not kept: the workbook changed.
/// `Ok(None)`: nothing to change.
///
/// `edited`, a project edited in Kantor, goes in place of the original's
/// when the workbook is macro-enabled (`enabled`, or an original with
/// macros): an autosave of a plain `.xlsx` leaves it out.
fn with_macros(
    bytes: &[u8],
    original: Option<&[u8]>,
    enabled: bool,
    edited: Option<&VbaSave>,
) -> Result<Option<Vec<u8>>, String> {
    let vba = match original {
        Some(o) => vba_project(o)?,
        None => None,
    };
    let edited = edited.filter(|_| enabled || vba.is_some());
    if vba.is_none() && !enabled && edited.is_none() {
        return Ok(None);
    }
    let mut pkg = Package::read(bytes)?;
    match (edited, vba) {
        (Some(edit), vba) => {
            if let Some(data) = &edit.bytes {
                let (kind, part, code_name) = match &vba {
                    Some((rel, part, orig)) => {
                        (rel.kind.clone(), part.clone(), workbook_code_name(orig)?)
                    }
                    None => (
                        VBA_PROJECT_REL.to_owned(),
                        "xl/vbaProject.bin".to_owned(),
                        None,
                    ),
                };
                let code_name = edit.workbook_code_name.clone().or(code_name);
                add_vba_data(&mut pkg, &kind, &part, data.as_ref().clone(), code_name)?;
                set_sheet_code_names(&mut pkg, &edit.sheet_code_names)?;
            }
            // A removed project: nothing to add (a macro-enabled
            // original's package stays macro-enabled, as its name says).
        }
        (None, Some((rel, vba_part, orig))) => add_vba(&mut pkg, &rel, &vba_part, &orig)?,
        (None, None) => {}
    }
    let types = pkg
        .text(CONTENT_TYPES)?
        .ok_or("no content types")?
        .to_owned();
    let main = format!("ContentType=\"{XLSX_MAIN_CT}\"");
    if !types.contains(&main) && !types.contains(XLSM_MAIN_CT) {
        return Err("the workbook's content type is not a workbook's".into());
    }
    let types = types.replace(&main, &format!("ContentType=\"{XLSM_MAIN_CT}\""));
    pkg.set(CONTENT_TYPES, types.into_bytes());
    Ok(Some(pkg.write()?))
}

const VBA_PROJECT_REL: &str = "http://schemas.microsoft.com/office/2006/relationships/vbaProject";

/// The workbook's code name in `orig`, which the project's ThisWorkbook
/// module goes by.
fn workbook_code_name(orig: &Original) -> Result<Option<String>, String> {
    Ok(orig.text(&rel_source_workbook(orig)?)?.and_then(|xml| {
        let doc = Document::parse(&xml).ok()?;
        let pr = doc
            .root_element()
            .children()
            .find(|c| is_main(*c, "workbookPr"))?;
        pr.attribute("codeName").map(str::to_owned)
    }))
}

/// Put the VBA project `vba_part` of `orig` (linked by `rel`) into `pkg`,
/// with the workbook's code name.
fn add_vba(pkg: &mut Package, rel: &Rel, vba_part: &str, orig: &Original) -> Result<(), String> {
    let data = orig
        .get(vba_part)?
        .ok_or("the VBA project part is missing")?;
    let code_name = workbook_code_name(orig)?;
    add_vba_data(pkg, &rel.kind, vba_part, data, code_name)
}

/// Give the worksheets of `pkg` named in `names` (`(sheet name, code
/// name)`) their code names, where they have none.
fn set_sheet_code_names(pkg: &mut Package, names: &[(String, String)]) -> Result<(), String> {
    if names.is_empty() {
        return Ok(());
    }
    let root_rels = parse_rels(pkg.text("_rels/.rels")?.ok_or("no _rels/.rels")?)?;
    let (_, _, _, sheets) =
        workbook_sheets(&root_rels, &|p: &str| Ok(pkg.text(p)?.map(str::to_owned)))?;
    for s in sheets.iter().filter(|s| matches!(s.kind, SheetKind::Work)) {
        let Some((_, code)) = names.iter().find(|(n, _)| *n == s.name) else {
            continue;
        };
        let Some(xml) = pkg.text(&s.part)?.map(str::to_owned) else {
            continue;
        };
        let doc = Document::parse(&xml).map_err(|e| format!("{}: {e}", s.part))?;
        let root = doc.root_element();
        let edit = match root.children().find(|c| is_main(*c, "sheetPr")) {
            Some(pr) if pr.attribute("codeName").is_some() => None,
            Some(pr) => {
                let at = pr.range().start + "<sheetPr".len();
                xml[pr.range().start..]
                    .starts_with("<sheetPr")
                    .then(|| (at..at, format!(" codeName=\"{}\"", esc_attr(code))))
            }
            None => {
                // CT_Worksheet: sheetPr comes first.
                let at = match root.children().find(|c| c.is_element()) {
                    Some(first) => first.range().start,
                    None => {
                        root.range().start
                            + start_tag_end(&xml[root.range().start..]).ok_or("bad worksheet")?
                    }
                };
                Some((
                    at..at,
                    format!("<sheetPr codeName=\"{}\"/>", esc_attr(code)),
                ))
            }
        };
        if let Some(edit) = edit {
            let new = apply_edits(&xml, vec![edit]);
            drop(doc);
            pkg.set(&s.part, new.into_bytes());
        }
    }
    Ok(())
}

/// Put VBA project `data` into `pkg` as part `vba_part` (relationship type
/// `rel_kind`), with the workbook's code name.
fn add_vba_data(
    pkg: &mut Package,
    rel_kind: &str,
    vba_part: &str,
    data: Vec<u8>,
    code_name: Option<String>,
) -> Result<(), String> {
    let root_rels = parse_rels(pkg.text("_rels/.rels")?.ok_or("no _rels/.rels")?)?;
    let wb = root_rels
        .iter()
        .find(|r| r.short_kind() == "officeDocument" && !r.external)
        .and_then(|r| resolve("", &r.target))
        .ok_or("no workbook part")?;
    let mut wb_rels = match pkg.text(&rels_part(&wb))? {
        Some(x) => parse_rels(x)?,
        None => Vec::new(),
    };
    wb_rels.retain(|r| r.short_kind() != "vbaProject");
    let id = IdAlloc::new(&wb_rels).next();
    wb_rels.push(Rel {
        id,
        kind: rel_kind.to_owned(),
        target: relative(&wb, vba_part),
        external: false,
    });
    pkg.set(&rels_part(&wb), write_rels(&wb_rels).into_bytes());
    pkg.set(vba_part, data);

    if let Some(code_name) = code_name {
        let xml = pkg.text(&wb)?.ok_or("workbook part is missing")?.to_owned();
        let doc = Document::parse(&xml).map_err(|e| format!("{wb}: {e}"))?;
        let root = doc.root_element();
        let edit = match root.children().find(|c| is_main(*c, "workbookPr")) {
            Some(pr) if pr.attribute("codeName").is_some() => None,
            Some(pr) => {
                let at = pr.range().start + "<workbookPr".len();
                (xml[pr.range().start..].starts_with("<workbookPr"))
                    .then(|| (at..at, format!(" codeName=\"{}\"", esc_attr(&code_name))))
            }
            None => {
                // CT_Workbook: fileVersion, fileSharing, workbookPr, ...
                let after = root
                    .children()
                    .rfind(|c| is_main(*c, "fileVersion") || is_main(*c, "fileSharing"));
                let at = match after {
                    Some(n) => n.range().end,
                    None => {
                        let first = root
                            .children()
                            .find(|c| c.is_element())
                            .ok_or("the workbook part is empty")?;
                        first.range().start
                    }
                };
                Some((
                    at..at,
                    format!("<workbookPr codeName=\"{}\"/>", esc_attr(&code_name)),
                ))
            }
        };
        if let Some(edit) = edit {
            let new = apply_edits(&xml, vec![edit]);
            drop(doc);
            pkg.set(&wb, new.into_bytes());
        }
    }

    let mut types = pkg
        .text(CONTENT_TYPES)?
        .ok_or("no content types")?
        .to_owned();
    let ct = ContentTypes::parse(&types)?;
    if ct.of(vba_part) != Some(VBA_PROJECT_CT) {
        let at = types.rfind("</Types>").ok_or("content types not closed")?;
        types.insert_str(
            at,
            &format!(
                "<Override PartName=\"/{}\" ContentType=\"{VBA_PROJECT_CT}\"/>",
                esc_attr(vba_part)
            ),
        );
    }
    pkg.set(CONTENT_TYPES, types.into_bytes());
    Ok(())
}

/// The workbook part of `orig`.
fn rel_source_workbook(orig: &Original) -> Result<String, String> {
    let root = orig.text("_rels/.rels")?.ok_or("no _rels/.rels")?;
    parse_rels(&root)?
        .iter()
        .find(|r| r.short_kind() == "officeDocument" && !r.external)
        .and_then(|r| resolve("", &r.target))
        .ok_or_else(|| "no workbook part".to_owned())
}

// ------------------------------------------------------------------ scripts

const CUSTOM_XML_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
const CUSTOM_XML_PROPS_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps";
const CUSTOM_XML_PROPS_CT: &str =
    "application/vnd.openxmlformats-officedocument.customXmlProperties+xml";
/// The `itemID` of the scripts part's properties (fixed: a save writes the
/// same bytes for the same scripts).
const SCRIPTS_ITEM_ID: &str = "{6B1C5E2A-4F0D-4C3B-9A7E-2D8F1B0C5A31}";

/// The workbook part of `pkg`.
fn workbook_part(pkg: &Package) -> Result<String, String> {
    parse_rels(pkg.text("_rels/.rels")?.ok_or("no _rels/.rels")?)?
        .iter()
        .find(|r| r.short_kind() == "officeDocument" && !r.external)
        .and_then(|r| resolve("", &r.target))
        .ok_or_else(|| "no workbook part".to_owned())
}

/// A custom XML part of Kantor's own (scripts, PLS-SEM models): how it is
/// recognised and its properties' fixed `itemID` and schema.
struct OwnPart {
    is_ours: fn(&str) -> bool,
    item_id: &'static str,
    namespace: &'static str,
}

const SCRIPTS_PART: OwnPart = OwnPart {
    is_ours: crate::scripts::is_scripts_part,
    item_id: SCRIPTS_ITEM_ID,
    namespace: crate::scripts::NAMESPACE,
};

/// The `itemID` of the PLS-SEM models part's properties.
const PLS_ITEM_ID: &str = "{0D5F3B7C-2A41-4E8B-B6C9-71E2A9F04D18}";

const PLS_PART: OwnPart = OwnPart {
    is_ours: crate::pls_models::is_pls_part,
    item_id: PLS_ITEM_ID,
    namespace: crate::pls_models::NAMESPACE,
};

/// The `itemID` of the statistics output part's properties.
const STATS_ITEM_ID: &str = "{9C2E61A4-5B3D-4F70-8E1A-3D6B2C9F7E05}";

const STATS_PART: OwnPart = OwnPart {
    is_ours: crate::stats_output::is_stats_part,
    item_id: STATS_ITEM_ID,
    namespace: crate::stats_output::NAMESPACE,
};

/// The text of the first custom XML part of the workbook in `bytes` that
/// `is_ours` recognises.
fn read_own_part(bytes: &[u8], is_ours: fn(&str) -> bool) -> Result<Option<String>, String> {
    let orig = Original::new(bytes)?;
    let wb = rel_source_workbook(&orig)?;
    let Some(xml) = orig.text(&rels_part(&wb))? else {
        return Ok(None);
    };
    for r in parse_rels(&xml)? {
        if r.external || r.short_kind() != "customXml" {
            continue;
        }
        let Some(part) = resolve(&wb, &r.target) else {
            continue;
        };
        let Some(text) = orig.text(&part)? else {
            continue;
        };
        if is_ours(&text) {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

/// The JavaScript and Python scripts stored in `bytes` (an `.xlsx`/`.xlsm`
/// package), see [`crate::scripts`]. Empty when it has none.
pub(crate) fn read_scripts(bytes: &[u8]) -> Result<Vec<crate::scripts::Script>, String> {
    match read_own_part(bytes, crate::scripts::is_scripts_part)? {
        Some(text) => crate::scripts::from_xml(&text).unwrap_or(Ok(Vec::new())),
        None => Ok(Vec::new()),
    }
}

/// The PLS-SEM models stored in `bytes`, see [`crate::pls_models`].
pub(crate) fn read_pls_models(bytes: &[u8]) -> Result<Vec<crate::pls_models::PlsModel>, String> {
    match read_own_part(bytes, crate::pls_models::is_pls_part)? {
        Some(text) => crate::pls_models::from_xml(&text).unwrap_or(Ok(Vec::new())),
        None => Ok(Vec::new()),
    }
}

/// The statistics output stored in `bytes`, see [`crate::stats_output`].
pub(crate) fn read_stats_output(bytes: &[u8]) -> Result<Option<String>, String> {
    Ok(read_own_part(bytes, crate::stats_output::is_stats_part)?
        .and_then(|text| crate::stats_output::from_xml(&text))
        .filter(|json| !json.trim().is_empty()))
}

/// `bytes` with its statistics output part replaced by one holding `json`
/// (none when it is empty).
fn with_stats_output(bytes: &[u8], json: &str) -> Result<Vec<u8>, String> {
    let xml = (!json.trim().is_empty()).then(|| crate::stats_output::to_xml(json));
    with_own_part(bytes, &STATS_PART, xml)
}

/// `bytes` with its scripts part replaced by one holding `scripts` (none
/// when `scripts` is empty).
fn with_scripts(bytes: &[u8], scripts: &[crate::scripts::Script]) -> Result<Vec<u8>, String> {
    let xml = (!scripts.is_empty()).then(|| crate::scripts::to_xml(scripts));
    with_own_part(bytes, &SCRIPTS_PART, xml)
}

/// `bytes` with its PLS-SEM models part replaced by one holding `models`
/// (none when `models` is empty).
fn with_pls_models(
    bytes: &[u8],
    models: &[crate::pls_models::PlsModel],
) -> Result<Vec<u8>, String> {
    let xml = (!models.is_empty()).then(|| crate::pls_models::to_xml(models));
    with_own_part(bytes, &PLS_PART, xml)
}

/// `bytes` with its `own` part replaced by one holding `xml` (removed when
/// `None`).
fn with_own_part(bytes: &[u8], own: &OwnPart, xml: Option<String>) -> Result<Vec<u8>, String> {
    let mut pkg = Package::read(bytes)?;
    let wb = workbook_part(&pkg)?;
    let wb_rels_part = rels_part(&wb);
    let mut wb_rels = match pkg.text(&wb_rels_part)? {
        Some(x) => parse_rels(x)?,
        None => Vec::new(),
    };
    let mut types = pkg
        .text(CONTENT_TYPES)?
        .ok_or("no content types")?
        .to_owned();
    // The old scripts part, with its properties.
    let mut gone = Vec::new();
    wb_rels.retain(|r| {
        if r.external || r.short_kind() != "customXml" {
            return true;
        }
        let Some(part) = resolve(&wb, &r.target) else {
            return true;
        };
        let ours = pkg.text(&part).ok().flatten().is_some_and(own.is_ours);
        if ours {
            gone.push(part);
        }
        !ours
    });
    for part in gone {
        let item_rels = rels_part(&part);
        if let Some(x) = pkg.text(&item_rels)? {
            for r in parse_rels(x)? {
                if let Some(props) = resolve(&part, &r.target).filter(|_| !r.external) {
                    pkg.remove(&props);
                    types = remove_override(&types, &props)?;
                }
            }
        }
        pkg.remove(&item_rels);
        pkg.remove(&part);
        types = remove_override(&types, &part)?;
    }
    if let Some(xml) = xml {
        let n = (1..)
            .find(|n| {
                !pkg.has(&format!("customXml/item{n}.xml"))
                    && !pkg.has(&format!("customXml/itemProps{n}.xml"))
            })
            .unwrap_or(1);
        let item = format!("customXml/item{n}.xml");
        let props = format!("customXml/itemProps{n}.xml");
        pkg.set(&item, xml.into_bytes());
        pkg.set(
            &props,
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<ds:datastoreItem ds:itemID=\"{}\" xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\"><ds:schemaRefs><ds:schemaRef ds:uri=\"{}\"/></ds:schemaRefs></ds:datastoreItem>",
                own.item_id,
                own.namespace
            )
            .into_bytes(),
        );
        pkg.set(
            &rels_part(&item),
            write_rels(&[Rel {
                id: "rId1".into(),
                kind: CUSTOM_XML_PROPS_REL.into(),
                target: relative(&item, &props),
                external: false,
            }])
            .into_bytes(),
        );
        let id = IdAlloc::new(&wb_rels).next();
        wb_rels.push(Rel {
            id,
            kind: CUSTOM_XML_REL.into(),
            target: relative(&wb, &item),
            external: false,
        });
        let ct = ContentTypes::parse(&types)?;
        let mut add = String::new();
        if ct.of(&item).is_none() {
            add.push_str(&format!(
                "<Override PartName=\"/{}\" ContentType=\"application/xml\"/>",
                esc_attr(&item)
            ));
        }
        if ct.of(&props) != Some(CUSTOM_XML_PROPS_CT) {
            add.push_str(&format!(
                "<Override PartName=\"/{}\" ContentType=\"{CUSTOM_XML_PROPS_CT}\"/>",
                esc_attr(&props)
            ));
        }
        if ct.of(&rels_part(&item)).is_none() {
            add.push_str(&format!(
                "<Override PartName=\"/{}\" ContentType=\"{RELS_CT}\"/>",
                esc_attr(&rels_part(&item))
            ));
        }
        let at = types.rfind("</Types>").ok_or("content types not closed")?;
        types.insert_str(at, &add);
    }
    pkg.set(&wb_rels_part, write_rels(&wb_rels).into_bytes());
    pkg.set(CONTENT_TYPES, types.into_bytes());
    pkg.write()
}

/// `types` without the `<Override>` of `part`.
fn remove_override(types: &str, part: &str) -> Result<String, String> {
    let doc = Document::parse(types).map_err(|e| e.to_string())?;
    let found = doc
        .root_element()
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "Override")
        .find(|n| {
            n.attribute("PartName")
                .map(|p| p.strip_prefix('/').unwrap_or(p))
                .is_some_and(|p| p.eq_ignore_ascii_case(part))
        })
        .map(|n| n.range());
    Ok(match found {
        Some(r) => apply_edits(types, vec![(r, String::new())]),
        None => types.to_owned(),
    })
}

// ------------------------------------------------------------------ packages

/// A zip package held in memory, entry order kept.
#[derive(Clone, Default)]
struct Package {
    /// `(name, data)`; directory entries have names ending in `/` and no data.
    /// Shared, so a copy of the package costs little until parts change.
    entries: Vec<(String, Rc<Vec<u8>>)>,
    /// Lower-cased name -> index (part names are case-insensitive).
    index: HashMap<String, usize>,
}

impl Package {
    fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        let mut pkg = Package::default();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = entry.name().map_err(|e| e.to_string())?.into_owned();
            let mut data = Vec::new();
            if !entry.is_dir() {
                (&mut entry)
                    .take(MAX_PART + 1)
                    .read_to_end(&mut data)
                    .map_err(|e| format!("{name}: {e}"))?;
                if data.len() as u64 > MAX_PART {
                    return Err(format!("{name} is too large"));
                }
            }
            pkg.set(&name, data);
        }
        Ok(pkg)
    }

    fn write(&self) -> Result<Vec<u8>, String> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in &self.entries {
            if name.ends_with('/') {
                zip.add_directory(name.as_str(), options)
                    .map_err(|e| e.to_string())?;
            } else {
                zip.start_file(name.as_str(), options)
                    .map_err(|e| e.to_string())?;
                zip.write_all(data).map_err(|e| e.to_string())?;
            }
        }
        Ok(zip.finish().map_err(|e| e.to_string())?.into_inner())
    }

    fn get(&self, name: &str) -> Option<&[u8]> {
        self.index
            .get(&name.to_lowercase())
            .map(|&i| self.entries[i].1.as_slice())
    }

    fn text(&self, name: &str) -> Result<Option<&str>, String> {
        self.get(name)
            .map(|b| std::str::from_utf8(strip_bom(b)).map_err(|_| format!("{name} is not UTF-8")))
            .transpose()
    }

    fn has(&self, name: &str) -> bool {
        self.index.contains_key(&name.to_lowercase())
    }

    /// A part's text, taken out of the package (empty until set again):
    /// no copy when nothing else shares it.
    fn take_text(&mut self, name: &str) -> Result<Option<String>, String> {
        let Some(&i) = self.index.get(&name.to_lowercase()) else {
            return Ok(None);
        };
        let data = std::mem::take(&mut self.entries[i].1);
        let mut data = Rc::try_unwrap(data).unwrap_or_else(|shared| shared.as_ref().clone());
        if data.starts_with(b"\xEF\xBB\xBF") {
            data.drain(..3);
        }
        String::from_utf8(data)
            .map(Some)
            .map_err(|_| format!("{name} is not UTF-8"))
    }

    fn remove(&mut self, name: &str) {
        let key = name.to_lowercase();
        if self.index.remove(&key).is_none() {
            return;
        }
        self.entries.retain(|(n, _)| n.to_lowercase() != key);
        self.index = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, (n, _))| (n.to_lowercase(), i))
            .collect();
    }

    fn set(&mut self, name: &str, data: Vec<u8>) {
        match self.index.get(&name.to_lowercase()) {
            Some(&i) => self.entries[i].1 = Rc::new(data),
            None => {
                self.index.insert(name.to_lowercase(), self.entries.len());
                self.entries.push((name.to_owned(), Rc::new(data)));
            }
        }
    }

    /// Part names (no directories, no `[Content_Types].xml`).
    fn parts(&self) -> impl Iterator<Item = &str> {
        self.entries
            .iter()
            .map(|(n, _)| n.as_str())
            .filter(|n| !n.ends_with('/') && *n != CONTENT_TYPES)
    }
}

/// The original package, read lazily: only the parts the merge looks at are
/// decompressed.
struct Original<'a> {
    zip: RefCell<zip::ZipArchive<Cursor<&'a [u8]>>>,
    /// Lower-cased name -> name as stored.
    names: HashMap<String, String>,
}

impl<'a> Original<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, String> {
        let zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        let mut names = HashMap::new();
        for n in zip.file_names() {
            let n = n.map_err(|e| e.to_string())?;
            if !n.ends_with('/') {
                names.insert(n.to_lowercase(), n.into_owned());
            }
        }
        Ok(Self {
            zip: RefCell::new(zip),
            names,
        })
    }

    fn has(&self, name: &str) -> bool {
        self.names.contains_key(&name.to_lowercase())
    }

    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(stored) = self.names.get(&name.to_lowercase()) else {
            return Ok(None);
        };
        let mut zip = self.zip.borrow_mut();
        let entry = zip.by_name(stored).map_err(|e| format!("{name}: {e}"))?;
        let mut data = Vec::new();
        entry
            .take(MAX_PART + 1)
            .read_to_end(&mut data)
            .map_err(|e| format!("{name}: {e}"))?;
        if data.len() as u64 > MAX_PART {
            return Err(format!("{name} is too large"));
        }
        Ok(Some(data))
    }

    fn text(&self, name: &str) -> Result<Option<String>, String> {
        self.get(name)?
            .map(|b| {
                String::from_utf8(strip_bom(&b).to_vec())
                    .map_err(|_| format!("{name} is not UTF-8"))
            })
            .transpose()
    }

    /// A worksheet's [`Skeleton`], read without holding its cells in memory.
    fn skeleton(&self, name: &str) -> Result<Option<Skeleton>, String> {
        let Some(stored) = self.names.get(&name.to_lowercase()) else {
            return Ok(None);
        };
        let mut zip = self.zip.borrow_mut();
        let entry = zip.by_name(stored).map_err(|e| format!("{name}: {e}"))?;
        let mut reader = entry.take(MAX_PART);
        let mut out: Vec<u8> = Vec::new();
        let mut buf = vec![0u8; 1 << 20];
        const OPEN: &[u8] = b"<sheetData";
        const CLOSE: &[u8] = b"</sheetData>";
        // 0: before the cells, 1: skipping them, 2: after them.
        let mut state = 0;
        let mut cut_at = 0;
        let mut skipped = 0;
        let mut tail: Vec<u8> = Vec::new(); // the last bytes skipped
        let mut scan_from = 0;
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("{name}: {e}"))?;
            if n == 0 {
                break;
            }
            let mut chunk = &buf[..n];
            if state == 0 {
                out.extend_from_slice(chunk);
                chunk = &[];
                let found = find_bytes(&out[scan_from..], OPEN).map(|i| i + scan_from);
                // Search again from here next time (a tag can span chunks).
                scan_from = found.unwrap_or(out.len().saturating_sub(OPEN.len()));
                // The end of `<sheetData ...>`, once all of it is in.
                if let Some(open) = found
                    && out.len() > open + OPEN.len()
                    && let Some(gt) = out[open..].iter().position(|&b| b == b'>')
                {
                    let gt = open + gt;
                    let boundary = out.get(open + OPEN.len()).copied().unwrap_or(b'>');
                    if !(boundary == b'>' || boundary == b'/' || boundary.is_ascii_whitespace()) {
                        scan_from = open + 1; // `<sheetDataX`: look further
                    } else if out[gt - 1] == b'/' {
                        state = 2; // empty: keep everything
                    } else {
                        cut_at = gt + 1;
                        let rest = out.split_off(cut_at);
                        state = 1;
                        tail = rest;
                    }
                }
            } else if state == 2 {
                out.extend_from_slice(chunk);
                chunk = &[];
            }
            if state == 1 {
                tail.extend_from_slice(chunk);
                match find_bytes(&tail, CLOSE) {
                    Some(i) => {
                        skipped += i;
                        out.extend_from_slice(&tail[i..]);
                        tail = Vec::new();
                        state = 2;
                    }
                    None => {
                        let keep = CLOSE.len().min(tail.len());
                        skipped += tail.len() - keep;
                        tail.drain(..tail.len() - keep);
                    }
                }
            }
        }
        if state == 1 {
            return Err(format!("{name}: <sheetData> is not closed"));
        }
        let bom = out.starts_with(b"\xEF\xBB\xBF");
        let xml = String::from_utf8(out).map_err(|_| format!("{name} is not UTF-8"))?;
        let (xml, shift) = if bom {
            (xml[3..].to_owned(), 3)
        } else {
            (xml, 0)
        };
        let cut = (skipped > 0).then(|| (cut_at - shift, skipped));
        Ok(Some(Skeleton { xml, cut }))
    }
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn strip_bom(b: &[u8]) -> &[u8] {
    b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)
}

// ------------------------------------------------------------------ paths

/// `"xl/worksheets/sheet1.xml" -> "xl/worksheets/"`, `"a.xml" -> ""`.
fn dir_of(part: &str) -> &str {
    part.rfind('/').map_or("", |i| &part[..=i])
}

/// The relationships part of `source` (`""` is the package itself).
fn rels_part(source: &str) -> String {
    if source.is_empty() {
        return "_rels/.rels".to_owned();
    }
    let dir = dir_of(source);
    format!("{dir}_rels/{}.rels", &source[dir.len()..])
}

/// The part a relationship `target` of `source` points to, or `None` if the
/// target is something we don't want to interpret (escapes, URLs, `..` above
/// the root).
fn resolve(source: &str, target: &str) -> Option<String> {
    if target.is_empty() || target.contains(['%', '?', '#', '\\', ':']) {
        return None;
    }
    let joined = match target.strip_prefix('/') {
        Some(abs) => abs.to_owned(),
        None => format!("{}{target}", dir_of(source)),
    };
    let mut segs: Vec<&str> = Vec::new();
    for s in joined.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                segs.pop()?;
            }
            s => segs.push(s),
        }
    }
    (!segs.is_empty()).then(|| segs.join("/"))
}

/// A relative target from `source` to `part`, e.g. `xl/worksheets/sheet1.xml`
/// to `xl/comments1.xml` gives `../comments1.xml`.
fn relative(source: &str, part: &str) -> String {
    let from: Vec<&str> = dir_of(source)
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let to: Vec<&str> = part.split('/').collect();
    let common = from
        .iter()
        .zip(&to[..to.len() - 1])
        .take_while(|(a, b)| a == b)
        .count();
    let mut out = "../".repeat(from.len() - common);
    out.push_str(&to[common..].join("/"));
    out
}

// ------------------------------------------------------------------ relationships

#[derive(Clone, Debug)]
struct Rel {
    id: String,
    kind: String,
    target: String,
    external: bool,
}

impl Rel {
    /// The last segment of the type, e.g. `comments`.
    fn short_kind(&self) -> &str {
        self.kind.rsplit('/').next().unwrap_or_default()
    }
}

fn parse_rels(xml: &str) -> Result<Vec<Rel>, String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.tag_name().name() != "Relationships" || root.tag_name().namespace() != Some(NS_PKG_REL)
    {
        return Err("not a relationships part".into());
    }
    let mut out = Vec::new();
    for r in root.children().filter(|n| n.is_element()) {
        if r.tag_name().name() != "Relationship" {
            return Err(format!("unexpected <{}>", r.tag_name().name()));
        }
        let get = |a: &str| r.attribute(a).map(str::to_owned);
        out.push(Rel {
            id: get("Id").ok_or("relationship without Id")?,
            kind: get("Type").ok_or("relationship without Type")?,
            target: get("Target").ok_or("relationship without Target")?,
            external: r.attribute("TargetMode") == Some("External"),
        });
    }
    Ok(out)
}

fn write_rels(rels: &[Rel]) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{NS_PKG_REL}\">"
    );
    for r in rels {
        out.push_str(&format!(
            "<Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\"{}/>",
            esc_attr(&r.id),
            esc_attr(&r.kind),
            esc_attr(&r.target),
            if r.external {
                " TargetMode=\"External\""
            } else {
                ""
            }
        ));
    }
    out.push_str("</Relationships>");
    out
}

/// The next free `rIdN` ids for a relationships part.
struct IdAlloc {
    used: HashSet<String>,
    next: u32,
}

impl IdAlloc {
    fn new(rels: &[Rel]) -> Self {
        let used: HashSet<String> = rels.iter().map(|r| r.id.clone()).collect();
        let next = rels
            .iter()
            .filter_map(|r| r.id.strip_prefix("rId")?.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            + 1;
        Self { used, next }
    }

    fn next(&mut self) -> String {
        loop {
            let id = format!("rId{}", self.next);
            self.next += 1;
            if self.used.insert(id.clone()) {
                return id;
            }
        }
    }
}

/// Every attribute value in the relationships namespace (`r:id`, `r:embed`...)
/// anywhere under `node`.
fn rel_refs(node: Node) -> BTreeSet<String> {
    node.descendants()
        .filter(|n| n.is_element())
        .flat_map(|n| n.attributes())
        .filter(|a| matches!(a.namespace(), Some(NS_R) | Some(NS_R_STRICT)))
        .map(|a| a.value().to_owned())
        .collect()
}

// ------------------------------------------------------------------ content types

#[derive(Default)]
struct ContentTypes {
    /// Lower-cased extension -> type.
    defaults: HashMap<String, String>,
    /// Lower-cased part name without the leading `/` -> type.
    overrides: HashMap<String, String>,
}

impl ContentTypes {
    fn parse(xml: &str) -> Result<Self, String> {
        let doc = Document::parse(xml).map_err(|e| e.to_string())?;
        let mut ct = ContentTypes::default();
        for n in doc.root_element().children().filter(|n| n.is_element()) {
            let kind = n
                .attribute("ContentType")
                .ok_or("entry without ContentType")?;
            match n.tag_name().name() {
                "Default" => {
                    let ext = n
                        .attribute("Extension")
                        .ok_or("Default without Extension")?;
                    ct.defaults.insert(ext.to_lowercase(), kind.to_owned());
                }
                "Override" => {
                    let part = n.attribute("PartName").ok_or("Override without PartName")?;
                    let part = part.strip_prefix('/').unwrap_or(part);
                    ct.overrides.insert(part.to_lowercase(), kind.to_owned());
                }
                other => return Err(format!("unexpected <{other}> in content types")),
            }
        }
        Ok(ct)
    }

    fn of(&self, part: &str) -> Option<&str> {
        let lower = part.to_lowercase();
        if let Some(t) = self.overrides.get(&lower) {
            return Some(t);
        }
        let file = &lower[dir_of(&lower).len()..];
        let ext = file.rsplit_once('.')?.1;
        self.defaults.get(ext).map(String::as_str)
    }

    fn is_default(&self, part: &str) -> bool {
        !self.overrides.contains_key(&part.to_lowercase())
    }
}

fn extension(part: &str) -> Option<String> {
    let file = &part[dir_of(part).len()..];
    file.rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .filter(|e| !e.is_empty())
}

// ------------------------------------------------------------------ validity

/// Package-level problems of an xlsx: entries that don't unzip, parts without a
/// content type, relationships whose source or target part is missing,
/// duplicate relationship ids. An empty list means the package structure is
/// sound (it says nothing about the XML inside the parts).
pub fn package_problems(bytes: &[u8]) -> Vec<String> {
    match Package::read(bytes) {
        Ok(pkg) => problems_of(&pkg),
        Err(e) => vec![format!("not a readable zip: {e}")],
    }
}

/// [`package_problems`] of a package in memory.
fn problems_of(pkg: &Package) -> Vec<String> {
    let mut out = Vec::new();
    let ct = match pkg.text(CONTENT_TYPES).and_then(|t| {
        t.ok_or_else(|| "missing [Content_Types].xml".to_owned())
            .and_then(ContentTypes::parse)
    }) {
        Ok(ct) => ct,
        Err(e) => return vec![format!("content types: {e}")],
    };
    for part in pkg.parts() {
        if ct.of(part).is_none() {
            out.push(format!("{part}: no content type"));
        }
    }
    for part in ct.overrides.keys() {
        if !pkg.has(part) {
            out.push(format!("content type override for missing part /{part}"));
        }
    }
    let rels_parts: Vec<&str> = pkg
        .parts()
        .filter(|p| p.ends_with(".rels") && dir_of(p).ends_with("_rels/"))
        .collect();
    for rp in rels_parts {
        let dir = dir_of(rp);
        let parent = &dir[..dir.len() - "_rels/".len()];
        let source = format!("{parent}{}", rp[dir.len()..].trim_end_matches(".rels"));
        let source = if rp == "_rels/.rels" { "" } else { &source };
        if !source.is_empty() && !pkg.has(source) {
            out.push(format!("{rp}: source part {source} is missing"));
        }
        let rels = match pkg.text(rp).and_then(|t| parse_rels(t.unwrap_or_default())) {
            Ok(r) => r,
            Err(e) => {
                out.push(format!("{rp}: {e}"));
                continue;
            }
        };
        let mut ids = HashSet::new();
        for r in &rels {
            if !ids.insert(&r.id) {
                out.push(format!("{rp}: duplicate id {}", r.id));
            }
            if r.external {
                continue;
            }
            match resolve(source, &r.target) {
                Some(t) if pkg.has(&t) => {}
                _ => out.push(format!("{rp}: target {} of {} is missing", r.target, r.id)),
            }
        }
    }
    out
}

// ------------------------------------------------------------------ error values

/// Replace error codes OOXML doesn't define. When a formula loses its cached
/// value, the workbook asks for a full recalculation on load.
fn fix_error_values(pkg: &mut Package, notes: &mut Vec<String>) -> Result<(), String> {
    let sheets: Vec<String> = pkg
        .parts()
        .filter(|p| {
            let p = p.to_lowercase();
            p.starts_with("xl/worksheets/") && p.ends_with(".xml") && !p.contains("_rels")
        })
        .map(str::to_owned)
        .collect();
    let mut formulas = 0;
    for part in sheets {
        let Some(xml) = pkg.text(&part)? else {
            continue;
        };
        if !has_invalid_error(xml) {
            continue;
        }
        let fixed = fix_sheet_errors(xml).map_err(|e| format!("{part}: {e}"))?;
        let count = fixed.formulas + fixed.constants;
        if count > 0 {
            notes.push(format!(
                "{part}: {count} cell(s) with an error value Excel doesn't know were saved without it"
            ));
            pkg.set(&part, fixed.xml.into_bytes());
            formulas += fixed.formulas;
        }
    }
    if formulas > 0
        && let Some(wb) = pkg.text("xl/workbook.xml")?
        && wb.matches("<calcPr/>").count() == 1
    {
        let wb = wb.replace("<calcPr/>", "<calcPr fullCalcOnLoad=\"1\"/>");
        pkg.set("xl/workbook.xml", wb.into_bytes());
    }
    Ok(())
}

struct FixedErrors {
    xml: String,
    /// Formula cells whose cached value was removed.
    formulas: usize,
    /// Constant cells changed to `#VALUE!`.
    constants: usize,
}

/// Cheap scan for `<v>#...</v>` values outside [`VALID_ERRORS`].
fn has_invalid_error(xml: &str) -> bool {
    xml.match_indices("<v>#").any(|(i, _)| {
        let rest = &xml[i + 3..];
        let end = rest.find('<').unwrap_or(rest.len());
        !VALID_ERRORS.contains(&&rest[..end])
    })
}

fn fix_sheet_errors(xml: &str) -> Result<FixedErrors, String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut formulas = 0;
    for c in doc.descendants().filter(|n| is_main(*n, "c")) {
        if c.attribute("t") != Some("e") {
            continue;
        }
        let Some(v) = c.children().find(|n| is_main(*n, "v")) else {
            continue;
        };
        let value = v.text().unwrap_or_default().trim();
        if VALID_ERRORS.contains(&value) {
            continue;
        }
        let has_formula = c.children().any(|n| is_main(n, "f"));
        formulas += usize::from(has_formula);
        let mut out = String::from("<c");
        for a in c.attributes() {
            if a.namespace().is_none() && a.name() == "t" && has_formula {
                continue;
            }
            write_attr(&mut out, a, &HashMap::new())?;
        }
        out.push('>');
        for child in c.children() {
            if child.is_element() && is_main(child, "v") {
                if !has_formula {
                    out.push_str("<v>#VALUE!</v>");
                }
                continue;
            }
            write_node(child, &mut out, &HashMap::new())?;
        }
        out.push_str("</c>");
        edits.push((c.range(), out));
    }
    let constants = edits.len() - formulas;
    Ok(FixedErrors {
        xml: apply_edits(xml, edits),
        formulas,
        constants,
    })
}

/// Apply edits from the end of `xml` backwards. At one offset, a replaced
/// element is replaced first and inserts go before it, in the order they
/// were pushed (the schema order of what goes there, e.g. `<pivotCaches>`
/// before `<extLst>`).
fn apply_edits(xml: &str, edits: Vec<(std::ops::Range<usize>, String)>) -> String {
    let mut edits: Vec<_> = edits.into_iter().enumerate().collect();
    edits.sort_by_key(|(i, (r, _))| std::cmp::Reverse((r.start, !r.is_empty(), *i)));
    let mut out = xml.to_owned();
    for (_, (range, text)) in edits {
        out.replace_range(range, &text);
    }
    out
}

fn is_main(n: Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name && n.tag_name().namespace() == Some(NS_MAIN)
}

// ------------------------------------------------------------------ tab colours

/// Set each sheet's `<sheetPr><tabColor>` from `tabs` (IronCalc 0.9.1 reads
/// tab colours but never writes them).
fn write_tab_colors(pkg: &mut Package, tabs: &TabColors) -> Result<(), String> {
    if tabs.values().all(Option::is_none)
        && !pkg
            .entries
            .iter()
            .any(|(n, d)| n.starts_with("xl/worksheets/") && memmem(d, b"tabColor"))
    {
        return Ok(());
    }
    let root_rels = parse_rels(pkg.text("_rels/.rels")?.ok_or("no _rels/.rels")?)?;
    let read = |p: &str| Ok(pkg.text(p)?.map(str::to_owned));
    let (_, _, _, sheets) = workbook_sheets(&root_rels, &read)?;
    for sheet in sheets.into_iter().filter(|s| s.kind == SheetKind::Work) {
        let Some(color) = tabs.get(&sheet.sheet_id) else {
            continue;
        };
        let xml = pkg.text(&sheet.part)?.ok_or("sheet is missing")?;
        if color.is_none() && !xml.contains("tabColor") {
            continue;
        }
        if let Some(fixed) = set_tab_color(xml, color.as_deref())
            .map_err(|e| format!("tab colour of {:?}: {e}", sheet.name))?
        {
            pkg.set(&sheet.part, fixed.into_bytes());
        }
    }
    Ok(())
}

/// The sheet XML with its tab colour set to `color` (attributes of
/// `<tabColor>`), or `None` if nothing changes.
fn set_tab_color(xml: &str, color: Option<&str>) -> Result<Option<String>, String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.lookup_namespace_uri(None) != Some(NS_MAIN) {
        return Err("unexpected namespaces".into());
    }
    let tab = color.map(|c| format!("<tabColor {c}/>"));
    let sheet_pr = root.children().find(|n| is_main(*n, "sheetPr"));
    let edit = match sheet_pr {
        Some(pr) => {
            let mut out = String::from("<sheetPr");
            for a in pr.attributes() {
                write_attr(&mut out, a, &HashMap::new())?;
            }
            let mut inner = String::from(tab.as_deref().unwrap_or_default());
            for child in pr.children().filter(|c| !is_main(*c, "tabColor")) {
                write_node(child, &mut inner, &HashMap::new())?;
            }
            if inner.is_empty() {
                out.push_str("/>");
            } else {
                out.push('>');
                out.push_str(&inner);
                out.push_str("</sheetPr>");
            }
            (pr.range(), out)
        }
        None => {
            let Some(tab) = tab else {
                return Ok(None);
            };
            let Some(first) = root.children().find(|n| n.is_element()) else {
                return Err("empty worksheet".into());
            };
            let at = first.range().start;
            (at..at, format!("<sheetPr>{tab}</sheetPr>"))
        }
    };
    if xml[edit.0.clone()] == edit.1 {
        return Ok(None);
    }
    Ok(Some(apply_edits(xml, vec![edit])))
}

/// A chart sheet part with its view zoomed to `zoom`: the first
/// `<sheetView>`'s `zoomScale` and `zoomToFit` set (other attributes and
/// children kept), or a `<sheetViews>` added after `<sheetPr>`. `None` when
/// nothing changes.
fn set_view_zoom(
    xml: &str,
    zoom: crate::drawing::ChartSheetZoom,
) -> Result<Option<String>, String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.lookup_namespace_uri(None) != Some(NS_MAIN) {
        return Err("unexpected namespaces".into());
    }
    let fit = if zoom.fit { "1" } else { "0" };
    let view = root
        .children()
        .find(|n| is_main(*n, "sheetViews"))
        .and_then(|v| v.children().find(|n| is_main(*n, "sheetView")));
    let edit = match view {
        Some(v) => {
            let end = start_tag_end(&xml[v.range()]).ok_or("sheetView is not closed")?;
            let tag = &xml[v.range().start..v.range().start + end];
            let self_closing = tag.ends_with("/>");
            let mut out = String::from("<sheetView");
            for a in v.attributes() {
                if a.namespace().is_none() && matches!(a.name(), "zoomScale" | "zoomToFit") {
                    continue;
                }
                write_attr_same(&mut out, a, v)?;
            }
            out.push_str(&format!(
                " zoomScale=\"{}\" zoomToFit=\"{fit}\"",
                zoom.scale
            ));
            out.push_str(if self_closing { "/>" } else { ">" });
            (v.range().start..v.range().start + end, out)
        }
        None => {
            let views = format!(
                "<sheetViews><sheetView zoomScale=\"{}\" zoomToFit=\"{fit}\" workbookViewId=\"0\"/></sheetViews>",
                zoom.scale
            );
            let at = match root.children().find(|n| is_main(*n, "sheetPr")) {
                Some(pr) => pr.range().end,
                None => root
                    .children()
                    .find(|n| n.is_element())
                    .map(|n| n.range().start)
                    .ok_or("empty chart sheet")?,
            };
            (at..at, views)
        }
    };
    if xml[edit.0.clone()] == edit.1 {
        return Ok(None);
    }
    Ok(Some(apply_edits(xml, vec![edit])))
}

// ------------------------------------------------------------------ serializing

/// Write `node` for a document whose default namespace is SpreadsheetML and
/// that binds `r:` to the relationships namespace (IronCalc's sheets).
/// Relationship ids are renamed through `ids`. Attributes in other namespaces
/// (`xr:uid` and friends) are dropped; elements in other namespaces are an
/// error, so the caller skips the whole element rather than half of it.
fn write_node(node: Node, out: &mut String, ids: &HashMap<String, String>) -> Result<(), String> {
    write_node_without(node, out, ids, None, None).map(|_| ())
}

/// How carried sheet markup follows rows and columns that moved: ranges in
/// `sqref` and `ref` attributes, page breaks, and validation formulas.
struct Rewrite<'a> {
    moves: &'a Moves,
    /// The sheet the markup is on (`sheetId`).
    home: u32,
    /// Sheet names (lower case) -> `sheetId`, for formulas.
    sheets: &'a HashMap<String, u32>,
}

/// [`write_node`], leaving out the children of `node` named `skip` and
/// moving references with `rw`. Returns `false` if the element was left out
/// because everything it applies to was deleted.
fn write_node_without(
    node: Node,
    out: &mut String,
    ids: &HashMap<String, String>,
    skip: Option<&str>,
    rw: Option<&Rewrite>,
) -> Result<bool, String> {
    if node.is_text() {
        let text = node.text().unwrap_or_default();
        let parent = node
            .parent()
            .map(|p| p.tag_name().name())
            .unwrap_or_default();
        match rw {
            Some(rw) if matches!(parent, "formula" | "formula1" | "formula2") => {
                out.push_str(&esc_text(&rw.moves.formula(text, Some(rw.home), rw.sheets)));
            }
            _ => out.push_str(&esc_text(text)),
        }
        return Ok(true);
    }
    if !node.is_element() {
        return Ok(true);
    }
    let name = node.tag_name();
    if name.namespace() != Some(NS_MAIN) {
        return Err(format!("unsupported element <{}>", name.name()));
    }
    // Attributes that follow moved rows and columns.
    let mut moved: HashMap<&str, String> = HashMap::new();
    if let Some(rw) = rw.filter(|rw| rw.moves.touches(rw.home)) {
        let parent = node
            .parent()
            .map(|p| p.tag_name().name())
            .unwrap_or_default();
        for a in node.attributes().filter(|a| a.namespace().is_none()) {
            let range_attr = a.name() == "sqref"
                || (a.name() == "ref"
                    && matches!(name.name(), "autoFilter" | "sortState" | "sortCondition"));
            if range_attr {
                match rw.moves.sqref(rw.home, a.value()) {
                    Some(v) => moved.insert(a.name(), v),
                    None => return Ok(false),
                };
            } else if a.name() == "id" && name.name() == "brk" {
                let Ok(at) = a.value().parse::<u32>() else {
                    continue;
                };
                let line = if parent == "colBreaks" {
                    rw.moves.cell(rw.home, 0, at).map(|c| c.1)
                } else {
                    rw.moves.cell(rw.home, at, 0).map(|c| c.0)
                };
                match line {
                    Some(v) => moved.insert("id", v.to_string()),
                    None => return Ok(false),
                };
            }
        }
    }
    let mut inner = String::new();
    let mut elements = 0;
    let mut dropped = 0;
    for child in node
        .children()
        .filter(|c| skip.is_none_or(|name| !is_main(*c, name)))
    {
        if write_node_without(child, &mut inner, ids, None, rw)? {
            elements += usize::from(child.is_element());
        } else {
            dropped += 1;
        }
    }
    let list = matches!(
        name.name(),
        "dataValidations" | "rowBreaks" | "colBreaks" | "protectedRanges" | "ignoredErrors"
    );
    if dropped > 0 && elements == 0 && list {
        // A list whose every entry was deleted (e.g. all validations).
        return Ok(false);
    }
    if dropped > 0 && node.attribute("count").is_some() {
        moved.insert("count", elements.to_string());
    }
    out.push('<');
    out.push_str(name.name());
    for a in node.attributes() {
        match moved.get(a.name()).filter(|_| a.namespace().is_none()) {
            Some(v) => out.push_str(&format!(" {}=\"{}\"", a.name(), esc_attr(v))),
            None => write_attr(out, a, ids)?,
        }
    }
    if inner.is_empty() {
        out.push_str("/>");
        return Ok(true);
    }
    out.push('>');
    out.push_str(&inner);
    out.push_str("</");
    out.push_str(name.name());
    out.push('>');
    Ok(true)
}

/// The markup of `node` as written in `src`, with the namespace declarations
/// it inherits added to its start tag, so it can be moved into another
/// document whose default namespace is SpreadsheetML.
/// [`verbatim`] for other modules.
pub(crate) fn verbatim_pub(node: Node, src: &str) -> Result<String, String> {
    verbatim(node, src)
}

fn verbatim(node: Node, src: &str) -> Result<String, String> {
    let range = node.range();
    let text = &src[range.clone()];
    let parent = node.parent();
    let inherited = |ns: &roxmltree::Namespace| {
        parent.is_some_and(|p| {
            p.namespaces()
                .any(|q| q.name() == ns.name() && q.uri() == ns.uri())
        })
    };
    let name_end = text
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .ok_or("broken start tag")?;
    let start_tag = &text[..text.find('>').ok_or("broken start tag")?];
    let mut decls = String::new();
    for ns in node.namespaces().filter(|ns| inherited(ns)) {
        match ns.name() {
            None if ns.uri() == NS_MAIN => {}
            None => return Err("other default namespace".into()),
            Some("xml") => {}
            // Declared here already, or not used inside.
            Some(prefix)
                if start_tag.contains(&format!("xmlns:{prefix}="))
                    || !text.contains(&format!("{prefix}:")) => {}
            Some(prefix) => {
                decls.push_str(&format!(" xmlns:{prefix}=\"{}\"", esc_attr(ns.uri())));
            }
        }
    }
    Ok(format!("{}{decls}{}", &text[..name_end], &text[name_end..]))
}

fn write_attr(
    out: &mut String,
    a: roxmltree::Attribute,
    ids: &HashMap<String, String>,
) -> Result<(), String> {
    let (prefix, value) = match a.namespace() {
        None => ("", a.value()),
        Some(NS_XML) => ("xml:", a.value()),
        Some(NS_R) | Some(NS_R_STRICT) => (
            "r:",
            ids.get(a.value())
                .map(String::as_str)
                .ok_or_else(|| format!("unmapped relationship id {}", a.value()))?,
        ),
        Some(_) => return Ok(()),
    };
    out.push_str(&format!(" {prefix}{}=\"{}\"", a.name(), esc_attr(value)));
    Ok(())
}

pub(crate) fn esc_text(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) fn esc_attr(s: &str) -> String {
    esc_text(s)
        .replace('"', "&quot;")
        .replace('\t', "&#9;")
        .replace('\n', "&#10;")
        .replace('\r', "&#13;")
}

// ------------------------------------------------------------------ merging

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SheetKind {
    Work,
    Chart,
}

struct SheetEntry {
    name: String,
    sheet_id: u32,
    part: String,
    kind: SheetKind,
    /// Position among the workbook's `<sheet>` elements (what `localSheetId`
    /// counts).
    pos: usize,
    /// The `<sheet>` element's `state`, if any.
    state: Option<String>,
    /// The relationship type of the sheet part.
    rel_kind: String,
}

/// The workbook part (from `_rels/.rels`) and its worksheets and chart sheets
/// in tab order. Sheets whose part can't be resolved (and dialog sheets) are
/// left out.
fn workbook_sheets(
    root_rels: &[Rel],
    read: &dyn Fn(&str) -> Result<Option<String>, String>,
) -> Result<(String, Vec<Rel>, String, Vec<SheetEntry>), String> {
    let wb = root_rels
        .iter()
        .find(|r| r.short_kind() == "officeDocument" && !r.external)
        .and_then(|r| resolve("", &r.target))
        .ok_or("no workbook part")?;
    let wb_xml = read(&wb)?.ok_or("workbook part is missing")?;
    let wb_rels = match read(&rels_part(&wb))? {
        Some(x) => parse_rels(&x)?,
        None => Vec::new(),
    };
    let doc = Document::parse(&wb_xml).map_err(|e| format!("{wb}: {e}"))?;
    let mut sheets = Vec::new();
    for (pos, s) in doc
        .descendants()
        .filter(|n| is_main(*n, "sheet"))
        .enumerate()
    {
        let rid = sheet_rid(s);
        let rel = rid.and_then(|id| wb_rels.iter().find(|r| r.id == id));
        let Some(rel) = rel.filter(|r| !r.external) else {
            continue;
        };
        let kind = match rel.short_kind() {
            "worksheet" => SheetKind::Work,
            "chartsheet" => SheetKind::Chart,
            _ => continue,
        };
        let (Some(name), Some(id), Some(part)) = (
            s.attribute("name"),
            s.attribute("sheetId").and_then(|v| v.parse().ok()),
            resolve(&wb, &rel.target),
        ) else {
            continue;
        };
        sheets.push(SheetEntry {
            name: name.to_owned(),
            sheet_id: id,
            part,
            kind,
            pos,
            state: s.attribute("state").map(str::to_owned),
            rel_kind: rel.kind.clone(),
        });
    }
    Ok((wb, wb_rels, wb_xml, sheets))
}

/// The worksheets of a package as `(sheetId, xml)`, each with the inside of
/// `<sheetData>` left out ([`Skeleton`]): for readers of markup IronCalc
/// doesn't model (data validation). Sheets that can't be read are skipped.
pub(crate) fn worksheet_skeletons(bytes: &[u8]) -> Result<Vec<(u32, String)>, String> {
    let orig = Original::new(bytes)?;
    let Some(root) = orig.text("_rels/.rels")? else {
        return Ok(Vec::new());
    };
    let root_rels = parse_rels(&root)?;
    let (_, _, _, sheets) = workbook_sheets(&root_rels, &|name| orig.text(name))?;
    Ok(sheets
        .into_iter()
        .filter(|s| s.kind == SheetKind::Work)
        .filter_map(|s| match orig.skeleton(&s.part) {
            Ok(Some(sk)) => Some((s.sheet_id, sk.xml)),
            _ => None,
        })
        .collect())
}

/// A worksheet's drawing part as the original package has it, with the
/// parts it links to (charts and pictures) read, for showing them.
pub(crate) struct DrawingSource {
    pub sheet_id: u32,
    pub xml: String,
    /// The drawing's relationships: id -> (short type, part).
    pub targets: HashMap<String, (String, String)>,
    /// Chart and picture parts the drawing links to, by name.
    pub parts: HashMap<String, Vec<u8>>,
    /// Macros of the sheet's form controls, by shape id (`cNvPr id`).
    pub controls: HashMap<u32, String>,
}

/// What [`drawing_sources`] reads from a package.
#[derive(Default)]
pub(crate) struct DrawingSources {
    pub drawings: Vec<DrawingSource>,
    /// `xl/theme/theme1.xml` (charts take their colours and fonts from it).
    pub theme: Option<String>,
    /// Every sheet's name and `sheetId` (references in charts name sheets).
    pub sheets: Vec<(String, u32)>,
    /// The chart sheets, in tab order.
    pub chart_sheets: Vec<ChartSheetSource>,
}

/// A chart sheet of a package (`xl/chartsheets/sheetN.xml`).
pub(crate) struct ChartSheetSource {
    pub name: String,
    /// The chart sheet part (what identifies it in later saves: carrying
    /// keeps part names).
    pub part: String,
    /// Its workbook relationship type.
    pub rel_kind: String,
    /// The `<sheet>` element's `state` (`hidden`, `veryHidden`).
    pub state: Option<String>,
    /// The `sheetId`s of the worksheets before it, nearest first: saving
    /// puts it back after the first of them still there ([`sheet_slots`]).
    pub before: Vec<u32>,
    pub drawing: Option<DrawingSource>,
    /// The chart sheet part's XML (its print settings).
    pub xml: Option<String>,
    /// The chart sheet part and every part it links to, as opened: a save
    /// puts them back when the package being carried from no longer has
    /// them (a chart sheet deleted, saved, then the deletion undone).
    pub bundle: Vec<BundlePart>,
}

/// A part of a [`ChartSheetSource::bundle`].
#[derive(Clone, Debug)]
pub(crate) struct BundlePart {
    pub name: String,
    pub data: Vec<u8>,
    pub content_type: String,
}

/// `part` and every part it links to (internal relationships, followed
/// recursively), with their content types. Empty when any of them can't be
/// read.
fn part_bundle(orig: &Original<'_>, ct: &ContentTypes, part: &str) -> Vec<BundlePart> {
    fn walk(
        orig: &Original<'_>,
        ct: &ContentTypes,
        part: &str,
        out: &mut Vec<BundlePart>,
    ) -> Option<()> {
        if out.iter().any(|p| p.name == part) {
            return Some(());
        }
        out.push(BundlePart {
            name: part.to_owned(),
            data: orig.get(part).ok()??,
            content_type: ct.of(part)?.to_owned(),
        });
        let rp = rels_part(part);
        let Some(xml) = orig.text(&rp).ok()? else {
            return Some(());
        };
        let rels = parse_rels(&xml).ok()?;
        out.push(BundlePart {
            name: rp,
            data: xml.into_bytes(),
            content_type: RELS_CT.to_owned(),
        });
        for rel in rels.iter().filter(|r| !r.external) {
            if NEVER_CARRY.contains(&rel.short_kind()) {
                return None;
            }
            walk(orig, ct, &resolve(part, &rel.target)?, out)?;
        }
        Some(())
    }
    let mut out = Vec::new();
    match walk(orig, ct, part, &mut out) {
        Some(()) => out,
        None => Vec::new(),
    }
}

/// The drawings of the worksheets of `bytes`. Parts that can't be read are
/// skipped (they are still carried on save).
pub(crate) fn drawing_sources(bytes: &[u8]) -> Result<DrawingSources, String> {
    let orig = Original::new(bytes)?;
    let mut out = DrawingSources::default();
    let Some(root) = orig.text("_rels/.rels")? else {
        return Ok(out);
    };
    let root_rels = parse_rels(&root)?;
    let (wb, wb_rels, _, sheets) = workbook_sheets(&root_rels, &|name| orig.text(name))?;
    out.sheets = sheets
        .iter()
        .map(|s| (s.name.clone(), s.sheet_id))
        .collect();
    out.theme = wb_rels
        .iter()
        .find(|r| r.short_kind() == "theme" && !r.external)
        .and_then(|r| resolve(&wb, &r.target))
        .and_then(|t| orig.text(&t).ok().flatten());
    let ct = if sheets.iter().any(|s| s.kind == SheetKind::Chart) {
        orig.text(CONTENT_TYPES)
            .ok()
            .flatten()
            .and_then(|x| ContentTypes::parse(&x).ok())
    } else {
        None
    };
    for (i, s) in sheets.iter().enumerate() {
        let drawing = sheet_drawing(&orig, s);
        match s.kind {
            SheetKind::Work => out.drawings.extend(drawing),
            SheetKind::Chart => out.chart_sheets.push(ChartSheetSource {
                name: s.name.clone(),
                part: s.part.clone(),
                rel_kind: s.rel_kind.clone(),
                state: s.state.clone(),
                bundle: ct
                    .as_ref()
                    .map(|ct| part_bundle(&orig, ct, &s.part))
                    .unwrap_or_default(),
                before: sheets[..i]
                    .iter()
                    .rev()
                    .filter(|w| w.kind == SheetKind::Work)
                    .map(|w| w.sheet_id)
                    .collect(),
                drawing,
                xml: orig.text(&s.part).ok().flatten(),
            }),
        }
    }
    Ok(out)
}

/// The drawing of a worksheet or chart sheet (`<drawing r:id>`; a sheet
/// has at most one), with the charts and pictures it links to.
fn sheet_drawing(orig: &Original<'_>, s: &SheetEntry) -> Option<DrawingSource> {
    let sheet_rels = orig.text(&rels_part(&s.part)).ok().flatten()?;
    let sheet_rels = parse_rels(&sheet_rels).ok()?;
    // Its relationship says which, without reading the sheet's cells.
    let part = sheet_rels
        .iter()
        .find(|r| r.short_kind() == "drawing" && !r.external)
        .and_then(|r| resolve(&s.part, &r.target))?;
    let xml = orig.text(&part).ok().flatten()?;
    let rels = match orig.text(&rels_part(&part)).ok().flatten() {
        Some(x) => parse_rels(&x).unwrap_or_default(),
        None => Vec::new(),
    };
    let mut targets = HashMap::new();
    let mut parts = HashMap::new();
    for r in rels.iter().filter(|r| !r.external) {
        let Some(t) = resolve(&part, &r.target) else {
            continue;
        };
        if matches!(r.short_kind(), "chart" | "chartEx" | "image")
            && !parts.contains_key(&t)
            && let Ok(Some(data)) = orig.get(&t)
        {
            parts.insert(t.clone(), data);
        }
        targets.insert(r.id.clone(), (r.short_kind().to_owned(), t));
    }
    let controls = control_macros(orig, s, &sheet_rels);
    Some(DrawingSource {
        sheet_id: s.sheet_id,
        xml,
        targets,
        parts,
        controls,
    })
}

/// The macros of a sheet's form controls (buttons), by shape id: the
/// sheet's `<control shapeId><controlPr macro>`, else the legacy VML
/// shape's `<x:FmlaMacro>`. Only read when the sheet has controls.
fn control_macros(orig: &Original<'_>, s: &SheetEntry, rels: &[Rel]) -> HashMap<u32, String> {
    let mut out = HashMap::new();
    if !rels.iter().any(|r| r.short_kind() == "ctrlProp") {
        return out;
    }
    if let Ok(Some(sheet)) = orig.text(&s.part) {
        let mut rest = sheet.as_str();
        while let Some(at) = find_tag(rest, "control") {
            rest = &rest[at..];
            let end = rest.find("</control>").unwrap_or(rest.len());
            let block = &rest[..end];
            let start_tag = &block[..block.find('>').unwrap_or(block.len())];
            if let Some(id) = tag_attr(start_tag, "shapeId").and_then(|v| v.parse().ok())
                && let Some(pr) = find_tag(block, "controlPr")
            {
                let pr = &block[pr..];
                let pr = &pr[..pr.find('>').unwrap_or(pr.len())];
                if let Some(m) = tag_attr(pr, "macro").filter(|m| !m.is_empty()) {
                    out.insert(id, unescape_xml(&m));
                }
            }
            rest = &rest[end.max(1)..];
        }
    }
    let vml = rels
        .iter()
        .filter(|r| r.short_kind() == "vmlDrawing" && !r.external)
        .filter_map(|r| resolve(&s.part, &r.target));
    for part in vml {
        let Ok(Some(text)) = orig.text(&part) else {
            continue;
        };
        let mut rest = text.as_str();
        while let Some(at) = rest.find("<v:shape ") {
            rest = &rest[at..];
            let end = rest.find("</v:shape>").unwrap_or(rest.len());
            let block = &rest[..end];
            let start_tag = &block[..block.find('>').unwrap_or(block.len())];
            let id = tag_attr(start_tag, "o:spid")
                .or_else(|| tag_attr(start_tag, "id"))
                .and_then(|v| v.rsplit(['s', 'S']).next()?.parse::<u32>().ok());
            if let Some(id) = id
                && let Some(m) = block.find("<x:FmlaMacro>")
            {
                let m = &block[m + "<x:FmlaMacro>".len()..];
                if let Some(e) = m.find("</x:FmlaMacro>") {
                    let name = unescape_xml(m[..e].trim());
                    if !name.is_empty() {
                        out.entry(id).or_insert(name);
                    }
                }
            }
            rest = &rest[end.max(1)..];
        }
    }
    out
}

/// Where the next start tag `name` (any prefix) is in `xml`.
fn find_tag(xml: &str, name: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = xml[from..].find('<') {
        let at = from + i;
        let tag = &xml[at + 1..];
        let local = tag
            .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .next()
            .unwrap_or_default();
        let local = local.rsplit(':').next().unwrap_or_default();
        if local == name {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

/// The value of attribute `name` in start tag `tag`.
fn tag_attr(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(i) = rest.find(name) {
        let ok = rest[..i].ends_with(char::is_whitespace);
        let after = rest[i + name.len()..].trim_start();
        if ok && let Some(v) = after.strip_prefix('=') {
            let v = v.trim_start();
            let q = v.chars().next()?;
            if q == '"' || q == '\'' {
                let end = v[1..].find(q)?;
                return Some(v[1..1 + end].to_owned());
            }
        }
        rest = &rest[i + name.len()..];
    }
    None
}

fn unescape_xml(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The bytes of part `name` of package `bytes`.
pub(crate) fn read_part(bytes: &[u8], name: &str) -> Result<Vec<u8>, String> {
    Original::new(bytes)?
        .get(name)?
        .ok_or_else(|| format!("{name} is missing"))
}

/// A pivot table of a package, with its cache.
pub(crate) struct PivotSource {
    pub sheet_id: u32,
    /// `xl/pivotTables/pivotTable1.xml` and its XML.
    pub part: String,
    pub xml: String,
    /// The cache definition part and its XML.
    pub cache_part: String,
    pub cache_xml: String,
    /// The cache records part, if the cache has one.
    pub records_part: Option<String>,
}

/// The pivot tables of the worksheets of `bytes`. Parts that can't be read
/// are skipped (they are still carried on save).
pub(crate) fn pivot_sources(bytes: &[u8]) -> Result<Vec<PivotSource>, String> {
    let orig = Original::new(bytes)?;
    let mut out = Vec::new();
    if !orig.names.keys().any(|n| n.starts_with("xl/pivottables/")) {
        return Ok(out);
    }
    let Some(root) = orig.text("_rels/.rels")? else {
        return Ok(out);
    };
    let root_rels = parse_rels(&root)?;
    let (_, _, _, sheets) = workbook_sheets(&root_rels, &|name| orig.text(name))?;
    let target_of = |source: &str, kind: &str| -> Option<String> {
        let rels = parse_rels(&orig.text(&rels_part(source)).ok()??).ok()?;
        rels.iter()
            .find(|r| r.short_kind() == kind && !r.external)
            .and_then(|r| resolve(source, &r.target))
    };
    for s in sheets.iter().filter(|s| s.kind == SheetKind::Work) {
        let Some(sheet_rels) = orig.text(&rels_part(&s.part)).ok().flatten() else {
            continue;
        };
        let Ok(sheet_rels) = parse_rels(&sheet_rels) else {
            continue;
        };
        for r in sheet_rels
            .iter()
            .filter(|r| r.short_kind() == "pivotTable" && !r.external)
        {
            let Some(part) = resolve(&s.part, &r.target) else {
                continue;
            };
            let Some(xml) = orig.text(&part).ok().flatten() else {
                continue;
            };
            let Some(cache_part) = target_of(&part, "pivotCacheDefinition") else {
                continue;
            };
            let Some(cache_xml) = orig.text(&cache_part).ok().flatten() else {
                continue;
            };
            let records_part = target_of(&cache_part, "pivotCacheRecords");
            out.push(PivotSource {
                sheet_id: s.sheet_id,
                part,
                xml,
                cache_part,
                cache_xml,
                records_part,
            });
        }
    }
    Ok(out)
}

/// The slicer and timeline parts of a package, as `slicer::Slicers` reads
/// them.
#[derive(Default)]
pub(crate) struct SlicerSources {
    /// Slicer caches and timeline caches: `(part, xml)`.
    pub caches: Vec<(String, String)>,
    /// Slicer and timeline parts of each worksheet: `(sheetId, part, xml)`.
    pub sheets: Vec<(u32, String, String)>,
    /// The tables' `id` and `name` (table slicers name their table by id).
    pub tables: Vec<(u32, String)>,
}

pub(crate) fn slicer_sources(bytes: &[u8]) -> Result<SlicerSources, String> {
    let orig = Original::new(bytes)?;
    let mut out = SlicerSources::default();
    let mut names: Vec<&String> = orig.names.values().collect();
    names.sort();
    let has_any = names.iter().any(|n| {
        let l = n.to_lowercase();
        l.starts_with("xl/slicercaches/") || l.starts_with("xl/timelinecaches/")
    });
    if !has_any {
        return Ok(out);
    }
    for n in &names {
        let l = n.to_lowercase();
        let cache = (l.starts_with("xl/slicercaches/") || l.starts_with("xl/timelinecaches/"))
            && l.ends_with(".xml");
        if cache && let Some(xml) = orig.text(n)? {
            out.caches.push(((*n).clone(), xml));
        }
        if l.starts_with("xl/tables/")
            && l.ends_with(".xml")
            && let Some(xml) = orig.text(n)?
            && let Ok(doc) = Document::parse(&xml)
        {
            let root = doc.root_element();
            if let (Some(id), Some(name)) = (
                root.attribute("id").and_then(|i| i.parse().ok()),
                root.attribute("name"),
            ) {
                out.tables.push((id, name.to_owned()));
            }
        }
    }
    let Some(root) = orig.text("_rels/.rels")? else {
        return Ok(out);
    };
    let root_rels = parse_rels(&root)?;
    let (_, _, _, sheets) = workbook_sheets(&root_rels, &|name| orig.text(name))?;
    for s in sheets.iter().filter(|s| s.kind == SheetKind::Work) {
        let Some(sheet_rels) = orig.text(&rels_part(&s.part)).ok().flatten() else {
            continue;
        };
        let Ok(sheet_rels) = parse_rels(&sheet_rels) else {
            continue;
        };
        for r in sheet_rels
            .iter()
            .filter(|r| matches!(r.short_kind(), "slicer" | "timeline") && !r.external)
        {
            let Some(part) = resolve(&s.part, &r.target) else {
                continue;
            };
            if let Some(xml) = orig.text(&part).ok().flatten() {
                out.sheets.push((s.sheet_id, part, xml));
            }
        }
    }
    Ok(out)
}

/// Whether `node` and everything in it is plain SpreadsheetML: no element or
/// attribute in another namespace (which [`write_node`] drops, e.g. `xr:uid`,
/// as IronCalc's sheets don't declare them ignorable).
fn only_main(node: Node) -> bool {
    node.descendants().filter(|n| n.is_element()).all(|n| {
        n.tag_name().namespace() == Some(NS_MAIN) && n.attributes().all(|a| a.namespace().is_none())
    })
}

fn sheet_rid<'a>(s: Node<'a, '_>) -> Option<&'a str> {
    s.attributes()
        .find(|a| matches!(a.namespace(), Some(NS_R) | Some(NS_R_STRICT)) && a.name() == "id")
        .map(|a| a.value())
}

/// A worksheet's XML with the inside of `<sheetData>` left out: all the merge
/// looks at, and cheap to parse however many cells the sheet has.
struct Skeleton {
    xml: String,
    /// `(offset, length)` of the cells left out, in the full XML.
    cut: Option<(usize, usize)>,
}

impl Skeleton {
    fn new(full: &str) -> Skeleton {
        let cut = (|| {
            let open = full
                .match_indices("<sheetData")
                .map(|(i, _)| i)
                .find(|&i| {
                    full[i + "<sheetData".len()..]
                        .starts_with(|c: char| c == '>' || c == '/' || c.is_whitespace())
                })?;
            let gt = open + full[open..].find('>')?;
            if full.as_bytes()[gt - 1] == b'/' {
                return None;
            }
            let close = full.rfind("</sheetData>")?;
            (close > gt).then_some((gt + 1, close - gt - 1))
        })();
        match cut {
            Some((at, len)) => Skeleton {
                xml: format!("{}{}", &full[..at], &full[at + len..]),
                cut,
            },
            None => Skeleton {
                xml: full.to_owned(),
                cut: None,
            },
        }
    }

    /// An offset in [`Skeleton::xml`] as an offset in the full XML.
    fn full_offset(&self, at: usize) -> usize {
        match self.cut {
            Some((cut, len)) if at > cut => at + len,
            _ => at,
        }
    }
}

/// What gets added to the new package.
struct Merge<'o, 'a> {
    orig: &'o Original<'a>,
    orig_ct: ContentTypes,
    new_ct: ContentTypes,
    /// Original part names to copy (including their own `.rels` parts).
    copy: BTreeSet<String>,
    /// Lower-cased names of parts IronCalc wrote.
    written: HashSet<String>,
    /// Parts copied with changes (tables with renamed columns or moved).
    replaced: HashMap<String, Vec<u8>>,
    /// The sheet (`sheetId`) a carried part belongs to, for parts whose
    /// references are relative to it (comments, drawings, tables).
    home: HashMap<String, u32>,
    /// Sheet names of the original (lower case) -> `sheetId`.
    sheets: HashMap<String, u32>,
    moves: &'o Moves,
    /// Drawing objects edited, by `sheetId`.
    drawings: &'o HashMap<u32, Vec<crate::drawing::SaveEdit>>,
    /// Ranges of the saved sheets (full XML) to cut: IronCalc's conditional
    /// formats where the original's are carried.
    removals: HashMap<String, Vec<std::ops::Range<usize>>>,
    /// Conditional formats: some sheet's were carried from the original /
    /// some sheet's could not be (IronCalc's stay, with IronCalc's dxfs).
    cf_carried: bool,
    cf_failed: bool,
    /// Parts not to carry (deleted pivot tables), lower case.
    dropped: HashSet<String>,
    /// Parts put back that the original doesn't have (a chart sheet an
    /// earlier save of the session left out), written as they are.
    restored: Vec<BundlePart>,
}

impl Merge<'_, '_> {
    /// Plan copying `part` and everything it links to. Nothing is planned if
    /// any of it can't be carried.
    fn carry(&mut self, part: &str) -> Result<(), String> {
        self.carry_for(part, None)
    }

    /// [`Merge::carry`], noting that the new parts belong to sheet `home`.
    fn carry_for(&mut self, part: &str, home: Option<u32>) -> Result<(), String> {
        let mut plan = self.copy.clone();
        self.carry_into(part, &mut plan)?;
        if let Some(home) = home {
            for p in plan.difference(&self.copy) {
                self.home.entry(p.clone()).or_insert(home);
            }
        }
        self.copy = plan;
        Ok(())
    }

    fn carry_into(&self, part: &str, plan: &mut BTreeSet<String>) -> Result<(), String> {
        if plan.contains(part) {
            return Ok(());
        }
        if self.written.contains(&part.to_lowercase()) {
            return Err(format!("{part} is a part Kantor writes itself"));
        }
        if !self.orig.has(part) {
            return Err(format!("{part} is missing in the original"));
        }
        if self.orig_ct.of(part).is_none() {
            return Err(format!("{part} has no content type in the original"));
        }
        plan.insert(part.to_owned());
        let rp = rels_part(part);
        let Some(xml) = self.orig.text(&rp)? else {
            return Ok(());
        };
        if self.written.contains(&rp.to_lowercase()) {
            return Err(format!("{rp} is a part Kantor writes itself"));
        }
        plan.insert(rp.clone());
        for rel in parse_rels(&xml).map_err(|e| format!("{rp}: {e}"))? {
            if rel.external {
                continue;
            }
            if NEVER_CARRY.contains(&rel.short_kind()) {
                return Err(format!("{part} links to a {}", rel.short_kind()));
            }
            let target = resolve(part, &rel.target)
                .ok_or_else(|| format!("{rp}: can't follow target {}", rel.target))?;
            self.carry_into(&target, plan)?;
        }
        Ok(())
    }

    /// Copy the planned parts and register their content types. Parts with
    /// cell references follow the rows and columns that moved.
    fn apply(&self, new: &mut Package, notes: &mut Vec<String>) -> Result<(), String> {
        let mut ct_entries = String::new();
        let mut added_defaults: HashSet<String> = HashSet::new();
        for part in &self.copy {
            let data = match self.replaced.get(part) {
                Some(d) => d.clone(),
                None => self
                    .orig
                    .get(part)?
                    .ok_or_else(|| format!("{part} vanished"))?,
            };
            let kind = self
                .orig_ct
                .of(part)
                .ok_or_else(|| format!("{part} has no content type"))?;
            let edited = self
                .home
                .get(part)
                .is_some_and(|h| self.drawings.contains_key(h));
            let data = if (self.moves.is_empty() && !edited) || self.replaced.contains_key(part) {
                data
            } else {
                match move_part(part, kind, &data, self.home.get(part).copied(), self) {
                    Ok(Some(moved)) => moved,
                    Ok(None) => data,
                    Err(e) => {
                        notes.push(format!(
                            "{part}: could not follow the inserted or deleted rows and columns ({e}); kept as it was"
                        ));
                        data
                    }
                }
            };
            new.set(part, data);
            if self.new_ct.of(part) == Some(kind) {
                continue;
            }
            // A Default the original used carries over as a Default (one per
            // extension, so the type is the same for every part that uses it).
            match extension(part) {
                Some(ext)
                    if self.orig_ct.is_default(part)
                        && !self.new_ct.defaults.contains_key(&ext) =>
                {
                    if !added_defaults.contains(&ext) {
                        ct_entries.push_str(&format!(
                            "<Default Extension=\"{}\" ContentType=\"{}\"/>",
                            esc_attr(&ext),
                            esc_attr(kind)
                        ));
                        added_defaults.insert(ext);
                    }
                }
                _ => ct_entries.push_str(&format!(
                    "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
                    esc_attr(part),
                    esc_attr(kind)
                )),
            }
        }
        for b in &self.restored {
            new.set(&b.name, b.data.clone());
            if b.content_type != RELS_CT && self.new_ct.of(&b.name) != Some(&b.content_type) {
                ct_entries.push_str(&format!(
                    "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
                    esc_attr(&b.name),
                    esc_attr(&b.content_type)
                ));
            }
        }
        if !ct_entries.is_empty() {
            let xml = new
                .text(CONTENT_TYPES)?
                .ok_or("missing content types")?
                .to_owned();
            let at = xml.rfind("</Types>").ok_or("content types not closed")?;
            let mut xml = xml;
            xml.insert_str(at, &ct_entries);
            new.set(CONTENT_TYPES, xml.into_bytes());
        }
        Ok(())
    }
}

/// Whether `needle` occurs in `hay` (as text when both are UTF-8: the
/// standard library's substring search is much faster than a byte window).
fn memmem(hay: &[u8], needle: &[u8]) -> bool {
    match (std::str::from_utf8(hay), std::str::from_utf8(needle)) {
        (Ok(h), Ok(n)) => h.contains(n),
        _ => hay.windows(needle.len()).any(|w| w == needle),
    }
}

/// Relationships to add to one rels part of the new package.
struct RelAdds {
    source: String,
    rels: Vec<Rel>,
}

/// Carry what IronCalc dropped from `original` into `new`. Returns whether
/// anything was added.
fn merge(
    new: &mut Package,
    original: &[u8],
    ctx: &Context,
    notes: &mut Vec<String>,
) -> Result<bool, String> {
    let orig = Original::new(original)?;
    let orig_ct = ContentTypes::parse(
        &orig
            .text(CONTENT_TYPES)?
            .ok_or("original has no content types")?,
    )?;
    let new_ct = ContentTypes::parse(new.text(CONTENT_TYPES)?.ok_or("no content types")?)?;
    let written: HashSet<String> = new.parts().map(str::to_lowercase).collect();

    // Package level.
    let orig_root = parse_rels(
        &orig
            .text("_rels/.rels")?
            .ok_or("original has no _rels/.rels")?,
    )?;
    let new_root = parse_rels(new.text("_rels/.rels")?.ok_or("no _rels/.rels")?)?;
    let orig_read = |p: &str| orig.text(p);
    let (orig_wb, orig_wb_rels, orig_wb_xml, orig_sheets) =
        workbook_sheets(&orig_root, &orig_read)?;
    let new_read = |p: &str| Ok(new.text(p)?.map(str::to_owned));
    let (new_wb, new_wb_rels, new_wb_xml, new_sheets) = workbook_sheets(&new_root, &new_read)?;
    // Sheets renamed since the original: carried formulas naming them get
    // the new name.
    let renames: HashMap<u32, String> = new_sheets
        .iter()
        .filter(|n| n.kind == SheetKind::Work)
        .filter_map(|n| {
            let o = orig_sheets
                .iter()
                .find(|o| o.kind == SheetKind::Work && o.sheet_id == n.sheet_id)?;
            (o.name != n.name).then(|| (n.sheet_id, n.name.clone()))
        })
        .collect();
    let renamed_moves;
    let ctx = if renames.is_empty() {
        ctx
    } else {
        renamed_moves = ctx.moves.clone().with_renames(renames);
        &Context {
            moves: &renamed_moves,
            ..*ctx
        }
    };

    let mut m = Merge {
        orig: &orig,
        orig_ct,
        new_ct,
        copy: BTreeSet::new(),
        written,
        replaced: HashMap::new(),
        home: HashMap::new(),
        sheets: orig_sheets
            .iter()
            .map(|s| (s.name.to_lowercase(), s.sheet_id))
            .collect(),
        moves: ctx.moves,
        drawings: ctx.drawings,
        removals: HashMap::new(),
        cf_carried: false,
        cf_failed: false,
        dropped: HashSet::new(),
        restored: Vec::new(),
    };
    m.dropped = ctx.pivots.dropped.clone();
    m.replaced.extend(
        ctx.pivots
            .replaced
            .iter()
            .filter(|(part, _)| orig.has(part))
            .map(|(part, data)| (part.clone(), data.clone())),
    );
    let mut adds: Vec<RelAdds> = Vec::new();
    let mut sheet_edits: Vec<(String, Vec<Insert>)> = Vec::new();

    let none = BTreeSet::new();
    adds.push(carry_implicit(
        &mut m,
        Level {
            label: "package",
            orig_source: "",
            new_source: "",
            orig_rels: &orig_root,
            new_rels: &new_root,
            explicit: &none,
            quiet: &none,
        },
        notes,
    ));

    // Chart sheets (IronCalc has no chart sheets): their parts, and where
    // they go in the new workbook's sheet list.
    let mut wb_ids = IdAlloc::new(&new_wb_rels);
    let charts = carry_chart_sheets(
        &mut m,
        &orig_sheets,
        &new_sheets,
        &new_wb,
        &mut wb_ids,
        ctx.chart_sheets,
        notes,
    );
    let chart_rids: BTreeSet<String> = orig_sheets
        .iter()
        .filter(|s| s.kind == SheetKind::Chart)
        .filter_map(|s| {
            orig_wb_rels
                .iter()
                .find(|r| resolve(&orig_wb, &r.target).as_deref() == Some(s.part.as_str()))
                .map(|r| r.id.clone())
        })
        .collect();

    // Workbook level.
    let wb_refs = Document::parse(&orig_wb_xml)
        .map(|d| rel_refs(d.root()))
        .map_err(|e| format!("{orig_wb}: {e}"))?;
    // Chart sheets not kept were reported by `carry_chart_sheets`; pivot
    // caches are carried with the pivot tables that use them
    // ([`carry_pivot_caches`]).
    let mut quiet = chart_rids;
    quiet.extend(
        orig_wb_rels
            .iter()
            .filter(|r| {
                matches!(
                    r.short_kind(),
                    "pivotCacheDefinition" | "slicerCache" | "timelineCache"
                )
            })
            .map(|r| r.id.clone()),
    );
    let mut wb_adds = carry_implicit(
        &mut m,
        Level {
            label: "workbook",
            orig_source: &orig_wb,
            new_source: &new_wb,
            orig_rels: &orig_wb_rels,
            new_rels: &new_wb_rels,
            explicit: &wb_refs,
            quiet: &quiet,
        },
        notes,
    );
    // The chart sheets' ids were taken first; keep the implicit ones unique.
    let mut taken: HashSet<String> = charts.iter().map(|c| c.rel.id.clone()).collect();
    for r in &mut wb_adds.rels {
        while taken.contains(&r.id) {
            r.id = wb_ids.next();
        }
        taken.insert(r.id.clone());
    }
    wb_adds.rels.extend(charts.iter().map(|c| c.rel.clone()));
    adds.push(wb_adds);

    // Sheet level, matched by sheetId.
    let mut ids_seen = HashSet::new();
    let unique_ids = orig_sheets.iter().all(|s| ids_seen.insert(s.sheet_id));
    for os in orig_sheets.iter().filter(|s| s.kind == SheetKind::Work) {
        let Some(ns) = new_sheets.iter().find(|n| n.sheet_id == os.sheet_id) else {
            if orig.has(&rels_part(&os.part)) {
                notes.push(format!(
                    "sheet {:?} was deleted: its comments, drawings and other extras are dropped",
                    os.name
                ));
            }
            continue;
        };
        if !unique_ids {
            notes.push(format!(
                "sheet {:?}: the original has duplicate sheet ids, its extras are dropped",
                os.name
            ));
            continue;
        }
        if let Some((add, edit)) = carry_sheet(&mut m, new, os, ns, ctx, notes)? {
            adds.push(add);
            if !edit.is_empty() {
                sheet_edits.push((ns.part.clone(), edit));
            }
        }
    }

    // Pivot caches the carried pivot tables use: workbook relationships and
    // the `<pivotCaches>` list.
    let (cache_rels, pivot_caches) = carry_pivot_caches(
        &m,
        &orig_wb,
        &orig_wb_xml,
        &orig_wb_rels,
        &new_wb,
        &mut wb_ids,
        &taken,
        notes,
    )?;
    if !cache_rels.is_empty() {
        adds.push(RelAdds {
            source: new_wb.clone(),
            rels: cache_rels,
        });
    }
    // Slicer and timeline caches (workbook extensions), with their parts.
    for r in adds
        .iter()
        .filter(|a| a.source == new_wb)
        .flat_map(|a| &a.rels)
    {
        taken.insert(r.id.clone());
    }
    let (ext_rels, wb_exts) = carry_workbook_extensions(
        &mut m,
        &orig_wb,
        &orig_wb_xml,
        &orig_wb_rels,
        &new_wb,
        &mut wb_ids,
        &taken,
        notes,
    )?;
    if !ext_rels.is_empty() {
        adds.push(RelAdds {
            source: new_wb.clone(),
            rels: ext_rels,
        });
    }

    // The workbook part: chart sheets in the sheet list, sheet positions,
    // what defined names had that IronCalc doesn't keep, pivot caches.
    let wb_edit = edit_workbook(
        &new_wb_xml,
        &orig_wb_xml,
        &orig_sheets,
        &new_sheets,
        &charts,
        ctx.moves,
        &m.sheets,
        pivot_caches.as_deref(),
        wb_exts.as_deref(),
        notes,
    )?;

    // The original's dxfs, which the carried conditional formats (and
    // tables) point into, unless IronCalc's own rules stay somewhere.
    let styles_edit = if m.cf_carried && !m.cf_failed {
        match carry_dxfs(
            &orig,
            &orig_wb,
            &orig_wb_rels,
            new,
            &new_wb,
            &new_wb_rels,
            ctx.patches.dxf_base,
        ) {
            Ok(edit) => edit,
            Err(e) => {
                notes.push(format!("conditional formats written by Kantor: {e}"));
                return Ok(false);
            }
        }
    } else {
        None
    };

    if m.copy.is_empty()
        && m.restored.is_empty()
        && adds.iter().all(|a| a.rels.is_empty())
        && sheet_edits.is_empty()
        && m.removals.is_empty()
        && wb_edit.is_none()
        && styles_edit.is_none()
    {
        return Ok(false);
    }
    m.apply(new, notes)?;
    for add in adds.into_iter().filter(|a| !a.rels.is_empty()) {
        let rp = rels_part(&add.source);
        let mut rels = match new.text(&rp)? {
            Some(x) => parse_rels(x)?,
            None => Vec::new(),
        };
        rels.extend(add.rels);
        new.set(&rp, write_rels(&rels).into_bytes());
    }
    let mut removals = std::mem::take(&mut m.removals);
    for (part, _) in &sheet_edits {
        removals.entry(part.clone()).or_default();
    }
    let mut sheet_edits: HashMap<String, Vec<Insert>> = sheet_edits.into_iter().collect();
    for (part, cuts) in removals {
        // In place: a big sheet is not copied (the edits are small and
        // mostly near its end).
        let mut xml = new.take_text(&part)?.ok_or("sheet vanished")?;
        let edits = sheet_edits.remove(&part).unwrap_or_default();
        // Back to front; at the same offset a cut goes before an insert.
        let mut all: Vec<(usize, usize, usize, Option<String>)> = edits
            .into_iter()
            .map(|(at, order, text)| (at, 1, order, Some(text)))
            .chain(cuts.into_iter().map(|r| (r.start, 0, r.end, None)))
            .collect();
        all.sort_by_key(|(at, kind, order, _)| {
            std::cmp::Reverse((*at, std::cmp::Reverse(*kind), *order))
        });
        for (at, _, end, text) in all {
            match text {
                Some(text) => xml.insert_str(at, &text),
                None => {
                    xml.replace_range(at..end, "");
                }
            }
        }
        new.set(&part, xml.into_bytes());
    }
    if let Some((part, xml)) = styles_edit {
        new.set(&part, xml.into_bytes());
    }
    if let Some(xml) = wb_edit {
        new.set(&new_wb, xml.into_bytes());
    }
    Ok(true)
}

/// The original's pivot caches that carried pivot tables use: the workbook
/// relationships to add and the `<pivotCaches>` element listing them (by
/// their original `cacheId`, which the pivot tables refer to). A cache no
/// carried pivot table uses is dropped.
#[allow(clippy::too_many_arguments)]
fn carry_pivot_caches(
    m: &Merge,
    orig_wb: &str,
    orig_wb_xml: &str,
    orig_wb_rels: &[Rel],
    new_wb: &str,
    ids: &mut IdAlloc,
    taken: &HashSet<String>,
    notes: &mut Vec<String>,
) -> Result<(Vec<Rel>, Option<String>), String> {
    if !orig_wb_xml.contains("pivotCache") {
        return Ok((Vec::new(), None));
    }
    let doc = Document::parse(orig_wb_xml).map_err(|e| format!("{orig_wb}: {e}"))?;
    let Some(list) = doc
        .root_element()
        .children()
        .find(|c| is_main(*c, "pivotCaches"))
    else {
        return Ok((Vec::new(), None));
    };
    let copied: HashSet<String> = m.copy.iter().map(|p| p.to_lowercase()).collect();
    let mut rels = Vec::new();
    let mut text = String::new();
    for c in list.children().filter(|c| is_main(*c, "pivotCache")) {
        let id = c.attribute("cacheId").unwrap_or_default();
        let rid = c
            .attributes()
            .find(|a| matches!(a.namespace(), Some(NS_R) | Some(NS_R_STRICT)) && a.name() == "id")
            .map(|a| a.value());
        let rel = rid.and_then(|rid| orig_wb_rels.iter().find(|r| r.id == rid && !r.external));
        let target = rel.and_then(|r| Some((r, resolve(orig_wb, &r.target)?)));
        let Some((rel, target)) = target else {
            notes.push(format!("pivot cache {id}: broken relationship, not kept"));
            continue;
        };
        if !copied.contains(&target.to_lowercase()) {
            notes.push(format!(
                "pivot cache {id} ({target}) is not kept: no pivot table kept uses it"
            ));
            continue;
        }
        let mut new_id = ids.next();
        while taken.contains(&new_id) {
            new_id = ids.next();
        }
        text.push_str(&format!(
            "<pivotCache cacheId=\"{}\" r:id=\"{}\"/>",
            esc_attr(id),
            esc_attr(&new_id)
        ));
        rels.push(Rel {
            id: new_id,
            kind: rel.kind.clone(),
            target: relative(new_wb, &target),
            external: false,
        });
    }
    if rels.is_empty() {
        return Ok((Vec::new(), None));
    }
    Ok((rels, Some(format!("<pivotCaches>{text}</pivotCaches>"))))
}

/// The original workbook's slicer and timeline cache extensions
/// ([`WORKBOOK_EXTENSIONS`]), with the parts they link to planned for
/// copying: the relationships to add and the `<ext>` elements (ids renamed).
#[allow(clippy::too_many_arguments)]
fn carry_workbook_extensions(
    m: &mut Merge,
    orig_wb: &str,
    orig_wb_xml: &str,
    orig_wb_rels: &[Rel],
    new_wb: &str,
    ids: &mut IdAlloc,
    taken: &HashSet<String>,
    notes: &mut Vec<String>,
) -> Result<(Vec<Rel>, Option<String>), String> {
    if !orig_wb_xml.contains("extLst") {
        return Ok((Vec::new(), None));
    }
    let doc = Document::parse(orig_wb_xml).map_err(|e| format!("{orig_wb}: {e}"))?;
    let Some(list) = doc
        .root_element()
        .children()
        .find(|c| is_main(*c, "extLst"))
    else {
        return Ok((Vec::new(), None));
    };
    let mut rels = Vec::new();
    let mut text = String::new();
    for ext in list.children().filter(|e| is_main(*e, "ext")) {
        let uri = ext.attribute("uri").unwrap_or_default();
        if !WORKBOOK_EXTENSIONS.contains(&uri) {
            continue;
        }
        let (saved_copy, saved_home) = (m.copy.clone(), m.home.clone());
        let planned = (|| {
            let mut map = HashMap::new();
            let mut added = Vec::new();
            for id in rel_refs(ext) {
                let r = orig_wb_rels
                    .iter()
                    .find(|r| r.id == id && !r.external)
                    .ok_or_else(|| format!("relationship {id} is missing"))?;
                let target = resolve(orig_wb, &r.target)
                    .ok_or_else(|| format!("can't follow target {}", r.target))?;
                m.carry(&target)?;
                let mut new_id = ids.next();
                while taken.contains(&new_id) {
                    new_id = ids.next();
                }
                added.push(Rel {
                    id: new_id.clone(),
                    kind: r.kind.clone(),
                    target: relative(new_wb, &target),
                    external: false,
                });
                map.insert(id, new_id);
            }
            let t = rename_rel_ids(&verbatim(ext, orig_wb_xml)?, &map)?;
            Ok::<_, String>((t, added))
        })();
        match planned {
            Ok((t, added)) => {
                text.push_str(&t);
                rels.extend(added);
            }
            Err(e) => {
                (m.copy, m.home) = (saved_copy, saved_home);
                notes.push(format!("workbook: extension {uri} not kept: {e}"));
            }
        }
    }
    Ok((rels, (!text.is_empty()).then_some(text)))
}

/// The saved styles part with the original's `<dxfs>` in place of
/// IronCalc's: `(part, xml)`, or `None` if the original has none.
fn carry_dxfs(
    orig: &Original,
    orig_wb: &str,
    orig_wb_rels: &[Rel],
    new: &Package,
    new_wb: &str,
    new_wb_rels: &[Rel],
    base: Option<usize>,
) -> Result<Option<(String, String)>, String> {
    let styles = |wb: &str, rels: &[Rel]| {
        rels.iter()
            .find(|r| r.short_kind() == "styles" && !r.external)
            .and_then(|r| resolve(wb, &r.target))
    };
    let Some(orig_part) = styles(orig_wb, orig_wb_rels) else {
        return Ok(None);
    };
    let Some(orig_xml) = orig.text(&orig_part)? else {
        return Ok(None);
    };
    let orig_doc = Document::parse(&orig_xml).map_err(|e| format!("{orig_part}: {e}"))?;
    let Some(dxfs) = orig_doc
        .root_element()
        .children()
        .find(|c| is_main(*c, "dxfs"))
    else {
        return Ok(None);
    };
    let text = verbatim(dxfs, &orig_xml)?;
    let new_part = styles(new_wb, new_wb_rels).ok_or("saved workbook has no styles")?;
    let new_xml = new.text(&new_part)?.ok_or("saved styles are missing")?;
    let new_doc = Document::parse(new_xml).map_err(|e| format!("saved styles: {e}"))?;
    let root = new_doc.root_element();
    if root.lookup_namespace_uri(None) != Some(NS_MAIN) {
        return Err("saved styles use another namespace".into());
    }
    let range = match root.children().find(|c| is_main(*c, "dxfs")) {
        Some(d) => d.range(),
        None => {
            // Before what follows dxfs in CT_Stylesheet, else at the end.
            let at = root
                .children()
                .find(|c| {
                    ["tableStyles", "colors", "extLst"]
                        .iter()
                        .any(|n| is_main(*c, n))
                })
                .map(|c| c.range().start)
                .or_else(|| new_xml[..root.range().end].rfind("</"))
                .ok_or("saved styles are not closed")?;
            at..at
        }
    };
    // Dxfs the model added (rules made in Kantor) come after the
    // original's: append IronCalc's. After a save of this session, only the
    // first `base` of the original's are the model's (table style dxfs
    // written by that save follow them).
    let orig_count = dxfs.children().filter(|c| is_main(*c, "dxf")).count();
    let base = base.map_or(orig_count, |b| b.min(orig_count));
    let extra: Vec<Node> = root
        .children()
        .find(|c| is_main(*c, "dxfs"))
        .map(|d| d.children().filter(|c| is_main(*c, "dxf")).collect())
        .unwrap_or_default();
    let text = if extra.len() > base || base < orig_count {
        let mut inner = String::new();
        for c in dxfs.children().filter(|c| is_main(*c, "dxf")).take(base) {
            inner.push_str(&verbatim(c, &orig_xml)?);
        }
        let count = extra.len().max(base);
        for c in extra.iter().skip(base) {
            inner.push_str(&verbatim(*c, new_xml)?);
        }
        format!("<dxfs count=\"{count}\">{inner}</dxfs>")
    } else {
        text
    };
    let mut xml = new_xml.to_owned();
    xml.replace_range(range, &text);
    Ok(Some((new_part, xml)))
}

/// One source part's relationships, original and saved.
struct Level<'r> {
    /// For notes: "package", "workbook", "sheet \"Notes\"".
    label: &'r str,
    orig_source: &'r str,
    new_source: &'r str,
    orig_rels: &'r [Rel],
    new_rels: &'r [Rel],
    /// Ids the original source's markup references.
    explicit: &'r BTreeSet<String>,
    /// Explicit ids not to report as dropped (handled elsewhere).
    quiet: &'r BTreeSet<String>,
}

/// Carry relationships of `orig_source` that its markup doesn't reference
/// (listed in `explicit`), whose type the new package doesn't already have.
fn carry_implicit(m: &mut Merge, level: Level, notes: &mut Vec<String>) -> RelAdds {
    carry_implicit_for(m, level, None, notes)
}

fn carry_implicit_for(
    m: &mut Merge,
    level: Level,
    home: Option<u32>,
    notes: &mut Vec<String>,
) -> RelAdds {
    let Level {
        label,
        orig_source,
        new_source,
        orig_rels,
        new_rels,
        explicit,
        quiet,
    } = level;
    let mut ids = IdAlloc::new(new_rels);
    let mut out = Vec::new();
    for r in orig_rels {
        let kind = r.short_kind();
        if new_rels.iter().any(|n| n.kind == r.kind) || matches!(kind, "calcChain" | "hyperlink") {
            continue;
        }
        if explicit.contains(&r.id) || NEVER_CARRY.contains(&kind) {
            if !quiet.contains(&r.id) {
                notes.push(format!("{label}: {kind} ({}) is not kept", r.target));
            }
            continue;
        }
        if r.external {
            out.push(Rel {
                id: ids.next(),
                ..r.clone()
            });
            continue;
        }
        let Some(target) = resolve(orig_source, &r.target) else {
            notes.push(format!("{label}: can't follow {kind} target {}", r.target));
            continue;
        };
        if m.dropped.contains(&target.to_lowercase()) {
            continue;
        }
        let new_target = relative(new_source, &target);
        if kind == "comments" && !new_target.starts_with("../") {
            // IronCalc's reader assumes comments live in `xl/`.
            notes.push(format!("{label}: comments at {target} are not kept"));
            continue;
        }
        match m.carry_for(&target, home) {
            Ok(()) => out.push(Rel {
                id: ids.next(),
                kind: r.kind.clone(),
                target: new_target,
                external: false,
            }),
            Err(e) => notes.push(format!("{label}: {kind} not kept: {e}")),
        }
    }
    RelAdds {
        source: new_source.to_owned(),
        rels: out,
    }
}

/// An insertion into a sheet's XML: `(byte offset, schema index, text)`.
type Insert = (usize, usize, String);

/// Relationships to add, and insertions into the sheet XML.
type SheetCarry = (RelAdds, Vec<Insert>);

/// Plan the relationships an element of the original sheet uses (`refs`):
/// their targets are carried, and new ids allocated. Returns the id map and
/// the relationships to add; on failure nothing stays planned.
fn plan_rels(
    m: &mut Merge,
    refs: BTreeSet<String>,
    orig_rels: &[Rel],
    os: &SheetEntry,
    ns: &SheetEntry,
    ids: &mut IdAlloc,
) -> Result<(HashMap<String, String>, Vec<Rel>), String> {
    let saved_copy = m.copy.clone();
    let saved_home = m.home.clone();
    let result = (|| {
        let mut map = HashMap::new();
        let mut rels = Vec::new();
        for id in refs {
            let r = orig_rels
                .iter()
                .find(|r| r.id == id)
                .ok_or_else(|| format!("relationship {id} is missing"))?;
            if NEVER_CARRY.contains(&r.short_kind()) || r.short_kind() == "hyperlink" {
                return Err(format!("uses a {}", r.short_kind()));
            }
            let new_id = ids.next();
            if r.external {
                rels.push(Rel {
                    id: new_id.clone(),
                    ..r.clone()
                });
            } else {
                let target = resolve(&os.part, &r.target)
                    .ok_or_else(|| format!("can't follow target {}", r.target))?;
                m.carry_for(&target, Some(os.sheet_id))?;
                rels.push(Rel {
                    id: new_id.clone(),
                    kind: r.kind.clone(),
                    target: relative(&ns.part, &target),
                    external: false,
                });
            }
            map.insert(id, new_id);
        }
        Ok((map, rels))
    })();
    if result.is_err() {
        m.copy = saved_copy;
        m.home = saved_home;
    }
    result
}

/// Carry one sheet's relationships and elements.
fn carry_sheet(
    m: &mut Merge,
    new: &Package,
    os: &SheetEntry,
    ns: &SheetEntry,
    ctx: &Context,
    notes: &mut Vec<String>,
) -> Result<Option<SheetCarry>, String> {
    let orig_rels = match m.orig.text(&rels_part(&os.part))? {
        Some(x) => parse_rels(&x).map_err(|e| format!("{}: {e}", os.part))?,
        None => Vec::new(),
    };
    let Some(orig_sk) = m.orig.skeleton(&os.part)? else {
        return Ok(None);
    };
    let might_carry = CARRIED_ELEMENTS.iter().any(|e| orig_sk.xml.contains(e))
        || orig_sk.xml.contains("conditionalFormatting");
    if orig_rels.is_empty() && !might_carry {
        return Ok(None);
    }
    let orig_doc =
        Document::parse(&orig_sk.xml).map_err(|e| format!("sheet {:?}: {e}", os.name))?;
    let orig_root = orig_doc.root_element();
    let new_rels = match new.text(&rels_part(&ns.part))? {
        Some(x) => parse_rels(x)?,
        None => Vec::new(),
    };
    let explicit = rel_refs(orig_root);
    let label = format!("sheet {:?}", os.name);

    // Relationships the markup doesn't point to (comments, threaded comments).
    // Explicit ones are handled with their elements below; report only those
    // the elements don't account for.
    let element_refs: BTreeSet<String> = orig_root
        .children()
        .filter(|c| {
            c.tag_name().namespace() == Some(NS_MAIN)
                && CARRIED_ELEMENTS.contains(&c.tag_name().name())
        })
        .flat_map(rel_refs)
        .collect();
    let mut adds = carry_implicit_for(
        m,
        Level {
            label: &label,
            orig_source: &os.part,
            new_source: &ns.part,
            orig_rels: &orig_rels,
            new_rels: &new_rels,
            explicit: &explicit,
            quiet: &element_refs,
        },
        Some(os.sheet_id),
        notes,
    );

    // Elements IronCalc doesn't write, with the relationships they use.
    let new_sk = Skeleton::new(new.text(&ns.part)?.ok_or("saved sheet is missing")?);
    let new_doc = Document::parse(&new_sk.xml).map_err(|e| format!("saved {label}: {e}"))?;
    let new_root = new_doc.root_element();
    let mut present: Vec<(usize, usize)> = Vec::new(); // (schema index, start offset)
    for child in new_root.children().filter(|n| n.is_element()) {
        let Some(i) = SHEET_ORDER.iter().position(|e| is_main(child, e)) else {
            notes.push(format!(
                "{label}: saved sheet has unexpected <{}>, sheet extras not kept",
                child.tag_name().name()
            ));
            return Ok(Some((adds, Vec::new())));
        };
        present.push((i, child.range().start));
    }
    let close = new_sk.xml[..new_root.range().end]
        .rfind("</")
        .filter(|&i| i > new_root.range().start)
        .ok_or("saved sheet is not closed")?;

    let mut ids = IdAlloc::new(&[new_rels.as_slice(), adds.rels.as_slice()].concat());
    let bindings_ok = new_root.lookup_namespace_uri(None) == Some(NS_MAIN)
        && new_root.lookup_namespace_uri(Some("r")) == Some(NS_R);
    let sheet_ids = m.sheets.clone();
    let rw = Rewrite {
        moves: ctx.moves,
        home: os.sheet_id,
        sheets: &sheet_ids,
    };
    let mut inserts: Vec<Insert> = Vec::new();
    // Conditional formats: the original's markup replaces what IronCalc
    // wrote from its model (which drops attributes such as `reverse` and
    // `showValue`, and rewrites text rules), with the original's dxfs.
    let own_cf = !ctx.patches.cf_sheets.contains(&os.sheet_id)
        && carry_conditional_formats(
            m,
            orig_root,
            new_root,
            &new_sk,
            &ns.part,
            &orig_sk.xml,
            (&present, close, bindings_ok),
            &rw,
            &mut inserts,
            &label,
            notes,
        );
    let mut into_ext = false;
    for child in orig_root.children().filter(|n| n.is_element()) {
        let local = child.tag_name().name();
        if child.tag_name().namespace() != Some(NS_MAIN) || !CARRIED_ELEMENTS.contains(&local) {
            continue;
        }
        let order = SHEET_ORDER
            .iter()
            .position(|e| *e == local)
            .expect("carried elements are in the schema order");
        let existing = present.iter().find(|(i, _)| *i == order).map(|(_, at)| *at);
        if local == "extLst" {
            let at_end = existing.map(|_| {
                let n = new_root
                    .children()
                    .find(|c| is_main(*c, "extLst"))
                    .expect("present");
                n.range().end - "</extLst>".len()
            });
            let mut ext_rels: Vec<Rel> = Vec::new();
            let exts = {
                let mut plan = |refs: BTreeSet<String>| {
                    let (map, rels) = plan_rels(m, refs, &orig_rels, os, ns, &mut ids)?;
                    ext_rels.extend(rels);
                    Ok(map)
                };
                carry_extensions(child, new_root, &orig_sk.xml, &rw, own_cf, &mut plan)
            };
            let exts = match exts {
                Ok(e) => e,
                Err(e) => {
                    notes.push(format!("{label}: <extLst> not kept: {e}"));
                    continue;
                }
            };
            adds.rels.extend(ext_rels);
            for skipped in &exts.skipped {
                notes.push(format!("{label}: extension {skipped} not kept"));
            }
            if exts.text.is_empty() {
                continue;
            }
            match at_end {
                // Into IronCalc's own extLst, before it closes.
                Some(at) if new_sk.xml[at..].starts_with("</extLst>") => {
                    into_ext = true;
                    inserts.push((new_sk.full_offset(at), order, exts.text));
                }
                Some(_) => notes.push(format!("{label}: <extLst> not kept: unexpected markup")),
                None => {
                    let at = insert_point(&present, order, close);
                    inserts.push((
                        new_sk.full_offset(at),
                        order,
                        format!("<extLst>{}</extLst>", exts.text),
                    ));
                    present.push((order, at));
                }
            }
            continue;
        }
        if existing.is_some() {
            continue;
        }
        if !bindings_ok {
            notes.push(format!(
                "{label}: <{local}> not kept: saved sheet uses other namespace prefixes"
            ));
            continue;
        }
        let text = if local == "tableParts" {
            match carry_tables(m, child, &orig_rels, os, ns, &mut ids, ctx, notes) {
                Some((text, rels)) => {
                    adds.rels.extend(rels);
                    text
                }
                None => continue,
            }
        } else if local == "dataValidations" && !ctx.moves.touches(os.sheet_id) && only_main(child)
        {
            // Nothing moved: exactly as the file had it.
            match verbatim(child, &orig_sk.xml) {
                Ok(text) => text,
                Err(e) => {
                    notes.push(format!("{label}: <{local}> not kept: {e}"));
                    continue;
                }
            }
        } else {
            // Plan the relationships this element uses.
            let (saved_copy, saved_home) = (m.copy.clone(), m.home.clone());
            let (map, rels) = match plan_rels(m, rel_refs(child), &orig_rels, os, ns, &mut ids) {
                Ok(planned) => planned,
                Err(why) => {
                    notes.push(format!("{label}: <{local}> not kept: {why}"));
                    continue;
                }
            };
            let mut text = String::new();
            let skip = (local == "sheetPr").then_some("tabColor");
            match write_node_without(child, &mut text, &map, skip, Some(&rw)) {
                Ok(true) => {}
                Ok(false) => {
                    (m.copy, m.home) = (saved_copy, saved_home);
                    notes.push(format!(
                        "{label}: <{local}> dropped: the cells it applied to were deleted"
                    ));
                    continue;
                }
                Err(e) => {
                    (m.copy, m.home) = (saved_copy, saved_home);
                    notes.push(format!("{label}: <{local}> not kept: {e}"));
                    continue;
                }
            }
            adds.rels.extend(rels);
            text
        };
        let at = insert_point(&present, order, close);
        inserts.push((new_sk.full_offset(at), order, text));
        present.push((order, at));
    }
    if own_cf {
        cut_cf_extension(m, new_root, &new_sk, &ns.part, into_ext);
    }
    Ok(Some((adds, inserts)))
}

/// Carry the original sheet's `<conditionalFormatting>` elements in place of
/// IronCalc's (which are cut, see [`Merge::removals`]), with their ranges and
/// formulas following moved rows and columns. Returns whether the original's
/// conditional formats replace IronCalc's (then its x14 extension is carried
/// too, and IronCalc's cut by [`cut_cf_extension`]).
#[allow(clippy::too_many_arguments)]
fn carry_conditional_formats(
    m: &mut Merge,
    orig_root: Node,
    new_root: Node,
    new_sk: &Skeleton,
    new_part: &str,
    src: &str,
    (present, close, bindings_ok): (&[(usize, usize)], usize, bool),
    rw: &Rewrite,
    inserts: &mut Vec<Insert>,
    label: &str,
    notes: &mut Vec<String>,
) -> bool {
    let orig_cf: Vec<Node> = orig_root
        .children()
        .filter(|c| is_main(*c, "conditionalFormatting"))
        .collect();
    let orig_ext = orig_root
        .children()
        .filter(|c| is_main(*c, "extLst"))
        .flat_map(|l| l.children())
        .any(|e| is_main(e, "ext") && e.attribute("uri") == Some(CF_EXTENSION));
    if orig_cf.is_empty() && !orig_ext {
        return false;
    }
    if !bindings_ok {
        notes.push(format!(
            "{label}: conditional formats written by Kantor: saved sheet uses other namespace prefixes"
        ));
        m.cf_failed = true;
        return false;
    }
    let mut text = String::new();
    for cf in &orig_cf {
        match verbatim(*cf, src).and_then(|t| move_cf(&t, rw)) {
            Ok(Some(one)) => text.push_str(&one),
            Ok(None) => notes.push(format!(
                "{label}: a conditional format dropped: the cells it applied to were deleted"
            )),
            Err(e) => {
                notes.push(format!(
                    "{label}: conditional formats written by Kantor: {e}"
                ));
                m.cf_failed = true;
                return false;
            }
        }
    }
    let order = SHEET_ORDER
        .iter()
        .position(|e| *e == "conditionalFormatting")
        .expect("in the schema order");
    let cut: Vec<std::ops::Range<usize>> = new_root
        .children()
        .filter(|c| is_main(*c, "conditionalFormatting"))
        .map(|c| new_sk.full_offset(c.range().start)..new_sk.full_offset(c.range().end))
        .collect();
    m.removals
        .entry(new_part.to_owned())
        .or_default()
        .extend(cut);
    if !text.is_empty() {
        let at = insert_point(present, order, close);
        inserts.push((new_sk.full_offset(at), order, text));
    }
    m.cf_carried = true;
    true
}

/// A `<conditionalFormatting>` (as written by [`verbatim`]) following moved
/// rows and columns: its `sqref`, and its rules' formulas, relative to the
/// top-left of the range ([`Moves::cf_formula`]). `None` if all its cells
/// were deleted.
fn move_cf(xml: &str, rw: &Rewrite) -> Result<Option<String>, String> {
    if !rw.moves.touches(rw.home) {
        return Ok(Some(xml.to_owned()));
    }
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    let sqref = root
        .attributes()
        .find(|a| a.name() == "sqref" && a.namespace().is_none())
        .ok_or("conditional format without sqref")?;
    let Some(moved) = rw.moves.sqref(rw.home, sqref.value()) else {
        return Ok(None);
    };
    let mut area: Option<crate::shift::Area> = None;
    for part in sqref.value().split_whitespace() {
        if let Some(r) = parse_range(part) {
            let a = r.area();
            area = Some(match area {
                None => a,
                Some(b) => crate::shift::Area {
                    top: a.top.min(b.top),
                    left: a.left.min(b.left),
                    bottom: a.bottom.max(b.bottom),
                    right: a.right.max(b.right),
                },
            });
        }
    }
    let area = area.ok_or("conditional format with an unreadable sqref")?;
    let mut edits = vec![(sqref.range_value(), esc_attr(&moved))];
    for n in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "formula")
    {
        let Some(t) = n.first_child().filter(|t| t.is_text()) else {
            continue;
        };
        let text = t.text().unwrap_or_default();
        let v = rw.moves.cf_formula(text, rw.home, rw.sheets, area);
        if v != text {
            edits.push((t.range(), esc_text(&v)));
        }
    }
    Ok(Some(apply_edits(xml, edits)))
}

/// Cut IronCalc's x14 conditional formats from the saved sheet: the
/// extension, or its whole `extLst` if nothing else is (or goes) in it.
fn cut_cf_extension(
    m: &mut Merge,
    new_root: Node,
    new_sk: &Skeleton,
    new_part: &str,
    into_ext: bool,
) {
    let Some(list) = new_root.children().find(|c| is_main(*c, "extLst")) else {
        return;
    };
    let exts: Vec<Node> = list.children().filter(|e| e.is_element()).collect();
    let Some(cf) = exts
        .iter()
        .find(|e| is_main(**e, "ext") && e.attribute("uri") == Some(CF_EXTENSION))
    else {
        return;
    };
    let node = if exts.len() == 1 && !into_ext {
        list
    } else {
        *cf
    };
    let range = new_sk.full_offset(node.range().start)..new_sk.full_offset(node.range().end);
    m.removals
        .entry(new_part.to_owned())
        .or_default()
        .push(range);
}

/// Where an element of schema index `order` goes: before the first present
/// element that comes after it, else before the root closes.
fn insert_point(present: &[(usize, usize)], order: usize, close: usize) -> usize {
    present
        .iter()
        .filter(|(i, _)| *i > order)
        .map(|(_, at)| *at)
        .min()
        .unwrap_or(close)
}

// ------------------------------------------------------------------ tables

/// Carry the tables of `<tableParts>` that still fit their sheet: the
/// element to insert and the relationships it uses, or `None` if no table is
/// kept. Tables follow moved rows and columns; a table whose columns were
/// split, or whose header row or every cell was deleted, is dropped. Header
/// cells that were edited rename their column (as Excel does); an empty or
/// duplicate header drops the table (Excel would repair the file).
#[allow(clippy::too_many_arguments)]
fn carry_tables(
    m: &mut Merge,
    parts: Node,
    orig_rels: &[Rel],
    os: &SheetEntry,
    ns: &SheetEntry,
    ids: &mut IdAlloc,
    ctx: &Context,
    notes: &mut Vec<String>,
) -> Option<(String, Vec<Rel>)> {
    let label = format!("sheet {:?}", os.name);
    let mut text = String::new();
    let mut rels = Vec::new();
    let mut kept = 0;
    for tp in parts.children().filter(|c| is_main(*c, "tablePart")) {
        let refs = rel_refs(tp);
        let target = refs.iter().next().and_then(|id| {
            orig_rels
                .iter()
                .find(|r| &r.id == id && !r.external)
                .and_then(|r| resolve(&os.part, &r.target))
        });
        let Some(target) = target else {
            notes.push(format!("{label}: a table not kept: broken relationship"));
            continue;
        };
        let orig_xml = m
            .orig
            .text(&target)
            .and_then(|xml| xml.ok_or_else(|| "missing".to_owned()));
        let name = orig_xml.as_deref().ok().and_then(table_part_name);
        if let Some(n) = name
            .as_ref()
            .filter(|n| ctx.patches.removed_tables.contains(*n))
        {
            if let Ok(xml) = &orig_xml {
                ctx.patches
                    .removed_table_parts
                    .borrow_mut()
                    .insert(n.clone(), xml.clone());
            }
            continue;
        }
        let touched = name
            .as_ref()
            .is_some_and(|n| ctx.patches.touched_tables.contains(n));
        let fitted = orig_xml.and_then(|xml| {
            if touched {
                Ok(None)
            } else {
                fit_table(&xml, os.sheet_id, ctx)
            }
        });
        let table = match fitted {
            Ok(t) => t,
            Err(e) => {
                notes.push(format!("{label}: table {target} not kept: {e}"));
                continue;
            }
        };
        if let Some(bytes) = table {
            m.replaced.insert(target.clone(), bytes);
        }
        match plan_rels(m, refs, orig_rels, os, ns, ids) {
            Ok((map, r)) => {
                let mut one = String::new();
                if let Err(e) = write_node(tp, &mut one, &map) {
                    notes.push(format!("{label}: table {target} not kept: {e}"));
                    m.replaced.remove(&target);
                    continue;
                }
                text.push_str(&one);
                rels.extend(r);
                kept += 1;
            }
            Err(e) => {
                m.replaced.remove(&target);
                notes.push(format!("{label}: table {target} not kept: {e}"));
            }
        }
    }
    (kept > 0).then(|| {
        (
            format!("<tableParts count=\"{kept}\">{text}</tableParts>"),
            rels,
        )
    })
}

/// The lower-case `name` of a table part.
fn table_part_name(xml: &str) -> Option<String> {
    let doc = Document::parse(xml).ok()?;
    let t = doc.root_element();
    t.attribute("name")
        .or_else(|| t.attribute("displayName"))
        .map(str::to_lowercase)
}

/// A table part fitted to the saved sheet: `Ok(None)` if it can be copied as
/// is, `Ok(Some(xml))` if it changed, `Err` if it can't be kept. Its range,
/// columns and filter are the model's (tables grow, shrink and get columns
/// with the rows and columns inserted and deleted, `crate::table`).
fn fit_table(xml: &str, sheet: u32, ctx: &Context) -> Result<Option<Vec<u8>>, String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let table = doc.root_element();
    if !is_main(table, "table") || table.lookup_namespace_uri(None) != Some(NS_MAIN) {
        return Err("not a table".into());
    }
    let reference = table.attribute("ref").ok_or("no ref")?;
    let name = table
        .attribute("name")
        .or_else(|| table.attribute("displayName"))
        .ok_or("no name")?;
    let now = (ctx.tables)(name)
        .filter(|t| t.sheet_id == sheet)
        .ok_or("it was removed")?;
    let new_area = parse_range(&now.reference).ok_or("unreadable ref")?.area();
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    if reference != now.reference {
        let attr = table
            .attributes()
            .find(|a| a.name() == "ref" && a.namespace().is_none())
            .ok_or("no ref")?;
        edits.push((attr.range_value(), esc_attr(&now.reference)));
    }
    // The filter: the model's, over the table without its total row.
    let filter_ref = {
        let bottom = new_area
            .bottom
            .saturating_sub(now.totals_rows)
            .max(new_area.top);
        format!(
            "{}:{}",
            crate::cell_name(new_area.top, new_area.left),
            crate::cell_name(bottom, new_area.right)
        )
    };
    let new_filter = now
        .auto_filter
        .as_deref()
        .map(|x| ironcalc_base::kantor_tables::with_auto_filter_ref(x, &filter_ref));
    // The sort the model remembers is kept in its filter; the file has it
    // next to the filter.
    let (new_filter, new_sort) = match new_filter {
        Some(x) => {
            let (f, sort) = ironcalc_base::kantor_tables::split_sort_state(&x);
            (Some(f), sort)
        }
        None => (None, None),
    };
    let old_filter = table.children().find(|c| is_main(*c, "autoFilter"));
    match (old_filter, new_filter) {
        (Some(n), Some(x)) => {
            if xml[n.range()] != x {
                edits.push((n.range(), x));
            }
        }
        (Some(n), None) => edits.push((n.range(), String::new())),
        (None, Some(x)) => {
            let at = table
                .children()
                .find(|c| is_main(*c, "sortState") || is_main(*c, "tableColumns"))
                .ok_or("no columns")?
                .range()
                .start;
            edits.push((at..at, x));
        }
        (None, None) => {}
    }
    // The remembered sort: the model's (a table without filter buttons
    // keeps the file's, unless it moved or was resized).
    let old_sort = table.children().find(|c| is_main(*c, "sortState"));
    match (old_sort, new_sort) {
        (Some(n), Some(x)) => {
            if !same_sort(&xml[n.range()], &x) {
                edits.push((n.range(), x));
            }
        }
        (Some(n), None) => {
            if reference != now.reference || now.auto_filter.is_some() {
                edits.push((n.range(), String::new()));
            }
        }
        (None, Some(x)) => {
            let at = table
                .children()
                .find(|c| is_main(*c, "tableColumns"))
                .ok_or("no columns")?
                .range()
                .start;
            edits.push((at..at, x));
        }
        (None, None) => {}
    }
    // Columns: inserted or deleted ones change the list.
    let cols_node = table
        .children()
        .find(|c| is_main(*c, "tableColumns"))
        .ok_or("no columns")?;
    let orig_cols: Vec<Node> = cols_node
        .children()
        .filter(|n| is_main(*n, "tableColumn"))
        .collect();
    let orig_ids: Vec<u32> = orig_cols
        .iter()
        .filter_map(|c| c.attribute("id").and_then(|v| v.parse().ok()))
        .collect();
    let model_ids: Vec<u32> = now.columns.iter().map(|c| c.0).collect();
    let columns_changed = orig_ids != model_ids;
    if columns_changed {
        let mut text = format!("<tableColumns count=\"{}\">", now.columns.len());
        let mut renamed: Vec<(String, String)> = Vec::new();
        for (id, cname) in &now.columns {
            match orig_cols
                .iter()
                .find(|c| c.attribute("id").and_then(|v| v.parse::<u32>().ok()) == Some(*id))
            {
                Some(c) => {
                    let orig_name = c.attribute("name").unwrap_or_default();
                    let mut one = xml[c.range()].to_owned();
                    if orig_name != cname {
                        one = one.replace(
                            &format!("name=\"{}\"", esc_attr(orig_name)),
                            &format!("name=\"{}\"", esc_attr(cname)),
                        );
                        renamed.push((orig_name.to_owned(), cname.clone()));
                    }
                    text.push_str(&one);
                }
                None => text.push_str(&format!(
                    "<tableColumn id=\"{id}\" name=\"{}\"/>",
                    esc_attr(cname)
                )),
            }
        }
        text.push_str("</tableColumns>");
        // References to renamed columns in the columns' formulas.
        for (old, new) in &renamed {
            text = text
                .replace(&format!("[{old}]"), &format!("[{new}]"))
                .replace(&format!("[@{old}]"), &format!("[@{new}]"))
                .replace(&format!(",{old}]"), &format!(",{new}]"));
        }
        edits.push((cols_node.range(), text));
    }
    // Header cells must match the column names.
    let header_rows: u32 = table
        .attribute("headerRowCount")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let columns = orig_cols;
    if now.columns.len() as u32 != new_area.right - new_area.left + 1 {
        return Err("its columns don't match its range".into());
    }
    if header_rows > 0 && columns_changed {
        // Header cells of new columns hold their names (see `Workbook::insert_columns`).
        for (i, (_, cname)) in now.columns.iter().enumerate() {
            let cell = (ctx.cell_text)(sheet, new_area.top, new_area.left + i as u32);
            if cell.trim().is_empty() || cell.to_lowercase() != cname.to_lowercase() {
                return Err(format!("the header of column {cname:?} doesn't match"));
            }
        }
    } else if header_rows > 0 {
        let mut renames: Vec<(String, String)> = Vec::new();
        let mut seen = HashSet::new();
        for (i, col) in columns.iter().enumerate() {
            let name = col.attribute("name").unwrap_or_default();
            let cell = (ctx.cell_text)(sheet, new_area.top, new_area.left + i as u32);
            if !seen.insert(cell.to_lowercase()) {
                return Err(format!("two columns are called {cell:?}"));
            }
            if cell == name {
                continue;
            }
            if cell.trim().is_empty() {
                return Err(format!("the header of column {name:?} is empty"));
            }
            if cell.contains(['[', ']', '\'', '#', '@']) {
                return Err(format!("the new header {cell:?} needs escaping"));
            }
            let attr = col
                .attributes()
                .find(|a| a.name() == "name" && a.namespace().is_none())
                .ok_or("column without name")?;
            edits.push((attr.range_value(), esc_attr(&cell)));
            renames.push((name.to_owned(), cell));
        }
        if !renames.is_empty() {
            for f in table.descendants().filter(|n| {
                is_main(*n, "calculatedColumnFormula") || is_main(*n, "totalsRowFormula")
            }) {
                let Some(t) = f.first_child().filter(|t| t.is_text()) else {
                    continue;
                };
                let mut text = t.text().unwrap_or_default().to_owned();
                for (old, new) in &renames {
                    // `[Units]`, `[@Units]`, `[[#This Row],Units]`.
                    text = text
                        .replace(&format!("[{old}]"), &format!("[{new}]"))
                        .replace(&format!("[@{old}]"), &format!("[@{new}]"))
                        .replace(&format!(",{old}]"), &format!(",{new}]"));
                }
                edits.push((t.range(), esc_text(&text)));
            }
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    Ok(Some(apply_edits(xml, edits).into_bytes()))
}

// ------------------------------------------------------------------ extensions

struct Extensions {
    /// `<ext>` elements to add.
    text: String,
    /// URIs not carried.
    skipped: Vec<String>,
}

/// The `<ext>` children of the original `extLst` to carry: those IronCalc
/// didn't write itself (by URI), without relationship ids, with references
/// moved; sparklines, Excel 2010 data validations and other extensions.
fn carry_extensions(
    orig: Node,
    new_root: Node,
    src: &str,
    rw: &Rewrite,
    own_cf: bool,
    plan: &mut dyn FnMut(BTreeSet<String>) -> Result<HashMap<String, String>, String>,
) -> Result<Extensions, String> {
    let written: HashSet<&str> = new_root
        .children()
        .filter(|c| is_main(*c, "extLst"))
        .flat_map(|l| l.children())
        .filter(|e| is_main(*e, "ext"))
        .filter_map(|e| e.attribute("uri"))
        .collect();
    let mut out = Extensions {
        text: String::new(),
        skipped: Vec::new(),
    };
    for ext in orig.children().filter(|e| is_main(*e, "ext")) {
        let uri = ext.attribute("uri").unwrap_or_default();
        // IronCalc writes x14 conditional formats from its model; they are
        // the original's when its `cfRule`s are carried (`own_cf`).
        if uri == CF_EXTENSION {
            if !own_cf {
                continue;
            }
        } else if written.contains(uri) {
            continue;
        }
        let refs = rel_refs(ext);
        let text = verbatim(ext, src)?;
        let text = if refs.is_empty() {
            text
        } else if LINKED_EXTENSIONS.contains(&uri) {
            // Slicers and timelines: their parts are carried with new ids.
            match plan(refs).and_then(|map| rename_rel_ids(&text, &map)) {
                Ok(t) => t,
                Err(e) => {
                    out.skipped.push(format!("{uri} ({e})"));
                    continue;
                }
            }
        } else {
            out.skipped.push(format!("{uri} (it links to other parts)"));
            continue;
        };
        let text = if rw.moves.is_empty() {
            text
        } else {
            match move_extension(&text, rw) {
                Ok(t) => t,
                Err(e) => {
                    out.skipped.push(format!("{uri} ({e})"));
                    continue;
                }
            }
        };
        out.text.push_str(&text);
    }
    Ok(out)
}

/// An `<ext>` (as written by [`verbatim`]) with its `sqref`s and formulas
/// moved: the item whose cells were all deleted (a sparkline, a validation)
/// is left out.
fn move_extension(xml: &str, rw: &Rewrite) -> Result<String, String> {
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut removed: Vec<std::ops::Range<usize>> = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        let Some(t) = n.first_child().filter(|t| t.is_text()) else {
            continue;
        };
        if removed
            .iter()
            .any(|r| r.start <= n.range().start && n.range().end <= r.end)
        {
            continue;
        }
        let text = t.text().unwrap_or_default();
        match n.tag_name().name() {
            "sqref" => match rw.moves.sqref(rw.home, text) {
                Some(v) if v != text => edits.push((t.range(), esc_text(&v))),
                Some(_) => {}
                None => {
                    // The item this location belongs to goes.
                    let item = n.parent().ok_or("sqref at the top")?;
                    removed.push(item.range());
                }
            },
            "f" => {
                let v = rw.moves.formula(text, Some(rw.home), rw.sheets);
                if v != text {
                    edits.push((t.range(), esc_text(&v)));
                }
            }
            _ => {}
        }
    }
    edits.retain(|(r, _)| !removed.iter().any(|x| x.start <= r.start && r.end <= x.end));
    edits.extend(removed.into_iter().map(|r| (r, String::new())));
    Ok(apply_edits(xml, edits))
}

// ------------------------------------------------------------------ chart sheets

/// A chart sheet carried into the new workbook.
struct ChartSheet {
    name: String,
    sheet_id: u32,
    state: Option<String>,
    /// The workbook relationship to add.
    rel: Rel,
    /// `sheetId`s of the worksheets it goes after, nearest first.
    after: Vec<u32>,
}

/// Plan the chart sheets (with their drawings and charts) and pick their
/// sheet ids and relationship ids in the new workbook: the original's, or
/// those of `plan` (found in the original by part name, else put back from
/// their parts as opened).
#[allow(clippy::too_many_arguments)]
fn carry_chart_sheets(
    m: &mut Merge,
    orig_sheets: &[SheetEntry],
    new_sheets: &[SheetEntry],
    new_wb: &str,
    ids: &mut IdAlloc,
    plan: Option<&[ChartSheetPlan]>,
    notes: &mut Vec<String>,
) -> Vec<ChartSheet> {
    let mut used_ids: HashSet<u32> = new_sheets.iter().map(|s| s.sheet_id).collect();
    let mut max_id = orig_sheets
        .iter()
        .chain(new_sheets)
        .map(|s| s.sheet_id)
        .max()
        .unwrap_or(0);
    let names: HashSet<String> = new_sheets.iter().map(|s| s.name.to_lowercase()).collect();
    // What to save: the plan, else the original's chart sheets as they are.
    struct Want<'p> {
        name: String,
        state: Option<String>,
        after: Vec<u32>,
        part: String,
        rel_kind: String,
        bundle: Option<&'p [BundlePart]>,
    }
    let wants: Vec<Want> = match plan {
        Some(plan) => plan
            .iter()
            .map(|p| Want {
                name: p.name.clone(),
                state: p.state.clone(),
                after: p.after.clone(),
                part: p.part.clone(),
                rel_kind: p.rel_kind.clone(),
                bundle: Some(&p.bundle),
            })
            .collect(),
        None => orig_sheets
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind == SheetKind::Chart)
            .map(|(i, cs)| Want {
                name: cs.name.clone(),
                state: cs.state.clone(),
                after: orig_sheets[..i]
                    .iter()
                    .rev()
                    .filter(|s| s.kind == SheetKind::Work)
                    .map(|s| s.sheet_id)
                    .collect(),
                part: cs.part.clone(),
                rel_kind: cs.rel_kind.clone(),
                bundle: None,
            })
            .collect(),
    };
    let mut out = Vec::new();
    for w in wants {
        if names.contains(&w.name.to_lowercase()) {
            notes.push(format!(
                "chart sheet {:?} not kept: a sheet has its name",
                w.name
            ));
            continue;
        }
        let orig = orig_sheets
            .iter()
            .find(|s| s.kind == SheetKind::Chart && s.part == w.part);
        let found_id = match orig {
            Some(cs) => {
                if let Err(e) = m.carry(&cs.part) {
                    notes.push(format!("chart sheet {:?} not kept: {e}", w.name));
                    continue;
                }
                Some(cs.sheet_id)
            }
            None => {
                let bundle = w.bundle.unwrap_or_default();
                let clash = bundle.iter().find(|b| {
                    let lower = b.name.to_lowercase();
                    m.orig.has(&b.name)
                        || m.written.contains(&lower)
                        || m.copy.iter().any(|c| c.to_lowercase() == lower)
                        || m.restored.iter().any(|r| r.name.to_lowercase() == lower)
                });
                if bundle.is_empty() || clash.is_some() {
                    notes.push(format!(
                        "chart sheet {:?} not kept: its parts {}",
                        w.name,
                        match clash {
                            Some(c) => format!("clash with {}", c.name),
                            None => "could not be read".to_owned(),
                        }
                    ));
                    continue;
                }
                m.restored.extend(bundle.iter().cloned());
                None
            }
        };
        let sheet_id = match found_id {
            Some(id) if !used_ids.contains(&id) => id,
            _ => {
                max_id += 1;
                max_id
            }
        };
        used_ids.insert(sheet_id);
        out.push(ChartSheet {
            name: w.name,
            sheet_id,
            state: w.state,
            rel: Rel {
                id: ids.next(),
                kind: w.rel_kind,
                target: relative(new_wb, &w.part),
                external: false,
            },
            after: w.after,
        });
    }
    out
}

/// A sheet of the saved workbook's list.
enum Slot<'a> {
    /// IronCalc's sheet, by its index.
    New(usize),
    Chart(&'a ChartSheet),
}

/// The new workbook's sheets with the chart sheets put back where they go:
/// after the nearest worksheet before them that still exists, in the order
/// of `charts`.
fn sheet_slots<'a>(new_sheets: &[SheetEntry], charts: &'a [ChartSheet]) -> Vec<Slot<'a>> {
    let mut slots: Vec<Slot> = (0..new_sheets.len()).map(Slot::New).collect();
    for cs in charts {
        let before = cs
            .after
            .iter()
            .find_map(|id| new_sheets.iter().position(|n| n.sheet_id == *id));
        let mut at = match before {
            Some(n) => {
                slots
                    .iter()
                    .position(|s| matches!(s, Slot::New(i) if *i == n))
                    .expect("present")
                    + 1
            }
            None => 0,
        };
        // After chart sheets put there before (they came first).
        while matches!(slots.get(at), Some(Slot::Chart(_))) {
            at += 1;
        }
        slots.insert(at, Slot::Chart(cs));
    }
    slots
}

// ------------------------------------------------------------------ workbook part

/// Defined-name attributes IronCalc doesn't keep, copied from the original.
const NAME_ATTRIBUTES: [&str; 13] = [
    "hidden",
    "comment",
    "customMenu",
    "description",
    "help",
    "statusBar",
    "function",
    "vbProcedure",
    "xlm",
    "functionGroupId",
    "shortcutKey",
    "publishToServer",
    "workbookParameter",
];

/// The new workbook part with chart sheets in its sheet list (and every
/// sheet index that counts them: `localSheetId`, `activeTab`), defined-name
/// attributes IronCalc drops (`hidden` on `_xlnm._FilterDatabase`...), and
/// built-in or hidden names it dropped. `None` if nothing changes.
#[allow(clippy::too_many_arguments)]
fn edit_workbook(
    new_xml: &str,
    orig_xml: &str,
    orig_sheets: &[SheetEntry],
    new_sheets: &[SheetEntry],
    charts: &[ChartSheet],
    moves: &Moves,
    sheet_ids: &HashMap<String, u32>,
    pivot_caches: Option<&str>,
    extensions: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<Option<String>, String> {
    let doc = Document::parse(new_xml).map_err(|e| format!("saved workbook: {e}"))?;
    let root = doc.root_element();
    let orig_doc = Document::parse(orig_xml).map_err(|e| format!("workbook: {e}"))?;
    let slots = sheet_slots(new_sheets, charts);
    // IronCalc's index -> index in the saved list.
    let new_index: Vec<usize> = (0..new_sheets.len())
        .map(|i| {
            slots
                .iter()
                .position(|s| matches!(s, Slot::New(n) if *n == i))
                .expect("present")
        })
        .collect();
    let index_of_id = |id: u32| -> Option<usize> {
        new_sheets
            .iter()
            .position(|s| s.sheet_id == id)
            .map(|i| new_index[i])
    };
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();

    // The sheet list.
    if !charts.is_empty() {
        let sheets = root
            .children()
            .find(|c| is_main(*c, "sheets"))
            .ok_or("saved workbook has no <sheets>")?;
        let list: Vec<Node> = sheets.children().filter(|c| is_main(*c, "sheet")).collect();
        if list.len() != new_sheets.len() {
            return Err("saved workbook lists other sheets".into());
        }
        let mut text = String::from("<sheets>");
        for slot in &slots {
            match slot {
                Slot::New(i) => text.push_str(&new_xml[list[*i].range()]),
                Slot::Chart(c) => {
                    let state = c
                        .state
                        .as_deref()
                        .map(|s| format!(" state=\"{}\"", esc_attr(s)))
                        .unwrap_or_default();
                    text.push_str(&format!(
                        "<sheet name=\"{}\" sheetId=\"{}\"{state} r:id=\"{}\"/>",
                        esc_attr(&c.name),
                        c.sheet_id,
                        esc_attr(&c.rel.id)
                    ));
                }
            }
        }
        text.push_str("</sheets>");
        edits.push((sheets.range(), text));
        // The selected tab (and the first one shown).
        for view in root.descendants().filter(|n| is_main(*n, "workbookView")) {
            for a in view.attributes().filter(|a| a.namespace().is_none()) {
                if matches!(a.name(), "activeTab" | "firstSheet")
                    && let Some(&i) = a
                        .value()
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| new_index.get(i))
                {
                    edits.push((a.range_value(), i.to_string()));
                }
            }
        }
    }

    // Defined names.
    let orig_ids: Vec<Option<u32>> = {
        let all: Vec<Node> = orig_doc
            .descendants()
            .filter(|n| is_main(*n, "sheet"))
            .collect();
        (0..all.len())
            .map(|pos| {
                orig_sheets
                    .iter()
                    .find(|s| s.pos == pos)
                    .map(|s| s.sheet_id)
            })
            .collect()
    };
    let scope = |n: Node, ids: &dyn Fn(usize) -> Option<u32>| -> Result<Option<u32>, ()> {
        match n.attribute("localSheetId") {
            None => Ok(None),
            Some(v) => v.parse::<usize>().ok().and_then(ids).map(Some).ok_or(()),
        }
    };
    let orig_names: Vec<Node> = orig_doc
        .descendants()
        .filter(|n| is_main(*n, "definedName"))
        .collect();
    let new_list = root.children().find(|c| is_main(*c, "definedNames"));
    let new_names: Vec<Node> = new_list
        .map(|l| {
            l.children()
                .filter(|n| is_main(*n, "definedName"))
                .collect()
        })
        .unwrap_or_default();
    let new_ids = |i: usize| new_sheets.get(i).map(|s| s.sheet_id);
    let orig_id = |i: usize| orig_ids.get(i).copied().flatten();
    let key = |n: Node, sheet: Option<u32>| {
        (
            n.attribute("name").unwrap_or_default().to_lowercase(),
            sheet,
        )
    };
    let mut matched = HashSet::new();
    let mut names_changed = false;
    let mut names_text = String::new();
    for n in &new_names {
        let Ok(sheet) = scope(*n, &new_ids) else {
            names_text.push_str(&new_xml[n.range()]);
            continue;
        };
        let k = key(*n, sheet);
        let orig = orig_names
            .iter()
            .find(|o| scope(**o, &orig_id).ok() == Some(sheet) && key(**o, sheet) == k);
        let mut extra = String::new();
        if let Some(o) = orig {
            matched.insert(o.range().start);
            for a in o.attributes().filter(|a| a.namespace().is_none()) {
                if NAME_ATTRIBUTES.contains(&a.name()) && n.attribute(a.name()).is_none() {
                    extra.push_str(&format!(" {}=\"{}\"", a.name(), esc_attr(a.value())));
                }
            }
        }
        let local = sheet.and_then(index_of_id);
        let local_changed =
            local.is_some_and(|l| n.attribute("localSheetId") != Some(&l.to_string()));
        if extra.is_empty() && !local_changed {
            names_text.push_str(&new_xml[n.range()]);
            continue;
        }
        names_changed = true;
        names_text.push_str(&rewrite_name(*n, new_xml, local, &extra));
    }
    for o in &orig_names {
        if matched.contains(&o.range().start) {
            continue;
        }
        let name = o.attribute("name").unwrap_or_default();
        let builtin = name.starts_with("_xlnm.") || o.attribute("hidden") == Some("1");
        let Ok(sheet) = scope(*o, &orig_id) else {
            continue;
        };
        if !builtin {
            notes.push(format!("defined name {name:?} is not kept"));
            continue;
        }
        let local = match sheet {
            Some(id) => match index_of_id(id) {
                Some(i) => Some(i),
                None => continue, // its sheet is gone
            },
            None => None,
        };
        let formula = o.text().unwrap_or_default();
        let formula = moves.formula(formula, sheet, sheet_ids);
        if formula.contains("#REF!") {
            notes.push(format!(
                "defined name {name:?} dropped: its cells were deleted"
            ));
            continue;
        }
        let mut text = String::from("<definedName");
        for a in o.attributes().filter(|a| a.namespace().is_none()) {
            if a.name() == "localSheetId" {
                continue;
            }
            text.push_str(&format!(" {}=\"{}\"", a.name(), esc_attr(a.value())));
        }
        if let Some(l) = local {
            text.push_str(&format!(" localSheetId=\"{l}\""));
        }
        text.push_str(&format!(">{}</definedName>", esc_text(&formula)));
        names_text.push_str(&text);
        names_changed = true;
    }
    // Text inserted after the sheet list (defined names when IronCalc wrote
    // none, then pivot caches when nothing else goes between).
    let sheets_end = root
        .children()
        .find(|c| is_main(*c, "sheets"))
        .ok_or("saved workbook has no <sheets>")?
        .range()
        .end;
    let mut after_sheets = String::new();
    if names_changed {
        match new_list {
            Some(list) => edits.push((
                list.range(),
                format!("<definedNames>{names_text}</definedNames>"),
            )),
            None => {
                after_sheets.push_str(&format!("<definedNames>{names_text}</definedNames>"));
            }
        }
    }
    if let Some(caches) = pivot_caches {
        if root.children().any(|c| is_main(c, "pivotCaches")) {
            return Err("saved workbook already lists pivot caches".into());
        }
        // CT_Workbook: after these, before smartTagPr, webPublishing...
        let before = [
            "sheets",
            "functionGroups",
            "externalReferences",
            "definedNames",
            "calcPr",
            "oleSize",
            "customWorkbookViews",
        ];
        let last = root
            .children()
            .rfind(|c| before.iter().any(|n| is_main(*c, n)))
            .map_or(sheets_end, |c| c.range().end);
        if last == sheets_end {
            after_sheets.push_str(caches);
        } else {
            edits.push((last..last, caches.to_owned()));
        }
    }
    if !after_sheets.is_empty() {
        edits.push((sheets_end..sheets_end, after_sheets));
    }
    if let Some(exts) = extensions {
        match root.children().find(|c| is_main(*c, "extLst")) {
            Some(list) => {
                let at = list.range().end - "</extLst>".len();
                if !new_xml[at..].starts_with("</extLst>") {
                    return Err("saved workbook's <extLst> is not closed as expected".into());
                }
                edits.push((at..at, exts.to_owned()));
            }
            None => {
                let at = new_xml[..root.range().end]
                    .rfind("</")
                    .ok_or("saved workbook is not closed")?;
                edits.push((at..at, format!("<extLst>{exts}</extLst>")));
            }
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    Ok(Some(apply_edits(new_xml, edits)))
}

/// A `<definedName>` of the saved workbook with its `localSheetId` set to
/// `local` and `extra` attributes added.
fn rewrite_name(n: Node, xml: &str, local: Option<usize>, extra: &str) -> String {
    let mut text = String::from("<definedName");
    for a in n.attributes() {
        if a.namespace().is_none() && a.name() == "localSheetId" {
            continue;
        }
        let _ = write_attr(&mut text, a, &HashMap::new());
    }
    if let Some(l) = local {
        text.push_str(&format!(" localSheetId=\"{l}\""));
    }
    text.push_str(extra);
    text.push('>');
    for c in n.children() {
        text.push_str(&xml[c.range()]);
    }
    text.push_str("</definedName>");
    text
}

// ------------------------------------------------------------------ patches

/// Write the sheet features edited in Kantor (`patches`) over the package.
fn apply_patches(pkg: &mut Package, patches: &Patches) -> Result<(), String> {
    if patches.is_empty() {
        return Ok(());
    }
    for (part, tab) in &patches.chart_sheet_tabs {
        let Some(xml) = pkg.text(part)? else {
            continue;
        };
        if let Some(fixed) =
            set_tab_color(xml, tab.as_deref()).map_err(|e| format!("tab colour of {part}: {e}"))?
        {
            pkg.set(part, fixed.into_bytes());
        }
    }
    for (part, zoom) in &patches.chart_sheet_zooms {
        let Some(xml) = pkg.text(part)? else {
            continue;
        };
        if let Some(fixed) =
            set_view_zoom(xml, *zoom).map_err(|e| format!("zoom of {part}: {e}"))?
        {
            pkg.set(part, fixed.into_bytes());
        }
    }
    let root_rels = parse_rels(pkg.text("_rels/.rels")?.ok_or("no _rels/.rels")?)?;
    let read = |p: &str| Ok(pkg.text(p)?.map(str::to_owned));
    let (wb, _, wb_xml, sheets) = workbook_sheets(&root_rels, &read)?;
    let mut ids: Vec<&u32> = patches.sheets.keys().collect();
    ids.sort();
    for id in ids {
        let patch = &patches.sheets[id];
        let sheet = sheets
            .iter()
            .find(|s| s.sheet_id == *id && s.kind == SheetKind::Work)
            .ok_or_else(|| format!("sheet {id} is missing"))?;
        let xml = pkg.take_text(&sheet.part)?.ok_or("sheet part is missing")?;
        let new = patch_sheet(&xml, patch).map_err(|e| format!("{:?}: {e}", sheet.name))?;
        pkg.set(&sheet.part, new.into_bytes());
    }
    for (id, kept) in &patches.cf_x14 {
        let Some(sheet) = sheets
            .iter()
            .find(|s| s.sheet_id == *id && s.kind == SheetKind::Work)
        else {
            continue;
        };
        let xml = pkg.take_text(&sheet.part)?.ok_or("sheet part is missing")?;
        let new = crate::cf_x14::patch_sheet(&xml, kept);
        pkg.set(&sheet.part, new.into_bytes());
    }
    if !patches.names.is_empty() {
        let new = patch_names(&wb_xml, &sheets, &patches.names)?;
        pkg.set(&wb, new.into_bytes());
    }
    if !patches.tables.is_empty() {
        write_tables(pkg, &sheets, &patches.tables, &patches.removed_table_parts)?;
    }
    if !patches.charts.is_empty() || !patches.removed_charts.is_empty() {
        let written = write_charts(pkg, &sheets, &patches.charts, &patches.removed_charts)?;
        *patches.written.borrow_mut() = written;
    }
    for c in &patches.file_charts {
        let sheet_part = match &c.chart_sheet {
            // Only if it was saved (not left out for a name a worksheet took).
            Some(part) => sheets
                .iter()
                .find(|s| s.kind == SheetKind::Chart && s.part == *part)
                .map(|s| s.part.clone()),
            None => sheets
                .iter()
                .find(|s| s.sheet_id == c.sheet_id && s.kind == SheetKind::Work)
                .map(|s| s.part.clone()),
        };
        let Some(sheet_part) = sheet_part else {
            continue;
        };
        if let Some(part) = file_chart_part(pkg, &sheet_part, c.cnvpr)? {
            pkg.set(&part, c.xml.clone().into_bytes());
        }
    }
    if !patches.notes.is_empty() {
        write_notes(pkg, &sheets, &patches.notes)?;
    }
    if !patches.shape_pictures.is_empty() {
        let mut ct = String::new();
        for (id, rid, ext, data) in &patches.shape_pictures {
            let Some(sheet) = sheets
                .iter()
                .find(|s| s.sheet_id == *id && s.kind == SheetKind::Work)
            else {
                continue;
            };
            let Some(drawing) = sheet_drawing_part(pkg, &sheet.part)? else {
                continue;
            };
            let rels_name = rels_part(&drawing);
            let mut rels = match pkg.text(&rels_name)? {
                Some(x) => parse_rels(x)?,
                None => Vec::new(),
            };
            if rels.iter().any(|r| r.id == *rid) {
                continue;
            }
            let ext = ext.to_lowercase();
            let part = (1..)
                .map(|n| format!("xl/media/image{n}.{ext}"))
                .find(|n| !pkg.has(n))
                .expect("a free name");
            pkg.set(&part, data.to_vec());
            ct.push_str(&format!(
                "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
                esc_attr(&part),
                image_ct(&ext)
            ));
            rels.push(Rel {
                id: rid.clone(),
                kind: format!("{REL_BASE}image"),
                target: relative(&drawing, &part),
                external: false,
            });
            pkg.set(&rels_name, write_rels(&rels).into_bytes());
        }
        if !ct.is_empty() {
            let mut types = pkg
                .text(CONTENT_TYPES)?
                .ok_or("no content types")?
                .to_owned();
            let at = types.rfind("</Types>").ok_or("content types not closed")?;
            types.insert_str(at, &ct);
            pkg.set(CONTENT_TYPES, types.into_bytes());
        }
    }
    if let Some(ts) = &patches.table_styles {
        let wb_rels = parse_rels(pkg.text(&rels_part(&wb))?.unwrap_or_default())?;
        let part = wb_rels
            .iter()
            .find(|r| r.short_kind() == "styles" && !r.external)
            .and_then(|r| resolve(&wb, &r.target))
            .ok_or("saved workbook has no styles")?;
        let xml = pkg.text(&part)?.ok_or("saved styles are missing")?;
        let new = crate::table_style_edit::patch_styles(xml, ts)
            .map_err(|e| format!("table styles: {e}"))?;
        pkg.set(&part, new.into_bytes());
    }
    Ok(())
}

const COMMENTS_CT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
const VML_CT: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";

/// Write the notes of the sheets in `notes` (each sheet's whole list, at
/// the cells they are on now): its comments part (comments the list keeps
/// unchanged stay as the file had them), the VML note boxes (boxes of
/// notes still there are kept with their size; other VML shapes, such as
/// form controls, are left alone) and the sheet's `<legacyDrawing>`. An
/// empty list removes the sheet's notes. Threaded comments on notes that
/// were edited or deleted go too (the note is then a plain note).
fn write_notes(
    pkg: &mut Package,
    sheets: &[SheetEntry],
    notes: &[(u32, Vec<crate::notes::NoteSave>)],
) -> Result<(), String> {
    let mut adds = String::new();
    let mut dropped: Vec<String> = Vec::new();
    let mut next_block = vml_blocks(pkg) + 1;
    for (id, list) in notes {
        let Some(sheet) = sheets
            .iter()
            .find(|s| s.sheet_id == *id && s.kind == SheetKind::Work)
        else {
            continue;
        };
        let rels_name = rels_part(&sheet.part);
        let mut rels = match pkg.text(&rels_name)? {
            Some(x) => parse_rels(x)?,
            None => Vec::new(),
        };
        let sheet_xml = pkg.text(&sheet.part)?.ok_or("sheet part is missing")?;
        let legacy = legacy_drawing_rid(sheet_xml);
        let target = |rels: &[Rel], f: &dyn Fn(&Rel) -> bool| {
            rels.iter()
                .find(|r| !r.external && f(r))
                .and_then(|r| Some((r.id.clone(), resolve(&sheet.part, &r.target)?)))
        };
        let comments = target(&rels, &|r| r.short_kind() == "comments");
        let vml = legacy
            .as_ref()
            .and_then(|rid| target(&rels, &|r| &r.id == rid));
        let threaded = target(&rels, &|r| r.short_kind() == "threadedComment");

        // The comments part.
        let old = match &comments {
            Some((_, part)) => pkg.text(part)?.map(str::to_owned),
            None => None,
        };
        let changed = changed_refs(old.as_deref(), list);
        match (&comments, list.is_empty()) {
            (Some((rid, part)), true) => {
                pkg.remove(part);
                dropped.push(part.clone());
                rels.retain(|r| &r.id != rid);
            }
            (Some((_, part)), false) => {
                let xml = old
                    .as_deref()
                    .and_then(|o| merge_comments(o, list).ok())
                    .unwrap_or_else(|| crate::notes::comments_xml(list));
                pkg.set(part, xml.into_bytes());
            }
            (None, false) => {
                let part = free_name(pkg, "xl/comments", ".xml");
                pkg.set(&part, crate::notes::comments_xml(list).into_bytes());
                adds.push_str(&format!(
                    "<Override PartName=\"/{}\" ContentType=\"{COMMENTS_CT}\"/>",
                    esc_attr(&part)
                ));
                let id = IdAlloc::new(&rels).next();
                rels.push(Rel {
                    id,
                    kind: format!("{REL_BASE}comments"),
                    target: relative(&sheet.part, &part),
                    external: false,
                });
            }
            (None, true) => {}
        }

        // Threaded comments of notes changed or deleted.
        if let Some((_, part)) = &threaded
            && !changed.is_empty()
            && let Some(x) = pkg.text(part)?
            && let Some(new) = drop_threaded(x, &changed)
        {
            pkg.set(part, new.into_bytes());
        }

        // The VML boxes.
        let old_vml = match &vml {
            Some((_, part)) => pkg.text(part)?.map(str::to_owned),
            None => None,
        };
        let mut legacy_patch: Option<Option<String>> = None;
        match (&vml, old_vml) {
            (Some((rid, part)), Some(old)) => {
                let merged = merge_vml(&old, list, next_block).unwrap_or_else(|_| {
                    // Not readable: a new drawing of the notes alone.
                    (crate::notes::vml_xml(list, next_block), !list.is_empty())
                });
                if merged.0.contains(&format!("data=\"{next_block}\"")) {
                    next_block += 1;
                }
                if merged.1 {
                    pkg.set(part, merged.0.into_bytes());
                } else {
                    // No shapes left: the drawing goes.
                    pkg.remove(part);
                    dropped.push(part.clone());
                    rels.retain(|r| &r.id != rid);
                    legacy_patch = Some(None);
                }
            }
            _ if !list.is_empty() => {
                let part = free_name(pkg, "xl/drawings/vmlDrawing", ".vml");
                pkg.set(&part, crate::notes::vml_xml(list, next_block).into_bytes());
                next_block += 1;
                if let Some((rid, _)) = &vml {
                    rels.retain(|r| &r.id != rid);
                }
                let rid = IdAlloc::new(&rels).next();
                rels.push(Rel {
                    id: rid.clone(),
                    kind: format!("{REL_BASE}vmlDrawing"),
                    target: relative(&sheet.part, &part),
                    external: false,
                });
                adds.push_str(&format!(
                    "<Override PartName=\"/{}\" ContentType=\"{VML_CT}\"/>",
                    esc_attr(&part)
                ));
                legacy_patch = Some(Some(format!(
                    "<legacyDrawing r:id=\"{}\"/>",
                    esc_attr(&rid)
                )));
            }
            _ => {}
        }
        if rels.is_empty() {
            pkg.remove(&rels_name);
        } else {
            pkg.set(&rels_name, write_rels(&rels).into_bytes());
        }
        if let Some(element) = legacy_patch {
            let xml = pkg.take_text(&sheet.part)?.ok_or("sheet part is missing")?;
            let patch = SheetPatch {
                elements: vec![("legacyDrawing", element)],
                ..SheetPatch::default()
            };
            let new = patch_sheet(&xml, &patch).map_err(|e| format!("{:?}: {e}", sheet.name))?;
            pkg.set(&sheet.part, new.into_bytes());
        }
    }
    if adds.is_empty() && dropped.is_empty() {
        return Ok(());
    }
    let types = pkg.text(CONTENT_TYPES)?.ok_or("no content types")?;
    let doc = Document::parse(types).map_err(|e| e.to_string())?;
    let mut edits = Vec::new();
    for n in doc.root_element().children().filter(|n| n.is_element()) {
        let name = n.attribute("PartName").unwrap_or_default();
        let name = name.strip_prefix('/').unwrap_or(name);
        if n.tag_name().name() == "Override" && dropped.iter().any(|d| d.eq_ignore_ascii_case(name))
        {
            edits.push((n.range(), String::new()));
        }
    }
    let at = types.rfind("</Types>").ok_or("content types not closed")?;
    edits.push((at..at, adds));
    let new = apply_edits(types, edits);
    pkg.set(CONTENT_TYPES, new.into_bytes());
    Ok(())
}

/// `prefix{n}suffix` with the first `n` the package doesn't use.
fn free_name(pkg: &Package, prefix: &str, suffix: &str) -> String {
    (1..)
        .map(|n| format!("{prefix}{n}{suffix}"))
        .find(|n| !pkg.has(n))
        .expect("a free name")
}

/// The highest VML shape id block (`<o:idmap data>`) of the package's VML
/// drawings (0 if none).
fn vml_blocks(pkg: &Package) -> usize {
    let mut max = 0;
    for name in pkg.parts() {
        if !name.to_lowercase().ends_with(".vml") {
            continue;
        }
        let Ok(Some(x)) = pkg.text(name) else {
            continue;
        };
        for (i, _) in x.match_indices("idmap") {
            let rest = &x[i..];
            let Some(d) = rest.find("data=") else {
                continue;
            };
            let v = rest[d + 5..].trim_start_matches(['"', '\'']);
            let end = v.find(['"', '\'']).unwrap_or(0);
            for n in v[..end]
                .split(',')
                .filter_map(|n| n.trim().parse::<usize>().ok())
            {
                max = max.max(n);
            }
        }
    }
    max
}

/// The relationship id of a worksheet's `<legacyDrawing>` (the note boxes;
/// `legacyDrawingHF` is the header and footer pictures').
fn legacy_drawing_rid(sheet: &str) -> Option<String> {
    let sk = Skeleton::new(sheet);
    let doc = Document::parse(&sk.xml).ok()?;
    let n = doc
        .root_element()
        .children()
        .find(|c| is_main(*c, "legacyDrawing"))?;
    n.attributes()
        .find(|a| a.name() == "id" && matches!(a.namespace(), Some(NS_R) | Some(NS_R_STRICT)))
        .map(|a| a.value().to_owned())
}

/// A `<comment>`'s cell, as `(row, col)`.
fn comment_cell(c: Node) -> Option<(u32, u32)> {
    let a = crate::shift::parse_range(c.attribute("ref")?)?.area();
    Some((a.top, a.left))
}

/// A `<comment>`'s text as IronCalc reads it: every `<t>` joined.
fn comment_text(c: Node) -> String {
    c.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "t")
        .filter_map(|n| n.text())
        .collect()
}

/// Cells (as `A1`) of the comments part `old` whose note `list` changes or
/// deletes.
fn changed_refs(old: Option<&str>, list: &[crate::notes::NoteSave]) -> HashSet<(u32, u32)> {
    let mut out = HashSet::new();
    let Some(doc) = old.and_then(|o| Document::parse(o).ok()) else {
        return out;
    };
    for c in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "comment")
    {
        let Some(at) = comment_cell(c) else { continue };
        let same = list
            .iter()
            .any(|n| (n.row, n.col) == at && n.text == comment_text(c));
        if !same {
            out.insert(at);
        }
    }
    out
}

/// The comments part `old` holding the notes of `list`: comments that are
/// unchanged (same cell, author and text) are kept as they are, with their
/// formatting; the others are written new.
fn merge_comments(old: &str, list: &[crate::notes::NoteSave]) -> Result<String, String> {
    let doc = Document::parse(old).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.tag_name().name() != "comments"
        || root.tag_name().namespace() != Some(NS_MAIN)
        || !old[root.range()].starts_with("<comments")
    {
        return Err("unexpected comments part".into());
    }
    let elements: Vec<Node> = root.children().filter(|n| n.is_element()).collect();
    let first = elements.first().ok_or("empty comments part")?;
    let mut authors: Vec<String> = root
        .children()
        .filter(|n| is_main(*n, "authors"))
        .flat_map(|a| a.children().filter(|n| is_main(*n, "author")))
        .map(|a| a.text().unwrap_or_default().to_owned())
        .collect();
    let old_comments: Vec<Node> = root
        .children()
        .filter(|n| is_main(*n, "commentList"))
        .flat_map(|l| l.children().filter(|n| is_main(*n, "comment")))
        .collect();
    let mut body = String::new();
    for n in list {
        let kept = old_comments.iter().find(|c| {
            comment_cell(**c) == Some((n.row, n.col))
                && comment_text(**c) == n.text
                && c.attribute("authorId")
                    .and_then(|i| i.parse::<usize>().ok())
                    .and_then(|i| authors.get(i))
                    == Some(&n.author)
                && n.runs.as_ref().is_none_or(|runs| {
                    c.children()
                        .find(|t| is_main(*t, "text"))
                        .and_then(|t| crate::notes::read_runs(t, old))
                        .as_deref()
                        == Some(&runs[..])
                })
        });
        match kept {
            Some(c) => body.push_str(&old[c.range()]),
            None => {
                let author = match authors.iter().position(|a| *a == n.author) {
                    Some(i) => i,
                    None => {
                        authors.push(n.author.clone());
                        authors.len() - 1
                    }
                };
                body.push_str(&format!(
                    "<comment ref=\"{}\" authorId=\"{author}\">{}</comment>",
                    crate::cell_name(n.row, n.col),
                    crate::notes::note_text_xml(n)
                ));
            }
        }
    }
    let mut out = old[..first.range().start].to_owned();
    out.push_str("<authors>");
    for a in &authors {
        out.push_str(&format!("<author>{}</author>", esc_text(a)));
    }
    out.push_str("</authors><commentList>");
    out.push_str(&body);
    out.push_str("</commentList>");
    for e in &elements {
        if !is_main(*e, "authors") && !is_main(*e, "commentList") {
            out.push_str(&old[e.range()]);
        }
    }
    out.push_str("</comments>");
    Ok(out)
}

/// The threaded comments part `xml` without the threads on `cells`
/// (`None` if it has none of them).
fn drop_threaded(xml: &str, cells: &HashSet<(u32, u32)>) -> Option<String> {
    let doc = Document::parse(xml).ok()?;
    let edits: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "threadedComment")
        .filter(|n| comment_cell(*n).is_some_and(|c| cells.contains(&c)))
        .map(|n| (n.range(), String::new()))
        .collect();
    (!edits.is_empty()).then(|| apply_edits(xml, edits))
}

const VML_V: &str = "urn:schemas-microsoft-com:vml";
const VML_O: &str = "urn:schemas-microsoft-com:office:office";
const VML_X: &str = "urn:schemas-microsoft-com:office:excel";

/// The VML drawing `old` with the note boxes of `list`: boxes of notes
/// still there are kept (shown or hidden as the note is now), boxes of
/// deleted notes go, new notes get a box. Other shapes stay. Also says
/// whether any shape is left. `block`: the id block for new shapes if the
/// drawing has no shape ids of its own.
fn merge_vml(
    old: &str,
    list: &[crate::notes::NoteSave],
    block: usize,
) -> Result<(String, bool), String> {
    let doc = Document::parse(old).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.lookup_namespace_uri(Some("v")) != Some(VML_V)
        || root.lookup_namespace_uri(Some("o")) != Some(VML_O)
        || root.lookup_namespace_uri(Some("x")) != Some(VML_X)
    {
        return Err("unexpected VML namespaces".into());
    }
    let close = old[..root.range().end]
        .rfind("</")
        .filter(|&i| i > root.range().start)
        .ok_or("VML not closed")?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut boxed: HashSet<(u32, u32)> = HashSet::new();
    let mut max_id = 0usize;
    let mut shapes_left = 0usize;
    let mut has_type = false;
    for n in root.descendants().filter(|n| n.is_element()) {
        if n.tag_name().name() == "shapetype" && n.attribute("id") == Some("_x0000_t202") {
            has_type = true;
        }
        if n.tag_name().name() != "shape" || n.tag_name().namespace() != Some(VML_V) {
            continue;
        }
        if let Some(id) = n
            .attribute("id")
            .and_then(|i| i.strip_prefix("_x0000_s"))
            .and_then(|i| i.parse::<usize>().ok())
        {
            max_id = max_id.max(id);
        }
        let data = n.children().find(|c| {
            c.is_element()
                && c.tag_name().name() == "ClientData"
                && c.attribute("ObjectType") == Some("Note")
        });
        let Some(data) = data else {
            shapes_left += 1;
            continue;
        };
        let at = match (child_number(data, "Row"), child_number(data, "Column")) {
            (Some((_, r)), Some((_, c))) => (r, c),
            _ => {
                shapes_left += 1;
                continue;
            }
        };
        let note = list.iter().find(|n| (n.row, n.col) == at);
        let Some(note) = note.filter(|_| boxed.insert(at)) else {
            edits.push((n.range(), String::new()));
            continue;
        };
        shapes_left += 1;
        // A box moved or resized in Kantor: its anchor.
        if let Some(a) = note.anchor {
            let el = data
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "Anchor");
            match el.and_then(text_of) {
                Some(t) if parse_anchor(t.text().unwrap_or_default()) == Some(a) => {}
                Some(t) => edits.push((t.range(), crate::notes::anchor_text(a))),
                None if el.is_none() => {
                    // Before `AutoFill` / `Row`, as Excel orders them.
                    let at = data
                        .children()
                        .find(|c| {
                            c.is_element() && matches!(c.tag_name().name(), "AutoFill" | "Row")
                        })
                        .map(|c| c.range().start);
                    if let Some(at) = at {
                        let p = match data.lookup_prefix(VML_X) {
                            Some(p) if !p.is_empty() => format!("{p}:"),
                            _ => String::new(),
                        };
                        edits.push((
                            at..at,
                            format!("<{p}Anchor>{}</{p}Anchor>", crate::notes::anchor_text(a)),
                        ));
                    }
                }
                None => {}
            }
        }
        let visible = data
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "Visible");
        if visible.is_some() == note.shown {
            continue;
        }
        // Shown or hidden: the style's visibility and `<x:Visible/>`.
        if let Some(style) = n
            .attributes()
            .find(|a| a.name() == "style" && a.namespace().is_none())
        {
            let v = style.value();
            let (from, to) = if note.shown {
                ("visibility:hidden", "visibility:visible")
            } else {
                ("visibility:visible", "visibility:hidden")
            };
            let new = if v.contains(from) {
                v.replace(from, to)
            } else if v.contains(to) {
                v.to_owned()
            } else {
                format!("{};{to}", v.trim_end_matches(';'))
            };
            edits.push((style.range_value(), esc_attr(&new)));
        }
        match visible {
            Some(vis) => edits.push((vis.range(), String::new())),
            None => {
                let end = data.range().end;
                let at = old[..end].rfind("</").ok_or("ClientData not closed")?;
                edits.push((at..at, "<x:Visible/>".into()));
            }
        }
    }
    let mut added = String::new();
    let new: Vec<_> = list
        .iter()
        .filter(|n| !boxed.contains(&(n.row, n.col)))
        .collect();
    if !new.is_empty() && !has_type {
        added.push_str(crate::notes::VML_SHAPETYPE);
    }
    let mut id = if max_id > 0 { max_id } else { 1024 * block };
    let mut idmap = String::new();
    if max_id == 0 && !new.is_empty() {
        idmap = format!(
            "<o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"{block}\"/></o:shapelayout>"
        );
    }
    for (i, n) in new.iter().enumerate() {
        id += 1;
        added.push_str(&crate::notes::vml_shape(n, id, shapes_left + i + 1));
    }
    shapes_left += new.len();
    if !idmap.is_empty() && !old.contains("shapelayout") {
        added.insert_str(0, &idmap);
    }
    edits.push((close..close, added));
    Ok((apply_edits(old, edits), shapes_left > 0))
}

/// What the package says of each note besides its text: shown all the
/// time (`<x:Visible/>` in its VML box), its box's `x:Anchor`, and its
/// formatted text when that differs from Excel's default formatting
/// (bold author line, then plain text), by `(sheetId, row, col)`.
pub(crate) fn note_extras(bytes: &[u8]) -> HashMap<(u32, u32, u32), crate::notes::NoteExtra> {
    let mut out: HashMap<(u32, u32, u32), crate::notes::NoteExtra> = HashMap::new();
    let Ok(orig) = Original::new(bytes) else {
        return out;
    };
    let Ok(Some(root)) = orig.text("_rels/.rels") else {
        return out;
    };
    let Ok(root_rels) = parse_rels(&root) else {
        return out;
    };
    let Ok((_, _, _, sheets)) = workbook_sheets(&root_rels, &|name| orig.text(name)) else {
        return out;
    };
    for s in sheets.iter().filter(|s| s.kind == SheetKind::Work) {
        let Some(rels) = orig
            .text(&rels_part(&s.part))
            .ok()
            .flatten()
            .and_then(|x| parse_rels(&x).ok())
        else {
            continue;
        };
        let part = |r: &Rel| resolve(&s.part, &r.target).and_then(|p| orig.text(&p).ok().flatten());
        for r in rels.iter().filter(|r| !r.external) {
            match r.short_kind() {
                "vmlDrawing" => {
                    let Some(xml) = part(r) else { continue };
                    let Ok(doc) = Document::parse(&xml) else {
                        continue;
                    };
                    for data in doc.descendants().filter(|n| {
                        n.is_element()
                            && n.tag_name().name() == "ClientData"
                            && n.attribute("ObjectType") == Some("Note")
                    }) {
                        let (Some((_, row)), Some((_, col))) =
                            (child_number(data, "Row"), child_number(data, "Column"))
                        else {
                            continue;
                        };
                        let e = out.entry((s.sheet_id, row, col)).or_default();
                        e.shown = data
                            .children()
                            .any(|c| c.is_element() && c.tag_name().name() == "Visible");
                        e.anchor = data
                            .children()
                            .find(|c| c.is_element() && c.tag_name().name() == "Anchor")
                            .and_then(|a| parse_anchor(a.text()?));
                    }
                }
                "comments" => {
                    let Some(xml) = part(r) else { continue };
                    let Ok(doc) = Document::parse(&xml) else {
                        continue;
                    };
                    let authors: Vec<String> = doc
                        .descendants()
                        .filter(|n| is_main(*n, "author"))
                        .map(|a| a.text().unwrap_or_default().to_owned())
                        .collect();
                    for c in doc.descendants().filter(|n| is_main(*n, "comment")) {
                        let Some((row, col)) = comment_cell(c) else {
                            continue;
                        };
                        let Some(text) = c.children().find(|n| is_main(*n, "text")) else {
                            continue;
                        };
                        let Some(runs) = crate::notes::read_runs(text, &xml) else {
                            continue;
                        };
                        let author = c
                            .attribute("authorId")
                            .and_then(|i| i.parse::<usize>().ok())
                            .and_then(|i| authors.get(i))
                            .cloned()
                            .unwrap_or_default();
                        if crate::notes::NoteRun::is_default(&runs, &author) {
                            continue;
                        }
                        out.entry((s.sheet_id, row, col)).or_default().runs = Some(runs.into());
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The header and footer pictures (`&G`) of each worksheet, by `sheetId`:
/// the shapes of its `legacyDrawingHF` VML part and the images they show.
pub(crate) fn hf_pictures(bytes: &[u8]) -> HashMap<u32, Vec<crate::print::HfPicture>> {
    let mut out: HashMap<u32, Vec<crate::print::HfPicture>> = HashMap::new();
    let Ok(orig) = Original::new(bytes) else {
        return out;
    };
    let Ok(Some(root)) = orig.text("_rels/.rels") else {
        return out;
    };
    let Ok(root_rels) = parse_rels(&root) else {
        return out;
    };
    let Ok((_, _, _, sheets)) = workbook_sheets(&root_rels, &|name| orig.text(name)) else {
        return out;
    };
    for s in sheets.iter().filter(|s| s.kind == SheetKind::Work) {
        let Ok(Some(sk)) = orig.skeleton(&s.part) else {
            continue;
        };
        let Ok(doc) = Document::parse(&sk.xml) else {
            continue;
        };
        let Some(rid) = doc
            .root_element()
            .children()
            .find(|n| is_main(*n, "legacyDrawingHF"))
            .and_then(|n| {
                n.attributes()
                    .find(|a| a.name() == "id" && a.namespace().is_some())
                    .map(|a| a.value().to_owned())
            })
        else {
            continue;
        };
        let rels = |source: &str| {
            orig.text(&rels_part(source))
                .ok()
                .flatten()
                .and_then(|x| parse_rels(&x).ok())
                .unwrap_or_default()
        };
        let Some(vml) = rels(&s.part)
            .into_iter()
            .find(|r| r.id == rid && !r.external)
            .and_then(|r| resolve(&s.part, &r.target))
        else {
            continue;
        };
        let Some(vml_xml) = orig.text(&vml).ok().flatten() else {
            continue;
        };
        let Ok(vdoc) = Document::parse(&vml_xml) else {
            continue;
        };
        let vml_rels = rels(&vml);
        for shape in vdoc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "shape")
        {
            let Some(slot) = shape.attribute("id") else {
                continue;
            };
            let Some(relid) = shape
                .descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "imagedata")
                .and_then(|n| {
                    n.attributes()
                        .find(|a| a.name() == "relid" || a.name() == "id")
                        .map(|a| a.value().to_owned())
                })
            else {
                continue;
            };
            let Some(part) = vml_rels
                .iter()
                .find(|r| r.id == relid && !r.external)
                .and_then(|r| resolve(&vml, &r.target))
            else {
                continue;
            };
            let Some(data) = orig.get(&part).ok().flatten() else {
                continue;
            };
            let style = shape.attribute("style").unwrap_or_default();
            let length = |key: &str| -> Option<f64> {
                let v = style
                    .split(';')
                    .find_map(|kv| kv.split_once(':').filter(|(k, _)| k.trim() == key))?
                    .1
                    .trim();
                let (n, k) = if let Some(n) = v.strip_suffix("pt") {
                    (n, 1.0)
                } else if let Some(n) = v.strip_suffix("in") {
                    (n, 72.0)
                } else if let Some(n) = v.strip_suffix("px") {
                    (n, 0.75)
                } else {
                    (v, 1.0)
                };
                n.trim()
                    .parse::<f64>()
                    .ok()
                    .map(|x| x * k)
                    .filter(|x| *x > 0.0)
            };
            let (Some(w), Some(h)) = (length("width"), length("height")) else {
                continue;
            };
            out.entry(s.sheet_id)
                .or_default()
                .push(crate::print::HfPicture {
                    slot: slot.to_ascii_uppercase(),
                    part: part.into(),
                    data: std::sync::Arc::new(data),
                    width_pt: w,
                    height_pt: h,
                });
        }
    }
    out
}

/// An `x:Anchor`'s eight numbers.
pub(crate) fn parse_anchor(text: &str) -> Option<[u32; 8]> {
    let v: Vec<u32> = text
        .split(',')
        .map(|n| n.trim().parse().ok())
        .collect::<Option<_>>()?;
    v.try_into().ok()
}

/// The chart part of the frame with `cNvPr id` `cnvpr` in the drawing of
/// the worksheet or chart sheet part `sheet_part` (`None` when there is
/// none: the frame was deleted, or the package is IronCalc's own).
/// The drawing part of worksheet `sheet_part` (`None`: it has none).
fn sheet_drawing_part(pkg: &Package, sheet_part: &str) -> Result<Option<String>, String> {
    let rels = match pkg.text(&rels_part(sheet_part))? {
        Some(x) => parse_rels(x)?,
        None => return Ok(None),
    };
    let Some(xml) = pkg.text(sheet_part)? else {
        return Ok(None);
    };
    let sk = Skeleton::new(xml);
    let doc = Document::parse(&sk.xml).map_err(|e| e.to_string())?;
    Ok(doc
        .root_element()
        .children()
        .find(|c| is_main(*c, "drawing"))
        .and_then(|d| d.attribute((NS_R, "id")))
        .and_then(|rid| rels.iter().find(|r| r.id == rid && !r.external))
        .and_then(|r| resolve(sheet_part, &r.target)))
}

fn file_chart_part(pkg: &Package, sheet_part: &str, cnvpr: u32) -> Result<Option<String>, String> {
    let rels = match pkg.text(&rels_part(sheet_part))? {
        Some(x) => parse_rels(x)?,
        None => return Ok(None),
    };
    let Some(xml) = pkg.text(sheet_part)? else {
        return Ok(None);
    };
    let sk = Skeleton::new(xml);
    let drawing = {
        let doc = Document::parse(&sk.xml).map_err(|e| e.to_string())?;
        doc.root_element()
            .children()
            .find(|c| is_main(*c, "drawing"))
            .and_then(|d| d.attribute((NS_R, "id")))
            .and_then(|rid| rels.iter().find(|r| r.id == rid && !r.external))
            .and_then(|r| resolve(sheet_part, &r.target))
    };
    let Some(drawing) = drawing else {
        return Ok(None);
    };
    let Some(dxml) = pkg.text(&drawing)? else {
        return Ok(None);
    };
    let doc = Document::parse(dxml).map_err(|e| format!("{drawing}: {e}"))?;
    let id = cnvpr.to_string();
    // Anchors, and those of an `mc:AlternateContent` choice (a chart of
    // the newer types).
    let rid = doc
        .root_element()
        .children()
        .flat_map(|n| {
            if n.is_element() && n.tag_name().name() == "AlternateContent" {
                n.children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "Choice")
                    .flat_map(|c| c.children())
                    .collect()
            } else {
                vec![n]
            }
        })
        .filter(|a| crate::drawing::is_anchor(*a))
        .find(|a| crate::drawing::c_nv_pr(*a).and_then(|n| n.attribute("id")) == Some(&id))
        .and_then(|a| {
            a.descendants()
                .find(|d| d.tag_name().name() == "chart")
                .and_then(|c| c.attribute((NS_R, "id")))
        });
    let Some(rid) = rid else {
        return Ok(None);
    };
    let drels = match pkg.text(&rels_part(&drawing))? {
        Some(x) => parse_rels(x)?,
        None => return Ok(None),
    };
    Ok(drels
        .iter()
        .find(|r| r.id == rid && !r.external)
        .and_then(|r| resolve(&drawing, &r.target))
        .filter(|p| pkg.has(p)))
}

const CHART_CT: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const DRAWING_CT: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const NS_XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

/// Add charts made in Kantor: each chart part (with its content type), an
/// anchor in the sheet's drawing (a new drawing part, linked from the sheet
/// with `<drawing>`, when it has none) and the drawing's relationship to it.
fn write_charts(
    pkg: &mut Package,
    sheets: &[SheetEntry],
    charts: &[ChartSave],
    removed: &[SavedChart],
) -> Result<Vec<(u32, SavedChart)>, String> {
    let mut written = Vec::new();
    // Charts an earlier save added that are gone now.
    for r in removed {
        if !pkg.has(&r.drawing) {
            continue;
        }
        let dxml = pkg.text(&r.drawing)?.unwrap_or_default().to_owned();
        if let Some(range) = chart_anchor_range(&dxml, r.cnvpr, &r.rid) {
            let mut dxml = dxml;
            dxml.replace_range(range, "");
            pkg.set(&r.drawing, dxml.into_bytes());
            if r.rid.is_empty() {
                // A shape: no part of its own.
                continue;
            }
            let rels_name = rels_part(&r.drawing);
            if let Some(x) = pkg.text(&rels_name)? {
                let mut rels = parse_rels(x)?;
                rels.retain(|l| l.id != r.rid);
                pkg.set(&rels_name, write_rels(&rels).into_bytes());
            }
            pkg.remove(&r.part);
            pkg.remove(&rels_part(&r.part));
            let mut types = pkg
                .text(CONTENT_TYPES)?
                .ok_or("no content types")?
                .to_owned();
            let o = format!("<Override PartName=\"/{}\"", esc_attr(&r.part));
            if let Some(at) = types.find(&o)
                && let Some(end) = types[at..].find("/>")
            {
                types.replace_range(at..at + end + 2, "");
            }
            pkg.set(CONTENT_TYPES, types.into_bytes());
        }
    }
    let mut ct = String::new();
    let mut by_sheet: Vec<(u32, Vec<&ChartSave>)> = Vec::new();
    for c in charts {
        match by_sheet.iter_mut().find(|(id, _)| *id == c.sheet_id) {
            Some((_, v)) => v.push(c),
            None => by_sheet.push((c.sheet_id, vec![c])),
        }
    }
    for (sheet_id, list) in by_sheet {
        let sheet = sheets
            .iter()
            .find(|s| s.sheet_id == sheet_id && s.kind == SheetKind::Work)
            .ok_or_else(|| format!("chart sheet {sheet_id} is missing"))?;
        let sheet_rels_name = rels_part(&sheet.part);
        let mut sheet_rels = match pkg.text(&sheet_rels_name)? {
            Some(x) => parse_rels(x)?,
            None => Vec::new(),
        };
        // The sheet's drawing: the one its <drawing> points at, if any.
        let xml = pkg
            .text(&sheet.part)?
            .ok_or("sheet part is missing")?
            .to_owned();
        let sk = Skeleton::new(&xml);
        let existing = {
            let doc = Document::parse(&sk.xml).map_err(|e| e.to_string())?;
            let root = doc.root_element();
            root.children()
                .find(|c| is_main(*c, "drawing"))
                .and_then(|d| d.attribute((NS_R, "id")))
                .and_then(|rid| sheet_rels.iter().find(|r| r.id == rid && !r.external))
                .and_then(|r| resolve(&sheet.part, &r.target))
        };
        let drawing = match existing {
            Some(d) if pkg.has(&d) => d,
            _ => {
                let d = (1..)
                    .map(|n| format!("xl/drawings/drawing{n}.xml"))
                    .find(|n| !pkg.has(n))
                    .expect("a free name");
                pkg.set(
                    &d,
                    format!(
                        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr xmlns:xdr=\"{NS_XDR}\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"></xdr:wsDr>"
                    )
                    .into_bytes(),
                );
                ct.push_str(&format!(
                    "<Override PartName=\"/{}\" ContentType=\"{DRAWING_CT}\"/>",
                    esc_attr(&d)
                ));
                let rid = IdAlloc::new(&sheet_rels).next();
                sheet_rels.push(Rel {
                    id: rid.clone(),
                    kind: format!("{REL_BASE}drawing"),
                    target: relative(&sheet.part, &d),
                    external: false,
                });
                let new = put_drawing_element(&xml, &rid)?;
                pkg.set(&sheet.part, new.into_bytes());
                d
            }
        };
        pkg.set(&sheet_rels_name, write_rels(&sheet_rels).into_bytes());
        let drawing_rels_name = rels_part(&drawing);
        let mut drawing_rels = match pkg.text(&drawing_rels_name)? {
            Some(x) => parse_rels(x)?,
            None => Vec::new(),
        };
        let mut dxml = pkg
            .text(&drawing)?
            .ok_or("drawing part is missing")?
            .to_owned();
        let (prefix, mut next_id) = {
            let doc = Document::parse(&dxml).map_err(|e| format!("{drawing}: {e}"))?;
            let root = doc.root_element();
            let prefix = match root.lookup_prefix(NS_XDR) {
                Some("") => String::new(),
                Some(p) => format!("{p}:"),
                None => return Err(format!("{drawing} is not a SpreadsheetML drawing")),
            };
            let max = doc
                .descendants()
                .filter(|n| n.tag_name().name() == "cNvPr")
                .filter_map(|n| n.attribute("id")?.parse::<u32>().ok())
                .max()
                .unwrap_or(1);
            (prefix, max + 1)
        };
        let mut anchors = String::new();
        for c in list {
            // Saved before in this drawing: update it there.
            if let Some(sv) = &c.saved
                && sv.drawing == drawing
                && (c.shape.is_some() || pkg.has(&sv.part))
                && let Some(range) = chart_anchor_range(&dxml, sv.cnvpr, &sv.rid)
            {
                match (&c.picture, &c.shape) {
                    (_, Some(_)) => {}
                    (Some(pic), _) => pkg.set(&sv.part, pic.data.to_vec()),
                    _ => pkg.set(&sv.part, c.xml.clone().into_bytes()),
                }
                let media = shape_media(pkg, &mut ct, &drawing, &mut drawing_rels, c, sv.cnvpr);
                dxml.replace_range(
                    range,
                    &object_anchor(&prefix, c, sv.cnvpr, &sv.rid, media.as_deref()),
                );
                written.push((c.id, sv.clone()));
                continue;
            }
            if let Some(obj) = &c.shape {
                let media = shape_media(pkg, &mut ct, &drawing, &mut drawing_rels, c, next_id);
                anchors.push_str(&object_anchor(&prefix, c, next_id, "", media.as_deref()));
                written.push((
                    c.id,
                    SavedChart {
                        drawing: drawing.clone(),
                        cnvpr: next_id,
                        part: String::new(),
                        rid: String::new(),
                    },
                ));
                next_id += cnvpr_count(obj);
                continue;
            }
            let (part, kind) = match &c.picture {
                Some(pic) => {
                    let ext = pic.ext.to_lowercase();
                    let part = (1..)
                        .map(|n| format!("xl/media/image{n}.{ext}"))
                        .find(|n| !pkg.has(n))
                        .expect("a free name");
                    pkg.set(&part, pic.data.to_vec());
                    ct.push_str(&format!(
                        "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
                        esc_attr(&part),
                        image_ct(&ext)
                    ));
                    (part, "image")
                }
                None => {
                    let part = (1..)
                        .map(|n| format!("xl/charts/chart{n}.xml"))
                        .find(|n| !pkg.has(n))
                        .expect("a free name");
                    pkg.set(&part, c.xml.clone().into_bytes());
                    ct.push_str(&format!(
                        "<Override PartName=\"/{}\" ContentType=\"{CHART_CT}\"/>",
                        esc_attr(&part)
                    ));
                    if let Some(links) = &c.links {
                        chart_links::write_links(pkg, &mut ct, &part, links);
                    }
                    (part, "chart")
                }
            };
            let rid = IdAlloc::new(&drawing_rels).next();
            drawing_rels.push(Rel {
                id: rid.clone(),
                kind: format!("{REL_BASE}{kind}"),
                target: relative(&drawing, &part),
                external: false,
            });
            anchors.push_str(&object_anchor(&prefix, c, next_id, &rid, None));
            written.push((
                c.id,
                SavedChart {
                    drawing: drawing.clone(),
                    cnvpr: next_id,
                    part: part.clone(),
                    rid: rid.clone(),
                },
            ));
            next_id += 1;
        }
        let close = dxml
            .rfind("</")
            .ok_or_else(|| format!("{drawing} is not closed"))?;
        if dxml[..].trim_end().ends_with("/>") && !dxml.contains("</") {
            return Err(format!("{drawing} has an empty root"));
        }
        dxml.insert_str(close, &anchors);
        pkg.set(&drawing, dxml.into_bytes());
        pkg.set(&drawing_rels_name, write_rels(&drawing_rels).into_bytes());
    }
    if !ct.is_empty() {
        let mut types = pkg
            .text(CONTENT_TYPES)?
            .ok_or("no content types")?
            .to_owned();
        let at = types.rfind("</Types>").ok_or("content types not closed")?;
        types.insert_str(at, &ct);
        pkg.set(CONTENT_TYPES, types.into_bytes());
    }
    Ok(written)
}

/// The byte range of the anchor holding chart `rid` with `cNvPr id` `cnvpr`
/// in drawing XML (`rid` empty: a shape, found by its id alone).
fn chart_anchor_range(xml: &str, cnvpr: u32, rid: &str) -> Option<std::ops::Range<usize>> {
    let doc = Document::parse(xml).ok()?;
    let a = doc.root_element().children().find(|a| {
        crate::drawing::is_anchor(*a)
            && crate::drawing::c_nv_pr(*a).and_then(|n| n.attribute("id"))
                == Some(&cnvpr.to_string())
            && (rid.is_empty()
                || a.descendants().any(|d| {
                    (d.tag_name().name() == "chart" && d.attribute((NS_R, "id")) == Some(rid))
                        || (d.tag_name().name() == "blip"
                            && d.attribute((NS_R, "embed")) == Some(rid))
                }))
    })?;
    Some(a.range())
}

/// The anchor of a new chart in a drawing whose SpreadsheetDrawing prefix is
/// `p` (`xdr:` or empty).
/// A copied group's pictures and charts (`c.media`) as image and chart
/// parts of `drawing`, with
/// relationships whose ids follow from the shape's `cNvPr id` (the same at
/// every save); returns the shape's element with its `r:embed`s pointing
/// at them (`None`: no pictures).
fn shape_media(
    pkg: &mut Package,
    ct: &mut String,
    drawing: &str,
    rels: &mut Vec<Rel>,
    c: &ChartSave,
    cnvpr: u32,
) -> Option<String> {
    let xml = c.shape.as_ref()?;
    if c.media.is_empty() {
        return None;
    }
    let mut map: Vec<(String, String)> = Vec::new();
    for (i, (old, ext, data)) in c.media.iter().enumerate() {
        let id = format!("rIdKm{cnvpr}x{i}");
        if ext == crate::drawing::GROUP_CHART && !rels.iter().any(|r| r.id == id) {
            // A chart inside a copied group: a chart part of its own.
            let part = (1..)
                .map(|n| format!("xl/charts/chart{n}.xml"))
                .find(|n| !pkg.has(n))
                .expect("a free name");
            pkg.set(&part, data.to_vec());
            ct.push_str(&format!(
                "<Override PartName=\"/{}\" ContentType=\"{CHART_CT}\"/>",
                esc_attr(&part)
            ));
            rels.push(Rel {
                id: id.clone(),
                kind: format!("{REL_BASE}chart"),
                target: relative(drawing, &part),
                external: false,
            });
        } else if !rels.iter().any(|r| r.id == id) {
            let ext = ext.to_lowercase();
            let part = (1..)
                .map(|n| format!("xl/media/image{n}.{ext}"))
                .find(|n| !pkg.has(n))
                .expect("a free name");
            pkg.set(&part, data.to_vec());
            ct.push_str(&format!(
                "<Override PartName=\"/{}\" ContentType=\"{}\"/>",
                esc_attr(&part),
                image_ct(&ext)
            ));
            rels.push(Rel {
                id: id.clone(),
                kind: format!("{REL_BASE}image"),
                target: relative(drawing, &part),
                external: false,
            });
        }
        map.push((old.clone(), id));
    }
    let doc = Document::parse(xml).ok()?;
    let mut edits: Vec<std::ops::Range<usize>> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        for a in n.attributes() {
            if a.namespace() == Some(NS_R)
                && matches!(a.name(), "embed" | "link" | "id")
                && let Some((_, new)) = map.iter().find(|(o, _)| o == a.value())
            {
                edits.push(a.range_value());
                texts.push(new.clone());
            }
        }
    }
    let mut out = xml.clone();
    let mut all: Vec<_> = edits.into_iter().zip(texts).collect();
    all.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    for (r, t) in all {
        out.replace_range(r, &t);
    }
    Some(out)
}

fn object_anchor(p: &str, c: &ChartSave, id: u32, rid: &str, shape: Option<&str>) -> String {
    let (open, close) = match c.anchor {
        crate::drawing::Anchor::TwoCell { edit_as, .. } => {
            let e = match edit_as {
                crate::drawing::EditAs::TwoCell => "",
                crate::drawing::EditAs::OneCell => " editAs=\"oneCell\"",
                crate::drawing::EditAs::Absolute => " editAs=\"absolute\"",
            };
            (
                format!("<{p}twoCellAnchor{e}>"),
                format!("</{p}twoCellAnchor>"),
            )
        }
        crate::drawing::Anchor::OneCell { .. } => (
            format!("<{p}oneCellAnchor>"),
            format!("</{p}oneCellAnchor>"),
        ),
        crate::drawing::Anchor::Absolute { .. } => (
            format!("<{p}absoluteAnchor>"),
            format!("</{p}absoluteAnchor>"),
        ),
    };
    if let Some(obj) = shape.or(c.shape.as_deref()) {
        return format!(
            "{open}{pos}{obj}<{p}clientData/>{close}",
            pos = c.anchor.position_xml(p),
            obj = with_cnvpr_id(obj, id),
        );
    }
    if let Some(pic) = &c.picture {
        const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
        let [l, t, r, b] = pic.crop.map(|f| (f * 100_000.0).round() as i64);
        let src = if [l, t, r, b] == [0; 4] {
            String::new()
        } else {
            format!("<a:srcRect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/>")
        };
        let descr = if pic.descr.is_empty() {
            String::new()
        } else {
            format!(" descr=\"{}\"", esc_attr(&pic.descr))
        };
        let geom = pic
            .shape
            .as_deref()
            .unwrap_or("<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>");
        let outline = pic.outline.as_deref().unwrap_or_default();
        return format!(
            "{open}{pos}<{p}pic xmlns:a=\"{A}\"><{p}nvPicPr><{p}cNvPr id=\"{id}\" name=\"{name}\"{descr}/><{p}cNvPicPr><a:picLocks noChangeAspect=\"1\"/></{p}cNvPicPr></{p}nvPicPr><{p}blipFill><a:blip xmlns:r=\"{NS_R}\" r:embed=\"{rid}\"/>{src}<a:stretch><a:fillRect/></a:stretch></{p}blipFill><{p}spPr><a:xfrm{turn}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></a:xfrm>{geom}{outline}</{p}spPr></{p}pic><{p}clientData/>{close}",
            pos = c.anchor.position_xml(p),
            turn = pic.turn.xfrm_attributes(),
            name = esc_attr(&c.name),
            rid = esc_attr(rid),
        );
    }
    format!(
        "{open}{pos}<{p}graphicFrame macro=\"\"><{p}nvGraphicFramePr><{p}cNvPr id=\"{id}\" name=\"{name}\"/><{p}cNvGraphicFramePr/></{p}nvGraphicFramePr><{p}xfrm><a:off x=\"0\" y=\"0\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"/><a:ext cx=\"0\" cy=\"0\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"/></{p}xfrm><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"{NS_R}\" r:id=\"{rid}\"/></a:graphicData></a:graphic></{p}graphicFrame><{p}clientData/>{close}",
        pos = c.anchor.position_xml(p),
        name = esc_attr(&c.name),
        rid = esc_attr(rid),
    )
}

/// An object element with its `cNvPr` ids numbered from `id` (a group's
/// shapes after the group's own), so they are unique in the drawing.
fn with_cnvpr_id(obj: &str, id: u32) -> String {
    let Ok(doc) = Document::parse(obj) else {
        return obj.to_owned();
    };
    let ranges: Vec<std::ops::Range<usize>> = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "cNvPr")
        .filter_map(|n| n.attributes().find(|a| a.name() == "id"))
        .map(|a| a.range_value())
        .collect();
    let mut s = obj.to_owned();
    for (i, r) in ranges.into_iter().enumerate().rev() {
        s.replace_range(r, &(id + i as u32).to_string());
    }
    s
}

/// How many `cNvPr` ids an object element takes.
fn cnvpr_count(obj: &str) -> u32 {
    let n = Document::parse(obj).map_or(0, |d| {
        d.descendants()
            .filter(|n| n.tag_name().name() == "cNvPr")
            .count()
    });
    (n as u32).max(1)
}

/// A worksheet's XML with `<drawing r:id="rid"/>` in schema order.
fn put_drawing_element(full: &str, rid: &str) -> Result<String, String> {
    let sk = Skeleton::new(full);
    let doc = Document::parse(&sk.xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    let prefix = match root.lookup_prefix(NS_R) {
        Some(p) if !p.is_empty() => p.to_owned(),
        _ => return Err("the worksheet doesn't bind the relationships namespace".into()),
    };
    let close = sk.xml[..root.range().end]
        .rfind("</")
        .ok_or("worksheet is not closed")?;
    let order = |name: &str| SHEET_ORDER.iter().position(|n| *n == name);
    let present: Vec<(usize, usize)> = root
        .children()
        .filter(|c| c.is_element())
        .filter_map(|c| Some((order(c.tag_name().name())?, c.range().start)))
        .collect();
    let at = insert_point(&present, order("drawing").expect("known"), close);
    let at = sk.full_offset(at);
    Ok(apply_edits(
        full,
        vec![(
            at..at,
            format!("<drawing {prefix}:id=\"{}\"/>", esc_attr(rid)),
        )],
    ))
}

const TABLE_CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";

/// Whether two `<sortState>` elements sort the same way (prefixed
/// attributes and namespace declarations aside).
fn same_sort(a: &str, b: &str) -> bool {
    /// Each element's name and its sorted unprefixed attributes.
    type Shape = Vec<(String, Vec<(String, String)>)>;
    fn shape(x: &str) -> Option<Shape> {
        let doc = Document::parse(x).ok()?;
        Some(
            doc.root_element()
                .descendants()
                .filter(|n| n.is_element())
                .map(|n| {
                    let mut attrs: Vec<(String, String)> = n
                        .attributes()
                        .filter(|a| a.namespace().is_none())
                        .map(|a| (a.name().to_owned(), a.value().to_owned()))
                        .collect();
                    attrs.sort();
                    (n.tag_name().name().to_owned(), attrs)
                })
                .collect(),
        )
    }
    shape(a).is_some_and(|x| Some(x) == shape(b))
}

/// Whether a table part covers the same range with the same column names
/// as `t`.
fn same_table_shape(xml: &str, t: &ironcalc_base::types::Table) -> bool {
    let Ok(doc) = Document::parse(xml) else {
        return false;
    };
    let root = doc.root_element();
    if root.attribute("ref") != Some(t.reference.as_str()) {
        return false;
    }
    let names: Vec<&str> = root
        .descendants()
        .filter(|n| is_main(*n, "tableColumn"))
        .filter_map(|n| n.attribute("name"))
        .collect();
    names.len() == t.columns.len() && names.iter().zip(&t.columns).all(|(a, c)| *a == c.name)
}

/// Write tables made or changed in Kantor: rewrite the package's part of a
/// table with one of its names, or add a part (with its relationship, a
/// `<tablePart>` and a content type).
fn write_tables(
    pkg: &mut Package,
    sheets: &[SheetEntry],
    tables: &[TableSave],
    removed_parts: &RefCell<HashMap<String, String>>,
) -> Result<(), String> {
    // Existing table parts: lower-case name -> (part, id).
    let mut existing: HashMap<String, (String, u32)> = HashMap::new();
    let mut max_id = 0;
    let names: Vec<String> = pkg
        .parts()
        .filter(|n| {
            let l = n.to_lowercase();
            l.starts_with("xl/tables/") && l.ends_with(".xml") && !l.contains("/_rels/")
        })
        .map(str::to_owned)
        .collect();
    for part in names {
        let Some(xml) = pkg.text(&part)? else {
            continue;
        };
        let Ok(doc) = Document::parse(xml) else {
            continue;
        };
        let root = doc.root_element();
        let id = root
            .attribute("id")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        max_id = max_id.max(id);
        if let Some(n) = root.attribute("name") {
            existing.insert(n.to_lowercase(), (part.clone(), id));
        }
    }
    let mut ct = String::new();
    for t in tables {
        let found = t
            .names
            .iter()
            .find_map(|n| existing.get(&n.to_lowercase()).cloned());
        if let Some((part, id)) = found {
            let old = pkg.text(&part)?.map(str::to_owned);
            let xml = crate::table_edit::table_xml(&t.table, id, old.as_deref());
            pkg.set(&part, xml.into_bytes());
            continue;
        }
        // A renamed table: its original part (dropped from the package)
        // gives what the model doesn't hold.
        let removed = removed_parts.borrow();
        let old = t
            .names
            .iter()
            .find_map(|n| removed.get(&n.to_lowercase()).map(String::as_str))
            .or_else(|| {
                // Renamed in an earlier save of the session and back: the
                // part with the same range and columns.
                removed
                    .values()
                    .find(|xml| same_table_shape(xml, &t.table))
                    .map(String::as_str)
            });
        let sheet = sheets
            .iter()
            .find(|s| s.sheet_id == t.sheet_id && s.kind == SheetKind::Work)
            .ok_or_else(|| format!("table {}: sheet {} is missing", t.table.name, t.sheet_id))?;
        max_id += 1;
        let part = (1..)
            .map(|n| format!("xl/tables/table{n}.xml"))
            .find(|n| !pkg.has(n))
            .expect("a free name");
        pkg.set(
            &part,
            crate::table_edit::table_xml(&t.table, max_id, old).into_bytes(),
        );
        ct.push_str(&format!(
            "<Override PartName=\"/{}\" ContentType=\"{TABLE_CT}\"/>",
            esc_attr(&part)
        ));
        let rels_name = rels_part(&sheet.part);
        let mut rels = match pkg.text(&rels_name)? {
            Some(x) => parse_rels(x)?,
            None => Vec::new(),
        };
        let rid = IdAlloc::new(&rels).next();
        rels.push(Rel {
            id: rid.clone(),
            kind: format!("{REL_BASE}table"),
            target: relative(&sheet.part, &part),
            external: false,
        });
        pkg.set(&rels_name, write_rels(&rels).into_bytes());
        let xml = pkg.take_text(&sheet.part)?.ok_or("sheet part is missing")?;
        let new = add_table_part(&xml, &rid).map_err(|e| format!("{:?}: {e}", sheet.name))?;
        pkg.set(&sheet.part, new.into_bytes());
        existing.insert(t.table.name.to_lowercase(), (part, max_id));
    }
    if !ct.is_empty() {
        let mut types = pkg
            .text(CONTENT_TYPES)?
            .ok_or("no content types")?
            .to_owned();
        let at = types.rfind("</Types>").ok_or("content types not closed")?;
        types.insert_str(at, &ct);
        pkg.set(CONTENT_TYPES, types.into_bytes());
    }
    Ok(())
}

/// A worksheet's XML with `<tablePart r:id="rid"/>` added to its
/// `<tableParts>` (made if missing).
fn add_table_part(full: &str, rid: &str) -> Result<String, String> {
    let sk = Skeleton::new(full);
    let doc = Document::parse(&sk.xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    let prefix = match root.lookup_prefix(NS_R) {
        Some(p) if !p.is_empty() => p.to_owned(),
        _ => return Err("the worksheet doesn't bind the relationships namespace".into()),
    };
    let one = format!("<tablePart {prefix}:id=\"{}\"/>", esc_attr(rid));
    let edit = match root.children().find(|c| is_main(*c, "tableParts")) {
        Some(tp) => {
            let n = tp.children().filter(|c| is_main(*c, "tablePart")).count() + 1;
            let mut text = format!("<tableParts count=\"{n}\">");
            for c in tp.children().filter(|c| c.is_element()) {
                text.push_str(&sk.xml[c.range()]);
            }
            text.push_str(&one);
            text.push_str("</tableParts>");
            (tp.range(), text)
        }
        None => {
            let close = sk.xml[..root.range().end]
                .rfind("</")
                .ok_or("worksheet is not closed")?;
            let at = match root.children().find(|c| is_main(*c, "extLst")) {
                Some(e) => e.range().start,
                None => close,
            };
            (
                at..at,
                format!("<tableParts count=\"1\">{one}</tableParts>"),
            )
        }
    };
    let r = sk.full_offset(edit.0.start)..sk.full_offset(edit.0.end);
    Ok(apply_edits(full, vec![(r, edit.1)]))
}

/// A worksheet's XML with `patch` applied. Only the skeleton is parsed.
fn patch_sheet(full: &str, patch: &SheetPatch) -> Result<String, String> {
    let sk = Skeleton::new(full);
    let doc = Document::parse(&sk.xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.lookup_namespace_uri(None) != Some(NS_MAIN) {
        return Err("unexpected namespaces".into());
    }
    let close = sk.xml[..root.range().end]
        .rfind("</")
        .ok_or("worksheet is not closed")?;
    let order = |name: &str| SHEET_ORDER.iter().position(|n| *n == name);
    let present: Vec<(usize, usize)> = root
        .children()
        .filter(|c| c.is_element())
        .filter_map(|c| Some((order(c.tag_name().name())?, c.range().start)))
        .collect();
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut inserts: HashMap<usize, Vec<(usize, String)>> = HashMap::new();
    let mut put = |name: &str, text: Option<String>, edits: &mut Vec<_>| -> Result<(), String> {
        let o = order(name).ok_or_else(|| format!("unknown element {name}"))?;
        match root.children().find(|c| is_main(*c, name)) {
            Some(n) => edits.push((n.range(), text.unwrap_or_default())),
            None => {
                if let Some(text) = text {
                    let at = insert_point(&present, o, close);
                    inserts.entry(at).or_default().push((o, text));
                }
            }
        }
        Ok(())
    };
    for (name, text) in &patch.elements {
        put(name, text.clone(), &mut edits)?;
    }
    if let Some(attrs) = &patch.page_setup {
        let text = match root.children().find(|c| is_main(*c, "pageSetup")) {
            Some(n) => {
                let mut out = String::from("<pageSetup");
                for (k, v) in attrs {
                    out.push_str(&format!(" {k}=\"{}\"", esc_attr(v)));
                }
                for a in n.attributes() {
                    let modelled = a.namespace().is_none()
                        && crate::print::PAGE_SETUP_ATTRS.contains(&a.name());
                    if !modelled {
                        write_attr_same(&mut out, a, n)?;
                    }
                }
                out.push_str("/>");
                out
            }
            None => {
                let mut out = String::from("<pageSetup");
                for (k, v) in attrs {
                    out.push_str(&format!(" {k}=\"{}\"", esc_attr(v)));
                }
                out.push_str("/>");
                out
            }
        };
        put("pageSetup", Some(text), &mut edits)?;
    }
    if let Some(fit) = patch.fit_to_page {
        let pr = root.children().find(|c| is_main(*c, "sheetPr"));
        let setup = pr.and_then(|p| p.children().find(|c| is_main(*c, "pageSetUpPr")));
        let new_setup = |old: Option<Node>| -> Result<String, String> {
            let mut out = String::from("<pageSetUpPr");
            if let Some(o) = old {
                for a in o.attributes() {
                    if !(a.namespace().is_none() && a.name() == "fitToPage") {
                        write_attr_same(&mut out, a, o)?;
                    }
                }
            }
            if fit {
                out.push_str(" fitToPage=\"1\"");
            }
            out.push_str("/>");
            Ok(out)
        };
        match (pr, setup) {
            (_, Some(s)) => edits.push((s.range(), new_setup(Some(s))?)),
            (Some(p), None) if fit => {
                // CT_SheetPr: tabColor, outlinePr, pageSetUpPr.
                let at = match p.children().rfind(|c| c.is_element()) {
                    Some(last) => last.range().end,
                    None => {
                        let r = p.range();
                        if sk.xml[..r.end].ends_with("/>") {
                            // `<sheetPr .../>`: open it up.
                            let head = &sk.xml[r.start..r.end - 2];
                            edits.push((
                                r.clone(),
                                format!("{head}>{}</sheetPr>", new_setup(None)?),
                            ));
                            usize::MAX
                        } else {
                            r.end - "</sheetPr>".len()
                        }
                    }
                };
                if at != usize::MAX {
                    edits.push((at..at, new_setup(None)?));
                }
            }
            (None, None) if fit => {
                let first = root
                    .children()
                    .find(|n| n.is_element())
                    .ok_or("empty worksheet")?
                    .range()
                    .start;
                edits.push((
                    first..first,
                    format!("<sheetPr>{}</sheetPr>", new_setup(None)?),
                ));
            }
            _ => {}
        }
    }
    if (patch.frozen_view.is_some()
        || patch.break_preview.is_some()
        || !patch.view_attrs.is_empty())
        && let Some(view) = root
            .children()
            .find(|c| is_main(*c, "sheetViews"))
            .and_then(|v| v.children().find(|c| is_main(*c, "sheetView")))
    {
        let mut out = String::from("<sheetView");
        let page_layout = view.attribute("view") == Some("pageLayout");
        for a in view.attributes() {
            let plain = a.namespace().is_none();
            if plain && a.name() == "topLeftCell" && patch.frozen_view.is_some() {
                continue;
            }
            if plain && a.name() == "view" && patch.break_preview.is_some() {
                continue;
            }
            // Zooms come from the workbook's live values.
            if plain && patch.view_attrs.iter().any(|(k, _)| *k == a.name()) {
                continue;
            }
            write_attr_same(&mut out, a, view)?;
        }
        for (k, v) in &patch.view_attrs {
            out.push_str(&format!(" {k}=\"{}\"", esc_attr(v)));
        }
        match patch.break_preview {
            Some(true) => out.push_str(" view=\"pageBreakPreview\""),
            Some(false) if page_layout => out.push_str(" view=\"pageLayout\""),
            _ => {}
        }
        if let Some((origin, split)) = patch.frozen_view {
            out.push_str(&format!(
                " topLeftCell=\"{}\">{}</sheetView>",
                crate::cell_name(origin.0, origin.1),
                frozen_pane_xml(origin, split)
            ));
            edits.push((view.range(), out));
        } else {
            // Only the start tag: the panes and selections stay.
            let xml = &sk.xml[view.range()];
            let end = start_tag_end(xml).ok_or("sheetView is not closed")?;
            let self_closing = xml[..end].ends_with("/>");
            out.push_str(if self_closing { "/>" } else { ">" });
            let r = view.range();
            edits.push((r.start..r.start + end, out));
        }
    }
    let added = patch.add_exts.concat();
    let list = root.children().find(|c| is_main(*c, "extLst"));
    if list.is_none() && !added.is_empty() {
        let o = order("extLst").ok_or("unknown element extLst")?;
        let at = insert_point(&present, o, close);
        let text = format!("<extLst>{added}</extLst>");
        inserts.entry(at).or_default().push((o, text));
    }
    if (!patch.remove_exts.is_empty() || !added.is_empty())
        && let Some(list) = list
    {
        let exts: Vec<Node> = list.children().filter(|e| e.is_element()).collect();
        let gone: Vec<Node> = exts
            .iter()
            .copied()
            .filter(|e| {
                is_main(*e, "ext")
                    && e.attribute("uri").is_some_and(|u| {
                        patch.remove_exts.iter().any(|r| r.eq_ignore_ascii_case(u))
                    })
            })
            .collect();
        if gone.len() == exts.len() && (!gone.is_empty() || !added.is_empty()) {
            let text = if added.is_empty() {
                String::new()
            } else {
                format!("<extLst>{added}</extLst>")
            };
            edits.push((list.range(), text));
        } else {
            if !added.is_empty() {
                let end = list.range().end - "</extLst>".len();
                if !sk.xml[end..].starts_with("</extLst>") {
                    return Err("extLst is not closed as expected".into());
                }
                edits.push((end..end, added));
            }
            for e in gone {
                edits.push((e.range(), String::new()));
            }
        }
    }
    for (at, mut list) in inserts {
        list.sort_by_key(|(o, _)| *o);
        edits.push((at..at, list.into_iter().map(|(_, t)| t).collect()));
    }
    // Back to the full XML (cells are never edited).
    let edits = edits
        .into_iter()
        .map(|(r, t)| (sk.full_offset(r.start)..sk.full_offset(r.end), t))
        .collect();
    Ok(apply_edits(full, edits))
}

/// Write attribute `a` of `n` with the prefix its document gives it.
/// `<pane>` and `<selection>`s of frozen panes whose top-left cell is
/// `origin` and whose first unfrozen cell is `split` (both from A1).
fn frozen_pane_xml(origin: (u32, u32), split: (u32, u32)) -> String {
    let rows = split.0.saturating_sub(origin.0);
    let cols = split.1.saturating_sub(origin.1);
    let first = crate::cell_name(split.0, split.1);
    match (rows > 0, cols > 0) {
        (true, true) => format!(
            "<pane xSplit=\"{cols}\" ySplit=\"{rows}\" topLeftCell=\"{first}\" activePane=\"bottomRight\" state=\"frozen\"/>\
             <selection pane=\"topRight\"/><selection pane=\"bottomLeft\"/>\
             <selection pane=\"bottomRight\" activeCell=\"{first}\" sqref=\"{first}\"/>"
        ),
        (true, false) => format!(
            "<pane ySplit=\"{rows}\" topLeftCell=\"{first}\" activePane=\"bottomLeft\" state=\"frozen\"/>\
             <selection pane=\"bottomLeft\" activeCell=\"{first}\" sqref=\"{first}\"/>"
        ),
        (false, true) => format!(
            "<pane xSplit=\"{cols}\" topLeftCell=\"{first}\" activePane=\"topRight\" state=\"frozen\"/>\
             <selection pane=\"topRight\" activeCell=\"{first}\" sqref=\"{first}\"/>"
        ),
        (false, false) => String::new(),
    }
}

/// The length of the start tag `xml` begins with (quotes respected).
fn start_tag_end(xml: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in xml.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '>') => return Some(i + 1),
            _ => {}
        }
    }
    None
}

fn write_attr_same(out: &mut String, a: roxmltree::Attribute, n: Node) -> Result<(), String> {
    let prefix = match a.namespace() {
        None => String::new(),
        Some(NS_XML) => "xml:".into(),
        Some(ns) => match n.lookup_prefix(ns) {
            Some(p) if !p.is_empty() => format!("{p}:"),
            _ => return Err(format!("attribute {} has no prefix", a.name())),
        },
    };
    out.push_str(&format!(
        " {prefix}{}=\"{}\"",
        a.name(),
        esc_attr(a.value())
    ));
    Ok(())
}

/// The workbook XML with built-in names set or removed per sheet.
fn patch_names(
    xml: &str,
    sheets: &[SheetEntry],
    names: &[(u32, &'static str, Option<String>)],
) -> Result<String, String> {
    let doc = Document::parse(xml).map_err(|e| format!("workbook: {e}"))?;
    let root = doc.root_element();
    let list = root.children().find(|c| is_main(*c, "definedNames"));
    let local_of = |id: u32| sheets.iter().find(|s| s.sheet_id == id).map(|s| s.pos);
    let mut text = String::new();
    // Names kept: those not patched.
    if let Some(l) = list {
        for n in l.children().filter(|c| is_main(*c, "definedName")) {
            let name = n.attribute("name").unwrap_or_default();
            let local = n
                .attribute("localSheetId")
                .and_then(|v| v.parse::<usize>().ok());
            let patched = names.iter().any(|(id, nm, _)| {
                nm.eq_ignore_ascii_case(name) && local.is_some() && local_of(*id) == local
            });
            if !patched {
                text.push_str(&xml[n.range()]);
            }
        }
    }
    for (id, name, formula) in names {
        let (Some(local), Some(f)) = (local_of(*id), formula) else {
            continue;
        };
        text.push_str(&format!(
            "<definedName name=\"{name}\" localSheetId=\"{local}\">{}</definedName>",
            esc_text(f)
        ));
    }
    let new_list = if text.is_empty() {
        String::new()
    } else {
        format!("<definedNames>{text}</definedNames>")
    };
    let edit = match list {
        Some(l) => (l.range(), new_list),
        None => {
            if new_list.is_empty() {
                return Ok(xml.to_owned());
            }
            // CT_Workbook: after sheets, functionGroups, externalReferences.
            let at = root
                .children()
                .rfind(|c| {
                    ["sheets", "functionGroups", "externalReferences"]
                        .iter()
                        .any(|n| is_main(*c, n))
                })
                .ok_or("the workbook has no <sheets>")?
                .range()
                .end;
            (at..at, new_list)
        }
    };
    Ok(apply_edits(xml, vec![edit]))
}

// ------------------------------------------------------------------ moving parts

/// The text node of `parent`'s child called `name` (any namespace), and the
/// number it holds.
fn child_number<'a, 'i>(parent: Node<'a, 'i>, name: &str) -> Option<(Node<'a, 'i>, u32)> {
    let t = text_of(parent.children().find(|c| c.tag_name().name() == name)?)?;
    Some((t, t.text()?.trim().parse().ok()?))
}

/// The text node of an element with only text in it.
fn text_of<'a, 'i>(n: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    n.first_child().filter(|t| t.is_text())
}

/// A carried part with its cell references moved, or `None` if nothing in
/// it changes. `home` is the sheet the part belongs to.
fn move_part(
    part: &str,
    kind: &str,
    data: &[u8],
    home: Option<u32>,
    m: &Merge,
) -> Result<Option<Vec<u8>>, String> {
    let moves = m.moves;
    let what = kind.rsplit('.').next().unwrap_or_default();
    let is = |suffix: &str| kind.ends_with(suffix);
    let home_moved = home.is_some_and(|h| moves.touches(h));
    let edited = home.and_then(|h| m.drawings.get(&h));
    let kind_of = if is("spreadsheetml.comments+xml") {
        "comments"
    } else if what == "threadedcomments+xml" {
        "threaded"
    } else if is("officedocument.vmlDrawing") || part.to_lowercase().ends_with(".vml") {
        "vml"
    } else if is("officedocument.drawing+xml") {
        "drawing"
    } else if is("drawingml.chart+xml") || is("ms-office.chartex+xml") {
        "chart"
    } else if is("spreadsheetml.pivotTable+xml") {
        "pivot"
    } else if is("spreadsheetml.pivotCacheDefinition+xml") {
        "pivotCache"
    } else {
        return Ok(None);
    };
    if !matches!(kind_of, "chart" | "pivotCache")
        && !home_moved
        && !(kind_of == "drawing" && edited.is_some())
    {
        return Ok(None);
    }
    let xml = std::str::from_utf8(strip_bom(data)).map_err(|_| "not UTF-8".to_owned())?;
    let doc = Document::parse(xml).map_err(|e| e.to_string())?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let home = home.unwrap_or(u32::MAX);
    match kind_of {
        "comments" | "threaded" => {
            let tag = if kind_of == "comments" {
                "comment"
            } else {
                "threadedComment"
            };
            for c in doc
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == tag)
            {
                let Some(a) = c.attributes().find(|a| a.name() == "ref") else {
                    continue;
                };
                match moves.sqref(home, a.value()) {
                    Some(v) if v != a.value() => edits.push((a.range_value(), esc_attr(&v))),
                    Some(_) => {}
                    None => edits.push((c.range(), String::new())),
                }
            }
        }
        "vml" => {
            for data in doc
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "ClientData")
            {
                if let (Some((rt, row)), Some((ct, col))) =
                    (child_number(data, "Row"), child_number(data, "Column"))
                {
                    match moves.cell(home, row, col) {
                        Some((r, c)) => {
                            if r != row {
                                edits.push((rt.range(), r.to_string()));
                            }
                            if c != col {
                                edits.push((ct.range(), c.to_string()));
                            }
                        }
                        None => {
                            // The comment's cell is gone: so is its box.
                            let shape = data.parent().ok_or("ClientData at the top")?;
                            edits.push((shape.range(), String::new()));
                            continue;
                        }
                    }
                }
                let anchor = data.children().find(|c| c.tag_name().name() == "Anchor");
                if let Some(t) = anchor.and_then(text_of) {
                    let v: Vec<u32> = t
                        .text()
                        .unwrap_or_default()
                        .split(',')
                        .filter_map(|x| x.trim().parse().ok())
                        .collect();
                    if v.len() == 8 {
                        let (r1, c1) = moves.point(home, v[2], v[0]);
                        let (r2, c2) = moves.point(home, v[6], v[4]);
                        let anchor = format!(
                            "{c1}, {}, {r1}, {}, {c2}, {}, {r2}, {}",
                            v[1], v[3], v[5], v[7]
                        );
                        edits.push((t.range(), anchor));
                    }
                }
            }
        }
        "drawing" => {
            let edited = edited.map(Vec::as_slice).unwrap_or_default();
            let root = doc.root_element();
            let mut seen = HashSet::new();
            for top in root.children().filter(|n| n.is_element()) {
                // An anchor, or the anchors of an `mc:AlternateContent`'s
                // choice and fallback (a chart of the newer types: they
                // move together, its choice's id names it).
                let (anchors, wrapper): (Vec<Node>, Option<Node>) =
                    if crate::drawing::is_anchor(top) {
                        (vec![top], None)
                    } else if top.tag_name().name() == "AlternateContent" {
                        let list = top
                            .children()
                            .filter(|c| {
                                c.is_element()
                                    && matches!(c.tag_name().name(), "Choice" | "Fallback")
                            })
                            .flat_map(|c| c.children().filter(|a| crate::drawing::is_anchor(*a)))
                            .collect();
                        (list, Some(top))
                    } else {
                        continue;
                    };
                let Some(&first) = anchors.first() else {
                    continue;
                };
                let id = crate::drawing::c_nv_pr(first)
                    .and_then(|n| n.attribute("id")?.parse::<u32>().ok())
                    .filter(|_| {
                        wrapper.is_none()
                            || first.descendants().any(|d| d.tag_name().name() == "chart")
                    });
                if let Some(e) = id.and_then(|id| edited.iter().find(|e| e.id == id)) {
                    seen.insert(e.id);
                    match (e.anchor, wrapper) {
                        (None, Some(w)) => edits.push((w.range(), String::new())),
                        (None, None) => edits.push((first.range(), String::new())),
                        (Some(a), _) => {
                            for (k, anchor) in anchors.iter().enumerate() {
                                let object = if k == 0 { e.object.as_deref() } else { None };
                                edits.push((
                                    anchor.range(),
                                    placed_anchor(*anchor, &a, xml, object),
                                ));
                            }
                        }
                    }
                    continue;
                }
                // A shape's text linked to a cell follows the cell.
                for n in anchors.iter().flat_map(|a| a.descendants()) {
                    if let Some(at) = n.attributes().find(|x| x.name() == "textlink")
                        && !at.value().trim().is_empty()
                    {
                        let v = moves.formula(at.value(), Some(home), &m.sheets);
                        if v != at.value() {
                            edits.push((at.range_value(), esc_attr(&v)));
                        }
                    }
                }
                for corner in anchors.iter().flat_map(|a| {
                    a.children()
                        .filter(|n| n.is_element() && matches!(n.tag_name().name(), "from" | "to"))
                }) {
                    let (Some((rt, row)), Some((ct, col))) =
                        (child_number(corner, "row"), child_number(corner, "col"))
                    else {
                        continue;
                    };
                    let (r, c) = moves.point(home, row, col);
                    if r != row {
                        edits.push((rt.range(), r.to_string()));
                    }
                    if c != col {
                        edits.push((ct.range(), c.to_string()));
                    }
                }
            }
            // Objects a save dropped and an undo brought back.
            let missing: String = edited
                .iter()
                .filter(|e| !seen.contains(&e.id))
                .filter_map(|e| {
                    let a = e.anchor?;
                    let wrapped = format!("<r {}>{}</r>", e.namespaces, e.xml);
                    let doc = Document::parse(&wrapped).ok()?;
                    let el = doc.root_element().first_element_child()?;
                    if el.tag_name().name() != "AlternateContent" {
                        return Some(placed_anchor(el, &a, &wrapped, e.object.as_deref()));
                    }
                    // A chart of the newer types: its choice's and
                    // fallback's anchors, placed.
                    let base = el.range().start;
                    let mut text = wrapped[el.range()].to_owned();
                    let mut reps: Vec<(std::ops::Range<usize>, String)> = el
                        .children()
                        .flat_map(|c| c.children())
                        .filter(|n| crate::drawing::is_anchor(*n))
                        .enumerate()
                        .map(|(k, an)| {
                            let object = if k == 0 { e.object.as_deref() } else { None };
                            (an.range(), placed_anchor(an, &a, &wrapped, object))
                        })
                        .collect();
                    reps.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
                    for (r, t) in reps {
                        text.replace_range(r.start - base..r.end - base, &t);
                    }
                    Some(text)
                })
                .collect();
            if !missing.is_empty() {
                let end = root.range().end;
                let close = xml[..end].rfind("</").ok_or("drawing root not closed")?;
                edits.push((close..close, missing));
            }
        }
        "pivot" => {
            // Where the pivot table is (its page fields are above it).
            if let Some(a) = doc
                .root_element()
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "location")
                .and_then(|l| l.attributes().find(|a| a.name() == "ref"))
            {
                match moves.sqref(home, a.value()) {
                    Some(v) if v != a.value() => edits.push((a.range_value(), esc_attr(&v))),
                    Some(_) => {}
                    None => return Err("its cells were deleted".into()),
                }
            }
        }
        "pivotCache" => {
            // A source range on a sheet (a source by name follows the name).
            for src in doc
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "worksheetSource")
            {
                let (Some(r), Some(sheet)) = (
                    src.attributes().find(|a| a.name() == "ref"),
                    src.attribute("sheet"),
                ) else {
                    continue;
                };
                let Some(&id) = m.sheets.get(&sheet.to_lowercase()) else {
                    continue;
                };
                if let Some(now) = moves.renamed(id)
                    && let Some(a) = src.attributes().find(|a| a.name() == "sheet")
                {
                    edits.push((a.range_value(), esc_attr(now)));
                }
                match moves.sqref(id, r.value()) {
                    Some(v) if v != r.value() => edits.push((r.range_value(), esc_attr(&v))),
                    Some(_) => {}
                    None => return Err("its source cells were deleted".into()),
                }
            }
        }
        _ => {
            // Charts: series and category references.
            for f in doc
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "f")
            {
                let Some(t) = text_of(f) else { continue };
                let text = t.text().unwrap_or_default();
                let v = moves.formula(text, None, &m.sheets);
                if v != text {
                    edits.push((t.range(), esc_text(&v)));
                }
            }
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    Ok(Some(apply_edits(xml, edits).into_bytes()))
}

/// An anchor element (`src[a.range()]`) with its position elements
/// replaced by `anchor`'s, as the same kind of anchor.
/// `object`: the object element to write instead of the anchor's own (a
/// shape whose text was edited).
fn placed_anchor(
    a: Node,
    anchor: &crate::drawing::Anchor,
    src: &str,
    object: Option<&str>,
) -> String {
    let text = &src[a.range()];
    let tag = text[1..]
        .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .next()
        .unwrap_or_default();
    let prefix = tag.strip_suffix(a.tag_name().name()).unwrap_or_default();
    // The open tag as written (unless the kind of anchor changed), and the
    // children that aren't its position.
    let open_end = a
        .first_child()
        .map_or(text.len(), |c| c.range().start - a.range().start);
    let kind = match anchor {
        crate::drawing::Anchor::TwoCell { .. } => "twoCellAnchor",
        crate::drawing::Anchor::OneCell { .. } => "oneCellAnchor",
        crate::drawing::Anchor::Absolute { .. } => "absoluteAnchor",
    };
    let same = kind == a.tag_name().name();
    let tag = if same {
        tag.to_owned()
    } else {
        format!("{prefix}{kind}")
    };
    let mut out = if same {
        text[..open_end].to_owned()
    } else {
        format!("<{tag}>")
    };
    out.push_str(&anchor.position_xml(prefix));
    let mut object = object;
    for c in a.children() {
        if c.is_element() && matches!(c.tag_name().name(), "from" | "to" | "ext" | "pos") {
            continue;
        }
        if c.is_element()
            && c.tag_name().name() != "clientData"
            && let Some(o) = object.take()
        {
            out.push_str(o);
            continue;
        }
        out.push_str(&src[c.range()]);
    }
    out.push_str(&format!("</{tag}>"));
    out
}

/// The parts of a package by name (for tests).
#[cfg(test)]
pub(crate) fn parts_of(bytes: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    let pkg = Package::read(bytes).expect("zip");
    pkg.entries
        .into_iter()
        .filter(|(n, _)| !n.ends_with('/'))
        .map(|(n, d)| (n, d.as_ref().clone()))
        .collect()
}

/// A two-sheet package with the extras the preservation layer carries:
/// comments (+ VML), a data validation, print setup with printer settings, a
/// drawing with a chart and an image, custom properties, a custom XML item and
/// a calcChain. `extra_sheet1` is appended to sheet 1 before `</worksheet>`.
#[cfg(test)]
pub(crate) fn rich_fixture(extra_sheet1: &str) -> Vec<u8> {
    const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let ws = |body: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_R}\" xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:xr=\"http://schemas.microsoft.com/office/spreadsheetml/2014/revision\" mc:Ignorable=\"xr\" xr:uid=\"{{00000000-0001-0000-0000-000000000000}}\">{body}</worksheet>"
        )
    };
    let rels = |items: &[(&str, &str, &str)]| {
        let mut out = format!("<Relationships xmlns=\"{NS_PKG_REL}\">");
        for (id, kind, target) in items {
            out.push_str(&format!(
                "<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\"/>"
            ));
        }
        out + "</Relationships>"
    };
    let comments = |cell: &str, text: &str| {
        format!(
            "<comments xmlns=\"{NS_MAIN}\"><authors><author>Ann</author></authors><commentList><comment ref=\"{cell}\" authorId=\"0\"><text><r><t>{text}</t></r></text></comment></commentList></comments>"
        )
    };
    let vml = "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\"><v:shape id=\"_x0000_s1025\"/></xml>";
    let parts: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", String::from(
            "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Default Extension=\"vml\" ContentType=\"application/vnd.openxmlformats-officedocument.vmlDrawing\"/>\
<Default Extension=\"bin\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.printerSettings\"/>\
<Default Extension=\"png\" ContentType=\"image/png\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
<Override PartName=\"/xl/comments1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/>\
<Override PartName=\"/xl/comments2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/>\
<Override PartName=\"/xl/drawings/drawing1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawing+xml\"/>\
<Override PartName=\"/xl/charts/chart1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>\
<Override PartName=\"/xl/calcChain.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml\"/>\
<Override PartName=\"/customXml/itemProps1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.customXmlProperties+xml\"/>\
<Override PartName=\"/docProps/custom.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.custom-properties+xml\"/>\
<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
<Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>\
</Types>")),
        ("_rels/.rels", rels(&[
            ("rId1", &format!("{R}/officeDocument"), "xl/workbook.xml"),
            ("rId2", &format!("{R}/custom-properties"), "docProps/custom.xml"),
            ("rId3", "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml"),
            ("rId4", &format!("{R}/extended-properties"), "docProps/app.xml"),
        ])),
        ("docProps/core.xml", "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:creator>t</dc:creator></cp:coreProperties>".into()),
        ("docProps/app.xml", "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>t</Application></Properties>".into()),
        ("docProps/custom.xml", "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/custom-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"><property fmtid=\"{D5CDD505-2E9C-101B-9397-08002B2CF9AE}\" pid=\"2\" name=\"Dept\"><vt:lpwstr>Finance</vt:lpwstr></property></Properties>".into()),
        ("xl/workbook.xml", format!("<workbook xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_R}\"><sheets><sheet name=\"Data\" sheetId=\"1\" r:id=\"rId1\"/><sheet name=\"Other\" sheetId=\"2\" r:id=\"rId2\"/></sheets></workbook>")),
        ("xl/_rels/workbook.xml.rels", rels(&[
            ("rId1", &format!("{R}/worksheet"), "worksheets/sheet1.xml"),
            ("rId2", &format!("{R}/worksheet"), "worksheets/sheet2.xml"),
            ("rId3", &format!("{R}/styles"), "styles.xml"),
            ("rId4", &format!("{R}/calcChain"), "calcChain.xml"),
            ("rId5", &format!("{R}/customXml"), "../customXml/item1.xml"),
        ])),
        ("xl/styles.xml", format!("<styleSheet xmlns=\"{NS_MAIN}\"><fonts count=\"1\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>")),
        ("xl/calcChain.xml", format!("<calcChain xmlns=\"{NS_MAIN}\"><c r=\"B1\" i=\"1\"/></calcChain>")),
        ("customXml/item1.xml", "<root>item</root>".into()),
        ("customXml/_rels/item1.xml.rels", rels(&[("rId1", &format!("{R}/customXmlProps"), "itemProps1.xml")])),
        ("customXml/itemProps1.xml", "<ds:datastoreItem xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\" ds:itemID=\"{X}\"/>".into()),
        ("xl/worksheets/sheet1.xml", ws(&format!("<sheetPr codeName=\"Sheet1\"><tabColor rgb=\"FF00FF00\"/><pageSetUpPr fitToPage=\"1\"/></sheetPr><dimension ref=\"A1:B1\"/><sheetFormatPr defaultRowHeight=\"15\"/><sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c><c r=\"B1\"><f>A1*2</f><v>2</v></c></row></sheetData><dataValidations count=\"1\"><dataValidation type=\"list\" sqref=\"A1\" xr:uid=\"{{1}}\"><formula1>\"a,b\"</formula1></dataValidation></dataValidations><pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/><pageSetup orientation=\"landscape\" r:id=\"rId1\"/><drawing r:id=\"rId2\"/><legacyDrawing r:id=\"rId3\"/>{extra_sheet1}"))),
        ("xl/worksheets/_rels/sheet1.xml.rels", rels(&[
            ("rId1", &format!("{R}/printerSettings"), "../printerSettings/printerSettings1.bin"),
            ("rId2", &format!("{R}/drawing"), "../drawings/drawing1.xml"),
            ("rId3", &format!("{R}/vmlDrawing"), "../drawings/vmlDrawing1.vml"),
            ("rId4", &format!("{R}/comments"), "../comments1.xml"),
        ])),
        ("xl/worksheets/sheet2.xml", ws("<sheetData><row r=\"1\"><c r=\"A1\"><v>5</v></c></row></sheetData><legacyDrawing r:id=\"rId1\"/>")),
        ("xl/worksheets/_rels/sheet2.xml.rels", rels(&[
            ("rId1", &format!("{R}/vmlDrawing"), "/xl/drawings/vmlDrawing2.vml"),
            ("rId2", &format!("{R}/comments"), "../comments2.xml"),
        ])),
        ("xl/comments1.xml", comments("A1", "first")),
        ("xl/comments2.xml", comments("A1", "second")),
        ("xl/drawings/vmlDrawing1.vml", vml.into()),
        ("xl/drawings/vmlDrawing2.vml", vml.into()),
        ("xl/printerSettings/printerSettings1.bin", "\u{1}\u{2}".into()),
        ("xl/drawings/drawing1.xml", "<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\"/>".into()),
        ("xl/drawings/_rels/drawing1.xml.rels", rels(&[
            ("rId1", &format!("{R}/chart"), "../charts/chart1.xml"),
            ("rId2", &format!("{R}/image"), "../media/image1.png"),
        ])),
        ("xl/charts/chart1.xml", "<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"/>".into()),
        ("xl/media/image1.png", "\u{89}PNG".into()),
    ];
    let mut pkg = Package::default();
    for (name, data) in parts {
        pkg.set(name, data.into_bytes());
    }
    pkg.write().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironcalc::export::save_xlsx_to_writer;
    use ironcalc::import::load_from_xlsx_bytes;
    use ironcalc_base::Model;

    fn model(bytes: &[u8]) -> Model<'static> {
        let wb = load_from_xlsx_bytes(bytes, "t", "en", "UTC").unwrap();
        let mut m = Model::from_workbook(wb, "en").unwrap();
        m.evaluate();
        m
    }

    fn save(m: &Model, original: Option<&[u8]>) -> Finished {
        let out = save_xlsx_to_writer(m, Cursor::new(Vec::new()))
            .unwrap()
            .into_inner();
        let tabs = m
            .workbook
            .worksheets
            .iter()
            .map(|ws| (ws.sheet_id, None))
            .collect();
        let ctx = Context {
            tabs: &tabs,
            full_calc: false,
            moves: &Moves::default(),
            cell_text: &|_, _, _| String::new(),
            tables: &|_| None,
            drawings: &HashMap::new(),
            pivots: &PivotSave::default(),
            patches: &Patches::default(),
            chart_sheets: None,
            pictures: &[],
            slicers: &SlicerPlan::default(),
            keep_macros: false,
            macro_enabled: false,
            scripts: None,
            pls_models: None,
            stats_output: None,
            vba: None,
        };
        let done = finish(out, original, &ctx);
        assert_eq!(package_problems(&done.bytes), Vec::<String>::new());
        done
    }

    fn text(parts: &std::collections::BTreeMap<String, Vec<u8>>, name: &str) -> String {
        String::from_utf8(
            parts
                .get(name)
                .unwrap_or_else(|| panic!("{name} missing"))
                .clone(),
        )
        .unwrap()
    }

    /// The part a sheet's relationship of `kind` points to.
    fn sheet_target(
        parts: &std::collections::BTreeMap<String, Vec<u8>>,
        sheet: &str,
        kind: &str,
    ) -> Option<String> {
        let rels = parse_rels(&text(parts, &rels_part(sheet))).ok()?;
        rels.iter()
            .find(|r| r.short_kind() == kind)
            .and_then(|r| resolve(sheet, &r.target))
    }

    #[test]
    fn extras_survive_a_save() {
        let original = rich_fixture("");
        assert_eq!(package_problems(&original), Vec::<String>::new());
        let mut m = model(&original);
        m.set_user_input(0, 1, 1, "42".into()).unwrap();
        let done = save(&m, Some(&original));
        assert_eq!(done.notes, Vec::<String>::new());
        let parts = parts_of(&done.bytes);
        for p in [
            "docProps/custom.xml",
            "xl/comments1.xml",
            "xl/comments2.xml",
            "xl/drawings/vmlDrawing1.vml",
            "xl/drawings/vmlDrawing2.vml",
            "xl/printerSettings/printerSettings1.bin",
            "xl/drawings/drawing1.xml",
            "xl/charts/chart1.xml",
            "xl/media/image1.png",
            "customXml/item1.xml",
            "customXml/itemProps1.xml",
        ] {
            assert!(parts.contains_key(p), "{p} dropped");
        }
        assert!(!parts.contains_key("xl/calcChain.xml"));
        let s1 = text(&parts, "xl/worksheets/sheet1.xml");
        for e in [
            "<sheetPr codeName=\"Sheet1\"><pageSetUpPr fitToPage=\"1\"/></sheetPr>",
            "<sheetFormatPr defaultRowHeight=\"15\"/>",
            "<dataValidations count=\"1\"><dataValidation type=\"list\" sqref=\"A1\"><formula1>\"a,b\"</formula1></dataValidation></dataValidations>",
            "<pageSetup orientation=\"landscape\" r:id=",
            "<drawing r:id=",
            "<legacyDrawing r:id=",
        ] {
            assert!(s1.contains(e), "{e} missing in {s1}");
        }
        // Schema order: sheetPr first, pageSetup after IronCalc's pageMargins.
        assert!(s1.find("<sheetPr").unwrap() < s1.find("<dimension").unwrap());
        assert!(s1.find("<pageMargins").unwrap_or(0) < s1.find("<pageSetup").unwrap());
        assert!(s1.find("<drawing").unwrap() < s1.find("<legacyDrawing").unwrap());
        assert_eq!(
            sheet_target(&parts, "xl/worksheets/sheet1.xml", "comments").as_deref(),
            Some("xl/comments1.xml")
        );
        assert_eq!(
            sheet_target(&parts, "xl/worksheets/sheet2.xml", "comments").as_deref(),
            Some("xl/comments2.xml")
        );
        // IronCalc reads the comments back.
        let again = model(&done.bytes);
        let texts: Vec<_> = again
            .workbook
            .worksheets
            .iter()
            .map(|w| {
                w.comments
                    .iter()
                    .map(|c| c.text.clone())
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            texts,
            vec![vec!["first".to_owned()], vec!["second".to_owned()]]
        );
        // Saving the saved file keeps everything again.
        let twice = save(&again, Some(&done.bytes));
        assert_eq!(
            parts_of(&twice.bytes).keys().collect::<Vec<_>>(),
            parts.keys().collect::<Vec<_>>()
        );
    }

    #[test]
    fn parts_follow_their_sheet() {
        let original = rich_fixture("");
        // Reorder and rename: "Other" first, renamed.
        let mut m = model(&original);
        m.move_sheet(1, 0).unwrap();
        m.rename_sheet("Other", "Renamed").unwrap();
        let parts = parts_of(&save(&m, Some(&original)).bytes);
        let wb = text(&parts, "xl/workbook.xml");
        assert!(wb.find("Renamed").unwrap() < wb.find("Data").unwrap());
        assert_eq!(
            sheet_target(&parts, "xl/worksheets/sheet1.xml", "comments").as_deref(),
            Some("xl/comments2.xml")
        );
        assert_eq!(
            sheet_target(&parts, "xl/worksheets/sheet2.xml", "comments").as_deref(),
            Some("xl/comments1.xml")
        );
        assert!(text(&parts, "xl/worksheets/sheet2.xml").contains("<dataValidations"));
        assert!(!text(&parts, "xl/worksheets/sheet1.xml").contains("<dataValidations"));

        // Delete "Data": its parts go, "Other" keeps its own.
        let mut m = model(&original);
        m.delete_sheet(0).unwrap();
        let done = save(&m, Some(&original));
        let parts = parts_of(&done.bytes);
        for gone in [
            "xl/comments1.xml",
            "xl/drawings/drawing1.xml",
            "xl/charts/chart1.xml",
            "xl/printerSettings/printerSettings1.bin",
        ] {
            assert!(!parts.contains_key(gone), "{gone} kept");
        }
        assert_eq!(
            sheet_target(&parts, "xl/worksheets/sheet1.xml", "comments").as_deref(),
            Some("xl/comments2.xml")
        );
        assert!(
            done.notes
                .iter()
                .any(|n| n.contains("\"Data\" was deleted")),
            "{:?}",
            done.notes
        );

        // A new sheet gets nothing.
        let mut m = model(&original);
        m.new_sheet();
        let parts = parts_of(&save(&m, Some(&original)).bytes);
        assert!(!parts.contains_key("xl/worksheets/_rels/sheet3.xml.rels"));
    }

    #[test]
    fn ambiguous_elements_are_skipped_not_mangled() {
        // A foreign element inside <headerFooter>, and an element whose
        // relationship id doesn't exist.
        let original = rich_fixture(
            "<headerFooter><odd>x</odd><foo:bar xmlns:foo=\"urn:x\"/></headerFooter><picture r:id=\"rId99\"/>",
        );
        let done = save(&model(&original), Some(&original));
        let s1 = text(&parts_of(&done.bytes), "xl/worksheets/sheet1.xml");
        assert!(!s1.contains("headerFooter") && !s1.contains("<picture"));
        assert!(s1.contains("<dataValidations"), "the rest is still kept");
        assert!(
            done.notes
                .iter()
                .any(|n| n.contains("<headerFooter> not kept"))
        );
        assert!(done.notes.iter().any(|n| n.contains("<picture> not kept")));
    }

    #[test]
    fn broken_original_links_are_dropped() {
        // The original's drawing points at a chart that isn't in the package.
        let mut pkg = Package::read(&rich_fixture("")).unwrap();
        let i = pkg.index["xl/charts/chart1.xml"];
        pkg.entries.remove(i);
        pkg.index = pkg
            .entries
            .iter()
            .enumerate()
            .map(|(i, (n, _))| (n.to_lowercase(), i))
            .collect();
        let original = pkg.write().unwrap();
        let done = save(&model(&original), Some(&original));
        let parts = parts_of(&done.bytes);
        assert!(!parts.contains_key("xl/drawings/drawing1.xml"));
        assert!(parts.contains_key("xl/comments1.xml"));
        assert!(done.notes.iter().any(|n| n.contains("<drawing> not kept")));
    }

    fn corpus_file(name: &str) -> Vec<u8> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/corpus/xlsx")
                .join(name),
        )
        .unwrap()
    }

    /// `(name, sheetId)` of the `<sheet>`s of a saved workbook part.
    fn sheet_list(parts: &std::collections::BTreeMap<String, Vec<u8>>) -> Vec<(String, u32)> {
        let wb = text(parts, "xl/workbook.xml");
        let doc = Document::parse(&wb).unwrap();
        doc.descendants()
            .filter(|n| n.has_tag_name((NS_MAIN, "sheet")))
            .map(|n| {
                (
                    n.attribute("name").unwrap().to_owned(),
                    n.attribute("sheetId").unwrap().parse().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn chart_sheets_keep_their_place_and_a_free_id() {
        let original = corpus_file("14_charts_images.xlsx");
        let m = model(&original);
        let parts = parts_of(&save(&m, Some(&original)).bytes);
        assert_eq!(
            sheet_list(&parts),
            [("Data".into(), 1), ("Trend".into(), 2), ("After".into(), 3)]
        );
        // "After" deleted and a sheet added: IronCalc gives it id 2, the
        // chart sheet's.
        let mut m = model(&original);
        m.delete_sheet(1).unwrap();
        m.new_sheet();
        let done = save(&m, Some(&original));
        let parts = parts_of(&done.bytes);
        let list = sheet_list(&parts);
        assert_eq!(list.len(), 3, "{list:?}");
        assert_eq!(list[1].0, "Trend");
        let mut ids: Vec<u32> = list.iter().map(|s| s.1).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 3, "sheet ids are unique: {list:?}");
        assert!(parts.contains_key("xl/chartsheets/sheet1.xml"));
        load_from_xlsx_bytes(&done.bytes, "t", "en", "UTC").unwrap();
    }

    #[test]
    fn skeletons_leave_out_the_cells() {
        let body: String = (1..=60000)
            .map(|r| format!("<row r=\"{r}\"><c r=\"A{r}\"><v>{r}</v></c></row>"))
            .collect();
        let xml = format!(
            "<worksheet xmlns=\"{NS_MAIN}\"><sheetPr/><sheetData>{body}</sheetData><pageMargins left=\"1\"/></worksheet>"
        );
        let empty = format!("<worksheet xmlns=\"{NS_MAIN}\"><sheetData/><drawing/></worksheet>");
        let mut pkg = Package::default();
        pkg.set("big.xml", xml.clone().into_bytes());
        pkg.set("empty.xml", empty.clone().into_bytes());
        let bytes = pkg.write().unwrap();
        let orig = Original::new(&bytes).unwrap();
        for (name, full) in [("big.xml", &xml), ("empty.xml", &empty)] {
            let streamed = orig.skeleton(name).unwrap().unwrap();
            let direct = Skeleton::new(full);
            assert_eq!(streamed.xml, direct.xml, "{name}");
            assert_eq!(streamed.cut, direct.cut, "{name}");
        }
        let sk = Skeleton::new(&xml);
        assert_eq!(
            sk.xml,
            format!(
                "<worksheet xmlns=\"{NS_MAIN}\"><sheetPr/><sheetData></sheetData><pageMargins left=\"1\"/></worksheet>"
            )
        );
        // Offsets after the cells map back into the full XML.
        let at = sk.xml.find("<pageMargins").unwrap();
        assert_eq!(&xml[sk.full_offset(at)..][..12], "<pageMargins");
    }

    #[test]
    fn light_read_back_checks_all_but_the_cells() {
        let original = rich_fixture("");
        let pkg = Package::read(&original).unwrap();
        // Without the cells IronCalc still reads it, and the bytes are whole.
        let bytes = read_back(&pkg, 0).unwrap();
        assert_eq!(bytes.len(), pkg.write().unwrap().len());
        // Broken markup outside the cells is still caught.
        let mut broken = pkg.clone();
        let xml = broken
            .text("xl/workbook.xml")
            .unwrap()
            .unwrap()
            .replace("</sheets>", "");
        broken.set("xl/workbook.xml", xml.into_bytes());
        assert!(read_back(&broken, 0).is_err());
    }

    #[test]
    fn tab_colors_are_written() {
        let xml = format!("<worksheet xmlns=\"{NS_MAIN}\"><dimension ref=\"A1\"/></worksheet>");
        let set = set_tab_color(&xml, Some("rgb=\"FF112233\""))
            .unwrap()
            .unwrap();
        assert!(set.contains("<sheetPr><tabColor rgb=\"FF112233\"/></sheetPr><dimension"));
        assert_eq!(set_tab_color(&set, Some("rgb=\"FF112233\"")).unwrap(), None);
        let cleared = set_tab_color(&set, None).unwrap().unwrap();
        assert!(cleared.contains("<sheetPr/>") || cleared.contains("<sheetPr></sheetPr>"));
        assert_eq!(set_tab_color(&xml, None).unwrap(), None);
    }

    #[test]
    fn paths() {
        assert_eq!(rels_part(""), "_rels/.rels");
        assert_eq!(
            rels_part("xl/worksheets/sheet1.xml"),
            "xl/worksheets/_rels/sheet1.xml.rels"
        );
        assert_eq!(
            resolve("xl/worksheets/sheet1.xml", "../comments1.xml").as_deref(),
            Some("xl/comments1.xml")
        );
        assert_eq!(
            resolve("xl/workbook.xml", "/docProps/x.xml").as_deref(),
            Some("docProps/x.xml")
        );
        assert_eq!(resolve("", "../../x.xml"), None);
        assert_eq!(resolve("xl/workbook.xml", "a%20b.xml"), None);
        assert_eq!(
            relative("xl/worksheets/sheet2.xml", "xl/comments1.xml"),
            "../comments1.xml"
        );
        assert_eq!(
            relative("xl/worksheets/sheet2.xml", "xl/worksheets/x.bin"),
            "x.bin"
        );
        assert_eq!(relative("", "docProps/custom.xml"), "docProps/custom.xml");
        assert_eq!(
            relative("xl/workbook.xml", "customXml/item1.xml"),
            "../customXml/item1.xml"
        );
    }

    #[test]
    fn invalid_error_values_are_replaced() {
        let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="e" s="2"><f>SUM(Jan:Mar!B2)</f><v>#ERROR!</v></c><c r="B1" t="e"><v>#N/IMPL</v></c><c r="C1" t="e"><f>1/0</f><v>#DIV/0!</v></c><c r="D1" t="str"><f>"&lt;#ERROR!&gt;"</f><v>&lt;#ERROR!&gt;</v></c></row></sheetData></worksheet>"#;
        assert!(has_invalid_error(xml));
        let fixed = fix_sheet_errors(xml).unwrap();
        assert_eq!((fixed.formulas, fixed.constants), (1, 1));
        let fixed = fixed.xml;
        assert!(
            fixed.contains(r#"<c r="A1" s="2"><f>SUM(Jan:Mar!B2)</f></c>"#),
            "{fixed}"
        );
        assert!(
            fixed.contains(r#"<c r="B1" t="e"><v>#VALUE!</v></c>"#),
            "{fixed}"
        );
        assert!(fixed.contains(r#"<v>#DIV/0!</v>"#));
        assert!(fixed.contains(r#"<f>"&lt;#ERROR!&gt;"</f>"#));
        assert!(!has_invalid_error(&fixed));
    }

    #[test]
    fn serializer_maps_ids_and_drops_foreign_attributes() {
        let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:xr="http://schemas.microsoft.com/office/spreadsheetml/2014/revision"><pageSetup orientation="landscape" r:id="rId7"/><dataValidations count="1"><dataValidation type="list" sqref="A1" xr:uid="{X}"><formula1>"a,b"</formula1></dataValidation></dataValidations></worksheet>"#;
        let doc = Document::parse(xml).unwrap();
        let mut kids = doc.root_element().children();
        let ids = HashMap::from([("rId7".to_owned(), "rId2".to_owned())]);
        let mut out = String::new();
        write_node(kids.next().unwrap(), &mut out, &ids).unwrap();
        assert_eq!(out, r#"<pageSetup orientation="landscape" r:id="rId2"/>"#);
        out.clear();
        write_node(kids.next().unwrap(), &mut out, &ids).unwrap();
        assert_eq!(
            out,
            r#"<dataValidations count="1"><dataValidation type="list" sqref="A1"><formula1>"a,b"</formula1></dataValidation></dataValidations>"#
        );
    }

    #[test]
    fn sheet_views_keep_their_zoom_and_page_break_preview() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("zoom.xlsx");
        let mut wb = crate::Workbook::new_empty().unwrap();
        wb.set_input(0, 0, 0, "x").unwrap();
        wb.save_as(&path).unwrap();
        // As Excel saves a sheet left in Page Break Preview at 70 %.
        let mut pkg = Package::read(&std::fs::read(&path).unwrap()).unwrap();
        let part = "xl/worksheets/sheet1.xml";
        let xml = pkg.text(part).unwrap().unwrap().replacen(
            "<sheetView ",
            "<sheetView zoomScale=\"85\" zoomScaleNormal=\"85\" zoomScaleSheetLayoutView=\"70\" view=\"pageBreakPreview\" ",
            1,
        );
        pkg.set(part, xml.into_bytes());
        std::fs::write(&path, pkg.write().unwrap()).unwrap();
        let mut wb = crate::Workbook::open(&path).unwrap();
        assert!(wb.break_preview(0));
        wb.set_input(0, 1, 1, "y").unwrap();
        wb.save_as(&path).unwrap();
        let saved =
            || String::from_utf8(read_part(&std::fs::read(&path).unwrap(), part).unwrap()).unwrap();
        // For the Office validator: KANTOR_VIEWS_OUT=/path/out.xlsx.
        if let Ok(out) = std::env::var("KANTOR_VIEWS_OUT") {
            std::fs::copy(&path, out).unwrap();
        }
        let xml = saved();
        for a in [
            "zoomScale=\"85\"",
            "zoomScaleNormal=\"85\"",
            "zoomScaleSheetLayoutView=\"70\"",
            "view=\"pageBreakPreview\"",
        ] {
            assert!(xml.contains(a), "{a}: {xml}");
        }
        assert_eq!(xml.matches("view=\"").count(), 1, "{xml}");
        // Back to Normal: the zoom stays, the view goes.
        wb.set_break_preview(0, false);
        wb.save_as(&path).unwrap();
        let xml = saved();
        assert!(
            !xml.contains("pageBreakPreview") && xml.contains("zoomScale=\"85\""),
            "{xml}"
        );
    }

    #[test]
    fn patches_keep_unmodelled_attributes_and_order() {
        let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheetPr codeName="S"/><dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><pageMargins left="1" right="1" top="1" bottom="1" header="0.5" footer="0.5"/><pageSetup paperSize="1" copies="2" r:id="rId4"/><drawing r:id="rId1"/></worksheet>"#;
        let patch = SheetPatch {
            elements: vec![
                ("printOptions", Some("<printOptions gridLines=\"1\"/>".into())),
                ("pageMargins", Some("<pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/>".into())),
                ("headerFooter", Some("<headerFooter><oddFooter>&amp;P</oddFooter></headerFooter>".into())),
            ],
            fit_to_page: Some(true),
            page_setup: Some(vec![("paperSize", "9".into()), ("orientation", "landscape".into())]),
            remove_exts: Vec::new(),
            add_exts: Vec::new(),
            frozen_view: None,
            break_preview: None,
            view_attrs: Vec::new(),
        };
        let out = patch_sheet(xml, &patch).unwrap();
        assert_eq!(
            out,
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheetPr codeName="S"><pageSetUpPr fitToPage="1"/></sheetPr><dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><printOptions gridLines="1"/><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup paperSize="9" orientation="landscape" copies="2" r:id="rId4"/><headerFooter><oddFooter>&amp;P</oddFooter></headerFooter><drawing r:id="rId1"/></worksheet>"#
        );
        // Turning fit off leaves the other pageSetUpPr attributes.
        let off = SheetPatch {
            fit_to_page: Some(false),
            ..SheetPatch::default()
        };
        let out = patch_sheet(&out, &off).unwrap();
        assert!(
            out.contains("<sheetPr codeName=\"S\"><pageSetUpPr/></sheetPr>"),
            "{out}"
        );
    }

    #[test]
    fn problems_are_found() {
        let mut pkg = Package::default();
        pkg.set(
            CONTENT_TYPES,
            br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/gone.xml" ContentType="application/xml"/></Types>"#.to_vec(),
        );
        pkg.set(
            "_rels/.rels",
            br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="t" Target="a.xml"/><Relationship Id="rId1" Type="t" Target="missing.xml"/></Relationships>"#.to_vec(),
        );
        pkg.set("a.xml", b"<a/>".to_vec());
        pkg.set("b.bin", b"x".to_vec());
        let problems = package_problems(&pkg.write().unwrap());
        assert_eq!(
            problems,
            vec![
                "b.bin: no content type".to_owned(),
                "content type override for missing part /gone.xml".to_owned(),
                "_rels/.rels: duplicate id rId1".to_owned(),
                "_rels/.rels: target missing.xml of rId1 is missing".to_owned(),
            ]
        );
    }

    /// A package from parts (for the theme tests).
    fn zip_parts(parts: &std::collections::BTreeMap<String, Vec<u8>>) -> Vec<u8> {
        let mut pkg = Package::default();
        for (n, d) in parts {
            pkg.set(n, d.clone());
        }
        pkg.write().unwrap()
    }

    /// With nothing else to carry (the merge adds nothing), the save is
    /// IronCalc's package, still with the original's theme and its picture.
    #[test]
    fn theme_kept_when_nothing_else_is_carried() {
        let mut parts = parts_of(&corpus_file("29_custom_theme.xlsx"));
        parts.retain(|n, _| !n.contains("drawing") && !n.contains("chart"));
        parts.remove("xl/media/image2.png");
        parts.remove("xl/worksheets/_rels/sheet1.xml.rels");
        let sheet =
            text(&parts, "xl/worksheets/sheet1.xml").replace("<drawing r:id=\"rId1\"/>", "");
        parts.insert("xl/worksheets/sheet1.xml".into(), sheet.into_bytes());
        let ct = ["drawings/drawing1.xml", "charts/chart1.xml"].iter().fold(
            text(&parts, CONTENT_TYPES),
            |ct, part| {
                let at = ct
                    .find(&format!("<Override PartName=\"/xl/{part}\""))
                    .unwrap();
                let end = at + ct[at..].find("/>").unwrap() + 2;
                format!("{}{}", &ct[..at], &ct[end..])
            },
        );
        parts.insert(CONTENT_TYPES.into(), ct.into_bytes());
        let original = zip_parts(&parts);
        assert_eq!(package_problems(&original), Vec::<String>::new());

        let done = save(&model(&original), Some(&original));
        assert!(done.notes.is_empty(), "{:?}", done.notes);
        let saved = parts_of(&done.bytes);
        assert!(saved["xl/theme/theme1.xml"] == parts["xl/theme/theme1.xml"]);
        assert_eq!(
            text(&saved, "xl/theme/_rels/theme1.xml.rels"),
            text(&parts, "xl/theme/_rels/theme1.xml.rels")
        );
        assert_eq!(saved["xl/media/image1.png"], parts["xl/media/image1.png"]);
        // A new workbook (no original) keeps IronCalc's.
        let fresh = parts_of(&save(&model(&original), None).bytes);
        assert!(text(&fresh, "xl/theme/theme1.xml").contains("Aptos"));
        assert!(!fresh.contains_key("xl/theme/_rels/theme1.xml.rels"));
    }

    /// The theme's picture takes a free name when the saved package already
    /// has a different part by its name.
    #[test]
    fn theme_picture_renamed_on_a_clash() {
        let original = corpus_file("29_custom_theme.xlsx");
        let ironcalc = save_xlsx_to_writer(&model(&original), Cursor::new(Vec::new()))
            .unwrap()
            .into_inner();
        let mut pkg = Package::read(&ironcalc).unwrap();
        pkg.set("xl/media/image1.png", b"other".to_vec());
        let ct = pkg.text(CONTENT_TYPES).unwrap().unwrap().replace(
            "</Types>",
            "<Override PartName=\"/xl/media/image1.png\" ContentType=\"image/png\"/></Types>",
        );
        pkg.set(CONTENT_TYPES, ct.into_bytes());
        keep_theme(&mut pkg, &original).unwrap();
        assert_eq!(pkg.get("xl/media/image1.png"), Some(&b"other"[..]));
        let rels = pkg.text("xl/theme/_rels/theme1.xml.rels").unwrap().unwrap();
        assert!(rels.contains("Target=\"../media/image2.png\""), "{rels}");
        let orig = parts_of(&original);
        assert_eq!(
            pkg.get("xl/media/image2.png"),
            Some(orig["xl/media/image1.png"].as_slice())
        );
        assert!(pkg.get("xl/theme/theme1.xml") == Some(orig["xl/theme/theme1.xml"].as_slice()));
        assert_eq!(problems_of(&pkg), Vec::<String>::new());
        // Twice in a row (an already kept theme): the same result.
        let again = pkg.clone();
        keep_theme(&mut pkg, &original).unwrap();
        assert!(pkg.get("xl/media/image2.png") == again.get("xl/media/image2.png"));
        assert_eq!(problems_of(&pkg), Vec::<String>::new());
    }

    #[test]
    fn form_control_macros_are_found() {
        let sheet = r#"<worksheet><mc:AlternateContent><mc:Choice Requires="x14"><controls><mc:AlternateContent><mc:Choice Requires="x14"><control shapeId="1025" r:id="rId3" name="Button 1"><controlPr defaultSize="0" print="0" autoFill="0" autoPict="0" macro="[0]!Macro1"><anchor/></controlPr></control></mc:Choice></mc:AlternateContent></controls></mc:Choice></mc:AlternateContent></worksheet>"#;
        let at = super::find_tag(sheet, "control").unwrap();
        let tag = &sheet[at..at + sheet[at..].find('>').unwrap()];
        assert_eq!(super::tag_attr(tag, "shapeId").as_deref(), Some("1025"));
        let pr = super::find_tag(&sheet[at..], "controlPr").unwrap() + at;
        let tag = &sheet[pr..pr + sheet[pr..].find('>').unwrap()];
        assert_eq!(super::tag_attr(tag, "macro").as_deref(), Some("[0]!Macro1"));
        // `controls` isn't `control`; `spid` isn't `id`.
        assert!(super::find_tag("<controls>", "control").is_none());
        assert_eq!(
            super::tag_attr(r#"<v:shape o:spid="_x0000_s1025""#, "id"),
            None
        );
        assert_eq!(super::unescape_xml("a&amp;b &quot;c&quot;"), "a&b \"c\"");
    }
}
