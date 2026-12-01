//! What `estimate` returns (serialisable; docs/pls-json.md lists the
//! fields). Values that can't be computed are NaN (`null` in JSON).

use kantor_pls::{Code, Identification, Likelihood, Missing, Table};
use serde::Serialize;

use crate::fit::Fit;

/// What kind of model parameter an estimate is (AMOS's tables).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamKind {
    /// Construct → indicator (a regression weight in AMOS).
    Loading,
    /// Construct → construct.
    Path,
    /// A second-order construct → one of its dimensions (a second-order
    /// loading; `from` the second-order construct).
    HigherLoading,
    /// Between two exogenous constructs.
    Covariance,
    /// Between two endogenous constructs' disturbances.
    DisturbanceCovariance,
    /// Between two indicators' errors (a correlated error).
    ErrorCovariance,
    /// An exogenous construct's variance.
    Variance,
    /// An endogenous construct's disturbance (residual) variance.
    DisturbanceVariance,
    /// An indicator's error variance.
    ErrorVariance,
    /// An indicator's intercept (mean structure).
    Intercept,
    /// A construct's mean (exogenous) or intercept (endogenous).
    Mean,
    /// A threshold of an ordinal indicator (WLSMV); `to` is `t1`, `t2`…
    Threshold,
}

impl ParamKind {
    pub fn is_covariance(self) -> bool {
        matches!(
            self,
            ParamKind::Covariance | ParamKind::DisturbanceCovariance | ParamKind::ErrorCovariance
        )
    }

    pub fn is_variance(self) -> bool {
        matches!(
            self,
            ParamKind::Variance | ParamKind::DisturbanceVariance | ParamKind::ErrorVariance
        )
    }

    /// Regression weights (AMOS's first table).
    pub fn is_weight(self) -> bool {
        matches!(
            self,
            ParamKind::Loading | ParamKind::Path | ParamKind::HigherLoading
        )
    }
}

/// Bootstrap results of one quantity.
#[derive(Clone, Debug, Default, Serialize)]
pub struct BootStat {
    pub mean: f64,
    pub se: f64,
    /// Percentile interval.
    pub lo: f64,
    pub hi: f64,
    /// Bias-corrected percentile interval (AMOS).
    pub bc_lo: f64,
    pub bc_hi: f64,
    /// Two-tailed significance of the bias-corrected interval: the
    /// smallest alpha whose interval excludes zero (AMOS).
    pub bc_p: f64,
}

/// One model parameter, free or fixed.
#[derive(Clone, Debug, Serialize)]
pub struct Estimate {
    pub kind: ParamKind,
    /// Loading: the construct; path: the cause; covariance: the first
    /// variable; variance: the variable (construct or indicator).
    pub from: String,
    /// Loading: the indicator; path: the effect; covariance: the second
    /// variable; variance: the same as `from`.
    pub to: String,
    pub free: bool,
    pub estimate: f64,
    /// S.E. (NaN when fixed).
    pub se: f64,
    /// C.R. = estimate / S.E. (AMOS's critical ratio, a z value).
    pub cr: f64,
    /// Two-tailed p of C.R.
    pub p: f64,
    /// Standardized: weights fully standardized, covariances as
    /// correlations (of the disturbances or errors themselves), variances
    /// as shares of the variable's variance.
    pub std: f64,
    /// Robust (Satorra–Bentler) S.E., when asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub robust_se: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boot: Option<BootStat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boot_std: Option<BootStat>,
    /// The user's label (parameters with one label are equal).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Squared multiple correlation of an endogenous construct or an
/// indicator.
#[derive(Clone, Debug, Serialize)]
pub struct Smc {
    pub name: String,
    /// A construct (else an indicator).
    pub construct: bool,
    pub value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boot: Option<BootStat>,
}

/// Total, direct and indirect effects between constructs: rows are the
/// effects, columns the causes (AMOS's layout).
#[derive(Clone, Debug, Default, Serialize)]
pub struct Effects {
    pub total: Table,
    pub direct: Table,
    pub indirect: Table,
    pub total_std: Table,
    pub direct_std: Table,
    pub indirect_std: Table,
}

/// The total indirect effect of one construct on another.
#[derive(Clone, Debug, Serialize)]
pub struct IndirectEffect {
    pub from: String,
    pub to: String,
    pub estimate: f64,
    pub std: f64,
    /// The direct effect beside it (0 when there's no path).
    pub direct: f64,
    pub direct_std: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boot: Option<BootStat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boot_std: Option<BootStat>,
    /// With a bootstrap: Zhao, Lynch & Chen's type from the
    /// bias-corrected intervals (`full`, `complementary`, `competitive`,
    /// `direct_only`, `none`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mediation: Option<String>,
}

/// One specific indirect effect along a chain of paths.
#[derive(Clone, Debug, Serialize)]
pub struct SpecificIndirect {
    /// The constructs along it, cause first.
    pub path: Vec<String>,
    pub estimate: f64,
    pub std: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boot: Option<BootStat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boot_std: Option<BootStat>,
}

/// Convergent validity of one construct.
#[derive(Clone, Debug, Serialize)]
pub struct ConstructValidity {
    pub name: String,
    pub indicators: usize,
    /// Construct (composite) reliability from the standardized loadings.
    pub cr: f64,
    /// Average variance extracted.
    pub ave: f64,
    pub sqrt_ave: f64,
    /// Maximum shared variance (largest squared correlation with another
    /// construct).
    pub msv: f64,
    /// Hancock & Mueller's maximal reliability.
    pub max_r_h: f64,
    /// Indicators with a standardized loading below 0.5 and below 0.7.
    pub below_05: Vec<String>,
    pub below_07: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Validity {
    pub constructs: Vec<ConstructValidity>,
    /// The constructs' correlations implied by the model.
    pub correlations: Table,
    /// The correlations with √AVE on the diagonal (Fornell–Larcker).
    pub fornell_larcker: Table,
    /// Heterotrait–monotrait ratios from the indicators' correlations
    /// (absolute, as SmartPLS 4).
    pub htmt: Table,
}

/// A modification index: what freeing one fixed parameter would lower
/// chi² by (at least), and by how much the parameter would change.
#[derive(Clone, Debug, Serialize)]
pub struct ModIndex {
    pub kind: ParamKind,
    pub from: String,
    pub to: String,
    pub mi: f64,
    /// Expected parameter change (AMOS's "Par Change").
    pub epc: f64,
}

/// One variable of AMOS's "Assessment of normality".
#[derive(Clone, Debug, Serialize)]
pub struct VarNormality {
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub skew: f64,
    pub skew_cr: f64,
    /// Excess kurtosis.
    pub kurtosis: f64,
    pub kurtosis_cr: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Normality {
    pub variables: Vec<VarNormality>,
    /// Mardia's multivariate kurtosis minus its expectation p(p + 2), and
    /// its critical ratio (AMOS's "Multivariate" row).
    pub multivariate_kurtosis: f64,
    pub multivariate_cr: f64,
    /// Mardia's multivariate skewness b1,p, its chi² and p.
    pub mardia_skewness: f64,
    pub mardia_skewness_chi2: f64,
    pub mardia_skewness_p: f64,
    /// Mardia's kurtosis b2,p.
    pub mardia_kurtosis: f64,
    pub mardia_kurtosis_p: f64,
}

/// A case far from the centroid (Mahalanobis d²).
#[derive(Clone, Debug, Serialize)]
pub struct Outlier {
    /// The data row (1-based, header excluded).
    pub row: usize,
    pub d2: f64,
    /// P(chi²_p > d²).
    pub p1: f64,
    /// P(the k-th largest d² of N normal cases > d²), k this case's rank.
    pub p2: f64,
}

/// The bootstrap's settings and how many resamples were used.
#[derive(Clone, Debug, Serialize)]
pub struct BootInfo {
    pub samples: usize,
    /// Resamples whose estimation failed (not positive definite or not
    /// converged), left out as AMOS does.
    pub failed: usize,
    pub seed: u64,
    pub alpha: f64,
}

/// A step of the measurement invariance test (multigroup).
#[derive(Clone, Debug, Serialize)]
pub struct InvarianceStep {
    /// `configural`, `metric` (equal loadings), `scalar` (and equal
    /// intercepts), `strict` (and equal error variances), `structural`
    /// (equal loadings and paths).
    pub model: String,
    /// The model it is compared with (empty for the first).
    pub against: String,
    pub chi2: f64,
    pub df: i64,
    pub p: f64,
    pub cfi: f64,
    pub tli: f64,
    pub rmsea: f64,
    pub srmr: f64,
    /// Against the step before: Δchi², Δdf, its p and ΔCFI.
    pub delta_chi2: f64,
    pub delta_df: i64,
    pub delta_p: f64,
    pub delta_cfi: f64,
    /// With MLM or MLR: the step's scaled statistics and the scaled
    /// difference test (lavaan's `lavTestLRT`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub robust: Option<StepRobust>,
}

/// A model's scaled statistics and its scaled difference test against
/// another (invariance steps, nested models).
#[derive(Clone, Debug, Serialize)]
pub struct StepRobust {
    /// `satorra_bentler`, `yuan_bentler` or `scaled_shifted`.
    pub method: String,
    pub chi2: f64,
    pub scaling: f64,
    pub p: f64,
    pub cfi: f64,
    pub tli: f64,
    pub rmsea: f64,
    /// The difference test: `satorra_bentler_2001` (MLM, MLR) or
    /// `satorra_2000` (WLSMV).
    pub test: String,
    /// The scaled Δchi² against the compared model and its p (NaN for
    /// the first step, or when the scaling of the difference isn't
    /// positive).
    pub delta_chi2: f64,
    pub delta_p: f64,
}

/// One group of a multigroup analysis.
#[derive(Clone, Debug, Serialize)]
pub struct GroupResult {
    pub name: String,
    pub n: usize,
    /// The configural model's estimates in this group.
    pub estimates: Vec<Estimate>,
    /// The scalar model's construct means in this group (0 in the
    /// first: the reference), when the scalar model was estimated.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub latent_means: Vec<Estimate>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Multigroup {
    pub column: String,
    pub groups: Vec<GroupResult>,
    pub steps: Vec<InvarianceStep>,
}

/// What a report shows for an invariance step: the scaled statistics and
/// the scaled difference test with a robust estimator, else ML's.
#[derive(Clone, Copy, Debug)]
pub struct StepShown {
    pub chi2: f64,
    pub cfi: f64,
    pub rmsea: f64,
    pub delta_chi2: f64,
    pub delta_p: f64,
    pub delta_cfi: f64,
    /// The values are scaled (MLM, MLR, WLSMV).
    pub scaled: bool,
}

impl Multigroup {
    pub fn shown(&self, s: &InvarianceStep) -> StepShown {
        match &s.robust {
            Some(r) => {
                let prev = self
                    .steps
                    .iter()
                    .find(|p| p.model == s.against)
                    .and_then(|p| p.robust.as_ref());
                StepShown {
                    chi2: r.chi2,
                    cfi: r.cfi,
                    rmsea: r.rmsea,
                    delta_chi2: r.delta_chi2,
                    delta_p: r.delta_p,
                    delta_cfi: prev.map_or(f64::NAN, |p| r.cfi - p.cfi),
                    scaled: true,
                }
            }
            None => StepShown {
                chi2: s.chi2,
                cfi: s.cfi,
                rmsea: s.rmsea,
                delta_chi2: s.delta_chi2,
                delta_p: s.delta_p,
                delta_cfi: s.delta_cfi,
                scaled: false,
            },
        }
    }

    /// Whether the steps are scaled (a robust estimator).
    pub fn scaled(&self) -> bool {
        self.steps.iter().any(|s| s.robust.is_some())
    }
}

/// Everything `estimate` computes.
#[derive(Clone, Debug, Serialize)]
pub struct SemResults {
    /// Cases used (after listwise deletion, or with at least one answer
    /// with FIML).
    pub n: usize,
    /// Rows in the data.
    pub rows: usize,
    /// `ML`, `MLM`, `MLR` or `WLSMV`.
    pub estimator: String,
    pub missing: Missing,
    /// Cases used that have missing answers (FIML), or rows left out for
    /// them (listwise deletion).
    pub missing_cases: usize,
    /// Cases the normality checks and Mahalanobis distances use (the
    /// complete ones).
    pub normality_n: usize,
    /// A mean structure was estimated (intercepts).
    pub means: bool,
    pub likelihood: Likelihood,
    pub identification: Identification,
    pub indicators: Vec<String>,
    /// e1, e2, … for the indicators' errors.
    pub error_labels: Vec<String>,
    pub constructs: Vec<String>,
    pub endogenous: Vec<String>,
    /// Construct → d1, d2, … for the endogenous constructs' disturbances.
    pub disturbance_labels: Vec<(String, String)>,
    pub converged: bool,
    pub iterations: usize,
    pub estimates: Vec<Estimate>,
    pub smc: Vec<Smc>,
    pub effects: Effects,
    pub indirect: Vec<IndirectEffect>,
    pub specific_indirect: Vec<SpecificIndirect>,
    pub fit: Fit,
    pub validity: Validity,
    pub sample_cov: Table,
    pub implied_cov: Table,
    pub residual_cov: Table,
    /// Residuals divided by their standard errors under normality
    /// (AMOS's standardized residual covariances).
    pub std_residuals: Table,
    pub modification: Vec<ModIndex>,
    pub mi_threshold: f64,
    pub normality: Normality,
    pub outliers: Vec<Outlier>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bootstrap: Option<BootInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multigroup: Option<Multigroup>,
    /// A comparison with a nested model (set by the caller from
    /// [`crate::compare`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nested: Option<crate::NestedTest>,
    pub warnings: Vec<String>,
    /// `warnings` as codes and arguments, for front ends that word them
    /// in their own language (not in the JSON).
    #[serde(skip)]
    pub warning_codes: Vec<Code>,
}

impl SemResults {
    pub fn error_label(&self, indicator: &str) -> Option<&str> {
        let i = self.indicators.iter().position(|x| x == indicator)?;
        self.error_labels.get(i).map(String::as_str)
    }

    pub fn disturbance_label(&self, construct: &str) -> Option<&str> {
        self.disturbance_labels
            .iter()
            .find(|(c, _)| c == construct)
            .map(|(_, l)| l.as_str())
    }

    pub fn find(&self, kind: ParamKind, from: &str, to: &str) -> Option<&Estimate> {
        self.estimates.iter().find(|e| {
            e.kind == kind
                && ((e.from == from && e.to == to)
                    || (kind.is_covariance() && e.from == to && e.to == from))
        })
    }

    pub fn is_construct(&self, name: &str) -> bool {
        self.constructs.iter().any(|c| c == name)
    }
}
