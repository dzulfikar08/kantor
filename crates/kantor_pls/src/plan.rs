//! Models with interaction terms (moderation) or higher-order constructs,
//! turned into ordinary models (docs/decisions/0014-pls-round-2.md).
//!
//! - The **raw model** has only data columns as indicators: interaction
//!   terms left out (with their paths), higher-order constructs with
//!   repeated indicators (or, disjoint two-stage, replaced by their
//!   dimensions). Two-stage approaches estimate it first for construct
//!   scores; `check` tests the data against it.
//! - The **final model** is what the results describe: a two-stage
//!   interaction term measured by the product of stage one's scores, a
//!   product-indicator one by the products of the standardized indicators,
//!   a two-stage higher-order construct by its dimensions' stage-one
//!   scores (the dimensions themselves left out).
//! - The [`Pipeline`] makes the final model's indicator columns from the
//!   raw ones for any weighting of the rows, so the bootstrap, the
//!   jackknife and multigroup analysis run stage one again on every
//!   subsample, as seminr does.

use std::collections::{HashMap, HashSet};

use crate::core;
use crate::linalg::Mat;
use crate::model::{
    Construct, HigherOrder, InteractionMethod, Measurement, Model, Options, Path, WeightMode,
};
use crate::spec::{Problem, Spec};

/// One part of a product: a data column or a stage-one score, both
/// standardized.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Part {
    Column(String),
    Score(String),
}

/// How a derived indicator column is made.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Derive {
    /// A construct's stage-one score.
    Score(String),
    /// The product of two standardized parts.
    Product(Part, Part),
}

#[derive(Clone, Debug)]
pub(crate) struct HocInfo {
    pub name: String,
    pub dimensions: Vec<String>,
    pub method: HigherOrder,
    pub measurement: Measurement,
}

#[derive(Clone, Debug)]
pub(crate) struct InterInfo {
    pub name: String,
    pub x: String,
    pub m: String,
    pub method: InteractionMethod,
    /// The constructs the interaction term points at.
    pub targets: Vec<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    /// What is estimated last and reported.
    pub model: Model,
    /// The model with only data columns as indicators.
    pub raw: Model,
    /// Stage one (the raw model) gives construct scores.
    pub needs_stage1: bool,
    /// Derived indicators of `model` (name → how it is made).
    pub derived: Vec<(String, Derive)>,
    /// Main-effect paths the plan added for interaction terms.
    pub added: Vec<(String, String)>,
    pub hocs: Vec<HocInfo>,
    pub interactions: Vec<InterInfo>,
}

fn problem(code: &'static str, args: &[&str], message: String) -> Problem {
    Problem::new(code, args, message)
}

impl Plan {
    /// `None` for an ordinary model (no interaction terms, no higher-order
    /// constructs).
    pub fn new(model: &Model) -> Result<Option<Plan>, Problem> {
        if !model
            .constructs
            .iter()
            .any(|c| c.is_higher_order() || c.interaction.is_some())
        {
            return Ok(None);
        }
        let by_name: HashMap<&str, &Construct> = model
            .constructs
            .iter()
            .map(|c| (c.name.as_str(), c))
            .collect();
        // Every data column the model names (derived columns must not clash).
        let columns: HashSet<String> = model
            .constructs
            .iter()
            .flat_map(|c| c.indicators.iter().map(|i| i.trim().to_lowercase()))
            .collect();

        // Higher-order constructs.
        let mut hocs = Vec::new();
        let mut owner: HashMap<&str, &str> = HashMap::new();
        for c in model.constructs.iter().filter(|c| c.is_higher_order()) {
            if c.interaction.is_some() {
                return Err(problem(
                    "hoc_interaction",
                    &[&c.name],
                    format!(
                        "{} can't be both a higher-order construct and an interaction term",
                        c.name
                    ),
                ));
            }
            if c.dimensions.len() < 2 {
                return Err(problem(
                    "hoc_dimensions",
                    &[&c.name],
                    format!(
                        "higher-order construct {} needs at least two dimensions (lower-order constructs)",
                        c.name
                    ),
                ));
            }
            if !c.indicators.is_empty() {
                return Err(problem(
                    "hoc_indicators",
                    &[&c.name],
                    format!(
                        "higher-order construct {} takes its indicators from its dimensions; give it none of its own",
                        c.name
                    ),
                ));
            }
            for d in &c.dimensions {
                let Some(dc) = by_name.get(d.as_str()) else {
                    return Err(problem(
                        "hoc_unknown_dimension",
                        &[&c.name, d],
                        format!(
                            "{d}, a dimension of {}, is not a construct of the model",
                            c.name
                        ),
                    ));
                };
                if dc.is_higher_order()
                    || dc.interaction.is_some()
                    || dc.indicators.is_empty()
                    || *d == c.name
                {
                    return Err(problem(
                        "hoc_bad_dimension",
                        &[&c.name, d],
                        format!(
                            "{d} can't be a dimension of {}: dimensions are constructs measured by indicators",
                            c.name
                        ),
                    ));
                }
                if let Some(other) = owner.insert(d.as_str(), c.name.as_str()) {
                    return Err(problem(
                        "hoc_shared_dimension",
                        &[d, other, &c.name],
                        format!("{d} is a dimension of both {other} and {}", c.name),
                    ));
                }
            }
            hocs.push(HocInfo {
                name: c.name.clone(),
                dimensions: c.dimensions.clone(),
                method: c.higher_order.unwrap_or_default(),
                measurement: c.measurement,
            });
        }
        let hoc_of = |name: &str| hocs.iter().find(|h| h.name == name);
        // The higher-order construct a two-stage dimension belongs to.
        let staged_dim = |name: &str| {
            owner
                .get(name)
                .and_then(|&h| hoc_of(h))
                .filter(|h| h.method.two_stage())
        };

        // Interaction terms.
        let mut interactions = Vec::new();
        for c in model.constructs.iter() {
            let Some(it) = &c.interaction else { continue };
            let [x, m] = &it.of;
            if !c.indicators.is_empty() {
                return Err(problem(
                    "interaction_indicators",
                    &[&c.name],
                    format!(
                        "interaction term {} is made from its constructs; give it no indicators",
                        c.name
                    ),
                ));
            }
            for part in [x, m] {
                let Some(pc) = by_name.get(part.as_str()) else {
                    return Err(problem(
                        "interaction_unknown",
                        &[&c.name, part],
                        format!(
                            "{part}, a part of interaction term {}, is not a construct of the model",
                            c.name
                        ),
                    ));
                };
                let staged = staged_dim(part.as_str()).is_some();
                let disjoint = hoc_of(part.as_str())
                    .is_some_and(|h| h.method == HigherOrder::DisjointTwoStage);
                let pi_needs_items =
                    it.method == InteractionMethod::ProductIndicator && pc.indicators.is_empty();
                if pc.interaction.is_some() || staged || disjoint || pi_needs_items {
                    return Err(problem(
                        "interaction_bad_part",
                        &[&c.name, part],
                        format!(
                            "{part} can't be a part of interaction term {} (an interaction term, a two-stage dimension, a disjoint higher-order construct, or, for product indicators, a construct without indicators)",
                            c.name
                        ),
                    ));
                }
            }
            let targets: Vec<String> = model
                .paths
                .iter()
                .filter(|p| p.from == c.name)
                .map(|p| p.to.clone())
                .collect();
            if targets.is_empty() {
                return Err(problem(
                    "interaction_no_target",
                    &[&c.name],
                    format!(
                        "interaction term {} needs a path to the construct it moderates",
                        c.name
                    ),
                ));
            }
            if let Some(p) = model.paths.iter().find(|p| p.to == c.name) {
                return Err(problem(
                    "interaction_incoming",
                    &[&c.name, &p.from],
                    format!(
                        "interaction term {} can't be explained by {} (no paths into an interaction term)",
                        c.name, p.from
                    ),
                ));
            }
            interactions.push(InterInfo {
                name: c.name.clone(),
                x: x.clone(),
                m: m.clone(),
                method: it.method,
                targets,
            });
        }
        let is_inter = |name: &str| interactions.iter().any(|i| i.name == name);

        // The user's paths, without those between a higher-order construct
        // and its own dimensions (added in their canonical direction).
        let own = |a: &str, b: &str| {
            hoc_of(a).is_some_and(|h| h.dimensions.iter().any(|d| d == b))
                || hoc_of(b).is_some_and(|h| h.dimensions.iter().any(|d| d == a))
        };
        let mut user: Vec<(String, String)> = Vec::new();
        for p in &model.paths {
            if own(p.from.as_str(), p.to.as_str()) {
                continue;
            }
            for end in [&p.from, &p.to] {
                if let Some(h) = staged_dim(end.as_str()) {
                    return Err(problem(
                        "hoc_dimension_path",
                        &[end, &h.name],
                        format!(
                            "{end} is a dimension of {} (two-stage): draw its paths from or to {} instead",
                            h.name, h.name
                        ),
                    ));
                }
            }
            let pair = (p.from.clone(), p.to.clone());
            if !user.contains(&pair) {
                user.push(pair);
            }
        }
        // Main effects of each interaction (Hair et al. 2022: always in the
        // model).
        let mut added = Vec::new();
        for it in &interactions {
            for t in &it.targets {
                for part in [&it.x, &it.m] {
                    let pair = (part.clone(), t.clone());
                    if part != t && !user.contains(&pair) {
                        user.push(pair.clone());
                        added.push(pair);
                    }
                }
            }
        }

        // Derived column names must not be data columns.
        let mut taken: HashSet<String> = columns.clone();
        let mut fresh = |base: &str| {
            let mut name = base.to_owned();
            let mut k = 1;
            while taken.contains(&name.trim().to_lowercase()) {
                k += 1;
                name = if k == 2 {
                    format!("{base} (score)")
                } else {
                    format!("{base} (score {k})")
                };
            }
            taken.insert(name.trim().to_lowercase());
            name
        };

        let canonical = |h: &HocInfo, d: &str| -> (String, String) {
            if h.measurement == Measurement::Reflective {
                (h.name.clone(), d.to_owned())
            } else {
                (d.to_owned(), h.name.clone())
            }
        };
        let repeated_items = |h: &HocInfo| -> Vec<String> {
            h.dimensions
                .iter()
                .flat_map(|d| by_name[d.as_str()].indicators.iter().cloned())
                .collect()
        };
        let hoc_construct = |h: &HocInfo, indicators: Vec<String>| {
            let src = by_name[h.name.as_str()];
            Construct {
                name: h.name.clone(),
                indicators,
                measurement: src.measurement,
                weights: src.weights,
                ..Default::default()
            }
        };

        // The raw model (stage one).
        let mut raw = Model {
            options: model.options.clone(),
            ..Default::default()
        };
        for c in &model.constructs {
            if is_inter(c.name.as_str()) {
                continue;
            }
            match hoc_of(c.name.as_str()) {
                Some(h) if h.method == HigherOrder::DisjointTwoStage => {}
                Some(h) => raw.constructs.push(hoc_construct(h, repeated_items(h))),
                None => raw.constructs.push(plain(c)),
            }
        }
        let mut raw_paths: Vec<(String, String)> = Vec::new();
        for h in &hocs {
            if h.method != HigherOrder::DisjointTwoStage {
                for d in &h.dimensions {
                    push(&mut raw_paths, canonical(h, d));
                }
            }
        }
        for (f, t) in &user {
            if is_inter(f.as_str()) {
                continue;
            }
            let ends = |n: &str| -> Vec<String> {
                match hoc_of(n) {
                    Some(h) if h.method == HigherOrder::DisjointTwoStage => h.dimensions.clone(),
                    _ => vec![n.to_owned()],
                }
            };
            for a in ends(f.as_str()) {
                for b in ends(t.as_str()) {
                    push(&mut raw_paths, (a.clone(), b));
                }
            }
        }
        raw.paths = raw_paths
            .into_iter()
            .map(|(f, t)| Path { from: f, to: t })
            .collect();

        // The final model.
        let mut derived: Vec<(String, Derive)> = Vec::new();
        let mut final_model = Model {
            options: model.options.clone(),
            layout: model.layout.clone(),
            ..Default::default()
        };
        for c in &model.constructs {
            if staged_dim(c.name.as_str()).is_some() {
                continue;
            }
            if let Some(h) = hoc_of(c.name.as_str()) {
                let items = if h.method.two_stage() {
                    h.dimensions
                        .iter()
                        .map(|d| {
                            let col = fresh(d);
                            derived.push((col.clone(), Derive::Score(d.clone())));
                            col
                        })
                        .collect()
                } else {
                    repeated_items(h)
                };
                final_model.constructs.push(hoc_construct(h, items));
                continue;
            }
            if let Some(it) = interactions.iter().find(|i| i.name == c.name) {
                let items = match it.method {
                    InteractionMethod::TwoStage => {
                        let col = fresh(&it.name);
                        derived.push((
                            col.clone(),
                            Derive::Product(Part::Score(it.x.clone()), Part::Score(it.m.clone())),
                        ));
                        vec![col]
                    }
                    InteractionMethod::ProductIndicator => {
                        let mut v = Vec::new();
                        let xs = &by_name[it.x.as_str()].indicators;
                        for (ia, a) in xs.iter().enumerate() {
                            for (ib, b) in by_name[it.m.as_str()].indicators.iter().enumerate() {
                                // A quadratic term: each pair once.
                                if it.x == it.m && ib < ia {
                                    continue;
                                }
                                let col = fresh(&format!("{a}*{b}"));
                                derived.push((
                                    col.clone(),
                                    Derive::Product(
                                        Part::Column(a.clone()),
                                        Part::Column(b.clone()),
                                    ),
                                ));
                                v.push(col);
                            }
                        }
                        v
                    }
                };
                final_model.constructs.push(Construct {
                    name: c.name.clone(),
                    indicators: items,
                    measurement: Measurement::Composite,
                    weights: Some(WeightMode::ModeA),
                    ..Default::default()
                });
                continue;
            }
            final_model.constructs.push(plain(c));
        }
        let mut final_paths: Vec<(String, String)> = Vec::new();
        for h in &hocs {
            if !h.method.two_stage() {
                for d in &h.dimensions {
                    push(&mut final_paths, canonical(h, d));
                }
            }
        }
        for pair in &user {
            push(&mut final_paths, pair.clone());
        }
        final_model.paths = final_paths
            .into_iter()
            .map(|(f, t)| Path { from: f, to: t })
            .collect();

        let needs_stage1 = hocs.iter().any(|h| h.method.two_stage())
            || interactions
                .iter()
                .any(|i| i.method == InteractionMethod::TwoStage);
        Ok(Some(Plan {
            model: final_model,
            raw,
            needs_stage1,
            derived,
            added,
            hocs,
            interactions,
        }))
    }

    /// The two-stage higher-order constructs (stage one's results are
    /// reported for their dimensions).
    pub fn staged_hocs(&self) -> bool {
        self.hocs.iter().any(|h| h.method.two_stage())
    }
}

/// Add a path once (never a loop).
fn push(v: &mut Vec<(String, String)>, pair: (String, String)) {
    if pair.0 != pair.1 && !v.contains(&pair) {
        v.push(pair);
    }
}

/// `c` without the fields the plan resolves.
fn plain(c: &Construct) -> Construct {
    Construct {
        name: c.name.clone(),
        indicators: c.indicators.clone(),
        measurement: c.measurement,
        weights: c.weights,
        ..Default::default()
    }
}

/// A source column of the pipeline.
#[derive(Clone, Debug)]
enum Src {
    Raw(usize),
    Score(usize),
    Product(Box<Src>, Box<Src>),
}

/// Stage one: the raw model resolved against the raw columns.
#[derive(Clone, Debug)]
struct Stage1 {
    spec: Spec,
    opts: Options,
}

/// Makes the final model's indicator columns from the raw columns.
#[derive(Clone, Debug)]
pub(crate) struct Pipeline {
    pub n: usize,
    q: usize,
    /// n × q raw values, row-major, centred on the full sample's means.
    raw: Vec<f64>,
    stage1: Option<Stage1>,
    cols: Vec<Src>,
    /// The augmented data's column names (`cols` in order).
    pub names: Vec<String>,
}

impl Pipeline {
    /// `raw_names`/`raw` (n × q, centred): the raw model's distinct data
    /// columns; `raw_spec`: the raw model resolved against them.
    pub fn new(
        plan: &Plan,
        raw_spec: &Spec,
        raw_names: &[String],
        raw: Vec<f64>,
        opts: &Options,
    ) -> Result<Self, crate::Error> {
        let q = raw_names.len();
        let n = raw.len() / q.max(1);
        let raw_index = |name: &str| raw_names.iter().position(|c| c == name);
        let score_index = |name: &str| raw_spec.names.iter().position(|c| c == name);
        let col_of = |name: &str| -> Result<usize, crate::Error> {
            // Indicators were resolved against the data (exact, then
            // ignoring case): the raw names are the data's.
            raw_index(name)
                .or_else(|| {
                    let norm = name.trim().to_lowercase();
                    raw_names
                        .iter()
                        .position(|c| c.trim().to_lowercase() == norm)
                })
                .ok_or_else(|| crate::Error::Model(format!("{name} is not a column of the data")))
        };
        let part =
            |p: &Part| -> Result<Src, crate::Error> {
                Ok(match p {
                    Part::Column(c) => Src::Raw(col_of(c)?),
                    Part::Score(s) => Src::Score(score_index(s).ok_or_else(|| {
                        crate::Error::Model(format!("{s} has no stage-one score"))
                    })?),
                })
            };
        let mut names = Vec::new();
        let mut cols = Vec::new();
        let mut seen = HashSet::new();
        for c in &plan.model.constructs {
            for ind in &c.indicators {
                if !seen.insert(ind.clone()) {
                    continue;
                }
                let src = match plan.derived.iter().find(|(n, _)| n == ind) {
                    Some((_, Derive::Score(s))) => part(&Part::Score(s.clone()))?,
                    Some((_, Derive::Product(a, b))) => {
                        Src::Product(Box::new(part(a)?), Box::new(part(b)?))
                    }
                    None => Src::Raw(col_of(ind)?),
                };
                names.push(ind.clone());
                cols.push(src);
            }
        }
        let mut o = opts.clone();
        o.bootstrap = None;
        o.predict = None;
        o.ipma = None;
        o.mga = None;
        Ok(Self {
            n,
            q,
            raw,
            stage1: plan.needs_stage1.then(|| Stage1 {
                spec: raw_spec.clone(),
                opts: o,
            }),
            cols,
            names,
        })
    }

    /// Raw column `i` of row `r`, centred on the full sample's mean.
    pub fn raw_value(&self, r: usize, i: usize) -> f64 {
        self.raw[r * self.q + i]
    }

    /// The augmented columns (n × names.len(), row-major, each centred on
    /// its weighted mean) with row r counted `counts[r]` times (`None`:
    /// once): stage one estimated again on those rows.
    pub fn build(&self, counts: Option<&[u32]>) -> Option<Vec<f64>> {
        let (n, q) = (self.n, self.q);
        let w = |r: usize| counts.map_or(1.0, |c| f64::from(c[r]));
        let tot: f64 = (0..n).map(w).sum();
        if tot < 3.0 {
            return None;
        }
        let mut mean = vec![0.0; q];
        for r in 0..n {
            let wr = w(r);
            if wr == 0.0 {
                continue;
            }
            for (i, m) in mean.iter_mut().enumerate() {
                *m += wr * self.raw[r * q + i];
            }
        }
        for m in &mut mean {
            *m /= tot;
        }
        let mut sd = vec![0.0; q];
        for r in 0..n {
            let wr = w(r);
            if wr == 0.0 {
                continue;
            }
            for (i, s) in sd.iter_mut().enumerate() {
                let d = self.raw[r * q + i] - mean[i];
                *s += wr * d * d;
            }
        }
        for s in &mut sd {
            *s = (*s / (tot - 1.0)).sqrt();
            if !(s.is_finite() && *s > 1e-12) {
                return None;
            }
        }
        let z = |r: usize, i: usize| (self.raw[r * q + i] - mean[i]) / sd[i];
        let mut k1 = 0;
        let mut scores = Vec::new();
        if let Some(st) = &self.stage1 {
            let spec = &st.spec;
            let (p1, k) = (spec.p(), spec.k());
            k1 = k;
            let cols = &spec.ind_cols;
            let mut s1 = Mat::identity(p1);
            for a in 0..p1 {
                for b in 0..a {
                    let mut v = 0.0;
                    for r in 0..n {
                        let wr = w(r);
                        if wr != 0.0 {
                            v += wr * z(r, cols[a]) * z(r, cols[b]);
                        }
                    }
                    let v = (v / (tot - 1.0)).clamp(-1.0, 1.0);
                    s1[(a, b)] = v;
                    s1[(b, a)] = v;
                }
            }
            let c = core::estimate(&s1, spec, &st.opts).ok()?;
            scores = vec![0.0; n * k];
            for r in 0..n {
                for i in 0..p1 {
                    scores[r * k + spec.ind_block[i]] += c.w[i] * z(r, cols[i]);
                }
            }
        }
        let m = self.cols.len();
        let mut out = vec![0.0; n * m];
        fn value(
            src: &Src,
            r: usize,
            raw: &dyn Fn(usize, usize) -> f64,
            z: &dyn Fn(usize, usize) -> f64,
            score: &dyn Fn(usize, usize) -> f64,
        ) -> f64 {
            match src {
                Src::Raw(i) => raw(r, *i),
                Src::Score(j) => score(r, *j),
                Src::Product(a, b) => {
                    let part = |s: &Src| match s {
                        Src::Raw(i) => z(r, *i),
                        Src::Score(j) => score(r, *j),
                        Src::Product(..) => f64::NAN,
                    };
                    part(a) * part(b)
                }
            }
        }
        let raw = |r: usize, i: usize| self.raw[r * q + i];
        let score = |r: usize, j: usize| scores[r * k1 + j];
        for r in 0..n {
            for (c, src) in self.cols.iter().enumerate() {
                out[r * m + c] = value(src, r, &raw, &z, &score);
            }
        }
        // Centre each column on its weighted mean (the moments then lose
        // no precision).
        for c in 0..m {
            let mut s = 0.0;
            for r in 0..n {
                s += w(r) * out[r * m + c];
            }
            let mu = s / tot;
            for r in 0..n {
                out[r * m + c] -= mu;
            }
        }
        if out.iter().any(|v| !v.is_finite()) {
            return None;
        }
        Some(out)
    }
}

/// What PLSpredict predicts in the final model: not the derived
/// indicators (products, stage-one scores), not the dimensions of a
/// repeated-indicators higher-order construct, nor a formative one (its
/// repeated indicators are its antecedents' own).
pub(crate) fn predict_scope(plan: &Plan, spec: &Spec) -> crate::predict::Scope {
    let items = spec
        .ind_names
        .iter()
        .map(|i| !plan.derived.iter().any(|(n, _)| n == i))
        .collect();
    let targets = spec
        .names
        .iter()
        .map(|name| {
            !plan.hocs.iter().any(|h| {
                !h.method.two_stage()
                    && (h.dimensions.iter().any(|d| d == name)
                        || (h.name == *name && h.measurement == Measurement::Composite))
            })
        })
        .collect();
    crate::predict::Scope { targets, items }
}

/// The final model's indicators rescaled to 0–100 for IPMA (n × p): data
/// columns from `raw100` (n × q, `raw_names`' order); a dimension's
/// stage-one score as its 0–100 performance score (stage one's weights
/// divided by the rescaled indicators' standard deviations, normalized);
/// products NaN (interaction terms are left out of IPMA).
pub(crate) fn ipma_columns(
    plan: &Plan,
    spec: &Spec,
    raw_names: &[String],
    raw100: &[f64],
    stage1: Option<&crate::Results>,
) -> Result<Vec<f64>, crate::Error> {
    let q = raw_names.len();
    let n = raw100.len() / q.max(1);
    let p = spec.p();
    let col_of = |name: &str| -> Result<usize, crate::Error> {
        let norm = name.trim().to_lowercase();
        raw_names
            .iter()
            .position(|c| c == name)
            .or_else(|| {
                raw_names
                    .iter()
                    .position(|c| c.trim().to_lowercase() == norm)
            })
            .ok_or_else(|| crate::Error::Model(format!("{name} is not a column of the data")))
    };
    let sd = |c: usize| {
        let m = (0..n).map(|r| raw100[r * q + c]).sum::<f64>() / n as f64;
        let v = (0..n).map(|r| (raw100[r * q + c] - m).powi(2)).sum::<f64>() / (n as f64 - 1.0);
        v.sqrt()
    };
    let mut out = vec![f64::NAN; n * p];
    for (i, name) in spec.ind_names.iter().enumerate() {
        let name = name.as_str();
        let col: Vec<f64> = match plan.derived.iter().find(|(d, _)| d == name) {
            Some((_, Derive::Product(..))) => continue,
            Some((_, Derive::Score(dim))) => {
                let s1 = stage1.ok_or_else(|| {
                    crate::Error::Estimation(format!("{dim} has no stage-one estimate"))
                })?;
                let mut parts = Vec::new();
                for o in s1.outer.iter().filter(|o| o.construct == *dim) {
                    let c = col_of(&o.indicator)?;
                    parts.push((c, o.weight.unwrap_or(f64::NAN) / sd(c)));
                }
                let sum: f64 = parts.iter().map(|x| x.1).sum();
                (0..n)
                    .map(|r| {
                        parts
                            .iter()
                            .map(|&(c, u)| u / sum * raw100[r * q + c])
                            .sum()
                    })
                    .collect()
            }
            None => {
                let c = col_of(name)?;
                (0..n).map(|r| raw100[r * q + c]).collect()
            }
        };
        for (r, v) in col.into_iter().enumerate() {
            out[r * p + i] = v;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(name: &str, items: &[&str]) -> Construct {
        Construct::reflective(name, items)
    }

    #[std::prelude::v1::test]
    fn interaction_adds_main_effects_and_drops_from_stage_one() {
        let m = Model {
            constructs: vec![
                c("X", &["x1", "x2"]),
                c("M", &["m1", "m2"]),
                c("Y", &["y1", "y2"]),
                Construct::interaction("X x M", "X", "M", InteractionMethod::TwoStage),
            ],
            paths: vec![Path::new("X", "Y"), Path::new("X x M", "Y")],
            ..Default::default()
        };
        let plan = Plan::new(&m).unwrap().unwrap();
        assert!(plan.needs_stage1);
        assert_eq!(plan.added, vec![("M".to_owned(), "Y".to_owned())]);
        assert_eq!(plan.raw.constructs.len(), 3);
        assert_eq!(plan.raw.paths.len(), 2);
        assert_eq!(plan.model.paths.len(), 3);
        let int = plan
            .model
            .constructs
            .iter()
            .find(|c| c.name == "X x M")
            .unwrap();
        assert_eq!(int.indicators, vec!["X x M".to_owned()]);
    }

    #[std::prelude::v1::test]
    fn product_indicators_are_every_pair() {
        let m = Model {
            constructs: vec![
                c("X", &["x1", "x2"]),
                c("M", &["m1", "m2", "m3"]),
                c("Y", &["y1", "y2"]),
                Construct::interaction("XM", "X", "M", InteractionMethod::ProductIndicator),
            ],
            paths: vec![
                Path::new("X", "Y"),
                Path::new("M", "Y"),
                Path::new("XM", "Y"),
            ],
            ..Default::default()
        };
        let plan = Plan::new(&m).unwrap().unwrap();
        assert!(!plan.needs_stage1);
        let int = plan
            .model
            .constructs
            .iter()
            .find(|c| c.name == "XM")
            .unwrap();
        assert_eq!(int.indicators.len(), 6);
        assert_eq!(int.indicators[0], "x1*m1");
    }

    #[std::prelude::v1::test]
    fn higher_order_forms() {
        let base = |how| Model {
            constructs: vec![
                c("A", &["a1", "a2"]),
                c("B", &["b1", "b2"]),
                Construct::higher_order("H", &["A", "B"], how),
                c("Y", &["y1", "y2"]),
            ],
            paths: vec![Path::new("H", "Y")],
            ..Default::default()
        };
        let rep = Plan::new(&base(HigherOrder::RepeatedIndicators))
            .unwrap()
            .unwrap();
        assert!(!rep.needs_stage1);
        let h = rep.model.constructs.iter().find(|c| c.name == "H").unwrap();
        assert_eq!(h.indicators, vec!["a1", "a2", "b1", "b2"]);
        assert!(rep.model.paths.contains(&Path::new("H", "A")));
        let two = Plan::new(&base(HigherOrder::TwoStage)).unwrap().unwrap();
        assert!(two.needs_stage1);
        assert_eq!(two.model.constructs.len(), 2);
        let h = two.model.constructs.iter().find(|c| c.name == "H").unwrap();
        assert_eq!(h.indicators, vec!["A", "B"]);
        assert!(two.raw.paths.contains(&Path::new("H", "B")));
        let dis = Plan::new(&base(HigherOrder::DisjointTwoStage))
            .unwrap()
            .unwrap();
        assert!(dis.raw.constructs.iter().all(|c| c.name != "H"));
        assert!(dis.raw.paths.contains(&Path::new("A", "Y")));
        assert!(dis.raw.paths.contains(&Path::new("B", "Y")));
        // A dimension's own paths are refused in two-stage models.
        let mut bad = base(HigherOrder::TwoStage);
        bad.paths.push(Path::new("A", "Y"));
        assert_eq!(Plan::new(&bad).unwrap_err().code.code, "hoc_dimension_path");
    }
}
