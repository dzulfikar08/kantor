//! Descriptives (SPSS DESCRIPTIVES / FREQUENCIES statistics) and frequency
//! tables.

use serde::Serialize;

use crate::data::{Context, Table, sort_keys};
use crate::messages::{Error, Note};
use crate::util::{complete_rows, mean, median, need, read_numeric, valid};

#[derive(Clone, Debug, Serialize)]
pub struct DescriptivesResult {
    pub variables: Vec<DescriptiveRow>,
    /// Cases with a value in every variable ("Valid N (listwise)").
    pub valid_n_listwise: usize,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DescriptiveRow {
    pub variable: String,
    pub n: usize,
    pub missing: usize,
    pub minimum: f64,
    pub maximum: f64,
    pub range: f64,
    pub sum: f64,
    pub mean: f64,
    pub se_mean: f64,
    pub median: f64,
    pub sd: f64,
    pub variance: f64,
    /// G1 = n Σ(x − m)³ / ((n − 1)(n − 2) s³), as SPSS (needs n ≥ 3).
    pub skewness: f64,
    pub se_skewness: f64,
    /// G2, as SPSS (needs n ≥ 4).
    pub kurtosis: f64,
    pub se_kurtosis: f64,
}

/// Skewness, its SE, kurtosis and its SE as SPSS computes them.
pub(crate) fn moments(x: &[f64]) -> (f64, f64, f64, f64) {
    let n = x.len() as f64;
    let m = mean(x);
    let (mut m2, mut m3, mut m4) = (0.0, 0.0, 0.0);
    for v in x {
        let d = v - m;
        m2 += d * d;
        m3 += d * d * d;
        m4 += d * d * d * d;
    }
    let s2 = m2 / (n - 1.0);
    let s = s2.sqrt();
    let (mut skew, mut se_skew, mut kurt, mut se_kurt) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    if n >= 3.0 && s > 0.0 {
        skew = n * m3 / ((n - 1.0) * (n - 2.0) * s2 * s);
    }
    if n >= 3.0 {
        se_skew = (6.0 * n * (n - 1.0) / ((n - 2.0) * (n + 1.0) * (n + 3.0))).sqrt();
    }
    if n >= 4.0 && s > 0.0 {
        kurt = n * (n + 1.0) * m4 / ((n - 1.0) * (n - 2.0) * (n - 3.0) * s2 * s2)
            - 3.0 * (n - 1.0) * (n - 1.0) / ((n - 2.0) * (n - 3.0));
    }
    if n >= 4.0 {
        se_kurt = (4.0 * (n * n - 1.0) * se_skew * se_skew / ((n - 3.0) * (n + 5.0))).sqrt();
    }
    (skew, se_skew, kurt, se_kurt)
}

pub fn descriptives(
    ctx: &Context,
    table: &Table,
    variables: &[String],
) -> Result<DescriptivesResult, Error> {
    need(variables, "descriptives")?;
    let mut notes = Vec::new();
    let cols = read_numeric(ctx, table, variables, &mut notes)?;
    let mut rows = Vec::new();
    for c in &cols {
        let x = valid(&c.values);
        let n = x.len();
        let nf = n as f64;
        let (minimum, maximum) = x
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(*v), b.max(*v))
            });
        let (minimum, maximum) = if n == 0 {
            (f64::NAN, f64::NAN)
        } else {
            (minimum, maximum)
        };
        let m = mean(&x);
        let variance = crate::util::variance(&x);
        let sd = variance.sqrt();
        let (skewness, se_skewness, kurtosis, se_kurtosis) = moments(&x);
        rows.push(DescriptiveRow {
            variable: c.name.clone(),
            n,
            missing: c.values.len() - n,
            minimum,
            maximum,
            range: maximum - minimum,
            sum: x.iter().sum(),
            mean: m,
            se_mean: sd / nf.sqrt(),
            median: median(&x),
            sd,
            variance,
            skewness,
            se_skewness,
            kurtosis,
            se_kurtosis,
        });
    }
    let refs: Vec<&[f64]> = cols.iter().map(|c| c.values.as_slice()).collect();
    Ok(DescriptivesResult {
        variables: rows,
        valid_n_listwise: complete_rows(&refs).len(),
        notes,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct FrequenciesResult {
    pub tables: Vec<FrequencyTable>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FrequencyTable {
    pub variable: String,
    pub rows: Vec<FrequencyRow>,
    pub valid: usize,
    pub missing: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct FrequencyRow {
    /// The value as written in the data (`1`, `Laki-laki`).
    pub value: String,
    /// Its value label, when the spec gives one; else the value.
    pub label: String,
    pub frequency: usize,
    /// Of all cases, missing ones included.
    pub percent: f64,
    /// Of the valid cases.
    pub valid_percent: f64,
    pub cumulative_percent: f64,
}

pub fn frequencies(
    ctx: &Context,
    table: &Table,
    variables: &[String],
) -> Result<FrequenciesResult, Error> {
    need(variables, "frequencies")?;
    let mut tables = Vec::new();
    for v in variables {
        let (name, keys) = ctx.categories(table, v)?;
        let total = keys.len();
        let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
        for k in keys.iter().flatten() {
            *counts.entry(k.clone()).or_default() += 1;
        }
        let valid: usize = counts.values().sum();
        let mut order: Vec<String> = counts.keys().cloned().collect();
        sort_keys(&mut order);
        let mut cum = 0usize;
        let rows = order
            .into_iter()
            .map(|k| {
                let f = counts[&k];
                cum += f;
                FrequencyRow {
                    label: ctx.label(&name, &k),
                    value: k,
                    frequency: f,
                    percent: 100.0 * f as f64 / total as f64,
                    valid_percent: 100.0 * f as f64 / valid as f64,
                    cumulative_percent: 100.0 * cum as f64 / valid as f64,
                }
            })
            .collect();
        tables.push(FrequencyTable {
            variable: name,
            rows,
            valid,
            missing: total - valid,
            total,
        });
    }
    Ok(FrequenciesResult {
        tables,
        notes: Vec::new(),
    })
}
