//! The rules of thumb theses quote for CB-SEM fit and validity (Hair et
//! al. 2019; Hu & Bentler 1999; Fornell & Larcker 1981), shared by every
//! front end so the report, the workbook and the Sheets tab agree.

use serde::Serialize;

use crate::fit::Fit;

/// How a value compares with its usual cut-off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Good,
    /// Between the strict and the lenient cut-off.
    Marginal,
    Poor,
}

/// One row of the goodness-of-fit table.
#[derive(Clone, Debug, Serialize)]
pub struct FitCheck {
    /// AMOS's name of the index (`CMIN/DF`, `RMSEA`…).
    pub index: &'static str,
    pub value: f64,
    /// The cut-off as text (`≤ 3.00`, `≥ 0.90`).
    pub criterion: &'static str,
    pub verdict: Option<Verdict>,
}

fn at_least(v: f64, good: f64, marginal: f64) -> Option<Verdict> {
    if !v.is_finite() {
        None
    } else if v >= good {
        Some(Verdict::Good)
    } else if v >= marginal {
        Some(Verdict::Marginal)
    } else {
        Some(Verdict::Poor)
    }
}

fn at_most(v: f64, good: f64, marginal: f64) -> Option<Verdict> {
    if !v.is_finite() {
        None
    } else if v <= good {
        Some(Verdict::Good)
    } else if v <= marginal {
        Some(Verdict::Marginal)
    } else {
        Some(Verdict::Poor)
    }
}

/// The goodness-of-fit table with each index's usual cut-off. With MLR
/// and WLSMV the chi²-based indices are the scaled ones (what lavaan and
/// Mplus report for them); indices that don't exist for the estimator
/// (GFI with FIML or WLSMV…) are left out.
pub fn fit_checks(f: &Fit) -> Vec<FitCheck> {
    let mut f = f.clone();
    if let Some(r) = f.robust.as_ref().filter(|r| r.method != "satorra_bentler") {
        f.chi2 = r.chi2;
        f.p = r.p;
        f.cmin_df = r.chi2 / f.df as f64;
        f.cfi = r.cfi;
        f.tli = r.tli;
        f.rmsea = r.rmsea;
        f.pclose = f64::NAN;
    }
    let f = &f;
    let mut out = vec![
        FitCheck {
            index: "Chi-square p",
            value: f.p,
            criterion: "≥ 0.05",
            verdict: at_least(f.p, 0.05, 0.05),
        },
        FitCheck {
            index: "CMIN/DF",
            value: f.cmin_df,
            criterion: "≤ 3.00",
            verdict: at_most(f.cmin_df, 3.0, 5.0),
        },
        FitCheck {
            index: "GFI",
            value: f.gfi,
            criterion: "≥ 0.90",
            verdict: at_least(f.gfi, 0.9, 0.8),
        },
        FitCheck {
            index: "AGFI",
            value: f.agfi,
            criterion: "≥ 0.90",
            verdict: at_least(f.agfi, 0.9, 0.8),
        },
        FitCheck {
            index: "RMSEA",
            value: f.rmsea,
            criterion: "≤ 0.08",
            verdict: at_most(f.rmsea, 0.08, 0.10),
        },
        FitCheck {
            index: "PCLOSE",
            value: f.pclose,
            criterion: "≥ 0.05",
            verdict: at_least(f.pclose, 0.05, 0.05),
        },
        FitCheck {
            index: "SRMR",
            value: f.srmr,
            criterion: "≤ 0.08",
            verdict: at_most(f.srmr, 0.08, 0.10),
        },
        FitCheck {
            index: "RMR",
            value: f.rmr,
            criterion: "≤ 0.05",
            verdict: at_most(f.rmr, 0.05, 0.08),
        },
        FitCheck {
            index: "CFI",
            value: f.cfi,
            criterion: "≥ 0.90",
            verdict: at_least(f.cfi, 0.9, 0.8),
        },
        FitCheck {
            index: "TLI",
            value: f.tli,
            criterion: "≥ 0.90",
            verdict: at_least(f.tli, 0.9, 0.8),
        },
        FitCheck {
            index: "NFI",
            value: f.nfi,
            criterion: "≥ 0.90",
            verdict: at_least(f.nfi, 0.9, 0.8),
        },
        FitCheck {
            index: "IFI",
            value: f.ifi,
            criterion: "≥ 0.90",
            verdict: at_least(f.ifi, 0.9, 0.8),
        },
    ];
    out.retain(|c| c.value.is_finite() || matches!(c.index, "Chi-square p" | "CMIN/DF"));
    out
}

/// Standardized loadings at least this large are adequate (Hair et al.).
pub const LOADING_GOOD: f64 = 0.7;
/// …and at least this large acceptable.
pub const LOADING_MIN: f64 = 0.5;
pub const CR_MIN: f64 = 0.7;
pub const AVE_MIN: f64 = 0.5;
pub const HTMT_MAX: f64 = 0.85;
/// AMOS's threshold for listing modification indices.
pub const MI_THRESHOLD: f64 = 4.0;
/// |c.r.| of skewness or kurtosis above this suggests non-normality
/// (Hair et al.: ±2.58 at the 1% level).
pub const NORMALITY_CR: f64 = 2.58;
/// Mahalanobis outliers: p1 below this.
pub const OUTLIER_P: f64 = 0.001;
