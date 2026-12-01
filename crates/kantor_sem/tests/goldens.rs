//! kantor_sem against lavaan (tools/sem/goldens.R): estimates, standard
//! errors, standardized values, R², fit indices, modification indices,
//! normalized residuals and indirect effects; the AMOS-only statistics
//! against their formulas computed in R. Also mean structures, labels,
//! cross-loadings, FIML, MLR, WLSMV and scalar/strict invariance.

use std::path::PathBuf;

use kantor_sem::{Data, Model, ParamKind, SemOptions, SemResults};
use serde_json::Value;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// A CSV with a header; text columns become categories (1, 2, … in order
/// of appearance); empty cells are missing.
fn read_csv(name: &str) -> Data {
    let text = std::fs::read_to_string(dir().join("data").join(name)).unwrap();
    let mut lines = text.lines();
    let names: Vec<String> = lines
        .next()
        .unwrap()
        .split(',')
        .map(str::to_owned)
        .collect();
    let rows: Vec<Vec<String>> = lines
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split(',').map(str::to_owned).collect())
        .collect();
    let mut levels: Vec<Option<Vec<String>>> = vec![None; names.len()];
    let mut cols: Vec<(String, Vec<f64>)> = Vec::new();
    for (c, name) in names.iter().enumerate() {
        let text_col = rows
            .iter()
            .any(|r| !r[c].is_empty() && r[c].parse::<f64>().is_err());
        let mut labels: Vec<String> = Vec::new();
        let values = rows
            .iter()
            .map(|r| {
                if text_col {
                    let k = match labels.iter().position(|l| *l == r[c]) {
                        Some(k) => k,
                        None => {
                            labels.push(r[c].clone());
                            labels.len() - 1
                        }
                    };
                    (k + 1) as f64
                } else if r[c].is_empty() {
                    f64::NAN
                } else {
                    r[c].parse().unwrap()
                }
            })
            .collect();
        if text_col {
            levels[c] = Some(labels);
        }
        cols.push((name.clone(), values));
    }
    let mut data = Data::from_columns(cols).unwrap();
    for (c, l) in levels.into_iter().enumerate() {
        if let Some(l) = l {
            data.set_levels(c, l);
        }
    }
    data
}

/// The goldens: committed ones, or freshly made ones in
/// `KANTOR_SEM_GOLDENS` (CI's `sem-goldens` job runs tools/sem/goldens.R).
fn golden(name: &str) -> Value {
    let at =
        std::env::var_os("KANTOR_SEM_GOLDENS").map_or_else(|| dir().join("goldens"), PathBuf::from);
    let text = std::fs::read_to_string(at.join(format!("{name}.json"))).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn close(what: &str, got: f64, want: f64, tol: f64) {
    let ok = (got - want).abs() <= tol * (1.0 + want.abs());
    assert!(ok, "{what}: got {got}, want {want}");
}

fn run(g: &Value) -> SemResults {
    let model: Model = serde_json::from_value(g["model"].clone()).unwrap();
    let mut opts: SemOptions = kantor_sem::options_of(&model);
    opts.mi_threshold = 0.0;
    let data = read_csv(g["data"].as_str().unwrap());
    kantor_sem::estimate(&data, &model, &opts).unwrap()
}

/// The estimate a lavaan parameter row stands for.
fn ours<'a>(r: &'a SemResults, row: &Value) -> &'a kantor_sem::Estimate {
    let (lhs, op, rhs) = (
        row["lhs"].as_str().unwrap(),
        row["op"].as_str().unwrap(),
        row["rhs"].as_str().unwrap(),
    );
    let found = match op {
        "=~" => r
            .find(ParamKind::Loading, lhs, rhs)
            .or_else(|| r.find(ParamKind::HigherLoading, lhs, rhs)),
        "~1" if r.is_construct(lhs) => r.find(ParamKind::Mean, lhs, lhs),
        "~1" => r.find(ParamKind::Intercept, lhs, lhs),
        "|" => r.find(ParamKind::Threshold, lhs, rhs),
        "~" => r.find(ParamKind::Path, rhs, lhs),
        _ if lhs == rhs => [
            ParamKind::Variance,
            ParamKind::DisturbanceVariance,
            ParamKind::ErrorVariance,
        ]
        .iter()
        .find_map(|&k| r.find(k, lhs, rhs)),
        _ => [
            ParamKind::Covariance,
            ParamKind::DisturbanceCovariance,
            ParamKind::ErrorCovariance,
        ]
        .iter()
        .find_map(|&k| r.find(k, lhs, rhs)),
    };
    found.unwrap_or_else(|| panic!("no estimate for {lhs} {op} {rhs}"))
}

/// lavaan lists the constructs' means (and, with ordinal indicators,
/// the indicators' intercepts) fixed at 0; Kantor (as AMOS) reports only
/// free ones.
fn fixed_construct_mean(_r: &SemResults, row: &Value) -> bool {
    row["op"] == "~1" && !row["free"].as_bool().unwrap() && row["est"].as_f64().unwrap() == 0.0
}

fn check_params(r: &SemResults, g: &Value, se: bool) {
    for row in g["params"].as_array().unwrap() {
        if fixed_construct_mean(r, row) {
            continue;
        }
        let e = ours(r, row);
        let what = format!(
            "{} {} {}",
            row["lhs"].as_str().unwrap(),
            row["op"].as_str().unwrap(),
            row["rhs"].as_str().unwrap()
        );
        close(
            &format!("{what} est"),
            e.estimate,
            row["est"].as_f64().unwrap(),
            1e-6,
        );
        close(
            &format!("{what} std"),
            e.std,
            row["std"].as_f64().unwrap(),
            1e-6,
        );
        if row["free"].as_bool().unwrap() {
            assert!(e.free, "{what} should be free");
            if se {
                close(
                    &format!("{what} se"),
                    e.se,
                    row["se"].as_f64().unwrap(),
                    1e-5,
                );
                if let Some(z) = row["z"].as_f64() {
                    close(&format!("{what} z"), e.cr, z, 1e-5);
                }
            }
        } else {
            assert!(!e.free, "{what} should be fixed");
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Robust {
    None,
    Mlm,
    Mlr,
    Wlsmv,
}

fn check_fit(r: &SemResults, g: &Value, robust: Robust) {
    let f = &g["fit"];
    let get = |k: &str| f[k].as_f64().unwrap_or_else(|| panic!("fit {k}"));
    let fit = &r.fit;
    assert_eq!(fit.npar as f64, get("npar"));
    assert_eq!(fit.df as f64, get("df"));
    close("chisq", fit.chi2, get("chisq"), 1e-7);
    if let Some(p) = f["pvalue"].as_f64() {
        close("pvalue", fit.p, p, 1e-6);
    }
    close("baseline", fit.baseline_chi2, get("baseline.chisq"), 1e-7);
    close("cfi", fit.cfi, get("cfi"), 1e-7);
    close("tli", fit.tli, get("tli"), 1e-7);
    close("nfi", fit.nfi, get("nfi"), 1e-7);
    close("rfi", fit.rfi, get("rfi"), 1e-7);
    close("ifi", fit.ifi, get("ifi"), 1e-7);
    close("pnfi", fit.pnfi, get("pnfi"), 1e-7);
    close("rmsea", fit.rmsea, get("rmsea"), 1e-7);
    // SRMR without the means (Bentler's; lavaan's "nomean").
    let srmr = f["srmr_bentler_nomean"]
        .as_f64()
        .unwrap_or_else(|| get("srmr_bentler"));
    close("srmr", fit.srmr, srmr, 1e-7);
    if robust == Robust::Wlsmv {
        assert!(fit.gfi.is_nan() && fit.rmr.is_nan() && fit.aic.is_nan());
    } else {
        close("rmsea lo", fit.rmsea_lo90, get("rmsea.ci.lower"), 1e-5);
        close("rmsea hi", fit.rmsea_hi90, get("rmsea.ci.upper"), 1e-5);
        close("pclose", fit.pclose, get("rmsea.pvalue"), 1e-5);
        let rmr = f["rmr_nomean"].as_f64().unwrap_or_else(|| get("rmr"));
        close("rmr", fit.rmr, rmr, 1e-7);
        if r.means {
            // AMOS prints no GFI with means or missing data.
            assert!(fit.gfi.is_nan() && fit.agfi.is_nan());
        } else {
            // AMOS's GFI is LISREL's (lavaan's gfi_lisrel; lavaan's own gfi
            // uses another weight matrix).
            close("gfi", fit.gfi, get("gfi_lisrel"), 1e-7);
            close("agfi", fit.agfi, get("agfi_lisrel"), 1e-7);
            close("pgfi", fit.pgfi, get("pgfi"), 1e-7);
        }
        close("ecvi", fit.ecvi, get("ecvi"), 1e-7);
        assert_eq!(fit.hoelter05, get("cn_05").floor(), "hoelter .05");
        assert_eq!(fit.hoelter01, get("cn_01").floor(), "hoelter .01");
    }
    if robust != Robust::None {
        let rb = fit.robust.as_ref().expect("robust statistics");
        let tol = if robust == Robust::Mlr { 1e-5 } else { 1e-6 };
        close("scaled chisq", rb.chi2, get("chisq.scaled"), tol);
        close("scaling", rb.scaling, get("chisq.scaling.factor"), tol);
        close("scaled p", rb.p, get("pvalue.scaled"), tol);
        close(
            "scaled baseline",
            rb.baseline_chi2,
            get("baseline.chisq.scaled"),
            tol,
        );
        close("cfi scaled", rb.cfi, get("cfi.scaled"), tol);
        close("tli scaled", rb.tli, get("tli.scaled"), tol);
        close("rmsea scaled", rb.rmsea, get("rmsea.scaled"), tol);
        close(
            "rmsea ci lower scaled",
            rb.rmsea_lo90,
            get("rmsea.ci.lower.scaled"),
            1e-5,
        );
        close(
            "rmsea ci upper scaled",
            rb.rmsea_hi90,
            get("rmsea.ci.upper.scaled"),
            1e-5,
        );
        if robust == Robust::Wlsmv {
            close("shift", rb.shift.unwrap(), get("shift"), 1e-6);
        }
        if matches!(robust, Robust::Mlm | Robust::Mlr) {
            for row in g["params"].as_array().unwrap() {
                if row["free"].as_bool().unwrap() {
                    let e = ours(r, row);
                    close(
                        &format!("robust se {} {}", e.from, e.to),
                        e.robust_se.unwrap(),
                        row["se"].as_f64().unwrap(),
                        1e-5,
                    );
                }
            }
        }
    }
}

fn check_r2(r: &SemResults, g: &Value) {
    for (name, v) in g["r2"].as_object().unwrap() {
        let s = r
            .smc
            .iter()
            .find(|s| &s.name == name)
            .unwrap_or_else(|| panic!("R² {name}"));
        close(&format!("R² {name}"), s.value, v.as_f64().unwrap(), 1e-6);
    }
}

fn check_mi(r: &SemResults, g: &Value) {
    let rows = g["mi"].as_array().unwrap();
    if rows.is_empty() {
        // FIML and WLSMV: no modification indices.
        assert!(r.modification.is_empty());
        return;
    }
    // lavaan computes modification indices with N even for the Wishart
    // likelihood; Kantor uses the chi²'s n = N − 1 as AMOS.
    let scale = match r.likelihood {
        kantor_sem::Likelihood::Wishart => (r.n as f64 - 1.0) / r.n as f64,
        kantor_sem::Likelihood::Normal => 1.0,
    };
    let mut matched = 0;
    for mi in &r.modification {
        let found = rows.iter().find(|row| {
            let (lhs, op, rhs) = (
                row["lhs"].as_str().unwrap(),
                row["op"].as_str().unwrap(),
                row["rhs"].as_str().unwrap(),
            );
            match (op, mi.kind) {
                ("=~", ParamKind::Loading) => lhs == mi.from && rhs == mi.to,
                ("~", ParamKind::Path) => lhs == mi.to && rhs == mi.from,
                ("~~", k) if k.is_covariance() => {
                    (lhs == mi.from && rhs == mi.to) || (lhs == mi.to && rhs == mi.from)
                }
                _ => false,
            }
        });
        if let Some(row) = found {
            close(
                &format!("MI {} {}", mi.from, mi.to),
                mi.mi,
                scale * row["mi"].as_f64().unwrap(),
                1e-5,
            );
            close(
                &format!("EPC {} {}", mi.from, mi.to),
                mi.epc,
                row["epc"].as_f64().unwrap(),
                1e-5,
            );
            matched += 1;
        }
    }
    assert!(matched > 0, "no modification index matched lavaan's");
    // Every lavaan index of 4 or more on a covariance or loading is ours too.
    for row in rows {
        let op = row["op"].as_str().unwrap();
        if scale * row["mi"].as_f64().unwrap() >= 4.0 + 1e-6 && op != "~" {
            let (lhs, rhs) = (row["lhs"].as_str().unwrap(), row["rhs"].as_str().unwrap());
            let both_constructs = r.is_construct(lhs) && r.is_construct(rhs);
            if both_constructs {
                continue;
            }
            assert!(
                r.modification
                    .iter()
                    .any(|m| (m.from == lhs && m.to == rhs) || (m.from == rhs && m.to == lhs)),
                "missing MI {lhs} {op} {rhs}"
            );
        }
    }
}

fn matrix(m: &Value) -> (Vec<String>, Vec<Vec<f64>>) {
    let names = m["names"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    let values = m["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r.as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_f64().unwrap_or(0.0))
                .collect()
        })
        .collect();
    (names, values)
}

fn check_matrices(r: &SemResults, g: &Value, residuals: bool) {
    let (names, implied) = matrix(&g["implied"]);
    let (_, normalized) = matrix(&g["std_residuals"]);
    for (i, a) in names.iter().enumerate() {
        for (j, b) in names.iter().enumerate() {
            close(
                &format!("implied {a},{b}"),
                r.implied_cov.get(a, b).unwrap(),
                implied[i][j],
                1e-7,
            );
            if residuals {
                close(
                    &format!("normalized residual {a},{b}"),
                    r.std_residuals.get(a, b).unwrap_or(0.0),
                    normalized[i][j],
                    1e-5,
                );
            }
        }
    }
}

fn check_indirect(r: &SemResults, g: &Value) {
    for row in g["indirect"].as_array().unwrap() {
        let (f, t) = (row["from"].as_str().unwrap(), row["to"].as_str().unwrap());
        let e = r
            .indirect
            .iter()
            .find(|e| e.from == f && e.to == t)
            .unwrap_or_else(|| panic!("indirect {f} -> {t}"));
        close(
            &format!("indirect {f} -> {t}"),
            e.estimate,
            row["value"].as_f64().unwrap(),
            1e-6,
        );
        let spec_sum: f64 = r
            .specific_indirect
            .iter()
            .filter(|s| {
                s.path.first().map(String::as_str) == Some(f)
                    && s.path.last().map(String::as_str) == Some(t)
            })
            .map(|s| s.estimate)
            .sum();
        close(
            "specific indirect effects add up",
            spec_sum,
            e.estimate,
            1e-9,
        );
    }
}

fn check_amos(r: &SemResults, g: &Value) {
    let a = &g["amos"];
    let arr = |k: &str| -> Vec<f64> {
        a[k].as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    let n = &r.normality;
    for (j, v) in n.variables.iter().enumerate() {
        close("skew", v.skew, arr("skew")[j], 1e-8);
        close("skew c.r.", v.skew_cr, arr("skew_cr")[j], 1e-8);
        close("kurtosis", v.kurtosis, arr("kurtosis")[j], 1e-8);
        close("kurtosis c.r.", v.kurtosis_cr, arr("kurtosis_cr")[j], 1e-8);
    }
    close(
        "multivariate kurtosis",
        n.multivariate_kurtosis,
        a["multivariate_kurtosis"].as_f64().unwrap(),
        1e-8,
    );
    close(
        "multivariate c.r.",
        n.multivariate_cr,
        a["multivariate_cr"].as_f64().unwrap(),
        1e-8,
    );
    close(
        "Mardia skewness",
        n.mardia_skewness,
        a["mardia_skewness"].as_f64().unwrap(),
        1e-8,
    );
    let rows = arr("mahalanobis_rows");
    let d2 = arr("mahalanobis");
    for k in 0..rows.len() {
        assert_eq!(r.outliers[k].row as f64, rows[k], "outlier {k}");
        close("d²", r.outliers[k].d2, d2[k], 1e-8);
    }
    for rel in a["reliability"].as_array().unwrap() {
        let name = rel["name"].as_str().unwrap();
        let c = r
            .validity
            .constructs
            .iter()
            .find(|c| c.name == name)
            .unwrap();
        close(
            &format!("CR {name}"),
            c.cr,
            rel["cr"].as_f64().unwrap(),
            1e-6,
        );
        close(
            &format!("AVE {name}"),
            c.ave,
            rel["ave"].as_f64().unwrap(),
            1e-6,
        );
    }
    for h in a["htmt"].as_array().unwrap() {
        let (x, y) = (h["a"].as_str().unwrap(), h["b"].as_str().unwrap());
        let got = r
            .validity
            .htmt
            .get(x, y)
            .or_else(|| r.validity.htmt.get(y, x))
            .unwrap();
        close(
            &format!("HTMT {x} {y}"),
            got,
            h["value"].as_f64().unwrap(),
            1e-9,
        );
    }
}

fn full(name: &str) {
    full_with(name, Robust::None, true);
}

/// `mi`: compare the modification indices (lavaan's ignore equality
/// constraints).
fn full_with(name: &str, robust: Robust, mi: bool) -> SemResults {
    let g = golden(name);
    let r = run(&g);
    assert!(r.converged, "{name} converged");
    check_params(&r, &g, !matches!(robust, Robust::Mlm | Robust::Mlr));
    check_fit(&r, &g, robust);
    check_r2(&r, &g);
    if mi {
        check_mi(&r, &g);
    }
    let complete = r.missing != kantor_sem::Missing::Fiml && robust != Robust::Wlsmv;
    check_matrices(&r, &g, complete);
    check_indirect(&r, &g);
    if !g["amos"].is_null() {
        check_amos(&r, &g);
    }
    r
}

#[test]
fn hs_cfa() {
    full("hs_cfa");
}

#[test]
fn hs_cfa_normal_likelihood() {
    full("hs_cfa_normal");
}

#[test]
fn hs_cfa_unit_variance() {
    full("hs_cfa_unit_variance");
}

#[test]
fn hs_cfa_correlated_errors() {
    full("hs_cfa_correlated_errors");
}

#[test]
fn hs_cfa_satorra_bentler() {
    let g = golden("hs_cfa_mlm");
    let r = run(&g);
    check_fit(&r, &g, Robust::Mlm);
}

#[test]
fn political_democracy() {
    full("poldem");
}

#[test]
fn likert_questionnaire() {
    full("likert");
}

#[test]
fn hs_mean_structure() {
    let r = full_with("hs_means", Robust::None, true);
    assert!(r.means);
    assert_eq!(
        r.estimates
            .iter()
            .filter(|e| e.kind == ParamKind::Intercept)
            .count(),
        9
    );
}

#[test]
fn hs_labels_hold_parameters_equal() {
    let r = full_with("hs_labels", Robust::None, false);
    let a: Vec<f64> = r
        .estimates
        .iter()
        .filter(|e| e.label.as_deref() == Some("a"))
        .map(|e| e.estimate)
        .collect();
    assert_eq!(a.len(), 2);
    assert_eq!(a[0].to_bits(), a[1].to_bits());
}

#[test]
fn hs_cross_loading() {
    full("hs_cross_loading");
}

#[test]
fn hs_second_order() {
    let r = full_with("hs_second_order", Robust::None, true);
    let hl: Vec<_> = r
        .estimates
        .iter()
        .filter(|e| e.kind == ParamKind::HigherLoading)
        .collect();
    assert_eq!(hl.len(), 3);
    assert!(!hl[0].free && hl[0].estimate == 1.0, "marker dimension");
    // Its reliability comes from the dimensions' loadings.
    let g = r
        .validity
        .constructs
        .iter()
        .find(|c| c.name == "g")
        .unwrap();
    assert_eq!(g.indicators, 3);
    assert!(g.cr > 0.0 && g.cr < 1.0);
    // Same fit as the three correlated factors.
    let cfa = run(&golden("hs_cfa"));
    close("same chi²", r.fit.chi2, cfa.fit.chi2, 1e-7);
}

#[test]
fn likert_second_order() {
    let r = full_with("likert_second_order", Robust::None, true);
    // The fixed marker loading is a path like the others: no loop.
    assert!(
        !r.warnings.iter().any(|w| w.contains("feedback")),
        "{:?}",
        r.warnings
    );
}

#[test]
fn likert_second_order_fiml_mlr() {
    full_with("likert_second_order_mlr", Robust::Mlr, true);
}

/// Latent interactions by double-mean-centred product indicators:
/// matched pairs, and every pair with correlated errors.
#[test]
fn likert_interaction_product_indicators() {
    let r = full_with("likert_interaction", Robust::None, false);
    let path = r
        .estimates
        .iter()
        .find(|e| e.kind == ParamKind::Path && e.from == "QxT")
        .expect("the interaction's path");
    assert!(path.free && path.se > 0.0);
    full_with("likert_interaction_all_pairs", Robust::None, false);
}

#[test]
fn hs_fiml() {
    let r = full_with("hs_fiml", Robust::None, true);
    assert_eq!(r.n, 300, "the empty row is left out");
    assert!(r.missing_cases > 0);
}

#[test]
fn hs_fiml_mlr() {
    full_with("hs_fiml_mlr", Robust::Mlr, true);
}

#[test]
fn hs_mlr() {
    full_with("hs_mlr", Robust::Mlr, true);
}

#[test]
fn likert_fiml() {
    full_with("likert_fiml", Robust::None, true);
}

#[test]
fn likert_wlsmv() {
    let r = full_with("likert_wlsmv", Robust::Wlsmv, true);
    assert_eq!(r.estimator, "WLSMV");
    assert_eq!(
        r.estimates
            .iter()
            .filter(|e| e.kind == ParamKind::Threshold)
            .count(),
        64
    );
}

#[test]
fn likert_wlsmv_mixed_ordinal_and_continuous() {
    let r = full_with("likert_wlsmv_mixed", Robust::Wlsmv, true);
    assert_eq!(
        r.estimates
            .iter()
            .filter(|e| e.kind == ParamKind::Threshold)
            .count(),
        32
    );
    // The continuous indicators' intercepts (their means).
    assert_eq!(
        r.estimates
            .iter()
            .filter(|e| e.kind == ParamKind::Intercept)
            .count(),
        8
    );
}

fn multigroup(name: &str) {
    let g = golden(name);
    let r = run(&g);
    let mg = r.multigroup.as_ref().expect("multigroup results");
    let names: Vec<&str> = mg.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Pasteur", "Grant-White"]);
    let models: Vec<&str> = mg.steps.iter().map(|s| s.model.as_str()).collect();
    assert_eq!(models, ["configural", "metric", "scalar", "strict"]);
    for step in &mg.steps {
        let want = &g["steps"][&step.model];
        close(
            &format!("{} chisq", step.model),
            step.chi2,
            want["chisq"].as_f64().unwrap(),
            1e-7,
        );
        assert_eq!(step.df as f64, want["df"].as_f64().unwrap());
        close(
            &format!("{} cfi", step.model),
            step.cfi,
            want["cfi"].as_f64().unwrap(),
            1e-7,
        );
        close(
            &format!("{} rmsea", step.model),
            step.rmsea,
            want["rmsea"].as_f64().unwrap(),
            1e-7,
        );
        close(
            &format!("{} srmr", step.model),
            step.srmr,
            want["srmr"].as_f64().unwrap(),
            1e-6,
        );
        // Robust estimators: the step's scaled statistics and the scaled
        // difference against the step before (lavTestLRT).
        let rob = &want["robust"];
        assert_eq!(
            step.robust.is_some(),
            !rob.is_null(),
            "{} robust",
            step.model
        );
        if let Some(sr) = &step.robust {
            for (what, got, key) in [
                ("chisq.scaled", sr.chi2, "chisq"),
                ("scaling", sr.scaling, "scaling"),
                ("pvalue.scaled", sr.p, "pvalue"),
                ("cfi.scaled", sr.cfi, "cfi"),
                ("tli.scaled", sr.tli, "tli"),
                ("rmsea.scaled", sr.rmsea, "rmsea"),
            ] {
                close(
                    &format!("{} {what}", step.model),
                    got,
                    rob[key].as_f64().unwrap(),
                    1e-6,
                );
            }
            if !rob["delta_chisq"].is_null() {
                assert_eq!(rob["method"], "satorra.bentler.2001");
                assert_eq!(sr.test, "satorra_bentler_2001");
                close(
                    &format!("{} scaled delta chisq", step.model),
                    sr.delta_chi2,
                    rob["delta_chisq"].as_f64().unwrap(),
                    1e-6,
                );
                close(
                    &format!("{} scaled delta p", step.model),
                    sr.delta_p,
                    rob["delta_p"].as_f64().unwrap(),
                    1e-5,
                );
            }
        }
    }
    let fiml = r.missing == kantor_sem::Missing::Fiml;
    let normal = r.likelihood == kantor_sem::Likelihood::Normal;
    let mlm = r.estimator == "MLM";
    let find = |ests: &'_ [kantor_sem::Estimate], row: &Value| -> Option<kantor_sem::Estimate> {
        let (lhs, op, rhs) = (
            row["lhs"].as_str().unwrap(),
            row["op"].as_str().unwrap(),
            row["rhs"].as_str().unwrap(),
        );
        ests.iter()
            .find(|e| match op {
                "=~" => e.kind == ParamKind::Loading && e.from == lhs && e.to == rhs,
                "~1" => matches!(e.kind, ParamKind::Intercept | ParamKind::Mean) && e.from == lhs,
                _ => {
                    !matches!(e.kind, ParamKind::Intercept | ParamKind::Mean)
                        && ((e.from == lhs && e.to == rhs) || (e.from == rhs && e.to == lhs))
                }
            })
            .cloned()
    };
    // The configural model's estimates per group.
    for row in g["steps"]["configural"]["params"].as_array().unwrap() {
        if fixed_construct_mean(&r, row) {
            continue;
        }
        let gi = row["group"].as_u64().unwrap() as usize - 1;
        let what = format!("group {gi} {} {} {}", row["lhs"], row["op"], row["rhs"]);
        let e = find(&mg.groups[gi].estimates, row).unwrap_or_else(|| panic!("{what}"));
        close(&what, e.estimate, row["est"].as_f64().unwrap(), 1e-6);
        if row["free"].as_bool().unwrap() {
            // lavaan weights multigroup Wishart information by N_g / N and
            // divides by N − G; Kantor uses each group's N_g − 1 as a
            // separate analysis would (a relative difference of about
            // 1e-4 here). With FIML (normal likelihood) they agree.
            let tol = if fiml || normal { 1e-5 } else { 5e-4 };
            // lavaan's MLM reports the robust S.E. as its S.E.
            let se = if mlm { e.robust_se.unwrap() } else { e.se };
            close(&format!("{what} se"), se, row["se"].as_f64().unwrap(), tol);
        }
    }
    // The scalar model's construct means.
    for row in g["steps"]["scalar"]["params"].as_array().unwrap() {
        let lhs = row["lhs"].as_str().unwrap();
        if row["op"] != "~1" || !r.is_construct(lhs) {
            continue;
        }
        let gi = row["group"].as_u64().unwrap() as usize - 1;
        let e = mg.groups[gi]
            .latent_means
            .iter()
            .find(|e| e.from == lhs)
            .unwrap_or_else(|| panic!("latent mean {lhs} in group {gi}"));
        // The construct means sit on a flat stretch of the likelihood:
        // lavaan's and Kantor's optima agree to about 3e-6 here while chi²
        // agrees to 1e-7.
        close(
            &format!("latent mean {lhs} group {gi}"),
            e.estimate,
            row["est"].as_f64().unwrap(),
            1e-5,
        );
        if row["free"].as_bool().unwrap() {
            let tol = if fiml || normal { 1e-5 } else { 5e-4 };
            let se = if mlm { e.robust_se.unwrap() } else { e.se };
            close("latent mean se", se, row["se"].as_f64().unwrap(), tol);
        }
    }
}

#[test]
fn multigroup_invariance() {
    multigroup("hs_multigroup");
}

#[test]
fn multigroup_invariance_fiml() {
    multigroup("hs_multigroup_fiml");
}

#[test]
fn multigroup_invariance_mlr_scaled_differences() {
    multigroup("hs_multigroup_mlr");
}

#[test]
fn multigroup_invariance_mlm_scaled_differences() {
    multigroup("hs_multigroup_mlm");
}

/// WLSMV across groups (ordinal and continuous indicators, unequal
/// groups): each step's chi² and scaled-shifted statistics, Satorra's
/// (2000) scaled differences, the configural estimates per group and the
/// scalar model's construct means.
#[test]
fn multigroup_wlsmv_invariance() {
    let g = golden("likert_wlsmv_multigroup");
    let r = run(&g);
    let mg = r.multigroup.as_ref().expect("multigroup results");
    let names: Vec<&str> = mg.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["older", "young"]);
    let models: Vec<&str> = mg.steps.iter().map(|s| s.model.as_str()).collect();
    assert_eq!(
        models,
        ["configural", "metric", "scalar", "strict", "structural"]
    );
    for step in &mg.steps {
        let want = &g["steps"][&step.model];
        let m = &step.model;
        close(
            &format!("{m} chisq"),
            step.chi2,
            want["chisq"].as_f64().unwrap(),
            1e-6,
        );
        assert_eq!(step.df as f64, want["df"].as_f64().unwrap(), "{m} df");
        close(
            &format!("{m} cfi"),
            step.cfi,
            want["cfi"].as_f64().unwrap(),
            1e-6,
        );
        close(
            &format!("{m} rmsea"),
            step.rmsea,
            want["rmsea"].as_f64().unwrap(),
            1e-6,
        );
        let rob = &want["robust"];
        let sr = step.robust.as_ref().expect("scaled-shifted");
        for (what, got, key) in [
            ("chisq.scaled", sr.chi2, "chisq"),
            ("scaling", sr.scaling, "scaling"),
            ("pvalue.scaled", sr.p, "pvalue"),
            ("cfi.scaled", sr.cfi, "cfi"),
            ("tli.scaled", sr.tli, "tli"),
            ("rmsea.scaled", sr.rmsea, "rmsea"),
        ] {
            close(
                &format!("{m} {what}"),
                got,
                rob[key].as_f64().unwrap(),
                1e-5,
            );
        }
        if !rob["delta_chisq"].is_null() {
            assert_eq!(rob["method"], "satorra.2000");
            assert_eq!(sr.test, "satorra_2000");
            close(
                &format!("{m} scaled delta chisq"),
                sr.delta_chi2,
                rob["delta_chisq"].as_f64().unwrap(),
                1e-5,
            );
            close(
                &format!("{m} scaled delta p"),
                sr.delta_p,
                rob["delta_p"].as_f64().unwrap(),
                1e-5,
            );
        }
    }
    // The configural model's estimates per group, and the scalar model's
    // construct means.
    let find = |ests: &[kantor_sem::Estimate], row: &Value| -> Option<kantor_sem::Estimate> {
        let (lhs, op, rhs) = (
            row["lhs"].as_str().unwrap(),
            row["op"].as_str().unwrap(),
            row["rhs"].as_str().unwrap(),
        );
        ests.iter()
            .find(|e| match op {
                "=~" => e.kind == ParamKind::Loading && e.from == lhs && e.to == rhs,
                "~" => e.kind == ParamKind::Path && e.from == rhs && e.to == lhs,
                "|" => e.kind == ParamKind::Threshold && e.from == lhs && e.to == rhs,
                "~1" => matches!(e.kind, ParamKind::Intercept | ParamKind::Mean) && e.from == lhs,
                _ => {
                    !matches!(
                        e.kind,
                        ParamKind::Intercept | ParamKind::Mean | ParamKind::Threshold
                    ) && ((e.from == lhs && e.to == rhs) || (e.from == rhs && e.to == lhs))
                }
            })
            .cloned()
    };
    let mut checked = 0;
    for row in g["steps"]["configural"]["params"].as_array().unwrap() {
        if fixed_construct_mean(&r, row) || !row["free"].as_bool().unwrap() {
            continue;
        }
        let gi = row["group"].as_u64().unwrap() as usize - 1;
        let what = format!("group {gi} {} {} {}", row["lhs"], row["op"], row["rhs"]);
        let e = find(&mg.groups[gi].estimates, row).unwrap_or_else(|| panic!("{what}"));
        close(&what, e.estimate, row["est"].as_f64().unwrap(), 1e-6);
        close(
            &format!("{what} se"),
            e.se,
            row["se"].as_f64().unwrap(),
            1e-5,
        );
        checked += 1;
    }
    assert!(checked > 100);
    for row in g["steps"]["scalar"]["params"].as_array().unwrap() {
        let lhs = row["lhs"].as_str().unwrap();
        if row["op"] != "~1" || !r.is_construct(lhs) || !row["free"].as_bool().unwrap() {
            continue;
        }
        let gi = row["group"].as_u64().unwrap() as usize - 1;
        let e = mg.groups[gi]
            .latent_means
            .iter()
            .find(|e| e.from == lhs)
            .unwrap_or_else(|| panic!("latent mean {lhs} in group {gi}"));
        close(
            &format!("latent mean {lhs}"),
            e.estimate,
            row["est"].as_f64().unwrap(),
            1e-5,
        );
        close(
            &format!("latent mean {lhs} se"),
            e.se,
            row["se"].as_f64().unwrap(),
            1e-5,
        );
    }
}

/// Two nested models (lavTestLRT): the chi² difference, scaled by
/// Satorra & Bentler (2001) with MLR.
fn nested(name: &str, test: &str) {
    let g = golden(name);
    let a: Model = serde_json::from_value(g["model"].clone()).unwrap();
    let b: Model = serde_json::from_value(g["other"].clone()).unwrap();
    let data = read_csv(g["data"].as_str().unwrap());
    let opts = kantor_sem::options_of(&a);
    let t = kantor_sem::compare(&data, &a, &b, &opts, ("A", "B")).unwrap();
    assert_eq!(t.test, test);
    close("chisq", t.chi2, g["chisq"].as_f64().unwrap(), 1e-7);
    close(
        "other chisq",
        t.other_chi2,
        g["other_chisq"].as_f64().unwrap(),
        1e-7,
    );
    assert_eq!(t.delta_df as f64, g["delta_df"].as_f64().unwrap());
    close(
        "delta chisq",
        t.delta_chi2,
        g["delta_chisq"].as_f64().unwrap(),
        1e-6,
    );
    close("p", t.p, g["p"].as_f64().unwrap(), 1e-5);
    // Same models the other way round.
    let u = kantor_sem::compare(&data, &b, &a, &opts, ("B", "A")).unwrap();
    close("swapped", u.delta_chi2, t.delta_chi2, 1e-12);
}

#[test]
fn nested_models_chi2_difference() {
    nested("hs_nested_ml", "chi2_difference");
}

#[test]
fn nested_models_scaled_difference_mlr_fiml() {
    nested("hs_nested_mlr", "satorra_bentler_2001");
}

/// AMOS 26 User's Guide, Example 8 (Holzinger & Swineford's Grant-White
/// girls, n = 73, two factors): AMOS's printed chi², df, p, GFI,
/// standardized regression weights, squared multiple correlations and
/// critical ratios (C.R. doesn't depend on the variables' units, so the
/// rescaled lavaan copy of the data gives the same ones).
#[test]
fn amos_users_guide_example_8() {
    let all = read_csv("hs.csv");
    let (school, sex) = (all.column("school").unwrap(), all.column("sex").unwrap());
    let names: Vec<String> = (1..=6).map(|i| format!("x{i}")).collect();
    let cols: Vec<usize> = names.iter().map(|n| all.column(n).unwrap()).collect();
    let rows: Vec<Vec<f64>> = (0..all.rows())
        .filter(|&r| {
            all.label(school, all.get(r, school)) == "Grant-White" && all.get(r, sex) == 2.0
        })
        .map(|r| cols.iter().map(|&c| all.get(r, c)).collect())
        .collect();
    assert_eq!(rows.len(), 73);
    let data = Data::new(names, rows).unwrap();
    let model: Model = serde_json::from_str(
        r#"{"constructs":[{"name":"spatial","indicators":["x1","x2","x3"]},{"name":"verbal","indicators":["x4","x5","x6"]}]}"#,
    )
    .unwrap();
    let r = kantor_sem::estimate(&data, &model, &SemOptions::default()).unwrap();
    let r3 = |x: f64| (x * 1000.0).round() / 1000.0;
    assert_eq!(r3(r.fit.chi2), 7.853);
    assert_eq!(r.fit.df, 8);
    assert_eq!(r3(r.fit.p), 0.448);
    assert_eq!(r3(r.fit.gfi), 0.966);
    let std: Vec<f64> = r
        .estimates
        .iter()
        .filter(|e| e.kind == ParamKind::Loading)
        .map(|e| r3(e.std))
        .collect();
    assert_eq!(std, [0.703, 0.654, 0.736, 0.880, 0.827, 0.841]);
    let smc: Vec<f64> = r.smc.iter().map(|s| r3(s.value)).collect();
    assert_eq!(smc, [0.494, 0.428, 0.542, 0.774, 0.684, 0.708]);
    let cr: Vec<f64> = r
        .estimates
        .iter()
        .filter(|e| e.kind == ParamKind::Loading && e.free)
        .map(|e| r3(e.cr))
        .collect();
    assert_eq!(cr, [4.250, 4.405, 8.322, 8.482]);
}

/// The bootstrap with FIML (as lavaan; AMOS has none): every case
/// resampled, incomplete ones too, each resample refitted by FIML. Its
/// standard errors against lavaan's (other random numbers, so loosely).
#[test]
fn fiml_bootstrap_as_lavaan() {
    let g = golden("hs_fiml_bootstrap");
    let r = run(&g);
    let info = r.bootstrap.as_ref().expect("bootstrap with FIML");
    assert!(info.failed < 10, "{} resamples failed", info.failed);
    // lavaan's ML (observed information) standard errors.
    let ml = golden("hs_fiml");
    let ml_se = |row: &Value| {
        ml["params"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["lhs"] == row["lhs"] && m["op"] == row["op"] && m["rhs"] == row["rhs"])
            .and_then(|m| m["se"].as_f64())
            .unwrap()
    };
    let mut compared = 0;
    for row in g["params"].as_array().unwrap() {
        if !row["free"].as_bool().unwrap() || row["op"] == "~1" {
            continue;
        }
        let e = ours(&r, row);
        let b = e.boot.as_ref().unwrap();
        let want = row["se"].as_f64().unwrap();
        // Heavy-tailed estimates (lavaan's bootstrap S.E. far from its ML
        // one) vary more between two sets of random resamples.
        let tol = if (want - ml_se(row)).abs() > 0.25 * ml_se(row) {
            0.4
        } else {
            0.2
        };
        assert!(
            (b.se - want).abs() < tol * want,
            "boot se {} {}: {} vs lavaan's {want}",
            e.from,
            e.to,
            b.se
        );
        compared += 1;
    }
    assert!(compared >= 20, "{compared} compared");
}

#[test]
fn bootstrap_is_seeded_and_brackets_the_estimates() {
    let g = golden("poldem");
    let mut model: Model = serde_json::from_value(g["model"].clone()).unwrap();
    model.sem.get_or_insert_with(SemOptions::default).bootstrap = Some(kantor_sem::SemBootstrap {
        samples: 200,
        seed: 7,
        alpha: 0.05,
        bollen_stine: true,
    });
    let opts = kantor_sem::options_of(&model);
    let data = read_csv("poldem.csv");
    let a = kantor_sem::estimate(&data, &model, &opts).unwrap();
    let b = kantor_sem::estimate(&data, &model, &opts).unwrap();
    let info = a.bootstrap.as_ref().unwrap();
    assert!(info.failed < 20, "{} resamples failed", info.failed);
    for (x, y) in a.estimates.iter().zip(&b.estimates) {
        let (bx, by) = (x.boot.as_ref().unwrap(), y.boot.as_ref().unwrap());
        assert_eq!(bx.se.to_bits(), by.se.to_bits(), "same seed, same results");
        if x.free {
            assert!(
                bx.lo <= x.estimate && x.estimate <= bx.hi,
                "{} {}",
                x.from,
                x.to
            );
            // Bootstrap SEs near the ML ones (75 cases, 200 resamples).
            assert!(
                bx.se > 0.4 * x.se && bx.se < 2.5 * x.se,
                "{} {}: {} vs {}",
                x.from,
                x.to,
                bx.se,
                x.se
            );
        }
    }
    let ie = a
        .indirect
        .iter()
        .find(|e| e.from == "ind60" && e.to == "dem65")
        .unwrap();
    let bs = ie.boot.as_ref().unwrap();
    assert!(
        bs.bc_lo > 0.0,
        "the indirect effect of ind60 on dem65 is positive: {bs:?}"
    );
    assert!(ie.mediation.is_some());
    let p = a.fit.bollen_stine_p.unwrap();
    assert!((0.0..=1.0).contains(&p));
}

#[test]
fn check_and_errors() {
    let data = read_csv("hs.csv");
    let model: Model = serde_json::from_str(
        r#"{"constructs":[{"name":"F","indicators":["x1","x2"]}],"paths":[]}"#,
    )
    .unwrap();
    let opts = SemOptions::default();
    let f = kantor_sem::check(&data, &model, &opts);
    assert!(f.iter().any(|f| f.check == "two_indicators"), "{f:?}");
    let err = kantor_sem::estimate(&data, &model, &opts).unwrap_err();
    assert!(matches!(err, kantor_sem::Error::Model(_)), "{err:?}");
    let formative: Model = serde_json::from_str(
        r#"{"constructs":[{"name":"F","indicators":["x1","x2","x3"],"type":"composite"}]}"#,
    )
    .unwrap();
    assert!(
        kantor_sem::check(&data, &formative, &opts)
            .iter()
            .any(|f| f.check == "sem_formative")
    );
    let missing: Model =
        serde_json::from_str(r#"{"constructs":[{"name":"F","indicators":["x1","x2","nope"]}]}"#)
            .unwrap();
    assert!(
        kantor_sem::check(&data, &missing, &opts)
            .iter()
            .any(|f| f.check == "missing_column")
    );
    // A model JSON with the CB-SEM fields round-trips.
    let text = r#"{"constructs":[{"name":"F","indicators":["x1","x2","x3"]}],"estimator":"cb_sem","covariances":[["x1","x2"]],"sem":{"likelihood":"normal"}}"#;
    let m: Model = serde_json::from_str(text).unwrap();
    assert_eq!(m.estimator, kantor_sem::Estimator::CbSem);
    let back: Model = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
}
