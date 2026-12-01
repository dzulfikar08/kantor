//! FIMIX-PLS (Hahn et al. 2002; Sarstedt, Becker, Ringle & Schwaiger
//! 2011): finite mixture regression of the structural model on the PLS
//! construct scores, to find unobserved segments.
//!
//! Each endogenous construct j is regressed on its predecessors in every
//! segment s (coefficients b_js, residual variance ψ_js, no intercept: the
//! scores are standardized); a case's likelihood in s is the product of
//! the normal densities of its residuals, and the segments' shares ρ_s mix
//! them. The EM algorithm alternates posteriors (E) and weighted least
//! squares (M) until the log-likelihood changes by less than `stop`. The
//! first start splits the cases in turn (case i to segment i mod K); the
//! others start from random posteriors (seeded, one ChaCha stream each);
//! the best log-likelihood is kept.
//!
//! Fit for 1..K segments: AIC, AIC3, AIC4, BIC, CAIC, HQ, MDL5 with
//! N_K = (K − 1) + K·R + K·Q free parameters (R path coefficients, Q
//! endogenous constructs), and the entropy EN.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};
use serde::Serialize;

use crate::Error;
use crate::bootstrap::{Progress, Tick, map_range};
use crate::linalg::Mat;
use crate::mga::{GroupPath, GroupR2};
use crate::model::Fimix;
use crate::spec::Spec;

/// One segment of a solution.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FimixSegment {
    /// ρ: the segment's share of the cases.
    pub size: f64,
    /// Cases whose highest posterior is this segment's.
    pub cases: usize,
    pub paths: Vec<GroupPath>,
    pub r2: Vec<GroupR2>,
}

/// The best solution with `segments` segments.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FimixSolution {
    pub segments: usize,
    pub ln_l: Option<f64>,
    pub aic: Option<f64>,
    pub aic3: Option<f64>,
    pub aic4: Option<f64>,
    pub bic: Option<f64>,
    pub caic: Option<f64>,
    pub hq: Option<f64>,
    pub mdl5: Option<f64>,
    /// Normed entropy (1: perfectly separated; none for one segment).
    pub en: Option<f64>,
    pub iterations: usize,
    pub converged: bool,
    /// Largest first.
    pub detail: Vec<FimixSegment>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FimixResults {
    pub starts: usize,
    pub seed: u64,
    /// 1, 2, … segments.
    pub solutions: Vec<FimixSolution>,
    /// Starts that ended degenerate (a segment emptied) and were left out.
    pub failed: usize,
}

fn opt(x: f64) -> Option<f64> {
    x.is_finite().then_some(x)
}

/// The regressions: each endogenous construct with its predecessors.
struct Regs {
    /// (j, predecessors)
    eqs: Vec<(usize, Vec<usize>)>,
}

/// An EM run's end: (ln L, posteriors n × K, b per (eq, seg), ψ, iterations,
/// converged).
struct Fit {
    ln_l: f64,
    post: Vec<f64>,
    b: Vec<Vec<f64>>,
    psi: Vec<f64>,
    iterations: usize,
    converged: bool,
}

/// One EM run from the posteriors `post` (n × K).
fn em(y: &[f64], k: usize, regs: &Regs, kk: usize, mut post: Vec<f64>, set: &Fimix) -> Option<Fit> {
    let n = y.len() / k;
    let ne = regs.eqs.len();
    let mut b = vec![Vec::new(); ne * kk];
    let mut psi = vec![1.0; ne * kk];
    let mut rho = vec![1.0 / kk as f64; kk];
    let mut last = f64::NEG_INFINITY;
    let max = set.max_iterations.max(1);
    let ln2pi = (2.0 * std::f64::consts::PI).ln();
    for it in 1..=max {
        // M step.
        for s in 0..kk {
            let ws: f64 = (0..n).map(|i| post[i * kk + s]).sum();
            if ws < 1e-8 {
                return None;
            }
            rho[s] = ws / n as f64;
            for (e, (j, pr)) in regs.eqs.iter().enumerate() {
                let m = pr.len();
                let xtx = Mat::from_fn(m, m, |a, c| {
                    (0..n)
                        .map(|i| post[i * kk + s] * y[i * k + pr[a]] * y[i * k + pr[c]])
                        .sum()
                });
                let xty = Mat::from_fn(m, 1, |a, _| {
                    (0..n)
                        .map(|i| post[i * kk + s] * y[i * k + pr[a]] * y[i * k + j])
                        .sum()
                });
                let sol = xtx.solve(&xty)?;
                let coef: Vec<f64> = (0..m).map(|a| sol[(a, 0)]).collect();
                let sse: f64 = (0..n)
                    .map(|i| {
                        let fit: f64 = pr.iter().zip(&coef).map(|(&l, c)| c * y[i * k + l]).sum();
                        post[i * kk + s] * (y[i * k + j] - fit).powi(2)
                    })
                    .sum();
                psi[e * kk + s] = (sse / ws).max(1e-10);
                b[e * kk + s] = coef;
            }
        }
        // E step.
        let mut ln_l = 0.0;
        for i in 0..n {
            let mut lf = vec![0.0; kk];
            for (s, l) in lf.iter_mut().enumerate() {
                let mut v = rho[s].ln();
                for (e, (j, pr)) in regs.eqs.iter().enumerate() {
                    let fit: f64 = pr
                        .iter()
                        .zip(&b[e * kk + s])
                        .map(|(&l, c)| c * y[i * k + l])
                        .sum();
                    let ps = psi[e * kk + s];
                    v -= 0.5 * (ln2pi + ps.ln()) + (y[i * k + j] - fit).powi(2) / (2.0 * ps);
                }
                *l = v;
            }
            let top = lf.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let sum: f64 = lf.iter().map(|v| (v - top).exp()).sum();
            ln_l += top + sum.ln();
            for (s, l) in lf.iter().enumerate() {
                post[i * kk + s] = (l - top).exp() / sum;
            }
        }
        if !ln_l.is_finite() {
            return None;
        }
        if (ln_l - last).abs() < set.stop {
            return Some(Fit {
                ln_l,
                post,
                b,
                psi,
                iterations: it,
                converged: true,
            });
        }
        last = ln_l;
        if it == max {
            return Some(Fit {
                ln_l,
                post,
                b,
                psi,
                iterations: it,
                converged: false,
            });
        }
    }
    None
}

/// The starting posteriors of start `t` with `kk` segments.
fn start(n: usize, kk: usize, t: usize, seed: u64) -> Vec<f64> {
    let mut post = vec![0.0; n * kk];
    if t == 0 {
        for i in 0..n {
            post[i * kk + i % kk] = 1.0;
        }
        return post;
    }
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.set_stream(((kk as u64) << 32) | t as u64);
    for i in 0..n {
        let mut sum = 0.0;
        for s in 0..kk {
            let u = (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
            post[i * kk + s] = u + 1e-6;
            sum += u + 1e-6;
        }
        for s in 0..kk {
            post[i * kk + s] /= sum;
        }
    }
    post
}

/// FIMIX-PLS on the standardized construct scores `scores` (n × k).
pub(crate) fn run(
    spec: &Spec,
    scores: &[f64],
    set: &Fimix,
    progress: Option<&Progress>,
) -> Result<FimixResults, Error> {
    let k = spec.k();
    let n = scores.len() / k.max(1);
    let regs = Regs {
        eqs: (0..k)
            .filter(|&j| !spec.preds[j].is_empty())
            .map(|j| (j, spec.preds[j].clone()))
            .collect(),
    };
    if regs.eqs.is_empty() {
        return Err(Error::Model(
            "FIMIX-PLS needs at least one endogenous construct".into(),
        ));
    }
    let max_k = set.segments.clamp(1, 10);
    let params_per_seg: usize = regs.eqs.iter().map(|(_, p)| p.len() + 1).sum();
    if n < 2 * max_k * params_per_seg {
        return Err(Error::Data(format!(
            "{n} cases are too few for {max_k} FIMIX segments"
        )));
    }
    let starts = set.starts.max(1);
    let tasks: Vec<(usize, usize)> = (1..=max_k)
        .flat_map(|kk| (0..if kk == 1 { 1 } else { starts }).map(move |t| (kk, t)))
        .collect();
    if let Some(pr) = progress {
        pr.start(tasks.len());
    }
    let stopped = || progress.is_some_and(Progress::is_cancelled);
    let tick = || {
        if let Some(pr) = progress {
            pr.step();
        }
    };
    let fits: Vec<Option<Fit>> = map_range(tasks.len(), |x| {
        if stopped() {
            return None;
        }
        let _done = Tick(&tick);
        let (kk, t) = tasks[x];
        em(scores, k, &regs, kk, start(n, kk, t, set.seed), set)
    });
    if stopped() {
        return Err(Error::Cancelled);
    }
    let failed = fits.iter().filter(|f| f.is_none()).count();
    let nf = n as f64;
    let r: usize = regs.eqs.iter().map(|(_, p)| p.len()).sum();
    let q = regs.eqs.len();
    let mut solutions = Vec::new();
    for kk in 1..=max_k {
        let best = tasks
            .iter()
            .zip(&fits)
            .filter(|((c, _), _)| *c == kk)
            .filter_map(|(_, f)| f.as_ref())
            .max_by(|a, b| a.ln_l.total_cmp(&b.ln_l));
        let Some(f) = best else { continue };
        let np = (kk - 1 + kk * (r + q)) as f64;
        let dev = -2.0 * f.ln_l;
        let en = (kk > 1).then(|| {
            let ent: f64 = f
                .post
                .iter()
                .filter(|p| **p > 0.0)
                .map(|p| -p * p.ln())
                .sum();
            1.0 - ent / (nf * (kk as f64).ln())
        });
        let mut detail: Vec<FimixSegment> = (0..kk)
            .map(|s| {
                let ws: f64 = (0..n).map(|i| f.post[i * kk + s]).sum();
                let cases = (0..n)
                    .filter(|&i| (0..kk).all(|o| f.post[i * kk + o] <= f.post[i * kk + s]))
                    .count();
                let mut paths = Vec::new();
                let mut r2 = Vec::new();
                for (e, (j, pr)) in regs.eqs.iter().enumerate() {
                    for (a, &l) in pr.iter().enumerate() {
                        paths.push(GroupPath {
                            from: spec.names[l].clone(),
                            to: spec.names[*j].clone(),
                            coefficient: opt(f.b[e * kk + s][a]),
                        });
                    }
                    let my: f64 = (0..n)
                        .map(|i| f.post[i * kk + s] * scores[i * k + j])
                        .sum::<f64>()
                        / ws;
                    let sst: f64 = (0..n)
                        .map(|i| f.post[i * kk + s] * (scores[i * k + j] - my).powi(2))
                        .sum::<f64>()
                        / ws;
                    r2.push(GroupR2 {
                        construct: spec.names[*j].clone(),
                        r2: opt(1.0 - f.psi[e * kk + s] / sst),
                    });
                }
                FimixSegment {
                    size: ws / nf,
                    cases,
                    paths,
                    r2,
                }
            })
            .collect();
        detail.sort_by(|a, b| b.size.total_cmp(&a.size));
        solutions.push(FimixSolution {
            segments: kk,
            ln_l: opt(f.ln_l),
            aic: opt(dev + 2.0 * np),
            aic3: opt(dev + 3.0 * np),
            aic4: opt(dev + 4.0 * np),
            bic: opt(dev + nf.ln() * np),
            caic: opt(dev + (nf.ln() + 1.0) * np),
            hq: opt(dev + 2.0 * nf.ln().ln() * np),
            mdl5: opt(dev + 5.0 * nf.ln() * np),
            en: en.and_then(opt),
            iterations: f.iterations,
            converged: f.converged,
            detail,
        });
    }
    Ok(FimixResults {
        starts,
        seed: set.seed,
        solutions,
        failed,
    })
}
