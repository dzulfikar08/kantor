//! SPSS-style statistics for survey and thesis data, as a pure Rust library
//! (no UI, no file I/O, no dependencies beyond serde, so it builds for
//! WASM too). Results follow SPSS's output tables and naming, because that
//! is what Indonesian supervisors expect to see.
//!
//! - [`Table`][]: named columns of cells (numbers, text, missing).
//! - [`Spec`][]: shared settings (user-missing codes, value labels, alpha),
//!   Likert [`Recode`][]s, and a list of [`Analysis`] values.
//! - [`run`][] runs a spec; [`run_analysis`][] one analysis. Every result is
//!   serialisable; errors and notes carry codes ([`messages::codes`]) with
//!   their arguments and an English text.
//! - Analyses: descriptives and frequencies; item validity (r table) and
//!   reliability (Cronbach's alpha, Item-Total Statistics); Pearson and
//!   Spearman correlations; normality (K-S with Lilliefors correction,
//!   one-sample K-S, Shapiro–Wilk); multiple linear regression with
//!   Durbin–Watson, VIF, residual normality, Glejser and Breusch–Pagan;
//!   one-sample, independent and paired t-tests; one-way ANOVA with Levene
//!   and Tukey HSD; chi-square crosstabs with Fisher's exact test and
//!   Cramér's V; Mann–Whitney, Wilcoxon and Kruskal–Wallis.
//! - [`survey`][]: questionnaire import (Google Forms, Microsoft Forms):
//!   column kinds, scales, constructs, codebook and respondent checks.
//!
//! docs/stats-json.md describes the spec and results JSON;
//! docs/decisions/0009-statistics.md the choices behind them, including
//! every place where SPSS differs from R's defaults.

// Results are made a few at a time: their size doesn't matter.
#![allow(
    clippy::needless_range_loop,
    clippy::too_many_arguments,
    clippy::large_enum_variant
)]

pub mod compare;
pub mod correlation;
pub mod crosstab;
mod data;
pub mod describe;
pub mod dist;
pub mod durbin;
pub mod factor;
pub mod glm;
mod groups;
pub mod likert;
mod linalg;
pub mod logistic;
pub mod messages;
pub mod nonparam;
pub mod normality;
pub mod process;
pub mod regression;
pub mod reliability;
mod spec;
pub mod survey;
mod util;

use serde::Serialize;

pub use data::{Cell, Column, Context, Table, number_key};
pub use likert::{Recode, RecodeReport, Scale, recode};
pub use messages::{Error, Note, codes, english};
pub use reliability::r_table;
pub use spec::{Analysis, Score, ScoreMethod, Spec};

/// One analysis' results. JSON: `{"analysis": "regression", ...}`.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "analysis", rename_all = "snake_case")]
pub enum AnalysisResult {
    Descriptives(describe::DescriptivesResult),
    Frequencies(describe::FrequenciesResult),
    Validity(reliability::ValidityResult),
    Reliability(reliability::ReliabilityResult),
    Correlation(correlation::CorrelationResult),
    Normality(normality::NormalityResult),
    Regression(Box<regression::RegressionResult>),
    OneSampleT(compare::OneSampleResult),
    IndependentT(compare::IndependentResult),
    PairedT(compare::PairedResult),
    Anova(compare::AnovaResult),
    Crosstab(crosstab::CrosstabResult),
    MannWhitney(nonparam::MannWhitneyResult),
    Wilcoxon(nonparam::WilcoxonResult),
    KruskalWallis(nonparam::KruskalWallisResult),
    Logistic(Box<logistic::LogisticResult>),
    Factor(Box<factor::FactorResult>),
    FactorialAnova(Box<glm::FactorialResult>),
    RepeatedAnova(Box<glm::RepeatedResult>),
    Mediation(Box<process::MediationResult>),
    Moderation(Box<process::ModerationResult>),
}

impl AnalysisResult {
    /// The notes (warnings) of the result.
    pub fn notes(&self) -> &[Note] {
        match self {
            AnalysisResult::Descriptives(r) => &r.notes,
            AnalysisResult::Frequencies(r) => &r.notes,
            AnalysisResult::Validity(r) => &r.notes,
            AnalysisResult::Reliability(r) => &r.notes,
            AnalysisResult::Correlation(r) => &r.notes,
            AnalysisResult::Normality(r) => &r.notes,
            AnalysisResult::Regression(r) => &r.notes,
            AnalysisResult::OneSampleT(r) => &r.notes,
            AnalysisResult::IndependentT(r) => &r.notes,
            AnalysisResult::PairedT(r) => &r.notes,
            AnalysisResult::Anova(r) => &r.notes,
            AnalysisResult::Crosstab(r) => &r.notes,
            AnalysisResult::MannWhitney(r) => &r.notes,
            AnalysisResult::Wilcoxon(r) => &r.notes,
            AnalysisResult::KruskalWallis(r) => &r.notes,
            AnalysisResult::Logistic(r) => &r.notes,
            AnalysisResult::Factor(r) => &r.notes,
            AnalysisResult::FactorialAnova(r) => &r.notes,
            AnalysisResult::RepeatedAnova(r) => &r.notes,
            AnalysisResult::Mediation(r) => &r.notes,
            AnalysisResult::Moderation(r) => &r.notes,
        }
    }
}

/// An analysis that ran, or why it couldn't.
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Entry {
    Done(AnalysisResult),
    Failed { analysis: &'static str, error: Note },
}

/// Everything a spec produced, in the spec's order.
#[derive(Clone, Debug, Serialize)]
pub struct Output {
    /// Cases (rows) in the data.
    pub cases: usize,
    pub recode: Vec<RecodeReport>,
    pub results: Vec<Entry>,
}

impl Output {
    /// The number of analyses that failed.
    pub fn failures(&self) -> usize {
        self.results
            .iter()
            .filter(|e| matches!(e, Entry::Failed { .. }))
            .count()
    }
}

/// The shared settings of a spec.
pub fn context(spec: &Spec) -> Context {
    let mut ctx = Context::new();
    ctx.missing_values = spec.missing_values.clone();
    ctx.value_labels = spec.value_labels.clone();
    if let Some(a) = spec.alpha.filter(|a| *a > 0.0 && *a < 1.0) {
        ctx.alpha = a;
    }
    ctx
}

/// Run every analysis of `spec` on `table` (after its recodes). A recode
/// naming an unknown column fails the whole spec; a failing analysis is
/// reported in its place and the others still run.
pub fn run(table: &Table, spec: &Spec) -> Result<Output, Error> {
    let mut ctx = context(spec);
    // User-missing codes belong to the data read, not to the scores made
    // from it (a total of 9 isn't "no answer"): blank them once, up front.
    let mut data = blank_missing(table, &ctx.missing_values);
    ctx.missing_values.clear();
    let mut reports = Vec::new();
    for r in &spec.recode {
        let (t, rep) = recode(&ctx, &data, r)?;
        data = t;
        reports.push(rep);
    }
    for s in &spec.scores {
        data = add_score(&ctx, &data, s)?;
    }
    let results = spec
        .analyses
        .iter()
        .map(|a| match run_analysis(&ctx, &data, a) {
            Ok(r) => Entry::Done(r),
            Err(e) => Entry::Failed {
                analysis: a.name(),
                error: e.0,
            },
        })
        .collect();
    Ok(Output {
        cases: data.rows(),
        recode: reports,
        results,
    })
}

/// `table` with numbers equal to one of `codes` (user-missing values)
/// made missing.
pub fn blank_missing(table: &Table, codes: &[f64]) -> Table {
    let mut out = table.clone();
    if codes.is_empty() {
        return out;
    }
    for c in &mut out.columns {
        for cell in &mut c.cells {
            if cell
                .number()
                .is_some_and(|x| codes.iter().any(|m| (m - x).abs() < 1e-12))
            {
                *cell = Cell::Missing;
            }
        }
    }
    out
}

/// `table` with the score `s` added (or replaced) as a column.
pub fn add_score(ctx: &Context, table: &Table, s: &Score) -> Result<Table, Error> {
    if s.items.is_empty() || s.name.trim().is_empty() {
        return Err(Error::new(
            codes::INVALID_SPEC,
            &["a score needs a name and items"],
        ));
    }
    let mut notes = Vec::new();
    let cols = util::read_numeric(ctx, table, &s.items, &mut notes)?;
    let k = cols.len() as f64;
    let cells = (0..table.rows())
        .map(|i| {
            let mut sum = 0.0;
            for c in &cols {
                let v = c.values[i];
                if !v.is_finite() {
                    return Cell::Missing;
                }
                sum += v;
            }
            Cell::Num(match s.method {
                ScoreMethod::Sum => sum,
                ScoreMethod::Mean => sum / k,
            })
        })
        .collect();
    let mut out = table.clone();
    out.columns
        .retain(|c| !c.name.trim().eq_ignore_ascii_case(s.name.trim()));
    out.columns.push(Column {
        name: s.name.clone(),
        cells,
    });
    Ok(out)
}

/// Run one analysis.
pub fn run_analysis(
    ctx: &Context,
    table: &Table,
    analysis: &Analysis,
) -> Result<AnalysisResult, Error> {
    use AnalysisResult as R;
    Ok(match analysis {
        Analysis::Descriptives { variables } => {
            R::Descriptives(describe::descriptives(ctx, table, variables)?)
        }
        Analysis::Frequencies { variables } => {
            R::Frequencies(describe::frequencies(ctx, table, variables)?)
        }
        Analysis::Validity { items, criterion } => {
            R::Validity(reliability::validity(ctx, table, items, *criterion)?)
        }
        Analysis::Reliability { items } => {
            R::Reliability(reliability::reliability(ctx, table, items)?)
        }
        Analysis::Correlation {
            variables,
            method,
            missing,
        } => R::Correlation(correlation::correlation(
            ctx, table, variables, *method, *missing,
        )?),
        Analysis::Normality { variables, by } => {
            R::Normality(normality::normality(ctx, table, variables, by.as_deref())?)
        }
        Analysis::Regression {
            dependent,
            independents,
            residual_normality,
            glejser,
            breusch_pagan,
            residuals,
        } => R::Regression(Box::new(regression::regression(
            ctx,
            table,
            dependent,
            independents,
            regression::RegressionOptions {
                residual_normality: *residual_normality,
                glejser: *glejser,
                breusch_pagan: *breusch_pagan,
                residuals: *residuals,
            },
        )?)),
        Analysis::OneSampleT {
            variables,
            test_value,
        } => R::OneSampleT(compare::one_sample_t(ctx, table, variables, *test_value)?),
        Analysis::IndependentT {
            variables,
            group,
            groups,
        } => R::IndependentT(compare::independent_t(
            ctx,
            table,
            variables,
            group,
            groups.as_deref(),
        )?),
        Analysis::PairedT { pairs } => R::PairedT(compare::paired_t(ctx, table, pairs)?),
        Analysis::Anova {
            variables,
            group,
            tukey,
        } => R::Anova(compare::anova(ctx, table, variables, group, *tukey)?),
        Analysis::Crosstab { row, column } => {
            R::Crosstab(crosstab::crosstab(ctx, table, row, column)?)
        }
        Analysis::MannWhitney {
            variables,
            group,
            groups,
        } => R::MannWhitney(nonparam::mann_whitney(
            ctx,
            table,
            variables,
            group,
            groups.as_deref(),
        )?),
        Analysis::Wilcoxon { pairs } => R::Wilcoxon(nonparam::wilcoxon(ctx, table, pairs)?),
        Analysis::KruskalWallis { variables, group } => {
            R::KruskalWallis(nonparam::kruskal_wallis(ctx, table, variables, group)?)
        }
        Analysis::Logistic {
            dependent,
            independents,
            cut,
        } => R::Logistic(Box::new(logistic::logistic(
            ctx,
            table,
            dependent,
            independents,
            cut.unwrap_or(0.5),
        )?)),
        Analysis::Factor {
            variables,
            extraction,
            rotation,
            factors,
            iterations,
            convergence,
            kappa,
            delta,
            ..
        } => {
            let d = factor::FactorOptions::default();
            R::Factor(Box::new(factor::factor(
                ctx,
                table,
                variables,
                factor::FactorOptions {
                    extraction: *extraction,
                    rotation: *rotation,
                    factors: *factors,
                    iterations: iterations.filter(|&i| i > 0).unwrap_or(d.iterations),
                    convergence: convergence.filter(|&c| c > 0.0).unwrap_or(d.convergence),
                    kappa: kappa.filter(|&k| k >= 1.0).unwrap_or(d.kappa),
                    delta: delta.filter(|&x| x <= 0.8).unwrap_or(d.delta),
                },
            )?))
        }
        Analysis::FactorialAnova {
            dependent,
            factors,
            tukey,
        } => R::FactorialAnova(Box::new(glm::factorial(
            ctx, table, dependent, factors, *tukey,
        )?)),
        Analysis::RepeatedAnova { levels, factor } => {
            R::RepeatedAnova(Box::new(glm::repeated(ctx, table, levels, factor)?))
        }
        Analysis::Mediation {
            x,
            mediators,
            y,
            covariates,
            bootstrap,
            seed,
        } => R::Mediation(Box::new(process::mediation(
            ctx, table, x, mediators, y, covariates, *bootstrap, *seed,
        )?)),
        Analysis::Moderation {
            x,
            w,
            y,
            covariates,
            center,
        } => R::Moderation(Box::new(process::moderation(
            ctx, table, x, w, y, covariates, *center,
        )?)),
    })
}
