//! Binary logistic regression as SPSS LOGISTIC REGRESSION /METHOD=ENTER:
//! Dependent Variable Encoding, Block 0 (the constant only, with the score
//! tests of the variables not in the equation), the Omnibus Tests of Model
//! Coefficients, the Model Summary (−2 log likelihood, Cox & Snell and
//! Nagelkerke R²), the Hosmer–Lemeshow test with its contingency table,
//! the Classification Table and the Variables in the Equation (B, S.E.,
//! Wald, df, Sig., Exp(B) and its confidence interval).
//!
//! The dependent has two values (numbers or text); as SPSS, the lower
//! one (numbers ascending, then text alphabetically) is coded 0 and the
//! other 1, the event modelled. Fitted by Newton–Raphson to full
//! convergence (SPSS stops at a parameter change below .001; the printed
//! digits are the same).

use serde::Serialize;

use crate::data::{Context, Table, sort_keys};
use crate::dist::{chi2_upper, normal_quantile};
use crate::linalg::invert;
use crate::messages::{Error, Note, codes};
use crate::util::{need, read_numeric};

#[derive(Clone, Debug, Serialize)]
pub struct LogisticResult {
    pub dependent: String,
    pub predictors: Vec<String>,
    /// Cases in the analysis (listwise) and the cases left out.
    pub n: usize,
    pub missing: usize,
    /// The dependent's values coded 0 and 1 (the event).
    pub encoding: [String; 2],
    pub block0: Block0,
    pub omnibus: Omnibus,
    pub summary: LogisticSummary,
    pub hosmer_lemeshow: Option<HosmerLemeshow>,
    pub classification: Classification,
    /// The predictors, then the constant (as SPSS lists them).
    pub coefficients: Vec<LogisticCoef>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Block0 {
    pub minus2ll: f64,
    pub classification: Classification,
    pub constant: LogisticCoef,
    /// Score tests of the predictors, one at a time, and all together.
    pub score: Vec<ScoreTest>,
    pub overall_score: ScoreTest,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScoreTest {
    pub variable: String,
    pub score: f64,
    pub df: usize,
    pub sig: f64,
}

/// Step, Block and Model chi-square are equal with one block entered.
#[derive(Clone, Debug, Serialize)]
pub struct Omnibus {
    pub chi_square: f64,
    pub df: usize,
    pub sig: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct LogisticSummary {
    pub minus2ll: f64,
    pub cox_snell: f64,
    pub nagelkerke: f64,
    pub iterations: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct HosmerLemeshow {
    pub chi_square: f64,
    pub df: usize,
    pub sig: f64,
    pub groups: Vec<HlGroup>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HlGroup {
    pub n: usize,
    pub observed0: usize,
    pub expected0: f64,
    pub observed1: usize,
    pub expected1: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Classification {
    pub cut: f64,
    /// counts[observed][predicted].
    pub counts: [[usize; 2]; 2],
    /// Percentage correct of each observed group, and overall.
    pub percent_correct: [f64; 2],
    pub overall: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct LogisticCoef {
    /// A predictor or `Constant`.
    pub term: String,
    pub b: f64,
    pub se: f64,
    pub wald: f64,
    pub df: usize,
    pub sig: f64,
    pub exp_b: f64,
    /// Confidence interval of Exp(B) (null for the constant).
    pub ci_lower: f64,
    pub ci_upper: f64,
}

fn coef(term: String, b: f64, se: f64, z: f64, ci: bool) -> LogisticCoef {
    let wald = (b / se) * (b / se);
    LogisticCoef {
        term,
        b,
        se,
        wald,
        df: 1,
        sig: chi2_upper(wald, 1.0),
        exp_b: b.exp(),
        ci_lower: if ci { (b - z * se).exp() } else { f64::NAN },
        ci_upper: if ci { (b + z * se).exp() } else { f64::NAN },
    }
}

fn classify(y: &[f64], p: &[f64], cut: f64) -> Classification {
    let mut counts = [[0usize; 2]; 2];
    for (yi, pi) in y.iter().zip(p) {
        let o = usize::from(*yi > 0.5);
        let q = usize::from(*pi > cut);
        counts[o][q] += 1;
    }
    let pc = |o: usize| {
        let t = counts[o][0] + counts[o][1];
        if t == 0 {
            f64::NAN
        } else {
            100.0 * counts[o][o] as f64 / t as f64
        }
    };
    let n = y.len().max(1) as f64;
    Classification {
        cut,
        counts,
        percent_correct: [pc(0), pc(1)],
        overall: 100.0 * (counts[0][0] + counts[1][1]) as f64 / n,
    }
}

fn minus2ll(y: &[f64], p: &[f64]) -> f64 {
    -2.0 * y
        .iter()
        .zip(p)
        .map(|(yi, pi)| {
            if *yi > 0.5 {
                pi.max(1e-300).ln()
            } else {
                (1.0 - pi).max(1e-300).ln()
            }
        })
        .sum::<f64>()
}

/// Hosmer–Lemeshow groups: cases sorted by predicted probability, cases
/// with equal probabilities (equal predictors) kept together, a group
/// closed once it reaches the next tenth of the cases (SPSS's "deciles of
/// risk"; ties may leave fewer than ten groups).
pub(crate) fn hl_groups(y: &[f64], p: &[f64]) -> Vec<HlGroup> {
    let n = y.len();
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let mut groups = Vec::new();
    let mut cur = HlGroup {
        n: 0,
        observed0: 0,
        expected0: 0.0,
        observed1: 0,
        expected1: 0.0,
    };
    let mut k = 1usize;
    let mut done = 0usize;
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j + 1 < n && (p[idx[j + 1]] - p[idx[i]]).abs() <= 1e-12 {
            j += 1;
        }
        for &c in &idx[i..=j] {
            cur.n += 1;
            if y[c] > 0.5 {
                cur.observed1 += 1;
            } else {
                cur.observed0 += 1;
            }
            cur.expected1 += p[c];
            cur.expected0 += 1.0 - p[c];
        }
        done += j - i + 1;
        i = j + 1;
        if done as f64 >= k as f64 * n as f64 / 10.0 - 1e-9 || i >= n {
            groups.push(std::mem::replace(
                &mut cur,
                HlGroup {
                    n: 0,
                    observed0: 0,
                    expected0: 0.0,
                    observed1: 0,
                    expected1: 0.0,
                },
            ));
            while k < 10 && done as f64 >= k as f64 * n as f64 / 10.0 - 1e-9 {
                k += 1;
            }
        }
    }
    groups
}

pub fn logistic(
    ctx: &Context,
    table: &Table,
    dependent: &str,
    predictors: &[String],
    cut: f64,
) -> Result<LogisticResult, Error> {
    need(predictors, "logistic")?;
    let mut notes = Vec::new();
    let cut = if cut > 0.0 && cut < 1.0 { cut } else { 0.5 };
    let (dep_name, keys) = ctx.categories(table, dependent)?;
    let cols = read_numeric(ctx, table, predictors, &mut notes)?;
    let rows: Vec<usize> = (0..table.rows())
        .filter(|&i| keys[i].is_some() && cols.iter().all(|c| c.values[i].is_finite()))
        .collect();
    let mut values: Vec<String> = rows.iter().filter_map(|&i| keys[i].clone()).collect();
    sort_keys(&mut values);
    values.dedup();
    if values.len() != 2 {
        return Err(Error::new(
            codes::TWO_VALUES,
            &[&dep_name, &values.len().to_string()],
        ));
    }
    let n = rows.len();
    let k = predictors.len();
    if n < k + 2 {
        return Err(Error::new(
            codes::TOO_FEW_CASES,
            &["logistic", &n.to_string(), &(k + 2).to_string()],
        ));
    }
    let y: Vec<f64> = rows
        .iter()
        .map(|&i| f64::from(keys[i].as_deref() == Some(values[1].as_str())))
        .collect();
    let x: Vec<Vec<f64>> = std::iter::once(vec![1.0; n])
        .chain(
            cols.iter()
                .map(|c| rows.iter().map(|&i| c.values[i]).collect()),
        )
        .collect();
    let names: Vec<String> = cols.iter().map(|c| c.name.clone()).collect();
    for (j, c) in x.iter().enumerate().skip(1) {
        if crate::util::variance(c) <= 0.0 {
            return Err(Error::new(codes::CONSTANT, &[&names[j - 1]]));
        }
    }
    let n1: f64 = y.iter().sum();
    let ybar = n1 / n as f64;
    let z = normal_quantile(1.0 - ctx.alpha / 2.0);

    // Block 0.
    let p0 = vec![ybar; n];
    let ll0 = minus2ll(&y, &p0);
    let b0 = (ybar / (1.0 - ybar)).ln();
    let se0 = (1.0 / (n as f64 * ybar * (1.0 - ybar))).sqrt();
    let mut score = Vec::new();
    let w0 = ybar * (1.0 - ybar);
    let u: Vec<f64> = x[1..]
        .iter()
        .map(|c| c.iter().zip(&y).map(|(a, b)| a * (b - ybar)).sum())
        .collect();
    let centered: Vec<Vec<f64>> = x[1..]
        .iter()
        .map(|c| {
            let m = crate::util::mean(c);
            c.iter().map(|v| v - m).collect()
        })
        .collect();
    let mut info = vec![0.0; k * k];
    for i in 0..k {
        for j in 0..k {
            info[i * k + j] = w0
                * centered[i]
                    .iter()
                    .zip(&centered[j])
                    .map(|(a, b)| a * b)
                    .sum::<f64>();
        }
    }
    for j in 0..k {
        let s = u[j] * u[j] / info[j * k + j];
        score.push(ScoreTest {
            variable: names[j].clone(),
            score: s,
            df: 1,
            sig: chi2_upper(s, 1.0),
        });
    }
    let overall = invert(&info, k)
        .map(|inv| {
            (0..k)
                .map(|i| (0..k).map(|j| u[i] * inv[i * k + j] * u[j]).sum::<f64>())
                .sum::<f64>()
        })
        .unwrap_or(f64::NAN);
    let block0 = Block0 {
        minus2ll: ll0,
        classification: classify(&y, &p0, cut),
        constant: coef("Constant".to_owned(), b0, se0, z, false),
        score,
        overall_score: ScoreTest {
            variable: "Overall Statistics".to_owned(),
            score: overall,
            df: k,
            sig: chi2_upper(overall, k as f64),
        },
    };

    // Newton–Raphson from the constant-only fit.
    let m = k + 1;
    let mut b = vec![0.0; m];
    b[0] = b0;
    let mut p = p0.clone();
    let mut cov = vec![0.0; m * m];
    let mut iterations = 0;
    let mut ll = ll0;
    let mut converged = false;
    for it in 1..=100 {
        iterations = it;
        let mut info = vec![0.0; m * m];
        let mut grad = vec![0.0; m];
        for r in 0..n {
            let w = p[r] * (1.0 - p[r]);
            for i in 0..m {
                grad[i] += x[i][r] * (y[r] - p[r]);
                for j in i..m {
                    info[i * m + j] += w * x[i][r] * x[j][r];
                }
            }
        }
        for i in 0..m {
            for j in 0..i {
                info[i * m + j] = info[j * m + i];
            }
        }
        let Some(inv) = invert(&info, m) else {
            break;
        };
        let step: Vec<f64> = (0..m)
            .map(|i| (0..m).map(|j| inv[i * m + j] * grad[j]).sum())
            .collect();
        for i in 0..m {
            b[i] += step[i];
        }
        p = (0..n)
            .map(|r| {
                let eta: f64 = (0..m).map(|j| b[j] * x[j][r]).sum();
                1.0 / (1.0 + (-eta).exp())
            })
            .collect();
        let new_ll = minus2ll(&y, &p);
        let small = step
            .iter()
            .zip(&b)
            .all(|(s, bi)| s.abs() <= 1e-10 * (1.0 + bi.abs()));
        let flat = (ll - new_ll).abs() <= 1e-13 * new_ll.abs().max(1.0);
        ll = new_ll;
        if small || (flat && it > 2) {
            converged = true;
            break;
        }
    }
    // The covariance at the estimates.
    let mut info = vec![0.0; m * m];
    for r in 0..n {
        let w = p[r] * (1.0 - p[r]);
        for i in 0..m {
            for j in 0..m {
                info[i * m + j] += w * x[i][r] * x[j][r];
            }
        }
    }
    if let Some(inv) = invert(&info, m) {
        cov = inv;
    }
    if !converged {
        notes.push(Note::new(codes::NOT_CONVERGED, &["logistic"]));
    }
    if p.iter().all(|v| v * (1.0 - v) < 1e-8) {
        notes.push(Note::new(codes::SEPARATION, &[]));
    }
    let chi = ll0 - ll;
    let cox_snell = 1.0 - (-chi / n as f64).exp();
    let nagelkerke = cox_snell / (1.0 - (-ll0 / n as f64).exp());
    let groups = hl_groups(&y, &p);
    let hosmer_lemeshow = (groups.len() > 2).then(|| {
        let chi: f64 = groups
            .iter()
            .map(|g| {
                let xi = g.expected1 / g.n as f64;
                let d = g.observed1 as f64 - g.expected1;
                if g.expected1 > 0.0 && xi < 1.0 {
                    d * d / (g.expected1 * (1.0 - xi))
                } else {
                    0.0
                }
            })
            .sum();
        let df = groups.len() - 2;
        HosmerLemeshow {
            chi_square: chi,
            df,
            sig: chi2_upper(chi, df as f64),
            groups,
        }
    });
    let mut coefficients: Vec<LogisticCoef> = (1..m)
        .map(|j| coef(names[j - 1].clone(), b[j], cov[j * m + j].sqrt(), z, true))
        .collect();
    coefficients.push(coef("Constant".to_owned(), b[0], cov[0].sqrt(), z, false));
    Ok(LogisticResult {
        dependent: dep_name.clone(),
        predictors: names,
        n,
        missing: table.rows() - n,
        encoding: [
            ctx.label(&dep_name, &values[0]),
            ctx.label(&dep_name, &values[1]),
        ],
        block0,
        omnibus: Omnibus {
            chi_square: chi,
            df: k,
            sig: chi2_upper(chi, k as f64),
        },
        summary: LogisticSummary {
            minus2ll: ll,
            cox_snell,
            nagelkerke,
            iterations,
        },
        hosmer_lemeshow,
        classification: classify(&y, &p, cut),
        coefficients,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deciles_keep_ties_together() {
        let y = vec![0.0; 25];
        let p: Vec<f64> = (0..25).map(|i| (i / 5) as f64 / 10.0).collect();
        // Five blocks of five equal probabilities: each a group.
        let g = hl_groups(&y, &p);
        assert_eq!(g.len(), 5);
        assert!(g.iter().all(|g| g.n == 5));
        let p: Vec<f64> = (0..200).map(|i| i as f64 / 400.0).collect();
        let g = hl_groups(&vec![1.0; 200], &p);
        assert_eq!(g.len(), 10);
        assert!(g.iter().all(|g| g.n == 20));
    }
}
