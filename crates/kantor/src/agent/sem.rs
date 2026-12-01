//! CB-SEM (AMOS's job) on files: the data through the Sheets engine (as
//! PLS-SEM), the model in the shared JSON (docs/pls-json.md), the estimate
//! from `kantor_sem`, and what is made of it: a compact summary for the AI
//! (`pls_run` with `estimator: "cb_sem"`), an APA-style report (.docx) and a results workbook
//! (.xlsx). Shared by `kantor sem`, the MCP tool and the Sheets tab.

use std::path::Path;

use anyhow::{Context as _, Result, bail};
use kantor_sem::rules::{self, Verdict};
use kantor_sem::{
    BootStat, Identification, Likelihood, Missing, Model, ParamKind, SemBootstrap, SemEstimator,
    SemOptions, SemResults,
};
use serde_json::{Map, Value, json};

use super::pls::{Loaded, Words, model_from, read_data, resolve, sheet_arg, thousands};

/// Settings from the command line or tool arguments, over the model's own
/// `sem` settings.
#[derive(Default)]
pub struct Settings {
    pub likelihood: Option<Likelihood>,
    pub identification: Option<Identification>,
    pub bootstrap: Option<usize>,
    pub seed: Option<u64>,
    pub alpha: Option<f64>,
    pub bollen_stine: Option<bool>,
    pub robust: Option<bool>,
    pub missing: Option<kantor_sem::Missing>,
    pub missing_value: Option<f64>,
    pub mi_threshold: Option<f64>,
    pub group: Option<String>,
    pub groups: Option<Vec<String>>,
    pub exogenous_covariances: Option<bool>,
    /// `ml`, `mlm`, `mlr` or `wlsmv` (`robust: "mlr"` in tool arguments).
    pub estimator: Option<SemEstimator>,
    /// Estimate means and intercepts.
    pub means: Option<bool>,
    /// Ordinal indicators (WLSMV).
    pub ordinal: Option<Vec<String>>,
    /// Parameter labels added to the model's (`F -> x1` → `a`).
    pub labels: Vec<(String, String)>,
}

impl Settings {
    /// From tool arguments.
    pub fn from_args(args: &Value) -> Result<Self> {
        fn de<T: serde::de::DeserializeOwned>(args: &Value, key: &str) -> Result<Option<T>> {
            match args.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => serde_json::from_value(v.clone())
                    .map(Some)
                    .with_context(|| format!("`{key}`: {v} is not a valid value")),
            }
        }
        // `robust`: true (Satorra–Bentler) or an estimator's name.
        let (robust, estimator) = match args.get("robust") {
            None | Some(Value::Null) => (None, None),
            Some(Value::Bool(b)) => (Some(*b), None),
            Some(Value::String(s)) => (
                None,
                Some(
                    serde_json::from_value(json!(s.to_ascii_lowercase()))
                        .with_context(|| format!("`robust`: {s} is not mlm, mlr or wlsmv"))?,
                ),
            ),
            Some(v) => bail!("`robust`: {v} is not true, false, mlm, mlr or wlsmv"),
        };
        Ok(Self {
            likelihood: de(args, "likelihood")?,
            identification: de(args, "identification")?,
            bootstrap: de(args, "bootstrap")?,
            seed: de(args, "seed")?,
            alpha: de(args, "alpha")?,
            bollen_stine: de(args, "bollen_stine")?,
            robust,
            estimator,
            means: de(args, "means")?,
            ordinal: de(args, "ordinal")?,
            labels: Vec::new(),
            missing: de(args, "missing")?,
            missing_value: de(args, "missing_value")?,
            mi_threshold: de(args, "mi_threshold")?,
            group: de(args, "group")?,
            groups: de(args, "groups")?,
            exogenous_covariances: de(args, "exogenous_covariances")?,
        })
    }

    /// The options: the model's `sem` settings with these over them.
    pub fn options(&self, model: &Model) -> Result<SemOptions> {
        let mut o = kantor_sem::options_of(model);
        if let Some(v) = self.likelihood {
            o.likelihood = v;
        }
        if let Some(v) = self.identification {
            o.identification = v;
        }
        if let Some(v) = self.missing {
            o.missing = v;
        }
        if let Some(v) = self.missing_value {
            o.missing_value = Some(v);
        }
        if let Some(v) = self.robust {
            o.robust = v;
        }
        if let Some(v) = self.mi_threshold {
            o.mi_threshold = v;
        }
        if let Some(v) = self.exogenous_covariances {
            o.exogenous_covariances = v;
        }
        if let Some(v) = self.estimator {
            o.estimator = v;
        }
        if let Some(v) = self.means {
            o.means = v;
        }
        if let Some(v) = &self.ordinal {
            o.ordinal = v.clone();
        }
        if let Some(g) = &self.group {
            o.group = (!g.trim().is_empty()).then(|| g.clone());
        }
        if let Some(g) = &self.groups {
            o.groups = g.clone();
        }
        match self.bootstrap {
            Some(0) => o.bootstrap = None,
            Some(n) => {
                o.bootstrap
                    .get_or_insert_with(SemBootstrap::default)
                    .samples = n
            }
            None => {}
        }
        if let Some(b) = &mut o.bootstrap {
            if let Some(s) = self.seed {
                b.seed = s;
            }
            if let Some(a) = self.alpha {
                if a <= 0.0 || a >= 1.0 || a.is_nan() {
                    bail!("alpha {a}: give a number between 0 and 1");
                }
                b.alpha = a;
            }
            if let Some(v) = self.bollen_stine {
                b.bollen_stine = v;
            }
            if b.samples > 100_000 {
                bail!("{} bootstrap samples: at most 100000", b.samples);
            }
        }
        Ok(o)
    }
}

impl Settings {
    /// Add the labels given on the command line to `model`'s.
    pub fn apply_labels(&self, model: &mut Model) {
        for (k, v) in &self.labels {
            model.labels.insert(k.clone(), v.clone());
        }
    }
}

/// How the estimator is named in reports.
fn estimator_words(r: &SemResults, w: &Words) -> String {
    let lik = match r.likelihood {
        Likelihood::Wishart => w.pick(
            "the sample covariance matrix with N − 1, as AMOS",
            "matriks kovarians sampel dengan N − 1, seperti AMOS",
        ),
        Likelihood::Normal => w.pick("normal likelihood, N", "likelihood normal, N"),
    };
    match r.estimator.as_str() {
        "MLR" => w
            .pick(
                "maximum likelihood with robust (Huber–White) standard errors and the Yuan–Bentler scaled χ² (MLR)",
                "maximum likelihood dengan standard error robust (Huber–White) dan χ² terskala Yuan–Bentler (MLR)",
            )
            .to_owned(),
        "WLSMV" => {
            // Continuous indicators (mixed with ordinal ones) carry their
            // means as intercepts.
            let continuous: Vec<&str> = r
                .estimates
                .iter()
                .filter(|e| e.kind == ParamKind::Intercept)
                .map(|e| e.from.as_str())
                .collect();
            if continuous.is_empty() {
                w.pick(
                    "diagonally weighted least squares on polychoric correlations with robust standard errors and the mean- and variance-adjusted χ² (WLSMV), the indicators treated as ordinal",
                    "diagonally weighted least squares pada korelasi polikorik dengan standard error robust dan χ² yang disesuaikan rerata dan variansnya (WLSMV), indikator diperlakukan sebagai ordinal",
                )
                .to_owned()
            } else if w.id {
                format!(
                    "diagonally weighted least squares pada korelasi polikorik, poliserial dan Pearson dengan standard error robust dan χ² yang disesuaikan rerata dan variansnya (WLSMV); {} diperlakukan sebagai kontinu, indikator lainnya ordinal",
                    continuous.join(", ")
                )
            } else {
                format!(
                    "diagonally weighted least squares on polychoric, polyserial and Pearson correlations with robust standard errors and the mean- and variance-adjusted χ² (WLSMV); {} treated as continuous, the other indicators as ordinal",
                    continuous.join(", ")
                )
            }
        }
        "MLM" => format!(
            "maximum likelihood ({lik}){}",
            w.pick(
                " with Satorra–Bentler robust statistics (MLM)",
                " dengan statistik robust Satorra–Bentler (MLM)"
            )
        ),
        _ => format!("maximum likelihood ({lik})"),
    }
}

/// How missing answers were handled, as a sentence fragment.
fn missing_words(r: &SemResults, w: &Words) -> String {
    match r.missing {
        Missing::Fiml if r.missing_cases > 0 => {
            if w.id {
                format!(
                    "; jawaban yang hilang ditangani dengan full information maximum likelihood (FIML): {} responden memiliki jawaban yang hilang",
                    r.missing_cases
                )
            } else {
                format!(
                    "; missing answers were handled by full information maximum likelihood (FIML): {} cases had missing answers",
                    r.missing_cases
                )
            }
        }
        Missing::Fiml => w
            .pick(
                "; full information maximum likelihood (FIML), no answer was missing",
                "; full information maximum likelihood (FIML), tidak ada jawaban yang hilang",
            )
            .to_owned(),
        Missing::Mean if r.missing_cases > 0 => {
            if w.id {
                format!(
                    "; jawaban yang hilang pada {} baris diganti dengan rerata",
                    r.missing_cases
                )
            } else {
                format!(
                    "; missing answers in {} rows were replaced by the mean",
                    r.missing_cases
                )
            }
        }
        _ if r.missing_cases > 0 => {
            if w.id {
                format!(
                    " ({} baris dengan data hilang tidak diikutkan)",
                    r.missing_cases
                )
            } else {
                format!(" ({} rows with missing values left out)", r.missing_cases)
            }
        }
        _ => String::new(),
    }
}

/// The parameters held equal by labels: `a (visual → x2, visual → x3)`.
fn equal_groups(r: &SemResults) -> Vec<String> {
    let mut by: std::collections::BTreeMap<&str, Vec<String>> = std::collections::BTreeMap::new();
    for e in &r.estimates {
        if let Some(l) = &e.label {
            by.entry(l.as_str()).or_default().push(arrow(r, e));
        }
    }
    by.into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(l, v)| format!("{l} ({})", v.join(", ")))
        .collect()
}

/// Code a text group column as categories before checking or estimating.
pub fn code_groups(loaded: &mut Loaded, opts: &SemOptions) {
    if let Some(g) = &opts.group {
        loaded.code_group_column(g);
    }
}

/// The model checked against the data: `{rows, errors, warnings,
/// findings}`.
pub fn check_json(loaded: &Loaded, model: &Model, opts: &SemOptions) -> Value {
    let mut findings: Vec<Value> = kantor_sem::check(&loaded.data, model, opts)
        .iter()
        .map(|f| serde_json::to_value(f).unwrap_or_default())
        .collect();
    let used: Vec<&str> = model
        .constructs
        .iter()
        .flat_map(|c| c.indicators.iter().map(String::as_str))
        .collect();
    for (col, n) in &loaded.text_cells {
        if used.iter().any(|u| u.eq_ignore_ascii_case(col)) {
            findings.push(json!({
                "level": "warning", "check": "text_cells", "indicator": col,
                "message": format!("{col} has {n} cell{} with text, read as missing values", if *n == 1 { "" } else { "s" }),
            }));
        }
    }
    let errors = findings.iter().filter(|f| f["level"] == "error").count();
    let warnings = findings.iter().filter(|f| f["level"] == "warning").count();
    json!({
        "rows": loaded.data.rows(),
        "sheet": loaded.sheet,
        "range": loaded.range,
        "errors": errors,
        "warnings": warnings,
        "findings": findings,
    })
}

fn r4(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 10_000.0).round() / 10_000.0)
    } else {
        Value::Null
    }
}

fn boot_json(b: Option<&BootStat>) -> Option<Value> {
    let b = b?;
    Some(json!({
        "se": r4(b.se), "ci": [r4(b.lo), r4(b.hi)], "bc_ci": [r4(b.bc_lo), r4(b.bc_hi)], "bc_p": r4(b.bc_p),
    }))
}

fn verdict_name(v: Option<Verdict>) -> &'static str {
    match v {
        Some(Verdict::Good) => "good",
        Some(Verdict::Marginal) => "marginal",
        Some(Verdict::Poor) => "poor",
        None => "",
    }
}

fn kind_name(k: ParamKind) -> &'static str {
    match k {
        ParamKind::Loading => "loading",
        ParamKind::Path => "path",
        ParamKind::HigherLoading => "second_order_loading",
        ParamKind::Covariance => "covariance",
        ParamKind::DisturbanceCovariance => "disturbance_covariance",
        ParamKind::ErrorCovariance => "error_covariance",
        ParamKind::Variance => "variance",
        ParamKind::DisturbanceVariance => "disturbance_variance",
        ParamKind::ErrorVariance => "error_variance",
        ParamKind::Intercept => "intercept",
        ParamKind::Mean => "mean",
        ParamKind::Threshold => "threshold",
    }
}

/// The compact summary the AI reads (`pls_run` with `estimator: "cb_sem"`, `--json`), with
/// rule-of-thumb flags.
pub fn summary(r: &SemResults) -> Value {
    let mut flags: Vec<String> = Vec::new();
    let est = |e: &kantor_sem::Estimate| -> Value {
        let mut m = Map::new();
        m.insert("from".into(), json!(e.from));
        m.insert("to".into(), json!(e.to));
        m.insert("estimate".into(), r4(e.estimate));
        m.insert("std".into(), r4(e.std));
        if e.free {
            m.insert("se".into(), r4(e.se));
            m.insert("cr".into(), r4(e.cr));
            m.insert("p".into(), r4(e.p));
        } else {
            m.insert("fixed".into(), json!(true));
        }
        if let Some(b) = boot_json(e.boot.as_ref()) {
            m.insert("bootstrap".into(), b);
        }
        Value::Object(m)
    };
    let loadings: Vec<Value> = r
        .estimates
        .iter()
        .filter(|e| e.kind == ParamKind::Loading)
        .map(|e| {
            if e.std.abs() < rules::LOADING_MIN {
                flags.push(format!(
                    "standardized loading of {} on {} is {:.3} (< 0.50: consider dropping it)",
                    e.to, e.from, e.std
                ));
            }
            est(e)
        })
        .collect();
    let paths: Vec<Value> = r
        .estimates
        .iter()
        .filter(|e| e.kind == ParamKind::Path)
        .map(est)
        .collect();
    let second_order: Vec<Value> = r
        .estimates
        .iter()
        .filter(|e| e.kind == ParamKind::HigherLoading)
        .map(est)
        .collect();
    let covariances: Vec<Value> = r
        .estimates
        .iter()
        .filter(|e| e.kind.is_covariance())
        .map(|e| {
            let mut v = est(e);
            v["kind"] = json!(kind_name(e.kind));
            v
        })
        .collect();
    let checks = rules::fit_checks(&r.fit);
    let mut fit = Map::new();
    let f = &r.fit;
    fit.insert("chi2".into(), r4(f.chi2));
    fit.insert("df".into(), json!(f.df));
    fit.insert("p".into(), r4(f.p));
    for c in &checks {
        if c.index != "Chi-square p" {
            fit.insert(c.index.to_lowercase().replace('/', "_"), r4(c.value));
        }
        if c.verdict == Some(Verdict::Poor) {
            flags.push(format!(
                "{} = {:.3} misses its cut-off ({})",
                c.index, c.value, c.criterion
            ));
        }
    }
    fit.insert(
        "rmsea_ci90".into(),
        json!([r4(f.rmsea_lo90), r4(f.rmsea_hi90)]),
    );
    fit.insert(
        "checks".into(),
        json!(
            checks
                .iter()
                .map(|c| json!({"index": c.index, "value": r4(c.value), "criterion": c.criterion, "verdict": verdict_name(c.verdict)}))
                .collect::<Vec<_>>()
        ),
    );
    fit.insert("baseline_chi2".into(), r4(f.baseline_chi2));
    fit.insert("npar".into(), json!(f.npar));
    fit.insert("aic".into(), r4(f.aic));
    fit.insert("ecvi".into(), r4(f.ecvi));
    fit.insert("hoelter_05".into(), r4(f.hoelter05));
    if let Some(rb) = &f.robust {
        let mut v = json!({"chi2": r4(rb.chi2), "scaling": r4(rb.scaling), "p": r4(rb.p), "cfi": r4(rb.cfi), "tli": r4(rb.tli), "rmsea": r4(rb.rmsea)});
        if let Some(sh) = rb.shift {
            v["shift"] = r4(sh);
        }
        fit.insert(rb.method.clone(), v);
    }
    if let Some(p) = f.bollen_stine_p {
        fit.insert("bollen_stine_p".into(), r4(p));
    }
    let validity: Vec<Value> = r
        .validity
        .constructs
        .iter()
        .map(|c| {
            if c.cr < rules::CR_MIN {
                flags.push(format!("construct reliability of {} is {:.3} (< 0.70)", c.name, c.cr));
            }
            if c.ave < rules::AVE_MIN {
                flags.push(format!("AVE of {} is {:.3} (< 0.50)", c.name, c.ave));
            }
            if c.msv > c.ave {
                flags.push(format!(
                    "MSV of {} ({:.3}) exceeds its AVE ({:.3}): discriminant validity in doubt",
                    c.name, c.msv, c.ave
                ));
            }
            json!({"construct": c.name, "cr": r4(c.cr), "ave": r4(c.ave), "msv": r4(c.msv), "max_r_h": r4(c.max_r_h), "sqrt_ave": r4(c.sqrt_ave)})
        })
        .collect();
    let mut htmt = Vec::new();
    let t = &r.validity.htmt;
    for (i, a) in t.rows.iter().enumerate() {
        for (j, b) in t.cols.iter().enumerate() {
            if let Some(v) = t.values[i][j] {
                if v > rules::HTMT_MAX {
                    flags.push(format!("HTMT {a}–{b} is {v:.3} (> 0.85)"));
                }
                htmt.push(json!({"a": a, "b": b, "htmt": r4(v)}));
            }
        }
    }
    let smc: Vec<Value> = r
        .smc
        .iter()
        .filter(|s| s.construct)
        .map(|s| json!({"construct": s.name, "r2": r4(s.value)}))
        .collect();
    let indirect: Vec<Value> = r
        .indirect
        .iter()
        .map(|e| {
            let mut v = json!({"from": e.from, "to": e.to, "estimate": r4(e.estimate), "std": r4(e.std), "direct_std": r4(e.direct_std)});
            if let Some(b) = boot_json(e.boot.as_ref()) {
                v["bootstrap"] = b;
            }
            if let Some(m) = &e.mediation {
                v["mediation"] = json!(m);
            }
            v
        })
        .collect();
    let specific: Vec<Value> = r
        .specific_indirect
        .iter()
        .map(|e| {
            let mut v = json!({"path": e.path, "estimate": r4(e.estimate), "std": r4(e.std)});
            if let Some(b) = boot_json(e.boot.as_ref()) {
                v["bootstrap"] = b;
            }
            v
        })
        .collect();
    let mi: Vec<Value> = r
        .modification
        .iter()
        .take(15)
        .map(|m| json!({"kind": kind_name(m.kind), "from": m.from, "to": m.to, "mi": r4(m.mi), "par_change": r4(m.epc)}))
        .collect();
    let non_normal: Vec<Value> = r
        .normality
        .variables
        .iter()
        .filter(|v| {
            v.skew_cr.abs() > rules::NORMALITY_CR || v.kurtosis_cr.abs() > rules::NORMALITY_CR
        })
        .map(|v| json!({"variable": v.name, "skew": r4(v.skew), "skew_cr": r4(v.skew_cr), "kurtosis": r4(v.kurtosis), "kurtosis_cr": r4(v.kurtosis_cr)}))
        .collect();
    let outliers: Vec<Value> = r
        .outliers
        .iter()
        .filter(|o| o.p1 < rules::OUTLIER_P)
        .take(20)
        .map(|o| json!({"row": o.row, "d2": r4(o.d2), "p1": r4(o.p1), "p2": r4(o.p2)}))
        .collect();
    if r.normality.multivariate_cr.abs() > rules::NORMALITY_CR {
        flags.push(format!(
            "multivariate kurtosis c.r. {:.3} (> 2.58): the data aren't multivariate normal; consider the bootstrap or robust (Satorra–Bentler) statistics",
            r.normality.multivariate_cr
        ));
    }
    let mut out = json!({
        "estimator": r.estimator,
        "likelihood": match r.likelihood { Likelihood::Wishart => "wishart (N - 1, as AMOS)", Likelihood::Normal => "normal (N)" },
        "n": r.n,
        "rows": r.rows,
        "missing": r.missing,
        "missing_cases": r.missing_cases,
        "converged": r.converged,
        "iterations": r.iterations,
        "fit": fit,
        "loadings": loadings,
        "paths": paths,
        "covariances": covariances,
        "r2": smc,
        "validity": validity,
        "htmt": htmt,
        "indirect": indirect,
        "specific_indirect": specific,
        "modification_indices": mi,
        "normality": {
            "multivariate_kurtosis": r4(r.normality.multivariate_kurtosis),
            "multivariate_cr": r4(r.normality.multivariate_cr),
            "non_normal_items": non_normal,
        },
        "outliers_p1_below_001": outliers,
        "warnings": r.warnings,
        "rule_of_thumb_flags": flags,
    });
    if let Some(b) = &r.bootstrap {
        out["bootstrap"] =
            json!({"samples": b.samples, "failed": b.failed, "seed": b.seed, "alpha": b.alpha});
    }
    if !second_order.is_empty() {
        out["second_order_loadings"] = json!(second_order);
    }
    let equal = equal_groups(r);
    if !equal.is_empty() {
        out["equal_parameters"] = json!(equal);
    }
    if r.means {
        out["intercepts"] = json!(
            r.estimates
                .iter()
                .filter(|e| e.kind == ParamKind::Intercept)
                .map(|e| json!({"indicator": e.from, "estimate": r4(e.estimate), "se": r4(e.se)}))
                .collect::<Vec<_>>()
        );
    }
    if let Some(mg) = &r.multigroup {
        out["multigroup"] = json!({
            "group": mg.column,
            "groups": mg.groups.iter().map(|g| json!({"group": g.name, "n": g.n})).collect::<Vec<_>>(),
            "invariance": mg.steps.iter().map(|s| {
                let mut v = json!({
                    "model": s.model, "against": s.against, "chi2": r4(s.chi2), "df": s.df, "cfi": r4(s.cfi), "rmsea": r4(s.rmsea),
                    "delta_chi2": r4(s.delta_chi2), "delta_df": s.delta_df, "delta_p": r4(s.delta_p), "delta_cfi": r4(s.delta_cfi),
                });
                if let Some(rb) = &s.robust {
                    let sh = mg.shown(s);
                    v["scaled"] = json!({
                        "chi2": r4(rb.chi2), "scaling": r4(rb.scaling), "cfi": r4(rb.cfi), "rmsea": r4(rb.rmsea),
                        "delta_chi2": r4(rb.delta_chi2), "delta_p": r4(rb.delta_p), "delta_cfi": r4(sh.delta_cfi), "test": rb.test,
                    });
                }
                v
            }).collect::<Vec<_>>(),
            "latent_means": mg.groups.iter().skip(1).flat_map(|g| g.latent_means.iter().map(|e| json!({
                "group": g.name, "construct": e.from, "mean": r4(e.estimate), "se": r4(e.se), "p": r4(e.p),
            }))).collect::<Vec<_>>(),
        });
    }
    if let Some(t) = &r.nested {
        out["nested"] = json!({
            "model": t.model, "other": t.other, "chi2": r4(t.chi2), "df": t.df,
            "other_chi2": r4(t.other_chi2), "other_df": t.other_df, "test": t.test,
            "delta_chi2": r4(t.delta_chi2), "delta_df": t.delta_df, "p": r4(t.p),
            "aic": r4(t.aic), "other_aic": r4(t.other_aic),
        });
    }
    out
}

/// AMOS prints *** for p < .001.
pub fn amos_p(p: f64, w: &Words) -> String {
    if !p.is_finite() {
        String::new()
    } else if p < 0.001 {
        "***".to_owned()
    } else {
        w.num(Some(p))
    }
}

fn verdict_words(v: Option<Verdict>, w: &Words) -> &'static str {
    match v {
        Some(Verdict::Good) => w.pick("Good fit", "Baik (good fit)"),
        Some(Verdict::Marginal) => w.pick("Marginal fit", "Marginal"),
        Some(Verdict::Poor) => w.pick("Poor fit", "Kurang baik"),
        None => "",
    }
}

fn label(r: &SemResults, name: &str, kind: ParamKind) -> String {
    match kind {
        ParamKind::ErrorVariance | ParamKind::ErrorCovariance => {
            r.error_label(name).unwrap_or(name).to_owned()
        }
        ParamKind::DisturbanceVariance | ParamKind::DisturbanceCovariance => {
            r.disturbance_label(name).unwrap_or(name).to_owned()
        }
        _ => name.to_owned(),
    }
}

fn arrow(r: &SemResults, e: &kantor_sem::Estimate) -> String {
    match e.kind {
        ParamKind::Loading | ParamKind::Path | ParamKind::HigherLoading => {
            format!("{} ← {}", e.to, e.from)
        }
        ParamKind::Threshold => format!("{} | {}", e.from, e.to),
        k if k.is_covariance() => format!("{} ↔ {}", label(r, &e.from, k), label(r, &e.to, k)),
        k => label(r, &e.from, k),
    }
}

/// The report as docs JSON: APA-style tables in AMOS's order.
pub fn report_doc(r: &SemResults, w: &Words, title: Option<&str>) -> Value {
    let mut blocks: Vec<Value> = Vec::new();
    let title = title
        .map(str::to_owned)
        .unwrap_or_else(|| w.pick("CB-SEM results", "Hasil analisis CB-SEM").to_owned());
    let lik = estimator_words(r, w);
    let mut setup = if w.id {
        format!("Model diestimasi dengan {lik} pada {} responden", r.n)
    } else {
        format!("The model was estimated by {lik} on {} cases", r.n)
    };
    setup += &missing_words(r, w);
    setup.push('.');
    if r.means && r.missing != Missing::Fiml {
        setup += w.pick(
            " Means and intercepts were estimated.",
            " Rerata dan intersep ikut diestimasi.",
        );
    }
    let equal = equal_groups(r);
    if !equal.is_empty() {
        setup += &if w.id {
            format!(" Parameter yang dibuat sama (label): {}.", equal.join("; "))
        } else {
            format!(" Parameters held equal (labels): {}.", equal.join("; "))
        };
    }
    if let Some(b) = &r.bootstrap {
        setup += &if w.id {
            format!(
                " Bootstrap maximum likelihood dengan {} sampel (seed {}; {} gagal), interval kepercayaan persentil dan bias-corrected {}%.",
                thousands(b.samples, '.'),
                b.seed,
                b.failed,
                ((1.0 - b.alpha) * 100.0).round()
            )
        } else {
            format!(
                " Maximum likelihood bootstrap with {} samples (seed {}; {} failed), {}% percentile and bias-corrected confidence intervals.",
                thousands(b.samples, ','),
                b.seed,
                b.failed,
                ((1.0 - b.alpha) * 100.0).round()
            )
        };
        if r.missing == Missing::Fiml {
            setup += w.pick(
                " Every case was resampled, incomplete ones too, and each resample was estimated by FIML again (as lavaan; AMOS doesn't bootstrap with missing data).",
                " Setiap responden ikut diambil ulang, termasuk yang jawabannya tidak lengkap, dan setiap sampel ulang diestimasi lagi dengan FIML (seperti lavaan; AMOS tidak menjalankan bootstrap dengan data hilang).",
            );
        }
    }
    // Latent interactions: constructs measured by product indicators.
    let terms: Vec<&str> = r
        .constructs
        .iter()
        .filter(|c| {
            r.estimates
                .iter()
                .any(|e| e.kind == ParamKind::Loading && e.from == **c && e.to.contains('×'))
        })
        .map(String::as_str)
        .collect();
    if !terms.is_empty() {
        setup += &if w.id {
            format!(
                " Interaksi laten {} diukur dengan indikator produk yang dipusatkan dua kali (double-mean-centred; Lin dkk., 2010): pasangan sepadan bila kedua konstruk memiliki jumlah indikator yang sama, selain itu semua pasangan dengan error produk yang memakai indikator yang sama dikorelasikan.",
                terms.join(", ")
            )
        } else {
            format!(
                " The latent interaction {} is measured by double-mean-centred product indicators (Lin et al., 2010): matched pairs when both constructs have as many indicators, else every pair with the errors of products sharing an indicator correlated.",
                terms.join(", ")
            )
        };
    }
    blocks.push(json!({"h1": w.pick("Estimation", "Estimasi")}));
    blocks.push(json!(setup));

    // Normality.
    blocks.push(json!({"h1": w.pick("Assessment of normality", "Uji normalitas")}));
    let mut rows: Vec<Value> = r
        .normality
        .variables
        .iter()
        .map(|v| {
            json!([
                v.name,
                w.num(Some(v.min)),
                w.num(Some(v.max)),
                w.num(Some(v.skew)),
                w.num(Some(v.skew_cr)),
                w.num(Some(v.kurtosis)),
                w.num(Some(v.kurtosis_cr))
            ])
        })
        .collect();
    rows.push(json!([
        w.pick("Multivariate", "Multivariat"),
        "",
        "",
        "",
        "",
        w.num(Some(r.normality.multivariate_kurtosis)),
        w.num(Some(r.normality.multivariate_cr))
    ]));
    blocks.push(json!({
        "type": "table", "id": "normality",
        "caption": w.pick("Assessment of normality", "Uji normalitas data"),
        "header": [w.pick("Variable", "Variabel"), "Min", "Max", w.pick("Skew", "Skewness"), "c.r.", w.pick("Kurtosis", "Kurtosis"), "c.r."],
        "rows": rows,
    }));
    let mut note = w
        .pick(
            "*Note.* Critical ratios (c.r.) beyond ±2.58 indicate non-normality at the 1% level; the multivariate row is Mardia's coefficient of multivariate kurtosis.",
            "*Catatan.* Critical ratio (c.r.) di luar ±2,58 menunjukkan data tidak normal pada taraf 1%; baris multivariat adalah koefisien kurtosis multivariat Mardia.",
        )
        .to_owned();
    if r.normality_n > 0 && r.normality_n < r.n {
        note += &if w.id {
            format!(
                " Dihitung dari {} responden dengan jawaban lengkap.",
                r.normality_n
            )
        } else {
            format!(
                " Computed on the {} cases with every answer.",
                r.normality_n
            )
        };
    }
    blocks.push(json!(note));
    let far: Vec<Value> = r
        .outliers
        .iter()
        .filter(|o| o.p1 < rules::OUTLIER_P)
        .map(|o| {
            json!([
                o.row.to_string(),
                w.num(Some(o.d2)),
                w.p(Some(o.p1)),
                w.p(Some(o.p2))
            ])
        })
        .collect();
    if far.is_empty() {
        blocks.push(json!(w.pick(
            "No case is a multivariate outlier (Mahalanobis d² with p1 < .001).",
            "Tidak ada outlier multivariat (Mahalanobis d² dengan p1 < 0,001)."
        )));
    } else {
        blocks.push(json!({
            "type": "table", "id": "outliers",
            "caption": w.pick("Multivariate outliers (Mahalanobis distance)", "Outlier multivariat (jarak Mahalanobis)"),
            "header": [w.pick("Case (row)", "Kasus (baris)"), "d²", "p1", "p2"],
            "rows": far,
        }));
    }

    // Measurement model.
    blocks.push(json!({"h1": w.pick("Measurement model (CFA)", "Model pengukuran (CFA)")}));
    let mut rows = Vec::new();
    for c in &r.validity.constructs {
        let lam: Vec<&kantor_sem::Estimate> = r
            .estimates
            .iter()
            .filter(|e| {
                matches!(e.kind, ParamKind::Loading | ParamKind::HigherLoading) && e.from == c.name
            })
            .collect();
        for (i, e) in lam.iter().enumerate() {
            let first = i == 0;
            let cell = |x: f64| {
                if first {
                    json!(w.num(Some(x)))
                } else {
                    json!("")
                }
            };
            rows.push(json!([
                if first { c.name.clone() } else { String::new() },
                e.to,
                w.num(Some(e.estimate)),
                if e.free {
                    w.num(Some(e.se))
                } else {
                    String::new()
                },
                if e.free {
                    w.num(Some(e.cr))
                } else {
                    String::new()
                },
                if e.free {
                    w.p(Some(e.p))
                } else {
                    String::new()
                },
                w.num(Some(e.std)),
                cell(c.cr),
                cell(c.ave),
            ]));
        }
    }
    blocks.push(json!({
        "type": "table", "id": "loadings",
        "caption": w.pick("Factor loadings, construct reliability and AVE", "Loading faktor, reliabilitas konstruk dan AVE"),
        "header": [w.pick("Construct", "Konstruk"), w.pick("Indicator", "Indikator"), w.pick("Estimate", "Estimasi"), "S.E.", "C.R.", "p", w.pick("Std. loading", "Loading std."), "CR", "AVE"],
        "columns": [4, 3, 3, 2, 3, 3, 3, 2, 2],
        "rows": rows,
    }));
    blocks.push(json!(w.pick(
        "*Note.* Unstandardized estimates with standard errors (S.E.) and critical ratios (C.R. = estimate / S.E.); the first indicator of each construct is fixed at 1 to set its scale. Standardized loadings of at least 0.70 (0.50 acceptable), construct reliability (CR) of at least 0.70 and AVE of at least 0.50 are commonly recommended (Hair et al., 2019).",
        "*Catatan.* Estimasi tidak terstandar dengan standard error (S.E.) dan critical ratio (C.R. = estimasi / S.E.); indikator pertama setiap konstruk ditetapkan 1 untuk menentukan skalanya. Umumnya dianjurkan loading terstandar minimal 0,70 (0,50 masih dapat diterima), construct reliability (CR) minimal 0,70 dan AVE minimal 0,50 (Hair dkk., 2019)."
    )));
    let hoc: Vec<&str> = r
        .estimates
        .iter()
        .filter(|e| e.kind == ParamKind::HigherLoading)
        .map(|e| e.from.as_str())
        .fold(Vec::new(), |mut v, n| {
            if !v.contains(&n) {
                v.push(n);
            }
            v
        });
    if !hoc.is_empty() {
        let names = hoc.join(", ");
        blocks.push(json!(if w.id {
            format!("*Catatan.* {names} adalah konstruk orde kedua: barisnya memuat loading dimensinya (CFA orde kedua), dan CR serta AVE-nya dihitung dari loading tersebut.")
        } else {
            format!("*Note.* {names} is a second-order construct: its rows list its dimensions' loadings (a second-order CFA), and its CR and AVE come from them.")
        }));
    }
    // Discriminant validity.
    blocks.push(json!({"h1": w.pick("Discriminant validity", "Validitas diskriminan")}));
    let matrix = |t: &kantor_sem::Table| -> (Vec<String>, Vec<Value>) {
        let header: Vec<String> = std::iter::once(String::new())
            .chain(t.cols.iter().cloned())
            .collect();
        let rows = t
            .rows
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let mut row = vec![json!(name)];
                row.extend(
                    t.values[i]
                        .iter()
                        .map(|v| json!(v.map_or_else(String::new, |v| w.num(Some(v))))),
                );
                Value::Array(row)
            })
            .collect();
        (header, rows)
    };
    if r.constructs.len() > 1 {
        let (h, rows) = matrix(&r.validity.fornell_larcker);
        blocks.push(json!({
            "type": "table", "id": "fornell_larcker",
            "caption": w.pick("Fornell–Larcker criterion", "Kriteria Fornell–Larcker"),
            "header": h, "rows": rows,
        }));
        blocks.push(json!(w.pick(
            "*Note.* The diagonal shows the square root of the AVE; it should exceed the construct's correlations with the others.",
            "*Catatan.* Diagonal berisi akar kuadrat AVE; nilainya sebaiknya lebih besar daripada korelasi konstruk dengan konstruk lain."
        )));
        let (h, rows) = matrix(&r.validity.htmt);
        blocks.push(json!({
            "type": "table", "id": "htmt",
            "caption": w.pick("Heterotrait–monotrait ratio (HTMT)", "Heterotrait–monotrait ratio (HTMT)"),
            "header": h, "rows": rows,
        }));
        blocks.push(json!(w.pick(
            "*Note.* HTMT below 0.85 indicates discriminant validity (Henseler et al., 2015).",
            "*Catatan.* HTMT di bawah 0,85 menunjukkan validitas diskriminan (Henseler dkk., 2015)."
        )));
    }

    // Fit.
    blocks.push(json!({"h1": w.pick("Goodness of fit", "Uji kesesuaian model (goodness of fit)")}));
    let f = &r.fit;
    // MLR and WLSMV: the scaled χ² leads (lavaan's and Mplus' report).
    let lead = f
        .robust
        .as_ref()
        .filter(|rb| rb.method != "satorra_bentler");
    let (chi, chi_p) = lead.map_or((f.chi2, f.p), |rb| (rb.chi2, rb.p));
    let mut rows = vec![json!([
        if lead.is_some() {
            w.pick("χ² (scaled)", "χ² (terskala)")
        } else {
            "χ² (CMIN)"
        },
        w.num(Some(chi)),
        w.pick("small, p ≥ .05", "kecil, p ≥ 0,05"),
        format!("df = {}, p = {}", f.df, w.p(Some(chi_p)))
    ])];
    for c in rules::fit_checks(f) {
        if c.index == "Chi-square p" {
            continue;
        }
        let crit = if w.id {
            c.criterion.replace('.', ",")
        } else {
            c.criterion.to_owned()
        };
        rows.push(json!([
            c.index,
            w.num(Some(c.value)),
            crit,
            verdict_words(c.verdict, w)
        ]));
    }
    blocks.push(json!({
        "type": "table", "id": "fit",
        "caption": w.pick("Goodness-of-fit indices", "Indeks kesesuaian model"),
        "header": [w.pick("Index", "Indeks"), w.pick("Value", "Nilai"), w.pick("Criterion", "Kriteria"), w.pick("Result", "Keterangan")],
        "rows": rows,
    }));
    let mut note = if lead.is_some() {
        w.pick(
            "*Note.* Cut-offs after Hair et al. (2019) and Hu & Bentler (1999).",
            "*Catatan.* Kriteria menurut Hair dkk. (2019) dan Hu & Bentler (1999).",
        )
        .to_owned()
    } else if w.id {
        format!(
            "*Catatan.* RMSEA 90% IK [{}; {}], PCLOSE = {}. Kriteria menurut Hair dkk. (2019) dan Hu & Bentler (1999).",
            w.num(Some(f.rmsea_lo90)),
            w.num(Some(f.rmsea_hi90)),
            w.p(Some(f.pclose))
        )
    } else {
        format!(
            "*Note.* RMSEA 90% CI [{}, {}], PCLOSE = {}. Cut-offs after Hair et al. (2019) and Hu & Bentler (1999).",
            w.num(Some(f.rmsea_lo90)),
            w.num(Some(f.rmsea_hi90)),
            w.p(Some(f.pclose))
        )
    };
    if r.fit.gfi.is_nan() && lead.is_none() {
        note += w.pick(
            " GFI and AGFI aren't reported with a mean structure or missing data (as AMOS).",
            " GFI dan AGFI tidak dilaporkan bila ada struktur rerata atau data hilang (seperti AMOS).",
        );
    }
    if let Some(rb) = lead {
        let name = if rb.method == "yuan_bentler" {
            "Yuan–Bentler"
        } else {
            w.pick(
                "mean- and variance-adjusted",
                "disesuaikan rerata dan varians",
            )
        };
        note += &if w.id {
            format!(
                " χ², CFI, TLI dan RMSEA di atas versi terskala ({name}; faktor skala {}); χ² tanpa koreksi = {}.",
                w.num(Some(rb.scaling)),
                w.num(Some(f.chi2))
            )
        } else {
            format!(
                " χ², CFI, TLI and RMSEA above are the scaled ones ({name}; scaling factor {}); the uncorrected χ² = {}.",
                w.num(Some(rb.scaling)),
                w.num(Some(f.chi2))
            )
        };
    } else if let Some(rb) = &f.robust {
        note += &if w.id {
            format!(
                " χ² Satorra–Bentler = {} (faktor skala {}, p = {}), CFI robust = {}, RMSEA robust = {}.",
                w.num(Some(rb.chi2)),
                w.num(Some(rb.scaling)),
                w.p(Some(rb.p)),
                w.num(Some(rb.cfi)),
                w.num(Some(rb.rmsea))
            )
        } else {
            format!(
                " Satorra–Bentler χ² = {} (scaling factor {}, p = {}), robust CFI = {}, robust RMSEA = {}.",
                w.num(Some(rb.chi2)),
                w.num(Some(rb.scaling)),
                w.p(Some(rb.p)),
                w.num(Some(rb.cfi)),
                w.num(Some(rb.rmsea))
            )
        };
    }
    if let Some(p) = f.bollen_stine_p {
        note += &if w.id {
            format!(" p bootstrap Bollen–Stine = {}.", w.p(Some(p)))
        } else {
            format!(" Bollen–Stine bootstrap p = {}.", w.p(Some(p)))
        };
    }
    blocks.push(json!(note));

    // Structural model.
    let paths: Vec<&kantor_sem::Estimate> = r
        .estimates
        .iter()
        .filter(|e| e.kind == ParamKind::Path)
        .collect();
    if !paths.is_empty() {
        blocks.push(json!({"h1": w.pick("Structural model", "Model struktural")}));
        let boot = r.bootstrap.is_some();
        let rows: Vec<Value> = paths
            .iter()
            .map(|e| {
                let mut row = vec![
                    json!(format!("{} → {}", e.from, e.to)),
                    json!(w.num(Some(e.estimate))),
                    json!(w.num(Some(e.se))),
                    json!(w.num(Some(e.cr))),
                    json!(w.p(Some(e.p))),
                    json!(w.num(Some(e.std))),
                ];
                if boot {
                    let b = e.boot_std.as_ref();
                    row.push(json!(w.ci([b.map(|b| b.bc_lo), b.map(|b| b.bc_hi)])));
                }
                row.push(json!(if e.p < 0.05 {
                    w.pick("Supported", "Diterima")
                } else {
                    w.pick("Not supported", "Ditolak")
                }));
                Value::Array(row)
            })
            .collect();
        let mut header = vec![
            json!(w.pick("Path", "Jalur")),
            json!(w.pick("Estimate", "Estimasi")),
            json!("S.E."),
            json!("C.R."),
            json!("p"),
            json!("β"),
        ];
        if boot {
            header.push(json!(w.pick("β 95% CI (BC)", "IK 95% β (BC)")));
        }
        header.push(json!(w.pick("Hypothesis", "Hipotesis")));
        let columns = if boot {
            json!([5, 2, 2, 2, 2, 2, 4, 3])
        } else {
            json!([5, 2, 2, 2, 2, 2, 3])
        };
        blocks.push(json!({
            "type": "table", "id": "paths",
            "caption": w.pick("Regression weights of the structural model", "Koefisien jalur model struktural (regression weights)"),
            "header": header, "rows": rows, "columns": columns,
        }));
        blocks.push(json!(w.pick(
            "*Note.* β = standardized regression weight. A hypothesis is supported when p < .05 (|C.R.| > 1.96).",
            "*Catatan.* β = koefisien jalur terstandar. Hipotesis diterima bila p < 0,05 (|C.R.| > 1,96)."
        )));
        let rows: Vec<Value> = r
            .smc
            .iter()
            .filter(|s| s.construct)
            .map(|s| json!([s.name, w.num(Some(s.value))]))
            .collect();
        blocks.push(json!({
            "type": "table", "id": "smc",
            "caption": w.pick("Squared multiple correlations", "Squared multiple correlations (R²)"),
            "header": [w.pick("Construct", "Konstruk"), "R²"],
            "rows": rows,
        }));
    }
    if !r.indirect.is_empty() {
        let boot = r.bootstrap.is_some();
        let mut rows = Vec::new();
        for e in &r.specific_indirect {
            let mut row = vec![
                json!(e.path.join(" → ")),
                json!(w.num(Some(e.estimate))),
                json!(w.num(Some(e.std))),
            ];
            if boot {
                let b = e.boot_std.as_ref();
                row.push(json!(w.ci([b.map(|b| b.bc_lo), b.map(|b| b.bc_hi)])));
                row.push(json!(w.p(b.map(|b| b.bc_p))));
            }
            rows.push(Value::Array(row));
        }
        let mut header = vec![
            json!(w.pick("Indirect path", "Jalur tidak langsung")),
            json!(w.pick("Estimate", "Estimasi")),
            json!("β"),
        ];
        if boot {
            header.push(json!(w.pick("β 95% CI (BC)", "IK 95% β (BC)")));
            header.push(json!("p (BC)"));
        }
        let columns = if boot {
            json!([6, 2, 2, 4, 2])
        } else {
            json!([6, 2, 2])
        };
        blocks.push(json!({
            "type": "table", "id": "indirect",
            "caption": w.pick("Indirect effects", "Efek tidak langsung"),
            "header": header, "rows": rows, "columns": columns,
        }));
        if boot {
            let mut items = Vec::new();
            for e in &r.indirect {
                let Some(m) = &e.mediation else { continue };
                let kind = match m.as_str() {
                    "full" => w.pick(
                        "full mediation (indirect only)",
                        "mediasi penuh (hanya tidak langsung)",
                    ),
                    "complementary" => w.pick(
                        "partial mediation (complementary)",
                        "mediasi parsial (komplementer)",
                    ),
                    "competitive" => w.pick(
                        "partial mediation (competitive)",
                        "mediasi parsial (kompetitif)",
                    ),
                    "direct_only" => w.pick(
                        "no mediation (direct only)",
                        "tidak ada mediasi (hanya langsung)",
                    ),
                    _ => w.pick("no effect", "tidak ada efek"),
                };
                items.push(format!("{} → {}: {kind}", e.from, e.to));
            }
            if !items.is_empty() {
                blocks.push(json!({"bullets": items}));
            }
            blocks.push(json!(w.pick(
                "*Note.* Bias-corrected bootstrap intervals (as AMOS); an effect is significant when its interval excludes zero. Mediation types after Zhao, Lynch and Chen (2010).",
                "*Catatan.* Interval bootstrap bias-corrected (seperti AMOS); efek signifikan bila intervalnya tidak memuat nol. Jenis mediasi menurut Zhao, Lynch dan Chen (2010)."
            )));
        } else {
            blocks.push(json!(w.pick(
                "*Note.* Run a bootstrap to test the indirect effects (AMOS tests them with bias-corrected bootstrap intervals).",
                "*Catatan.* Jalankan bootstrap untuk menguji efek tidak langsung (AMOS mengujinya dengan interval bootstrap bias-corrected)."
            )));
        }
    }
    // Covariances.
    let covs: Vec<Value> = r
        .estimates
        .iter()
        .filter(|e| e.kind.is_covariance())
        .map(|e| {
            json!([
                arrow(r, e),
                w.num(Some(e.estimate)),
                w.num(Some(e.se)),
                w.num(Some(e.cr)),
                w.p(Some(e.p)),
                w.num(Some(e.std))
            ])
        })
        .collect();
    if !covs.is_empty() {
        blocks.push(json!({
            "type": "table", "id": "covariances",
            "caption": w.pick("Covariances and correlations", "Kovarians dan korelasi"),
            "header": ["", w.pick("Covariance", "Kovarians"), "S.E.", "C.R.", "p", w.pick("Correlation", "Korelasi")],
            "rows": covs,
        }));
    }
    // Modification indices.
    if !r.modification.is_empty() {
        let rows: Vec<Value> = r
            .modification
            .iter()
            .take(15)
            .map(|m| {
                let what = match m.kind {
                    ParamKind::Loading | ParamKind::Path | ParamKind::HigherLoading => {
                        format!("{} ← {}", m.to, m.from)
                    }
                    k => format!("{} ↔ {}", label(r, &m.from, k), label(r, &m.to, k)),
                };
                json!([what, w.num(Some(m.mi)), w.num(Some(m.epc))])
            })
            .collect();
        blocks.push(json!({
            "type": "table", "id": "mi",
            "caption": w.pick("Largest modification indices", "Modification indices terbesar"),
            "header": ["", "M.I.", w.pick("Par Change", "Par Change")],
            "rows": rows,
        }));
        blocks.push(json!(if w.id {
            format!("*Catatan.* Indeks modifikasi minimal {} (ambang AMOS). Tambahkan korelasi error hanya bila ada alasan teoretis.{}", w.num(Some(r.mi_threshold)),
                if r.missing == Missing::Fiml { " Dengan FIML, indeks dihitung dari informasi ekspektasi pola-pola jawaban, seperti lavaan (AMOS tidak memberikannya)." } else { "" })
        } else {
            format!("*Note.* Modification indices of at least {} (AMOS's threshold). Free a correlated error only when theory justifies it.{}", w.num(Some(r.mi_threshold)),
                if r.missing == Missing::Fiml { " With FIML they come from the expected information of the answer patterns, as lavaan's (AMOS gives none)." } else { "" })
        }));
    }
    if let Some(mg) = &r.multigroup {
        blocks.push(json!({"h1": w.pick("Measurement invariance", "Uji invariansi pengukuran")}));
        let s2000 = mg
            .steps
            .iter()
            .any(|s| s.robust.as_ref().is_some_and(|r| r.test == "satorra_2000"));
        let rows: Vec<Value> = mg
            .steps
            .iter()
            .map(|s| {
                let sh = mg.shown(s);
                let name = match s.model.as_str() {
                    "configural" => w.pick("Configural", "Konfigural"),
                    "metric" if s2000 => w.pick(
                        "Metric (equal loadings and thresholds)",
                        "Metrik (loading dan threshold sama)",
                    ),
                    "metric" => w.pick("Metric (equal loadings)", "Metrik (loading sama)"),
                    "scalar" => w.pick(
                        "Scalar (and equal intercepts)",
                        "Skalar (dan intersep sama)",
                    ),
                    "strict" => w.pick(
                        "Strict (and equal error variances)",
                        "Ketat/strict (dan varians error sama)",
                    ),
                    _ => w.pick(
                        "Structural (equal loadings and paths; against metric)",
                        "Struktural (loading dan jalur sama; dibandingkan dengan metrik)",
                    ),
                };
                let delta = |v: String| if s.delta_df > 0 { v } else { String::new() };
                json!([
                    name,
                    w.num(Some(sh.chi2)),
                    s.df.to_string(),
                    w.num(Some(sh.cfi)),
                    w.num(Some(sh.rmsea)),
                    delta(w.num(Some(sh.delta_chi2))),
                    delta(s.delta_df.to_string()),
                    delta(w.p(Some(sh.delta_p))),
                    delta(w.num(Some(sh.delta_cfi))),
                ])
            })
            .collect();
        blocks.push(json!({
            "type": "table", "id": "invariance",
            "caption": if w.id { format!("Invariansi menurut {}", mg.column) } else { format!("Invariance across {}", mg.column) },
            "header": if mg.scaled() {
                json!(["Model", w.pick("χ² (scaled)", "χ² (terskala)"), "df", w.pick("Robust CFI", "CFI robust"), w.pick("Robust RMSEA", "RMSEA robust"), "Δχ² (scaled)", "Δdf", "p", "ΔCFI"])
            } else {
                json!(["Model", "χ²", "df", "CFI", "RMSEA", "Δχ²", "Δdf", "p", "ΔCFI"])
            },
            "rows": rows,
        }));
        blocks.push(json!(w.pick(
            "*Note.* Each model is compared with the one before it. Invariance holds when Δχ² is not significant or ΔCFI is at most 0.01 (Cheung & Rensvold, 2002).",
            "*Catatan.* Setiap model dibandingkan dengan model sebelumnya. Invariansi terpenuhi bila Δχ² tidak signifikan atau ΔCFI paling besar 0,01 (Cheung & Rensvold, 2002)."
        )));
        if s2000 {
            blocks.push(json!(w.pick(
                "*Note.* Ordinal indicators (WLSMV, delta parameterization): the metric model holds loadings and thresholds equal, freeing the later groups' scale factors. Each model's χ², CFI and RMSEA are the scaled-shifted ones, and Δχ² is Satorra's (2000) scaled-shifted difference, as lavaan's lavTestLRT.",
                "*Catatan.* Indikator ordinal (WLSMV, parameterisasi delta): model metrik menyamakan loading dan threshold, dengan faktor skala kelompok berikutnya dibebaskan. χ², CFI dan RMSEA setiap model adalah nilai scaled-shifted, dan Δχ² adalah selisih scaled-shifted Satorra (2000), seperti lavTestLRT lavaan."
            )));
        } else if mg.scaled() {
            blocks.push(json!(w.pick(
                "*Note.* With a robust estimator each model's χ², CFI and RMSEA are the scaled ones, and Δχ² is the scaled difference of Satorra and Bentler (2001), not the difference of the scaled χ² values.",
                "*Catatan.* Dengan estimator robust, χ², CFI dan RMSEA setiap model adalah nilai terskala, dan Δχ² adalah selisih terskala Satorra dan Bentler (2001), bukan selisih nilai χ² terskala."
            )));
        }
        let rows: Vec<Value> = mg
            .groups
            .iter()
            .skip(1)
            .flat_map(|g| {
                g.latent_means.iter().map(move |e| {
                    json!([
                        e.from,
                        g.name,
                        w.num(Some(e.estimate)),
                        w.num(Some(e.se)),
                        w.num(Some(e.cr)),
                        w.p(Some(e.p))
                    ])
                })
            })
            .collect();
        if !rows.is_empty() {
            let first = mg.groups.first().map_or("", |g| g.name.as_str());
            blocks.push(json!({
                "type": "table", "id": "latent_means",
                "caption": w.pick("Construct means (scalar model)", "Rerata konstruk (model skalar)"),
                "header": [w.pick("Construct", "Konstruk"), w.pick("Group", "Kelompok"), w.pick("Mean", "Rerata"), "S.E.", "C.R.", "p"],
                "rows": rows,
            }));
            blocks.push(json!(if w.id {
                format!("*Catatan.* Rerata konstruk kelompok {first} ditetapkan 0 (acuan); rerata kelompok lain adalah selisih terhadapnya, dapat ditafsirkan bila invariansi skalar terpenuhi.")
            } else {
                format!("*Note.* The construct means of group {first} are fixed at 0 (the reference); the other groups' are differences from it, interpretable when scalar invariance holds.")
            }));
        }
    }
    if let Some(t) = &r.nested {
        blocks
            .push(json!({"h1": w.pick("Nested model comparison", "Perbandingan model bersarang")}));
        let row = |name: &str, chi2: f64, df: i64, aic: f64| {
            json!([name, w.num(Some(chi2)), df.to_string(), w.num(Some(aic))])
        };
        blocks.push(json!({
            "type": "table", "id": "nested",
            "caption": w.pick("Nested models", "Model bersarang"),
            "header": ["Model", "χ²", "df", "AIC"],
            "rows": [row(&t.model, t.chi2, t.df, t.aic), row(&t.other, t.other_chi2, t.other_df, t.other_aic)],
        }));
        let how = match t.test.as_str() {
            "satorra_bentler_2001" => w.pick(
                "the scaled difference of Satorra and Bentler (2001)",
                "selisih terskala Satorra dan Bentler (2001)",
            ),
            "satorra_2000" => w.pick(
                "the scaled difference of Satorra (2000)",
                "selisih terskala Satorra (2000)",
            ),
            _ => w.pick("the chi-square difference", "selisih chi-square"),
        };
        blocks.push(json!(if w.id {
            format!(
                "Uji beda kedua model ({how}): Δχ² = {}, Δdf = {}, p = {}. {}",
                w.num(Some(t.delta_chi2)),
                t.delta_df,
                w.p(Some(t.p)),
                if t.p < 0.05 {
                    "Model yang lebih dibatasi cocok secara signifikan lebih buruk."
                } else {
                    "Model yang lebih dibatasi tidak cocok secara signifikan lebih buruk, sehingga model yang lebih sederhana dapat dipertahankan."
                }
            )
        } else {
            format!(
                "The two models compared by {how}: Δχ² = {}, Δdf = {}, p = {}. {}",
                w.num(Some(t.delta_chi2)),
                t.delta_df,
                w.p(Some(t.p)),
                if t.p < 0.05 {
                    "The more restricted model fits significantly worse."
                } else {
                    "The more restricted model doesn't fit significantly worse, so the simpler model can be kept."
                }
            )
        }));
    }
    if !r.warnings.is_empty() {
        blocks.push(json!({"h2": w.pick("Warnings", "Peringatan")}));
        blocks.push(json!({"bullets": r.warnings}));
    }
    json!({
        "preset": "report",
        "lang": if w.id { "id-ID" } else { "en-US" },
        "properties": {"title": title},
        "numbered_headings": false,
        "blocks": std::iter::once(json!({"type": "heading", "level": 1, "text": title, "numbered": false}))
            .chain(blocks)
            .collect::<Vec<_>>(),
    })
}

fn n(x: f64) -> Value {
    if x.is_finite() { json!(x) } else { Value::Null }
}

/// The results as sheets JSON: one sheet per AMOS table.
pub fn results_book(r: &SemResults, w: &Words) -> Value {
    let mut sheets = Vec::new();
    let sheet = |name: &str, header: Vec<&str>, rows: Vec<Vec<Value>>| -> Value {
        let ncols = header.len().max(1) as u32;
        let last = sheets_ui::pls::data::col_name(ncols - 1);
        let last_row = rows.len() + 1;
        let mut all = vec![Value::Array(header.iter().map(|h| json!(h)).collect())];
        all.extend(rows.into_iter().map(Value::Array));
        json!({
            "name": name,
            "rows": all,
            "formats": [
                {"range": format!("A1:{last}1"), "bold": true, "fill": "#E8EEF4", "borders": "bottom"},
                {"range": format!("B2:{last}{}", last_row.max(2)), "number_format": "0.000"},
            ],
            "freeze": "B2",
            "autofit": true,
        })
    };
    let boot = r.bootstrap.is_some();
    let mut header = vec![
        "Parameter",
        "Kind",
        "Estimate",
        "S.E.",
        "C.R.",
        "P",
        "Standardized",
    ];
    if boot {
        header.extend(["Boot S.E.", "BC lower", "BC upper", "BC p"]);
    }
    let labelled = r.estimates.iter().any(|e| e.label.is_some());
    if labelled {
        header.push("Label");
    }
    let rows: Vec<Vec<Value>> = r
        .estimates
        .iter()
        .map(|e| {
            let mut row = vec![
                json!(arrow(r, e)),
                json!(kind_name(e.kind)),
                n(e.estimate),
                if e.free { n(e.se) } else { Value::Null },
                if e.free { n(e.cr) } else { Value::Null },
                if !e.free {
                    Value::Null
                } else if e.p < 0.001 {
                    json!(amos_p(e.p, w))
                } else {
                    n(e.p)
                },
                n(e.std),
            ];
            if boot {
                let b = e.boot.as_ref();
                row.extend([
                    b.map_or(Value::Null, |b| n(b.se)),
                    b.map_or(Value::Null, |b| n(b.bc_lo)),
                    b.map_or(Value::Null, |b| n(b.bc_hi)),
                    b.map_or(Value::Null, |b| n(b.bc_p)),
                ]);
            }
            if labelled {
                row.push(json!(e.label.clone().unwrap_or_default()));
            }
            row
        })
        .collect();
    sheets.push(sheet(w.pick("Estimates", "Estimasi"), header, rows));
    let f = &r.fit;
    let mut rows: Vec<Vec<Value>> = vec![
        vec![json!("CMIN (χ²)"), n(f.chi2), json!(""), json!("")],
        vec![json!("DF"), json!(f.df), json!(""), json!("")],
        vec![json!("P"), n(f.p), json!("≥ 0.05"), json!("")],
        vec![json!("NPAR"), json!(f.npar), json!(""), json!("")],
    ];
    for c in rules::fit_checks(f) {
        if c.index == "Chi-square p" {
            continue;
        }
        rows.push(vec![
            json!(c.index),
            n(c.value),
            json!(c.criterion),
            json!(verdict_words(c.verdict, w)),
        ]);
    }
    for (k, v) in [
        ("RMSEA LO 90", f.rmsea_lo90),
        ("RMSEA HI 90", f.rmsea_hi90),
        ("RFI", f.rfi),
        ("PGFI", f.pgfi),
        ("PNFI", f.pnfi),
        ("PCFI", f.pcfi),
        ("AIC", f.aic),
        ("ECVI", f.ecvi),
        ("HOELTER .05", f.hoelter05),
        ("HOELTER .01", f.hoelter01),
        ("Baseline χ²", f.baseline_chi2),
    ] {
        rows.push(vec![json!(k), n(v), json!(""), json!("")]);
    }
    if let Some(rb) = &f.robust {
        let name = match rb.method.as_str() {
            "yuan_bentler" => "Yuan–Bentler χ² (MLR)",
            "scaled_shifted" => "Scaled-shifted χ² (WLSMV)",
            _ => "Satorra–Bentler χ²",
        };
        for (k, v) in [
            (name, rb.chi2),
            ("Scaling factor", rb.scaling),
            ("Shift", rb.shift.unwrap_or(f64::NAN)),
            ("Scaled p", rb.p),
            ("Robust CFI", rb.cfi),
            ("Robust TLI", rb.tli),
            ("Robust RMSEA", rb.rmsea),
            ("Uncorrected χ²", f.chi2),
        ] {
            if v.is_finite() {
                rows.push(vec![json!(k), n(v), json!(""), json!("")]);
            }
        }
    }
    if let Some(p) = f.bollen_stine_p {
        rows.push(vec![json!("Bollen–Stine p"), n(p), json!(""), json!("")]);
    }
    sheets.push(sheet(
        w.pick("Model Fit", "Kecocokan Model"),
        vec!["Index", "Value", "Criterion", "Result"],
        rows,
    ));
    let rows: Vec<Vec<Value>> = r
        .validity
        .constructs
        .iter()
        .map(|c| {
            vec![
                json!(c.name),
                n(c.cr),
                n(c.ave),
                n(c.msv),
                n(c.max_r_h),
                n(c.sqrt_ave),
            ]
        })
        .collect();
    sheets.push(sheet(
        w.pick("Validity", "Validitas"),
        vec!["Construct", "CR", "AVE", "MSV", "MaxR(H)", "√AVE"],
        rows,
    ));
    let mat = |t: &kantor_sem::Table| -> (Vec<String>, Vec<Vec<Value>>) {
        let header = std::iter::once(String::new())
            .chain(t.cols.iter().cloned())
            .collect();
        let rows = t
            .rows
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let mut row = vec![json!(name)];
                row.extend(
                    t.values[i]
                        .iter()
                        .map(|v| v.map_or(Value::Null, |v| json!(v))),
                );
                row
            })
            .collect();
        (header, rows)
    };
    for (name, t) in [
        ("Fornell-Larcker", &r.validity.fornell_larcker),
        ("HTMT", &r.validity.htmt),
        (w.pick("Std Residuals", "Residual Std"), &r.std_residuals),
    ] {
        let (h, rows) = mat(t);
        sheets.push(sheet(name, h.iter().map(String::as_str).collect(), rows));
    }
    let rows: Vec<Vec<Value>> = r
        .smc
        .iter()
        .map(|s| vec![json!(s.name), n(s.value)])
        .collect();
    sheets.push(sheet("SMC", vec!["Variable", "R²"], rows));
    if !r.indirect.is_empty() {
        let mut header = vec!["Effect", "Estimate", "Standardized"];
        if boot {
            header.extend(["BC lower (std)", "BC upper (std)", "BC p", "Mediation"]);
        }
        let mut rows: Vec<Vec<Value>> = Vec::new();
        for e in &r.indirect {
            let mut row = vec![
                json!(format!("{} → {} (total indirect)", e.from, e.to)),
                n(e.estimate),
                n(e.std),
            ];
            if boot {
                let b = e.boot_std.as_ref();
                row.extend([
                    b.map_or(Value::Null, |b| n(b.bc_lo)),
                    b.map_or(Value::Null, |b| n(b.bc_hi)),
                    b.map_or(Value::Null, |b| n(b.bc_p)),
                    json!(e.mediation.clone().unwrap_or_default()),
                ]);
            }
            rows.push(row);
        }
        for e in &r.specific_indirect {
            let mut row = vec![json!(e.path.join(" → ")), n(e.estimate), n(e.std)];
            if boot {
                let b = e.boot_std.as_ref();
                row.extend([
                    b.map_or(Value::Null, |b| n(b.bc_lo)),
                    b.map_or(Value::Null, |b| n(b.bc_hi)),
                    b.map_or(Value::Null, |b| n(b.bc_p)),
                    json!(""),
                ]);
            }
            rows.push(row);
        }
        sheets.push(sheet(
            w.pick("Indirect Effects", "Efek Tidak Langsung"),
            header,
            rows,
        ));
    }
    let rows: Vec<Vec<Value>> = r
        .modification
        .iter()
        .map(|m| {
            let what = match m.kind {
                ParamKind::Loading | ParamKind::Path | ParamKind::HigherLoading => {
                    format!("{} <--- {}", m.to, m.from)
                }
                k => format!("{} <--> {}", label(r, &m.from, k), label(r, &m.to, k)),
            };
            vec![json!(what), n(m.mi), n(m.epc)]
        })
        .collect();
    sheets.push(sheet(
        w.pick("Modification Indices", "Modification Indices"),
        vec!["Parameter", "M.I.", "Par Change"],
        rows,
    ));
    let mut rows: Vec<Vec<Value>> = r
        .normality
        .variables
        .iter()
        .map(|v| {
            vec![
                json!(v.name),
                n(v.min),
                n(v.max),
                n(v.skew),
                n(v.skew_cr),
                n(v.kurtosis),
                n(v.kurtosis_cr),
            ]
        })
        .collect();
    rows.push(vec![
        json!("Multivariate"),
        Value::Null,
        Value::Null,
        Value::Null,
        Value::Null,
        n(r.normality.multivariate_kurtosis),
        n(r.normality.multivariate_cr),
    ]);
    sheets.push(sheet(
        w.pick("Normality", "Normalitas"),
        vec!["Variable", "min", "max", "skew", "c.r.", "kurtosis", "c.r."],
        rows,
    ));
    let rows: Vec<Vec<Value>> = r
        .outliers
        .iter()
        .map(|o| vec![json!(o.row), n(o.d2), n(o.p1), n(o.p2)])
        .collect();
    sheets.push(sheet(
        w.pick("Mahalanobis", "Mahalanobis"),
        vec!["Row", "d²", "p1", "p2"],
        rows,
    ));
    if let Some(mg) = &r.multigroup {
        let rows: Vec<Vec<Value>> = mg
            .steps
            .iter()
            .map(|s| {
                let mut row = vec![
                    json!(s.model),
                    json!(s.against),
                    n(s.chi2),
                    json!(s.df),
                    n(s.cfi),
                    n(s.rmsea),
                    n(s.delta_chi2),
                    json!(s.delta_df),
                    n(s.delta_p),
                    n(s.delta_cfi),
                ];
                if mg.scaled() {
                    let sh = mg.shown(s);
                    let rb = s.robust.as_ref();
                    row.extend([
                        n(sh.chi2),
                        rb.map_or(Value::Null, |r| n(r.scaling)),
                        n(sh.cfi),
                        n(sh.rmsea),
                        n(sh.delta_chi2),
                        n(sh.delta_p),
                        n(sh.delta_cfi),
                    ]);
                }
                row
            })
            .collect();
        let mut header = vec![
            "Model", "Against", "χ²", "df", "CFI", "RMSEA", "Δχ²", "Δdf", "p", "ΔCFI",
        ];
        if mg.scaled() {
            header.extend([
                "χ² scaled",
                "Scaling",
                "Robust CFI",
                "Robust RMSEA",
                "Δχ² scaled (S-B 2001)",
                "p scaled",
                "Robust ΔCFI",
            ]);
        }
        sheets.push(sheet(w.pick("Invariance", "Invariansi"), header, rows));
        let mut rows: Vec<Vec<Value>> = Vec::new();
        for g in &mg.groups {
            for e in &g.estimates {
                rows.push(vec![
                    json!(g.name),
                    json!(arrow(r, e)),
                    json!(kind_name(e.kind)),
                    n(e.estimate),
                    if e.free { n(e.se) } else { Value::Null },
                    if e.free { n(e.p) } else { Value::Null },
                    n(e.std),
                ]);
            }
        }
        sheets.push(sheet(
            w.pick("Groups", "Kelompok"),
            vec![
                "Group",
                "Parameter",
                "Kind",
                "Estimate",
                "S.E.",
                "P",
                "Standardized",
            ],
            rows,
        ));
        let rows: Vec<Vec<Value>> = mg
            .groups
            .iter()
            .flat_map(|g| {
                g.latent_means.iter().map(move |e| {
                    vec![
                        json!(g.name),
                        json!(e.from),
                        n(e.estimate),
                        if e.free { n(e.se) } else { Value::Null },
                        if e.free { n(e.p) } else { Value::Null },
                    ]
                })
            })
            .collect();
        if !rows.is_empty() {
            sheets.push(sheet(
                w.pick("Construct Means", "Rerata Konstruk"),
                vec!["Group", "Construct", "Mean", "S.E.", "P"],
                rows,
            ));
        }
    }
    if let Some(t) = &r.nested {
        sheets.push(sheet(
            w.pick("Nested", "Bersarang"),
            vec!["Model", "χ²", "df", "AIC", "Test", "Δχ²", "Δdf", "p"],
            vec![
                vec![
                    json!(t.model),
                    n(t.chi2),
                    json!(t.df),
                    n(t.aic),
                    json!(t.test),
                    n(t.delta_chi2),
                    json!(t.delta_df),
                    n(t.p),
                ],
                vec![
                    json!(t.other),
                    n(t.other_chi2),
                    json!(t.other_df),
                    n(t.other_aic),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                ],
            ],
        ));
    }
    json!({"sheets": sheets, "active": w.pick("Estimates", "Estimasi")})
}

/// Estimate `other` with the same settings and compare it with `r`'s
/// model as nested models (lavaan's `lavTestLRT`).
pub fn compare_with(
    r: &mut SemResults,
    data: &kantor_sem::Data,
    other: &Model,
    opts: &kantor_sem::SemOptions,
    names: (&str, &str),
) -> Result<()> {
    let mut o = opts.clone();
    o.bootstrap = None;
    o.group = None;
    let b = kantor_sem::estimate(data, other, &o)
        .map_err(|e| anyhow::anyhow!("the other model: {e}"))?;
    r.nested = Some(kantor_sem::nested_test(r, &b, names).map_err(|e| anyhow::anyhow!("{e}"))?);
    Ok(())
}

/// A model's name for reports: its layout name, else `fallback`.
pub fn model_name(m: &Model, fallback: &str) -> String {
    m.layout
        .as_ref()
        .and_then(|l| l.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

/// Whether `pls_run`'s arguments ask for CB-SEM: `estimator: "cb_sem"`,
/// `robust: "mlr"` / `"wlsmv"`, `missing: "fiml"`, or a model whose
/// `estimator` is `cb_sem` (unless `estimator: "pls"`).
pub fn wants_cb_sem(args: &Value, base: Option<&Path>) -> bool {
    // `robust: "mlr"` or `"wlsmv"`, or FIML: CB-SEM's.
    if args.get("robust").is_some_and(Value::is_string)
        || args.get("missing").and_then(Value::as_str) == Some("fiml")
    {
        return args.get("estimator").and_then(Value::as_str) != Some("pls");
    }
    match args.get("estimator").and_then(Value::as_str) {
        Some(e) => matches!(e, "cb_sem" | "cbsem" | "sem"),
        None => args
            .get("model")
            .and_then(|m| model_from(m, base).ok())
            .is_some_and(|m| m.estimator == kantor_sem::Estimator::CbSem),
    }
}

/// Run `pls_run`'s arguments for CB-SEM: `{model, data, sheet, range, ...settings,
/// report, workbook, results_json}`. Returns the summary.
pub fn run_tool(args: &Value, base: Option<&Path>) -> Result<Value> {
    let data_path = resolve(super::req_str(args, "data")?, base)?;
    let model = model_from(args.get("model").context("`model` is required")?, base)?;
    let opts = Settings::from_args(args)?.options(&model)?;
    let sheet = sheet_arg(args);
    let mut loaded = read_data(&data_path, sheet.as_deref(), super::opt_str(args, "range")?)?;
    code_groups(&mut loaded, &opts);
    let checked = check_json(&loaded, &model, &opts);
    if super::opt_bool(args, "check")?.unwrap_or(false) {
        return Ok(checked);
    }
    if checked["errors"].as_u64().unwrap_or(0) > 0 {
        bail!(
            "the model doesn't fit the data: {}",
            checked["findings"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|f| f["level"] == "error")
                .filter_map(|f| f["message"].as_str())
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
    let mut r =
        kantor_sem::estimate(&loaded.data, &model, &opts).map_err(|e| anyhow::anyhow!("{e}"))?;
    if let Some(v) = args.get("compare").filter(|v| !v.is_null()) {
        let other = model_from(v, base)?;
        let names = (
            model_name(&model, "Model"),
            model_name(&other, "Other model"),
        );
        compare_with(&mut r, &loaded.data, &other, &opts, (&names.0, &names.1))?;
    }
    let mut out = summary(&r);
    out["data"] = json!({"file": data_path.display().to_string(), "sheet": loaded.sheet, "range": loaded.range});
    let words = Words {
        id: matches!(super::opt_str(args, "lang")?, Some("id" | "id-ID")),
    };
    let overwrite = super::opt_bool(args, "overwrite")?.unwrap_or(false);
    let mut written = Vec::new();
    for key in ["report", "workbook", "results_json"] {
        let Some(p) = super::opt_str(args, key)? else {
            continue;
        };
        let path = resolve(p, base)?;
        if path.exists() && !overwrite {
            bail!(
                "{} exists; pass overwrite=true to replace it",
                path.display()
            );
        }
        write_output(&r, &path, &words, None)?;
        written.push(path.display().to_string());
    }
    if !written.is_empty() {
        out["files"] = json!(written);
    }
    Ok(out)
}

/// Write the results as .json (everything), .docx (the report) or .xlsx,
/// by the file's extension.
pub fn write_output(r: &SemResults, path: &Path, words: &Words, title: Option<&str>) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let bytes = match ext.as_str() {
        "json" => serde_json::to_vec_pretty(r)?,
        "docx" => super::docs_author::build(&report_doc(r, words, title), None)?.bytes,
        "xlsx" => {
            let book = super::sheets_author::build(&results_book(r, words), None)?;
            super::sheets_author::to_bytes(&book)?
        }
        _ => bail!(
            "{}: the output must be .json, .docx or .xlsx",
            path.display()
        ),
    };
    crate::cli::slides::write_file(path, &bytes)
}

/// The Sheets CB-SEM tab's Export.
pub fn write_for_ui(r: &SemResults, path: &Path, id: bool) -> Result<()> {
    write_output(r, path, &Words { id }, None)
}

/// The summary as text, for the Sheets tab's Explain results.
pub fn summary_text(r: &SemResults) -> String {
    serde_json::to_string_pretty(&summary(r)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sheets_engine::Workbook;

    fn fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../kantor_sem/tests")
    }

    #[std::prelude::v1::test]
    fn runs_on_a_csv_and_writes_reports() {
        let dir = tempfile::tempdir().unwrap();
        let t = fixture();
        let model = json!({
            "constructs": [
                {"name": "Quality", "indicators": ["QU1", "QU2", "QU3", "QU4"]},
                {"name": "Trust", "indicators": ["TR1", "TR2", "TR3", "TR4"]},
                {"name": "Satisfaction", "indicators": ["SA1", "SA2", "SA3", "SA4"]},
                {"name": "Loyalty", "indicators": ["LO1", "LO2", "LO3", "LO4"]},
            ],
            "paths": [["Quality", "Satisfaction"], ["Trust", "Satisfaction"], ["Satisfaction", "Loyalty"], ["Quality", "Loyalty"]],
            "estimator": "cb_sem",
        });
        let args = json!({
            "data": t.join("data/likert.csv"),
            "model": model,
            "bootstrap": 100, "seed": 3, "robust": true, "group": "gender",
            "report": dir.path().join("report.docx"),
            "workbook": dir.path().join("results.xlsx"),
            "results_json": dir.path().join("results.json"),
            "lang": "id",
        });
        let out = run_tool(&args, None).unwrap();
        assert_eq!(out["n"], 250);
        assert_eq!(out["fit"]["df"], 99);
        assert_eq!(out["paths"].as_array().unwrap().len(), 4);
        assert!(out["indirect"][0]["bootstrap"]["bc_ci"].is_array(), "{out}");
        assert!(out["fit"]["satorra_bentler"]["chi2"].is_number());
        assert_eq!(out["multigroup"]["groups"].as_array().unwrap().len(), 2);
        assert_eq!(out["files"].as_array().unwrap().len(), 3);
        let book = Workbook::open(dir.path().join("results.xlsx")).unwrap();
        for name in [
            "Estimasi",
            "Kecocokan Model",
            "Validitas",
            "Normalitas",
            "Invariansi",
        ] {
            assert!(book.sheet_names().iter().any(|s| s == name), "{name}");
        }
        assert!(
            std::fs::metadata(dir.path().join("report.docx"))
                .unwrap()
                .len()
                > 2000
        );
        // English report.
        let args = json!({
            "data": t.join("data/hs.csv"),
            "model": {"constructs": [
                {"name": "visual", "indicators": ["x1", "x2", "x3"]},
                {"name": "textual", "indicators": ["x4", "x5", "x6"]},
                {"name": "speed", "indicators": ["x7", "x8", "x9"]}]},
            "report": dir.path().join("cfa.docx"),
        });
        let out = run_tool(&args, None).unwrap();
        assert_eq!(out["fit"]["df"], 24);
        assert!(out["modification_indices"].as_array().unwrap().len() > 3);
        // check only.
        let checked = run_tool(&json!({"data": t.join("data/hs.csv"), "model": {"constructs": [{"name": "F", "indicators": ["x1", "nope"]}]}, "check": true}), None).unwrap();
        assert_eq!(checked["errors"], 1);
    }

    #[std::prelude::v1::test]
    fn second_order_nested_interaction_and_wlsmv_groups() {
        let dir = tempfile::tempdir().unwrap();
        let t = fixture();
        let firsts = json!([
            {"name": "Quality", "indicators": ["QU1", "QU2", "QU3", "QU4"]},
            {"name": "Trust", "indicators": ["TR1", "TR2", "TR3", "TR4"]},
            {"name": "Satisfaction", "indicators": ["SA1", "SA2", "SA3", "SA4"]},
            {"name": "Loyalty", "indicators": ["LO1", "LO2", "LO3", "LO4"]},
        ]);
        let mut cons = firsts.as_array().unwrap().clone();
        cons.push(
            json!({"name": "Experience", "dimensions": ["Quality", "Trust", "Satisfaction"]}),
        );
        let hoc = json!({"constructs": cons, "paths": [["Experience", "Loyalty"]], "estimator": "cb_sem"});
        let mut equal = hoc.clone();
        equal["labels"] = json!({"Experience -> Trust": "a", "Experience -> Satisfaction": "a"});
        let out = run_tool(
            &json!({
                "data": t.join("data/likert.csv"), "model": hoc, "compare": equal,
                "report": dir.path().join("hoc.docx"), "workbook": dir.path().join("hoc.xlsx"),
            }),
            None,
        )
        .unwrap();
        assert_eq!(out["second_order_loadings"].as_array().unwrap().len(), 3);
        assert_eq!(out["nested"]["delta_df"], 1, "{out}");
        assert_eq!(out["nested"]["test"], "chi2_difference");
        let book = Workbook::open(dir.path().join("hoc.xlsx")).unwrap();
        assert!(book.sheet_names().iter().any(|s| s == "Nested"));
        // A latent interaction (product indicators).
        let mut cons = firsts.as_array().unwrap().clone();
        cons.push(json!({"name": "QxT", "interaction": {"of": ["Quality", "Trust"]}}));
        let inter = json!({"constructs": cons, "estimator": "cb_sem", "paths": [
            ["Quality", "Satisfaction"], ["Trust", "Satisfaction"], ["QxT", "Satisfaction"],
            ["Satisfaction", "Loyalty"]]});
        let out = run_tool(
            &json!({"data": t.join("data/likert.csv"), "model": inter, "report": dir.path().join("x.docx")}),
            None,
        )
        .unwrap();
        assert!(
            out["paths"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["from"] == "QxT"),
            "{out}"
        );
        // WLSMV, ordinal and continuous, across groups.
        let mixed = json!({"constructs": firsts, "estimator": "cb_sem",
            "paths": [["Quality", "Satisfaction"], ["Trust", "Satisfaction"], ["Satisfaction", "Loyalty"]],
            "sem": {"estimator": "wlsmv", "ordinal": ["QU1", "QU2", "QU3", "QU4", "TR1", "TR2", "TR3", "TR4"]}});
        let out = run_tool(
            &json!({"data": t.join("data/likert.csv"), "model": mixed, "group": "gender",
                    "report": dir.path().join("w.docx"), "lang": "id"}),
            None,
        )
        .unwrap();
        assert_eq!(out["estimator"], "WLSMV");
        assert_eq!(
            out["multigroup"]["invariance"][1]["scaled"]["test"], "satorra_2000",
            "{out}"
        );
    }

    #[std::prelude::v1::test]
    fn fiml_mlr_wlsmv_labels_and_invariance() {
        let dir = tempfile::tempdir().unwrap();
        let t = fixture();
        let hs = json!({"constructs": [
            {"name": "visual", "indicators": ["x1", "x2", "x3"]},
            {"name": "textual", "indicators": ["x4", "x5", "x6"]},
            {"name": "speed", "indicators": ["x7", "x8", "x9"]}],
            "labels": {"visual -> x2": "a", "visual -> x3": "a"}});
        let out = run_tool(
            &json!({
                "data": t.join("data/hs_missing.csv"), "model": hs, "missing": "fiml",
                "robust": "mlr", "group": "school", "lang": "id",
                "report": dir.path().join("fiml.docx"), "workbook": dir.path().join("fiml.xlsx"),
            }),
            None,
        )
        .unwrap();
        assert_eq!(out["estimator"], "MLR");
        assert_eq!(out["n"], 300);
        assert!(out["missing_cases"].as_u64().unwrap() > 0);
        assert!(out["fit"]["yuan_bentler"]["chi2"].is_number(), "{out}");
        assert!(
            out["equal_parameters"][0]
                .as_str()
                .unwrap()
                .starts_with("a (")
        );
        let steps: Vec<&str> = out["multigroup"]["invariance"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|s| s["model"].as_str())
            .collect();
        assert_eq!(steps, ["configural", "metric", "scalar", "strict"]);
        // MLR: scaled steps, Satorra–Bentler (2001) differences.
        assert_eq!(
            out["multigroup"]["invariance"][1]["scaled"]["test"],
            "satorra_bentler_2001"
        );
        assert_eq!(
            out["multigroup"]["latent_means"].as_array().unwrap().len(),
            3
        );
        let book = Workbook::open(dir.path().join("fiml.xlsx")).unwrap();
        assert!(book.sheet_names().iter().any(|s| s == "Rerata Konstruk"));
        // Ordinal answers.
        let model = json!({
            "constructs": [
                {"name": "Quality", "indicators": ["QU1", "QU2", "QU3", "QU4"]},
                {"name": "Trust", "indicators": ["TR1", "TR2", "TR3", "TR4"]},
                {"name": "Satisfaction", "indicators": ["SA1", "SA2", "SA3", "SA4"]},
                {"name": "Loyalty", "indicators": ["LO1", "LO2", "LO3", "LO4"]},
            ],
            "paths": [["Quality", "Satisfaction"], ["Trust", "Satisfaction"], ["Satisfaction", "Loyalty"]],
        });
        let out = run_tool(
            &json!({
                "data": t.join("data/likert.csv"), "model": model, "robust": "wlsmv",
                "report": dir.path().join("wlsmv.docx"), "workbook": dir.path().join("wlsmv.xlsx"),
            }),
            None,
        )
        .unwrap();
        assert_eq!(out["estimator"], "WLSMV");
        assert!(out["fit"]["scaled_shifted"]["shift"].is_number(), "{out}");
        assert!(Settings::from_args(&json!({"robust": "nope"})).is_err());
    }

    #[std::prelude::v1::test]
    fn amos_p_stars() {
        let w = Words { id: false };
        assert_eq!(amos_p(0.0004, &w), "***");
        assert_eq!(amos_p(0.0123, &w), "0.012");
        assert_eq!(verdict_name(Some(Verdict::Good)), "good");
    }
}
