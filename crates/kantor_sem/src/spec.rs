//! The model as LISREL matrices (all-y notation): indicators x = ν +
//! Λ η + ε, constructs η = α + B η + ζ, so
//! Σ = Λ (I − B)⁻¹ Ψ (I − B)⁻ᵀ Λᵀ + Θ and μ = ν + Λ (I − B)⁻¹ α. Which cells are free, which are fixed (a
//! marker loading of 1, a unit variance, a single indicator's error
//! variance of 0, a construct mean of 0), which are held equal (labels,
//! invariance across groups), and the parameters' order.

use std::collections::BTreeMap;

use kantor_pls::{Identification, Measurement, Model, SemOptions};

use crate::Error;
use crate::linalg::Mat;

/// One cell of the model matrices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Λ[indicator, construct].
    Load(usize, usize),
    /// B[to, from]: a path between constructs.
    Beta(usize, usize),
    /// Ψ[k, l] with k ≥ l: a construct's variance (exogenous) or
    /// disturbance variance (endogenous), or a covariance.
    Psi(usize, usize),
    /// Θ[i, j] with i ≥ j: an error variance or a correlated error.
    Theta(usize, usize),
    /// ν[i]: an indicator's intercept (mean structure).
    Nu(usize),
    /// α[k]: a construct's mean (exogenous) or intercept (endogenous).
    Alpha(usize),
}

impl Kind {
    pub fn psi(k: usize, l: usize) -> Kind {
        Kind::Psi(k.max(l), k.min(l))
    }

    pub fn theta(i: usize, j: usize) -> Kind {
        Kind::Theta(i.max(j), i.min(j))
    }
}

/// A cell in a group's matrices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Slot {
    pub group: usize,
    pub kind: Kind,
}

/// A free parameter: one cell, or several held equal (across groups).
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub slots: Vec<Slot>,
}

/// The model's matrices for one group.
#[derive(Clone, Debug)]
pub struct Mats {
    /// p × m.
    pub lam: Mat,
    /// m × m.
    pub beta: Mat,
    /// m × m, symmetric.
    pub psi: Mat,
    /// p × p, symmetric.
    pub theta: Mat,
    /// p intercepts.
    pub nu: Vec<f64>,
    /// m construct means (intercepts).
    pub alpha: Vec<f64>,
}

impl Mats {
    pub fn get(&self, k: Kind) -> f64 {
        match k {
            Kind::Load(i, f) => self.lam[(i, f)],
            Kind::Beta(t, f) => self.beta[(t, f)],
            Kind::Psi(a, b) => self.psi[(a, b)],
            Kind::Theta(a, b) => self.theta[(a, b)],
            Kind::Nu(i) => self.nu[i],
            Kind::Alpha(k) => self.alpha[k],
        }
    }

    pub fn set(&mut self, k: Kind, v: f64) {
        match k {
            Kind::Load(i, f) => self.lam[(i, f)] = v,
            Kind::Beta(t, f) => self.beta[(t, f)] = v,
            Kind::Psi(a, b) => {
                self.psi[(a, b)] = v;
                self.psi[(b, a)] = v;
            }
            Kind::Theta(a, b) => {
                self.theta[(a, b)] = v;
                self.theta[(b, a)] = v;
            }
            Kind::Nu(i) => self.nu[i] = v,
            Kind::Alpha(k) => self.alpha[k] = v,
        }
    }
}

/// What the model implies for one group.
#[derive(Clone, Debug)]
pub struct Implied {
    /// (I − B)⁻¹.
    pub a: Mat,
    /// The constructs' covariance matrix A Ψ Aᵀ.
    pub phi: Mat,
    /// Λ A.
    pub g: Mat,
    /// Λ Φ.
    pub h: Mat,
    pub sigma: Mat,
    /// The constructs' means A α.
    pub eta_mean: Vec<f64>,
    /// The indicators' means ν + Λ A α.
    pub mu: Vec<f64>,
}

impl Implied {
    pub fn of(m: &Mats) -> Option<Implied> {
        let k = m.beta.rows;
        let i_b = Mat::identity(k).sub(&m.beta);
        let a = i_b.inverse()?;
        let phi = a.mul(&m.psi).mul(&a.t());
        let g = m.lam.mul(&a);
        let h = m.lam.mul(&phi);
        let mut sigma = h.mul(&m.lam.t());
        for (s, t) in sigma.data.iter_mut().zip(&m.theta.data) {
            *s += t;
        }
        // Exactly symmetric.
        let p = sigma.rows;
        for i in 0..p {
            for j in 0..i {
                let v = 0.5 * (sigma[(i, j)] + sigma[(j, i)]);
                sigma[(i, j)] = v;
                sigma[(j, i)] = v;
            }
        }
        let eta_mean = a.mul_vec(&m.alpha);
        let mut mu = m.lam.mul_vec(&eta_mean);
        for (x, n) in mu.iter_mut().zip(&m.nu) {
            *x += n;
        }
        Some(Implied {
            a,
            phi,
            g,
            h,
            sigma,
            eta_mean,
            mu,
        })
    }

    /// dμ/dθ for one cell; `None` when the cell doesn't move the means.
    pub fn mean_piece(&self, kind: Kind) -> Option<Vec<f64>> {
        let p = self.sigma.rows;
        let col =
            |m: &Mat, c: usize, s: f64| (0..m.rows).map(|r| s * m[(r, c)]).collect::<Vec<f64>>();
        match kind {
            Kind::Nu(i) => {
                let mut v = vec![0.0; p];
                v[i] = 1.0;
                Some(v)
            }
            Kind::Alpha(k) => Some(col(&self.g, k, 1.0)),
            Kind::Load(i, f) if self.eta_mean[f] != 0.0 => {
                let mut v = vec![0.0; p];
                v[i] = self.eta_mean[f];
                Some(v)
            }
            Kind::Beta(t, f) if self.eta_mean[f] != 0.0 => Some(col(&self.g, t, self.eta_mean[f])),
            _ => None,
        }
    }

    /// dΣ/dθ for one cell as `u vᵀ + v uᵀ`.
    pub fn pieces(&self, kind: Kind) -> (Vec<f64>, Vec<f64>) {
        let p = self.sigma.rows;
        let unit = |i: usize| {
            let mut v = vec![0.0; p];
            v[i] = 1.0;
            v
        };
        let col = |m: &Mat, c: usize| (0..m.rows).map(|r| m[(r, c)]).collect::<Vec<f64>>();
        let half = |mut v: Vec<f64>| {
            for x in &mut v {
                *x *= 0.5;
            }
            v
        };
        match kind {
            Kind::Load(i, f) => (unit(i), col(&self.h, f)),
            Kind::Beta(t, f) => (col(&self.g, t), col(&self.h, f)),
            Kind::Psi(k, l) if k == l => (col(&self.g, k), half(col(&self.g, k))),
            Kind::Psi(k, l) => (col(&self.g, k), col(&self.g, l)),
            Kind::Theta(i, j) if i == j => (unit(i), half(unit(i))),
            Kind::Theta(i, j) => (unit(i), unit(j)),
            Kind::Nu(_) | Kind::Alpha(_) => (vec![0.0; p], vec![0.0; p]),
        }
    }

    /// Whether the cell moves Σ (mean-structure cells don't).
    pub fn moves_sigma(kind: Kind) -> bool {
        !matches!(kind, Kind::Nu(_) | Kind::Alpha(_))
    }
}

/// The model in matrix form.
#[derive(Clone, Debug)]
pub struct Spec {
    /// Indicators (data columns) in the order of the matrices.
    pub ind: Vec<String>,
    /// Constructs.
    pub fac: Vec<String>,
    /// Whether each construct has a path pointing at it.
    pub endo: Vec<bool>,
    /// Each construct's own indicators, in the model's order.
    pub blocks: Vec<Vec<usize>>,
    /// Each second-order construct's dimensions (first-order constructs
    /// that load on it); empty for the others.
    pub dims: Vec<Vec<usize>>,
    /// Single-indicator constructs' indicators (error variance fixed at 0).
    pub single: Vec<usize>,
    pub groups: usize,
    /// A mean structure: intercepts (and construct means) are parameters
    /// and the indicators' means are fitted.
    pub means: bool,
    /// Ordinal indicators (WLSMV): their error variances aren't
    /// parameters (1 minus what the constructs explain).
    pub ordinal: Vec<bool>,
    /// The fixed values every group starts from (free cells 0).
    pub base: Mats,
    pub params: Vec<Param>,
    /// The user's labels of cells (`model.labels`).
    pub labels: BTreeMap<Kind, String>,
}

impl Spec {
    pub fn p(&self) -> usize {
        self.ind.len()
    }

    pub fn m(&self) -> usize {
        self.fac.len()
    }

    pub fn q(&self) -> usize {
        self.params.len()
    }

    /// The matrices of every group for parameter values `theta`.
    pub fn mats(&self, theta: &[f64]) -> Vec<Mats> {
        let mut out = vec![self.base.clone(); self.groups];
        for (param, &v) in self.params.iter().zip(theta) {
            for s in &param.slots {
                out[s.group].set(s.kind, v);
            }
        }
        out
    }

    /// Whether the cell is free in group `g`.
    pub fn is_free(&self, g: usize, kind: Kind) -> bool {
        self.params
            .iter()
            .any(|p| p.slots.iter().any(|s| s.group == g && s.kind == kind))
    }

    /// Ordinal indicators whose error variance is fixed by the others
    /// (WLSMV's delta parameterization).
    pub fn ordinal_fixed(&self) -> Vec<usize> {
        (0..self.p())
            .filter(|&i| self.ordinal[i] && !self.single.contains(&i))
            .collect()
    }

    /// Whether B[t, f] is a second-order loading (f's dimension t).
    pub fn is_higher_loading(&self, t: usize, f: usize) -> bool {
        self.dims.get(f).is_some_and(|d| d.contains(&t))
    }

    pub fn ind_index(&self, name: &str) -> Option<usize> {
        self.ind.iter().position(|x| x == name)
    }

    /// Sample moments per group: variances and covariances, and means
    /// with a mean structure.
    pub fn moments(&self) -> usize {
        let p = self.p();
        p * (p + 1) / 2 - self.ordinal_fixed().len() + if self.means { p } else { 0 }
    }

    /// Model degrees of freedom: sample moments minus free parameters.
    pub fn df(&self) -> i64 {
        (self.groups * self.moments()) as i64 - self.q() as i64
    }

    /// Whether the structural model has no loops.
    pub fn recursive(&self) -> bool {
        let m = self.m();
        // Kahn's algorithm on the paths.
        let mut indeg = vec![0usize; m];
        for t in 0..m {
            for f in 0..m {
                if self.base.beta[(t, f)] != 0.0 || self.is_free(0, Kind::Beta(t, f)) {
                    indeg[t] += 1;
                }
            }
        }
        let mut done = 0;
        let mut stack: Vec<usize> = (0..m).filter(|&k| indeg[k] == 0).collect();
        while let Some(f) = stack.pop() {
            done += 1;
            for t in 0..m {
                // Fixed cells (a second-order construct's marker loading)
                // count as the free ones do.
                if self.base.beta[(t, f)] != 0.0 || self.is_free(0, Kind::Beta(t, f)) {
                    indeg[t] -= 1;
                    if indeg[t] == 0 {
                        stack.push(t);
                    }
                }
            }
        }
        done == m
    }

    /// Build the matrices from the model JSON.
    pub fn new(model: &Model, opts: &SemOptions, groups: usize) -> Result<Spec, Error> {
        if model.constructs.is_empty() {
            return Err(Error::Model("the model has no constructs".into()));
        }
        let mut fac: Vec<String> = Vec::new();
        for c in &model.constructs {
            if c.name.trim().is_empty() {
                return Err(Error::Model("a construct without a name".into()));
            }
            if fac.contains(&c.name) {
                return Err(Error::Model(format!("construct {} appears twice", c.name)));
            }
            if c.interaction.is_some() {
                return Err(Error::Unsupported(format!(
                    "{} is an interaction term; CB-SEM here estimates models without interaction terms (use PLS-SEM for moderation)",
                    c.name
                )));
            }
            if c.measurement == Measurement::Composite {
                return Err(Error::Model(format!(
                    "{} is formative (composite); CB-SEM estimates reflective constructs only: make it reflective or use PLS-SEM",
                    c.name
                )));
            }
            if c.is_higher_order() {
                // A second-order factor: its dimensions load on it.
                if !c.indicators.is_empty() {
                    return Err(Error::Model(format!(
                        "{} has both indicators and dimensions: a second-order construct is measured by its dimensions only",
                        c.name
                    )));
                }
                if c.dimensions.len() < 2 {
                    return Err(Error::Model(format!(
                        "{} is a second-order construct with fewer than two dimensions",
                        c.name
                    )));
                }
            } else if c.indicators.is_empty() {
                return Err(Error::Model(format!("{} has no indicators", c.name)));
            }
            fac.push(c.name.clone());
        }
        let m = fac.len();
        let mut ind: Vec<String> = Vec::new();
        for c in &model.constructs {
            for i in &c.indicators {
                if fac.contains(i) {
                    return Err(Error::Model(format!(
                        "{i} is both a construct and an indicator"
                    )));
                }
                if !ind.contains(i) {
                    ind.push(i.clone());
                }
            }
        }
        let p = ind.len();
        let fi = |name: &str| fac.iter().position(|x| x == name);
        let ii = |name: &str| ind.iter().position(|x| x == name);

        // Second-order constructs' dimensions: first-order constructs.
        let mut dims: Vec<Vec<usize>> = vec![Vec::new(); m];
        for (k, c) in model.constructs.iter().enumerate() {
            for d in &c.dimensions {
                let Some(di) = fi(d) else {
                    return Err(Error::Model(format!(
                        "{d}, a dimension of {}, isn't a construct of the model",
                        c.name
                    )));
                };
                if model.constructs[di].is_higher_order() {
                    return Err(Error::Unsupported(format!(
                        "{d} is itself a second-order construct: CB-SEM here estimates second-order constructs of first-order ones"
                    )));
                }
                if di == k || dims[k].contains(&di) {
                    return Err(Error::Model(format!(
                        "{} lists {d} twice or as its own dimension",
                        c.name
                    )));
                }
                dims[k].push(di);
            }
        }
        let mut endo = vec![false; m];
        let mut beta_free = Vec::new();
        for path in &model.paths {
            let (Some(f), Some(t)) = (fi(&path.from), fi(&path.to)) else {
                return Err(Error::Model(format!(
                    "the path {} -> {} names a construct that isn't in the model",
                    path.from, path.to
                )));
            };
            if f == t {
                return Err(Error::Model(format!("{} has a path to itself", path.from)));
            }
            if !beta_free.contains(&(t, f)) {
                beta_free.push((t, f));
            }
            endo[t] = true;
        }
        for ds in &dims {
            for &d in ds {
                endo[d] = true;
            }
        }

        let mut base = Mats {
            lam: Mat::zeros(p, m),
            beta: Mat::zeros(m, m),
            psi: Mat::zeros(m, m),
            theta: Mat::zeros(p, p),
            nu: vec![0.0; p],
            alpha: vec![0.0; m],
        };
        let ordinal_names = ordinal_indicators(opts, &ind);
        let ordinal: Vec<bool> = ind.iter().map(|i| ordinal_names.contains(i)).collect();
        let mut free: Vec<Kind> = Vec::new();
        let mut blocks = Vec::with_capacity(m);
        let mut single = Vec::new();
        for (k, c) in model.constructs.iter().enumerate() {
            let block: Vec<usize> = c.indicators.iter().filter_map(|x| ii(x)).collect();
            let unit_var = opts.identification == Identification::UnitVariance && !endo[k];
            for (j, &i) in block.iter().enumerate() {
                if j == 0 && (!unit_var || block.len() == 1) {
                    base.lam[(i, k)] = 1.0;
                } else {
                    free.push(Kind::Load(i, k));
                }
            }
            if block.len() == 1 {
                single.push(block[0]);
            }
            blocks.push(block);
        }
        // Second-order loadings: B[dimension, construct], the first fixed
        // at 1 (or all free with the construct's variance 1).
        for (k, ds) in dims.iter().enumerate() {
            let unit_var = opts.identification == Identification::UnitVariance && !endo[k];
            for (j, &d) in ds.iter().enumerate() {
                if beta_free.contains(&(d, k)) || beta_free.contains(&(k, d)) {
                    return Err(Error::Model(format!(
                        "{} is a dimension of {} and has a path with it too",
                        fac[d], fac[k]
                    )));
                }
                if j == 0 && !unit_var {
                    base.beta[(d, k)] = 1.0;
                } else {
                    free.push(Kind::Beta(d, k));
                }
            }
        }
        for &(t, f) in &beta_free {
            free.push(Kind::Beta(t, f));
        }
        // Construct variances (exogenous) and disturbance variances.
        for k in 0..m {
            let unit_var = opts.identification == Identification::UnitVariance
                && !endo[k]
                && (blocks[k].len() > 1 || !dims[k].is_empty());
            if unit_var {
                base.psi[(k, k)] = 1.0;
            } else {
                free.push(Kind::psi(k, k));
            }
        }
        if opts.exogenous_covariances {
            for k in 0..m {
                for l in 0..k {
                    if !endo[k] && !endo[l] {
                        free.push(Kind::psi(k, l));
                    }
                }
            }
        }
        let mut theta_cov = Vec::new();
        for cov in &model.covariances {
            let (a, b) = (cov.a.as_str(), cov.b.as_str());
            if a == b {
                return Err(Error::Model(format!("a covariance of {a} with itself")));
            }
            let kind = match ((fi(a), fi(b)), (ii(a), ii(b))) {
                ((Some(k), Some(l)), _) => {
                    if endo[k] != endo[l] {
                        return Err(Error::Model(format!(
                            "{a} and {b}: a covariance joins two exogenous constructs or two endogenous constructs' disturbances, not one of each"
                        )));
                    }
                    Kind::psi(k, l)
                }
                (_, (Some(i), Some(j))) => Kind::theta(i, j),
                _ => {
                    return Err(Error::Model(format!(
                        "the covariance {a} <-> {b} names something that isn't in the model (two constructs or two indicators)"
                    )));
                }
            };
            if !free.contains(&kind) {
                free.push(kind);
                if matches!(kind, Kind::Theta(..)) {
                    theta_cov.push(kind);
                }
            }
        }
        for i in 0..p {
            if single.contains(&i) || ordinal[i] {
                continue;
            }
            free.push(Kind::theta(i, i));
        }
        let means = opts.means || opts.missing == kantor_pls::Missing::Fiml || groups > 1;
        if means {
            for i in 0..p {
                free.push(Kind::Nu(i));
            }
        }
        // Labels: numbers fix cells, words name them.
        let labels = parse_labels(model, &fac, &ind)?;
        for (kind, label) in &labels {
            if !free.contains(kind) {
                return Err(Error::Model(format!(
                    "the label {label} is on {}, which isn't a free parameter of the model",
                    describe_cell(&fac, &ind, *kind)
                )));
            }
            if let Ok(v) = label.trim().replace(',', ".").parse::<f64>() {
                free.retain(|k| k != kind);
                base.set(*kind, v);
            }
        }
        free.sort_by_key(|k| order_key(*k));
        let params = (0..groups)
            .flat_map(|g| {
                free.iter().map(move |&kind| Param {
                    slots: vec![Slot { group: g, kind }],
                })
            })
            .collect();
        let mut spec = Spec {
            ind,
            fac,
            endo,
            blocks,
            dims,
            single,
            groups,
            means,
            ordinal,
            base,
            params,
            labels: labels
                .into_iter()
                .filter(|(_, l)| l.trim().replace(',', ".").parse::<f64>().is_err())
                .collect(),
        };
        spec.merge_labels();
        Ok(spec)
    }

    /// Parameters whose cells carry the same label become one (in every
    /// group).
    fn merge_labels(&mut self) {
        if self.labels.is_empty() {
            return;
        }
        let mut by_label: BTreeMap<String, usize> = BTreeMap::new();
        let mut out: Vec<Param> = Vec::new();
        for p in std::mem::take(&mut self.params) {
            let label = p
                .slots
                .iter()
                .find_map(|s| self.labels.get(&s.kind))
                .cloned();
            match label {
                Some(l) => match by_label.get(&l) {
                    Some(&at) => out[at].slots.extend(p.slots),
                    None => {
                        by_label.insert(l, out.len());
                        out.push(p);
                    }
                },
                None => out.push(p),
            }
        }
        self.params = out;
    }

    /// The saturated model of `p` indicators (every variance and
    /// covariance free, and every mean with `means`): the H1 model of
    /// FIML and of robust statistics.
    pub fn saturated(names: &[String], means: bool) -> Spec {
        Spec::observed(names, means, true)
    }

    /// The independence (baseline) model: variances free, covariances 0.
    pub fn independence(names: &[String], means: bool) -> Spec {
        Spec::observed(names, means, false)
    }

    fn observed(names: &[String], means: bool, covariances: bool) -> Spec {
        let p = names.len();
        let mut base = Mats {
            lam: Mat::identity(p),
            beta: Mat::zeros(p, p),
            psi: Mat::zeros(p, p),
            theta: Mat::zeros(p, p),
            nu: vec![0.0; p],
            alpha: vec![0.0; p],
        };
        base.lam = Mat::identity(p);
        let mut free = Vec::new();
        for k in 0..p {
            for l in 0..=k {
                if k == l || covariances {
                    free.push(Kind::psi(k, l));
                }
            }
        }
        if means {
            free.extend((0..p).map(Kind::Nu));
        }
        free.sort_by_key(|k| order_key(*k));
        Spec {
            ind: names.to_vec(),
            fac: names.to_vec(),
            endo: vec![false; p],
            blocks: (0..p).map(|i| vec![i]).collect(),
            dims: vec![Vec::new(); p],
            single: (0..p).collect(),
            groups: 1,
            means,
            ordinal: vec![false; p],
            base,
            params: free
                .into_iter()
                .map(|kind| Param {
                    slots: vec![Slot { group: 0, kind }],
                })
                .collect(),
            labels: BTreeMap::new(),
        }
    }

    /// Free the constructs' means in every group but the first (scalar
    /// invariance: with intercepts equal, the groups' construct means
    /// can differ).
    pub fn free_construct_means(&mut self) {
        for g in 1..self.groups {
            for k in 0..self.m() {
                if !self.is_free(g, Kind::Alpha(k)) {
                    self.params.push(Param {
                        slots: vec![Slot {
                            group: g,
                            kind: Kind::Alpha(k),
                        }],
                    });
                }
            }
        }
    }

    /// Hold the cells listed (in every group) equal across groups: one
    /// parameter per cell instead of one per group.
    pub fn equal_across_groups(&mut self, which: impl Fn(Kind) -> bool) {
        if self.groups < 2 {
            return;
        }
        let mut merged: BTreeMap<Kind, usize> = BTreeMap::new();
        let mut out: Vec<Param> = Vec::new();
        for p in std::mem::take(&mut self.params) {
            let kind = p.slots[0].kind;
            if p.slots.len() == 1 && which(kind) {
                if let Some(&at) = merged.get(&kind) {
                    out[at].slots.extend(p.slots);
                    continue;
                }
                merged.insert(kind, out.len());
            }
            out.push(p);
        }
        self.params = out;
    }

    /// A readable name of a cell: `Visual -> x2`, `e1 <-> e2`.
    pub fn describe(&self, kind: Kind) -> String {
        describe_cell(&self.fac, &self.ind, kind)
    }
}

/// Order: loadings, paths, covariances of constructs, variances of
/// constructs, error variances, error covariances (AMOS's tables), then
/// intercepts and means.
fn order_key(k: Kind) -> (u8, usize, usize) {
    match k {
        Kind::Load(i, f) => (0, f, i),
        Kind::Beta(t, f) => (1, t, f),
        Kind::Psi(a, b) if a != b => (2, b, a),
        Kind::Psi(a, _) => (3, a, 0),
        Kind::Theta(a, b) if a == b => (4, a, 0),
        Kind::Theta(a, b) => (5, b, a),
        Kind::Nu(i) => (6, i, 0),
        Kind::Alpha(k) => (7, k, 0),
    }
}

fn describe_cell(fac: &[String], ind: &[String], kind: Kind) -> String {
    match kind {
        Kind::Load(i, f) => format!("{} -> {}", fac[f], ind[i]),
        Kind::Beta(t, f) => format!("{} -> {}", fac[f], fac[t]),
        Kind::Psi(a, b) if a == b => format!("variance of {}", fac[a]),
        Kind::Psi(a, b) => format!("{} <-> {}", fac[b], fac[a]),
        Kind::Theta(a, b) if a == b => format!("error variance of {}", ind[a]),
        Kind::Theta(a, b) => format!("errors of {} <-> {}", ind[b], ind[a]),
        Kind::Nu(i) => format!("intercept of {}", ind[i]),
        Kind::Alpha(k) => format!("mean of {}", fac[k]),
    }
}

/// The ordinal indicators of `ind` under `opts`.
pub fn ordinal_indicators(opts: &SemOptions, ind: &[String]) -> Vec<String> {
    if opts.effective_estimator() != kantor_pls::SemEstimator::Wlsmv {
        return Vec::new();
    }
    if opts.ordinal.is_empty() || opts.ordinal.iter().any(|o| o.trim() == "*") {
        return ind.to_vec();
    }
    ind.iter()
        .filter(|i| opts.ordinal.iter().any(|o| o == *i))
        .cloned()
        .collect()
}

/// `model.labels` as cells. A label key names a parameter as `F -> x1`
/// (loading or path), `A <-> B` (covariance), `x1` (variance), `x1 ~ 1`
/// (intercept or mean), or in lavaan's syntax `F =~ x1`, `Y ~ X`,
/// `A ~~ B`.
fn parse_labels(
    model: &Model,
    fac: &[String],
    ind: &[String],
) -> Result<BTreeMap<Kind, String>, Error> {
    let fi = |n: &str| fac.iter().position(|x| x == n.trim());
    let ii = |n: &str| ind.iter().position(|x| x == n.trim());
    let mut out = BTreeMap::new();
    for (key, label) in &model.labels {
        let label = label.trim();
        if label.is_empty() {
            continue;
        }
        let bad = || {
            Error::Model(format!(
                "the label {label}: {key} doesn't name a parameter of the model (write F -> x1, A <-> B, x1 or x1 ~ 1)"
            ))
        };
        let split = |op: &str| key.split_once(op).map(|(a, b)| (a.trim(), b.trim()));
        let kind = if let Some((a, b)) = split("<->").or_else(|| split("~~")) {
            match ((fi(a), fi(b)), (ii(a), ii(b))) {
                ((Some(k), Some(l)), _) => Kind::psi(k, l),
                (_, (Some(i), Some(j))) => Kind::theta(i, j),
                _ => return Err(bad()),
            }
        } else if let Some((a, b)) = split("->").or_else(|| split("=~")) {
            match (fi(a), fi(b), ii(b)) {
                (Some(f), Some(t), _) => Kind::Beta(t, f),
                (Some(f), None, Some(i)) => Kind::Load(i, f),
                _ => return Err(bad()),
            }
        } else if let Some((a, b)) = split("~") {
            if b == "1" {
                match (fi(a), ii(a)) {
                    (Some(k), _) => Kind::Alpha(k),
                    (_, Some(i)) => Kind::Nu(i),
                    _ => return Err(bad()),
                }
            } else {
                match (fi(a), fi(b)) {
                    (Some(t), Some(f)) => Kind::Beta(t, f),
                    _ => return Err(bad()),
                }
            }
        } else {
            match (fi(key), ii(key)) {
                (Some(k), _) => Kind::psi(k, k),
                (_, Some(i)) => Kind::theta(i, i),
                _ => return Err(bad()),
            }
        };
        out.insert(kind, label.to_owned());
    }
    Ok(out)
}
