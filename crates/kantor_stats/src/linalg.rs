//! A small symmetric matrix and the sweep operator (Goodnight, 1979), as
//! SPSS REGRESSION works on the correlation matrix: sweeping a pivot whose
//! remaining diagonal (its tolerance) is below a limit leaves that
//! variable out instead of failing.

/// An n × n matrix, row-major.
#[derive(Clone, Debug)]
pub(crate) struct Mat {
    pub n: usize,
    pub a: Vec<f64>,
}

impl Mat {
    pub fn zeros(n: usize) -> Self {
        Self {
            n,
            a: vec![0.0; n * n],
        }
    }

    pub fn get(&self, i: usize, j: usize) -> f64 {
        self.a[i * self.n + j]
    }

    pub fn set(&mut self, i: usize, j: usize, v: f64) {
        self.a[i * self.n + j] = v;
    }

    /// Sweep on pivot `k`. Afterwards, for the swept set S, the S×S block
    /// holds −A_SS⁻¹, the S×rest block A_SS⁻¹ A_S,rest, and the rest×rest
    /// block the residual (Schur complement) matrix.
    pub fn sweep(&mut self, k: usize) {
        let n = self.n;
        let d = self.get(k, k);
        let row: Vec<f64> = (0..n).map(|j| self.get(k, j)).collect();
        for i in 0..n {
            if i == k {
                continue;
            }
            let b = self.get(i, k) / d;
            for j in 0..n {
                if j == k {
                    continue;
                }
                let v = self.get(i, j) - b * row[j];
                self.set(i, j, v);
            }
            self.set(i, k, b);
        }
        for j in 0..n {
            if j != k {
                self.set(k, j, row[j] / d);
            }
        }
        self.set(k, k, -1.0 / d);
    }
}

/// The correlation matrix of columns (each a slice of equal length) and the
/// columns' sums of squares about their means.
pub(crate) fn correlations(cols: &[Vec<f64>]) -> (Mat, Vec<f64>) {
    let p = cols.len();
    let means: Vec<f64> = cols.iter().map(|c| crate::util::mean(c)).collect();
    let mut cp = Mat::zeros(p);
    for i in 0..p {
        for j in i..p {
            let s: f64 = cols[i]
                .iter()
                .zip(&cols[j])
                .map(|(a, b)| (a - means[i]) * (b - means[j]))
                .sum();
            cp.set(i, j, s);
            cp.set(j, i, s);
        }
    }
    let ss: Vec<f64> = (0..p).map(|i| cp.get(i, i)).collect();
    let mut r = Mat::zeros(p);
    for i in 0..p {
        for j in 0..p {
            let d = (ss[i] * ss[j]).sqrt();
            r.set(i, j, if d > 0.0 { cp.get(i, j) / d } else { 0.0 });
        }
    }
    (r, ss)
}

/// The inverse of a symmetric positive definite matrix by sweeping every
/// pivot; `None` when a pivot's tolerance falls below `tol` (relative to
/// its original diagonal).
pub(crate) fn inverse(m: &Mat, tol: f64) -> Option<Mat> {
    let mut s = m.clone();
    for k in 0..m.n {
        let orig = m.get(k, k);
        let d = s.get(k, k);
        if d.is_nan() || d <= tol * orig.abs() || orig <= 0.0 {
            return None;
        }
        s.sweep(k);
    }
    for v in &mut s.a {
        *v = -*v;
    }
    Some(s)
}

/// The inverse of a general n × n matrix (row-major) by Gauss–Jordan
/// elimination with partial pivoting; `None` when it is singular.
pub(crate) fn invert(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut m = a.to_vec();
    let mut inv = vec![0.0; n * n];
    for i in 0..n {
        inv[i * n + i] = 1.0;
    }
    let scale = a.iter().fold(0f64, |s, v| s.max(v.abs())).max(1e-300);
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| m[i * n + c].abs().total_cmp(&m[j * n + c].abs()))?;
        if m[p * n + c].abs() <= 1e-13 * scale {
            return None;
        }
        if p != c {
            for j in 0..n {
                m.swap(p * n + j, c * n + j);
                inv.swap(p * n + j, c * n + j);
            }
        }
        let d = m[c * n + c];
        for j in 0..n {
            m[c * n + j] /= d;
            inv[c * n + j] /= d;
        }
        for i in 0..n {
            if i == c {
                continue;
            }
            let f = m[i * n + c];
            if f == 0.0 {
                continue;
            }
            for j in 0..n {
                m[i * n + j] -= f * m[c * n + j];
                inv[i * n + j] -= f * inv[c * n + j];
            }
        }
    }
    Some(inv)
}

/// The determinant of an n × n matrix (row-major) by LU with partial
/// pivoting.
pub(crate) fn determinant(a: &[f64], n: usize) -> f64 {
    let mut m = a.to_vec();
    let mut det = 1.0;
    for c in 0..n {
        let Some(p) = (c..n).max_by(|&i, &j| m[i * n + c].abs().total_cmp(&m[j * n + c].abs()))
        else {
            return 0.0;
        };
        if m[p * n + c] == 0.0 {
            return 0.0;
        }
        if p != c {
            for j in 0..n {
                m.swap(p * n + j, c * n + j);
            }
            det = -det;
        }
        let d = m[c * n + c];
        det *= d;
        for i in c + 1..n {
            let f = m[i * n + c] / d;
            for j in c..n {
                m[i * n + j] -= f * m[c * n + j];
            }
        }
    }
    det
}

/// Eigenvalues (descending) and eigenvectors (`vecs[k]` belongs to
/// `vals[k]`) of a symmetric n × n matrix (row-major), by cyclic Jacobi
/// rotations: slow for large n but accurate to the last digits, which the
/// factor loadings and the Durbin–Watson distribution need.
pub(crate) fn sym_eigen(a: &[f64], n: usize) -> (Vec<f64>, Vec<Vec<f64>>) {
    let mut a = a.to_vec();
    let mut v = vec![0.0; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    for _sweep in 0..100 {
        let mut off = 0.0;
        let mut diag = 0.0;
        for i in 0..n {
            diag += a[i * n + i] * a[i * n + i];
            for j in i + 1..n {
                off += a[i * n + j] * a[i * n + j];
            }
        }
        if off <= 1e-32 * diag.max(1e-300) {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let apq = a[p * n + q];
                if apq.abs() < 1e-300 {
                    continue;
                }
                let theta = (a[q * n + q] - a[p * n + p]) / (2.0 * apq);
                let t = if theta == 0.0 {
                    1.0
                } else {
                    theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt())
                };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let akp = a[k * n + p];
                    let akq = a[k * n + q];
                    a[k * n + p] = c * akp - s * akq;
                    a[k * n + q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let apk = a[p * n + k];
                    let aqk = a[q * n + k];
                    a[p * n + k] = c * apk - s * aqk;
                    a[q * n + k] = s * apk + c * aqk;
                }
                for k in 0..n {
                    let vkp = v[k * n + p];
                    let vkq = v[k * n + q];
                    v[k * n + p] = c * vkp - s * vkq;
                    v[k * n + q] = s * vkp + c * vkq;
                }
            }
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| a[j * n + j].total_cmp(&a[i * n + i]));
    let vals = order.iter().map(|&i| a[i * n + i]).collect();
    let vecs = order
        .iter()
        .map(|&i| (0..n).map(|k| v[k * n + i]).collect())
        .collect();
    (vals, vecs)
}

/// An ordinary least-squares fit of `y` on the columns `x` (an intercept
/// is a column of ones, given by the caller).
pub(crate) struct LeastSquares {
    pub coef: Vec<f64>,
    /// (X'X)⁻¹, row-major.
    pub xtx_inv: Vec<f64>,
    pub fitted: Vec<f64>,
    pub residuals: Vec<f64>,
    pub sse: f64,
}

pub(crate) fn least_squares(x: &[Vec<f64>], y: &[f64]) -> Option<LeastSquares> {
    let p = x.len();
    let n = y.len();
    let mut xtx = vec![0.0; p * p];
    let mut xty = vec![0.0; p];
    for i in 0..p {
        for j in i..p {
            let s: f64 = x[i].iter().zip(&x[j]).map(|(a, b)| a * b).sum();
            xtx[i * p + j] = s;
            xtx[j * p + i] = s;
        }
        xty[i] = x[i].iter().zip(y).map(|(a, b)| a * b).sum();
    }
    let inv = invert(&xtx, p)?;
    let coef: Vec<f64> = (0..p)
        .map(|i| (0..p).map(|j| inv[i * p + j] * xty[j]).sum())
        .collect();
    // One step of iterative refinement: effect-coded designs are well
    // conditioned, but products of predictors (moderation) may not be.
    let fit = |c: &[f64]| -> Vec<f64> {
        (0..n)
            .map(|r| (0..p).map(|j| c[j] * x[j][r]).sum())
            .collect()
    };
    let f0 = fit(&coef);
    let r0: Vec<f64> = y.iter().zip(&f0).map(|(a, b)| a - b).collect();
    let g: Vec<f64> = (0..p)
        .map(|j| x[j].iter().zip(&r0).map(|(a, b)| a * b).sum())
        .collect();
    let coef: Vec<f64> = (0..p)
        .map(|i| coef[i] + (0..p).map(|j| inv[i * p + j] * g[j]).sum::<f64>())
        .collect();
    let fitted = fit(&coef);
    let residuals: Vec<f64> = y.iter().zip(&fitted).map(|(a, b)| a - b).collect();
    let sse = residuals.iter().map(|e| e * e).sum();
    Some(LeastSquares {
        coef,
        xtx_inv: inv,
        fitted,
        residuals,
        sse,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_inverts() {
        let mut m = Mat::zeros(3);
        let v = [4.0, 1.0, 0.5, 1.0, 3.0, 0.2, 0.5, 0.2, 2.0];
        m.a.copy_from_slice(&v);
        let inv = inverse(&m, 1e-12).unwrap();
        let inv2 = invert(&m.a, 3).unwrap();
        for (a, b) in inv.a.iter().zip(&inv2) {
            assert!((a - b).abs() < 1e-12);
        }
        assert!((determinant(&m.a, 3) - 21.29).abs() < 1e-12);
        let (vals, vecs) = sym_eigen(&m.a, 3);
        assert!(vals[0] >= vals[1] && vals[1] >= vals[2]);
        for (l, v) in vals.iter().zip(&vecs) {
            for i in 0..3 {
                let av: f64 = (0..3).map(|k| m.get(i, k) * v[k]).sum();
                assert!((av - l * v[i]).abs() < 1e-12);
            }
        }
        for i in 0..3 {
            for j in 0..3 {
                let s: f64 = (0..3).map(|k| m.get(i, k) * inv.get(k, j)).sum();
                assert!((s - if i == j { 1.0 } else { 0.0 }).abs() < 1e-12);
            }
        }
    }
}
