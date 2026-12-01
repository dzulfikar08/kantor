//! What the output becomes outside the Output tab (no GPUI): cells for a
//! new worksheet (Insert as sheet), a results workbook (sheets JSON, one
//! sheet per analysis) and an APA-style report (docs JSON) in the usual
//! order of a thesis' results chapter: validity, reliability, the
//! respondents, descriptive statistics, the classical assumptions,
//! regression (t, F, R²), other tests and the hypotheses accepted or
//! rejected. The app turns the JSON into files with its builders (see
//! [`super::StatsHooks`]).

use serde_json::{Value, json};

use super::fmt::Fmt;
use super::log::Kind;
use super::render::{Chart, Flag, OutTable, Rendered};

/// A run's place in the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Validity,
    Reliability,
    Factor,
    Respondents,
    Descriptives,
    Normality,
    Assumptions,
    Regression,
    Logistic,
    Process,
    Correlation,
    Differences,
    Crosstabs,
}

fn section(kind: Kind) -> Section {
    match kind {
        Kind::Validity => Section::Validity,
        Kind::Reliability => Section::Reliability,
        Kind::Frequencies => Section::Respondents,
        Kind::Descriptives => Section::Descriptives,
        Kind::Normality => Section::Normality,
        Kind::ClassicalAssumptions => Section::Assumptions,
        Kind::Regression => Section::Regression,
        Kind::Correlation => Section::Correlation,
        Kind::OneSampleT
        | Kind::IndependentT
        | Kind::PairedT
        | Kind::Anova
        | Kind::MannWhitney
        | Kind::Wilcoxon
        | Kind::KruskalWallis => Section::Differences,
        Kind::Crosstab => Section::Crosstabs,
        Kind::Factor => Section::Factor,
        Kind::Logistic => Section::Logistic,
        Kind::Mediation | Kind::Moderation => Section::Process,
        Kind::FactorialAnova | Kind::RepeatedAnova => Section::Differences,
    }
}

impl Section {
    fn title(self, f: &Fmt) -> &'static str {
        match self {
            Section::Validity => f.t("Validity Test"),
            Section::Reliability => f.t("Reliability Test"),
            Section::Respondents => f.t("Respondent Characteristics"),
            Section::Descriptives => f.t("Descriptive Statistics"),
            Section::Normality => f.t("Normality Test"),
            Section::Assumptions => f.t("Classical Assumption Tests"),
            Section::Regression => f.t("Multiple Linear Regression Analysis"),
            Section::Correlation => f.t("Correlation Analysis"),
            Section::Differences => f.t("Difference Tests"),
            Section::Crosstabs => f.t("Crosstabs (Chi-Square)"),
            Section::Factor => f.t("Factor Analysis"),
            Section::Logistic => f.t("Binary Logistic Regression Analysis"),
            Section::Process => f.t("Mediation and Moderation Analysis"),
        }
    }

    fn lead(self, f: &Fmt) -> &'static str {
        match self {
            Section::Validity => f.t(
                "An item is valid when its correlation with the total score (r calculated) is above the r table at the significance level used.",
            ),
            Section::Reliability => f.t(
                "A variable's items are reliable when Cronbach's Alpha is above 0.60.",
            ),
            Section::Respondents => f.t("The respondents are described by the following characteristics."),
            Section::Descriptives => f.t("The variables' descriptive statistics are as follows."),
            Section::Normality => f.t(
                "Data are normally distributed when the significance of the normality test is above the significance level.",
            ),
            Section::Assumptions => f.t(
                "Before the regression is interpreted, the classical assumptions are tested: normality of residuals, multicollinearity, heteroscedasticity and autocorrelation.",
            ),
            Section::Regression => f.t(
                "Multiple linear regression tests the effect of the independent variables on the dependent variable: the t test (each variable), the F test (together) and the coefficient of determination (R Square).",
            ),
            Section::Correlation => f.t("The correlations between the variables are as follows."),
            Section::Differences => f.t("The difference tests give the following results."),
            Section::Crosstabs => f.t("The association between the categorical variables is tested with chi-square."),
            Section::Factor => f.t(
                "Factor analysis checks whether the items group into the expected constructs: the data are adequate when KMO is at least 0.5 and Bartlett's test is significant, and an item belongs to the factor it loads highest on (a loading of 0.5 or more).",
            ),
            Section::Logistic => f.t(
                "Binary logistic regression tests the effect of the independent variables on a yes/no outcome: the omnibus test (together), the Wald test (each variable), Nagelkerke R Square and the Hosmer and Lemeshow goodness-of-fit test.",
            ),
            Section::Process => f.t(
                "Mediation and moderation are tested with regression models in the style of Hayes' PROCESS: an indirect effect is significant when its bootstrap confidence interval excludes zero, and a moderation when the interaction term is significant.",
            ),
        }
    }
}

/// A table title without SPSS's footnote marks.
pub fn clean_title(title: &str) -> String {
    title
        .trim_end_matches(['ᵃ', 'ᵇ', 'ᶜ', 'ᵈ', ','])
        .trim()
        .to_owned()
}

/// A run for a worksheet: its title, its tables and the lines under them.
pub type SheetRun = (String, Vec<OutTable>, Vec<String>);

/// Cells for a worksheet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetCells {
    /// `(row, col, input)`: numbers in English notation, text as text.
    pub cells: Vec<(u32, u32, String)>,
    /// Rows to make bold: `(row, first col, last col)`.
    pub bold: Vec<(u32, u32, u32)>,
    /// Column-head rows (wrapped): `(row, first col, last col)`.
    pub heads: Vec<(u32, u32, u32)>,
    /// Number cells and their decimals.
    pub numbers: Vec<(u32, u32, usize)>,
    /// Flagged cells.
    pub flagged: Vec<(u32, u32)>,
    /// The widest table's column count.
    pub cols: u32,
    /// Rows used.
    pub rows: u32,
}

/// Text that would read as a number or a formula keeps an apostrophe.
fn as_text(s: &str) -> String {
    let t = s.trim();
    if t.starts_with('=') || t.starts_with('+') || t.parse::<f64>().is_ok() {
        format!("'{s}")
    } else {
        s.to_owned()
    }
}

/// `runs` (each a title, its tables and the lines under them) one below
/// the other.
pub fn sheet_cells(runs: &[SheetRun]) -> SheetCells {
    let mut out = SheetCells::default();
    let mut row = 0u32;
    for (title, tables, lines) in runs {
        out.cells.push((row, 0, as_text(title)));
        out.bold.push((row, 0, 0));
        row += 2;
        for t in tables {
            out.cells.push((row, 0, as_text(&clean_title(&t.title))));
            out.bold.push((row, 0, 0));
            row += 1;
            let n = t.cols() as u32;
            out.cols = out.cols.max(n);
            for head in t.header_grid() {
                for (j, text) in head.iter().enumerate() {
                    if !text.is_empty() {
                        out.cells.push((row, j as u32, as_text(text)));
                    }
                }
                out.bold.push((row, 0, n.saturating_sub(1)));
                out.heads.push((row, 0, n.saturating_sub(1)));
                row += 1;
            }
            for r in &t.rows {
                for (j, c) in r.iter().enumerate() {
                    let col = j as u32;
                    match c.value {
                        // Footnote marks (".000ᵇ", ".612**") stay in the
                        // output; the sheet gets the number.
                        Some(v) => {
                            let v = (v * 1e9).round() / 1e9;
                            out.cells.push((row, col, format!("{v}")));
                            out.numbers.push((row, col, c.decimals));
                        }
                        _ if c.text.is_empty() => {}
                        _ => out.cells.push((row, col, as_text(&c.text))),
                    }
                    if c.flag == Flag::Bad {
                        out.flagged.push((row, col));
                    }
                }
                row += 1;
            }
            for f in &t.footnotes {
                out.cells.push((row, 0, as_text(f)));
                row += 1;
            }
            row += 1;
        }
        for l in lines {
            out.cells.push((row, 0, as_text(l)));
            row += 1;
        }
        row += 1;
    }
    out.rows = row;
    out
}

/// The output as a workbook (sheets JSON): one sheet per run.
pub fn results_book(runs: &[SheetRun]) -> Value {
    let mut sheets = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for (k, run) in runs.iter().enumerate() {
        let cells = sheet_cells(std::slice::from_ref(run));
        let mut base: String = format!("{} {}", k + 1, run.0)
            .chars()
            .filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
            .collect();
        base = base.chars().take(31).collect::<String>().trim().to_owned();
        let mut name = base.clone();
        let mut n = 2;
        while names.iter().any(|x| x.eq_ignore_ascii_case(&name)) {
            let suffix = format!(" ({n})");
            name = format!(
                "{}{suffix}",
                base.chars().take(31 - suffix.len()).collect::<String>()
            );
            n += 1;
        }
        names.push(name.clone());
        let mut grid: Vec<Vec<Value>> = vec![Vec::new(); cells.rows as usize];
        for (r, c, input) in &cells.cells {
            let row = &mut grid[*r as usize];
            if row.len() <= *c as usize {
                row.resize(*c as usize + 1, Value::Null);
            }
            row[*c as usize] = match input.parse::<f64>() {
                Ok(v) if !input.starts_with('\'') => json!(v),
                _ => json!(input),
            };
        }
        let cell = |r: u32, c: u32| format!("{}{}", crate::pls::data::col_name(c), r + 1);
        let mut formats: Vec<Value> = cells
            .bold
            .iter()
            .map(|&(r, c0, c1)| {
                json!({"range": format!("{}:{}", cell(r, c0), cell(r, c1)), "bold": true})
            })
            .collect();
        for &(r, c, d) in &cells.numbers {
            if d > 0 {
                formats.push(
                    json!({"range": cell(r, c), "number_format": format!("0.{}", "0".repeat(d))}),
                );
            }
        }
        for &(r, c) in &cells.flagged {
            formats.push(json!({"range": cell(r, c), "fill": "#FCE4E4"}));
        }
        let mut widths = serde_json::Map::new();
        widths.insert("A".into(), json!(30));
        widths.insert(
            format!("B:{}", crate::pls::data::col_name(cells.cols.max(2) - 1)),
            json!(14),
        );
        sheets.push(json!({
            "name": name,
            "rows": grid,
            "formats": formats,
            "widths": widths,
        }));
    }
    if sheets.is_empty() {
        sheets.push(json!({"name": "Output", "rows": []}));
    }
    json!({"sheets": sheets})
}

/// A table in docs JSON, APA style (horizontal rules only).
fn doc_table(t: &OutTable, caption: &str) -> Value {
    let header: Vec<Value> = t
        .header
        .iter()
        .map(|r| {
            let mut cells = Vec::new();
            for head in r {
                if head.span > 1 {
                    cells
                        .push(json!({"text": head.text, "col_span": head.span, "align": "center"}));
                    for _ in 1..head.span {
                        cells.push(Value::Null);
                    }
                } else {
                    cells.push(json!(head.text));
                }
            }
            Value::Array(cells)
        })
        .collect();
    let n = t.cols();
    let rows: Vec<Value> = t
        .rows
        .iter()
        .map(|r| {
            let mut cells: Vec<Value> = r.iter().map(|c| json!(c.text)).collect();
            cells.resize(n, json!(""));
            Value::Array(cells)
        })
        .collect();
    // Columns of numbers are right-aligned, words (Valid, Diterima) left.
    let align: Vec<&str> = (0..n)
        .map(|j| if t.words(j) { "left" } else { "right" })
        .collect();
    // Column weights from the texts' widths, so narrow number columns
    // leave room for the labels.
    let weights: Vec<u32> = super::render::widths(t)
        .iter()
        .map(|w| (w / 10.0).round().max(3.0) as u32)
        .collect();
    let mut v = json!({
        "type": "table",
        "caption": caption,
        "look": "rules",
        "columns": weights,
        "header": header,
        "header_rows": t.header.len().max(1),
        "rows": rows,
        "align": align,
    });
    if t.header.len() == 1 {
        v["header"] = t.header.first().map_or(json!([]), |r| {
            json!(r.iter().map(|h| h.text.clone()).collect::<Vec<_>>())
        });
        if let Some(o) = v.as_object_mut() {
            o.remove("header_rows");
        }
    }
    v
}

/// The report (docs JSON). `runs`: each run's kind and how it renders in
/// the report's language.
pub fn report_doc(runs: &[(Kind, Rendered)], f: &Fmt, title: Option<&str>) -> Value {
    let title = title
        .map(str::to_owned)
        .unwrap_or_else(|| f.t("Results of the Data Analysis").to_owned());
    let mut blocks: Vec<Value> = vec![json!({
        "type": "heading", "level": 1, "text": title, "numbered": false
    })];
    let mut order: Vec<usize> = (0..runs.len()).collect();
    order.sort_by_key(|&i| (section(runs[i].0), i));
    let mut current: Option<Section> = None;
    let mut number = 0;
    let mut hypotheses = Vec::new();
    for i in order {
        let (kind, r) = &runs[i];
        let s = section(*kind);
        if current != Some(s) {
            current = Some(s);
            number += 1;
            blocks.push(json!({"h2": format!("4.{number} {}", s.title(f))}));
            blocks.push(json!(s.lead(f)));
        }
        if let Some(e) = &r.error {
            blocks.push(json!(format!("{}: {e}", r.title)));
            continue;
        }
        if matches!(s, Section::Differences | Section::Process) {
            blocks.push(json!({"h3": r.title}));
        }
        for t in &r.tables {
            blocks.push(doc_table(t, &clean_title(&t.title)));
            if !t.footnotes.is_empty() {
                blocks.push(json!(format!(
                    "*{}* {}",
                    f.t("Note."),
                    t.footnotes.join(" ")
                )));
            }
        }
        for c in &r.charts {
            blocks.push(chart_block(c));
        }
        if !r.findings.is_empty() {
            blocks.push(
                json!({"bullets": r.findings.iter().map(|x| x.text.clone()).collect::<Vec<_>>()}),
            );
        }
        hypotheses.extend(r.hypotheses.iter().cloned());
    }
    if !hypotheses.is_empty() {
        number += 1;
        blocks.push(json!({"h2": format!("4.{number} {}", f.t("Hypothesis Testing"))}));
        blocks.push(json!(f.t(
            "A hypothesis is accepted when the test's significance is below the significance level."
        )));
        let rows: Vec<Value> = hypotheses
            .iter()
            .enumerate()
            .map(|(k, h)| {
                json!([
                    format!("H{}", k + 1),
                    h.statement,
                    f.spss(h.sig, 3),
                    if h.accepted {
                        f.t("Accepted")
                    } else {
                        f.t("Rejected")
                    },
                ])
            })
            .collect();
        blocks.push(json!({
            "type": "table",
            "caption": f.t("Summary of hypothesis testing"),
            "look": "rules",
            "header": [f.t("Hypothesis"), f.t("Statement"), "Sig.", f.t("Decision")],
            "columns": [1, 6, 1, 2],
            "align": ["left", "left", "right", "left"],
            "rows": rows,
        }));
        let lines: Vec<String> = hypotheses
            .iter()
            .enumerate()
            .map(|(k, h)| {
                if h.accepted {
                    f.tf("H{} is accepted: {}.", &[&(k + 1), &h.statement])
                } else {
                    f.tf(
                        "H{} is rejected: it is not shown that {}.",
                        &[&(k + 1), &lower_first(&h.statement)],
                    )
                }
            })
            .collect();
        blocks.push(json!({"bullets": lines}));
    }
    json!({
        "preset": "report",
        "lang": if f.id() { "id-ID" } else { "en-US" },
        "properties": {"title": title},
        "numbered_headings": false,
        "blocks": blocks,
    })
}

/// A plot as a docs JSON line chart (a real chart with its data).
fn chart_block(c: &Chart) -> Value {
    json!({
        "type": "chart",
        "chart": "line",
        "categories": c.categories,
        "series": c.series.iter().map(|(name, values)| json!({
            "name": name,
            "values": values.iter().map(|v| if v.is_finite() { json!(v) } else { Value::Null }).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "axis": {"title": c.y_title},
        "category_axis": {"title": c.x_title},
        "legend": if c.series.len() > 1 { "bottom" } else { "none" },
        "caption": c.title,
        "alt": c.title,
    })
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        // Variable names (X1) keep their case.
        Some(first) if first.is_uppercase() && c.clone().next().is_some_and(char::is_lowercase) => {
            first.to_lowercase().chain(c).collect()
        }
        _ => s.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::log::{OutputLog, Show, sample};
    use super::super::render::render;
    use super::*;
    use kantor_stats::Analysis;
    use kantor_ui::i18n::Lang;

    fn rendered(f: &Fmt) -> Vec<(Kind, Rendered)> {
        let data = sample();
        let mut log = OutputLog::default();
        let reg = Analysis::Regression {
            dependent: "Y".into(),
            independents: vec!["X1".into(), "X2".into()],
            residual_normality: true,
            glejser: true,
            breusch_pagan: false,
            residuals: false,
        };
        log.add(
            Kind::Regression,
            reg.clone(),
            None,
            vec![],
            Show::default(),
            "",
            &data,
            0,
        );
        log.add(
            Kind::ClassicalAssumptions,
            reg,
            None,
            vec![],
            Show::default(),
            "",
            &data,
            0,
        );
        log.add(
            Kind::Validity,
            Analysis::Validity {
                items: vec!["X1".into(), "X2".into(), "Y".into()],
                criterion: Default::default(),
            },
            None,
            vec![],
            Show::default(),
            "",
            &data,
            0,
        );
        log.add(
            Kind::IndependentT,
            Analysis::IndependentT {
                variables: vec!["Y".into()],
                group: "gender".into(),
                groups: None,
            },
            None,
            vec![],
            Show::default(),
            "",
            &data,
            0,
        );
        (0..log.runs.len())
            .map(|i| (log.runs[i].kind, render(&log.runs[i], &log.compute(i), f)))
            .collect()
    }

    #[std::prelude::v1::test]
    fn report_follows_the_results_chapter() {
        let f = Fmt::new(Lang::Id, true);
        let runs = rendered(&f);
        let doc = report_doc(&runs, &f, None);
        assert_eq!(doc["lang"], "id-ID");
        let blocks = doc["blocks"].as_array().unwrap();
        let h2: Vec<String> = blocks
            .iter()
            .filter_map(|b| b["h2"].as_str().map(str::to_owned))
            .collect();
        assert_eq!(
            h2,
            [
                "4.1 Uji Validitas",
                "4.2 Uji Asumsi Klasik",
                "4.3 Analisis Regresi Linear Berganda",
                "4.4 Uji Beda",
                "4.5 Pengujian Hipotesis",
            ]
        );
        let tables: Vec<&Value> = blocks.iter().filter(|b| b["type"] == "table").collect();
        assert!(tables.len() > 6);
        let last = tables.last().unwrap();
        // H1, H2 (each X), H3 (together), H4 (the t-test).
        assert_eq!(last["rows"].as_array().unwrap().len(), 4);
        // Multi-row heads span their columns.
        assert!(tables.iter().any(|t| t["header_rows"] == 2));
        let en = Fmt::new(Lang::En, false);
        let doc = report_doc(&rendered(&en), &en, Some("Chapter 4"));
        assert_eq!(doc["blocks"][0]["text"], "Chapter 4");
        assert_eq!(doc["lang"], "en-US");
    }

    #[std::prelude::v1::test]
    fn cells_and_workbook() {
        let f = Fmt::new(Lang::En, false);
        let runs: Vec<SheetRun> = rendered(&f)
            .into_iter()
            .map(|(_, r)| {
                (
                    r.title.clone(),
                    r.tables.clone(),
                    r.findings.iter().map(|x| x.text.clone()).collect(),
                )
            })
            .collect();
        let cells = sheet_cells(&runs);
        assert!(cells.cols >= 9);
        assert_eq!(cells.cells[0], (0, 0, "Linear Regression".to_owned()));
        assert!(cells.numbers.iter().any(|&(_, _, d)| d == 3));
        // ".000" reads as a number in English notation.
        assert!(cells.cells.iter().all(|(_, _, s)| !s.starts_with(',')));
        let book = results_book(&runs);
        let sheets = book["sheets"].as_array().unwrap();
        assert_eq!(sheets.len(), 4);
        assert_eq!(sheets[0]["name"], "1 Linear Regression");
        assert_eq!(clean_title("Coefficientsᵃ"), "Coefficients");
        assert_eq!(clean_title("Test Statisticsᵃ,ᵇ"), "Test Statistics");
        assert_eq!(
            lower_first("There is a difference"),
            "there is a difference"
        );
        assert_eq!(lower_first("X1 has"), "X1 has");
    }
}
