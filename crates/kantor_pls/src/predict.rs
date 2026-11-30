//! PLSpredict (Shmueli et al. 2016, 2019): k-fold cross-validated
//! predictions of the endogenous constructs' indicators, compared with a
//! linear regression benchmark (LM) and the training mean (Q²predict).
//!
//! Each training sample is estimated with PLS (PLSc isn't used for
//! prediction, as in SmartPLS); a holdout case's indicators are
//! standardized with the training means and standard deviations, the
//! exogenous construct scores formed with the training weights and carried
//! through the model (earliest antecedents) or a construct's direct
//! antecedents' scores used (Danks 2021), and the indicators predicted with
//! the training loadings. With repetitions, each case's predictions are
//! averaged over the repetitions (as seminr does) before the errors are
//! summarised. Leave-one-out (folds = 0 or the number of cases) has no
//! randomness, so it matches seminr exactly.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use serde::Serialize;

use crate::Error;
use crate::bootstrap::{Progress, Tick, below, map_range};
use crate::core;
use crate::data::Moments;
use crate::linalg::Mat;
use crate::model::{Algorithm, Options, Predict, PredictApproach};
use crate::spec::Spec;

/// One endogenous indicator's out-of-sample errors.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PredictIndicator {
    pub construct: String,
    pub indicator: String,
    /// 1 − SSE(PLS) / SSE(training mean): above 0, PLS beats the naive
    /// mean.
    pub q2_predict: Option<f64>,
    pub pls_rmse: Option<f64>,
    pub pls_mae: Option<f64>,
    pub lm_rmse: Option<f64>,
    pub lm_mae: Option<f64>,
}

/// One endogenous construct's out-of-sample errors (standardized scores;
/// the full sample's scores are the actual values).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PredictConstruct {
    pub name: String,
    pub q2_predict: Option<f64>,
    pub rmse: Option<f64>,
    pub mae: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PredictResults {
    /// Folds used (the number of cases for leave-one-out).
    pub folds: usize,
    pub repetitions: usize,
    pub seed: u64,
    pub approach: PredictApproach,
    pub indicators: Vec<PredictIndicator>,
    pub constructs: Vec<PredictConstruct>,
    /// Training samples that couldn't be estimated (their cases left out).
    pub failed: usize,
}

fn opt(x: f64) -> Option<f64> {
    x.is_finite().then_some(x)
}

/// What one fold predicts for its holdout rows.
struct FoldOut {
    rows: Vec<usize>,
    /// Per holdout row: PLS, LM and naive predictions of the endogenous
    /// indicators, then predicted and naive scores of the endogenous
    /// constructs.
    pls: Vec<Vec<f64>>,
    lm: Vec<Vec<f64>>,
    naive: Vec<Vec<f64>>,
    eta: Vec<Vec<f64>>,
    eta_naive: Vec<f64>,
}

/// Weighted means and covariances (n − 1) of the rows counted `mask`.
fn moments(x: &[f64], p: usize, mask: &[u32]) -> (Vec<f64>, Mat) {
    let m = Moments::of(x, p, Some(mask));
    let n = m.n;
    let mean: Vec<f64> = m.sum.iter().map(|s| s / n).collect();
    let cov = Mat::from_fn(p, p, |i, j| {
        (m.cross[i * p + j] - n * mean[i] * mean[j]) / (n - 1.0)
    });
    (mean, cov)
}

pub(crate) fn run(
    spec: &Spec,
    x: &[f64],
    set: &Predict,
    opts: &Options,
    progress: Option<&Progress>,
) -> Result<PredictResults, Error> {
    let (p, k) = (spec.p(), spec.k());
    let n = x.len() / p.max(1);
    let endo: Vec<usize> = (0..k).filter(|&j| !spec.preds[j].is_empty()).collect();
    if endo.is_empty() {
        return Err(Error::Model(
            "PLSpredict needs at least one endogenous construct".into(),
        ));
    }
    let exo: Vec<usize> = (0..k).filter(|&j| spec.preds[j].is_empty()).collect();
    let items: Vec<usize> = (0..p)
        .filter(|&i| !spec.preds[spec.ind_block[i]].is_empty())
        .collect();
    let loo = set.folds == 0 || set.folds >= n;
    let folds = if loo { n } else { set.folds.max(2) };
    let reps = if loo { 1 } else { set.repetitions.max(1) };
    if n < 2 * folds.min(5) {
        return Err(Error::Data(format!(
            "{n} cases are too few for {folds}-fold cross-validation"
        )));
    }
    let mut o = opts.clone();
    o.algorithm = Algorithm::Pls;
    o.bootstrap = None;

    // The full sample's construct scores: the actual values at the
    // construct level.
    let ones = vec![1u32; n];
    let (mean_all, cov_all) = moments(x, p, &ones);
    let sd_all: Vec<f64> = (0..p).map(|i| cov_all[(i, i)].sqrt()).collect();
    let s_all = Mat::from_fn(p, p, |i, j| cov_all[(i, j)] / (sd_all[i] * sd_all[j]));
    let full = core::estimate(&s_all, spec, &o)?;
    let mut actual_eta = vec![0.0; n * k];
    for r in 0..n {
        for i in 0..p {
            actual_eta[r * k + spec.ind_block[i]] +=
                full.w[i] * (x[r * p + i] - mean_all[i]) / sd_all[i];
        }
    }

    // The predictors of each endogenous construct's LM benchmark.
    let lm_preds: Vec<Vec<usize>> = endo
        .iter()
        .map(|&j| {
            let from: Vec<usize> = match set.approach {
                PredictApproach::Earliest => exo.clone(),
                PredictApproach::Direct => spec.preds[j].clone(),
            };
            (0..p)
                .filter(|&i| from.contains(&spec.ind_block[i]))
                .collect()
        })
        .collect();

    if let Some(pr) = progress {
        pr.start(reps * folds);
    }
    let stopped = || progress.is_some_and(Progress::is_cancelled);
    let tick = || {
        if let Some(pr) = progress {
            pr.step();
        }
    };
    let outs: Vec<Option<FoldOut>> = map_range(reps * folds, |task| {
        if stopped() {
            return None;
        }
        let _done = Tick(&tick);
        let (rep, f) = (task / folds, task % folds);
        let mut order: Vec<usize> = (0..n).collect();
        if !loo {
            let mut rng = ChaCha8Rng::seed_from_u64(set.seed);
            rng.set_stream(rep as u64);
            for i in (1..n).rev() {
                let j = below(&mut rng, i + 1);
                order.swap(i, j);
            }
        }
        let test: Vec<usize> = order[f * n / folds..(f + 1) * n / folds].to_vec();
        let mut mask = vec![1u32; n];
        for &r in &test {
            mask[r] = 0;
        }
        let (mean, cov) = moments(x, p, &mask);
        let sd: Vec<f64> = (0..p).map(|i| cov[(i, i)].sqrt()).collect();
        if sd.iter().any(|s| !(s.is_finite() && *s > 0.0)) {
            return None;
        }
        let s = Mat::from_fn(p, p, |i, j| {
            if i == j {
                1.0
            } else {
                cov[(i, j)] / (sd[i] * sd[j])
            }
        });
        let c = core::estimate(&s, spec, &o).ok()?;
        let total = core::total_effects(&c.beta);
        // LM coefficients per endogenous construct (on its items).
        let lm: Vec<Option<Mat>> = endo
            .iter()
            .zip(&lm_preds)
            .map(|(&j, pr)| {
                let ys: Vec<usize> = spec.blocks[j].clone();
                cov.select(pr, pr).solve(&cov.select(pr, &ys))
            })
            .collect();
        let train_n = (n - test.len()) as f64;
        let eta_naive: Vec<f64> = endo
            .iter()
            .map(|&j| {
                (0..n)
                    .filter(|&r| mask[r] == 1)
                    .map(|r| actual_eta[r * k + j])
                    .sum::<f64>()
                    / train_n
            })
            .collect();
        let mut out = FoldOut {
            rows: test.clone(),
            pls: Vec::new(),
            lm: Vec::new(),
            naive: Vec::new(),
            eta: Vec::new(),
            eta_naive,
        };
        for &r in &test {
            let z: Vec<f64> = (0..p).map(|i| (x[r * p + i] - mean[i]) / sd[i]).collect();
            let mut score = vec![0.0; k];
            for i in 0..p {
                score[spec.ind_block[i]] += c.w[i] * z[i];
            }
            let mut eta = vec![0.0; k];
            for &j in &endo {
                eta[j] = match set.approach {
                    PredictApproach::Earliest => {
                        exo.iter().map(|&e| total[(e, j)] * score[e]).sum()
                    }
                    PredictApproach::Direct => spec.preds[j]
                        .iter()
                        .map(|&l| c.beta[(l, j)] * score[l])
                        .sum(),
                };
            }
            out.pls.push(
                items
                    .iter()
                    .map(|&i| mean[i] + sd[i] * c.loadings[i] * eta[spec.ind_block[i]])
                    .collect(),
            );
            out.naive.push(items.iter().map(|&i| mean[i]).collect());
            out.lm.push(
                items
                    .iter()
                    .map(|&i| {
                        let j = spec.ind_block[i];
                        let e = endo.iter().position(|&c| c == j).unwrap_or(0);
                        let Some(b) = &lm[e] else { return f64::NAN };
                        let col = spec.blocks[j].iter().position(|&y| y == i).unwrap_or(0);
                        mean[i]
                            + lm_preds[e]
                                .iter()
                                .enumerate()
                                .map(|(t, &v)| b[(t, col)] * (x[r * p + v] - mean[v]))
                                .sum::<f64>()
                    })
                    .collect(),
            );
            out.eta.push(endo.iter().map(|&j| eta[j]).collect());
        }
        Some(out)
    });
    if stopped() {
        return Err(Error::Cancelled);
    }
    let failed = outs.iter().filter(|o| o.is_none()).count();
    // Average each case's predictions over the repetitions.
    let ni = items.len();
    let ne = endo.len();
    let mut count = vec![0.0; n];
    let mut pls = vec![0.0; n * ni];
    let mut lm = vec![0.0; n * ni];
    let mut naive = vec![0.0; n * ni];
    let mut eta = vec![0.0; n * ne];
    let mut eta_naive = vec![0.0; n * ne];
    for o in outs.iter().flatten() {
        for (t, &r) in o.rows.iter().enumerate() {
            count[r] += 1.0;
            for a in 0..ni {
                pls[r * ni + a] += o.pls[t][a];
                lm[r * ni + a] += o.lm[t][a];
                naive[r * ni + a] += o.naive[t][a];
            }
            for e in 0..ne {
                eta[r * ne + e] += o.eta[t][e];
                eta_naive[r * ne + e] += o.eta_naive[e];
            }
        }
    }
    let rows: Vec<usize> = (0..n).filter(|&r| count[r] > 0.0).collect();
    let m = rows.len() as f64;
    let indicators = items
        .iter()
        .enumerate()
        .map(|(a, &i)| {
            let (mut sse, mut sae, mut lsse, mut lsae, mut nsse) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for &r in &rows {
                let y = x[r * p + i];
                let c = count[r];
                let e = y - pls[r * ni + a] / c;
                let l = y - lm[r * ni + a] / c;
                let b = y - naive[r * ni + a] / c;
                sse += e * e;
                sae += e.abs();
                lsse += l * l;
                lsae += l.abs();
                nsse += b * b;
            }
            PredictIndicator {
                construct: spec.names[spec.ind_block[i]].clone(),
                indicator: spec.ind_names[i].clone(),
                q2_predict: opt(1.0 - sse / nsse),
                pls_rmse: opt((sse / m).sqrt()),
                pls_mae: opt(sae / m),
                lm_rmse: opt((lsse / m).sqrt()),
                lm_mae: opt(lsae / m),
            }
        })
        .collect();
    let constructs = endo
        .iter()
        .enumerate()
        .map(|(e, &j)| {
            let (mut sse, mut sae, mut nsse) = (0.0, 0.0, 0.0);
            for &r in &rows {
                let y = actual_eta[r * k + j];
                let c = count[r];
                let d = y - eta[r * ne + e] / c;
                let b = y - eta_naive[r * ne + e] / c;
                sse += d * d;
                sae += d.abs();
                nsse += b * b;
            }
            PredictConstruct {
                name: spec.names[j].clone(),
                q2_predict: opt(1.0 - sse / nsse),
                rmse: opt((sse / m).sqrt()),
                mae: opt(sae / m),
            }
        })
        .collect();
    Ok(PredictResults {
        folds,
        repetitions: reps,
        seed: set.seed,
        approach: set.approach,
        indicators,
        constructs,
        failed,
    })
}
