//! PLS-SEM on files: data from a workbook or CSV (through the Sheets
//! engine), a model in JSON (docs/pls-json.md), the estimate from
//! `kantor_pls`, and what is made of it: a compact summary for the AI
//! (`pls_run`), an APA-style report (.docx through `docs_author`) and a
//! results workbook (.xlsx through `sheets_author`). Shared by `kantor pls`
//! and the MCP tools.

use std::path::Path;

use anyhow::{Context as _, Result, bail};
use kantor_pls::{
    Algorithm, Bootstrap, Estimate, Fimix, Ipma, Measurement, MediationKind, Mga, Model, Options,
    Predict, Results, SignChanges, Weighting,
};
use serde_json::{Map, Value, json};
use sheets_engine::Workbook;

pub use sheets_ui::pls::data::Loaded;

/// Read `path` (.xlsx, .xls, .xlsb, .ods, .csv, .tsv): the first row of
/// `range` (default: the sheet's used area) names the columns, the rows
/// below are observations. Empty cells and text are missing values.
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
    if rows == 0 || bottom <= top {
        bail!("the data needs a header row and at least one row below it");
    }
    let range = sheets_engine::CellRange {
        top,
        left,
        bottom,
        right,
    };
    sheets_ui::pls::data::read(&book, index, range)
}

/// `sheet`: a name, or a number from 1.
pub fn sheet_arg(args: &Value) -> Option<String> {
    match args.get("sheet")? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A path argument: absolute (or `~/…`), or relative to `base` when given.
pub(crate) fn resolve(p: &str, base: Option<&Path>) -> Result<std::path::PathBuf> {
    match base {
        Some(b) if Path::new(p.trim()).is_relative() && !p.trim().starts_with("~/") => {
            Ok(b.join(p.trim()))
        }
        _ => super::path_arg(p),
    }
}

/// A model from JSON: the object itself, or a path to a file holding it.
pub fn model_from(v: &Value, base: Option<&Path>) -> Result<Model> {
    let v = match v {
        Value::String(p) => {
            let path = resolve(p, base)?;
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("can't read the model {}", path.display()))?;
            serde_json::from_str(&text)
                .with_context(|| format!("{} is not valid JSON", path.display()))?
        }
        other => other.clone(),
    };
    serde_json::from_value(v).context("the model doesn't match docs/pls-json.md")
}

/// Settings given on the command line or in tool arguments, over the
/// model's own `options`.
#[derive(Default)]
pub struct Settings {
    pub algorithm: Option<Algorithm>,
    pub weighting: Option<Weighting>,
    pub bootstrap: Option<usize>,
    pub seed: Option<u64>,
    pub alpha: Option<f64>,
    pub missing: Option<kantor_pls::Missing>,
    pub missing_value: Option<f64>,
    pub sign_changes: Option<SignChanges>,
    pub bca: Option<bool>,
    /// PLSpredict, IPMA and multigroup analysis (docs/pls-json.md).
    pub predict: Option<Predict>,
    pub ipma: Option<Ipma>,
    pub mga: Option<Mga>,
    /// FIMIX-PLS segmentation (round 3).
    pub fimix: Option<Fimix>,
}

impl Settings {
    /// From tool arguments (`algorithm`, `weighting`, `bootstrap`, `seed`,
    /// `alpha`, `missing`, `missing_value`, `sign_changes`, `bca`).
    pub fn from_args(args: &Value) -> Result<Self> {
        fn de<T: serde::de::DeserializeOwned>(
            args: &Value,
            key: &str,
            what: &str,
        ) -> Result<Option<T>> {
            args.get(key)
                .filter(|v| !v.is_null())
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()
                .with_context(|| format!("`{key}`: {what}"))
        }
        let num = |key: &str| -> Result<Option<f64>> {
            match args.get(key).filter(|v| !v.is_null()) {
                None => Ok(None),
                Some(v) => v
                    .as_f64()
                    .map(Some)
                    .with_context(|| format!("`{key}` must be a number")),
            }
        };
        Ok(Self {
            algorithm: de(args, "algorithm", "pls or plsc")?,
            weighting: de(args, "weighting", "path, centroid or factorial")?,
            bootstrap: super::opt_count(args, "bootstrap", 0)?.map(|n| n as usize),
            seed: super::opt_count(args, "seed", 0)?,
            alpha: num("alpha")?,
            missing: de(args, "missing", "listwise or mean")?,
            missing_value: num("missing_value")?,
            sign_changes: de(args, "sign_changes", "none, construct or individual")?,
            bca: super::opt_bool(args, "bca")?,
            predict: match args.get("predict").filter(|v| !v.is_null()) {
                None | Some(Value::Bool(false)) => None,
                Some(Value::Bool(true)) => Some(Predict::default()),
                Some(v) => Some(
                    serde_json::from_value(v.clone())
                        .context("`predict`: true or {folds, repetitions, seed, approach}")?,
                ),
            },
            ipma: match args.get("ipma").filter(|v| !v.is_null()) {
                None => None,
                Some(Value::String(t)) => Some(Ipma {
                    target: t.clone(),
                    scale: None,
                }),
                Some(v) => Some(
                    serde_json::from_value(v.clone())
                        .context("`ipma`: the target construct, or {target, scale: [min, max]}")?,
                ),
            },
            mga: match args.get("mga").filter(|v| !v.is_null()) {
                None => None,
                Some(Value::String(g)) => Some(Mga {
                    group: g.clone(),
                    ..Default::default()
                }),
                Some(v) => Some(serde_json::from_value(v.clone()).context(
                    "`mga`: the group column, or {group, groups, permutations, bootstrap, seed, micom}",
                )?),
            },
            fimix: match args.get("fimix").filter(|v| !v.is_null()) {
                None | Some(Value::Bool(false)) => None,
                Some(Value::Bool(true)) => Some(Fimix::default()),
                Some(Value::Number(k)) => Some(Fimix {
                    segments: k
                        .as_u64()
                        .filter(|k| (1..=10).contains(k))
                        .context("`fimix`: 1 to 10 segments")? as usize,
                    ..Default::default()
                }),
                Some(v) => Some(
                    serde_json::from_value(v.clone())
                        .context("`fimix`: the most segments, or {segments, starts, seed}")?,
                ),
            },
        })
    }

    pub fn options(&self, model: &Model) -> Result<Options> {
        let mut o = model.options.clone().unwrap_or_default();
        if let Some(a) = self.algorithm {
            o.algorithm = a;
        }
        if let Some(w) = self.weighting {
            o.weighting = w;
        }
        if let Some(m) = self.missing {
            o.missing = m;
        }
        if self.missing_value.is_some() {
            o.missing_value = self.missing_value;
        }
        if self.predict.is_some() {
            o.predict.clone_from(&self.predict);
        }
        if self.ipma.is_some() {
            o.ipma.clone_from(&self.ipma);
        }
        if self.mga.is_some() {
            o.mga.clone_from(&self.mga);
        }
        if self.fimix.is_some() {
            o.fimix.clone_from(&self.fimix);
        }
        if let Some(f) = &o.fimix
            && (f.segments > 10 || f.starts > 100)
        {
            bail!("FIMIX-PLS: at most 10 segments and 100 starts");
        }
        if let Some(m) = &o.mga
            && (m.permutations > 20_000 || m.bootstrap > 20_000)
        {
            bail!("at most 20000 permutations and bootstrap subsamples per group");
        }
        match self.bootstrap {
            Some(0) => o.bootstrap = None,
            Some(n) => o.bootstrap.get_or_insert_with(Bootstrap::default).samples = n,
            None => {}
        }
        if let Some(b) = &mut o.bootstrap {
            if let Some(s) = self.seed {
                b.seed = s;
            }
            if let Some(a) = self.alpha {
                if !(a > 0.0 && a < 1.0) {
                    bail!("`alpha` must be between 0 and 1 (0.05 for 95% intervals)");
                }
                b.alpha = a;
            }
            if let Some(s) = self.sign_changes {
                b.sign_changes = s;
            }
            if let Some(x) = self.bca {
                b.bca = x;
            }
            if b.samples > 100_000 {
                bail!("at most 100000 bootstrap subsamples");
            }
        }
        Ok(o)
    }
}

/// Findings as JSON, with the notes from reading the data.
pub fn check_json(loaded: &Loaded, model: &Model, opts: &Options) -> Value {
    let mut findings: Vec<Value> = kantor_pls::check(&loaded.data, model, opts)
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

fn r4(x: Option<f64>) -> Value {
    match x {
        Some(v) if v.is_finite() => json!((v * 10_000.0).round() / 10_000.0),
        _ => Value::Null,
    }
}

fn est_json(e: &Estimate) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("se".into(), r4(e.se));
    m.insert("t".into(), r4(e.t));
    m.insert("p".into(), r4(e.p));
    m.insert("ci".into(), json!([r4(e.ci[0]), r4(e.ci[1])]));
    if let Some(b) = e.ci_bca {
        m.insert("ci_bca".into(), json!([r4(b[0]), r4(b[1])]));
    }
    m
}

/// What the AI needs to write the interpretation: rounded estimates,
/// bootstrap inference, and the usual rules of thumb (Hair et al.) already
/// checked, so it doesn't have to know them to flag problems.
pub fn summary(r: &Results) -> Value {
    let boot = r.bootstrap.as_ref();
    let find =
        |list: &[Estimate], f: &dyn Fn(&Estimate) -> bool| list.iter().find(|e| f(e)).cloned();
    let mut flags: Vec<String> = Vec::new();
    let constructs: Vec<Value> = r
        .constructs
        .iter()
        .map(|c| {
            if c.measurement == Measurement::Reflective && c.indicators.len() > 1 {
                if c.ave.is_some_and(|a| a < 0.5) {
                    flags.push(format!("AVE of {} is below 0.50 (convergent validity)", c.name));
                }
                if c.rho_c.is_some_and(|a| a < 0.7) {
                    flags.push(format!("rho_C of {} is below 0.70 (internal consistency)", c.name));
                }
                if c.rho_c.is_some_and(|a| a > 0.95) {
                    flags.push(format!("rho_C of {} is above 0.95 (redundant items)", c.name));
                }
            }
            let mut m = json!({
                "name": c.name,
                "type": if c.measurement == Measurement::Reflective { "reflective" } else { "formative" },
                "indicators": c.indicators.len(),
            });
            if c.alpha.is_some() {
                m["alpha"] = r4(c.alpha);
                m["rho_a"] = r4(c.rho_a);
                m["rho_c"] = r4(c.rho_c);
                m["ave"] = r4(c.ave);
            }
            if c.r2.is_some() {
                m["r2"] = r4(c.r2);
                m["r2_adj"] = r4(c.r2_adj);
                if let Some(e) = boot.and_then(|b| find(&b.r2, &|e| e.construct.as_deref() == Some(&c.name))) {
                    m["r2_p"] = r4(e.p);
                }
            }
            m
        })
        .collect();
    let outer: Vec<Value> = r
        .outer
        .iter()
        .map(|o| {
            let formative = r
                .construct(&o.construct)
                .is_some_and(|c| c.measurement == Measurement::Composite);
            let mut m = json!({"construct": o.construct, "indicator": o.indicator, "loading": r4(o.loading), "vif": r4(o.vif)});
            if formative {
                m["weight"] = r4(o.weight);
                if let Some(e) = boot.and_then(|b| find(&b.weights, &|e| e.indicator.as_deref() == Some(&o.indicator) && e.construct.as_deref() == Some(&o.construct))) {
                    m["weight_p"] = r4(e.p);
                }
                if o.vif.is_some_and(|v| v > 5.0) {
                    flags.push(format!("VIF of formative indicator {} is {:.2} (above 5)", o.indicator, o.vif.unwrap_or_default()));
                }
            } else {
                if let Some(e) = boot.and_then(|b| find(&b.loadings, &|e| e.indicator.as_deref() == Some(&o.indicator) && e.construct.as_deref() == Some(&o.construct))) {
                    m["loading_p"] = r4(e.p);
                }
                if o.loading.is_some_and(|l| l < 0.708)
                    && r.construct(&o.construct).is_some_and(|c| c.indicators.len() > 1)
                {
                    flags.push(format!("loading of {} is {:.3} (below 0.708)", o.indicator, o.loading.unwrap_or_default()));
                }
            }
            m
        })
        .collect();
    let paths: Vec<Value> = r
        .paths
        .iter()
        .map(|p| {
            let mut m = json!({"from": p.from, "to": p.to, "beta": r4(p.coefficient), "f2": r4(p.f2), "vif": r4(p.vif)});
            if p.vif.is_some_and(|v| v > 5.0) {
                flags.push(format!("inner VIF of {} -> {} is above 5 (collinearity)", p.from, p.to));
            }
            if let Some(e) = boot.and_then(|b| find(&b.paths, &|e| e.from.as_deref() == Some(&p.from) && e.to.as_deref() == Some(&p.to))) {
                m.as_object_mut().unwrap().extend(est_json(&e));
            }
            m
        })
        .collect();
    let mut htmt = Vec::new();
    for (i, row) in r.htmt.rows.iter().enumerate() {
        for (j, col) in r.htmt.cols.iter().enumerate() {
            if let Some(v) = r.htmt.values[i][j] {
                let mut m = json!({"a": col, "b": row, "htmt": r4(Some(v))});
                if v > 0.9 {
                    flags.push(format!(
                        "HTMT of {col} and {row} is {v:.3} (above 0.90: discriminant validity)"
                    ));
                }
                if let Some(e) = boot.and_then(|b| {
                    find(&b.htmt, &|e| {
                        (e.from.as_deref() == Some(col) && e.to.as_deref() == Some(row))
                            || (e.from.as_deref() == Some(row) && e.to.as_deref() == Some(col))
                    })
                }) {
                    m["ci"] = json!([r4(e.ci[0]), r4(e.ci[1])]);
                    m["upper_one_sided"] = r4(e.upper_one_sided);
                }
                htmt.push(m);
            }
        }
    }
    let indirect: Vec<Value> = r
        .effects
        .specific_indirect
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let mut m = json!({"path": e.path, "effect": r4(e.effect)});
            if let Some(b) = boot.and_then(|b| b.specific_indirect.get(i)) {
                m.as_object_mut().unwrap().extend(est_json(b));
            }
            m
        })
        .collect();
    let total: Vec<Value> = r
        .effects
        .total
        .iter()
        .map(|e| {
            let mut m = json!({"from": e.from, "to": e.to, "effect": r4(e.effect)});
            if let Some(b) = boot.and_then(|b| {
                find(&b.total, &|x| {
                    x.from.as_deref() == Some(&e.from) && x.to.as_deref() == Some(&e.to)
                })
            }) {
                m["p"] = r4(b.p);
            }
            m
        })
        .collect();
    // Fornell–Larcker: √AVE below a correlation with another construct.
    for (i, a) in r.fornell_larcker.rows.iter().enumerate() {
        for (j, b) in r.fornell_larcker.cols.iter().enumerate() {
            if i <= j {
                continue;
            }
            let cor = r.fornell_larcker.values[i][j].map(f64::abs);
            for (k, name) in [(i, a), (j, b)] {
                if let (Some(c), Some(d)) = (cor, r.fornell_larcker.values[k][k])
                    && c > d
                {
                    flags.push(format!("Fornell-Larcker: {name}'s √AVE ({d:.3}) is below its correlation with {} ({c:.3})", if name == a { b } else { a }));
                }
            }
        }
    }
    let more = round2_summary(r, &mut flags);
    let fit = &r.fit.saturated;
    if fit.srmr.is_some_and(|s| s > 0.08) {
        flags.push(format!(
            "SRMR is {:.3} (above 0.08)",
            fit.srmr.unwrap_or_default()
        ));
    }
    let mut out = json!({
        "n": r.n,
        "rows_in_data": r.rows,
        "dropped_for_missing": r.dropped,
        "replaced_missing": r.replaced,
        "algorithm": r.algorithm,
        "weighting": r.weighting,
        "converged": r.converged,
        "iterations": r.iterations,
        "constructs": constructs,
        "outer": outer,
        "paths": paths,
        "htmt": htmt,
        "specific_indirect": indirect,
        "total_effects": total,
        "fit": {"srmr": r4(fit.srmr), "d_uls": r4(fit.d_uls), "d_g": r4(fit.d_g), "nfi": r4(fit.nfi), "chi2": r4(fit.chi2),
                "srmr_estimated": r4(r.fit.estimated.srmr)},
        "rule_of_thumb_flags": flags,
        "warnings": r.warnings,
    });
    if let Some(o) = out.as_object_mut() {
        o.extend(more);
    }
    if let Some(b) = boot {
        out["bootstrap"] = json!({"samples": b.samples, "failed": b.failed, "seed": b.seed, "alpha": b.alpha,
            "note": "se, t, p (two-tailed) and percentile ci from the bootstrap; ci_bca bias-corrected and accelerated"});
    } else {
        out["bootstrap"] = json!(null);
        out["note"] = json!(
            "no bootstrap: run with bootstrap (e.g. 5000) for standard errors, t and p values"
        );
    }
    out
}

fn kind_name(k: MediationKind) -> &'static str {
    match k {
        MediationKind::Full => "full mediation (indirect only)",
        MediationKind::ComplementaryPartial => "partial mediation (complementary)",
        MediationKind::CompetitivePartial => "partial mediation (competitive)",
        MediationKind::DirectOnly => "no mediation (direct only)",
        MediationKind::NoEffect => "no effect",
    }
}

/// The round-2 parts of the summary: moderation, higher-order constructs,
/// mediation types, PLSpredict, IPMA, multigroup analysis.
fn round2_summary(r: &Results, flags: &mut Vec<String>) -> Map<String, Value> {
    let mut out = Map::new();
    let boot = r.bootstrap.as_ref();
    let path_est = |f: &str, t: &str| {
        boot.and_then(|b| {
            b.paths
                .iter()
                .find(|e| e.from.as_deref() == Some(f) && e.to.as_deref() == Some(t))
        })
    };
    if !r.interactions.is_empty() {
        let v: Vec<Value> = r
            .interactions
            .iter()
            .map(|it| {
                let mut m = json!({
                    "term": it.name, "predictor": it.predictor, "moderator": it.moderator, "to": it.to,
                    "method": it.method, "beta": r4(it.coefficient), "f2": r4(it.f2),
                    "simple_slopes": it.slopes.iter().map(|s| json!({"moderator_sd": s.moderator, "slope": r4(s.slope), "intercept": r4(s.intercept)})).collect::<Vec<_>>(),
                });
                if let Some(e) = path_est(&it.name, &it.to) {
                    m.as_object_mut().unwrap().extend(est_json(e));
                }
                if it.quadratic {
                    m["quadratic"] = json!(true);
                    m["note"] = json!("quadratic term: slopes are the predictor's effect at its own level (b_x + 2 b_xx x)");
                }
                m
            })
            .collect();
        out.insert("moderation".into(), json!(v));
    }
    if !r.higher_order.is_empty() {
        let v: Vec<Value> = r
            .higher_order
            .iter()
            .map(|h| {
                json!({
                    "name": h.name, "method": h.method, "type": h.measurement,
                    "dimensions": h.dimensions.iter().map(|d| {
                        let mut m = json!({"name": d.name, "loading": r4(d.loading), "weight": r4(d.weight), "vif": r4(d.vif)});
                        if let Some(e) = &d.estimate {
                            m["p"] = r4(e.p);
                        }
                        m
                    }).collect::<Vec<_>>(),
                })
            })
            .collect();
        out.insert("higher_order".into(), json!(v));
        if r.stage1.is_some() {
            out.insert("higher_order_note".into(), json!("two-stage: the dimensions' reliability and validity are in stage one (the .xlsx/.json results); the higher-order construct's are in this model"));
        }
    }
    if !r.mediation.is_empty() {
        let v: Vec<Value> = r
            .mediation
            .iter()
            .map(|m| {
                json!({
                    "path": m.path,
                    "indirect": r4(m.indirect.original), "indirect_p": r4(m.indirect.p),
                    "indirect_ci": [r4(m.indirect.ci[0]), r4(m.indirect.ci[1])],
                    "direct": r4(m.direct.as_ref().and_then(|d| d.original)),
                    "direct_p": r4(m.direct.as_ref().and_then(|d| d.p)),
                    "total": r4(m.total), "vaf": r4(m.vaf),
                    "type": kind_name(m.kind),
                })
            })
            .collect();
        out.insert("mediation".into(), json!(v));
    }
    if let Some(p) = &r.predict {
        for i in &p.indicators {
            if i.q2_predict.is_some_and(|q| q <= 0.0) {
                flags.push(format!(
                    "Q²predict of {} is not above 0 (no predictive relevance)",
                    i.indicator
                ));
            }
        }
        let better = p
            .indicators
            .iter()
            .filter(|i| matches!((i.pls_rmse, i.lm_rmse), (Some(a), Some(b)) if a < b))
            .count();
        out.insert(
            "plspredict".into(),
            json!({
                "folds": p.folds, "repetitions": p.repetitions, "approach": p.approach,
                "indicators": p.indicators.iter().map(|i| json!({
                    "indicator": i.indicator, "construct": i.construct, "q2_predict": r4(i.q2_predict),
                    "pls_rmse": r4(i.pls_rmse), "lm_rmse": r4(i.lm_rmse), "pls_mae": r4(i.pls_mae), "lm_mae": r4(i.lm_mae),
                })).collect::<Vec<_>>(),
                "constructs": p.constructs.iter().map(|c| json!({"name": c.name, "q2_predict": r4(c.q2_predict), "rmse": r4(c.rmse), "mae": r4(c.mae)})).collect::<Vec<_>>(),
                "pls_rmse_below_lm": format!("{better} of {}", p.indicators.len()),
                "note": "Shmueli et al. (2019): PLS below LM for all indicators = high, majority = medium, minority = low, none = no predictive power",
                "cvpat": p.cvpat.iter().map(|c| json!({
                    "construct": c.construct.as_deref().unwrap_or("overall"), "pls_loss": r4(c.pls_loss),
                    "vs_ia": {"diff": r4(c.ia.diff), "t": r4(c.ia.t), "p": r4(c.ia.p)},
                    "vs_lm": {"diff": r4(c.lm.diff), "t": r4(c.lm.t), "p": r4(c.lm.p)},
                })).collect::<Vec<_>>(),
                "cvpat_note": "Liengaard et al. (2021): diff = PLS loss − benchmark loss; negative and significant = PLS predicts better",
            }),
        );
        for c in &p.cvpat {
            if c.construct.is_none()
                && !(c.ia.diff.is_some_and(|d| d < 0.0) && c.ia.p.is_some_and(|q| q < 0.05))
            {
                flags.push("CVPAT: PLS does not predict significantly better than the indicator averages (overall)".into());
            }
        }
    }
    if let Some(ip) = &r.ipma {
        out.insert(
            "ipma".into(),
            json!({
                "target": ip.target, "target_performance": r4(ip.target_performance),
                "constructs": ip.constructs.iter().map(|c| json!({"name": c.name, "importance": r4(c.importance), "performance": r4(c.performance)})).collect::<Vec<_>>(),
                "indicators": ip.indicators.iter().map(|i| json!({"indicator": i.indicator, "construct": i.construct, "importance": r4(i.importance), "performance": r4(i.performance)})).collect::<Vec<_>>(),
            }),
        );
    }
    if let Some(m) = &r.mga {
        for c in &m.comparisons {
            if let Some(mi) = &c.micom {
                for k in &mi.constructs {
                    if !k.compositional {
                        flags.push(format!(
                            "MICOM step 2 fails for {} ({} vs {}): compare the groups' paths with care",
                            k.name, c.a, c.b
                        ));
                    }
                }
            }
        }
        out.insert(
            "mga".into(),
            json!({
                "group": m.group, "permutations": m.permutations, "bootstrap_per_group": m.bootstrap,
                "groups": m.groups.iter().map(|g| json!({"label": g.label, "n": g.n,
                    "paths": g.paths.iter().map(|p| json!({"from": p.from, "to": p.to, "beta": r4(p.coefficient)})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
                "comparisons": m.comparisons.iter().map(|c| json!({
                    "a": c.a, "b": c.b,
                    "paths": c.paths.iter().map(|p| json!({"from": p.from, "to": p.to, "a": r4(p.a), "b": r4(p.b), "diff": r4(p.diff),
                        "p_permutation": r4(p.p_permutation), "p_pls_mga": r4(p.p_henseler), "p_pls_mga_two_tailed": r4(p.p_henseler_two),
                        "p_parametric": r4(p.p_parametric), "p_welch": r4(p.p_welch)})).collect::<Vec<_>>(),
                    "micom": c.micom.as_ref().map(|mi| mi.constructs.iter().map(|k| json!({
                        "construct": k.name, "c": r4(k.c), "c_5pct": r4(k.c_quantile), "compositional_invariance": k.compositional,
                        "mean_diff": r4(k.mean_diff), "mean_ci": [r4(k.mean_ci[0]), r4(k.mean_ci[1])], "equal_means": k.equal_mean,
                        "log_var_diff": r4(k.var_diff), "var_ci": [r4(k.var_ci[0]), r4(k.var_ci[1])], "equal_variances": k.equal_var,
                    })).collect::<Vec<_>>()),
                })).collect::<Vec<_>>(),
            }),
        );
    }
    round3_summary(r, flags, &mut out);
    out
}

/// The round-3 parts: moderated mediation, MGA beyond paths, FIMIX-PLS
/// (docs/decisions/0019-pls-round-3.md).
fn round3_summary(r: &Results, flags: &mut Vec<String>, out: &mut Map<String, Value>) {
    if !r.moderated_mediation.is_empty() {
        let v: Vec<Value> = r
            .moderated_mediation
            .iter()
            .map(|m| {
                let mut o = json!({
                    "path": m.path, "moderator": m.moderator, "interactions": m.interactions,
                    "index": r4(m.index),
                    "conditional_indirect": m.conditional.iter().map(|c| {
                        let mut x = json!({"moderator_sd": c.level, "effect": r4(c.effect)});
                        if let Some(e) = &c.estimate {
                            x.as_object_mut().unwrap().extend(est_json(e));
                        }
                        x
                    }).collect::<Vec<_>>(),
                });
                if let Some(e) = &m.index_estimate {
                    o["index_p"] = r4(e.p);
                    o["index_ci"] = json!([r4(e.ci[0]), r4(e.ci[1])]);
                }
                o
            })
            .collect();
        out.insert("moderated_mediation".into(), json!(v));
        out.insert(
            "moderated_mediation_note".into(),
            json!("Hayes (2015): the index's interval excluding 0 = moderated mediation"),
        );
    }
    if let Some(m) = &r.mga {
        // Beyond paths: only the differences the permutation test finds.
        let mut diffs = Vec::new();
        for c in &m.comparisons {
            for (what, list) in [
                ("loading", &c.loadings),
                ("weight", &c.weights),
                ("r2", &c.r2),
                ("total_indirect", &c.total_indirect),
                ("specific_indirect", &c.specific_indirect),
                ("total", &c.total),
            ] {
                for x in list
                    .iter()
                    .filter(|x| x.p_permutation.is_some_and(|p| p < 0.05))
                {
                    diffs.push(json!({"a": c.a, "b": c.b, "what": what, "from": x.from, "to": x.to, "via": x.via,
                        "diff": r4(x.diff), "p_permutation": r4(x.p_permutation), "p_pls_mga_two_tailed": r4(x.p_henseler_two)}));
                }
            }
        }
        if let Some(o) = out.get_mut("mga").and_then(Value::as_object_mut) {
            o.insert("other_significant_differences".into(), json!(diffs));
            o.insert("other_note".into(), json!("loadings, weights, R², indirect and total effects compared too (all in the .xlsx/.json); listed: permutation p < .05"));
        }
    }
    if let Some(f) = &r.fimix {
        let v: Vec<Value> = f
            .solutions
            .iter()
            .map(|s| json!({
                "segments": s.segments, "ln_l": r4(s.ln_l), "aic": r4(s.aic), "aic3": r4(s.aic3), "aic4": r4(s.aic4),
                "bic": r4(s.bic), "caic": r4(s.caic), "hq": r4(s.hq), "mdl5": r4(s.mdl5), "en": r4(s.en),
                "sizes": s.detail.iter().map(|d| r4(Some(d.size))).collect::<Vec<_>>(),
                "segment_paths": s.detail.iter().map(|d| d.paths.iter().map(|p| json!({"from": p.from, "to": p.to, "beta": r4(p.coefficient)})).collect::<Vec<_>>()).collect::<Vec<_>>(),
            }))
            .collect();
        out.insert("fimix".into(), json!({"starts": f.starts, "solutions": v,
            "note": "Sarstedt et al. (2011): AIC3 and CAIC pointing to the same number of segments is a good sign; EN above 0.50 separates the segments well; then explain the segments with observed variables (e.g. MGA)"}));
        if f.solutions.len() > 1
            && f.solutions[1..]
                .iter()
                .all(|s| s.en.is_some_and(|e| e < 0.5))
        {
            flags.push(
                "FIMIX-PLS: EN is below 0.50 for every segmentation (segments poorly separated)"
                    .into(),
            );
        }
    }
}

/// Labels of the report and workbook in English or Indonesian.
pub struct Words {
    pub id: bool,
}

impl Words {
    pub(crate) fn pick<'a>(&self, en: &'a str, id: &'a str) -> &'a str {
        if self.id { id } else { en }
    }

    /// A number to three decimals ("0.812" or "0,812").
    pub(crate) fn num(&self, x: Option<f64>) -> String {
        match x {
            Some(v) if v.is_finite() => {
                let s = format!("{v:.3}");
                let s = if s == "-0.000" { "0.000".to_owned() } else { s };
                if self.id { s.replace('.', ",") } else { s }
            }
            _ => "–".to_owned(),
        }
    }

    /// A p value, APA style: ".012", "< .001" (Indonesian "0,012", "< 0,001").
    pub(crate) fn p(&self, x: Option<f64>) -> String {
        match x {
            Some(v) if v.is_finite() => {
                if v < 0.001 {
                    self.pick("< .001", "< 0,001").to_owned()
                } else {
                    let s = format!("{v:.3}");
                    if self.id {
                        s.replace('.', ",")
                    } else {
                        s.trim_start_matches('0').to_owned()
                    }
                }
            }
            _ => "–".to_owned(),
        }
    }

    pub(crate) fn ci(&self, ci: [Option<f64>; 2]) -> String {
        let sep = if self.id { "; " } else { ", " };
        format!("[{}{sep}{}]", self.num(ci[0]), self.num(ci[1]))
    }
}

fn paths_label(r: &Results, w: &Words) -> String {
    let algo = match r.algorithm {
        Algorithm::Pls => w.pick("PLS-SEM", "PLS-SEM"),
        Algorithm::Plsc => w.pick("consistent PLS (PLSc)", "PLS konsisten (PLSc)"),
    };
    let scheme = match r.weighting {
        Weighting::Path => w.pick("path weighting scheme", "skema pembobotan jalur (path)"),
        Weighting::Centroid => w.pick("centroid weighting scheme", "skema pembobotan sentroid"),
        Weighting::Factorial => w.pick("factorial weighting scheme", "skema pembobotan faktorial"),
    };
    format!("{algo}, {scheme}")
}

/// The report as docs JSON (docs/docs-json.md): APA-style tables.
pub fn report_doc(r: &Results, w: &Words, title: Option<&str>) -> Value {
    let mut blocks: Vec<Value> = Vec::new();
    let title = title.map(str::to_owned).unwrap_or_else(|| {
        w.pick("PLS-SEM results", "Hasil analisis PLS-SEM")
            .to_owned()
    });
    let boot = r.bootstrap.as_ref();
    let mut setup = if w.id {
        format!(
            "Model diestimasi dengan {} pada {} responden",
            paths_label(r, w),
            r.n
        )
    } else {
        format!(
            "The model was estimated with {} on {} cases",
            paths_label(r, w),
            r.n
        )
    };
    if r.dropped > 0 {
        setup += &if w.id {
            format!(" ({} baris dengan data hilang tidak diikutkan)", r.dropped)
        } else {
            format!(" ({} rows with missing values left out)", r.dropped)
        };
    }
    if r.replaced > 0 {
        setup += &if w.id {
            format!(" ({} nilai hilang diganti dengan rata-rata)", r.replaced)
        } else {
            format!(" ({} missing values replaced by the mean)", r.replaced)
        };
    }
    setup.push('.');
    if let Some(b) = boot {
        setup += &if w.id {
            format!(
                " Signifikansi diuji dengan bootstrapping {} subsampel (seed {}), interval kepercayaan persentil {}%.",
                thousands(b.samples, '.'),
                b.seed,
                ((1.0 - b.alpha) * 100.0).round()
            )
        } else {
            format!(
                " Significance was tested by bootstrapping with {} subsamples (seed {}), with {}% percentile confidence intervals.",
                thousands(b.samples, ','),
                b.seed,
                ((1.0 - b.alpha) * 100.0).round()
            )
        };
    }
    blocks.push(json!({"h1": w.pick("Estimation", "Estimasi")}));
    blocks.push(json!(setup));

    // Measurement model.
    blocks.push(json!({"h1": w.pick("Measurement model", "Model pengukuran (outer model)")}));
    let mut rows: Vec<Value> = Vec::new();
    for c in r
        .constructs
        .iter()
        .filter(|c| c.measurement == Measurement::Reflective)
    {
        for (i, ind) in c.indicators.iter().enumerate() {
            let o = outer_of(r, &c.name, ind);
            let first = i == 0;
            let cell = |x: Option<f64>| if first { json!(w.num(x)) } else { json!("") };
            rows.push(json!([
                if first { c.name.clone() } else { String::new() },
                ind,
                w.num(o.and_then(|o| o.loading)),
                cell(c.alpha),
                cell(c.rho_a),
                cell(c.rho_c),
                cell(c.ave),
            ]));
        }
    }
    if !rows.is_empty() {
        blocks.push(json!({
            "type": "table", "id": "reliability",
            "caption": w.pick("Indicator loadings, reliability and convergent validity", "Loading indikator, reliabilitas dan validitas konvergen"),
            "header": [w.pick("Construct", "Konstruk"), w.pick("Indicator", "Indikator"), "Loading", "α", "ρA", "ρC", "AVE"],
            "columns": [3, 2, 1, 1, 1, 1, 1],
            "rows": rows,
        }));
        blocks.push(json!(w.pick(
            "*Note.* α = Cronbach's alpha; ρA and ρC = composite reliability (Dijkstra–Henseler's rho_A, Jöreskog's rho_C); AVE = average variance extracted. Loadings of at least 0.708, reliability between 0.70 and 0.95 and AVE of at least 0.50 are commonly recommended (Hair et al., 2022).",
            "*Catatan.* α = Cronbach's alpha; ρA dan ρC = reliabilitas komposit (rho_A Dijkstra–Henseler, rho_C Jöreskog); AVE = average variance extracted. Umumnya dianjurkan loading minimal 0,708, reliabilitas antara 0,70 dan 0,95, serta AVE minimal 0,50 (Hair dkk., 2022)."
        )));
    }
    // Formative constructs.
    let formative: Vec<&kantor_pls::ConstructResult> = r
        .constructs
        .iter()
        .filter(|c| c.measurement == Measurement::Composite)
        .collect();
    if !formative.is_empty() {
        let mut rows = Vec::new();
        for c in formative {
            for (i, ind) in c.indicators.iter().enumerate() {
                let o = outer_of(r, &c.name, ind);
                let e = boot.and_then(|b| {
                    b.weights.iter().find(|e| {
                        e.indicator.as_deref() == Some(ind)
                            && e.construct.as_deref() == Some(c.name.as_str())
                    })
                });
                rows.push(json!([
                    if i == 0 {
                        c.name.clone()
                    } else {
                        String::new()
                    },
                    ind,
                    w.num(o.and_then(|o| o.weight)),
                    w.num(e.and_then(|e| e.t)),
                    w.p(e.and_then(|e| e.p)),
                    w.num(o.and_then(|o| o.loading)),
                    w.num(o.and_then(|o| o.vif)),
                ]));
            }
        }
        blocks.push(json!({
            "type": "table", "id": "formative",
            "caption": w.pick("Formative indicators", "Indikator formatif"),
            "header": [w.pick("Construct", "Konstruk"), w.pick("Indicator", "Indikator"), w.pick("Weight", "Bobot"), "t", "p", "Loading", "VIF"],
            "columns": [3, 2, 1, 1, 1, 1, 1],
            "rows": rows,
        }));
    }
    hoc_report(r, w, &mut blocks);
    // Discriminant validity.
    blocks.push(json!({"h1": w.pick("Discriminant validity", "Validitas diskriminan")}));
    let matrix = |t: &kantor_pls::Table| -> (Vec<String>, Vec<Value>) {
        let keep: Vec<usize> = (0..t.rows.len())
            .filter(|&i| {
                t.values
                    .iter()
                    .enumerate()
                    .any(|(k, row)| row[i].is_some() || t.values[i][k].is_some())
            })
            .collect();
        let header: Vec<String> = std::iter::once(String::new())
            .chain(keep.iter().map(|&i| t.cols[i].clone()))
            .collect();
        let rows = keep
            .iter()
            .map(|&i| {
                let mut row = vec![json!(t.rows[i])];
                row.extend(keep.iter().map(|&j| {
                    json!(if t.values[i][j].is_some() {
                        w.num(t.values[i][j])
                    } else {
                        String::new()
                    })
                }));
                Value::Array(row)
            })
            .collect();
        (header, rows)
    };
    let (h, rows) = matrix(&r.htmt);
    if !rows.is_empty() {
        blocks.push(json!({
            "type": "table", "id": "htmt",
            "caption": w.pick("Heterotrait–monotrait ratio (HTMT)", "Heterotrait–monotrait ratio (HTMT)"),
            "header": h, "rows": rows,
        }));
        let mut note = w
            .pick(
                "*Note.* HTMT values below 0.90 (0.85 for conceptually distinct constructs) indicate discriminant validity (Henseler et al., 2015).",
                "*Catatan.* Nilai HTMT di bawah 0,90 (0,85 untuk konstruk yang berbeda secara konseptual) menunjukkan validitas diskriminan (Henseler dkk., 2015).",
            )
            .to_owned();
        if let Some(b) = boot
            && !b.htmt.is_empty()
        {
            let worst = b
                .htmt
                .iter()
                .filter_map(|e| e.upper_one_sided.map(|u| (u, e)))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((u, e)) = worst {
                note += &if w.id {
                    format!(
                        " Batas atas interval kepercayaan bootstrap satu sisi tertinggi adalah {} ({} – {}).",
                        w.num(Some(u)),
                        e.from.as_deref().unwrap_or_default(),
                        e.to.as_deref().unwrap_or_default()
                    )
                } else {
                    format!(
                        " The highest one-sided bootstrap upper bound is {} ({} – {}).",
                        w.num(Some(u)),
                        e.from.as_deref().unwrap_or_default(),
                        e.to.as_deref().unwrap_or_default()
                    )
                };
            }
        }
        blocks.push(json!(note));
    }
    let (h, rows) = matrix(&r.fornell_larcker);
    if !rows.is_empty() {
        blocks.push(json!({
            "type": "table", "id": "fornell_larcker",
            "caption": w.pick("Fornell–Larcker criterion", "Kriteria Fornell–Larcker"),
            "header": h, "rows": rows,
        }));
        blocks.push(json!(w.pick(
            "*Note.* The diagonal shows the square root of the AVE; it should exceed the construct's correlations below it.",
            "*Catatan.* Diagonal berisi akar kuadrat AVE; nilainya sebaiknya lebih besar daripada korelasi konstruk di bawahnya."
        )));
    }

    // Structural model.
    blocks.push(json!({"h1": w.pick("Structural model", "Model struktural (inner model)")}));
    let mut rows = Vec::new();
    for p in &r.paths {
        let e = boot.and_then(|b| {
            b.paths
                .iter()
                .find(|e| e.from.as_deref() == Some(&p.from) && e.to.as_deref() == Some(&p.to))
        });
        let mut row = vec![
            json!(format!("{} → {}", p.from, p.to)),
            json!(w.num(p.coefficient)),
        ];
        if let Some(b) = boot {
            row.push(json!(w.num(e.and_then(|e| e.se))));
            row.push(json!(w.num(e.and_then(|e| e.t))));
            row.push(json!(w.p(e.and_then(|e| e.p))));
            row.push(json!(e.map_or_else(|| "–".to_owned(), |e| w.ci(e.ci))));
            let sig = e.and_then(|e| e.p).is_some_and(|p| p < b.alpha);
            row.push(json!(if sig {
                w.pick("Supported", "Diterima")
            } else {
                w.pick("Not supported", "Ditolak")
            }));
        }
        row.push(json!(w.num(p.f2)));
        row.push(json!(w.num(p.vif)));
        rows.push(Value::Array(row));
    }
    let mut header = vec![json!(w.pick("Path", "Jalur")), json!("β")];
    if boot.is_some() {
        header.extend([
            json!("SE"),
            json!("t"),
            json!("p"),
            json!(w.pick("95% CI", "IK 95%")),
            json!(w.pick("Decision", "Keputusan")),
        ]);
    }
    header.extend([json!("f²"), json!("VIF")]);
    blocks.push(json!({
        "type": "table", "id": "paths",
        "caption": w.pick("Path coefficients", "Koefisien jalur"),
        "header": header, "rows": rows,
    }));
    blocks.push(json!(w.pick(
        "*Note.* β = standardized path coefficient; f² of 0.02, 0.15 and 0.35 are small, medium and large effects (Cohen, 1988); inner VIF below 3 shows no collinearity problem.",
        "*Catatan.* β = koefisien jalur terstandar; f² sebesar 0,02, 0,15 dan 0,35 berarti efek kecil, sedang dan besar (Cohen, 1988); VIF inner di bawah 3 menunjukkan tidak ada masalah kolinearitas."
    )));
    let rows: Vec<Value> = r
        .constructs
        .iter()
        .filter(|c| c.r2.is_some())
        .map(|c| json!([c.name, w.num(c.r2), w.num(c.r2_adj)]))
        .collect();
    blocks.push(json!({
        "type": "table", "id": "r2",
        "caption": w.pick("Coefficient of determination", "Koefisien determinasi"),
        "header": [w.pick("Construct", "Konstruk"), "R²", w.pick("Adjusted R²", "R² disesuaikan")],
        "rows": rows,
    }));
    if !r.effects.specific_indirect.is_empty() {
        let mut rows = Vec::new();
        for (i, e) in r.effects.specific_indirect.iter().enumerate() {
            let b = boot.and_then(|b| b.specific_indirect.get(i));
            let mut row = vec![json!(e.path.join(" → ")), json!(w.num(e.effect))];
            if boot.is_some() {
                row.push(json!(w.num(b.and_then(|b| b.t))));
                row.push(json!(w.p(b.and_then(|b| b.p))));
                row.push(json!(b.map_or_else(|| "–".to_owned(), |b| w.ci(b.ci))));
            }
            rows.push(Value::Array(row));
        }
        let mut header = vec![
            json!(w.pick("Indirect path", "Jalur tidak langsung")),
            json!(w.pick("Effect", "Efek")),
        ];
        if boot.is_some() {
            header.extend([json!("t"), json!("p"), json!(w.pick("95% CI", "IK 95%"))]);
        }
        blocks.push(json!({
            "type": "table", "id": "indirect",
            "caption": w.pick("Specific indirect effects", "Efek tidak langsung spesifik"),
            "header": header, "rows": rows,
        }));
    }
    structural_report(r, w, &mut blocks);
    let f = &r.fit;
    blocks.push(json!({
        "type": "table", "id": "fit",
        "caption": w.pick("Model fit", "Kecocokan model (model fit)"),
        "header": ["", w.pick("Saturated model", "Model jenuh"), w.pick("Estimated model", "Model estimasi")],
        "rows": [
            ["SRMR", w.num(f.saturated.srmr), w.num(f.estimated.srmr)],
            ["d_ULS", w.num(f.saturated.d_uls), w.num(f.estimated.d_uls)],
            ["d_G", w.num(f.saturated.d_g), w.num(f.estimated.d_g)],
            ["χ²", w.num(f.saturated.chi2), w.num(f.estimated.chi2)],
            ["NFI", w.num(f.saturated.nfi), w.num(f.estimated.nfi)],
        ],
    }));
    blocks.push(json!(w.pick(
        "*Note.* SRMR below 0.08 indicates good fit (Hu & Bentler, 1999).",
        "*Catatan.* SRMR di bawah 0,08 menunjukkan kecocokan yang baik (Hu & Bentler, 1999)."
    )));
    analyses_report(r, w, &mut blocks);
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

fn outer_of<'a>(r: &'a Results, construct: &str, ind: &str) -> Option<&'a kantor_pls::OuterResult> {
    r.outer
        .iter()
        .find(|o| o.construct == construct && o.indicator == ind)
}

fn est_pair<'a>(list: &'a [Estimate], from: &str, to: &str) -> Option<&'a Estimate> {
    list.iter()
        .find(|e| e.from.as_deref() == Some(from) && e.to.as_deref() == Some(to))
}

/// Whether an estimate is significant at the bootstrap's level.
fn sig(e: Option<&Estimate>, alpha: f64) -> bool {
    e.and_then(|e| e.p).is_some_and(|p| p < alpha)
}

fn mediation_words(k: MediationKind, w: &Words) -> &'static str {
    match k {
        MediationKind::Full => w.pick("Full mediation", "Mediasi penuh"),
        MediationKind::ComplementaryPartial => w.pick(
            "Partial mediation (complementary)",
            "Mediasi parsial (komplementer)",
        ),
        MediationKind::CompetitivePartial => w.pick(
            "Partial mediation (competitive)",
            "Mediasi parsial (kompetitif)",
        ),
        MediationKind::DirectOnly => w.pick(
            "No mediation (direct effect only)",
            "Tidak ada mediasi (hanya efek langsung)",
        ),
        MediationKind::NoEffect => w.pick("No effect", "Tidak ada efek"),
    }
}

/// Higher-order constructs: their dimensions, and stage one's measurement
/// of the dimensions in two-stage models.
fn hoc_report(r: &Results, w: &Words, blocks: &mut Vec<Value>) {
    if r.higher_order.is_empty() {
        return;
    }
    let alpha = r.bootstrap.as_ref().map(|b| b.alpha);
    blocks.push(json!({"h2": w.pick("Higher-order constructs", "Konstruk orde tinggi")}));
    let mut rows = Vec::new();
    for h in &r.higher_order {
        let formative = h.measurement == Measurement::Composite;
        for (i, d) in h.dimensions.iter().enumerate() {
            let e = d.estimate.as_ref();
            let mut row = vec![
                json!(if i == 0 {
                    h.name.clone()
                } else {
                    String::new()
                }),
                json!(d.name),
                json!(w.num(if formative { d.weight } else { d.loading })),
            ];
            if let Some(a) = alpha {
                row.push(json!(w.num(e.and_then(|e| e.t))));
                row.push(json!(w.p(e.and_then(|e| e.p))));
                row.push(json!(if sig(e, a) {
                    w.pick("Significant", "Signifikan")
                } else {
                    w.pick("Not significant", "Tidak signifikan")
                }));
            }
            row.push(json!(w.num(d.vif)));
            rows.push(Value::Array(row));
        }
    }
    let mut header = vec![
        json!(w.pick("Higher-order construct", "Konstruk orde tinggi")),
        json!(w.pick("Dimension", "Dimensi")),
        json!(w.pick("Loading / weight", "Loading / bobot")),
    ];
    if alpha.is_some() {
        header.extend([json!("t"), json!("p"), json!(w.pick("Result", "Hasil"))]);
    }
    header.push(json!("VIF"));
    blocks.push(json!({
        "type": "table", "id": "higher_order",
        "caption": w.pick("Dimensions of the higher-order constructs", "Dimensi konstruk orde tinggi"),
        "header": header, "rows": rows,
    }));
    let methods: Vec<&str> = r
        .higher_order
        .iter()
        .map(|h| match h.method {
            kantor_pls::HigherOrder::RepeatedIndicators => w.pick(
                "the repeated indicators approach",
                "pendekatan indikator berulang",
            ),
            kantor_pls::HigherOrder::TwoStage => w.pick(
                "the embedded two-stage approach",
                "pendekatan dua tahap (embedded)",
            ),
            kantor_pls::HigherOrder::DisjointTwoStage => w.pick(
                "the disjoint two-stage approach",
                "pendekatan dua tahap (disjoint)",
            ),
        })
        .collect();
    blocks.push(json!(if w.id {
        format!(
            "*Catatan.* Konstruk orde tinggi diestimasi dengan {} (Sarstedt dkk., 2019). Dimensi reflektif dinilai dari loading-nya (minimal 0,708), dimensi formatif dari bobot, signifikansi dan VIF-nya.",
            methods.join(", ")
        )
    } else {
        format!(
            "*Note.* The higher-order constructs were estimated with {} (Sarstedt et al., 2019). Reflective dimensions are judged by their loadings (at least 0.708), formative ones by their weights, significance and VIF.",
            methods.join(", ")
        )
    }));
    if let Some(s1) = &r.stage1 {
        let dims: Vec<&str> = r
            .higher_order
            .iter()
            .flat_map(|h| h.dimensions.iter().map(|d| d.name.as_str()))
            .collect();
        let mut rows = Vec::new();
        for c in s1
            .constructs
            .iter()
            .filter(|c| dims.contains(&c.name.as_str()))
        {
            for (i, ind) in c.indicators.iter().enumerate() {
                let o = outer_of(s1, &c.name, ind);
                let first = i == 0;
                let cell = |x: Option<f64>| if first { json!(w.num(x)) } else { json!("") };
                rows.push(json!([
                    if first { c.name.clone() } else { String::new() },
                    ind,
                    w.num(o.and_then(|o| o.loading)),
                    cell(c.alpha),
                    cell(c.rho_a),
                    cell(c.rho_c),
                    cell(c.ave),
                ]));
            }
        }
        if !rows.is_empty() {
            blocks.push(json!({
                "type": "table", "id": "stage1",
                "caption": w.pick("Stage one: measurement of the dimensions", "Tahap pertama: pengukuran dimensi"),
                "header": [w.pick("Dimension", "Dimensi"), w.pick("Indicator", "Indikator"), "Loading", "α", "ρA", "ρC", "AVE"],
                "columns": [3, 2, 1, 1, 1, 1, 1],
                "rows": rows,
            }));
            blocks.push(json!(w.pick(
                "*Note.* In the two-stage approach the dimensions' reliability and convergent validity come from stage one (the repeated indicators model); their scores then measure the higher-order construct.",
                "*Catatan.* Pada pendekatan dua tahap, reliabilitas dan validitas konvergen dimensi diambil dari tahap pertama (model indikator berulang); skornya lalu menjadi indikator konstruk orde tinggi."
            )));
        }
    }
}

/// Mediation types and moderation (with the simple slope chart).
fn structural_report(r: &Results, w: &Words, blocks: &mut Vec<Value>) {
    let alpha = r.bootstrap.as_ref().map_or(0.05, |b| b.alpha);
    if !r.mediation.is_empty() {
        blocks.push(json!({"h2": w.pick("Mediation analysis", "Analisis mediasi")}));
        let rows: Vec<Value> = r
            .mediation
            .iter()
            .map(|m| {
                json!([
                    m.path.join(" → "),
                    w.num(m.indirect.original),
                    w.p(m.indirect.p),
                    w.ci(m.indirect.ci),
                    w.num(m.direct.as_ref().and_then(|d| d.original)),
                    w.p(m.direct.as_ref().and_then(|d| d.p)),
                    w.num(m.vaf),
                    mediation_words(m.kind, w),
                ])
            })
            .collect();
        blocks.push(json!({
            "type": "table", "id": "mediation",
            "caption": w.pick("Mediation analysis", "Analisis mediasi"),
            "header": [w.pick("Indirect path", "Jalur tidak langsung"), w.pick("Indirect", "Tidak langsung"), "p",
                       w.pick("95% CI", "IK 95%"), w.pick("Direct", "Langsung"), "p", "VAF", w.pick("Type", "Jenis")],
            "columns": [4, 1, 1, 2, 1, 1, 1, 3],
            "rows": rows,
        }));
        blocks.push(json!(w.pick(
            "*Note.* An effect is significant when its bootstrap percentile confidence interval excludes zero. Types follow Zhao et al. (2010) as in Hair et al. (2022): indirect only = full mediation; indirect and direct with the same sign = complementary partial mediation, opposite signs = competitive partial mediation; direct only = no mediation. VAF = indirect / total effect (above 0.80 full, 0.20–0.80 partial; Hair et al., 2014).",
            "*Catatan.* Efek signifikan bila interval kepercayaan persentil bootstrap-nya tidak memuat nol. Jenis mediasi mengikuti Zhao dkk. (2010) seperti pada Hair dkk. (2022): hanya efek tidak langsung = mediasi penuh; efek tidak langsung dan langsung bertanda sama = mediasi parsial komplementer, bertanda berlawanan = mediasi parsial kompetitif; hanya efek langsung = tidak ada mediasi. VAF = efek tidak langsung / efek total (di atas 0,80 penuh, 0,20–0,80 parsial; Hair dkk., 2014)."
        )));
    }
    if r.interactions.is_empty() {
        return;
    }
    blocks.push(json!({"h2": w.pick("Moderation analysis", "Analisis moderasi")}));
    let boot = r.bootstrap.as_ref();
    let rows: Vec<Value> = r
        .interactions
        .iter()
        .map(|it| {
            let e = boot.and_then(|b| est_pair(&b.paths, &it.name, &it.to));
            let term = if it.quadratic {
                format!("{}² → {}", it.predictor, it.to)
            } else {
                format!("{} × {} → {}", it.predictor, it.moderator, it.to)
            };
            let mut row = vec![json!(term), json!(w.num(it.coefficient))];
            if boot.is_some() {
                row.push(json!(w.num(e.and_then(|e| e.t))));
                row.push(json!(w.p(e.and_then(|e| e.p))));
                row.push(json!(e.map_or_else(|| "–".to_owned(), |e| w.ci(e.ci))));
            }
            row.push(json!(w.num(it.f2)));
            if boot.is_some() {
                row.push(json!(match (sig(e, alpha), it.quadratic) {
                    (true, false) => w.pick("Moderates", "Memoderasi"),
                    (false, false) => w.pick("Does not moderate", "Tidak memoderasi"),
                    (true, true) => w.pick("Significant", "Signifikan"),
                    (false, true) => w.pick("Not significant", "Tidak signifikan"),
                }));
            }
            Value::Array(row)
        })
        .collect();
    let mut header = vec![json!(w.pick("Interaction", "Interaksi")), json!("β")];
    if boot.is_some() {
        header.extend([json!("t"), json!("p"), json!(w.pick("95% CI", "IK 95%"))]);
    }
    header.push(json!("f²"));
    if boot.is_some() {
        header.push(json!(w.pick("Decision", "Keputusan")));
    }
    blocks.push(json!({
        "type": "table", "id": "moderation",
        "caption": w.pick("Moderating effects", "Efek moderasi"),
        "header": header, "rows": rows,
    }));
    for (k, it) in r.interactions.iter().enumerate() {
        if it.quadratic {
            // The curve y = b_x x + b_xx x² from −2 to +2 SD.
            let (bx, bxx) = (
                it.predictor_effect.unwrap_or(0.0),
                it.coefficient.unwrap_or(0.0),
            );
            let xs = [-2.0, -1.0, 0.0, 1.0, 2.0];
            let values: Vec<Value> = xs
                .iter()
                .map(|x| json!(((bx * x + bxx * x * x) * 1000.0).round() / 1000.0))
                .collect();
            blocks.push(json!({
                "type": "chart", "chart": "line", "id": format!("slopes_{}", k + 1),
                "categories": xs.iter().map(|x: &f64| if *x == 0.0 { w.pick("mean", "rata-rata").to_owned() } else { format!("{}{} SD", if *x < 0.0 { "−" } else { "+" }, x.abs()) }).collect::<Vec<_>>(),
                "series": [{"name": it.to.clone(), "values": values}],
                "legend": "bottom",
                "axis": {"title": it.to.clone()},
                "caption": if w.id {
                    format!("Efek kuadratik {} terhadap {}", it.predictor, it.to)
                } else {
                    format!("Quadratic effect of {} on {}", it.predictor, it.to)
                },
                "alt": if w.id {
                    format!("Kurva {} terhadap {} dari −2 sampai +2 simpangan baku", it.to, it.predictor)
                } else {
                    format!("The curve of {} against {} from −2 to +2 standard deviations", it.to, it.predictor)
                },
            }));
            continue;
        }
        let level = |m: f64| -> String {
            if m == 0.0 {
                w.pick("mean", "rata-rata").to_owned()
            } else if m < 0.0 {
                "−1 SD".to_owned()
            } else {
                "+1 SD".to_owned()
            }
        };
        let series: Vec<Value> = it
            .slopes
            .iter()
            .map(|s| {
                let y = |x: f64| {
                    let v = s.intercept.unwrap_or(0.0) + s.slope.unwrap_or(0.0) * x;
                    (v * 1000.0).round() / 1000.0
                };
                json!({"name": format!("{} {}", it.moderator, level(s.moderator)), "values": [y(-1.0), y(1.0)]})
            })
            .collect();
        blocks.push(json!({
            "type": "chart", "chart": "line", "id": format!("slopes_{}", k + 1),
            "categories": [format!("{} −1 SD", it.predictor), format!("{} +1 SD", it.predictor)],
            "series": series,
            "legend": "bottom",
            "axis": {"title": it.to.clone()},
            "caption": if w.id {
                format!("Simple slope: {} → {} pada tingkat {}", it.predictor, it.to, it.moderator)
            } else {
                format!("Simple slopes of {} → {} at levels of {}", it.predictor, it.to, it.moderator)
            },
            "alt": if w.id {
                format!("Tiga garis {} terhadap {} untuk {} rendah, rata-rata dan tinggi", it.to, it.predictor, it.moderator)
            } else {
                format!("Three lines of {} against {} for low, average and high {}", it.to, it.predictor, it.moderator)
            },
        }));
    }
    blocks.push(json!(w.pick(
        "*Note.* Interaction terms were formed with the two-stage approach (product of the construct scores) unless stated otherwise; the simple slopes show the predictor's effect at the moderator's mean and one standard deviation above and below (standardized scores). A quadratic term is the predictor's score squared; its curve shows the effect's change along the predictor. f² of 0.005, 0.01 and 0.025 are small, medium and large interaction effects (Kenny, 2018).",
        "*Catatan.* Term interaksi dibentuk dengan pendekatan dua tahap (hasil kali skor konstruk) kecuali disebutkan lain; simple slope menunjukkan efek prediktor pada rata-rata moderator dan satu simpangan baku di atas dan di bawahnya (skor terstandar). Term kuadratik adalah kuadrat skor prediktor; kurvanya menunjukkan perubahan efek sepanjang prediktor. f² sebesar 0,005, 0,01 dan 0,025 berarti efek interaksi kecil, sedang dan besar (Kenny, 2018)."
    )));
    moderated_mediation_report(r, w, blocks);
}

/// The index of moderated mediation and the conditional indirect effects.
fn moderated_mediation_report(r: &Results, w: &Words, blocks: &mut Vec<Value>) {
    if r.moderated_mediation.is_empty() {
        return;
    }
    blocks.push(json!({"h2": w.pick("Moderated mediation", "Mediasi termoderasi")}));
    let boot = r.bootstrap.is_some();
    let level = |m: f64| -> String {
        if m == 0.0 {
            w.pick("mean", "rata-rata").to_owned()
        } else if m < 0.0 {
            "−1 SD".to_owned()
        } else {
            "+1 SD".to_owned()
        }
    };
    let mut rows = Vec::new();
    for m in &r.moderated_mediation {
        let chain = m.path.join(" → ");
        let mut row = vec![
            json!(chain),
            json!(m.moderator),
            json!(w.pick("Index", "Indeks")),
            json!(w.num(m.index)),
        ];
        if boot {
            let e = m.index_estimate.as_ref();
            row.push(json!(w.p(e.and_then(|e| e.p))));
            row.push(json!(e.map_or_else(|| "–".to_owned(), |e| w.ci(e.ci))));
        }
        rows.push(Value::Array(row));
        for c in &m.conditional {
            let mut row = vec![
                json!(""),
                json!(""),
                json!(format!("{} {}", m.moderator, level(c.level))),
                json!(w.num(c.effect)),
            ];
            if boot {
                let e = c.estimate.as_ref();
                row.push(json!(w.p(e.and_then(|e| e.p))));
                row.push(json!(e.map_or_else(|| "–".to_owned(), |e| w.ci(e.ci))));
            }
            rows.push(Value::Array(row));
        }
    }
    let mut header = vec![
        json!(w.pick("Indirect path", "Jalur tidak langsung")),
        json!(w.pick("Moderator", "Moderator")),
        json!(w.pick("Statistic", "Statistik")),
        json!(w.pick("Effect", "Efek")),
    ];
    if boot {
        header.extend([json!("p"), json!(w.pick("95% CI", "IK 95%"))]);
    }
    blocks.push(json!({
        "type": "table", "id": "moderated_mediation",
        "caption": w.pick("Index of moderated mediation and conditional indirect effects", "Indeks mediasi termoderasi dan efek tidak langsung bersyarat"),
        "header": header, "rows": rows,
    }));
    blocks.push(json!(w.pick(
        "*Note.* The index of moderated mediation is the interaction term's path times the other paths of the indirect effect (Hayes, 2015); when its bootstrap confidence interval excludes zero, the indirect effect depends on the moderator. Conditional indirect effects are the indirect effect at the moderator's mean and one standard deviation above and below.",
        "*Catatan.* Indeks mediasi termoderasi adalah koefisien jalur term interaksi dikalikan jalur lain pada efek tidak langsung tersebut (Hayes, 2015); bila interval kepercayaan bootstrap-nya tidak memuat nol, efek tidak langsung bergantung pada moderator. Efek tidak langsung bersyarat adalah efek tidak langsung pada rata-rata moderator dan satu simpangan baku di atas dan di bawahnya."
    )));
}

/// PLSpredict, IPMA and multigroup analysis.
fn analyses_report(r: &Results, w: &Words, blocks: &mut Vec<Value>) {
    if let Some(p) = &r.predict {
        blocks.push(json!({"h1": "PLSpredict"}));
        let rows: Vec<Value> = p
            .indicators
            .iter()
            .map(|i| {
                json!([
                    i.indicator,
                    w.num(i.q2_predict),
                    w.num(i.pls_rmse),
                    w.num(i.lm_rmse),
                    w.num(i.pls_mae),
                    w.num(i.lm_mae),
                ])
            })
            .collect();
        blocks.push(json!({
            "type": "table", "id": "plspredict",
            "caption": w.pick("Out-of-sample predictive power (PLSpredict)", "Daya prediksi di luar sampel (PLSpredict)"),
            "header": [w.pick("Indicator", "Indikator"), "Q²predict", "RMSE (PLS)", "RMSE (LM)", "MAE (PLS)", "MAE (LM)"],
            "rows": rows,
        }));
        let better = p
            .indicators
            .iter()
            .filter(|i| matches!((i.pls_rmse, i.lm_rmse), (Some(a), Some(b)) if a < b))
            .count();
        let total = p.indicators.len();
        blocks.push(json!(if w.id {
            format!(
                "*Catatan.* Validasi silang {}-fold, {} kali pengulangan. Q²predict di atas 0 menunjukkan relevansi prediktif. RMSE PLS lebih kecil daripada benchmark LM pada {} dari {} indikator; semua = daya prediksi tinggi, sebagian besar = sedang, sebagian kecil = rendah, tidak ada = tidak ada daya prediksi (Shmueli dkk., 2019).",
                p.folds, p.repetitions, better, total
            )
        } else {
            format!(
                "*Note.* {}-fold cross-validation, {} repetitions. Q²predict above 0 shows predictive relevance. PLS has a lower RMSE than the LM benchmark for {} of {} indicators: all = high, the majority = medium, a minority = low, none = no predictive power (Shmueli et al., 2019).",
                p.folds, p.repetitions, better, total
            )
        }));
        if !p.cvpat.is_empty() {
            let rows: Vec<Value> = p
                .cvpat
                .iter()
                .map(|c| {
                    json!([
                        c.construct
                            .clone()
                            .unwrap_or_else(|| w.pick("Overall", "Keseluruhan").to_owned()),
                        w.num(c.pls_loss),
                        w.num(c.ia.diff),
                        w.num(c.ia.t),
                        w.p(c.ia.p),
                        w.num(c.lm.diff),
                        w.num(c.lm.t),
                        w.p(c.lm.p),
                    ])
                })
                .collect();
            blocks.push(json!({
                "type": "table", "id": "cvpat",
                "caption": w.pick("Cross-validated predictive ability test (CVPAT)", "Uji kemampuan prediktif tervalidasi silang (CVPAT)"),
                "header": [w.pick("Construct", "Konstruk"), w.pick("PLS loss", "Loss PLS"),
                           w.pick("Diff. vs IA", "Selisih vs IA"), "t", "p",
                           w.pick("Diff. vs LM", "Selisih vs LM"), "t", "p"],
                "rows": rows,
            }));
            blocks.push(json!(w.pick(
                "*Note.* CVPAT (Liengaard et al., 2021) compares the average squared prediction error (loss) of PLS-SEM with that of the indicator averages (IA) and a linear model (LM); difference = PLS loss − benchmark loss, tested with a paired t test (two-tailed). A negative, significant difference means PLS-SEM predicts better than the benchmark.",
                "*Catatan.* CVPAT (Liengaard dkk., 2021) membandingkan rata-rata kuadrat galat prediksi (loss) PLS-SEM dengan rata-rata indikator (IA) dan model linear (LM); selisih = loss PLS − loss benchmark, diuji dengan uji t berpasangan (dua sisi). Selisih negatif yang signifikan berarti PLS-SEM memprediksi lebih baik daripada benchmark."
            )));
        }
    }
    if let Some(ip) = &r.ipma {
        blocks.push(json!({"h1": w.pick("Importance-performance map analysis (IPMA)", "Analisis peta kepentingan-kinerja (IPMA)")}));
        let rows: Vec<Value> = ip
            .constructs
            .iter()
            .map(|c| json!([c.name, w.num(c.importance), w.num(c.performance)]))
            .collect();
        blocks.push(json!({
            "type": "table", "id": "ipma",
            "caption": if w.id { format!("Kepentingan dan kinerja terhadap {}", ip.target) } else { format!("Importance and performance for {}", ip.target) },
            "header": [w.pick("Construct", "Konstruk"), w.pick("Importance", "Kepentingan"), w.pick("Performance", "Kinerja")],
            "rows": rows,
        }));
        let xs: Vec<Value> = ip
            .constructs
            .iter()
            .map(|c| json!(c.importance.map(|v| (v * 1000.0).round() / 1000.0)))
            .collect();
        let series: Vec<Value> = ip
            .constructs
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let values: Vec<Value> = (0..ip.constructs.len())
                    .map(|j| {
                        if j == k {
                            json!(c.performance.map(|v| (v * 10.0).round() / 10.0))
                        } else {
                            Value::Null
                        }
                    })
                    .collect();
                json!({"name": c.name, "values": values})
            })
            .collect();
        blocks.push(json!({
            "type": "chart", "chart": "scatter", "id": "ipma_map",
            "categories": xs, "series": series, "legend": "right",
            "axis": {"title": w.pick("Performance", "Kinerja"), "min": 0, "max": 100},
            "category_axis": {"title": w.pick("Importance", "Kepentingan")},
            "caption": if w.id { format!("Peta kepentingan-kinerja untuk {}", ip.target) } else { format!("Importance-performance map for {}", ip.target) },
            "alt": w.pick("Each construct placed by its importance (across) and performance (up)", "Setiap konstruk diletakkan menurut kepentingan (mendatar) dan kinerjanya (ke atas)"),
        }));
        blocks.push(json!(if w.id {
            format!(
                "*Catatan.* Kepentingan = efek total tak terstandar terhadap {}; kinerja = skor konstruk berskala 0–100 (Ringle & Sarstedt, 2016). Kinerja {}: {}. Prioritas perbaikan: konstruk dengan kepentingan tinggi dan kinerja rendah.",
                ip.target, ip.target, w.num(ip.target_performance)
            )
        } else {
            format!(
                "*Note.* Importance = unstandardized total effect on {}; performance = construct score rescaled to 0–100 (Ringle & Sarstedt, 2016). Performance of {}: {}. Constructs high in importance and low in performance are the first to improve.",
                ip.target, ip.target, w.num(ip.target_performance)
            )
        }));
    }
    if let Some(m) = &r.mga {
        blocks.push(json!({"h1": w.pick("Multigroup analysis", "Analisis multigrup (MGA)")}));
        for (ci, c) in m.comparisons.iter().enumerate() {
            let na = m.groups.iter().find(|g| g.label == c.a).map_or(0, |g| g.n);
            let nb = m.groups.iter().find(|g| g.label == c.b).map_or(0, |g| g.n);
            if let Some(mi) = &c.micom {
                let rows: Vec<Value> = mi
                    .constructs
                    .iter()
                    .map(|k| {
                        let yes = |b: bool| {
                            if b {
                                w.pick("Yes", "Ya")
                            } else {
                                w.pick("No", "Tidak")
                            }
                        };
                        json!([
                            k.name,
                            w.num(k.c),
                            w.num(k.c_quantile),
                            yes(k.compositional),
                            w.num(k.mean_diff),
                            w.ci(k.mean_ci),
                            yes(k.equal_mean),
                            w.num(k.var_diff),
                            w.ci(k.var_ci),
                            yes(k.equal_var),
                        ])
                    })
                    .collect();
                blocks.push(json!({
                    "type": "table", "id": format!("micom_{}", ci + 1),
                    "caption": if w.id { format!("MICOM: {} (n = {}) dan {} (n = {})", c.a, na, c.b, nb) } else { format!("MICOM: {} (n = {}) and {} (n = {})", c.a, na, c.b, nb) },
                    "header": [w.pick("Construct", "Konstruk"), "c", w.pick("5% quantile", "Kuantil 5%"), w.pick("Compositional invariance", "Invariansi komposisi"),
                               w.pick("Mean diff.", "Selisih rata-rata"), w.pick("95% CI", "IK 95%"), w.pick("Equal", "Sama"),
                               w.pick("Variance diff. (log)", "Selisih varians (log)"), w.pick("95% CI", "IK 95%"), w.pick("Equal", "Sama")],
                    "rows": rows,
                }));
            }
            let rows: Vec<Value> = c
                .paths
                .iter()
                .map(|p| {
                    json!([
                        format!("{} → {}", p.from, p.to),
                        w.num(p.a),
                        w.num(p.b),
                        w.num(p.diff),
                        w.p(p.p_permutation),
                        w.p(p.p_henseler_two),
                        w.p(p.p_welch),
                    ])
                })
                .collect();
            mga_more(c, w, ci, blocks);
            blocks.push(json!({
                "type": "table", "id": format!("mga_{}", ci + 1),
                "caption": if w.id { format!("Perbandingan koefisien jalur: {} dan {}", c.a, c.b) } else { format!("Path coefficients compared: {} and {}", c.a, c.b) },
                "header": [w.pick("Path", "Jalur"), format!("β ({})", c.a), format!("β ({})", c.b), w.pick("Difference", "Selisih"),
                           w.pick("p (permutation)", "p (permutasi)"), "p (PLS-MGA)", "p (Welch)"],
                "rows": rows,
            }));
        }
        blocks.push(json!(if w.id {
            format!(
                "*Catatan.* Selisih = β kelompok pertama − β kelompok kedua; p dua sisi dari uji permutasi ({} permutasi), PLS-MGA Henseler dan uji Welch–Satterthwaite ({} subsampel bootstrap per kelompok). MICOM (Henseler dkk., 2016): langkah 1 (invariansi konfigural) terpenuhi karena model, indikator dan perlakuan data sama; langkah 2 terpenuhi bila c tidak di bawah kuantil 5%; langkah 3 bila selisih rata-rata dan varians berada di dalam interval permutasinya. Invariansi parsial (langkah 1 dan 2) cukup untuk membandingkan koefisien jalur antarkelompok.",
                m.permutations, m.bootstrap
            )
        } else {
            format!(
                "*Note.* Difference = β of the first group − β of the second; two-tailed p values from the permutation test ({} permutations), Henseler's PLS-MGA and the Welch–Satterthwaite test ({} bootstrap subsamples per group). MICOM (Henseler et al., 2016): step 1 (configural invariance) holds as the model, indicators and data treatment are the same; step 2 holds when c is not below its 5% quantile; step 3 when the mean and variance differences lie within their permutation intervals. Partial invariance (steps 1 and 2) is enough to compare path coefficients across groups.",
                m.permutations, m.bootstrap
            )
        }));
    }
    fimix_report(r, w, blocks);
}

/// Group comparisons beyond paths: R², indirect and total effects, then
/// outer loadings and weights.
fn mga_more(c: &kantor_pls::MgaComparison, w: &Words, ci: usize, blocks: &mut Vec<Value>) {
    let row = |label: String, p: &kantor_pls::MgaPath| {
        json!([
            label,
            w.num(p.a),
            w.num(p.b),
            w.num(p.diff),
            w.p(p.p_permutation),
            w.p(p.p_henseler_two),
            w.p(p.p_welch),
        ])
    };
    let arrow = |p: &kantor_pls::MgaPath| {
        let mut v = vec![p.from.clone()];
        v.extend(p.via.iter().cloned());
        v.push(p.to.clone());
        v.join(" → ")
    };
    let mut rows = Vec::new();
    for p in &c.r2 {
        rows.push(row(format!("R² {}", p.to), p));
    }
    for p in &c.total_indirect {
        rows.push(row(
            format!(
                "{} ({})",
                arrow(p),
                w.pick("total indirect", "total tidak langsung")
            ),
            p,
        ));
    }
    for p in &c.specific_indirect {
        rows.push(row(
            format!("{} ({})", arrow(p), w.pick("indirect", "tidak langsung")),
            p,
        ));
    }
    for p in &c.total {
        rows.push(row(
            format!("{} ({})", arrow(p), w.pick("total", "total")),
            p,
        ));
    }
    let header = |first: &str| {
        json!([
            first,
            c.a,
            c.b,
            w.pick("Difference", "Selisih"),
            w.pick("p (permutation)", "p (permutasi)"),
            "p (PLS-MGA)",
            "p (Welch)"
        ])
    };
    if !rows.is_empty() {
        blocks.push(json!({
            "type": "table", "id": format!("mga_effects_{}", ci + 1),
            "caption": if w.id { format!("Perbandingan R², efek tidak langsung dan efek total: {} dan {}", c.a, c.b) } else { format!("R², indirect and total effects compared: {} and {}", c.a, c.b) },
            "header": header(w.pick("Estimate", "Estimasi")), "rows": rows,
        }));
    }
    let rows: Vec<Value> = c
        .loadings
        .iter()
        .map(|p| row(format!("{} ← {}", p.to, p.from), p))
        .chain(c.weights.iter().map(|p| {
            row(
                format!("{} ({}) ← {}", p.to, w.pick("weight", "bobot"), p.from),
                p,
            )
        }))
        .collect();
    if !rows.is_empty() {
        blocks.push(json!({
            "type": "table", "id": format!("mga_outer_{}", ci + 1),
            "caption": if w.id { format!("Perbandingan loading dan bobot luar: {} dan {}", c.a, c.b) } else { format!("Outer loadings and weights compared: {} and {}", c.a, c.b) },
            "header": header(w.pick("Indicator", "Indikator")), "rows": rows,
        }));
    }
}

/// FIMIX-PLS: fit of 1..K segments, then each segmentation's segments.
fn fimix_report(r: &Results, w: &Words, blocks: &mut Vec<Value>) {
    let Some(f) = &r.fimix else { return };
    blocks.push(json!({"h1": w.pick("Unobserved heterogeneity (FIMIX-PLS)", "Heterogenitas tak teramati (FIMIX-PLS)")}));
    let rows: Vec<Value> = f
        .solutions
        .iter()
        .map(|s| {
            json!([
                s.segments.to_string(),
                w.num(s.ln_l),
                w.num(s.aic),
                w.num(s.aic3),
                w.num(s.aic4),
                w.num(s.bic),
                w.num(s.caic),
                w.num(s.hq),
                w.num(s.mdl5),
                w.num(s.en),
            ])
        })
        .collect();
    blocks.push(json!({
        "type": "table", "id": "fimix_fit",
        "caption": w.pick("FIMIX-PLS fit indices", "Indeks kecocokan FIMIX-PLS"),
        "header": [w.pick("Segments", "Segmen"), "LnL", "AIC", "AIC3", "AIC4", "BIC", "CAIC", "HQ", "MDL5", "EN"],
        "rows": rows,
    }));
    for s in f.solutions.iter().filter(|s| s.segments > 1) {
        let mut header = vec![json!(w.pick("Path", "Jalur"))];
        header.extend(
            (1..=s.segments).map(|i| json!(format!("{} {i}", w.pick("Segment", "Segmen")))),
        );
        let mut rows = vec![{
            let mut v = vec![json!(w.pick("Size", "Ukuran"))];
            v.extend(s.detail.iter().map(|d| json!(w.num(Some(d.size)))));
            Value::Array(v)
        }];
        if let Some(first) = s.detail.first() {
            for (i, p) in first.paths.iter().enumerate() {
                let mut v = vec![json!(format!("{} → {}", p.from, p.to))];
                v.extend(
                    s.detail
                        .iter()
                        .map(|d| json!(w.num(d.paths.get(i).and_then(|x| x.coefficient)))),
                );
                rows.push(Value::Array(v));
            }
            for (i, q) in first.r2.iter().enumerate() {
                let mut v = vec![json!(format!("R² {}", q.construct))];
                v.extend(
                    s.detail
                        .iter()
                        .map(|d| json!(w.num(d.r2.get(i).and_then(|x| x.r2)))),
                );
                rows.push(Value::Array(v));
            }
        }
        blocks.push(json!({
            "type": "table", "id": format!("fimix_{}", s.segments),
            "caption": if w.id { format!("Solusi {} segmen", s.segments) } else { format!("{}-segment solution", s.segments) },
            "header": header, "rows": rows,
        }));
    }
    blocks.push(json!(if w.id {
        format!(
            "*Catatan.* FIMIX-PLS (Hahn dkk., 2002) dengan {} kali start per jumlah segmen. Jumlah segmen dipilih bila AIC3 dan CAIC menunjuk ke jumlah yang sama, dengan EN di atas 0,50 (Sarstedt dkk., 2011); segmen yang ditemukan lalu dijelaskan dengan variabel teramati dan dibandingkan dengan analisis multigrup.",
            f.starts
        )
    } else {
        format!(
            "*Note.* FIMIX-PLS (Hahn et al., 2002) with {} starts per number of segments. A number of segments is supported when AIC3 and CAIC point to it together, with EN above 0.50 (Sarstedt et al., 2011); the segments found are then explained by observed variables and compared with a multigroup analysis.",
            f.starts
        )
    }));
}

fn n(x: Option<f64>) -> Value {
    match x {
        Some(v) if v.is_finite() => json!(v),
        _ => Value::Null,
    }
}

/// The results as sheets JSON (docs/sheets-json.md): one sheet per table,
/// numbers as numbers (three decimals shown).
pub fn results_book(r: &Results, w: &Words) -> Value {
    let mut sheets = Vec::new();
    let sheet = |name: &str, header: Vec<Value>, rows: Vec<Vec<Value>>| -> Value {
        let ncols = header.len().max(1) as u32;
        let last = sheets_ui::pls::data::col_name(ncols - 1);
        let last_row = rows.len() + 1;
        let mut all = vec![Value::Array(header)];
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
    let boot = r.bootstrap.as_ref();
    sheets.push(sheet(
        w.pick("Constructs", "Konstruk"),
        [
            "Construct",
            "Type",
            "Cronbach's alpha",
            "rho_A",
            "rho_C",
            "AVE",
            "R²",
            "Adjusted R²",
            "BIC",
        ]
        .map(|s| json!(s))
        .to_vec(),
        r.constructs
            .iter()
            .map(|c| {
                vec![
                    json!(c.name),
                    json!(if c.measurement == Measurement::Reflective {
                        "reflective"
                    } else {
                        "formative"
                    }),
                    n(c.alpha),
                    n(c.rho_a),
                    n(c.rho_c),
                    n(c.ave),
                    n(c.r2),
                    n(c.r2_adj),
                    n(c.bic),
                ]
            })
            .collect(),
    ));
    sheets.push(sheet(
        w.pick("Outer model", "Model luar"),
        ["Indicator", "Construct", "Loading", "Weight", "VIF"]
            .map(|s| json!(s))
            .to_vec(),
        r.outer
            .iter()
            .map(|o| {
                vec![
                    json!(o.indicator),
                    json!(o.construct),
                    n(o.loading),
                    n(o.weight),
                    n(o.vif),
                ]
            })
            .collect(),
    ));
    sheets.push(sheet(
        w.pick("Paths", "Jalur"),
        ["From", "To", "Coefficient", "f²", "Inner VIF"]
            .map(|s| json!(s))
            .to_vec(),
        r.paths
            .iter()
            .map(|p| {
                vec![
                    json!(p.from),
                    json!(p.to),
                    n(p.coefficient),
                    n(p.f2),
                    n(p.vif),
                ]
            })
            .collect(),
    ));
    let matrix_sheet = |name: &str, t: &kantor_pls::Table| -> Value {
        let mut header = vec![json!("")];
        header.extend(t.cols.iter().map(|c| json!(c)));
        let rows = t
            .rows
            .iter()
            .zip(&t.values)
            .map(|(name, row)| {
                let mut v = vec![json!(name)];
                v.extend(row.iter().map(|x| n(*x)));
                v
            })
            .collect();
        sheet(name, header, rows)
    };
    sheets.push(matrix_sheet("HTMT", &r.htmt));
    sheets.push(matrix_sheet("HTMT2", &r.htmt2));
    sheets.push(matrix_sheet("Fornell-Larcker", &r.fornell_larcker));
    sheets.push(matrix_sheet(
        w.pick("Correlations", "Korelasi"),
        &r.correlations,
    ));
    sheets.push(matrix_sheet(
        w.pick("Cross loadings", "Cross loading"),
        &r.cross_loadings,
    ));
    let mut effects = Vec::new();
    for e in &r.effects.total {
        effects.push(vec![
            json!("total"),
            json!(format!("{} -> {}", e.from, e.to)),
            n(e.effect),
        ]);
    }
    for e in &r.effects.total_indirect {
        effects.push(vec![
            json!("total indirect"),
            json!(format!("{} -> {}", e.from, e.to)),
            n(e.effect),
        ]);
    }
    for e in &r.effects.specific_indirect {
        effects.push(vec![
            json!("specific indirect"),
            json!(e.path.join(" -> ")),
            n(e.effect),
        ]);
    }
    sheets.push(sheet(
        w.pick("Effects", "Efek"),
        ["Effect", "Path", "Value"].map(|s| json!(s)).to_vec(),
        effects,
    ));
    let f = &r.fit;
    sheets.push(sheet(
        "Model fit",
        ["Measure", "Saturated model", "Estimated model"]
            .map(|s| json!(s))
            .to_vec(),
        vec![
            vec![json!("SRMR"), n(f.saturated.srmr), n(f.estimated.srmr)],
            vec![json!("d_ULS"), n(f.saturated.d_uls), n(f.estimated.d_uls)],
            vec![json!("d_G"), n(f.saturated.d_g), n(f.estimated.d_g)],
            vec![
                json!("Chi-square"),
                n(f.saturated.chi2),
                n(f.estimated.chi2),
            ],
            vec![json!("NFI"), n(f.saturated.nfi), n(f.estimated.nfi)],
        ],
    ));
    if let Some(b) = boot {
        let mut rows = Vec::new();
        let groups: [(&str, &Vec<Estimate>); 9] = [
            ("path", &b.paths),
            ("loading", &b.loadings),
            ("weight", &b.weights),
            ("R²", &b.r2),
            ("f²", &b.f2),
            ("total indirect", &b.total_indirect),
            ("specific indirect", &b.specific_indirect),
            ("total effect", &b.total),
            ("HTMT", &b.htmt),
        ];
        for (kind, list) in groups {
            for e in list {
                let label = if let Some(p) = &e.path {
                    p.join(" -> ")
                } else if let (Some(a), Some(b)) = (&e.from, &e.to) {
                    format!("{a} -> {b}")
                } else if let Some(i) = &e.indicator {
                    format!("{i} ({})", e.construct.as_deref().unwrap_or_default())
                } else {
                    e.construct.clone().unwrap_or_default()
                };
                let bca = e.ci_bca.unwrap_or([None, None]);
                rows.push(vec![
                    json!(kind),
                    json!(label),
                    n(e.original),
                    n(e.mean),
                    n(e.se),
                    n(e.t),
                    n(e.p),
                    n(e.ci[0]),
                    n(e.ci[1]),
                    n(bca[0]),
                    n(bca[1]),
                ]);
            }
        }
        sheets.push(sheet(
            "Bootstrap",
            [
                "Statistic",
                "Of",
                "Original",
                "Mean",
                "SE",
                "t",
                "p",
                "CI lower",
                "CI upper",
                "BCa lower",
                "BCa upper",
            ]
            .map(|s| json!(s))
            .to_vec(),
            rows,
        ));
    }
    let s = |v: &str| json!(v);
    if !r.interactions.is_empty() {
        sheets.push(sheet(
            w.pick("Moderation", "Moderasi"),
            [
                "Interaction",
                "Predictor",
                "Moderator",
                "To",
                "Coefficient",
                "f²",
                "Slope at -1 SD",
                "Slope at mean",
                "Slope at +1 SD",
            ]
            .map(s)
            .to_vec(),
            r.interactions
                .iter()
                .map(|it| {
                    let mut v = vec![
                        json!(it.name),
                        json!(it.predictor),
                        json!(it.moderator),
                        json!(it.to),
                        n(it.coefficient),
                        n(it.f2),
                    ];
                    v.extend(it.slopes.iter().map(|x| n(x.slope)));
                    v
                })
                .collect(),
        ));
    }
    if !r.higher_order.is_empty() {
        let mut rows = Vec::new();
        for h in &r.higher_order {
            for d in &h.dimensions {
                let e = d.estimate.as_ref();
                rows.push(vec![
                    json!(h.name),
                    json!(d.name),
                    n(d.loading),
                    n(d.weight),
                    n(d.vif),
                    n(e.and_then(|e| e.t)),
                    n(e.and_then(|e| e.p)),
                ]);
            }
        }
        sheets.push(sheet(
            w.pick("Higher-order", "Orde tinggi"),
            [
                "Higher-order construct",
                "Dimension",
                "Loading",
                "Weight",
                "VIF",
                "t",
                "p",
            ]
            .map(s)
            .to_vec(),
            rows,
        ));
        if let Some(s1) = &r.stage1 {
            sheets.push(sheet(
                w.pick("Stage 1 constructs", "Konstruk tahap 1"),
                [
                    "Construct",
                    "Cronbach's alpha",
                    "rho_A",
                    "rho_C",
                    "AVE",
                    "R²",
                ]
                .map(s)
                .to_vec(),
                s1.constructs
                    .iter()
                    .map(|c| {
                        vec![
                            json!(c.name),
                            n(c.alpha),
                            n(c.rho_a),
                            n(c.rho_c),
                            n(c.ave),
                            n(c.r2),
                        ]
                    })
                    .collect(),
            ));
            sheets.push(sheet(
                w.pick("Stage 1 outer", "Model luar tahap 1"),
                ["Indicator", "Construct", "Loading", "Weight", "VIF"]
                    .map(s)
                    .to_vec(),
                s1.outer
                    .iter()
                    .map(|o| {
                        vec![
                            json!(o.indicator),
                            json!(o.construct),
                            n(o.loading),
                            n(o.weight),
                            n(o.vif),
                        ]
                    })
                    .collect(),
            ));
        }
    }
    if !r.mediation.is_empty() {
        sheets.push(sheet(
            w.pick("Mediation", "Mediasi"),
            [
                "Path",
                "Indirect",
                "Indirect p",
                "CI lower",
                "CI upper",
                "Direct",
                "Direct p",
                "Total",
                "VAF",
                "Type",
            ]
            .map(s)
            .to_vec(),
            r.mediation
                .iter()
                .map(|m| {
                    vec![
                        json!(m.path.join(" -> ")),
                        n(m.indirect.original),
                        n(m.indirect.p),
                        n(m.indirect.ci[0]),
                        n(m.indirect.ci[1]),
                        n(m.direct.as_ref().and_then(|d| d.original)),
                        n(m.direct.as_ref().and_then(|d| d.p)),
                        n(m.total),
                        n(m.vaf),
                        json!(mediation_words(m.kind, w)),
                    ]
                })
                .collect(),
        ));
    }
    if let Some(p) = &r.predict {
        let mut rows: Vec<Vec<Value>> = p
            .indicators
            .iter()
            .map(|i| {
                vec![
                    json!(i.indicator),
                    json!(i.construct),
                    n(i.q2_predict),
                    n(i.pls_rmse),
                    n(i.pls_mae),
                    n(i.lm_rmse),
                    n(i.lm_mae),
                ]
            })
            .collect();
        rows.extend(p.constructs.iter().map(|c| {
            vec![
                json!(format!("{} (scores)", c.name)),
                json!(c.name),
                n(c.q2_predict),
                n(c.rmse),
                n(c.mae),
                Value::Null,
                Value::Null,
            ]
        }));
        sheets.push(sheet(
            "PLSpredict",
            [
                "Indicator",
                "Construct",
                "Q²predict",
                "PLS RMSE",
                "PLS MAE",
                "LM RMSE",
                "LM MAE",
            ]
            .map(s)
            .to_vec(),
            rows,
        ));
        if !p.cvpat.is_empty() {
            let rows = p
                .cvpat
                .iter()
                .map(|c| {
                    vec![
                        json!(c.construct.as_deref().unwrap_or("Overall")),
                        n(c.pls_loss),
                        n(c.ia.loss),
                        n(c.ia.diff),
                        n(c.ia.t),
                        n(c.ia.p),
                        n(c.lm.loss),
                        n(c.lm.diff),
                        n(c.lm.t),
                        n(c.lm.p),
                    ]
                })
                .collect();
            sheets.push(sheet(
                "CVPAT",
                [
                    "Construct",
                    "PLS loss",
                    "IA loss",
                    "Diff vs IA",
                    "t vs IA",
                    "p vs IA",
                    "LM loss",
                    "Diff vs LM",
                    "t vs LM",
                    "p vs LM",
                ]
                .map(s)
                .to_vec(),
                rows,
            ));
        }
    }
    if !r.moderated_mediation.is_empty() {
        let mut rows = Vec::new();
        for m in &r.moderated_mediation {
            let chain = m.path.join(" -> ");
            let est = |e: Option<&Estimate>| -> Vec<Value> {
                vec![
                    n(e.and_then(|e| e.se)),
                    n(e.and_then(|e| e.p)),
                    n(e.and_then(|e| e.ci[0])),
                    n(e.and_then(|e| e.ci[1])),
                ]
            };
            let mut row = vec![json!(chain), json!(m.moderator), json!("index"), n(m.index)];
            row.extend(est(m.index_estimate.as_ref()));
            rows.push(row);
            for c in &m.conditional {
                let mut row = vec![
                    json!(chain),
                    json!(m.moderator),
                    json!(format!("conditional at {:+} SD", c.level)),
                    n(c.effect),
                ];
                row.extend(est(c.estimate.as_ref()));
                rows.push(row);
            }
        }
        sheets.push(sheet(
            w.pick("Moderated mediation", "Mediasi termoderasi"),
            [
                "Indirect path",
                "Moderator",
                "Statistic",
                "Effect",
                "SE",
                "p",
                "CI lower",
                "CI upper",
            ]
            .map(s)
            .to_vec(),
            rows,
        ));
    }
    if let Some(f) = &r.fimix {
        let mut rows = Vec::new();
        for sol in &f.solutions {
            rows.push(vec![
                json!(sol.segments),
                json!("fit"),
                json!(""),
                n(sol.ln_l),
                n(sol.aic),
                n(sol.aic3),
                n(sol.aic4),
                n(sol.bic),
                n(sol.caic),
                n(sol.hq),
                n(sol.mdl5),
                n(sol.en),
            ]);
            for (i, d) in sol.detail.iter().enumerate() {
                rows.push(vec![
                    json!(sol.segments),
                    json!(format!("segment {}", i + 1)),
                    json!("size"),
                    n(Some(d.size)),
                ]);
                for p in &d.paths {
                    rows.push(vec![
                        json!(sol.segments),
                        json!(format!("segment {}", i + 1)),
                        json!(format!("{} -> {}", p.from, p.to)),
                        n(p.coefficient),
                    ]);
                }
                for q in &d.r2 {
                    rows.push(vec![
                        json!(sol.segments),
                        json!(format!("segment {}", i + 1)),
                        json!(format!("R² {}", q.construct)),
                        n(q.r2),
                    ]);
                }
            }
        }
        sheets.push(sheet(
            "FIMIX",
            [
                "Segments",
                "Part",
                "Estimate",
                "Value / LnL",
                "AIC",
                "AIC3",
                "AIC4",
                "BIC",
                "CAIC",
                "HQ",
                "MDL5",
                "EN",
            ]
            .map(s)
            .to_vec(),
            rows,
        ));
    }
    if let Some(ip) = &r.ipma {
        let mut rows: Vec<Vec<Value>> = ip
            .constructs
            .iter()
            .map(|c| {
                vec![
                    json!("construct"),
                    json!(c.name),
                    json!(c.name),
                    n(c.importance),
                    n(c.performance),
                ]
            })
            .collect();
        rows.extend(ip.indicators.iter().map(|i| {
            vec![
                json!("indicator"),
                json!(i.indicator),
                json!(i.construct),
                n(i.importance),
                n(i.performance),
            ]
        }));
        sheets.push(sheet(
            "IPMA",
            ["Level", "Name", "Construct", "Importance", "Performance"]
                .map(s)
                .to_vec(),
            rows,
        ));
    }
    if let Some(m) = &r.mga {
        let mut rows = Vec::new();
        for c in &m.comparisons {
            let chain = |p: &kantor_pls::MgaPath| {
                let mut v = vec![p.from.clone()];
                v.extend(p.via.iter().cloned());
                v.push(p.to.clone());
                v.join(" -> ")
            };
            let labelled = c
                .paths
                .iter()
                .map(|p| (chain(p), p))
                .chain(c.r2.iter().map(|p| (format!("R² {}", p.to), p)))
                .chain(
                    c.total_indirect
                        .iter()
                        .map(|p| (format!("total indirect {}", chain(p)), p)),
                )
                .chain(
                    c.specific_indirect
                        .iter()
                        .map(|p| (format!("indirect {}", chain(p)), p)),
                )
                .chain(c.total.iter().map(|p| (format!("total {}", chain(p)), p)))
                .chain(
                    c.loadings
                        .iter()
                        .map(|p| (format!("loading {} <- {}", p.to, p.from), p)),
                )
                .chain(
                    c.weights
                        .iter()
                        .map(|p| (format!("weight {} <- {}", p.to, p.from), p)),
                );
            for (label, p) in labelled {
                rows.push(vec![
                    json!(format!("{} vs {}", c.a, c.b)),
                    json!(label),
                    n(p.a),
                    n(p.b),
                    n(p.diff),
                    n(p.p_permutation),
                    n(p.p_henseler),
                    n(p.p_henseler_two),
                    n(p.p_parametric),
                    n(p.p_welch),
                ]);
            }
        }
        sheets.push(sheet(
            "MGA",
            [
                "Groups",
                "Path",
                "Group a",
                "Group b",
                "Difference",
                "p permutation",
                "p PLS-MGA (a > b)",
                "p PLS-MGA (two-tailed)",
                "p parametric",
                "p Welch",
            ]
            .map(s)
            .to_vec(),
            rows,
        ));
        let mut rows = Vec::new();
        for c in &m.comparisons {
            for k in c.micom.iter().flat_map(|mi| &mi.constructs) {
                rows.push(vec![
                    json!(format!("{} vs {}", c.a, c.b)),
                    json!(k.name),
                    n(k.c),
                    n(k.c_quantile),
                    json!(k.compositional),
                    n(k.mean_diff),
                    n(k.mean_ci[0]),
                    n(k.mean_ci[1]),
                    json!(k.equal_mean),
                    n(k.var_diff),
                    n(k.var_ci[0]),
                    n(k.var_ci[1]),
                    json!(k.equal_var),
                ]);
            }
        }
        if !rows.is_empty() {
            sheets.push(sheet(
                "MICOM",
                [
                    "Groups",
                    "Construct",
                    "c",
                    "5% quantile",
                    "Compositional invariance",
                    "Mean difference",
                    "CI lower",
                    "CI upper",
                    "Equal means",
                    "Log variance difference",
                    "CI lower",
                    "CI upper",
                    "Equal variances",
                ]
                .map(s)
                .to_vec(),
                rows,
            ));
        }
    }
    let mut header = vec![json!("Row")];
    header.extend(r.scores.cols.iter().map(|c| json!(c)));
    sheets.push(sheet(
        w.pick("Scores", "Skor"),
        header,
        r.scores
            .rows
            .iter()
            .zip(&r.scores.values)
            .map(|(row, vals)| {
                let mut v = vec![json!(row.parse::<u64>().unwrap_or(0))];
                v.extend(vals.iter().map(|x| n(*x)));
                v
            })
            .collect(),
    ));
    json!({"sheets": sheets, "active": w.pick("Paths", "Jalur")})
}

/// Run `pls_run`'s arguments: `{model, data, sheet, range, ...settings,
/// out}`. Returns the summary (and the files written).
pub fn run_tool(args: &Value, base: Option<&Path>) -> Result<Value> {
    let data_path = resolve(super::req_str(args, "data")?, base)?;
    let model = model_from(args.get("model").context("`model` is required")?, base)?;
    let settings = Settings::from_args(args)?;
    let opts = settings.options(&model)?;
    let sheet = sheet_arg(args);
    let mut loaded = read_data(&data_path, sheet.as_deref(), super::opt_str(args, "range")?)?;
    loaded.code_groups(&opts);
    let checked = check_json(&loaded, &model, &opts);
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
    let r =
        kantor_pls::estimate(&loaded.data, &model, &opts).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut out = summary(&r);
    out["data"] = json!({"file": data_path.display().to_string(), "sheet": loaded.sheet, "range": loaded.range});
    let lang_id = matches!(super::opt_str(args, "lang")?, Some("id" | "id-ID"));
    let words = Words { id: lang_id };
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
    let notes: Vec<&Value> = checked["findings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["level"] == "warning")
        .collect();
    if !notes.is_empty() {
        out["data_warnings"] = json!(
            notes
                .iter()
                .filter_map(|f| f["message"].as_str())
                .collect::<Vec<_>>()
        );
    }
    Ok(out)
}

/// Write the results as .json (everything), .docx (the report) or .xlsx
/// (the results workbook), by the file's extension.
pub fn write_output(r: &Results, path: &Path, words: &Words, title: Option<&str>) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let bytes = match ext.as_str() {
        "json" => {
            let mut v = serde_json::to_value(r)?;
            v["scores"] = serde_json::to_value(&r.scores)?;
            serde_json::to_vec_pretty(&v)?
        }
        "docx" => {
            let doc = report_doc(r, words, title);
            super::docs_author::build(&doc, None)?.bytes
        }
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

/// The Sheets PLS-SEM tab's Export: the report (`.docx`, Indonesian when
/// `id`) or the results workbook (`.xlsx`).
pub fn write_for_ui(r: &Results, path: &Path, id: bool) -> Result<()> {
    write_output(r, path, &Words { id }, None)
}

/// The summary as text, for the Sheets tab's Explain results.
pub fn summary_text(r: &Results) -> String {
    serde_json::to_string_pretty(&summary(r)).unwrap_or_default()
}

/// `n` with a thousands separator (`5,000`, or `5.000` in Indonesian).
pub(crate) fn thousands(n: usize, sep: char) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    #[std::prelude::v1::test]
    fn thousands_separators() {
        assert_eq!(super::thousands(5000, ','), "5,000");
        assert_eq!(super::thousands(100000, '.'), "100.000");
        assert_eq!(super::thousands(999, '.'), "999");
    }

    use super::*;

    fn fixture() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../kantor_pls/tests")
    }

    #[std::prelude::v1::test]
    fn runs_on_a_csv_and_writes_reports() {
        let dir = tempfile::tempdir().unwrap();
        let t = fixture();
        let args = json!({
            "data": t.join("data/mediation.csv"),
            "model": t.join("models/mediation.json"),
            "bootstrap": 200, "seed": 3, "missing": "mean",
            "report": dir.path().join("report.docx"),
            "workbook": dir.path().join("results.xlsx"),
            "results_json": dir.path().join("results.json"),
            "lang": "id",
        });
        let out = run_tool(&args, None).unwrap();
        assert_eq!(out["n"], 150);
        assert_eq!(out["paths"].as_array().unwrap().len(), 3);
        assert!(out["paths"][0]["p"].is_number(), "{out}");
        assert_eq!(out["specific_indirect"][0]["path"], json!(["X", "M", "Y"]));
        assert_eq!(out["files"].as_array().unwrap().len(), 3);
        let book = Workbook::open(dir.path().join("results.xlsx")).unwrap();
        assert!(book.sheet_names().iter().any(|s| s == "Bootstrap"));
        assert!(
            std::fs::metadata(dir.path().join("report.docx"))
                .unwrap()
                .len()
                > 2000
        );
        // Existing files are kept.
        assert!(
            run_tool(&args, None)
                .unwrap_err()
                .to_string()
                .contains("overwrite")
        );
        // An xlsx data file reads the same.
        let loaded = read_data(&t.join("data/ecsi_synth.csv"), None, Some("A1:H251")).unwrap();
        assert_eq!(loaded.data.cols(), 8);
        assert_eq!(loaded.data.rows(), 250);
        assert_eq!(loaded.range, "A1:H251");
    }

    #[std::prelude::v1::test]
    fn round_two_analyses_reach_the_summary_and_reports() {
        let dir = tempfile::tempdir().unwrap();
        let t = fixture();
        // PLSpredict, IPMA, MGA and mediation on a plain model.
        let args = json!({
            "data": t.join("data/moderation.csv"),
            "model": t.join("models/mga.json"),
            "bootstrap": 100,
            "predict": {"folds": 5, "repetitions": 2},
            "ipma": {"target": "Y", "scale": [1, 5]},
            "mga": {"group": "G", "permutations": 60, "bootstrap": 60},
            "report": dir.path().join("a.docx"),
            "workbook": dir.path().join("a.xlsx"),
            "lang": "id",
        });
        let out = run_tool(&args, None).unwrap();
        assert_eq!(out["mediation"][0]["path"], json!(["X", "M", "Y"]), "{out}");
        assert_eq!(out["plspredict"]["indicators"].as_array().unwrap().len(), 7);
        assert_eq!(out["ipma"]["target"], "Y");
        assert_eq!(out["mga"]["comparisons"][0]["a"], "1");
        let book = Workbook::open(dir.path().join("a.xlsx")).unwrap();
        for name in ["PLSpredict", "IPMA", "MGA", "MICOM", "Mediasi"] {
            assert!(book.sheet_names().iter().any(|s| s == name), "{name}");
        }
        // Moderation and a higher-order construct, in English.
        for (model, data) in [
            ("moderation.json", "moderation.csv"),
            ("hoc_embedded.json", "hoc.csv"),
        ] {
            let args = json!({
                "data": t.join("data").join(data),
                "model": t.join("models").join(model),
                "bootstrap": 60,
                "report": dir.path().join(format!("{model}.docx")),
                "workbook": dir.path().join(format!("{model}.xlsx")),
            });
            let out = run_tool(&args, None).unwrap();
            if model.starts_with("moderation") {
                assert_eq!(out["moderation"][0]["to"], "Y", "{out}");
                assert_eq!(
                    out["moderation"][0]["simple_slopes"]
                        .as_array()
                        .unwrap()
                        .len(),
                    3
                );
            } else {
                assert_eq!(
                    out["higher_order"][0]["dimensions"]
                        .as_array()
                        .unwrap()
                        .len(),
                    3
                );
            }
            assert!(
                std::fs::metadata(dir.path().join(format!("{model}.docx")))
                    .unwrap()
                    .len()
                    > 2000
            );
        }
        // A text group column is read as categories.
        let csv = dir.path().join("g.csv");
        let text = std::fs::read_to_string(t.join("data/moderation.csv")).unwrap();
        let mut lines = text.lines();
        let mut out_text = format!("{}\n", lines.next().unwrap());
        for l in lines {
            let (head, g) = l.rsplit_once(',').unwrap();
            out_text += &format!("{head},{}\n", if g == "1" { "Pria" } else { "Wanita" });
        }
        std::fs::write(&csv, out_text).unwrap();
        let args = json!({
            "data": csv,
            "model": t.join("models/mga.json"),
            "mga": {"group": "G", "permutations": 30, "bootstrap": 30, "micom": false},
        });
        let out = run_tool(&args, None).unwrap();
        assert_eq!(out["mga"]["groups"][0]["label"], "Pria", "{out}");
        assert_eq!(out["mga"]["groups"][1]["label"], "Wanita");
    }

    #[std::prelude::v1::test]
    fn round_three_analyses_reach_the_summary_and_reports() {
        let dir = tempfile::tempdir().unwrap();
        let t = fixture();
        // Moderated mediation, a quadratic term, PLSpredict with CVPAT and
        // IPMA through stage one, FIMIX-PLS.
        let mut model: Value =
            serde_json::from_str(&std::fs::read_to_string(t.join("models/modmed.json")).unwrap())
                .unwrap();
        model["constructs"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name": "X²", "interaction": {"of": ["X", "X"]}}));
        model["paths"]
            .as_array_mut()
            .unwrap()
            .push(json!(["X²", "Y"]));
        for lang in ["en", "id"] {
            let args = json!({
                "data": t.join("data/modmed.csv"),
                "model": model,
                "bootstrap": 60,
                "predict": {"folds": 5, "repetitions": 1},
                "ipma": "Y",
                "fimix": 2,
                "report": dir.path().join(format!("m-{lang}.docx")),
                "workbook": dir.path().join(format!("m-{lang}.xlsx")),
                "lang": lang,
            });
            let out = run_tool(&args, None).unwrap();
            assert_eq!(
                out["moderated_mediation"][0]["path"],
                json!(["X", "ME", "Y"]),
                "{out}"
            );
            assert!(out["moderated_mediation"][0]["index_p"].is_number());
            assert!(
                out["moderation"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|m| m["quadratic"] == true)
            );
            assert_eq!(out["plspredict"]["cvpat"][0]["construct"], "overall");
            assert!(
                out["ipma"]["constructs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|c| c["name"] != "X × W")
            );
            assert_eq!(out["fimix"]["solutions"].as_array().unwrap().len(), 2);
            let book = Workbook::open(dir.path().join(format!("m-{lang}.xlsx"))).unwrap();
            for name in ["CVPAT", "FIMIX"] {
                assert!(book.sheet_names().iter().any(|s| s == name), "{name}");
            }
            assert!(
                std::fs::metadata(dir.path().join(format!("m-{lang}.docx")))
                    .unwrap()
                    .len()
                    > 2000
            );
        }
        // MGA beyond paths.
        let args = json!({
            "data": t.join("data/moderation.csv"),
            "model": t.join("models/mga.json"),
            "mga": {"group": "G", "permutations": 40, "bootstrap": 40},
            "report": dir.path().join("g.docx"),
        });
        let out = run_tool(&args, None).unwrap();
        assert!(
            out["mga"]["other_significant_differences"].is_array(),
            "{out}"
        );
    }

    #[std::prelude::v1::test]
    fn english_report_formats_p_values() {
        let w = Words { id: false };
        assert_eq!(w.p(Some(0.0123)), ".012");
        assert_eq!(w.p(Some(0.0001)), "< .001");
        assert_eq!(w.num(Some(-0.00001)), "0.000");
        let w = Words { id: true };
        assert_eq!(w.p(Some(0.0123)), "0,012");
        assert_eq!(w.ci([Some(0.1), Some(0.25)]), "[0,100; 0,250]");
    }
}
