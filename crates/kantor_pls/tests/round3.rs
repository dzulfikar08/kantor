//! Round 3 (docs/decisions/0019-pls-round-3.md) against seminr and cSEM:
//! `goldens/round3.json` from tools/pls/round3.R. Every value compared is
//! deterministic, so they agree to 1e-6; resampled statistics (bootstrap
//! intervals, MGA p values) only have their shape checked.

use std::path::{Path, PathBuf};

use kantor_pls::{
    Bootstrap, Cvpat, Data, Ipma, Mga, Model, Options, Predict, PredictApproach, Results, check,
    estimate,
};
use serde_json::Value;

const TOL: f64 = 1e-6;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn data(name: &str) -> Data {
    let path = dir().join("data").join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let names: Vec<String> = lines
        .next()
        .expect("header")
        .split(',')
        .map(|s| s.trim().to_owned())
        .collect();
    let rows: Vec<Vec<f64>> = lines
        .map(|l| {
            l.split(',')
                .map(|v| v.trim().parse().unwrap_or(f64::NAN))
                .collect()
        })
        .collect();
    Data::new(names, rows).unwrap()
}

fn model(name: &str) -> Model {
    let text = std::fs::read_to_string(dir().join("models").join(name)).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn golden() -> Value {
    let text = std::fs::read_to_string(dir().join("goldens").join("round3.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn run(data_file: &str, model_file: &str, opts: &Options) -> Results {
    estimate(&data(data_file), &model(model_file), opts).unwrap()
}

struct Check {
    case: String,
    failures: Vec<String>,
    compared: usize,
}

impl Check {
    fn new(case: &str) -> Self {
        Self {
            case: case.to_owned(),
            failures: Vec::new(),
            compared: 0,
        }
    }

    fn near(&mut self, what: &str, mine: Option<f64>, want: Option<f64>, tol: f64) {
        let Some(want) = want else { return };
        self.compared += 1;
        match mine {
            Some(m) if (m - want).abs() <= tol => {}
            _ => self.failures.push(format!(
                "{}: {what}: kantor {mine:?}, reference {want}",
                self.case
            )),
        }
    }

    fn done(self) {
        assert!(self.compared > 0, "{}: nothing compared", self.case);
        assert!(self.failures.is_empty(), "{}", self.failures.join("\n"));
    }
}

/// Paths, loadings and weights, R².
fn basics(c: &mut Check, r: &Results, g: &Value) {
    for p in g["paths"].as_array().unwrap() {
        let (f, t) = (p["from"].as_str().unwrap(), p["to"].as_str().unwrap());
        c.near(
            &format!("path {f} -> {t}"),
            r.path(f, t).and_then(|x| x.coefficient),
            p["value"].as_f64(),
            TOL,
        );
    }
    for (key, loading) in [("loadings", true), ("weights", false)] {
        for o in g[key].as_array().unwrap() {
            let (con, ind) = (
                o["construct"].as_str().unwrap(),
                o["indicator"].as_str().unwrap(),
            );
            let mine = r
                .outer
                .iter()
                .find(|x| x.construct == con && x.indicator == ind)
                .and_then(|x| if loading { x.loading } else { x.weight });
            c.near(
                &format!("{key} {con} {ind}"),
                mine,
                o["value"].as_f64(),
                TOL,
            );
        }
    }
    for (name, v) in g["r2"].as_object().unwrap() {
        if let Some(con) = r.construct(name) {
            c.near(&format!("R² {name}"), con.r2, v.as_f64(), TOL);
        }
    }
}

#[test]
fn quadratic_effect_matches_seminr() {
    let g = golden();
    let r = run("modmed.csv", "quadratic.json", &Options::default());
    let mut c = Check::new("quadratic");
    basics(&mut c, &r, &g["quadratic"]);
    let it = &r.interactions[0];
    assert!(it.quadratic);
    assert_eq!((it.predictor.as_str(), it.to.as_str()), ("X", "Y"));
    assert_eq!(it.moderator_effect, None);
    c.near(
        "f² of the quadratic term",
        it.f2,
        g["quadratic"]["f2_quadratic"].as_f64(),
        TOL,
    );
    let (bx, bxx) = (it.predictor_effect.unwrap(), it.coefficient.unwrap());
    c.near(
        "slope at -1 SD",
        it.slopes[0].slope,
        Some(bx - 2.0 * bxx),
        1e-12,
    );
    c.near(
        "slope at +1 SD",
        it.slopes[2].slope,
        Some(bx + 2.0 * bxx),
        1e-12,
    );
    c.done();

    // Product indicators: each pair of X's items once.
    let mut m = model("quadratic.json");
    m.constructs[3].interaction.as_mut().unwrap().method =
        kantor_pls::InteractionMethod::ProductIndicator;
    let r = estimate(&data("modmed.csv"), &m, &Options::default()).unwrap();
    let items = r.outer.iter().filter(|o| o.construct == "X x X").count();
    assert_eq!(items, 6);
}

#[test]
fn moderated_mediation_matches_seminr() {
    let g = golden();
    let gm = &g["moderated_mediation"];
    let r = run("modmed.csv", "modmed.json", &Options::default());
    let mut c = Check::new("moderated mediation");
    basics(&mut c, &r, gm);
    assert_eq!(r.moderated_mediation.len(), 1);
    let mm = &r.moderated_mediation[0];
    assert_eq!(mm.path, vec!["X", "ME", "Y"]);
    assert_eq!(mm.moderator, "W");
    assert_eq!(mm.interactions, vec!["X x W"]);
    c.near("index", mm.index, gm["index"].as_f64(), TOL);
    for (k, ci) in mm.conditional.iter().enumerate() {
        c.near(
            &format!("conditional at {}", ci.level),
            ci.effect,
            gm["conditional"][k].as_f64(),
            TOL,
        );
    }
    c.done();

    let opts = Options {
        bootstrap: Some(Bootstrap {
            samples: 100,
            bca: false,
            ..Default::default()
        }),
        ..Default::default()
    };
    let r = run("modmed.csv", "modmed.json", &opts);
    let mm = &r.moderated_mediation[0];
    let e = mm.index_estimate.as_ref().expect("the index's bootstrap");
    assert!(e.se.unwrap() > 0.0 && e.ci[0].is_some());
    assert_eq!(e.original, mm.index);
    assert!(mm.conditional.iter().all(|c| c.estimate.is_some()));
    // Seeded: the same intervals again.
    let again = run("modmed.csv", "modmed.json", &opts);
    assert_eq!(again.moderated_mediation, r.moderated_mediation);
}

fn predict_opts(approach: PredictApproach) -> Options {
    Options {
        predict: Some(Predict {
            folds: 0,
            approach,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn compare_predict(c: &mut Check, r: &Results, g: &Value) {
    let p = r.predict.as_ref().unwrap();
    assert_eq!(p.failed, 0);
    let items = g["indicators"].as_object().unwrap();
    assert_eq!(p.indicators.len(), items.len(), "{:?}", p.indicators);
    for (key, v) in items {
        let (con, ind) = key.split_once('|').unwrap();
        let mine = p
            .indicators
            .iter()
            .find(|x| x.construct == con && x.indicator == ind)
            .unwrap_or_else(|| panic!("{key} not predicted"));
        for (k, m) in [
            ("pls_rmse", mine.pls_rmse),
            ("pls_mae", mine.pls_mae),
            ("lm_rmse", mine.lm_rmse),
            ("lm_mae", mine.lm_mae),
            ("q2_predict", mine.q2_predict),
        ] {
            c.near(&format!("{key} {k}"), m, v[k].as_f64(), TOL);
        }
    }
    let cons = g["constructs"].as_object().unwrap();
    assert_eq!(p.constructs.len(), cons.len());
    for (name, v) in cons {
        let mine = p.constructs.iter().find(|x| &x.name == name).unwrap();
        c.near(&format!("{name} rmse"), mine.rmse, v["rmse"].as_f64(), TOL);
        c.near(&format!("{name} mae"), mine.mae, v["mae"].as_f64(), TOL);
        c.near(
            &format!("{name} q2"),
            mine.q2_predict,
            v["q2_predict"].as_f64(),
            TOL,
        );
    }
}

#[test]
fn plspredict_with_interaction_terms_and_higher_order_constructs() {
    let g = golden();
    for (case, d, m, approach) in [
        (
            "predict_modmed_earliest",
            "modmed.csv",
            "modmed.json",
            PredictApproach::Earliest,
        ),
        (
            "predict_modmed_direct",
            "modmed.csv",
            "modmed.json",
            PredictApproach::Direct,
        ),
        (
            "predict_hoc_repeated",
            "hoc.csv",
            "hoc_repeated.json",
            PredictApproach::Earliest,
        ),
        (
            "predict_hoc_embedded",
            "hoc.csv",
            "hoc_embedded.json",
            PredictApproach::Earliest,
        ),
    ] {
        let r = run(d, m, &predict_opts(approach));
        assert!(
            r.warning_codes
                .iter()
                .all(|w| w.code != "predict_unsupported"),
            "{case}"
        );
        let mut c = Check::new(case);
        compare_predict(&mut c, &r, &g[case]);
        c.done();
    }
    // k-fold with repetitions through stage one: seeded, the same twice.
    let opts = Options {
        predict: Some(Predict {
            folds: 5,
            repetitions: 2,
            ..Default::default()
        }),
        ..Default::default()
    };
    let a = run("modmed.csv", "modmed.json", &opts).predict.unwrap();
    let b = run("modmed.csv", "modmed.json", &opts).predict.unwrap();
    assert_eq!(a, b);
    assert!(a.indicators.iter().all(|i| i.q2_predict.is_some()));
}

fn compare_cvpat(c: &mut Check, list: &[Cvpat], g: &Value) {
    for (key, v) in g.as_object().unwrap() {
        let mine = list
            .iter()
            .find(|x| x.construct.as_deref().unwrap_or("overall") == key)
            .unwrap_or_else(|| panic!("no CVPAT for {key}"));
        c.near(
            &format!("{key} PLS loss"),
            mine.pls_loss,
            v["pls_loss"].as_f64(),
            TOL,
        );
        for (b, t) in [("ia", &mine.ia), ("lm", &mine.lm)] {
            for (k, m) in [
                ("loss", t.loss),
                ("diff", t.diff),
                ("t", t.t),
                ("p", t.p),
                ("p_one_tailed", t.p_one_tailed),
            ] {
                c.near(&format!("{key} {b} {k}"), m, v[b][k].as_f64(), TOL);
            }
        }
    }
}

#[test]
fn cvpat_matches_the_leave_one_out_losses() {
    let g = golden();
    let r = run(
        "ecsi_synth.csv",
        "ecsi.json",
        &predict_opts(PredictApproach::Earliest),
    );
    let mut c = Check::new("cvpat ecsi");
    let cv = &r.predict.as_ref().unwrap().cvpat;
    assert_eq!(cv[0].construct, None);
    compare_cvpat(&mut c, cv, &g["cvpat_ecsi"]);
    c.done();
    let r = run(
        "modmed.csv",
        "modmed.json",
        &predict_opts(PredictApproach::Earliest),
    );
    let mut c = Check::new("cvpat modmed");
    compare_cvpat(
        &mut c,
        &r.predict.as_ref().unwrap().cvpat,
        &g["cvpat_modmed"],
    );
    c.done();
}

#[test]
fn ipma_with_interaction_terms_and_higher_order_constructs() {
    let g = golden();
    for (case, d, m, scale) in [
        (
            "ipma_hoc_repeated",
            "hoc.csv",
            "hoc_repeated.json",
            Some([1.0, 7.0]),
        ),
        (
            "ipma_hoc_embedded",
            "hoc.csv",
            "hoc_embedded.json",
            Some([1.0, 7.0]),
        ),
        ("ipma_moderation", "moderation.csv", "moderation.json", None),
    ] {
        let opts = Options {
            ipma: Some(Ipma {
                target: "Y".into(),
                scale,
            }),
            ..Default::default()
        };
        let r = run(d, m, &opts);
        assert!(
            r.warning_codes.iter().all(|w| w.code != "ipma_unsupported"),
            "{case}"
        );
        let ip = r.ipma.as_ref().unwrap();
        let want = &g[case];
        let mut c = Check::new(case);
        assert!(ip.constructs.iter().all(|x| x.name != "X x M"));
        for con in &ip.constructs {
            c.near(
                &format!("importance {}", con.name),
                con.importance,
                want["importance"][&con.name].as_f64(),
                TOL,
            );
            c.near(
                &format!("performance {}", con.name),
                con.performance,
                want["performance"][&con.name].as_f64(),
                TOL,
            );
        }
        c.near(
            "target performance",
            ip.target_performance,
            want["performance"]["Y"].as_f64(),
            TOL,
        );
        for i in &ip.indicators {
            // The repeated indicators are copies named "<item>_h" in R.
            let name = if i.construct == "H" && case == "ipma_hoc_repeated" {
                format!("{}_h", i.indicator)
            } else {
                i.indicator.clone()
            };
            c.near(
                &format!("importance {} {}", i.construct, i.indicator),
                i.importance,
                want["indicator_importance"][&name].as_f64(),
                TOL,
            );
            c.near(
                &format!("performance {} {}", i.construct, i.indicator),
                i.performance,
                want["indicator_performance"][&name].as_f64(),
                TOL,
            );
        }
        c.done();
    }
}

#[test]
fn multigroup_compares_more_than_paths() {
    let g = golden();
    let opts = Options {
        mga: Some(Mga {
            group: "G".into(),
            permutations: 100,
            bootstrap: 100,
            ..Default::default()
        }),
        ..Default::default()
    };
    let r = run("moderation.csv", "mga.json", &opts);
    let m = r.mga.as_ref().unwrap();
    let mut c = Check::new("mga");
    for grp in &m.groups {
        let want = &g["mga"]["groups"][&grp.label];
        for (key, loading) in [("loadings", true), ("weights", false)] {
            for o in want[key].as_array().unwrap() {
                let mine = grp
                    .outer
                    .iter()
                    .find(|x| x.construct == o["construct"] && x.indicator == o["indicator"])
                    .and_then(|x| if loading { x.loading } else { x.weight });
                c.near(
                    &format!("group {} {key} {}", grp.label, o["indicator"]),
                    mine,
                    o["value"].as_f64(),
                    TOL,
                );
            }
        }
        for t in want["total"].as_array().unwrap() {
            let mine = grp
                .total
                .iter()
                .find(|x| x.from == t["from"] && x.to == t["to"])
                .and_then(|x| x.coefficient);
            c.near(
                &format!("group {} total", grp.label),
                mine,
                t["value"].as_f64(),
                TOL,
            );
        }
        let ti = &want["total_indirect"][0];
        c.near(
            &format!("group {} total indirect", grp.label),
            grp.total_indirect[0].coefficient,
            ti["value"].as_f64(),
            TOL,
        );
        assert_eq!(grp.specific_indirect[0].path, vec!["X", "M", "Y"]);
        c.near(
            &format!("group {} specific indirect", grp.label),
            grp.specific_indirect[0].effect,
            want["specific"].as_f64(),
            TOL,
        );
    }
    let cmp = &m.comparisons[0];
    assert_eq!(cmp.loadings.len(), 11);
    assert_eq!(cmp.weights.len(), 11);
    assert_eq!(cmp.r2.len(), 2);
    assert_eq!(cmp.total_indirect.len(), 1);
    assert_eq!(cmp.specific_indirect[0].via, vec!["M"]);
    assert_eq!(cmp.total.len(), 3);
    let a = &m.groups[0];
    let b = &m.groups[1];
    for row in cmp
        .loadings
        .iter()
        .chain(&cmp.weights)
        .chain(&cmp.total)
        .chain(&cmp.specific_indirect)
        .chain(&cmp.r2)
    {
        for v in [
            row.p_permutation,
            row.p_henseler,
            row.p_parametric,
            row.p_welch,
        ] {
            assert!((0.0..=1.0).contains(&v.expect("a p value")), "{row:?}");
        }
    }
    let l = &cmp.loadings[0];
    let la = a
        .outer
        .iter()
        .find(|o| o.indicator == l.to)
        .unwrap()
        .loading;
    let lb = b
        .outer
        .iter()
        .find(|o| o.indicator == l.to)
        .unwrap()
        .loading;
    c.near(
        "loading difference",
        l.diff,
        Some(la.unwrap() - lb.unwrap()),
        1e-12,
    );
    c.done();
}

#[test]
fn check_accepts_quadratic_terms() {
    let f = check(
        &data("modmed.csv"),
        &model("quadratic.json"),
        &Options::default(),
    );
    assert!(
        f.iter().all(|f| f.level != kantor_pls::Level::Error),
        "{f:?}"
    );
}

#[test]
fn fimix_matches_the_reference_em() {
    let g = golden();
    let opts = Options {
        fimix: Some(kantor_pls::Fimix {
            segments: 3,
            starts: 1,
            ..Default::default()
        }),
        ..Default::default()
    };
    let r = run("segments.csv", "segments.json", &opts);
    let f = r.fimix.as_ref().unwrap();
    assert_eq!(f.solutions.len(), 3);
    let mut c = Check::new("fimix");
    for s in &f.solutions {
        let want = &g["fimix"][s.segments.to_string()];
        assert!(s.converged, "{} segments", s.segments);
        for (k, m) in [
            ("ln_l", s.ln_l),
            ("aic", s.aic),
            ("aic3", s.aic3),
            ("aic4", s.aic4),
            ("bic", s.bic),
            ("caic", s.caic),
            ("hq", s.hq),
            ("mdl5", s.mdl5),
            ("en", s.en),
        ] {
            c.near(
                &format!("{} segments {k}", s.segments),
                m,
                want[k].as_f64(),
                1e-5,
            );
        }
        let list = |v: &Value| -> Vec<f64> {
            match v {
                Value::Array(a) => a.iter().map(|x| x.as_f64().unwrap()).collect(),
                x => vec![x.as_f64().unwrap()],
            }
        };
        let (size, a, b, r2) = (
            list(&want["size"]),
            list(&want["a"]),
            list(&want["b"]),
            list(&want["r2"]),
        );
        for (i, seg) in s.detail.iter().enumerate() {
            let what = format!("{} segments, segment {}", s.segments, i + 1);
            c.near(&format!("{what} size"), Some(seg.size), Some(size[i]), 1e-5);
            let path = |f: &str| {
                seg.paths
                    .iter()
                    .find(|p| p.from == f && p.to == "Y")
                    .and_then(|p| p.coefficient)
            };
            c.near(&format!("{what} A -> Y"), path("A"), Some(a[i]), 1e-5);
            c.near(&format!("{what} B -> Y"), path("B"), Some(b[i]), 1e-5);
            c.near(&format!("{what} R²"), seg.r2[0].r2, Some(r2[i]), 1e-5);
        }
    }
    c.done();
    // With random starts too: seeded, and never worse than the first.
    let more = Options {
        fimix: Some(kantor_pls::Fimix {
            segments: 3,
            starts: 5,
            ..Default::default()
        }),
        ..Default::default()
    };
    let m = run("segments.csv", "segments.json", &more).fimix.unwrap();
    for (x, y) in m.solutions.iter().zip(&f.solutions) {
        assert!(x.ln_l.unwrap() >= y.ln_l.unwrap() - 1e-9);
    }
    assert_eq!(
        m,
        run("segments.csv", "segments.json", &more).fimix.unwrap()
    );
}
