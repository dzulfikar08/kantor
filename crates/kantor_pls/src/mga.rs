//! Multigroup analysis: the model estimated in each group of a grouping
//! column, differences of paths, outer loadings and weights, R², indirect
//! and total effects tested by permutation (Chin & Dibbern 2010),
//! Henseler's PLS-MGA (Henseler et al. 2009, from each group's bootstrap),
//! the parametric test (Keil et al. 2000) and the Welch–Satterthwaite test,
//! as SmartPLS 4 reports them; and MICOM steps 1 to 3 (Henseler, Ringle &
//! Sarstedt 2016), the measurement invariance a group comparison needs.
//!
//! - Step 1 (configural invariance) holds by construction: the same
//!   indicators, data treatment and algorithm in every group.
//! - Step 2 (compositional invariance): c, the correlation of the
//!   composite scores made with group a's and with group b's weights on
//!   the pooled (standardized) data, against its permutation
//!   distribution's 5% quantile.
//! - Step 3 (equal means and variances): the pooled estimate's scores,
//!   standardized on the pooled data; the group difference of their means
//!   and of the logarithms of their variances against the permutation
//!   distribution's 2.5% and 97.5% quantiles.
//!
//! Group rows are weightings of the same data ([`Source`]), so models with
//! interaction terms or two-stage constructs run stage one in each group.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::SeedableRng;
use serde::Serialize;

use crate::bootstrap::{Key, Progress, Source, Tick, below, keys, map_range, quantile, values};
use crate::core::Core;
use crate::dist::t_two_tailed;
use crate::model::{Mga, Options};
use crate::spec::Spec;
use crate::{Data, Error};

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GroupR2 {
    pub construct: String,
    pub r2: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GroupPath {
    pub from: String,
    pub to: String,
    pub coefficient: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GroupOuter {
    pub construct: String,
    pub indicator: String,
    pub loading: Option<f64>,
    pub weight: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GroupSpecific {
    pub path: Vec<String>,
    pub effect: Option<f64>,
}

/// One group's estimate.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MgaGroup {
    pub label: String,
    pub value: f64,
    pub n: usize,
    pub paths: Vec<GroupPath>,
    pub r2: Vec<GroupR2>,
    pub outer: Vec<GroupOuter>,
    pub total_indirect: Vec<GroupPath>,
    pub specific_indirect: Vec<GroupSpecific>,
    pub total: Vec<GroupPath>,
}

/// One estimate compared between groups a and b: a path or effect
/// `from` → `to` (`via` the constructs between, for a specific indirect
/// effect), an outer loading or weight (`from` the construct, `to` the
/// indicator), or an R² (`from` = `to` the construct).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MgaPath {
    pub from: String,
    pub to: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<String>,
    pub a: Option<f64>,
    pub b: Option<f64>,
    /// a − b.
    pub diff: Option<f64>,
    /// Permutation test, two-tailed ((count + 1) / (permutations + 1)).
    pub p_permutation: Option<f64>,
    /// Henseler's PLS-MGA, one-tailed for a > b (SmartPLS's "PLS-MGA"
    /// value: below 0.05 or above 0.95 is significant at 10%
    /// two-tailed).
    pub p_henseler: Option<f64>,
    /// 2 · min(p, 1 − p).
    pub p_henseler_two: Option<f64>,
    /// Parametric test (equal variances), two-tailed.
    pub p_parametric: Option<f64>,
    /// Welch–Satterthwaite test, two-tailed.
    pub p_welch: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MicomConstruct {
    pub name: String,
    /// Step 2: the correlation of the two groups' composites.
    pub c: Option<f64>,
    /// Its permutation distribution's 5% quantile.
    pub c_quantile: Option<f64>,
    /// Share of permutations with a c at or below the original one.
    pub c_p: Option<f64>,
    pub compositional: bool,
    /// Step 3a: mean of a − mean of b (pooled standardized scores).
    pub mean_diff: Option<f64>,
    pub mean_ci: [Option<f64>; 2],
    pub mean_p: Option<f64>,
    pub equal_mean: bool,
    /// Step 3b: ln var(a) − ln var(b).
    pub var_diff: Option<f64>,
    pub var_ci: [Option<f64>; 2],
    pub var_p: Option<f64>,
    pub equal_var: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Micom {
    /// Step 1: same indicators, data treatment and algorithm.
    pub configural: bool,
    pub constructs: Vec<MicomConstruct>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MgaComparison {
    pub a: String,
    pub b: String,
    pub paths: Vec<MgaPath>,
    pub loadings: Vec<MgaPath>,
    pub weights: Vec<MgaPath>,
    pub r2: Vec<MgaPath>,
    pub total_indirect: Vec<MgaPath>,
    pub specific_indirect: Vec<MgaPath>,
    pub total: Vec<MgaPath>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub micom: Option<Micom>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct MgaResults {
    pub group: String,
    pub permutations: usize,
    pub bootstrap: usize,
    pub seed: u64,
    pub groups: Vec<MgaGroup>,
    pub comparisons: Vec<MgaComparison>,
}

/// One permutation: path differences, MICOM's c per construct, step 3's
/// (mean, log variance) differences per construct.
type PermRun = (Vec<f64>, Vec<f64>, Vec<(f64, f64)>);

/// Step 3's statistic: (difference, interval, p, within the interval).
type Step3 = (Option<f64>, [Option<f64>; 2], Option<f64>, bool);

fn opt(x: f64) -> Option<f64> {
    x.is_finite().then_some(x)
}

/// One estimate on the rows counted `counts`, with the compared
/// statistics (`keys`' order).
fn fit(
    src: &Source,
    spec: &Spec,
    opts: &Options,
    counts: &[u32],
    keys: &[Key],
) -> Option<(Core, Vec<f64>)> {
    src.estimate(spec, opts, counts).map(|(s, c)| {
        let v = values(keys, &s, spec, &c);
        (c, v)
    })
}

/// Composite scores of block j with weights `w` (n × p standardized `z`).
fn composite(z: &[f64], p: usize, rows: &[usize], spec: &Spec, j: usize, w: &[f64]) -> Vec<f64> {
    rows.iter()
        .map(|&r| spec.blocks[j].iter().map(|&i| w[i] * z[r * p + i]).sum())
        .collect()
}

fn corr(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        sab += (x - ma) * (y - mb);
        saa += (x - ma).powi(2);
        sbb += (y - mb).powi(2);
    }
    sab / (saa * sbb).sqrt()
}

fn mean_var(v: &[f64]) -> (f64, f64) {
    let n = v.len() as f64;
    let m = v.iter().sum::<f64>() / n;
    let var = v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0);
    (m, var)
}

/// A random permutation of `0..n` from the stream `stream`.
fn shuffled(seed: u64, stream: u64, n: usize) -> Vec<usize> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    rng.set_stream(stream);
    let mut v: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        let j = below(&mut rng, i + 1);
        v.swap(i, j);
    }
    v
}

/// `p` of the permutation distribution `dist` for an observed `obs`
/// (two-tailed, as cSEM's MICOM: share beyond ±|obs|).
fn two_sided_share(dist: &[f64], obs: f64) -> f64 {
    let a = obs.abs();
    dist.iter().filter(|d| **d > a || **d < -a).count() as f64 / dist.len().max(1) as f64
}

pub(crate) fn run(
    data: &Data,
    spec: &Spec,
    src: &Source,
    kept: &[usize],
    set: &Mga,
    opts: &Options,
    progress: Option<&Progress>,
) -> Result<MgaResults, Error> {
    let gcol = data.column(&set.group).ok_or_else(|| {
        Error::Model(format!("the group column {} is not in the data", set.group))
    })?;
    let p = spec.p();
    let n = kept.len();
    let gval: Vec<f64> = kept.iter().map(|&r| data.get(r, gcol)).collect();
    let mut values: Vec<f64> = gval.iter().copied().filter(|v| v.is_finite()).collect();
    values.sort_by(f64::total_cmp);
    values.dedup();
    if !set.groups.is_empty() {
        values.retain(|v| {
            let label = data.label(gcol, *v);
            set.groups.iter().any(|g| {
                g.trim().eq_ignore_ascii_case(label.trim())
                    || g.trim().parse::<f64>().is_ok_and(|x| x == *v)
            })
        });
    }
    if values.len() < 2 {
        return Err(Error::Data(format!(
            "multigroup analysis needs at least two groups in {}",
            set.group
        )));
    }
    if values.len() > 12 {
        return Err(Error::Data(format!(
            "{} has {} different values: choose the groups to compare",
            set.group,
            values.len()
        )));
    }
    let mut o = opts.clone();
    o.bootstrap = None;
    o.predict = None;
    o.ipma = None;
    o.mga = None;
    let rows_of = |v: f64| -> Vec<usize> { (0..n).filter(|&r| gval[r] == v).collect() };
    let mask_of = |rows: &[usize]| {
        let mut m = vec![0u32; n];
        for &r in rows {
            m[r] = 1;
        }
        m
    };
    // What the groups are compared on: paths, outer loadings and weights,
    // R², indirect and total effects.
    let keys: Vec<Key> = keys(spec)
        .into_iter()
        .filter(|k| {
            matches!(
                k,
                Key::Path(..)
                    | Key::Loading(_)
                    | Key::Weight(_)
                    | Key::R2(_)
                    | Key::TotalIndirect(..)
                    | Key::Specific(_)
                    | Key::Total(..)
            )
        })
        .collect();
    let keys = &keys;
    let name = |j: usize| spec.names[j].clone();
    let mut groups = Vec::new();
    let mut fits = Vec::new();
    for &v in &values {
        let rows = rows_of(v);
        let label = data.label(gcol, v);
        if rows.len() < 5 {
            return Err(Error::Data(format!(
                "group {label} has {} cases: too few to estimate the model",
                rows.len()
            )));
        }
        let (c, vals) = fit(src, spec, &o, &mask_of(&rows), keys).ok_or_else(|| {
            Error::Estimation(format!("the model could not be estimated in group {label}"))
        })?;
        let mut total_indirect = Vec::new();
        let mut specific_indirect = Vec::new();
        let mut total = Vec::new();
        for (key, &v) in keys.iter().zip(&vals) {
            match *key {
                Key::TotalIndirect(f, t) | Key::Total(f, t) => {
                    let e = GroupPath {
                        from: name(f),
                        to: name(t),
                        coefficient: opt(v),
                    };
                    if matches!(key, Key::Total(..)) {
                        total.push(e);
                    } else {
                        total_indirect.push(e);
                    }
                }
                Key::Specific(i) => specific_indirect.push(GroupSpecific {
                    path: spec.chains[i].iter().map(|&j| name(j)).collect(),
                    effect: opt(v),
                }),
                _ => {}
            }
        }
        groups.push(MgaGroup {
            label,
            value: v,
            n: rows.len(),
            paths: spec
                .paths
                .iter()
                .map(|&(f, t)| GroupPath {
                    from: spec.names[f].clone(),
                    to: spec.names[t].clone(),
                    coefficient: opt(c.beta[(f, t)]),
                })
                .collect(),
            r2: (0..spec.k())
                .filter(|&j| !spec.preds[j].is_empty())
                .map(|j| GroupR2 {
                    construct: spec.names[j].clone(),
                    r2: opt(c.r2[j]),
                })
                .collect(),
            outer: (0..p)
                .map(|i| GroupOuter {
                    construct: name(spec.ind_block[i]),
                    indicator: spec.ind_names[i].clone(),
                    loading: opt(c.loadings[i]),
                    weight: opt(c.w[i]),
                })
                .collect(),
            total_indirect,
            specific_indirect,
            total,
        });
        fits.push((rows, c, vals));
    }

    let pairs: Vec<(usize, usize)> = (0..values.len())
        .flat_map(|a| (a + 1..values.len()).map(move |b| (a, b)))
        .collect();
    let perms = set.permutations;
    let boots = set.bootstrap;
    if let Some(pr) = progress {
        pr.start(pairs.len() * (perms + 2 * boots));
    }
    let stopped = || progress.is_some_and(Progress::is_cancelled);
    let tick = || {
        if let Some(pr) = progress {
            pr.step();
        }
    };
    let k = spec.k();
    let mut comparisons = Vec::new();
    for (pi, &(ga, gb)) in pairs.iter().enumerate() {
        let (rows_a, ca, va) = &fits[ga];
        let (rows_b, cb, vb) = &fits[gb];
        let (na, nb) = (rows_a.len(), rows_b.len());
        let pooled: Vec<usize> = rows_a.iter().chain(rows_b).copied().collect();
        let pool_mask = mask_of(&pooled);
        // The pooled data, standardized on the pooled rows.
        let x = src
            .rows(p, Some(&pool_mask))
            .ok_or_else(|| Error::Estimation("the pooled data could not be prepared".into()))?;
        let mut z = x.to_vec();
        for i in 0..p {
            let col: Vec<f64> = pooled.iter().map(|&r| x[r * p + i]).collect();
            let (m, v) = mean_var(&col);
            let sd = v.sqrt();
            for r in 0..n {
                z[r * p + i] = (x[r * p + i] - m) / sd;
            }
        }
        let c_of = |wa: &[f64], wb: &[f64]| -> Vec<f64> {
            (0..k)
                .map(|j| {
                    corr(
                        &composite(&z, p, &pooled, spec, j, wa),
                        &composite(&z, p, &pooled, spec, j, wb),
                    )
                })
                .collect()
        };
        let c_orig = c_of(&ca.w, &cb.w);
        // Step 3's scores: the pooled estimate's weights.
        let pooled_fit = if set.micom {
            src.estimate(spec, &o, &pool_mask).map(|(_, c)| c)
        } else {
            None
        };
        let pooled_scores: Option<Vec<Vec<f64>>> = pooled_fit.as_ref().map(|c| {
            (0..k)
                .map(|j| {
                    let s = composite(&z, p, &pooled, spec, j, &c.w);
                    let (m, v) = mean_var(&s);
                    s.iter().map(|x| (x - m) / v.sqrt()).collect()
                })
                .collect()
        });
        // Positions 0..na of `pooled` are group a.
        let step3 = |order: &[usize]| -> Vec<(f64, f64)> {
            let Some(sc) = &pooled_scores else {
                return Vec::new();
            };
            (0..k)
                .map(|j| {
                    let a: Vec<f64> = order[..na].iter().map(|&t| sc[j][t]).collect();
                    let b: Vec<f64> = order[na..].iter().map(|&t| sc[j][t]).collect();
                    let (ma, va) = mean_var(&a);
                    let (mb, vb) = mean_var(&b);
                    (ma - mb, va.ln() - vb.ln())
                })
                .collect()
        };
        let identity: Vec<usize> = (0..pooled.len()).collect();
        let step3_orig = step3(&identity);

        // Permutations: path differences, c, and step 3's statistics.
        let seed = set.seed;
        let perm_runs: Vec<Option<PermRun>> = map_range(perms, |t| {
            if stopped() {
                return None;
            }
            let _done = Tick(&tick);
            let order = shuffled(seed, ((pi as u64) << 40) | t as u64, pooled.len());
            let ra: Vec<usize> = order[..na].iter().map(|&q| pooled[q]).collect();
            let rb: Vec<usize> = order[na..].iter().map(|&q| pooled[q]).collect();
            let (fa, xa) = fit(src, spec, &o, &mask_of(&ra), keys)?;
            let (fb, xb) = fit(src, spec, &o, &mask_of(&rb), keys)?;
            let diffs = xa.iter().zip(&xb).map(|(a, b)| a - b).collect();
            Some((diffs, c_of(&fa.w, &fb.w), step3(&order)))
        });
        if stopped() {
            return Err(Error::Cancelled);
        }
        let perm_ok: Vec<&PermRun> = perm_runs.iter().flatten().collect();

        // Each group's bootstrap.
        let boot_group = |rows: &[usize], stream: u64| -> Vec<Vec<f64>> {
            let runs: Vec<Option<Vec<f64>>> = map_range(boots, |b| {
                if stopped() {
                    return None;
                }
                let _done = Tick(&tick);
                let mut rng = ChaCha8Rng::seed_from_u64(seed);
                rng.set_stream((stream << 40) | b as u64);
                let mut counts = vec![0u32; n];
                for _ in 0..rows.len() {
                    counts[rows[below(&mut rng, rows.len())]] += 1;
                }
                fit(src, spec, &o, &counts, keys).map(|(_, v)| v)
            });
            runs.into_iter().flatten().collect()
        };
        let boot_a = boot_group(rows_a, (pi as u64) * 2 + 1);
        let boot_b = boot_group(rows_b, (pi as u64) * 2 + 2);
        if stopped() {
            return Err(Error::Cancelled);
        }

        let mut cmp = MgaComparison {
            a: groups[ga].label.clone(),
            b: groups[gb].label.clone(),
            ..Default::default()
        };
        for (e, key) in keys.iter().enumerate() {
            let (a, b) = (va[e], vb[e]);
            let diff = a - b;
            let dist: Vec<f64> = perm_ok.iter().map(|r| r.0[e]).collect();
            let p_perm = (dist.iter().filter(|d| d.abs() >= diff.abs()).count() as f64 + 1.0)
                / (dist.len() as f64 + 1.0);
            // PLS-MGA: the bootstrap distributions centred on the
            // estimates; p = share of pairs with b* ≥ a* (ties ½).
            let centred = |v: &[Vec<f64>], orig: f64| -> Vec<f64> {
                let m = v.iter().map(|x| x[e]).sum::<f64>() / v.len().max(1) as f64;
                let mut out: Vec<f64> = v.iter().map(|x| x[e] - m + orig).collect();
                out.sort_by(f64::total_cmp);
                out
            };
            let sa = centred(&boot_a, a);
            let sb = centred(&boot_b, b);
            let mut acc = 0.0;
            for &x in &sa {
                let above = sb.len() - sb.partition_point(|&y| y <= x);
                let equal = sb.partition_point(|&y| y <= x) - sb.partition_point(|&y| y < x);
                acc += above as f64 + 0.5 * equal as f64;
            }
            let p_h = acc / (sa.len() * sb.len()).max(1) as f64;
            let se = |v: &[f64]| {
                let (_, var) = mean_var(v);
                var.sqrt()
            };
            let (sea, seb) = (se(&sa), se(&sb));
            let (fa, fb) = (na as f64, nb as f64);
            let pooled_se = ((fa - 1.0).powi(2) / (fa + fb - 2.0) * sea * sea
                + (fb - 1.0).powi(2) / (fa + fb - 2.0) * seb * seb)
                .sqrt()
                * (1.0 / fa + 1.0 / fb).sqrt();
            let p_par = t_two_tailed(diff / pooled_se, fa + fb - 2.0);
            let wa = (fa - 1.0) / fa * sea * sea;
            let wb = (fb - 1.0) / fb * seb * seb;
            let df = (wa + wb).powi(2)
                / ((fa - 1.0) / (fa * fa) * sea.powi(4) + (fb - 1.0) / (fb * fb) * seb.powi(4))
                - 2.0;
            let p_welch = t_two_tailed(diff / (wa + wb).sqrt(), df);
            let (from, to, via) = match *key {
                Key::Path(f, t) | Key::TotalIndirect(f, t) | Key::Total(f, t) => {
                    (name(f), name(t), Vec::new())
                }
                Key::Loading(i) | Key::Weight(i) => (
                    name(spec.ind_block[i]),
                    spec.ind_names[i].clone(),
                    Vec::new(),
                ),
                Key::R2(j) => (name(j), name(j), Vec::new()),
                Key::Specific(i) => {
                    let c = &spec.chains[i];
                    (
                        name(c[0]),
                        name(c[c.len() - 1]),
                        c[1..c.len() - 1].iter().map(|&j| name(j)).collect(),
                    )
                }
                _ => continue,
            };
            let row = MgaPath {
                from,
                to,
                via,
                a: opt(a),
                b: opt(b),
                diff: opt(diff),
                p_permutation: (!dist.is_empty()).then_some(p_perm),
                p_henseler: (!sa.is_empty() && !sb.is_empty()).then_some(p_h),
                p_henseler_two: (!sa.is_empty() && !sb.is_empty())
                    .then_some(2.0 * p_h.min(1.0 - p_h)),
                p_parametric: opt(p_par),
                p_welch: opt(p_welch),
            };
            match key {
                Key::Path(..) => cmp.paths.push(row),
                Key::Loading(_) => cmp.loadings.push(row),
                Key::Weight(_) => cmp.weights.push(row),
                Key::R2(_) => cmp.r2.push(row),
                Key::TotalIndirect(..) => cmp.total_indirect.push(row),
                Key::Specific(_) => cmp.specific_indirect.push(row),
                _ => cmp.total.push(row),
            }
        }

        let micom = set.micom.then(|| {
            let constructs = (0..k)
                .map(|j| {
                    let mut cs: Vec<f64> = perm_ok
                        .iter()
                        .map(|r| r.1[j])
                        .filter(|v| v.is_finite())
                        .collect();
                    cs.sort_by(f64::total_cmp);
                    let c = c_orig[j];
                    let q05 = quantile(&cs, 0.05);
                    let c_p =
                        cs.iter().filter(|v| **v <= c).count() as f64 / cs.len().max(1) as f64;
                    let stat = |which: usize| -> Step3 {
                        let Some(&orig) = step3_orig.get(j) else {
                            return (None, [None, None], None, false);
                        };
                        let obs = if which == 0 { orig.0 } else { orig.1 };
                        let mut d: Vec<f64> = perm_ok
                            .iter()
                            .filter_map(|r| r.2.get(j))
                            .map(|v| if which == 0 { v.0 } else { v.1 })
                            .filter(|v| v.is_finite())
                            .collect();
                        d.sort_by(f64::total_cmp);
                        let lo = quantile(&d, 0.025);
                        let hi = quantile(&d, 0.975);
                        let pv = two_sided_share(&d, obs);
                        (
                            opt(obs),
                            [opt(lo), opt(hi)],
                            (!d.is_empty()).then_some(pv),
                            obs >= lo && obs <= hi,
                        )
                    };
                    let (mean_diff, mean_ci, mean_p, equal_mean) = stat(0);
                    let (var_diff, var_ci, var_p, equal_var) = stat(1);
                    MicomConstruct {
                        name: spec.names[j].clone(),
                        c: opt(c),
                        c_quantile: opt(q05),
                        c_p: (!cs.is_empty()).then_some(c_p),
                        compositional: c >= q05 || (c - 1.0).abs() < 1e-12,
                        mean_diff,
                        mean_ci,
                        mean_p,
                        equal_mean,
                        var_diff,
                        var_ci,
                        var_p,
                        equal_var,
                    }
                })
                .collect();
            Micom {
                configural: true,
                constructs,
            }
        });
        cmp.micom = micom;
        comparisons.push(cmp);
    }
    Ok(MgaResults {
        group: data.names()[gcol].clone(),
        permutations: perms,
        bootstrap: boots,
        seed: set.seed,
        groups,
        comparisons,
    })
}
