//! The Output tab's contents, as kept in the workbook (no GPUI): the
//! analyses run, in order, each with its spec and the data it ran on.
//!
//! Results aren't stored: each run keeps a copy of the columns it used (a
//! shared pool, so a column used by five analyses is kept once), and the
//! results are computed again from that copy when the workbook opens (the
//! engine takes milliseconds). So the output shows what it showed when it
//! ran even when the sheet's data has changed since, as SPSS's output
//! viewer does, and it reads the same in either interface language.

use std::collections::BTreeMap;

use kantor_stats::{Analysis, AnalysisResult, Column, Entry, Note, Spec, Table};
use serde::{Deserialize, Serialize};

fn yes() -> bool {
    true
}

/// The analyses of the Analyze menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Descriptives,
    Frequencies,
    Normality,
    Validity,
    Reliability,
    Correlation,
    Regression,
    /// Regression run for the classical assumption tests only (Uji Asumsi
    /// Klasik): residual normality, VIF, Glejser, Durbin–Watson.
    ClassicalAssumptions,
    OneSampleT,
    IndependentT,
    PairedT,
    Anova,
    MannWhitney,
    Wilcoxon,
    KruskalWallis,
    Crosstab,
    /// Binary logistic regression.
    Logistic,
    /// Exploratory factor analysis.
    Factor,
    /// Two-way (factorial) ANOVA.
    FactorialAnova,
    /// Repeated-measures ANOVA.
    RepeatedAnova,
    /// PROCESS model 4.
    Mediation,
    /// PROCESS model 1.
    Moderation,
}

/// The menu's groups (as SPSS's Analyze menu).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Descriptive,
    Scale,
    Correlate,
    Regression,
    CompareMeans,
    Nonparametric,
    Crosstabs,
    GeneralLinearModel,
    DimensionReduction,
}

impl Group {
    pub const ALL: [Group; 9] = [
        Group::Descriptive,
        Group::Scale,
        Group::Correlate,
        Group::Regression,
        Group::CompareMeans,
        Group::GeneralLinearModel,
        Group::DimensionReduction,
        Group::Nonparametric,
        Group::Crosstabs,
    ];

    /// The group's name (a catalog key).
    pub fn label(self) -> &'static str {
        use kantor_ui::i18n::tk;
        match self {
            Group::Descriptive => tk("Descriptive Statistics"),
            Group::Scale => tk("Scale"),
            Group::Correlate => tk("Correlate"),
            Group::Regression => tk("Regression"),
            Group::CompareMeans => tk("Compare Means"),
            Group::Nonparametric => tk("Nonparametric Tests"),
            Group::Crosstabs => tk("Crosstabs"),
            Group::GeneralLinearModel => tk("General Linear Model"),
            Group::DimensionReduction => tk("Dimension Reduction"),
        }
    }
}

impl Kind {
    pub const ALL: [Kind; 22] = [
        Kind::Descriptives,
        Kind::Frequencies,
        Kind::Normality,
        Kind::Validity,
        Kind::Reliability,
        Kind::Correlation,
        Kind::Regression,
        Kind::ClassicalAssumptions,
        Kind::OneSampleT,
        Kind::IndependentT,
        Kind::PairedT,
        Kind::Anova,
        Kind::MannWhitney,
        Kind::Wilcoxon,
        Kind::KruskalWallis,
        Kind::Crosstab,
        Kind::Logistic,
        Kind::Mediation,
        Kind::Moderation,
        Kind::FactorialAnova,
        Kind::RepeatedAnova,
        Kind::Factor,
    ];

    pub fn group(self) -> Group {
        match self {
            Kind::Descriptives | Kind::Frequencies | Kind::Normality => Group::Descriptive,
            Kind::Validity | Kind::Reliability => Group::Scale,
            Kind::Correlation => Group::Correlate,
            Kind::Regression
            | Kind::ClassicalAssumptions
            | Kind::Logistic
            | Kind::Mediation
            | Kind::Moderation => Group::Regression,
            Kind::FactorialAnova | Kind::RepeatedAnova => Group::GeneralLinearModel,
            Kind::Factor => Group::DimensionReduction,
            Kind::OneSampleT | Kind::IndependentT | Kind::PairedT | Kind::Anova => {
                Group::CompareMeans
            }
            Kind::MannWhitney | Kind::Wilcoxon | Kind::KruskalWallis => Group::Nonparametric,
            Kind::Crosstab => Group::Crosstabs,
        }
    }

    /// The analysis' name as the menu and the output show it (a catalog
    /// key).
    pub fn label(self) -> &'static str {
        use kantor_ui::i18n::tk;
        match self {
            Kind::Descriptives => tk("Descriptives"),
            Kind::Frequencies => tk("Frequencies"),
            Kind::Normality => tk("Normality Test"),
            Kind::Validity => tk("Validity Test"),
            Kind::Reliability => tk("Reliability Test"),
            Kind::Correlation => tk("Bivariate Correlation"),
            Kind::Regression => tk("Linear Regression"),
            Kind::ClassicalAssumptions => tk("Classical Assumption Tests"),
            Kind::OneSampleT => tk("One-Sample T Test"),
            Kind::IndependentT => tk("Independent-Samples T Test"),
            Kind::PairedT => tk("Paired-Samples T Test"),
            Kind::Anova => tk("One-Way ANOVA"),
            Kind::MannWhitney => tk("Mann-Whitney U Test"),
            Kind::Wilcoxon => tk("Wilcoxon Signed-Rank Test"),
            Kind::KruskalWallis => tk("Kruskal-Wallis Test"),
            Kind::Crosstab => tk("Crosstabs (Chi-Square)"),
            Kind::Logistic => tk("Binary Logistic Regression"),
            Kind::Factor => tk("Factor Analysis"),
            Kind::FactorialAnova => tk("Two-Way ANOVA"),
            Kind::RepeatedAnova => tk("Repeated Measures ANOVA"),
            Kind::Mediation => tk("Mediation (PROCESS Model 4)"),
            Kind::Moderation => tk("Moderation (PROCESS Model 1)"),
        }
    }

    /// The palette's description of the analysis (a catalog key).
    pub fn detail(self) -> &'static str {
        use kantor_ui::i18n::tk;
        match self {
            Kind::Descriptives => tk(
                "Sheets · N, minimum, maximum, mean, standard deviation, skewness and kurtosis of the selected data's columns",
            ),
            Kind::Frequencies => tk(
                "Sheets · frequency tables of respondents' answers and characteristics (gender, age, faculty)",
            ),
            Kind::Normality => {
                tk("Sheets · Kolmogorov-Smirnov (Lilliefors) and Shapiro-Wilk tests of normality")
            }
            Kind::Validity => tk(
                "Sheets · item validity: each item's r against the r table, as SPSS's item-total correlations",
            ),
            Kind::Reliability => {
                tk("Sheets · Cronbach's alpha and Item-Total Statistics of a questionnaire's items")
            }
            Kind::Correlation => {
                tk("Sheets · Pearson or Spearman correlations with their significance")
            }
            Kind::Regression => tk(
                "Sheets · multiple linear regression: Model Summary, ANOVA (F test), Coefficients (t test) and assumption tests",
            ),
            Kind::ClassicalAssumptions => tk(
                "Sheets · residual normality, multicollinearity (VIF), heteroscedasticity (Glejser) and Durbin-Watson in one go",
            ),
            Kind::OneSampleT => tk("Sheets · compare a mean with a test value"),
            Kind::IndependentT => tk("Sheets · compare two groups' means, with Levene's test"),
            Kind::PairedT => {
                tk("Sheets · compare two measurements of the same respondents (before and after)")
            }
            Kind::Anova => tk("Sheets · compare the means of three or more groups, with Tukey HSD"),
            Kind::MannWhitney => tk("Sheets · rank test of two independent groups"),
            Kind::Wilcoxon => tk("Sheets · rank test of two related measurements"),
            Kind::KruskalWallis => tk("Sheets · rank test of three or more groups"),
            Kind::Crosstab => {
                tk("Sheets · crosstabulation of two categorical variables with chi-square tests")
            }
            Kind::Logistic => tk(
                "Sheets · a yes/no outcome: omnibus test, Nagelkerke R², Hosmer-Lemeshow, classification table, Wald and Exp(B)",
            ),
            Kind::Factor => tk(
                "Sheets · KMO and Bartlett, communalities, variance explained, scree plot, rotated loadings (varimax, promax, oblimin)",
            ),
            Kind::FactorialAnova => tk(
                "Sheets · two factors' main effects and interaction (Type III), partial eta squared, Levene, Tukey, profile plot",
            ),
            Kind::RepeatedAnova => tk(
                "Sheets · the same respondents measured three or more times: Mauchly, Greenhouse-Geisser, Bonferroni pairs",
            ),
            Kind::Mediation => tk(
                "Sheets · X → M → Y: direct, indirect and total effects with bootstrap confidence intervals",
            ),
            Kind::Moderation => tk(
                "Sheets · W changes the effect of X on Y: interaction, effects at −1 SD, mean, +1 SD, Johnson-Neyman",
            ),
        }
    }

    /// The analysis without any variables chosen, with its defaults.
    pub fn empty(self) -> Analysis {
        match self {
            Kind::Descriptives => Analysis::Descriptives { variables: vec![] },
            Kind::Frequencies => Analysis::Frequencies { variables: vec![] },
            Kind::Normality => Analysis::Normality {
                variables: vec![],
                by: None,
            },
            Kind::Validity => Analysis::Validity {
                items: vec![],
                criterion: Default::default(),
            },
            Kind::Reliability => Analysis::Reliability { items: vec![] },
            Kind::Correlation => Analysis::Correlation {
                variables: vec![],
                method: Default::default(),
                missing: Default::default(),
            },
            Kind::Regression | Kind::ClassicalAssumptions => Analysis::Regression {
                dependent: String::new(),
                independents: vec![],
                residual_normality: true,
                glejser: true,
                breusch_pagan: false,
                residuals: false,
            },
            Kind::OneSampleT => Analysis::OneSampleT {
                variables: vec![],
                test_value: 0.0,
            },
            Kind::IndependentT => Analysis::IndependentT {
                variables: vec![],
                group: String::new(),
                groups: None,
            },
            Kind::PairedT => Analysis::PairedT { pairs: vec![] },
            Kind::Anova => Analysis::Anova {
                variables: vec![],
                group: String::new(),
                tukey: true,
            },
            Kind::MannWhitney => Analysis::MannWhitney {
                variables: vec![],
                group: String::new(),
                groups: None,
            },
            Kind::Wilcoxon => Analysis::Wilcoxon { pairs: vec![] },
            Kind::KruskalWallis => Analysis::KruskalWallis {
                variables: vec![],
                group: String::new(),
            },
            Kind::Crosstab => Analysis::Crosstab {
                row: String::new(),
                column: String::new(),
            },
            Kind::Logistic => Analysis::Logistic {
                dependent: String::new(),
                independents: vec![],
                cut: None,
            },
            Kind::Factor => Analysis::Factor {
                variables: vec![],
                extraction: Default::default(),
                rotation: Default::default(),
                factors: None,
                iterations: None,
                convergence: None,
                kappa: None,
                delta: None,
                suppress: None,
                sort: true,
            },
            Kind::FactorialAnova => Analysis::FactorialAnova {
                dependent: String::new(),
                factors: vec![],
                tukey: true,
            },
            Kind::RepeatedAnova => Analysis::RepeatedAnova {
                levels: vec![],
                factor: String::new(),
            },
            Kind::Mediation => Analysis::Mediation {
                x: String::new(),
                mediators: vec![],
                y: String::new(),
                covariates: vec![],
                bootstrap: 5000,
                seed: 20_261_201,
            },
            Kind::Moderation => Analysis::Moderation {
                x: String::new(),
                w: String::new(),
                y: String::new(),
                covariates: vec![],
                center: false,
            },
        }
    }
}

/// Which of a regression's assumption tables are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Show {
    /// One-Sample K-S of the residuals.
    #[serde(default = "yes")]
    pub normality: bool,
    /// Tolerance and VIF (multicollinearity).
    #[serde(default = "yes")]
    pub vif: bool,
    /// Glejser's test (heteroscedasticity).
    #[serde(default = "yes")]
    pub glejser: bool,
    /// Durbin–Watson (autocorrelation).
    #[serde(default = "yes")]
    pub durbin_watson: bool,
}

impl Default for Show {
    fn default() -> Self {
        Self {
            normality: true,
            vif: true,
            glejser: true,
            durbin_watson: true,
        }
    }
}

/// One analysis as it ran.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub id: u64,
    pub kind: Kind,
    pub analysis: Analysis,
    /// The significance level (default 0.05).
    #[serde(default)]
    pub alpha: Option<f64>,
    /// Numbers meaning "no answer" (SPSS user-missing values).
    #[serde(default)]
    pub missing_values: Vec<f64>,
    /// The pool's columns it ran on.
    pub columns: Vec<usize>,
    /// Where the data was (`Data!A1:Y101`).
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub show: Show,
    /// When it ran: seconds since 1970 (UTC).
    #[serde(default)]
    pub time: u64,
}

impl Run {
    pub fn alpha(&self) -> f64 {
        self.alpha.filter(|a| *a > 0.0 && *a < 1.0).unwrap_or(0.05)
    }
}

/// A dialog's last choices, kept per workbook so the dialog opens with
/// them next time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    /// The variables in each target box, in the dialog's order.
    #[serde(default)]
    pub boxes: Vec<Vec<String>>,
    #[serde(default)]
    pub pairs: Vec<[String; 2]>,
    /// Option name → value (`alpha`, `missing`, `test_value`, `group1`…).
    #[serde(default)]
    pub options: BTreeMap<String, String>,
}

/// The whole output.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputLog {
    #[serde(default)]
    pub version: u32,
    /// The data the runs used: each column once.
    #[serde(default)]
    pub columns: Vec<Column>,
    #[serde(default)]
    pub runs: Vec<Run>,
    #[serde(default)]
    pub memory: BTreeMap<Kind, Memory>,
    /// The last data range analysed: `(sheet, range)`.
    #[serde(default)]
    pub source: Option<(String, String)>,
    #[serde(default)]
    pub next_id: u64,
    /// What the last Import Questionnaire made (its constructs feed the
    /// Analyze dialogs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub survey: Option<super::survey::SurveyInfo>,
}

/// The columns an analysis reads.
pub fn columns_of(a: &Analysis) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |s: &str| {
        if !s.trim().is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(s)) {
            out.push(s.to_owned());
        }
    };
    match a {
        Analysis::Descriptives { variables }
        | Analysis::Frequencies { variables }
        | Analysis::Correlation { variables, .. }
        | Analysis::OneSampleT { variables, .. } => variables.iter().for_each(|v| add(v)),
        Analysis::Validity { items, .. } | Analysis::Reliability { items } => {
            items.iter().for_each(|v| add(v))
        }
        Analysis::Normality { variables, by } => {
            variables.iter().for_each(|v| add(v));
            if let Some(b) = by {
                add(b);
            }
        }
        Analysis::Regression {
            dependent,
            independents,
            ..
        } => {
            add(dependent);
            independents.iter().for_each(|v| add(v));
        }
        Analysis::IndependentT {
            variables, group, ..
        }
        | Analysis::Anova {
            variables, group, ..
        }
        | Analysis::MannWhitney {
            variables, group, ..
        }
        | Analysis::KruskalWallis { variables, group } => {
            variables.iter().for_each(|v| add(v));
            add(group);
        }
        Analysis::PairedT { pairs } | Analysis::Wilcoxon { pairs } => {
            for [x, y] in pairs {
                add(x);
                add(y);
            }
        }
        Analysis::Crosstab { row, column } => {
            add(row);
            add(column);
        }
        Analysis::Logistic {
            dependent,
            independents,
            ..
        } => {
            add(dependent);
            independents.iter().for_each(|v| add(v));
        }
        Analysis::Factor { variables, .. } => variables.iter().for_each(|v| add(v)),
        Analysis::FactorialAnova {
            dependent, factors, ..
        } => {
            add(dependent);
            factors.iter().for_each(|v| add(v));
        }
        Analysis::RepeatedAnova { levels, .. } => levels.iter().for_each(|v| add(v)),
        Analysis::Mediation {
            x,
            mediators,
            y,
            covariates,
            ..
        } => {
            add(x);
            mediators.iter().for_each(|v| add(v));
            add(y);
            covariates.iter().for_each(|v| add(v));
        }
        Analysis::Moderation {
            x,
            w,
            y,
            covariates,
            ..
        } => {
            add(x);
            add(w);
            add(y);
            covariates.iter().for_each(|v| add(v));
        }
    }
    out
}

/// What [`OutputLog::compute`] gives: the results, or why the analysis
/// couldn't run.
pub type Outcome = Result<AnalysisResult, Note>;

impl OutputLog {
    pub const VERSION: u32 = 1;

    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Nothing worth keeping in the workbook.
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
            && self.memory.is_empty()
            && self.source.is_none()
            && self.survey.is_none()
    }

    /// The pool index of `col` (added when it isn't there yet).
    fn intern(&mut self, col: &Column) -> usize {
        if let Some(i) = self.columns.iter().position(|c| c == col) {
            return i;
        }
        self.columns.push(col.clone());
        self.columns.len() - 1
    }

    /// Record a run of `analysis` on `data` (the columns it reads are
    /// copied into the pool). Returns its index.
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        kind: Kind,
        analysis: Analysis,
        alpha: Option<f64>,
        missing_values: Vec<f64>,
        show: Show,
        source: &str,
        data: &Table,
        time: u64,
    ) -> usize {
        let mut columns = Vec::new();
        for name in columns_of(&analysis) {
            if let Some(col) = data.column(&name) {
                let i = self.intern(col);
                if !columns.contains(&i) {
                    columns.push(i);
                }
            }
        }
        self.version = Self::VERSION;
        self.next_id = self
            .next_id
            .max(self.runs.iter().map(|r| r.id + 1).max().unwrap_or(0));
        let id = self.next_id;
        self.next_id += 1;
        self.runs.push(Run {
            id,
            kind,
            analysis,
            alpha,
            missing_values,
            columns,
            source: source.to_owned(),
            show,
            time,
        });
        self.runs.len() - 1
    }

    /// Delete run `i`; pool columns no other run uses go too.
    pub fn remove(&mut self, i: usize) {
        if i < self.runs.len() {
            self.runs.remove(i);
            self.collect();
        }
    }

    /// Delete every run (the dialogs' memory stays).
    pub fn clear(&mut self) {
        self.runs.clear();
        self.collect();
    }

    /// Drop pool columns no run uses and renumber the runs' references.
    fn collect(&mut self) {
        let mut used = vec![false; self.columns.len()];
        for r in &self.runs {
            for &c in &r.columns {
                if let Some(u) = used.get_mut(c) {
                    *u = true;
                }
            }
        }
        let mut map = vec![usize::MAX; self.columns.len()];
        let mut kept = Vec::new();
        for (i, col) in std::mem::take(&mut self.columns).into_iter().enumerate() {
            if used[i] {
                map[i] = kept.len();
                kept.push(col);
            }
        }
        self.columns = kept;
        for r in &mut self.runs {
            r.columns = r
                .columns
                .iter()
                .filter_map(|&c| map.get(c).copied().filter(|&m| m != usize::MAX))
                .collect();
        }
    }

    /// The data run `i` ran on.
    pub fn data(&self, i: usize) -> Table {
        let Some(run) = self.runs.get(i) else {
            return Table::default();
        };
        Table {
            columns: run
                .columns
                .iter()
                .filter_map(|&c| self.columns.get(c).cloned())
                .collect(),
        }
    }

    /// Run `i`'s results, computed from its data.
    pub fn compute(&self, i: usize) -> Outcome {
        let Some(run) = self.runs.get(i) else {
            return Err(Note::new(
                kantor_stats::codes::INVALID_SPEC,
                &["no such run"],
            ));
        };
        let spec = Spec {
            missing_values: run.missing_values.clone(),
            alpha: run.alpha,
            analyses: vec![run.analysis.clone()],
            ..Spec::default()
        };
        match kantor_stats::run(&self.data(i), &spec) {
            Ok(out) => match out.results.into_iter().next() {
                Some(Entry::Done(r)) => Ok(r),
                Some(Entry::Failed { error, .. }) => Err(error),
                None => Err(Note::new(kantor_stats::codes::INVALID_SPEC, &["no result"])),
            },
            Err(e) => Err(e.0),
        }
    }
}

/// Forty cases of X1, X2, Y and gender, for the module's tests.
#[cfg(test)]
pub(crate) fn sample() -> Table {
    use kantor_stats::Cell;
    let rows: Vec<Vec<Cell>> = (0..40)
        .map(|i| {
            let x1 = (i % 5 + 1) as f64;
            let x2 = ((i * 7) % 5 + 1) as f64;
            let y = x1 * 0.8 + x2 * 0.3 + ((i * 13) % 3) as f64 * 0.5;
            let g = if i % 2 == 0 { "Laki-laki" } else { "Perempuan" };
            vec![
                Cell::Num(x1),
                Cell::Num(x2),
                Cell::Num(y),
                Cell::Text(g.into()),
            ]
        })
        .collect();
    Table::from_rows(
        vec!["X1".into(), "X2".into(), "Y".into(), "gender".into()],
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn runs_keep_their_data_and_round_trip() {
        let data = sample();
        let mut log = OutputLog::default();
        let reg = Analysis::Regression {
            dependent: "Y".into(),
            independents: vec!["X1".into(), "X2".into()],
            residual_normality: true,
            glejser: true,
            breusch_pagan: false,
            residuals: false,
        };
        log.add(
            Kind::Regression,
            reg,
            None,
            vec![],
            Show::default(),
            "Data!A1:D41",
            &data,
            1,
        );
        let t = Analysis::IndependentT {
            variables: vec!["Y".into()],
            group: "gender".into(),
            groups: None,
        };
        log.add(
            Kind::IndependentT,
            t,
            Some(0.05),
            vec![9.0],
            Show::default(),
            "Data!A1:D41",
            &data,
            2,
        );
        // Y is kept once.
        assert_eq!(log.columns.len(), 4);
        assert_eq!(log.runs[1].columns.len(), 2);
        assert!(matches!(log.compute(0), Ok(AnalysisResult::Regression(_))));
        assert!(matches!(
            log.compute(1),
            Ok(AnalysisResult::IndependentT(_))
        ));

        let json = log.to_json();
        let back = OutputLog::from_json(&json).unwrap();
        assert_eq!(back, log);
        assert!(matches!(back.compute(0), Ok(AnalysisResult::Regression(_))));

        // Deleting the regression drops X1 and X2 from the pool.
        let mut log = back;
        log.remove(0);
        assert_eq!(log.columns.len(), 2);
        assert!(matches!(
            log.compute(0),
            Ok(AnalysisResult::IndependentT(_))
        ));
        assert_eq!(log.runs[0].id, 1);
        let next = log.add(
            Kind::Descriptives,
            Analysis::Descriptives {
                variables: vec!["X1".into()],
            },
            None,
            vec![],
            Show::default(),
            "",
            &data,
            3,
        );
        assert_eq!(log.runs[next].id, 2);
    }

    #[std::prelude::v1::test]
    fn a_failing_run_reports_why() {
        let mut log = OutputLog::default();
        log.add(
            Kind::Descriptives,
            Analysis::Descriptives {
                variables: vec!["nope".into()],
            },
            None,
            vec![],
            Show::default(),
            "",
            &sample(),
            0,
        );
        let e = log.compute(0).unwrap_err();
        assert_eq!(e.code, kantor_stats::codes::UNKNOWN_COLUMN);
    }

    #[std::prelude::v1::test]
    fn columns_of_every_analysis() {
        for k in Kind::ALL {
            assert!(columns_of(&k.empty()).is_empty(), "{k:?}");
        }
        let a = Analysis::PairedT {
            pairs: vec![["pre".into(), "post".into()], ["pre".into(), "x".into()]],
        };
        assert_eq!(columns_of(&a), ["pre", "post", "x"]);
    }
}
