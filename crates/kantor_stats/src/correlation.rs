//! Pearson and Spearman correlation matrices with Sig. (2-tailed) and N
//! (SPSS CORRELATIONS and NONPAR CORR). Spearman's rho is Pearson's r of
//! mid-ranks; its significance uses the t approximation with n − 2 df, as
//! SPSS does.

use serde::{Deserialize, Serialize};

use crate::data::{Context, Table};
use crate::messages::{Error, Note};
use crate::util::{complete_rows, need, pearson, pick, r_sig, ranks, read_numeric};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    #[default]
    Pearson,
    Spearman,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Missing {
    /// Each pair uses the cases valid on both (SPSS's default).
    #[default]
    Pairwise,
    /// Only cases valid on every variable.
    Listwise,
}

#[derive(Clone, Debug, Serialize)]
pub struct CorrelationResult {
    pub method: Method,
    pub missing: Missing,
    pub variables: Vec<String>,
    /// r (or rho) for each pair; 1 on the diagonal.
    pub r: Vec<Vec<f64>>,
    /// Two-tailed significance (null on the diagonal).
    pub sig: Vec<Vec<f64>>,
    pub n: Vec<Vec<usize>>,
    pub notes: Vec<Note>,
}

pub fn correlation(
    ctx: &Context,
    table: &Table,
    variables: &[String],
    method: Method,
    missing: Missing,
) -> Result<CorrelationResult, Error> {
    need(variables, "correlation")?;
    let mut notes = Vec::new();
    let cols = read_numeric(ctx, table, variables, &mut notes)?;
    let p = cols.len();
    let all: Vec<&[f64]> = cols.iter().map(|c| c.values.as_slice()).collect();
    let listwise = complete_rows(&all);
    let mut r = vec![vec![f64::NAN; p]; p];
    let mut sig = vec![vec![f64::NAN; p]; p];
    let mut nn = vec![vec![0usize; p]; p];
    for i in 0..p {
        for j in i..p {
            let rows = match missing {
                Missing::Listwise => listwise.clone(),
                Missing::Pairwise => complete_rows(&[all[i], all[j]]),
            };
            let n = rows.len();
            nn[i][j] = n;
            nn[j][i] = n;
            if i == j {
                let x = pick(all[i], &rows);
                let varies = x.iter().any(|v| *v != x[0]);
                r[i][i] = if varies { 1.0 } else { f64::NAN };
                continue;
            }
            let mut x = pick(all[i], &rows);
            let mut y = pick(all[j], &rows);
            if method == Method::Spearman {
                x = ranks(&x).0;
                y = ranks(&y).0;
            }
            let v = pearson(&x, &y);
            r[i][j] = v;
            r[j][i] = v;
            let s = r_sig(v, n);
            sig[i][j] = s;
            sig[j][i] = s;
        }
    }
    Ok(CorrelationResult {
        method,
        missing,
        variables: cols.iter().map(|c| c.name.clone()).collect(),
        r,
        sig,
        n: nn,
        notes,
    })
}
