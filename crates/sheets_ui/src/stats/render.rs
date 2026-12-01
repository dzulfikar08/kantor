//! Results as SPSS-style tables (no GPUI, tested without a window): each
//! analysis' tables with SPSS's titles, column heads and footnotes, values
//! outside the usual thresholds flagged, and a short interpretation of
//! each test in the output's language. The Output tab, Copy table, Insert
//! as sheet and the reports all use these.
//!
//! Statistic names stay as SPSS prints them (Sig., df, F, t, B, Beta,
//! VIF); titles and words a thesis writes in Indonesian are translated.

use kantor_stats::correlation::Method;
use kantor_stats::reliability::Criterion;
use kantor_stats::{AnalysisResult, Note, codes};

use super::fmt::Fmt;
use super::log::{Kind, Outcome, Run, Show};

mod more;

/// A cell's mark against the usual thresholds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flag {
    #[default]
    None,
    /// Outside the threshold (an invalid item, VIF ≥ 10, a low alpha).
    Bad,
    /// Significant (Sig. below the level).
    Good,
}

/// One cell of a table.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub text: String,
    /// The number, for Insert as sheet and the workbook export.
    pub value: Option<f64>,
    /// The decimals shown.
    pub decimals: usize,
    pub flag: Flag,
}

impl Cell {
    pub fn text(s: impl Into<String>) -> Self {
        Self {
            text: s.into(),
            value: None,
            decimals: 0,
            flag: Flag::None,
        }
    }

    pub fn blank() -> Self {
        Self::text("")
    }

    fn num(f: &Fmt, x: f64, decimals: usize) -> Self {
        Self {
            text: f.spss(x, decimals),
            value: x.is_finite().then_some(x),
            decimals,
            flag: Flag::None,
        }
    }

    fn int(n: usize) -> Self {
        Self {
            text: n.to_string(),
            value: Some(n as f64),
            decimals: 0,
            flag: Flag::None,
        }
    }

    /// A Sig. value (three decimals), marked significant below `alpha`.
    fn sig(f: &Fmt, p: f64, alpha: f64) -> Self {
        Self::num(f, p, 3).good(p < alpha)
    }

    /// Degrees of freedom: whole, or three decimals (Welch's).
    fn df(f: &Fmt, df: f64) -> Self {
        if df.is_finite() && (df - df.round()).abs() < 1e-9 {
            Self::int(df.round().max(0.0) as usize)
        } else {
            Self::num(f, df, 3)
        }
    }

    fn bad(mut self, cond: bool) -> Self {
        if cond && self.value.is_some() {
            self.flag = Flag::Bad;
        }
        self
    }

    fn good(mut self, cond: bool) -> Self {
        if cond && self.value.is_some() && self.flag == Flag::None {
            self.flag = Flag::Good;
        }
        self
    }

    /// A footnote mark after the text (`.200*`, `.612**`, `45.2ᵇ`).
    fn mark(mut self, mark: &str) -> Self {
        self.text.push_str(mark);
        self
    }
}

/// A column head; `span` columns wide.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub text: String,
    pub span: usize,
}

fn h(text: impl Into<String>) -> Head {
    Head {
        text: text.into(),
        span: 1,
    }
}

fn span(text: impl Into<String>, span: usize) -> Head {
    Head {
        text: text.into(),
        span,
    }
}

fn heads(texts: &[&str]) -> Vec<Head> {
    texts.iter().map(|t| h(*t)).collect()
}

/// One SPSS table.
#[derive(Clone, Debug, PartialEq)]
pub struct OutTable {
    pub title: String,
    /// Header rows, top to bottom; the last has one head per column.
    pub header: Vec<Vec<Head>>,
    pub rows: Vec<Vec<Cell>>,
    pub footnotes: Vec<String>,
    /// Leading label columns (left-aligned).
    pub stub: usize,
}

impl OutTable {
    fn new(title: impl Into<String>, stub: usize) -> Self {
        Self {
            title: title.into(),
            header: Vec::new(),
            rows: Vec::new(),
            footnotes: Vec::new(),
            stub,
        }
    }

    fn row(&mut self, cells: Vec<Cell>) {
        self.rows.push(cells);
    }

    /// The column count.
    pub fn cols(&self) -> usize {
        let head = self
            .header
            .iter()
            .map(|r| r.iter().map(|h| h.span.max(1)).sum::<usize>())
            .max()
            .unwrap_or(0);
        let body = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        head.max(body)
    }

    /// Whether column `j` holds words, not numbers (Valid, Diterima): it
    /// is left-aligned.
    pub fn words(&self, j: usize) -> bool {
        j < self.stub
            || (!self
                .rows
                .iter()
                .any(|r| r.get(j).is_some_and(|c| c.value.is_some()))
                && self
                    .rows
                    .iter()
                    .any(|r| r.get(j).is_some_and(|c| !c.text.is_empty())))
    }

    /// Each header row spread out to one text per column (a spanning
    /// head's text in its first column).
    pub fn header_grid(&self) -> Vec<Vec<String>> {
        let n = self.cols();
        self.header
            .iter()
            .map(|r| {
                let mut out = Vec::with_capacity(n);
                for head in r {
                    out.push(head.text.clone());
                    for _ in 1..head.span.max(1) {
                        out.push(String::new());
                    }
                }
                out.resize(n, String::new());
                out
            })
            .collect()
    }

    /// The table as tab-separated text (title, heads, rows, footnotes), the
    /// way spreadsheets copy cells.
    pub fn tsv(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.title);
        out.push('\n');
        for r in self.header_grid() {
            out.push_str(&r.join("\t"));
            out.push('\n');
        }
        for row in &self.rows {
            let cells: Vec<&str> = row.iter().map(|c| c.text.as_str()).collect();
            out.push_str(&cells.join("\t"));
            out.push('\n');
        }
        for f in &self.footnotes {
            out.push_str(f);
            out.push('\n');
        }
        out
    }
}

impl OutTable {
    /// The table as HTML (title, a real table with spanning heads and
    /// APA-style rules, footnotes): what Word, Google Docs and LibreOffice
    /// paste as a table.
    pub fn html(&self) -> String {
        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        };
        let n = self.cols();
        let font = "font-family:Calibri,Arial,sans-serif;font-size:10pt";
        let mut out = format!(
            "<p style=\"{font};font-weight:bold;margin:0 0 4pt 0\">{}</p>\n",
            esc(&self.title)
        );
        out.push_str(&format!(
            "<table style=\"border-collapse:collapse;{font};border-top:1px solid #000;border-bottom:1px solid #000\">\n"
        ));
        let last = self.header.len().saturating_sub(1);
        for (r, row) in self.header.iter().enumerate() {
            out.push_str("<tr>");
            let mut j = 0;
            for head in row {
                let span = head.span.max(1);
                let rule = if r == last || (span > 1 && !head.text.is_empty()) {
                    "border-bottom:1px solid #000;"
                } else {
                    ""
                };
                let align = if span == 1 && j < self.stub {
                    "left"
                } else {
                    "center"
                };
                out.push_str(&format!(
                    "<th colspan=\"{span}\" style=\"{rule}text-align:{align};padding:2pt 6pt;font-weight:bold\">{}</th>",
                    esc(&head.text)
                ));
                j += span;
            }
            if j < n {
                out.push_str(&format!(
                    "<th colspan=\"{}\" style=\"{}\"></th>",
                    n - j,
                    if r == last {
                        "border-bottom:1px solid #000"
                    } else {
                        ""
                    }
                ));
            }
            out.push_str("</tr>\n");
        }
        for row in &self.rows {
            out.push_str("<tr>");
            for j in 0..n {
                let text = row.get(j).map_or("", |c| c.text.as_str());
                let align = if self.words(j) { "left" } else { "right" };
                out.push_str(&format!(
                    "<td style=\"text-align:{align};padding:1pt 6pt;white-space:nowrap\">{}</td>",
                    esc(text)
                ));
            }
            out.push_str("</tr>\n");
        }
        out.push_str("</table>\n");
        for f in &self.footnotes {
            out.push_str(&format!(
                "<p style=\"{font};font-size:9pt;margin:2pt 0 0 0\">{}</p>\n",
                esc(f)
            ));
        }
        out
    }
}

/// Roughly how wide `s` is at the tables' font size.
pub fn text_w(s: &str) -> f32 {
    s.chars().count() as f32 * 7.2
}

/// Column widths for `table`: label columns as wide as their text (up to
/// 150 px, longer labels wrap), value columns as their values or their
/// head's longest word (heads wrap).
pub fn widths(table: &OutTable) -> Vec<f32> {
    let n = table.cols();
    let mut w = vec![0f32; n];
    for row in &table.rows {
        for (j, c) in row.iter().enumerate().take(n) {
            w[j] = w[j].max(text_w(&c.text));
        }
    }
    let leaf = table.header_grid();
    for (j, wj) in w.iter_mut().enumerate() {
        let head = leaf
            .last()
            .and_then(|r| r.get(j))
            .cloned()
            .unwrap_or_default();
        let word = head.split_whitespace().map(text_w).fold(0f32, f32::max);
        if j < table.stub {
            *wj = wj.max(word).clamp(40.0, 150.0) + 20.0;
        } else {
            *wj = wj.max(word).max(text_w(&head).min(64.0)).clamp(36.0, 170.0) + 20.0;
        }
    }
    // A head over several columns (or over one, above the last row) wider
    // than its columns widens them; it may wrap onto three lines.
    let last = table.header.len().saturating_sub(1);
    for row in &table.header[..last] {
        let mut j = 0;
        for head in row {
            let span = head.span.max(1);
            if !head.text.is_empty() && j + span <= n {
                let have: f32 = w[j..j + span].iter().sum();
                let word = head
                    .text
                    .split_whitespace()
                    .map(text_w)
                    .fold(0f32, f32::max);
                let need = word.max(text_w(&head.text) / 3.0).min(320.0) + 18.0;
                if need > have {
                    let extra = (need - have) / span as f32;
                    for x in &mut w[j..j + span] {
                        *x += extra;
                    }
                }
            }
            j += span;
        }
    }
    w
}

/// An interpretation line; `ok`: the test came out as hoped (an assumption
/// met, an item valid, an effect significant), `None` when neutral.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub text: String,
    pub ok: Option<bool>,
}

fn good(text: String) -> Finding {
    Finding {
        text,
        ok: Some(true),
    }
}

fn poor(text: String) -> Finding {
    Finding {
        text,
        ok: Some(false),
    }
}

fn plain(text: String) -> Finding {
    Finding { text, ok: None }
}

/// A hypothesis a test decides, for the report's conclusions.
#[derive(Clone, Debug, PartialEq)]
pub struct Hypothesis {
    pub statement: String,
    pub sig: f64,
    pub accepted: bool,
}

/// A line chart (scree plot, profile plot): categories along the x axis,
/// one line per series.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub title: String,
    pub x_title: String,
    pub y_title: String,
    pub categories: Vec<String>,
    pub series: Vec<(String, Vec<f64>)>,
}

/// One run as the output shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub title: String,
    pub tables: Vec<OutTable>,
    /// Plots, shown after the tables.
    pub charts: Vec<Chart>,
    pub findings: Vec<Finding>,
    pub hypotheses: Vec<Hypothesis>,
    /// The engine's warnings, in the output's language.
    pub notes: Vec<String>,
    /// Why the analysis couldn't run.
    pub error: Option<String>,
}

const SUP_A: &str = "ᵃ";
const SUP_B: &str = "ᵇ";
const SUP_C: &str = "ᶜ";
const SUP_D: &str = "ᵈ";

/// Run `run`'s outcome as tables and findings.
pub fn render(run: &Run, outcome: &Outcome, f: &Fmt) -> Rendered {
    let mut out = Rendered {
        title: f.t(run.kind.label()).to_owned(),
        tables: Vec::new(),
        charts: Vec::new(),
        findings: Vec::new(),
        hypotheses: Vec::new(),
        notes: Vec::new(),
        error: None,
    };
    let r = match outcome {
        Ok(r) => r,
        Err(e) => {
            out.error = Some(message(e, f));
            return out;
        }
    };
    let alpha = run.alpha();
    use AnalysisResult as R;
    match r {
        R::Descriptives(d) => descriptives(d, f, &mut out),
        R::Frequencies(d) => frequencies(d, f, &mut out),
        R::Validity(d) => validity(d, f, &mut out),
        R::Reliability(d) => reliability(d, f, &mut out),
        R::Correlation(d) => correlation(d, f, alpha, &mut out),
        R::Normality(d) => normality(d, f, alpha, &mut out),
        R::Regression(d) => regression(d, run.kind, run.show, f, alpha, &mut out),
        R::OneSampleT(d) => one_sample(d, f, alpha, &mut out),
        R::IndependentT(d) => independent(d, f, alpha, &mut out),
        R::PairedT(d) => paired(d, f, alpha, &mut out),
        R::Anova(d) => anova(d, f, alpha, &mut out),
        R::Crosstab(d) => crosstab(d, f, alpha, &mut out),
        R::MannWhitney(d) => mann_whitney(d, f, alpha, &mut out),
        R::Wilcoxon(d) => wilcoxon(d, f, alpha, &mut out),
        R::KruskalWallis(d) => kruskal(d, f, alpha, &mut out),
        R::Logistic(d) => more::logistic(d, f, alpha, &mut out),
        R::Factor(d) => more::factor(d, &run.analysis, f, alpha, &mut out),
        R::FactorialAnova(d) => more::factorial(d, f, alpha, &mut out),
        R::RepeatedAnova(d) => more::repeated(d, f, alpha, &mut out),
        R::Mediation(d) => more::mediation(d, f, alpha, &mut out),
        R::Moderation(d) => more::moderation(d, f, alpha, &mut out),
    }
    out.notes = r.notes().iter().map(|n| message(n, f)).collect();
    out
}

fn whole(x: f64) -> bool {
    x.is_finite() && (x - x.round()).abs() < 1e-9
}

fn descriptives(d: &kantor_stats::describe::DescriptivesResult, f: &Fmt, out: &mut Rendered) {
    let mut t = OutTable::new(f.t("Descriptive Statistics"), 1);
    let stat = f.t("Statistic");
    t.header = vec![
        vec![
            h(""),
            h("N"),
            h("Minimum"),
            h("Maximum"),
            h("Mean"),
            h("Std. Deviation"),
            span("Skewness", 2),
            span("Kurtosis", 2),
        ],
        vec![
            h(""),
            h(stat),
            h(stat),
            h(stat),
            h(stat),
            h(stat),
            h(stat),
            h("Std. Error"),
            h(stat),
            h("Std. Error"),
        ],
    ];
    for v in &d.variables {
        // Whole-number data (scores, Likert answers) shows as SPSS shows
        // an F8.0 variable; other data as an F8.2 one.
        let int = whole(v.minimum) && whole(v.maximum);
        let (mm, md, sd) = if int { (0, 2, 3) } else { (2, 4, 5) };
        t.row(vec![
            Cell::text(&v.variable),
            Cell::int(v.n),
            Cell::num(f, v.minimum, mm),
            Cell::num(f, v.maximum, mm),
            Cell::num(f, v.mean, md),
            Cell::num(f, v.sd, sd),
            Cell::num(f, v.skewness, 3),
            Cell::num(f, v.se_skewness, 3),
            Cell::num(f, v.kurtosis, 3),
            Cell::num(f, v.se_kurtosis, 3),
        ]);
        out.findings.push(plain(f.tf(
            "{}: mean {} (SD {}), from {} to {}, N = {}",
            &[
                &v.variable,
                &f.plain(v.mean, 2),
                &f.plain(v.sd, 2),
                &f.plain(v.minimum, mm),
                &f.plain(v.maximum, mm),
                &v.n,
            ],
        )));
    }
    t.row(vec![
        Cell::text("Valid N (listwise)"),
        Cell::int(d.valid_n_listwise),
    ]);
    out.tables.push(t);
}

fn frequencies(d: &kantor_stats::describe::FrequenciesResult, f: &Fmt, out: &mut Rendered) {
    for tab in &d.tables {
        let mut t = OutTable::new(&tab.variable, 2);
        t.header = vec![vec![
            h(""),
            h(""),
            h(f.t("Frequency")),
            h(f.t("Percent")),
            h(f.t("Valid Percent")),
            h(f.t("Cumulative Percent")),
        ]];
        for (i, row) in tab.rows.iter().enumerate() {
            t.row(vec![
                if i == 0 {
                    Cell::text(f.t("Valid"))
                } else {
                    Cell::blank()
                },
                Cell::text(&row.label),
                Cell::int(row.frequency),
                Cell::num(f, row.percent, 1),
                Cell::num(f, row.valid_percent, 1),
                Cell::num(f, row.cumulative_percent, 1),
            ]);
        }
        let total = tab.total.max(1) as f64;
        t.row(vec![
            Cell::blank(),
            Cell::text(f.t("Total")),
            Cell::int(tab.valid),
            Cell::num(f, 100.0 * tab.valid as f64 / total, 1),
            Cell::num(f, 100.0, 1),
            Cell::blank(),
        ]);
        if tab.missing > 0 {
            t.row(vec![
                Cell::text(f.t("Missing")),
                Cell::text(f.t("System")),
                Cell::int(tab.missing),
                Cell::num(f, 100.0 * tab.missing as f64 / total, 1),
                Cell::blank(),
                Cell::blank(),
            ]);
            t.row(vec![
                Cell::text(f.t("Total")),
                Cell::blank(),
                Cell::int(tab.total),
                Cell::num(f, 100.0, 1),
                Cell::blank(),
                Cell::blank(),
            ]);
        }
        if let Some(top) = tab.rows.iter().max_by_key(|r| r.frequency) {
            out.findings.push(plain(f.tf(
                "The largest group of {} is {}: {} of {} respondents ({}%)",
                &[
                    &tab.variable,
                    &top.label,
                    &top.frequency,
                    &tab.valid,
                    &f.pct(top.valid_percent),
                ],
            )));
        }
        out.tables.push(t);
    }
}

fn validity(d: &kantor_stats::reliability::ValidityResult, f: &Fmt, out: &mut Rendered) {
    let mut t = OutTable::new(f.t("Item Validity"), 1);
    let corrected = d.criterion == Criterion::Corrected;
    t.header = vec![vec![
        h(f.t("Item")),
        h(if corrected {
            "Corrected Item-Total Correlation"
        } else {
            f.t("r calculated")
        }),
        h(f.t("r table")),
        h("Sig. (2-tailed)"),
        h(f.t("Decision")),
    ]];
    let mut invalid = Vec::new();
    for i in &d.items {
        let r = if corrected { i.corrected_r } else { i.r };
        t.row(vec![
            Cell::text(&i.item),
            Cell::num(f, r, 3).bad(!i.valid),
            Cell::num(f, d.r_table, 3),
            Cell::num(f, i.sig, 3),
            {
                let mut c = Cell::text(if i.valid {
                    f.t("Valid")
                } else {
                    f.t("Not valid")
                });
                if !i.valid {
                    c.flag = Flag::Bad;
                }
                c
            },
        ]);
        if !i.valid {
            invalid.push((i.item.clone(), r));
        }
    }
    t.footnotes.push(f.tf(
        "r table: two-tailed, α = {}, df = N − 2 = {} (N = {})",
        &[&f.level(d.alpha), &d.df, &d.n],
    ));
    out.tables.push(t);
    let rt = f.plain(d.r_table, 3);
    if invalid.is_empty() {
        out.findings.push(good(f.tf(
            "All {} items are valid: every r calculated is above the r table ({})",
            &[&d.items.len(), &rt],
        )));
    } else {
        out.findings.push(poor(f.tf(
            "{} of {} items are valid",
            &[&(d.items.len() - invalid.len()), &d.items.len()],
        )));
        for (item, r) in invalid {
            out.findings.push(poor(f.tf(
                "{} is not valid: r calculated {} ≤ r table {}; leave it out and run the test again",
                &[&item, &f.plain(r, 3), &rt],
            )));
        }
    }
}

/// The usual reliability threshold (Ghozali); 0.70 is the stricter one.
const ALPHA_MIN: f64 = 0.6;
const ALPHA_STRICT: f64 = 0.7;

fn reliability(d: &kantor_stats::reliability::ReliabilityResult, f: &Fmt, out: &mut Rendered) {
    let mut s = OutTable::new(f.t("Reliability Statistics"), 0);
    s.header = vec![heads(&[
        "Cronbach's Alpha",
        "Cronbach's Alpha Based on Standardized Items",
        "N of Items",
    ])];
    s.row(vec![
        Cell::num(f, d.alpha, 3).bad(d.alpha < ALPHA_MIN),
        Cell::num(f, d.alpha_standardized, 3),
        Cell::int(d.items_count),
    ]);
    s.footnotes.push(f.tf(
        "{} valid cases, {} excluded (listwise deletion)",
        &[&d.n, &d.excluded],
    ));
    out.tables.push(s);
    let mut x = OutTable::new(f.t("Item-Total Statistics"), 1);
    x.header = vec![heads(&[
        "",
        "Scale Mean if Item Deleted",
        "Scale Variance if Item Deleted",
        "Corrected Item-Total Correlation",
        "Squared Multiple Correlation",
        "Cronbach's Alpha if Item Deleted",
    ])];
    for i in &d.item_total {
        x.row(vec![
            Cell::text(&i.item),
            Cell::num(f, i.scale_mean_if_deleted, 2),
            Cell::num(f, i.scale_variance_if_deleted, 3),
            Cell::num(f, i.corrected_item_total_r, 3).bad(i.corrected_item_total_r < 0.3),
            Cell::num(f, i.squared_multiple_r, 3),
            Cell::num(f, i.alpha_if_deleted, 3),
        ]);
    }
    out.tables.push(x);
    let a = f.plain(d.alpha, 3);
    if d.alpha >= ALPHA_MIN {
        out.findings.push(good(f.tf(
            "Cronbach's Alpha {} > {}: the items are reliable",
            &[&a, &f.plain(ALPHA_MIN, 2)],
        )));
        if d.alpha < ALPHA_STRICT {
            out.findings.push(plain(f.tf(
                "Some supervisors ask for the stricter {}; this alpha is below it",
                &[&f.plain(ALPHA_STRICT, 2)],
            )));
        }
    } else {
        out.findings.push(poor(f.tf(
            "Cronbach's Alpha {} < {}: the items are not reliable",
            &[&a, &f.plain(ALPHA_MIN, 2)],
        )));
    }
}

fn correlation(
    d: &kantor_stats::correlation::CorrelationResult,
    f: &Fmt,
    alpha: f64,
    out: &mut Rendered,
) {
    let mut t = OutTable::new(f.t("Correlations"), 2);
    let mut head = vec![h(""), h("")];
    head.extend(d.variables.iter().map(h));
    t.header = vec![head];
    let label = match d.method {
        Method::Pearson => "Pearson Correlation",
        Method::Spearman => "Correlation Coefficient",
    };
    let (mut two, mut one) = (false, false);
    for (i, v) in d.variables.iter().enumerate() {
        let mut r_row = vec![Cell::text(v), Cell::text(label)];
        let mut s_row = vec![Cell::blank(), Cell::text("Sig. (2-tailed)")];
        let mut n_row = vec![Cell::blank(), Cell::text("N")];
        let cells = d.r[i].iter().zip(&d.sig[i]).zip(&d.n[i]).enumerate();
        for (j, ((&r, &s), &n)) in cells {
            if i == j {
                r_row.push(Cell {
                    text: "1".into(),
                    value: Some(1.0),
                    decimals: 0,
                    flag: Flag::None,
                });
                s_row.push(Cell::blank());
            } else {
                let mark = if s < 0.01 {
                    two = true;
                    "**"
                } else if s < 0.05 {
                    one = true;
                    "*"
                } else {
                    ""
                };
                r_row.push(Cell::num(f, r, 3).mark(mark).good(s < alpha));
                s_row.push(Cell::num(f, s, 3));
            }
            n_row.push(Cell::int(n));
        }
        t.row(r_row);
        t.row(s_row);
        t.row(n_row);
    }
    if two {
        t.footnotes.push(
            f.t("**. Correlation is significant at the 0.01 level (2-tailed).")
                .into(),
        );
    }
    if one {
        t.footnotes.push(
            f.t("*. Correlation is significant at the 0.05 level (2-tailed).")
                .into(),
        );
    }
    out.tables.push(t);
    for (i, a) in d.variables.iter().enumerate() {
        for (j, b) in d.variables.iter().enumerate().skip(i + 1) {
            let (r, s) = (d.r[i][j], d.sig[i][j]);
            let args: [&dyn std::fmt::Display; 5] =
                [a, b, &f.plain(r, 3), &f.plain(s, 3), &f.level(alpha)];
            out.findings.push(if s < alpha {
                good(f.tf(
                    "{} and {} are significantly correlated: r = {}, Sig. {} < {}",
                    &args,
                ))
            } else {
                poor(f.tf(
                    "{} and {} are not significantly correlated: r = {}, Sig. {} > {}",
                    &args,
                ))
            });
        }
    }
}

/// The p value a normality decision reads: Shapiro–Wilk below 50 cases,
/// else Kolmogorov–Smirnov (Lilliefors), with the test's name.
fn normal_p(n: usize, ks: f64, sw: f64) -> (&'static str, f64) {
    if n < 50 && sw.is_finite() {
        ("Shapiro-Wilk", sw)
    } else {
        ("Kolmogorov-Smirnov", ks)
    }
}

fn normality(
    d: &kantor_stats::normality::NormalityResult,
    f: &Fmt,
    alpha: f64,
    out: &mut Rendered,
) {
    let grouped = d.tests.iter().any(|r| r.group.is_some());
    let stub = if grouped { 2 } else { 1 };
    let mut t = OutTable::new(f.t("Tests of Normality"), stub);
    let stat = f.t("Statistic");
    let mut top = vec![h("")];
    let mut bottom = vec![h("")];
    if grouped {
        top.push(h(""));
        bottom.push(h(""));
    }
    top.push(span(format!("Kolmogorov-Smirnov{SUP_A}"), 3));
    top.push(span("Shapiro-Wilk", 3));
    bottom.extend([h(stat), h("df"), h("Sig."), h(stat), h("df"), h("Sig.")]);
    t.header = vec![top, bottom];
    let mut lower = false;
    let mut last = String::new();
    for r in &d.tests {
        let mut row = Vec::new();
        row.push(Cell::text(if r.variable == last {
            String::new()
        } else {
            r.variable.clone()
        }));
        last = r.variable.clone();
        if grouped {
            row.push(Cell::text(r.group.clone().unwrap_or_default()));
        }
        let mut ks = Cell::num(f, r.ks.ks_sig, 3).bad(r.ks.ks_sig < alpha);
        if r.ks.ks_sig_lower_bound {
            lower = true;
            ks = ks.mark("*");
        }
        row.extend([
            Cell::num(f, r.ks.ks_statistic, 3),
            Cell::int(r.ks.ks_df),
            ks,
            Cell::num(f, r.sw_statistic, 3),
            Cell::int(r.sw_df),
            Cell::num(f, r.sw_sig, 3).bad(r.sw_sig < alpha),
        ]);
        t.row(row);
        let label = match &r.group {
            Some(g) => format!("{} ({g})", r.variable),
            None => r.variable.clone(),
        };
        let (test, p) = normal_p(r.n, r.ks.ks_sig, r.sw_sig);
        let args: [&dyn std::fmt::Display; 4] = [&label, &test, &f.plain(p, 3), &f.level(alpha)];
        out.findings.push(if p >= alpha {
            good(f.tf("{} is normally distributed: {} Sig. {} > {}", &args))
        } else {
            poor(f.tf("{} is not normally distributed: {} Sig. {} < {}", &args))
        });
    }
    if lower {
        t.footnotes.push(
            f.t("*. This is a lower bound of the true significance.")
                .into(),
        );
    }
    t.footnotes
        .push(f.t("a. Lilliefors Significance Correction").into());
    out.tables.push(t);
}

/// `(Constant), X1, X2`.
fn predictors_note(f: &Fmt, preds: &[String], mark: &str) -> String {
    let mut list = vec!["(Constant)".to_owned()];
    list.extend(preds.iter().cloned());
    format!("{mark}. {}", f.tf("Predictors: {}", &[&list.join(", ")]))
}

fn dependent_note(f: &Fmt, dep: &str, mark: &str) -> String {
    format!("{mark}. {}", f.tf("Dependent Variable: {}", &[&dep]))
}

/// `Y = 2.345 + 0.312 X1 − 0.215 X2`.
fn equation(g: &kantor_stats::regression::RegressionResult, f: &Fmt) -> String {
    let mut s = format!("{} = ", g.dependent);
    for (i, c) in g.coefficients.iter().enumerate() {
        let b = c.b;
        let v = f.plain(b.abs(), 3);
        if i == 0 {
            s.push_str(&if b < 0.0 { format!("−{v}") } else { v });
        } else {
            s.push_str(if b < 0.0 { " − " } else { " + " });
            s.push_str(&format!("{v} {}", c.term));
        }
    }
    s
}

fn regression(
    g: &kantor_stats::regression::RegressionResult,
    kind: Kind,
    show: Show,
    f: &Fmt,
    alpha: f64,
    out: &mut Rendered,
) {
    let only_assumptions = kind == Kind::ClassicalAssumptions;
    let show = if only_assumptions {
        Show::default()
    } else {
        show
    };
    let dep = &g.dependent;
    let preds = &g.predictors;
    let level = f.level(alpha);
    let terms: Vec<&kantor_stats::regression::Coefficient> = g
        .coefficients
        .iter()
        .filter(|c| c.term != "(Constant)")
        .collect();

    // Model Summary (with Durbin–Watson).
    let mut summary = None;
    if !only_assumptions || show.durbin_watson {
        let title = if only_assumptions {
            f.t("Autocorrelation Test: Model Summary")
        } else {
            f.t("Model Summary")
        };
        let mut s = OutTable::new(format!("{title}{SUP_B}"), 1);
        let mut head = vec![
            h("Model"),
            h("R"),
            h("R Square"),
            h("Adjusted R Square"),
            h("Std. Error of the Estimate"),
        ];
        if show.durbin_watson {
            head.push(h("Durbin-Watson"));
        }
        s.header = vec![head];
        let mut row = vec![
            Cell::text("1"),
            Cell::num(f, g.summary.r, 3).mark(SUP_A),
            Cell::num(f, g.summary.r_square, 3),
            Cell::num(f, g.summary.adjusted_r_square, 3),
            Cell::num(f, g.summary.se_estimate, 5),
        ];
        if show.durbin_watson {
            let t = &g.durbin_watson_test;
            let dw = t.d;
            row.push(Cell::num(f, dw, 3).bad(dw < t.lower || dw > 4.0 - t.lower));
        }
        s.row(row);
        s.footnotes.push(predictors_note(f, preds, "a"));
        s.footnotes.push(dependent_note(f, dep, "b"));
        summary = Some(s);
    }
    // The regression shows the Model Summary first; the assumption tests
    // put Durbin–Watson last, in a thesis' order.
    if !only_assumptions && let Some(s) = summary.take() {
        out.tables.push(s);
    }
    let findings_from = out.findings.len();

    if !only_assumptions {
        // ANOVA (F test).
        let a = &g.anova;
        let mut x = OutTable::new(format!("ANOVA{SUP_A}"), 2);
        x.header = vec![heads(&[
            "Model",
            "",
            "Sum of Squares",
            "df",
            "Mean Square",
            "F",
            "Sig.",
        ])];
        x.row(vec![
            Cell::text("1"),
            Cell::text("Regression"),
            Cell::num(f, a.regression_ss, 3),
            Cell::int(a.regression_df),
            Cell::num(f, a.regression_ms, 3),
            Cell::num(f, a.f, 3),
            Cell::sig(f, a.sig, alpha).mark(SUP_B),
        ]);
        x.row(vec![
            Cell::blank(),
            Cell::text("Residual"),
            Cell::num(f, a.residual_ss, 3),
            Cell::int(a.residual_df),
            Cell::num(f, a.residual_ms, 3),
            Cell::blank(),
            Cell::blank(),
        ]);
        x.row(vec![
            Cell::blank(),
            Cell::text("Total"),
            Cell::num(f, a.total_ss, 3),
            Cell::int(a.total_df),
            Cell::blank(),
            Cell::blank(),
            Cell::blank(),
        ]);
        x.footnotes.push(dependent_note(f, dep, "a"));
        x.footnotes.push(predictors_note(f, preds, "b"));
        out.tables.push(x);

        // Coefficients (t tests), with collinearity statistics.
        let mut c = OutTable::new(format!("{}{SUP_A}", f.t("Coefficients")), 2);
        let mut top = vec![
            h("Model"),
            h(""),
            span("Unstandardized Coefficients", 2),
            span("Standardized Coefficients", 1),
            h(""),
            h(""),
        ];
        let mut bottom = heads(&["", "", "B", "Std. Error", "Beta", "t", "Sig."]);
        if show.vif {
            top.push(span("Collinearity Statistics", 2));
            bottom.extend([h("Tolerance"), h("VIF")]);
        }
        c.header = vec![top, bottom];
        for (i, k) in g.coefficients.iter().enumerate() {
            let constant = k.term == "(Constant)";
            let mut row = vec![
                Cell::text(if i == 0 { "1" } else { "" }),
                Cell::text(&k.term),
                Cell::num(f, k.b, 3),
                Cell::num(f, k.se, 3),
                if constant {
                    Cell::blank()
                } else {
                    Cell::num(f, k.beta, 3)
                },
                Cell::num(f, k.t, 3),
                if constant {
                    Cell::num(f, k.sig, 3)
                } else {
                    Cell::sig(f, k.sig, alpha)
                },
            ];
            if show.vif {
                if constant {
                    row.extend([Cell::blank(), Cell::blank()]);
                } else {
                    row.push(Cell::num(f, k.tolerance, 3).bad(k.tolerance <= 0.1));
                    row.push(Cell::num(f, k.vif, 3).bad(k.vif >= 10.0));
                }
            }
            c.row(row);
        }
        c.footnotes.push(dependent_note(f, dep, "a"));
        for e in &g.excluded {
            c.footnotes.push(f.tf(
                "{} was left out: tolerance {} (a linear combination of the other predictors)",
                &[&e.variable, &f.plain(e.tolerance, 4)],
            ));
        }
        out.tables.push(c);
    }

    // Residual normality: One-Sample Kolmogorov–Smirnov.
    if show.normality
        && let Some(n) = &g.residual_normality
    {
        let mut x = OutTable::new(f.t("Normality Test: One-Sample Kolmogorov-Smirnov Test"), 2);
        x.header = vec![heads(&["", "", "Unstandardized Residual"])];
        let sig_mark = if n.ks.ks_sig_lower_bound {
            format!("{SUP_C},{SUP_D}")
        } else {
            SUP_C.to_owned()
        };
        x.row(vec![Cell::text("N"), Cell::blank(), Cell::int(n.n)]);
        x.row(vec![
            Cell::text(format!("Normal Parameters{SUP_A},{SUP_B}")),
            Cell::text("Mean"),
            Cell::num(f, n.mean, 7),
        ]);
        x.row(vec![
            Cell::blank(),
            Cell::text("Std. Deviation"),
            Cell::num(f, n.sd, 8),
        ]);
        x.row(vec![
            Cell::text("Most Extreme Differences"),
            Cell::text("Absolute"),
            Cell::num(f, n.ks.ks_statistic, 3),
        ]);
        x.row(vec![
            Cell::blank(),
            Cell::text("Positive"),
            Cell::num(f, n.ks.ks_positive, 3),
        ]);
        x.row(vec![
            Cell::blank(),
            Cell::text("Negative"),
            Cell::num(f, -n.ks.ks_negative.abs(), 3),
        ]);
        x.row(vec![
            Cell::text("Test Statistic"),
            Cell::blank(),
            Cell::num(f, n.ks.ks_statistic, 3),
        ]);
        x.row(vec![
            Cell::text("Asymp. Sig. (2-tailed)"),
            Cell::blank(),
            Cell::num(f, n.ks.ks_sig, 3)
                .bad(n.ks.ks_sig < alpha)
                .mark(&sig_mark),
        ]);
        x.row(vec![
            Cell::text("Kolmogorov-Smirnov Z"),
            Cell::blank(),
            Cell::num(f, n.ks.ks_z, 3),
        ]);
        x.row(vec![
            Cell::text(f.t("Asymp. Sig. without Lilliefors (SPSS ≤ 20)")),
            Cell::blank(),
            Cell::num(f, n.ks.ks_asymp_sig, 3),
        ]);
        x.footnotes
            .push(f.t("a. Test distribution is Normal.").into());
        x.footnotes.push(f.t("b. Calculated from data.").into());
        x.footnotes
            .push(f.t("c. Lilliefors Significance Correction.").into());
        if n.ks.ks_sig_lower_bound {
            x.footnotes.push(
                f.t("d. This is a lower bound of the true significance.")
                    .into(),
            );
        }
        out.tables.push(x);
        let p = f.plain(n.ks.ks_sig, 3);
        out.findings.push(if n.ks.ks_sig >= alpha {
            good(f.tf(
                "Normality: the residuals are normally distributed because Sig. {} > {}",
                &[&p, &level],
            ))
        } else {
            poor(f.tf(
                "Normality: the residuals are not normally distributed because Sig. {} < {}",
                &[&p, &level],
            ))
        });
    }

    // Multicollinearity.
    if show.vif {
        if only_assumptions {
            let mut x = OutTable::new(
                format!("{}{SUP_A}", f.t("Multicollinearity Test: Coefficients")),
                2,
            );
            x.header = vec![
                vec![h("Model"), h(""), span("Collinearity Statistics", 2)],
                heads(&["", "", "Tolerance", "VIF"]),
            ];
            for (i, k) in terms.iter().enumerate() {
                x.row(vec![
                    Cell::text(if i == 0 { "1" } else { "" }),
                    Cell::text(&k.term),
                    Cell::num(f, k.tolerance, 3).bad(k.tolerance <= 0.1),
                    Cell::num(f, k.vif, 3).bad(k.vif >= 10.0),
                ]);
            }
            x.footnotes.push(dependent_note(f, dep, "a"));
            out.tables.push(x);
        }
        for k in &terms {
            let args: [&dyn std::fmt::Display; 3] =
                [&k.term, &f.plain(k.tolerance, 3), &f.plain(k.vif, 3)];
            out.findings.push(if k.tolerance > 0.1 && k.vif < 10.0 {
                good(f.tf(
                    "Multicollinearity: {} has Tolerance {} > 0.10 and VIF {} < 10, so there is no multicollinearity",
                    &args,
                ))
            } else {
                poor(f.tf(
                    "Multicollinearity: {} has Tolerance {} and VIF {} past the limits (0.10 and 10): multicollinearity",
                    &args,
                ))
            });
        }
    }

    // Heteroscedasticity: Glejser.
    if show.glejser
        && let Some(gl) = &g.glejser
    {
        let mut x = OutTable::new(
            format!(
                "{}{SUP_A}",
                f.t("Heteroscedasticity Test (Glejser): Coefficients")
            ),
            2,
        );
        x.header = vec![
            vec![
                h("Model"),
                h(""),
                span("Unstandardized Coefficients", 2),
                h(""),
                h(""),
            ],
            heads(&["", "", "B", "Std. Error", "t", "Sig."]),
        ];
        for (i, k) in gl.coefficients.iter().enumerate() {
            let constant = k.term == "(Constant)";
            x.row(vec![
                Cell::text(if i == 0 { "1" } else { "" }),
                Cell::text(&k.term),
                Cell::num(f, k.b, 3),
                Cell::num(f, k.se, 3),
                Cell::num(f, k.t, 3),
                if constant {
                    Cell::num(f, k.sig, 3)
                } else {
                    Cell::num(f, k.sig, 3).bad(k.sig < alpha)
                },
            ]);
        }
        x.footnotes.push(dependent_note(f, "ABS_RES", "a"));
        out.tables.push(x);
        for k in gl.coefficients.iter().filter(|c| c.term != "(Constant)") {
            let args: [&dyn std::fmt::Display; 3] = [&k.term, &f.plain(k.sig, 3), &level];
            out.findings.push(if k.sig >= alpha {
                good(f.tf(
                    "Heteroscedasticity: {} has Sig. {} > {}, so there is no heteroscedasticity",
                    &args,
                ))
            } else {
                poor(f.tf(
                    "Heteroscedasticity: {} has Sig. {} < {}: heteroscedasticity",
                    &args,
                ))
            });
        }
    }

    if let Some(s) = summary.take() {
        out.tables.push(s);
    }

    // Autocorrelation: Durbin–Watson against the dL / dU bounds and its
    // exact significance.
    if show.durbin_watson {
        let t = &g.durbin_watson_test;
        let dw = t.d;
        let (dl, du) = (t.lower, t.upper);
        let mut x = OutTable::new(f.t("Autocorrelation Test: Durbin-Watson"), 0);
        x.header = vec![heads(&[
            "n",
            "k",
            "Durbin-Watson",
            "dL",
            "dU",
            "4 - dU",
            "4 - dL",
            "Sig.",
        ])];
        let positive = dw < dl;
        let negative = dw > 4.0 - dl;
        x.row(vec![
            Cell::int(t.n),
            Cell::int(t.k.saturating_sub(1)),
            Cell::num(f, dw, 3).bad(positive || negative),
            Cell::num(f, dl, 3),
            Cell::num(f, du, 3),
            Cell::num(f, 4.0 - du, 3),
            Cell::num(f, 4.0 - dl, 3),
            Cell::num(f, t.sig, 3).bad(t.sig < alpha),
        ]);
        x.footnotes.push(f.tf(
            "dL and dU: the Durbin-Watson table's bounds at the {} level (one-sided) for n cases and k independent variables.",
            &[&level],
        ));
        x.footnotes.push(if t.method == "exact" {
            f.t("Sig.: exact probability of a Durbin-Watson statistic this low without autocorrelation (Imhof's method).")
                .to_owned()
        } else {
            f.t("Sig.: probability of a Durbin-Watson statistic this low without autocorrelation (normal approximation, 100 cases or more).")
                .to_owned()
        });
        out.tables.push(x);
        let args: [&dyn std::fmt::Display; 6] = [
            &f.plain(dw, 3),
            &f.plain(dl, 3),
            &f.plain(du, 3),
            &f.plain(4.0 - du, 3),
            &f.plain(4.0 - dl, 3),
            &f.plain(t.sig, 3),
        ];
        out.findings.push(if positive {
            poor(f.tf(
                "Autocorrelation: Durbin-Watson {} is below dL = {} (dU = {}, 4 − dU = {}, 4 − dL = {}): positive autocorrelation (exact Sig. {})",
                &args,
            ))
        } else if negative {
            poor(f.tf(
                "Autocorrelation: Durbin-Watson {} is above 4 − dL (dL = {}, dU = {}, 4 − dU = {}, 4 − dL = {}): negative autocorrelation (exact Sig. {})",
                &args,
            ))
        } else if dw > du && dw < 4.0 - du {
            good(f.tf(
                "Autocorrelation: Durbin-Watson {} lies between dU and 4 − dU (dL = {}, dU = {}, 4 − dU = {}, 4 − dL = {}), so there is no autocorrelation (exact Sig. {})",
                &args,
            ))
        } else if t.sig >= alpha {
            good(f.tf(
                "Autocorrelation: Durbin-Watson {} falls in the table's inconclusive zone (dL = {}, dU = {}, 4 − dU = {}, 4 − dL = {}); its exact Sig. {} is above the significance level, so there is no autocorrelation",
                &args,
            ))
        } else {
            poor(f.tf(
                "Autocorrelation: Durbin-Watson {} falls in the table's inconclusive zone (dL = {}, dU = {}, 4 − dU = {}, 4 − dL = {}); its exact Sig. {} is below the significance level: autocorrelation",
                &args,
            ))
        });
    }

    if only_assumptions {
        return;
    }
    // The regression's own findings come before its assumption tests'.
    let assumptions = out.findings.len() - findings_from;
    out.findings
        .push(plain(f.tf("Regression equation: {}", &[&equation(g, f)])));
    let a = &g.anova;
    let together = f.and_list(preds);
    let fargs: [&dyn std::fmt::Display; 5] =
        [&f.plain(a.f, 3), &f.plain(a.sig, 3), &level, &together, dep];
    out.findings.push(if a.sig < alpha {
        good(f.tf(
            "F test: F = {}, Sig. {} < {}: {} together have a significant effect on {}",
            &fargs,
        ))
    } else {
        poor(f.tf(
            "F test: F = {}, Sig. {} > {}: {} together have no significant effect on {}",
            &fargs,
        ))
    });
    for k in &terms {
        let direction = if k.b < 0.0 {
            f.t("negative")
        } else {
            f.t("positive")
        };
        let p = f.plain(k.sig, 3);
        let t = f.plain(k.t, 3);
        out.findings.push(if k.sig < alpha {
            good(f.tf(
                "t test: {} has a significant {} effect on {} (t = {}, Sig. {} < {})",
                &[&k.term, &direction, dep, &t, &p, &level],
            ))
        } else {
            poor(f.tf(
                "t test: {} has no significant effect on {} (t = {}, Sig. {} > {})",
                &[&k.term, dep, &t, &p, &level],
            ))
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf("{} has a significant effect on {}", &[&k.term, dep]),
            sig: k.sig,
            accepted: k.sig < alpha,
        });
    }
    if preds.len() > 1 {
        out.hypotheses.push(Hypothesis {
            statement: f.tf(
                "{} together have a significant effect on {}",
                &[&together, dep],
            ),
            sig: a.sig,
            accepted: a.sig < alpha,
        });
    }
    out.findings.push(plain(f.tf(
        "Coefficient of determination: R Square = {}, so {} explain {}% of the variance of {} (Adjusted R Square {})",
        &[
            &f.plain(g.summary.r_square, 3),
            &together,
            &f.pct(g.summary.r_square * 100.0),
            dep,
            &f.plain(g.summary.adjusted_r_square, 3),
        ],
    )));
    let own = out.findings.len() - findings_from - assumptions;
    out.findings[findings_from..].rotate_right(own);
}

fn ci_head(f: &Fmt, alpha: f64) -> String {
    f.tf(
        "{}% Confidence Interval of the Difference",
        &[&f.level((1.0 - alpha) * 100.0)],
    )
}

fn one_sample(d: &kantor_stats::compare::OneSampleResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let mut s = OutTable::new(f.t("One-Sample Statistics"), 1);
    s.header = vec![heads(&[
        "",
        "N",
        "Mean",
        "Std. Deviation",
        "Std. Error Mean",
    ])];
    for r in &d.tests {
        s.row(vec![
            Cell::text(&r.variable),
            Cell::int(r.stats.n),
            Cell::num(f, r.stats.mean, 2),
            Cell::num(f, r.stats.sd, 3),
            Cell::num(f, r.stats.se_mean, 3),
        ]);
    }
    out.tables.push(s);
    let mut t = OutTable::new(f.t("One-Sample Test"), 1);
    t.header = vec![
        vec![
            h(""),
            span(f.tf("Test Value = {}", &[&f.level(d.test_value)]), 6),
        ],
        vec![
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            span(ci_head(f, alpha), 2),
        ],
        heads(&[
            "",
            "t",
            "df",
            "Sig. (2-tailed)",
            "Mean Difference",
            "Lower",
            "Upper",
        ]),
    ];
    for r in &d.tests {
        let x = &r.test;
        t.row(vec![
            Cell::text(&r.variable),
            Cell::num(f, x.t, 3),
            Cell::df(f, x.df),
            Cell::sig(f, x.sig, alpha),
            Cell::num(f, x.mean_difference, 3),
            Cell::num(f, x.ci_lower, 3),
            Cell::num(f, x.ci_upper, 3),
        ]);
        let args: [&dyn std::fmt::Display; 6] = [
            &r.variable,
            &f.plain(r.stats.mean, 2),
            &f.level(d.test_value),
            &f.plain(x.t, 3),
            &f.plain(x.sig, 3),
            &f.level(alpha),
        ];
        out.findings.push(if x.sig < alpha {
            good(f.tf(
                "{}: the mean {} differs significantly from {} (t = {}, Sig. {} < {})",
                &args,
            ))
        } else {
            poor(f.tf(
                "{}: the mean {} does not differ significantly from {} (t = {}, Sig. {} > {})",
                &args,
            ))
        });
    }
    out.tables.push(t);
}

fn independent(
    d: &kantor_stats::compare::IndependentResult,
    f: &Fmt,
    alpha: f64,
    out: &mut Rendered,
) {
    let mut s = OutTable::new(f.t("Group Statistics"), 2);
    s.header = vec![vec![
        h(""),
        h(&d.group),
        h("N"),
        h("Mean"),
        h("Std. Deviation"),
        h("Std. Error Mean"),
    ]];
    for r in &d.tests {
        for (i, g) in r.group_statistics.iter().enumerate() {
            s.row(vec![
                Cell::text(if i == 0 { r.variable.as_str() } else { "" }),
                Cell::text(&g.group),
                Cell::int(g.n),
                Cell::num(f, g.mean, 2),
                Cell::num(f, g.sd, 3),
                Cell::num(f, g.se_mean, 3),
            ]);
        }
    }
    out.tables.push(s);
    let mut t = OutTable::new(f.t("Independent Samples Test"), 2);
    t.header = vec![
        vec![
            h(""),
            h(""),
            span("Levene's Test for Equality of Variances", 2),
            span("t-test for Equality of Means", 7),
        ],
        vec![
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            span(ci_head(f, alpha), 2),
        ],
        heads(&[
            "",
            "",
            "F",
            "Sig.",
            "t",
            "df",
            "Sig. (2-tailed)",
            "Mean Difference",
            "Std. Error Difference",
            "Lower",
            "Upper",
        ]),
    ];
    let level = f.level(alpha);
    for r in &d.tests {
        let equal = r.levene.sig >= alpha;
        let row = |x: &kantor_stats::compare::TRow, first: bool, read: bool| {
            let mut cells = vec![
                Cell::text(if first { r.variable.as_str() } else { "" }),
                Cell::text(if first {
                    f.t("Equal variances assumed")
                } else {
                    f.t("Equal variances not assumed")
                }),
            ];
            if first {
                cells.push(Cell::num(f, r.levene.f, 3));
                cells.push(Cell::num(f, r.levene.sig, 3));
            } else {
                cells.push(Cell::blank());
                cells.push(Cell::blank());
            }
            let sig = if read {
                Cell::sig(f, x.sig, alpha)
            } else {
                Cell::num(f, x.sig, 3)
            };
            cells.extend([
                Cell::num(f, x.t, 3),
                Cell::df(f, x.df),
                sig,
                Cell::num(f, x.mean_difference, 3),
                Cell::num(f, x.se_difference, 3),
                Cell::num(f, x.ci_lower, 3),
                Cell::num(f, x.ci_upper, 3),
            ]);
            cells
        };
        t.row(row(&r.equal_variances, true, equal));
        t.row(row(&r.unequal_variances, false, !equal));
        let lp = f.plain(r.levene.sig, 3);
        out.findings.push(plain(if equal {
            f.tf(
                "{}: Levene's test Sig. {} > {}, so the variances are equal: read the row \"Equal variances assumed\"",
                &[&r.variable, &lp, &level],
            )
        } else {
            f.tf(
                "{}: Levene's test Sig. {} < {}, so the variances differ: read the row \"Equal variances not assumed\"",
                &[&r.variable, &lp, &level],
            )
        }));
        let x = if equal {
            &r.equal_variances
        } else {
            &r.unequal_variances
        };
        let [a, b] = &r.group_statistics;
        let args: [&dyn std::fmt::Display; 7] = [
            &r.variable,
            &a.group,
            &f.plain(a.mean, 2),
            &b.group,
            &f.plain(b.mean, 2),
            &f.plain(x.sig, 3),
            &level,
        ];
        out.findings.push(if x.sig < alpha {
            good(f.tf(
                "There is a significant difference in {} between {} (mean {}) and {} (mean {}): Sig. (2-tailed) {} < {}",
                &args,
            ))
        } else {
            poor(f.tf(
                "There is no significant difference in {} between {} (mean {}) and {} (mean {}): Sig. (2-tailed) {} > {}",
                &args,
            ))
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf(
                "There is a difference in {} between {} and {}",
                &[&r.variable, &a.group, &b.group],
            ),
            sig: x.sig,
            accepted: x.sig < alpha,
        });
    }
    out.tables.push(t);
}

fn paired(d: &kantor_stats::compare::PairedResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let mut s = OutTable::new(f.t("Paired Samples Statistics"), 2);
    s.header = vec![heads(&[
        "",
        "",
        "Mean",
        "N",
        "Std. Deviation",
        "Std. Error Mean",
    ])];
    let mut c = OutTable::new(f.t("Paired Samples Correlations"), 2);
    c.header = vec![heads(&["", "", "N", "Correlation", "Sig."])];
    let mut t = OutTable::new(f.t("Paired Samples Test"), 2);
    t.header = vec![
        vec![
            h(""),
            h(""),
            span("Paired Differences", 5),
            h(""),
            h(""),
            h(""),
        ],
        vec![
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            span(ci_head(f, alpha), 2),
            h(""),
            h(""),
            h(""),
        ],
        heads(&[
            "",
            "",
            "Mean",
            "Std. Deviation",
            "Std. Error Mean",
            "Lower",
            "Upper",
            "t",
            "df",
            "Sig. (2-tailed)",
        ]),
    ];
    let level = f.level(alpha);
    for (k, r) in d.tests.iter().enumerate() {
        let pair = f.tf("Pair {}", &[&(k + 1)]);
        for (i, g) in [&r.first, &r.second].into_iter().enumerate() {
            s.row(vec![
                Cell::text(if i == 0 { pair.as_str() } else { "" }),
                Cell::text(&g.group),
                Cell::num(f, g.mean, 2),
                Cell::int(g.n),
                Cell::num(f, g.sd, 3),
                Cell::num(f, g.se_mean, 3),
            ]);
        }
        c.row(vec![
            Cell::text(&pair),
            Cell::text(format!("{} & {}", r.first.group, r.second.group)),
            Cell::int(r.n),
            Cell::num(f, r.correlation, 3),
            Cell::num(f, r.correlation_sig, 3),
        ]);
        let x = &r.test;
        t.row(vec![
            Cell::text(&pair),
            Cell::text(format!("{} - {}", r.first.group, r.second.group)),
            Cell::num(f, r.mean, 3),
            Cell::num(f, r.sd, 3),
            Cell::num(f, r.se_mean, 3),
            Cell::num(f, x.ci_lower, 3),
            Cell::num(f, x.ci_upper, 3),
            Cell::num(f, x.t, 3),
            Cell::df(f, x.df),
            Cell::sig(f, x.sig, alpha),
        ]);
        let args: [&dyn std::fmt::Display; 7] = [
            &r.first.group,
            &f.plain(r.first.mean, 2),
            &r.second.group,
            &f.plain(r.second.mean, 2),
            &f.plain(x.t, 3),
            &f.plain(x.sig, 3),
            &level,
        ];
        out.findings.push(if x.sig < alpha {
            good(f.tf(
                "{} (mean {}) and {} (mean {}) differ significantly (t = {}, Sig. (2-tailed) {} < {})",
                &args,
            ))
        } else {
            poor(f.tf(
                "{} (mean {}) and {} (mean {}) do not differ significantly (t = {}, Sig. (2-tailed) {} > {})",
                &args,
            ))
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf(
                "There is a difference between {} and {}",
                &[&r.first.group, &r.second.group],
            ),
            sig: x.sig,
            accepted: x.sig < alpha,
        });
    }
    out.tables.push(s);
    out.tables.push(c);
    out.tables.push(t);
}

fn anova(d: &kantor_stats::compare::AnovaResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let level = f.level(alpha);
    let ci = f.tf(
        "{}% Confidence Interval for Mean",
        &[&f.level((1.0 - alpha) * 100.0)],
    );
    let mut desc = OutTable::new(f.t("Descriptives"), 2);
    desc.header = vec![
        vec![
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            span(ci, 2),
            h(""),
            h(""),
        ],
        heads(&[
            "",
            "",
            "N",
            "Mean",
            "Std. Deviation",
            "Std. Error",
            "Lower Bound",
            "Upper Bound",
            "Minimum",
            "Maximum",
        ]),
    ];
    let mut hom = OutTable::new(f.t("Test of Homogeneity of Variances"), 2);
    hom.header = vec![heads(&["", "", "Levene Statistic", "df1", "df2", "Sig."])];
    let mut tab = OutTable::new("ANOVA", 2);
    tab.header = vec![heads(&[
        "",
        "",
        "Sum of Squares",
        "df",
        "Mean Square",
        "F",
        "Sig.",
    ])];
    let mut tukey = OutTable::new(f.t("Multiple Comparisons (Tukey HSD)"), 3);
    tukey.header = vec![
        vec![
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            span(
                f.tf(
                    "{}% Confidence Interval",
                    &[&f.level((1.0 - alpha) * 100.0)],
                ),
                2,
            ),
        ],
        vec![
            h(f.t("Dependent Variable")),
            h(format!("(I) {}", d.group)),
            h(format!("(J) {}", d.group)),
            h("Mean Difference (I-J)"),
            h("Std. Error"),
            h("Sig."),
            h("Lower Bound"),
            h("Upper Bound"),
        ],
    ];
    let mut any_tukey = false;
    for r in &d.tests {
        for (i, g) in r.descriptives.iter().enumerate() {
            let total = g.group == "Total";
            desc.row(vec![
                Cell::text(if i == 0 { r.variable.as_str() } else { "" }),
                Cell::text(if total {
                    f.t("Total").to_owned()
                } else {
                    g.group.clone()
                }),
                Cell::int(g.n),
                Cell::num(f, g.mean, 2),
                Cell::num(f, g.sd, 3),
                Cell::num(f, g.se, 3),
                Cell::num(f, g.ci_lower, 3),
                Cell::num(f, g.ci_upper, 3),
                Cell::num(f, g.minimum, 2),
                Cell::num(f, g.maximum, 2),
            ]);
        }
        for (i, (label, l)) in [
            ("Based on Mean", &r.levene),
            ("Based on Median", &r.levene_median),
        ]
        .into_iter()
        .enumerate()
        {
            hom.row(vec![
                Cell::text(if i == 0 { r.variable.as_str() } else { "" }),
                Cell::text(label),
                Cell::num(f, l.f, 3),
                Cell::int(l.df1),
                Cell::int(l.df2),
                Cell::num(f, l.sig, 3).bad(i == 0 && l.sig < alpha),
            ]);
        }
        tab.row(vec![
            Cell::text(&r.variable),
            Cell::text("Between Groups"),
            Cell::num(f, r.between_ss, 3),
            Cell::int(r.between_df),
            Cell::num(f, r.between_ms, 3),
            Cell::num(f, r.f, 3),
            Cell::sig(f, r.sig, alpha),
        ]);
        tab.row(vec![
            Cell::blank(),
            Cell::text("Within Groups"),
            Cell::num(f, r.within_ss, 3),
            Cell::int(r.within_df),
            Cell::num(f, r.within_ms, 3),
            Cell::blank(),
            Cell::blank(),
        ]);
        tab.row(vec![
            Cell::blank(),
            Cell::text("Total"),
            Cell::num(f, r.total_ss, 3),
            Cell::int(r.total_df),
            Cell::blank(),
            Cell::blank(),
            Cell::blank(),
        ]);
        let mut last_i = String::new();
        for (k, row) in r.tukey.iter().enumerate() {
            any_tukey = true;
            tukey.row(vec![
                Cell::text(if k == 0 { r.variable.as_str() } else { "" }),
                Cell::text(if row.group_i == last_i {
                    String::new()
                } else {
                    row.group_i.clone()
                }),
                Cell::text(&row.group_j),
                Cell::num(f, row.mean_difference, 3).mark(if row.sig < alpha { "*" } else { "" }),
                Cell::num(f, row.se, 3),
                Cell::sig(f, row.sig, alpha),
                Cell::num(f, row.ci_lower, 3),
                Cell::num(f, row.ci_upper, 3),
            ]);
            last_i = row.group_i.clone();
        }
        let groups = r.descriptives.iter().filter(|g| g.group != "Total").count();
        let lp = f.plain(r.levene.sig, 3);
        out.findings.push(plain(if r.levene.sig >= alpha {
            f.tf(
                "{}: Levene Sig. {} > {}, so the groups' variances are equal (homogeneous)",
                &[&r.variable, &lp, &level],
            )
        } else {
            f.tf(
                "{}: Levene Sig. {} < {}, so the groups' variances differ (not homogeneous)",
                &[&r.variable, &lp, &level],
            )
        }));
        let args: [&dyn std::fmt::Display; 6] = [
            &r.variable,
            &groups,
            &d.group,
            &f.plain(r.f, 3),
            &f.plain(r.sig, 3),
            &level,
        ];
        out.findings.push(if r.sig < alpha {
            good(f.tf(
                "{}: the means of the {} groups of {} differ significantly (F = {}, Sig. {} < {})",
                &args,
            ))
        } else {
            poor(f.tf(
                "{}: the means of the {} groups of {} do not differ significantly (F = {}, Sig. {} > {})",
                &args,
            ))
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf(
                "There is a difference in {} between the groups of {}",
                &[&r.variable, &d.group],
            ),
            sig: r.sig,
            accepted: r.sig < alpha,
        });
    }
    out.tables.push(desc);
    out.tables.push(hom);
    out.tables.push(tab);
    if any_tukey {
        tukey.footnotes.push(f.tf(
            "*. The mean difference is significant at the {} level.",
            &[&level],
        ));
        out.tables.push(tukey);
    }
}

fn crosstab(d: &kantor_stats::crosstab::CrosstabResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let k = d.column_categories.len();
    let mut t = OutTable::new(f.tf("{} * {} Crosstabulation", &[&d.row, &d.column]), 2);
    let mut top = vec![h(""), h(""), span(&d.column, k), h("")];
    if k == 0 {
        top.remove(2);
    }
    let mut bottom = vec![h(""), h("")];
    bottom.extend(d.column_categories.iter().map(h));
    bottom.push(h(f.t("Total")));
    t.header = vec![top, bottom];
    for (i, cat) in d.row_categories.iter().enumerate() {
        let mut row = vec![
            Cell::text(if i == 0 { d.row.as_str() } else { "" }),
            Cell::text(cat),
        ];
        row.extend(d.counts[i].iter().map(|&n| Cell::int(n)));
        row.push(Cell::int(d.row_totals[i]));
        t.row(row);
    }
    let mut total = vec![Cell::text(f.t("Total")), Cell::blank()];
    total.extend(d.column_totals.iter().map(|&n| Cell::int(n)));
    total.push(Cell::int(d.n));
    t.row(total);
    out.tables.push(t);

    let mut c = OutTable::new(f.t("Chi-Square Tests"), 1);
    c.header = vec![heads(&[
        "",
        "Value",
        "df",
        "Asymptotic Significance (2-sided)",
        "Exact Sig. (2-sided)",
        "Exact Sig. (1-sided)",
    ])];
    let chi = |label: &str, x: &kantor_stats::crosstab::ChiTest, mark: &str| {
        vec![
            Cell::text(label),
            Cell::num(f, x.value, 3).mark(mark),
            Cell::int(x.df),
            Cell::sig(f, x.sig, alpha),
            Cell::blank(),
            Cell::blank(),
        ]
    };
    c.row(chi("Pearson Chi-Square", &d.pearson, SUP_A));
    if let Some(cc) = &d.continuity_correction {
        c.row(chi(&format!("Continuity Correction{SUP_B}"), cc, ""));
    }
    c.row(chi("Likelihood Ratio", &d.likelihood_ratio, ""));
    if let Some(fi) = &d.fisher {
        c.row(vec![
            Cell::text("Fisher's Exact Test"),
            Cell::blank(),
            Cell::blank(),
            Cell::blank(),
            Cell::sig(f, fi.sig_two_sided, alpha),
            Cell::num(f, fi.sig_one_sided, 3),
        ]);
    }
    c.row(chi("Linear-by-Linear Association", &d.linear_by_linear, ""));
    c.row(vec![
        Cell::text("N of Valid Cases"),
        Cell::int(d.n),
        Cell::blank(),
        Cell::blank(),
        Cell::blank(),
        Cell::blank(),
    ]);
    c.footnotes.push(format!(
        "a. {}",
        f.tf(
            "{} cells ({}%) have expected count less than 5. The minimum expected count is {}.",
            &[
                &d.cells_expected_below_5,
                &f.pct(d.percent_expected_below_5),
                &f.plain(d.min_expected, 2),
            ],
        )
    ));
    if d.continuity_correction.is_some() {
        c.footnotes
            .push(f.t("b. Computed only for a 2x2 table").into());
    }
    // Exact significance is a 2 × 2 table's (Fisher): SPSS leaves the
    // columns out otherwise.
    if d.fisher.is_none() {
        for r in &mut c.header {
            r.truncate(4);
        }
        for r in &mut c.rows {
            r.truncate(4);
        }
    }
    out.tables.push(c);

    let mut m = OutTable::new(f.t("Symmetric Measures"), 2);
    m.header = vec![heads(&["", "", "Value", "Approximate Significance"])];
    let sig = d.pearson.sig;
    m.row(vec![
        Cell::text("Nominal by Nominal"),
        Cell::text("Phi"),
        Cell::num(f, d.phi, 3),
        Cell::num(f, sig, 3),
    ]);
    m.row(vec![
        Cell::blank(),
        Cell::text("Cramer's V"),
        Cell::num(f, d.cramers_v, 3),
        Cell::num(f, sig, 3),
    ]);
    m.row(vec![
        Cell::blank(),
        Cell::text("Contingency Coefficient"),
        Cell::num(f, d.contingency_coefficient, 3),
        Cell::num(f, sig, 3),
    ]);
    m.row(vec![
        Cell::text("N of Valid Cases"),
        Cell::blank(),
        Cell::int(d.n),
        Cell::blank(),
    ]);
    out.tables.push(m);

    let level = f.level(alpha);
    let args: [&dyn std::fmt::Display; 5] = [
        &d.row,
        &d.column,
        &f.plain(d.pearson.value, 3),
        &f.plain(sig, 3),
        &level,
    ];
    out.findings.push(if sig < alpha {
        good(f.tf(
            "There is a significant association between {} and {} (Pearson Chi-Square = {}, Sig. {} < {})",
            &args,
        ))
    } else {
        poor(f.tf(
            "There is no significant association between {} and {} (Pearson Chi-Square = {}, Sig. {} > {})",
            &args,
        ))
    });
    if d.percent_expected_below_5 > 20.0 {
        out.findings.push(poor(f.tf(
            "{}% of the cells have an expected count below 5 (more than 20%): read Fisher's exact test, or merge categories",
            &[&f.pct(d.percent_expected_below_5)],
        )));
    }
    out.hypotheses.push(Hypothesis {
        statement: f.tf(
            "There is an association between {} and {}",
            &[&d.row, &d.column],
        ),
        sig,
        accepted: sig < alpha,
    });
}

fn mann_whitney(
    d: &kantor_stats::nonparam::MannWhitneyResult,
    f: &Fmt,
    alpha: f64,
    out: &mut Rendered,
) {
    let mut r = OutTable::new(f.t("Ranks"), 2);
    r.header = vec![vec![
        h(""),
        h(&d.group),
        h("N"),
        h("Mean Rank"),
        h("Sum of Ranks"),
    ]];
    for x in &d.tests {
        for (i, g) in x.ranks.iter().enumerate() {
            r.row(vec![
                Cell::text(if i == 0 { x.variable.as_str() } else { "" }),
                Cell::text(&g.group),
                Cell::int(g.n),
                Cell::num(f, g.mean_rank, 2),
                Cell::num(f, g.sum_of_ranks, 2),
            ]);
        }
        r.row(vec![
            Cell::blank(),
            Cell::text(f.t("Total")),
            Cell::int(x.ranks[0].n + x.ranks[1].n),
            Cell::blank(),
            Cell::blank(),
        ]);
    }
    out.tables.push(r);
    let mut t = OutTable::new(format!("Test Statistics{SUP_A}"), 1);
    let mut head = vec![h("")];
    head.extend(d.tests.iter().map(|x| h(&x.variable)));
    t.header = vec![head];
    let row = |label: &str, get: &dyn Fn(&kantor_stats::nonparam::MannWhitneyRow) -> Cell| {
        let mut cells = vec![Cell::text(label)];
        cells.extend(d.tests.iter().map(get));
        cells
    };
    t.row(row("Mann-Whitney U", &|x| Cell::num(f, x.u, 3)));
    t.row(row("Wilcoxon W", &|x| Cell::num(f, x.w, 3)));
    t.row(row("Z", &|x| Cell::num(f, x.z, 3)));
    t.row(row("Asymp. Sig. (2-tailed)", &|x| {
        Cell::sig(f, x.sig, alpha)
    }));
    if d.tests.iter().any(|x| x.exact_sig.is_some()) {
        t.row(row(
            "Exact Sig. [2*(1-tailed Sig.)]",
            &|x| match x.exact_sig {
                Some(p) => Cell::num(f, p, 3),
                None => Cell::blank(),
            },
        ));
    }
    t.footnotes
        .push(format!("a. {}", f.tf("Grouping Variable: {}", &[&d.group])));
    out.tables.push(t);
    let level = f.level(alpha);
    for x in &d.tests {
        let args: [&dyn std::fmt::Display; 6] = [
            &x.variable,
            &x.ranks[0].group,
            &x.ranks[1].group,
            &f.plain(x.u, 3),
            &f.plain(x.sig, 3),
            &level,
        ];
        out.findings.push(if x.sig < alpha {
            good(f.tf(
                "{} differs significantly between {} and {} (U = {}, Asymp. Sig. {} < {})",
                &args,
            ))
        } else {
            poor(f.tf(
                "{} does not differ significantly between {} and {} (U = {}, Asymp. Sig. {} > {})",
                &args,
            ))
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf(
                "There is a difference in {} between {} and {}",
                &[&x.variable, &x.ranks[0].group, &x.ranks[1].group],
            ),
            sig: x.sig,
            accepted: x.sig < alpha,
        });
    }
}

fn wilcoxon(d: &kantor_stats::nonparam::WilcoxonResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let mut r = OutTable::new(f.t("Ranks"), 2);
    r.header = vec![heads(&["", "", "N", "Mean Rank", "Sum of Ranks"])];
    for x in &d.tests {
        let name = format!("{} - {}", x.second, x.first);
        r.row(vec![
            Cell::text(&name),
            Cell::text("Negative Ranks"),
            Cell::int(x.negative.n),
            Cell::num(f, x.negative.mean_rank, 2),
            Cell::num(f, x.negative.sum_of_ranks, 2),
        ]);
        r.row(vec![
            Cell::blank(),
            Cell::text("Positive Ranks"),
            Cell::int(x.positive.n),
            Cell::num(f, x.positive.mean_rank, 2),
            Cell::num(f, x.positive.sum_of_ranks, 2),
        ]);
        r.row(vec![
            Cell::blank(),
            Cell::text("Ties"),
            Cell::int(x.ties),
            Cell::blank(),
            Cell::blank(),
        ]);
        r.row(vec![
            Cell::blank(),
            Cell::text(f.t("Total")),
            Cell::int(x.total),
            Cell::blank(),
            Cell::blank(),
        ]);
    }
    out.tables.push(r);
    let mut t = OutTable::new(format!("Test Statistics{SUP_A}"), 1);
    let mut head = vec![h("")];
    head.extend(
        d.tests
            .iter()
            .map(|x| h(format!("{} - {}", x.second, x.first))),
    );
    t.header = vec![head];
    let mut z = vec![Cell::text("Z")];
    z.extend(d.tests.iter().map(|x| Cell::num(f, x.z, 3).mark(SUP_B)));
    t.row(z);
    let mut s = vec![Cell::text("Asymp. Sig. (2-tailed)")];
    s.extend(d.tests.iter().map(|x| Cell::sig(f, x.sig, alpha)));
    t.row(s);
    t.footnotes
        .push(f.t("a. Wilcoxon Signed Ranks Test").into());
    let negative = d.tests.first().is_some_and(|x| x.based_on == "negative");
    t.footnotes.push(
        if negative {
            f.t("b. Based on negative ranks.")
        } else {
            f.t("b. Based on positive ranks.")
        }
        .into(),
    );
    out.tables.push(t);
    let level = f.level(alpha);
    for x in &d.tests {
        let args: [&dyn std::fmt::Display; 5] = [
            &x.first,
            &x.second,
            &f.plain(x.z, 3),
            &f.plain(x.sig, 3),
            &level,
        ];
        out.findings.push(if x.sig < alpha {
            good(f.tf(
                "{} and {} differ significantly (Z = {}, Asymp. Sig. {} < {})",
                &args,
            ))
        } else {
            poor(f.tf(
                "{} and {} do not differ significantly (Z = {}, Asymp. Sig. {} > {})",
                &args,
            ))
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf(
                "There is a difference between {} and {}",
                &[&x.first, &x.second],
            ),
            sig: x.sig,
            accepted: x.sig < alpha,
        });
    }
}

fn kruskal(
    d: &kantor_stats::nonparam::KruskalWallisResult,
    f: &Fmt,
    alpha: f64,
    out: &mut Rendered,
) {
    let mut r = OutTable::new(f.t("Ranks"), 2);
    r.header = vec![vec![h(""), h(&d.group), h("N"), h("Mean Rank")]];
    for x in &d.tests {
        for (i, g) in x.ranks.iter().enumerate() {
            r.row(vec![
                Cell::text(if i == 0 { x.variable.as_str() } else { "" }),
                Cell::text(&g.group),
                Cell::int(g.n),
                Cell::num(f, g.mean_rank, 2),
            ]);
        }
        r.row(vec![
            Cell::blank(),
            Cell::text(f.t("Total")),
            Cell::int(x.ranks.iter().map(|g| g.n).sum()),
            Cell::blank(),
        ]);
    }
    out.tables.push(r);
    let mut t = OutTable::new(format!("Test Statistics{SUP_A},{SUP_B}"), 1);
    let mut head = vec![h("")];
    head.extend(d.tests.iter().map(|x| h(&x.variable)));
    t.header = vec![head];
    let mut hh = vec![Cell::text("Kruskal-Wallis H")];
    hh.extend(d.tests.iter().map(|x| Cell::num(f, x.h, 3)));
    t.row(hh);
    let mut df = vec![Cell::text("df")];
    df.extend(d.tests.iter().map(|x| Cell::int(x.df)));
    t.row(df);
    let mut s = vec![Cell::text("Asymp. Sig.")];
    s.extend(d.tests.iter().map(|x| Cell::sig(f, x.sig, alpha)));
    t.row(s);
    t.footnotes.push(f.t("a. Kruskal Wallis Test").into());
    t.footnotes
        .push(format!("b. {}", f.tf("Grouping Variable: {}", &[&d.group])));
    out.tables.push(t);
    let level = f.level(alpha);
    for x in &d.tests {
        let args: [&dyn std::fmt::Display; 5] = [
            &x.variable,
            &d.group,
            &f.plain(x.h, 3),
            &f.plain(x.sig, 3),
            &level,
        ];
        out.findings.push(if x.sig < alpha {
            good(f.tf(
                "{} differs significantly between the groups of {} (H = {}, Asymp. Sig. {} < {})",
                &args,
            ))
        } else {
            poor(f.tf(
                "{} does not differ significantly between the groups of {} (H = {}, Asymp. Sig. {} > {})",
                &args,
            ))
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf(
                "There is a difference in {} between the groups of {}",
                &[&x.variable, &d.group],
            ),
            sig: x.sig,
            accepted: x.sig < alpha,
        });
    }
}

/// An engine message (error or note) in the output's language; the
/// engine's English when the code is unknown.
pub fn message(n: &Note, f: &Fmt) -> String {
    let a: Vec<String> = n
        .args
        .iter()
        .map(|s| {
            if f.comma && s.contains('.') && s.parse::<f64>().is_ok() {
                s.replace('.', ",")
            } else {
                s.clone()
            }
        })
        .collect();
    let x = |k: usize| a.get(k).map(String::as_str).unwrap_or("");
    match (n.code, a.len()) {
        (codes::UNKNOWN_COLUMN, 1) => f.tf("There is no column called {}", &[&x(0)]),
        (codes::TEXT_AS_MISSING, 2) => f.tf(
            "{}: {} cell(s) hold text and were read as missing values (recode Likert answers first)",
            &[&x(0), &x(1)],
        ),
        (codes::TOO_FEW_CASES, 3) => f.tf(
            "{}: {} valid case(s); at least {} are needed",
            &[&x(0), &x(1), &x(2)],
        ),
        (codes::CONSTANT, 1) => f.tf("{} has the same value in every case", &[&x(0)]),
        (codes::NO_VARIABLES, 1) => f.t("Choose the variables first").to_owned(),
        (codes::TWO_GROUPS, 2) => f.tf(
            "{} has {} group(s); this test compares exactly two: type the two group values",
            &[&x(0), &x(1)],
        ),
        (codes::MIN_GROUPS, 2) => f.tf(
            "{} has {} group(s); at least two are needed",
            &[&x(0), &x(1)],
        ),
        (codes::GROUP_NOT_FOUND, 2) => {
            f.tf("{} has no cases with the value {}", &[&x(0), &x(1)])
        }
        (codes::COLLINEAR_EXCLUDED, 2) => f.tf(
            "{} was left out of the regression: tolerance {} is below 0.0001 (a linear combination of the other predictors)",
            &[&x(0), &x(1)],
        ),
        (codes::NO_PREDICTORS, 0) => f.t("No predictor could enter the regression").to_owned(),
        (codes::NEGATIVE_ALPHA, 0) => f
            .t("Cronbach's alpha is negative: check for items that should be reverse-coded")
            .to_owned(),
        (codes::SW_RANGE, 2) => f.tf(
            "{}: Shapiro-Wilk needs 3 to 5000 cases ({} given)",
            &[&x(0), &x(1)],
        ),
        (codes::EXPECTED_BELOW_5, 3) => f.tf(
            "{} cell(s) ({}%) have an expected count below 5; the minimum expected count is {}",
            &[&x(0), &x(1), &x(2)],
        ),
        (codes::UNMAPPED_ANSWER, 3) => f.tf(
            "{}: the answer \"{}\" ({} time(s)) isn't on the scale and was read as missing",
            &[&x(0), &x(1), &x(2)],
        ),
        (codes::ALL_TIES, 2) => f.tf("{} and {} are equal in every case", &[&x(0), &x(1)]),
        (codes::SINGLE_CASE_GROUP, 1) => f.tf("Group {} has only one case", &[&x(0)]),
        (codes::NO_RESIDUAL_DF, 2) => f.tf(
            "{} case(s) are too few for {} predictor(s)",
            &[&x(0), &x(1)],
        ),
        (codes::REVERSE_WITHOUT_RANGE, 1) => f.tf(
            "{}: can't reverse-code without the scale's range",
            &[&x(0)],
        ),
        _ => n.message.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::log::{OutputLog, sample};
    use super::*;
    use kantor_stats::Analysis;
    use kantor_ui::i18n::Lang;

    fn run_one(kind: Kind, a: Analysis) -> (Run, Outcome) {
        let mut log = OutputLog::default();
        log.add(kind, a, None, vec![], Show::default(), "", &sample(), 0);
        let out = log.compute(0);
        (log.runs[0].clone(), out)
    }

    fn regression() -> Analysis {
        Analysis::Regression {
            dependent: "Y".into(),
            independents: vec!["X1".into(), "X2".into()],
            residual_normality: true,
            glejser: true,
            breusch_pagan: false,
            residuals: false,
        }
    }

    #[std::prelude::v1::test]
    fn regression_tables_and_findings() {
        let (run, out) = run_one(Kind::Regression, regression());
        let en = render(&run, &out, &Fmt::new(Lang::En, false));
        assert_eq!(en.error, None);
        let titles: Vec<&str> = en.tables.iter().map(|t| t.title.as_str()).collect();
        assert!(titles[0].starts_with("Model Summary"), "{titles:?}");
        assert!(titles[1].starts_with("ANOVA"));
        assert!(titles[2].starts_with("Coefficients"));
        assert!(titles.iter().any(|t| t.contains("Kolmogorov")));
        assert!(titles.iter().any(|t| t.contains("Glejser")));
        // Every row fills the table's columns.
        for t in &en.tables {
            let n = t.cols();
            for r in &t.rows {
                assert!(r.len() <= n, "{}", t.title);
            }
            for row in &t.header {
                assert_eq!(row.iter().map(|h| h.span).sum::<usize>(), n, "{}", t.title);
            }
        }
        let coef = &en.tables[2];
        assert_eq!(coef.rows[0][1].text, "(Constant)");
        assert_eq!(coef.header[1].len(), 9);
        assert!(en.findings.iter().any(|f| f.text.starts_with("F test")));
        assert!(
            en.findings
                .iter()
                .any(|f| f.text.starts_with("Regression equation: Y = "))
        );
        assert_eq!(en.hypotheses.len(), 3);

        // The Indonesian output: decimal commas and Indonesian sentences.
        let id = render(&run, &out, &Fmt::new(Lang::Id, true));
        let sig = &id.tables[1].rows[0][6].text;
        assert!(sig.starts_with(','), "{sig}");
        assert!(
            id.findings
                .iter()
                .any(|f| f.text.contains("berdistribusi normal"))
        );
    }

    #[std::prelude::v1::test]
    fn classical_assumptions_only() {
        let (mut run, out) = run_one(Kind::ClassicalAssumptions, regression());
        run.show = Show {
            normality: false,
            vif: false,
            glejser: false,
            durbin_watson: false,
        };
        let r = render(&run, &out, &Fmt::new(Lang::En, false));
        let titles: Vec<&str> = r.tables.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles.len(), 5, "{titles:?}");
        assert!(!titles.iter().any(|t| t.starts_with("ANOVA")));
        assert_eq!(titles[4], "Autocorrelation Test: Durbin-Watson");
        let dw = &r.tables[4];
        assert_eq!(dw.header[0].len(), 8);
        // n = 40 cases, k = 2 predictors; the bounds from the table.
        assert_eq!(dw.rows[0][0].text, "40");
        assert_eq!(dw.rows[0][1].text, "2");
        assert!(
            dw.rows[0][3]
                .value
                .is_some_and(|l| (l - 1.391).abs() < 0.002)
        );
        assert!(
            dw.rows[0][4]
                .value
                .is_some_and(|u| (u - 1.600).abs() < 0.002)
        );
        for p in [
            "Normality:",
            "Multicollinearity:",
            "Heteroscedasticity:",
            "Autocorrelation:",
        ] {
            assert!(r.findings.iter().any(|f| f.text.starts_with(p)), "{p}");
        }
        assert!(r.hypotheses.is_empty());
    }

    #[std::prelude::v1::test]
    fn every_analysis_renders() {
        let analyses = [
            (
                Kind::Descriptives,
                Analysis::Descriptives {
                    variables: vec!["X1".into(), "Y".into()],
                },
            ),
            (
                Kind::Frequencies,
                Analysis::Frequencies {
                    variables: vec!["gender".into()],
                },
            ),
            (
                Kind::Normality,
                Analysis::Normality {
                    variables: vec!["Y".into()],
                    by: Some("gender".into()),
                },
            ),
            (
                Kind::Validity,
                Analysis::Validity {
                    items: vec!["X1".into(), "X2".into(), "Y".into()],
                    criterion: Criterion::Pearson,
                },
            ),
            (
                Kind::Reliability,
                Analysis::Reliability {
                    items: vec!["X1".into(), "X2".into(), "Y".into()],
                },
            ),
            (
                Kind::Correlation,
                Analysis::Correlation {
                    variables: vec!["X1".into(), "X2".into(), "Y".into()],
                    method: Method::Pearson,
                    missing: Default::default(),
                },
            ),
            (
                Kind::OneSampleT,
                Analysis::OneSampleT {
                    variables: vec!["Y".into()],
                    test_value: 3.0,
                },
            ),
            (
                Kind::IndependentT,
                Analysis::IndependentT {
                    variables: vec!["Y".into()],
                    group: "gender".into(),
                    groups: None,
                },
            ),
            (
                Kind::PairedT,
                Analysis::PairedT {
                    pairs: vec![["X1".into(), "X2".into()]],
                },
            ),
            (
                Kind::Anova,
                Analysis::Anova {
                    variables: vec!["Y".into()],
                    group: "X1".into(),
                    tukey: true,
                },
            ),
            (
                Kind::MannWhitney,
                Analysis::MannWhitney {
                    variables: vec!["Y".into()],
                    group: "gender".into(),
                    groups: None,
                },
            ),
            (
                Kind::Wilcoxon,
                Analysis::Wilcoxon {
                    pairs: vec![["X1".into(), "X2".into()]],
                },
            ),
            (
                Kind::KruskalWallis,
                Analysis::KruskalWallis {
                    variables: vec!["Y".into()],
                    group: "X1".into(),
                },
            ),
            (
                Kind::Crosstab,
                Analysis::Crosstab {
                    row: "gender".into(),
                    column: "X1".into(),
                },
            ),
            (
                Kind::Logistic,
                Analysis::Logistic {
                    dependent: "gender".into(),
                    independents: vec!["X1".into(), "X2".into()],
                    cut: None,
                },
            ),
            (
                Kind::Factor,
                Analysis::Factor {
                    variables: vec!["X1".into(), "X2".into(), "Y".into()],
                    extraction: kantor_stats::factor::Extraction::Paf,
                    rotation: kantor_stats::factor::Rotation::Promax,
                    factors: Some(2),
                    iterations: None,
                    convergence: None,
                    kappa: None,
                    delta: None,
                    suppress: Some(0.3),
                    sort: true,
                },
            ),
            (
                Kind::Factor,
                Analysis::Factor {
                    variables: vec!["X1".into(), "X2".into(), "Y".into()],
                    extraction: Default::default(),
                    rotation: Default::default(),
                    factors: Some(2),
                    iterations: None,
                    convergence: None,
                    kappa: None,
                    delta: None,
                    suppress: None,
                    sort: false,
                },
            ),
            (
                Kind::FactorialAnova,
                Analysis::FactorialAnova {
                    dependent: "Y".into(),
                    factors: vec!["X1".into(), "gender".into()],
                    tukey: true,
                },
            ),
            (
                Kind::RepeatedAnova,
                Analysis::RepeatedAnova {
                    levels: vec!["X1".into(), "X2".into(), "Y".into()],
                    factor: "time".into(),
                },
            ),
            (
                Kind::Mediation,
                Analysis::Mediation {
                    x: "X1".into(),
                    mediators: vec!["X2".into()],
                    y: "Y".into(),
                    covariates: vec![],
                    bootstrap: 200,
                    seed: 1,
                },
            ),
            (
                Kind::Moderation,
                Analysis::Moderation {
                    x: "X1".into(),
                    w: "X2".into(),
                    y: "Y".into(),
                    covariates: vec![],
                    center: true,
                },
            ),
        ];
        for (kind, a) in analyses {
            let (run, out) = run_one(kind, a);
            for f in [Fmt::new(Lang::En, false), Fmt::new(Lang::Id, true)] {
                let r = render(&run, &out, &f);
                assert_eq!(r.error, None, "{kind:?}");
                assert!(!r.tables.is_empty(), "{kind:?}");
                assert!(!r.findings.is_empty(), "{kind:?}");
                for t in &r.tables {
                    let n = t.cols();
                    for row in &t.header {
                        assert_eq!(
                            row.iter().map(|h| h.span).sum::<usize>(),
                            n,
                            "{kind:?} {}",
                            t.title
                        );
                    }
                    for row in &t.rows {
                        assert!(row.len() <= n, "{kind:?} {}", t.title);
                    }
                    assert!(t.tsv().lines().count() >= 2);
                }
            }
        }
    }

    #[std::prelude::v1::test]
    fn plots_and_html_tables() {
        let (run, out) = run_one(
            Kind::FactorialAnova,
            Analysis::FactorialAnova {
                dependent: "Y".into(),
                factors: vec!["X1".into(), "gender".into()],
                tukey: true,
            },
        );
        let r = render(&run, &out, &Fmt::new(Lang::En, false));
        assert_eq!(r.charts.len(), 1);
        let c = &r.charts[0];
        assert_eq!(c.categories.len(), 5);
        assert_eq!(c.series.len(), 2);
        assert!(
            r.tables
                .iter()
                .any(|t| t.title.starts_with("Multiple Comparisons: X1"))
        );
        let html = r.tables[0].html();
        assert!(html.contains("<table") && html.contains("</table>"));
        assert_eq!(
            html.matches("<tr>").count(),
            r.tables[0].header.len() + r.tables[0].rows.len()
        );
        let mut t = OutTable::new("A <b> & c", 1);
        t.header = vec![vec![h(""), span("Both", 2)], heads(&["", "x", "y"])];
        t.row(vec![Cell::text("row"), Cell::text("1"), Cell::text("2")]);
        let html = t.html();
        assert!(html.contains("A &lt;b&gt; &amp; c"));
        assert!(html.contains("colspan=\"2\""));
    }

    #[std::prelude::v1::test]
    fn errors_are_translated() {
        let (run, out) = run_one(
            Kind::Descriptives,
            Analysis::Descriptives {
                variables: vec!["nope".into()],
            },
        );
        let id = render(&run, &out, &Fmt::new(Lang::Id, true));
        assert_eq!(id.error.as_deref(), Some("Tidak ada kolom bernama nope"));
        let en = render(&run, &out, &Fmt::new(Lang::En, false));
        assert_eq!(en.error.as_deref(), Some("There is no column called nope"));
    }
}
