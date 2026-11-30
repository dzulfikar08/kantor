//! The estimation and everything reported from it.

use kantor_pls::{Code, Data, Likelihood, Missing, Model, Progress, SemOptions, Table};

use crate::Error;
use crate::boot;
use crate::fit;
use crate::linalg::Mat;
use crate::ml::{self, Sample, State};
use crate::normality;
use crate::results::*;
use crate::robust;
use crate::spec::{Implied, Kind, Mats, Spec};

/// The model's indicators from the data, missing values handled:
/// `(x n × p row-major, kept data rows)`.
pub(crate) fn prepare(
    data: &Data,
    names: &[String],
    opts: &SemOptions,
) -> Result<(Vec<f64>, Vec<usize>), Error> {
    let cols: Vec<usize> = names
        .iter()
        .map(|n| {
            data.column(n).ok_or_else(|| {
                Error::Model(format!("the indicator {n} is not a column of the data"))
            })
        })
        .collect::<Result<_, _>>()?;
    let missing = |v: f64| !v.is_finite() || opts.missing_value == Some(v);
    let p = cols.len();
    let mut x = Vec::new();
    let mut kept = Vec::new();
    match opts.missing {
        Missing::Listwise => {
            for r in 0..data.rows() {
                if cols.iter().all(|&c| !missing(data.get(r, c))) {
                    x.extend(cols.iter().map(|&c| data.get(r, c)));
                    kept.push(r);
                }
            }
        }
        Missing::Mean => {
            let means: Vec<f64> = cols
                .iter()
                .map(|&c| {
                    let (s, k) = (0..data.rows())
                        .map(|r| data.get(r, c))
                        .filter(|&v| !missing(v))
                        .fold((0.0, 0usize), |(s, k), v| (s + v, k + 1));
                    if k == 0 { f64::NAN } else { s / k as f64 }
                })
                .collect();
            for r in 0..data.rows() {
                for (j, &c) in cols.iter().enumerate() {
                    let v = data.get(r, c);
                    x.push(if missing(v) { means[j] } else { v });
                }
                kept.push(r);
            }
        }
    }
    let n = kept.len();
    if n <= p {
        return Err(Error::Data(format!(
            "{n} complete cases for {p} indicators: CB-SEM needs more cases than indicators (at least 100, better 200)"
        )));
    }
    Ok((x, kept))
}

/// The sample moments of rows `x` with the likelihood's divisor.
pub(crate) fn sample(x: &[f64], n: usize, p: usize, lik: Likelihood) -> Result<Sample, Error> {
    let unbiased = lik == Likelihood::Wishart;
    let s = boot::weighted_cov(x, p, &vec![1; n], unbiased);
    for i in 0..p {
        if s[(i, i)].partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return Err(Error::Data(
                "an indicator has the same value in every case".into(),
            ));
        }
    }
    let nn = if unbiased { n as f64 - 1.0 } else { n as f64 };
    Sample::new(s, nn, n as f64).ok_or_else(|| {
        Error::Data(
            "the indicators' covariance matrix is not positive definite: some indicators are copies or sums of others, or there are too few cases"
                .into(),
        )
    })
}

/// Fit with the identification checks, turning failures into messages.
pub(crate) fn fit_model(
    spec: &Spec,
    samples: &[Sample],
    max_iter: usize,
) -> Result<ml::Fitted, Error> {
    let df = spec.df();
    if df < 0 {
        return Err(Error::Model(format!(
            "the model is not identified: {} free parameters but only {} variances and covariances (df = {df}); fix parameters or add indicators",
            spec.q(),
            spec.q() as i64 + df
        )));
    }
    let start = ml::start(spec, samples);
    match ml::fit(spec, samples, start, max_iter) {
        Ok(f) => Ok(f),
        Err(ml::FitError::BadStart) => Err(Error::Estimation(
            "no admissible starting values: the model's covariance matrix is not positive definite at the start".into(),
        )),
        Err(ml::FitError::NotIdentified(k)) => {
            let what = spec.params.get(k).map_or_else(String::new, |p| {
                spec.describe(p.slots[0].kind)
            });
            Err(Error::Model(format!(
                "the model is not identified: {what} can't be estimated apart from the other parameters (check the constructs' scales, two-indicator constructs and correlated errors)"
            )))
        }
    }
}

/// The cells reported, in AMOS's order: paths, loadings, covariances,
/// variances (free ones and fixed ones such as markers).
pub(crate) fn reported_cells(spec: &Spec, group: usize) -> Vec<(Kind, bool)> {
    let mut cells: Vec<(Kind, bool)> = Vec::new();
    for p in &spec.params {
        if let Some(s) = p.slots.iter().find(|s| s.group == group) {
            cells.push((s.kind, true));
        }
    }
    let (p, m) = (spec.p(), spec.m());
    for i in 0..p {
        for k in 0..m {
            if spec.base.lam[(i, k)] != 0.0 && !spec.is_free(0, Kind::Load(i, k)) {
                cells.push((Kind::Load(i, k), false));
            }
        }
    }
    for k in 0..m {
        if spec.base.psi[(k, k)] != 0.0 && !spec.is_free(0, Kind::psi(k, k)) {
            cells.push((Kind::psi(k, k), false));
        }
    }
    for &i in &spec.single {
        cells.push((Kind::theta(i, i), false));
    }
    cells.sort_by_key(|(k, _)| match *k {
        Kind::Beta(t, f) => (0, t, f),
        Kind::Load(i, f) => (1, f, i),
        Kind::Psi(a, b) if a != b => (2, b, a),
        Kind::Theta(a, b) if a != b => (3, b, a),
        Kind::Psi(a, _) => (4, a, 0),
        Kind::Theta(a, _) => (5, a, 0),
    });
    cells
}

/// What the matrices imply beyond the parameters: standardized values,
/// SMCs and effects.
pub(crate) struct Derived {
    pub imp: Implied,
    pub std: Vec<f64>,
    pub smc_ind: Vec<f64>,
    pub smc_fac: Vec<f64>,
    /// Total effects (I − B)⁻¹ − I among constructs.
    pub total: Mat,
}

pub(crate) fn derive(spec: &Spec, mats: &Mats, cells: &[(Kind, bool)]) -> Option<Derived> {
    let imp = Implied::of(mats)?;
    let phi = &imp.phi;
    let sig = &imp.sigma;
    let sd = |v: f64| if v > 0.0 { v.sqrt() } else { f64::NAN };
    let std = cells
        .iter()
        .map(|&(k, _)| {
            let v = mats.get(k);
            match k {
                Kind::Load(i, f) => v * sd(phi[(f, f)]) / sd(sig[(i, i)]),
                Kind::Beta(t, f) => v * sd(phi[(f, f)]) / sd(phi[(t, t)]),
                Kind::Psi(a, b) if a == b => v / phi[(a, a)],
                Kind::Psi(a, b) => v / (sd(mats.psi[(a, a)]) * sd(mats.psi[(b, b)])),
                Kind::Theta(a, b) if a == b => v / sig[(a, a)],
                Kind::Theta(a, b) => v / (sd(mats.theta[(a, a)]) * sd(mats.theta[(b, b)])),
            }
        })
        .collect();
    let smc_ind = (0..spec.p())
        .map(|i| 1.0 - mats.theta[(i, i)] / sig[(i, i)])
        .collect();
    let smc_fac = (0..spec.m())
        .map(|k| 1.0 - mats.psi[(k, k)] / phi[(k, k)])
        .collect();
    let mut total = imp.a.clone();
    for k in 0..spec.m() {
        total[(k, k)] -= 1.0;
    }
    Some(Derived {
        imp,
        std,
        smc_ind,
        smc_fac,
        total,
    })
}

/// Pairs (from, to) of constructs joined by a chain of two or more paths.
fn indirect_pairs(spec: &Spec) -> Vec<(usize, usize)> {
    let m = spec.m();
    let adj = |t: usize, f: usize| spec.is_free(0, Kind::Beta(t, f));
    // reach[t][f]: a chain of one or more paths from f to t.
    let mut reach = vec![vec![false; m]; m];
    for t in 0..m {
        for f in 0..m {
            reach[t][f] = adj(t, f);
        }
    }
    for k in 0..m {
        for t in 0..m {
            for f in 0..m {
                if reach[t][k] && reach[k][f] {
                    reach[t][f] = true;
                }
            }
        }
    }
    let mut out = Vec::new();
    for f in 0..m {
        for t in 0..m {
            if t == f {
                continue;
            }
            // Two or more steps: f → k (one path), then k ⇝ t.
            if (0..m).any(|k| adj(k, f) && reach[t][k]) {
                out.push((f, t));
            }
        }
    }
    out
}

/// Every chain of two or more paths between two constructs (recursive
/// models; at most 500).
fn chains(spec: &Spec) -> Vec<Vec<usize>> {
    let m = spec.m();
    let mut out = Vec::new();
    fn walk(spec: &Spec, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        if out.len() >= 500 {
            return;
        }
        let last = *path.last().expect("non-empty chain");
        for t in 0..spec.m() {
            if spec.is_free(0, Kind::Beta(t, last)) && !path.contains(&t) {
                path.push(t);
                if path.len() >= 3 {
                    out.push(path.clone());
                }
                walk(spec, path, out);
                path.pop();
            }
        }
    }
    for f in 0..m {
        let mut path = vec![f];
        walk(spec, &mut path, &mut out);
    }
    out
}

fn chain_value(mats: &Mats, phi: &Mat, chain: &[usize]) -> (f64, f64) {
    let mut v = 1.0;
    for w in chain.windows(2) {
        v *= mats.beta[(w[1], w[0])];
    }
    let (f, t) = (chain[0], chain[chain.len() - 1]);
    (v, v * (phi[(f, f)] / phi[(t, t)]).sqrt())
}

fn table(rows: &[String], cols: &[String], f: impl Fn(usize, usize) -> f64) -> Table {
    Table {
        rows: rows.to_vec(),
        cols: cols.to_vec(),
        values: (0..rows.len())
            .map(|r| {
                (0..cols.len())
                    .map(|c| {
                        let v = f(r, c);
                        v.is_finite().then_some(v)
                    })
                    .collect()
            })
            .collect(),
    }
}

pub(crate) fn kind_of(spec: &Spec, k: Kind) -> (ParamKind, String, String) {
    let ind = |i: usize| spec.ind[i].clone();
    let fac = |k: usize| spec.fac[k].clone();
    match k {
        Kind::Load(i, f) => (ParamKind::Loading, fac(f), ind(i)),
        Kind::Beta(t, f) => (ParamKind::Path, fac(f), fac(t)),
        Kind::Psi(a, b) if a == b => {
            let kind = if spec.endo[a] {
                ParamKind::DisturbanceVariance
            } else {
                ParamKind::Variance
            };
            (kind, fac(a), fac(a))
        }
        Kind::Psi(a, b) => {
            let kind = if spec.endo[a] {
                ParamKind::DisturbanceCovariance
            } else {
                ParamKind::Covariance
            };
            (kind, fac(b), fac(a))
        }
        Kind::Theta(a, b) if a == b => (ParamKind::ErrorVariance, ind(a), ind(a)),
        Kind::Theta(a, b) => (ParamKind::ErrorCovariance, ind(b), ind(a)),
    }
}

/// Words a warning with its code.
struct Warnings {
    text: Vec<String>,
    codes: Vec<Code>,
}

impl Warnings {
    fn add(&mut self, code: &'static str, args: &[&str], text: String) {
        self.codes.push(Code::new(code, args));
        self.text.push(text);
    }
}

fn r3(x: f64) -> String {
    format!("{x:.3}")
}

/// Estimate `model` on `data`.
pub fn estimate_with(
    data: &Data,
    model: &Model,
    opts: &SemOptions,
    progress: Option<&Progress>,
) -> Result<SemResults, Error> {
    if let Some(col) = &opts.group {
        return crate::multigroup::estimate(data, model, opts, col, progress);
    }
    let spec = Spec::new(model, opts, 1)?;
    let (x, kept) = prepare(data, &spec.ind, opts)?;
    let n = kept.len();
    let p = spec.p();
    let m = spec.m();
    let samples = vec![sample(&x, n, p, opts.likelihood)?];
    let fitted = fit_model(&spec, &samples, opts.max_iterations.max(1))?;
    let mut warn = Warnings {
        text: Vec::new(),
        codes: Vec::new(),
    };
    if !fitted.converged {
        warn.add(
            "not_converged",
            &[&fitted.iterations.to_string()],
            format!(
                "the estimation did not converge in {} iterations: the estimates can't be trusted",
                fitted.iterations
            ),
        );
    }
    let st = State::new(&spec, &samples, &fitted.theta)
        .ok_or_else(|| Error::Estimation("the solution is not admissible".into()))?;
    let (h, _) = ml::info_grad(&spec, &samples, &st);
    let ntot = ml::total_n(&samples);
    let hinv = h.spd_inverse().map(|(i, _)| i);
    if hinv.is_none() {
        warn.add(
            "singular_information",
            &[],
            "the information matrix is singular: standard errors can't be computed (the model may not be identified)".into(),
        );
    }
    let se: Vec<f64> = (0..spec.q())
        .map(|k| {
            hinv.as_ref()
                .map_or(f64::NAN, |hi| (2.0 / ntot * hi[(k, k)]).max(0.0).sqrt())
        })
        .collect();

    let mats = &st.mats[0];
    let cells = reported_cells(&spec, 0);
    let d = derive(&spec, mats, &cells)
        .ok_or_else(|| Error::Estimation("the solution is not admissible".into()))?;
    let param_of = |k: Kind| {
        spec.params
            .iter()
            .position(|pp| pp.slots.iter().any(|s| s.group == 0 && s.kind == k))
    };

    // Robust (Satorra–Bentler).
    let robust_fit = if opts.robust {
        if p > 60 {
            warn.add(
                "robust_too_large",
                &[&p.to_string()],
                format!("robust (Satorra–Bentler) statistics are computed for up to 60 indicators; this model has {p}"),
            );
            None
        } else {
            let s_ml = boot::weighted_cov(&x, p, &vec![1; n], false);
            robust::satorra_bentler(&spec, &st, &x, n, &s_ml)
        }
    } else {
        None
    };

    let mut estimates: Vec<Estimate> = cells
        .iter()
        .zip(&d.std)
        .map(|(&(k, free), &std)| {
            let (kind, from, to) = kind_of(&spec, k);
            let est = mats.get(k);
            let (se, rse) = match param_of(k) {
                Some(j) if free => (
                    se[j],
                    robust_fit.as_ref().map(|r| r.acov[(j, j)].max(0.0).sqrt()),
                ),
                _ => (f64::NAN, None),
            };
            let cr = est / se;
            Estimate {
                kind,
                from,
                to,
                free,
                estimate: est,
                se,
                cr,
                p: kantor_stats::dist::normal_two_tailed(cr),
                std,
                robust_se: rse,
                boot: None,
                boot_std: None,
            }
        })
        .collect();

    // Heywood cases and other improper solutions.
    for e in &estimates {
        if e.kind.is_variance() && e.estimate < 0.0 {
            let label = match e.kind {
                ParamKind::ErrorVariance => {
                    let i = spec.ind_index(&e.from).unwrap_or(0);
                    format!("e{} ({})", i + 1, e.from)
                }
                _ => e.from.clone(),
            };
            warn.add(
                "negative_variance",
                &[&label, &r3(e.estimate)],
                format!(
                    "{label} has a negative variance ({}): a Heywood case; the solution is not admissible (check that indicator, or the construct's number of indicators)",
                    r3(e.estimate)
                ),
            );
        }
        if e.kind == ParamKind::Loading && e.std.abs() > 1.0 {
            warn.add(
                "std_loading_above_one",
                &[&e.to, &r3(e.std)],
                format!(
                    "the standardized loading of {} is {} (above 1): a Heywood case",
                    e.to,
                    r3(e.std)
                ),
            );
        }
    }
    if d.imp.phi.cholesky().is_none() && m > 1 {
        warn.add(
            "phi_not_pd",
            &[],
            "the constructs' covariance matrix is not positive definite (a correlation above 1 or a negative variance): the solution is not admissible".into(),
        );
    }
    for e in &estimates {
        if e.kind == ParamKind::Covariance && e.std.abs() > 1.0 {
            warn.add(
                "correlation_above_one",
                &[&e.from, &e.to, &r3(e.std)],
                format!(
                    "the correlation of {} and {} is {} (above 1): the two constructs aren't distinct",
                    e.from,
                    e.to,
                    r3(e.std)
                ),
            );
        }
    }

    // Squared multiple correlations: endogenous constructs, then
    // indicators.
    let mut smc: Vec<Smc> = Vec::new();
    for k in 0..m {
        if spec.endo[k] {
            smc.push(Smc {
                name: spec.fac[k].clone(),
                construct: true,
                value: d.smc_fac[k],
                boot: None,
            });
        }
    }
    for i in 0..p {
        smc.push(Smc {
            name: spec.ind[i].clone(),
            construct: false,
            value: d.smc_ind[i],
            boot: None,
        });
    }

    // Effects.
    let phi = &d.imp.phi;
    let stdz = |v: f64, t: usize, f: usize| v * (phi[(f, f)] / phi[(t, t)]).sqrt();
    let indirect_m = Mat::from_fn(m, m, |t, f| d.total[(t, f)] - mats.beta[(t, f)]);
    let fac = &spec.fac;
    let effects = Effects {
        total: table(fac, fac, |t, f| d.total[(t, f)]),
        direct: table(fac, fac, |t, f| mats.beta[(t, f)]),
        indirect: table(fac, fac, |t, f| indirect_m[(t, f)]),
        total_std: table(fac, fac, |t, f| stdz(d.total[(t, f)], t, f)),
        direct_std: table(fac, fac, |t, f| stdz(mats.beta[(t, f)], t, f)),
        indirect_std: table(fac, fac, |t, f| stdz(indirect_m[(t, f)], t, f)),
    };
    let pairs = indirect_pairs(&spec);
    let mut indirect: Vec<IndirectEffect> = pairs
        .iter()
        .map(|&(f, t)| IndirectEffect {
            from: fac[f].clone(),
            to: fac[t].clone(),
            estimate: indirect_m[(t, f)],
            std: stdz(indirect_m[(t, f)], t, f),
            direct: mats.beta[(t, f)],
            direct_std: stdz(mats.beta[(t, f)], t, f),
            boot: None,
            boot_std: None,
            mediation: None,
        })
        .collect();
    let recursive = spec.recursive();
    let chain_list = if recursive { chains(&spec) } else { Vec::new() };
    let mut specific: Vec<SpecificIndirect> = chain_list
        .iter()
        .map(|c| {
            let (v, s) = chain_value(mats, phi, c);
            SpecificIndirect {
                path: c.iter().map(|&k| fac[k].clone()).collect(),
                estimate: v,
                std: s,
                boot: None,
                boot_std: None,
            }
        })
        .collect();
    if !recursive {
        warn.add(
            "non_recursive",
            &[],
            "the structural model has a feedback loop (non-recursive): check that it is identified; specific indirect effects aren't listed".into(),
        );
    }

    // Fit.
    let mut fit = fit::compute(
        &samples,
        std::slice::from_ref(&d.imp.sigma),
        fitted.f,
        spec.q(),
        n,
    );
    if let Some(r) = &robust_fit {
        let chi2 = fit.chi2 / r.c;
        let chib = fit.baseline_chi2 / r.c_baseline;
        let df = fit.df as f64;
        let dfb = fit.baseline_df as f64;
        let dd = (chi2 - df).max(0.0);
        let db = (chib - dfb).max(dd);
        fit.robust = Some(fit::Robust {
            chi2,
            scaling: r.c,
            p: kantor_stats::dist::chi2_upper(chi2, df),
            baseline_chi2: chib,
            baseline_scaling: r.c_baseline,
            cfi: if db > 0.0 { 1.0 - dd / db } else { 1.0 },
            tli: (chib / dfb - chi2 / df) / (chib / dfb - 1.0),
            rmsea: (dd / (df * fit.n)).sqrt(),
        });
    }

    // Validity.
    let validity = validity(&spec, &estimates, phi, &samples[0].s);

    // Residuals.
    let s = &samples[0].s;
    let sig = &d.imp.sigma;
    let ind = &spec.ind;
    let sample_cov = table(ind, ind, |i, j| s[(i, j)]);
    let implied_cov = table(ind, ind, |i, j| sig[(i, j)]);
    let residual_cov = table(ind, ind, |i, j| s[(i, j)] - sig[(i, j)]);
    let std_residuals = table(ind, ind, |i, j| {
        let r = s[(i, j)] - sig[(i, j)];
        // The variance of an unbiased sample covariance under normality.
        let v = (sig[(i, i)] * sig[(j, j)] + sig[(i, j)] * sig[(i, j)]) / (n as f64 - 1.0);
        if r.abs() < 1e-12 { 0.0 } else { r / v.sqrt() }
    });

    // Modification indices.
    let modification = match &hinv {
        Some(hi) => modification_indices(&spec, &samples, &st, hi, ntot, opts.mi_threshold),
        None => Vec::new(),
    };

    // Normality and outliers.
    let normality = normality::normality(&x, n, p, ind);
    let outliers = normality::outliers(&x, n, p, &kept, 100);

    // Bootstrap.
    let mut boot_info = None;
    if let Some(b) = &opts.bootstrap
        && b.samples > 0
    {
        let q = spec.q();
        let ncell = cells.len();
        let nsmc = smc.len();
        let npair = pairs.len();
        let nchain = chain_list.len();
        let values = |theta: &[f64], _: &Sample| -> Option<Vec<f64>> {
            let mm = spec.mats(theta).remove(0);
            let dd = derive(&spec, &mm, &cells)?;
            let ph = &dd.imp.phi;
            let mut v = Vec::with_capacity(q + ncell + nsmc + 2 * (npair + nchain));
            v.extend(cells.iter().map(|&(k, _)| mm.get(k)));
            v.extend_from_slice(&dd.std);
            for k in 0..m {
                if spec.endo[k] {
                    v.push(dd.smc_fac[k]);
                }
            }
            v.extend_from_slice(&dd.smc_ind);
            for &(f, t) in &pairs {
                let ind = dd.total[(t, f)] - mm.beta[(t, f)];
                v.push(ind);
                v.push(ind * (ph[(f, f)] / ph[(t, t)]).sqrt());
            }
            for c in &chain_list {
                let (a, b) = chain_value(&mm, ph, c);
                v.push(a);
                v.push(b);
            }
            Some(v)
        };
        let unbiased = opts.likelihood == Likelihood::Wishart;
        let setup = boot::Setup {
            spec: &spec,
            x: &x,
            n,
            unbiased,
            theta: &fitted.theta,
            max_iter: opts.max_iterations.max(1),
            samples: b.samples,
            seed: b.seed,
        };
        if let Some(pr) = progress {
            pr.start(b.samples * if b.bollen_stine { 2 } else { 1 });
        }
        let (runs, failed) = boot::resample(&setup, 0, progress, values).ok_or(Error::Cancelled)?;
        if runs.len() < 2 {
            warn.add(
                "bootstrap_failed",
                &[],
                "the bootstrap failed: the model could not be estimated in the resamples".into(),
            );
        } else {
            let a = b.alpha;
            let mut j = 0;
            for e in estimates.iter_mut() {
                e.boot = Some(boot::stat(&runs, j, e.estimate, a));
                j += 1;
            }
            for e in estimates.iter_mut() {
                e.boot_std = Some(boot::stat(&runs, j, e.std, a));
                j += 1;
            }
            for s in smc.iter_mut() {
                s.boot = Some(boot::stat(&runs, j, s.value, a));
                j += 1;
            }
            for ie in indirect.iter_mut() {
                ie.boot = Some(boot::stat(&runs, j, ie.estimate, a));
                ie.boot_std = Some(boot::stat(&runs, j + 1, ie.std, a));
                j += 2;
            }
            for se in specific.iter_mut() {
                se.boot = Some(boot::stat(&runs, j, se.estimate, a));
                se.boot_std = Some(boot::stat(&runs, j + 1, se.std, a));
                j += 2;
            }
            // Mediation types from the bias-corrected intervals.
            for ie in indirect.iter_mut() {
                let excludes = |b: &BootStat| b.bc_lo > 0.0 || b.bc_hi < 0.0;
                let ind_sig = ie.boot.as_ref().is_some_and(excludes);
                let direct = estimates
                    .iter()
                    .find(|e| e.kind == ParamKind::Path && e.from == ie.from && e.to == ie.to);
                let dir_sig = direct.and_then(|e| e.boot.as_ref()).is_some_and(excludes);
                let kind = match (ind_sig, dir_sig) {
                    (true, false) => "full",
                    (true, true) if ie.estimate * ie.direct > 0.0 => "complementary",
                    (true, true) => "competitive",
                    (false, true) => "direct_only",
                    (false, false) => "none",
                };
                ie.mediation = Some(kind.to_owned());
            }
        }
        if b.bollen_stine
            && let Some(z) = boot::bollen_stine_data(&x, n, p, &samples[0].s, &d.imp.sigma)
        {
            let setup = boot::Setup { x: &z, ..setup };
            // Each resample's chi² = n F at its own optimum.
            let stat = |theta: &[f64], s: &Sample| -> Option<Vec<f64>> {
                let f = ml::objective(&spec, std::slice::from_ref(s), theta)?;
                Some(vec![s.n * f])
            };
            let (bs, _) =
                boot::resample(&setup, b.samples as u64, progress, stat).ok_or(Error::Cancelled)?;
            if !bs.is_empty() {
                let worse = bs.iter().filter(|v| v[0] >= fit.chi2).count();
                fit.bollen_stine_p = Some(worse as f64 / bs.len() as f64);
            }
        }
        boot_info = Some(BootInfo {
            samples: b.samples,
            failed,
            seed: b.seed,
            alpha: b.alpha,
        });
    }

    if n < 100 {
        warn.add(
            "small_sample",
            &[&n.to_string()],
            format!("{n} cases: maximum likelihood CB-SEM needs at least 100 to 150 (200 is the usual advice)"),
        );
    }

    Ok(SemResults {
        n,
        rows: data.rows(),
        likelihood: opts.likelihood,
        identification: opts.identification,
        indicators: spec.ind.clone(),
        error_labels: (1..=p).map(|i| format!("e{i}")).collect(),
        constructs: spec.fac.clone(),
        endogenous: (0..m)
            .filter(|&k| spec.endo[k])
            .map(|k| spec.fac[k].clone())
            .collect(),
        disturbance_labels: (0..m)
            .filter(|&k| spec.endo[k])
            .enumerate()
            .map(|(j, k)| (spec.fac[k].clone(), format!("d{}", j + 1)))
            .collect(),
        converged: fitted.converged,
        iterations: fitted.iterations,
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
        modification,
        mi_threshold: opts.mi_threshold,
        normality,
        outliers,
        bootstrap: boot_info,
        multigroup: None,
        warnings: warn.text,
        warning_codes: warn.codes,
    })
}

/// CR, AVE, MSV, MaxR(H), Fornell–Larcker and HTMT.
fn validity(spec: &Spec, est: &[Estimate], phi: &Mat, s: &Mat) -> Validity {
    let m = spec.m();
    let fac = &spec.fac;
    let corr = Mat::from_fn(m, m, |a, b| {
        phi[(a, b)] / (phi[(a, a)] * phi[(b, b)]).sqrt()
    });
    let mut constructs = Vec::with_capacity(m);
    for k in 0..m {
        let lams: Vec<(String, f64)> = spec.blocks[k]
            .iter()
            .filter_map(|&i| {
                est.iter()
                    .find(|e| {
                        e.kind == ParamKind::Loading && e.from == fac[k] && e.to == spec.ind[i]
                    })
                    .map(|e| (e.to.clone(), e.std))
            })
            .collect();
        let sum: f64 = lams.iter().map(|l| l.1).sum();
        let sq: f64 = lams.iter().map(|l| l.1 * l.1).sum();
        let err: f64 = lams.iter().map(|l| 1.0 - l.1 * l.1).sum();
        let ave = sq / lams.len() as f64;
        let cr = sum * sum / (sum * sum + err);
        let h: f64 = lams.iter().map(|l| l.1 * l.1 / (1.0 - l.1 * l.1)).sum();
        let max_r_h = if lams.iter().all(|l| l.1.abs() < 1.0) {
            1.0 / (1.0 + 1.0 / h)
        } else {
            f64::NAN
        };
        let msv = (0..m)
            .filter(|&l| l != k)
            .map(|l| corr[(k, l)] * corr[(k, l)])
            .fold(f64::NAN, f64::max);
        constructs.push(ConstructValidity {
            name: fac[k].clone(),
            indicators: lams.len(),
            cr,
            ave,
            sqrt_ave: ave.sqrt(),
            msv,
            max_r_h,
            below_05: lams
                .iter()
                .filter(|l| l.1.abs() < 0.5)
                .map(|l| l.0.clone())
                .collect(),
            below_07: lams
                .iter()
                .filter(|l| l.1.abs() < 0.7)
                .map(|l| l.0.clone())
                .collect(),
        });
    }
    let correlations = table(fac, fac, |a, b| corr[(a, b)]);
    let fornell_larcker = table(fac, fac, |a, b| {
        if a == b {
            constructs[a].sqrt_ave
        } else if b < a {
            corr[(a, b)]
        } else {
            f64::NAN
        }
    });
    // HTMT from the indicators' correlations.
    let p = spec.p();
    let r = Mat::from_fn(p, p, |i, j| s[(i, j)] / (s[(i, i)] * s[(j, j)]).sqrt());
    let mono = |b: &[usize]| -> f64 {
        if b.len() < 2 {
            return 1.0;
        }
        let mut acc = 0.0;
        let mut cnt = 0.0;
        for (x, &i) in b.iter().enumerate() {
            for &j in &b[x + 1..] {
                acc += r[(i, j)].abs();
                cnt += 1.0;
            }
        }
        acc / cnt
    };
    let monos: Vec<f64> = spec.blocks.iter().map(|b| mono(b)).collect();
    let htmt = table(fac, fac, |a, b| {
        if b >= a {
            return f64::NAN;
        }
        let mut acc = 0.0;
        let mut cnt = 0.0;
        for &i in &spec.blocks[a] {
            for &j in &spec.blocks[b] {
                acc += r[(i, j)].abs();
                cnt += 1.0;
            }
        }
        (acc / cnt) / (monos[a] * monos[b]).sqrt()
    });
    Validity {
        constructs,
        correlations,
        fornell_larcker,
        htmt,
    }
}

/// Modification indices of every fixed-at-zero parameter that makes
/// sense to free: correlated errors, cross-loadings, paths between
/// constructs (not the reverse of one), covariances between constructs.
fn modification_indices(
    spec: &Spec,
    samples: &[Sample],
    st: &State,
    hinv: &Mat,
    ntot: f64,
    threshold: f64,
) -> Vec<ModIndex> {
    let (p, m) = (spec.p(), spec.m());
    let mut cand: Vec<Kind> = Vec::new();
    for i in 0..p {
        for j in 0..i {
            let k = Kind::theta(i, j);
            if !spec.is_free(0, k) && !spec.single.contains(&i) && !spec.single.contains(&j) {
                cand.push(k);
            }
        }
    }
    for k in 0..m {
        for l in 0..k {
            let c = Kind::psi(k, l);
            if spec.endo[k] == spec.endo[l] && !spec.is_free(0, c) && spec.base.psi[(k, l)] == 0.0 {
                cand.push(c);
            }
        }
    }
    for t in 0..m {
        for f in 0..m {
            if t != f && !spec.is_free(0, Kind::Beta(t, f)) && !spec.is_free(0, Kind::Beta(f, t)) {
                cand.push(Kind::Beta(t, f));
            }
        }
    }
    for i in 0..p {
        for k in 0..m {
            let c = Kind::Load(i, k);
            if spec.base.lam[(i, k)] == 0.0 && !spec.is_free(0, c) && !spec.single.contains(&i) {
                cand.push(c);
            }
        }
    }
    let extra: Vec<(usize, Kind)> = cand.iter().map(|&k| (0, k)).collect();
    let info = ml::extra_info(spec, samples, st, &extra);
    let mut out: Vec<ModIndex> = cand
        .iter()
        .zip(info)
        .filter_map(|(&k, (g, hee, hef))| {
            let t = hinv.mul_vec(&hef);
            let cond = hee - hef.iter().zip(&t).map(|(a, b)| a * b).sum::<f64>();
            if cond.partial_cmp(&(1e-12 * hee.abs().max(1e-300)))
                != Some(std::cmp::Ordering::Greater)
            {
                return None;
            }
            let mi = ntot / 2.0 * g * g / cond;
            let (kind, from, to) = kind_of(spec, k);
            Some(ModIndex {
                kind,
                from,
                to,
                mi,
                epc: -g / cond,
            })
        })
        .filter(|mi| mi.mi >= threshold)
        .collect();
    out.sort_by(|a, b| b.mi.total_cmp(&a.mi));
    out
}
