//! Round 2 (docs/decisions/0014-pls-round-2.md) against seminr and cSEM:
//! `goldens/round2.json` from tools/pls/round2.R. Every value compared is
//! deterministic, so they agree to 1e-6; the resampling tests (permutation,
//! PLS-MGA, bootstrap through stage one) only check their shape.

use std::path::{Path, PathBuf};

use kantor_pls::{
    Bootstrap, Data, Ipma, Level, MediationKind, Mga, Model, Options, Predict, PredictApproach,
    Results, check, estimate,
};
use serde_json::Value;

const TOL: f64 = 1e-6;

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn read_table(path: &Path) -> Data {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().expect("header");
    let sep = [';', '\t', ',']
        .into_iter()
        .max_by_key(|c| header.matches(*c).count())
        .unwrap();
    let names: Vec<String> = header.split(sep).map(|s| s.trim().to_owned()).collect();
    let rows: Vec<Vec<f64>> = lines
        .map(|l| {
            l.split(sep)
                .map(|v| v.trim().parse().unwrap_or(f64::NAN))
                .collect()
        })
        .collect();
    Data::new(names, rows).unwrap()
}

fn data(name: &str) -> Data {
    read_table(&dir().join("data").join(name))
}

fn model(name: &str) -> Model {
    let text = std::fs::read_to_string(dir().join("models").join(name)).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn golden() -> Value {
    let text = std::fs::read_to_string(dir().join("goldens").join("round2.json")).unwrap();
    serde_json::from_str(&text).unwrap()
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

/// Paths, loadings and weights (by construct and indicator), R².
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
        let Some(want) = v.as_f64() else { continue };
        let Some(con) = r.construct(name) else {
            continue; // stage one's dimensions aren't in the final model
        };
        c.near(&format!("R² {name}"), con.r2, Some(want), TOL);
    }
}

fn run(data_file: &str, model_file: &str, opts: &Options) -> Results {
    estimate(&data(data_file), &model(model_file), opts).unwrap()
}

#[test]
fn moderation_matches_seminr() {
    let g = golden();
    for (case, file) in [
        ("moderation_two_stage", "moderation.json"),
        ("moderation_product_indicator", "moderation_pi.json"),
    ] {
        let r = run("moderation.csv", file, &Options::default());
        let mut c = Check::new(case);
        basics(&mut c, &r, &g[case]);
        let it = &r.interactions[0];
        assert_eq!(
            (it.predictor.as_str(), it.moderator.as_str(), it.to.as_str()),
            ("X", "M", "Y")
        );
        c.near(
            "f² of the interaction",
            it.f2,
            g[case]["f2_interaction"].as_f64(),
            TOL,
        );
        // Simple slopes: b_x + b_xm · m.
        let (bx, bxm) = (it.predictor_effect.unwrap(), it.coefficient.unwrap());
        c.near("slope at -1 SD", it.slopes[0].slope, Some(bx - bxm), 1e-12);
        c.near("slope at +1 SD", it.slopes[2].slope, Some(bx + bxm), 1e-12);
        c.done();
    }
}

#[test]
fn interaction_main_effects_are_added() {
    let mut m = model("moderation.json");
    m.paths.retain(|p| !(p.from == "M" && p.to == "Y"));
    let r = estimate(&data("moderation.csv"), &m, &Options::default()).unwrap();
    assert!(r.path("M", "Y").is_some());
    assert!(
        r.warning_codes
            .iter()
            .any(|c| c.code == "main_effect_added")
    );
    let g = golden();
    let mut c = Check::new("main effects added");
    basics(&mut c, &r, &g["moderation_two_stage"]);
    c.done();
}

#[test]
fn higher_order_constructs_match_seminr() {
    let g = golden();
    for (case, file) in [
        ("hoc_repeated", "hoc_repeated.json"),
        ("hoc_embedded", "hoc_embedded.json"),
        ("hoc_formative", "hoc_formative.json"),
        ("hoc_disjoint", "hoc_disjoint.json"),
    ] {
        let r = run("hoc.csv", file, &Options::default());
        let mut c = Check::new(case);
        basics(&mut c, &r, &g[case]);
        let h = &r.higher_order[0];
        assert_eq!(h.name, "H");
        assert_eq!(h.dimensions.len(), 3);
        if case == "hoc_embedded" {
            let s1 = r.stage1.as_ref().expect("stage one's results");
            basics(&mut c, s1, &g[case]["stage1"]);
            // The dimensions' loadings on H are the outer loadings of
            // their scores.
            let a = g[case]["loadings"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| o["construct"] == "H" && o["indicator"] == "A")
                .unwrap();
            c.near(
                "dimension A",
                h.dimensions[0].loading,
                a["value"].as_f64(),
                TOL,
            );
        }
        if case == "hoc_repeated" {
            c.near(
                "dimension B",
                h.dimensions[1].loading,
                r.path("H", "B").and_then(|p| p.coefficient),
                1e-12,
            );
        }
        c.done();
    }
}

#[test]
fn plspredict_leave_one_out_matches_seminr() {
    let g = golden();
    for (case, approach) in [
        ("predict_earliest", PredictApproach::Earliest),
        ("predict_direct", PredictApproach::Direct),
    ] {
        let opts = Options {
            predict: Some(Predict {
                folds: 0,
                approach,
                ..Default::default()
            }),
            ..Default::default()
        };
        let r = run("ecsi_synth.csv", "ecsi.json", &opts);
        let p = r.predict.as_ref().unwrap();
        assert_eq!(p.folds, 250);
        assert_eq!(p.failed, 0);
        let mut c = Check::new(case);
        for (ind, v) in g[case]["indicators"].as_object().unwrap() {
            let mine = p.indicators.iter().find(|x| &x.indicator == ind).unwrap();
            for (k, m) in [
                ("pls_rmse", mine.pls_rmse),
                ("pls_mae", mine.pls_mae),
                ("lm_rmse", mine.lm_rmse),
                ("lm_mae", mine.lm_mae),
                ("q2_predict", mine.q2_predict),
            ] {
                c.near(&format!("{ind} {k}"), m, v[k].as_f64(), TOL);
            }
        }
        for (name, v) in g[case]["constructs"].as_object().unwrap() {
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
        c.done();
    }
    // k-fold with repetitions is seeded: the same numbers twice.
    let opts = Options {
        predict: Some(Predict::default()),
        ..Default::default()
    };
    let a = run("ecsi_synth.csv", "ecsi.json", &opts).predict.unwrap();
    let b = run("ecsi_synth.csv", "ecsi.json", &opts).predict.unwrap();
    assert_eq!(a, b);
    assert_eq!((a.folds, a.repetitions), (10, 10));
    assert!(a.indicators.iter().all(|i| i.q2_predict.is_some()));
}

#[test]
fn ipma_matches_csem() {
    let g = golden();
    for (case, scale) in [("ipma_scale", Some([1.0, 10.0])), ("ipma_observed", None)] {
        let opts = Options {
            ipma: Some(Ipma {
                target: "LOY".into(),
                scale,
            }),
            ..Default::default()
        };
        let r = run("ecsi_synth.csv", "ecsi.json", &opts);
        let ip = r.ipma.as_ref().unwrap();
        let mut c = Check::new(case);
        assert_eq!(ip.constructs.len(), 6);
        for con in &ip.constructs {
            c.near(
                &format!("importance {}", con.name),
                con.importance,
                g[case]["importance"][&con.name].as_f64(),
                TOL,
            );
            c.near(
                &format!("performance {}", con.name),
                con.performance,
                g[case]["performance"][&con.name].as_f64(),
                TOL,
            );
        }
        c.near(
            "target performance",
            ip.target_performance,
            g[case]["performance"]["LOY"].as_f64(),
            TOL,
        );
        for i in &ip.indicators {
            c.near(
                &format!("importance {}", i.indicator),
                i.importance,
                g[case]["indicator_importance"][&i.indicator].as_f64(),
                TOL,
            );
            c.near(
                &format!("performance {}", i.indicator),
                i.performance,
                g[case]["indicator_performance"][&i.indicator].as_f64(),
                TOL,
            );
        }
        c.done();
    }
}

#[test]
fn multigroup_and_micom_match_seminr() {
    let g = golden();
    let opts = Options {
        mga: Some(Mga {
            group: "G".into(),
            permutations: 200,
            bootstrap: 200,
            ..Default::default()
        }),
        ..Default::default()
    };
    let r = run("moderation.csv", "mga.json", &opts);
    let m = r.mga.as_ref().unwrap();
    assert_eq!(m.groups.len(), 2);
    let mut c = Check::new("mga");
    for grp in &m.groups {
        let want = &g["mga"]["groups"][&grp.label];
        assert_eq!(grp.n as u64, want["n"].as_u64().unwrap());
        for p in want["paths"].as_array().unwrap() {
            let mine = grp
                .paths
                .iter()
                .find(|x| x.from == p["from"] && x.to == p["to"])
                .and_then(|x| x.coefficient);
            c.near(
                &format!("group {} path", grp.label),
                mine,
                p["value"].as_f64(),
                TOL,
            );
        }
        for r2 in &grp.r2 {
            c.near(
                &format!("group {} R² {}", grp.label, r2.construct),
                r2.r2,
                want["r2"][&r2.construct].as_f64(),
                TOL,
            );
        }
    }
    let cmp = &m.comparisons[0];
    assert_eq!((cmp.a.as_str(), cmp.b.as_str()), ("1", "2"));
    for p in &cmp.paths {
        for v in [p.p_permutation, p.p_henseler, p.p_parametric, p.p_welch] {
            let v = v.expect("a p value");
            assert!((0.0..=1.0).contains(&v), "{p:?}");
        }
        c.near(
            "difference",
            p.diff,
            Some(p.a.unwrap() - p.b.unwrap()),
            1e-12,
        );
    }
    let micom = cmp.micom.as_ref().unwrap();
    assert!(micom.configural);
    for mc in &micom.constructs {
        let want = &g["mga"]["micom"][&mc.name];
        c.near(&format!("c {}", mc.name), mc.c, want["c"].as_f64(), TOL);
        c.near(
            &format!("mean {}", mc.name),
            mc.mean_diff,
            want["mean_diff"].as_f64(),
            TOL,
        );
        c.near(
            &format!("var {}", mc.name),
            mc.var_diff,
            want["var_diff"].as_f64(),
            TOL,
        );
        assert!(mc.c_quantile.is_some() && mc.mean_ci[0].is_some() && mc.var_ci[1].is_some());
    }
    c.done();
    // Seeded: the same numbers again.
    let again = run("moderation.csv", "mga.json", &opts);
    assert_eq!(again.mga, r.mga);
}

#[test]
fn bootstrap_runs_stage_one_again_and_types_mediation() {
    let opts = Options {
        bootstrap: Some(Bootstrap {
            samples: 120,
            ..Default::default()
        }),
        ..Default::default()
    };
    let r = run("moderation.csv", "moderation.json", &opts);
    let b = r.bootstrap.as_ref().unwrap();
    assert_eq!(b.failed, 0);
    let e = b
        .paths
        .iter()
        .find(|e| e.from.as_deref() == Some("X x M"))
        .unwrap();
    assert!(e.se.unwrap() > 0.0 && e.ci_bca.is_some());

    let r = run(
        "mediation.csv",
        "mediation.json",
        &Options {
            missing: kantor_pls::Missing::Mean,
            ..opts.clone()
        },
    );
    assert_eq!(r.mediation.len(), 1);
    let m = &r.mediation[0];
    assert_eq!(m.path, vec!["X", "M", "Y"]);
    let sig = |ci: [Option<f64>; 2]| ci[0].unwrap() > 0.0 || ci[1].unwrap() < 0.0;
    let want = match (sig(m.indirect.ci), sig(m.direct.as_ref().unwrap().ci)) {
        (true, true) => MediationKind::ComplementaryPartial,
        (true, false) => MediationKind::Full,
        (false, true) => MediationKind::DirectOnly,
        (false, false) => MediationKind::NoEffect,
    };
    assert_eq!(m.kind, want);
    assert!((m.vaf.unwrap() - m.indirect.original.unwrap() / m.total.unwrap()).abs() < 1e-12);

    let r = run("hoc.csv", "hoc_embedded.json", &opts);
    let h = &r.higher_order[0];
    assert!(
        h.dimensions
            .iter()
            .all(|d| d.estimate.as_ref().is_some_and(|e| e.se.is_some()))
    );
}

#[test]
fn check_reads_round_two_models() {
    for (d, m) in [
        ("moderation.csv", "moderation.json"),
        ("moderation.csv", "moderation_pi.json"),
        ("hoc.csv", "hoc_repeated.json"),
        ("hoc.csv", "hoc_embedded.json"),
        ("hoc.csv", "hoc_disjoint.json"),
    ] {
        let f = check(&data(d), &model(m), &Options::default());
        assert!(f.iter().all(|f| f.level != Level::Error), "{m}: {f:?}");
        assert!(
            f.iter().all(|f| f.check != "shared_indicator"),
            "{m}: {f:?}"
        );
    }
    let opts = Options {
        mga: Some(Mga {
            group: "nope".into(),
            ..Default::default()
        }),
        ipma: Some(Ipma {
            target: "X".into(),
            scale: None,
        }),
        ..Default::default()
    };
    let f = check(&data("moderation.csv"), &model("mga.json"), &opts);
    assert!(f.iter().any(|f| f.check == "mga_group_column"));
    assert!(f.iter().any(|f| f.check == "ipma_target"));
    // A malformed interaction term.
    let mut bad = model("moderation.json");
    bad.constructs[3].interaction.as_mut().unwrap().of[1] = "Nope".into();
    let f = check(&data("moderation.csv"), &bad, &Options::default());
    assert_eq!(f[0].check, "interaction_unknown");
}

#[test]
fn round_two_models_round_trip_as_json() {
    for m in [
        "moderation.json",
        "moderation_pi.json",
        "hoc_embedded.json",
        "hoc_disjoint.json",
        "hoc_formative.json",
    ] {
        let a = model(m);
        let text = serde_json::to_string(&a).unwrap();
        let b: Model = serde_json::from_str(&text).unwrap();
        assert_eq!(a, b);
    }
}

/// SmartPLS 4's moderation example (Hair et al.'s primer, the corporate
/// reputation extended model with switching costs moderating CUSA → CUSL,
/// two-stage): the interaction's path is −0.071 (openpls-engine validation
/// supplement, note 8). Needs KANTOR_PLS_SMARTPLS (see goldens.rs).
#[test]
fn smartpls_moderation_example() {
    let Ok(root) = std::env::var("KANTOR_PLS_SMARTPLS") else {
        eprintln!("skipping: KANTOR_PLS_SMARTPLS not set");
        return;
    };
    let d = read_table(&Path::new(&root).join("datasets/corporate-reputation/data.txt"));
    let m: Model = serde_json::from_value(serde_json::json!({
        "constructs": [
            {"name": "QUAL", "indicators": ["qual_1","qual_2","qual_3","qual_4","qual_5","qual_6","qual_7","qual_8"], "type": "composite"},
            {"name": "PERF", "indicators": ["perf_1","perf_2","perf_3","perf_4","perf_5"], "type": "composite"},
            {"name": "CSOR", "indicators": ["csor_1","csor_2","csor_3","csor_4","csor_5"], "type": "composite"},
            {"name": "ATTR", "indicators": ["attr_1","attr_2","attr_3"], "type": "composite"},
            {"name": "COMP", "indicators": ["comp_1","comp_2","comp_3"]},
            {"name": "LIKE", "indicators": ["like_1","like_2","like_3"]},
            {"name": "CUSA", "indicators": ["cusa"]},
            {"name": "SC", "indicators": ["switch_1","switch_2","switch_3","switch_4"]},
            {"name": "CUSL", "indicators": ["cusl_1","cusl_2","cusl_3"]},
            {"name": "CUSA x SC", "interaction": {"of": ["CUSA", "SC"]}}
        ],
        "paths": [
            {"from": ["QUAL","PERF","CSOR","ATTR"], "to": ["COMP","LIKE"]},
            {"from": ["COMP","LIKE"], "to": ["CUSA","CUSL"]},
            {"from": ["CUSA","SC","CUSA x SC"], "to": "CUSL"}
        ]
    }))
    .unwrap();
    let opts = Options {
        missing: kantor_pls::Missing::Mean,
        missing_value: Some(-99.0),
        max_iterations: 3000,
        ..Default::default()
    };
    let r = estimate(&d, &m, &opts).unwrap();
    assert_eq!(r.n, 344);
    let b = r
        .path("CUSA x SC", "CUSL")
        .and_then(|p| p.coefficient)
        .unwrap();
    assert!((b - -0.071).abs() <= 0.0005, "interaction {b}");
}
