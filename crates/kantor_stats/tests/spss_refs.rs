//! kantor_stats against SPSS's own printed output: UCLA OARC's "What
//! statistical analysis should I use? Statistical analyses using SPSS"
//! page runs SPSS on its public hsb2 dataset (200 students). Its values are
//! printed to three decimals (some to four or five), so they agree to half
//! a unit in the last printed digit.
//!
//! The dataset isn't in the repository: set KANTOR_STATS_HSB2 to a copy of
//! https://stats.oarc.ucla.edu/stat/data/hsb2.csv (CI downloads it);
//! otherwise this test is skipped.

use std::path::PathBuf;

use kantor_stats::{Spec, run};
use serde_json::{Value, json};

mod common;

/// `(path in the results, SPSS's printed value, decimals printed)`.
type Expect = (&'static str, f64, i32);

fn check(results: &Value, expect: &[Expect], failures: &mut Vec<String>) {
    for (path, want, decimals) in expect {
        let mut v = results;
        for part in path.split('.') {
            v = match part.parse::<usize>() {
                Ok(i) => &v[i],
                Err(_) => &v[part],
            };
        }
        let half = 0.5 * 10f64.powi(-decimals) + 1e-12;
        match v.as_f64() {
            Some(x) if (x - want).abs() <= half => {}
            other => failures.push(format!("{path}: {other:?}, SPSS printed {want}")),
        }
    }
}

#[test]
fn hsb2_against_spss_output() {
    let Some(path) = std::env::var_os("KANTOR_STATS_HSB2").map(PathBuf::from) else {
        eprintln!("skipped: set KANTOR_STATS_HSB2 to hsb2.csv");
        return;
    };
    let table = common::read_csv(&path);
    let spec: Spec = serde_json::from_value(json!({"analyses": [
        {"analysis": "one_sample_t", "variables": ["write"], "test_value": 50},
        {"analysis": "independent_t", "variables": ["write"], "group": "female", "groups": [0, 1]},
        {"analysis": "mann_whitney", "variables": ["write"], "group": "female", "groups": [0, 1]},
        {"analysis": "crosstab", "row": "schtyp", "column": "female"},
        {"analysis": "crosstab", "row": "female", "column": "ses"},
        {"analysis": "anova", "variables": ["write"], "group": "prog"},
        {"analysis": "kruskal_wallis", "variables": ["write"], "group": "prog"},
        {"analysis": "paired_t", "pairs": [["read", "write"]]},
        {"analysis": "wilcoxon", "pairs": [["write", "read"]]},
        {"analysis": "regression", "dependent": "write",
         "independents": ["female", "read", "math", "science", "socst"]},
        {"analysis": "correlation", "variables": ["read", "write", "female"]},
        {"analysis": "correlation", "variables": ["read", "write"], "method": "spearman"}
    ]}))
    .unwrap();
    let out = serde_json::to_value(run(&table, &spec).unwrap()).unwrap();
    let r = &out["results"];
    let expect: &[Expect] = &[
        // One-Sample Test, Test Value = 50.
        ("0.tests.0.t", 4.140, 3),
        ("0.tests.0.sig", 0.000, 3),
        ("0.tests.0.mean_difference", 2.7750, 4),
        ("0.tests.0.ci_lower", 1.4533, 4),
        ("0.tests.0.ci_upper", 4.0967, 4),
        // Independent Samples Test, write by female(0 1).
        ("1.tests.0.levene.f", 11.133, 3),
        ("1.tests.0.levene.sig", 0.001, 3),
        ("1.tests.0.equal_variances.t", -3.734, 3),
        ("1.tests.0.equal_variances.df", 198.0, 0),
        ("1.tests.0.equal_variances.mean_difference", -4.8699, 4),
        ("1.tests.0.equal_variances.se_difference", 1.30419, 5),
        ("1.tests.0.equal_variances.ci_lower", -7.44183, 5),
        ("1.tests.0.equal_variances.ci_upper", -2.29806, 5),
        ("1.tests.0.unequal_variances.t", -3.656, 3),
        ("1.tests.0.unequal_variances.df", 169.707, 3),
        ("1.tests.0.unequal_variances.se_difference", 1.33189, 5),
        ("1.tests.0.unequal_variances.ci_lower", -7.49916, 5),
        ("1.tests.0.unequal_variances.ci_upper", -2.24073, 5),
        // Mann-Whitney Test Statistics.
        ("2.tests.0.u", 3606.0, 3),
        ("2.tests.0.w", 7792.0, 3),
        ("2.tests.0.z", -3.329, 3),
        ("2.tests.0.sig", 0.001, 3),
        // Chi-Square Tests, schtyp by female.
        ("3.pearson.value", 0.047, 3),
        ("3.pearson.sig", 0.828, 3),
        ("3.continuity_correction.value", 0.001, 3),
        ("3.continuity_correction.sig", 0.981, 3),
        ("3.likelihood_ratio.value", 0.047, 3),
        ("3.likelihood_ratio.sig", 0.828, 3),
        ("3.fisher.sig_two_sided", 0.849, 3),
        ("3.fisher.sig_one_sided", 0.492, 3),
        ("3.linear_by_linear.value", 0.047, 3),
        ("3.linear_by_linear.sig", 0.829, 3),
        ("3.min_expected", 14.56, 2),
        // female by ses.
        ("4.pearson.value", 4.577, 3),
        ("4.pearson.sig", 0.101, 3),
        ("4.likelihood_ratio.value", 4.679, 3),
        ("4.likelihood_ratio.sig", 0.096, 3),
        ("4.linear_by_linear.value", 3.110, 3),
        ("4.linear_by_linear.sig", 0.078, 3),
        ("4.min_expected", 21.39, 2),
        // ANOVA, write by prog.
        ("5.tests.0.between_ss", 3175.698, 3),
        ("5.tests.0.between_ms", 1587.849, 3),
        ("5.tests.0.within_ss", 14703.177, 3),
        ("5.tests.0.within_ms", 74.635, 3),
        ("5.tests.0.total_ss", 17878.875, 3),
        ("5.tests.0.f", 21.275, 3),
        // Kruskal-Wallis.
        ("6.tests.0.h", 34.045, 3),
        // Paired Samples Test, read - write.
        ("7.tests.0.mean", -0.5450, 4),
        ("7.tests.0.sd", 8.88667, 5),
        ("7.tests.0.se_mean", 0.62838, 5),
        ("7.tests.0.ci_lower", -1.7841, 4),
        ("7.tests.0.ci_upper", 0.6941, 4),
        ("7.tests.0.t", -0.867, 3),
        ("7.tests.0.sig", 0.387, 3),
        // Wilcoxon Signed Ranks, write with read (read - write).
        ("8.tests.0.negative.sum_of_ranks", 9261.0, 2),
        ("8.tests.0.negative.mean_rank", 95.47, 2),
        ("8.tests.0.positive.sum_of_ranks", 7944.0, 2),
        ("8.tests.0.positive.mean_rank", 90.27, 2),
        ("8.tests.0.z", -0.903, 3),
        ("8.tests.0.sig", 0.366, 3),
        // Multiple regression: ANOVA and Coefficients.
        ("9.anova.regression_ss", 10756.924, 3),
        ("9.anova.residual_ss", 7121.951, 3),
        ("9.anova.regression_ms", 2151.385, 3),
        ("9.anova.residual_ms", 36.711, 3),
        ("9.anova.f", 58.603, 3),
        ("9.coefficients.0.b", 6.139, 3),
        ("9.coefficients.0.se", 2.808, 3),
        ("9.coefficients.0.t", 2.186, 3),
        ("9.coefficients.0.sig", 0.030, 3),
        ("9.coefficients.1.b", 5.493, 3),
        ("9.coefficients.1.se", 0.875, 3),
        ("9.coefficients.1.beta", 0.289, 3),
        ("9.coefficients.1.t", 6.274, 3),
        ("9.coefficients.2.b", 0.125, 3),
        ("9.coefficients.2.beta", 0.136, 3),
        ("9.coefficients.2.t", 1.931, 3),
        ("9.coefficients.2.sig", 0.055, 3),
        ("9.coefficients.3.b", 0.238, 3),
        ("9.coefficients.3.beta", 0.235, 3),
        ("9.coefficients.3.t", 3.547, 3),
        ("9.coefficients.4.b", 0.242, 3),
        ("9.coefficients.4.beta", 0.253, 3),
        ("9.coefficients.4.t", 3.986, 3),
        ("9.coefficients.5.b", 0.229, 3),
        ("9.coefficients.5.se", 0.053, 3),
        ("9.coefficients.5.beta", 0.260, 3),
        ("9.coefficients.5.t", 4.339, 3),
        // Correlations.
        ("10.r.0.1", 0.597, 3),
        ("10.r.1.2", 0.256, 3),
        ("11.r.0.1", 0.617, 3),
    ];
    let mut failures = Vec::new();
    check(r, expect, &mut failures);
    assert_eq!(r[8]["tests"][0]["based_on"], "positive");
    assert_eq!(r[8]["tests"][0]["ties"], 15);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
