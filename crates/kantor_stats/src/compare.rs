//! Comparing means: one-sample, independent-samples (with Levene's test
//! and the equal / unequal variances rows) and paired-samples t-tests
//! (SPSS T-TEST), and one-way ANOVA with descriptives, Levene's test and
//! Tukey HSD (SPSS ONEWAY).

use serde::Serialize;

use crate::data::{Cell, Context, Table};
use crate::dist::{f_upper, ptukey, qtukey, t_quantile, t_two_tailed};
use crate::groups::Groups;
use crate::messages::{Error, Note, codes};
use crate::util::{
    complete_rows, mean, median, need, pearson, pick, r_sig, read_numeric, valid, variance,
};

/// N, mean, SD and SE of the mean.
#[derive(Clone, Debug, Serialize)]
pub struct GroupStats {
    pub group: String,
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
    pub se_mean: f64,
}

fn stats(group: String, x: &[f64]) -> GroupStats {
    let sd = variance(x).sqrt();
    GroupStats {
        group,
        n: x.len(),
        mean: mean(x),
        sd,
        se_mean: sd / (x.len() as f64).sqrt(),
    }
}

/// One t-test row: t, df, significance (two- and one-sided), the mean
/// difference, its SE and confidence interval.
#[derive(Clone, Debug, Serialize)]
pub struct TRow {
    pub t: f64,
    pub df: f64,
    pub sig: f64,
    /// Half the two-sided value (SPSS 27+'s "One-Sided p").
    pub sig_one_sided: f64,
    pub mean_difference: f64,
    pub se_difference: f64,
    pub ci_lower: f64,
    pub ci_upper: f64,
}

fn t_row(diff: f64, se: f64, df: f64, alpha: f64) -> TRow {
    let t = diff / se;
    let sig = t_two_tailed(t, df);
    let q = t_quantile(1.0 - alpha / 2.0, df);
    TRow {
        t,
        df,
        sig,
        sig_one_sided: sig / 2.0,
        mean_difference: diff,
        se_difference: se,
        ci_lower: diff - q * se,
        ci_upper: diff + q * se,
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct OneSampleResult {
    pub test_value: f64,
    pub tests: Vec<OneSampleRow>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct OneSampleRow {
    pub variable: String,
    #[serde(flatten)]
    pub stats: GroupStats,
    #[serde(flatten)]
    pub test: TRow,
    /// (mean − test value) / SD.
    pub cohen_d: f64,
}

pub fn one_sample_t(
    ctx: &Context,
    table: &Table,
    variables: &[String],
    test_value: f64,
) -> Result<OneSampleResult, Error> {
    need(variables, "one_sample_t")?;
    let mut notes = Vec::new();
    let cols = read_numeric(ctx, table, variables, &mut notes)?;
    let mut tests = Vec::new();
    for c in &cols {
        let x = valid(&c.values);
        if x.len() < 2 {
            return Err(Error::new(
                codes::TOO_FEW_CASES,
                &[&c.name, &x.len().to_string(), "2"],
            ));
        }
        let s = stats(c.name.clone(), &x);
        let diff = s.mean - test_value;
        let test = t_row(diff, s.se_mean, (x.len() - 1) as f64, ctx.alpha);
        tests.push(OneSampleRow {
            variable: c.name.clone(),
            cohen_d: diff / s.sd,
            stats: s,
            test,
        });
    }
    Ok(OneSampleResult {
        test_value,
        tests,
        notes,
    })
}

/// Levene's test: one-way ANOVA of |x − centre of its group|.
#[derive(Clone, Debug, Serialize)]
pub struct Levene {
    pub f: f64,
    pub df1: usize,
    pub df2: usize,
    pub sig: f64,
}

pub(crate) fn levene(groups: &[Vec<f64>], centre: fn(&[f64]) -> f64) -> Levene {
    let z: Vec<Vec<f64>> = groups
        .iter()
        .map(|g| {
            let c = centre(g);
            g.iter().map(|v| (v - c).abs()).collect()
        })
        .collect();
    let (f, df1, df2) = oneway_f(&z);
    Levene {
        f,
        df1,
        df2,
        sig: f_upper(f, df1 as f64, df2 as f64),
    }
}

/// F, df between, df within of a one-way ANOVA.
fn oneway_f(groups: &[Vec<f64>]) -> (f64, usize, usize) {
    let all: Vec<f64> = groups.iter().flatten().copied().collect();
    let n = all.len();
    let k = groups.len();
    let gm = mean(&all);
    let mut between = 0.0;
    let mut within = 0.0;
    for g in groups {
        let m = mean(g);
        between += g.len() as f64 * (m - gm) * (m - gm);
        within += g.iter().map(|v| (v - m) * (v - m)).sum::<f64>();
    }
    let df1 = k.saturating_sub(1);
    let df2 = n.saturating_sub(k);
    ((between / df1 as f64) / (within / df2 as f64), df1, df2)
}

#[derive(Clone, Debug, Serialize)]
pub struct IndependentResult {
    pub group: String,
    pub groups: [String; 2],
    pub tests: Vec<IndependentRow>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct IndependentRow {
    pub variable: String,
    pub group_statistics: [GroupStats; 2],
    /// Levene's test based on the mean (SPSS's).
    pub levene: Levene,
    /// "Equal variances assumed" (pooled, n1 + n2 − 2 df).
    pub equal_variances: TRow,
    /// "Equal variances not assumed" (Welch–Satterthwaite df).
    pub unequal_variances: TRow,
    /// Mean difference over the pooled SD.
    pub cohen_d: f64,
}

pub fn independent_t(
    ctx: &Context,
    table: &Table,
    variables: &[String],
    group: &str,
    wanted: Option<&[Cell]>,
) -> Result<IndependentResult, Error> {
    need(variables, "independent_t")?;
    let mut notes = Vec::new();
    let g = Groups::read(ctx, table, group, wanted)?;
    g.need_two()?;
    let cols = read_numeric(ctx, table, variables, &mut notes)?;
    let mut tests = Vec::new();
    for c in &cols {
        let parts = g.split(&c.values);
        let (a, b) = (&parts[0], &parts[1]);
        for (i, part) in parts.iter().enumerate() {
            if part.len() < 2 {
                return Err(Error::new(
                    codes::TOO_FEW_CASES,
                    &[
                        &format!("{} ({})", c.name, g.labels[i]),
                        &part.len().to_string(),
                        "2",
                    ],
                ));
            }
        }
        let (n1, n2) = (a.len() as f64, b.len() as f64);
        let (v1, v2) = (variance(a), variance(b));
        let diff = mean(a) - mean(b);
        let pooled = ((n1 - 1.0) * v1 + (n2 - 1.0) * v2) / (n1 + n2 - 2.0);
        let se_eq = (pooled * (1.0 / n1 + 1.0 / n2)).sqrt();
        let (q1, q2) = (v1 / n1, v2 / n2);
        let se_uneq = (q1 + q2).sqrt();
        let df_w = (q1 + q2) * (q1 + q2) / (q1 * q1 / (n1 - 1.0) + q2 * q2 / (n2 - 1.0));
        tests.push(IndependentRow {
            variable: c.name.clone(),
            group_statistics: [stats(g.labels[0].clone(), a), stats(g.labels[1].clone(), b)],
            levene: levene(&parts, mean),
            equal_variances: t_row(diff, se_eq, n1 + n2 - 2.0, ctx.alpha),
            unequal_variances: t_row(diff, se_uneq, df_w, ctx.alpha),
            cohen_d: diff / pooled.sqrt(),
        });
    }
    Ok(IndependentResult {
        group: g.name.clone(),
        groups: [g.labels[0].clone(), g.labels[1].clone()],
        tests,
        notes,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct PairedResult {
    pub tests: Vec<PairedRow>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PairedRow {
    pub first: GroupStats,
    pub second: GroupStats,
    pub n: usize,
    /// Pearson r between the two and its significance.
    pub correlation: f64,
    pub correlation_sig: f64,
    /// The differences first − second.
    pub mean: f64,
    pub sd: f64,
    pub se_mean: f64,
    #[serde(flatten)]
    pub test: TRow,
    pub cohen_d: f64,
}

pub fn paired_t(
    ctx: &Context,
    table: &Table,
    pairs: &[[String; 2]],
) -> Result<PairedResult, Error> {
    if pairs.is_empty() {
        return Err(Error::new(codes::NO_VARIABLES, &["paired_t"]));
    }
    let mut notes = Vec::new();
    let mut tests = Vec::new();
    for [p, q] in pairs {
        let cols = read_numeric(ctx, table, &[p.clone(), q.clone()], &mut notes)?;
        let rows = complete_rows(&[cols[0].values.as_slice(), cols[1].values.as_slice()]);
        let a = pick(&cols[0].values, &rows);
        let b = pick(&cols[1].values, &rows);
        let n = rows.len();
        if n < 2 {
            return Err(Error::new(
                codes::TOO_FEW_CASES,
                &[
                    &format!("{} - {}", cols[0].name, cols[1].name),
                    &n.to_string(),
                    "2",
                ],
            ));
        }
        let d: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x - y).collect();
        let ds = stats(String::new(), &d);
        let r = pearson(&a, &b);
        tests.push(PairedRow {
            first: stats(cols[0].name.clone(), &a),
            second: stats(cols[1].name.clone(), &b),
            n,
            correlation: r,
            correlation_sig: r_sig(r, n),
            mean: ds.mean,
            sd: ds.sd,
            se_mean: ds.se_mean,
            test: t_row(ds.mean, ds.se_mean, (n - 1) as f64, ctx.alpha),
            cohen_d: ds.mean / ds.sd,
        });
    }
    Ok(PairedResult { tests, notes })
}

#[derive(Clone, Debug, Serialize)]
pub struct AnovaResult {
    pub group: String,
    pub tests: Vec<AnovaRow>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct GroupDescriptives {
    pub group: String,
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
    pub se: f64,
    pub ci_lower: f64,
    pub ci_upper: f64,
    pub minimum: f64,
    pub maximum: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct AnovaRow {
    pub variable: String,
    /// One row per group, then the total.
    pub descriptives: Vec<GroupDescriptives>,
    pub levene: Levene,
    /// Levene's test based on the median (Brown–Forsythe; car's default).
    pub levene_median: Levene,
    pub between_ss: f64,
    pub between_df: usize,
    pub between_ms: f64,
    pub within_ss: f64,
    pub within_df: usize,
    pub within_ms: f64,
    pub total_ss: f64,
    pub total_df: usize,
    pub f: f64,
    pub sig: f64,
    /// Between SS over total SS.
    pub eta_squared: f64,
    /// Tukey HSD: every ordered pair of groups, as SPSS lists them.
    pub tukey: Vec<TukeyRow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TukeyRow {
    pub group_i: String,
    pub group_j: String,
    pub mean_difference: f64,
    pub se: f64,
    pub sig: f64,
    pub ci_lower: f64,
    pub ci_upper: f64,
}

fn describe_group(group: String, x: &[f64], alpha: f64) -> GroupDescriptives {
    let s = stats(group, x);
    let q = if x.len() > 1 {
        t_quantile(1.0 - alpha / 2.0, (x.len() - 1) as f64)
    } else {
        f64::NAN
    };
    let (lo, hi) = x
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
            (a.min(*v), b.max(*v))
        });
    GroupDescriptives {
        group: s.group,
        n: s.n,
        mean: s.mean,
        sd: s.sd,
        se: s.se_mean,
        ci_lower: s.mean - q * s.se_mean,
        ci_upper: s.mean + q * s.se_mean,
        minimum: lo,
        maximum: hi,
    }
}

pub fn anova(
    ctx: &Context,
    table: &Table,
    variables: &[String],
    group: &str,
    tukey: bool,
) -> Result<AnovaResult, Error> {
    need(variables, "anova")?;
    let mut notes = Vec::new();
    let g = Groups::read(ctx, table, group, None)?;
    let cols = read_numeric(ctx, table, variables, &mut notes)?;
    let mut tests = Vec::new();
    for c in &cols {
        let all_parts = g.split(&c.values);
        // Groups without cases on this variable are left out.
        let (labels, parts): (Vec<String>, Vec<Vec<f64>>) = g
            .labels
            .iter()
            .cloned()
            .zip(all_parts)
            .filter(|(_, p)| !p.is_empty())
            .unzip();
        let k = parts.len();
        if k < 2 {
            return Err(Error::new(codes::MIN_GROUPS, &[&g.name, &k.to_string()]));
        }
        for (l, p) in labels.iter().zip(&parts) {
            if p.len() == 1 {
                notes.push(Note::new(codes::SINGLE_CASE_GROUP, &[l]));
            }
        }
        let all: Vec<f64> = parts.iter().flatten().copied().collect();
        let n = all.len();
        if n <= k {
            return Err(Error::new(
                codes::TOO_FEW_CASES,
                &[&c.name, &n.to_string(), &(k + 1).to_string()],
            ));
        }
        let mut descriptives: Vec<GroupDescriptives> = labels
            .iter()
            .zip(&parts)
            .map(|(l, p)| describe_group(l.clone(), p, ctx.alpha))
            .collect();
        descriptives.push(describe_group("Total".to_owned(), &all, ctx.alpha));
        let gm = mean(&all);
        let total_ss: f64 = all.iter().map(|v| (v - gm) * (v - gm)).sum();
        let within_ss: f64 = parts
            .iter()
            .map(|p| {
                let m = mean(p);
                p.iter().map(|v| (v - m) * (v - m)).sum::<f64>()
            })
            .sum();
        let between_ss: f64 = parts
            .iter()
            .map(|p| {
                let m = mean(p);
                p.len() as f64 * (m - gm) * (m - gm)
            })
            .sum();
        let (df_b, df_w) = (k - 1, n - k);
        let ms_b = between_ss / df_b as f64;
        let ms_w = within_ss / df_w as f64;
        let f = ms_b / ms_w;
        let mut rows = Vec::new();
        if tukey {
            let qcrit = qtukey(1.0 - ctx.alpha, k as f64, df_w as f64);
            for i in 0..k {
                for j in 0..k {
                    if i == j {
                        continue;
                    }
                    let (ni, nj) = (parts[i].len() as f64, parts[j].len() as f64);
                    let diff = mean(&parts[i]) - mean(&parts[j]);
                    let se = (ms_w * (1.0 / ni + 1.0 / nj)).sqrt();
                    let q = diff.abs() / (se / std::f64::consts::SQRT_2);
                    let half = qcrit * se / std::f64::consts::SQRT_2;
                    rows.push(TukeyRow {
                        group_i: labels[i].clone(),
                        group_j: labels[j].clone(),
                        mean_difference: diff,
                        se,
                        sig: (1.0 - ptukey(q, k as f64, df_w as f64)).clamp(0.0, 1.0),
                        ci_lower: diff - half,
                        ci_upper: diff + half,
                    });
                }
            }
        }
        tests.push(AnovaRow {
            variable: c.name.clone(),
            descriptives,
            levene: levene(&parts, mean),
            levene_median: levene(&parts, median),
            between_ss,
            between_df: df_b,
            between_ms: ms_b,
            within_ss,
            within_df: df_w,
            within_ms: ms_w,
            total_ss,
            total_df: n - 1,
            f,
            sig: f_upper(f, df_b as f64, df_w as f64),
            eta_squared: between_ss / total_ss,
            tukey: rows,
        });
    }
    Ok(AnovaResult {
        group: g.name,
        tests,
        notes,
    })
}
