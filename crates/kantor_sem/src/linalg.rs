//! Small dense matrices (a model has tens of indicators): a row-major
//! `Vec<f64>` with LU, Cholesky and a Jacobi eigen solver, so the crate
//! needs no linear-algebra dependency.

use std::ops::{Index, IndexMut};

#[derive(Clone, Debug, PartialEq)]
pub struct Mat {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

impl Index<(usize, usize)> for Mat {
    type Output = f64;
    fn index(&self, (r, c): (usize, usize)) -> &f64 {
        &self.data[r * self.cols + c]
    }
}

impl IndexMut<(usize, usize)> for Mat {
    fn index_mut(&mut self, (r, c): (usize, usize)) -> &mut f64 {
        &mut self.data[r * self.cols + c]
    }
}

impl Mat {
    pub fn zeros(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            data: vec![0.0; rows * cols],
        }
    }

    pub fn identity(n: usize) -> Self {
        let mut m = Self::zeros(n, n);
        for i in 0..n {
            m[(i, i)] = 1.0;
        }
        m
    }

    pub fn from_fn(rows: usize, cols: usize, f: impl Fn(usize, usize) -> f64) -> Self {
        let mut m = Self::zeros(rows, cols);
        for r in 0..rows {
            for c in 0..cols {
                m[(r, c)] = f(r, c);
            }
        }
        m
    }

    pub fn t(&self) -> Mat {
        Mat::from_fn(self.cols, self.rows, |r, c| self[(c, r)])
    }

    pub fn mul(&self, o: &Mat) -> Mat {
        assert_eq!(self.cols, o.rows, "matrix product dimensions");
        let mut out = Mat::zeros(self.rows, o.cols);
        for i in 0..self.rows {
            for k in 0..self.cols {
                let a = self[(i, k)];
                if a == 0.0 {
                    continue;
                }
                let orow = &o.data[k * o.cols..(k + 1) * o.cols];
                let out_row = &mut out.data[i * o.cols..(i + 1) * o.cols];
                for (x, b) in out_row.iter_mut().zip(orow) {
                    *x += a * b;
                }
            }
        }
        out
    }

    /// `A v`.
    pub fn mul_vec(&self, v: &[f64]) -> Vec<f64> {
        (0..self.rows)
            .map(|i| {
                self.data[i * self.cols..(i + 1) * self.cols]
                    .iter()
                    .zip(v)
                    .map(|(a, b)| a * b)
                    .sum()
            })
            .collect()
    }

    pub fn sub(&self, o: &Mat) -> Mat {
        Mat {
            rows: self.rows,
            cols: self.cols,
            data: self.data.iter().zip(&o.data).map(|(a, b)| a - b).collect(),
        }
    }

    pub fn diag(&self) -> Vec<f64> {
        (0..self.rows.min(self.cols)).map(|i| self[(i, i)]).collect()
    }

    pub fn select(&self, rs: &[usize], cs: &[usize]) -> Mat {
        Mat::from_fn(rs.len(), cs.len(), |r, c| self[(rs[r], cs[c])])
    }

    /// `A x = b` by LU with partial pivoting; `None` when singular.
    pub fn solve(&self, b: &Mat) -> Option<Mat> {
        Some(Lu::new(self)?.solve(b))
    }

    pub fn inverse(&self) -> Option<Mat> {
        self.solve(&Mat::identity(self.rows))
    }

    /// Lower Cholesky factor of a symmetric positive definite matrix.
    pub fn cholesky(&self) -> Option<Mat> {
        let n = self.rows;
        let mut l = Mat::zeros(n, n);
        for j in 0..n {
            let mut d = self[(j, j)];
            for k in 0..j {
                d -= l[(j, k)] * l[(j, k)];
            }
            if d <= 0.0 || !d.is_finite() {
                return None;
            }
            let d = d.sqrt();
            l[(j, j)] = d;
            for i in j + 1..n {
                let mut s = self[(i, j)];
                for k in 0..j {
                    s -= l[(i, k)] * l[(j, k)];
                }
                l[(i, j)] = s / d;
            }
        }
        Some(l)
    }

    /// Inverse and log-determinant of a symmetric positive definite
    /// matrix; `None` when it isn't positive definite.
    pub fn spd_inverse(&self) -> Option<(Mat, f64)> {
        let l = self.cholesky()?;
        let n = self.rows;
        let log_det = 2.0 * (0..n).map(|i| l[(i, i)].ln()).sum::<f64>();
        // L⁻¹ by forward substitution, then A⁻¹ = L⁻ᵀ L⁻¹.
        let mut li = Mat::zeros(n, n);
        for c in 0..n {
            for i in c..n {
                let mut s = if i == c { 1.0 } else { 0.0 };
                for k in c..i {
                    s -= l[(i, k)] * li[(k, c)];
                }
                li[(i, c)] = s / l[(i, i)];
            }
        }
        let mut inv = Mat::zeros(n, n);
        for i in 0..n {
            for j in 0..=i {
                let mut s = 0.0;
                for k in i..n {
                    s += li[(k, i)] * li[(k, j)];
                }
                inv[(i, j)] = s;
                inv[(j, i)] = s;
            }
        }
        Some((inv, log_det))
    }

    /// Eigenvalues and eigenvectors (columns) of a symmetric matrix by
    /// cyclic Jacobi rotations.
    pub fn sym_eigen(&self) -> (Vec<f64>, Mat) {
        let n = self.rows;
        let mut a = self.clone();
        let mut v = Mat::identity(n);
        for _sweep in 0..100 {
            let mut off = 0.0;
            let mut total = 0.0;
            for p in 0..n {
                total += a[(p, p)] * a[(p, p)];
                for q in p + 1..n {
                    off += a[(p, q)] * a[(p, q)];
                }
            }
            if off <= 1e-30 * total.max(1e-300) {
                break;
            }
            for p in 0..n {
                for q in p + 1..n {
                    let apq = a[(p, q)];
                    if apq.abs() < 1e-300 {
                        continue;
                    }
                    let theta = (a[(q, q)] - a[(p, p)]) / (2.0 * apq);
                    let t = if theta == 0.0 {
                        1.0
                    } else {
                        theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt())
                    };
                    let c = 1.0 / (t * t + 1.0).sqrt();
                    let s = t * c;
                    for k in 0..n {
                        let akp = a[(k, p)];
                        let akq = a[(k, q)];
                        a[(k, p)] = c * akp - s * akq;
                        a[(k, q)] = s * akp + c * akq;
                    }
                    for k in 0..n {
                        let apk = a[(p, k)];
                        let aqk = a[(q, k)];
                        a[(p, k)] = c * apk - s * aqk;
                        a[(q, k)] = s * apk + c * aqk;
                    }
                    for k in 0..n {
                        let vkp = v[(k, p)];
                        let vkq = v[(k, q)];
                        v[(k, p)] = c * vkp - s * vkq;
                        v[(k, q)] = s * vkp + c * vkq;
                    }
                }
            }
        }
        ((0..n).map(|i| a[(i, i)]).collect(), v)
    }

    /// `A^power` of a symmetric positive semidefinite matrix through its
    /// eigen decomposition (negative eigenvalues set to zero; `None` when
    /// a negative power meets a zero eigenvalue).
    pub fn sym_power(&self, power: f64) -> Option<Mat> {
        let (ev, v) = self.sym_eigen();
        let n = self.rows;
        let mut d = Vec::with_capacity(n);
        for &e in &ev {
            let e = e.max(0.0);
            if power < 0.0 && e <= 1e-14 * ev.iter().fold(0.0f64, |m, x| m.max(x.abs())) {
                return None;
            }
            d.push(e.powf(power));
        }
        Some(Mat::from_fn(n, n, |i, j| {
            (0..n).map(|k| v[(i, k)] * d[k] * v[(j, k)]).sum()
        }))
    }
}

/// LU decomposition with partial pivoting.
struct Lu {
    a: Mat,
    perm: Vec<usize>,
}

impl Lu {
    fn new(m: &Mat) -> Option<Lu> {
        assert_eq!(m.rows, m.cols, "LU of a square matrix");
        let n = m.rows;
        let mut a = m.clone();
        let mut perm: Vec<usize> = (0..n).collect();
        let scale = m
            .data
            .iter()
            .fold(0.0f64, |s, x| s.max(x.abs()))
            .max(1e-300);
        for k in 0..n {
            let (p, big) = (k..n)
                .map(|i| (i, a[(i, k)].abs()))
                .fold((k, -1.0), |b, x| if x.1 > b.1 { x } else { b });
            if big <= 1e-13 * scale || !big.is_finite() {
                return None;
            }
            if p != k {
                for c in 0..n {
                    a.data.swap(k * n + c, p * n + c);
                }
                perm.swap(k, p);
            }
            let d = a[(k, k)];
            for i in k + 1..n {
                let f = a[(i, k)] / d;
                a[(i, k)] = f;
                if f != 0.0 {
                    for c in k + 1..n {
                        let v = a[(k, c)];
                        a[(i, c)] -= f * v;
                    }
                }
            }
        }
        Some(Lu { a, perm })
    }

    fn solve(&self, b: &Mat) -> Mat {
        let n = self.a.rows;
        let mut x = Mat::zeros(n, b.cols);
        for col in 0..b.cols {
            let mut y: Vec<f64> = (0..n).map(|i| b[(self.perm[i], col)]).collect();
            for i in 0..n {
                let mut s = y[i];
                for k in 0..i {
                    s -= self.a[(i, k)] * y[k];
                }
                y[i] = s;
            }
            for i in (0..n).rev() {
                let mut s = y[i];
                for k in i + 1..n {
                    s -= self.a[(i, k)] * y[k];
                }
                y[i] = s / self.a[(i, i)];
            }
            for i in 0..n {
                x[(i, col)] = y[i];
            }
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a3() -> Mat {
        Mat {
            rows: 3,
            cols: 3,
            data: vec![4.0, 1.0, 0.5, 1.0, 3.0, 0.2, 0.5, 0.2, 2.0],
        }
    }

    #[test]
    fn inverses_agree() {
        let a = a3();
        let inv = a.inverse().unwrap();
        let (spd, log_det) = a.spd_inverse().unwrap();
        let id = a.mul(&inv);
        for i in 0..3 {
            for j in 0..3 {
                let want = if i == j { 1.0 } else { 0.0 };
                assert!((id[(i, j)] - want).abs() < 1e-12);
                assert!((spd[(i, j)] - inv[(i, j)]).abs() < 1e-12);
            }
        }
        let (ev, _) = a.sym_eigen();
        let prod: f64 = ev.iter().product();
        assert!((log_det.exp() - prod).abs() < 1e-9);
        assert!(Mat::zeros(2, 2).inverse().is_none());
    }

    #[test]
    fn square_root() {
        let a = a3();
        let r = a.sym_power(0.5).unwrap();
        let back = r.mul(&r);
        assert!(back.sub(&a).data.iter().all(|x| x.abs() < 1e-10));
        let ri = a.sym_power(-0.5).unwrap();
        let id = ri.mul(&r);
        for i in 0..3 {
            assert!((id[(i, i)] - 1.0).abs() < 1e-10);
        }
    }
}
