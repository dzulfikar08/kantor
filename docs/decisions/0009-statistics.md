# 0009: SPSS-style statistics are a pure Rust engine inside Kantor

- **Status:** accepted (2026-11-29). Phase 1: the engine (`crates/kantor_stats`), `kantor stats`, the MCP tool `stats_run`, goldens from R and SPSS reference output. Phase 2 (a Sheets "Analyze" menu with dialogs and an output view) builds on it.
- **Decides:** how Kantor computes the statistics Indonesian S1 theses report, and how closely it follows SPSS.

## Context

Most Indonesian undergraduate theses with a questionnaire run the same chain in SPSS: item validity (item–total r against the r table) and Cronbach's alpha, descriptives and frequencies of the respondents, the classical assumption tests (normality of residuals by one-sample K-S, multicollinearity by VIF, heteroscedasticity by Glejser), multiple regression with t and F tests and R², and sometimes t-tests, ANOVA, chi-square or rank tests. Supervisors compare the tables with SPSS's, cell by cell, and SPSS is expensive (or pirated). Kantor already opens the questionnaire workbook (Google Forms exports, with text answers) and writes the thesis; PLS-SEM ([0006](0006-pls-sem.md)) covered the SmartPLS half of the theses, this covers the SPSS half.

## Options

- **A plugin or an external runtime (R, Python with statsmodels/pingouin)**: Kantor doesn't ship one, students can't install one, and the results would follow R's or Python's conventions, not SPSS's. A plugin system for this alone isn't worth it.
- **PSPP's code**: GPL-3, C; it can't be taken into an AGPL Rust codebase as is, and its tables differ from SPSS's in places anyway.
- **A statistics crate** (statrs for distributions): MIT and fine for `deny.toml`, but it lacks the studentized range (Tukey), the Kolmogorov and Lilliefors distributions and Shapiro–Wilk, and its tail probabilities are computed as 1 − CDF, which loses the small p values SPSS prints as `.000` but a report may want. Writing the few distribution functions needed is less code than adapting around it, and keeps the engine dependency-free.
- **Write the engine from the published methods, built in** (chosen): the formulas are textbook (and SPSS's algorithms documents describe which variant SPSS uses); R is only *run* to make reference values.

## Decision

**Engine** (`kantor_stats`): no UI, no file access, no dependencies beyond serde, so it can build for WASM. Pure functions over a `Table` (named columns of `Cell`s: number, text or missing), a `Context` (user-missing codes, value labels, alpha) and a serialisable `Analysis`; every result is a `Serialize` struct with SPSS's table and field names. No progress callbacks are needed: the slowest analysis (Tukey HSD's numerical integration) takes milliseconds.

- Distributions (`dist`): normal (Cody's erfc, Acklam's quantile, shared with `kantor_pls`), t and F through the incomplete beta function, chi-square through the incomplete gamma function, all with direct upper tails; the studentized range by Gauss–Legendre quadrature of its double integral (Copenhaver & Holland's representation; agrees with R's `ptukey` to 10⁻¹⁰) and its quantile by root finding; the Kolmogorov limiting distribution; Dallal & Wilkinson's Lilliefors approximation. Quantiles by bracketing and the Illinois method.
- Analyses: descriptives, frequencies, validity, reliability, correlation, normality, regression, one-sample/independent/paired t, one-way ANOVA with Tukey HSD, crosstab, Mann–Whitney, Wilcoxon, Kruskal–Wallis (docs/stats-json.md lists every field). A failing analysis is reported in place; the others still run.
- Data preparation: `recode` maps Likert text (Indonesian words and abbreviations, English; 5- and 4-point agreement, frequency and satisfaction scales; custom maps; reverse coding), `add_score` makes totals. Both are public so the phase-2 UI can offer them as data steps.
- Messages: errors and notes are `{code, args, message}`; the UI translates the codes, the CLI and MCP keep the English text.

**SPSS compatibility choices** (where SPSS and R's defaults differ, Kantor follows SPSS):

- Skewness and kurtosis are G1/G2 ("type 2") with SPSS's standard errors; R's `e1071` defaults to type 3.
- Levene's test is based on the mean (SPSS); `car::leveneTest` defaults to the median (also given, as `levene_median`, for ANOVA).
- K-S normality: Explore's "Lilliefors Significance Correction" uses Dallal & Wilkinson's approximation and prints `.200*` (a lower bound) above 0.2; Kantor does the same. The one-sample K-S of SPSS 26 and earlier (what most theses quote, on residuals) used the Kolmogorov distribution with estimated parameters (`ks_asymp_sig`); SPSS 27+ prints the Lilliefors value there. Both are returned. `nortest::lillie.test` switches to Stephens' formula above 0.1; SPSS (and Kantor) keep Dallal–Wilkinson up to 0.2, so the goldens compare Lilliefors p values only below 0.1.
- Shapiro–Wilk is Royston's (1995) AS R94 for 3–5000 cases, as SPSS and R.
- Mann–Whitney and Wilcoxon: no continuity correction (R's `wilcox.test` corrects by default); ties-corrected Z; SPSS's U (the smaller), W (rank sum of the smaller group) and "based on negative/positive ranks"; Wilcoxon ranks second − first. The exact Mann–Whitney significance is SPSS's "2 × one-tailed, not corrected for ties" for small samples.
- Spearman's significance uses the t approximation (SPSS); R's `cor.test` uses an exact or Edgeworth method for small samples without ties unless `exact = FALSE`.
- Regression sweeps the correlation matrix and leaves out predictors with tolerance below 0.0001, as SPSS, instead of failing or returning NA (R).
- Tukey HSD lists every ordered pair (SPSS), not each pair once (R); its intervals use an accurate quantile (R's `qtukey` stops at about four digits).
- Chi-square: Yates' correction and Fisher's test for 2 × 2 tables, likelihood ratio and linear-by-linear association as SPSS CROSSTABS prints them; Fisher's one-sided value is the smaller tail.
- Missing values: user-missing codes as SPSS; per-analysis deletion as SPSS's defaults (listwise for RELIABILITY, EXAMINE and REGRESSION, pairwise for CORRELATIONS).

**Front ends** (`crates/kantor`): `agent::stats` reads the data through the Sheets engine (numbers and text kept apart, so group names and Likert answers survive), runs the engine and prints SPSS-layout text tables. `kantor stats run|schema` and the MCP tool `stats_run` (one tool with an `analysis` discriminator per entry, to keep the tool list small) call it.

**Validation**: `tools/stats/goldens.R` makes the test data (R's mtcars, ToothGrowth and sleep, and a synthetic 160-respondent questionnaire with text answers, a reverse-coded item, blanks, a user-missing code and off-scale answers) and computes every analysis with R's reference functions (stats; car 3.1-5; nortest 1.0-4; lmtest 0.9-40; psych 2.6.9; R 4.5.3), asking for SPSS's variant where they differ. The goldens are committed, compared leaf by leaf to 10⁻⁶ relative, and CI regenerates them from R (pinned through a Posit Package Manager snapshot) and checks the engine against the fresh ones. `tests/spss_refs.rs` checks SPSS's own printed output on UCLA OARC's public hsb2 examples (one-sample, independent and paired t, Mann–Whitney, chi-square with Fisher, ANOVA, Kruskal–Wallis, Wilcoxon, multiple regression, correlations) to the last printed digit; CI downloads the dataset.

## Consequences

- Results agree with R to 10⁻⁶ wherever R and SPSS compute the same thing, and with SPSS's printed values to the last digit on the reference examples.
- Known differences from SPSS, kept and documented: Lilliefors p values between 0.1 and 0.2 come from Dallal–Wilkinson's formula, which SPSS's table may round differently in the third decimal; no exact or Monte Carlo significance for K-S (SPSS Exact Tests module); the rule for which group's rank sum is Mann–Whitney's W when both groups are the same size isn't documented by SPSS (Kantor takes the group with the smaller U); frequencies list user-missing codes only in the missing total, not one row per code; Tukey's homogeneous subsets table isn't produced; Cohen's d uses the pooled SD (SPSS 27+ also offers Hedges' correction).
- Not done yet: logistic regression, factor analysis (EFA, KMO and Bartlett), repeated-measures and factorial ANOVA, ANCOVA, mediation and moderation (PROCESS), McNemar, Friedman and the sign test, weights; the Durbin–Watson bounds (dL, dU) aren't tabulated, so the Output tab's autocorrelation line uses the 1.5–2.5 rule of thumb and says to compare with the table.
- Field's "Discovering Statistics Using SPSS" datasets weren't used: they aren't openly licensed; UCLA's hsb2 examples cover the same tests.
- The Sheets UI only needs `kantor_stats::run_analysis` on a `Table` read from the selection, the `recode`/`add_score` data steps, and a renderer for the result structs (the CLI's text tables show the layout).
- Phase 2 (`crates/sheets_ui/src/stats`): Analyze ▸ dialogs, the Output tab and the reports. The output is kept in the workbook as JSON in a custom XML part (`sheets_engine::stats_output`, as the PLS-SEM models): each run's spec, options and a copy of the columns it read (a pool, each column once). Results aren't stored: they are computed again from that copy when the workbook opens, so the output shows what it showed even after the sheet's data changed, reads the same in either interface language, and needs no `Deserialize` on the result structs (whose `NaN`s JSON can't hold). JSON numbers are parsed with serde_json's `float_roundtrip`, so the recomputed results are identical. Tables are rendered from the results in the output's language (`stats::render`); the report (docs JSON, APA tables with rules only) and the workbook export (sheets JSON) are built from the same tables and written by the app's builders (`StatsHooks`). Clipboard copies are tab-separated text only: GPUI's clipboard has no HTML flavour, so a table pasted into Word lands as text, not as a table.
