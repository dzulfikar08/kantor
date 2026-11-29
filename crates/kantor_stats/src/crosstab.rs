//! Crosstabs with SPSS CROSSTABS' chi-square tests: Pearson chi-square,
//! continuity correction (2 × 2), likelihood ratio, Fisher's exact test
//! (2 × 2), linear-by-linear association; phi, Cramér's V and the
//! contingency coefficient.

use serde::Serialize;

use crate::data::{Context, Table, sort_keys};
use crate::dist::{chi2_upper, ln_choose};
use crate::messages::{Error, Note, codes};
use crate::util::{pearson, short};

#[derive(Clone, Debug, Serialize)]
pub struct ChiTest {
    pub value: f64,
    pub df: usize,
    pub sig: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Fisher {
    /// Exact Sig. (2-sided): tables no more likely than the observed one.
    pub sig_two_sided: f64,
    /// Exact Sig. (1-sided): the smaller tail.
    pub sig_one_sided: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CrosstabResult {
    pub row: String,
    pub column: String,
    pub row_categories: Vec<String>,
    pub column_categories: Vec<String>,
    pub counts: Vec<Vec<usize>>,
    pub expected: Vec<Vec<f64>>,
    pub row_totals: Vec<usize>,
    pub column_totals: Vec<usize>,
    /// Valid cases (a value in both variables).
    pub n: usize,
    pub pearson: ChiTest,
    /// Yates' continuity correction, 2 × 2 tables only.
    pub continuity_correction: Option<ChiTest>,
    pub likelihood_ratio: ChiTest,
    pub fisher: Option<Fisher>,
    pub linear_by_linear: ChiTest,
    pub cells_expected_below_5: usize,
    pub percent_expected_below_5: f64,
    pub min_expected: f64,
    /// Signed for 2 × 2 tables, as SPSS.
    pub phi: f64,
    pub cramers_v: f64,
    pub contingency_coefficient: f64,
    pub notes: Vec<Note>,
}

fn fisher(a: usize, b: usize, c: usize, d: usize) -> Fisher {
    let (r1, r2, c1) = ((a + b) as f64, (c + d) as f64, (a + c) as f64);
    let n = r1 + r2;
    let lo = (a + c).saturating_sub(c + d);
    let hi = (a + b).min(a + c);
    let ln_den = ln_choose(n, c1);
    let p = |x: usize| {
        let x = x as f64;
        (ln_choose(r1, x) + ln_choose(r2, c1 - x) - ln_den).exp()
    };
    let p_obs = p(a);
    let (mut two, mut lower, mut upper) = (0.0, 0.0, 0.0);
    for x in lo..=hi {
        let px = p(x);
        if px <= p_obs * (1.0 + 1e-7) {
            two += px;
        }
        if x <= a {
            lower += px;
        }
        if x >= a {
            upper += px;
        }
    }
    Fisher {
        sig_two_sided: two.min(1.0),
        sig_one_sided: lower.min(upper).min(1.0),
    }
}

pub fn crosstab(
    ctx: &Context,
    table: &Table,
    row: &str,
    column: &str,
) -> Result<CrosstabResult, Error> {
    let (rname, rk) = ctx.categories(table, row)?;
    let (cname, ck) = ctx.categories(table, column)?;
    let pairs: Vec<(String, String)> = rk
        .iter()
        .zip(&ck)
        .filter_map(|(a, b)| Some((a.clone()?, b.clone()?)))
        .collect();
    let mut rows: Vec<String> = pairs.iter().map(|p| p.0.clone()).collect();
    let mut cols: Vec<String> = pairs.iter().map(|p| p.1.clone()).collect();
    sort_keys(&mut rows);
    rows.dedup();
    sort_keys(&mut cols);
    cols.dedup();
    let (nr, nc) = (rows.len(), cols.len());
    if nr < 2 || nc < 2 {
        let (name, k) = if nr < 2 { (&rname, nr) } else { (&cname, nc) };
        return Err(Error::new(codes::MIN_GROUPS, &[name, &k.to_string()]));
    }
    let mut counts = vec![vec![0usize; nc]; nr];
    let mut rscore = Vec::with_capacity(pairs.len());
    let mut cscore = Vec::with_capacity(pairs.len());
    let score = |keys: &[String], k: &str| -> f64 {
        let i = keys.iter().position(|x| x == k).unwrap_or(0);
        if keys.iter().all(|x| x.parse::<f64>().is_ok()) {
            k.parse().unwrap_or(f64::NAN)
        } else {
            (i + 1) as f64
        }
    };
    for (a, b) in &pairs {
        let i = rows.iter().position(|x| x == a).unwrap_or(0);
        let j = cols.iter().position(|x| x == b).unwrap_or(0);
        counts[i][j] += 1;
        rscore.push(score(&rows, a));
        cscore.push(score(&cols, b));
    }
    let n = pairs.len();
    let nf = n as f64;
    let row_totals: Vec<usize> = counts.iter().map(|r| r.iter().sum()).collect();
    let column_totals: Vec<usize> = (0..nc).map(|j| counts.iter().map(|r| r[j]).sum()).collect();
    let expected: Vec<Vec<f64>> = (0..nr)
        .map(|i| {
            (0..nc)
                .map(|j| row_totals[i] as f64 * column_totals[j] as f64 / nf)
                .collect()
        })
        .collect();
    let df = (nr - 1) * (nc - 1);
    let mut chi = 0.0;
    let mut g2 = 0.0;
    let mut below = 0;
    let mut min_e = f64::INFINITY;
    for i in 0..nr {
        for j in 0..nc {
            let (o, e) = (counts[i][j] as f64, expected[i][j]);
            chi += (o - e) * (o - e) / e;
            if o > 0.0 {
                g2 += 2.0 * o * (o / e).ln();
            }
            if e < 5.0 {
                below += 1;
            }
            min_e = min_e.min(e);
        }
    }
    let test = |v: f64, df: usize| ChiTest {
        value: v,
        df,
        sig: chi2_upper(v, df as f64),
    };
    let two_by_two = nr == 2 && nc == 2;
    let (continuity_correction, fisher_test, phi) = if two_by_two {
        let (a, b, c, d) = (counts[0][0], counts[0][1], counts[1][0], counts[1][1]);
        let (af, bf, cf, df_) = (a as f64, b as f64, c as f64, d as f64);
        let prod = row_totals[0] as f64
            * row_totals[1] as f64
            * column_totals[0] as f64
            * column_totals[1] as f64;
        let diff = (af * df_ - bf * cf).abs();
        let yates = if diff > nf / 2.0 {
            nf * (diff - nf / 2.0) * (diff - nf / 2.0) / prod
        } else {
            0.0
        };
        (
            Some(test(yates, 1)),
            Some(fisher(a, b, c, d)),
            (af * df_ - bf * cf) / prod.sqrt(),
        )
    } else {
        (None, None, (chi / nf).sqrt())
    };
    let r = pearson(&rscore, &cscore);
    let lbl = (nf - 1.0) * r * r;
    let mut notes = Vec::new();
    let cells = (nr * nc) as f64;
    if below > 0 {
        notes.push(Note::new(
            codes::EXPECTED_BELOW_5,
            &[
                &below.to_string(),
                &short(100.0 * below as f64 / cells),
                &short(min_e),
            ],
        ));
    }
    let q = (nr.min(nc) - 1) as f64;
    Ok(CrosstabResult {
        row_categories: rows.iter().map(|k| ctx.label(&rname, k)).collect(),
        column_categories: cols.iter().map(|k| ctx.label(&cname, k)).collect(),
        row: rname,
        column: cname,
        counts,
        expected,
        row_totals,
        column_totals,
        n,
        pearson: test(chi, df),
        continuity_correction,
        likelihood_ratio: test(g2, df),
        fisher: fisher_test,
        linear_by_linear: test(lbl, 1),
        cells_expected_below_5: below,
        percent_expected_below_5: 100.0 * below as f64 / cells,
        min_expected: min_e,
        phi,
        cramers_v: (chi / (nf * q)).sqrt(),
        contingency_coefficient: (chi / (chi + nf)).sqrt(),
        notes,
    })
}
