//! Robust statistics.
//!
//! - Satorra–Bentler scaled chi² and robust (sandwich) standard errors
//!   (lavaan's MLM): Γ from the fourth-order moments, U = W −
//!   WΔ(ΔᵀWΔ)⁻¹ΔᵀW with W the normal-theory weight at Σ̂, scaling c =
//!   tr(UΓ)/df.
//! - Yuan–Bentler (lavaan's and Mplus' MLR, also with FIML): Huber–White
//!   standard errors E⁻¹ B E⁻¹ / N from the observed information E and the
//!   casewise scores' cross-products B, and the scaling c = (tr(B₁A₁⁻¹) −
//!   tr(B₀E⁻¹)) / df with A₁, B₁ the saturated model's information and
//!   scores at its estimates (Mplus' variant).

use crate::linalg::Mat;
use crate::ml::{self, Case, Sample, State};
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
    let w = weight(st.inv(0), &idx);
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

/// The observed information per case E = ½ ∂²F and the scores'
/// cross-products B = Σ sᵢsᵢᵀ / N of `spec` at `theta` (one group).
fn info_and_meat(
    spec: &Spec,
    samples: &[Sample],
    theta: &[f64],
    cases: &[Case],
) -> Option<(Mat, Mat)> {
    let mut e = ml::observed_hessian(spec, samples, theta)?;
    for v in &mut e.data {
        *v *= 0.5;
    }
    let sc = ml::scores(spec, samples, theta, 0, cases)?;
    let q = theta.len();
    let n = cases.len() as f64;
    let mut b = Mat::zeros(q, q);
    for row in &sc {
        for i in 0..q {
            for j in 0..=i {
                b[(i, j)] += row[i] * row[j];
            }
        }
    }
    for i in 0..q {
        for j in 0..=i {
            let v = b[(i, j)] / n;
            b[(i, j)] = v;
            b[(j, i)] = v;
        }
    }
    Some((e, b))
}

fn trace_prod(a: &Mat, b: &Mat) -> f64 {
    let mut t = 0.0;
    for i in 0..a.rows {
        for j in 0..a.cols {
            t += a[(i, j)] * b[(j, i)];
        }
    }
    t
}

/// tr(B E⁻¹) of a model at its estimates, and E⁻¹ B E⁻¹.
fn h0_trace(spec: &Spec, samples: &[Sample], theta: &[f64], cases: &[Case]) -> Option<(f64, Mat)> {
    let (e, b) = info_and_meat(spec, samples, theta, cases)?;
    let (einv, _) = e.spd_inverse()?;
    let tr = trace_prod(&b, &einv);
    let sand = einv.mul(&b).mul(&einv);
    Some((tr, sand))
}

/// Yuan–Bentler's scaled statistics of a model and of its baseline.
pub struct YuanBentler {
    pub c: f64,
    pub c_baseline: f64,
    /// Huber–White covariance matrix of the estimates.
    pub acov: Mat,
}

/// `sat` and `base`: the saturated and independence models with their
/// estimates; `df`, `df_base` their degrees of freedom.
pub fn yuan_bentler(
    spec: &Spec,
    samples: &[Sample],
    theta: &[f64],
    cases: &[Case],
    sat: (&Spec, &[f64]),
    base: (&Spec, &[f64]),
) -> Option<YuanBentler> {
    let n = cases.len() as f64;
    let (tr0, sand) = h0_trace(spec, samples, theta, cases)?;
    let (tr1, _) = h0_trace(sat.0, samples, sat.1, cases)?;
    let (trb, _) = h0_trace(base.0, samples, base.1, cases)?;
    let df = spec.df() as f64;
    let dfb = base.0.df() as f64;
    let mut acov = sand;
    for v in &mut acov.data {
        *v /= n;
    }
    Some(YuanBentler {
        c: (tr1 - tr0) / df,
        c_baseline: (tr1 - trb) / dfb,
        acov,
    })
}
