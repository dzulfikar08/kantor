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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_inverts() {
        let mut m = Mat::zeros(3);
        let v = [4.0, 1.0, 0.5, 1.0, 3.0, 0.2, 0.5, 0.2, 2.0];
        m.a.copy_from_slice(&v);
        let inv = inverse(&m, 1e-12).unwrap();
        for i in 0..3 {
            for j in 0..3 {
                let s: f64 = (0..3).map(|k| m.get(i, k) * inv.get(k, j)).sum();
                assert!((s - if i == j { 1.0 } else { 0.0 }).abs() < 1e-12);
            }
        }
    }
}
