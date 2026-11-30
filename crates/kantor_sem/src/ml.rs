//! Maximum likelihood: the fit function, its gradient and expected
//! information, Fisher scoring with step halving, and starting values.
//!
//! F = Σ_g w_g [ln|Σ_g| + tr(S_g Σ_g⁻¹) − ln|S_g| − p], w_g = n_g / n,
//! chi² = n F. With the Wishart likelihood (AMOS, LISREL) S_g divides by
//! N_g − 1 and n_g = N_g − 1; with the normal one by N_g and n_g = N_g.

use crate::linalg::Mat;
use crate::spec::{Implied, Kind, Mats, Spec};

/// One group's sample moments.
#[derive(Clone, Debug)]
pub struct Sample {
    pub s: Mat,
    pub s_inv: Mat,
    pub s_logdet: f64,
    /// n_g: the multiplier of F_g in chi².
    pub n: f64,
    /// N_g: the group's cases.
    pub nobs: f64,
}

impl Sample {
    pub fn new(s: Mat, n: f64, nobs: f64) -> Option<Sample> {
        let (s_inv, s_logdet) = s.spd_inverse()?;
        Some(Sample {
            s,
            s_inv,
            s_logdet,
            n,
            nobs,
        })
    }
}

pub fn total_n(samples: &[Sample]) -> f64 {
    samples.iter().map(|s| s.n).sum()
}

/// One group's F at the implied Σ; `None` when Σ isn't positive definite.
fn group_f(sample: &Sample, sigma: &Mat) -> Option<(f64, Mat)> {
    let (m, logdet) = sigma.spd_inverse()?;
    let p = sigma.rows;
    let mut tr = 0.0;
    for i in 0..p {
        for j in 0..p {
            tr += sample.s[(i, j)] * m[(j, i)];
        }
    }
    Some((logdet + tr - sample.s_logdet - p as f64, m))
}

/// F at `theta`; `None` when a Σ isn't positive definite or I − B is
/// singular.
pub fn objective(spec: &Spec, samples: &[Sample], theta: &[f64]) -> Option<f64> {
    let n = total_n(samples);
    let mut f = 0.0;
    for (mats, s) in spec.mats(theta).iter().zip(samples) {
        let imp = Implied::of(mats)?;
        f += s.n / n * group_f(s, &imp.sigma)?.0;
    }
    f.is_finite().then_some(f)
}

/// Per group: the implied moments, Σ⁻¹ and R = Σ⁻¹ (Σ − S) Σ⁻¹.
pub struct State {
    pub mats: Vec<Mats>,
    pub implied: Vec<Implied>,
    pub inv: Vec<Mat>,
    pub r: Vec<Mat>,
    pub f: f64,
}

impl State {
    pub fn new(spec: &Spec, samples: &[Sample], theta: &[f64]) -> Option<State> {
        let n = total_n(samples);
        let mats = spec.mats(theta);
        let mut implied = Vec::new();
        let mut inv = Vec::new();
        let mut r = Vec::new();
        let mut f = 0.0;
        for (m, s) in mats.iter().zip(samples) {
            let imp = Implied::of(m)?;
            let (fg, mi) = group_f(s, &imp.sigma)?;
            f += s.n / n * fg;
            let diff = imp.sigma.sub(&s.s);
            r.push(mi.mul(&diff).mul(&mi));
            inv.push(mi);
            implied.push(imp);
        }
        Some(State {
            mats,
            implied,
            inv,
            r,
            f,
        })
    }
}

/// A parameter's derivative pieces in each group it appears in:
/// `(group, u, v, Σ⁻¹u, Σ⁻¹v)`.
type Pieces = Vec<(usize, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>)>;

fn pieces(st: &State, slots: &[(usize, Kind)]) -> Pieces {
    slots
        .iter()
        .map(|&(g, kind)| {
            let (u, v) = st.implied[g].pieces(kind);
            let mu = st.inv[g].mul_vec(&u);
            let mv = st.inv[g].mul_vec(&v);
            (g, u, v, mu, mv)
        })
        .collect()
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// E[∂²F/∂θ_k∂θ_l] between two parameters (weighted by group).
fn info_pair(a: &Pieces, b: &Pieces, w: &[f64]) -> f64 {
    let mut s = 0.0;
    for (ga, _, _, mua, mva) in a {
        for (gb, ub, vb, _, _) in b {
            if ga != gb {
                continue;
            }
            // tr(M (u vᵀ + v uᵀ) M (c dᵀ + d cᵀ)) = 2[(uᵀMd)(vᵀMc) + (uᵀMc)(vᵀMd)].
            s += w[*ga] * 2.0 * (dot(mua, vb) * dot(mva, ub) + dot(mua, ub) * dot(mva, vb));
        }
    }
    s
}

/// ∂F/∂θ.
fn grad_of(a: &Pieces, st: &State, w: &[f64]) -> f64 {
    a.iter()
        .map(|(g, u, v, _, _)| w[*g] * 2.0 * dot(u, &st.r[*g].mul_vec(v)))
        .sum()
}

fn weights(samples: &[Sample]) -> Vec<f64> {
    let n = total_n(samples);
    samples.iter().map(|s| s.n / n).collect()
}

/// The free parameters' expected information E[∂²F] and gradient.
pub fn info_grad(spec: &Spec, samples: &[Sample], st: &State) -> (Mat, Vec<f64>) {
    let w = weights(samples);
    let ps: Vec<Pieces> = spec
        .params
        .iter()
        .map(|p| {
            let slots: Vec<(usize, Kind)> = p.slots.iter().map(|s| (s.group, s.kind)).collect();
            pieces(st, &slots)
        })
        .collect();
    let q = ps.len();
    let mut h = Mat::zeros(q, q);
    for k in 0..q {
        for l in 0..=k {
            let v = info_pair(&ps[k], &ps[l], &w);
            h[(k, l)] = v;
            h[(l, k)] = v;
        }
    }
    let g = ps.iter().map(|p| grad_of(p, st, &w)).collect();
    (h, g)
}

/// For cells not in the model (modification indices): the gradient, the
/// information with themselves and with every free parameter.
pub fn extra_info(
    spec: &Spec,
    samples: &[Sample],
    st: &State,
    extra: &[(usize, Kind)],
) -> Vec<(f64, f64, Vec<f64>)> {
    let w = weights(samples);
    let ps: Vec<Pieces> = spec
        .params
        .iter()
        .map(|p| {
            let slots: Vec<(usize, Kind)> = p.slots.iter().map(|s| (s.group, s.kind)).collect();
            pieces(st, &slots)
        })
        .collect();
    extra
        .iter()
        .map(|&e| {
            let pe = pieces(st, &[e]);
            let g = grad_of(&pe, st, &w);
            let hee = info_pair(&pe, &pe, &w);
            let hef = ps.iter().map(|p| info_pair(&pe, p, &w)).collect();
            (g, hee, hef)
        })
        .collect()
}

/// How the estimation ended.
#[derive(Clone, Debug)]
pub struct Fitted {
    pub theta: Vec<f64>,
    pub f: f64,
    pub iterations: usize,
    pub converged: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FitError {
    /// The start isn't admissible (Σ not positive definite).
    BadStart,
    /// The information matrix is singular: parameter k can't be told
    /// apart from the others.
    NotIdentified(usize),
}

/// Solve the symmetric system `h x = b`; `Err(k)` names the first
/// parameter whose column depends on the earlier ones.
pub fn solve_info(h: &Mat, b: &[f64]) -> Result<Vec<f64>, usize> {
    let q = h.rows;
    if q == 0 {
        return Ok(Vec::new());
    }
    // Scale to unit diagonal so the singularity test is relative.
    let d: Vec<f64> = (0..q).map(|i| h[(i, i)].max(0.0).sqrt()).collect();
    if let Some(k) = d.iter().position(|&x| x <= 0.0 || !x.is_finite()) {
        return Err(k);
    }
    let hs = Mat::from_fn(q, q, |i, j| h[(i, j)] / (d[i] * d[j]));
    match hs.cholesky() {
        Some(l) => {
            if (0..q).any(|i| l[(i, i)] < 1e-7) {
                return Err((0..q).find(|&i| l[(i, i)] < 1e-7).unwrap_or(0));
            }
            let bs: Vec<f64> = b.iter().zip(&d).map(|(x, s)| x / s).collect();
            let mut y = vec![0.0; q];
            for i in 0..q {
                let mut s = bs[i];
                for k in 0..i {
                    s -= l[(i, k)] * y[k];
                }
                y[i] = s / l[(i, i)];
            }
            let mut x = vec![0.0; q];
            for i in (0..q).rev() {
                let mut s = y[i];
                for k in i + 1..q {
                    s -= l[(k, i)] * x[k];
                }
                x[i] = s / l[(i, i)];
            }
            Ok(x.iter().zip(&d).map(|(x, s)| x / s).collect())
        }
        None => {
            // Find the first dependent column (Gram–Schmidt on the scaled
            // matrix's leading blocks).
            for k in 1..=q {
                let idx: Vec<usize> = (0..k).collect();
                if hs.select(&idx, &idx).cholesky().is_none() {
                    return Err(k - 1);
                }
            }
            Err(q - 1)
        }
    }
}

/// Fisher scoring from `start` until the gradient vanishes.
pub fn fit(
    spec: &Spec,
    samples: &[Sample],
    start: Vec<f64>,
    max_iter: usize,
) -> Result<Fitted, FitError> {
    let mut theta = start;
    let mut st = State::new(spec, samples, &theta).ok_or(FitError::BadStart)?;
    let mut iterations = 0;
    let mut converged = false;
    while iterations < max_iter {
        let (h, g) = info_grad(spec, samples, &st);
        let gmax = g.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        if gmax < 1e-10 {
            converged = true;
            break;
        }
        let neg: Vec<f64> = g.iter().map(|x| -x).collect();
        let delta = solve_info(&h, &neg).map_err(FitError::NotIdentified)?;
        iterations += 1;
        let mut step = 1.0;
        let mut moved = false;
        for _ in 0..40 {
            let trial: Vec<f64> = theta
                .iter()
                .zip(&delta)
                .map(|(t, d)| t + step * d)
                .collect();
            if let Some(next) = State::new(spec, samples, &trial)
                && next.f <= st.f + 1e-13 * st.f.abs().max(1.0)
            {
                let change = delta
                    .iter()
                    .zip(&theta)
                    .fold(0.0f64, |m, (d, t)| m.max((step * d).abs() / (1.0 + t.abs())));
                theta = trial;
                st = next;
                moved = true;
                if change < 1e-12 {
                    converged = true;
                }
                break;
            }
            step *= 0.5;
        }
        if converged {
            break;
        }
        if !moved {
            // No step lowers F any more: at the optimum within rounding
            // when the gradient is small.
            converged = gmax < 1e-6;
            break;
        }
    }
    if !converged && iterations >= max_iter {
        let (_, g) = info_grad(spec, samples, &st);
        converged = g.iter().all(|x| x.abs() < 1e-6);
    }
    Ok(Fitted {
        theta,
        f: st.f,
        iterations,
        converged,
    })
}

/// Starting values from the sample covariances: loadings from triads of
/// covariances in each block, the constructs' covariances from the
/// between-block covariances, paths by regression on those, error
/// variances as what the loadings leave.
pub fn start(spec: &Spec, samples: &[Sample]) -> Vec<f64> {
    let per_group: Vec<Mats> = samples.iter().map(|s| start_group(spec, &s.s)).collect();
    let mut out = Vec::with_capacity(spec.q());
    for p in &spec.params {
        let v: f64 = p
            .slots
            .iter()
            .map(|s| per_group[s.group].get(s.kind))
            .sum::<f64>()
            / p.slots.len() as f64;
        out.push(v);
    }
    if State::new(spec, samples, &out).is_none() {
        return simple_start(spec, samples);
    }
    out
}

/// lavaan's "simple" start: loadings 1, error variances half the
/// indicator's variance, construct variances 0.05, paths 0.
fn simple_start(spec: &Spec, samples: &[Sample]) -> Vec<f64> {
    spec.params
        .iter()
        .map(|p| {
            let s = p.slots[0];
            let sm = &samples[s.group].s;
            match s.kind {
                Kind::Load(..) => 1.0,
                Kind::Beta(..) => 0.0,
                Kind::Psi(a, b) if a == b => 0.05,
                Kind::Psi(..) => 0.0,
                Kind::Theta(a, b) if a == b => 0.5 * sm[(a, a)],
                Kind::Theta(..) => 0.0,
            }
        })
        .collect()
}

fn start_group(spec: &Spec, s: &Mat) -> Mats {
    let m = spec.m();
    let mut mats = spec.base.clone();
    // Loadings for a construct of variance 1.
    let mut raw = vec![vec![]; m];
    for (k, block) in spec.blocks.iter().enumerate() {
        let b = block.len();
        let mut l = vec![0.0; b];
        for (x, &i) in block.iter().enumerate() {
            let sii = s[(i, i)].max(1e-12);
            let mut acc = 0.0;
            let mut count = 0;
            for (y, &j) in block.iter().enumerate() {
                for (z, &kk) in block.iter().enumerate() {
                    if y == x || z == x || z <= y {
                        continue;
                    }
                    let sjk = s[(j, kk)];
                    if sjk.abs() > 1e-12 {
                        acc += (s[(i, j)] * s[(i, kk)] / sjk).abs();
                        count += 1;
                    }
                }
            }
            let l2 = if count > 0 {
                acc / count as f64
            } else if b == 2 {
                s[(block[0], block[1])].abs()
            } else {
                sii
            };
            let l2 = l2.clamp(0.05 * sii, 0.95 * sii);
            let sign = if x == 0 || s[(i, block[0])] >= 0.0 {
                1.0
            } else {
                -1.0
            };
            l[x] = sign * l2.sqrt();
        }
        if b == 1 {
            l[0] = s[(block[0], block[0])].max(1e-12).sqrt();
        }
        raw[k] = l;
    }
    // The constructs' correlations from the between-block covariances.
    let mut corr = Mat::identity(m);
    for k in 0..m {
        for c in 0..k {
            let mut acc = 0.0;
            let mut count = 0;
            for (x, &i) in spec.blocks[k].iter().enumerate() {
                for (y, &j) in spec.blocks[c].iter().enumerate() {
                    if i == j {
                        continue;
                    }
                    acc += s[(i, j)] / (raw[k][x] * raw[c][y]);
                    count += 1;
                }
            }
            let r = if count > 0 { acc / count as f64 } else { 0.0 };
            let r = r.clamp(-0.9, 0.9);
            corr[(k, c)] = r;
            corr[(c, k)] = r;
        }
    }
    if corr.cholesky().is_none() {
        corr = Mat::identity(m);
    }
    // Each construct's scale: the marker's loading, or 1 with unit
    // variance.
    let scale: Vec<f64> = (0..m)
        .map(|k| {
            let marker = spec.blocks[k].first().copied();
            match marker {
                Some(i) if spec.base.lam[(i, k)] == 1.0 => raw[k][0],
                _ => 1.0,
            }
        })
        .collect();
    for (k, block) in spec.blocks.iter().enumerate() {
        for (x, &i) in block.iter().enumerate() {
            if spec.is_free(0, Kind::Load(i, k)) {
                mats.lam[(i, k)] = raw[k][x] / scale[k];
            }
        }
    }
    // Covariances of the constructs on their scales.
    let cov = Mat::from_fn(m, m, |k, c| corr[(k, c)] * scale[k] * scale[c]);
    // Paths by regression of each endogenous construct on its predictors.
    for t in 0..m {
        let preds: Vec<usize> = (0..m)
            .filter(|&f| spec.is_free(0, Kind::Beta(t, f)))
            .collect();
        if preds.is_empty() {
            continue;
        }
        let cpp = cov.select(&preds, &preds);
        let cpt = Mat::from_fn(preds.len(), 1, |r, _| cov[(preds[r], t)]);
        let b = cpp.solve(&cpt);
        let mut explained = 0.0;
        for (r, &f) in preds.iter().enumerate() {
            let beta = b.as_ref().map_or(0.0, |b| b[(r, 0)]);
            mats.beta[(t, f)] = beta;
            explained += beta * cpt[(r, 0)];
        }
        let resid = (cov[(t, t)] - explained).max(0.1 * cov[(t, t)]);
        mats.psi[(t, t)] = resid;
    }
    for k in 0..m {
        if !spec.endo[k] && spec.is_free(0, Kind::psi(k, k)) {
            mats.psi[(k, k)] = cov[(k, k)];
        }
        for c in 0..k {
            if spec.is_free(0, Kind::psi(k, c)) {
                let v = if spec.endo[k] || spec.endo[c] {
                    0.0
                } else {
                    cov[(k, c)]
                };
                mats.set(Kind::psi(k, c), v);
            }
        }
    }
    // Error variances: what the construct leaves.
    for i in 0..spec.p() {
        if spec.single.contains(&i) {
            continue;
        }
        let mut common = 0.0;
        for k in 0..m {
            let l = mats.lam[(i, k)];
            common += l * l * cov[(k, k)];
        }
        let sii = s[(i, i)];
        mats.theta[(i, i)] = (sii - common).max(0.1 * sii);
    }
    mats
}
