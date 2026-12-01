//! CB-SEM results as the model tab shows them (no GPUI): the numbers on
//! the diagram (standardized or not) and the result tables in AMOS's
//! layout (Estimates, Model Fit, Validity, Effects, Normality,
//! Modification Indices), with the rules of thumb of `kantor_sem::rules`.

use std::collections::HashMap;

use kantor_sem::rules::{self, Verdict};
use kantor_sem::{ParamKind, SemResults};
use kantor_ui::i18n::{t, tf};

use super::labels::{Cell, Fmt, ResultTable};

/// The numbers drawn on a CB-SEM diagram.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SemDiagramLabels {
    /// (from, to) → the weight, and whether p < .05.
    pub paths: HashMap<(String, String), (String, bool)>,
    /// (construct, indicator) → its loading, and whether it is flagged
    /// (standardized below 0.5).
    pub loadings: HashMap<(String, String), (String, bool)>,
    /// (second-order construct, dimension) → its second-order loading.
    pub dimensions: HashMap<(String, String), (String, bool)>,
    /// Endogenous construct → "R² 0.52".
    pub r2: HashMap<String, String>,
    /// Indicator → its squared multiple correlation (standardized view).
    pub smc: HashMap<String, String>,
    /// (a, b) (either order) → covariance or correlation.
    pub covariances: Vec<((String, String), String)>,
    /// Error or disturbance (indicator or construct) → its variance
    /// (unstandardized view).
    pub variances: HashMap<String, String>,
    /// The texts are the model's labels (before Calculate), not
    /// estimates: no significance colours.
    pub plain: bool,
}

impl SemDiagramLabels {
    pub fn covariance(&self, a: &str, b: &str) -> Option<&str> {
        self.covariances
            .iter()
            .find(|((x, y), _)| (x == a && y == b) || (x == b && y == a))
            .map(|(_, v)| v.as_str())
    }
}

/// The labels of `r`; standardized estimates when `std`.
pub fn diagram_labels(r: &SemResults, f: &Fmt, std: bool) -> SemDiagramLabels {
    let mut out = SemDiagramLabels::default();
    let v = |e: &kantor_sem::Estimate| f.num(Some(if std { e.std } else { e.estimate }));
    for e in &r.estimates {
        match e.kind {
            ParamKind::Path => {
                let sig = e.free && e.p < 0.05;
                out.paths
                    .insert((e.from.clone(), e.to.clone()), (v(e), sig));
            }
            ParamKind::HigherLoading => {
                out.dimensions.insert(
                    (e.from.clone(), e.to.clone()),
                    (v(e), e.std.abs() < rules::LOADING_MIN),
                );
            }
            ParamKind::Loading => {
                out.loadings.insert(
                    (e.from.clone(), e.to.clone()),
                    (v(e), e.std.abs() < rules::LOADING_MIN),
                );
            }
            k if k.is_covariance() => {
                out.covariances.push(((e.from.clone(), e.to.clone()), v(e)));
            }
            ParamKind::ErrorVariance | ParamKind::DisturbanceVariance | ParamKind::Variance
                if !std =>
            {
                out.variances.insert(e.from.clone(), v(e));
            }
            _ => {}
        }
    }
    for s in &r.smc {
        if s.construct {
            out.r2
                .insert(s.name.clone(), format!("R² {}", f.num(Some(s.value))));
        } else if std {
            out.smc.insert(s.name.clone(), f.num(Some(s.value)));
        }
    }
    out
}

/// The CB-SEM results view's sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemSection {
    Estimates,
    Fit,
    Validity,
    Effects,
    Normality,
    Modification,
    Multigroup,
}

impl SemSection {
    pub fn available(r: &SemResults) -> Vec<SemSection> {
        let mut v = vec![SemSection::Estimates, SemSection::Fit, SemSection::Validity];
        if !r.indirect.is_empty() || r.estimates.iter().any(|e| e.kind == ParamKind::Path) {
            v.push(SemSection::Effects);
        }
        v.push(SemSection::Normality);
        // WLSMV computes no modification indices.
        if r.estimator != "WLSMV" {
            v.push(SemSection::Modification);
        }
        if r.multigroup.is_some() {
            v.push(SemSection::Multigroup);
        }
        v
    }

    pub fn label(self) -> &'static str {
        match self {
            SemSection::Estimates => t("Estimates"),
            SemSection::Fit => t("Model fit"),
            SemSection::Validity => t("Validity"),
            SemSection::Effects => t("Effects"),
            SemSection::Normality => t("Normality"),
            SemSection::Modification => t("Modification indices"),
            SemSection::Multigroup => t("Multigroup"),
        }
    }
}

/// p as AMOS prints it: *** below .001.
fn p_cell(f: &Fmt, p: f64, free: bool) -> Cell {
    if !free || !p.is_finite() {
        Cell::text("")
    } else if p < 0.001 {
        Cell {
            text: "***".into(),
            value: Some(p),
            flag: false,
        }
    } else {
        Cell::num(f, Some(p)).flagged(p >= 0.05)
    }
}

fn free_num(f: &Fmt, x: f64, free: bool) -> Cell {
    if free {
        Cell::num(f, Some(x))
    } else {
        Cell::text("")
    }
}

/// How a parameter is written: `x1 <--- Visual`, `e7 <--> e8`.
pub fn parameter_label(r: &SemResults, kind: ParamKind, from: &str, to: &str) -> String {
    let name = |n: &str| match kind {
        ParamKind::ErrorCovariance | ParamKind::ErrorVariance => {
            r.error_label(n).unwrap_or(n).to_owned()
        }
        ParamKind::DisturbanceCovariance | ParamKind::DisturbanceVariance => {
            r.disturbance_label(n).unwrap_or(n).to_owned()
        }
        _ => n.to_owned(),
    };
    match kind {
        ParamKind::Loading | ParamKind::Path | ParamKind::HigherLoading => {
            format!("{to} <--- {from}")
        }
        ParamKind::Threshold => format!("{from} | {to}"),
        k if k.is_covariance() => format!("{} <--> {}", name(from), name(to)),
        _ => name(from),
    }
}

/// The tables of one section (the Modification Indices section's rows
/// carry buttons in the view; these are its plain tables).
pub fn tables(r: &SemResults, section: SemSection, f: &Fmt) -> Vec<ResultTable> {
    match section {
        SemSection::Estimates => estimates(r, f),
        SemSection::Fit => fit(r, f),
        SemSection::Validity => validity(r, f),
        SemSection::Effects => effects(r, f),
        SemSection::Normality => normality(r, f),
        SemSection::Modification => modification(r, f),
        SemSection::Multigroup => multigroup(r, f),
    }
}

fn heads(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn estimates(r: &SemResults, f: &Fmt) -> Vec<ResultTable> {
    let mut out = Vec::new();
    let boot = r.bootstrap.is_some();
    let mut head = heads(&["", t("Estimate"), "S.E.", "C.R.", "P", t("Standardized")]);
    if boot {
        head.extend([
            t("Boot S.E.").to_owned(),
            t("BC lower").to_owned(),
            t("BC upper").to_owned(),
            "P (BC)".to_owned(),
        ]);
    }
    let row = |e: &kantor_sem::Estimate, std_flag: bool| {
        let mut name = parameter_label(r, e.kind, &e.from, &e.to);
        if let Some(l) = &e.label {
            name = format!("{name}  [{l}]");
        }
        let mut row = vec![
            Cell::text(name),
            Cell::num(f, Some(e.estimate)),
            free_num(f, e.se, e.free),
            free_num(f, e.cr, e.free),
            p_cell(f, e.p, e.free),
            Cell::num(f, Some(e.std)).flagged(std_flag),
        ];
        if boot {
            let b = e.boot_std.as_ref().filter(|_| e.free);
            row.extend([
                b.map_or(Cell::text(""), |b| Cell::num(f, Some(b.se))),
                b.map_or(Cell::text(""), |b| Cell::num(f, Some(b.bc_lo))),
                b.map_or(Cell::text(""), |b| Cell::num(f, Some(b.bc_hi))),
                b.map_or(Cell::text(""), |b| {
                    Cell::num(f, Some(b.bc_p)).flagged(b.bc_p >= 0.05)
                }),
            ]);
        }
        row
    };
    let mut weights = ResultTable::new(t("Regression weights"), head.clone()).note(
        t("Standardized loadings of at least 0.70 are good and 0.50 acceptable (Hair et al.); *** p < 0.001; P (BC): bias-corrected bootstrap of the standardized value."),
    );
    for e in r.estimates.iter().filter(|e| e.kind == ParamKind::Path) {
        weights.rows.push(row(e, false));
    }
    // Second-order loadings (a second-order construct → its dimensions),
    // then the indicators' loadings.
    for e in r
        .estimates
        .iter()
        .filter(|e| e.kind == ParamKind::HigherLoading)
    {
        weights.rows.push(row(e, false));
    }
    for e in r.estimates.iter().filter(|e| e.kind == ParamKind::Loading) {
        weights.rows.push(row(e, e.std.abs() < rules::LOADING_MIN));
    }
    out.push(weights);
    let covs: Vec<&kantor_sem::Estimate> = r
        .estimates
        .iter()
        .filter(|e| e.kind.is_covariance())
        .collect();
    if !covs.is_empty() {
        let mut head = heads(&["", t("Covariance"), "S.E.", "C.R.", "P", t("Correlation")]);
        if boot {
            head.extend([
                t("Boot S.E.").to_owned(),
                t("BC lower").to_owned(),
                t("BC upper").to_owned(),
                "P (BC)".to_owned(),
            ]);
        }
        let mut table = ResultTable::new(t("Covariances and correlations"), head);
        for e in covs {
            table.rows.push(row(e, e.std.abs() > 1.0));
        }
        out.push(table);
    }
    let mut vars = ResultTable::new(
        t("Variances"),
        heads(&["", t("Estimate"), "S.E.", "C.R.", "P"]),
    )
    .note(t(
        "A negative variance is a Heywood case: the solution is not admissible.",
    ));
    for e in r.estimates.iter().filter(|e| e.kind.is_variance()) {
        let mut cells = row(e, false);
        cells.truncate(5);
        cells[1] = Cell::num(f, Some(e.estimate)).flagged(e.estimate < 0.0);
        vars.rows.push(cells);
    }
    out.push(vars);
    for (kind, title, note) in [
        (ParamKind::Intercept, t("Intercepts"), ""),
        (ParamKind::Mean, t("Means"), ""),
        (
            ParamKind::Threshold,
            t("Thresholds"),
            t(
                "Where each ordinal indicator's latent response passes from one answer to the next (WLSMV).",
            ),
        ),
    ] {
        let list: Vec<&kantor_sem::Estimate> =
            r.estimates.iter().filter(|e| e.kind == kind).collect();
        if list.is_empty() {
            continue;
        }
        let mut table = ResultTable::new(title, heads(&["", t("Estimate"), "S.E.", "C.R.", "P"]));
        if !note.is_empty() {
            table = table.note(note);
        }
        for e in list {
            let mut cells = row(e, false);
            cells.truncate(5);
            table.rows.push(cells);
        }
        out.push(table);
    }
    let mut smc = ResultTable::new(
        t("Squared multiple correlations"),
        heads(&["", t("Estimate")]),
    );
    for s in &r.smc {
        smc.rows.push(vec![
            Cell::text(s.name.clone()),
            Cell::num(f, Some(s.value)),
        ]);
    }
    out.push(smc);
    out
}

fn verdict_cell(v: Option<Verdict>) -> Cell {
    match v {
        Some(Verdict::Good) => Cell::text(t("Good fit")),
        Some(Verdict::Marginal) => Cell::text(t("Marginal fit")),
        Some(Verdict::Poor) => Cell::text(t("Poor fit")).flagged_text(true),
        None => Cell::text(""),
    }
}

/// The estimator and missing-data handling in words.
pub fn method_words(r: &SemResults) -> String {
    let est = match r.estimator.as_str() {
        "MLR" => t("MLR: robust standard errors, Yuan–Bentler scaled chi-square").to_owned(),
        "WLSMV" => t("WLSMV: ordinal answers, polychoric correlations").to_owned(),
        "MLM" => t("ML with Satorra–Bentler robust statistics").to_owned(),
        _ => match r.likelihood {
            kantor_sem::Likelihood::Wishart => t("ML (N − 1, as AMOS)").to_owned(),
            kantor_sem::Likelihood::Normal => t("ML (N, as lavaan)").to_owned(),
        },
    };
    match r.missing {
        kantor_sem::Missing::Fiml => format!(
            "{est}; {}",
            tf("FIML: {} cases had missing answers", &[&r.missing_cases])
        ),
        _ => est,
    }
}

fn fit(r: &SemResults, f: &Fmt) -> Vec<ResultTable> {
    let fit = &r.fit;
    let lead = fit
        .robust
        .as_ref()
        .filter(|rb| rb.method != "satorra_bentler");
    let note = match lead {
        Some(rb) => tf(
            "{}. Scaled chi-square {} with {} degrees of freedom (uncorrected {}); robust RMSEA 90% CI {} to {}; {} free parameters, N = {}. Cut-offs after Hair et al. (2019) and Hu & Bentler (1999).",
            &[
                &method_words(r),
                &f.num(Some(rb.chi2)),
                &fit.df,
                &f.num(Some(fit.chi2)),
                &f.num(Some(rb.rmsea_lo90)),
                &f.num(Some(rb.rmsea_hi90)),
                &fit.npar,
                &r.n,
            ],
        ),
        None => tf(
            "{}. Chi-square {} with {} degrees of freedom; RMSEA 90% CI {} to {}; {} free parameters, N = {}. Cut-offs after Hair et al. (2019) and Hu & Bentler (1999).",
            &[
                &method_words(r),
                &f.num(Some(fit.chi2)),
                &fit.df,
                &f.num(Some(fit.rmsea_lo90)),
                &f.num(Some(fit.rmsea_hi90)),
                &fit.npar,
                &r.n,
            ],
        ),
    };
    let mut table = ResultTable::new(
        t("Goodness of fit"),
        heads(&[t("Index"), t("Value"), t("Criterion"), t("Result")]),
    )
    .note(&note);
    let crit = |c: &str| {
        if f.comma {
            c.replace('.', ",")
        } else {
            c.to_owned()
        }
    };
    table.rows.push(vec![
        Cell::text(if lead.is_some() {
            t("χ² (scaled)")
        } else {
            "CMIN (χ²)"
        }),
        Cell::num(f, Some(lead.map_or(fit.chi2, |rb| rb.chi2))),
        Cell::text(""),
        Cell::text(""),
    ]);
    for c in rules::fit_checks(fit) {
        let name = if c.index == "Chi-square p" {
            "P".to_owned()
        } else {
            c.index.to_owned()
        };
        table.rows.push(vec![
            Cell::text(name),
            Cell::num(f, Some(c.value)).flagged(c.verdict == Some(Verdict::Poor)),
            Cell::text(crit(c.criterion)),
            verdict_cell(c.verdict),
        ]);
    }
    for (name, v) in [
        ("RFI", fit.rfi),
        ("PGFI", fit.pgfi),
        ("PNFI", fit.pnfi),
        ("PCFI", fit.pcfi),
        ("AIC", fit.aic),
        ("ECVI", fit.ecvi),
        ("HOELTER .05", fit.hoelter05),
    ] {
        if !v.is_finite() {
            continue;
        }
        table.rows.push(vec![
            Cell::text(name),
            Cell::num(f, Some(v)),
            Cell::text(""),
            Cell::text(""),
        ]);
    }
    if let Some(rb) = &fit.robust {
        let name = match rb.method.as_str() {
            "yuan_bentler" => t("Yuan–Bentler χ² (MLR)"),
            "scaled_shifted" => t("Scaled-shifted χ² (WLSMV)"),
            _ => t("Satorra–Bentler χ²"),
        };
        for (name, v) in [
            (name, rb.chi2),
            (t("Scaling factor"), rb.scaling),
            (t("Shift"), rb.shift.unwrap_or(f64::NAN)),
            (t("Scaled p"), rb.p),
            (t("Robust CFI"), rb.cfi),
            (t("Robust TLI"), rb.tli),
            (t("Robust RMSEA"), rb.rmsea),
            (
                t("Uncorrected χ²"),
                if lead.is_some() { fit.chi2 } else { f64::NAN },
            ),
        ] {
            if !v.is_finite() {
                continue;
            }
            table.rows.push(vec![
                Cell::text(name),
                Cell::num(f, Some(v)),
                Cell::text(""),
                Cell::text(""),
            ]);
        }
    }
    if let Some(p) = fit.bollen_stine_p {
        table.rows.push(vec![
            Cell::text(t("Bollen–Stine p")),
            Cell::num(f, Some(p)),
            Cell::text(crit("≥ 0.05")),
            Cell::text(""),
        ]);
    }
    let mut out = vec![table];
    if let Some(nt) = &r.nested {
        let how = match nt.test.as_str() {
            "satorra_bentler_2001" => t("Δχ² scaled as Satorra & Bentler (2001)"),
            "satorra_2000" => t("Δχ² scaled as Satorra (2000)"),
            _ => t("χ² difference"),
        };
        let mut nest = ResultTable::new(
            t("Against the previous calculation"),
            heads(&["Model", "χ²", "df", "AIC", "Δχ²", "Δdf", "p"]),
        )
        .note(&tf(
            "{}. Meaningful when one model is the other with parameters fixed or held equal (nested); a significant p says the more restricted model fits worse.",
            &[&how],
        ));
        nest.rows.push(vec![
            Cell::text(nt.model.clone()),
            Cell::num(f, Some(nt.chi2)),
            Cell::text(nt.df.to_string()),
            Cell::num(f, Some(nt.aic)),
            Cell::num(f, Some(nt.delta_chi2)),
            Cell::text(nt.delta_df.to_string()),
            Cell::num(f, Some(nt.p)).flagged(nt.p < 0.05),
        ]);
        nest.rows.push(vec![
            Cell::text(nt.other.clone()),
            Cell::num(f, Some(nt.other_chi2)),
            Cell::text(nt.other_df.to_string()),
            Cell::num(f, Some(nt.other_aic)),
            Cell::text(""),
            Cell::text(""),
            Cell::text(""),
        ]);
        out.push(nest);
    }
    // Standardized residual covariances (not with WLSMV).
    let sr = &r.std_residuals;
    let any = sr.values.iter().flatten().any(Option::is_some);
    let mut res = ResultTable::new(
        t("Standardized residual covariances"),
        std::iter::once(String::new())
            .chain(sr.cols.iter().cloned())
            .collect(),
    )
    .note(t(
        "Values beyond ±2.58 show pairs of indicators the model reproduces badly.",
    ));
    for (i, name) in sr.rows.iter().enumerate() {
        let mut row = vec![Cell::text(name.clone())];
        for (j, v) in sr.values[i].iter().enumerate() {
            let v = if j <= i { *v } else { None };
            row.push(match v {
                Some(v) => Cell::num(f, Some(v)).flagged(v.abs() > rules::NORMALITY_CR),
                None => Cell::text(""),
            });
        }
        res.rows.push(row);
    }
    if any {
        out.push(res);
    }
    if !r.warnings.is_empty() {
        let mut w = ResultTable::new(t("Warnings"), vec![String::new()]);
        for (k, text) in r.warnings.iter().enumerate() {
            let words = r
                .warning_codes
                .get(k)
                .map(|c| sem_message(c.code, &c.args, text, f.comma))
                .unwrap_or_else(|| text.clone());
            w.rows.push(vec![Cell::text(words).flagged_text(true)]);
        }
        out.push(w);
    }
    out
}

fn matrix(
    title: &str,
    t_: &kantor_sem::Table,
    f: &Fmt,
    flag: impl Fn(usize, usize, f64) -> bool,
) -> ResultTable {
    let mut table = ResultTable::new(
        title,
        std::iter::once(String::new())
            .chain(t_.cols.iter().cloned())
            .collect(),
    );
    for (i, name) in t_.rows.iter().enumerate() {
        let mut row = vec![Cell::text(name.clone())];
        for (j, v) in t_.values[i].iter().enumerate() {
            row.push(match v {
                Some(v) => Cell::num(f, Some(*v)).flagged(flag(i, j, *v)),
                None => Cell::text(""),
            });
        }
        table.rows.push(row);
    }
    table
}

fn validity(r: &SemResults, f: &Fmt) -> Vec<ResultTable> {
    let v = &r.validity;
    let mut conv = ResultTable::new(
        t("Convergent validity"),
        heads(&[t("Construct"), "CR", "AVE", "MSV", "MaxR(H)", "λ < 0.50"]),
    )
    .note(t("CR at least 0.70 and AVE at least 0.50 show convergent validity; MSV below AVE supports discriminant validity (Hair et al.)."));
    for c in &v.constructs {
        conv.rows.push(vec![
            Cell::text(c.name.clone()),
            Cell::num(f, Some(c.cr)).flagged(c.cr < rules::CR_MIN),
            Cell::num(f, Some(c.ave)).flagged(c.ave < rules::AVE_MIN),
            Cell::num(f, Some(c.msv)).flagged(c.msv > c.ave),
            Cell::num(f, Some(c.max_r_h)),
            Cell::text(c.below_05.join(", ")).flagged_text(!c.below_05.is_empty()),
        ]);
    }
    let mut out = vec![conv];
    if v.constructs.len() > 1 {
        let fl = &v.fornell_larcker;
        let diag: Vec<f64> = (0..fl.rows.len())
            .map(|i| fl.values[i][i].unwrap_or(f64::NAN))
            .collect();
        out.push(
            matrix(t("Fornell–Larcker criterion"), fl, f, |i, j, x| {
                i != j && (x.abs() > diag[i] || x.abs() > diag[j])
            })
            .note(t(
                "The diagonal is √AVE; it should exceed the construct's correlations.",
            )),
        );
        out.push(
            matrix(t("HTMT"), &v.htmt, f, |_, _, x| x > rules::HTMT_MAX).note(t(
                "HTMT below 0.85 shows discriminant validity (Henseler et al., 2015).",
            )),
        );
    }
    out
}

fn mediation_words(m: &str) -> &'static str {
    match m {
        "full" => t("Full mediation"),
        "complementary" => t("Partial (complementary)"),
        "competitive" => t("Partial (competitive)"),
        "direct_only" => t("Direct only"),
        _ => t("No effect"),
    }
}

fn effects(r: &SemResults, f: &Fmt) -> Vec<ResultTable> {
    let mut out = Vec::new();
    let boot = r.bootstrap.is_some();
    if !r.indirect.is_empty() {
        let mut head = heads(&[
            t("Effect"),
            t("Indirect"),
            t("Standardized"),
            t("Direct (std.)"),
        ]);
        if boot {
            head.extend([
                t("BC lower").to_owned(),
                t("BC upper").to_owned(),
                "P (BC)".to_owned(),
                t("Mediation").to_owned(),
            ]);
        }
        let mut table = ResultTable::new(t("Total indirect effects"), head).note(if boot {
            t("Bias-corrected bootstrap intervals of the standardized effect, as AMOS; mediation types after Zhao, Lynch & Chen (2010).")
        } else {
            t("Run Bootstrap to test the indirect effects (AMOS tests them with bias-corrected bootstrap intervals).")
        });
        for e in &r.indirect {
            let mut row = vec![
                Cell::text(format!("{} → {}", e.from, e.to)),
                Cell::num(f, Some(e.estimate)),
                Cell::num(f, Some(e.std)),
                Cell::num(f, Some(e.direct_std)),
            ];
            if boot {
                let b = e.boot_std.as_ref();
                row.extend([
                    b.map_or(Cell::text("–"), |b| Cell::num(f, Some(b.bc_lo))),
                    b.map_or(Cell::text("–"), |b| Cell::num(f, Some(b.bc_hi))),
                    b.map_or(Cell::text("–"), |b| {
                        Cell::num(f, Some(b.bc_p)).flagged(b.bc_p >= 0.05)
                    }),
                    Cell::text(e.mediation.as_deref().map_or("", mediation_words)),
                ]);
            }
            table.rows.push(row);
        }
        out.push(table);
        if !r.specific_indirect.is_empty() {
            let mut head = heads(&[t("Path"), t("Estimate"), t("Standardized")]);
            if boot {
                head.extend([
                    t("BC lower").to_owned(),
                    t("BC upper").to_owned(),
                    "P (BC)".to_owned(),
                ]);
            }
            let mut table = ResultTable::new(t("Specific indirect effects"), head);
            for e in &r.specific_indirect {
                let mut row = vec![
                    Cell::text(e.path.join(" → ")),
                    Cell::num(f, Some(e.estimate)),
                    Cell::num(f, Some(e.std)),
                ];
                if boot {
                    let b = e.boot_std.as_ref();
                    row.extend([
                        b.map_or(Cell::text("–"), |b| Cell::num(f, Some(b.bc_lo))),
                        b.map_or(Cell::text("–"), |b| Cell::num(f, Some(b.bc_hi))),
                        b.map_or(Cell::text("–"), |b| {
                            Cell::num(f, Some(b.bc_p)).flagged(b.bc_p >= 0.05)
                        }),
                    ]);
                }
                table.rows.push(row);
            }
            out.push(table);
        }
    }
    // Standardized total effects among the constructs that have any.
    let te = &r.effects.total_std;
    let rows: Vec<usize> = (0..te.rows.len())
        .filter(|&i| {
            te.values[i]
                .iter()
                .any(|v| v.is_some_and(|x| x.abs() > 1e-12))
        })
        .collect();
    let cols: Vec<usize> = (0..te.cols.len())
        .filter(|&j| {
            rows.iter()
                .any(|&i| te.values[i][j].is_some_and(|x| x.abs() > 1e-12))
        })
        .collect();
    if !rows.is_empty() {
        let mut table = ResultTable::new(
            t("Standardized total effects"),
            std::iter::once(String::new())
                .chain(cols.iter().map(|&j| te.cols[j].clone()))
                .collect(),
        )
        .note(t("Rows are the effects, columns the causes (as AMOS)."));
        for &i in &rows {
            let mut row = vec![Cell::text(te.rows[i].clone())];
            for &j in &cols {
                row.push(Cell::num(f, te.values[i][j]));
            }
            table.rows.push(row);
        }
        out.push(table);
    }
    out
}

fn normality(r: &SemResults, f: &Fmt) -> Vec<ResultTable> {
    let n = &r.normality;
    let mut table = ResultTable::new(
        t("Assessment of normality"),
        heads(&[t("Variable"), "min", "max", "skew", "c.r.", "kurtosis", "c.r."]),
    )
    .note(t("Critical ratios beyond ±2.58 suggest non-normality at the 1% level; the multivariate row is Mardia's coefficient. With non-normal data use Bootstrap or robust statistics."));
    let crf = |x: f64| Cell::num(f, Some(x)).flagged(x.abs() > rules::NORMALITY_CR);
    for v in &n.variables {
        table.rows.push(vec![
            Cell::text(v.name.clone()),
            Cell::num(f, Some(v.min)),
            Cell::num(f, Some(v.max)),
            Cell::num(f, Some(v.skew)),
            crf(v.skew_cr),
            Cell::num(f, Some(v.kurtosis)),
            crf(v.kurtosis_cr),
        ]);
    }
    table.rows.push(vec![
        Cell::text(t("Multivariate")),
        Cell::text(""),
        Cell::text(""),
        Cell::text(""),
        Cell::text(""),
        Cell::num(f, Some(n.multivariate_kurtosis)),
        crf(n.multivariate_cr),
    ]);
    let mut far = ResultTable::new(
        t("Observations farthest from the centroid (Mahalanobis distance)"),
        heads(&[t("Row"), "d²", "p1", "p2"]),
    )
    .note(t("p1 below 0.001 marks a multivariate outlier; p2 is the chance that the case's rank among N normal cases is this extreme."));
    for o in r.outliers.iter().take(20) {
        far.rows.push(vec![
            Cell::text(o.row.to_string()),
            Cell::num(f, Some(o.d2)),
            Cell::num(f, Some(o.p1)).flagged(o.p1 < rules::OUTLIER_P),
            Cell::num(f, Some(o.p2)),
        ]);
    }
    vec![table, far]
}

/// The modification indices: covariances, then regression weights.
fn modification(r: &SemResults, f: &Fmt) -> Vec<ResultTable> {
    let mut cov = ResultTable::new(
        t("Covariances"),
        heads(&["", "M.I.", t("Par Change")]),
    )
    .note(&tf(
        "Modification indices of at least {} (AMOS's threshold). Correlate errors only when there is a reason, such as items with similar wording.",
        &[&f.num(Some(r.mi_threshold))],
    ));
    let mut reg = ResultTable::new(
        t("Regression weights"),
        heads(&["", "M.I.", t("Par Change")]),
    );
    for m in &r.modification {
        let row = vec![
            Cell::text(parameter_label(r, m.kind, &m.from, &m.to)),
            Cell::num(f, Some(m.mi)),
            Cell::num(f, Some(m.epc)),
        ];
        if m.kind.is_covariance() {
            cov.rows.push(row);
        } else {
            reg.rows.push(row);
        }
    }
    vec![cov, reg]
}

fn multigroup(r: &SemResults, f: &Fmt) -> Vec<ResultTable> {
    let Some(mg) = &r.multigroup else {
        return Vec::new();
    };
    let scaled = mg.scaled();
    // WLSMV's steps are compared by Satorra's (2000) scaled-shifted
    // difference, MLM's and MLR's by Satorra & Bentler's (2001).
    let s2000 = mg
        .steps
        .iter()
        .any(|s| s.robust.as_ref().is_some_and(|r| r.test == "satorra_2000"));
    let mut table = ResultTable::new(
        &tf("Measurement invariance across {}", &[&mg.column]),
        heads(&[
            "Model",
            t("Against"),
            if scaled { t("χ² (scaled)") } else { "χ²" },
            "df",
            if scaled { t("Robust CFI") } else { "CFI" },
            if scaled { t("Robust RMSEA") } else { "RMSEA" },
            if s2000 {
                "Δχ² (S 2000)"
            } else if scaled {
                "Δχ² (S-B)"
            } else {
                "Δχ²"
            },
            "Δdf",
            "p",
            "ΔCFI",
        ]),
    )
    .note(if s2000 {
        t("Ordinal indicators (WLSMV): metric holds loadings and thresholds equal. Each model is compared with the one named by Satorra's (2000) scaled-shifted difference, with the scaled χ² and robust CFI and RMSEA. Invariance holds when Δχ² is not significant or ΔCFI is at most 0.01 (Cheung & Rensvold, 2002).")
    } else if scaled {
        t("Each model is compared with the one named by the scaled difference of Satorra & Bentler (2001), with the scaled χ² and robust CFI and RMSEA. Invariance holds when Δχ² is not significant or ΔCFI is at most 0.01 (Cheung & Rensvold, 2002).")
    } else {
        t("Each model is compared with the one named. Invariance holds when Δχ² is not significant or ΔCFI is at most 0.01 (Cheung & Rensvold, 2002).")
    });
    let step_name = |m: &str| match m {
        "configural" => t("Configural"),
        "metric" if s2000 => t("Metric (equal loadings and thresholds)"),
        "metric" => t("Metric (equal loadings)"),
        "scalar" => t("Scalar (and equal intercepts)"),
        "strict" => t("Strict (and equal error variances)"),
        "" => "",
        _ => t("Structural (equal loadings and paths)"),
    };
    // The model compared with, by its short name.
    let short_name = |m: &str| match m {
        "configural" => t("Configural"),
        "metric" => t("Metric"),
        "scalar" => t("Scalar"),
        "strict" => t("Strict"),
        "" => "",
        _ => t("Structural"),
    };
    for s in &mg.steps {
        let has = s.delta_df > 0;
        let sh = mg.shown(s);
        table.rows.push(vec![
            Cell::text(step_name(&s.model)),
            Cell::text(short_name(&s.against)),
            Cell::num(f, Some(sh.chi2)),
            Cell::text(s.df.to_string()),
            Cell::num(f, Some(sh.cfi)),
            Cell::num(f, Some(sh.rmsea)),
            if has {
                Cell::num(f, Some(sh.delta_chi2))
            } else {
                Cell::text("")
            },
            Cell::text(if has {
                s.delta_df.to_string()
            } else {
                String::new()
            }),
            if has {
                Cell::num(f, Some(sh.delta_p)).flagged(sh.delta_p < 0.05)
            } else {
                Cell::text("")
            },
            if has {
                Cell::num(f, Some(sh.delta_cfi)).flagged(sh.delta_cfi < -0.01)
            } else {
                Cell::text("")
            },
        ]);
    }
    let mut out = vec![table];
    let means: Vec<(&str, &kantor_sem::Estimate)> = mg
        .groups
        .iter()
        .skip(1)
        .flat_map(|g| g.latent_means.iter().map(move |e| (g.name.as_str(), e)))
        .collect();
    if !means.is_empty() {
        let first = mg.groups.first().map_or("", |g| g.name.as_str());
        let mut table = ResultTable::new(
            t("Construct means (scalar model)"),
            heads(&[t("Construct"), t("Group"), t("Mean"), "S.E.", "C.R.", "P"]),
        )
        .note(&tf(
            "Differences from group {} (fixed at 0); meaningful when scalar invariance holds.",
            &[&first],
        ));
        for (g, e) in means {
            table.rows.push(vec![
                Cell::text(e.from.clone()),
                Cell::text(g.to_owned()),
                Cell::num(f, Some(e.estimate)),
                free_num(f, e.se, e.free),
                free_num(f, e.cr, e.free),
                p_cell(f, e.p, e.free),
            ]);
        }
        out.push(table);
    }
    for g in &mg.groups {
        let mut t_ = ResultTable::new(
            &tf("Group {} (N = {})", &[&g.name, &g.n]),
            heads(&["", t("Estimate"), "S.E.", "C.R.", "P", t("Standardized")]),
        );
        for e in g.estimates.iter().filter(|e| e.kind.is_weight()) {
            t_.rows.push(vec![
                Cell::text(parameter_label(r, e.kind, &e.from, &e.to)),
                Cell::num(f, Some(e.estimate)),
                free_num(f, e.se, e.free),
                free_num(f, e.cr, e.free),
                p_cell(f, e.p, e.free),
                Cell::num(f, Some(e.std)),
            ]);
        }
        out.push(t_);
    }
    out
}

/// A CB-SEM check finding or warning in the interface language.
pub fn sem_message(code: &str, args: &[String], english: &str, comma: bool) -> String {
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
        ("no_constructs", 0) => t("The model has no constructs").to_owned(),
        ("hoc_dimensions", 1) => tf(
            "{} is a second-order construct: give it two or more first-order constructs as dimensions and no indicators of its own",
            &[&n(0)],
        ),
        ("hoc_two_dimensions", 1) => tf(
            "{} has two dimensions and no path: a second-order construct of two dimensions isn't identified on its own (hold its two loadings equal with a label, or add a third dimension)",
            &[&n(0)],
        ),
        ("sem_formative", 1) => tf(
            "{} is formative: CB-SEM estimates reflective constructs only",
            &[&n(0)],
        ),
        ("no_indicators", 1) => tf("{} has no indicators", &[&n(0)]),
        ("missing_column", 1) => tf("The indicator {} is not a column of the data", &[&n(0)]),
        ("empty_column", 1) => tf("{} has no numbers (code text answers first)", &[&n(0)]),
        ("missing_values", 2) => tf("{} has {} missing values", &[&n(0), &n(1)]),
        ("single_indicator", 1) => tf(
            "{} has one indicator: its loading is fixed at 1 and its error variance at 0",
            &[&n(0)],
        ),
        ("two_indicators", 1) => tf(
            "{} has two indicators and no link to another construct: it is not identified on its own",
            &[&n(0)],
        ),
        ("sem_df_negative", 3) => tf(
            "The model is not identified: {} free parameters but only {} variances and covariances (df = {})",
            &[&n(0), &n(1), &n(2)],
        ),
        ("sem_saturated", 0) => {
            t("The model is saturated (df = 0): it fits perfectly, so fit indices say nothing")
                .to_owned()
        }
        ("sem_too_few_cases", 2) => tf(
            "{} complete cases for {} indicators: CB-SEM needs more cases than indicators",
            &[&n(0), &n(1)],
        ),
        ("sem_small_sample" | "small_sample", 1) => tf(
            "{} cases: maximum likelihood CB-SEM needs at least 100 to 150 (200 is the usual advice)",
            &[&n(0)],
        ),
        ("sem_cases_per_parameter", 2) => tf(
            "{} cases for {} free parameters: fewer than 5 cases per parameter",
            &[&n(0), &n(1)],
        ),
        ("mga_group_column", 1) => tf("The group column {} is not in the data", &[&n(0)]),
        ("not_converged", 1) => tf(
            "The estimation did not converge in {} iterations: the estimates can't be trusted",
            &[&n(0)],
        ),
        ("singular_information", 0) => t(
            "The information matrix is singular: standard errors can't be computed (the model may not be identified)",
        )
        .to_owned(),
        ("robust_too_large", 1) => tf(
            "Robust statistics are computed for up to 60 indicators; this model has {}",
            &[&n(0)],
        ),
        ("negative_variance", 2) => tf(
            "{} has a negative variance ({}): a Heywood case, the solution is not admissible",
            &[&n(0), &n(1)],
        ),
        ("std_loading_above_one", 2) => tf(
            "The standardized loading of {} is {} (above 1): a Heywood case",
            &[&n(0), &n(1)],
        ),
        ("phi_not_pd", 0) => t(
            "The constructs' covariance matrix is not positive definite: the solution is not admissible",
        )
        .to_owned(),
        ("correlation_above_one", 3) => tf(
            "The correlation of {} and {} is {} (above 1): the two constructs aren't distinct",
            &[&n(0), &n(1), &n(2)],
        ),
        ("non_recursive", 0) => t(
            "The structural model has a feedback loop: check that it is identified",
        )
        .to_owned(),
        ("mlr_too_large", 1) => tf(
            "Robust (MLR) statistics are computed for up to 40 indicators; this model has {}",
            &[&n(0)],
        ),
        ("fiml_no_bollen_stine", 0) => t(
            "The Bollen–Stine bootstrap needs complete data: it isn't run with FIML",
        )
        .to_owned(),
        ("wlsmv_no_bootstrap", 0) => {
            t("The bootstrap isn't run with WLSMV: its standard errors are already robust")
                .to_owned()
        }
        ("wlsmv_small_sample", 1) => tf(
            "{} cases: WLSMV needs about 200 or more for stable polychoric correlations",
            &[&n(0)],
        ),
        ("sem_wlsmv_fiml", 0) => t(
            "Ordinal indicators (WLSMV) use complete cases: choose Delete rows instead of FIML",
        )
        .to_owned(),
        ("sem_fiml_cases", 2) => tf(
            "FIML uses {} cases, {} of them with missing answers",
            &[&n(0), &n(1)],
        ),
        ("bootstrap_failed", 0) => {
            t("The bootstrap failed: the model could not be estimated in the resamples").to_owned()
        }
        _ => english.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn tables_and_labels_of_a_cfa() {
        let names: Vec<String> = (1..=6).map(|i| format!("x{i}")).collect();
        // Two correlated factors, three items each (deterministic data).
        let rows: Vec<Vec<f64>> = (0..120)
            .map(|k| {
                let a = ((k * 37) % 17) as f64 - 8.0;
                let b = ((k * 53) % 19) as f64 - 9.0 + 0.4 * a;
                let e = |j: usize| (((k + 3) * (j + 7) * 31) % 13) as f64 / 6.0 - 1.0;
                vec![
                    a + e(1),
                    0.8 * a + e(2),
                    0.9 * a + e(3),
                    b + e(4),
                    0.7 * b + e(5),
                    0.9 * b + e(6),
                ]
            })
            .collect();
        let data = kantor_sem::Data::new(names, rows).unwrap();
        let model: kantor_sem::Model = serde_json::from_str(
            r#"{"constructs":[{"name":"A","indicators":["x1","x2","x3"]},{"name":"B","indicators":["x4","x5","x6"]}],"paths":[["A","B"]]}"#,
        )
        .unwrap();
        let r = kantor_sem::estimate(&data, &model, &kantor_sem::SemOptions::default()).unwrap();
        let f = Fmt::default();
        for s in SemSection::available(&r) {
            assert!(!tables(&r, s, &f).is_empty(), "{s:?}");
        }
        let l = diagram_labels(&r, &f, true);
        assert!(l.paths.contains_key(&("A".to_owned(), "B".to_owned())));
        assert_eq!(l.loadings.len(), 6);
        assert!(l.r2.contains_key("B"));
        let u = diagram_labels(&r, &f, false);
        assert!(u.variances.contains_key("x1"));
        assert_eq!(
            parameter_label(&r, ParamKind::Loading, "A", "x2"),
            "x2 <--- A"
        );
        assert_eq!(
            parameter_label(&r, ParamKind::ErrorCovariance, "x1", "x2"),
            "e1 <--> e2"
        );
    }
}
