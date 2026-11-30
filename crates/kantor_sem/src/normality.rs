//! AMOS's "Assessment of normality" (univariate skewness and kurtosis with
//! critical ratios, Mardia's multivariate kurtosis) and "Observations
//! farthest from the centroid" (Mahalanobis d² with p1 and p2).

use crate::linalg::Mat;
use crate::results::{Normality, Outlier, VarNormality};

/// `x`: n × p row-major (not centred).
pub fn normality(x: &[f64], n: usize, p: usize, names: &[String]) -> Normality {
    let nf = n as f64;
    let mean: Vec<f64> = (0..p)
        .map(|j| (0..n).map(|r| x[r * p + j]).sum::<f64>() / nf)
        .collect();
    let variables = (0..p)
        .map(|j| {
            let col = (0..n).map(|r| x[r * p + j]);
            let (mut m2, mut m3, mut m4) = (0.0, 0.0, 0.0);
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for v in col {
                lo = lo.min(v);
                hi = hi.max(v);
                let d = v - mean[j];
                m2 += d * d;
                m3 += d * d * d;
                m4 += d * d * d * d;
            }
            m2 /= nf;
            m3 /= nf;
            m4 /= nf;
            let skew = m3 / m2.powf(1.5);
            let kurt = m4 / (m2 * m2) - 3.0;
            VarNormality {
                name: names[j].clone(),
                min: lo,
                max: hi,
                skew,
                skew_cr: skew / (6.0 / nf).sqrt(),
                kurtosis: kurt,
                kurtosis_cr: kurt / (24.0 / nf).sqrt(),
            }
        })
        .collect();
    // Mardia with the ML covariance matrix (divisor n).
    let s = Mat::from_fn(p, p, |i, j| {
        (0..n)
            .map(|r| (x[r * p + i] - mean[i]) * (x[r * p + j] - mean[j]))
            .sum::<f64>()
            / nf
    });
    let mut out = Normality {
        variables,
        ..Default::default()
    };
    let Some((inv, _)) = s.spd_inverse() else {
        out.multivariate_kurtosis = f64::NAN;
        out.multivariate_cr = f64::NAN;
        out.mardia_skewness = f64::NAN;
        out.mardia_skewness_chi2 = f64::NAN;
        out.mardia_skewness_p = f64::NAN;
        out.mardia_kurtosis = f64::NAN;
        out.mardia_kurtosis_p = f64::NAN;
        return out;
    };
    let centred: Vec<Vec<f64>> = (0..n)
        .map(|r| (0..p).map(|j| x[r * p + j] - mean[j]).collect())
        .collect();
    let transformed: Vec<Vec<f64>> = centred.iter().map(|d| inv.mul_vec(d)).collect();
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let mut b2 = 0.0;
    let mut b1 = 0.0;
    for r in 0..n {
        let d2 = dot(&centred[r], &transformed[r]);
        b2 += d2 * d2;
        for t in 0..n {
            let g = dot(&centred[r], &transformed[t]);
            b1 += g * g * g;
        }
    }
    b2 /= nf;
    b1 /= nf * nf;
    let pf = p as f64;
    let expect = pf * (pf + 2.0);
    out.mardia_kurtosis = b2;
    out.multivariate_kurtosis = b2 - expect;
    out.multivariate_cr = (b2 - expect) / (8.0 * expect / nf).sqrt();
    out.mardia_kurtosis_p = kantor_stats::dist::normal_two_tailed(out.multivariate_cr);
    out.mardia_skewness = b1;
    out.mardia_skewness_chi2 = nf * b1 / 6.0;
    out.mardia_skewness_p = kantor_stats::dist::chi2_upper(
        out.mardia_skewness_chi2,
        pf * (pf + 1.0) * (pf + 2.0) / 6.0,
    );
    out
}

/// The `limit` cases farthest from the centroid (d² with the sample
/// covariance matrix, divisor n − 1). `rows`: each case's data row.
pub fn outliers(x: &[f64], n: usize, p: usize, rows: &[usize], limit: usize) -> Vec<Outlier> {
    if n < 2 {
        return Vec::new();
    }
    let nf = n as f64;
    let mean: Vec<f64> = (0..p)
        .map(|j| (0..n).map(|r| x[r * p + j]).sum::<f64>() / nf)
        .collect();
    let s = Mat::from_fn(p, p, |i, j| {
        (0..n)
            .map(|r| (x[r * p + i] - mean[i]) * (x[r * p + j] - mean[j]))
            .sum::<f64>()
            / (nf - 1.0)
    });
    let Some((inv, _)) = s.spd_inverse() else {
        return Vec::new();
    };
    let mut d: Vec<(usize, f64)> = (0..n)
        .map(|r| {
            let c: Vec<f64> = (0..p).map(|j| x[r * p + j] - mean[j]).collect();
            let t = inv.mul_vec(&c);
            (r, c.iter().zip(&t).map(|(a, b)| a * b).sum())
        })
        .collect();
    d.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    d.iter()
        .take(limit)
        .enumerate()
        .map(|(rank, &(r, d2))| {
            let p1 = kantor_stats::dist::chi2_upper(d2, p as f64);
            Outlier {
                row: rows[r] + 1,
                d2,
                p1,
                p2: binomial_upper(n, rank + 1, p1),
            }
        })
        .collect()
}

/// P(at least k of n successes) with success probability `prob`.
fn binomial_upper(n: usize, k: usize, prob: f64) -> f64 {
    if prob <= 0.0 {
        return 0.0;
    }
    if prob >= 1.0 {
        return 1.0;
    }
    let (lp, lq) = (prob.ln(), (1.0 - prob).ln());
    let ln_choose = |j: usize| {
        crate::fit::ln_gamma(n as f64 + 1.0)
            - crate::fit::ln_gamma(j as f64 + 1.0)
            - crate::fit::ln_gamma((n - j) as f64 + 1.0)
    };
    let terms: Vec<f64> = (k..=n)
        .map(|j| ln_choose(j) + j as f64 * lp + (n - j) as f64 * lq)
        .collect();
    let top = terms.iter().fold(f64::NEG_INFINITY, |m, &x| m.max(x));
    let sum: f64 = terms.iter().map(|t| (t - top).exp()).sum();
    (top + sum.ln()).exp().min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binomial_tail() {
        // R: pbinom(2, 10, 0.3, lower.tail = FALSE) = 0.6172172
        assert!((binomial_upper(10, 3, 0.3) - 0.617_217_2).abs() < 1e-6);
        assert!((binomial_upper(10, 0, 0.3) - 1.0).abs() < 1e-12);
    }
}
