//! Fit indices as AMOS prints them (CMIN, RMR/GFI, baseline comparisons,
//! parsimony, RMSEA with its 90% interval and PCLOSE, AIC, ECVI, HOELTER)
//! plus SRMR.

use serde::Serialize;

use crate::linalg::Mat;
use crate::ml::Sample;

/// The model fit summary.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Fit {
    /// Free parameters (AMOS's NPAR).
    pub npar: usize,
    /// Sample moments p(p + 1)/2 per group.
    pub moments: usize,
    pub df: i64,
    /// CMIN: chi² = n F.
    pub chi2: f64,
    pub p: f64,
    /// CMIN/DF.
    pub cmin_df: f64,
    /// The minimum of the fit function F.
    pub fmin: f64,
    /// n in chi² = n F (N − 1 with the Wishart likelihood).
    pub n: f64,
    pub baseline_chi2: f64,
    pub baseline_df: i64,
    pub rmr: f64,
    pub srmr: f64,
    pub gfi: f64,
    pub agfi: f64,
    pub pgfi: f64,
    pub nfi: f64,
    pub rfi: f64,
    pub ifi: f64,
    pub tli: f64,
    pub cfi: f64,
    pub pratio: f64,
    pub pnfi: f64,
    pub pcfi: f64,
    /// Non-centrality parameter estimate max(chi² − df, 0).
    pub ncp: f64,
    pub rmsea: f64,
    pub rmsea_lo90: f64,
    pub rmsea_hi90: f64,
    /// p of the test of close fit (RMSEA ≤ 0.05).
    pub pclose: f64,
    /// AMOS's AIC: chi² + 2 NPAR.
    pub aic: f64,
    /// chi² + NPAR ln N.
    pub bic: f64,
    pub ecvi: f64,
    /// The largest N for which chi² would not reject the model.
    pub hoelter05: f64,
    pub hoelter01: f64,
    /// Satorra–Bentler scaled chi² (MLM), when asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub robust: Option<Robust>,
    /// The Bollen–Stine bootstrap p value of chi², when asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bollen_stine_p: Option<f64>,
}

/// Robust (scaled) statistics: Satorra–Bentler (MLM), Yuan–Bentler (MLR)
/// or mean- and variance-adjusted (WLSMV, with a shift).
#[derive(Clone, Debug, Default, Serialize)]
pub struct Robust {
    /// `satorra_bentler`, `yuan_bentler` or `scaled_shifted`.
    pub method: String,
    pub chi2: f64,
    pub scaling: f64,
    /// The scaled-shifted statistic's shift (WLSMV).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift: Option<f64>,
    pub p: f64,
    pub baseline_chi2: f64,
    pub baseline_scaling: f64,
    pub cfi: f64,
    pub tli: f64,
    pub rmsea: f64,
    /// The scaled RMSEA's 90% interval (lavaan's `rmsea.ci.*.scaled`).
    pub rmsea_lo90: f64,
    pub rmsea_hi90: f64,
}

/// RMSEA's 90% interval for chi² with `df`, n and `g` groups (Browne &
/// Cudeck; lavaan's √G form across groups).
pub fn rmsea_ci(chi2: f64, df: f64, n: f64, g: usize) -> (f64, f64) {
    if df <= 0.0 || !chi2.is_finite() {
        return (f64::NAN, f64::NAN);
    }
    let gs = (g as f64).sqrt();
    let l = ncp_for(chi2, df, 0.95);
    let h = ncp_for(chi2, df, 0.05);
    ((l / (df * n)).sqrt() * gs, (h / (df * n)).sqrt() * gs)
}

/// Natural log of the gamma function (Lanczos, g = 7).
pub fn ln_gamma(x: f64) -> f64 {
    const C: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut a = C[0];
    let t = x + 7.5;
    for (i, c) in C.iter().enumerate().skip(1) {
        a += c / (x + i as f64);
    }
    0.5 * (2.0 * std::f64::consts::PI).ln() + (x + 0.5) * t.ln() - t + a.ln()
}

/// P(X ≤ x) for X noncentral chi² with `df` and noncentrality `ncp`: a
/// Poisson mixture of central chi² distributions, summed outwards from
/// the Poisson mode.
pub fn ncchi2_cdf(x: f64, df: f64, ncp: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if ncp <= 0.0 {
        return kantor_stats::dist::chi2_cdf(x, df);
    }
    let half = ncp / 2.0;
    let j0 = half.floor();
    let lw = |j: f64| -half + j * half.ln() - ln_gamma(j + 1.0);
    let mut sum = 0.0;
    let mut j = j0;
    loop {
        let w = lw(j).exp();
        sum += w * kantor_stats::dist::chi2_cdf(x, df + 2.0 * j);
        if (w < 1e-16 && j > j0 + 5.0) || j > j0 + 100_000.0 {
            break;
        }
        j += 1.0;
    }
    let mut j = j0 - 1.0;
    while j >= 0.0 {
        let w = lw(j).exp();
        sum += w * kantor_stats::dist::chi2_cdf(x, df + 2.0 * j);
        if w < 1e-16 {
            break;
        }
        j -= 1.0;
    }
    sum.clamp(0.0, 1.0)
}

/// The noncentrality λ with P(X ≤ chi2; df, λ) = target (decreasing in
/// λ); 0 when even λ = 0 gives less.
fn ncp_for(chi2: f64, df: f64, target: f64) -> f64 {
    if ncchi2_cdf(chi2, df, 0.0) < target {
        return 0.0;
    }
    let mut hi = (chi2 - df).max(1.0);
    while ncchi2_cdf(chi2, df, hi) > target {
        hi *= 2.0;
        if hi > 1e9 {
            return f64::NAN;
        }
    }
    let mut lo = 0.0;
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if ncchi2_cdf(chi2, df, mid) > target {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo < 1e-12 * hi.max(1.0) {
            break;
        }
    }
    0.5 * (lo + hi)
}

/// What else the fit indices depend on.
#[derive(Clone, Debug, Default)]
pub struct Extra {
    /// A mean structure: the means are moments too.
    pub means: bool,
    /// The baseline model's chi² when it isn't the independence model of
    /// the samples' covariance matrices (FIML).
    pub baseline_chi2: Option<f64>,
    /// No GFI, AGFI, PGFI (FIML, as AMOS).
    pub no_gfi: bool,
}

/// The fit indices for chi² = n·`fmin` with `npar` free parameters.
pub fn compute(
    samples: &[Sample],
    sigmas: &[Mat],
    fmin: f64,
    npar: usize,
    cases: usize,
    extra: &Extra,
) -> Fit {
    let g = samples.len();
    let p = samples[0].s.rows;
    let pstar = p * (p + 1) / 2;
    let moments = g * (pstar + if extra.means { p } else { 0 });
    let df = moments as i64 - npar as i64;
    let n: f64 = samples.iter().map(|s| s.n).sum();
    let chi2 = n * fmin;
    let dff = df as f64;
    let pval = if df > 0 {
        kantor_stats::dist::chi2_upper(chi2, dff)
    } else {
        f64::NAN
    };
    // Baseline: uncorrelated indicators.
    let mut fb = 0.0;
    for s in samples {
        let mut ld = 0.0;
        for i in 0..p {
            ld += s.s[(i, i)].ln();
        }
        fb += s.n / n * (ld - (s.constant - p as f64));
    }
    let baseline_chi2 = extra.baseline_chi2.unwrap_or(n * fb);
    let baseline_df = (g * p * (p - 1) / 2) as i64;
    let dfb = baseline_df as f64;
    // RMR, SRMR, GFI.
    // RMR and SRMR: each group's, weighted by its cases (lavaan).
    let nobs: f64 = samples.iter().map(|s| s.nobs).sum();
    let (mut rmr, mut srmr, mut gnum, mut gden) = (0.0, 0.0, 0.0, 0.0);
    for (s, sigma) in samples.iter().zip(sigmas) {
        let w = s.n / n;
        let wo = s.nobs / nobs;
        let mut a = 0.0;
        let mut b = 0.0;
        for i in 0..p {
            for j in 0..=i {
                let r = s.s[(i, j)] - sigma[(i, j)];
                a += r * r;
                let z = r / (s.s[(i, i)] * s.s[(j, j)]).sqrt();
                b += z * z;
            }
        }
        rmr += wo * (a / pstar as f64).sqrt();
        srmr += wo * (b / pstar as f64).sqrt();
        if let Some((inv, _)) = sigma.spd_inverse() {
            let ms = inv.mul(&s.s);
            let mut t1 = 0.0;
            let mut t2 = 0.0;
            for i in 0..p {
                for j in 0..p {
                    let x = ms[(i, j)] - if i == j { 1.0 } else { 0.0 };
                    t1 += x * (ms[(j, i)] - if i == j { 1.0 } else { 0.0 });
                    t2 += ms[(i, j)] * ms[(j, i)];
                }
            }
            gnum += w * t1;
            gden += w * t2;
        }
    }
    let (gfi, agfi, pgfi) = if extra.no_gfi {
        (f64::NAN, f64::NAN, f64::NAN)
    } else {
        let gfi = 1.0 - gnum / gden;
        let agfi = 1.0 - (moments as f64 / dff) * (1.0 - gfi);
        (gfi, agfi, dff / moments as f64 * gfi)
    };
    let nfi = 1.0 - chi2 / baseline_chi2;
    let rfi = 1.0 - (chi2 / dff) / (baseline_chi2 / dfb);
    let ifi = (baseline_chi2 - chi2) / (baseline_chi2 - dff);
    let tli = (baseline_chi2 / dfb - chi2 / dff) / (baseline_chi2 / dfb - 1.0);
    let d = (chi2 - dff).max(0.0);
    let db = (baseline_chi2 - dfb).max(d);
    let cfi = if db > 0.0 { 1.0 - d / db } else { 1.0 };
    let pratio = dff / dfb;
    let rmsea = if df > 0 {
        (d / (dff * n)).sqrt() * (g as f64).sqrt()
    } else {
        f64::NAN
    };
    let (lo, hi, pclose) = if df > 0 {
        let (lo, hi) = rmsea_ci(chi2, dff, n, g);
        let close = 1.0 - ncchi2_cdf(chi2, dff, 0.05 * 0.05 * dff * n / g as f64);
        (lo, hi, close)
    } else {
        (f64::NAN, f64::NAN, f64::NAN)
    };
    let crit = |alpha: f64| kantor_stats_quantile(1.0 - alpha, dff);
    let hoelter = |alpha: f64| {
        if df > 0 && chi2 > 0.0 {
            (crit(alpha) * n / chi2 + 1.0).floor()
        } else {
            f64::NAN
        }
    };
    let aic = chi2 + 2.0 * npar as f64;
    Fit {
        npar,
        moments,
        df,
        chi2,
        p: pval,
        cmin_df: chi2 / dff,
        fmin,
        n,
        baseline_chi2,
        baseline_df,
        rmr,
        srmr,
        gfi,
        agfi,
        pgfi,
        nfi,
        rfi,
        ifi,
        tli,
        cfi,
        pratio,
        pnfi: pratio * nfi,
        pcfi: pratio * cfi,
        ncp: d,
        rmsea,
        rmsea_lo90: lo,
        rmsea_hi90: hi,
        pclose,
        aic,
        bic: chi2 + npar as f64 * (cases as f64).ln(),
        ecvi: aic / n,
        hoelter05: hoelter(0.05),
        hoelter01: hoelter(0.01),
        robust: None,
        bollen_stine_p: None,
    }
}

/// The chi² quantile (bisection on the upper tail).
pub fn kantor_stats_quantile(prob: f64, df: f64) -> f64 {
    let mut lo = 0.0;
    let mut hi = df.max(1.0);
    while kantor_stats::dist::chi2_cdf(hi, df) < prob {
        hi *= 2.0;
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if kantor_stats::dist::chi2_cdf(mid, df) < prob {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noncentral_chi2() {
        // R: pchisq(30, 20, ncp = 5), pchisq(85, 24, ncp = 60).
        assert!((ncchi2_cdf(30.0, 20.0, 5.0) - 0.760_032_920_193).abs() < 1e-9);
        assert!(
            (ncchi2_cdf(30.0, 20.0, 0.0) - kantor_stats::dist::chi2_cdf(30.0, 20.0)).abs() < 1e-15
        );
        assert!((ncchi2_cdf(85.0, 24.0, 60.0) - 0.545_520_174_359).abs() < 1e-9);
        assert!((ln_gamma(5.0) - 24f64.ln()).abs() < 1e-12);
        assert!((kantor_stats_quantile(0.95, 1.0) - 3.841_458_820_694_124).abs() < 1e-9);
    }
}
