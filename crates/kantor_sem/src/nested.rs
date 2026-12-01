//! Nested models compared (lavaan's `lavTestLRT`): the chi² difference,
//! scaled by Satorra & Bentler (2001) when the estimator's chi² is
//! scaled (MLM, MLR), or by Satorra (2000) for WLSMV.

use kantor_pls::{Data, Model, SemEstimator, SemOptions};
use serde::Serialize;

use crate::Error;
use crate::results::SemResults;
use crate::robust;

/// Two models compared.
#[derive(Clone, Debug, Serialize)]
pub struct NestedTest {
    /// The models' names as the caller gives them.
    pub model: String,
    pub other: String,
    /// Each model's (unscaled) chi² and df.
    pub chi2: f64,
    pub df: i64,
    pub other_chi2: f64,
    pub other_df: i64,
    /// `chi2_difference`, `satorra_bentler_2001` or `satorra_2000`.
    pub test: String,
    /// The difference of the more restricted model's chi² and the
    /// other's (scaled with a robust estimator), its df and p.
    pub delta_chi2: f64,
    pub delta_df: i64,
    pub p: f64,
    /// The unscaled difference.
    pub raw_delta_chi2: f64,
    /// AIC and BIC (ML only).
    pub aic: f64,
    pub other_aic: f64,
    pub bic: f64,
    pub other_bic: f64,
}

/// Compare two fitted models; `a` and `b` are their results, either may
/// be the more restricted one (the one with more df).
pub fn test(a: &SemResults, b: &SemResults, names: (&str, &str)) -> Result<NestedTest, Error> {
    if a.estimator != b.estimator {
        return Err(Error::Model(
            "the two models were estimated differently: compare models fitted with the same estimator".into(),
        ));
    }
    if a.n != b.n {
        return Err(Error::Model(format!(
            "the two models use different cases ({} and {}): compare models of the same data",
            a.n, b.n
        )));
    }
    let (fa, fb) = (&a.fit, &b.fit);
    if fa.df == fb.df {
        return Err(Error::Model(
            "the two models have the same degrees of freedom, so neither is nested in the other"
                .into(),
        ));
    }
    // r: the restricted model (more df), f: the freer one.
    let (r, f) = if fa.df > fb.df { (fa, fb) } else { (fb, fa) };
    let raw = r.chi2 - f.chi2;
    let ddf = r.df - f.df;
    let (test, dchi, p) = match (&r.robust, &f.robust) {
        (Some(rr), Some(fr)) => {
            let (t, _, pv, _) = robust::sb2001(r.chi2, r.df, rr.scaling, f.chi2, f.df, fr.scaling);
            ("satorra_bentler_2001", t, pv)
        }
        _ => (
            "chi2_difference",
            raw.max(0.0),
            kantor_stats::dist::chi2_upper(raw.max(0.0), ddf as f64),
        ),
    };
    Ok(NestedTest {
        model: names.0.to_owned(),
        other: names.1.to_owned(),
        chi2: fa.chi2,
        df: fa.df,
        other_chi2: fb.chi2,
        other_df: fb.df,
        test: test.to_owned(),
        delta_chi2: dchi,
        delta_df: ddf,
        p,
        raw_delta_chi2: raw,
        aic: fa.aic,
        other_aic: fb.aic,
        bic: fa.bic,
        other_bic: fb.bic,
    })
}

/// Estimate `model` and `other` on `data` with the same settings and
/// compare them.
pub fn compare(
    data: &Data,
    model: &Model,
    other: &Model,
    opts: &SemOptions,
    names: (&str, &str),
) -> Result<NestedTest, Error> {
    let mut o = opts.clone();
    o.bootstrap = None;
    o.group = None;
    if o.effective_estimator() == SemEstimator::Wlsmv {
        return Err(Error::Unsupported(
            "comparing nested models fitted by WLSMV isn't supported".into(),
        ));
    }
    let a = crate::estimate(data, model, &o)?;
    let b = crate::estimate(data, other, &o)?;
    test(&a, &b, names)
}
