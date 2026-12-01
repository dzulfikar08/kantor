//! The Durbin–Watson test's significance and bounds, so a thesis can
//! decide on autocorrelation without the printed table.
//!
//! - Bounds dL and dU (Savin & White's tables): the critical values of the
//!   bounding statistics Σ νᵢ zᵢ² / Σ zᵢ², with νⱼ = 2(1 − cos(πj/n)) the
//!   eigenvalues of the differencing matrix A; dL takes ν₁…ν_{n−k}, dU
//!   ν_k…ν_{n−1} (k coefficients with the constant). The distribution
//!   comes from Imhof's (1961) integral.
//! - The p value of the observed d against positive autocorrelation,
//!   P(D ≤ d), as lmtest::dwtest: exact (Imhof, from the eigenvalues of
//!   M A M, M the residual maker) below 100 cases, the normal
//!   approximation with D's exact mean and variance from 100 on.

use serde::Serialize;

use crate::dist::{integrate, normal_cdf};
use crate::linalg::{invert, sym_eigen};

#[derive(Clone, Debug, Serialize)]
pub struct DurbinWatsonTest {
    pub d: f64,
    /// P(D ≤ d): significance against positive autocorrelation.
    pub sig: f64,
    /// "exact" (Imhof) or "normal" (approximation, 100 cases or more).
    pub method: &'static str,
    /// The bounds at the significance level (one-sided).
    pub lower: f64,
    pub upper: f64,
    /// Coefficients counted for the bounds (with the constant).
    pub k: usize,
    pub n: usize,
}

/// P(Σ λᵢ zᵢ² < 0) for independent standard normal zᵢ (Imhof, 1961):
/// ½ − (1/π) ∫₀^∞ sin θ(u) / (u ρ(u)) du, θ(u) = ½ Σ atan(λᵢu),
/// ρ(u) = Π (1 + λᵢ²u²)^¼.
pub fn imhof_below_zero(lam: &[f64]) -> f64 {
    let lam: Vec<f64> = lam.iter().copied().filter(|l| l.abs() > 1e-13).collect();
    if lam.is_empty() {
        return 0.5;
    }
    if lam.iter().all(|&l| l > 0.0) {
        return 0.0;
    }
    if lam.iter().all(|&l| l < 0.0) {
        return 1.0;
    }
    let s = lam.iter().fold(0f64, |m, l| m.max(l.abs()));
    let half_sum: f64 = 0.5 * lam.iter().sum::<f64>();
    let mut f = |u: f64| {
        if u <= 0.0 {
            return half_sum;
        }
        let mut th = 0.0;
        let mut ln_rho = 0.0;
        for &l in &lam {
            th += (l * u).atan();
            ln_rho += 0.25 * (l * l * u * u).ln_1p();
        }
        (0.5 * th).sin() / (u * ln_rho.exp())
    };
    let mut a = 1e-3 / s;
    let mut total = integrate(&mut f, 0.0, a, 2);
    for _ in 0..200 {
        total += integrate(&mut f, a, 2.0 * a, 4);
        a *= 2.0;
        let ln_rho: f64 = lam.iter().map(|l| 0.25 * (l * l * a * a).ln_1p()).sum();
        if ln_rho > 40.0 {
            break;
        }
    }
    (0.5 - total / std::f64::consts::PI).clamp(0.0, 1.0)
}

/// The eigenvalues νⱼ = 2(1 − cos(πj/n)), j = 0…n−1, of the differencing
/// matrix A (D = e'Ae / e'e).
fn nu(n: usize) -> Vec<f64> {
    (0..n)
        .map(|j| 2.0 * (1.0 - (std::f64::consts::PI * j as f64 / n as f64).cos()))
        .collect()
}

/// The value c with P(Σ(λᵢ − c) zᵢ² < 0) = alpha, i.e. the alpha quantile
/// of Σ λᵢ zᵢ² / Σ zᵢ².
fn ratio_quantile(lam: &[f64], alpha: f64) -> f64 {
    let lo = lam.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = lam.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let g = |c: f64| {
        let shifted: Vec<f64> = lam.iter().map(|l| l - c).collect();
        imhof_below_zero(&shifted) - alpha
    };
    // P(ratio < c) rises from 0 at the smallest λ to 1 at the largest.
    let (mut a, mut b) = (lo, hi);
    let (mut fa, mut fb) = (-alpha, 1.0 - alpha);
    let mut side = 0i8;
    for _ in 0..200 {
        if (b - a).abs() < 1e-12 {
            break;
        }
        let c = (a * fb - b * fa) / (fb - fa);
        let c = if c > a && c < b { c } else { 0.5 * (a + b) };
        let fc = g(c);
        if fc == 0.0 {
            return c;
        }
        if fc < 0.0 {
            a = c;
            fa = fc;
            if side == -1 {
                fb /= 2.0;
            }
            side = -1;
        } else {
            b = c;
            fb = fc;
            if side == 1 {
                fa /= 2.0;
            }
            side = 1;
        }
    }
    0.5 * (a + b)
}

/// The lower and upper bounds (dL, dU) at significance `alpha` (one-sided)
/// for `n` cases and `k` coefficients including the constant.
pub fn bounds(n: usize, k: usize, alpha: f64) -> (f64, f64) {
    if k == 0 || n <= k + 1 {
        return (f64::NAN, f64::NAN);
    }
    let v = nu(n);
    let lower = ratio_quantile(&v[1..=n - k], alpha);
    let upper = ratio_quantile(&v[k..n], alpha);
    (lower, upper)
}

/// AX for the differencing matrix A (tridiagonal: 1, 2, …, 2, 1 on the
/// diagonal, −1 beside it).
fn times_a(x: &[f64]) -> Vec<f64> {
    let n = x.len();
    (0..n)
        .map(|i| {
            if n == 1 {
                return 0.0;
            }
            if i == 0 {
                x[0] - x[1]
            } else if i == n - 1 {
                x[n - 1] - x[n - 2]
            } else {
                2.0 * x[i] - x[i - 1] - x[i + 1]
            }
        })
        .collect()
}

/// P(D ≤ d) for the regression on the columns `x` (with the constant's
/// column of ones) and the observed `d`.
pub fn significance(x: &[Vec<f64>], d: f64) -> Option<(f64, &'static str)> {
    let k = x.len();
    let n = x.first()?.len();
    if n <= k + 1 {
        return None;
    }
    let mut xtx = vec![0.0; k * k];
    for i in 0..k {
        for j in 0..k {
            xtx[i * k + j] = x[i].iter().zip(&x[j]).map(|(a, b)| a * b).sum();
        }
    }
    let q1 = invert(&xtx, k)?;
    let ax: Vec<Vec<f64>> = x.iter().map(|c| times_a(c)).collect();
    if n < 100 {
        // M A M = A − H A − A H + H A H with H = X (X'X)⁻¹ X'.
        let mut h = vec![0.0; n * n];
        for r in 0..n {
            for c in r..n {
                let mut s = 0.0;
                for i in 0..k {
                    for j in 0..k {
                        s += x[i][r] * q1[i * k + j] * x[j][c];
                    }
                }
                h[r * n + c] = s;
                h[c * n + r] = s;
            }
        }
        let mut m = vec![0.0; n * n];
        for r in 0..n {
            m[r * n + r] = 1.0;
            for c in 0..n {
                m[r * n + c] -= h[r * n + c];
            }
        }
        // M A, then (M A) M.
        let mut ma = vec![0.0; n * n];
        for r in 0..n {
            let row: Vec<f64> = (0..n).map(|c| m[r * n + c]).collect();
            // (M A)[r, ·] = A M[r, ·]ᵀ since A is symmetric.
            let t = times_a(&row);
            ma[r * n..(r + 1) * n].copy_from_slice(&t);
        }
        let mut mam = vec![0.0; n * n];
        for r in 0..n {
            for c in r..n {
                let s: f64 = (0..n).map(|j| ma[r * n + j] * m[j * n + c]).sum();
                mam[r * n + c] = s;
                mam[c * n + r] = s;
            }
        }
        let (vals, _) = sym_eigen(&mam, n);
        let lam: Vec<f64> = vals[..n - k].iter().map(|l| l - d).collect();
        Some((imhof_below_zero(&lam), "exact"))
    } else {
        let tr = |m: &[f64]| (0..k).map(|i| m[i * k + i]).sum::<f64>();
        let mut xax = vec![0.0; k * k];
        let mut axax = vec![0.0; k * k];
        for i in 0..k {
            for j in 0..k {
                xax[i * k + j] = x[i].iter().zip(&ax[j]).map(|(a, b)| a * b).sum();
                axax[i * k + j] = ax[i].iter().zip(&ax[j]).map(|(a, b)| a * b).sum();
            }
        }
        let mul = |a: &[f64], b: &[f64]| {
            let mut o = vec![0.0; k * k];
            for i in 0..k {
                for j in 0..k {
                    o[i * k + j] = (0..k).map(|l| a[i * k + l] * b[l * k + j]).sum();
                }
            }
            o
        };
        let xaxq = mul(&xax, &q1);
        let p = 2.0 * (n as f64 - 1.0) - tr(&xaxq);
        let q = 2.0 * (3.0 * n as f64 - 4.0) - 2.0 * tr(&mul(&axax, &q1)) + tr(&mul(&xaxq, &xaxq));
        let dof = (n - k) as f64;
        let mean = p / dof;
        let var = 2.0 / (dof * (dof + 2.0)) * (q - p * mean);
        Some((normal_cdf((d - mean) / var.sqrt()), "normal"))
    }
}

/// The whole test: `x` the regression's columns with the constant.
pub fn test(x: &[Vec<f64>], d: f64, alpha: f64) -> DurbinWatsonTest {
    let k = x.len();
    let n = x.first().map_or(0, Vec::len);
    let (sig, method) = significance(x, d).unwrap_or((f64::NAN, "exact"));
    let (lower, upper) = bounds(n, k, alpha);
    DurbinWatsonTest {
        d,
        sig,
        method,
        lower,
        upper,
        k,
        n,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn savin_white_table() {
        // 5 % table: (n, k' regressors without the constant, dL, dU).
        for (n, kp, l, u) in [
            (20, 2, 1.100, 1.537),
            (100, 1, 1.654, 1.694),
            (50, 3, 1.421, 1.674),
            (15, 1, 1.077, 1.361),
            (40, 5, 1.230, 1.786),
        ] {
            let (dl, du) = bounds(n, kp + 1, 0.05);
            assert!((dl - l).abs() < 6e-4, "n {n} k' {kp}: dL {dl}, want {l}");
            assert!((du - u).abs() < 6e-4, "n {n} k' {kp}: dU {du}, want {u}");
        }
    }

    #[test]
    fn imhof_known() {
        // (z₁² + z₂²) / (z₁² + … + z₄²) is uniform on [0, 1]:
        // P(ratio < c) = P((1 − c)(z₁² + z₂²) − c(z₃² + z₄²) < 0) = c.
        assert!((imhof_below_zero(&[0.5, 0.5, -0.5, -0.5]) - 0.5).abs() < 1e-9);
        assert!((imhof_below_zero(&[0.7, 0.7, -0.3, -0.3]) - 0.3).abs() < 1e-8);
    }
}
