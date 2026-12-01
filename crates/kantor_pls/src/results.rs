//! What `estimate` returns (serialises to the results JSON of
//! docs/pls-json.md).

use serde::Serialize;

use crate::bootstrap::{BootstrapResults, Estimate};
use crate::fimix::FimixResults;
use crate::fit::Fit;
use crate::ipma::IpmaResults;
use crate::mga::MgaResults;
use crate::model::{Algorithm, HigherOrder, InteractionMethod, Measurement, WeightMode, Weighting};
use crate::predict::PredictResults;

/// A labelled matrix (`values[row][col]`, null where undefined).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Table {
    pub rows: Vec<String>,
    pub cols: Vec<String>,
    pub values: Vec<Vec<Option<f64>>>,
}

impl Table {
    pub fn get(&self, row: &str, col: &str) -> Option<f64> {
        let r = self.rows.iter().position(|x| x == row)?;
        let c = self.cols.iter().position(|x| x == col)?;
        self.values[r][c]
    }
}

/// Quality criteria of one construct.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConstructResult {
    pub name: String,
    #[serde(rename = "type")]
    pub measurement: Measurement,
    pub weights: WeightMode,
    pub indicators: Vec<String>,
    /// Cronbach's alpha (standardized indicators). Reliability and AVE
    /// are for reflective constructs only.
    pub alpha: Option<f64>,
    /// Dijkstra–Henseler's rho_A.
    pub rho_a: Option<f64>,
    /// Composite reliability rho_C.
    pub rho_c: Option<f64>,
    /// Average variance extracted.
    pub ave: Option<f64>,
    /// None for exogenous constructs.
    pub r2: Option<f64>,
    pub r2_adj: Option<f64>,
    /// Bayesian information criterion of the construct's regression on
    /// its predecessors (SmartPLS's BIC; lower is better).
    pub bic: Option<f64>,
}

/// One indicator's outer estimates.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OuterResult {
    pub construct: String,
    pub indicator: String,
    pub loading: Option<f64>,
    pub weight: Option<f64>,
    /// Variance inflation factor within its block.
    pub vif: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PathResult {
    pub from: String,
    pub to: String,
    pub coefficient: Option<f64>,
    pub f2: Option<f64>,
    /// Inner VIF of `from` among `to`'s predictors.
    pub vif: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Effect {
    pub from: String,
    pub to: String,
    pub effect: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SpecificEffect {
    /// The constructs along the chain, first to last.
    pub path: Vec<String>,
    pub effect: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Effects {
    pub total: Vec<Effect>,
    pub total_indirect: Vec<Effect>,
    pub specific_indirect: Vec<SpecificEffect>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Results {
    pub algorithm: Algorithm,
    pub weighting: Weighting,
    /// Rows estimated (after missing values were handled).
    pub n: usize,
    /// Rows in the data.
    pub rows: usize,
    /// Rows left out for missing values (listwise deletion).
    pub dropped: usize,
    /// Missing values replaced by the mean.
    pub replaced: usize,
    pub iterations: usize,
    pub converged: bool,
    pub constructs: Vec<ConstructResult>,
    pub outer: Vec<OuterResult>,
    pub paths: Vec<PathResult>,
    /// Construct correlations (corrected for attenuation in PLSc).
    pub correlations: Table,
    /// √AVE on the diagonal, construct correlations below it.
    pub fornell_larcker: Table,
    pub htmt: Table,
    pub htmt2: Table,
    /// Indicators × constructs.
    pub cross_loadings: Table,
    pub effects: Effects,
    pub fit: Fit,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bootstrap: Option<BootstrapResults>,
    /// Interaction terms (moderation): each moderated path with its simple
    /// slopes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub interactions: Vec<InteractionResult>,
    /// Higher-order constructs and how their dimensions load on them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub higher_order: Vec<HigherOrderResult>,
    /// Each specific indirect effect with the direct effect beside it and
    /// the type of mediation (after a bootstrap).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mediation: Vec<Mediation>,
    /// Indirect effects along a moderated path: the index of moderated
    /// mediation and conditional indirect effects.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moderated_mediation: Vec<ModeratedMediation>,
    /// Stage one of a two-stage higher-order model (the dimensions'
    /// measurement quality is judged there).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage1: Option<Box<Results>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub predict: Option<PredictResults>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipma: Option<IpmaResults>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mga: Option<MgaResults>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fimix: Option<FimixResults>,
    pub warnings: Vec<String>,
    /// The warnings' codes, in the same order (not in the JSON).
    #[serde(skip)]
    pub warning_codes: Vec<crate::Code>,
    /// Construct scores (standardized), one row per estimated row: not in
    /// the JSON.
    #[serde(skip)]
    pub scores: Table,
}

/// The type of mediation (Zhao, Lynch & Chen 2010, as Hair et al. 2022
/// name them), from whether the indirect and the direct effect are
/// significant (their bootstrap percentile interval excludes zero).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MediationKind {
    /// Indirect effect only ("full mediation").
    Full,
    /// Both, with the same sign ("partial mediation").
    ComplementaryPartial,
    /// Both, with opposite signs.
    CompetitivePartial,
    /// Direct effect only (no mediation).
    DirectOnly,
    /// Neither (no effect, no mediation).
    NoEffect,
}

/// One specific indirect effect, `path[0]` → … → `path[last]`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mediation {
    pub path: Vec<String>,
    pub indirect: Estimate,
    /// The direct path first → last; `None` when the model has none.
    pub direct: Option<Estimate>,
    /// The total effect first → last.
    pub total: Option<f64>,
    /// Variance accounted for: indirect / total (Hair et al. 2014's older
    /// rule: above 0.80 full, 0.20–0.80 partial).
    pub vaf: Option<f64>,
    pub kind: MediationKind,
}

/// An indirect effect at one level of its moderator.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConditionalIndirect {
    /// The moderator's level in standard deviations (−1, 0, +1).
    pub level: f64,
    pub effect: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Estimate>,
}

/// A specific indirect effect with a path moderated by `moderator`
/// (Hayes 2015; SmartPLS's conditional indirect effects).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModeratedMediation {
    /// The chain, first to last.
    pub path: Vec<String>,
    pub moderator: String,
    /// The interaction terms on the chain's paths.
    pub interactions: Vec<String>,
    /// The index of moderated mediation: the interaction term's path times
    /// the chain's other paths (one linearly moderated path only).
    pub index: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_estimate: Option<Estimate>,
    /// The indirect effect at the moderator's mean and ±1 SD.
    pub conditional: Vec<ConditionalIndirect>,
}

/// The simple slope of the predictor at a moderator level.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SimpleSlope {
    /// The moderator's level in standard deviations (−1, 0, +1).
    pub moderator: f64,
    pub slope: Option<f64>,
    pub intercept: Option<f64>,
}

/// An interaction term's effect on one construct.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InteractionResult {
    pub name: String,
    pub predictor: String,
    pub moderator: String,
    pub method: InteractionMethod,
    /// A quadratic term (the predictor times itself): the slopes are the
    /// predictor's effect at its own level, b_x + 2 b_xx · x.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quadratic: bool,
    /// The moderated construct.
    pub to: String,
    pub coefficient: Option<f64>,
    pub f2: Option<f64>,
    /// The predictor's and the moderator's own (main) effects.
    pub predictor_effect: Option<f64>,
    pub moderator_effect: Option<f64>,
    /// predictor → `to` at the moderator's mean and ±1 SD (standardized
    /// scores: y = (b_x + b_xm m) x + b_m m).
    pub slopes: Vec<SimpleSlope>,
}

/// One dimension of a higher-order construct.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HocDimension {
    pub name: String,
    pub loading: Option<f64>,
    pub weight: Option<f64>,
    pub vif: Option<f64>,
    /// The bootstrap of the loading (reflective) or weight (formative
    /// higher-order construct).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Estimate>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HigherOrderResult {
    pub name: String,
    pub method: HigherOrder,
    #[serde(rename = "type")]
    pub measurement: Measurement,
    pub dimensions: Vec<HocDimension>,
}

impl Results {
    pub fn construct(&self, name: &str) -> Option<&ConstructResult> {
        self.constructs.iter().find(|c| c.name == name)
    }

    pub fn path(&self, from: &str, to: &str) -> Option<&PathResult> {
        self.paths.iter().find(|p| p.from == from && p.to == to)
    }

    pub fn outer(&self, indicator: &str) -> Option<&OuterResult> {
        self.outer.iter().find(|o| o.indicator == indicator)
    }
}
