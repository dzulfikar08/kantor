//! Normality tests as SPSS reports them: Explore's "Tests of Normality"
//! (Kolmogorov–Smirnov with the Lilliefors significance correction, and
//! Shapiro–Wilk) and the One-Sample Kolmogorov–Smirnov test (NPAR TESTS),
//! often run on a regression's unstandardized residuals.
//!
//! - K-S statistic: D = max |F_n − Φ((x − mean)/s)| with the sample mean and
//!   SD (n − 1), and its positive and negative extremes.
//! - Lilliefors significance: Dallal & Wilkinson's (1986) approximation;
//!   above 0.2 SPSS prints .200 as "a lower bound of the true significance",
//!   and so does `ks_sig` (with `ks_sig_lower_bound`).
//! - One-sample K-S "Asymp. Sig. (2-tailed)" of SPSS 26 and earlier: the
//!   Kolmogorov distribution at Z = √n·D, parameters treated as known
//!   (`ks_asymp_sig`). SPSS 27 and later print the Lilliefors-corrected
//!   value there instead (`ks_sig`).
//! - Shapiro–Wilk: Royston's (1995) algorithm AS R94, for 3 ≤ n ≤ 5000.

use serde::Serialize;

use crate::data::{Context, Table};
use crate::dist::{
    kolmogorov_upper, lilliefors_dallal_wilkinson, normal_cdf, normal_quantile, normal_upper,
};
use crate::messages::{Error, Note, codes};
use crate::util::{complete_rows, mean, need, pick, read_numeric, sd};

#[derive(Clone, Debug, Serialize)]
pub struct NormalityResult {
    pub tests: Vec<NormalityRow>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct NormalityRow {
    pub variable: String,
    /// The group (value of `by`), if any.
    pub group: Option<String>,
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
    #[serde(flatten)]
    pub ks: KsTest,
    pub sw_statistic: f64,
    pub sw_df: usize,
    pub sw_sig: f64,
}

/// Kolmogorov–Smirnov against the normal with estimated mean and SD.
#[derive(Clone, Debug, Serialize)]
pub struct KsTest {
    /// D, the most extreme absolute difference ("Statistic").
    pub ks_statistic: f64,
    pub ks_positive: f64,
    pub ks_negative: f64,
    pub ks_df: usize,
    /// Lilliefors-corrected significance (Explore; One-Sample K-S in SPSS 27+).
    pub ks_sig: f64,
    /// `ks_sig` is 0.200, a lower bound of the true significance.
    pub ks_sig_lower_bound: bool,
    /// Kolmogorov–Smirnov Z = √n·D (printed by SPSS 26 and earlier).
    pub ks_z: f64,
    /// Asymp. Sig. (2-tailed) of the One-Sample K-S in SPSS 26 and earlier.
    pub ks_asymp_sig: f64,
}

/// The K-S test of `x` (at least 2 values with some spread).
pub fn ks_test(x: &[f64]) -> KsTest {
    let n = x.len();
    let m = mean(x);
    let s = sd(x);
    let mut v = x.to_vec();
    v.sort_by(f64::total_cmp);
    let nf = n as f64;
    let (mut dpos, mut dneg) = (0.0f64, 0.0f64);
    let mut i = 0;
    while i < n {
        // Ties: the empirical distribution steps once over the tied block.
        let mut j = i;
        while j + 1 < n && v[j + 1] == v[i] {
            j += 1;
        }
        let f = normal_cdf((v[i] - m) / s);
        let below = i as f64 / nf;
        let upto = (j + 1) as f64 / nf;
        dpos = dpos.max(upto - f);
        dneg = dneg.min(below - f);
        i = j + 1;
    }
    let d = dpos.max(-dneg);
    let (ks_sig, lower) = if s > 0.0 && n >= 4 {
        let p = lilliefors_dallal_wilkinson(d, n);
        if p > 0.2 { (0.2, true) } else { (p, false) }
    } else {
        (f64::NAN, false)
    };
    let z = nf.sqrt() * d;
    KsTest {
        ks_statistic: d,
        ks_positive: dpos,
        ks_negative: dneg,
        ks_df: n,
        ks_sig,
        ks_sig_lower_bound: lower,
        ks_z: z,
        ks_asymp_sig: if s > 0.0 {
            kolmogorov_upper(z)
        } else {
            f64::NAN
        },
    }
}

fn poly(c: &[f64], x: f64) -> f64 {
    c.iter().rev().fold(0.0, |acc, k| acc * x + k)
}

/// Shapiro–Wilk W and its p value (Royston 1995, AS R94); NaN outside
/// 3 ≤ n ≤ 5000 or for constant data.
pub fn shapiro_wilk(x: &[f64]) -> (f64, f64) {
    let n = x.len();
    if !(3..=5000).contains(&n) {
        return (f64::NAN, f64::NAN);
    }
    let mut v = x.to_vec();
    v.sort_by(f64::total_cmp);
    if v[n - 1] - v[0] <= 0.0 {
        return (f64::NAN, f64::NAN);
    }
    let nf = n as f64;
    // Coefficients a_i (antisymmetric; a[i] for the i-th smallest).
    let mut a = vec![0.0; n];
    if n == 3 {
        let h = std::f64::consts::FRAC_1_SQRT_2;
        a[0] = -h;
        a[2] = h;
    } else {
        let m: Vec<f64> = (1..=n)
            .map(|i| normal_quantile((i as f64 - 0.375) / (nf + 0.25)))
            .collect();
        let summ2: f64 = m.iter().map(|v| v * v).sum();
        let ssumm2 = summ2.sqrt();
        let u = 1.0 / nf.sqrt();
        const C1: [f64; 6] = [
            0.0, 0.221_157, -0.147_981, -2.071_190, 4.434_685, -2.706_056,
        ];
        const C2: [f64; 6] = [
            0.0, 0.042_981, -0.293_762, -1.752_461, 5.682_633, -3.582_633,
        ];
        let an = m[n - 1] / ssumm2 + poly(&C1, u);
        if n > 5 {
            let an1 = m[n - 2] / ssumm2 + poly(&C2, u);
            let fac = ((summ2 - 2.0 * m[n - 1] * m[n - 1] - 2.0 * m[n - 2] * m[n - 2])
                / (1.0 - 2.0 * an * an - 2.0 * an1 * an1))
                .sqrt();
            for i in 2..n - 2 {
                a[i] = m[i] / fac;
            }
            a[n - 1] = an;
            a[0] = -an;
            a[n - 2] = an1;
            a[1] = -an1;
        } else {
            let fac = ((summ2 - 2.0 * m[n - 1] * m[n - 1]) / (1.0 - 2.0 * an * an)).sqrt();
            for i in 1..n - 1 {
                a[i] = m[i] / fac;
            }
            a[n - 1] = an;
            a[0] = -an;
        }
    }
    let mx = mean(&v);
    let ss: f64 = v.iter().map(|t| (t - mx) * (t - mx)).sum();
    let num: f64 = a.iter().zip(&v).map(|(ai, xi)| ai * xi).sum();
    let w = (num * num / ss).min(1.0);
    let p = if n == 3 {
        let pi6 = 6.0 / std::f64::consts::PI;
        let stqr = (0.75f64).sqrt().asin();
        (pi6 * (w.sqrt().asin() - stqr)).max(0.0)
    } else if n <= 11 {
        const G: [f64; 2] = [-2.273, 0.459];
        const C3: [f64; 4] = [0.544, -0.399_78, 0.025_054, -6.714e-4];
        const C4: [f64; 4] = [1.3822, -0.778_57, 0.062_767, -0.002_032_2];
        let gamma = poly(&G, nf);
        let mu = poly(&C3, nf);
        let sigma = poly(&C4, nf).exp();
        let y = (1.0 - w).ln();
        if y >= gamma {
            1e-99
        } else {
            let w1 = -(gamma - y).ln();
            normal_upper((w1 - mu) / sigma)
        }
    } else {
        const C5: [f64; 4] = [-1.5861, -0.310_82, -0.083_751, 0.003_891_5];
        const C6: [f64; 3] = [-0.4803, -0.082_676, 0.003_030_2];
        let ln_n = nf.ln();
        let mu = poly(&C5, ln_n);
        let sigma = poly(&C6, ln_n).exp();
        normal_upper(((1.0 - w).ln() - mu) / sigma)
    };
    (w, p.clamp(0.0, 1.0))
}

pub fn normality(
    ctx: &Context,
    table: &Table,
    variables: &[String],
    by: Option<&str>,
) -> Result<NormalityResult, Error> {
    need(variables, "normality")?;
    let mut notes = Vec::new();
    let cols = read_numeric(ctx, table, variables, &mut notes)?;
    // Explore's default: cases missing on any listed variable are left out.
    let refs: Vec<&[f64]> = cols.iter().map(|c| c.values.as_slice()).collect();
    let rows = complete_rows(&refs);
    let groups: Vec<(Option<String>, Vec<usize>)> = match by {
        None => vec![(None, rows)],
        Some(g) => {
            let (gname, keys) = ctx.categories(table, g)?;
            let mut order: Vec<String> = rows.iter().filter_map(|&i| keys[i].clone()).collect();
            crate::data::sort_keys(&mut order);
            order.dedup();
            order
                .into_iter()
                .map(|k| {
                    let r = rows
                        .iter()
                        .copied()
                        .filter(|&i| keys[i].as_deref() == Some(k.as_str()))
                        .collect();
                    (Some(ctx.label(&gname, &k)), r)
                })
                .collect()
        }
    };
    let mut tests = Vec::new();
    for c in &cols {
        for (group, rows) in &groups {
            let x = pick(&c.values, rows);
            let n = x.len();
            let label = match group {
                Some(g) => format!("{} ({g})", c.name),
                None => c.name.clone(),
            };
            if n < 3 {
                notes.push(Note::new(
                    codes::TOO_FEW_CASES,
                    &[&label, &n.to_string(), "3"],
                ));
            } else if n > 5000 {
                notes.push(Note::new(codes::SW_RANGE, &[&label, &n.to_string()]));
            }
            let s = sd(&x);
            if n >= 2 && s <= 0.0 {
                notes.push(Note::new(codes::CONSTANT, &[&label]));
            }
            let (w, p) = shapiro_wilk(&x);
            tests.push(NormalityRow {
                variable: c.name.clone(),
                group: group.clone(),
                n,
                mean: mean(&x),
                sd: s,
                ks: ks_test(&x),
                sw_statistic: w,
                sw_df: n,
                sw_sig: p,
            });
        }
    }
    Ok(NormalityResult { tests, notes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapiro_small_samples() {
        // R: shapiro.test(c(1, 2, 4))
        let (w, p) = shapiro_wilk(&[1.0, 2.0, 4.0]);
        assert!((w - 0.964_285_714_285_714_3).abs() < 1e-9, "{w}");
        assert!((p - 0.636_886_845_028_963_2).abs() < 1e-9, "{p}");
    }
}
