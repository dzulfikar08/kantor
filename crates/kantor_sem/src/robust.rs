//! Satorra–Bentler scaled chi² and robust (sandwich) standard errors
//! (lavaan's MLM): Γ from the fourth-order moments, U = W − WΔ(ΔᵀWΔ)⁻¹ΔᵀW
//! with W the normal-theory weight at Σ̂, scaling c = tr(UΓ)/df.

use crate::linalg::Mat;
use crate::ml::State;
use crate::spec::Spec;

pub struct Scaled {
    /// c of the model and of the baseline (independence) model.
    pub c: f64,
    pub c_baseline: f64,
    /// Robust covariance matrix of the estimates.
    pub acov: Mat,
}

/// The pairs (i ≥ j) in vech order.
fn vech_index(p: usize) -> Vec<(usize, usize)> {
    let mut v = Vec::with_capacity(p * (p + 1) / 2);
    for j in 0..p {
        for i in j..p {
            v.push((i, j));
        }
    }
    v
}

/// The normal-theory weight matrix: vech(A)ᵀ W vech(B) = ½ tr(MAMB).
fn weight(m: &Mat, idx: &[(usize, usize)]) -> Mat {
    let k = idx.len();
    Mat::from_fn(k, k, |a, b| {
        let (i, j) = idx[a];
        let (kk, l) = idx[b];
        let f = match (i == j, kk == l) {
            (false, false) => 1.0,
            (true, true) => 0.25,
            _ => 0.5,
        };
        f * (m[(i, kk)] * m[(j, l)] + m[(i, l)] * m[(j, kk)])
    })
}

/// tr(U Γ) for U = W − WΔ (ΔᵀWΔ)⁻¹ ΔᵀW; also returns (ΔᵀWΔ)⁻¹ and WΔ.
fn trace_u_gamma(w: &Mat, delta: &Mat, gamma: &Mat) -> Option<(f64, Mat, Mat)> {
    let wd = w.mul(delta);
    let a = delta.t().mul(&wd);
    let (ainv, _) = a.spd_inverse()?;
    let k = w.rows;
    // tr(WΓ) − tr(A⁻¹ (WΔ)ᵀ Γ (WΔ)).
    let mut tr_wg = 0.0;
    for x in 0..k {
        for y in 0..k {
            tr_wg += w[(x, y)] * gamma[(y, x)];
        }
    }
    let gwd = gamma.mul(&wd);
    let inner = wd.t().mul(&gwd);
    let mut tr2 = 0.0;
    for x in 0..ainv.rows {
        for y in 0..ainv.rows {
            tr2 += ainv[(x, y)] * inner[(y, x)];
        }
    }
    Some((tr_wg - tr2, ainv, wd))
}

/// `x`: the cases (n × p), `s`: their covariance matrix (divisor n).
pub fn satorra_bentler(spec: &Spec, st: &State, x: &[f64], n: usize, s: &Mat) -> Option<Scaled> {
    let p = spec.p();
    let idx = vech_index(p);
    let k = idx.len();
    let nf = n as f64;
    let mean: Vec<f64> = (0..p)
        .map(|j| (0..n).map(|r| x[r * p + j]).sum::<f64>() / nf)
        .collect();
    // Γ: covariances of the products of centred indicators.
    let mut gamma = Mat::zeros(k, k);
    let mut z = vec![0.0; k];
    for r in 0..n {
        for (a, &(i, j)) in idx.iter().enumerate() {
            z[a] = (x[r * p + i] - mean[i]) * (x[r * p + j] - mean[j]);
        }
        for a in 0..k {
            let za = z[a];
            let row = &mut gamma.data[a * k..(a + 1) * k];
            for (g, zb) in row.iter_mut().zip(&z) {
                *g += za * zb;
            }
        }
    }
    let svech: Vec<f64> = idx.iter().map(|&(i, j)| s[(i, j)]).collect();
    for a in 0..k {
        for b in 0..k {
            gamma[(a, b)] = gamma[(a, b)] / nf - svech[a] * svech[b];
        }
    }
    // The model.
    let q = spec.q();
    let mut delta = Mat::zeros(k, q);
    for (c, param) in spec.params.iter().enumerate() {
        for slot in &param.slots {
            let (u, v) = st.implied[slot.group].pieces(slot.kind);
            for (a, &(i, j)) in idx.iter().enumerate() {
                delta[(a, c)] += u[i] * v[j] + v[i] * u[j];
            }
        }
    }
    let w = weight(&st.inv[0], &idx);
    let (tr, ainv, wd) = trace_u_gamma(&w, &delta, &gamma)?;
    let df = spec.df() as f64;
    let c = tr / df;
    let middle = wd.t().mul(&gamma).mul(&wd);
    let mut acov = ainv.mul(&middle).mul(&ainv);
    for v in &mut acov.data {
        *v /= nf;
    }
    // The baseline model: Σ = diag(S), only the variances free.
    let mb = Mat::from_fn(p, p, |i, j| if i == j { 1.0 / s[(i, i)] } else { 0.0 });
    let wb = weight(&mb, &idx);
    let mut db = Mat::zeros(k, p);
    for (a, &(i, j)) in idx.iter().enumerate() {
        if i == j {
            db[(a, i)] = 1.0;
        }
    }
    let (trb, _, _) = trace_u_gamma(&wb, &db, &gamma)?;
    let dfb = (p * (p - 1) / 2) as f64;
    Some(Scaled {
        c,
        c_baseline: trb / dfb,
        acov,
    })
}
