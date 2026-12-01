//! Mediation and moderation in the style of Hayes' PROCESS macro (models
//! 4 and 1): ordinary least squares models with their summaries and
//! coefficients (t-based intervals), the indirect effects of X on Y
//! through each mediator with percentile bootstrap intervals, and the
//! conditional effects of X at values of the moderator W with the
//! Johnson–Neyman region of significance.
//!
//! - Model 4: Y = c'X + Σ bⱼMⱼ (+ covariates), Mⱼ = aⱼX (+ covariates),
//!   parallel mediators; total, direct and indirect effects; Sobel's
//!   normal-theory test for each single indirect effect.
//! - Model 1: Y = b₁X + b₂W + b₃XW (+ covariates); the R² change of the
//!   interaction; X's effect at W's mean ± 1 SD (or W's two values when it
//!   has two), and the Johnson–Neyman points. Variables are not centred
//!   unless asked (PROCESS's default).
//!
//! The bootstrap resamples cases with a seeded generator (SplitMix64), so
//! a run gives the same intervals each time; the interval bounds are the
//! sorted estimates' ⌈Bα/2⌉-th and (⌊B(1 − α/2)⌋ + 1)-th values (the 125th
//! and 4876th of 5000 at 95 %, as PROCESS).

use serde::Serialize;

use crate::data::{Context, Table};
use crate::dist::{f_upper, normal_two_tailed, t_quantile, t_two_tailed};
use crate::linalg::least_squares;
use crate::messages::{Error, Note, codes};
use crate::util::{complete_rows, mean, need, pick, read_numeric, sd};

#[derive(Clone, Debug, Serialize)]
pub struct ProcessModel {
    pub outcome: String,
    pub r: f64,
    pub r_square: f64,
    pub mse: f64,
    pub f: f64,
    pub df1: usize,
    pub df2: usize,
    pub p: f64,
    pub coefficients: Vec<ProcessCoef>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProcessCoef {
    /// `constant`, a variable, or `Int_1` (X × W).
    pub term: String,
    pub coeff: f64,
    pub se: f64,
    pub t: f64,
    pub p: f64,
    pub llci: f64,
    pub ulci: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Effect {
    pub effect: f64,
    pub se: f64,
    pub t: f64,
    pub p: f64,
    pub llci: f64,
    pub ulci: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Indirect {
    /// A mediator, or `TOTAL` (the sum, with two or more mediators).
    pub mediator: String,
    pub effect: f64,
    pub boot_se: f64,
    pub boot_llci: f64,
    pub boot_ulci: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Sobel {
    pub mediator: String,
    pub effect: f64,
    pub se: f64,
    pub z: f64,
    pub p: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MediationResult {
    pub x: String,
    pub mediators: Vec<String>,
    pub y: String,
    pub covariates: Vec<String>,
    pub n: usize,
    /// Each mediator's model, then Y's.
    pub models: Vec<ProcessModel>,
    /// Y on X (and the covariates): the total effect model.
    pub total_model: ProcessModel,
    pub total_effect: Effect,
    pub direct_effect: Effect,
    pub indirect: Vec<Indirect>,
    pub sobel: Vec<Sobel>,
    pub bootstrap: usize,
    pub seed: u64,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RChange {
    pub r2_change: f64,
    pub f: f64,
    pub df1: usize,
    pub df2: usize,
    pub p: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Conditional {
    /// The moderator's value.
    pub w: f64,
    #[serde(flatten)]
    pub effect: Effect,
}

#[derive(Clone, Debug, Serialize)]
pub struct JnPoint {
    pub value: f64,
    /// Percent of cases with W below and above the point.
    pub percent_below: f64,
    pub percent_above: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct JohnsonNeyman {
    /// W where X's effect is just significant (inside W's range).
    pub points: Vec<JnPoint>,
    /// X's effect over W's range (20 steps) and at the points.
    pub table: Vec<Conditional>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ModerationResult {
    pub x: String,
    pub w: String,
    pub y: String,
    pub covariates: Vec<String>,
    pub n: usize,
    /// Whether X and W were mean-centred before the product.
    pub centered: bool,
    pub model: ProcessModel,
    /// The interaction's R² change.
    pub interaction: RChange,
    /// `sd` (mean and ± 1 SD) or `values` (W's two values).
    pub w_values: &'static str,
    pub conditional: Vec<Conditional>,
    pub johnson_neyman: Option<JohnsonNeyman>,
    pub notes: Vec<Note>,
}

/// SplitMix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in 0..n (Lemire's multiply, unbiased enough for n ≪ 2⁶⁴).
    fn below(&mut self, n: usize) -> usize {
        ((u128::from(self.next()) * n as u128) >> 64) as usize
    }
}

struct Fit {
    model: ProcessModel,
    coef: Vec<f64>,
    /// The coefficients' covariance (row-major).
    cov: Vec<f64>,
}

fn fit(outcome: &str, y: &[f64], cols: &[(String, Vec<f64>)], alpha: f64) -> Result<Fit, Error> {
    let n = y.len();
    let mut x = vec![vec![1.0; n]];
    x.extend(cols.iter().map(|(_, c)| c.clone()));
    let p = x.len();
    if n <= p {
        return Err(Error::new(
            codes::NO_RESIDUAL_DF,
            &[&n.to_string(), &(p - 1).to_string()],
        ));
    }
    let ls = least_squares(&x, y).ok_or_else(|| Error::new(codes::NO_PREDICTORS, &[]))?;
    let df2 = n - p;
    let mse = ls.sse / df2 as f64;
    let ybar = mean(y);
    let sst: f64 = y.iter().map(|v| (v - ybar) * (v - ybar)).sum();
    let r2 = (1.0 - ls.sse / sst).clamp(0.0, 1.0);
    let df1 = p - 1;
    let f = (r2 / df1 as f64) / ((1.0 - r2) / df2 as f64);
    let tq = t_quantile(1.0 - alpha / 2.0, df2 as f64);
    let cov: Vec<f64> = ls.xtx_inv.iter().map(|v| v * mse).collect();
    let coefficients = (0..p)
        .map(|j| {
            let b = ls.coef[j];
            let se = cov[j * p + j].sqrt();
            let t = b / se;
            ProcessCoef {
                term: if j == 0 {
                    "constant".to_owned()
                } else {
                    cols[j - 1].0.clone()
                },
                coeff: b,
                se,
                t,
                p: t_two_tailed(t, df2 as f64),
                llci: b - tq * se,
                ulci: b + tq * se,
            }
        })
        .collect();
    Ok(Fit {
        model: ProcessModel {
            outcome: outcome.to_owned(),
            r: r2.sqrt(),
            r_square: r2,
            mse,
            f,
            df1,
            df2,
            p: f_upper(f, df1 as f64, df2 as f64),
            coefficients,
        },
        coef: ls.coef,
        cov,
    })
}

fn effect_of(c: &ProcessCoef) -> Effect {
    Effect {
        effect: c.coeff,
        se: c.se,
        t: c.t,
        p: c.p,
        llci: c.llci,
        ulci: c.ulci,
    }
}

/// The `alpha` percentile interval of sorted bootstrap estimates.
fn percentile(sorted: &[f64], alpha: f64) -> (f64, f64) {
    let b = sorted.len();
    if b == 0 {
        return (f64::NAN, f64::NAN);
    }
    let lo = ((b as f64 * alpha / 2.0).ceil() as usize).clamp(1, b);
    let hi = ((b as f64 * (1.0 - alpha / 2.0)).floor() as usize + 1).clamp(1, b);
    (sorted[lo - 1], sorted[hi - 1])
}

struct Data {
    names: Vec<String>,
    cols: Vec<Vec<f64>>,
    n: usize,
}

fn read(
    ctx: &Context,
    table: &Table,
    names: &[String],
    notes: &mut Vec<Note>,
) -> Result<Data, Error> {
    let cols = read_numeric(ctx, table, names, notes)?;
    let refs: Vec<&[f64]> = cols.iter().map(|c| c.values.as_slice()).collect();
    let rows = complete_rows(&refs);
    for c in &cols {
        let v = pick(&c.values, &rows);
        if v.len() > 1 && crate::util::variance(&v) <= 0.0 {
            return Err(Error::new(codes::CONSTANT, &[&c.name]));
        }
    }
    Ok(Data {
        names: cols.iter().map(|c| c.name.clone()).collect(),
        n: rows.len(),
        cols: cols.iter().map(|c| pick(&c.values, &rows)).collect(),
    })
}

pub fn mediation(
    ctx: &Context,
    table: &Table,
    x: &str,
    mediators: &[String],
    y: &str,
    covariates: &[String],
    bootstrap: usize,
    seed: u64,
) -> Result<MediationResult, Error> {
    need(mediators, "mediation")?;
    let mut notes = Vec::new();
    let k = mediators.len();
    let mut names = vec![x.to_owned()];
    names.extend(mediators.iter().cloned());
    names.push(y.to_owned());
    names.extend(covariates.iter().cloned());
    let d = read(ctx, table, &names, &mut notes)?;
    let n = d.n;
    if n < k + covariates.len() + 4 {
        return Err(Error::new(
            codes::TOO_FEW_CASES,
            &[
                "mediation",
                &n.to_string(),
                &(k + covariates.len() + 4).to_string(),
            ],
        ));
    }
    let alpha = ctx.alpha;
    let xi = 0;
    let yi = k + 1;
    let covs: Vec<(String, Vec<f64>)> = (k + 2..d.names.len())
        .map(|i| (d.names[i].clone(), d.cols[i].clone()))
        .collect();
    let col = |i: usize| (d.names[i].clone(), d.cols[i].clone());
    let m_cols = |data: &[Vec<f64>]| -> Vec<(String, Vec<f64>)> {
        let mut c = vec![(d.names[xi].clone(), data[xi].clone())];
        c.extend((k + 2..d.names.len()).map(|i| (d.names[i].clone(), data[i].clone())));
        c
    };
    let y_cols = |data: &[Vec<f64>]| -> Vec<(String, Vec<f64>)> {
        let mut c = vec![(d.names[xi].clone(), data[xi].clone())];
        c.extend((1..=k).map(|i| (d.names[i].clone(), data[i].clone())));
        c.extend((k + 2..d.names.len()).map(|i| (d.names[i].clone(), data[i].clone())));
        c
    };
    let mut models = Vec::new();
    let mut a = Vec::new();
    for j in 1..=k {
        let f = fit(&d.names[j], &d.cols[j], &m_cols(&d.cols), alpha)?;
        a.push((f.model.coefficients[1].coeff, f.model.coefficients[1].se));
        models.push(f.model);
    }
    let fy = fit(&d.names[yi], &d.cols[yi], &y_cols(&d.cols), alpha)?;
    let b: Vec<(f64, f64)> = (0..k)
        .map(|j| {
            (
                fy.model.coefficients[2 + j].coeff,
                fy.model.coefficients[2 + j].se,
            )
        })
        .collect();
    let direct_effect = effect_of(&fy.model.coefficients[1]);
    models.push(fy.model);
    let mut total_cols = vec![col(xi)];
    total_cols.extend(covs.iter().cloned());
    let total_model = fit(&d.names[yi], &d.cols[yi], &total_cols, alpha)?.model;
    let total_effect = effect_of(&total_model.coefficients[1]);
    // The bootstrap.
    let reps = bootstrap.min(100_000);
    let mut boots: Vec<Vec<f64>> = vec![Vec::with_capacity(reps); k + usize::from(k > 1)];
    let mut rng = Rng(seed);
    let mut tries = 0;
    while boots[0].len() < reps && tries < reps * 2 + 100 {
        tries += 1;
        let idx: Vec<usize> = (0..n).map(|_| rng.below(n)).collect();
        let data: Vec<Vec<f64>> = d
            .cols
            .iter()
            .map(|c| idx.iter().map(|&i| c[i]).collect())
            .collect();
        let mut ab = Vec::with_capacity(k);
        let mut ok = true;
        for j in 1..=k {
            let mut xs = vec![vec![1.0; n]];
            xs.extend(m_cols(&data).into_iter().map(|(_, c)| c));
            match least_squares(&xs, &data[j]) {
                Some(ls) => ab.push(ls.coef[1]),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let mut xs = vec![vec![1.0; n]];
        xs.extend(y_cols(&data).into_iter().map(|(_, c)| c));
        let Some(ls) = least_squares(&xs, &data[yi]) else {
            continue;
        };
        let mut total = 0.0;
        for j in 0..k {
            let e = ab[j] * ls.coef[2 + j];
            boots[j].push(e);
            total += e;
        }
        if k > 1 {
            boots[k].push(total);
        }
    }
    let mut indirect = Vec::new();
    let point: Vec<f64> = (0..k).map(|j| a[j].0 * b[j].0).collect();
    for (j, bs) in boots.iter_mut().enumerate() {
        bs.sort_by(f64::total_cmp);
        let (lo, hi) = percentile(bs, alpha);
        indirect.push(Indirect {
            mediator: if j < k {
                d.names[j + 1].clone()
            } else {
                "TOTAL".to_owned()
            },
            effect: if j < k { point[j] } else { point.iter().sum() },
            boot_se: if bs.len() > 1 { sd(bs) } else { f64::NAN },
            boot_llci: if reps > 0 { lo } else { f64::NAN },
            boot_ulci: if reps > 0 { hi } else { f64::NAN },
        });
    }
    let sobel = (0..k)
        .map(|j| {
            let ((aa, sa), (bb, sb)) = (a[j], b[j]);
            let se = (bb * bb * sa * sa + aa * aa * sb * sb).sqrt();
            let z = aa * bb / se;
            Sobel {
                mediator: d.names[j + 1].clone(),
                effect: aa * bb,
                se,
                z,
                p: normal_two_tailed(z),
            }
        })
        .collect();
    Ok(MediationResult {
        x: d.names[xi].clone(),
        mediators: d.names[1..=k].to_vec(),
        y: d.names[yi].clone(),
        covariates: covs.into_iter().map(|(n, _)| n).collect(),
        n,
        models,
        total_model,
        total_effect,
        direct_effect,
        indirect,
        sobel,
        bootstrap: reps,
        seed,
        notes,
    })
}

pub fn moderation(
    ctx: &Context,
    table: &Table,
    x: &str,
    w: &str,
    y: &str,
    covariates: &[String],
    center: bool,
) -> Result<ModerationResult, Error> {
    let mut notes = Vec::new();
    let mut names = vec![x.to_owned(), w.to_owned(), y.to_owned()];
    names.extend(covariates.iter().cloned());
    let mut d = read(ctx, table, &names, &mut notes)?;
    let n = d.n;
    if n < covariates.len() + 5 {
        return Err(Error::new(
            codes::TOO_FEW_CASES,
            &[
                "moderation",
                &n.to_string(),
                &(covariates.len() + 5).to_string(),
            ],
        ));
    }
    if center {
        for i in 0..2 {
            let m = mean(&d.cols[i]);
            for v in &mut d.cols[i] {
                *v -= m;
            }
        }
    }
    let alpha = ctx.alpha;
    let xv = d.cols[0].clone();
    let wv = d.cols[1].clone();
    let prod: Vec<f64> = xv.iter().zip(&wv).map(|(a, b)| a * b).collect();
    let covs: Vec<(String, Vec<f64>)> = (3..d.names.len())
        .map(|i| (d.names[i].clone(), d.cols[i].clone()))
        .collect();
    let mut cols = vec![
        (d.names[0].clone(), xv),
        (d.names[1].clone(), wv.clone()),
        ("Int_1".to_owned(), prod),
    ];
    cols.extend(covs.iter().cloned());
    let full = fit(&d.names[2], &d.cols[2], &cols, alpha)?;
    let reduced_cols: Vec<(String, Vec<f64>)> =
        cols.iter().filter(|(n, _)| n != "Int_1").cloned().collect();
    let reduced = fit(&d.names[2], &d.cols[2], &reduced_cols, alpha)?;
    let df2 = full.model.df2;
    let r2c = full.model.r_square - reduced.model.r_square;
    let fch = r2c / ((1.0 - full.model.r_square) / df2 as f64);
    let interaction = RChange {
        r2_change: r2c,
        f: fch,
        df1: 1,
        df2,
        p: f_upper(fch, 1.0, df2 as f64),
    };
    let p = full.coef.len();
    let (b1, b3) = (full.coef[1], full.coef[3]);
    let (v11, v13, v33) = (full.cov[p + 1], full.cov[p + 3], full.cov[3 * p + 3]);
    let tq = t_quantile(1.0 - alpha / 2.0, df2 as f64);
    let at = |w: f64| -> Conditional {
        let e = b1 + b3 * w;
        let se = (v11 + 2.0 * w * v13 + w * w * v33).max(0.0).sqrt();
        let t = e / se;
        Conditional {
            w,
            effect: Effect {
                effect: e,
                se,
                t,
                p: t_two_tailed(t, df2 as f64),
                llci: e - tq * se,
                ulci: e + tq * se,
            },
        }
    };
    let mut distinct = wv.clone();
    distinct.sort_by(f64::total_cmp);
    distinct.dedup();
    let (w_values, conditional, johnson_neyman): (
        &'static str,
        Vec<Conditional>,
        Option<JohnsonNeyman>,
    ) = if distinct.len() == 2 {
        ("values", distinct.iter().map(|&v| at(v)).collect(), None)
    } else {
        let (m, s) = (mean(&wv), sd(&wv));
        let cond = [m - s, m, m + s].into_iter().map(at).collect();
        let (lo, hi) = (distinct[0], distinct[distinct.len() - 1]);
        // (b₁ + b₃w)² = t² (v₁₁ + 2w v₁₃ + w² v₃₃).
        let qa = b3 * b3 - tq * tq * v33;
        let qb = 2.0 * (b1 * b3 - tq * tq * v13);
        let qc = b1 * b1 - tq * tq * v11;
        let mut roots = Vec::new();
        if qa.abs() > 1e-300 {
            let disc = qb * qb - 4.0 * qa * qc;
            if disc >= 0.0 {
                let sq = disc.sqrt();
                roots.push((-qb - sq) / (2.0 * qa));
                roots.push((-qb + sq) / (2.0 * qa));
            }
        } else if qb.abs() > 1e-300 {
            roots.push(-qc / qb);
        }
        roots.retain(|r| *r >= lo && *r <= hi);
        roots.sort_by(f64::total_cmp);
        roots.dedup();
        let nf = n as f64;
        let points = roots
            .iter()
            .map(|&r| JnPoint {
                value: r,
                percent_below: 100.0 * wv.iter().filter(|&&v| v < r).count() as f64 / nf,
                percent_above: 100.0 * wv.iter().filter(|&&v| v > r).count() as f64 / nf,
            })
            .collect();
        let mut ws: Vec<f64> = (0..=20).map(|i| lo + (hi - lo) * i as f64 / 20.0).collect();
        ws.extend(roots.iter().copied());
        ws.sort_by(f64::total_cmp);
        let table = ws.into_iter().map(at).collect();
        ("sd", cond, Some(JohnsonNeyman { points, table }))
    };
    Ok(ModerationResult {
        x: d.names[0].clone(),
        w: d.names[1].clone(),
        y: d.names[2].clone(),
        covariates: covs.into_iter().map(|(n, _)| n).collect(),
        n,
        centered: center,
        model: full.model,
        interaction,
        w_values,
        conditional,
        johnson_neyman,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_positions() {
        let v: Vec<f64> = (1..=5000).map(f64::from).collect();
        assert_eq!(percentile(&v, 0.05), (125.0, 4876.0));
        let mut r = Rng(1);
        let mut counts = [0usize; 4];
        for _ in 0..4000 {
            counts[r.below(4)] += 1;
        }
        assert!(counts.iter().all(|&c| (900..1100).contains(&c)));
    }
}
