//! Questionnaire item validity (item–total correlations against the
//! r table) and reliability (Cronbach's alpha with SPSS RELIABILITY's
//! Item-Total Statistics). Both delete cases listwise over the items, as
//! SPSS RELIABILITY does and as a computed total (X1 + … + Xk) is missing
//! whenever an item is.

use serde::{Deserialize, Serialize};

use crate::data::{Context, Table};
use crate::dist::t_quantile;
use crate::linalg::{correlations, inverse};
use crate::messages::{Error, Note, codes};
use crate::util::{complete_rows, mean, need, pearson, pick, r_sig, read_numeric, variance};

/// Which correlation decides validity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Criterion {
    /// Pearson r of the item with the total score (SPSS Correlations with
    /// a TOTAL variable), the usual Indonesian practice.
    #[default]
    Pearson,
    /// The corrected item–total correlation (item vs. the total of the
    /// other items), as in SPSS's Item-Total Statistics.
    Corrected,
}

#[derive(Clone, Debug, Serialize)]
pub struct ValidityResult {
    /// Cases used (listwise over the items).
    pub n: usize,
    /// n − 2.
    pub df: usize,
    /// The significance level of the r table (two-tailed).
    pub alpha: f64,
    /// The critical r ("r tabel"): t / √(df + t²), t the two-tailed t
    /// quantile with n − 2 df.
    pub r_table: f64,
    pub criterion: Criterion,
    pub items: Vec<ValidityRow>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ValidityRow {
    pub item: String,
    /// Pearson r with the total score ("r hitung").
    pub r: f64,
    /// Two-tailed significance of r.
    pub sig: f64,
    pub corrected_r: f64,
    /// The chosen correlation is above the r table (equivalently, positive
    /// and significant two-tailed at `alpha`).
    pub valid: bool,
}

/// The critical Pearson r for `n` cases at two-tailed level `alpha`.
pub fn r_table(n: usize, alpha: f64) -> f64 {
    if n < 3 {
        return f64::NAN;
    }
    let df = (n - 2) as f64;
    let t = t_quantile(1.0 - alpha / 2.0, df);
    t / (df + t * t).sqrt()
}

/// The items' complete cases as columns.
fn item_matrix(
    ctx: &Context,
    table: &Table,
    items: &[String],
    what: &str,
    notes: &mut Vec<Note>,
) -> Result<(Vec<String>, Vec<Vec<f64>>), Error> {
    need(items, what)?;
    if items.len() < 2 {
        return Err(Error::new(
            codes::INVALID_SPEC,
            &["give at least two items"],
        ));
    }
    let cols = read_numeric(ctx, table, items, notes)?;
    let refs: Vec<&[f64]> = cols.iter().map(|c| c.values.as_slice()).collect();
    let rows = complete_rows(&refs);
    if rows.len() < 3 {
        return Err(Error::new(
            codes::TOO_FEW_CASES,
            &[what, &rows.len().to_string(), "3"],
        ));
    }
    let names = cols.iter().map(|c| c.name.clone()).collect();
    let x = cols.iter().map(|c| pick(&c.values, &rows)).collect();
    Ok((names, x))
}

pub fn validity(
    ctx: &Context,
    table: &Table,
    items: &[String],
    criterion: Criterion,
) -> Result<ValidityResult, Error> {
    let mut notes = Vec::new();
    let (names, x) = item_matrix(ctx, table, items, "validity", &mut notes)?;
    let n = x[0].len();
    let total: Vec<f64> = (0..n).map(|i| x.iter().map(|c| c[i]).sum()).collect();
    let rt = r_table(n, ctx.alpha);
    let rows = names
        .iter()
        .zip(&x)
        .map(|(name, c)| {
            if variance(c) <= 0.0 {
                notes.push(Note::new(codes::CONSTANT, &[name]));
            }
            let r = pearson(c, &total);
            let rest: Vec<f64> = total.iter().zip(c).map(|(t, v)| t - v).collect();
            let corrected_r = pearson(c, &rest);
            let chosen = match criterion {
                Criterion::Pearson => r,
                Criterion::Corrected => corrected_r,
            };
            ValidityRow {
                item: name.clone(),
                r,
                sig: r_sig(r, n),
                corrected_r,
                valid: chosen > rt,
            }
        })
        .collect();
    Ok(ValidityResult {
        n,
        df: n - 2,
        alpha: ctx.alpha,
        r_table: rt,
        criterion,
        items: rows,
        notes,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct ReliabilityResult {
    /// Cases used (listwise over the items).
    pub n: usize,
    /// Cases left out for a missing item.
    pub excluded: usize,
    pub items_count: usize,
    pub alpha: f64,
    /// Alpha based on standardized items: k r̄ / (1 + (k − 1) r̄).
    pub alpha_standardized: f64,
    /// The mean inter-item correlation r̄.
    pub mean_inter_item_r: f64,
    pub item_statistics: Vec<ItemStatistics>,
    pub item_total: Vec<ItemTotal>,
    pub scale: ScaleStatistics,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ItemStatistics {
    pub item: String,
    pub mean: f64,
    pub sd: f64,
    pub n: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct ItemTotal {
    pub item: String,
    pub scale_mean_if_deleted: f64,
    pub scale_variance_if_deleted: f64,
    pub corrected_item_total_r: f64,
    /// R² of the item on the other items (null when they are collinear).
    pub squared_multiple_r: f64,
    pub alpha_if_deleted: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScaleStatistics {
    pub mean: f64,
    pub variance: f64,
    pub sd: f64,
    pub items: usize,
}

/// Cronbach's alpha of columns.
fn alpha_of(x: &[&Vec<f64>]) -> f64 {
    let k = x.len() as f64;
    if k < 2.0 {
        return f64::NAN;
    }
    let n = x[0].len();
    let item_var: f64 = x.iter().map(|c| variance(c)).sum();
    let total: Vec<f64> = (0..n).map(|i| x.iter().map(|c| c[i]).sum()).collect();
    let tv = variance(&total);
    if tv <= 0.0 {
        return f64::NAN;
    }
    k / (k - 1.0) * (1.0 - item_var / tv)
}

pub fn reliability(
    ctx: &Context,
    table: &Table,
    items: &[String],
) -> Result<ReliabilityResult, Error> {
    let mut notes = Vec::new();
    let (names, x) = item_matrix(ctx, table, items, "reliability", &mut notes)?;
    let n = x[0].len();
    let k = x.len();
    for (name, c) in names.iter().zip(&x) {
        if variance(c) <= 0.0 {
            notes.push(Note::new(codes::CONSTANT, &[name]));
        }
    }
    let all: Vec<&Vec<f64>> = x.iter().collect();
    let alpha = alpha_of(&all);
    let (r, _) = correlations(&x);
    let mut sum_r = 0.0;
    for i in 0..k {
        for j in 0..k {
            if i != j {
                sum_r += r.get(i, j);
            }
        }
    }
    let rbar = sum_r / (k * (k - 1)) as f64;
    let kf = k as f64;
    let alpha_std = kf * rbar / (1.0 + (kf - 1.0) * rbar);
    let inv = inverse(&r, 1e-10);
    let total: Vec<f64> = (0..n).map(|i| x.iter().map(|c| c[i]).sum()).collect();
    let item_statistics = names
        .iter()
        .zip(&x)
        .map(|(name, c)| ItemStatistics {
            item: name.clone(),
            mean: mean(c),
            sd: variance(c).sqrt(),
            n,
        })
        .collect();
    let item_total = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let rest: Vec<f64> = total.iter().zip(&x[i]).map(|(t, v)| t - v).collect();
            let others: Vec<&Vec<f64>> = x
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, c)| c)
                .collect();
            let smc = inv
                .as_ref()
                .map(|m| 1.0 - 1.0 / m.get(i, i))
                .unwrap_or(f64::NAN);
            ItemTotal {
                item: name.clone(),
                scale_mean_if_deleted: mean(&rest),
                scale_variance_if_deleted: variance(&rest),
                corrected_item_total_r: pearson(&x[i], &rest),
                squared_multiple_r: smc,
                alpha_if_deleted: alpha_of(&others),
            }
        })
        .collect();
    if alpha < 0.0 {
        notes.push(Note::new(codes::NEGATIVE_ALPHA, &[]));
    }
    let tv = variance(&total);
    Ok(ReliabilityResult {
        n,
        excluded: table.rows() - n,
        items_count: k,
        alpha,
        alpha_standardized: alpha_std,
        mean_inter_item_r: rbar,
        item_statistics,
        item_total,
        scale: ScaleStatistics {
            mean: mean(&total),
            variance: tv,
            sd: tv.sqrt(),
            items: k,
        },
        notes,
    })
}
