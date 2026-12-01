//! Ordinal indicators (lavaan's and Mplus' WLSMV): each indicator's
//! thresholds from its answers' cumulative shares, polychoric
//! correlations by maximum likelihood given the thresholds (two-step),
//! their asymptotic covariance matrix Γ from the casewise scores (Muthén
//! 1984), the model fitted to the correlations by diagonally weighted
//! least squares (W = diag(Γ)⁻¹, the delta parameterization: each
//! latent response variable has variance 1), robust standard errors
//! E⁻¹ ΔᵀWΓWΔ E⁻¹ / (N − 1) and the mean- and variance-adjusted
//! (scaled-shifted) chi² (Asparouhov & Muthén 2010). chi² is (N − 1) F,
//! as lavaan.

use kantor_pls::{Data, Missing, Model, SemOptions};
use kantor_stats::dist::{chi2_upper, normal_cdf, normal_quantile};

use crate::Error;
use crate::bvn;
use crate::estimate::{
    Warnings, derive, disturbance_labels, effects_of, estimates_of, improper, prepare,
    reported_cells, smc_of, table, validity,
};
use crate::fit::{Fit, Robust};
use crate::linalg::Mat;
use crate::ml::{self, Sample};
use crate::normality;
use crate::results::*;
use crate::spec::{Implied, Mats, Spec};

/// Below this a cell's probability counts as empty (lavaan's
/// ε^(2/3)).
fn tiny() -> f64 {
    f64::EPSILON.powf(2.0 / 3.0)
}

fn phi(x: f64) -> f64 {
    if x.is_finite() {
        (-0.5 * x * x).exp() / (2.0 * std::f64::consts::PI).sqrt()
    } else {
        0.0
    }
}

/// Thresholds with −∞ and +∞ around them.
fn bounds(th: &[f64]) -> Vec<f64> {
    let mut b = Vec::with_capacity(th.len() + 2);
    b.push(f64::NEG_INFINITY);
    b.extend_from_slice(th);
    b.push(f64::INFINITY);
    b
}

/// The cells' probabilities, densities' corner sums and their
/// derivatives' corner sums for correlation `r`.
struct Cells {
    p: Vec<Vec<f64>>,
    d: Vec<Vec<f64>>,
    g: Vec<Vec<f64>>,
}

fn cells(ta: &[f64], tb: &[f64], r: f64) -> Cells {
    let (a, b) = (bounds(ta), bounds(tb));
    let (ka, kb) = (a.len() - 1, b.len() - 1);
    let rho = r.clamp(-0.9999, 0.9999);
    let s = 1.0 - rho * rho;
    let guv = |u: f64, v: f64| {
        if !u.is_finite() || !v.is_finite() {
            return 0.0;
        }
        bvn::density(u, v, r)
            * ((u * v * s - rho * (u * u - 2.0 * rho * u * v + v * v) + rho * s) / (s * s))
    };
    let corner = |f: &dyn Fn(f64, f64) -> f64, i: usize, j: usize| {
        f(a[i + 1], b[j + 1]) - f(a[i], b[j + 1]) - f(a[i + 1], b[j]) + f(a[i], b[j])
    };
    let cdf = |u: f64, v: f64| bvn::cdf(u, v, r);
    let den = |u: f64, v: f64| bvn::density(u, v, r);
    let mut out = Cells {
        p: vec![vec![0.0; kb]; ka],
        d: vec![vec![0.0; kb]; ka],
        g: vec![vec![0.0; kb]; ka],
    };
    for i in 0..ka {
        for j in 0..kb {
            out.p[i][j] = corner(&cdf, i, j).max(tiny());
            out.d[i][j] = corner(&den, i, j);
            out.g[i][j] = corner(&guv, i, j);
        }
    }
    out
}

/// d log L / dr and d² log L / dr² of a table of frequencies.
fn derivs(freq: &[Vec<f64>], c: &Cells) -> (f64, f64) {
    let (mut g, mut h) = (0.0, 0.0);
    for (i, row) in freq.iter().enumerate() {
        for (j, &f) in row.iter().enumerate() {
            let p = c.p[i][j];
            if f == 0.0 || p <= tiny() {
                continue;
            }
            g += f * c.d[i][j] / p;
            h += f * c.g[i][j] / p - f * c.d[i][j] * c.d[i][j] / (p * p);
        }
    }
    (g, h)
}

/// The polychoric correlation of a table given the thresholds.
fn polychoric(freq: &[Vec<f64>], ta: &[f64], tb: &[f64], start: f64) -> f64 {
    // Cells too unlikely to count are left out of the derivatives (as
    // lavaan), so the bounds' derivatives say nothing: Newton from the
    // start, bisection when a step leaves the bracket.
    let grad = |r: f64| derivs(freq, &cells(ta, tb, r));
    let (mut lo, mut hi) = (-0.999, 0.999);
    let mut r = if start.is_finite() {
        start.clamp(-0.99, 0.99)
    } else {
        0.0
    };
    for _ in 0..200 {
        let (g, h) = grad(r);
        if g > 0.0 {
            lo = r;
        } else {
            hi = r;
        }
        let mut next = if h < 0.0 { r - g / h } else { f64::NAN };
        if !(next > lo && next < hi) {
            next = 0.5 * (lo + hi);
        }
        let step = (next - r).abs();
        r = next;
        if step < 1e-14 || hi - lo < 1e-15 {
            break;
        }
    }
    r
}

/// The answers coded 1..K per indicator and their categories' values.
struct Coded {
    y: Vec<Vec<usize>>,
    k: Vec<usize>,
}

fn code(x: &[f64], n: usize, p: usize, names: &[String]) -> Result<Coded, Error> {
    let mut y = vec![vec![0usize; p]; n];
    let mut k = vec![0; p];
    for j in 0..p {
        let mut vals: Vec<f64> = (0..n).map(|r| x[r * p + j]).collect();
        vals.sort_by(f64::total_cmp);
        vals.dedup();
        if vals.len() < 2 {
            return Err(Error::Data(format!(
                "{} has the same answer in every case",
                names[j]
            )));
        }
        if vals.len() > 10 {
            return Err(Error::Data(format!(
                "{} has {} different answers: treat it as continuous (ordinal indicators have up to 10 categories)",
                names[j],
                vals.len()
            )));
        }
        for r in 0..n {
            let v = x[r * p + j];
            y[r][j] = vals.iter().position(|&a| a == v).unwrap_or(0) + 1;
        }
        k[j] = vals.len();
    }
    Ok(Coded { y, k })
}

/// The pairs (i > j) in the order of lavaan's vech without the
/// diagonal.
fn pair_list(p: usize) -> Vec<(usize, usize)> {
    let mut v = Vec::new();
    for j in 0..p {
        for i in j + 1..p {
            v.push((i, j));
        }
    }
    v
}

/// What the first steps give: thresholds, polychoric correlations, the
/// correlations' asymptotic covariance matrix Γ and the thresholds'
/// variances.
struct Moments {
    th: Vec<Vec<f64>>,
    r: Mat,
    pairs: Vec<(usize, usize)>,
    gamma: Mat,
    th_var: Vec<Vec<f64>>,
}

fn moments(c: &Coded, n: usize, p: usize) -> Result<Moments, Error> {
    let nf = n as f64;
    // Thresholds.
    let th: Vec<Vec<f64>> = (0..p)
        .map(|j| {
            let mut cum = 0.0;
            (1..c.k[j])
                .map(|cat| {
                    cum += c.y.iter().filter(|row| row[j] == cat).count() as f64;
                    normal_quantile(cum / nf)
                })
                .collect()
        })
        .collect();
    let pairs = pair_list(p);
    // Pearson correlations of the codes as starting values.
    let mean: Vec<f64> = (0..p)
        .map(|j| c.y.iter().map(|r| r[j] as f64).sum::<f64>() / nf)
        .collect();
    let pearson = |a: usize, b: usize| {
        let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
        for row in &c.y {
            let (u, v) = (row[a] as f64 - mean[a], row[b] as f64 - mean[b]);
            sab += u * v;
            saa += u * u;
            sbb += v * v;
        }
        sab / (saa * sbb).sqrt()
    };
    let mut r = Mat::identity(p);
    for &(a, b) in &pairs {
        let mut f = vec![vec![0.0; c.k[b]]; c.k[a]];
        for row in &c.y {
            f[row[a] - 1][row[b] - 1] += 1.0;
        }
        // lavaan's zero_add = c(0.5, 0): only a 2 × 2 table with one empty
        // cell gets 0.5, keeping the margins.
        if c.k[a] == 2 && c.k[b] == 2 {
            let zeros: Vec<(usize, usize)> = (0..2)
                .flat_map(|i| (0..2).map(move |j| (i, j)))
                .filter(|&(i, j)| f[i][j] == 0.0)
                .collect();
            if zeros.len() == 2 {
                return Err(Error::Data(format!(
                    "the answers to two binary indicators (columns {} and {}) never disagree or never agree: their polychoric correlation is ±1",
                    a + 1,
                    b + 1
                )));
            }
            if zeros.len() == 1 {
                let (i, j) = zeros[0];
                let s = if i == j { 1.0 } else { -1.0 };
                f[0][0] += 0.5 * s;
                f[1][1] += 0.5 * s;
                f[0][1] -= 0.5 * s;
                f[1][0] -= 0.5 * s;
            }
        }
        let rho = polychoric(&f, &th[a], &th[b], pearson(a, b));
        r[(a, b)] = rho;
        r[(b, a)] = rho;
    }
    // Casewise scores of the thresholds.
    let nth: Vec<usize> = (0..p).map(|j| c.k[j] - 1).collect();
    let b: Vec<Vec<f64>> = th.iter().map(|t| bounds(t)).collect();
    let sc_th = |i: usize, j: usize| -> Vec<f64> {
        let cat = c.y[i][j];
        let t = &b[j];
        let pr = normal_cdf(t[cat]) - normal_cdf(t[cat - 1]);
        let mut s = vec![0.0; nth[j]];
        if cat <= nth[j] {
            s[cat - 1] = phi(t[cat]) / pr;
        }
        if cat >= 2 {
            s[cat - 2] = -phi(t[cat - 1]) / pr;
        }
        s
    };
    let scores_th: Vec<Vec<Vec<f64>>> = (0..n)
        .map(|i| (0..p).map(|j| sc_th(i, j)).collect())
        .collect();
    // A11 per indicator (the scores' cross-products) and its inverse.
    let mut th_var = Vec::with_capacity(p);
    let mut z_th: Vec<Vec<Vec<f64>>> = vec![Vec::with_capacity(p); n];
    for j in 0..p {
        let k = nth[j];
        let mut a = Mat::zeros(k, k);
        for s in &scores_th {
            for x in 0..k {
                for y in 0..k {
                    a[(x, y)] += s[j][x] * s[j][y];
                }
            }
        }
        let (inv, _) = a.spd_inverse().ok_or_else(|| {
            Error::Data(format!(
                "the thresholds of indicator {} can't be estimated",
                j + 1
            ))
        })?;
        let mut var = vec![0.0; k];
        for (i, s) in scores_th.iter().enumerate() {
            let z = inv.mul_vec(&s[j]);
            for x in 0..k {
                var[x] += z[x] * z[x];
            }
            z_th[i].push(z);
        }
        th_var.push(var.iter().map(|v| v * nf).collect());
    }
    // The correlations' casewise influence: (score − A21 z_th) / A22.
    let np = pairs.len();
    let mut z = vec![vec![0.0; np]; n];
    for (q, &(a, bb)) in pairs.iter().enumerate() {
        let rho = r[(a, bb)];
        let cl = cells(&th[a], &th[bb], rho);
        let s = (1.0 - rho * rho).sqrt();
        let (ta, tb) = (&b[a], &b[bb]);
        let g = |x: f64, lo: f64, hi: f64| -> f64 {
            if !x.is_finite() {
                return 0.0;
            }
            let up = if hi.is_finite() {
                normal_cdf((hi - rho * x) / s)
            } else {
                1.0
            };
            let dn = if lo.is_finite() {
                normal_cdf((lo - rho * x) / s)
            } else {
                0.0
            };
            phi(x) * (up - dn)
        };
        let mut sc = vec![0.0; n];
        let mut dta = vec![vec![0.0; nth[a]]; n];
        let mut dtb = vec![vec![0.0; nth[bb]]; n];
        for i in 0..n {
            let (ca, cb) = (c.y[i][a], c.y[i][bb]);
            let pr = cl.p[ca - 1][cb - 1];
            sc[i] = cl.d[ca - 1][cb - 1] / pr;
            if ca <= nth[a] {
                dta[i][ca - 1] = g(ta[ca], tb[cb - 1], tb[cb]) / pr;
            }
            if ca >= 2 {
                dta[i][ca - 2] = -g(ta[ca - 1], tb[cb - 1], tb[cb]) / pr;
            }
            if cb <= nth[bb] {
                dtb[i][cb - 1] = g(tb[cb], ta[ca - 1], ta[ca]) / pr;
            }
            if cb >= 2 {
                dtb[i][cb - 2] = -g(tb[cb - 1], ta[ca - 1], ta[ca]) / pr;
            }
        }
        let mut a21a = vec![0.0; nth[a]];
        let mut a21b = vec![0.0; nth[bb]];
        let mut a22 = 0.0;
        for i in 0..n {
            for x in 0..nth[a] {
                a21a[x] += sc[i] * dta[i][x];
            }
            for x in 0..nth[bb] {
                a21b[x] += sc[i] * dtb[i][x];
            }
            a22 += sc[i] * sc[i];
        }
        if a22 <= 0.0 {
            return Err(Error::Data(
                "a polychoric correlation can't be estimated (an empty table)".into(),
            ));
        }
        for i in 0..n {
            let corr: f64 = a21a
                .iter()
                .zip(&z_th[i][a])
                .map(|(x, y)| x * y)
                .sum::<f64>()
                + a21b
                    .iter()
                    .zip(&z_th[i][bb])
                    .map(|(x, y)| x * y)
                    .sum::<f64>();
            z[i][q] = (sc[i] - corr) / a22;
        }
    }
    // Γ = N Σ zᵢzᵢᵀ.
    let mut gamma = Mat::zeros(np, np);
    for zi in &z {
        for x in 0..np {
            let zx = zi[x];
            if zx == 0.0 {
                continue;
            }
            let row = &mut gamma.data[x * np..(x + 1) * np];
            for (gv, zy) in row.iter_mut().zip(zi) {
                *gv += zx * zy;
            }
        }
    }
    for v in &mut gamma.data {
        *v *= nf;
    }
    Ok(Moments {
        th,
        r,
        pairs,
        gamma,
        th_var,
    })
}

/// The model's correlations at `theta` (off-diagonal, in `pairs`' order)
/// and their derivatives (np × q).
fn model_corr(spec: &Spec, theta: &[f64], pairs: &[(usize, usize)]) -> Option<(Vec<f64>, Mat)> {
    let mats = spec.mats(theta).remove(0);
    let imp = Implied::of(&mats)?;
    let sigma: Vec<f64> = pairs.iter().map(|&(i, j)| imp.sigma[(i, j)]).collect();
    let q = spec.q();
    let mut delta = Mat::zeros(pairs.len(), q);
    for (c, param) in spec.params.iter().enumerate() {
        for slot in &param.slots {
            if !Implied::moves_sigma(slot.kind) {
                continue;
            }
            let (u, v) = imp.pieces(slot.kind);
            for (a, &(i, j)) in pairs.iter().enumerate() {
                delta[(a, c)] += u[i] * v[j] + v[i] * u[j];
            }
        }
    }
    Some((sigma, delta))
}

fn dwls_f(s: &[f64], sigma: &[f64], w: &[f64]) -> f64 {
    s.iter()
        .zip(sigma)
        .zip(w)
        .map(|((a, b), w)| w * (a - b) * (a - b))
        .sum()
}

/// Gauss–Newton on F = Σ w (s − σ)².
fn fit_dwls(
    spec: &Spec,
    s: &[f64],
    w: &[f64],
    pairs: &[(usize, usize)],
    start: Vec<f64>,
    max_iter: usize,
) -> Result<(Vec<f64>, f64, usize, bool), Error> {
    let mut theta = start;
    let (mut sigma, mut delta) = model_corr(spec, &theta, pairs)
        .ok_or_else(|| Error::Estimation("no admissible starting values".into()))?;
    let mut f = dwls_f(s, &sigma, w);
    let q = theta.len();
    let mut converged = false;
    let mut it = 0;
    while it < max_iter {
        let mut e = Mat::zeros(q, q);
        let mut g = vec![0.0; q];
        for (a, (&sa, &sg)) in s.iter().zip(&sigma).enumerate() {
            let res = w[a] * (sa - sg);
            for k in 0..q {
                let dk = delta[(a, k)];
                if dk == 0.0 {
                    continue;
                }
                g[k] += dk * res;
                for l in 0..=k {
                    e[(k, l)] += w[a] * dk * delta[(a, l)];
                }
            }
        }
        for k in 0..q {
            for l in 0..k {
                e[(l, k)] = e[(k, l)];
            }
        }
        let gmax = g.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        if gmax < 1e-11 {
            converged = true;
            break;
        }
        let step = ml::solve_info(&e, &g).map_err(|k| {
            let what = spec
                .params
                .get(k)
                .map_or_else(String::new, |p| spec.describe(p.slots[0].kind));
            Error::Model(format!(
                "the model is not identified: {what} can't be estimated apart from the other parameters"
            ))
        })?;
        it += 1;
        let mut t = 1.0;
        let mut moved = false;
        for _ in 0..40 {
            let trial: Vec<f64> = theta.iter().zip(&step).map(|(a, d)| a + t * d).collect();
            if let Some((sg, dl)) = model_corr(spec, &trial, pairs) {
                let ft = dwls_f(s, &sg, w);
                if ft <= f + 1e-13 * f.max(1.0) {
                    let change = step
                        .iter()
                        .zip(&theta)
                        .fold(0.0f64, |m, (d, x)| m.max((t * d).abs() / (1.0 + x.abs())));
                    theta = trial;
                    sigma = sg;
                    delta = dl;
                    f = ft;
                    moved = true;
                    converged = change < 1e-12;
                    break;
                }
            }
            t *= 0.5;
        }
        if converged || !moved {
            converged = converged || gmax < 1e-7;
            break;
        }
    }
    Ok((theta, f, it, converged))
}

/// The matrices at `theta` with each ordinal indicator's error variance 1
/// minus what the constructs explain.
fn delta_mats(spec: &Spec, theta: &[f64]) -> Option<Mats> {
    let mut mats = spec.mats(theta).remove(0);
    let fixed = spec.ordinal_fixed();
    for &i in &fixed {
        mats.theta[(i, i)] = 0.0;
    }
    let imp = Implied::of(&mats)?;
    for &i in &fixed {
        mats.theta[(i, i)] = 1.0 - imp.sigma[(i, i)];
    }
    Some(mats)
}

pub fn estimate(data: &Data, model: &Model, opts: &SemOptions) -> Result<SemResults, Error> {
    if opts.missing == Missing::Fiml {
        return Err(Error::Unsupported(
            "WLSMV (ordinal indicators) uses complete cases: choose listwise deletion instead of FIML".into(),
        ));
    }
    let mut o = opts.clone();
    o.means = false;
    o.missing = Missing::Listwise;
    let spec = Spec::new(model, &o, 1)?;
    if let Some(i) = (0..spec.p()).find(|&i| !spec.ordinal[i]) {
        return Err(Error::Unsupported(format!(
            "WLSMV here needs every indicator ordinal: {} isn't marked ordinal",
            spec.ind[i]
        )));
    }
    if let Some(&i) = spec.single.first() {
        return Err(Error::Unsupported(format!(
            "{} is a construct's only indicator: with ordinal indicators every construct needs two or more",
            spec.ind[i]
        )));
    }
    let p = spec.p();
    if p > 60 {
        return Err(Error::Unsupported(format!(
            "WLSMV is computed for up to 60 indicators; this model has {p}"
        )));
    }
    let (x, kept) = prepare(data, &spec.ind, &o)?;
    let n = kept.len();
    let nf = n as f64;
    let coded = code(&x, n, p, &spec.ind)?;
    let mom = moments(&coded, n, p)?;
    let np = mom.pairs.len();
    let s: Vec<f64> = mom.pairs.iter().map(|&(i, j)| mom.r[(i, j)]).collect();
    let w: Vec<f64> = (0..np).map(|a| 1.0 / mom.gamma[(a, a)]).collect();
    let df = np as i64 - spec.q() as i64;
    if df < 0 {
        return Err(Error::Model(format!(
            "the model is not identified: {} free parameters but only {np} correlations (df = {df})",
            spec.q()
        )));
    }
    let start_sample = Sample {
        s: mom.r.clone(),
        mean: vec![0.0; p],
        constant: 0.0,
        n: nf,
        nobs: nf,
        blocks: Vec::new(),
    };
    let start = ml::start_values(&spec, std::slice::from_ref(&start_sample));
    let (theta, f, iterations, converged) =
        fit_dwls(&spec, &s, &w, &mom.pairs, start, o.max_iterations.max(1))?;
    let mut warn = Warnings {
        text: Vec::new(),
        codes: Vec::new(),
    };
    if !converged {
        warn.add(
            "not_converged",
            &[&iterations.to_string()],
            format!(
                "the estimation did not converge in {iterations} iterations: the estimates can't be trusted"
            ),
        );
    }
    let (sigma, delta) = model_corr(&spec, &theta, &mom.pairs)
        .ok_or_else(|| Error::Estimation("the solution is not admissible".into()))?;
    let q = spec.q();
    // E = ΔᵀWΔ, the sandwich, and the traces of UΓ.
    let wd = Mat::from_fn(np, q, |a, k| w[a] * delta[(a, k)]);
    let e = delta.t().mul(&wd);
    let einv = e.spd_inverse().map(|(i, _)| i);
    let n1 = nf - 1.0;
    let mut se = vec![f64::NAN; q];
    let mut robust = None;
    if let Some(ei) = &einv {
        let gwd = mom.gamma.mul(&wd);
        let meat = wd.t().mul(&gwd);
        let acov = ei.mul(&meat).mul(ei);
        for k in 0..q {
            se[k] = (acov[(k, k)] / n1).max(0.0).sqrt();
        }
        // G̃ = W½ΓW½, Q = W½Δ: tr(UΓ) = tr G̃ − tr(E⁻¹ QᵀG̃Q),
        // tr(UΓ)² = ‖G̃‖² − 2 tr(E⁻¹ XᵀX) + tr(E⁻¹ QᵀX E⁻¹ QᵀX), X = G̃Q.
        let sw: Vec<f64> = w.iter().map(|x| x.sqrt()).collect();
        let gt = Mat::from_fn(np, np, |a, b| sw[a] * mom.gamma[(a, b)] * sw[b]);
        let qm = Mat::from_fn(np, q, |a, k| sw[a] * delta[(a, k)]);
        let xm = gt.mul(&qm);
        let qx = qm.t().mul(&xm);
        let xx = xm.t().mul(&xm);
        let tr = |m: &Mat| (0..m.rows).map(|i| m[(i, i)]).sum::<f64>();
        let gt_tr = tr(&gt);
        let gt_ss: f64 = gt.data.iter().map(|v| v * v).sum();
        let kqx = ei.mul(&qx);
        let t1 = gt_tr - tr(&kqx);
        let t2 = gt_ss - 2.0 * tr(&ei.mul(&xx)) + tr(&kqx.mul(&kqx));
        robust = Some((t1, t2, gt_tr, gt_ss));
    } else {
        warn.add(
            "singular_information",
            &[],
            "the information matrix is singular: standard errors can't be computed (the model may not be identified)".into(),
        );
    }
    let mats = delta_mats(&spec, &theta)
        .ok_or_else(|| Error::Estimation("the solution is not admissible".into()))?;
    let cells = reported_cells(&spec, 0);
    let d = derive(&spec, &mats, &cells)
        .ok_or_else(|| Error::Estimation("the solution is not admissible".into()))?;
    let mut estimates = estimates_of(&spec, &mats, &cells, &d.std, &se, None, 0);
    improper(&spec, &estimates, &d, &mut warn);
    for (j, th) in mom.th.iter().enumerate() {
        for (k, &t) in th.iter().enumerate() {
            let se = (mom.th_var[j][k] / n1).sqrt();
            let cr = t / se;
            estimates.push(Estimate {
                kind: ParamKind::Threshold,
                from: spec.ind[j].clone(),
                to: format!("t{}", k + 1),
                free: true,
                estimate: t,
                se,
                cr,
                p: kantor_stats::dist::normal_two_tailed(cr),
                std: t,
                robust_se: None,
                boot: None,
                boot_std: None,
                label: None,
            });
        }
    }
    let smc = smc_of(&spec, &d);
    let (effects, indirect, specific, _, _) = effects_of(&spec, &mats, &d);

    // Fit.
    let nth: usize = mom.th.iter().map(Vec::len).sum();
    let dff = df as f64;
    let chi2 = n1 * f;
    let chib = n1 * s.iter().zip(&w).map(|(r, w)| w * r * r).sum::<f64>();
    let dfb = np as f64;
    let pstar = (p * (p + 1) / 2) as f64;
    let res2: f64 = s.iter().zip(&sigma).map(|(a, b)| (a - b) * (a - b)).sum();
    let dd = (chi2 - dff).max(0.0);
    let db = (chib - dfb).max(dd);
    let nfi = 1.0 - chi2 / chib;
    let cfi = if db > 0.0 { 1.0 - dd / db } else { 1.0 };
    let pratio = dff / dfb;
    let mut fit = Fit {
        npar: q + nth,
        moments: np + nth,
        df,
        chi2,
        p: if df > 0 {
            chi2_upper(chi2, dff)
        } else {
            f64::NAN
        },
        cmin_df: chi2 / dff,
        fmin: f / 2.0,
        n: n1,
        baseline_chi2: chib,
        baseline_df: np as i64,
        rmr: f64::NAN,
        srmr: (res2 / pstar).sqrt(),
        gfi: f64::NAN,
        agfi: f64::NAN,
        pgfi: f64::NAN,
        nfi,
        rfi: 1.0 - (chi2 / dff) / (chib / dfb),
        ifi: (chib - chi2) / (chib - dff),
        tli: (chib / dfb - chi2 / dff) / (chib / dfb - 1.0),
        cfi,
        pratio,
        pnfi: pratio * nfi,
        pcfi: pratio * cfi,
        ncp: dd,
        rmsea: if df > 0 {
            (dd / (dff * n1)).sqrt()
        } else {
            f64::NAN
        },
        rmsea_lo90: f64::NAN,
        rmsea_hi90: f64::NAN,
        pclose: f64::NAN,
        aic: f64::NAN,
        bic: f64::NAN,
        ecvi: f64::NAN,
        hoelter05: f64::NAN,
        hoelter01: f64::NAN,
        robust: None,
        bollen_stine_p: None,
    };
    if let Some((t1, t2, bt1, bt2)) = robust
        && df > 0
    {
        let a = (dff / t2).sqrt();
        let shift = dff - a * t1;
        let ts = a * chi2 + shift;
        let ab = (dfb / bt2).sqrt();
        let tb = ab * chib + dfb - ab * bt1;
        let dd = (ts - dff).max(0.0);
        let db = (tb - dfb).max(dd);
        fit.robust = Some(Robust {
            method: "scaled_shifted".into(),
            chi2: ts,
            scaling: 1.0 / a,
            shift: Some(shift),
            p: chi2_upper(ts, dff),
            baseline_chi2: tb,
            baseline_scaling: 1.0 / ab,
            cfi: if db > 0.0 { 1.0 - dd / db } else { 1.0 },
            tli: (tb / dfb - ts / dff) / (tb / dfb - 1.0),
            rmsea: (dd / (dff * n1)).sqrt(),
            rmsea_lo90: crate::fit::rmsea_ci(ts, dff, n1, 1).0,
            rmsea_hi90: crate::fit::rmsea_ci(ts, dff, n1, 1).1,
        });
    }

    let imp = &d.imp;
    let validity = validity(&spec, &estimates, &imp.phi, &mom.r);
    let ind = &spec.ind;
    let sample_cov = table(ind, ind, |i, j| mom.r[(i, j)]);
    let implied_cov = table(ind, ind, |i, j| imp.sigma[(i, j)]);
    let residual_cov = table(ind, ind, |i, j| mom.r[(i, j)] - imp.sigma[(i, j)]);
    let std_residuals = table(ind, ind, |_, _| f64::NAN);
    if opts.bootstrap.as_ref().is_some_and(|b| b.samples > 0) {
        warn.add(
            "wlsmv_no_bootstrap",
            &[],
            "the bootstrap isn't run with WLSMV: its standard errors are already robust".into(),
        );
    }
    let normality = normality::normality(&x, n, p, ind);
    let outliers = normality::outliers(&x, n, p, &kept, 100);
    if n < 200 {
        warn.add(
            "wlsmv_small_sample",
            &[&n.to_string()],
            format!("{n} cases: WLSMV needs about 200 or more for stable polychoric correlations"),
        );
    }
    let m = spec.m();
    Ok(SemResults {
        n,
        rows: data.rows(),
        estimator: "WLSMV".into(),
        missing: Missing::Listwise,
        missing_cases: data.rows() - n,
        normality_n: n,
        means: false,
        likelihood: kantor_pls::Likelihood::Normal,
        identification: o.identification,
        indicators: spec.ind.clone(),
        error_labels: (1..=p).map(|i| format!("e{i}")).collect(),
        constructs: spec.fac.clone(),
        endogenous: (0..m)
            .filter(|&k| spec.endo[k])
            .map(|k| spec.fac[k].clone())
            .collect(),
        disturbance_labels: disturbance_labels(&spec),
        converged,
        iterations,
        estimates,
        smc,
        effects,
        indirect,
        specific_indirect: specific,
        fit,
        validity,
        sample_cov,
        implied_cov,
        residual_cov,
        std_residuals,
        modification: Vec::new(),
        mi_threshold: o.mi_threshold,
        normality,
        outliers,
        bootstrap: None,
        multigroup: None,
        nested: None,
        warnings: warn.text,
        warning_codes: warn.codes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polychoric_of_independent_answers_is_near_zero() {
        // A 3 × 3 table of independent answers.
        let f = vec![
            vec![10.0, 20.0, 10.0],
            vec![20.0, 40.0, 20.0],
            vec![10.0, 20.0, 10.0],
        ];
        let t = [normal_quantile(0.25), normal_quantile(0.75)];
        let r = polychoric(&f, &t, &t, 0.1);
        assert!(r.abs() < 1e-10, "{r}");
    }
}
