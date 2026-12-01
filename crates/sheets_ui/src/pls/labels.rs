//! Results as the diagram and the results view show them (no GPUI, tested
//! without a window): the numbers on the arrows, in the ellipses and on the
//! indicator links, and the result tables with their rule-of-thumb flags
//! (Hair et al. 2022), which Copy table and Insert as sheet also use.

use std::collections::HashMap;

use kantor_pls::{Estimate, Measurement, MediationKind, Results, WeightMode};
use kantor_ui::i18n::{t, t_dyn, tf, tk};

/// How numbers are written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fmt {
    /// Decimal comma (Indonesian).
    pub comma: bool,
    /// p values one-tailed.
    pub one_tailed: bool,
    /// The significance level.
    pub alpha: f64,
}

impl Default for Fmt {
    fn default() -> Self {
        Self {
            comma: false,
            one_tailed: false,
            alpha: 0.05,
        }
    }
}

impl Fmt {
    /// Three decimals ("0.812", "0,812"); "–" for none.
    pub fn num(&self, x: Option<f64>) -> String {
        match x {
            Some(v) if v.is_finite() => {
                let s = format!("{v:.3}");
                let s = if s == "-0.000" { "0.000".to_owned() } else { s };
                if self.comma { s.replace('.', ",") } else { s }
            }
            _ => "–".to_owned(),
        }
    }

    /// A whole number with a thousands separator ("5,000", "5.000").
    pub fn count(&self, n: usize) -> String {
        let digits = n.to_string();
        let sep = if self.comma { '.' } else { ',' };
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(sep);
            }
            out.push(c);
        }
        out
    }

    /// The p value of a bootstrap estimate, one- or two-tailed.
    pub fn p_of(&self, e: &Estimate) -> Option<f64> {
        if self.one_tailed { e.p_one_tailed } else { e.p }
    }
}

/// A message of the engine (a check finding's `check` and `args`, or a
/// result warning's code) in the interface language; `english` when the
/// code is unknown. Numbers in the arguments get a decimal comma when
/// `comma`.
pub fn engine_message(code: &str, args: &[String], english: &str, comma: bool) -> String {
    let a: Vec<String> = args
        .iter()
        .map(|s| {
            if comma && s.contains('.') && s.parse::<f64>().is_ok() {
                s.replace('.', ",")
            } else {
                s.clone()
            }
        })
        .collect();
    let n = |k: usize| a.get(k).map(String::as_str).unwrap_or("");
    match (code, a.len()) {
        // The model against the data (kantor_pls::check).
        ("missing_column", 2) => tf(
            "Indicator {} of {} is not a column of the data",
            &[&n(0), &n(1)],
        ),
        ("shared_indicator", 3) => tf(
            "Indicator {} measures both {} and {} (only higher-order models repeat indicators)",
            &[&n(0), &n(1), &n(2)],
        ),
        ("missing_values", 3) => tf(
            "{} has {} missing values ({}% of rows)",
            &[&n(0), &n(1), &n(2)],
        ),
        ("listwise_deletion", 2) => tf(
            "Deleting rows with missing values leaves out {} of {} rows",
            &[&n(0), &n(1)],
        ),
        ("too_few_rows", 1) => tf("{} usable rows: too few to estimate the model", &[&n(0)]),
        ("constant_indicator", 1) => tf("{} has the same value in every row", &[&n(0)]),
        ("ten_times_rule", 4) => tf(
            "{} rows is fewer than ten times the {} arrows pointing at {} ({} needed by the 10-times rule; a power analysis is the better guide)",
            &[&n(0), &n(1), &n(2), &n(3)],
        ),
        ("collinear_block", 1) => tf(
            "The indicators of {} are perfectly collinear (Mode B can't weight them)",
            &[&n(0)],
        ),
        ("outer_vif", 3) => tf(
            "{} of formative {} has a VIF of {} (above 5: collinear)",
            &[&n(0), &n(1), &n(2)],
        ),
        // The model itself.
        ("no_constructs", 0) => t("The model has no constructs").to_owned(),
        ("unnamed_construct", 0) => t("A construct has no name").to_owned(),
        ("duplicate_construct", 1) => tf("Construct {} is defined twice", &[&n(0)]),
        // Interaction terms and higher-order constructs.
        ("hoc_interaction", 1) => tf(
            "{} can't be both a higher-order construct and an interaction term",
            &[&n(0)],
        ),
        ("hoc_dimensions", 1) => tf(
            "Higher-order construct {} needs at least two dimensions: check them in its panel",
            &[&n(0)],
        ),
        ("hoc_indicators", 1) => tf(
            "Higher-order construct {} takes its indicators from its dimensions: remove its own",
            &[&n(0)],
        ),
        ("hoc_unknown_dimension", 2) => tf(
            "{} has a dimension {} that is not a construct of the model",
            &[&n(0), &n(1)],
        ),
        ("hoc_bad_dimension", 2) => tf(
            "{} can't be a dimension of {}: dimensions are constructs measured by indicators",
            &[&n(1), &n(0)],
        ),
        ("hoc_shared_dimension", 3) => tf(
            "{} is a dimension of both {} and {}",
            &[&n(0), &n(1), &n(2)],
        ),
        ("hoc_dimension_path", 2) => tf(
            "{} is a dimension of {} (two-stage): draw its paths from or to {} instead",
            &[&n(0), &n(1), &n(1)],
        ),
        ("interaction_indicators", 1) => tf(
            "Interaction term {} is made from its constructs: remove its indicators",
            &[&n(0)],
        ),
        ("interaction_same", 1) => tf(
            "Interaction term {} needs two different constructs",
            &[&n(0)],
        ),
        ("interaction_unknown", 2) => tf(
            "{} of interaction term {} is not a construct of the model",
            &[&n(1), &n(0)],
        ),
        ("interaction_bad_part", 2) => tf(
            "{} can't be a part of interaction term {}",
            &[&n(1), &n(0)],
        ),
        ("interaction_no_target", 1) => tf(
            "Interaction term {} needs a path to the construct it moderates",
            &[&n(0)],
        ),
        ("interaction_incoming", 2) => tf(
            "Interaction term {} can't be explained by {}: remove that path",
            &[&n(0), &n(1)],
        ),
        ("main_effect_added", 2) => tf(
            "The path {} → {} was added: an interaction term needs the main effects of its predictor and moderator",
            &[&n(0), &n(1)],
        ),
        ("ipma_target", 1) => tf(
            "The IPMA target {} must be a construct something points at",
            &[&n(0)],
        ),
        ("ipma_negative_weights", 1) => tf(
            "{} has a negative outer weight, which makes its IPMA performance hard to read",
            &[&n(0)],
        ),
        ("ipma_unsupported", 0) => {
            t("IPMA was not run: it needs a model without interaction terms or higher-order constructs")
                .to_owned()
        }
        ("predict_unsupported", 0) => t(
            "PLSpredict was not run: it has no published method for interaction terms or higher-order constructs",
        )
        .to_owned(),
        ("mga_group_column", 1) => tf("The group column {} is not in the data", &[&n(0)]),
        ("mga_groups", 2) => tf(
            "{} needs at least two groups (it has {})",
            &[&n(0), &n(1)],
        ),
        ("mga_small_group", 3) => tf(
            "Group {} of {} has only {} cases (multigroup results are unstable below about 30)",
            &[&n(0), &n(1), &n(2)],
        ),
        ("no_indicators", 1) => tf("Construct {} has no indicators", &[&n(0)]),
        ("duplicate_indicator", 2) => {
            tf("Indicator {} is listed twice in {}", &[&n(0), &n(1)])
        }
        ("unknown_construct", 3) => tf(
            "Path {} → {}: there is no construct {}",
            &[&n(0), &n(1), &n(2)],
        ),
        ("self_path", 1) => tf("Construct {} has a path to itself", &[&n(0)]),
        ("path_and_back", 2) => tf(
            "Paths {} → {} and back make the model non-recursive",
            &[&n(0), &n(1)],
        ),
        ("no_paths", 1) => tf(
            "Construct {} has no structural paths: connect it to another construct",
            &[&n(0)],
        ),
        ("cycle", 1) => tf(
            "The structural model has a cycle through {} (PLS-SEM needs a recursive model)",
            &[&n(0)],
        ),
        // Warnings in the results.
        ("not_converged", 1) => tf(
            "The algorithm did not converge in {} iterations",
            &[&n(0)],
        ),
        ("rho_a_above_one", 1) => tf(
            "rho_A of {} is above 1 (an inadmissible PLSc solution)",
            &[&n(0)],
        ),
        ("correlation_above_one", 0) => t(
            "A corrected construct correlation is above 1 in absolute value (an inadmissible PLSc solution)",
        )
        .to_owned(),
        ("heywood_case", 1) => tf(
            "The consistent loading of {} is above 1 (a Heywood case)",
            &[&n(0)],
        ),
        ("bootstrap_failed", 2) => tf(
            "{} of {} bootstrap subsamples could not be estimated and were left out",
            &[&n(0), &n(1)],
        ),
        _ => english.to_owned(),
    }
}

/// The numbers drawn on the diagram.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiagramLabels {
    /// (from, to) → the coefficient, with the p value in brackets after a
    /// bootstrap, and whether it is significant (`None`: no bootstrap).
    pub paths: HashMap<(String, String), (String, Option<bool>)>,
    /// Endogenous construct → "R² 0.681".
    pub r2: HashMap<String, String>,
    /// Indicator → its loading (reflective) or weight (formative), and
    /// whether it is flagged (a loading below 0.708).
    pub outer: HashMap<String, (String, bool)>,
    /// (higher-order construct, dimension) → its loading or weight, with
    /// the p value after a bootstrap, and whether it is significant.
    pub dimensions: HashMap<(String, String), (String, Option<bool>)>,
}

/// The labels of `r` for the diagram.
pub fn diagram_labels(r: &Results, f: &Fmt) -> DiagramLabels {
    let mut out = DiagramLabels::default();
    let boot = r.bootstrap.as_ref();
    for p in &r.paths {
        let est = boot.and_then(|b| {
            b.paths
                .iter()
                .find(|e| e.from.as_deref() == Some(&p.from) && e.to.as_deref() == Some(&p.to))
        });
        let (text, sig) = match est.and_then(|e| f.p_of(e)) {
            Some(pv) => (
                format!("{} ({})", f.num(p.coefficient), f.num(Some(pv))),
                Some(pv < f.alpha),
            ),
            None => (f.num(p.coefficient), None),
        };
        out.paths
            .insert((p.from.clone(), p.to.clone()), (text, sig));
    }
    for c in &r.constructs {
        if c.r2.is_some() {
            out.r2.insert(c.name.clone(), format!("R² {}", f.num(c.r2)));
        }
    }
    for h in &r.higher_order {
        let formative = h.measurement == Measurement::Composite;
        for d in &h.dimensions {
            let v = if formative { d.weight } else { d.loading };
            let label = match d.estimate.as_ref().and_then(|e| f.p_of(e)) {
                Some(pv) => (
                    format!("{} ({})", f.num(v), f.num(Some(pv))),
                    Some(pv < f.alpha),
                ),
                None => (f.num(v), None),
            };
            out.dimensions
                .insert((h.name.clone(), d.name.clone()), label);
        }
    }
    for o in &r.outer {
        // A higher-order construct repeats its dimensions' indicators: the
        // boxes show the dimensions' own loadings.
        if r.higher_order.iter().any(|h| h.name == o.construct) {
            continue;
        }
        let Some(c) = r.construct(&o.construct) else {
            continue;
        };
        let (value, low) = if c.weights == WeightMode::ModeB {
            (o.weight, false)
        } else {
            let low = c.measurement == Measurement::Reflective
                && c.indicators.len() > 1
                && o.loading.is_some_and(|l| l.abs() < 0.708);
            (o.loading, low)
        };
        out.outer.insert(o.indicator.clone(), (f.num(value), low));
    }
    // Two-stage models: the dimensions' own indicators are measured in
    // stage one.
    if let Some(s1) = &r.stage1 {
        for o in &s1.outer {
            let dim = r
                .higher_order
                .iter()
                .any(|h| h.dimensions.iter().any(|d| d.name == o.construct));
            if !dim || out.outer.contains_key(&o.indicator) {
                continue;
            }
            let low = o.loading.is_some_and(|l| l.abs() < 0.708);
            out.outer
                .insert(o.indicator.clone(), (f.num(o.loading), low));
        }
    }
    out
}

/// One cell of a result table.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub text: String,
    /// The number, for Insert as sheet.
    pub value: Option<f64>,
    /// Outside the usual threshold.
    pub flag: bool,
}

impl Cell {
    pub fn text(s: impl Into<String>) -> Self {
        Self {
            text: s.into(),
            value: None,
            flag: false,
        }
    }

    pub(crate) fn num(f: &Fmt, x: Option<f64>) -> Self {
        Self {
            text: f.num(x),
            value: x.filter(|v| v.is_finite()),
            flag: false,
        }
    }

    pub(crate) fn flagged(mut self, flag: bool) -> Self {
        self.flag = flag && self.value.is_some();
        self
    }

    /// Flag a text cell (a "No").
    pub(crate) fn flagged_text(mut self, flag: bool) -> Self {
        self.flag = flag;
        self
    }
}

/// A result table with its title, column heads and a note on thresholds.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultTable {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    pub note: Option<String>,
}

impl ResultTable {
    pub(crate) fn new(title: &str, columns: Vec<String>) -> Self {
        Self {
            title: title.to_owned(),
            columns,
            rows: Vec::new(),
            note: None,
        }
    }

    pub(crate) fn note(mut self, note: &str) -> Self {
        self.note = Some(note.to_owned());
        self
    }

    /// The table as tab-separated text (its title first), the way
    /// spreadsheets copy cells.
    pub fn tsv(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.title);
        out.push('\n');
        out.push_str(&self.columns.join("\t"));
        out.push('\n');
        for row in &self.rows {
            let cells: Vec<&str> = row.iter().map(|c| c.text.as_str()).collect();
            out.push_str(&cells.join("\t"));
            out.push('\n');
        }
        out
    }
}

/// The results view's sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Measurement,
    HigherOrder,
    Discriminant,
    Structural,
    Mediation,
    Moderation,
    Fit,
    Predict,
    Ipma,
    Mga,
    Fimix,
}

impl Section {
    /// The sections every estimate has.
    pub const ALL: [Section; 4] = [
        Section::Measurement,
        Section::Discriminant,
        Section::Structural,
        Section::Fit,
    ];

    /// The sections `r` has, in the order the tabs show them.
    pub fn available(r: &Results) -> Vec<Section> {
        let mut v = vec![Section::Measurement];
        if !r.higher_order.is_empty() {
            v.push(Section::HigherOrder);
        }
        v.extend([Section::Discriminant, Section::Structural]);
        if !r.mediation.is_empty() {
            v.push(Section::Mediation);
        }
        if !r.interactions.is_empty() {
            v.push(Section::Moderation);
        }
        v.push(Section::Fit);
        if r.predict.is_some() {
            v.push(Section::Predict);
        }
        if r.ipma.is_some() {
            v.push(Section::Ipma);
        }
        if r.mga.is_some() {
            v.push(Section::Mga);
        }
        if r.fimix.is_some() {
            v.push(Section::Fimix);
        }
        v
    }

    pub fn label(self) -> &'static str {
        match self {
            Section::Measurement => t("Measurement"),
            Section::HigherOrder => t("Higher-order"),
            Section::Discriminant => t("Discriminant validity"),
            Section::Structural => t("Structural model"),
            Section::Mediation => t("Mediation"),
            Section::Moderation => t("Moderation"),
            Section::Fit => t("Model fit"),
            Section::Predict => "PLSpredict",
            Section::Ipma => "IPMA",
            Section::Mga => t("Multigroup"),
            Section::Fimix => "FIMIX-PLS",
        }
    }
}

/// Column heads: words are catalog keys (`tk`), symbols (`VIF`, `t`) are
/// kept as they are.
fn cols(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| t_dyn(n).to_owned()).collect()
}

/// `{names..., SE, t, p, CI}` heads after a bootstrap.
fn boot_cols(f: &Fmt, mut c: Vec<String>) -> Vec<String> {
    let pct = |x: f64| {
        let s = trim_pct(x);
        if f.comma { s.replace('.', ",") } else { s }
    };
    let lo = format!("{}%", pct(f.alpha / 2.0 * 100.0));
    let hi = format!("{}%", pct(100.0 - f.alpha / 2.0 * 100.0));
    c.extend([
        t("Mean").to_owned(),
        "SE".to_owned(),
        "t".to_owned(),
        if f.one_tailed {
            t("p (one-tailed)").to_owned()
        } else {
            t("p (two-tailed)").to_owned()
        },
        lo,
        hi,
    ]);
    c
}

fn trim_pct(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The bootstrap cells of `e` (mean, SE, t, p flagged when not
/// significant, CI).
fn boot_cells(f: &Fmt, e: Option<&Estimate>) -> Vec<Cell> {
    let Some(e) = e else {
        return (0..6).map(|_| Cell::text("–")).collect();
    };
    let p = f.p_of(e);
    vec![
        Cell::num(f, e.mean),
        Cell::num(f, e.se),
        Cell::num(f, e.t),
        Cell::num(f, p).flagged(p.is_some_and(|p| p >= f.alpha)),
        Cell::num(f, e.ci[0]),
        Cell::num(f, e.ci[1]),
    ]
}

fn find_pair<'a>(list: &'a [Estimate], from: &str, to: &str) -> Option<&'a Estimate> {
    list.iter()
        .find(|e| e.from.as_deref() == Some(from) && e.to.as_deref() == Some(to))
}

/// The tables of one section.
pub fn tables(r: &Results, section: Section, f: &Fmt) -> Vec<ResultTable> {
    match section {
        Section::Measurement => measurement(r, f),
        Section::Discriminant => discriminant(r, f),
        Section::Structural => structural(r, f),
        Section::Fit => fit(r, f),
        Section::HigherOrder => higher_order(r, f),
        Section::Mediation => mediation(r, f),
        Section::Moderation => moderation(r, f),
        Section::Predict => predict(r, f),
        Section::Ipma => ipma(r, f),
        Section::Mga => mga(r, f),
        Section::Fimix => fimix(r, f),
    }
}

fn yes_no(b: bool) -> Cell {
    Cell::text(if b { t("Yes") } else { t("No") })
}

fn higher_order(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let boot = r.bootstrap.is_some();
    let mut head = cols(&[
        tk("Higher-order construct"),
        tk("Dimension"),
        tk("Loading"),
        tk("Weight"),
        "VIF",
    ]);
    if boot {
        head.extend(cols(&["t", "p"]));
    }
    let mut dims = ResultTable::new(t("Dimensions of the higher-order constructs"), head).note(t(
        "A reflective higher-order construct is judged by its dimensions' loadings (0.708 or more), a formative one by their weights, p values and VIF (below 5). Flagged: loadings below 0.708, VIF of 5 or more, p values at or above the significance level.",
    ));
    for h in &r.higher_order {
        let formative = h.measurement == Measurement::Composite;
        for d in &h.dimensions {
            let mut row = vec![
                Cell::text(h.name.clone()),
                Cell::text(d.name.clone()),
                Cell::num(f, d.loading)
                    .flagged(!formative && d.loading.is_some_and(|l| l.abs() < 0.708)),
                Cell::num(f, d.weight),
                Cell::num(f, d.vif).flagged(d.vif.is_some_and(|v| v >= 5.0)),
            ];
            if boot {
                let e = d.estimate.as_ref();
                let p = e.and_then(|e| f.p_of(e));
                row.push(Cell::num(f, e.and_then(|e| e.t)));
                row.push(Cell::num(f, p).flagged(p.is_some_and(|p| p >= f.alpha)));
            }
            dims.rows.push(row);
        }
    }
    let mut out = vec![dims];
    if let Some(s1) = &r.stage1 {
        for mut table in measurement(s1, f) {
            table.title = tf("Stage one: {}", &[&table.title]);
            out.push(table);
        }
    }
    out
}

fn mediation_label(k: MediationKind) -> &'static str {
    match k {
        MediationKind::Full => t("Full mediation"),
        MediationKind::ComplementaryPartial => t("Partial mediation (complementary)"),
        MediationKind::CompetitivePartial => t("Partial mediation (competitive)"),
        MediationKind::DirectOnly => t("No mediation (direct effect only)"),
        MediationKind::NoEffect => t("No effect"),
    }
}

fn mediation(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let pct = |x: f64| {
        let s = trim_pct(x);
        if f.comma { s.replace('.', ",") } else { s }
    };
    let mut table = ResultTable::new(
        t("Mediation analysis"),
        vec![
            t("Indirect path").to_owned(),
            t("Indirect effect").to_owned(),
            "p".to_owned(),
            format!("{}%", pct(f.alpha / 2.0 * 100.0)),
            format!("{}%", pct(100.0 - f.alpha / 2.0 * 100.0)),
            t("Direct effect").to_owned(),
            "p".to_owned(),
            "VAF".to_owned(),
            t("Type").to_owned(),
        ],
    )
    .note(t(
        "An effect is significant when its bootstrap percentile interval excludes zero. Types after Zhao et al. (2010), as in Hair et al. (2022): indirect effect only = full mediation; both with the same sign = complementary partial mediation, opposite signs = competitive; direct effect only = no mediation. VAF = indirect / total effect.",
    ));
    for m in &r.mediation {
        let d = m.direct.as_ref();
        table.rows.push(vec![
            Cell::text(m.path.join(" → ")),
            Cell::num(f, m.indirect.original),
            Cell::num(f, f.p_of(&m.indirect)),
            Cell::num(f, m.indirect.ci[0]),
            Cell::num(f, m.indirect.ci[1]),
            Cell::num(f, d.and_then(|d| d.original)),
            Cell::num(f, d.and_then(|d| f.p_of(d))),
            Cell::num(f, m.vaf),
            Cell::text(mediation_label(m.kind)),
        ]);
    }
    vec![table]
}

fn moderation(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let boot = r.bootstrap.as_ref();
    let base = cols(&[tk("Interaction"), tk("Coefficient"), "f²"]);
    let head = if boot.is_some() {
        boot_cols(f, base)
    } else {
        base
    };
    let mut effects = ResultTable::new(t("Moderating effects"), head).note(t(
        "f² of 0.005, 0.01 and 0.025 are small, medium and large interaction effects (Kenny, 2018). Flagged: p values at or above the significance level.",
    ));
    let mut slopes = ResultTable::new(
        t("Simple slopes"),
        cols(&[tk("Path"), tk("Moderator level"), tk("Slope"), tk("Intercept")]),
    )
    .note(t(
        "The predictor's effect at the moderator's mean and one standard deviation below and above it (standardized scores).",
    ));
    for it in &r.interactions {
        let term = if it.quadratic {
            format!("{}² → {}", it.predictor, it.to)
        } else {
            format!("{} × {} → {}", it.predictor, it.moderator, it.to)
        };
        let mut row = vec![
            Cell::text(term),
            Cell::num(f, it.coefficient),
            Cell::num(f, it.f2),
        ];
        if let Some(b) = boot {
            row.extend(boot_cells(f, find_pair(&b.paths, &it.name, &it.to)));
        }
        effects.rows.push(row);
        for s in &it.slopes {
            let level = if s.moderator == 0.0 {
                tf("{} at its mean", &[&it.moderator])
            } else if s.moderator < 0.0 {
                tf("{} at −1 SD", &[&it.moderator])
            } else {
                tf("{} at +1 SD", &[&it.moderator])
            };
            slopes.rows.push(vec![
                Cell::text(format!("{} → {}", it.predictor, it.to)),
                Cell::text(level),
                Cell::num(f, s.slope),
                Cell::num(f, s.intercept),
            ]);
        }
    }
    let mut out = vec![effects, slopes];
    if !r.moderated_mediation.is_empty() {
        let base = cols(&[
            tk("Indirect path"),
            tk("Moderator"),
            tk("Statistic"),
            tk("Effect"),
        ]);
        let head = if boot.is_some() {
            boot_cols(f, base)
        } else {
            base
        };
        let mut mm = ResultTable::new(t("Moderated mediation"), head).note(t(
            "Index of moderated mediation: the interaction term's path times the indirect effect's other paths (Hayes, 2015); when its interval excludes zero, the indirect effect depends on the moderator. Conditional indirect effects: at the moderator's mean and one standard deviation below and above it.",
        ));
        for m in &r.moderated_mediation {
            let chain = m.path.join(" → ");
            if m.index.is_some() {
                let mut row = vec![
                    Cell::text(chain.clone()),
                    Cell::text(m.moderator.clone()),
                    Cell::text(t("Index of moderated mediation")),
                    Cell::num(f, m.index),
                ];
                if boot.is_some() {
                    row.extend(boot_cells(f, m.index_estimate.as_ref()));
                }
                mm.rows.push(row);
            }
            for c in &m.conditional {
                let level = if c.level == 0.0 {
                    tf("{} at its mean", &[&m.moderator])
                } else if c.level < 0.0 {
                    tf("{} at −1 SD", &[&m.moderator])
                } else {
                    tf("{} at +1 SD", &[&m.moderator])
                };
                let mut row = vec![
                    Cell::text(chain.clone()),
                    Cell::text(m.moderator.clone()),
                    Cell::text(level),
                    Cell::num(f, c.effect),
                ];
                if boot.is_some() {
                    row.extend(boot_cells(f, c.estimate.as_ref()));
                }
                mm.rows.push(row);
            }
        }
        out.push(mm);
    }
    out
}

fn predict(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let Some(p) = &r.predict else {
        return Vec::new();
    };
    let mut items = ResultTable::new(
        t("Indicators: out-of-sample prediction"),
        cols(&[
            tk("Indicator"),
            "Q²predict",
            "RMSE PLS",
            "RMSE LM",
            "MAE PLS",
            "MAE LM",
        ]),
    )
    .note(&tf(
        "{}-fold cross-validation, {} repetitions. Q²predict above 0 means the model predicts better than the mean. PLS below LM for all indicators: high predictive power; the majority: medium; a minority: low; none: none (Shmueli et al., 2019). Flagged: Q²predict of 0 or less, PLS RMSE above LM's.",
        &[&p.folds, &p.repetitions],
    ));
    for i in &p.indicators {
        let worse = matches!((i.pls_rmse, i.lm_rmse), (Some(a), Some(b)) if a > b);
        items.rows.push(vec![
            Cell::text(i.indicator.clone()),
            Cell::num(f, i.q2_predict).flagged(i.q2_predict.is_some_and(|q| q <= 0.0)),
            Cell::num(f, i.pls_rmse).flagged(worse),
            Cell::num(f, i.lm_rmse),
            Cell::num(f, i.pls_mae),
            Cell::num(f, i.lm_mae),
        ]);
    }
    let mut cons = ResultTable::new(
        t("Constructs: out-of-sample prediction"),
        cols(&[tk("Construct"), "Q²predict", "RMSE", "MAE"]),
    );
    for c in &p.constructs {
        cons.rows.push(vec![
            Cell::text(c.name.clone()),
            Cell::num(f, c.q2_predict).flagged(c.q2_predict.is_some_and(|q| q <= 0.0)),
            Cell::num(f, c.rmse),
            Cell::num(f, c.mae),
        ]);
    }
    let mut out = vec![items, cons];
    if !p.cvpat.is_empty() {
        let mut cv = ResultTable::new(
            "CVPAT",
            cols(&[
                tk("Construct"),
                tk("PLS loss"),
                tk("Difference vs IA"),
                "t (IA)",
                "p (IA)",
                tk("Difference vs LM"),
                "t (LM)",
                "p (LM)",
            ]),
        )
        .note(t(
            "Cross-validated predictive ability test (Liengaard et al., 2021): the average squared prediction error (loss) of PLS against the indicator averages (IA) and a linear model (LM); difference = PLS loss − benchmark loss, two-tailed paired t test. A negative, significant difference: PLS predicts better. Flagged: PLS not significantly better.",
        ));
        for c in &p.cvpat {
            let worse = |x: &kantor_pls::CvpatTest| {
                !(x.diff.is_some_and(|d| d < 0.0) && x.p.is_some_and(|q| q < f.alpha))
            };
            cv.rows.push(vec![
                Cell::text(
                    c.construct
                        .clone()
                        .unwrap_or_else(|| t("Overall").to_owned()),
                ),
                Cell::num(f, c.pls_loss),
                Cell::num(f, c.ia.diff).flagged(worse(&c.ia)),
                Cell::num(f, c.ia.t),
                Cell::num(f, c.ia.p),
                Cell::num(f, c.lm.diff).flagged(worse(&c.lm)),
                Cell::num(f, c.lm.t),
                Cell::num(f, c.lm.p),
            ]);
        }
        out.push(cv);
    }
    out
}

fn ipma(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let Some(ip) = &r.ipma else {
        return Vec::new();
    };
    let mut cons = ResultTable::new(
        &tf("Importance and performance for {}", &[&ip.target]),
        cols(&[tk("Construct"), tk("Importance"), tk("Performance")]),
    )
    .note(&tf(
        "Importance: the unstandardized total effect on {}; performance: the construct's mean on a 0–100 scale. Improve first what is high in importance and low in performance. Performance of {}: {}.",
        &[&ip.target, &ip.target, &f.num(ip.target_performance)],
    ));
    for c in &ip.constructs {
        cons.rows.push(vec![
            Cell::text(c.name.clone()),
            Cell::num(f, c.importance),
            Cell::num(f, c.performance),
        ]);
    }
    let mut items = ResultTable::new(
        t("Indicators: importance and performance"),
        cols(&[
            tk("Indicator"),
            tk("Construct"),
            tk("Importance"),
            tk("Performance"),
        ]),
    );
    for i in &ip.indicators {
        items.rows.push(vec![
            Cell::text(i.indicator.clone()),
            Cell::text(i.construct.clone()),
            Cell::num(f, i.importance),
            Cell::num(f, i.performance),
        ]);
    }
    vec![cons, items]
}

fn mga(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let Some(m) = &r.mga else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut groups = ResultTable::new(&tf("Groups of {}", &[&m.group]), cols(&[tk("Group"), "n"]));
    for g in &m.groups {
        groups.rows.push(vec![
            Cell::text(g.label.clone()),
            Cell {
                text: f.count(g.n),
                value: Some(g.n as f64),
                flag: false,
            },
        ]);
    }
    out.push(groups);
    for c in &m.comparisons {
        let mut paths = ResultTable::new(
            &tf("Path differences: {} vs {}", &[&c.a, &c.b]),
            vec![
                t("Path").to_owned(),
                format!("β {}", c.a),
                format!("β {}", c.b),
                t("Difference").to_owned(),
                t("p (permutation)").to_owned(),
                "p (PLS-MGA)".to_owned(),
                "p (Welch)".to_owned(),
                t("p (parametric)").to_owned(),
            ],
        )
        .note(&tf(
            "Two-tailed p values: permutation test ({} permutations), Henseler's PLS-MGA, Welch–Satterthwaite and parametric tests ({} bootstrap subsamples per group). Below the significance level, the path differs between the groups.",
            &[&f.count(m.permutations), &f.count(m.bootstrap)],
        ));
        for p in &c.paths {
            paths.rows.push(vec![
                Cell::text(format!("{} → {}", p.from, p.to)),
                Cell::num(f, p.a),
                Cell::num(f, p.b),
                Cell::num(f, p.diff),
                Cell::num(f, p.p_permutation),
                Cell::num(f, p.p_henseler_two),
                Cell::num(f, p.p_welch),
                Cell::num(f, p.p_parametric),
            ]);
        }
        out.push(paths);
        let mut others = ResultTable::new(
            &tf("Other differences: {} vs {}", &[&c.a, &c.b]),
            vec![
                t("Estimate").to_owned(),
                c.a.clone(),
                c.b.clone(),
                t("Difference").to_owned(),
                t("p (permutation)").to_owned(),
                "p (PLS-MGA)".to_owned(),
                "p (Welch)".to_owned(),
                t("p (parametric)").to_owned(),
            ],
        )
        .note(t(
            "R², indirect and total effects, outer loadings and weights compared with the same tests as the paths.",
        ));
        let chain = |p: &kantor_pls::MgaPath| {
            let mut v = vec![p.from.clone()];
            v.extend(p.via.iter().cloned());
            v.push(p.to.clone());
            v.join(" → ")
        };
        let labelled =
            c.r2.iter()
                .map(|p| (format!("R² {}", p.to), p))
                .chain(
                    c.total_indirect
                        .iter()
                        .map(|p| (tf("{} (total indirect)", &[&chain(p)]), p)),
                )
                .chain(
                    c.specific_indirect
                        .iter()
                        .map(|p| (tf("{} (indirect)", &[&chain(p)]), p)),
                )
                .chain(c.total.iter().map(|p| (tf("{} (total)", &[&chain(p)]), p)))
                .chain(
                    c.loadings
                        .iter()
                        .map(|p| (tf("{} ← {} (loading)", &[&p.to, &p.from]), p)),
                )
                .chain(
                    c.weights
                        .iter()
                        .map(|p| (tf("{} ← {} (weight)", &[&p.to, &p.from]), p)),
                );
        for (label, p) in labelled {
            others.rows.push(vec![
                Cell::text(label),
                Cell::num(f, p.a),
                Cell::num(f, p.b),
                Cell::num(f, p.diff),
                Cell::num(f, p.p_permutation),
                Cell::num(f, p.p_henseler_two),
                Cell::num(f, p.p_welch),
                Cell::num(f, p.p_parametric),
            ]);
        }
        if !others.rows.is_empty() {
            out.push(others);
        }
        if let Some(mi) = &c.micom {
            let mut step2 = ResultTable::new(
                &tf("MICOM step 2 (compositional invariance): {} vs {}", &[&c.a, &c.b]),
                cols(&[tk("Construct"), "c", tk("5% quantile"), "p", tk("Invariant")]),
            )
            .note(t(
                "Step 1 (configural invariance) holds: the same indicators, data treatment and algorithm in both groups. Step 2 holds when c is not below the 5% quantile of its permutation distribution. Flagged: not invariant.",
            ));
            let mut step3 = ResultTable::new(
                &tf("MICOM step 3 (equal means and variances): {} vs {}", &[&c.a, &c.b]),
                cols(&[
                    tk("Construct"),
                    tk("Mean difference"),
                    "2.5%",
                    "97.5%",
                    tk("Equal"),
                    tk("Log variance ratio"),
                    "2.5%",
                    "97.5%",
                    tk("Equal"),
                ]),
            )
            .note(t(
                "Equal when the difference lies within its permutation interval. Steps 1 and 2 (partial invariance) are enough to compare the groups' path coefficients; with step 3 too (full invariance) the groups may be pooled.",
            ));
            for k in &mi.constructs {
                step2.rows.push(vec![
                    Cell::text(k.name.clone()),
                    Cell::num(f, k.c),
                    Cell::num(f, k.c_quantile),
                    Cell::num(f, k.c_p),
                    yes_no(k.compositional).flagged_text(!k.compositional),
                ]);
                step3.rows.push(vec![
                    Cell::text(k.name.clone()),
                    Cell::num(f, k.mean_diff),
                    Cell::num(f, k.mean_ci[0]),
                    Cell::num(f, k.mean_ci[1]),
                    yes_no(k.equal_mean).flagged_text(!k.equal_mean),
                    Cell::num(f, k.var_diff),
                    Cell::num(f, k.var_ci[0]),
                    Cell::num(f, k.var_ci[1]),
                    yes_no(k.equal_var).flagged_text(!k.equal_var),
                ]);
            }
            out.push(step2);
            out.push(step3);
        }
    }
    out
}

fn fimix(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let Some(fx) = &r.fimix else {
        return Vec::new();
    };
    let mut fit = ResultTable::new(
        t("FIMIX-PLS: fit by number of segments"),
        cols(&[
            tk("Segments"),
            "LnL",
            "AIC",
            "AIC3",
            "AIC4",
            "BIC",
            "CAIC",
            "HQ",
            "MDL5",
            "EN",
        ]),
    )
    .note(&tf(
        "{} EM starts per number of segments. Choose the number of segments where AIC3 and CAIC agree, with EN above 0.50 (Sarstedt et al., 2011); then explain the segments with observed variables (multigroup analysis). Flagged: EN below 0.50.",
        &[&fx.starts],
    ));
    for sol in &fx.solutions {
        fit.rows.push(vec![
            Cell {
                text: sol.segments.to_string(),
                value: Some(sol.segments as f64),
                flag: false,
            },
            Cell::num(f, sol.ln_l),
            Cell::num(f, sol.aic),
            Cell::num(f, sol.aic3),
            Cell::num(f, sol.aic4),
            Cell::num(f, sol.bic),
            Cell::num(f, sol.caic),
            Cell::num(f, sol.hq),
            Cell::num(f, sol.mdl5),
            Cell::num(f, sol.en).flagged(sol.en.is_some_and(|e| e < 0.5)),
        ]);
    }
    let mut out = vec![fit];
    for sol in fx.solutions.iter().filter(|s| s.segments > 1) {
        let mut head = vec![String::new()];
        head.extend((1..=sol.segments).map(|i| tf("Segment {}", &[&i])));
        let mut table = ResultTable::new(&tf("{} segments", &[&sol.segments]), head);
        let mut size = vec![Cell::text(t("Size"))];
        size.extend(sol.detail.iter().map(|d| Cell::num(f, Some(d.size))));
        table.rows.push(size);
        if let Some(first) = sol.detail.first() {
            for (i, p) in first.paths.iter().enumerate() {
                let mut row = vec![Cell::text(format!("{} → {}", p.from, p.to))];
                row.extend(
                    sol.detail
                        .iter()
                        .map(|d| Cell::num(f, d.paths.get(i).and_then(|x| x.coefficient))),
                );
                table.rows.push(row);
            }
            for (i, q) in first.r2.iter().enumerate() {
                let mut row = vec![Cell::text(format!("R² {}", q.construct))];
                row.extend(
                    sol.detail
                        .iter()
                        .map(|d| Cell::num(f, d.r2.get(i).and_then(|x| x.r2))),
                );
                table.rows.push(row);
            }
        }
        out.push(table);
    }
    out
}

/// A small chart the results view draws (no GPUI here): lines and labelled
/// points in data coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct Plot {
    pub title: String,
    pub x_label: String,
    pub y_label: String,
    pub x: [f64; 2],
    pub y: [f64; 2],
    /// Series of points joined by lines, with their legend labels.
    pub lines: Vec<(String, Vec<(f64, f64)>)>,
    /// Labelled points.
    pub points: Vec<(String, f64, f64)>,
    /// Dashed guides: `Some(x)` vertical, `None, Some(y)` horizontal.
    pub guides: Vec<(Option<f64>, Option<f64>)>,
}

/// The charts of a section: simple slopes (moderation), the
/// importance-performance map (IPMA).
pub fn plots(r: &Results, section: Section) -> Vec<Plot> {
    match section {
        Section::Moderation => r
            .interactions
            .iter()
            .map(|it| {
                if it.quadratic {
                    // The curve y = b_x x + b_xx x² from −2 to +2 SD.
                    let (bx, bxx) = (
                        it.predictor_effect.unwrap_or(0.0),
                        it.coefficient.unwrap_or(0.0),
                    );
                    let pts: Vec<(f64, f64)> = (0..=40)
                        .map(|k| {
                            let x = -2.0 + 0.1 * f64::from(k);
                            (x, bx * x + bxx * x * x)
                        })
                        .collect();
                    let (lo, hi) = pts
                        .iter()
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                            (a.min(p.1), b.max(p.1))
                        });
                    let pad = ((hi - lo) * 0.15).max(0.1);
                    return Plot {
                        title: tf("Quadratic effect: {} → {}", &[&it.predictor, &it.to]),
                        x_label: it.predictor.clone(),
                        y_label: it.to.clone(),
                        x: [-2.0, 2.0],
                        y: [lo - pad, hi + pad],
                        lines: vec![(it.to.clone(), pts)],
                        points: Vec::new(),
                        guides: Vec::new(),
                    };
                }
                let lines: Vec<(String, Vec<(f64, f64)>)> = it
                    .slopes
                    .iter()
                    .map(|s| {
                        let y = |x: f64| s.intercept.unwrap_or(0.0) + s.slope.unwrap_or(0.0) * x;
                        let label = if s.moderator == 0.0 {
                            tf("{} at its mean", &[&it.moderator])
                        } else if s.moderator < 0.0 {
                            tf("{} at −1 SD", &[&it.moderator])
                        } else {
                            tf("{} at +1 SD", &[&it.moderator])
                        };
                        (label, vec![(-1.0, y(-1.0)), (1.0, y(1.0))])
                    })
                    .collect();
                let ys = lines.iter().flat_map(|l| l.1.iter().map(|p| p.1));
                let (lo, hi) = ys.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(v), b.max(v))
                });
                let pad = ((hi - lo) * 0.15).max(0.1);
                Plot {
                    title: tf("Simple slopes: {} → {}", &[&it.predictor, &it.to]),
                    x_label: it.predictor.clone(),
                    y_label: it.to.clone(),
                    x: [-1.0, 1.0],
                    y: [lo - pad, hi + pad],
                    lines,
                    points: Vec::new(),
                    guides: Vec::new(),
                }
            })
            .collect(),
        Section::Ipma => {
            let Some(ip) = &r.ipma else {
                return Vec::new();
            };
            let pts: Vec<(String, f64, f64)> = ip
                .constructs
                .iter()
                .filter_map(|c| Some((c.name.clone(), c.importance?, c.performance?)))
                .collect();
            if pts.is_empty() {
                return Vec::new();
            }
            let n = pts.len() as f64;
            let mean_x = pts.iter().map(|p| p.1).sum::<f64>() / n;
            let mean_y = pts.iter().map(|p| p.2).sum::<f64>() / n;
            let max_x = pts.iter().map(|p| p.1).fold(0.0f64, f64::max);
            let min_y = pts.iter().map(|p| p.2).fold(100.0f64, f64::min);
            let max_y = pts.iter().map(|p| p.2).fold(0.0f64, f64::max);
            let lo = ((min_y - 10.0) / 10.0).floor() * 10.0;
            let hi = ((max_y + 10.0) / 10.0).ceil() * 10.0;
            vec![Plot {
                title: tf("Importance-performance map: {}", &[&ip.target]),
                x_label: t("Importance").to_owned(),
                y_label: t("Performance").to_owned(),
                x: [
                    0.0f64.min(pts.iter().map(|p| p.1).fold(0.0, f64::min)),
                    max_x * 1.15 + 1e-9,
                ],
                y: [lo.max(0.0), hi.min(100.0)],
                lines: Vec::new(),
                points: pts,
                guides: vec![(Some(mean_x), None), (None, Some(mean_y))],
            }]
        }
        _ => Vec::new(),
    }
}

fn type_label(c: &kantor_pls::ConstructResult) -> String {
    match (c.measurement, c.weights) {
        (Measurement::Reflective, _) => t("Reflective").to_owned(),
        (Measurement::Composite, WeightMode::ModeB) => t("Formative (Mode B)").to_owned(),
        (Measurement::Composite, WeightMode::ModeA) => t("Composite (Mode A)").to_owned(),
    }
}

fn measurement(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let boot = r.bootstrap.as_ref();
    let mut head = cols(&[
        tk("Construct"),
        tk("Indicator"),
        tk("Loading"),
        tk("Weight"),
        "VIF",
    ]);
    if boot.is_some() {
        head.extend(cols(&["t", "p"]));
    }
    let mut outer = ResultTable::new(t("Outer loadings and weights"), head).note(t(
        "Flagged: reflective loadings below 0.708, VIF of 5 or more; after a bootstrap, p values at or above the significance level (the loading's for reflective constructs, the weight's for formative ones).",
    ));
    for o in &r.outer {
        let c = r.construct(&o.construct);
        let reflective = c.is_some_and(|c| c.measurement == Measurement::Reflective);
        let mode_b = c.is_some_and(|c| c.weights == WeightMode::ModeB);
        let many = c.is_some_and(|c| c.indicators.len() > 1);
        let mut row = vec![
            Cell::text(o.construct.clone()),
            Cell::text(o.indicator.clone()),
            Cell::num(f, o.loading)
                .flagged(reflective && many && o.loading.is_some_and(|l| l.abs() < 0.708)),
            Cell::num(f, o.weight),
            Cell::num(f, o.vif).flagged(o.vif.is_some_and(|v| v >= 5.0)),
        ];
        if let Some(b) = boot {
            let list = if mode_b { &b.weights } else { &b.loadings };
            let e = list.iter().find(|e| {
                e.indicator.as_deref() == Some(o.indicator.as_str())
                    && e.construct.as_deref() == Some(o.construct.as_str())
            });
            let p = e.and_then(|e| f.p_of(e));
            row.push(Cell::num(f, e.and_then(|e| e.t)));
            row.push(Cell::num(f, p).flagged(many && p.is_some_and(|p| p >= f.alpha)));
        }
        outer.rows.push(row);
    }
    let mut rel = ResultTable::new(
        t("Reliability and convergent validity"),
        cols(&[
            tk("Construct"),
            tk("Type"),
            tk("Cronbach's alpha"),
            "rho_A",
            "rho_C",
            "AVE",
        ]),
    )
    .note(t(
        "Flagged: alpha, rho_A or rho_C below 0.70, rho_C above 0.95, AVE below 0.50. Formative constructs have no reliability.",
    ));
    for c in &r.constructs {
        let single = c.indicators.len() < 2;
        let low = |x: Option<f64>| !single && x.is_some_and(|v| v < 0.7);
        rel.rows.push(vec![
            Cell::text(c.name.clone()),
            Cell::text(type_label(c)),
            Cell::num(f, c.alpha).flagged(low(c.alpha)),
            Cell::num(f, c.rho_a).flagged(low(c.rho_a)),
            Cell::num(f, c.rho_c)
                .flagged(low(c.rho_c) || (!single && c.rho_c.is_some_and(|v| v > 0.95))),
            Cell::num(f, c.ave).flagged(!single && c.ave.is_some_and(|v| v < 0.5)),
        ]);
    }
    vec![rel, outer]
}

/// A lower-triangle matrix table; `flag(row, col, value)`.
fn matrix(
    title: &str,
    m: &kantor_pls::Table,
    f: &Fmt,
    flag: impl Fn(usize, usize, f64) -> bool,
) -> ResultTable {
    let mut head = vec![String::new()];
    head.extend(m.cols.iter().cloned());
    let mut table = ResultTable::new(title, head);
    for (i, name) in m.rows.iter().enumerate() {
        let mut row = vec![Cell::text(name.clone())];
        for (j, v) in m.values[i].iter().enumerate() {
            row.push(Cell::num(f, *v).flagged(v.is_some_and(|v| flag(i, j, v))));
        }
        table.rows.push(row);
    }
    table
}

fn discriminant(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let fl = &r.fornell_larcker;
    let diag = |i: usize| {
        fl.values
            .get(i)
            .and_then(|row| row.get(i).copied().flatten())
    };
    let fornell = matrix(t("Fornell–Larcker criterion"), fl, f, |i, j, v| {
        i != j
            && (diag(i).is_some_and(|d| v.abs() > d) || diag(j).is_some_and(|d| v.abs() > d))
    })
    .note(t(
        "The square root of each construct's AVE (diagonal) should exceed its correlations with the other constructs; flagged where it doesn't.",
    ));
    let htmt = matrix(
        t("Heterotrait–monotrait ratio (HTMT)"),
        &r.htmt,
        f,
        |_, _, v| v > 0.85,
    )
    .note(t(
        "Flagged: above 0.85 (0.90 is the limit for conceptually similar constructs).",
    ));
    let mut out = vec![fornell, htmt];
    if let Some(b) = r.bootstrap.as_ref().filter(|b| !b.htmt.is_empty()) {
        let mut ci = ResultTable::new(
            t("HTMT confidence intervals"),
            cols(&[tk("Constructs"), "HTMT", tk("Mean"), tk("Upper bound (one-sided)")]),
        )
        .note(t(
            "Discriminant validity holds when the one-sided upper bound is below 0.90 (flagged at 0.85 or more).",
        ));
        for e in &b.htmt {
            ci.rows.push(vec![
                Cell::text(format!(
                    "{} ↔ {}",
                    e.from.as_deref().unwrap_or(""),
                    e.to.as_deref().unwrap_or("")
                )),
                Cell::num(f, e.original),
                Cell::num(f, e.mean),
                Cell::num(f, e.upper_one_sided)
                    .flagged(e.upper_one_sided.is_some_and(|u| u >= 0.85)),
            ]);
        }
        out.push(ci);
    }
    let cl = &r.cross_loadings;
    let own: Vec<Option<usize>> = cl
        .rows
        .iter()
        .map(|ind| {
            let c = r.outer(ind).map(|o| o.construct.as_str())?;
            cl.cols.iter().position(|x| x == c)
        })
        .collect();
    let mut head = vec![t("Indicator").to_owned()];
    head.extend(cl.cols.iter().cloned());
    let mut cross = ResultTable::new(t("Cross-loadings"), head).note(t(
        "Each indicator should load highest on its own construct; flagged where another construct's loading is as high.",
    ));
    for (i, ind) in cl.rows.iter().enumerate() {
        let mine = own[i].and_then(|c| cl.values[i][c]);
        let mut row = vec![Cell::text(ind.clone())];
        for (j, v) in cl.values[i].iter().enumerate() {
            let other = Some(j) != own[i];
            row.push(
                Cell::num(f, *v)
                    .flagged(other && mine.is_some_and(|m| v.is_some_and(|v| v.abs() >= m.abs()))),
            );
        }
        cross.rows.push(row);
    }
    out.push(cross);
    out
}

fn structural(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let boot = r.bootstrap.as_ref();
    let base = cols(&[tk("Path"), tk("Coefficient"), "f²", "VIF"]);
    let head = if boot.is_some() {
        boot_cols(f, base)
    } else {
        base
    };
    let mut paths = ResultTable::new(t("Path coefficients"), head).note(t(
        "f² of 0.02, 0.15 and 0.35 are small, medium and large effects. Flagged: inner VIF of 5 or more; after a bootstrap, p values at or above the significance level.",
    ));
    for p in &r.paths {
        let mut row = vec![
            Cell::text(format!("{} → {}", p.from, p.to)),
            Cell::num(f, p.coefficient),
            Cell::num(f, p.f2),
            Cell::num(f, p.vif).flagged(p.vif.is_some_and(|v| v >= 5.0)),
        ];
        if let Some(b) = boot {
            row.extend(boot_cells(f, find_pair(&b.paths, &p.from, &p.to)));
        }
        paths.rows.push(row);
    }
    let mut head = cols(&[tk("Construct"), "R²", tk("Adjusted R²")]);
    if boot.is_some() {
        head.push("p".to_owned());
    }
    let mut r2 = ResultTable::new(t("Coefficient of determination (R²)"), head).note(t(
        "R² of 0.25, 0.50 and 0.75 are weak, moderate and substantial (Hair et al.).",
    ));
    for c in r.constructs.iter().filter(|c| c.r2.is_some()) {
        let mut row = vec![
            Cell::text(c.name.clone()),
            Cell::num(f, c.r2),
            Cell::num(f, c.r2_adj),
        ];
        if let Some(b) = boot {
            let e =
                b.r2.iter()
                    .find(|e| e.construct.as_deref() == Some(c.name.as_str()));
            row.push(Cell::num(f, e.and_then(|e| f.p_of(e))));
        }
        r2.rows.push(row);
    }
    let mut out = vec![paths, r2];
    let effect_head = |first: &'static str| {
        let base = cols(&[first, tk("Effect")]);
        if boot.is_some() {
            boot_cols(f, base)
        } else {
            base
        }
    };
    if !r.effects.specific_indirect.is_empty() {
        let mut t1 = ResultTable::new(t("Specific indirect effects"), effect_head(tk("Path")));
        for (k, e) in r.effects.specific_indirect.iter().enumerate() {
            let mut row = vec![Cell::text(e.path.join(" → ")), Cell::num(f, e.effect)];
            if let Some(b) = boot {
                let est = b
                    .specific_indirect
                    .iter()
                    .find(|x| x.path.as_ref() == Some(&e.path))
                    .or_else(|| b.specific_indirect.get(k));
                row.extend(boot_cells(f, est));
            }
            t1.rows.push(row);
        }
        out.push(t1);
    }
    for (title, list, est) in [
        (
            t("Total indirect effects"),
            &r.effects.total_indirect,
            boot.map(|b| &b.total_indirect),
        ),
        (t("Total effects"), &r.effects.total, boot.map(|b| &b.total)),
    ] {
        if list.is_empty() {
            continue;
        }
        let mut table = ResultTable::new(title, effect_head(tk("Path")));
        for e in list {
            let mut row = vec![
                Cell::text(format!("{} → {}", e.from, e.to)),
                Cell::num(f, e.effect),
            ];
            if let Some(est) = est {
                row.extend(boot_cells(f, find_pair(est, &e.from, &e.to)));
            }
            table.rows.push(row);
        }
        out.push(table);
    }
    out
}

fn fit(r: &Results, f: &Fmt) -> Vec<ResultTable> {
    let mut fit = ResultTable::new(
        t("Model fit"),
        cols(&[tk("Measure"), tk("Saturated model"), tk("Estimated model")]),
    )
    .note(t("Flagged: SRMR of 0.08 or more."));
    let (s, e) = (&r.fit.saturated, &r.fit.estimated);
    let srmr_flag = |x: Option<f64>| x.is_some_and(|v| v >= 0.08);
    fit.rows.push(vec![
        Cell::text("SRMR"),
        Cell::num(f, s.srmr).flagged(srmr_flag(s.srmr)),
        Cell::num(f, e.srmr).flagged(srmr_flag(e.srmr)),
    ]);
    for (name, a, b) in [
        ("d_ULS", s.d_uls, e.d_uls),
        ("d_G", s.d_g, e.d_g),
        ("Chi²", s.chi2, e.chi2),
        ("NFI", s.nfi, e.nfi),
    ] {
        fit.rows
            .push(vec![Cell::text(name), Cell::num(f, a), Cell::num(f, b)]);
    }
    let mut info = ResultTable::new(t("Estimation"), cols(&[tk("Setting"), tk("Value")]));
    let algo = match r.algorithm {
        kantor_pls::Algorithm::Pls => "PLS-SEM",
        kantor_pls::Algorithm::Plsc => t("Consistent PLS (PLSc)"),
    };
    let scheme = match r.weighting {
        kantor_pls::Weighting::Path => t("Path"),
        kantor_pls::Weighting::Centroid => t("Centroid"),
        kantor_pls::Weighting::Factorial => t("Factorial"),
    };
    let count = |n: usize| Cell {
        text: n.to_string(),
        value: Some(n as f64),
        flag: false,
    };
    info.rows
        .push(vec![Cell::text(t("Algorithm")), Cell::text(algo)]);
    info.rows
        .push(vec![Cell::text(t("Weighting scheme")), Cell::text(scheme)]);
    info.rows
        .push(vec![Cell::text(t("Cases used")), count(r.n)]);
    info.rows.push(vec![
        Cell::text(t("Rows left out (missing values)")),
        count(r.dropped),
    ]);
    info.rows.push(vec![
        Cell::text(t("Missing values replaced")),
        count(r.replaced),
    ]);
    info.rows
        .push(vec![Cell::text(t("Iterations")), count(r.iterations)]);
    info.rows.push(vec![
        Cell::text(t("Converged")),
        Cell::text(if r.converged { t("Yes") } else { t("No") }),
    ]);
    if let Some(b) = &r.bootstrap {
        info.rows.push(vec![
            Cell::text(t("Bootstrap subsamples")),
            count(b.samples),
        ]);
        info.rows.push(vec![
            Cell::text(t("Subsamples that failed")),
            count(b.failed),
        ]);
        info.rows
            .push(vec![Cell::text(t("Seed")), count(b.seed as usize)]);
    }
    let mut out = vec![fit, info];
    if !r.warnings.is_empty() {
        let mut w = ResultTable::new(t("Warnings"), cols(&[tk("Warning")]));
        for (i, text) in r.warnings.iter().enumerate() {
            let text = match r.warning_codes.get(i) {
                Some(c) if r.warning_codes.len() == r.warnings.len() => {
                    engine_message(c.code, &c.args, text, f.comma)
                }
                _ => text.clone(),
            };
            w.rows.push(vec![Cell::text(text)]);
        }
        out.push(w);
    }
    out
}

/// Result tables laid out on a worksheet (Insert as new sheet): one under
/// the other, a blank row between, from A1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetCells {
    /// `(row, col, input)`: numbers in English notation, text kept as text.
    pub cells: Vec<(u32, u32, String)>,
    /// Rows to make bold: `(row, first col, last col)`.
    pub bold: Vec<(u32, u32, u32)>,
    /// Number cells (shown with three decimals).
    pub numbers: Vec<(u32, u32)>,
    /// Flagged cells (filled).
    pub flagged: Vec<(u32, u32)>,
    /// The widest table's column count.
    pub cols: u32,
}

/// Where each table's cells go on a new sheet.
pub fn sheet_cells(tables: &[ResultTable]) -> SheetCells {
    let mut out = SheetCells::default();
    let mut row = 0u32;
    let text = |s: &str| {
        if s.starts_with('=') || s.trim().parse::<f64>().is_ok() {
            format!("'{s}")
        } else {
            s.to_owned()
        }
    };
    for t in tables {
        out.cells.push((row, 0, text(&t.title)));
        out.bold.push((row, 0, 0));
        row += 1;
        let last = t.columns.len().saturating_sub(1) as u32;
        for (j, c) in t.columns.iter().enumerate() {
            if !c.is_empty() {
                out.cells.push((row, j as u32, text(c)));
            }
        }
        out.bold.push((row, 0, last));
        out.cols = out.cols.max(t.columns.len() as u32);
        row += 1;
        for r in &t.rows {
            for (j, cell) in r.iter().enumerate() {
                let col = j as u32;
                match cell.value {
                    Some(v) => {
                        let v = (v * 1e6).round() / 1e6;
                        out.cells.push((row, col, format!("{v}")));
                        out.numbers.push((row, col));
                    }
                    None if cell.text.is_empty() || cell.text == "–" => {}
                    None => out.cells.push((row, col, text(&cell.text))),
                }
                if cell.flag {
                    out.flagged.push((row, col));
                }
            }
            row += 1;
        }
        if let Some(note) = &t.note {
            out.cells.push((row, 0, text(note)));
            row += 1;
        }
        row += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kantor_pls::{Bootstrap, Construct, Data, Model, Options, Path, estimate};

    /// Two blocks of three items: X → Y, one weak item on Y.
    fn results(boot: bool) -> Results {
        let n = 120;
        let mut rows = Vec::new();
        let mut seed: u64 = 7;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) as f64 / (1u64 << 31) as f64) - 0.5
        };
        for _ in 0..n {
            let x = rnd() * 2.0;
            let y = 0.6 * x + rnd();
            rows.push(vec![
                x + rnd() * 0.5,
                x + rnd() * 0.5,
                x + rnd() * 0.5,
                y + rnd() * 0.5,
                y + rnd() * 0.5,
                y * 0.2 + rnd() * 2.0,
            ]);
        }
        let names = ["x1", "x2", "x3", "y1", "y2", "y3"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let data = Data::new(names, rows).unwrap();
        let model = Model {
            constructs: vec![
                Construct::reflective("X", &["x1", "x2", "x3"]),
                Construct::reflective("Y", &["y1", "y2", "y3"]),
            ],
            paths: vec![Path::new("X", "Y")],
            ..Default::default()
        };
        let opts = Options {
            bootstrap: boot.then(|| Bootstrap {
                samples: 100,
                ..Default::default()
            }),
            ..Default::default()
        };
        estimate(&data, &model, &opts).unwrap()
    }

    #[std::prelude::v1::test]
    fn engine_messages_by_code() {
        let args = vec!["Q1".to_owned(), "12".to_owned(), "8.5".to_owned()];
        // English: the UI's own wording, the number as given.
        assert_eq!(
            engine_message("missing_values", &args, "x", false),
            "Q1 has 12 missing values (8.5% of rows)"
        );
        assert_eq!(
            engine_message("missing_values", &args, "x", true),
            "Q1 has 12 missing values (8,5% of rows)"
        );
        // Unknown codes, or the wrong number of arguments: the engine's text.
        assert_eq!(engine_message("new_check", &args, "as is", false), "as is");
        assert_eq!(engine_message("no_paths", &[], "as is", false), "as is");
        // Every code kantor_pls gives a finding has a wording here.
        let d = kantor_pls::Data::new(
            vec!["a".into(), "b".into()],
            vec![
                vec![1.0, 2.0],
                vec![2.0, 1.0],
                vec![3.0, 5.0],
                vec![4.0, 3.0],
            ],
        )
        .unwrap();
        let m = Model {
            constructs: vec![
                Construct::reflective("A", &["a"]),
                Construct::reflective("B", &["b"]),
            ],
            ..Default::default()
        };
        let f = kantor_pls::check(&d, &m, &Options::default());
        assert_eq!(f[0].check, "no_paths");
        assert_eq!(
            engine_message(f[0].check, &f[0].args, &f[0].message, false),
            "Construct A has no structural paths: connect it to another construct"
        );
    }

    #[std::prelude::v1::test]
    fn numbers_and_p_values() {
        let f = Fmt::default();
        assert_eq!(f.num(Some(0.81249)), "0.812");
        assert_eq!(f.num(Some(-0.0001)), "0.000");
        assert_eq!(f.num(None), "–");
        let id = Fmt {
            comma: true,
            ..Fmt::default()
        };
        assert_eq!(id.num(Some(1.5)), "1,500");
        assert_eq!(id.count(5000), "5.000");
        assert_eq!(f.count(12345), "12,345");
        assert_eq!(f.count(150), "150");
        let e = Estimate {
            p: Some(0.04),
            p_one_tailed: Some(0.02),
            ..Default::default()
        };
        assert_eq!(f.p_of(&e), Some(0.04));
        let one = Fmt {
            one_tailed: true,
            ..f
        };
        assert_eq!(one.p_of(&e), Some(0.02));
        assert_eq!(trim_pct(2.5), "2.5");
        assert_eq!(trim_pct(97.5), "97.5");
        assert_eq!(trim_pct(5.0), "5");
    }

    #[std::prelude::v1::test]
    fn diagram_labels_follow_the_results() {
        let r = results(false);
        let f = Fmt::default();
        let l = diagram_labels(&r, &f);
        let (text, sig) = &l.paths[&("X".to_owned(), "Y".to_owned())];
        assert_eq!(*text, f.num(r.paths[0].coefficient));
        assert_eq!(*sig, None);
        assert_eq!(
            l.r2["Y"],
            format!("R² {}", f.num(r.construct("Y").unwrap().r2))
        );
        assert!(!l.r2.contains_key("X"));
        // The weak item is flagged.
        assert!(l.outer["y3"].1, "{:?}", l.outer["y3"]);
        assert!(!l.outer["x1"].1);
        // After a bootstrap the p value follows in brackets.
        let r = results(true);
        let l = diagram_labels(&r, &f);
        let (text, sig) = &l.paths[&("X".to_owned(), "Y".to_owned())];
        assert!(text.contains(" ("), "{text}");
        assert_eq!(*sig, Some(true));
    }

    #[std::prelude::v1::test]
    fn tables_flag_thresholds_and_copy_as_tsv() {
        let r = results(true);
        let f = Fmt::default();
        for s in Section::ALL {
            let tables = tables(&r, s, &f);
            assert!(!tables.is_empty());
            for t in &tables {
                for row in &t.rows {
                    assert_eq!(row.len(), t.columns.len(), "{}", t.title);
                }
            }
        }
        let m = tables(&r, Section::Measurement, &f);
        let outer = &m[1];
        let y3 = outer.rows.iter().find(|r| r[1].text == "y3").unwrap();
        assert!(y3[2].flag);
        let tsv = outer.tsv();
        assert!(tsv.starts_with(&format!("{}\n", outer.title)));
        assert_eq!(tsv.lines().count(), 2 + 6);
        let s = tables(&r, Section::Structural, &f);
        assert_eq!(s[0].rows.len(), 1);
        assert_eq!(s[0].rows[0][0].text, "X → Y");
        assert!(s[0].rows[0][1].value.is_some());
        let fit = tables(&r, Section::Fit, &f);
        assert_eq!(fit[0].rows.len(), 5);
    }

    #[std::prelude::v1::test]
    fn tables_go_on_a_sheet_one_under_another() {
        let t1 = ResultTable {
            title: "First".into(),
            columns: vec!["".into(), "B".into()],
            rows: vec![vec![
                Cell::text("2024"),
                Cell {
                    text: "0.812".into(),
                    value: Some(0.81234567),
                    flag: true,
                },
            ]],
            note: Some("Note".into()),
        };
        let mut t2 = t1.clone();
        t2.title = "Second".into();
        t2.note = None;
        let s = sheet_cells(&[t1, t2]);
        assert_eq!(s.cells[0], (0, 0, "First".into()));
        assert_eq!(s.cells[1], (1, 1, "B".into()));
        assert_eq!(s.cells[2], (2, 0, "'2024".into()));
        assert_eq!(s.cells[3], (2, 1, "0.812346".into()));
        assert_eq!(s.cells[4], (3, 0, "Note".into()));
        // A blank row, then the second table.
        assert_eq!(s.cells[5], (5, 0, "Second".into()));
        assert_eq!(s.numbers, vec![(2, 1), (7, 1)]);
        assert_eq!(s.flagged, vec![(2, 1), (7, 1)]);
        assert_eq!(s.bold[1], (1, 0, 1));
        assert_eq!(s.cols, 2);
    }
}
