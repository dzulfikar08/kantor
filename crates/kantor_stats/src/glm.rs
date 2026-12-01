//! Factorial ANOVA (SPSS UNIANOVA, Type III sums of squares) and one-way
//! repeated-measures ANOVA (SPSS GLM with WSFACTOR).
//!
//! - Factorial: two or three between-subjects factors, full factorial.
//!   Tests of Between-Subjects Effects with Type III sums of squares
//!   (effect coding; every cell must have cases), partial eta squared,
//!   R², descriptive statistics per cell, Levene's test across the cells
//!   (based on the mean and on the median), Tukey HSD for factors with
//!   three or more levels (observed marginal means, the model's error
//!   mean square, as SPSS's Post Hoc Tests) and the cell means of a
//!   profile plot.
//! - Repeated measures: one within-subjects factor whose levels are
//!   columns. Multivariate tests, Mauchly's test of sphericity with SPSS's
//!   chi-square approximation, the Greenhouse–Geisser, Huynh–Feldt (1976)
//!   and lower-bound corrections, polynomial within-subjects contrasts,
//!   the between-subjects intercept, and Bonferroni pairwise comparisons.

use serde::Serialize;

use crate::compare::{Levene, TukeyRow, levene};
use crate::data::{Context, Table};
use crate::dist::{chi2_cdf, f_upper, ptukey, qtukey, t_quantile, t_two_tailed};
use crate::groups::Groups;
use crate::linalg::{determinant, invert, least_squares};
use crate::messages::{Error, Note, codes};
use crate::util::{complete_rows, mean, median, pick, read_numeric, sd};

#[derive(Clone, Debug, Serialize)]
pub struct FactorialResult {
    pub dependent: String,
    pub factors: Vec<String>,
    /// Each factor's levels (labels), in SPSS's order.
    pub levels: Vec<Vec<String>>,
    pub n: usize,
    /// Descriptive Statistics: cells and totals, nested as SPSS prints
    /// them (the last factor varies fastest; `Total` rows after each).
    pub descriptives: Vec<CellStats>,
    pub levene: Levene,
    pub levene_median: Levene,
    /// Corrected Model, Intercept, the effects, Error, Total, Corrected
    /// Total.
    pub effects: Vec<EffectRow>,
    pub r_square: f64,
    pub adjusted_r_square: f64,
    /// Tukey HSD per factor with three or more levels.
    pub post_hoc: Vec<PostHoc>,
    /// The first two factors' cell means (rows: the first factor's
    /// levels, columns: the second's), for the profile plot.
    pub profile: Option<Vec<Vec<f64>>>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CellStats {
    /// One level per factor, `Total` where summed over.
    pub levels: Vec<String>,
    pub mean: f64,
    pub sd: f64,
    pub n: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct EffectRow {
    pub source: String,
    pub ss: f64,
    pub df: usize,
    /// Null for Error's totals.
    pub ms: f64,
    pub f: f64,
    pub sig: f64,
    pub partial_eta_squared: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PostHoc {
    pub factor: String,
    pub rows: Vec<TukeyRow>,
}

/// Effect-coded columns of a factor with `levels` levels.
fn effect_columns(of: &[usize], levels: usize) -> Vec<Vec<f64>> {
    (0..levels - 1)
        .map(|l| {
            of.iter()
                .map(|&g| {
                    if g == l {
                        1.0
                    } else if g == levels - 1 {
                        -1.0
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect()
}

/// Every non-empty subset of the factors, by order then position (A, B,
/// A * B; A, B, C, A * B, A * C, B * C, A * B * C).
fn terms(k: usize) -> Vec<Vec<usize>> {
    let mut t: Vec<Vec<usize>> = (1..(1usize << k))
        .map(|mask| (0..k).filter(|i| mask & (1 << i) != 0).collect())
        .collect();
    t.sort_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b)));
    t
}

fn row(
    source: impl Into<String>,
    ss: f64,
    df: usize,
    mse: f64,
    df_e: usize,
    sse: f64,
) -> EffectRow {
    let ms = ss / df as f64;
    let f = ms / mse;
    EffectRow {
        source: source.into(),
        ss,
        df,
        ms,
        f,
        sig: f_upper(f, df as f64, df_e as f64),
        partial_eta_squared: ss / (ss + sse),
    }
}

pub fn factorial(
    ctx: &Context,
    table: &Table,
    dependent: &str,
    factors: &[String],
    tukey: bool,
) -> Result<FactorialResult, Error> {
    if factors.is_empty() || factors.len() > 3 {
        return Err(Error::new(
            codes::INVALID_SPEC,
            &["factorial ANOVA takes one to three factors"],
        ));
    }
    let mut notes = Vec::new();
    let ycol = read_numeric(ctx, table, &[dependent.to_owned()], &mut notes)?.remove(0);
    let groups: Vec<Groups> = factors
        .iter()
        .map(|f| Groups::read(ctx, table, f, None))
        .collect::<Result<_, _>>()?;
    let rows: Vec<usize> = (0..table.rows())
        .filter(|&i| {
            ycol.values[i].is_finite()
                && groups
                    .iter()
                    .all(|g| matches!(g.of_row.get(i), Some(Some(_))))
        })
        .collect();
    // Levels that have cases.
    let k = groups.len();
    let mut levels: Vec<Vec<usize>> = Vec::new();
    for g in &groups {
        let mut used: Vec<usize> = rows.iter().filter_map(|&i| g.of_row[i]).collect();
        used.sort_unstable();
        used.dedup();
        if used.len() < 2 {
            return Err(Error::new(
                codes::MIN_GROUPS,
                &[&g.name, &used.len().to_string()],
            ));
        }
        levels.push(used);
    }
    let of: Vec<Vec<usize>> = (0..k)
        .map(|f| {
            rows.iter()
                .map(|&i| {
                    let g = groups[f].of_row[i].unwrap_or(0);
                    levels[f].iter().position(|&l| l == g).unwrap_or(0)
                })
                .collect()
        })
        .collect();
    let y = pick(&ycol.values, &rows);
    let n = y.len();
    let sizes: Vec<usize> = levels.iter().map(Vec::len).collect();
    let cells: usize = sizes.iter().product();
    let cell_of = |r: usize| -> usize {
        let mut c = 0;
        for f in 0..k {
            c = c * sizes[f] + of[f][r];
        }
        c
    };
    let mut parts: Vec<Vec<f64>> = vec![Vec::new(); cells];
    for r in 0..n {
        parts[cell_of(r)].push(y[r]);
    }
    if parts.iter().any(Vec::is_empty) {
        return Err(Error::new(codes::EMPTY_CELL, &[]));
    }
    if n <= cells {
        return Err(Error::new(
            codes::TOO_FEW_CASES,
            &["factorial_anova", &n.to_string(), &(cells + 1).to_string()],
        ));
    }
    let labels: Vec<Vec<String>> = (0..k)
        .map(|f| {
            levels[f]
                .iter()
                .map(|&l| groups[f].labels[l].clone())
                .collect()
        })
        .collect();
    let names: Vec<String> = groups.iter().map(|g| g.name.clone()).collect();

    // Design: intercept, then each term's effect-coded columns.
    let main: Vec<Vec<Vec<f64>>> = (0..k).map(|f| effect_columns(&of[f], sizes[f])).collect();
    let mut x: Vec<Vec<f64>> = vec![vec![1.0; n]];
    let mut spans: Vec<(String, std::ops::Range<usize>)> = vec![("Intercept".to_owned(), 0..1)];
    for t in terms(k) {
        let start = x.len();
        // The products of one column per factor in the term.
        let mut cols: Vec<Vec<f64>> = vec![vec![1.0; n]];
        for &f in &t {
            let mut next = Vec::new();
            for c in &cols {
                for m in &main[f] {
                    next.push(c.iter().zip(m).map(|(a, b)| a * b).collect());
                }
            }
            cols = next;
        }
        x.extend(cols);
        let label = t
            .iter()
            .map(|&f| names[f].as_str())
            .collect::<Vec<_>>()
            .join(" * ");
        spans.push((label, start..x.len()));
    }
    let full = least_squares(&x, &y).ok_or_else(|| Error::new(codes::EMPTY_CELL, &[]))?;
    let sse = full.sse;
    let df_e = n - x.len();
    let mse = sse / df_e as f64;
    let ybar = mean(&y);
    let sst: f64 = y.iter().map(|v| (v - ybar) * (v - ybar)).sum();
    let total_raw: f64 = y.iter().map(|v| v * v).sum();
    let ss_model = sst - sse;
    let df_model = x.len() - 1;
    let mut effects = vec![row("Corrected Model", ss_model, df_model, mse, df_e, sse)];
    for (label, span) in &spans {
        let reduced: Vec<Vec<f64>> = x
            .iter()
            .enumerate()
            .filter(|(j, _)| !span.contains(j))
            .map(|(_, c)| c.clone())
            .collect();
        let ss = if reduced.is_empty() {
            total_raw - sse
        } else {
            least_squares(&reduced, &y).map_or(f64::NAN, |r| r.sse - sse)
        };
        effects.push(row(label.clone(), ss, span.len(), mse, df_e, sse));
    }
    effects.push(EffectRow {
        source: "Error".to_owned(),
        ss: sse,
        df: df_e,
        ms: mse,
        f: f64::NAN,
        sig: f64::NAN,
        partial_eta_squared: f64::NAN,
    });
    for (label, ss, df) in [("Total", total_raw, n), ("Corrected Total", sst, n - 1)] {
        effects.push(EffectRow {
            source: label.to_owned(),
            ss,
            df,
            ms: f64::NAN,
            f: f64::NAN,
            sig: f64::NAN,
            partial_eta_squared: f64::NAN,
        });
    }
    let r_square = ss_model / sst;
    let adjusted_r_square = 1.0 - (1.0 - r_square) * (n - 1) as f64 / df_e as f64;

    // Descriptives, nested: each combination of levels or Total.
    let mut descriptives = Vec::new();
    let combos: usize = sizes.iter().map(|s| s + 1).product();
    for c in 0..combos {
        // Mixed radix, the last factor fastest; index sizes[f] is Total.
        let mut idx = vec![0usize; k];
        let mut rest = c;
        for f in (0..k).rev() {
            idx[f] = rest % (sizes[f] + 1);
            rest /= sizes[f] + 1;
        }
        let vals: Vec<f64> = (0..n)
            .filter(|&r| (0..k).all(|f| idx[f] == sizes[f] || of[f][r] == idx[f]))
            .map(|r| y[r])
            .collect();
        descriptives.push(CellStats {
            levels: (0..k)
                .map(|f| {
                    if idx[f] == sizes[f] {
                        "Total".to_owned()
                    } else {
                        labels[f][idx[f]].clone()
                    }
                })
                .collect(),
            mean: mean(&vals),
            sd: sd(&vals),
            n: vals.len(),
        });
    }
    let mut post_hoc = Vec::new();
    if tukey {
        for f in 0..k {
            let m = sizes[f];
            if m < 3 {
                continue;
            }
            let groups_f: Vec<Vec<f64>> = (0..m)
                .map(|l| (0..n).filter(|&r| of[f][r] == l).map(|r| y[r]).collect())
                .collect();
            let alpha = ctx.alpha;
            let qcrit = qtukey(1.0 - alpha, m as f64, df_e as f64);
            let mut rows = Vec::new();
            for i in 0..m {
                for j in 0..m {
                    if i == j {
                        continue;
                    }
                    let (ni, nj) = (groups_f[i].len() as f64, groups_f[j].len() as f64);
                    let diff = mean(&groups_f[i]) - mean(&groups_f[j]);
                    let se = (mse * (1.0 / ni + 1.0 / nj)).sqrt();
                    let q = diff.abs() / (se / std::f64::consts::SQRT_2);
                    let half = qcrit * se / std::f64::consts::SQRT_2;
                    rows.push(TukeyRow {
                        group_i: labels[f][i].clone(),
                        group_j: labels[f][j].clone(),
                        mean_difference: diff,
                        se,
                        sig: (1.0 - ptukey(q, m as f64, df_e as f64)).clamp(0.0, 1.0),
                        ci_lower: diff - half,
                        ci_upper: diff + half,
                    });
                }
            }
            post_hoc.push(PostHoc {
                factor: names[f].clone(),
                rows,
            });
        }
    }
    let profile = (k >= 2).then(|| {
        (0..sizes[0])
            .map(|a| {
                (0..sizes[1])
                    .map(|b| {
                        let v: Vec<f64> = (0..n)
                            .filter(|&r| of[0][r] == a && of[1][r] == b)
                            .map(|r| y[r])
                            .collect();
                        mean(&v)
                    })
                    .collect()
            })
            .collect()
    });
    Ok(FactorialResult {
        dependent: ycol.name.clone(),
        factors: names,
        levels: labels,
        n,
        descriptives,
        levene: levene(&parts, mean),
        levene_median: levene(&parts, median),
        effects,
        r_square,
        adjusted_r_square,
        post_hoc,
        profile,
        notes,
    })
}

// ------------------------------------------------- repeated measures ----

#[derive(Clone, Debug, Serialize)]
pub struct RepeatedResult {
    /// The within-subjects factor's name.
    pub factor: String,
    /// Its levels: the columns measured.
    pub levels: Vec<String>,
    pub n: usize,
    pub descriptives: Vec<LevelStats>,
    /// Hotelling's T² as Pillai's trace, Wilks' lambda, Hotelling's trace
    /// and Roy's largest root (one within factor: all the same F).
    pub multivariate: Option<Vec<MultivariateRow>>,
    pub mauchly: Mauchly,
    /// The factor's and its error's rows: Sphericity Assumed,
    /// Greenhouse-Geisser, Huynh-Feldt, Lower-bound.
    pub within: Vec<WithinRow>,
    pub within_error: Vec<WithinRow>,
    /// Linear, Quadratic, … contrasts and their errors.
    pub contrasts: Vec<ContrastRow>,
    /// The between-subjects table: the intercept and the error.
    pub intercept: EffectRow,
    pub between_error: EffectRow,
    /// Bonferroni pairwise comparisons of every ordered pair of levels.
    pub pairwise: Vec<Pairwise>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LevelStats {
    pub level: String,
    pub mean: f64,
    pub sd: f64,
    pub n: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct MultivariateRow {
    pub test: &'static str,
    pub value: f64,
    pub f: f64,
    pub df1: f64,
    pub df2: f64,
    pub sig: f64,
    pub partial_eta_squared: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Mauchly {
    pub w: f64,
    pub chi_square: f64,
    pub df: usize,
    pub sig: f64,
    pub greenhouse_geisser: f64,
    pub huynh_feldt: f64,
    pub lower_bound: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct WithinRow {
    pub correction: &'static str,
    pub ss: f64,
    pub df: f64,
    pub ms: f64,
    pub f: f64,
    pub sig: f64,
    pub partial_eta_squared: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ContrastRow {
    pub contrast: String,
    pub ss: f64,
    pub error_ss: f64,
    pub df_error: usize,
    pub f: f64,
    pub sig: f64,
    pub partial_eta_squared: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Pairwise {
    pub level_i: String,
    pub level_j: String,
    pub mean_difference: f64,
    pub se: f64,
    pub sig: f64,
    pub ci_lower: f64,
    pub ci_upper: f64,
}

/// Orthonormal polynomial contrasts for k equally spaced levels (as R's
/// contr.poly): k × (k − 1), column-wise.
pub(crate) fn poly_contrasts(k: usize) -> Vec<Vec<f64>> {
    let x: Vec<f64> = (1..=k).map(|i| i as f64).collect();
    let mut basis: Vec<Vec<f64>> = vec![vec![1.0 / (k as f64).sqrt(); k]];
    for d in 1..k {
        let mut v: Vec<f64> = x.iter().map(|xi| xi.powi(d as i32)).collect();
        for b in &basis {
            let dot: f64 = v.iter().zip(b).map(|(a, c)| a * c).sum();
            for (vi, bi) in v.iter_mut().zip(b) {
                *vi -= dot * bi;
            }
        }
        // Twice, for rounding.
        for b in &basis {
            let dot: f64 = v.iter().zip(b).map(|(a, c)| a * c).sum();
            for (vi, bi) in v.iter_mut().zip(b) {
                *vi -= dot * bi;
            }
        }
        let norm = v.iter().map(|a| a * a).sum::<f64>().sqrt();
        basis.push(v.iter().map(|a| a / norm).collect());
    }
    basis.remove(0);
    basis
}

pub fn repeated(
    ctx: &Context,
    table: &Table,
    levels: &[String],
    factor: &str,
) -> Result<RepeatedResult, Error> {
    if levels.len() < 2 {
        return Err(Error::new(
            codes::INVALID_SPEC,
            &["repeated measures need at least two levels (columns)"],
        ));
    }
    let mut notes = Vec::new();
    let cols = read_numeric(ctx, table, levels, &mut notes)?;
    let refs: Vec<&[f64]> = cols.iter().map(|c| c.values.as_slice()).collect();
    let rows = complete_rows(&refs);
    let k = cols.len();
    let n = rows.len();
    let d = k - 1;
    if n < k + 1 {
        return Err(Error::new(
            codes::TOO_FEW_CASES,
            &["repeated_anova", &n.to_string(), &(k + 1).to_string()],
        ));
    }
    let y: Vec<Vec<f64>> = cols.iter().map(|c| pick(&c.values, &rows)).collect();
    let names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
    let means: Vec<f64> = y.iter().map(|c| mean(c)).collect();
    let gm = mean(&means);
    let subj: Vec<f64> = (0..n)
        .map(|i| (0..k).map(|j| y[j][i]).sum::<f64>() / k as f64)
        .collect();
    let descriptives = (0..k)
        .map(|j| LevelStats {
            level: names[j].clone(),
            mean: means[j],
            sd: sd(&y[j]),
            n,
        })
        .collect();
    let nf = n as f64;
    let ss_factor = nf * means.iter().map(|m| (m - gm) * (m - gm)).sum::<f64>();
    let mut ss_error = 0.0;
    for j in 0..k {
        for i in 0..n {
            let e = y[j][i] - means[j] - subj[i] + gm;
            ss_error += e * e;
        }
    }
    // Transformed variables: polynomial contrasts.
    let c = poly_contrasts(k);
    let z: Vec<Vec<f64>> = c
        .iter()
        .map(|cv| {
            (0..n)
                .map(|i| (0..k).map(|j| cv[j] * y[j][i]).sum())
                .collect()
        })
        .collect();
    let zbar: Vec<f64> = z.iter().map(|v| mean(v)).collect();
    let mut s = vec![0.0; d * d];
    for a in 0..d {
        for b in 0..d {
            s[a * d + b] = (0..n)
                .map(|i| (z[a][i] - zbar[a]) * (z[b][i] - zbar[b]))
                .sum();
        }
    }
    let tr: f64 = (0..d).map(|a| s[a * d + a]).sum();
    let tr2: f64 = (0..d)
        .map(|a| (0..d).map(|b| s[a * d + b] * s[b * d + a]).sum::<f64>())
        .sum();
    let df_r = nf - 1.0;
    let dfl = d as f64;
    let gg = tr * tr / (dfl * tr2);
    let hf = ((nf * dfl * gg - 2.0) / (dfl * df_r - dfl * dfl * gg)).min(1.0);
    let lb = 1.0 / dfl;
    let mauchly = if d >= 2 {
        let w = determinant(&s, d) / (tr / dfl).powi(d as i32);
        let m = dfl;
        let rho = 1.0 - (2.0 * m * m + m + 2.0) / (6.0 * m * df_r);
        let chi = -rho * df_r * w.ln();
        let f = d * (d + 1) / 2 - 1;
        let w2 =
            (m + 2.0) * (m - 1.0) * (m - 2.0) * (2.0 * m.powi(3) + 6.0 * m * m + 3.0 * m + 2.0)
                / (288.0 * m * m * df_r * df_r * rho * rho);
        let ff = f as f64;
        let sig = (1.0 - (chi2_cdf(chi, ff) + w2 * (chi2_cdf(chi, ff + 4.0) - chi2_cdf(chi, ff))))
            .max(0.0);
        Mauchly {
            w,
            chi_square: chi,
            df: f,
            sig,
            greenhouse_geisser: gg,
            huynh_feldt: hf,
            lower_bound: lb,
        }
    } else {
        Mauchly {
            w: 1.0,
            chi_square: 0.0,
            df: 0,
            sig: f64::NAN,
            greenhouse_geisser: 1.0,
            huynh_feldt: 1.0,
            lower_bound: 1.0,
        }
    };
    let df1 = dfl;
    let df2 = dfl * df_r;
    let f = (ss_factor / df1) / (ss_error / df2);
    let peta = ss_factor / (ss_factor + ss_error);
    let mut within = Vec::new();
    let mut within_error = Vec::new();
    for (label, eps) in [
        ("Sphericity Assumed", 1.0),
        ("Greenhouse-Geisser", mauchly.greenhouse_geisser),
        ("Huynh-Feldt", mauchly.huynh_feldt),
        ("Lower-bound", mauchly.lower_bound),
    ] {
        within.push(WithinRow {
            correction: label,
            ss: ss_factor,
            df: df1 * eps,
            ms: ss_factor / (df1 * eps),
            f,
            sig: f_upper(f, df1 * eps, df2 * eps),
            partial_eta_squared: peta,
        });
        within_error.push(WithinRow {
            correction: label,
            ss: ss_error,
            df: df2 * eps,
            ms: ss_error / (df2 * eps),
            f: f64::NAN,
            sig: f64::NAN,
            partial_eta_squared: f64::NAN,
        });
    }
    const ORDERS: [&str; 3] = ["Linear", "Quadratic", "Cubic"];
    let contrasts = (0..d)
        .map(|a| {
            let ss = nf * zbar[a] * zbar[a];
            let err = s[a * d + a];
            let f = ss / (err / df_r);
            ContrastRow {
                contrast: ORDERS
                    .get(a)
                    .map(|s| (*s).to_owned())
                    .unwrap_or_else(|| format!("Order {}", a + 1)),
                ss,
                error_ss: err,
                df_error: n - 1,
                f,
                sig: f_upper(f, 1.0, df_r),
                partial_eta_squared: ss / (ss + err),
            }
        })
        .collect();
    // Multivariate: Hotelling's T² on the contrasts.
    let multivariate = (n > d).then(|| {
        let cov: Vec<f64> = s.iter().map(|v| v / df_r).collect();
        let inv = invert(&cov, d)?;
        let t2 = nf
            * (0..d)
                .map(|a| {
                    (0..d)
                        .map(|b| zbar[a] * inv[a * d + b] * zbar[b])
                        .sum::<f64>()
                })
                .sum::<f64>();
        let lam = t2 / df_r;
        let fm = (nf - dfl) / (dfl * df_r) * t2;
        let (d1, d2) = (dfl, nf - dfl);
        let sig = f_upper(fm, d1, d2);
        let pillai = lam / (1.0 + lam);
        Some(
            [
                ("Pillai's Trace", pillai),
                ("Wilks' Lambda", 1.0 / (1.0 + lam)),
                ("Hotelling's Trace", lam),
                ("Roy's Largest Root", lam),
            ]
            .into_iter()
            .map(|(test, value)| MultivariateRow {
                test,
                value,
                f: fm,
                df1: d1,
                df2: d2,
                sig,
                partial_eta_squared: pillai,
            })
            .collect(),
        )
    });
    let multivariate = multivariate.flatten();
    let kf = k as f64;
    let ss_int = nf * kf * gm * gm;
    let ss_subj = kf * subj.iter().map(|v| (v - gm) * (v - gm)).sum::<f64>();
    let ms_subj = ss_subj / df_r;
    let f_int = ss_int / ms_subj;
    let intercept = EffectRow {
        source: "Intercept".to_owned(),
        ss: ss_int,
        df: 1,
        ms: ss_int,
        f: f_int,
        sig: f_upper(f_int, 1.0, df_r),
        partial_eta_squared: ss_int / (ss_int + ss_subj),
    };
    let between_error = EffectRow {
        source: "Error".to_owned(),
        ss: ss_subj,
        df: n - 1,
        ms: ms_subj,
        f: f64::NAN,
        sig: f64::NAN,
        partial_eta_squared: f64::NAN,
    };
    let pairs = (k * (k - 1) / 2) as f64;
    let tq = t_quantile(1.0 - ctx.alpha / (2.0 * pairs), df_r);
    let mut pairwise = Vec::new();
    for i in 0..k {
        for j in 0..k {
            if i == j {
                continue;
            }
            let diff: Vec<f64> = (0..n).map(|r| y[i][r] - y[j][r]).collect();
            let md = mean(&diff);
            let se = sd(&diff) / nf.sqrt();
            pairwise.push(Pairwise {
                level_i: names[i].clone(),
                level_j: names[j].clone(),
                mean_difference: md,
                se,
                sig: (t_two_tailed(md / se, df_r) * pairs).min(1.0),
                ci_lower: md - tq * se,
                ci_upper: md + tq * se,
            });
        }
    }
    let factor = if factor.trim().is_empty() {
        "factor1".to_owned()
    } else {
        factor.trim().to_owned()
    };
    Ok(RepeatedResult {
        factor,
        levels: names,
        n,
        descriptives,
        multivariate,
        mauchly,
        within,
        within_error,
        contrasts,
        intercept,
        between_error,
        pairwise,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polynomial_contrasts_are_orthonormal() {
        let c = poly_contrasts(4);
        assert_eq!(c.len(), 3);
        for a in 0..3 {
            assert!(c[a].iter().sum::<f64>().abs() < 1e-12);
            for b in 0..3 {
                let dot: f64 = c[a].iter().zip(&c[b]).map(|(x, y)| x * y).sum();
                assert!((dot - f64::from(u8::from(a == b))).abs() < 1e-12);
            }
        }
        // R: contr.poly(4)[, 1]
        assert!((c[0][0] + 0.670_820_393_249_936_9).abs() < 1e-12);
        assert_eq!(terms(3).len(), 7);
        assert_eq!(terms(2), vec![vec![0], vec![1], vec![0, 1]]);
    }
}
