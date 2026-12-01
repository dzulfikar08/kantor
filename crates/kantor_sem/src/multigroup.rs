//! Multigroup CB-SEM: the model in each group of a grouping column (with
//! a mean structure, as lavaan), and measurement invariance by nested
//! models compared by Δchi², Δdf and ΔCFI: configural, metric (equal
//! loadings), scalar (and equal intercepts; the construct means free in
//! every group but the first), strict (and equal error variances), each
//! against the one before (lavaan's `measurementInvariance` sequence),
//! and structural (equal loadings and paths) against metric. With MLM or
//! MLR every step is scaled too and compared by the scaled difference
//! (Satorra & Bentler 2001, lavaan's `lavTestLRT`); the groups' standard
//! errors are robust ones. The rest of the report is the pooled sample's.

use kantor_pls::{Data, Missing, Model, Progress, SemEstimator, SemOptions};

use crate::Error;
use crate::estimate::{
    acov, derive, effective_options, estimates_of, input, reported_cells, sample,
};
use crate::fiml;
use crate::fit;
use crate::linalg::Mat;
use crate::ml::{self, Sample, State};
use crate::results::{Estimate, GroupResult, InvarianceStep, Multigroup, SemResults, StepRobust};
use crate::robust;
use crate::spec::{Kind, Spec};

pub fn estimate(
    data: &Data,
    model: &Model,
    opts: &SemOptions,
    column: &str,
    progress: Option<&Progress>,
) -> Result<SemResults, Error> {
    let pooled_opts = SemOptions {
        group: None,
        groups: Vec::new(),
        ..opts.clone()
    };
    if opts.effective_estimator() == SemEstimator::Wlsmv {
        let pooled = crate::wlsmv::estimate(data, model, &pooled_opts)?;
        return crate::wlsmv_mg::estimate(data, model, opts, column, pooled);
    }
    let col = data
        .column(column)
        .ok_or_else(|| Error::Model(format!("the group column {column} is not in the data")))?;
    let mut r = crate::estimate::estimate_with(data, model, &pooled_opts, progress)?;

    let eopts = effective_options(&pooled_opts)?;
    let fiml_on = eopts.missing == Missing::Fiml;
    let spec1 = Spec::new(model, &eopts, 1)?;
    let p = spec1.p();
    // The cases (complete rows, or FIML's) and their data rows.
    let (cases, rows): (Vec<ml::Case>, Vec<usize>) = if fiml_on {
        let pr = fiml::prepare(data, &spec1.ind, &eopts)?;
        (pr.cases, pr.kept)
    } else {
        let inp = input(data, &spec1.ind, &eopts)?;
        (inp.cases, inp.x_rows)
    };
    // Groups in order of first appearance; rows without a group left out.
    let mut values: Vec<f64> = Vec::new();
    for &row in &rows {
        let v = data.get(row, col);
        if v.is_finite() && !values.contains(&v) {
            values.push(v);
        }
    }
    let label = |v: f64| data.label(col, v);
    if !opts.groups.is_empty() {
        values.retain(|&v| opts.groups.iter().any(|g| g.trim() == label(v).trim()));
    }
    if values.len() < 2 {
        return Err(Error::Data(format!(
            "{column} needs at least two groups with cases"
        )));
    }
    if values.len() > 12 {
        return Err(Error::Data(format!(
            "{column} has {} groups: multigroup analysis compares up to 12",
            values.len()
        )));
    }
    let mut samples: Vec<Sample> = Vec::new();
    let mut sizes = Vec::new();
    let mut group_cases: Vec<Vec<ml::Case>> = Vec::new();
    let mut baseline = 0.0;
    for &v in &values {
        let gc: Vec<ml::Case> = cases
            .iter()
            .zip(&rows)
            .filter(|&(_, &row)| data.get(row, col) == v)
            .map(|(c, _)| c.clone())
            .collect();
        if gc.len() <= p {
            return Err(Error::Data(format!(
                "group {} has {} cases for {p} indicators: too few to estimate the model in it",
                label(v),
                gc.len()
            )));
        }
        let in_group = |e: Error| match e {
            Error::Data(m) => Error::Data(format!("group {}: {m}", label(v))),
            e => e,
        };
        let s = if fiml_on {
            let s = fiml::sample(&gc, &spec1.ind).map_err(in_group)?;
            baseline += s.n * fiml::baseline_f(&s, &gc, p);
            s
        } else {
            let gx: Vec<f64> = gc.iter().flat_map(|c| c.x.iter().copied()).collect();
            sample(&gx, gc.len(), p, eopts.likelihood).map_err(in_group)?
        };
        samples.push(s);
        sizes.push(gc.len());
        group_cases.push(gc);
    }
    let g = values.len();
    let nobs: usize = sizes.iter().sum();
    let max_iter = eopts.max_iterations.max(1);
    let extra = fit::Extra {
        means: true,
        baseline_chi2: fiml_on.then_some(baseline),
        no_gfi: fiml_on,
    };

    let est = eopts.effective_estimator();
    // MLR: each group's saturated and independence models (the same for
    // every step).
    let ind = &spec1.ind;
    let h1_models: Vec<(Spec, Vec<f64>, Spec, Vec<f64>)> = if est == SemEstimator::Mlr {
        samples
            .iter()
            .zip(&group_cases)
            .map(|(s, gc)| {
                let sat = Spec::saturated(ind, true);
                let st = fiml::saturated_theta(&sat, &s.s, &s.mean);
                let base = Spec::independence(ind, true);
                let bt = fiml::independence_theta(&base, gc, p);
                (sat, st, base, bt)
            })
            .collect()
    } else {
        Vec::new()
    };
    let complete: Vec<Vec<f64>> = group_cases
        .iter()
        .map(|gc| gc.iter().flat_map(|c| c.x.iter().copied()).collect())
        .collect();
    let robust_of =
        |spec: &Spec, st: &State, theta: &[f64]| -> Option<(f64, f64, Mat, &'static str)> {
            match est {
                SemEstimator::Mlm if p <= 60 => {
                    let gs: Vec<(&[f64], usize)> = complete
                        .iter()
                        .zip(&sizes)
                        .map(|(x, &n)| (x.as_slice(), n))
                        .collect();
                    robust::satorra_bentler(spec, st, &gs)
                        .map(|r| (r.c, r.c_baseline, r.acov, "satorra_bentler"))
                }
                SemEstimator::Mlr if p <= 40 => {
                    let cs: Vec<&[ml::Case]> = group_cases.iter().map(Vec::as_slice).collect();
                    let h1: Vec<robust::H1> = h1_models
                        .iter()
                        .map(|(sat, st, base, bt)| robust::H1 {
                            sat: (sat, st),
                            base: (base, bt),
                        })
                        .collect();
                    robust::yuan_bentler(spec, &samples, theta, &cs, &h1)
                        .map(|r| (r.c, r.c_baseline, r.acov, "yuan_bentler"))
                }
                _ => None,
            }
        };
    let plain_se = |ac: &Option<Mat>, q: usize| -> Vec<f64> {
        (0..q)
            .map(|k| ac.as_ref().map_or(f64::NAN, |a| a[(k, k)].max(0.0).sqrt()))
            .collect()
    };

    type Equal = fn(Kind) -> bool;
    // (name, compared with, equal cells, construct means free).
    let models: [(&str, &str, Equal, bool); 5] = [
        ("configural", "", |_| false, false),
        (
            "metric",
            "configural",
            |k| matches!(k, Kind::Load(..)),
            false,
        ),
        (
            "scalar",
            "metric",
            |k| matches!(k, Kind::Load(..) | Kind::Nu(_)),
            true,
        ),
        (
            "strict",
            "scalar",
            |k| {
                matches!(k, Kind::Load(..) | Kind::Nu(_))
                    || matches!(k, Kind::Theta(a, b) if a == b)
            },
            true,
        ),
        (
            "structural",
            "metric",
            |k| matches!(k, Kind::Load(..) | Kind::Beta(..)),
            false,
        ),
    ];
    let mut steps: Vec<InvarianceStep> = Vec::new();
    let mut configural = None;
    let mut latent: Vec<Vec<Estimate>> = vec![Vec::new(); g];
    for (name, against, equal, free_means) in models {
        if name == "structural" && model.paths.is_empty() {
            continue;
        }
        let mut spec = Spec::new(model, &eopts, g)?;
        spec.equal_across_groups(equal);
        if free_means {
            spec.free_construct_means();
        }
        let fitted = match crate::estimate::fit_model(&spec, &samples, max_iter) {
            Ok(f) => f,
            // A later step that can't be estimated doesn't stop the others.
            Err(_) if name != "configural" => continue,
            Err(e) => return Err(e),
        };
        let st = State::new(&spec, &samples, &fitted.theta)
            .ok_or_else(|| Error::Estimation("the solution is not admissible".into()))?;
        let sigmas: Vec<_> = st.implied.iter().map(|i| i.sigma.clone()).collect();
        let f = fit::compute(&samples, &sigmas, fitted.f, spec.q(), nobs, &extra);
        let rob = robust_of(&spec, &st, &fitted.theta);
        let prev = steps.iter().find(|s| s.model == against);
        let step_robust = rob.as_ref().map(|(c, cb, _, method)| {
            let sc = crate::estimate::scaled(&f, *c, *cb, method, g);
            let (dchi, dp) = match prev.and_then(|pr| pr.robust.as_ref().map(|r| (pr, r))) {
                Some((pr, pr_rob)) => {
                    let (t, _, pv, _) =
                        robust::sb2001(f.chi2, f.df, *c, pr.chi2, pr.df, pr_rob.scaling);
                    (t, pv)
                }
                None => (f64::NAN, f64::NAN),
            };
            StepRobust {
                method: (*method).to_owned(),
                chi2: sc.chi2,
                scaling: *c,
                p: sc.p,
                cfi: sc.cfi,
                tli: sc.tli,
                rmsea: sc.rmsea,
                test: "satorra_bentler_2001".into(),
                delta_chi2: dchi,
                delta_p: dp,
            }
        });
        let (dchi, ddf, dp, dcfi) = match prev {
            Some(prev) => {
                let dc = f.chi2 - prev.chi2;
                let dd = f.df - prev.df;
                (
                    dc,
                    dd,
                    if dd > 0 {
                        kantor_stats::dist::chi2_upper(dc.max(0.0), dd as f64)
                    } else {
                        f64::NAN
                    },
                    f.cfi - prev.cfi,
                )
            }
            None => (f64::NAN, 0, f64::NAN, f64::NAN),
        };
        steps.push(InvarianceStep {
            model: name.to_owned(),
            against: if prev.is_some() {
                against.to_owned()
            } else {
                String::new()
            },
            chi2: f.chi2,
            df: f.df,
            p: f.p,
            cfi: f.cfi,
            tli: f.tli,
            rmsea: f.rmsea,
            srmr: f.srmr,
            delta_chi2: dchi,
            delta_df: ddf,
            delta_p: dp,
            delta_cfi: dcfi,
            robust: step_robust,
        });
        if name == "scalar" {
            let (ac, _) = acov(&spec, &samples, &st, &fitted.theta, fiml_on);
            let se = plain_se(&ac, spec.q());
            for (gi, out) in latent.iter_mut().enumerate() {
                let cells: Vec<(Kind, bool)> =
                    (0..spec.m()).map(|k| (Kind::Alpha(k), gi > 0)).collect();
                let mats = &st.mats[gi];
                let std = derive(&spec, mats, &cells)
                    .map_or_else(|| vec![f64::NAN; cells.len()], |d| d.std);
                *out = estimates_of(
                    &spec,
                    mats,
                    &cells,
                    &std,
                    &se,
                    rob.as_ref().map(|r| &r.2),
                    gi,
                );
                mlr_se(out, est);
            }
        }
        if name == "configural" {
            configural = Some((spec, st, fitted.theta, rob));
        }
    }

    let (spec, st, theta, rob) = configural.expect("the configural model was fitted");
    let (ac, _) = acov(&spec, &samples, &st, &theta, fiml_on);
    let se = plain_se(&ac, spec.q());
    let groups = (0..g)
        .map(|gi| {
            let cells = reported_cells(&spec, gi);
            let mats = &st.mats[gi];
            let std =
                derive(&spec, mats, &cells).map_or_else(|| vec![f64::NAN; cells.len()], |d| d.std);
            let mut estimates = estimates_of(
                &spec,
                mats,
                &cells,
                &std,
                &se,
                rob.as_ref().map(|r| &r.2),
                gi,
            );
            mlr_se(&mut estimates, est);
            GroupResult {
                name: label(values[gi]),
                n: sizes[gi],
                estimates,
                latent_means: std::mem::take(&mut latent[gi]),
            }
        })
        .collect();
    r.multigroup = Some(Multigroup {
        column: column.to_owned(),
        groups,
        steps,
    });
    Ok(r)
}

/// MLR reports the robust standard errors (lavaan, Mplus).
pub(crate) fn mlr_se(estimates: &mut [Estimate], est: SemEstimator) {
    if est != SemEstimator::Mlr {
        return;
    }
    for e in estimates {
        if let Some(rs) = e.robust_se {
            e.se = rs;
            e.cr = e.estimate / rs;
            e.p = kantor_stats::dist::normal_two_tailed(e.cr);
        }
    }
}
