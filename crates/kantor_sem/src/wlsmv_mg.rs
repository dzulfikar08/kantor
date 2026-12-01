//! WLSMV across groups (lavaan's conventions): each group's first-step
//! statistics (thresholds, continuous means and variances, correlations)
//! and their Γ; the delta parameterization with scale factors; the
//! invariance steps configural, metric (equal loadings and thresholds:
//! the groups after the first get free scale factors and ordinal
//! intercepts), scalar (and equal intercepts: free construct means),
//! strict (and equal continuous error variances), structural (equal
//! loadings, thresholds and paths); each scaled-shifted, compared by
//! Satorra's (2000) scaled-shifted difference (lavaan's `lavTestLRT`).
//!
//! The objective is Σ_g (N_g − 1)/(N − G) F_g, chi² = Σ_g (N_g − 1) F_g;
//! standard errors E⁻¹ M E⁻¹/(N − G) with E = Σ_g f_g ΔᵀWΔ and M =
//! Σ_g f_g ΔᵀWΓWΔ, f_g = N_g/N, as lavaan. The model's derivatives are
//! numerical (Richardson's four points).

use kantor_pls::{Data, Missing, Model, SemOptions};
use kantor_stats::dist::{chi2_upper, normal_two_tailed};

use crate::Error;
use crate::estimate::{derive, estimates_of, reported_cells};
use crate::linalg::Mat;
use crate::ml::{self, Sample};
use crate::results::*;
use crate::spec::{Implied, Kind, Mats, Spec};
use crate::wlsmv::{FullRow, GroupMoments, categories, group_moments};

/// One invariance step's model: the structural parameters (`spec`), the
/// thresholds (each one's (group, indicator, k) slots) and the scale
/// factors ((group, indicator)).
struct Step {
    spec: Spec,
    tau: Vec<Vec<(usize, usize, usize)>>,
    scale: Vec<(usize, usize)>,
}

impl Step {
    fn q(&self) -> usize {
        self.spec.q() + self.tau.len() + self.scale.len()
    }
}

/// Which parameters a step holds equal.
#[derive(Clone, Copy, Default)]
struct Equal {
    thresholds: bool,
    loadings: bool,
    intercepts: bool,
    residuals: bool,
    paths: bool,
}

fn build(
    model: &Model,
    opts: &SemOptions,
    groups: &[GroupMoments],
    eq: Equal,
) -> Result<Step, Error> {
    let g = groups.len();
    let mut spec = Spec::new(model, opts, g)?;
    let p = spec.p();
    // Ordinal indicators' intercepts are 0, unless thresholds are equal
    // and intercepts aren't: then free after the first group (lavaan).
    let ord = spec.ordinal.clone();
    spec.params.retain(|pp| {
        let s = pp.slots[0];
        !matches!(s.kind, Kind::Nu(i) if ord[i] && (s.group == 0 || !eq.thresholds || eq.intercepts))
    });
    spec.equal_across_groups(|k| {
        (eq.loadings && matches!(k, Kind::Load(..)))
            || (eq.intercepts && matches!(k, Kind::Nu(_)))
            || (eq.residuals && matches!(k, Kind::Theta(a, b) if a == b))
            || (eq.paths && matches!(k, Kind::Beta(..)))
    });
    // Equal ordinal intercepts are all 0: drop the merged ones.
    if eq.intercepts {
        spec.params
            .retain(|pp| !matches!(pp.slots[0].kind, Kind::Nu(i) if ord[i]));
        spec.free_construct_means();
    }
    let mut tau: Vec<Vec<(usize, usize, usize)>> = Vec::new();
    for i in 0..p {
        if !ord[i] {
            continue;
        }
        let k = groups[0].th[i].len();
        for c in 0..k {
            if eq.thresholds {
                tau.push((0..g).map(|gg| (gg, i, c)).collect());
            } else {
                for gg in 0..g {
                    tau.push(vec![(gg, i, c)]);
                }
            }
        }
    }
    let mut scale = Vec::new();
    if eq.thresholds {
        for gg in 1..g {
            for i in 0..p {
                if ord[i] {
                    scale.push((gg, i));
                }
            }
        }
    }
    Ok(Step { spec, tau, scale })
}

/// Per group: the model's statistics, the matrices and the thresholds.
type ModelRows = (Vec<Vec<f64>>, Vec<Mats>, Vec<Vec<f64>>);

/// The model's statistics per group at `theta`, in each group's row
/// order; also the matrices (ordinal error variances filled in).
fn model_rows(step: &Step, groups: &[GroupMoments], theta: &[f64]) -> Option<ModelRows> {
    let spec = &step.spec;
    let p = spec.p();
    let qs = spec.q();
    let g = groups.len();
    let mut mats = spec.mats(&theta[..qs]);
    let mut tau: Vec<Vec<Vec<f64>>> = groups
        .iter()
        .map(|gm| gm.th.iter().map(|t| vec![0.0; t.len()]).collect())
        .collect();
    for (k, slots) in step.tau.iter().enumerate() {
        for &(gg, i, c) in slots {
            tau[gg][i][c] = theta[qs + k];
        }
    }
    let mut dl = vec![vec![1.0; p]; g];
    for (k, &(gg, i)) in step.scale.iter().enumerate() {
        dl[gg][i] = theta[qs + step.tau.len() + k];
    }
    let fixed = spec.ordinal_fixed();
    let mut out = Vec::with_capacity(g);
    for (gg, gm) in groups.iter().enumerate() {
        let m = &mut mats[gg];
        for &i in &fixed {
            m.theta[(i, i)] = 0.0;
        }
        let imp = Implied::of(m)?;
        // Delta parameterization: Var(y*) = 1/Δ², so θ = 1/Δ² − explained.
        for &i in &fixed {
            m.theta[(i, i)] = 1.0 / (dl[gg][i] * dl[gg][i]) - imp.sigma[(i, i)];
        }
        let mut sigma = imp.sigma.clone();
        for &i in &fixed {
            sigma[(i, i)] = 1.0 / (dl[gg][i] * dl[gg][i]);
        }
        let d = |i: usize| if spec.ordinal[i] { dl[gg][i] } else { 1.0 };
        let mu = &imp.mu;
        let v: Vec<f64> = gm
            .rows
            .iter()
            .map(|r| match *r {
                FullRow::Th(i, c) => dl[gg][i] * (tau[gg][i][c] - mu[i]),
                FullRow::Mean(i) => mu[i],
                FullRow::Var(i) => sigma[(i, i)],
                FullRow::Pair(i, j) => d(i) * d(j) * sigma[(i, j)],
            })
            .collect();
        out.push(v);
    }
    let tau_flat = tau
        .into_iter()
        .map(|t| t.into_iter().flatten().collect())
        .collect();
    Some((out, mats, tau_flat))
}

/// The model's statistics, stacked over groups, and their Jacobian.
fn jacobian(
    step: &Step,
    groups: &[GroupMoments],
    theta: &[f64],
) -> Option<(Vec<Vec<f64>>, Vec<Mat>)> {
    let (m0, _, _) = model_rows(step, groups, theta)?;
    let q = theta.len();
    let mut jac: Vec<Mat> = m0.iter().map(|v| Mat::zeros(v.len(), q)).collect();
    for k in 0..q {
        let h = 1e-5 * theta[k].abs().max(1.0);
        let at = |d: f64| {
            let mut t = theta.to_vec();
            t[k] += d;
            model_rows(step, groups, &t).map(|x| x.0)
        };
        let (l2, l1, r1, r2) = (at(-2.0 * h)?, at(-h)?, at(h)?, at(2.0 * h)?);
        for (gg, j) in jac.iter_mut().enumerate() {
            for r in 0..j.rows {
                j[(r, k)] =
                    (l2[gg][r] - 8.0 * l1[gg][r] + 8.0 * r1[gg][r] - r2[gg][r]) / (12.0 * h);
            }
        }
    }
    Some((m0, jac))
}

/// A fitted step.
struct Fitted {
    theta: Vec<f64>,
    /// Per group: F_g = Σ w (s − m)².
    f: Vec<f64>,
    jac: Vec<Mat>,
    converged: bool,
    iterations: usize,
}

fn objective(
    groups: &[GroupMoments],
    w: &[Vec<f64>],
    c: &[f64],
    m: &[Vec<f64>],
) -> (f64, Vec<f64>) {
    let fg: Vec<f64> = groups
        .iter()
        .zip(w)
        .zip(m)
        .map(|((gm, w), m)| {
            gm.s.iter()
                .zip(m)
                .zip(w)
                .map(|((s, m), w)| w * (s - m) * (s - m))
                .sum()
        })
        .collect();
    (fg.iter().zip(c).map(|(f, c)| f * c).sum(), fg)
}

fn fit(
    step: &Step,
    groups: &[GroupMoments],
    w: &[Vec<f64>],
    start: Vec<f64>,
    max_iter: usize,
) -> Result<Fitted, Error> {
    let ntot: usize = groups.iter().map(|g| g.n).sum();
    let gcount = groups.len();
    // lavaan's weights: (N_g − 1)/(N − G).
    let c: Vec<f64> = groups
        .iter()
        .map(|g| (g.n as f64 - 1.0) / (ntot - gcount) as f64)
        .collect();
    let mut theta = start;
    let bad = || Error::Estimation("no admissible starting values".into());
    let (mut m, mut jac) = jacobian(step, groups, &theta).ok_or_else(bad)?;
    let (mut f, _) = objective(groups, w, &c, &m);
    let q = theta.len();
    let mut converged = false;
    let mut it = 0;
    while it < max_iter {
        let mut e = Mat::zeros(q, q);
        let mut grad = vec![0.0; q];
        for (gg, gm) in groups.iter().enumerate() {
            let j = &jac[gg];
            for (r, (&s, &mv)) in gm.s.iter().zip(&m[gg]).enumerate() {
                let res = c[gg] * w[gg][r] * (s - mv);
                let wr = c[gg] * w[gg][r];
                for k in 0..q {
                    let dk = j[(r, k)];
                    if dk == 0.0 {
                        continue;
                    }
                    grad[k] += dk * res;
                    for l in 0..=k {
                        e[(k, l)] += wr * dk * j[(r, l)];
                    }
                }
            }
        }
        for k in 0..q {
            for l in 0..k {
                e[(l, k)] = e[(k, l)];
            }
        }
        let gmax = grad.iter().fold(0.0f64, |a, x| a.max(x.abs()));
        if gmax < 1e-10 {
            converged = true;
            break;
        }
        let stepv = ml::solve_info(&e, &grad).map_err(|k| {
            Error::Model(format!(
                "the multigroup model is not identified (parameter {} can't be told apart from the others)",
                k + 1
            ))
        })?;
        it += 1;
        let mut t = 1.0;
        let mut moved = false;
        for _ in 0..40 {
            let trial: Vec<f64> = theta.iter().zip(&stepv).map(|(a, d)| a + t * d).collect();
            if let Some((mt, _, _)) = model_rows(step, groups, &trial) {
                let (ft, _) = objective(groups, w, &c, &mt);
                if ft <= f + 1e-13 * f.max(1.0) {
                    let change = stepv
                        .iter()
                        .zip(&theta)
                        .fold(0.0f64, |a, (d, x)| a.max((t * d).abs() / (1.0 + x.abs())));
                    theta = trial;
                    let (m2, j2) = jacobian(step, groups, &theta).ok_or_else(bad)?;
                    m = m2;
                    jac = j2;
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
    let (_, fg) = objective(groups, w, &c, &m);
    Ok(Fitted {
        theta,
        f: fg,
        jac,
        converged,
        iterations: it,
    })
}

/// Start values: each group's sample moments for the structural part,
/// the thresholds' sample values, scale factors 1.
fn start(step: &Step, groups: &[GroupMoments]) -> Vec<f64> {
    let samples: Vec<Sample> = groups
        .iter()
        .map(|gm| Sample {
            s: gm.r.clone(),
            mean: gm.mean.clone(),
            constant: 0.0,
            n: gm.n as f64,
            nobs: gm.n as f64,
            blocks: Vec::new(),
        })
        .collect();
    let mut out = ml::start_values(&step.spec, &samples);
    for slots in &step.tau {
        let v = slots
            .iter()
            .map(|&(g, i, c)| groups[g].th[i][c])
            .sum::<f64>()
            / slots.len() as f64;
        out.push(v);
    }
    out.extend(std::iter::repeat_n(1.0, step.scale.len()));
    out
}

/// What a fitted step reports.
struct StepFit {
    fitted: Fitted,
    chi2: f64,
    df: i64,
    /// Scaled-shifted chi², its scaling 1/a, shift, p; baseline's.
    scaled: Option<(f64, f64, f64, f64)>,
    cfi: f64,
    tli: f64,
    rmsea: f64,
    cfi_s: f64,
    tli_s: f64,
    rmsea_s: f64,
    acov: Option<Mat>,
}

fn evaluate(step: &Step, groups: &[GroupMoments], w: &[Vec<f64>], fitted: Fitted) -> StepFit {
    let ntot: usize = groups.iter().map(|g| g.n).sum();
    let gc = groups.len();
    let nf = ntot as f64;
    let q = step.q();
    let chi2: f64 = groups
        .iter()
        .zip(&fitted.f)
        .map(|(g, f)| (g.n as f64 - 1.0) * f)
        .sum();
    let nrows: usize = groups.iter().map(|g| g.rows.len()).sum();
    let df = nrows as i64 - q as i64;
    let fgw: Vec<f64> = groups.iter().map(|g| g.n as f64 / nf).collect();
    // E, M and the traces through Q = W½Δ and G̃ = W½ΓW½ per group.
    let mut e = Mat::zeros(q, q);
    let mut qgq = Mat::zeros(q, q);
    let mut xx = Mat::zeros(q, q);
    let (mut gt_tr, mut gt_ss, mut bt1, mut bt2) = (0.0, 0.0, 0.0, 0.0);
    for (gg, gm) in groups.iter().enumerate() {
        let j = &fitted.jac[gg];
        let r = gm.rows.len();
        let sw: Vec<f64> = w[gg].iter().map(|x| x.sqrt()).collect();
        let qm = Mat::from_fn(r, q, |a, k| fgw[gg].sqrt() * sw[a] * j[(a, k)]);
        let gt = Mat::from_fn(r, r, |a, b| sw[a] * gm.gamma[(a, b)] * sw[b]);
        let xm = gt.mul(&qm);
        let add = |acc: &mut Mat, m: &Mat| {
            for (a, b) in acc.data.iter_mut().zip(&m.data) {
                *a += b;
            }
        };
        add(&mut e, &qm.t().mul(&qm));
        add(&mut qgq, &qm.t().mul(&xm));
        add(&mut xx, &xm.t().mul(&xm));
        for a in 0..r {
            gt_tr += gt[(a, a)];
            for b in 0..r {
                gt_ss += gt[(a, b)] * gt[(a, b)];
            }
        }
        let pairs: Vec<usize> = (0..r)
            .filter(|&a| matches!(gm.rows[a], FullRow::Pair(..)))
            .collect();
        for &a in &pairs {
            bt1 += gt[(a, a)];
            for &b in &pairs {
                bt2 += gt[(a, b)] * gt[(a, b)];
            }
        }
    }
    // M = Σ f ΔᵀWΓWΔ is QᵀG̃Q.
    let meat = &qgq;
    let einv = e.spd_inverse().map(|(i, _)| i);
    let acov = einv.as_ref().map(|ei| {
        let mut a = ei.mul(meat).mul(ei);
        for v in &mut a.data {
            *v /= nf - gc as f64;
        }
        a
    });
    let tr = |m: &Mat| (0..m.rows).map(|i| m[(i, i)]).sum::<f64>();
    let dff = df as f64;
    let n1 = nf - gc as f64;
    let gs = (gc as f64).sqrt();
    // Baseline: correlations 0, the rest free in each group.
    let chib: f64 = groups
        .iter()
        .zip(w)
        .map(|(gm, w)| {
            (gm.n as f64 - 1.0)
                * gm.rows
                    .iter()
                    .zip(&gm.s)
                    .zip(w)
                    .filter(|((r, _), _)| matches!(r, FullRow::Pair(..)))
                    .map(|((_, s), w)| w * s * s)
                    .sum::<f64>()
        })
        .sum();
    let dfb: f64 = groups
        .iter()
        .map(|g| {
            g.rows
                .iter()
                .filter(|r| matches!(r, FullRow::Pair(..)))
                .count() as f64
        })
        .sum();
    let indices = |t: f64, tb: f64| {
        let dd = (t - dff).max(0.0);
        let db = (tb - dfb).max(dd);
        (
            if db > 0.0 { 1.0 - dd / db } else { 1.0 },
            (tb / dfb - t / dff) / (tb / dfb - 1.0),
            if df > 0 {
                (dd / (dff * n1)).sqrt() * gs
            } else {
                f64::NAN
            },
        )
    };
    let (cfi, tli, rmsea) = indices(chi2, chib);
    let mut out = StepFit {
        fitted,
        chi2,
        df,
        scaled: None,
        cfi,
        tli,
        rmsea,
        cfi_s: f64::NAN,
        tli_s: f64::NAN,
        rmsea_s: f64::NAN,
        acov,
    };
    if let Some(ei) = &einv
        && df > 0
    {
        let kqx = ei.mul(&qgq);
        let t1 = gt_tr - tr(&kqx);
        let t2 = gt_ss - 2.0 * tr(&ei.mul(&xx)) + tr(&kqx.mul(&kqx));
        let a = (dff / t2).sqrt();
        let shift = dff - a * t1;
        let ts = a * chi2 + shift;
        let ab = (dfb / bt2).sqrt();
        let tb = ab * chib + dfb - ab * bt1;
        let (c, t, r) = indices(ts, tb);
        out.scaled = Some((ts, 1.0 / a, shift, chi2_upper(ts, dff)));
        out.cfi_s = c;
        out.tli_s = t;
        out.rmsea_s = r;
    }
    out
}

/// Satorra's (2000) scaled-shifted difference of `m0` (more restricted)
/// against `m1`, as lavaan's `lavTestLRT` (`A.method = "delta"`).
fn satorra2000(m1: &StepFit, m0: &StepFit, groups: &[GroupMoments], w: &[Vec<f64>]) -> (f64, f64) {
    let nan = (f64::NAN, f64::NAN);
    let m = m0.df - m1.df;
    if m <= 0 {
        return nan;
    }
    let ntot: usize = groups.iter().map(|g| g.n).sum();
    let fgw: Vec<f64> = groups.iter().map(|g| g.n as f64 / ntot as f64).collect();
    let stack = |j: &[Mat]| {
        let rows: usize = j.iter().map(|x| x.rows).sum();
        let q = j[0].cols;
        let mut out = Mat::zeros(rows, q);
        let mut at = 0;
        for x in j {
            for r in 0..x.rows {
                for k in 0..q {
                    out[(at + r, k)] = x[(r, k)];
                }
            }
            at += x.rows;
        }
        out
    };
    let d1 = stack(&m1.fitted.jac);
    let d0 = stack(&m0.fitted.jac);
    let q1 = d1.cols;
    // h = Δ₁⁺Δ₀; A spans the orthogonal complement of h's columns.
    let Some((dtd_inv, _)) = d1.t().mul(&d1).spd_inverse() else {
        return nan;
    };
    let h = dtd_inv.mul(&d1.t()).mul(&d0);
    let (hev, hvec) = h.t().mul(&h).sym_eigen();
    let hmax = hev.iter().cloned().fold(0.0f64, f64::max);
    // An orthonormal basis of h's columns, then the complement's.
    let mut basis: Vec<Vec<f64>> = Vec::new();
    for (k, &ev) in hev.iter().enumerate() {
        if ev > 1e-10 * hmax {
            let v: Vec<f64> = (0..hvec.rows).map(|r| hvec[(r, k)]).collect();
            let mut u = h.mul_vec(&v);
            let norm = u.iter().map(|x| x * x).sum::<f64>().sqrt();
            for x in &mut u {
                *x /= norm;
            }
            basis.push(u);
        }
    }
    let proj = Mat::from_fn(q1, q1, |a, b| {
        let own = if a == b { 1.0 } else { 0.0 };
        own - basis.iter().map(|u| u[a] * u[b]).sum::<f64>()
    });
    let (cev, cvec) = proj.sym_eigen();
    let arows: Vec<Vec<f64>> = cev
        .iter()
        .enumerate()
        .filter(|(_, ev)| **ev > 0.5)
        .map(|(k, _)| (0..q1).map(|r| cvec[(r, k)]).collect())
        .collect();
    if arows.is_empty() {
        return nan;
    }
    let a = Mat::from_fn(arows.len(), q1, |r, k| arows[r][k]);
    // P = Σ f ΔᵀWΔ of m1.
    let mut pm = Mat::zeros(q1, q1);
    let mut kall = Mat::zeros(q1, q1);
    let mut kgroups = Vec::new();
    for (gg, gm) in groups.iter().enumerate() {
        let j = &m1.fitted.jac[gg];
        let wd = Mat::from_fn(j.rows, q1, |r, k| w[gg][r] * j[(r, k)]);
        let ptg = j.t().mul(&wd);
        let kg = wd.t().mul(&gm.gamma.mul(&wd));
        for (x, y) in pm.data.iter_mut().zip(&ptg.data) {
            *x += fgw[gg] * y;
        }
        for (x, y) in kall.data.iter_mut().zip(&kg.data) {
            *x += fgw[gg] * y;
        }
        kgroups.push(kg);
    }
    let Some((pinv, _)) = pm.spd_inverse() else {
        return nan;
    };
    let apa = a.mul(&pinv).mul(&a.t());
    let Some((apa_inv, _)) = apa.spd_inverse() else {
        return nan;
    };
    let pa = pinv.mul(&a.t());
    let paapaap = pa.mul(&apa_inv).mul(&pa.t());
    let tr1: f64 = kgroups
        .iter()
        .zip(&fgw)
        .map(|(k, f)| {
            f * paapaap
                .data
                .iter()
                .zip(&k.data)
                .map(|(x, y)| x * y)
                .sum::<f64>()
        })
        .sum();
    let mk = paapaap.mul(&kall);
    let tr2: f64 = (0..q1)
        .map(|x| (0..q1).map(|y| mk[(x, y)] * mk[(y, x)]).sum::<f64>())
        .sum();
    let mf = m as f64;
    let aa = (mf / tr2).sqrt();
    let b = mf - aa * tr1;
    let t = ((m0.chi2 - m1.chi2) * aa + b).max(0.0);
    (t, chi2_upper(t, mf))
}

/// The estimates of group `g` (a configural or scalar step).
fn group_estimates(step: &Step, sf: &StepFit, groups: &[GroupMoments], g: usize) -> Vec<Estimate> {
    let spec = &step.spec;
    let qs = spec.q();
    let se: Vec<f64> = (0..step.q())
        .map(|k| {
            sf.acov
                .as_ref()
                .map_or(f64::NAN, |a| a[(k, k)].max(0.0).sqrt())
        })
        .collect();
    let Some((_, mats, tau)) = model_rows(step, groups, &sf.fitted.theta) else {
        return Vec::new();
    };
    let cells = reported_cells(spec, g);
    let std = derive(spec, &mats[g], &cells).map_or_else(|| vec![f64::NAN; cells.len()], |d| d.std);
    let mut out = estimates_of(spec, &mats[g], &cells, &std, &se[..qs], None, g);
    // Thresholds.
    let mut at = 0;
    for i in 0..spec.p() {
        for c in 0..groups[g].th[i].len() {
            let k = step
                .tau
                .iter()
                .position(|sl| sl.contains(&(g, i, c)))
                .map(|x| qs + x);
            let est = tau[g][at];
            at += 1;
            let s = k.map_or(f64::NAN, |k| se[k]);
            let cr = est / s;
            out.push(Estimate {
                kind: ParamKind::Threshold,
                from: spec.ind[i].clone(),
                to: format!("t{}", c + 1),
                free: true,
                estimate: est,
                se: s,
                cr,
                p: normal_two_tailed(cr),
                std: est,
                robust_se: None,
                boot: None,
                boot_std: None,
                label: None,
            });
        }
    }
    out
}

/// Multigroup WLSMV: the steps, their comparisons, the configural
/// model's estimates per group and the scalar model's construct means.
pub fn estimate(
    data: &Data,
    model: &Model,
    opts: &SemOptions,
    column: &str,
    pooled: SemResults,
) -> Result<SemResults, Error> {
    let mut r = pooled;
    let mut o = opts.clone();
    o.means = true;
    o.missing = Missing::Listwise;
    o.group = None;
    let col = data
        .column(column)
        .ok_or_else(|| Error::Model(format!("the group column {column} is not in the data")))?;
    let spec1 = Spec::new(model, &o, 1)?;
    let p = spec1.p();
    let (x, rows) = crate::estimate::prepare(data, &spec1.ind, &o)?;
    let mut values: Vec<f64> = Vec::new();
    for &row in &rows {
        let v = data.get(row, col);
        if v.is_finite() && !values.contains(&v) {
            values.push(v);
        }
    }
    let label = |v: f64| data.label(col, v);
    if !opts.groups.is_empty() {
        values.retain(|&v| opts.groups.iter().any(|g| g.trim() == label(v).trim()));
    }
    if values.len() < 2 {
        return Err(Error::Data(format!(
            "{column} needs at least two groups with cases"
        )));
    }
    if values.len() > 12 {
        return Err(Error::Data(format!(
            "{column} has {} groups: multigroup analysis compares up to 12",
            values.len()
        )));
    }
    // Every group's rows; the categories over all of them.
    let mut gx: Vec<Vec<f64>> = vec![Vec::new(); values.len()];
    for (r, &row) in rows.iter().enumerate() {
        let v = data.get(row, col);
        if let Some(gi) = values.iter().position(|&x| x == v) {
            gx[gi].extend_from_slice(&x[r * p..(r + 1) * p]);
        }
    }
    let all: Vec<f64> = gx.iter().flatten().copied().collect();
    let cats = categories(&all, all.len() / p, p);
    let mut groups = Vec::with_capacity(values.len());
    for (gi, xs) in gx.iter().enumerate() {
        let n = xs.len() / p;
        if n <= p {
            return Err(Error::Data(format!(
                "group {} has {n} cases for {p} indicators: too few to estimate the model in it",
                label(values[gi])
            )));
        }
        let gm = group_moments(xs, n, &spec1, &cats).map_err(|e| match e {
            Error::Data(m) => Error::Data(format!("group {}: {m}", label(values[gi]))),
            e => e,
        })?;
        groups.push(gm);
    }
    let w: Vec<Vec<f64>> = groups
        .iter()
        .map(|g| (0..g.rows.len()).map(|a| 1.0 / g.gamma[(a, a)]).collect())
        .collect();
    let max_iter = o.max_iterations.max(1);
    let steps_def: [(&str, &str, Equal); 5] = [
        ("configural", "", Equal::default()),
        (
            "metric",
            "configural",
            Equal {
                thresholds: true,
                loadings: true,
                ..Default::default()
            },
        ),
        (
            "scalar",
            "metric",
            Equal {
                thresholds: true,
                loadings: true,
                intercepts: true,
                ..Default::default()
            },
        ),
        (
            "strict",
            "scalar",
            Equal {
                thresholds: true,
                loadings: true,
                intercepts: true,
                residuals: true,
                ..Default::default()
            },
        ),
        (
            "structural",
            "metric",
            Equal {
                thresholds: true,
                loadings: true,
                paths: true,
                ..Default::default()
            },
        ),
    ];
    let mut fits: Vec<(&str, Step, StepFit)> = Vec::new();
    let mut steps: Vec<InvarianceStep> = Vec::new();
    for (name, against, eq) in steps_def {
        if name == "structural" && model.paths.is_empty() {
            continue;
        }
        // Strict invariance concerns continuous indicators only.
        if name == "strict" && spec1.ordinal.iter().all(|&x| x) {
            continue;
        }
        let step = build(model, &o, &groups, eq)?;
        let st = start(&step, &groups);
        let fitted = match fit(&step, &groups, &w, st, max_iter) {
            Ok(f) => f,
            Err(_) if name != "configural" => continue,
            Err(e) => return Err(e),
        };
        let sf = evaluate(&step, &groups, &w, fitted);
        let prev = fits.iter().find(|(n, _, _)| *n == against);
        let (dchi, ddf, sdchi, sdp) = match prev {
            Some((_, _, pf)) => {
                let (t, pv) = satorra2000(pf, &sf, &groups, &w);
                (sf.chi2 - pf.chi2, sf.df - pf.df, t, pv)
            }
            None => (f64::NAN, 0, f64::NAN, f64::NAN),
        };
        let dcfi = prev.map_or(f64::NAN, |(_, _, pf)| sf.cfi - pf.cfi);
        steps.push(InvarianceStep {
            model: name.to_owned(),
            against: if prev.is_some() {
                against.to_owned()
            } else {
                String::new()
            },
            chi2: sf.chi2,
            df: sf.df,
            p: f64::NAN,
            cfi: sf.cfi,
            tli: sf.tli,
            rmsea: sf.rmsea,
            srmr: f64::NAN,
            delta_chi2: dchi,
            delta_df: ddf,
            delta_p: f64::NAN,
            delta_cfi: dcfi,
            robust: sf.scaled.map(|(t, sc, _, pv)| StepRobust {
                method: "scaled_shifted".into(),
                chi2: t,
                scaling: sc,
                p: pv,
                cfi: sf.cfi_s,
                tli: sf.tli_s,
                rmsea: sf.rmsea_s,
                test: "satorra_2000".into(),
                delta_chi2: sdchi,
                delta_p: sdp,
            }),
        });
        if !sf.fitted.converged {
            r.warnings.push(format!(
                "the {name} model did not converge in {} iterations",
                sf.fitted.iterations
            ));
        }
        fits.push((name, step, sf));
    }
    let g = groups.len();
    let (_, cstep, cfit) = fits
        .iter()
        .find(|(n, _, _)| *n == "configural")
        .expect("the configural model was fitted");
    let scalar = fits.iter().find(|(n, _, _)| *n == "scalar");
    let out_groups = (0..g)
        .map(|gi| {
            let latent_means = scalar.map_or_else(Vec::new, |(_, st, sf)| {
                group_estimates(st, sf, &groups, gi)
                    .into_iter()
                    .filter(|e| e.kind == ParamKind::Mean)
                    .collect()
            });
            GroupResult {
                name: label(values[gi]),
                n: groups[gi].n,
                estimates: group_estimates(cstep, cfit, &groups, gi),
                latent_means,
            }
        })
        .collect();
    r.multigroup = Some(Multigroup {
        column: column.to_owned(),
        groups: out_groups,
        steps,
    });
    Ok(r)
}
