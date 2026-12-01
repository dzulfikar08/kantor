//! Statistics in Sheets: SPSS's job for thesis students (see
//! docs/decisions/0009-statistics.md).
//!
//! **Analyze** (toolbar, palette) opens an SPSS-like dialog for the
//! analysis on the selected data (or the region around the active cell,
//! the header row naming the variables), runs it with `kantor_stats` and
//! adds its tables to the **Output** tab, a tab in the sheet tab bar (like
//! a PLS-SEM model tab) that lists the runs in order. The output is saved
//! in the workbook (a custom XML part, see `sheets_engine::stats_output`),
//! each run with a copy of the data it ran on, so reopening the file shows
//! the same tables. **Import Questionnaire…** turns a Google Forms or
//! Microsoft Forms export into coded data with a codebook (see
//! docs/decisions/0013-questionnaire-import.md); **Recode Likert
//! Answers…** and **Compute Total Score…** prepare questionnaire data in
//! the workbook.
//!
//! - [`log`]: the output as kept in the workbook, results computed again
//!   from it (no GPUI);
//! - [`render`]: results as SPSS-style tables with flags and
//!   interpretation lines in English or Indonesian (no GPUI);
//! - [`report`]: Insert as sheet, the results workbook and the APA-style
//!   report (no GPUI);
//! - [`dialog`], [`prep`]: the analysis dialogs and the data steps;
//! - [`survey`], `survey_ui`: Import Questionnaire;
//! - [`data`]: the data range read from the workbook;
//! - `view`: the Output tab.
//!
//! The app writes the reports' files (.docx through the docs builder,
//! .xlsx through the sheets builder) and registers them as
//! [`StatsHooks`].

pub mod data;
pub mod dialog;
pub mod fmt;
pub mod log;
pub mod prep;
pub mod render;
pub mod report;
pub mod survey;
mod survey_ui;
mod view;

use std::path::{Path, PathBuf};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{t, t_dyn, tf};
use sheets_engine::{CellRange, StyleChange};

use self::dialog::{AnalysisDialog, DialogState};
use self::fmt::Fmt;
use self::log::{Group, Kind, OutputLog};
use self::prep::{RecodeDialog, RecodeTarget, ScoreDialog};
use self::render::Rendered;
use crate::SheetsView;
use crate::pls::data::col_name;

/// What the app adds: writing docs JSON as a `.docx` and sheets JSON as a
/// `.xlsx` (the report and the results workbook).
pub struct StatsHooks {
    pub write_docx: fn(&serde_json::Value, &Path) -> anyhow::Result<()>,
    pub write_xlsx: fn(&serde_json::Value, &Path) -> anyhow::Result<()>,
}

impl Global for StatsHooks {}

/// The workbook's statistics: the output, the Output tab and the dialogs.
pub(crate) struct StatsState {
    /// `None` until read from the workbook.
    log: Option<OutputLog>,
    /// Each run as the Output tab shows it (the interface's language).
    rendered: Vec<Rendered>,
    /// The Output tab is shown instead of the grid.
    pub(crate) shown: bool,
    scroll: ScrollHandle,
    /// The Output tab's focus (so the workbook's shortcuts reach it).
    focus: Option<FocusHandle>,
    selected: Option<usize>,
    pub(crate) dialog: Option<AnalysisDialog>,
    pub(crate) recode: Option<RecodeDialog>,
    pub(crate) score: Option<ScoreDialog>,
    pub(crate) survey: Option<survey_ui::SurveyDialog>,
    /// The Output tab's last message (and whether it is an error).
    status: Option<(SharedString, bool)>,
}

impl Default for StatsState {
    fn default() -> Self {
        Self {
            log: None,
            rendered: Vec::new(),
            shown: false,
            scroll: ScrollHandle::new(),
            focus: None,
            selected: None,
            dialog: None,
            recode: None,
            score: None,
            survey: None,
            status: None,
        }
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `A1:K101`.
fn range_name(r: CellRange) -> String {
    format!(
        "{}{}:{}{}",
        col_name(r.left),
        r.top + 1,
        col_name(r.right),
        r.bottom + 1
    )
}

/// The Analyze menu: the data steps, the analyses in SPSS's groups, the
/// classical assumption tests and the Output tab.
pub(crate) fn analyze_menu(
    menu: PopupMenu,
    view: &WeakEntity<SheetsView>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    type Run = fn(&mut SheetsView, &mut Window, &mut Context<SheetsView>);
    let item = |label: String, run: Run| {
        let v = view.clone();
        PopupMenuItem::new(label).on_click(move |_, w, cx| {
            let _ = v.update(cx, |this, cx| run(this, w, cx));
        })
    };
    let mut menu = menu
        .item(item(t("Import Questionnaire…").to_owned(), |v, w, cx| {
            v.stats_survey_doc(w, cx)
        }))
        .item(item(
            t("Import Questionnaire from File…").to_owned(),
            |v, w, cx| v.stats_survey_file_doc(w, cx),
        ))
        .separator()
        .item(item(
            t("Recode Likert Answers…").to_owned(),
            |v, w, cx| v.stats_recode_doc(w, cx),
        ))
        .item(item(t("Compute Total Score…").to_owned(), |v, w, cx| {
            v.stats_score_doc(w, cx)
        }))
        .separator();
    for g in Group::ALL {
        let kinds: Vec<Kind> = Kind::ALL.into_iter().filter(|k| k.group() == g).collect();
        let v = view.clone();
        menu = menu.submenu(
            t_dyn(g.label()).to_owned(),
            window,
            cx,
            move |mut m, _, _| {
                for &k in &kinds {
                    let v = v.clone();
                    m = m.item(
                        PopupMenuItem::new(format!("{}…", t_dyn(k.label()))).on_click(
                            move |_, w, cx| {
                                let _ = v.update(cx, |this, cx| this.stats_dialog_doc(k, w, cx));
                            },
                        ),
                    );
                }
                m
            },
        );
    }
    let v = view.clone();
    menu.separator()
        .item(
            PopupMenuItem::new(t("Classical Assumption Tests (Uji Asumsi Klasik)…")).on_click(
                move |_, w, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.stats_dialog_doc(Kind::ClassicalAssumptions, w, cx)
                    });
                },
            ),
        )
        .item(item(t("Show Output").to_owned(), |v, w, cx| {
            v.stats_output_doc(w, cx)
        }))
}

/// Put `html` (with `text` as the plain alternative) on the system
/// clipboard, so a table pastes into Word as a table. The clipboard handle
/// stays open for the app's life: on X11 the copied data is served from it.
fn copy_html(html: &str, text: &str) -> bool {
    thread_local! {
        static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> =
            const { std::cell::RefCell::new(None) };
    }
    let doc = format!("<html><head><meta charset=\"utf-8\"></head><body>{html}</body></html>");
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        c.as_mut()
            .is_some_and(|cb| cb.set_html(doc.as_str(), Some(text)).is_ok())
    })
}

/// The Analyze button (the toolbar's and the Output tab's).
pub(crate) fn analyze_button(
    id: &'static str,
    view: &WeakEntity<SheetsView>,
    _cx: &App,
) -> impl IntoElement + use<> {
    let view = view.clone();
    Button::new(id)
        .ghost()
        .xsmall()
        .icon(Lucide::ChartNoAxesCombined)
        .label(t("Analyze"))
        .dropdown_caret(true)
        .tooltip(t(
            "Statistics as SPSS: descriptives, validity, reliability, assumption tests, regression, t-tests, ANOVA, chi-square",
        ))
        .dropdown_menu(move |menu, window, cx| analyze_menu(menu, &view, window, cx))
}

impl SheetsView {
    /// Read the workbook's output (once it has opened).
    pub(crate) fn stats_ensure(&mut self, cx: &mut Context<Self>) {
        if self.stats.log.is_some() || self.busy.is_some() {
            return;
        }
        let read = self.table.read(cx).delegate().book.stats_output();
        let log = match read {
            Ok(Some(text)) => OutputLog::from_json(&text).unwrap_or_else(|e| {
                ::log::warn!("the statistics output can't be read: {e}");
                OutputLog::default()
            }),
            Ok(None) => OutputLog::default(),
            Err(e) => {
                ::log::warn!("the statistics output can't be read: {e}");
                OutputLog::default()
            }
        };
        self.stats.log = Some(log);
        self.stats_render_all();
    }

    fn stats_render_all(&mut self) {
        let f = Fmt::ui();
        self.stats.rendered = self
            .stats_rendered_in(&f)
            .into_iter()
            .map(|(_, r)| r)
            .collect();
    }

    /// Every run rendered in `f`'s language.
    fn stats_rendered_in(&self, f: &Fmt) -> Vec<(Kind, Rendered)> {
        let Some(log) = &self.stats.log else {
            return Vec::new();
        };
        (0..log.runs.len())
            .map(|i| {
                (
                    log.runs[i].kind,
                    render::render(&log.runs[i], &log.compute(i), f),
                )
            })
            .collect()
    }

    /// Write the output into the workbook (saved with it).
    fn stats_store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(log) = &self.stats.log else {
            return;
        };
        let json = (!log.is_empty()).then(|| log.to_json());
        self.table.update(cx, |table, _| {
            table.delegate_mut().book.set_stats_output(json)
        });
        self.update_title(window, cx);
        cx.notify();
    }

    fn stats_say(&mut self, text: impl Into<SharedString>, error: bool, cx: &mut Context<Self>) {
        let text = text.into();
        self.status = text.clone();
        self.stats.status = Some((text, error));
        cx.notify();
    }

    /// The data to analyse: the selection (or the region around the active
    /// cell) on a worksheet, else the data analysed last.
    fn stats_source(&self, cx: &App) -> Option<data::Loaded> {
        let book = &self.table.read(cx).delegate().book;
        if !self.stats.shown && !self.on_chart_sheet(cx) && self.pls.shown.is_none() {
            let sheet = self.grid_sheet(cx);
            let mut range = self.range(cx);
            if range.top == range.bottom && range.left == range.right {
                range = book.current_region(sheet, range.top, range.left);
            }
            if let Ok(l) = data::read(book, sheet, range)
                && l.table.rows() >= 2
            {
                return Some(l);
            }
        }
        let (s, r) = self.stats.log.as_ref()?.source.clone()?;
        let (sheet, range) = crate::pls::data::locate(book, &s, &r)?;
        data::read(book, sheet, range)
            .ok()
            .filter(|l| l.table.rows() >= 1)
    }

    /// Commit an edit and refuse while the workbook is busy; `false` when
    /// the command can't run.
    fn stats_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.blocked(cx) {
            return false;
        }
        if self.editing.is_some() {
            self.commit_edit(None, window, cx);
        }
        self.stats_ensure(cx);
        self.stats.dialog = None;
        self.stats.recode = None;
        self.stats.score = None;
        self.stats.survey = None;
        true
    }

    fn stats_no_data(&mut self, cx: &mut Context<Self>) {
        self.stats_say(
            t("Select the survey data with its header row (one column per variable), then choose the command again"),
            true,
            cx,
        );
    }

    /// Analyze ▸ an analysis: its dialog on the data.
    pub fn stats_dialog_doc(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        if !self.stats_ready(window, cx) {
            return;
        }
        let Some(data) = self.stats_source(cx) else {
            self.stats_no_data(cx);
            return;
        };
        // A dialog never used takes its sibling's choices (Validity's
        // items for Reliability, the regression's for the assumption tests).
        let sibling = match kind {
            Kind::Validity => Some(Kind::Reliability),
            Kind::Reliability => Some(Kind::Validity),
            Kind::Regression => Some(Kind::ClassicalAssumptions),
            Kind::ClassicalAssumptions => Some(Kind::Regression),
            Kind::IndependentT => Some(Kind::MannWhitney),
            Kind::MannWhitney => Some(Kind::IndependentT),
            Kind::Anova => Some(Kind::KruskalWallis),
            Kind::KruskalWallis => Some(Kind::Anova),
            Kind::PairedT => Some(Kind::Wilcoxon),
            Kind::Wilcoxon => Some(Kind::PairedT),
            Kind::Mediation => Some(Kind::Moderation),
            Kind::Moderation => Some(Kind::Mediation),
            _ => None,
        };
        let memory = self.stats.log.as_ref().and_then(|l| {
            l.memory
                .get(&kind)
                .or_else(|| sibling.and_then(|k| l.memory.get(&k)))
                .cloned()
        });
        let mut state = DialogState::new(kind, data::columns(&data.table), memory.as_ref());
        state.constructs = self.stats_constructs(&data.table);
        if memory.is_none() {
            state.use_construct(0);
        }
        let mut d = AnalysisDialog::new(state, data, window, cx);
        d.fill_groups(window, cx);
        self.stats.dialog = Some(d);
        cx.notify();
    }

    pub(crate) fn close_stats_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stats.dialog.take().is_some() {
            if !self.stats.shown {
                self.focus_grid(window, cx);
            }
            cx.notify();
        }
    }

    /// OK: run the analysis, add it to the output and show it.
    pub(crate) fn stats_dialog_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.stats.dialog.as_mut() else {
            return;
        };
        d.read_inputs(cx);
        let (analysis, alpha, missing) = match d.state.checked() {
            Ok(x) => x,
            Err(e) => {
                d.error = Some(e);
                cx.notify();
                return;
            }
        };
        let kind = d.state.kind;
        let show = d.state.show;
        let memory = d.state.memory();
        let source = d.data.source();
        let at = (d.data.sheet.clone(), d.data.range.clone());
        let Some(d) = self.stats.dialog.take() else {
            return;
        };
        let log = self.stats.log.get_or_insert_with(OutputLog::default);
        log.memory.insert(kind, memory);
        log.source = Some(at);
        let i = log.add(
            kind,
            analysis,
            alpha,
            missing,
            show,
            &source,
            &d.data.table,
            now(),
        );
        let r = render::render(&log.runs[i], &log.compute(i), &Fmt::ui());
        let failed = r.error.clone();
        self.stats.rendered.truncate(i);
        self.stats.rendered.push(r);
        self.stats.selected = Some(i);
        self.stats_store(window, cx);
        self.stats_output_doc(window, cx);
        self.stats.scroll.scroll_to_top_of_item(i);
        match failed {
            Some(e) => self.stats_say(e, true, cx),
            None => self.stats_say(
                tf("{} added to the output", &[&t_dyn(kind.label())]),
                false,
                cx,
            ),
        }
    }

    /// Show the Output tab in place of the grid.
    pub fn stats_output_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            self.commit_edit(None, window, cx);
        }
        self.stats_ensure(cx);
        self.chart_tab = None;
        self.pls.shown = None;
        self.stats.shown = true;
        let focus = self
            .stats
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Delete run `i` from the output.
    pub(crate) fn stats_delete_run(
        &mut self,
        i: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(log) = self.stats.log.as_mut() else {
            return;
        };
        if i >= log.runs.len() {
            return;
        }
        log.remove(i);
        if i < self.stats.rendered.len() {
            self.stats.rendered.remove(i);
        }
        self.stats.selected = None;
        self.stats_store(window, cx);
        self.stats_say(t("Output deleted"), false, cx);
    }

    /// Clear Output: every run (the dialogs' choices stay).
    pub(crate) fn stats_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(log) = self.stats.log.as_mut() else {
            return;
        };
        log.clear();
        self.stats.rendered.clear();
        self.stats.selected = None;
        self.stats_store(window, cx);
        self.stats_say(t("Output cleared"), false, cx);
    }

    /// Copy table: tab-separated text, as copied cells.
    pub(crate) fn stats_copy_table(&mut self, run: usize, k: usize, cx: &mut Context<Self>) {
        let Some(table) = self.stats.rendered.get(run).and_then(|r| r.tables.get(k)) else {
            return;
        };
        let title = report::clean_title(&table.title);
        let text = table.tsv();
        if !copy_html(&table.html(), &text) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        self.stats_say(tf("Copied “{}”", &[&title]), false, cx);
    }

    /// The runs as titles, tables and interpretation lines (for sheets).
    fn stats_sheet_runs(&self, run: Option<usize>, table: Option<usize>) -> Vec<report::SheetRun> {
        self.stats
            .rendered
            .iter()
            .enumerate()
            .filter(|(i, _)| run.is_none_or(|r| r == *i))
            .map(|(_, r)| {
                let tables = match table {
                    Some(k) => r.tables.get(k).cloned().into_iter().collect(),
                    None => r.tables.clone(),
                };
                let lines = if table.is_some() {
                    Vec::new()
                } else {
                    r.findings.iter().map(|f| f.text.clone()).collect()
                };
                (r.title.clone(), tables, lines)
            })
            .collect()
    }

    /// Insert as new sheet: a run's table, a run, or the whole output on a
    /// new worksheet at the end, as one undo step.
    pub(crate) fn stats_insert(
        &mut self,
        run: Option<usize>,
        table: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let runs = self.stats_sheet_runs(run, table);
        if runs.is_empty() {
            return;
        }
        let cells = report::sheet_cells(&runs);
        let base = t("Statistics Output");
        let name = {
            let book = &self.table.read(cx).delegate().book;
            (1..)
                .map(|n| {
                    if n == 1 {
                        base.to_owned()
                    } else {
                        format!("{base} {n}")
                    }
                })
                .find(|n| book.sheet_name_taken(n, None).is_ok())
                .unwrap_or_else(|| base.to_owned())
        };
        self.stats.shown = false;
        let res = self.tab_edit(t("Inserted the output").into(), window, cx, |b| {
            b.batch(|b| {
                let at = b.tabs().len();
                let s = b.insert_sheet(at)?;
                b.rename_sheet(s, &name)?;
                b.set_inputs(s, &cells.cells)?;
                let one = |r: u32, c: u32| CellRange {
                    top: r,
                    left: c,
                    bottom: r,
                    right: c,
                };
                for &(r, c0, c1) in &cells.bold {
                    let range = CellRange {
                        top: r,
                        left: c0,
                        bottom: r,
                        right: c1.max(c0),
                    };
                    b.set_range_style(s, range, StyleChange::Bold(true))?;
                }
                for &(r, c0, c1) in &cells.heads {
                    let range = CellRange {
                        top: r,
                        left: c0,
                        bottom: r,
                        right: c1.max(c0),
                    };
                    b.set_range_style(s, range, StyleChange::Wrap(true))?;
                }
                for &(r, c, d) in &cells.numbers {
                    let fmt = if d == 0 {
                        "0".to_owned()
                    } else {
                        format!("0.{}", "0".repeat(d))
                    };
                    b.set_range_style_value(s, one(r, c), "num_fmt", &fmt)?;
                }
                for &(r, c) in &cells.flagged {
                    b.set_range_style(s, one(r, c), StyleChange::Fill(Some(0xFC_E4E4)))?;
                }
                b.set_column_width(s, 0, 0, 190.0)?;
                if cells.cols > 1 {
                    b.set_column_width(s, 1, cells.cols - 1, 92.0)?;
                }
                Ok(())
            })
        });
        if res.is_ok() {
            self.select_cell(0, 0, cx);
            self.load_selected_into_formula(window, cx);
            self.focus_grid(window, cx);
        }
    }

    /// Export: the report (`Some(true)`: Indonesian, `Some(false)`:
    /// English, as .docx) or every table as a workbook (`None`, .xlsx).
    pub(crate) fn stats_export(
        &mut self,
        report_in: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(hooks) = cx.try_global::<StatsHooks>() else {
            self.stats_say(t("Reports can't be written here"), true, cx);
            return;
        };
        let (write, ext) = match report_in {
            Some(_) => (hooks.write_docx, "docx"),
            None => (hooks.write_xlsx, "xlsx"),
        };
        let json = match report_in {
            Some(id) => {
                let f = Fmt::report(id);
                report::report_doc(&self.stats_rendered_in(&f), &f, None)
            }
            None => report::results_book(&self.stats_sheet_runs(None, None)),
        };
        let (dir, stem) = {
            let book = &self.table.read(cx).delegate().book;
            match book.path() {
                Some(p) => (
                    p.parent().map(Path::to_path_buf).unwrap_or_default(),
                    p.file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                ),
                None => (
                    kantor_core::dirs::user_home_dir().unwrap_or_else(|| PathBuf::from(".")),
                    String::new(),
                ),
            }
        };
        let tail = match report_in {
            Some(true) => "laporan statistik.docx",
            Some(false) => "statistics report.docx",
            None => "output.xlsx",
        };
        let name = if stem.is_empty() {
            tail.to_owned()
        } else {
            format!("{stem} - {tail}")
        };
        let path = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = path.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension(ext);
            }
            let _ = this.update(cx, |this, cx| this.stats_say(t("Writing…"), false, cx));
            let target = path.clone();
            let done = cx
                .background_executor()
                .spawn(async move { write(&json, &target) })
                .await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.stats_say(tf("Saved {}", &[&path.display()]), false, cx),
                Err(e) => this.stats_say(
                    tf("Can't write {}: {}", &[&path.display(), &format!("{e:#}")]),
                    true,
                    cx,
                ),
            });
        })
        .detach();
    }

    /// Explain results: the analyses (specs, results, interpretation) and
    /// their data to a folder, handed to Paparan AI with a prompt.
    pub(crate) fn stats_explain(&mut self, cx: &mut Context<Self>) {
        let Some(log) = self.stats.log.as_ref() else {
            return;
        };
        if log.runs.is_empty() {
            return;
        }
        let analyses: Vec<serde_json::Value> = (0..log.runs.len())
            .map(|i| {
                let run = &log.runs[i];
                let rendered = self.stats.rendered.get(i);
                let mut v = serde_json::json!({
                    "title": rendered.map(|r| r.title.clone()).unwrap_or_default(),
                    "spec": run.analysis,
                    "alpha": run.alpha(),
                    "data": run.source,
                    "interpretation": rendered
                        .map(|r| r.findings.iter().map(|f| f.text.clone()).collect::<Vec<_>>())
                        .unwrap_or_default(),
                });
                match log.compute(i) {
                    Ok(r) => v["results"] = serde_json::to_value(&r).unwrap_or_default(),
                    Err(e) => v["error"] = serde_json::json!(e.message),
                }
                v
            })
            .collect();
        let output = serde_json::json!({"analyses": analyses});
        let csv = data_csv(&log.columns);
        let dir = std::env::temp_dir().join(format!(
            "kantor-stats-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis())
        ));
        let write = || -> std::io::Result<Vec<PathBuf>> {
            std::fs::create_dir_all(&dir)?;
            let out = dir.join("output.json");
            std::fs::write(
                &out,
                serde_json::to_string_pretty(&output).unwrap_or_default(),
            )?;
            let data = dir.join("data.csv");
            std::fs::write(&data, &csv)?;
            Ok(vec![out, data])
        };
        match write() {
            Ok(files) => {
                let prompt = t(
                    "Write the interpretation of these SPSS-style results for the results chapter of a thesis, in the order a thesis reports them: validity and reliability, the respondents and descriptive statistics, the classical assumption tests, the regression (t test, F test, R Square) and the hypotheses accepted or rejected. output.json holds each analysis' spec, results and interpretation lines, data.csv the data they ran on; the stats_run tool can run them again.",
                );
                cx.emit(crate::SheetsEvent::Explain {
                    prompt: prompt.to_owned(),
                    files,
                });
                self.stats_say(
                    t("Sent to Paparan AI: press Enter in the chat to start"),
                    false,
                    cx,
                );
            }
            Err(e) => self.stats_say(
                tf("Can't write the files for Paparan AI: {}", &[&e]),
                true,
                cx,
            ),
        }
    }

    // ------------------------------------------------------- data steps

    /// Analyze ▸ Recode Likert Answers…
    pub fn stats_recode_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.stats_ready(window, cx) {
            return;
        }
        let Some(data) = self.stats_source(cx) else {
            self.stats_no_data(cx);
            return;
        };
        self.stats.recode = Some(RecodeDialog::new(data, window, cx));
        cx.notify();
    }

    /// Analyze ▸ Compute Total Score…
    pub fn stats_score_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.stats_ready(window, cx) {
            return;
        }
        let Some(data) = self.stats_source(cx) else {
            self.stats_no_data(cx);
            return;
        };
        let groups = self.stats_constructs(&data.table);
        self.stats.score = Some(ScoreDialog::new(data, groups, window, cx));
        cx.notify();
    }

    /// The constructs of the data: from the last Import Questionnaire when
    /// its items are there, else from the item names (`X1_1`, `X1.2` → X1).
    fn stats_constructs(&self, table: &kantor_stats::Table) -> Vec<(String, Vec<String>)> {
        let names: Vec<String> = table.columns.iter().map(|c| c.name.clone()).collect();
        let imported = self
            .stats
            .log
            .as_ref()
            .and_then(|l| l.survey.as_ref())
            .map(|s| s.groups_in(&names))
            .unwrap_or_default();
        let mut groups: Vec<(String, Vec<String>)> = imported
            .into_iter()
            .filter(|(n, _)| !names.iter().any(|c| c.eq_ignore_ascii_case(n)))
            .collect();
        if groups.is_empty() {
            groups = prep::detect_groups(&names);
        }
        groups
    }

    pub(crate) fn close_prep_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.stats.recode.take().is_some()
            | self.stats.score.take().is_some()
            | self.stats.survey.take().is_some();
        if open {
            if !self.stats.shown {
                self.focus_grid(window, cx);
            }
            cx.notify();
        }
    }

    /// Whether `cols` columns from `left` are empty over `rows` of `sheet`.
    fn stats_columns_free(
        &self,
        sheet: u32,
        left: u32,
        cols: u32,
        top: u32,
        bottom: u32,
        cx: &App,
    ) -> bool {
        let book = &self.table.read(cx).delegate().book;
        (top..=bottom)
            .all(|r| (left..left + cols).all(|c| book.input(sheet, r, c).trim().is_empty()))
    }

    /// Recode: write the recoded columns.
    pub(crate) fn recode_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.stats.recode.as_mut() else {
            return;
        };
        let (table, report) = match prep::apply(&d.data.table, d.scale, &d.rows) {
            Ok(x) => x,
            Err(e) => {
                d.error = Some(render::message(&e, &Fmt::ui()));
                cx.notify();
                return;
            }
        };
        let suffix = d.suffix.read(cx).value().trim().to_owned();
        let target = d.target;
        let (sheet, range) = d.data.at;
        let sheet_name = d.data.sheet.clone();
        let row_at = d.data.row_at.clone();
        let changed: Vec<String> = report.columns.iter().map(|c| c.column.clone()).collect();
        let unmapped: usize = report
            .columns
            .iter()
            .map(|c| c.unmapped.values().sum::<usize>())
            .sum();
        let (cells, written, new_sheet) = match target {
            RecodeTarget::NewSheet => {
                let base = tf("{} coded", &[&sheet_name]);
                let base: String = base.chars().take(28).collect();
                let name = {
                    let book = &self.table.read(cx).delegate().book;
                    (1..)
                        .map(|n| {
                            if n == 1 {
                                base.clone()
                            } else {
                                format!("{base} {n}")
                            }
                        })
                        .find(|n| book.sheet_name_taken(n, None).is_ok())
                        .unwrap_or_else(|| base.clone())
                };
                // The data is copied (formats, dates and all), then the
                // recoded columns get their numbers (an answer off the scale
                // an empty cell), at the rows they came from.
                let mut cells = Vec::new();
                for (j, col) in table.columns.iter().enumerate() {
                    if !changed.iter().any(|c| c == &col.name) {
                        continue;
                    }
                    for (i, cell) in col.cells.iter().enumerate() {
                        if let Some(&r) = row_at.get(i) {
                            let input = prep::input_of(cell).unwrap_or_default();
                            cells.push((r - range.top, j as u32, input));
                        }
                    }
                }
                let written = CellRange {
                    top: 0,
                    left: 0,
                    bottom: range.bottom - range.top,
                    right: range.right - range.left,
                };
                (cells, (name.clone(), written), Some(name))
            }
            RecodeTarget::NewColumns => {
                let suffix = if suffix.is_empty() {
                    "_n".to_owned()
                } else {
                    suffix
                };
                let start = range.right + 1;
                let k = changed.len() as u32;
                if !self.stats_columns_free(sheet, start, k, range.top, range.bottom, cx) {
                    if let Some(d) = self.stats.recode.as_mut() {
                        d.error = Some(t("The columns at the right of the data aren't empty: choose A new sheet").into());
                    }
                    cx.notify();
                    return;
                }
                let mut cells = Vec::new();
                for (k, name) in changed.iter().enumerate() {
                    let c = start + k as u32;
                    cells.push((range.top, c, format!("{name}{suffix}")));
                    if let Some(col) = table.column(name) {
                        for (i, cell) in col.cells.iter().enumerate() {
                            if let (Some(s), Some(&r)) = (prep::input_of(cell), row_at.get(i)) {
                                cells.push((r, c, s));
                            }
                        }
                    }
                }
                let written = CellRange {
                    right: start + k.saturating_sub(1),
                    ..range
                };
                (cells, (sheet_name.clone(), written), None)
            }
        };
        self.stats.recode = None;
        let mut done = tf("Recoded {} columns", &[&changed.len()]);
        if unmapped > 0 {
            done = format!(
                "{done}; {}",
                tf(
                    "{} answers aren't on the scale and were left empty",
                    &[&unmapped]
                )
            );
        }
        self.stats.shown = false;
        let res = self.tab_edit(done.clone(), window, cx, |b| {
            b.batch(|b| {
                let s = match &new_sheet {
                    Some(name) => {
                        let at = b.tabs().len();
                        let s = b.insert_sheet(at)?;
                        b.rename_sheet(s, name)?;
                        b.copy_cells(sheet, range, s, 0, 0, false)?;
                        s
                    }
                    None => sheet,
                };
                b.set_inputs(s, &cells)?;
                Ok(())
            })
        });
        if res.is_ok() {
            let (name, r) = written;
            if let Some(log) = self.stats.log.as_mut() {
                log.source = Some((name, range_name(r)));
            }
            self.stats_store(window, cx);
            if let Some(name) = &new_sheet {
                let at = {
                    let book = &self.table.read(cx).delegate().book;
                    book.sheet_names().iter().position(|n| n == name)
                };
                if let Some(at) = at {
                    self.show_sheet(at as u32, cx);
                }
                self.select_cell(0, 0, cx);
            }
            self.load_selected_into_formula(window, cx);
            self.focus_grid(window, cx);
            self.stats_say(done, false, cx);
        }
    }

    /// Compute Total Score: one formula column per score at the right of
    /// the data.
    pub(crate) fn score_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.stats.score.as_ref() else {
            return;
        };
        let scores: Vec<prep::ScoreRow> = d.scores.iter().filter(|s| s.on).cloned().collect();
        if scores.is_empty() {
            return;
        }
        let (sheet, range) = d.data.at;
        let sheet_name = d.data.sheet.clone();
        let names: Vec<String> = d
            .data
            .table
            .columns
            .iter()
            .map(|c| c.name.clone())
            .collect();
        let row_at = d.data.row_at.clone();
        let mean = d.mean;
        let start = range.right + 1;
        let k = scores.len() as u32;
        if !self.stats_columns_free(sheet, start, k, range.top, range.bottom, cx) {
            if let Some(d) = self.stats.score.as_mut() {
                d.error = Some(t("The columns at the right of the data aren't empty").into());
            }
            cx.notify();
            return;
        }
        let mut cells = Vec::new();
        for (k, s) in scores.iter().enumerate() {
            let c = start + k as u32;
            let cols: Vec<u32> = s
                .items
                .iter()
                .filter_map(|i| names.iter().position(|n| n == i))
                .map(|j| range.left + j as u32)
                .collect();
            cells.push((range.top, c, s.name.clone()));
            for &r in &row_at {
                cells.push((r, c, prep::score_formula(&cols, r, mean)));
            }
        }
        self.stats.score = None;
        self.stats.shown = false;
        let done = tf("Computed {} total scores", &[&scores.len()]);
        let res = self.tab_edit(done.clone(), window, cx, |b| b.set_inputs(sheet, &cells));
        if res.is_ok() {
            let written = CellRange {
                right: start + k - 1,
                ..range
            };
            if let Some(log) = self.stats.log.as_mut() {
                log.source = Some((sheet_name, range_name(written)));
            }
            self.stats_store(window, cx);
            self.load_selected_into_formula(window, cx);
            self.focus_grid(window, cx);
            self.stats_say(done, false, cx);
        }
    }
}

/// The pool's columns as CSV (empty cells for missing values).
fn data_csv(columns: &[kantor_stats::Column]) -> String {
    let quote = |s: &str| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_owned()
        }
    };
    // A column copied twice (the data changed between runs) keeps one
    // header per copy.
    let mut out = String::new();
    let names: Vec<String> = columns.iter().map(|c| quote(&c.name)).collect();
    out.push_str(&names.join(","));
    out.push('\n');
    let rows = columns.iter().map(|c| c.cells.len()).max().unwrap_or(0);
    for i in 0..rows {
        let cells: Vec<String> = columns
            .iter()
            .map(|c| match c.cells.get(i) {
                Some(kantor_stats::Cell::Num(x)) => format!("{x}"),
                Some(kantor_stats::Cell::Text(s)) => quote(s),
                _ => String::new(),
            })
            .collect();
        out.push_str(&cells.join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn data_as_csv_and_ranges() {
        let t = log::sample();
        let csv = data_csv(&t.columns);
        let mut lines = csv.lines();
        assert_eq!(lines.next(), Some("X1,X2,Y,gender"));
        assert_eq!(csv.lines().count(), 41);
        assert_eq!(
            range_name(CellRange {
                top: 0,
                left: 0,
                bottom: 100,
                right: 27
            }),
            "A1:AB101"
        );
    }

    /// The menu's labels come from the analyses' tables (shown with t_dyn).
    #[std::prelude::v1::test]
    fn menu_labels_have_indonesian() {
        use kantor_ui::i18n::indonesian;
        for k in Kind::ALL {
            assert!(indonesian(k.label()).is_some(), "{:?}", k.label());
            assert!(indonesian(k.detail()).is_some(), "{:?}", k.detail());
        }
        for g in Group::ALL {
            assert!(indonesian(g.label()).is_some(), "{:?}", g.label());
        }
        for (_, label) in prep::SCALES {
            assert!(indonesian(label).is_some(), "{label:?}");
        }
        for k in Kind::ALL {
            for r in dialog::roles(k) {
                assert!(indonesian(r.label()).is_some(), "{:?}", r.label());
            }
        }
    }
}
