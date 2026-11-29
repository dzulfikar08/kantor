//! The public API: specs from JSON, errors and notes as codes, edge cases.

use kantor_stats::{AnalysisResult, Entry, Spec, Table, codes, r_table, run};
use serde_json::json;

fn table(v: serde_json::Value) -> Table {
    serde_json::from_value(v).unwrap()
}

fn spec(v: serde_json::Value) -> Spec {
    serde_json::from_value(v).unwrap()
}

#[test]
fn failures_are_reported_in_place() {
    let t = table(json!({"columns": [
        {"name": "x", "values": [1, 2, 3, 4, 5]},
        {"name": "g", "values": ["a", "b", "c", "a", "b"]}
    ]}));
    let s = spec(json!({"analyses": [
        {"analysis": "descriptives", "variables": ["x", "missing_one"]},
        {"analysis": "independent_t", "variables": ["x"], "group": "g"},
        {"analysis": "independent_t", "variables": ["x"], "group": "g", "groups": ["a", "z"]},
        {"analysis": "descriptives", "variables": ["X"]}
    ]}));
    let out = run(&t, &s).unwrap();
    assert_eq!(out.failures(), 3);
    let code = |i: usize| match &out.results[i] {
        Entry::Failed { error, .. } => error.code,
        Entry::Done(_) => "",
    };
    assert_eq!(code(0), codes::UNKNOWN_COLUMN);
    assert_eq!(code(1), codes::TWO_GROUPS);
    assert_eq!(code(2), codes::GROUP_NOT_FOUND);
    let v = serde_json::to_value(&out).unwrap();
    assert_eq!(v["results"][0]["analysis"], "descriptives");
    assert_eq!(v["results"][0]["error"]["args"][0], "missing_one");
    assert_eq!(v["results"][3]["variables"][0]["variable"], "x");
}

#[test]
fn collinear_predictors_are_left_out() {
    let x1 = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
    let x2 = [2.0, 1.0, 4.0, 3.0, 6.0, 5.0, 8.0, 9.0];
    let x3: Vec<f64> = x1.iter().zip(&x2).map(|(a, b)| a + 2.0 * b).collect();
    let y = [3.1, 3.9, 6.2, 6.8, 9.9, 10.2, 13.1, 15.0];
    let t = table(json!({"columns": [
        {"name": "x1", "values": x1}, {"name": "x2", "values": x2},
        {"name": "x3", "values": x3}, {"name": "y", "values": y}
    ]}));
    let s = spec(json!({"analyses": [
        {"analysis": "regression", "dependent": "y", "independents": ["x1", "x2", "x3"]}
    ]}));
    let out = run(&t, &s).unwrap();
    let Entry::Done(AnalysisResult::Regression(r)) = &out.results[0] else {
        panic!("{:?}", out.results[0]);
    };
    assert_eq!(r.predictors, ["x1", "x2"]);
    assert_eq!(r.excluded[0].variable, "x3");
    assert_eq!(r.notes[0].code, codes::COLLINEAR_EXCLUDED);
    assert_eq!(r.coefficients.len(), 3);
}

#[test]
fn reliability_notes_negative_alpha_and_r_table() {
    let t = table(json!({"columns": [
        {"name": "a", "values": [1, 2, 3, 4, 5, 2]},
        {"name": "b", "values": [5, 4, 3, 2, 1, 4]},
        {"name": "c", "values": [2, 2, 3, 3, 4, 2]}
    ]}));
    let s = spec(json!({"analyses": [{"analysis": "reliability", "items": ["a", "b", "c"]}]}));
    let out = run(&t, &s).unwrap();
    let notes = match &out.results[0] {
        Entry::Done(r) => r.notes().to_vec(),
        Entry::Failed { error, .. } => panic!("{}", error.message),
    };
    assert!(notes.iter().any(|n| n.code == codes::NEGATIVE_ALPHA));
    // Printed r tables: n = 30 → 0.361, n = 100 → 0.197 (alpha 0.05, two-tailed).
    assert!((r_table(30, 0.05) - 0.361_006_907_7).abs() < 1e-9);
    assert!((r_table(100, 0.05) - 0.196_551_195_6).abs() < 1e-9);
}

#[test]
fn recode_and_scores_feed_the_analyses() {
    let t = table(json!({"columns": [
        {"name": "q1", "values": ["SS", "S", "N", "TS", "STS", "S"]},
        {"name": "q2", "values": ["Sangat Setuju", "Setuju", "Netral", "Tidak Setuju", "Sangat Tidak Setuju", "Setuju"]},
        {"name": "q3", "values": ["STS", "TS", "N", "S", "SS", "lainnya"]}
    ]}));
    let s = spec(json!({
        "recode": [{"items": ["q1", "q2", "q3"], "reverse": ["q3"]}],
        "scores": [{"name": "total", "items": ["q1", "q2", "q3"]}],
        "analyses": [{"analysis": "descriptives", "variables": ["total"]}]
    }));
    let out = run(&t, &s).unwrap();
    assert_eq!(out.recode[0].notes[0].code, codes::UNMAPPED_ANSWER);
    let Entry::Done(AnalysisResult::Descriptives(d)) = &out.results[0] else {
        panic!();
    };
    // Five complete cases, each q1 = q2 = reversed q3: totals 15, 12, 9, 6, 3.
    assert_eq!(d.variables[0].n, 5);
    assert_eq!(d.variables[0].sum, 45.0);
}
