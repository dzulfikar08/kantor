//! kantor_stats against R (tools/stats/goldens.R): every case of
//! `cases.json` (a CSV under tests/data and a spec) is run and its results
//! JSON compared with `goldens/CASE.json`, leaf by leaf: every value the
//! golden has must be in the results and agree to 1e-6 (relative; 1e-9
//! absolute near zero). Tukey HSD intervals agree to 1e-4: R's qtukey
//! stops iterating at that accuracy; Durbin-Watson's exact p to 1e-5.
//!
//! KANTOR_STATS_GOLDENS points at another goldens folder (CI regenerates
//! them with R and runs this test on the fresh ones).

use std::path::{Path, PathBuf};

use kantor_stats::{Spec, run};

mod common;
use common::read_csv;
use serde_json::Value;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

struct Check {
    case: String,
    failures: Vec<String>,
    compared: usize,
}

impl Check {
    fn tolerance(path: &str) -> (f64, f64) {
        let leaf = path.rsplit('.').next().unwrap_or(path);
        let tukey = path.contains(".tukey") || path.contains(".post_hoc");
        if tukey && leaf.starts_with("ci_") {
            (1e-4, 1e-6)
        } else if tukey && leaf == "sig" {
            (1e-5, 1e-8)
        } else if path.contains(".durbin_watson_test") && leaf == "sig" {
            // lmtest's exact p comes from Pan's algorithm, Kantor's from
            // Imhof's integral.
            (1e-5, 1e-9)
        } else {
            (1e-6, 1e-9)
        }
    }

    fn walk(&mut self, path: &str, want: &Value, got: Option<&Value>) {
        let Some(got) = got else {
            self.failures.push(format!("{path}: missing (want {want})"));
            return;
        };
        match want {
            Value::Object(m) => {
                for (k, v) in m {
                    self.walk(&format!("{path}.{k}"), v, got.get(k));
                }
            }
            Value::Array(a) => {
                let Some(g) = got.as_array() else {
                    self.failures
                        .push(format!("{path}: want an array, got {got}"));
                    return;
                };
                if g.len() != a.len() {
                    self.failures
                        .push(format!("{path}: {} items, want {}", g.len(), a.len()));
                }
                for (i, v) in a.iter().enumerate() {
                    self.walk(&format!("{path}[{i}]"), v, g.get(i));
                }
            }
            Value::Number(n) => {
                let w = n.as_f64().unwrap();
                self.compared += 1;
                let Some(x) = got.as_f64() else {
                    self.failures.push(format!("{path}: {got}, want {w}"));
                    return;
                };
                let (rel, abs) = Self::tolerance(path);
                if (x - w).abs() > rel * w.abs() + abs {
                    self.failures.push(format!(
                        "{path}: {x}, want {w} (diff {:.3e})",
                        (x - w).abs()
                    ));
                }
            }
            Value::Null => {
                if !got.is_null() {
                    self.failures.push(format!("{path}: {got}, want null"));
                }
            }
            other => {
                self.compared += 1;
                if other != got {
                    self.failures.push(format!("{path}: {got}, want {other}"));
                }
            }
        }
    }
}

#[test]
fn goldens_from_r() {
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(dir().join("cases.json")).unwrap()).unwrap();
    let goldens = std::env::var_os("KANTOR_STATS_GOLDENS")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir().join("goldens"));
    let mut report = Vec::new();
    let mut total = 0;
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let table = read_csv(&dir().join("data").join(case["data"].as_str().unwrap()));
        let spec: Spec = serde_json::from_value(case["spec"].clone())
            .unwrap_or_else(|e| panic!("{name}: spec: {e}"));
        let out = run(&table, &spec).unwrap_or_else(|e| panic!("{name}: {e}"));
        let got = serde_json::to_value(&out).unwrap();
        let want: Value = serde_json::from_str(
            &std::fs::read_to_string(goldens.join(format!("{name}.json")))
                .unwrap_or_else(|e| panic!("{name}: golden: {e}")),
        )
        .unwrap();
        let mut c = Check {
            case: name.to_owned(),
            failures: Vec::new(),
            compared: 0,
        };
        c.walk("cases", &want["cases"], got.get("cases"));
        c.walk("results", &want["results"], got.get("results"));
        total += c.compared;
        if !c.failures.is_empty() {
            report.push(format!(
                "{} ({} of {} values differ):\n  {}",
                c.case,
                c.failures.len(),
                c.compared,
                c.failures.join("\n  ")
            ));
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
    assert!(total > 1000, "only {total} values compared");
}
