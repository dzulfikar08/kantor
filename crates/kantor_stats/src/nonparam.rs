//! Rank tests as SPSS NPAR TESTS reports them: Mann–Whitney U, Wilcoxon
//! signed ranks and Kruskal–Wallis H, with asymptotic significance
//! corrected for ties (no continuity correction).

use serde::Serialize;

use crate::data::{Cell, Context, Table};
use crate::dist::{chi2_upper, ln_choose, normal_two_tailed};
use crate::groups::Groups;
use crate::messages::{Error, Note, codes};
use crate::util::{complete_rows, need, pick, ranks, read_numeric};

#[derive(Clone, Debug, Serialize)]
pub struct RankGroup {
    pub group: String,
    pub n: usize,
    pub mean_rank: f64,
    pub sum_of_ranks: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MannWhitneyResult {
    pub group: String,
    pub tests: Vec<MannWhitneyRow>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MannWhitneyRow {
    pub variable: String,
    pub ranks: [RankGroup; 2],
    /// The smaller of the two U statistics.
    pub u: f64,
    /// Rank sum of the smaller group (of the group with the smaller U when
    /// both are the same size).
    pub w: f64,
    pub z: f64,
    /// Asymp. Sig. (2-tailed), corrected for ties.
    pub sig: f64,
    /// Exact Sig. [2 × (1-tailed Sig.)], not corrected for ties; SPSS shows
    /// it for small samples (n1·n2 ≤ 400 and n1·n2/2 + min(n1, n2) ≤ 220).
    pub exact_sig: Option<f64>,
}

/// P(U ≤ u) for the Mann–Whitney U of samples of `m` and `n` without ties.
fn mann_whitney_cdf(u: f64, m: usize, n: usize) -> f64 {
    let max = m * n;
    // counts[j][k]: arrangements of j first-sample and some second-sample
    // values with U = k, built up one sample size at a time.
    let mut prev: Vec<Vec<f64>> = vec![vec![0.0; max + 1]; n + 1];
    for row in prev.iter_mut() {
        row[0] = 1.0;
    }
    for i in 1..=m {
        let mut cur: Vec<Vec<f64>> = vec![vec![0.0; max + 1]; n + 1];
        cur[0][0] = 1.0;
        for j in 1..=n {
            for k in 0..=i * j {
                // c(k; i, j) = c(k − j; i − 1, j) + c(k; i, j − 1)
                let a = if k >= j { prev[j][k - j] } else { 0.0 };
                let b = cur[j - 1][k];
                cur[j][k] = a + b;
            }
        }
        prev = cur;
    }
    let total = ln_choose((m + n) as f64, m as f64).exp();
    let upto = u.floor().max(-1.0);
    if upto < 0.0 {
        return 0.0;
    }
    let s: f64 = prev[n].iter().take(upto as usize + 1).sum();
    (s / total).min(1.0)
}

pub fn mann_whitney(
    ctx: &Context,
    table: &Table,
    variables: &[String],
    group: &str,
    wanted: Option<&[Cell]>,
) -> Result<MannWhitneyResult, Error> {
    need(variables, "mann_whitney")?;
    let mut notes = Vec::new();
    let g = Groups::read(ctx, table, group, wanted)?;
    g.need_two()?;
    let cols = read_numeric(ctx, table, variables, &mut notes)?;
    let mut tests = Vec::new();
    for c in &cols {
        let parts = g.split(&c.values);
        let (n1, n2) = (parts[0].len(), parts[1].len());
        if n1 == 0 || n2 == 0 {
            return Err(Error::new(
                codes::TOO_FEW_CASES,
                &[&c.name, &n1.min(n2).to_string(), "1"],
            ));
        }
        let all: Vec<f64> = parts.iter().flatten().copied().collect();
        let (r, ties) = ranks(&all);
        let r1: f64 = r[..n1].iter().sum();
        let r2: f64 = r[n1..].iter().sum();
        let (f1, f2) = (n1 as f64, n2 as f64);
        let nn = f1 + f2;
        let u1 = r1 - f1 * (f1 + 1.0) / 2.0;
        let u2 = f1 * f2 - u1;
        let u = u1.min(u2);
        let w = if n1 < n2 {
            r1
        } else if n2 < n1 {
            r2
        } else if u1 <= u2 {
            r1
        } else {
            r2
        };
        let var = f1 * f2 / (nn * (nn - 1.0)) * ((nn * nn * nn - nn) / 12.0 - ties / 12.0);
        let z = (u - f1 * f2 / 2.0) / var.sqrt();
        let small = n1 * n2 <= 400 && (n1 * n2) as f64 / 2.0 + n1.min(n2) as f64 <= 220.0;
        tests.push(MannWhitneyRow {
            variable: c.name.clone(),
            ranks: [
                RankGroup {
                    group: g.labels[0].clone(),
                    n: n1,
                    mean_rank: r1 / f1,
                    sum_of_ranks: r1,
                },
                RankGroup {
                    group: g.labels[1].clone(),
                    n: n2,
                    mean_rank: r2 / f2,
                    sum_of_ranks: r2,
                },
            ],
            u,
            w,
            z,
            sig: normal_two_tailed(z),
            exact_sig: small.then(|| (2.0 * mann_whitney_cdf(u, n1, n2)).min(1.0)),
        });
    }
    Ok(MannWhitneyResult {
        group: g.name,
        tests,
        notes,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct SignedRanks {
    pub n: usize,
    pub mean_rank: f64,
    pub sum_of_ranks: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct WilcoxonResult {
    pub tests: Vec<WilcoxonRow>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WilcoxonRow {
    pub first: String,
    pub second: String,
    /// second < first.
    pub negative: SignedRanks,
    /// second > first.
    pub positive: SignedRanks,
    pub ties: usize,
    pub total: usize,
    pub z: f64,
    pub sig: f64,
    /// `positive` or `negative`: the rank sum Z is based on (the smaller).
    pub based_on: &'static str,
}

pub fn wilcoxon(
    ctx: &Context,
    table: &Table,
    pairs: &[[String; 2]],
) -> Result<WilcoxonResult, Error> {
    if pairs.is_empty() {
        return Err(Error::new(codes::NO_VARIABLES, &["wilcoxon"]));
    }
    let mut notes = Vec::new();
    let mut tests = Vec::new();
    for [p, q] in pairs {
        let cols = read_numeric(ctx, table, &[p.clone(), q.clone()], &mut notes)?;
        let rows = complete_rows(&[cols[0].values.as_slice(), cols[1].values.as_slice()]);
        let a = pick(&cols[0].values, &rows);
        let b = pick(&cols[1].values, &rows);
        // SPSS ranks second − first.
        let d: Vec<f64> = a
            .iter()
            .zip(&b)
            .map(|(x, y)| y - x)
            .filter(|v| *v != 0.0)
            .collect();
        let total = rows.len();
        let n = d.len();
        if n == 0 {
            notes.push(Note::new(codes::ALL_TIES, &[&cols[0].name, &cols[1].name]));
        }
        let abs: Vec<f64> = d.iter().map(|v| v.abs()).collect();
        let (r, ties) = ranks(&abs);
        let (mut np, mut nm, mut sp, mut sm) = (0usize, 0usize, 0.0, 0.0);
        for (v, rk) in d.iter().zip(&r) {
            if *v > 0.0 {
                np += 1;
                sp += rk;
            } else {
                nm += 1;
                sm += rk;
            }
        }
        let nf = n as f64;
        let t = sp.min(sm);
        let var = nf * (nf + 1.0) * (2.0 * nf + 1.0) / 24.0 - ties / 48.0;
        let z = (t - nf * (nf + 1.0) / 4.0) / var.sqrt();
        let sr = |n: usize, s: f64| SignedRanks {
            n,
            mean_rank: if n > 0 { s / n as f64 } else { f64::NAN },
            sum_of_ranks: s,
        };
        tests.push(WilcoxonRow {
            first: cols[0].name.clone(),
            second: cols[1].name.clone(),
            negative: sr(nm, sm),
            positive: sr(np, sp),
            ties: total - n,
            total,
            z,
            sig: normal_two_tailed(z),
            based_on: if sp < sm { "positive" } else { "negative" },
        });
    }
    Ok(WilcoxonResult { tests, notes })
}

#[derive(Clone, Debug, Serialize)]
pub struct KruskalWallisResult {
    pub group: String,
    pub tests: Vec<KruskalWallisRow>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct KruskalWallisRow {
    pub variable: String,
    pub ranks: Vec<RankGroup>,
    /// Kruskal–Wallis H (SPSS's "Chi-Square"), corrected for ties.
    pub h: f64,
    pub df: usize,
    pub sig: f64,
}

pub fn kruskal_wallis(
    ctx: &Context,
    table: &Table,
    variables: &[String],
    group: &str,
) -> Result<KruskalWallisResult, Error> {
    need(variables, "kruskal_wallis")?;
    let mut notes = Vec::new();
    let g = Groups::read(ctx, table, group, None)?;
    let cols = read_numeric(ctx, table, variables, &mut notes)?;
    let mut tests = Vec::new();
    for c in &cols {
        let (labels, parts): (Vec<String>, Vec<Vec<f64>>) = g
            .labels
            .iter()
            .cloned()
            .zip(g.split(&c.values))
            .filter(|(_, p)| !p.is_empty())
            .unzip();
        let k = parts.len();
        if k < 2 {
            return Err(Error::new(codes::MIN_GROUPS, &[&g.name, &k.to_string()]));
        }
        let all: Vec<f64> = parts.iter().flatten().copied().collect();
        let nf = all.len() as f64;
        let (r, ties) = ranks(&all);
        let mut at = 0;
        let mut rank_groups = Vec::new();
        let mut s = 0.0;
        for (l, p) in labels.iter().zip(&parts) {
            let sum: f64 = r[at..at + p.len()].iter().sum();
            at += p.len();
            s += sum * sum / p.len() as f64;
            rank_groups.push(RankGroup {
                group: l.clone(),
                n: p.len(),
                mean_rank: sum / p.len() as f64,
                sum_of_ranks: sum,
            });
        }
        let h0 = 12.0 / (nf * (nf + 1.0)) * s - 3.0 * (nf + 1.0);
        let h = h0 / (1.0 - ties / (nf * nf * nf - nf));
        tests.push(KruskalWallisRow {
            variable: c.name.clone(),
            ranks: rank_groups,
            h,
            df: k - 1,
            sig: chi2_upper(h, (k - 1) as f64),
        });
    }
    Ok(KruskalWallisResult {
        group: g.name,
        tests,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_u_distribution() {
        // R: pwilcox(3, 4, 5) = 0.0555556 (P(U ≤ 3), m = 4, n = 5)
        assert!((mann_whitney_cdf(3.0, 4, 5) - 0.055_555_555_555_555_56).abs() < 1e-12);
        assert!((mann_whitney_cdf(10.0, 4, 5) - 0.547_619_047_619_047_7).abs() < 1e-12);
        assert!((mann_whitney_cdf(20.0, 4, 5) - 1.0).abs() < 1e-12);
    }
}
