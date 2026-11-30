//! Multigroup CB-SEM: the model in each group of a grouping column, and
//! measurement invariance by nested models (configural, metric: equal
//! loadings, structural: equal loadings and paths) compared by Δchi² and
//! ΔCFI. The rest of the report is the pooled sample's.
//!
//! Without a mean structure, scalar invariance (equal intercepts) isn't
//! tested (docs/decisions/0015-cb-sem.md).

use kantor_pls::{Data, Model, Progress, SemOptions};

use crate::Error;
use crate::estimate::{derive, fit_model, kind_of, prepare, reported_cells, sample};
use crate::fit;
use crate::ml::{self, State};
use crate::results::{Estimate, GroupResult, InvarianceStep, Multigroup, SemResults};
use crate::spec::{Kind, Spec};

pub fn estimate(
    data: &Data,
    model: &Model,
    opts: &SemOptions,
    column: &str,
    progress: Option<&Progress>,
) -> Result<SemResults, Error> {
    let pooled_opts = SemOptions {
        group: None,
        groups: Vec::new(),
        ..opts.clone()
    };
    let col = data
        .column(column)
        .ok_or_else(|| Error::Model(format!("the group column {column} is not in the data")))?;
    let mut r = crate::estimate::estimate_with(data, model, &pooled_opts, progress)?;

    let spec1 = Spec::new(model, &pooled_opts, 1)?;
    let (x, kept) = prepare(data, &spec1.ind, &pooled_opts)?;
    let p = spec1.p();
    // Groups in order of first appearance; rows without a group left out.
    let mut values: Vec<f64> = Vec::new();
    for &row in &kept {
        let v = data.get(row, col);
        if v.is_finite() && !values.contains(&v) {
            values.push(v);
        }
    }
    let label = |v: f64| data.label(col, v);
    if !opts.groups.is_empty() {
        values.retain(|&v| opts.groups.iter().any(|g| g.trim() == label(v).trim()));
    }
    if values.len() < 2 {
        return Err(Error::Data(format!(
            "{column} needs at least two groups with cases"
        )));
    }
    if values.len() > 12 {
        return Err(Error::Data(format!(
            "{column} has {} groups: multigroup analysis compares up to 12",
            values.len()
        )));
    }
    let mut samples = Vec::new();
    let mut sizes = Vec::new();
    for &v in &values {
        let rows: Vec<usize> = kept
            .iter()
            .enumerate()
            .filter(|&(_, &row)| data.get(row, col) == v)
            .map(|(k, _)| k)
            .collect();
        let gx: Vec<f64> = rows
            .iter()
            .flat_map(|&k| x[k * p..(k + 1) * p].iter().copied())
            .collect();
        if rows.len() <= p {
            return Err(Error::Data(format!(
                "group {} has {} cases for {p} indicators: too few to estimate the model in it",
                label(v),
                rows.len()
            )));
        }
        samples.push(
            sample(&gx, rows.len(), p, opts.likelihood).map_err(|e| match e {
                Error::Data(m) => Error::Data(format!("group {}: {m}", label(v))),
                e => e,
            })?,
        );
        sizes.push(rows.len());
    }
    let g = values.len();
    let nobs: usize = sizes.iter().sum();
    let max_iter = opts.max_iterations.max(1);

    let mut steps: Vec<InvarianceStep> = Vec::new();
    let mut configural = None;
    type Equal = fn(Kind) -> bool;
    let models: [(&str, Equal); 3] = [
        ("configural", |_| false),
        ("metric", |k| matches!(k, Kind::Load(..))),
        ("structural", |k| {
            matches!(k, Kind::Load(..) | Kind::Beta(..))
        }),
    ];
    for (name, equal) in models {
        if name == "structural" && model.paths.is_empty() {
            continue;
        }
        let mut spec = Spec::new(model, &pooled_opts, g)?;
        spec.equal_across_groups(equal);
        let fitted = fit_model(&spec, &samples, max_iter)?;
        let st = State::new(&spec, &samples, &fitted.theta)
            .ok_or_else(|| Error::Estimation("the solution is not admissible".into()))?;
        let sigmas: Vec<_> = st.implied.iter().map(|i| i.sigma.clone()).collect();
        let f = fit::compute(&samples, &sigmas, fitted.f, spec.q(), nobs);
        let (dchi, ddf, dp, dcfi) = match steps.last() {
            Some(prev) => {
                let dc = f.chi2 - prev.chi2;
                let dd = f.df - prev.df;
                (
                    dc,
                    dd,
                    if dd > 0 {
                        kantor_stats::dist::chi2_upper(dc.max(0.0), dd as f64)
                    } else {
                        f64::NAN
                    },
                    f.cfi - prev.cfi,
                )
            }
            None => (f64::NAN, 0, f64::NAN, f64::NAN),
        };
        steps.push(InvarianceStep {
            model: name.to_owned(),
            chi2: f.chi2,
            df: f.df,
            p: f.p,
            cfi: f.cfi,
            tli: f.tli,
            rmsea: f.rmsea,
            srmr: f.srmr,
            delta_chi2: dchi,
            delta_df: ddf,
            delta_p: dp,
            delta_cfi: dcfi,
        });
        if name == "configural" {
            configural = Some((spec, st));
        }
    }

    let (spec, st) = configural.expect("the configural model was fitted");
    let (h, _) = ml::info_grad(&spec, &samples, &st);
    let ntot = ml::total_n(&samples);
    let hinv = h.spd_inverse().map(|(i, _)| i);
    let groups = (0..g)
        .map(|gi| {
            let cells = reported_cells(&spec, gi);
            let mats = &st.mats[gi];
            let std = derive(&spec, mats, &cells).map(|d| d.std);
            let estimates = cells
                .iter()
                .enumerate()
                .map(|(c, &(k, free))| {
                    let (kind, from, to) = kind_of(&spec, k);
                    let j = spec
                        .params
                        .iter()
                        .position(|pp| pp.slots.iter().any(|s| s.group == gi && s.kind == k));
                    let se = match (j, &hinv) {
                        (Some(j), Some(hi)) if free => (2.0 / ntot * hi[(j, j)]).max(0.0).sqrt(),
                        _ => f64::NAN,
                    };
                    let est = mats.get(k);
                    let cr = est / se;
                    Estimate {
                        kind,
                        from,
                        to,
                        free,
                        estimate: est,
                        se,
                        cr,
                        p: kantor_stats::dist::normal_two_tailed(cr),
                        std: std.as_ref().map_or(f64::NAN, |s| s[c]),
                        robust_se: None,
                        boot: None,
                        boot_std: None,
                    }
                })
                .collect();
            GroupResult {
                name: label(values[gi]),
                n: sizes[gi],
                estimates,
            }
        })
        .collect();
    r.multigroup = Some(Multigroup {
        column: column.to_owned(),
        groups,
        steps,
    });
    Ok(r)
}
