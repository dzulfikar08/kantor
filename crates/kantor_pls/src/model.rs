//! The model: constructs measured by indicators, and the structural paths
//! between constructs. Deserialises from the JSON in docs/pls-json.md.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::Missing;

/// A path model: the measurement model (constructs and their indicators)
/// and the structural model (paths between constructs).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    pub constructs: Vec<Construct>,
    #[serde(default, deserialize_with = "paths_de")]
    pub paths: Vec<Path>,
    /// Which estimator the model is for: PLS-SEM (`kantor_pls`) or
    /// covariance-based SEM (`kantor_sem`, docs/decisions/0015-cb-sem.md).
    /// Only Kantor's editor reads it; each engine estimates any model it
    /// is given.
    #[serde(default, skip_serializing_if = "Estimator::is_pls")]
    pub estimator: Estimator,
    /// CB-SEM's two-headed arrows that aren't free by default: correlated
    /// errors (between two indicators), covariances between endogenous
    /// constructs' disturbances, or between exogenous constructs when
    /// `sem.exogenous_covariances` is off. PLS ignores them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covariances: Vec<Covariance>,
    /// CB-SEM parameter labels (AMOS's and lavaan's): parameter → label.
    /// Parameters with the same label are held equal (in every group);
    /// a number fixes the parameter at it. Parameters are written
    /// `F -> x1` (loading or path), `A <-> B` (covariance), `x1` (a
    /// variance or error variance) and `x1 ~ 1` (an intercept or mean);
    /// lavaan's `F =~ x1`, `Y ~ X` and `A ~~ B` are read too. PLS ignores
    /// them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    /// CB-SEM settings saved with the model (`kantor_sem`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sem: Option<SemOptions>,
    /// Estimation settings saved with the model (overridden by the caller's
    /// `Options` where it sets them; see `Options::merged`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Options>,
    /// How Kantor's path diagram shows the model (ignored by `estimate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
}

/// What a path diagram keeps beside the model: where each construct is
/// drawn, where its data is and how p values are shown. Estimation ignores
/// it, so a model saved by the Sheets editor runs with `kantor pls` as is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    /// The model's name (the tab's title).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Construct name → the centre of its ellipse, `[x, y]` in diagram
    /// points (y down).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub positions: BTreeMap<String, [f64; 2]>,
    /// The data's sheet in the workbook.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The data's cells, header row first (`A1:K251`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<String>,
    /// p values are one-tailed (SmartPLS's test type); two-tailed when
    /// false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub one_tailed: bool,
    /// Construct name → the side its indicators are drawn on (chosen by
    /// the editor from the paths when absent).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sides: BTreeMap<String, IndicatorSide>,
    /// Indicator name → the centre of its box, `[dx, dy]` from its
    /// construct's centre, for indicators the user moved (laid out on
    /// their construct's side when absent).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub indicators: BTreeMap<String, [f64; 2]>,
    /// CB-SEM cross-loadings drawn as such: `[construct, indicator]`
    /// pairs whose indicator's box is another construct's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cross_loadings: Vec<[String; 2]>,
}

/// Where a construct's indicators are drawn in the path diagram.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IndicatorSide {
    Left,
    Right,
    Top,
    Bottom,
}

/// How a construct relates to its indicators.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measurement {
    /// A common factor measured by its indicators (SmartPLS "reflective"):
    /// Mode A weights, and consistent PLS corrects it for measurement
    /// error.
    #[default]
    Reflective,
    /// A composite of its indicators (SmartPLS "formative"): Mode B
    /// weights unless `weights` says Mode A; never corrected by PLSc.
    #[serde(alias = "formative")]
    Composite,
}

/// How a construct's outer weights are estimated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeightMode {
    /// Correlation weights (each indicator's covariance with the inner
    /// proxy).
    #[serde(alias = "A", alias = "a")]
    ModeA,
    /// Regression weights (the inner proxy regressed on the block).
    #[serde(alias = "B", alias = "b")]
    ModeB,
}

/// How a higher-order construct is estimated (docs/decisions/0014).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HigherOrder {
    /// The lower-order constructs' indicators repeated on the higher-order
    /// construct, in one model (Lohmöller 1989; Becker et al. 2012).
    #[default]
    RepeatedIndicators,
    /// Embedded two-stage: stage one is the repeated-indicators model; its
    /// lower-order construct scores become the higher-order construct's
    /// indicators in stage two (Ringle et al. 2012; Sarstedt et al. 2019).
    #[serde(alias = "embedded_two_stage", alias = "embedded")]
    TwoStage,
    /// Disjoint two-stage: stage one links the lower-order constructs to
    /// the higher-order construct's neighbours directly (Becker et al. 2012;
    /// seminr's approach); stage two as embedded.
    #[serde(alias = "disjoint")]
    DisjointTwoStage,
}

impl HigherOrder {
    /// Stage one's scores become indicators (not repeated indicators).
    pub fn two_stage(self) -> bool {
        self != HigherOrder::RepeatedIndicators
    }
}

/// How an interaction term (moderation) is formed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionMethod {
    /// The product of the predictor's and the moderator's construct scores
    /// from the model without interaction terms (SmartPLS 4's default).
    #[default]
    TwoStage,
    /// Every product of the predictor's and the moderator's standardized
    /// indicators measures the interaction term (Chin et al. 2003).
    ProductIndicator,
}

/// An interaction term: the construct `of[0] × of[1]`, the predictor
/// times the moderator. Its paths go to the constructs whose path from the
/// predictor is moderated.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    /// `[predictor, moderator]`.
    pub of: [String; 2],
    #[serde(default)]
    pub method: InteractionMethod,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Construct {
    pub name: String,
    /// Data columns measuring the construct.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub indicators: Vec<String>,
    #[serde(default, rename = "type")]
    pub measurement: Measurement,
    /// Default: Mode A for reflective, Mode B for composite constructs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weights: Option<WeightMode>,
    /// Lower-order constructs of a higher-order construct (which then has
    /// no indicators of its own).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dimensions: Vec<String>,
    /// How the higher-order construct is estimated (repeated indicators
    /// unless given).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub higher_order: Option<HigherOrder>,
    /// An interaction term (no indicators of its own).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interaction: Option<Interaction>,
}

impl Construct {
    pub fn reflective(name: &str, indicators: &[&str]) -> Self {
        Self {
            name: name.to_owned(),
            indicators: indicators.iter().map(|s| (*s).to_owned()).collect(),
            ..Default::default()
        }
    }

    pub fn composite(name: &str, indicators: &[&str], weights: WeightMode) -> Self {
        Self {
            name: name.to_owned(),
            indicators: indicators.iter().map(|s| (*s).to_owned()).collect(),
            measurement: Measurement::Composite,
            weights: Some(weights),
            ..Default::default()
        }
    }

    /// A higher-order construct of `dimensions`.
    pub fn higher_order(name: &str, dimensions: &[&str], how: HigherOrder) -> Self {
        Self {
            name: name.to_owned(),
            dimensions: dimensions.iter().map(|s| (*s).to_owned()).collect(),
            higher_order: Some(how),
            ..Default::default()
        }
    }

    /// The interaction term `predictor × moderator`.
    pub fn interaction(
        name: &str,
        predictor: &str,
        moderator: &str,
        how: InteractionMethod,
    ) -> Self {
        Self {
            name: name.to_owned(),
            interaction: Some(Interaction {
                of: [predictor.to_owned(), moderator.to_owned()],
                method: how,
            }),
            ..Default::default()
        }
    }

    /// A higher-order construct (it has dimensions).
    pub fn is_higher_order(&self) -> bool {
        !self.dimensions.is_empty() || self.higher_order.is_some()
    }

    pub fn weight_mode(&self) -> WeightMode {
        self.weights.unwrap_or(match self.measurement {
            Measurement::Reflective => WeightMode::ModeA,
            Measurement::Composite => WeightMode::ModeB,
        })
    }
}

/// A structural path `from` → `to`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Path {
    pub from: String,
    pub to: String,
}

impl Path {
    pub fn new(from: &str, to: &str) -> Self {
        Self {
            from: from.to_owned(),
            to: to.to_owned(),
        }
    }
}

/// A two-headed arrow (CB-SEM): a covariance between two constructs'
/// (disturbances') or two indicators' errors.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "CovarianceSpec", into = "[String; 2]")]
pub struct Covariance {
    pub a: String,
    pub b: String,
}

impl Covariance {
    pub fn new(a: &str, b: &str) -> Self {
        Self {
            a: a.to_owned(),
            b: b.to_owned(),
        }
    }

    /// Whether it joins `x` and `y` (either way round).
    pub fn joins(&self, x: &str, y: &str) -> bool {
        (self.a == x && self.b == y) || (self.a == y && self.b == x)
    }
}

/// `["e1", "e2"]` or `{"between": ["e1", "e2"]}`.
#[derive(Deserialize)]
#[serde(untagged)]
enum CovarianceSpec {
    Pair(String, String),
    Between { between: (String, String) },
}

impl From<CovarianceSpec> for Covariance {
    fn from(s: CovarianceSpec) -> Self {
        let (a, b) = match s {
            CovarianceSpec::Pair(a, b) => (a, b),
            CovarianceSpec::Between { between } => between,
        };
        Self { a, b }
    }
}

impl From<Covariance> for [String; 2] {
    fn from(c: Covariance) -> Self {
        [c.a, c.b]
    }
}

/// Which engine a model is drawn for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Estimator {
    /// PLS-SEM (SmartPLS).
    #[default]
    Pls,
    /// Covariance-based SEM by maximum likelihood (AMOS, LISREL).
    #[serde(alias = "cbsem", alias = "sem", alias = "ml")]
    CbSem,
}

impl Estimator {
    pub fn is_pls(&self) -> bool {
        *self == Estimator::Pls
    }
}

/// The ML fit function's sample size and covariance divisor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Likelihood {
    /// The sample covariance matrix with N − 1 and chi² = (N − 1) F, as
    /// AMOS and LISREL do (lavaan's `likelihood = "wishart"`).
    #[default]
    Wishart,
    /// The ML covariance matrix with N and chi² = N F (lavaan's and Mplus'
    /// default).
    Normal,
}

/// How each construct's scale is set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Identification {
    /// The first indicator's loading is 1 (AMOS's default when a
    /// construct is drawn).
    #[default]
    #[serde(alias = "marker_variable")]
    Marker,
    /// Exogenous constructs' variances are 1 and all their loadings are
    /// free; endogenous constructs keep a marker indicator.
    #[serde(alias = "fixed_variance", alias = "std_lv")]
    UnitVariance,
}

/// CB-SEM's estimator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SemEstimator {
    /// Maximum likelihood (AMOS); `robust: true` adds Satorra–Bentler's
    /// statistics (MLM).
    #[default]
    Ml,
    /// ML with Satorra–Bentler's scaled chi² and robust standard errors
    /// (complete data).
    Mlm,
    /// ML with Yuan–Bentler's scaled chi² and Huber–White standard errors
    /// (lavaan's and Mplus' MLR; also with FIML).
    Mlr,
    /// Ordinal answers: polychoric correlations and thresholds, diagonally
    /// weighted least squares, mean- and variance-adjusted chi² (lavaan's
    /// and Mplus' WLSMV).
    Wlsmv,
}

/// CB-SEM bootstrap (AMOS's "Perform bootstrap"): ML on every resample.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SemBootstrap {
    /// Resamples (AMOS's default is 200; 2000 is common for indirect
    /// effects).
    pub samples: usize,
    pub seed: u64,
    /// The confidence intervals' level is 1 − alpha (0.05: 95%).
    pub alpha: f64,
    /// Bollen–Stine bootstrap p value for the chi² test.
    pub bollen_stine: bool,
}

impl Default for SemBootstrap {
    fn default() -> Self {
        Self {
            samples: 2000,
            seed: 1,
            alpha: 0.05,
            bollen_stine: false,
        }
    }
}

/// CB-SEM settings (`kantor_sem`, docs/pls-json.md).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SemOptions {
    pub likelihood: Likelihood,
    pub identification: Identification,
    /// Exogenous constructs covary freely (the double arrows AMOS users
    /// draw between them); off: only the listed `covariances`.
    pub exogenous_covariances: bool,
    pub max_iterations: usize,
    pub missing: Missing,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_value: Option<f64>,
    /// Modification indices at least this large are listed (AMOS's 4).
    pub mi_threshold: f64,
    /// Satorra–Bentler scaled chi² and robust standard errors (MLM).
    pub robust: bool,
    #[serde(skip_serializing_if = "is_ml")]
    pub estimator: SemEstimator,
    /// Indicators whose answers are ordinal (WLSMV); every indicator when
    /// `estimator` is `wlsmv` and this is empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ordinal: Vec<String>,
    /// Estimate means and intercepts (AMOS's option): the indicators'
    /// intercepts (and, across groups, the constructs' means). Always on
    /// with FIML and in multigroup analysis.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub means: bool,
    /// `None`: no bootstrap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bootstrap: Option<SemBootstrap>,
    /// Multigroup analysis: the grouping column.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The groups compared (values or labels); every group when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
}

fn is_ml(e: &SemEstimator) -> bool {
    *e == SemEstimator::Ml
}

impl SemOptions {
    /// The estimator in effect: WLSMV when indicators are ordinal, MLM for
    /// ML with `robust`.
    pub fn effective_estimator(&self) -> SemEstimator {
        if !self.ordinal.is_empty() {
            SemEstimator::Wlsmv
        } else if self.estimator == SemEstimator::Ml && self.robust {
            SemEstimator::Mlm
        } else {
            self.estimator
        }
    }
}

impl Default for SemOptions {
    fn default() -> Self {
        Self {
            likelihood: Likelihood::Wishart,
            identification: Identification::Marker,
            exogenous_covariances: true,
            max_iterations: 500,
            missing: Missing::Listwise,
            missing_value: None,
            mi_threshold: 4.0,
            robust: false,
            estimator: SemEstimator::Ml,
            ordinal: Vec::new(),
            means: false,
            bootstrap: None,
            group: None,
            groups: Vec::new(),
        }
    }
}

/// `["A", "B"]`, or `{"from": "A" | ["A", ...], "to": "B" | ["B", ...]}`
/// (every `from` to every `to`, as seminr's `paths()`).
#[derive(Deserialize)]
#[serde(untagged)]
enum PathSpec {
    Pair(String, String),
    Many { from: OneOrMany, to: OneOrMany },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn list(self) -> Vec<String> {
        match self {
            OneOrMany::One(s) => vec![s],
            OneOrMany::Many(v) => v,
        }
    }
}

fn paths_de<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Path>, D::Error> {
    let specs = Vec::<PathSpec>::deserialize(d)?;
    let mut out = Vec::new();
    for s in specs {
        match s {
            PathSpec::Pair(from, to) => out.push(Path { from, to }),
            PathSpec::Many { from, to } => {
                let to = to.list();
                for f in from.list() {
                    for t in &to {
                        out.push(Path {
                            from: f.clone(),
                            to: t.clone(),
                        });
                    }
                }
            }
        }
    }
    Ok(out)
}

/// PLS-SEM (composites) or consistent PLS (common factors for reflective
/// constructs, Dijkstra & Henseler 2015).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Algorithm {
    #[default]
    Pls,
    #[serde(alias = "pls_c", alias = "consistent")]
    Plsc,
}

/// The inner weighting scheme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Weighting {
    /// Lohmöller's path weighting scheme (SmartPLS's default).
    #[default]
    #[serde(alias = "path_weighting")]
    Path,
    Centroid,
    Factorial,
}

/// Sign changes of bootstrap estimates (SmartPLS's options).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignChanges {
    /// Estimates kept as they come (SmartPLS 4's default).
    #[default]
    None,
    /// A construct whose loadings come out flipped against the full sample
    /// is turned around before its estimates are taken.
    Construct,
    /// Each estimate takes the full sample's sign.
    Individual,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bootstrap {
    /// Subsamples (5000 as SmartPLS recommends).
    pub samples: usize,
    /// Seed of the random resampling; the same seed gives the same results
    /// on any machine and thread count.
    pub seed: u64,
    /// Significance level of the confidence intervals (0.05: 95% CIs).
    pub alpha: f64,
    /// Bias-corrected and accelerated intervals (a jackknife of n runs).
    pub bca: bool,
    pub sign_changes: SignChanges,
}

impl Default for Bootstrap {
    fn default() -> Self {
        Self {
            samples: 5000,
            seed: 1,
            alpha: 0.05,
            bca: true,
            sign_changes: SignChanges::None,
        }
    }
}

/// Estimation settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub algorithm: Algorithm,
    pub weighting: Weighting,
    pub max_iterations: usize,
    /// Stop when the sum of absolute changes of the outer weights between
    /// two iterations is below this (10⁻⁷ as SmartPLS and seminr).
    pub stop: f64,
    pub missing: Missing,
    /// A number that means "missing" in the data (e.g. -99), besides
    /// empty cells.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_value: Option<f64>,
    /// `None`: no bootstrap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bootstrap: Option<Bootstrap>,
    /// PLSpredict (out-of-sample prediction); `None`: not run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub predict: Option<Predict>,
    /// Importance-performance map analysis; `None`: not run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipma: Option<Ipma>,
    /// Multigroup analysis (and MICOM); `None`: not run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mga: Option<Mga>,
    /// FIMIX-PLS segmentation; `None`: not run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fimix: Option<Fimix>,
}

/// FIMIX-PLS settings (Hahn et al. 2002; Sarstedt et al. 2011).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fimix {
    /// Solutions for 1 up to this many segments (at most 10).
    pub segments: usize,
    /// EM runs per number of segments (the first splits the cases in
    /// turn, the others start at random); the best is kept.
    pub starts: usize,
    pub seed: u64,
    pub max_iterations: usize,
    /// Stop when the log-likelihood changes by less than this.
    pub stop: f64,
}

impl Default for Fimix {
    fn default() -> Self {
        Self {
            segments: 4,
            starts: 10,
            seed: 1,
            max_iterations: 5000,
            stop: 1e-10,
        }
    }
}

/// Which constructs predict an endogenous construct in PLSpredict.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PredictApproach {
    /// From the exogenous constructs through the whole model (Shmueli et
    /// al. 2016; SmartPLS).
    #[default]
    Earliest,
    /// From the construct's direct antecedents (Danks 2021).
    Direct,
}

/// PLSpredict settings (Shmueli et al. 2016, 2019).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Predict {
    /// k of the k-fold cross-validation (10); 0 or at least the number of
    /// cases: leave one out.
    pub folds: usize,
    /// Repetitions of the random split into folds (10), averaged.
    pub repetitions: usize,
    pub seed: u64,
    pub approach: PredictApproach,
}

impl Default for Predict {
    fn default() -> Self {
        Self {
            folds: 10,
            repetitions: 10,
            seed: 1,
            approach: PredictApproach::Earliest,
        }
    }
}

/// Importance-performance map analysis settings (Ringle & Sarstedt 2016).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ipma {
    /// The target construct.
    pub target: String,
    /// The answer scale `[min, max]` (e.g. `[1, 5]`) that 0 and 100 stand
    /// for; each indicator's observed minimum and maximum when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f64; 2]>,
}

/// Multigroup analysis settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mga {
    /// The data column that says which group a case is in (numbers, or
    /// text read as categories).
    pub group: String,
    /// The groups to compare (values or labels); every group when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    /// Permutations for the permutation test and MICOM (1000).
    pub permutations: usize,
    /// Bootstrap subsamples per group for PLS-MGA and the parametric tests
    /// (1000).
    pub bootstrap: usize,
    pub seed: u64,
    /// Run MICOM steps 1 to 3 (measurement invariance).
    pub micom: bool,
}

impl Default for Mga {
    fn default() -> Self {
        Self {
            group: String::new(),
            groups: Vec::new(),
            permutations: 1000,
            bootstrap: 1000,
            seed: 1,
            micom: true,
        }
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            algorithm: Algorithm::Pls,
            weighting: Weighting::Path,
            max_iterations: 300,
            stop: 1e-7,
            missing: Missing::Listwise,
            missing_value: None,
            bootstrap: None,
            predict: None,
            ipma: None,
            mga: None,
            fimix: None,
        }
    }
}
