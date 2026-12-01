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

/// The indicators as the first step sees them: ordinal ones coded
/// 1..K, continuous ones as they are.
struct Coded {
    /// Ordinal answers coded 1..K (0 for continuous indicators).
    y: Vec<Vec<usize>>,
    /// Categories per indicator (0: continuous).
    k: Vec<usize>,
    /// The raw values (n × p row-major).
    x: Vec<f64>,
}

/// The answers' distinct values per indicator.
pub(crate) fn categories(x: &[f64], n: usize, p: usize) -> Vec<Vec<f64>> {
    (0..p)
        .map(|j| {
            let mut vals: Vec<f64> = (0..n).map(|r| x[r * p + j]).collect();
            vals.sort_by(f64::total_cmp);
            vals.dedup();
            vals
        })
        .collect()
}

/// `cats`: every group's categories (multigroup), else this data's.
fn code(
    x: &[f64],
    n: usize,
    p: usize,
    names: &[String],
    ordinal: &[bool],
    cats: Option<&[Vec<f64>]>,
) -> Result<Coded, Error> {
    let mut y = vec![vec![0usize; p]; n];
    let mut k = vec![0; p];
    let own = categories(x, n, p);
    for j in 0..p {
        let vals = cats.map_or_else(|| own[j].clone(), |c| c[j].clone());
        if ordinal[j] && own[j].len() < vals.len() {
            return Err(Error::Data(format!(
                "{} doesn't have every answer in each group: merge rare answers or leave the group out (thresholds are compared across groups)",
                names[j]
            )));
        }
        if vals.len() < 2 {
            return Err(Error::Data(format!(
                "{} has the same answer in every case",
                names[j]
            )));
        }
        if !ordinal[j] {
            continue;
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
    Ok(Coded {
        y,
        k,
        x: x.to_vec(),
    })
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

/// What the first steps give (Muthén 1984, as lavaan): thresholds of the
/// ordinal indicators, means and variances (divisor N) of the
/// continuous ones, the correlations (polychoric, polyserial, Pearson)
/// as covariances on the continuous indicators' scales, and the
/// asymptotic covariance matrix Γ of the statistics the model fits:
/// the continuous indicators' variances (`rows` (i, i)), then every
/// pair (i, j) (`rows` (i, j), lavaan's order).
struct Moments {
    th: Vec<Vec<f64>>,
    /// The indicators' covariance matrix as fitted (ordinal ones on the
    /// latent responses' scale, variance 1).
    r: Mat,
    /// The fitted statistics: continuous variances, then the pairs.
    rows: Vec<(usize, usize)>,
    gamma: Mat,
    th_var: Vec<Vec<f64>>,
    /// Continuous indicators: mean and its N·var.
    means: Vec<Option<(f64, f64)>>,
    /// Every statistic (thresholds, continuous means, then `rows`) with
    /// its value and Γ (multigroup, where thresholds are compared).
    pub(crate) full: Option<(Vec<FullRow>, Vec<f64>, Mat)>,
}

/// A first-step statistic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FullRow {
    /// Threshold k of an ordinal indicator.
    Th(usize, usize),
    /// A continuous indicator's mean.
    Mean(usize),
    /// A continuous indicator's variance.
    Var(usize),
    /// A pair's correlation (covariance on continuous scales).
    Pair(usize, usize),
}

impl Moments {
    /// The variance rows' count (the pairs follow).
    fn nvar(&self) -> usize {
        self.rows.iter().take_while(|(i, j)| i == j).count()
    }
}

/// One case's scores of a pair's log-likelihood: ∂/∂ρ and ∂/∂ of either
/// indicator's first-step parameters (thresholds or mean, then its
/// variance when continuous).
struct PairScores {
    rho: Vec<f64>,
    a: Vec<Vec<f64>>,
    b: Vec<Vec<f64>>,
}

/// Polychoric scores (a, b ordinal).
fn polychoric_scores(c: &Coded, a: usize, bb: usize, th: &[Vec<f64>], rho: f64) -> PairScores {
    let n = c.y.len();
    let (nta, ntb) = (th[a].len(), th[bb].len());
    let cl = cells(&th[a], &th[bb], rho);
    let s = (1.0 - rho * rho).sqrt();
    let (ta, tb) = (bounds(&th[a]), bounds(&th[bb]));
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
    let mut out = PairScores {
        rho: vec![0.0; n],
        a: vec![vec![0.0; nta]; n],
        b: vec![vec![0.0; ntb]; n],
    };
    for i in 0..n {
        let (ca, cb) = (c.y[i][a], c.y[i][bb]);
        let pr = cl.p[ca - 1][cb - 1];
        out.rho[i] = cl.d[ca - 1][cb - 1] / pr;
        if ca <= nta {
            out.a[i][ca - 1] = g(ta[ca], tb[cb - 1], tb[cb]) / pr;
        }
        if ca >= 2 {
            out.a[i][ca - 2] = -g(ta[ca - 1], tb[cb - 1], tb[cb]) / pr;
        }
        if cb <= ntb {
            out.b[i][cb - 1] = g(tb[cb], ta[ca - 1], ta[ca]) / pr;
        }
        if cb >= 2 {
            out.b[i][cb - 2] = -g(tb[cb - 1], ta[ca - 1], ta[ca]) / pr;
        }
    }
    out
}

/// Pearson scores (both continuous) of the bivariate normal
/// log-likelihood: a and b get [∂/∂mean, ∂/∂variance].
fn pearson_scores(
    c: &Coded,
    p: usize,
    a: usize,
    b: usize,
    mv: &[(f64, f64)],
    rho: f64,
) -> PairScores {
    let n = c.y.len();
    let ((ma, va), (mb, vb)) = (mv[a], mv[b]);
    let (sa, sb) = (va.sqrt(), vb.sqrt());
    let r2 = 1.0 - rho * rho;
    let mut out = PairScores {
        rho: vec![0.0; n],
        a: vec![vec![0.0; 2]; n],
        b: vec![vec![0.0; 2]; n],
    };
    for i in 0..n {
        let (u, w) = (c.x[i * p + a] - ma, c.x[i * p + b] - mb);
        let q = u * u / va - 2.0 * rho * u * w / (sa * sb) + w * w / vb;
        out.rho[i] = rho / r2 + u * w / (sa * sb * r2) - q * rho / (r2 * r2);
        out.a[i][0] = (u / va - rho * w / (sa * sb)) / r2;
        out.b[i][0] = (w / vb - rho * u / (sa * sb)) / r2;
        out.a[i][1] = -(0.5 / va - (u * u / (va * va) - rho * u * w / (va * sa * sb)) / (2.0 * r2));
        out.b[i][1] = -(0.5 / vb - (w * w / (vb * vb) - rho * u * w / (vb * sa * sb)) / (2.0 * r2));
    }
    out
}

/// Polyserial scores: `num` continuous (scores [∂/∂mean, ∂/∂variance]),
/// `ord` ordinal (∂/∂ thresholds), of log f(y) + log P(category | y).
fn polyserial_scores(
    c: &Coded,
    p: usize,
    num: usize,
    ord: usize,
    th: &[f64],
    (mean, var): (f64, f64),
    rho: f64,
) -> PairScores {
    let n = c.y.len();
    let nt = th.len();
    let b = bounds(th);
    let r = (1.0 - rho * rho).sqrt();
    let sd = var.sqrt();
    let mut out = PairScores {
        rho: vec![0.0; n],
        a: vec![vec![0.0; 2]; n],
        b: vec![vec![0.0; nt]; n],
    };
    for i in 0..n {
        let z = (c.x[i * p + num] - mean) / sd;
        let k = c.y[i][ord];
        let (up, lo) = (b[k], b[k - 1]);
        let (a1, a2) = ((up - rho * z) / r, (lo - rho * z) / r);
        let f1 = if up.is_finite() { phi(a1) } else { 0.0 };
        let f2 = if lo.is_finite() { phi(a2) } else { 0.0 };
        let c1 = if up.is_finite() { normal_cdf(a1) } else { 1.0 };
        let c2 = if lo.is_finite() { normal_cdf(a2) } else { 0.0 };
        let pr = (c1 - c2).max(f64::EPSILON);
        out.a[i][0] = (z + rho / r * (f1 - f2) / pr) / sd;
        out.a[i][1] = ((z * z - 1.0) + rho * z / r * (f1 - f2) / pr) / (2.0 * var);
        if k <= nt {
            out.b[i][k - 1] = f1 / (r * pr);
        }
        if k >= 2 {
            out.b[i][k - 2] = -f2 / (r * pr);
        }
        let t1 = if up.is_finite() {
            f1 * (up * rho - z)
        } else {
            0.0
        };
        let t2 = if lo.is_finite() {
            f2 * (lo * rho - z)
        } else {
            0.0
        };
        out.rho[i] = (t1 - t2) / (pr * r * r * r);
    }
    out
}

/// The polyserial correlation by maximum likelihood given the means,
/// variances and thresholds (two-step): the score's root by Newton with a
/// numerical derivative, bisection when a step leaves the bracket.
fn polyserial(c: &Coded, p: usize, num: usize, ord: usize, th: &[f64], mv: (f64, f64)) -> f64 {
    let score = |rho: f64| -> f64 {
        polyserial_scores(c, p, num, ord, th, mv, rho)
            .rho
            .iter()
            .sum()
    };
    // Start: the Pearson correlation of the answers with the codes.
    let n = c.y.len() as f64;
    let (mx, my) = (
        (0..c.y.len()).map(|i| c.x[i * p + num]).sum::<f64>() / n,
        c.y.iter().map(|r| r[ord] as f64).sum::<f64>() / n,
    );
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (i, row) in c.y.iter().enumerate() {
        let (u, w) = (c.x[i * p + num] - mx, row[ord] as f64 - my);
        sxy += u * w;
        sxx += u * u;
        syy += w * w;
    }
    let mut rho = (sxy / (sxx * syy).sqrt()).clamp(-0.95, 0.95);
    if !rho.is_finite() {
        rho = 0.0;
    }
    let (mut lo, mut hi) = (-0.999, 0.999);
    for _ in 0..200 {
        let g = score(rho);
        if g > 0.0 {
            lo = rho;
        } else {
            hi = rho;
        }
        let h = 1e-6;
        let d = (score(rho + h) - score(rho - h)) / (2.0 * h);
        let mut next = if d < 0.0 { rho - g / d } else { f64::NAN };
        if !(next > lo && next < hi) {
            next = 0.5 * (lo + hi);
        }
        let step = (next - rho).abs();
        rho = next;
        if step < 1e-14 || hi - lo < 1e-15 {
            break;
        }
    }
    rho
}

fn moments(c: &Coded, n: usize, p: usize, full: bool) -> Result<Moments, Error> {
    let nf = n as f64;
    let ord = |j: usize| c.k[j] > 0;
    // First step: thresholds, or mean and variance.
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
    let mv: Vec<(f64, f64)> = (0..p)
        .map(|j| {
            if ord(j) {
                return (0.0, 1.0);
            }
            let m = (0..n).map(|i| c.x[i * p + j]).sum::<f64>() / nf;
            let v = (0..n).map(|i| (c.x[i * p + j] - m).powi(2)).sum::<f64>() / nf;
            (m, v)
        })
        .collect();
    let pairs = pair_list(p);
    // Each indicator's first-step scores: thresholds, or [mean, variance].
    let b: Vec<Vec<f64>> = th.iter().map(|t| bounds(t)).collect();
    let uni_scores = |i: usize, j: usize| -> Vec<f64> {
        if !ord(j) {
            let (m, v) = mv[j];
            let d = c.x[i * p + j] - m;
            return vec![d / v, (d * d - v) / (2.0 * v * v)];
        }
        let cat = c.y[i][j];
        let t = &b[j];
        let nt = c.k[j] - 1;
        let pr = normal_cdf(t[cat]) - normal_cdf(t[cat - 1]);
        let mut s = vec![0.0; nt];
        if cat <= nt {
            s[cat - 1] = phi(t[cat]) / pr;
        }
        if cat >= 2 {
            s[cat - 2] = -phi(t[cat - 1]) / pr;
        }
        s
    };
    let scores1: Vec<Vec<Vec<f64>>> = (0..n)
        .map(|i| (0..p).map(|j| uni_scores(i, j)).collect())
        .collect();
    // A11 per indicator (the scores' cross-products) and A11⁻¹ s per case.
    let mut th_var = Vec::with_capacity(p);
    let mut means = vec![None; p];
    let mut z1: Vec<Vec<Vec<f64>>> = vec![Vec::with_capacity(p); n];
    for j in 0..p {
        let k = scores1[0][j].len();
        let mut a = Mat::zeros(k, k);
        for s in &scores1 {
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
        for (i, s) in scores1.iter().enumerate() {
            let z = inv.mul_vec(&s[j]);
            for x in 0..k {
                var[x] += z[x] * z[x];
            }
            z1[i].push(z);
        }
        if ord(j) {
            th_var.push(var.iter().map(|v| v * nf).collect());
        } else {
            th_var.push(Vec::new());
            means[j] = Some((mv[j].0, var[0] * nf));
        }
    }
    // Pearson correlations of the codes or values (starting values).
    let val = |i: usize, j: usize| {
        if ord(j) {
            c.y[i][j] as f64
        } else {
            c.x[i * p + j]
        }
    };
    let avg: Vec<f64> = (0..p)
        .map(|j| (0..n).map(|i| val(i, j)).sum::<f64>() / nf)
        .collect();
    let pearson = |a: usize, bb: usize| {
        let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
        for i in 0..n {
            let (u, v) = (val(i, a) - avg[a], val(i, bb) - avg[bb]);
            sab += u * v;
            saa += u * u;
            sbb += v * v;
        }
        sab / (saa * sbb).sqrt()
    };
    // The pairs' correlations, scores and influence.
    let num_rows: Vec<usize> = (0..p).filter(|&j| !ord(j)).collect();
    let mut rows: Vec<(usize, usize)> = num_rows.iter().map(|&j| (j, j)).collect();
    rows.extend(&pairs);
    let nrow = rows.len();
    let nvar = num_rows.len();
    let mut z = vec![vec![0.0; nrow]; n];
    for (x, &j) in num_rows.iter().enumerate() {
        for i in 0..n {
            z[i][x] = z1[i][j][1];
        }
    }
    let mut r = Mat::identity(p);
    for j in 0..p {
        if !ord(j) {
            r[(j, j)] = mv[j].1;
        }
    }
    for (q, &(a, bb)) in pairs.iter().enumerate() {
        let (rho, sc) = match (ord(a), ord(bb)) {
            (true, true) => {
                let mut f = vec![vec![0.0; c.k[bb]]; c.k[a]];
                for row in &c.y {
                    f[row[a] - 1][row[bb] - 1] += 1.0;
                }
                // lavaan's zero_add = c(0.5, 0): only a 2 × 2 table with
                // one empty cell gets 0.5, keeping the margins.
                if c.k[a] == 2 && c.k[bb] == 2 {
                    let zeros: Vec<(usize, usize)> = (0..2)
                        .flat_map(|i| (0..2).map(move |j| (i, j)))
                        .filter(|&(i, j)| f[i][j] == 0.0)
                        .collect();
                    if zeros.len() == 2 {
                        return Err(Error::Data(format!(
                            "the answers to two binary indicators (columns {} and {}) never disagree or never agree: their polychoric correlation is ±1",
                            a + 1,
                            bb + 1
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
                let rho = polychoric(&f, &th[a], &th[bb], pearson(a, bb));
                (rho, polychoric_scores(c, a, bb, &th, rho))
            }
            (false, false) => {
                let ((ma, va), (mb, vb)) = (mv[a], mv[bb]);
                let cov = (0..n)
                    .map(|i| (c.x[i * p + a] - ma) * (c.x[i * p + bb] - mb))
                    .sum::<f64>()
                    / nf;
                let rho = cov / (va * vb).sqrt();
                (rho, pearson_scores(c, p, a, bb, &mv, rho))
            }
            (false, true) => {
                let rho = polyserial(c, p, a, bb, &th[bb], mv[a]);
                (rho, polyserial_scores(c, p, a, bb, &th[bb], mv[a], rho))
            }
            (true, false) => {
                let rho = polyserial(c, p, bb, a, &th[a], mv[bb]);
                let s = polyserial_scores(c, p, bb, a, &th[a], mv[bb], rho);
                // Put the ordinal one's scores first, as (a, b).
                (
                    rho,
                    PairScores {
                        rho: s.rho,
                        a: s.b,
                        b: s.a,
                    },
                )
            }
        };
        // A21 (cross-products with the first-step scores) and A22.
        let ka = sc.a[0].len();
        let kb = sc.b[0].len();
        let mut a21a = vec![0.0; ka];
        let mut a21b = vec![0.0; kb];
        let mut a22 = 0.0;
        for i in 0..n {
            for x in 0..ka {
                a21a[x] += sc.rho[i] * sc.a[i][x];
            }
            for x in 0..kb {
                a21b[x] += sc.rho[i] * sc.b[i][x];
            }
            a22 += sc.rho[i] * sc.rho[i];
        }
        if a22 <= 0.0 {
            return Err(Error::Data(
                "a polychoric correlation can't be estimated (an empty table)".into(),
            ));
        }
        // The covariance on the continuous indicators' scales: ρ·sd·sd.
        let sd = |j: usize| if ord(j) { 1.0 } else { mv[j].1.sqrt() };
        let (sa, sb) = (sd(a), sd(bb));
        let var_row = |j: usize| num_rows.iter().position(|&x| x == j);
        for i in 0..n {
            let corr: f64 = a21a.iter().zip(&z1[i][a]).map(|(x, y)| x * y).sum::<f64>()
                + a21b.iter().zip(&z1[i][bb]).map(|(x, y)| x * y).sum::<f64>();
            let zr = (sc.rho[i] - corr) / a22;
            let mut v = sa * sb * zr;
            if let Some(x) = var_row(a) {
                v += sb * rho / (2.0 * sa) * z[i][x];
            }
            if let Some(x) = var_row(bb) {
                v += sa * rho / (2.0 * sb) * z[i][x];
            }
            z[i][nvar + q] = v;
        }
        r[(a, bb)] = rho * sa * sb;
        r[(bb, a)] = rho * sa * sb;
    }
    // Γ = N Σ zᵢzᵢᵀ.
    let mut gamma = Mat::zeros(nrow, nrow);
    for zi in &z {
        for x in 0..nrow {
            let zx = zi[x];
            if zx == 0.0 {
                continue;
            }
            let row = &mut gamma.data[x * nrow..(x + 1) * nrow];
            for (gv, zy) in row.iter_mut().zip(zi) {
                *gv += zx * zy;
            }
        }
    }
    for v in &mut gamma.data {
        *v *= nf;
    }
    // Every statistic: the first step's influence ahead of the rows'.
    let full = full.then(|| {
        let mut desc: Vec<FullRow> = Vec::new();
        let mut vals: Vec<f64> = Vec::new();
        for j in 0..p {
            if ord(j) {
                for (k, &t) in th[j].iter().enumerate() {
                    desc.push(FullRow::Th(j, k));
                    vals.push(t);
                }
            } else {
                desc.push(FullRow::Mean(j));
                vals.push(mv[j].0);
            }
        }
        let lead = desc.len();
        for &(i, j) in &rows {
            desc.push(if i == j {
                FullRow::Var(i)
            } else {
                FullRow::Pair(i, j)
            });
            vals.push(r[(i, j)]);
        }
        let m = desc.len();
        let mut g = Mat::zeros(m, m);
        let mut zi = vec![0.0; m];
        for i in 0..n {
            let mut at = 0;
            for j in 0..p {
                if ord(j) {
                    for &v in &z1[i][j] {
                        zi[at] = v;
                        at += 1;
                    }
                } else {
                    zi[at] = z1[i][j][0];
                    at += 1;
                }
            }
            zi[lead..].copy_from_slice(&z[i]);
            for x in 0..m {
                let zx = zi[x];
                if zx == 0.0 {
                    continue;
                }
                let row = &mut g.data[x * m..(x + 1) * m];
                for (gv, zy) in row.iter_mut().zip(&zi) {
                    *gv += zx * zy;
                }
            }
        }
        for v in &mut g.data {
            *v *= nf;
        }
        (desc, vals, g)
    });
    Ok(Moments {
        th,
        r,
        rows,
        gamma,
        th_var,
        means,
        full,
    })
}

/// One group's first-step statistics for multigroup WLSMV.
pub(crate) struct GroupMoments {
    pub n: usize,
    pub rows: Vec<FullRow>,
    pub s: Vec<f64>,
    pub gamma: Mat,
    /// The indicators' covariance matrix as fitted (start values).
    pub r: Mat,
    /// Each indicator's mean (0 for ordinal ones) and thresholds.
    pub mean: Vec<f64>,
    pub th: Vec<Vec<f64>>,
}

/// A group's statistics; `cats`: the categories over every group.
pub(crate) fn group_moments(
    x: &[f64],
    n: usize,
    spec: &Spec,
    cats: &[Vec<f64>],
) -> Result<GroupMoments, Error> {
    let p = spec.p();
    let coded = code(x, n, p, &spec.ind, &spec.ordinal, Some(cats))?;
    let mom = moments(&coded, n, p, true)?;
    let (rows, s, gamma) = mom.full.expect("full statistics asked for");
    let mean = (0..p).map(|j| mom.means[j].map_or(0.0, |m| m.0)).collect();
    Ok(GroupMoments {
        n,
        rows,
        s,
        gamma,
        r: mom.r,
        mean,
        th: mom.th,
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
    if !spec.ordinal.iter().any(|&o| o) {
        return Err(Error::Model(
            "WLSMV needs ordinal indicators: none of the model's indicators is marked ordinal"
                .into(),
        ));
    }
    if let Some(&i) = spec.single.iter().find(|&&i| spec.ordinal[i]) {
        return Err(Error::Unsupported(format!(
            "{} is a construct's only indicator: an ordinal indicator needs a construct with two or more",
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
    let coded = code(&x, n, p, &spec.ind, &spec.ordinal, None)?;
    let mom = moments(&coded, n, p, false)?;
    // The fitted statistics: continuous indicators' variances, then every
    // pair's correlation (covariance on continuous scales). Thresholds and
    // continuous means are saturated in one group: fitted exactly.
    let np = mom.rows.len();
    let nvar = mom.nvar();
    let s: Vec<f64> = mom.rows.iter().map(|&(i, j)| mom.r[(i, j)]).collect();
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
        fit_dwls(&spec, &s, &w, &mom.rows, start, o.max_iterations.max(1))?;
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
    let (sigma, delta) = model_corr(&spec, &theta, &mom.rows)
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
        // The baseline fits the variances exactly: its traces are the
        // pairs' block's.
        let (mut bt1, mut bt2) = (0.0, 0.0);
        for a in nvar..np {
            bt1 += gt[(a, a)];
            for b in nvar..np {
                bt2 += gt[(a, b)] * gt[(a, b)];
            }
        }
        robust = Some((t1, t2, bt1, bt2));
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
    // Continuous indicators' intercepts: their means (saturated).
    for (j, m) in mom.means.iter().enumerate() {
        if let Some((mean, nvar_mean)) = *m {
            let se = (nvar_mean / n1).sqrt();
            let cr = mean / se;
            estimates.push(Estimate {
                kind: ParamKind::Intercept,
                from: spec.ind[j].clone(),
                to: spec.ind[j].clone(),
                free: true,
                estimate: mean,
                se,
                cr,
                p: kantor_stats::dist::normal_two_tailed(cr),
                std: mean / d.imp.sigma[(j, j)].sqrt(),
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
    let nmean = mom.means.iter().flatten().count();
    let dff = df as f64;
    let chi2 = n1 * f;
    let chib = n1
        * s[nvar..]
            .iter()
            .zip(&w[nvar..])
            .map(|(r, w)| w * r * r)
            .sum::<f64>();
    let dfb = (np - nvar) as f64;
    let pstar = (p * (p + 1) / 2) as f64;
    // SRMR: residuals over the sample's standard deviations, diagonal
    // included (Bentler's).
    let res2: f64 = mom
        .rows
        .iter()
        .zip(s.iter().zip(&sigma))
        .map(|(&(i, j), (a, b))| {
            let z = (a - b) / (mom.r[(i, i)] * mom.r[(j, j)]).sqrt();
            z * z
        })
        .sum();
    let dd = (chi2 - dff).max(0.0);
    let db = (chib - dfb).max(dd);
    let nfi = 1.0 - chi2 / chib;
    let cfi = if db > 0.0 { 1.0 - dd / db } else { 1.0 };
    let pratio = dff / dfb;
    let mut fit = Fit {
        npar: q + nth + nmean,
        moments: np + nth + nmean,
        df,
        chi2,
        // The unscaled chi² isn't chi²-distributed here (lavaan prints no
        // p for it): the scaled-shifted one's p is the test.
        p: f64::NAN,
        cmin_df: chi2 / dff,
        fmin: f / 2.0,
        n: n1,
        baseline_chi2: chib,
        baseline_df: (np - nvar) as i64,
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
