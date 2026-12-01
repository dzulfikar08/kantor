//! The model against the data before estimating: what stops a CB-SEM
//! estimation (errors) and what weakens it (warnings), with codes the UI
//! words in its own language.

use kantor_pls::{Data, Finding, Level, Measurement, Model, SemOptions};

use crate::Error;
use crate::spec::Spec;

fn finding(level: Level, check: &'static str, message: String, args: &[&str]) -> Finding {
    Finding {
        level,
        check,
        message,
        construct: None,
        indicator: None,
        args: args.iter().map(|a| (*a).to_owned()).collect(),
    }
}

/// Check `model` against `data` for CB-SEM.
pub fn check(data: &Data, model: &Model, opts: &SemOptions) -> Vec<Finding> {
    let mut out = Vec::new();
    if model.constructs.is_empty() {
        out.push(finding(
            Level::Error,
            "no_constructs",
            "the model has no constructs".into(),
            &[],
        ));
        return out;
    }
    // Interaction terms: checked as the model with their product
    // indicators.
    match crate::interaction::expand(data, model, opts) {
        Ok(Some((d, m))) => return check(&d, &m, opts),
        Err(e) => {
            let msg = match e {
                Error::Model(m) | Error::Unsupported(m) | Error::Data(m) | Error::Estimation(m) => {
                    m
                }
                Error::Cancelled => "stopped".into(),
            };
            out.push(finding(Level::Error, "sem_model", msg.clone(), &[&msg]));
            return out;
        }
        Ok(None) => {}
    }
    for c in &model.constructs {
        if c.is_higher_order() {
            // A second-order construct: two or more first-order dimensions.
            let firsts = c
                .dimensions
                .iter()
                .filter(|d| {
                    model
                        .constructs
                        .iter()
                        .any(|o| &o.name == *d && !o.is_higher_order())
                })
                .count();
            if firsts < 2 || !c.indicators.is_empty() {
                let mut f = finding(
                    Level::Error,
                    "hoc_dimensions",
                    format!(
                        "{} is a second-order construct: give it two or more first-order constructs as dimensions and no indicators of its own",
                        c.name
                    ),
                    &[&c.name],
                );
                f.construct = Some(c.name.clone());
                out.push(f);
            } else if firsts == 2
                && !model
                    .paths
                    .iter()
                    .any(|p| p.from == c.name || p.to == c.name)
            {
                let mut f = finding(
                    Level::Warning,
                    "hoc_two_dimensions",
                    format!(
                        "{} has two dimensions and no path: a second-order construct of two dimensions isn't identified on its own (hold its two loadings equal with a label, or add a third dimension)",
                        c.name
                    ),
                    &[&c.name],
                );
                f.construct = Some(c.name.clone());
                out.push(f);
            }
            continue;
        }
        if c.measurement == Measurement::Composite {
            let mut f = finding(
                Level::Error,
                "sem_formative",
                format!(
                    "{} is formative (composite): CB-SEM estimates reflective constructs only",
                    c.name
                ),
                &[&c.name],
            );
            f.construct = Some(c.name.clone());
            out.push(f);
        }
        if c.indicators.is_empty() {
            let mut f = finding(
                Level::Error,
                "no_indicators",
                format!("{} has no indicators", c.name),
                &[&c.name],
            );
            f.construct = Some(c.name.clone());
            out.push(f);
            continue;
        }
        for i in &c.indicators {
            match data.column(i) {
                None => {
                    let mut f = finding(
                        Level::Error,
                        "missing_column",
                        format!("the indicator {i} is not a column of the data"),
                        &[i],
                    );
                    f.indicator = Some(i.clone());
                    out.push(f);
                }
                Some(col) => {
                    let missing = (0..data.rows())
                        .filter(|&r| {
                            let v = data.get(r, col);
                            !v.is_finite() || opts.missing_value == Some(v)
                        })
                        .count();
                    if missing == data.rows() {
                        let mut f = finding(
                            Level::Error,
                            "empty_column",
                            format!("{i} has no numbers (text answers must be coded first)"),
                            &[i],
                        );
                        f.indicator = Some(i.clone());
                        out.push(f);
                    } else if missing > 0 {
                        let mut f = finding(
                            Level::Warning,
                            "missing_values",
                            format!("{i} has {missing} missing values"),
                            &[i, &missing.to_string()],
                        );
                        f.indicator = Some(i.clone());
                        out.push(f);
                    }
                }
            }
        }
        if c.indicators.len() == 1 {
            let mut f = finding(
                Level::Info,
                "single_indicator",
                format!(
                    "{} has one indicator: its loading is fixed at 1 and its error variance at 0 (an observed variable)",
                    c.name
                ),
                &[&c.name],
            );
            f.construct = Some(c.name.clone());
            out.push(f);
        } else if c.indicators.len() == 2 {
            let linked = model
                .paths
                .iter()
                .any(|p| p.from == c.name || p.to == c.name)
                || (model.constructs.len() > 1 && opts.exogenous_covariances);
            if !linked {
                let mut f = finding(
                    Level::Warning,
                    "two_indicators",
                    format!(
                        "{} has two indicators and no link to another construct: it is not identified on its own",
                        c.name
                    ),
                    &[&c.name],
                );
                f.construct = Some(c.name.clone());
                out.push(f);
            }
        }
    }
    if out.iter().any(|f| f.level == Level::Error) {
        return out;
    }
    match Spec::new(model, opts, 1) {
        Err(e) => {
            let msg = match e {
                Error::Model(m) | Error::Unsupported(m) | Error::Data(m) | Error::Estimation(m) => {
                    m
                }
                Error::Cancelled => "stopped".into(),
            };
            out.push(finding(Level::Error, "sem_model", msg.clone(), &[&msg]));
        }
        Ok(spec) => {
            let df = spec.df();
            let moments = spec.moments();
            if df < 0 {
                out.push(finding(
                    Level::Error,
                    "sem_df_negative",
                    format!(
                        "the model is not identified: {} free parameters but {moments} variances and covariances (df = {df})",
                        spec.q()
                    ),
                    &[&spec.q().to_string(), &moments.to_string(), &df.to_string()],
                ));
            } else if df == 0 {
                out.push(finding(
                    Level::Info,
                    "sem_saturated",
                    "the model is saturated (df = 0): it fits perfectly, so fit indices say nothing".into(),
                    &[],
                ));
            }
            // Cases.
            let cols: Vec<usize> = spec.ind.iter().filter_map(|i| data.column(i)).collect();
            let complete = (0..data.rows())
                .filter(|&r| {
                    cols.iter().all(|&c| {
                        let v = data.get(r, c);
                        v.is_finite() && opts.missing_value != Some(v)
                    })
                })
                .count();
            let answered = (0..data.rows())
                .filter(|&r| {
                    cols.iter().any(|&c| {
                        let v = data.get(r, c);
                        v.is_finite() && opts.missing_value != Some(v)
                    })
                })
                .count();
            let n = match opts.missing {
                kantor_pls::Missing::Listwise => complete,
                kantor_pls::Missing::Mean => data.rows(),
                kantor_pls::Missing::Fiml => answered,
            };
            if opts.missing == kantor_pls::Missing::Fiml
                && opts.effective_estimator() == kantor_pls::SemEstimator::Wlsmv
            {
                out.push(finding(
                    Level::Error,
                    "sem_wlsmv_fiml",
                    "ordinal indicators (WLSMV) use complete cases: choose listwise deletion instead of FIML".into(),
                    &[],
                ));
            }
            if opts.missing == kantor_pls::Missing::Fiml && answered > complete {
                out.push(finding(
                    Level::Info,
                    "sem_fiml_cases",
                    format!(
                        "FIML uses {answered} cases, {} of them with missing answers",
                        answered - complete
                    ),
                    &[&answered.to_string(), &(answered - complete).to_string()],
                ));
            }
            if n <= spec.p() {
                out.push(finding(
                    Level::Error,
                    "sem_too_few_cases",
                    format!(
                        "{n} complete cases for {} indicators: CB-SEM needs more cases than indicators",
                        spec.p()
                    ),
                    &[&n.to_string(), &spec.p().to_string()],
                ));
            } else if n < 100 {
                out.push(finding(
                    Level::Warning,
                    "sem_small_sample",
                    format!("{n} cases: maximum likelihood CB-SEM needs at least 100 to 150 (200 is the usual advice)"),
                    &[&n.to_string()],
                ));
            } else if n < 5 * spec.q() {
                out.push(finding(
                    Level::Info,
                    "sem_cases_per_parameter",
                    format!(
                        "{n} cases for {} free parameters: fewer than 5 cases per parameter",
                        spec.q()
                    ),
                    &[&n.to_string(), &spec.q().to_string()],
                ));
            }
            if let Some(g) = &opts.group
                && data.column(g).is_none()
            {
                out.push(finding(
                    Level::Error,
                    "mga_group_column",
                    format!("the group column {g} is not in the data"),
                    &[g],
                ));
            }
        }
    }
    out
}
