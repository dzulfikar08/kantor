//! The analysis spec (docs/stats-json.md): settings shared by every
//! analysis, Likert recodes applied first, then the analyses.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::correlation::{Method, Missing};
use crate::factor::{Extraction, Rotation};
use crate::data::Cell;
use crate::likert::Recode;
use crate::reliability::Criterion;

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    /// Numbers meaning "missing" in every column (SPSS user-missing values),
    /// such as 9 or -99.
    #[serde(default)]
    pub missing_values: Vec<f64>,
    /// Value labels: column → (value → label), e.g. {"gender": {"1": "Laki-laki"}}.
    #[serde(default)]
    pub value_labels: BTreeMap<String, BTreeMap<String, String>>,
    /// Significance level (default 0.05): r tables and (1 − alpha) intervals.
    #[serde(default)]
    pub alpha: Option<f64>,
    /// Likert recodes, applied in order before the analyses.
    #[serde(default)]
    pub recode: Vec<Recode>,
    /// Scale scores (totals) computed after the recodes, usable by name in
    /// the analyses: {"name": "X1", "items": ["X1_1", "X1_2"]}.
    #[serde(default)]
    pub scores: Vec<Score>,
    pub analyses: Vec<Analysis>,
}

/// How a score combines its items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreMethod {
    #[default]
    Sum,
    Mean,
}

/// A new column: the sum (or mean) of items, missing when any item is (as
/// SPSS COMPUTE X1 = X1_1 + X1_2 …).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub name: String,
    pub items: Vec<String>,
    #[serde(default)]
    pub method: ScoreMethod,
}

/// One analysis. JSON: `{"analysis": "regression", ...}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "analysis", rename_all = "snake_case")]
pub enum Analysis {
    Descriptives {
        variables: Vec<String>,
    },
    Frequencies {
        variables: Vec<String>,
    },
    /// Item validity: item–total correlations against the r table.
    Validity {
        items: Vec<String>,
        #[serde(default)]
        criterion: Criterion,
    },
    /// Cronbach's alpha and Item-Total Statistics.
    Reliability {
        items: Vec<String>,
    },
    Correlation {
        variables: Vec<String>,
        #[serde(default)]
        method: Method,
        #[serde(default)]
        missing: Missing,
    },
    /// Tests of Normality (K-S Lilliefors, Shapiro–Wilk), optionally per group.
    Normality {
        variables: Vec<String>,
        #[serde(default)]
        by: Option<String>,
    },
    Regression {
        dependent: String,
        #[serde(alias = "predictors")]
        independents: Vec<String>,
        #[serde(default = "yes")]
        residual_normality: bool,
        #[serde(default = "yes")]
        glejser: bool,
        #[serde(default = "yes")]
        breusch_pagan: bool,
        /// Include each case's predicted value and residuals.
        #[serde(default)]
        residuals: bool,
    },
    OneSampleT {
        variables: Vec<String>,
        #[serde(default)]
        test_value: f64,
    },
    IndependentT {
        variables: Vec<String>,
        group: String,
        /// The two group values to compare (default: the only two there are).
        #[serde(default)]
        groups: Option<Vec<Cell>>,
    },
    PairedT {
        pairs: Vec<[String; 2]>,
    },
    /// One-way ANOVA.
    Anova {
        variables: Vec<String>,
        #[serde(alias = "factor")]
        group: String,
        #[serde(default = "yes")]
        tukey: bool,
    },
    /// Crosstab with chi-square tests.
    Crosstab {
        row: String,
        column: String,
    },
    MannWhitney {
        variables: Vec<String>,
        group: String,
        #[serde(default)]
        groups: Option<Vec<Cell>>,
    },
    Wilcoxon {
        pairs: Vec<[String; 2]>,
    },
    KruskalWallis {
        variables: Vec<String>,
        group: String,
    },
    /// Binary logistic regression (Enter).
    Logistic {
        dependent: String,
        #[serde(alias = "predictors")]
        independents: Vec<String>,
        /// The classification cut value (default 0.5).
        #[serde(default)]
        cut: Option<f64>,
    },
    /// Exploratory factor analysis.
    Factor {
        variables: Vec<String>,
        #[serde(default)]
        extraction: Extraction,
        #[serde(default)]
        rotation: Rotation,
        /// A fixed number of factors (default: eigenvalues over 1).
        #[serde(default)]
        factors: Option<usize>,
        /// Principal axis factoring's iterations (25) and convergence (.001).
        #[serde(default)]
        iterations: Option<usize>,
        #[serde(default)]
        convergence: Option<f64>,
        /// Promax's power (4) and oblimin's delta (0).
        #[serde(default)]
        kappa: Option<f64>,
        #[serde(default)]
        delta: Option<f64>,
        /// Show loadings below this absolute value blank (display only).
        #[serde(default)]
        suppress: Option<f64>,
        /// Sort the loadings by size (display only).
        #[serde(default = "yes")]
        sort: bool,
    },
    /// Two- or three-way ANOVA (Type III), with Tukey HSD per factor.
    FactorialAnova {
        dependent: String,
        factors: Vec<String>,
        #[serde(default = "yes")]
        tukey: bool,
    },
    /// One-way repeated-measures ANOVA; each level is a column.
    RepeatedAnova {
        #[serde(alias = "variables")]
        levels: Vec<String>,
        /// The within-subjects factor's name (default factor1).
        #[serde(default)]
        factor: String,
    },
    /// PROCESS model 4: X → M (parallel mediators) → Y.
    Mediation {
        x: String,
        #[serde(alias = "m", alias = "mediator")]
        mediators: Vec<String>,
        y: String,
        #[serde(default)]
        covariates: Vec<String>,
        /// Bootstrap samples (default 5000).
        #[serde(default = "five_thousand")]
        bootstrap: usize,
        #[serde(default = "default_seed")]
        seed: u64,
    },
    /// PROCESS model 1: W moderates X → Y.
    Moderation {
        x: String,
        w: String,
        y: String,
        #[serde(default)]
        covariates: Vec<String>,
        /// Mean-centre X and W before the product.
        #[serde(default)]
        center: bool,
    },
}

fn five_thousand() -> usize {
    5000
}

fn default_seed() -> u64 {
    20_261_201
}

impl Analysis {
    /// The analysis' name in JSON.
    pub fn name(&self) -> &'static str {
        match self {
            Analysis::Descriptives { .. } => "descriptives",
            Analysis::Frequencies { .. } => "frequencies",
            Analysis::Validity { .. } => "validity",
            Analysis::Reliability { .. } => "reliability",
            Analysis::Correlation { .. } => "correlation",
            Analysis::Normality { .. } => "normality",
            Analysis::Regression { .. } => "regression",
            Analysis::OneSampleT { .. } => "one_sample_t",
            Analysis::IndependentT { .. } => "independent_t",
            Analysis::PairedT { .. } => "paired_t",
            Analysis::Anova { .. } => "anova",
            Analysis::Crosstab { .. } => "crosstab",
            Analysis::MannWhitney { .. } => "mann_whitney",
            Analysis::Wilcoxon { .. } => "wilcoxon",
            Analysis::KruskalWallis { .. } => "kruskal_wallis",
            Analysis::Logistic { .. } => "logistic",
            Analysis::Factor { .. } => "factor",
            Analysis::FactorialAnova { .. } => "factorial_anova",
            Analysis::RepeatedAnova { .. } => "repeated_anova",
            Analysis::Mediation { .. } => "mediation",
            Analysis::Moderation { .. } => "moderation",
        }
    }

    /// Every analysis name, for help texts and schemas.
    pub const NAMES: [&'static str; 21] = [
        "descriptives",
        "frequencies",
        "validity",
        "reliability",
        "correlation",
        "normality",
        "regression",
        "one_sample_t",
        "independent_t",
        "paired_t",
        "anova",
        "crosstab",
        "mann_whitney",
        "wilcoxon",
        "kruskal_wallis",
        "logistic",
        "factor",
        "factorial_anova",
        "repeated_anova",
        "mediation",
        "moderation",
    ];
}
