//! Errors and notes as codes with arguments, so a front end words them in
//! its own language (the Sheets UI in Indonesian); the English text is kept
//! beside them for the CLI, MCP and agent tools.

use serde::Serialize;

/// Message codes. Arguments are listed after each.
pub mod codes {
    /// A column the spec names isn't in the data. [column]
    pub const UNKNOWN_COLUMN: &str = "unknown_column";
    /// Text cells in a numeric column, read as missing. [column, count]
    pub const TEXT_AS_MISSING: &str = "text_as_missing";
    /// Too few valid cases. [what, n, minimum]
    pub const TOO_FEW_CASES: &str = "too_few_cases";
    /// The variable has the same value in every case. [column]
    pub const CONSTANT: &str = "constant";
    /// The spec lists no variables or items. [analysis]
    pub const NO_VARIABLES: &str = "no_variables";
    /// A test needs exactly two groups. [group column, found]
    pub const TWO_GROUPS: &str = "two_groups";
    /// A test needs at least two groups. [group column, found]
    pub const MIN_GROUPS: &str = "min_groups";
    /// A group value given in the spec has no cases. [group column, value]
    pub const GROUP_NOT_FOUND: &str = "group_not_found";
    /// A predictor left out for collinearity (tolerance below 0.0001). [predictor, tolerance]
    pub const COLLINEAR_EXCLUDED: &str = "collinear_excluded";
    /// No predictor could enter the regression. []
    pub const NO_PREDICTORS: &str = "no_predictors";
    /// Cronbach's alpha is negative: the average covariance between items is negative (reverse-coded items?). []
    pub const NEGATIVE_ALPHA: &str = "negative_alpha";
    /// Shapiro–Wilk needs 3 to 5000 cases. [column, n]
    pub const SW_RANGE: &str = "sw_range";
    /// Cells of a crosstab with expected counts below 5. [cells, percent, minimum expected]
    pub const EXPECTED_BELOW_5: &str = "expected_below_5";
    /// A Likert answer that isn't on the scale, read as missing. [column, answer, count]
    pub const UNMAPPED_ANSWER: &str = "unmapped_answer";
    /// Every pair of values is equal (Wilcoxon). [first, second]
    pub const ALL_TIES: &str = "all_ties";
    /// A group has a single case (no variance within it). [group]
    pub const SINGLE_CASE_GROUP: &str = "single_case_group";
    /// The spec is malformed. [detail]
    pub const INVALID_SPEC: &str = "invalid_spec";
    /// The regression has no residual degrees of freedom. [cases, predictors]
    pub const NO_RESIDUAL_DF: &str = "no_residual_df";
    /// An item reversed without a known scale range. [column]
    pub const REVERSE_WITHOUT_RANGE: &str = "reverse_without_range";
    /// The dependent of a logistic regression needs exactly two values. [column, found]
    pub const TWO_VALUES: &str = "two_values";
    /// An iterative estimate didn't converge. [what]
    pub const NOT_CONVERGED: &str = "not_converged";
    /// Every predicted probability is 0 or 1 (complete separation). []
    pub const SEPARATION: &str = "separation";
    /// The correlation matrix isn't positive definite (KMO and SMC not computed). []
    pub const NOT_POSITIVE_DEFINITE: &str = "not_positive_definite";
    /// Principal axis factoring didn't converge in the iterations allowed. [iterations]
    pub const EXTRACTION_ITERATIONS: &str = "extraction_iterations";
    /// A communality above 1 (Heywood case). []
    pub const HEYWOOD: &str = "heywood";
    /// Only one factor was extracted, so it can't be rotated. []
    pub const ONE_FACTOR: &str = "one_factor";
    /// A combination of factor levels has no cases. []
    pub const EMPTY_CELL: &str = "empty_cell";
}

/// The English text of a message.
pub fn english(code: &str, args: &[String]) -> String {
    let a = |i: usize| args.get(i).map(String::as_str).unwrap_or("?");
    match code {
        codes::UNKNOWN_COLUMN => format!("there is no column called {}", a(0)),
        codes::TEXT_AS_MISSING => format!(
            "{}: {} cell(s) hold text and were read as missing values",
            a(0),
            a(1)
        ),
        codes::TOO_FEW_CASES => format!(
            "{}: {} valid case(s); at least {} are needed",
            a(0),
            a(1),
            a(2)
        ),
        codes::CONSTANT => format!("{} has the same value in every case", a(0)),
        codes::NO_VARIABLES => format!("{}: no variables given", a(0)),
        codes::TWO_GROUPS => format!(
            "{} has {} group(s); this test compares exactly two (give `groups`)",
            a(0),
            a(1)
        ),
        codes::MIN_GROUPS => format!("{} has {} group(s); at least two are needed", a(0), a(1)),
        codes::GROUP_NOT_FOUND => format!("{} has no cases with the value {}", a(0), a(1)),
        codes::COLLINEAR_EXCLUDED => format!(
            "{} was left out of the regression: tolerance {} is below 0.0001 (it is a linear combination of the other predictors)",
            a(0),
            a(1)
        ),
        codes::NO_PREDICTORS => "no predictor could enter the regression".to_owned(),
        codes::NEGATIVE_ALPHA => "Cronbach's alpha is negative because the average covariance between items is negative: check for items that should be reverse-coded".to_owned(),
        codes::SW_RANGE => format!(
            "{}: Shapiro-Wilk needs 3 to 5000 cases ({} given)",
            a(0),
            a(1)
        ),
        codes::EXPECTED_BELOW_5 => format!(
            "{} cell(s) ({}%) have an expected count below 5; the minimum expected count is {}",
            a(0),
            a(1),
            a(2)
        ),
        codes::UNMAPPED_ANSWER => format!(
            "{}: the answer \"{}\" ({} time(s)) isn't on the scale and was read as missing",
            a(0),
            a(1),
            a(2)
        ),
        codes::ALL_TIES => format!("{} and {} are equal in every case", a(0), a(1)),
        codes::SINGLE_CASE_GROUP => format!("group {} has only one case", a(0)),
        codes::INVALID_SPEC => format!("the analysis spec is invalid: {}", a(0)),
        codes::NO_RESIDUAL_DF => format!(
            "{} case(s) are too few for {} predictor(s): no residual degrees of freedom",
            a(0),
            a(1)
        ),
        codes::REVERSE_WITHOUT_RANGE => format!(
            "{}: can't reverse-code without the scale's range (give `range`)",
            a(0)
        ),
        codes::TWO_VALUES => format!(
            "{} has {} value(s); logistic regression needs a dependent with exactly two (such as 0/1 or yes/no)",
            a(0),
            a(1)
        ),
        codes::NOT_CONVERGED => format!(
            "{}: the estimates did not converge; the results may not be reliable",
            a(0)
        ),
        codes::SEPARATION => "every predicted probability is 0 or 1: a predictor separates the two groups completely, so the coefficients aren't reliable".to_owned(),
        codes::NOT_POSITIVE_DEFINITE => "the correlation matrix is not positive definite (a variable is a linear combination of others): KMO can't be computed".to_owned(),
        codes::EXTRACTION_ITERATIONS => format!(
            "principal axis factoring did not converge in {} iterations; the loadings shown are from the last one",
            a(0)
        ),
        codes::HEYWOOD => "a communality is above 1 (a Heywood case): fewer factors or principal components may suit the data better".to_owned(),
        codes::ONE_FACTOR => "only one factor was extracted, so the solution can't be rotated".to_owned(),
        codes::EMPTY_CELL => "a combination of the factors' levels has no cases; every cell needs at least one".to_owned(),
        other => format!("{other} {}", args.join(" ")),
    }
}

/// A message: its code, arguments and English text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Note {
    pub code: &'static str,
    pub args: Vec<String>,
    pub message: String,
}

impl Note {
    pub fn new(code: &'static str, args: &[&str]) -> Self {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        Self {
            code,
            message: english(code, &args),
            args,
        }
    }
}

/// Why an analysis couldn't run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Error(pub Note);

impl Error {
    pub fn new(code: &'static str, args: &[&str]) -> Self {
        Self(Note::new(code, args))
    }

    pub fn code(&self) -> &'static str {
        self.0.code
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.message)
    }
}

impl std::error::Error for Error {}
