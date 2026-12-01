//! ML bootstrap (AMOS's "Perform bootstrap"): resample the cases, fit the
//! model again from the estimates, keep every quantity; percentile and
//! bias-corrected intervals. Bollen–Stine's bootstrap of chi².

use kantor_pls::Progress;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};

use crate::linalg::Mat;
use crate::ml::{self, Sample};
use crate::results::BootStat;
use crate::spec::Spec;

/// An unbiased index below `n`.
fn below(rng: &mut ChaCha8Rng, n: usize) -> usize {
    let n64 = n as u64;
    let threshold = n64.wrapping_neg() % n64;
    loop {
        let m = u128::from(rng.next_u64()) * u128::from(n64);
        if (m as u64) >= threshold {
            return (m >> 64) as usize;
        }
    }
}

#[cfg(feature = "parallel")]
fn map_range<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync + Send) -> Vec<T> {
    use rayon::prelude::*;
    (0..n).into_par_iter().map(f).collect()
}

#[cfg(not(feature = "parallel"))]
fn map_range<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync + Send) -> Vec<T> {
    (0..n).map(f).collect()
}

/// The covariance matrix of rows `x` (n × p) weighted by `counts`.
pub fn weighted_cov(x: &[f64], p: usize, counts: &[u32], unbiased: bool) -> Mat {
    let n: f64 = counts.iter().map(|&c| f64::from(c)).sum();
    let mut mean = vec![0.0; p];
    for (r, &c) in counts.iter().enumerate() {
        if c == 0 {
            continue;
        }
        for j in 0..p {
            mean[j] += f64::from(c) * x[r * p + j];
        }
    }
    for m in &mut mean {
        *m /= n;
    }
    let mut s = Mat::zeros(p, p);
    for (r, &c) in counts.iter().enumerate() {
        if c == 0 {
            continue;
        }
        let w = f64::from(c);
        for i in 0..p {
            let di = x[r * p + i] - mean[i];
            for j in 0..=i {
                s[(i, j)] += w * di * (x[r * p + j] - mean[j]);
            }
        }
    }
    let div = if unbiased { n - 1.0 } else { n };
    for i in 0..p {
        for j in 0..=i {
            let v = s[(i, j)] / div;
            s[(i, j)] = v;
            s[(j, i)] = v;
        }
    }
    s
}

/// The means of rows `x` (n × p) weighted by `counts`.
pub fn weighted_mean(x: &[f64], p: usize, counts: &[u32]) -> Vec<f64> {
    let n: f64 = counts.iter().map(|&c| f64::from(c)).sum();
    let mut mean = vec![0.0; p];
    for (r, &c) in counts.iter().enumerate() {
        for j in 0..p {
            mean[j] += f64::from(c) * x[r * p + j];
        }
    }
    for m in &mut mean {
        *m /= n;
    }
    mean
}

/// What one bootstrap run needs.
pub struct Setup<'a> {
    pub spec: &'a Spec,
    pub x: &'a [f64],
    pub n: usize,
    /// FIML: every case used, incomplete ones too (`x` is then unused);
    /// each resample is refitted by FIML on its answer patterns, with
    /// `fiml_moments`' covariances and means as its sample moments.
    pub fiml: Option<(&'a [ml::Case], &'a Sample)>,
    pub unbiased: bool,
    pub theta: &'a [f64],
    pub max_iter: usize,
    pub samples: usize,
    pub seed: u64,
}

/// Resample, fit, and return `values(θ*)` of every resample that
/// converged; `None` when cancelled.
pub fn resample<F>(
    setup: &Setup,
    stream_base: u64,
    progress: Option<&Progress>,
    values: F,
) -> Option<(Vec<Vec<f64>>, usize)>
where
    F: Fn(&[f64], &Sample) -> Option<Vec<f64>> + Sync + Send,
{
    let p = setup.spec.p();
    let n = setup.n;
    let stopped = || progress.is_some_and(Progress::is_cancelled);
    let runs: Vec<Option<Vec<f64>>> = map_range(setup.samples, |b| {
        if stopped() {
            return None;
        }
        let out = (|| {
            let mut rng = ChaCha8Rng::seed_from_u64(setup.seed);
            rng.set_stream(stream_base + b as u64);
            let mut counts = vec![0u32; n];
            for _ in 0..n {
                counts[below(&mut rng, n)] += 1;
            }
            let sample = match setup.fiml {
                // The resample's answer patterns; F's constant (the
                // saturated model's) doesn't move the estimates.
                Some((cases, full)) => {
                    let rs: Vec<ml::Case> = cases
                        .iter()
                        .zip(&counts)
                        .flat_map(|(c, &k)| std::iter::repeat_n(c.clone(), k as usize))
                        .collect();
                    Sample {
                        s: full.s.clone(),
                        mean: full.mean.clone(),
                        constant: 0.0,
                        n: n as f64,
                        nobs: n as f64,
                        blocks: crate::fiml::blocks(&rs),
                    }
                }
                None => {
                    let s = weighted_cov(setup.x, p, &counts, setup.unbiased);
                    let nn = if setup.unbiased {
                        n as f64 - 1.0
                    } else {
                        n as f64
                    };
                    let mean = weighted_mean(setup.x, p, &counts);
                    Sample::with_mean(s, mean, nn, n as f64)?
                }
            };
            let samples = [sample];
            let fitted =
                ml::fit(setup.spec, &samples, setup.theta.to_vec(), setup.max_iter).ok()?;
            if !fitted.converged {
                return None;
            }
            let v = values(&fitted.theta, &samples[0])?;
            v.iter().all(|x| x.is_finite()).then_some(v)
        })();
        if let Some(pr) = progress {
            pr.step();
        }
        out
    });
    if stopped() {
        return None;
    }
    let failed = runs.iter().filter(|r| r.is_none()).count();
    Some((runs.into_iter().flatten().collect(), failed))
}

/// R's type 7 quantile of sorted values.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return f64::NAN;
    }
    let h = (n - 1) as f64 * q.clamp(0.0, 1.0);
    let lo = h.floor() as usize;
    let hi = (lo + 1).min(n - 1);
    sorted[lo] + (h - lo as f64) * (sorted[hi] - sorted[lo])
}

/// Percentile and bias-corrected statistics of column `j` of `runs`
/// around the full-sample value `est`.
pub fn stat(runs: &[Vec<f64>], j: usize, est: f64, alpha: f64) -> BootStat {
    let mut v: Vec<f64> = runs.iter().map(|r| r[j]).collect();
    let b = v.len();
    if b < 2 {
        return BootStat {
            mean: f64::NAN,
            se: f64::NAN,
            lo: f64::NAN,
            hi: f64::NAN,
            bc_lo: f64::NAN,
            bc_hi: f64::NAN,
            bc_p: f64::NAN,
        };
    }
    v.sort_by(f64::total_cmp);
    let bf = b as f64;
    let mean = v.iter().sum::<f64>() / bf;
    let se = (v.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (bf - 1.0)).sqrt();
    let clampp = |x: f64| x.clamp(0.5 / bf, 1.0 - 0.5 / bf);
    let below_est = v.iter().filter(|&&x| x < est).count() as f64;
    let spread = v[b - 1] - v[0];
    let (bc_lo, bc_hi, bc_p) = if spread <= 1e-12 * (1.0 + est.abs()) {
        // A fixed quantity (a standardized variance of 1).
        (v[0], v[b - 1], f64::NAN)
    } else {
        let z0 = kantor_stats::dist::normal_quantile(clampp(below_est / bf));
        let za = kantor_stats::dist::normal_quantile(alpha / 2.0);
        let lo = quantile(&v, kantor_stats::dist::normal_cdf(2.0 * z0 + za));
        let hi = quantile(&v, kantor_stats::dist::normal_cdf(2.0 * z0 - za));
        let p = if est >= 0.0 {
            let p0 = clampp(v.iter().filter(|&&x| x <= 0.0).count() as f64 / bf);
            2.0 * kantor_stats::dist::normal_cdf(kantor_stats::dist::normal_quantile(p0) - 2.0 * z0)
        } else {
            let p0 = clampp(v.iter().filter(|&&x| x < 0.0).count() as f64 / bf);
            2.0 * kantor_stats::dist::normal_cdf(2.0 * z0 - kantor_stats::dist::normal_quantile(p0))
        };
        (lo, hi, p.min(1.0))
    };
    BootStat {
        mean,
        se,
        lo: quantile(&v, alpha / 2.0),
        hi: quantile(&v, 1.0 - alpha / 2.0),
        bc_lo,
        bc_hi,
        bc_p,
    }
}

/// The data turned so that its covariance matrix is the model's Σ̂
/// (Bollen & Stine 1992): Y S^(−1/2) Σ̂^(1/2), centred.
pub fn bollen_stine_data(x: &[f64], n: usize, p: usize, s: &Mat, sigma: &Mat) -> Option<Vec<f64>> {
    let a = s.sym_power(-0.5)?.mul(&sigma.sym_power(0.5)?);
    let mean: Vec<f64> = (0..p)
        .map(|j| (0..n).map(|r| x[r * p + j]).sum::<f64>() / n as f64)
        .collect();
    let mut out = vec![0.0; n * p];
    for r in 0..n {
        for j in 0..p {
            let mut v = 0.0;
            for i in 0..p {
                v += (x[r * p + i] - mean[i]) * a[(i, j)];
            }
            out[r * p + j] = v;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bias_corrected_interval() {
        let runs: Vec<Vec<f64>> = (0..1000).map(|i| vec![f64::from(i) / 1000.0]).collect();
        // No bias: the BC interval is the percentile interval.
        let s = stat(&runs, 0, 0.4995, 0.05);
        assert!((s.lo - s.bc_lo).abs() < 2e-3, "{s:?}");
        assert!((s.hi - s.bc_hi).abs() < 2e-3, "{s:?}");
        assert!(s.bc_p < 0.01);
        let c = weighted_cov(&[1.0, 2.0, 3.0, 5.0], 1, &[1, 1, 1, 1], true);
        assert!((c[(0, 0)] - 2.916_666_666_666_667).abs() < 1e-12);
    }
}
