//! Covariance-based SEM (CB-SEM): what AMOS and LISREL do, as a pure Rust
//! library (no UI, no file I/O).
//!
//! The model is the same JSON as PLS-SEM's (`kantor_pls::Model`, see
//! docs/pls-json.md): constructs with their indicators (reflective only),
//! paths between constructs, and two-headed arrows in `covariances`
//! (correlated errors between indicators, covariances between
//! constructs' disturbances). Exogenous constructs covary freely unless
//! `sem.exogenous_covariances` is off.
//!
//! - [`estimate`][]: maximum likelihood (Wishart, AMOS's default, or
//!   normal) by Fisher scoring; unstandardized and standardized estimates
//!   with S.E., C.R. and p; squared multiple correlations; total, direct
//!   and indirect effects; AMOS's fit indices plus SRMR; construct
//!   reliability, AVE, MSV, MaxR(H), Fornell–Larcker and HTMT;
//!   modification indices; residual and standardized residual
//!   covariances; Mardia's multivariate normality and Mahalanobis
//!   distances; optionally Satorra–Bentler robust statistics, an ML
//!   bootstrap with percentile and bias-corrected intervals (and
//!   Bollen–Stine's p) and a multigroup invariance test.
//!   Mean structures (intercepts, construct means; scalar and strict
//!   invariance across groups), FIML for missing answers, labels that
//!   hold parameters equal or fix them, Yuan–Bentler robust statistics
//!   (MLR) and ordinal indicators (WLSMV).
//! - [`check`][]: the model against the data before estimating.
//! - [`compare`][]: two nested models by their (scaled) chi² difference.
//!
//! docs/decisions/0015-cb-sem.md records the choices behind it.

// Matrix code reads best with explicit indices.
#![allow(clippy::needless_range_loop)]

mod boot;
mod bvn;
mod check;
mod estimate;
mod fiml;
mod fit;
mod interaction;
mod linalg;
mod ml;
mod multigroup;
mod nested;
mod normality;
mod results;
mod robust;
pub mod rules;
mod spec;
mod wlsmv;
mod wlsmv_mg;

pub use check::check;
pub use fit::{Fit, Robust};
pub use interaction::product_name;
pub use kantor_pls::{
    Code, Covariance, Data, Estimator, Finding, Identification, Level, Likelihood, Missing, Model,
    Progress, SemBootstrap, SemEstimator, SemOptions, Table,
};
pub use nested::{NestedTest, compare, test as nested_test};
pub use results::{
    BootInfo, BootStat, ConstructValidity, Effects, Estimate, GroupResult, IndirectEffect,
    InvarianceStep, ModIndex, Multigroup, Normality, Outlier, ParamKind, SemResults, Smc,
    SpecificIndirect, StepRobust, StepShown, Validity, VarNormality,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The model is malformed, not identified or doesn't match the data.
    Model(String),
    /// The data can't be used (too few cases, a covariance matrix that
    /// isn't positive definite…).
    Data(String),
    /// The estimation failed.
    Estimation(String),
    /// Something CB-SEM here doesn't do (interaction terms…).
    Unsupported(String),
    /// Stopped through [`Progress::cancel`].
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Model(s) => write!(f, "model: {s}"),
            Error::Data(s) => write!(f, "data: {s}"),
            Error::Estimation(s) => write!(f, "estimation: {s}"),
            Error::Unsupported(s) => write!(f, "not supported: {s}"),
            Error::Cancelled => write!(f, "stopped"),
        }
    }
}

impl std::error::Error for Error {}

/// The CB-SEM settings of `model` (`model.sem`), or the defaults.
pub fn options_of(model: &Model) -> SemOptions {
    model.sem.clone().unwrap_or_default()
}

/// Estimate `model` on `data` with `opts`.
pub fn estimate(data: &Data, model: &Model, opts: &SemOptions) -> Result<SemResults, Error> {
    estimate::estimate_with(data, model, opts, None)
}

/// [`estimate`], reporting the bootstrap's progress and stopping with
/// [`Error::Cancelled`] when it is cancelled.
pub fn estimate_with(
    data: &Data,
    model: &Model,
    opts: &SemOptions,
    progress: Option<&Progress>,
) -> Result<SemResults, Error> {
    estimate::estimate_with(data, model, opts, progress)
}
