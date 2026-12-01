//! Importance-performance map analysis (Ringle & Sarstedt 2016; Hair et
//! al. 2024, chapter 3), as SmartPLS computes it.
//!
//! Indicators are rescaled to 0–100 ((x − min) / (max − min) · 100, with
//! the answer scale's ends or each indicator's observed ones); the
//! standardized outer weights are unstandardized (divided by the rescaled
//! indicator's standard deviation) and normalized to sum to one per
//! construct, so a construct's performance is a 0–100 weighted mean. A
//! construct's importance is its unstandardized total effect on the target
//! (the standardized one times sd(target) / sd(construct) of the rescaled
//! scores); an indicator's is its normalized weight times its construct's
//! importance. cSEM's `doIPMA` on the rescaled data gives the same
//! numbers.
//!
//! Interaction terms are left out (the predictor's importance is its main
//! effect, at the moderator's mean). A two-stage higher-order construct's
//! indicators, its dimensions' stage-one scores, are rescaled as their
//! dimensions' 0–100 performance scores (stage one's weights, unstandardized
//! and normalized), so its performance is a weighted mean of theirs.

use serde::Serialize;

use crate::spec::Spec;
use crate::{Code, Error, Results};

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IpmaConstruct {
    pub name: String,
    /// Unstandardized total effect on the target.
    pub importance: Option<f64>,
    /// Mean of the rescaled score (0–100).
    pub performance: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IpmaIndicator {
    pub construct: String,
    pub indicator: String,
    /// The rescaled (normalized, unstandardized) outer weight.
    pub weight: Option<f64>,
    pub importance: Option<f64>,
    /// Mean of the rescaled indicator (0–100).
    pub performance: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IpmaResults {
    pub target: String,
    /// The answer scale's ends, when given (else each indicator's observed
    /// minimum and maximum).
    pub scale: Option<[f64; 2]>,
    pub target_performance: Option<f64>,
    /// The target's predecessors (every construct with a total effect on
    /// it).
    pub constructs: Vec<IpmaConstruct>,
    /// Their indicators.
    pub indicators: Vec<IpmaIndicator>,
}

fn opt(x: f64) -> Option<f64> {
    x.is_finite().then_some(x)
}

/// Columns rescaled to 0–100: `value(r, i)` in the data's units (n × q),
/// against the answer scale's ends or each column's observed ones.
pub(crate) fn rescale(
    n: usize,
    q: usize,
    value: impl Fn(usize, usize) -> f64,
    scale: Option<[f64; 2]>,
) -> Result<Vec<f64>, Error> {
    let mut lo = vec![f64::INFINITY; q];
    let mut hi = vec![f64::NEG_INFINITY; q];
    match scale {
        Some([a, b]) => {
            if b <= a || !a.is_finite() || !b.is_finite() {
                return Err(Error::Model(format!(
                    "the IPMA scale's maximum ({b}) must be above its minimum ({a})"
                )));
            }
            lo.fill(a);
            hi.fill(b);
        }
        None => {
            for r in 0..n {
                for i in 0..q {
                    let v = value(r, i);
                    lo[i] = lo[i].min(v);
                    hi[i] = hi[i].max(v);
                }
            }
        }
    }
    let mut out = vec![0.0; n * q];
    for r in 0..n {
        for i in 0..q {
            out[r * q + i] = (value(r, i) - lo[i]) / (hi[i] - lo[i]) * 100.0;
        }
    }
    Ok(out)
}

/// `resc`: the indicators rescaled to 0–100 (n × p; NaN where they can't
/// be, such as products of interaction terms); `skip`: constructs left out
/// (interaction terms).
pub(crate) fn run(
    spec: &Spec,
    resc: &[f64],
    set: &crate::model::Ipma,
    r: &Results,
    skip: &[bool],
) -> Result<(IpmaResults, Option<(Code, String)>), Error> {
    let (p, k) = (spec.p(), spec.k());
    let n = resc.len() / p.max(1);
    let norm = |s: &str| s.trim().to_lowercase();
    let t = spec
        .names
        .iter()
        .position(|c| *c == set.target)
        .or_else(|| spec.names.iter().position(|c| norm(c) == norm(&set.target)))
        .filter(|&t| !skip[t])
        .ok_or_else(|| {
            Error::Model(format!(
                "the IPMA target {} is not a construct of the model",
                set.target
            ))
        })?;
    if spec.preds[t].is_empty() {
        return Err(Error::Model(format!(
            "the IPMA target {} must be endogenous (something must point at it)",
            spec.names[t]
        )));
    }
    let resc = |r: usize, i: usize| resc[r * p + i];
    let mut rmean = vec![0.0; p];
    for r in 0..n {
        for (i, m) in rmean.iter_mut().enumerate() {
            *m += resc(r, i);
        }
    }
    for m in &mut rmean {
        *m /= n as f64;
    }
    let mut rsd = vec![0.0; p];
    for r in 0..n {
        for (i, s) in rsd.iter_mut().enumerate() {
            let d = resc(r, i) - rmean[i];
            *s += d * d;
        }
    }
    for s in &mut rsd {
        *s = (*s / (n as f64 - 1.0)).sqrt();
    }
    // Normalized unstandardized weights.
    let mut wn = vec![f64::NAN; p];
    for b in &spec.blocks {
        let u: Vec<f64> = b
            .iter()
            .map(|&i| r.outer.get(i).and_then(|o| o.weight).unwrap_or(f64::NAN) / rsd[i])
            .collect();
        let sum: f64 = u.iter().sum();
        for (a, &i) in b.iter().enumerate() {
            wn[i] = u[a] / sum;
        }
    }
    // Scores (0-100), their means and standard deviations.
    let mut perf = vec![0.0; k];
    let mut sdj = vec![0.0; k];
    let mut scores = vec![0.0; n * k];
    for row in 0..n {
        for i in 0..p {
            scores[row * k + spec.ind_block[i]] += wn[i] * resc(row, i);
        }
    }
    for j in 0..k {
        let m: f64 = (0..n).map(|row| scores[row * k + j]).sum::<f64>() / n as f64;
        perf[j] = m;
        let v: f64 = (0..n)
            .map(|row| (scores[row * k + j] - m).powi(2))
            .sum::<f64>()
            / (n as f64 - 1.0);
        sdj[j] = v.sqrt();
    }
    let total = |j: usize| {
        r.effects
            .total
            .iter()
            .find(|e| e.from == spec.names[j] && e.to == spec.names[t])
            .and_then(|e| e.effect)
            .unwrap_or(f64::NAN)
    };
    let mut constructs = Vec::new();
    let mut indicators = Vec::new();
    let mut negative: Option<String> = None;
    for &j in &spec.order {
        if j == t || skip[j] || !spec.reaches(j, t) {
            continue;
        }
        let imp = total(j) * sdj[t] / sdj[j];
        constructs.push(IpmaConstruct {
            name: spec.names[j].clone(),
            importance: opt(imp),
            performance: opt(perf[j]),
        });
        for &i in &spec.blocks[j] {
            if wn[i] < 0.0 && negative.is_none() {
                negative = Some(spec.names[j].clone());
            }
            indicators.push(IpmaIndicator {
                construct: spec.names[j].clone(),
                indicator: spec.ind_names[i].clone(),
                weight: opt(wn[i]),
                importance: opt(wn[i] * imp),
                performance: opt(rmean[i]),
            });
        }
    }
    let warn = negative.map(|c| {
        (
            Code::new("ipma_negative_weights", &[&c]),
            format!(
                "{c} has a negative outer weight, which makes its IPMA performance hard to read"
            ),
        )
    });
    Ok((
        IpmaResults {
            target: spec.names[t].clone(),
            scale: set.scale,
            target_performance: opt(perf[t]),
            constructs,
            indicators,
        },
        warn,
    ))
}
