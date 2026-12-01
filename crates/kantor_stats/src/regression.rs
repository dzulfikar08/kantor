//! Multiple linear regression (OLS, SPSS REGRESSION /METHOD=ENTER) with the
//! classical assumption tests Indonesian theses report: Model Summary
//! (R, R², adjusted R², SE of the estimate, Durbin–Watson), ANOVA (F test),
//! Coefficients (B, SE, Beta, t, Sig., confidence interval, Tolerance,
//! VIF), normality of the unstandardized residuals (one-sample K-S and
//! Shapiro–Wilk), and heteroscedasticity by Glejser (|residual| on the
//! predictors) and Breusch–Pagan (original, Koenker's studentized form and
//! the F form).
//!
//! The fit sweeps the correlation matrix in the predictors' order, as SPSS
//! does: a predictor whose tolerance (1 − R² on the predictors already in)
//! is below 0.0001 is left out with a note, so perfect collinearity
//! doesn't fail the analysis.

use serde::Serialize;

use crate::data::{Context, Table};
use crate::dist::{chi2_upper, f_upper, t_quantile, t_two_tailed};
use crate::linalg::correlations;
use crate::messages::{Error, Note, codes};
use crate::normality::{KsTest, ks_test, shapiro_wilk};
use crate::util::{complete_rows, mean, pick, read_numeric, short};

/// SPSS REGRESSION's default tolerance criterion.
pub const TOLERANCE: f64 = 0.0001;

#[derive(Clone, Debug, Serialize)]
pub struct RegressionResult {
    pub dependent: String,
    /// Predictors in the model, in the given order.
    pub predictors: Vec<String>,
    /// Predictors left out for collinearity or no variance.
    pub excluded: Vec<Excluded>,
    /// Cases used (listwise over the dependent and the predictors).
    pub n: usize,
    pub summary: ModelSummary,
    pub anova: AnovaTable,
    pub coefficients: Vec<Coefficient>,
    pub residual_statistics: ResidualStatistics,
    /// One-sample K-S and Shapiro–Wilk of the unstandardized residuals.
    pub residual_normality: Option<ResidualNormality>,
    pub glejser: Option<Glejser>,
    pub breusch_pagan: Option<BreuschPagan>,
    /// Durbin–Watson's significance and its dL / dU bounds.
    pub durbin_watson_test: crate::durbin::DurbinWatsonTest,
    /// Per case (when asked): row in the data (0-based), predicted value,
    /// unstandardized and standardized residual.
    pub residuals: Option<Vec<CaseResidual>>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Excluded {
    pub variable: String,
    pub tolerance: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ModelSummary {
    pub r: f64,
    pub r_square: f64,
    pub adjusted_r_square: f64,
    pub se_estimate: f64,
    pub durbin_watson: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnovaTable {
    pub regression_ss: f64,
    pub regression_df: usize,
    pub regression_ms: f64,
    pub residual_ss: f64,
    pub residual_df: usize,
    pub residual_ms: f64,
    pub total_ss: f64,
    pub total_df: usize,
    pub f: f64,
    pub sig: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Coefficient {
    /// `(Constant)` or the predictor.
    pub term: String,
    pub b: f64,
    pub se: f64,
    /// Standardized coefficient (null for the constant).
    pub beta: f64,
    pub t: f64,
    pub sig: f64,
    pub ci_lower: f64,
    pub ci_upper: f64,
    /// 1 − R² of the predictor on the other predictors (null for the constant).
    pub tolerance: f64,
    pub vif: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResidualStatistics {
    pub predicted_min: f64,
    pub predicted_max: f64,
    pub predicted_mean: f64,
    pub predicted_sd: f64,
    pub residual_min: f64,
    pub residual_max: f64,
    pub residual_sd: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResidualNormality {
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
    #[serde(flatten)]
    pub ks: KsTest,
    pub sw_statistic: f64,
    pub sw_sig: f64,
}

/// Glejser: |unstandardized residual| regressed on the predictors; a
/// significant predictor suggests heteroscedasticity.
#[derive(Clone, Debug, Serialize)]
pub struct Glejser {
    pub coefficients: Vec<Coefficient>,
    pub f: f64,
    pub sig: f64,
    pub r_square: f64,
}

/// Breusch–Pagan from the regression of the squared residuals on the
/// predictors (df = number of predictors).
#[derive(Clone, Debug, Serialize)]
pub struct BreuschPagan {
    /// Original (1979): explained SS of e²/σ̂² over 2, σ̂² = SSE/n.
    pub chi_square: f64,
    pub df: usize,
    pub sig: f64,
    /// Koenker's studentized form (lmtest::bptest's default): n R².
    pub koenker_chi_square: f64,
    pub koenker_sig: f64,
    /// The auxiliary regression's F test.
    pub f: f64,
    pub f_sig: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CaseResidual {
    pub row: usize,
    pub predicted: f64,
    pub residual: f64,
    pub standardized: f64,
}

/// Options of [`regression`].
#[derive(Clone, Copy, Debug)]
pub struct RegressionOptions {
    pub residual_normality: bool,
    pub glejser: bool,
    pub breusch_pagan: bool,
    pub residuals: bool,
}

impl Default for RegressionOptions {
    fn default() -> Self {
        Self {
            residual_normality: true,
            glejser: true,
            breusch_pagan: true,
            residuals: false,
        }
    }
}

/// An OLS fit of `y` on `x` (complete columns of equal length).
pub(crate) struct Fit {
    pub included: Vec<usize>,
    pub excluded: Vec<(usize, f64)>,
    pub coefficients: Vec<Coefficient>,
    pub fitted: Vec<f64>,
    pub residuals: Vec<f64>,
    pub ss_reg: f64,
    pub ss_res: f64,
    pub ss_tot: f64,
    pub df_reg: usize,
    pub df_res: usize,
    pub f: f64,
    pub f_sig: f64,
    pub r2: f64,
}

pub(crate) fn ols(y: &[f64], x: &[Vec<f64>], names: &[String], alpha: f64) -> Result<Fit, Error> {
    let n = y.len();
    let p = x.len();
    let mut cols: Vec<Vec<f64>> = x.to_vec();
    cols.push(y.to_vec());
    let (mut r, ss) = correlations(&cols);
    if ss[p] <= 0.0 {
        return Err(Error::new(
            codes::CONSTANT,
            &[names.get(p).map_or("y", String::as_str)],
        ));
    }
    let mut included = Vec::new();
    let mut excluded = Vec::new();
    for j in 0..p {
        let tol = if ss[j] > 0.0 { r.get(j, j) } else { 0.0 };
        if tol < TOLERANCE {
            excluded.push((j, tol.max(0.0)));
            continue;
        }
        r.sweep(j);
        included.push(j);
    }
    let k = included.len();
    if k == 0 {
        return Err(Error::new(codes::NO_PREDICTORS, &[]));
    }
    if n <= k + 1 {
        return Err(Error::new(
            codes::NO_RESIDUAL_DF,
            &[&n.to_string(), &k.to_string()],
        ));
    }
    let means: Vec<f64> = cols.iter().map(|c| mean(c)).collect();
    let sd_y = (ss[p] / (n - 1) as f64).sqrt();
    let mut b = vec![0.0; p];
    for &j in &included {
        let sd_j = (ss[j] / (n - 1) as f64).sqrt();
        b[j] = r.get(j, p) * sd_y / sd_j;
    }
    let b0 = means[p] - included.iter().map(|&j| b[j] * means[j]).sum::<f64>();
    let fitted: Vec<f64> = (0..n)
        .map(|i| b0 + included.iter().map(|&j| b[j] * x[j][i]).sum::<f64>())
        .collect();
    let residuals: Vec<f64> = y.iter().zip(&fitted).map(|(a, f)| a - f).collect();
    let ss_res: f64 = residuals.iter().map(|e| e * e).sum();
    let ss_tot = ss[p];
    let ss_reg = ss_tot - ss_res;
    let df_reg = k;
    let df_res = n - k - 1;
    let mse = ss_res / df_res as f64;
    let f = (ss_reg / df_reg as f64) / mse;
    let tcrit = t_quantile(1.0 - alpha / 2.0, df_res as f64);
    let coef = |term: String, b: f64, se: f64, beta: f64, tol: f64| {
        let t = b / se;
        Coefficient {
            term,
            b,
            se,
            beta,
            t,
            sig: t_two_tailed(t, df_res as f64),
            ci_lower: b - tcrit * se,
            ci_upper: b + tcrit * se,
            tolerance: tol,
            vif: 1.0 / tol,
        }
    };
    // (X_c'X_c)⁻¹ = R⁻¹_jl / √(SS_j SS_l); the swept block holds −R⁻¹.
    let inv = |j: usize, l: usize| -r.get(j, l) / (ss[j] * ss[l]).sqrt();
    let mut q = 0.0;
    for &j in &included {
        for &l in &included {
            q += means[j] * means[l] * inv(j, l);
        }
    }
    let mut coefficients = vec![coef(
        "(Constant)".to_owned(),
        b0,
        (mse * (1.0 / n as f64 + q)).sqrt(),
        f64::NAN,
        f64::NAN,
    )];
    for &j in &included {
        let vif = -r.get(j, j);
        let se = (mse * inv(j, j)).sqrt();
        coefficients.push(coef(names[j].clone(), b[j], se, r.get(j, p), 1.0 / vif));
    }
    Ok(Fit {
        included,
        excluded,
        coefficients,
        fitted,
        residuals,
        ss_reg,
        ss_res,
        ss_tot,
        df_reg,
        df_res,
        f,
        f_sig: f_upper(f, df_reg as f64, df_res as f64),
        r2: (ss_reg / ss_tot).clamp(0.0, 1.0),
    })
}

fn min_max(v: &[f64]) -> (f64, f64) {
    v.iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(*x), b.max(*x))
        })
}

pub fn regression(
    ctx: &Context,
    table: &Table,
    dependent: &str,
    predictors: &[String],
    opts: RegressionOptions,
) -> Result<RegressionResult, Error> {
    crate::util::need(predictors, "regression")?;
    let mut notes = Vec::new();
    let mut names: Vec<String> = predictors.to_vec();
    names.push(dependent.to_owned());
    let cols = read_numeric(ctx, table, &names, &mut notes)?;
    let refs: Vec<&[f64]> = cols.iter().map(|c| c.values.as_slice()).collect();
    let rows = complete_rows(&refs);
    let p = predictors.len();
    let n = rows.len();
    if n < p + 2 {
        return Err(Error::new(
            codes::TOO_FEW_CASES,
            &["regression", &n.to_string(), &(p + 2).to_string()],
        ));
    }
    let y = pick(&cols[p].values, &rows);
    let x: Vec<Vec<f64>> = cols[..p].iter().map(|c| pick(&c.values, &rows)).collect();
    let col_names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
    let fit = ols(&y, &x, &col_names, ctx.alpha)?;
    let mut excluded = Vec::new();
    for &(j, tol) in &fit.excluded {
        if tol <= 0.0 && crate::util::variance(&x[j]) <= 0.0 {
            notes.push(Note::new(codes::CONSTANT, &[&col_names[j]]));
        } else {
            notes.push(Note::new(
                codes::COLLINEAR_EXCLUDED,
                &[&col_names[j], &short(tol)],
            ));
        }
        excluded.push(Excluded {
            variable: col_names[j].clone(),
            tolerance: tol,
        });
    }
    let e = &fit.residuals;
    let mse = fit.ss_res / fit.df_res as f64;
    let se_est = mse.sqrt();
    let dw_num: f64 = e.windows(2).map(|w| (w[1] - w[0]) * (w[1] - w[0])).sum();
    let r2 = fit.r2;
    let summary = ModelSummary {
        r: r2.sqrt(),
        r_square: r2,
        adjusted_r_square: 1.0 - (1.0 - r2) * (n - 1) as f64 / fit.df_res as f64,
        se_estimate: se_est,
        durbin_watson: dw_num / fit.ss_res,
    };
    let anova = AnovaTable {
        regression_ss: fit.ss_reg,
        regression_df: fit.df_reg,
        regression_ms: fit.ss_reg / fit.df_reg as f64,
        residual_ss: fit.ss_res,
        residual_df: fit.df_res,
        residual_ms: mse,
        total_ss: fit.ss_tot,
        total_df: n - 1,
        f: fit.f,
        sig: fit.f_sig,
    };
    let (pmin, pmax) = min_max(&fit.fitted);
    let (rmin, rmax) = min_max(e);
    let residual_statistics = ResidualStatistics {
        predicted_min: pmin,
        predicted_max: pmax,
        predicted_mean: mean(&fit.fitted),
        predicted_sd: crate::util::sd(&fit.fitted),
        residual_min: rmin,
        residual_max: rmax,
        residual_sd: crate::util::sd(e),
    };
    let residual_normality = opts.residual_normality.then(|| {
        let (w, p) = shapiro_wilk(e);
        ResidualNormality {
            n,
            mean: mean(e),
            sd: crate::util::sd(e),
            ks: ks_test(e),
            sw_statistic: w,
            sw_sig: p,
        }
    });
    let xin: Vec<Vec<f64>> = fit.included.iter().map(|&j| x[j].clone()).collect();
    let in_names: Vec<String> = fit
        .included
        .iter()
        .map(|&j| col_names[j].clone())
        .chain(std::iter::once("|residual|".to_owned()))
        .collect();
    let glejser = if opts.glejser {
        let abs: Vec<f64> = e.iter().map(|v| v.abs()).collect();
        ols(&abs, &xin, &in_names, ctx.alpha).ok().map(|g| Glejser {
            coefficients: g.coefficients,
            f: g.f,
            sig: g.f_sig,
            r_square: g.r2,
        })
    } else {
        None
    };
    let breusch_pagan = if opts.breusch_pagan {
        let sq: Vec<f64> = e.iter().map(|v| v * v).collect();
        ols(&sq, &xin, &in_names, ctx.alpha).ok().map(|a| {
            let df = a.df_reg;
            let sigma2 = fit.ss_res / n as f64;
            let chi = a.ss_reg / (sigma2 * sigma2) / 2.0;
            let koenker = n as f64 * a.r2;
            BreuschPagan {
                chi_square: chi,
                df,
                sig: chi2_upper(chi, df as f64),
                koenker_chi_square: koenker,
                koenker_sig: chi2_upper(koenker, df as f64),
                f: a.f,
                f_sig: a.f_sig,
            }
        })
    } else {
        None
    };
    let mut dw_cols = vec![vec![1.0; n]];
    dw_cols.extend(fit.included.iter().map(|&j| x[j].clone()));
    let durbin_watson_test = crate::durbin::test(&dw_cols, summary.durbin_watson, ctx.alpha);
    let residuals = opts.residuals.then(|| {
        rows.iter()
            .enumerate()
            .map(|(i, &row)| CaseResidual {
                row,
                predicted: fit.fitted[i],
                residual: e[i],
                standardized: e[i] / se_est,
            })
            .collect()
    });
    Ok(RegressionResult {
        dependent: col_names[p].clone(),
        predictors: fit.included.iter().map(|&j| col_names[j].clone()).collect(),
        excluded,
        n,
        summary,
        anova,
        coefficients: fit.coefficients,
        residual_statistics,
        residual_normality,
        glejser,
        breusch_pagan,
        durbin_watson_test,
        residuals,
        notes,
    })
}
