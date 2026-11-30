//! The model as LISREL matrices (all-y notation): indicators x = Λ η + ε,
//! constructs η = B η + ζ, so Σ = Λ (I − B)⁻¹ Ψ (I − B)⁻ᵀ Λᵀ + Θ. Which
//! cells are free, which are fixed (a marker loading of 1, a unit
//! variance, a single indicator's error variance of 0), and the
//! parameters' order.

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
}

impl Mats {
    pub fn get(&self, k: Kind) -> f64 {
        match k {
            Kind::Load(i, f) => self.lam[(i, f)],
            Kind::Beta(t, f) => self.beta[(t, f)],
            Kind::Psi(a, b) => self.psi[(a, b)],
            Kind::Theta(a, b) => self.theta[(a, b)],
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
        Some(Implied {
            a,
            phi,
            g,
            h,
            sigma,
        })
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
        }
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
    /// Single-indicator constructs' indicators (error variance fixed at 0).
    pub single: Vec<usize>,
    pub groups: usize,
    /// The fixed values every group starts from (free cells 0).
    pub base: Mats,
    pub params: Vec<Param>,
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

    pub fn ind_index(&self, name: &str) -> Option<usize> {
        self.ind.iter().position(|x| x == name)
    }

    pub fn fac_index(&self, name: &str) -> Option<usize> {
        self.fac.iter().position(|x| x == name)
    }

    /// Model degrees of freedom: sample moments minus free parameters.
    pub fn df(&self) -> i64 {
        let p = self.p() as i64;
        self.groups as i64 * p * (p + 1) / 2 - self.q() as i64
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
                if self.is_free(0, Kind::Beta(t, f)) {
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
            if c.is_higher_order() {
                return Err(Error::Unsupported(format!(
                    "{} is a higher-order construct; draw it as a construct measured by its dimensions' items, or use PLS-SEM",
                    c.name
                )));
            }
            if c.measurement == Measurement::Composite {
                return Err(Error::Model(format!(
                    "{} is formative (composite); CB-SEM estimates reflective constructs only: make it reflective or use PLS-SEM",
                    c.name
                )));
            }
            if c.indicators.is_empty() {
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

        let mut base = Mats {
            lam: Mat::zeros(p, m),
            beta: Mat::zeros(m, m),
            psi: Mat::zeros(m, m),
            theta: Mat::zeros(p, p),
        };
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
        for &(t, f) in &beta_free {
            free.push(Kind::Beta(t, f));
        }
        // Construct variances (exogenous) and disturbance variances.
        for k in 0..m {
            let unit_var = opts.identification == Identification::UnitVariance
                && !endo[k]
                && blocks[k].len() > 1;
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
            if single.contains(&i) {
                continue;
            }
            free.push(Kind::theta(i, i));
        }
        // Order: loadings, paths, covariances of constructs, variances of
        // constructs, error variances, error covariances (AMOS's tables).
        free.sort_by_key(|k| match *k {
            Kind::Load(i, f) => (0, f, i),
            Kind::Beta(t, f) => (1, t, f),
            Kind::Psi(a, b) if a != b => (2, b, a),
            Kind::Psi(a, _) => (3, a, 0),
            Kind::Theta(a, b) if a == b => (4, a, 0),
            Kind::Theta(a, b) => (5, b, a),
        });
        let params = (0..groups)
            .flat_map(|g| {
                free.iter().map(move |&kind| Param {
                    slots: vec![Slot { group: g, kind }],
                })
            })
            .collect();
        Ok(Spec {
            ind,
            fac,
            endo,
            blocks,
            single,
            groups,
            base,
            params,
        })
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
        match kind {
            Kind::Load(i, f) => format!("{} -> {}", self.fac[f], self.ind[i]),
            Kind::Beta(t, f) => format!("{} -> {}", self.fac[f], self.fac[t]),
            Kind::Psi(a, b) if a == b => format!("variance of {}", self.fac[a]),
            Kind::Psi(a, b) => format!("{} <-> {}", self.fac[b], self.fac[a]),
            Kind::Theta(a, b) if a == b => format!("error variance of {}", self.ind[a]),
            Kind::Theta(a, b) => format!("errors of {} <-> {}", self.ind[b], self.ind[a]),
        }
    }
}
