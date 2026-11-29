//! Small numeric helpers shared by the analyses.

use crate::data::{Context, Numeric, Table};
use crate::messages::{Error, Note, codes};

pub(crate) fn mean(x: &[f64]) -> f64 {
    if x.is_empty() {
        return f64::NAN;
    }
    // Two passes: the mean, then a correction for rounding.
    let n = x.len() as f64;
    let m = x.iter().sum::<f64>() / n;
    m + x.iter().map(|v| v - m).sum::<f64>() / n
}

/// Σ (x − mean)².
pub(crate) fn sum_sq(x: &[f64]) -> f64 {
    let m = mean(x);
    x.iter().map(|v| (v - m) * (v - m)).sum()
}

/// The sample variance (n − 1).
pub(crate) fn variance(x: &[f64]) -> f64 {
    if x.len() < 2 {
        return f64::NAN;
    }
    sum_sq(x) / (x.len() - 1) as f64
}

pub(crate) fn sd(x: &[f64]) -> f64 {
    variance(x).sqrt()
}

/// The median.
pub(crate) fn median(x: &[f64]) -> f64 {
    if x.is_empty() {
        return f64::NAN;
    }
    let mut v = x.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Pearson's r of two equally long slices.
pub(crate) fn pearson(x: &[f64], y: &[f64]) -> f64 {
    let (mx, my) = (mean(x), mean(y));
    let mut sxy = 0.0;
    let mut sxx = 0.0;
    let mut syy = 0.0;
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx) * (a - mx);
        syy += (b - my) * (b - my);
    }
    if sxx <= 0.0 || syy <= 0.0 {
        return f64::NAN;
    }
    (sxy / (sxx * syy).sqrt()).clamp(-1.0, 1.0)
}

/// The two-tailed significance of Pearson's r from n cases (t test, n − 2 df).
pub(crate) fn r_sig(r: f64, n: usize) -> f64 {
    if r.is_nan() || n < 3 {
        return f64::NAN;
    }
    if r.abs() >= 1.0 {
        return 0.0;
    }
    let df = (n - 2) as f64;
    crate::dist::t_two_tailed(r * (df / (1.0 - r * r)).sqrt(), df)
}

/// Mid-ranks (1-based; ties share their average rank) and Σ(t³ − t) over
/// tie groups.
pub(crate) fn ranks(x: &[f64]) -> (Vec<f64>, f64) {
    let mut idx: Vec<usize> = (0..x.len()).collect();
    idx.sort_by(|&a, &b| x[a].total_cmp(&x[b]));
    let mut r = vec![0.0; x.len()];
    let mut ties = 0.0;
    let mut i = 0;
    while i < idx.len() {
        let mut j = i;
        while j + 1 < idx.len() && x[idx[j + 1]] == x[idx[i]] {
            j += 1;
        }
        let avg = (i + j) as f64 / 2.0 + 1.0;
        for &k in &idx[i..=j] {
            r[k] = avg;
        }
        let t = (j - i + 1) as f64;
        ties += t * t * t - t;
        i = j + 1;
    }
    (r, ties)
}

/// Rows where every column has a value.
pub(crate) fn complete_rows(cols: &[&[f64]]) -> Vec<usize> {
    let n = cols.iter().map(|c| c.len()).min().unwrap_or(0);
    (0..n)
        .filter(|&i| cols.iter().all(|c| c[i].is_finite()))
        .collect()
}

/// `values` at `rows`.
pub(crate) fn pick(values: &[f64], rows: &[usize]) -> Vec<f64> {
    rows.iter().map(|&i| values[i]).collect()
}

/// The finite values.
pub(crate) fn valid(values: &[f64]) -> Vec<f64> {
    values.iter().copied().filter(|v| v.is_finite()).collect()
}

/// Read numeric columns, noting text read as missing.
pub(crate) fn read_numeric(
    ctx: &Context,
    table: &Table,
    names: &[String],
    notes: &mut Vec<Note>,
) -> Result<Vec<Numeric>, Error> {
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let col = ctx.numbers(table, name)?;
        if col.text > 0 {
            notes.push(Note::new(
                codes::TEXT_AS_MISSING,
                &[&col.name, &col.text.to_string()],
            ));
        }
        out.push(col);
    }
    Ok(out)
}

/// Fails with `no_variables` when `names` is empty.
pub(crate) fn need(names: &[String], analysis: &str) -> Result<(), Error> {
    if names.is_empty() {
        Err(Error::new(codes::NO_VARIABLES, &[analysis]))
    } else {
        Ok(())
    }
}

/// Short display of a number for messages.
pub(crate) fn short(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_owned();
    }
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_with_ties() {
        let (r, t) = ranks(&[3.0, 1.0, 3.0, 2.0, 3.0]);
        assert_eq!(r, vec![4.0, 1.0, 4.0, 2.0, 4.0]);
        assert_eq!(t, 24.0);
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
        assert!(
            (pearson(&[1.0, 2.0, 3.0], &[2.0, 4.0, 7.0]) - 0.993_399_267_798_783).abs() < 1e-12
        );
    }
}
