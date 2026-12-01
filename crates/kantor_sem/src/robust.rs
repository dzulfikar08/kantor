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
//! - Both across groups, and the scaled chi² difference of nested models
//!   (Satorra & Bentler 2001, lavaan's `lavTestLRT`).

use crate::linalg::Mat;
use crate::ml::{self, Case, Sample, State};
use crate::spec::{Implied, Spec};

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

/// Satorra–Bentler (MLM) of `spec` at its estimates `st`, one or more
/// groups: `groups[g]` holds group g's complete cases (n_g × p row-major).
/// With a mean structure Γ and W include the means (lavaan's NACOV with
/// third-order moments); across groups W = ⊕ f_g W_g and Γ = ⊕ Γ_g / f_g,
/// f_g = n_g / n.
pub fn satorra_bentler(spec: &Spec, st: &State, groups: &[(&[f64], usize)]) -> Option<Scaled> {
    let p = spec.p();
    let idx = vech_index(p);
    let k = idx.len();
    let mp = if spec.means { p } else { 0 };
    let kk = mp + k;
    let q = spec.q();
    let ntot: f64 = groups.iter().map(|g| g.1 as f64).sum();
    let mut a = Mat::zeros(q, q);
    let mut middle = Mat::zeros(q, q);
    let mut tr_wg = 0.0;
    let mut trb = 0.0;
    for (g, &(x, n)) in groups.iter().enumerate() {
        let nf = n as f64;
        let fg = nf / ntot;
        let mean: Vec<f64> = (0..p)
            .map(|j| (0..n).map(|r| x[r * p + j]).sum::<f64>() / nf)
            .collect();
        let mut s = Mat::zeros(p, p);
        for r in 0..n {
            for i in 0..p {
                let di = x[r * p + i] - mean[i];
                for j in 0..=i {
                    s[(i, j)] += di * (x[r * p + j] - mean[j]);
                }
            }
        }
        for i in 0..p {
            for j in 0..=i {
                let v = s[(i, j)] / nf;
                s[(i, j)] = v;
                s[(j, i)] = v;
            }
        }
        // Γ: covariances of the centred indicators and their products.
        let mut gamma = Mat::zeros(kk, kk);
        let mut z = vec![0.0; kk];
        for r in 0..n {
            for i in 0..mp {
                z[i] = x[r * p + i] - mean[i];
            }
            for (a, &(i, j)) in idx.iter().enumerate() {
                z[mp + a] = (x[r * p + i] - mean[i]) * (x[r * p + j] - mean[j]) - s[(i, j)];
            }
            for a in 0..kk {
                let za = z[a];
                let row = &mut gamma.data[a * kk..(a + 1) * kk];
                for (gv, zb) in row.iter_mut().zip(&z) {
                    *gv += za * zb;
                }
            }
        }
        for v in &mut gamma.data {
            *v /= nf;
        }
        // The model's derivatives in this group.
        let imp = &st.implied[g];
        let mut delta = Mat::zeros(kk, q);
        for (c, param) in spec.params.iter().enumerate() {
            for slot in param.slots.iter().filter(|sl| sl.group == g) {
                if Implied::moves_sigma(slot.kind) {
                    let (u, v) = imp.pieces(slot.kind);
                    for (a, &(i, j)) in idx.iter().enumerate() {
                        delta[(mp + a, c)] += u[i] * v[j] + v[i] * u[j];
                    }
                }
                if mp > 0
                    && let Some(dm) = imp.mean_piece(slot.kind)
                {
                    for i in 0..p {
                        delta[(i, c)] += dm[i];
                    }
                }
            }
        }
        let inv = st.inv(g);
        let wc = weight(inv, &idx);
        let w = Mat::from_fn(kk, kk, |r, c| match (r < mp, c < mp) {
            (true, true) => inv[(r, c)],
            (false, false) => wc[(r - mp, c - mp)],
            _ => 0.0,
        });
        for x in 0..kk {
            for y in 0..kk {
                tr_wg += w[(x, y)] * gamma[(y, x)];
            }
        }
        let wd = w.mul(&delta);
        let ag = delta.t().mul(&wd);
        let mg = wd.t().mul(&gamma.mul(&wd));
        for (t, (av, mv)) in a.data.iter_mut().zip(middle.data.iter_mut()).enumerate() {
            *av += fg * ag.data[t];
            *mv += fg * mg.data[t];
        }
        // The baseline model: Σ = diag(S), only the variances free (its
        // means are free, so they drop out).
        let gc = gamma.select(&(mp..kk).collect::<Vec<_>>(), &(mp..kk).collect::<Vec<_>>());
        let mb = Mat::from_fn(p, p, |i, j| if i == j { 1.0 / s[(i, i)] } else { 0.0 });
        let wb = weight(&mb, &idx);
        let mut db = Mat::zeros(k, p);
        for (a, &(i, j)) in idx.iter().enumerate() {
            if i == j {
                db[(a, i)] = 1.0;
            }
        }
        trb += trace_u_gamma(&wb, &db, &gc)?.0;
    }
    let (ainv, _) = a.spd_inverse()?;
    let mut tr2 = 0.0;
    for x in 0..q {
        for y in 0..q {
            tr2 += ainv[(x, y)] * middle[(y, x)];
        }
    }
    let df = spec.df() as f64;
    let mut acov = ainv.mul(&middle).mul(&ainv);
    for v in &mut acov.data {
        *v /= ntot;
    }
    let dfb = (groups.len() * p * (p - 1) / 2) as f64;
    Some(Scaled {
        c: (tr_wg - tr2) / df,
        c_baseline: trb / dfb,
        acov,
    })
}

/// The observed information E = ½ ∂²F (per case, weighted across
/// groups) and the scores' cross-products B = Σ_g f_g Σ sᵢsᵢᵀ / N_g of
/// `spec` at `theta`; `cases[g]` are group g's cases.
fn info_and_meat(
    spec: &Spec,
    samples: &[Sample],
    theta: &[f64],
    cases: &[&[Case]],
) -> Option<(Mat, Mat)> {
    let mut e = ml::observed_hessian(spec, samples, theta)?;
    for v in &mut e.data {
        *v *= 0.5;
    }
    let q = theta.len();
    let ntot = ml::total_n(samples);
    let mut b = Mat::zeros(q, q);
    for (g, cs) in cases.iter().enumerate() {
        let sc = ml::scores(spec, samples, theta, g, cs)?;
        let w = samples[g].n / ntot / cs.len() as f64;
        for row in &sc {
            for i in 0..q {
                if row[i] == 0.0 {
                    continue;
                }
                for j in 0..=i {
                    b[(i, j)] += w * row[i] * row[j];
                }
            }
        }
    }
    for i in 0..q {
        for j in 0..i {
            b[(j, i)] = b[(i, j)];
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
fn h0_trace(
    spec: &Spec,
    samples: &[Sample],
    theta: &[f64],
    cases: &[&[Case]],
) -> Option<(f64, Mat)> {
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

/// One group's saturated and independence models with their estimates.
pub struct H1<'a> {
    pub sat: (&'a Spec, &'a [f64]),
    pub base: (&'a Spec, &'a [f64]),
}

/// `cases[g]` and `h1[g]`: group g's cases and its saturated and
/// independence models (Mplus' variant: tr(B₁A₁⁻¹) per group, as
/// lavaan's `yuan.bentler.mplus`).
pub fn yuan_bentler(
    spec: &Spec,
    samples: &[Sample],
    theta: &[f64],
    cases: &[&[Case]],
    h1: &[H1],
) -> Option<YuanBentler> {
    let ntot = ml::total_n(samples);
    let (tr0, sand) = h0_trace(spec, samples, theta, cases)?;
    let mut tr1 = 0.0;
    let mut trb = 0.0;
    let mut dfb = 0.0;
    for (g, h) in h1.iter().enumerate() {
        let one = std::slice::from_ref(&samples[g]);
        let cg = &cases[g..=g];
        tr1 += h0_trace(h.sat.0, one, h.sat.1, cg)?.0;
        trb += h0_trace(h.base.0, one, h.base.1, cg)?.0;
        dfb += h.base.0.df() as f64;
    }
    let df = spec.df() as f64;
    let mut acov = sand;
    for v in &mut acov.data {
        *v /= ntot;
    }
    Some(YuanBentler {
        c: (tr1 - tr0) / df,
        c_baseline: (tr1 - trb) / dfb,
        acov,
    })
}

/// lavaan's `lavTestLRT` for nested models fitted with a scaled test
/// (Satorra & Bentler 2001): `(t0, df0, c0)` the more restricted model's
/// unscaled chi², df and scaling factor, `(t1, df1, c1)` the other's.
/// Returns (Δchi² scaled, Δdf, p, cd); NaN when cd isn't positive.
pub fn sb2001(t0: f64, df0: i64, c0: f64, t1: f64, df1: i64, c1: f64) -> (f64, i64, f64, f64) {
    let ddf = df0 - df1;
    if ddf <= 0 {
        return (f64::NAN, ddf, f64::NAN, f64::NAN);
    }
    let cd = (df0 as f64 * c0 - df1 as f64 * c1) / ddf as f64;
    if cd.is_nan() || cd <= 0.0 {
        return (f64::NAN, ddf, f64::NAN, cd);
    }
    let t = ((t0 - t1) / cd).max(0.0);
    (t, ddf, kantor_stats::dist::chi2_upper(t, ddf as f64), cd)
}
