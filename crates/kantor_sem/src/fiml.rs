//! Full information maximum likelihood for missing answers (AMOS's and
//! lavaan's `missing = "ml"`): every case with at least one answer, its
//! answered indicators' likelihood. The cases are grouped by answer
//! pattern; the saturated model (H1: every mean, variance and covariance
//! free) is estimated by EM and polished by Fisher scoring, so chi² is
//! −2 (log L(model) − log L(H1)); the independence model's likelihood
//! has a closed form (each indicator's available-case mean and variance).

use std::collections::BTreeMap;

use kantor_pls::{Data, SemOptions};

use crate::Error;
use crate::linalg::Mat;
use crate::ml::{self, Block, Case, Sample};
use crate::spec::{Kind, Spec};

/// The cases FIML uses.
pub struct Prepared {
    pub cases: Vec<Case>,
    /// Their data rows.
    pub kept: Vec<usize>,
    /// Cases with at least one missing answer.
    pub with_missing: usize,
    /// Rows without any answer, left out.
    pub empty: usize,
}

/// The model's indicators `names` from `data`, rows with no answer left
/// out.
pub fn prepare(data: &Data, names: &[String], opts: &SemOptions) -> Result<Prepared, Error> {
    let cols: Vec<usize> = names
        .iter()
        .map(|n| {
            data.column(n).ok_or_else(|| {
                Error::Model(format!("the indicator {n} is not a column of the data"))
            })
        })
        .collect::<Result<_, _>>()?;
    let missing = |v: f64| !v.is_finite() || opts.missing_value == Some(v);
    let mut cases = Vec::new();
    let mut kept = Vec::new();
    let mut with_missing = 0;
    let mut empty = 0;
    for r in 0..data.rows() {
        let mut obs = Vec::new();
        let mut x = Vec::new();
        for (j, &c) in cols.iter().enumerate() {
            let v = data.get(r, c);
            if !missing(v) {
                obs.push(j);
                x.push(v);
            }
        }
        if obs.is_empty() {
            empty += 1;
            continue;
        }
        if obs.len() < cols.len() {
            with_missing += 1;
        }
        cases.push(Case { obs, x });
        kept.push(r);
    }
    let p = cols.len();
    if cases.len() <= p {
        return Err(Error::Data(format!(
            "{} cases for {p} indicators: CB-SEM needs more cases than indicators (at least 100, better 200)",
            cases.len()
        )));
    }
    for j in 0..p {
        let k = cases.iter().filter(|c| c.obs.contains(&j)).count();
        if k < 2 {
            return Err(Error::Data(format!(
                "{} has fewer than two answers",
                names[j]
            )));
        }
    }
    Ok(Prepared {
        cases,
        kept,
        with_missing,
        empty,
    })
}

/// The answer patterns of `cases`: each pattern's share, means and
/// covariance matrix (divisor N_pattern).
pub fn blocks(cases: &[Case]) -> Vec<Block> {
    let n = cases.len() as f64;
    let mut by: BTreeMap<Vec<usize>, Vec<&Case>> = BTreeMap::new();
    for c in cases {
        by.entry(c.obs.clone()).or_default().push(c);
    }
    by.into_iter()
        .map(|(obs, cs)| {
            let k = obs.len();
            let m = cs.len() as f64;
            let mut mean = vec![0.0; k];
            for c in &cs {
                for (a, x) in mean.iter_mut().zip(&c.x) {
                    *a += x;
                }
            }
            for a in &mut mean {
                *a /= m;
            }
            let mut s = Mat::zeros(k, k);
            for c in &cs {
                for i in 0..k {
                    let di = c.x[i] - mean[i];
                    for j in 0..=i {
                        s[(i, j)] += di * (c.x[j] - mean[j]);
                    }
                }
            }
            for i in 0..k {
                for j in 0..=i {
                    let v = s[(i, j)] / m;
                    s[(i, j)] = v;
                    s[(j, i)] = v;
                }
            }
            Block {
                obs,
                w: m / n,
                s,
                mean,
            }
        })
        .collect()
}

/// Each indicator's available-case mean and variance (divisor its count)
/// and share of cases answering it.
fn available(cases: &[Case], p: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = cases.len() as f64;
    let mut mean = vec![0.0; p];
    let mut cnt = vec![0.0; p];
    for c in cases {
        for (&j, &x) in c.obs.iter().zip(&c.x) {
            mean[j] += x;
            cnt[j] += 1.0;
        }
    }
    for j in 0..p {
        mean[j] /= cnt[j];
    }
    let mut var = vec![0.0; p];
    for c in cases {
        for (&j, &x) in c.obs.iter().zip(&c.x) {
            var[j] += (x - mean[j]) * (x - mean[j]);
        }
    }
    for j in 0..p {
        var[j] /= cnt[j];
    }
    (mean, var, cnt.iter().map(|c| c / n).collect())
}

/// EM for the saturated model's means and covariance matrix.
fn em(blocks: &[Block], cases: &[Case], p: usize) -> (Mat, Vec<f64>) {
    let (mut mu, var, _) = available(cases, p);
    let mut sigma = Mat::from_fn(p, p, |i, j| if i == j { var[i] } else { 0.0 });
    let n: f64 = cases.len() as f64;
    for _ in 0..1000 {
        let mut t1 = vec![0.0; p];
        let mut t2 = Mat::zeros(p, p);
        for b in blocks {
            let m = b.w * n;
            let o = &b.obs;
            let mis: Vec<usize> = (0..p).filter(|j| !o.contains(j)).collect();
            let k = o.len();
            // The pattern's sums: Σx and Σxxᵀ over its cases.
            let sx: Vec<f64> = b.mean.iter().map(|x| m * x).collect();
            let sxx = Mat::from_fn(k, k, |i, j| m * (b.s[(i, j)] + b.mean[i] * b.mean[j]));
            for (a, &i) in o.iter().enumerate() {
                t1[i] += sx[a];
                for (c, &j) in o.iter().enumerate() {
                    t2[(i, j)] += sxx[(a, c)];
                }
            }
            if mis.is_empty() {
                continue;
            }
            let Some((inv_oo, _)) = sigma.select(o, o).spd_inverse() else {
                continue;
            };
            let s_mo = sigma.select(&mis, o);
            let bm = s_mo.mul(&inv_oo);
            let cm = sigma.select(&mis, &mis).sub(&bm.mul(&s_mo.t()));
            let mu_o: Vec<f64> = o.iter().map(|&i| mu[i]).collect();
            let bmu = bm.mul_vec(&mu_o);
            let a: Vec<f64> = mis
                .iter()
                .enumerate()
                .map(|(r, &i)| mu[i] - bmu[r])
                .collect();
            let bsx = bm.mul_vec(&sx);
            let bsxx = bm.mul(&sxx);
            let bsxxb = bsxx.mul(&bm.t());
            for (r, &i) in mis.iter().enumerate() {
                t1[i] += m * a[r] + bsx[r];
                for (c, &j) in o.iter().enumerate() {
                    let v = a[r] * sx[c] + bsxx[(r, c)];
                    t2[(i, j)] += v;
                    t2[(j, i)] += v;
                }
                for (c, &j) in mis.iter().enumerate() {
                    t2[(i, j)] += m * a[r] * a[c]
                        + a[r] * bsx[c]
                        + bsx[r] * a[c]
                        + bsxxb[(r, c)]
                        + m * cm[(r, c)];
                }
            }
        }
        let new_mu: Vec<f64> = t1.iter().map(|x| x / n).collect();
        let new_sigma = Mat::from_fn(p, p, |i, j| t2[(i, j)] / n - new_mu[i] * new_mu[j]);
        let change = new_sigma
            .data
            .iter()
            .zip(&sigma.data)
            .map(|(a, b)| (a - b).abs())
            .chain(new_mu.iter().zip(&mu).map(|(a, b)| (a - b).abs()))
            .fold(0.0f64, f64::max);
        mu = new_mu;
        sigma = new_sigma;
        if change < 1e-9 {
            break;
        }
    }
    (sigma, mu)
}

/// The saturated model's parameters for `sigma` and `mu`.
pub fn saturated_theta(spec: &Spec, sigma: &Mat, mu: &[f64]) -> Vec<f64> {
    spec.params
        .iter()
        .map(|p| match p.slots[0].kind {
            Kind::Psi(a, b) => sigma[(a, b)],
            Kind::Nu(i) => mu[i],
            _ => 0.0,
        })
        .collect()
}

/// The FIML sample of `cases`: the patterns, the saturated model's
/// estimates (EM, then Fisher scoring) and its F as the constant.
pub fn sample(cases: &[Case], names: &[String]) -> Result<Sample, Error> {
    let p = names.len();
    let blocks = blocks(cases);
    let (sigma, mu) = em(&blocks, cases, p);
    let n = cases.len() as f64;
    let mut sample = Sample {
        s: sigma.clone(),
        mean: mu.clone(),
        constant: 0.0,
        n,
        nobs: n,
        blocks,
    };
    let sat = Spec::saturated(names, true);
    let start = saturated_theta(&sat, &sigma, &mu);
    let samples = std::slice::from_ref(&sample);
    let fitted = ml::fit(&sat, samples, start, 500).map_err(|_| {
        Error::Data(
            "the answers' covariance matrix can't be estimated from the incomplete data (too few cases answer some pairs of indicators)".into(),
        )
    })?;
    let st = ml::State::new(&sat, samples, &fitted.theta)
        .ok_or_else(|| Error::Data("the saturated model is not admissible".into()))?;
    sample.s = st.implied[0].sigma.clone();
    sample.mean = st.implied[0].mu.clone();
    sample.constant = fitted.f;
    Ok(sample)
}

/// F (with the sample's constant) of the independence model: each
/// indicator its available-case mean and variance.
pub fn baseline_f(sample: &Sample, cases: &[Case], p: usize) -> f64 {
    let (_, var, share) = available(cases, p);
    (0..p).map(|j| share[j] * (var[j].ln() + 1.0)).sum::<f64>() - sample.constant
}

/// The independence model's parameters at its estimates.
pub fn independence_theta(spec: &Spec, cases: &[Case], p: usize) -> Vec<f64> {
    let (mean, var, _) = available(cases, p);
    spec.params
        .iter()
        .map(|q| match q.slots[0].kind {
            Kind::Psi(a, _) => var[a],
            Kind::Nu(i) => mean[i],
            _ => 0.0,
        })
        .collect()
}
