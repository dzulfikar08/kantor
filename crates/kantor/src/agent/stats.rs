//! SPSS-style statistics on files: data from a workbook or CSV (through
//! the Sheets engine) or given inline, a spec in JSON (docs/stats-json.md),
//! the results from `kantor_stats`, and plain-text tables in SPSS's layout.
//! Shared by `kantor stats` and the MCP tool `stats_run`.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use kantor_stats::{AnalysisResult, Cell, Entry, Output, Spec, Table};
use serde_json::{Value, json};
use sheets_engine::Workbook;

/// Data read from a file, and where from.
pub struct Loaded {
    pub table: Table,
    pub sheet: String,
    /// The cells read, `A1:K251`.
    pub range: String,
}

/// Read `path` (.xlsx, .xls, .xlsb, .ods, .csv, .tsv): the first row of
/// `range` (default: the sheet's used area) names the columns, the rows
/// below are cases. Numbers stay numbers, text stays text (Likert answers,
/// group names), empty cells are missing.
pub fn read_data(path: &Path, sheet: Option<&str>, range: Option<&str>) -> Result<Loaded> {
    if !path.is_file() {
        bail!("{} is not a file", path.display());
    }
    let book = Workbook::open(path).with_context(|| format!("can't read {}", path.display()))?;
    let sheet_arg = match sheet {
        None => Value::Null,
        Some(s) => match s.parse::<u64>() {
            Ok(n) => json!(n),
            Err(_) => json!(s),
        },
    };
    let mut index = super::sheets::sheet_index(&book, &json!({"sheet": sheet_arg}), 0)?;
    let (rows, cols) = book.used_size(index);
    let (top, left, bottom, right) = match range {
        None => (0, 0, rows.saturating_sub(1), cols.saturating_sub(1)),
        Some(text) => {
            let (s, r) = super::sheets_author::parse_ref(&book, text, index)?;
            index = s;
            let (rows, cols) = book.used_size(index);
            (
                r.top,
                r.left,
                r.bottom.min(rows.saturating_sub(1)),
                r.right.min(cols.saturating_sub(1)),
            )
        }
    };
    if rows == 0 || bottom <= top || right < left {
        bail!("the data needs a header row and at least one row below it");
    }
    let col_name = sheets_ui::pls::data::col_name;
    let mut names: Vec<String> = Vec::new();
    for c in left..=right {
        let mut name = book.display_value(index, top, c).trim().to_owned();
        if name.is_empty() {
            name = col_name(c);
        }
        if names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            bail!("two columns are called {name}: column names must differ");
        }
        names.push(name);
    }
    let mut out = Vec::new();
    for r in top + 1..=bottom {
        let mut row = Vec::with_capacity(names.len());
        let mut empty = true;
        for c in left..=right {
            let cell = match book.number_at(index, r, c) {
                Some((n, _)) => Cell::Num(n),
                None => {
                    let text = book.display_value(index, r, c).trim().to_owned();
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
        }
    }
    let sheet_name = book
        .sheet_names()
        .get(index as usize)
        .cloned()
        .unwrap_or_default();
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
    })
}

/// A path argument: absolute (or `~/…`), or relative to `base` when given.
fn resolve(p: &str, base: Option<&Path>) -> Result<PathBuf> {
    match base {
        Some(b) if Path::new(p.trim()).is_relative() && !p.trim().starts_with("~/") => {
            Ok(b.join(p.trim()))
        }
        _ => super::path_arg(p),
    }
}

/// Inline data: `{"columns": [{"name", "values"}]}` or
/// `{"names": [...], "rows": [[...]]}`.
pub fn inline_table(v: &Value) -> Result<Table> {
    if v.get("columns").is_some() {
        return serde_json::from_value(v.clone())
            .context("inline data: {\"columns\": [{\"name\": ..., \"values\": [...]}]}");
    }
    if let (Some(names), Some(rows)) = (v.get("names"), v.get("rows")) {
        let names: Vec<String> = serde_json::from_value(names.clone())
            .context("inline data: `names` is a list of strings")?;
        let rows: Vec<Vec<Cell>> = serde_json::from_value(rows.clone())
            .context("inline data: `rows` is a list of rows (numbers, text or null)")?;
        return Ok(Table::from_rows(names, rows));
    }
    bail!("inline data needs `columns` or `names` and `rows`")
}

/// Where the data is: a file (with sheet and range) or inline.
pub enum Source {
    File {
        path: PathBuf,
        sheet: Option<String>,
        range: Option<String>,
    },
    Inline(Table),
}

/// The data named by `data` (a path, `{file, sheet, range}`, or inline
/// data), with `sheet` and `range` from `args` when given.
pub fn source(data: &Value, args: &Value, base: Option<&Path>) -> Result<Source> {
    let text = |v: &Value, k: &str| -> Option<String> {
        match v.get(k)? {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    };
    Ok(match data {
        Value::String(p) => Source::File {
            path: resolve(p, base)?,
            sheet: text(args, "sheet"),
            range: text(args, "range"),
        },
        Value::Object(o) if o.contains_key("file") => Source::File {
            path: resolve(o["file"].as_str().context("`data.file` is a path")?, base)?,
            sheet: text(data, "sheet").or_else(|| text(args, "sheet")),
            range: text(data, "range").or_else(|| text(args, "range")),
        },
        Value::Object(_) => Source::Inline(inline_table(data)?),
        _ => bail!("`data` is a file path or inline data"),
    })
}

/// Load a source; returns the table and a description of where it came from.
pub fn load(src: Source) -> Result<(Table, Value)> {
    Ok(match src {
        Source::File { path, sheet, range } => {
            let l = read_data(&path, sheet.as_deref(), range.as_deref())?;
            let about =
                json!({"file": path.display().to_string(), "sheet": l.sheet, "range": l.range});
            (l.table, about)
        }
        Source::Inline(t) => (t, json!("inline")),
    })
}

/// The spec in `v` (front-end keys such as `data` are ignored).
pub fn spec_from(v: &Value) -> Result<Spec> {
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut() {
        for k in [
            "data",
            "sheet",
            "range",
            "spec",
            "results_json",
            "overwrite",
            "format",
        ] {
            o.remove(k);
        }
    }
    serde_json::from_value(v).context("the spec doesn't match docs/stats-json.md")
}

/// A spec read from a file path or given as an object.
pub fn spec_value(v: &Value, base: Option<&Path>) -> Result<Value> {
    match v {
        Value::String(p) => {
            let path = resolve(p, base)?;
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("can't read the spec {}", path.display()))?;
            serde_json::from_str(&text)
                .with_context(|| format!("{} is not valid JSON", path.display()))
        }
        other => Ok(other.clone()),
    }
}

/// Floats to 6 significant digits, for compact tool output.
pub fn compact(v: Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap_or(0.0);
            if x == 0.0 || !x.is_finite() {
                return json!(x);
            }
            let digits = 6 - 1 - x.abs().log10().floor() as i32;
            let r = if digits > 0 {
                let f = 10f64.powi(digits.min(15));
                (x * f).round() / f
            } else {
                x
            };
            json!(r)
        }
        Value::Array(a) => Value::Array(a.into_iter().map(compact).collect()),
        Value::Object(m) => Value::Object(m.into_iter().map(|(k, v)| (k, compact(v))).collect()),
        other => other,
    }
}

/// Run `stats_run`'s arguments: the spec's keys (or `spec`, a file) with
/// `data` (a path or inline data), `sheet`, `range`; `results_json` writes
/// (or replaces) the full results. Returns the results with floats to 6
/// digits.
pub fn run_tool(args: &Value, base: Option<&Path>) -> Result<Value> {
    let spec_v = match args.get("spec") {
        Some(s) if !s.is_null() => {
            let mut v = spec_value(s, base)?;
            if let (Some(o), Some(a)) = (v.as_object_mut(), args.as_object()) {
                for (k, val) in a {
                    if k != "spec" && !val.is_null() {
                        o.insert(k.clone(), val.clone());
                    }
                }
            }
            v
        }
        _ => args.clone(),
    };
    let data = spec_v
        .get("data")
        .cloned()
        .context("`data` is required: a file path or inline data")?;
    let spec = spec_from(&spec_v)?;
    if spec.analyses.is_empty() {
        bail!("`analyses` is empty: name at least one analysis");
    }
    let (table, about) = load(source(&data, &spec_v, base)?)?;
    let out = kantor_stats::run(&table, &spec).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut full = serde_json::to_value(&out)?;
    full["data"] = about;
    if let Some(p) = super::opt_str(args, "results_json")? {
        let path = resolve(p, base)?;
        std::fs::write(&path, serde_json::to_string_pretty(&full)?)
            .with_context(|| format!("can't write {}", path.display()))?;
        full["files"] = json!([path.display().to_string()]);
    }
    Ok(compact(full))
}

// ------------------------------------------------------- text tables ----

/// A number as SPSS prints it: `decimals` places, no leading zero.
pub fn spss_num(x: f64, decimals: usize) -> String {
    if !x.is_finite() {
        return ".".to_owned();
    }
    let s = format!("{x:.decimals$}");
    if let Some(rest) = s.strip_prefix("0.") {
        format!(".{rest}")
    } else if let Some(rest) = s.strip_prefix("-0.") {
        format!("-.{rest}")
    } else {
        s
    }
}

fn n3(x: f64) -> String {
    spss_num(x, 3)
}

struct TextTable {
    title: String,
    header: Vec<String>,
    rows: Vec<Vec<String>>,
    footnotes: Vec<String>,
}

impl TextTable {
    fn new(title: impl Into<String>, header: &[&str]) -> Self {
        Self {
            title: title.into(),
            header: header.iter().map(|h| (*h).to_owned()).collect(),
            rows: Vec::new(),
            footnotes: Vec::new(),
        }
    }

    fn row(&mut self, cells: Vec<String>) {
        self.rows.push(cells);
    }

    fn render(&self, out: &mut String) {
        let cols = self.header.len();
        let mut width = vec![0usize; cols];
        for r in std::iter::once(&self.header).chain(&self.rows) {
            for (i, c) in r.iter().enumerate().take(cols) {
                width[i] = width[i].max(c.chars().count());
            }
        }
        out.push_str(&self.title);
        out.push('\n');
        let line = |out: &mut String, cells: &[String]| {
            for (i, w) in width.iter().enumerate() {
                let c = cells.get(i).map(String::as_str).unwrap_or("");
                let pad = w.saturating_sub(c.chars().count());
                if i == 0 {
                    out.push_str(c);
                    out.push_str(&" ".repeat(pad));
                } else {
                    out.push_str("  ");
                    out.push_str(&" ".repeat(pad));
                    out.push_str(c);
                }
            }
            out.push('\n');
        };
        line(out, &self.header);
        let total: usize = width.iter().sum::<usize>() + 2 * cols.saturating_sub(1);
        out.push_str(&"-".repeat(total));
        out.push('\n');
        for r in &self.rows {
            line(out, r);
        }
        for f in &self.footnotes {
            out.push_str("  ");
            out.push_str(f);
            out.push('\n');
        }
        out.push('\n');
    }
}

/// Tables of the round-2 analyses (ADR 0018), from the Output tab's
/// renderer in English.
fn rendered_tables(
    r: &AnalysisResult,
    analysis: Option<&kantor_stats::Analysis>,
    alpha: Option<f64>,
) -> Vec<TextTable> {
    use AnalysisResult as R;
    use kantor_ui::i18n::Lang;
    use sheets_ui::stats::{fmt::Fmt, log, render};
    let kind = match r {
        R::Logistic(_) => log::Kind::Logistic,
        R::Factor(_) => log::Kind::Factor,
        R::FactorialAnova(_) => log::Kind::FactorialAnova,
        R::RepeatedAnova(_) => log::Kind::RepeatedAnova,
        R::Mediation(_) => log::Kind::Mediation,
        R::Moderation(_) => log::Kind::Moderation,
        _ => return Vec::new(),
    };
    let run = log::Run {
        id: 0,
        kind,
        analysis: analysis.cloned().unwrap_or_else(|| kind.empty()),
        alpha,
        missing_values: Vec::new(),
        columns: Vec::new(),
        source: String::new(),
        show: log::Show::default(),
        time: 0,
    };
    let out = render::render(&run, &Ok(r.clone()), &Fmt::new(Lang::En, false));
    let mut tables: Vec<TextTable> = out
        .tables
        .iter()
        .map(|o| TextTable {
            title: o.title.clone(),
            header: o.header_grid().pop().unwrap_or_default(),
            rows: o
                .rows
                .iter()
                .map(|r| r.iter().map(|c| c.text.clone()).collect())
                .collect(),
            footnotes: o.footnotes.clone(),
        })
        .collect();
    if let Some(last) = tables.last_mut() {
        last.footnotes
            .extend(out.findings.iter().map(|f| format!("- {}", f.text)));
    }
    tables
}

fn tables_of(
    r: &AnalysisResult,
    analysis: Option<&kantor_stats::Analysis>,
    alpha: Option<f64>,
) -> Vec<TextTable> {
    use AnalysisResult as R;
    let mut t = Vec::new();
    match r {
        R::Logistic(_)
        | R::Factor(_)
        | R::FactorialAnova(_)
        | R::RepeatedAnova(_)
        | R::Mediation(_)
        | R::Moderation(_) => {
            t = rendered_tables(r, analysis, alpha);
        }
        R::Descriptives(d) => {
            let mut x = TextTable::new(
                "Descriptive Statistics",
                &[
                    "",
                    "N",
                    "Minimum",
                    "Maximum",
                    "Mean",
                    "Std. Deviation",
                    "Skewness",
                    "Std. Error",
                    "Kurtosis",
                    "Std. Error",
                ],
            );
            for v in &d.variables {
                x.row(vec![
                    v.variable.clone(),
                    v.n.to_string(),
                    spss_num(v.minimum, 2),
                    spss_num(v.maximum, 2),
                    spss_num(v.mean, 4),
                    spss_num(v.sd, 5),
                    n3(v.skewness),
                    n3(v.se_skewness),
                    n3(v.kurtosis),
                    n3(v.se_kurtosis),
                ]);
            }
            x.row(vec![
                "Valid N (listwise)".into(),
                d.valid_n_listwise.to_string(),
            ]);
            t.push(x);
        }
        R::Frequencies(f) => {
            for tab in &f.tables {
                let mut x = TextTable::new(
                    tab.variable.clone(),
                    &[
                        "",
                        "Frequency",
                        "Percent",
                        "Valid Percent",
                        "Cumulative Percent",
                    ],
                );
                for row in &tab.rows {
                    x.row(vec![
                        row.label.clone(),
                        row.frequency.to_string(),
                        spss_num(row.percent, 1),
                        spss_num(row.valid_percent, 1),
                        spss_num(row.cumulative_percent, 1),
                    ]);
                }
                x.row(vec![
                    "Total (valid)".into(),
                    tab.valid.to_string(),
                    spss_num(100.0 * tab.valid as f64 / tab.total as f64, 1),
                    "100.0".into(),
                ]);
                if tab.missing > 0 {
                    x.row(vec![
                        "Missing".into(),
                        tab.missing.to_string(),
                        spss_num(100.0 * tab.missing as f64 / tab.total as f64, 1),
                    ]);
                }
                t.push(x);
            }
        }
        R::Validity(v) => {
            let mut x = TextTable::new(
                format!(
                    "Item Validity (N = {}, r table = {} at alpha {} two-tailed, df = {})",
                    v.n,
                    spss_num(v.r_table, 4),
                    v.alpha,
                    v.df
                ),
                &[
                    "Item",
                    "r",
                    "Sig. (2-tailed)",
                    "Corrected Item-Total r",
                    "Decision",
                ],
            );
            for i in &v.items {
                x.row(vec![
                    i.item.clone(),
                    n3(i.r),
                    n3(i.sig),
                    n3(i.corrected_r),
                    if i.valid { "Valid" } else { "Not valid" }.into(),
                ]);
            }
            t.push(x);
        }
        R::Reliability(rel) => {
            let mut s = TextTable::new(
                "Reliability Statistics",
                &[
                    "Cronbach's Alpha",
                    "Cronbach's Alpha Based on Standardized Items",
                    "N of Items",
                ],
            );
            s.row(vec![
                n3(rel.alpha),
                n3(rel.alpha_standardized),
                rel.items_count.to_string(),
            ]);
            s.footnotes.push(format!(
                "{} valid cases, {} excluded (listwise)",
                rel.n, rel.excluded
            ));
            t.push(s);
            let mut x = TextTable::new(
                "Item-Total Statistics",
                &[
                    "",
                    "Scale Mean if Item Deleted",
                    "Scale Variance if Item Deleted",
                    "Corrected Item-Total Correlation",
                    "Squared Multiple Correlation",
                    "Cronbach's Alpha if Item Deleted",
                ],
            );
            for i in &rel.item_total {
                x.row(vec![
                    i.item.clone(),
                    spss_num(i.scale_mean_if_deleted, 2),
                    spss_num(i.scale_variance_if_deleted, 3),
                    n3(i.corrected_item_total_r),
                    n3(i.squared_multiple_r),
                    n3(i.alpha_if_deleted),
                ]);
            }
            t.push(x);
        }
        R::Correlation(c) => {
            let name = match c.method {
                kantor_stats::correlation::Method::Pearson => "Correlations (Pearson)",
                kantor_stats::correlation::Method::Spearman => "Correlations (Spearman's rho)",
            };
            let mut header = vec!["", ""];
            header.extend(c.variables.iter().map(String::as_str));
            let mut x = TextTable::new(name, &header);
            for (i, v) in c.variables.iter().enumerate() {
                let p = c.variables.len();
                x.row(
                    [v.clone(), "Correlation".into()]
                        .into_iter()
                        .chain((0..p).map(|j| n3(c.r[i][j])))
                        .collect(),
                );
                x.row(
                    ["".into(), "Sig. (2-tailed)".into()]
                        .into_iter()
                        .chain((0..p).map(|j| {
                            if i == j {
                                String::new()
                            } else {
                                n3(c.sig[i][j])
                            }
                        }))
                        .collect(),
                );
                x.row(
                    ["".into(), "N".into()]
                        .into_iter()
                        .chain((0..p).map(|j| c.n[i][j].to_string()))
                        .collect(),
                );
            }
            t.push(x);
        }
        R::Normality(nm) => {
            let mut x = TextTable::new(
                "Tests of Normality",
                &[
                    "",
                    "K-S Statistic",
                    "df",
                    "Sig. (Lilliefors)",
                    "Shapiro-Wilk",
                    "df",
                    "Sig.",
                    "K-S Z",
                    "Asymp. Sig. (SPSS <= 26)",
                ],
            );
            for r in &nm.tests {
                let label = match &r.group {
                    Some(g) => format!("{} ({g})", r.variable),
                    None => r.variable.clone(),
                };
                let ks_sig = if r.ks.ks_sig_lower_bound {
                    ".200*".to_owned()
                } else {
                    n3(r.ks.ks_sig)
                };
                x.row(vec![
                    label,
                    n3(r.ks.ks_statistic),
                    r.ks.ks_df.to_string(),
                    ks_sig,
                    n3(r.sw_statistic),
                    r.sw_df.to_string(),
                    n3(r.sw_sig),
                    n3(r.ks.ks_z),
                    n3(r.ks.ks_asymp_sig),
                ]);
            }
            x.footnotes
                .push("*. This is a lower bound of the true significance.".into());
            t.push(x);
        }
        R::Regression(g) => {
            let mut s = TextTable::new(
                format!("Model Summary (dependent: {})", g.dependent),
                &[
                    "R",
                    "R Square",
                    "Adjusted R Square",
                    "Std. Error of the Estimate",
                    "Durbin-Watson",
                ],
            );
            s.row(vec![
                n3(g.summary.r),
                n3(g.summary.r_square),
                n3(g.summary.adjusted_r_square),
                spss_num(g.summary.se_estimate, 5),
                n3(g.summary.durbin_watson),
            ]);
            let dw = &g.durbin_watson_test;
            s.footnotes.push(format!(
                "Durbin-Watson test (n = {}, k = {}): dL = {}, dU = {}, 4 - dU = {}, 4 - dL = {}; Sig. ({}) = {}",
                dw.n,
                dw.k.saturating_sub(1),
                n3(dw.lower),
                n3(dw.upper),
                n3(4.0 - dw.upper),
                n3(4.0 - dw.lower),
                dw.method,
                n3(dw.sig)
            ));
            t.push(s);
            let a = &g.anova;
            let mut x = TextTable::new(
                "ANOVA",
                &["", "Sum of Squares", "df", "Mean Square", "F", "Sig."],
            );
            x.row(vec![
                "Regression".into(),
                n3(a.regression_ss),
                a.regression_df.to_string(),
                n3(a.regression_ms),
                n3(a.f),
                n3(a.sig),
            ]);
            x.row(vec![
                "Residual".into(),
                n3(a.residual_ss),
                a.residual_df.to_string(),
                n3(a.residual_ms),
            ]);
            x.row(vec!["Total".into(), n3(a.total_ss), a.total_df.to_string()]);
            t.push(x);
            let mut c = TextTable::new(
                "Coefficients",
                &[
                    "",
                    "B",
                    "Std. Error",
                    "Beta",
                    "t",
                    "Sig.",
                    "Tolerance",
                    "VIF",
                ],
            );
            for k in &g.coefficients {
                c.row(vec![
                    k.term.clone(),
                    n3(k.b),
                    n3(k.se),
                    if k.beta.is_finite() {
                        n3(k.beta)
                    } else {
                        String::new()
                    },
                    n3(k.t),
                    n3(k.sig),
                    if k.tolerance.is_finite() {
                        n3(k.tolerance)
                    } else {
                        String::new()
                    },
                    if k.vif.is_finite() {
                        n3(k.vif)
                    } else {
                        String::new()
                    },
                ]);
            }
            for e in &g.excluded {
                c.footnotes.push(format!(
                    "{} excluded (tolerance {})",
                    e.variable,
                    spss_num(e.tolerance, 4)
                ));
            }
            t.push(c);
            if let Some(n) = &g.residual_normality {
                let mut x = TextTable::new(
                    "One-Sample Kolmogorov-Smirnov Test (Unstandardized Residual)",
                    &[
                        "N",
                        "Test Statistic",
                        "Asymp. Sig. (SPSS <= 26)",
                        "Sig. (Lilliefors, SPSS 27+)",
                        "Shapiro-Wilk",
                        "Sig.",
                    ],
                );
                x.row(vec![
                    n.n.to_string(),
                    n3(n.ks.ks_statistic),
                    n3(n.ks.ks_asymp_sig),
                    if n.ks.ks_sig_lower_bound {
                        ".200*".into()
                    } else {
                        n3(n.ks.ks_sig)
                    },
                    n3(n.sw_statistic),
                    n3(n.sw_sig),
                ]);
                t.push(x);
            }
            if let Some(gl) = &g.glejser {
                let mut x = TextTable::new(
                    "Glejser Test (dependent: |unstandardized residual|)",
                    &["", "B", "Std. Error", "t", "Sig."],
                );
                for k in &gl.coefficients {
                    x.row(vec![k.term.clone(), n3(k.b), n3(k.se), n3(k.t), n3(k.sig)]);
                }
                t.push(x);
            }
            if let Some(bp) = &g.breusch_pagan {
                let mut x = TextTable::new("Breusch-Pagan Test", &["", "Chi-Square", "df", "Sig."]);
                x.row(vec![
                    "Breusch-Pagan".into(),
                    n3(bp.chi_square),
                    bp.df.to_string(),
                    n3(bp.sig),
                ]);
                x.row(vec![
                    "Koenker (studentized)".into(),
                    n3(bp.koenker_chi_square),
                    bp.df.to_string(),
                    n3(bp.koenker_sig),
                ]);
                t.push(x);
            }
        }
        R::OneSampleT(o) => {
            let mut x = TextTable::new(
                format!("One-Sample Test (Test Value = {})", o.test_value),
                &[
                    "",
                    "N",
                    "Mean",
                    "Std. Deviation",
                    "t",
                    "df",
                    "Sig. (2-tailed)",
                    "Mean Difference",
                    "Lower",
                    "Upper",
                ],
            );
            for r in &o.tests {
                x.row(vec![
                    r.variable.clone(),
                    r.stats.n.to_string(),
                    spss_num(r.stats.mean, 4),
                    spss_num(r.stats.sd, 5),
                    n3(r.test.t),
                    spss_num(r.test.df, 0),
                    n3(r.test.sig),
                    spss_num(r.test.mean_difference, 4),
                    spss_num(r.test.ci_lower, 4),
                    spss_num(r.test.ci_upper, 4),
                ]);
            }
            t.push(x);
        }
        R::IndependentT(it) => {
            let mut x = TextTable::new(
                format!(
                    "Independent Samples Test ({}: {} vs {})",
                    it.group, it.groups[0], it.groups[1]
                ),
                &[
                    "",
                    "",
                    "Levene F",
                    "Sig.",
                    "t",
                    "df",
                    "Sig. (2-tailed)",
                    "Mean Difference",
                    "Std. Error Difference",
                    "Lower",
                    "Upper",
                ],
            );
            for r in &it.tests {
                for (label, row, lev) in [
                    ("Equal variances assumed", &r.equal_variances, true),
                    ("Equal variances not assumed", &r.unequal_variances, false),
                ] {
                    x.row(vec![
                        if lev {
                            r.variable.clone()
                        } else {
                            String::new()
                        },
                        label.into(),
                        if lev { n3(r.levene.f) } else { String::new() },
                        if lev { n3(r.levene.sig) } else { String::new() },
                        n3(row.t),
                        if lev { spss_num(row.df, 0) } else { n3(row.df) },
                        n3(row.sig),
                        spss_num(row.mean_difference, 5),
                        spss_num(row.se_difference, 5),
                        spss_num(row.ci_lower, 5),
                        spss_num(row.ci_upper, 5),
                    ]);
                }
            }
            t.push(x);
        }
        R::PairedT(p) => {
            let mut x = TextTable::new(
                "Paired Samples Test",
                &[
                    "",
                    "Mean",
                    "Std. Deviation",
                    "Std. Error Mean",
                    "Lower",
                    "Upper",
                    "t",
                    "df",
                    "Sig. (2-tailed)",
                ],
            );
            for r in &p.tests {
                x.row(vec![
                    format!("{} - {}", r.first.group, r.second.group),
                    spss_num(r.mean, 4),
                    spss_num(r.sd, 5),
                    spss_num(r.se_mean, 5),
                    spss_num(r.test.ci_lower, 4),
                    spss_num(r.test.ci_upper, 4),
                    n3(r.test.t),
                    spss_num(r.test.df, 0),
                    n3(r.test.sig),
                ]);
            }
            t.push(x);
        }
        R::Anova(a) => {
            for r in &a.tests {
                let mut x = TextTable::new(
                    format!("ANOVA ({} by {})", r.variable, a.group),
                    &["", "Sum of Squares", "df", "Mean Square", "F", "Sig."],
                );
                x.row(vec![
                    "Between Groups".into(),
                    n3(r.between_ss),
                    r.between_df.to_string(),
                    n3(r.between_ms),
                    n3(r.f),
                    n3(r.sig),
                ]);
                x.row(vec![
                    "Within Groups".into(),
                    n3(r.within_ss),
                    r.within_df.to_string(),
                    n3(r.within_ms),
                ]);
                x.row(vec!["Total".into(), n3(r.total_ss), r.total_df.to_string()]);
                x.footnotes.push(format!(
                    "Levene (based on mean): F = {}, df = {}, {}, Sig. = {}",
                    n3(r.levene.f),
                    r.levene.df1,
                    r.levene.df2,
                    n3(r.levene.sig)
                ));
                t.push(x);
                if !r.tukey.is_empty() {
                    let mut k = TextTable::new(
                        "Multiple Comparisons (Tukey HSD)",
                        &[
                            "(I)",
                            "(J)",
                            "Mean Difference (I-J)",
                            "Std. Error",
                            "Sig.",
                            "Lower",
                            "Upper",
                        ],
                    );
                    for row in &r.tukey {
                        k.row(vec![
                            row.group_i.clone(),
                            row.group_j.clone(),
                            spss_num(row.mean_difference, 5),
                            spss_num(row.se, 5),
                            n3(row.sig),
                            spss_num(row.ci_lower, 4),
                            spss_num(row.ci_upper, 4),
                        ]);
                    }
                    t.push(k);
                }
            }
        }
        R::Crosstab(c) => {
            let mut header = vec![""];
            header.extend(c.column_categories.iter().map(String::as_str));
            header.push("Total");
            let mut x = TextTable::new(
                format!("{} * {} Crosstabulation (Count)", c.row, c.column),
                &header,
            );
            for (i, rc) in c.row_categories.iter().enumerate() {
                x.row(
                    std::iter::once(rc.clone())
                        .chain(c.counts[i].iter().map(usize::to_string))
                        .chain(std::iter::once(c.row_totals[i].to_string()))
                        .collect(),
                );
            }
            x.row(
                std::iter::once("Total".to_owned())
                    .chain(c.column_totals.iter().map(usize::to_string))
                    .chain(std::iter::once(c.n.to_string()))
                    .collect(),
            );
            t.push(x);
            let mut s = TextTable::new(
                "Chi-Square Tests",
                &[
                    "",
                    "Value",
                    "df",
                    "Asymp. Sig. (2-sided)",
                    "Exact Sig. (2-sided)",
                    "Exact Sig. (1-sided)",
                ],
            );
            let chi = |s: &mut TextTable, name: &str, v: &kantor_stats::crosstab::ChiTest| {
                s.row(vec![name.into(), n3(v.value), v.df.to_string(), n3(v.sig)]);
            };
            chi(&mut s, "Pearson Chi-Square", &c.pearson);
            if let Some(cc) = &c.continuity_correction {
                chi(&mut s, "Continuity Correction", cc);
            }
            chi(&mut s, "Likelihood Ratio", &c.likelihood_ratio);
            if let Some(f) = &c.fisher {
                s.row(vec![
                    "Fisher's Exact Test".into(),
                    String::new(),
                    String::new(),
                    String::new(),
                    n3(f.sig_two_sided),
                    n3(f.sig_one_sided),
                ]);
            }
            chi(&mut s, "Linear-by-Linear Association", &c.linear_by_linear);
            s.row(vec!["N of Valid Cases".into(), c.n.to_string()]);
            s.footnotes.push(format!(
                "{} cells ({}%) have expected count less than 5. The minimum expected count is {}. Cramer's V = {}.",
                c.cells_expected_below_5,
                spss_num(c.percent_expected_below_5, 1),
                spss_num(c.min_expected, 2),
                n3(c.cramers_v)
            ));
            t.push(s);
        }
        R::MannWhitney(m) => {
            let mut x = TextTable::new(
                format!("Mann-Whitney Test (grouping: {})", m.group),
                &[
                    "",
                    "Mean Rank (1)",
                    "Mean Rank (2)",
                    "Mann-Whitney U",
                    "Wilcoxon W",
                    "Z",
                    "Asymp. Sig. (2-tailed)",
                    "Exact Sig.",
                ],
            );
            for r in &m.tests {
                x.row(vec![
                    r.variable.clone(),
                    spss_num(r.ranks[0].mean_rank, 2),
                    spss_num(r.ranks[1].mean_rank, 2),
                    n3(r.u),
                    n3(r.w),
                    n3(r.z),
                    n3(r.sig),
                    r.exact_sig.map(n3).unwrap_or_default(),
                ]);
            }
            t.push(x);
        }
        R::Wilcoxon(w) => {
            let mut x = TextTable::new(
                "Wilcoxon Signed Ranks Test",
                &[
                    "",
                    "Negative Ranks",
                    "Positive Ranks",
                    "Ties",
                    "Z",
                    "Asymp. Sig. (2-tailed)",
                ],
            );
            for r in &w.tests {
                x.row(vec![
                    format!("{} - {}", r.second, r.first),
                    r.negative.n.to_string(),
                    r.positive.n.to_string(),
                    r.ties.to_string(),
                    format!("{} (based on {} ranks)", n3(r.z), r.based_on),
                    n3(r.sig),
                ]);
            }
            t.push(x);
        }
        R::KruskalWallis(k) => {
            let mut x = TextTable::new(
                format!("Kruskal-Wallis Test (grouping: {})", k.group),
                &["", "Kruskal-Wallis H", "df", "Asymp. Sig."],
            );
            for r in &k.tests {
                x.row(vec![
                    r.variable.clone(),
                    n3(r.h),
                    r.df.to_string(),
                    n3(r.sig),
                ]);
            }
            t.push(x);
        }
    }
    if let Some(last) = t.last_mut() {
        for n in r.notes() {
            last.footnotes.push(format!("Note: {}", n.message));
        }
    }
    t
}

/// The results as plain-text tables in SPSS's layout (`spec`: the spec
/// that made them, for the significance level and display options).
pub fn text_report(out: &Output, spec: &Spec) -> String {
    let mut s = String::new();
    for rep in &out.recode {
        for c in &rep.columns {
            s.push_str(&format!(
                "Recode {}: {} answer(s) mapped{}\n",
                c.column,
                c.mapped,
                if c.reversed { ", reverse-coded" } else { "" }
            ));
        }
        for n in &rep.notes {
            s.push_str(&format!("Note: {}\n", n.message));
        }
    }
    if !out.recode.is_empty() {
        s.push('\n');
    }
    for (i, e) in out.results.iter().enumerate() {
        match e {
            Entry::Done(r) => {
                for t in tables_of(r, spec.analyses.get(i), spec.alpha) {
                    t.render(&mut s);
                }
            }
            Entry::Failed { analysis, error } => {
                s.push_str(&format!("{analysis}: {}\n\n", error.message));
            }
        }
    }
    s
}

/// The data after recodes and scores, as CSV (for checking or reuse).
pub fn prepared_csv(table: &Table, spec: &Spec) -> Result<String> {
    let ctx = kantor_stats::context(spec);
    let mut t = table.clone();
    for r in &spec.recode {
        t = kantor_stats::recode(&ctx, &t, r)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .0;
    }
    for s in &spec.scores {
        t = kantor_stats::add_score(&ctx, &t, s).map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    let field = |s: &str| {
        if s.contains([',', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_owned()
        }
    };
    let mut out = String::new();
    out.push_str(
        &t.columns
            .iter()
            .map(|c| field(&c.name))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push('\n');
    for i in 0..t.rows() {
        let row: Vec<String> = t
            .columns
            .iter()
            .map(|c| match Table::cell(c, i) {
                Cell::Num(x) => kantor_stats::number_key(*x),
                Cell::Text(s) => field(s),
                Cell::Missing => String::new(),
            })
            .collect();
        out.push_str(&row.join(","));
        out.push('\n');
    }
    Ok(out)
}

/// The Sheets Output tab's report (docs JSON from
/// `sheets_ui::stats::report`) as a .docx.
pub fn write_docx_for_ui(doc: &Value, path: &Path) -> Result<()> {
    let built = super::docs_author::build(doc, None)?;
    crate::cli::slides::write_file(path, &built.bytes)
}

/// The Sheets Output tab's tables (sheets JSON) as a .xlsx.
pub fn write_xlsx_for_ui(book: &Value, path: &Path) -> Result<()> {
    let wb = super::sheets_author::build(book, None)?;
    crate::cli::slides::write_file(path, &super::sheets_author::to_bytes(&wb)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Output tab's report and workbook build with the app's builders.
    #[std::prelude::v1::test]
    fn output_tab_report_and_workbook_build() {
        use kantor_ui::i18n::Lang;
        use sheets_ui::stats::{fmt::Fmt, log, render, report};
        let rows: Vec<Vec<Cell>> = (0..60)
            .map(|i| {
                let x1 = (i % 5 + 1) as f64;
                let x2 = ((i * 3) % 5 + 1) as f64;
                let y = 2.0 + 0.6 * x1 + 0.3 * x2 + ((i * 7) % 4) as f64 * 0.4;
                let g = if i % 3 == 0 { "Perempuan" } else { "Laki-laki" };
                vec![
                    Cell::Num(x1),
                    Cell::Num(x2),
                    Cell::Num(y),
                    Cell::Text(g.into()),
                ]
            })
            .collect();
        let data = Table::from_rows(
            vec!["X1".into(), "X2".into(), "Y".into(), "gender".into()],
            rows,
        );
        let mut out = log::OutputLog::default();
        let reg: kantor_stats::Analysis = serde_json::from_value(json!(
            {"analysis": "regression", "dependent": "Y", "independents": ["X1", "X2"]}
        ))
        .unwrap();
        out.add(
            log::Kind::ClassicalAssumptions,
            reg.clone(),
            None,
            vec![],
            log::Show::default(),
            "Data!A1:D61",
            &data,
            0,
        );
        out.add(
            log::Kind::Regression,
            reg,
            None,
            vec![],
            log::Show::default(),
            "Data!A1:D61",
            &data,
            0,
        );
        let t: kantor_stats::Analysis = serde_json::from_value(json!(
            {"analysis": "independent_t", "variables": ["Y"], "group": "gender"}
        ))
        .unwrap();
        out.add(
            log::Kind::IndependentT,
            t,
            None,
            vec![],
            log::Show::default(),
            "Data!A1:D61",
            &data,
            0,
        );
        let dir = tempfile::tempdir().unwrap();
        for id in [true, false] {
            let f = Fmt::new(if id { Lang::Id } else { Lang::En }, id);
            let runs: Vec<(log::Kind, render::Rendered)> = (0..out.runs.len())
                .map(|i| {
                    (
                        out.runs[i].kind,
                        render::render(&out.runs[i], &out.compute(i), &f),
                    )
                })
                .collect();
            let doc = report::report_doc(&runs, &f, None);
            let path = dir.path().join(format!("report-{id}.docx"));
            write_docx_for_ui(&doc, &path).unwrap();
            assert!(std::fs::metadata(&path).unwrap().len() > 4000);
            if !id {
                let sheets: Vec<report::SheetRun> = runs
                    .iter()
                    .map(|(_, r)| (r.title.clone(), r.tables.clone(), vec![]))
                    .collect();
                let book = report::results_book(&sheets);
                let xlsx = dir.path().join("output.xlsx");
                write_xlsx_for_ui(&book, &xlsx).unwrap();
                let wb = Workbook::open(&xlsx).unwrap();
                assert_eq!(wb.sheet_names().len(), 3);
            }
        }
    }

    #[std::prelude::v1::test]
    fn runs_inline_data_and_prints_tables() {
        let args = json!({
            "data": {"names": ["x", "y", "g"], "rows": [
                [1, 2.1, "a"], [2, 3.9, "a"], [3, 6.2, "b"], [4, 7.8, "b"], [5, 10.1, "a"], [6, 12.2, "b"]
            ]},
            "analyses": [
                {"analysis": "regression", "dependent": "y", "independents": ["x"]},
                {"analysis": "independent_t", "variables": ["y"], "group": "g"},
                {"analysis": "descriptives", "variables": ["nope"]}
            ]
        });
        let out = run_tool(&args, None).unwrap();
        let results = out["results"].as_array().unwrap();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0]["analysis"], "regression");
        assert!(results[0]["summary"]["r_square"].as_f64().unwrap() > 0.99);
        assert_eq!(results[2]["error"]["code"], "unknown_column");
        let spec = spec_from(&args).unwrap();
        let table = inline_table(&args["data"]).unwrap();
        let text = text_report(&kantor_stats::run(&table, &spec).unwrap(), &spec);
        assert!(text.contains("Model Summary"));
        assert!(text.contains("Equal variances assumed"));
        assert!(text.contains("there is no column called nope"));
        assert_eq!(spss_num(0.0456, 3), ".046");
        assert_eq!(spss_num(-0.5, 3), "-.500");
        assert_eq!(compact(json!(0.123456789)), json!(0.123457));
    }

    #[std::prelude::v1::test]
    fn reads_a_csv_with_text_answers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.csv");
        std::fs::write(&path, "X1,X2,G\nSS,4,a\nS,5,b\nTS,2,a\nSTS,1,b\n,3,a\n").unwrap();
        let l = read_data(&path, None, None).unwrap();
        assert_eq!(l.table.columns.len(), 3);
        assert_eq!(l.table.columns[0].cells[0], Cell::Text("SS".into()));
        assert_eq!(l.table.columns[1].cells[0], Cell::Num(4.0));
        assert_eq!(l.table.columns[0].cells[4], Cell::Missing);
        let spec: Spec = serde_json::from_value(json!({
            "recode": [{"items": ["X1"]}],
            "analyses": [{"analysis": "correlation", "variables": ["X1", "X2"]}]
        }))
        .unwrap();
        let csv = prepared_csv(&l.table, &spec).unwrap();
        assert!(csv.starts_with("X1,X2,G\n5,4,a\n4,5,b\n"), "{csv}");
    }
}
