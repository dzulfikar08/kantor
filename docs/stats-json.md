# Statistics from JSON: `kantor stats` and the MCP tool `stats_run`

Kantor runs the statistics Indonesian thesis students run in SPSS on survey
data in a workbook, a CSV file or inline data, without a window, and reports
them with SPSS's table and field names: descriptives and frequencies, item
validity and reliability, correlations, normality tests, multiple linear
regression with the classical assumption tests, t-tests, one-way ANOVA,
chi-square crosstabs and rank tests, and (round 2) binary logistic
regression, exploratory factor analysis, two-way and repeated-measures
ANOVA, and mediation and moderation in the style of Hayes' PROCESS. The
engine is the `kantor_stats` crate (no UI, no file access; see decisions
[0009](decisions/0009-statistics.md) and
[0018](decisions/0018-statistics-round-2.md)).

```sh
kantor stats run --spec spec.json --data survey.xlsx              # SPSS-style tables
kantor stats run --spec spec.json --data survey.xlsx --sheet Data --range A1:X251 --json
kantor stats run --spec spec.json --out results.json --save-data prepared.csv
kantor stats schema > stats-json.schema.json
kantor stats import-survey answers.csv -o data.xlsx --lang id   # a Forms export to coded data
```

`kantor stats import-survey` reads a Google Forms or Microsoft Forms export
(.csv or .xlsx), prints what it found in each column (kind, variable name,
construct, Likert scale), the reverse-coding hints and the respondents it
flags, and with `-o` writes a workbook: the answers as they were, the coded
data (`Data`), the codebook and the checks. `--plan-out plan.json` writes the
plan to edit (each column's `kind`, `name`, `construct`, `reverse`, `scale`)
and `--plan plan.json` imports with it. The MCP tool `stats_import_survey`
does the same (`path`, `output`, `lang`, `plan`). See
[decision 0013](decisions/0013-questionnaire-import.md).

The MCP server (`kantor mcp`) offers `stats_run`: the spec's keys as
arguments (`data`, an absolute path or inline data; `sheet`, `range`,
`analyses`, `recode`, `scores`, `missing_values`, `alpha`). It returns the
results JSON below with numbers rounded to six significant digits;
`results_json` writes (or replaces) the full-precision results. The tool's
schema is kept small (the MCP tool list has a size budget), so each
analysis' fields are the ones documented here.

## A spec

```json
{
  "data": "survey.xlsx",
  "missing_values": [9],
  "value_labels": {"gender": {"1": "Laki-laki", "2": "Perempuan"}},
  "recode": [
    {"items": ["X1_1", "X1_2", "X1_3", "X1_4", "X2_1", "X2_2", "X2_3"], "scale": "agree5", "reverse": ["X2_3"]}
  ],
  "scores": [
    {"name": "X1", "items": ["X1_1", "X1_2", "X1_3", "X1_4"]},
    {"name": "X2", "items": ["X2_1", "X2_2", "X2_3"]},
    {"name": "Y", "items": ["Y_1", "Y_2", "Y_3"]}
  ],
  "analyses": [
    {"analysis": "validity", "items": ["X1_1", "X1_2", "X1_3", "X1_4"]},
    {"analysis": "reliability", "items": ["X1_1", "X1_2", "X1_3", "X1_4"]},
    {"analysis": "frequencies", "variables": ["gender", "education"]},
    {"analysis": "descriptives", "variables": ["X1", "X2", "Y"]},
    {"analysis": "regression", "dependent": "Y", "independents": ["X1", "X2"]},
    {"analysis": "independent_t", "variables": ["Y"], "group": "gender"},
    {"analysis": "anova", "variables": ["Y"], "group": "education"},
    {"analysis": "crosstab", "row": "gender", "column": "education"}
  ]
}
```

- `data` (front ends only): a path (relative paths are relative to the spec
  file), `{"file": ..., "sheet": ..., "range": ...}`, or inline data:
  `{"names": ["x", "g"], "rows": [[1, "a"], [2, "b"]]}` or
  `{"columns": [{"name": "x", "values": [1, 2, null]}]}`. `--data`,
  `--sheet` and `--range` override it.
- `missing_values`: numbers that mean "no answer" in every column (SPSS
  user-missing values), such as `9` or `-99`.
- `value_labels`: column → value → label; frequencies, crosstabs and group
  names show the labels.
- `alpha`: the significance level (default `0.05`): the r table's level and
  the (1 − alpha) confidence intervals.
- `recode`: Likert answers to numbers, applied first (see below).
- `scores`: new columns, the `sum` (default) or `mean` of items, missing when
  an item is missing (as SPSS `COMPUTE X1 = X1_1 + X1_2 + …`).
- `analyses`: run in order; one that fails (an unknown column, too few
  cases) is reported in its place and the others still run.

## The data

The first row of the range names the columns; each row below is one case
(respondent). Any format Kantor opens: `.xlsx`, `.xlsm`, `.xls`, `.xlsb`,
`.ods`, `.csv`, `.tsv`. Numbers stay numbers and text stays text, so group
variables can be words (`Laki-laki`, `S1`) and Likert answers can be
recoded. Column names are matched exactly, then ignoring case and outer
spaces. In numeric analyses, text and empty cells are missing values (a
note counts the text cells).

Categories (groups, frequencies, crosstabs) are sorted as SPSS sorts
values: numbers ascending, then text in alphabetical (byte) order. Give
`groups` to choose and order the two groups of a t-test or Mann–Whitney
test.

## Recoding Likert answers

```json
{"items": ["X1_1", "X1_2"], "scale": "agree5", "map": {"Biasa saja": 3}, "reverse": ["X1_2"], "range": [1, 5]}
```

- `scale`: `agree5` (default: Sangat Setuju / SS / Strongly agree = 5,
  Setuju / S / Agree = 4, Netral / N / Ragu-ragu / RR / Kurang Setuju / KS /
  Cukup Setuju / Neutral = 3, Tidak Setuju / TS / Disagree = 2, Sangat Tidak
  Setuju / STS / Strongly disagree = 1), `agree4` (SS 4, S 3, TS 2, STS 1),
  `frequency5` (Selalu, Sering, Kadang-kadang, Jarang, Tidak Pernah; Always …
  Never), `satisfaction5` (Sangat Puas … Sangat Tidak Puas), `custom` (only
  `map`).
- Answers are matched ignoring case, spaces, hyphens and a final full stop;
  "5 - Sangat Setuju" and "4. Setuju" take their leading number; numbers
  already in the column are kept. Other answers become missing values and
  are reported (`unmapped_answer`).
- `reverse`: negatively worded items, x → (min + max) − x, after mapping.
  `range` gives min and max (default: the scale's).

The output's `recode` lists, per column, how many answers were mapped, the
unmapped answers with counts, and whether it was reversed. `--save-data`
writes the data after recodes and scores.

## Analyses and results

Every result has `"analysis"` and `notes` (warnings as `{code, args,
message}`); a failed analysis is `{"analysis", "error": {code, args,
message}}`. Values that can't be computed are `null`. "Sig." values are
two-sided unless a field says otherwise.

| `analysis` | Spec fields | Results (SPSS table) |
|---|---|---|
| `descriptives` | `variables` | `variables[]`: n, missing, minimum, maximum, range, sum, mean, se_mean, median, sd, variance, skewness, se_skewness, kurtosis, se_kurtosis; `valid_n_listwise` (Descriptive Statistics) |
| `frequencies` | `variables` | `tables[]`: rows (value, label, frequency, percent, valid_percent, cumulative_percent), valid, missing, total |
| `validity` | `items`, `criterion` (`pearson` default, or `corrected`) | n, df, alpha, `r_table`, `items[]`: r, sig, corrected_r, valid |
| `reliability` | `items` | alpha, alpha_standardized, mean_inter_item_r, item_statistics, `item_total[]` (scale_mean_if_deleted, scale_variance_if_deleted, corrected_item_total_r, squared_multiple_r, alpha_if_deleted), scale (Reliability Statistics, Item-Total Statistics) |
| `correlation` | `variables`, `method` (`pearson`, `spearman`), `missing` (`pairwise`, `listwise`) | `r`, `sig`, `n` matrices (Correlations) |
| `normality` | `variables`, `by` (a group column) | `tests[]`: n, mean, sd, ks_statistic, ks_positive, ks_negative, ks_df, ks_sig, ks_sig_lower_bound, ks_z, ks_asymp_sig, sw_statistic, sw_df, sw_sig (Tests of Normality; One-Sample K-S) |
| `regression` | `dependent`, `independents` (alias `predictors`), `residual_normality`, `glejser`, `breusch_pagan` (all default true), `residuals` (default false) | predictors, excluded, n, summary (r, r_square, adjusted_r_square, se_estimate, durbin_watson), anova, `coefficients[]` (term, b, se, beta, t, sig, ci_lower, ci_upper, tolerance, vif), residual_statistics, residual_normality, glejser, breusch_pagan, residuals |
| `one_sample_t` | `variables`, `test_value` | `tests[]`: n, mean, sd, se_mean, t, df, sig, sig_one_sided, mean_difference, ci_lower, ci_upper, cohen_d |
| `independent_t` | `variables`, `group`, `groups` | `tests[]`: group_statistics, levene (f, df1, df2, sig), equal_variances, unequal_variances (t, df, sig, sig_one_sided, mean_difference, se_difference, ci_lower, ci_upper), cohen_d |
| `paired_t` | `pairs` (`[[a, b]]`) | `tests[]`: first, second, n, correlation, correlation_sig, mean, sd, se_mean (of a − b), t, df, sig, ci_lower, ci_upper, cohen_d |
| `anova` | `variables`, `group` (alias `factor`), `tukey` (default true) | `tests[]`: descriptives (per group and Total), levene, levene_median, between/within/total ss, df, ms, f, sig, eta_squared, `tukey[]` (group_i, group_j, mean_difference, se, sig, ci_lower, ci_upper) |
| `crosstab` | `row`, `column` | categories, counts, expected, totals, n, pearson, continuity_correction (2 × 2), likelihood_ratio, fisher (2 × 2), linear_by_linear, cells_expected_below_5, min_expected, phi, cramers_v, contingency_coefficient |
| `mann_whitney` | `variables`, `group`, `groups` | `tests[]`: ranks, u, w, z, sig, exact_sig |
| `wilcoxon` | `pairs` | `tests[]`: negative, positive (n, mean_rank, sum_of_ranks), ties, total, z, sig, based_on |
| `kruskal_wallis` | `variables`, `group` | `tests[]`: ranks, h, df, sig |
| `logistic` | `dependent` (two values), `independents` (alias `predictors`), `cut` (default 0.5) | n, missing, encoding (the values coded 0 and 1), block0 (minus2ll, classification, constant, `score[]`, overall_score), omnibus (chi_square, df, sig), summary (minus2ll, cox_snell, nagelkerke, iterations), hosmer_lemeshow (chi_square, df, sig, `groups[]`), classification (cut, counts[observed][predicted], percent_correct, overall), `coefficients[]` (term, b, se, wald, df, sig, exp_b, ci_lower, ci_upper; the constant last) |
| `factor` | `variables`, `extraction` (`pc`, `paf`), `rotation` (`none`, `varimax` default, `promax`, `oblimin`), `factors` (default: eigenvalues over 1), `iterations` (25), `convergence` (0.001), `kappa` (4), `delta` (0), `suppress`, `sort` (display) | n, kmo, msa, bartlett (chi_square, df, sig), determinant, `communalities[]` (initial, extraction), `initial[]` / `extracted[]` / `rotated_ss[]` (total, percent, cumulative), factors, iterations, loadings (one row per variable), rotated (or the pattern matrix), structure, factor_correlations, sorted (the order "sorted by size") |
| `factorial_anova` | `dependent`, `factors` (two or three columns), `tukey` (default true) | levels, n, `descriptives[]` (levels, mean, sd, n; `Total` rows), levene, levene_median, `effects[]` (source, ss, df, ms, f, sig, partial_eta_squared: Corrected Model, Intercept, A, B, A * B, Error, Total, Corrected Total), r_square, adjusted_r_square, `post_hoc[]` (factor, rows as `tukey`), profile (cell means: first factor × second) |
| `repeated_anova` | `levels` (columns, in order), `factor` (its name) | n, `descriptives[]`, `multivariate[]` (test, value, f, df1, df2, sig, partial_eta_squared), mauchly (w, chi_square, df, sig, greenhouse_geisser, huynh_feldt, lower_bound), `within[]` / `within_error[]` (correction, ss, df, ms, f, sig, partial_eta_squared), `contrasts[]` (Linear, Quadratic, …), intercept, between_error, `pairwise[]` (level_i, level_j, mean_difference, se, sig, ci_lower, ci_upper; Bonferroni) |
| `mediation` | `x`, `mediators` (one or more, parallel), `y`, `covariates`, `bootstrap` (5000), `seed` | n, `models[]` (each mediator's, then Y's: outcome, r, r_square, mse, f, df1, df2, p, `coefficients[]` term, coeff, se, t, p, llci, ulci), total_model, total_effect, direct_effect, `indirect[]` (mediator or TOTAL, effect, boot_se, boot_llci, boot_ulci), `sobel[]` |
| `moderation` | `x`, `w`, `y`, `covariates`, `center` (default false) | n, model (terms constant, x, w, Int_1, covariates), interaction (r2_change, f, df1, df2, p), w_values (`sd` or `values`), `conditional[]` (w, effect, se, t, p, llci, ulci), johnson_neyman (`points[]`: value, percent_below, percent_above; `table[]`) |

`regression` also returns `durbin_watson_test`: d, sig (P(D ≤ d), against
positive autocorrelation), method (`exact` below 100 cases, else `normal`),
lower and upper (the Durbin–Watson table's dL and dU at `alpha`, one-sided),
k (coefficients with the constant) and n.

Missing values are handled as SPSS does by default: per variable in
descriptives, frequencies and t-tests; pairwise in correlations (unless
`listwise`) and per pair in paired tests; listwise over the items in
validity and reliability, over the variables of a normality test (Explore's
default), and over the dependent and predictors in a regression.

### What the numbers are

- **Skewness and kurtosis** are SPSS's (Fisher's G1 and G2, "type 2"), with
  SPSS's standard errors. R's `e1071` default (type 3) differs.
- **Validity**: Pearson r of each item with the total of the items (the
  "r hitung" of SPSS Correlations with a TOTAL variable), compared with
  the r table: r_table = t / √(df + t²), t the two-tailed t quantile at
  `alpha` with df = n − 2 (0.1577 for n = 155 at 0.05). `valid` is r >
  r_table, which is the same as r positive and Sig. < alpha.
  `criterion: "corrected"` uses the corrected item–total correlation instead.
- **Reliability**: Cronbach's alpha, alpha on standardized items, and the
  Item-Total Statistics as SPSS RELIABILITY prints them. A negative alpha
  adds the note `negative_alpha` (reverse-coded items not reversed?).
- **K-S (Lilliefors)**: D against the normal with the sample mean and SD;
  `ks_sig` uses Dallal & Wilkinson's (1986) approximation (as SPSS and
  `nortest`); above 0.2 it is 0.200 with `ks_sig_lower_bound: true` (SPSS's
  ".200*, a lower bound of the true significance"). `ks_z` (√n·D) and
  `ks_asymp_sig` (the Kolmogorov distribution, parameters treated as known)
  are what the One-Sample K-S test printed up to SPSS 26 ("Asymp. Sig.
  (2-tailed)"), the value many Indonesian theses quote; SPSS 27 and later
  print the Lilliefors-corrected value there.
- **Shapiro–Wilk**: Royston's (1995) algorithm, 3 to 5000 cases.
- **Regression** sweeps the correlation matrix in the predictors' order, as
  SPSS: a predictor with tolerance below 0.0001 (a linear combination of
  the ones before it) is left out and listed in `excluded`. Durbin–Watson
  uses the rows in data order. Residual normality is the K-S and
  Shapiro–Wilk of the unstandardized residuals. Glejser regresses |e| on the
  predictors (`glejser.coefficients`: a Sig. below alpha suggests
  heteroscedasticity). `breusch_pagan`: the original statistic (explained
  SS of e²/σ̂² over 2), Koenker's studentized n·R² (`lmtest::bptest`'s
  default) and the F test of the same auxiliary regression.
- **t-tests**: `sig_one_sided` is half the two-sided value (SPSS 27+'s
  "One-Sided p"). Levene's test is based on the mean (SPSS); `anova` also
  gives the median-based one (`car::leveneTest`'s default). The independent
  test's mean difference is the first group minus the second; the paired
  test's is first − second (SPSS T-TEST PAIRS).
- **Tukey HSD**: every ordered pair (I, J) as SPSS lists them, with
  Sig. from the studentized range distribution and its quantile for the
  interval (integrated numerically; R's `qtukey` stops at 4 digits).
- **Chi-square**: Pearson; continuity correction (Yates) and Fisher's exact
  test for 2 × 2 tables (Exact Sig. 2-sided: tables no more likely than the
  observed one; 1-sided: the smaller tail); likelihood ratio;
  linear-by-linear association (N − 1)r² on the values (numbers) or the
  category order (text); phi (signed for 2 × 2), Cramér's V, contingency
  coefficient; a note when cells have expected counts below 5.
- **Mann–Whitney**: U is the smaller U; W is the rank sum of the smaller
  group (of the group with the smaller U when the sizes are equal); Z and
  its Sig. are corrected for ties, without continuity correction.
  `exact_sig` (2 × one-tailed, not corrected for ties) is given when
  n1·n2 ≤ 400 and n1·n2/2 + min(n1, n2) ≤ 220.
- **Wilcoxon**: differences second − first (SPSS ranks "b − a"); zero
  differences are ties and left out; Z uses the smaller rank sum
  (`based_on`), corrected for ties.
- **Kruskal–Wallis**: H corrected for ties, chi-square with k − 1 df.
- **Durbin–Watson**: dL and dU are the critical values of the bounding
  statistics (Savin & White's tables, computed with Imhof's integral, so
  any n, k and alpha); `sig` is exact (Imhof, from the eigenvalues of
  M·A·M) below 100 cases and the normal approximation with D's exact mean
  and variance from 100 on, as `lmtest::dwtest`.
- **Logistic regression** (SPSS LOGISTIC REGRESSION, Enter): Newton–Raphson
  to convergence; the dependent's lower value (numbers ascending, then text
  alphabetically) is coded 0. Block 0's score tests are Rao's score
  statistics. Exp(B)'s interval is exp(B ± z·SE). Hosmer–Lemeshow: cases
  sorted by predicted probability, ties kept together, a group closed when
  it reaches the next tenth of the cases (SPSS's "deciles of risk"),
  chi-square with g − 2 df. The classification predicts 1 above `cut`.
- **Factor analysis** (SPSS FACTOR, listwise): KMO and each variable's MSA
  from the anti-image correlations; Bartlett's χ² = −(n − 1 − (2p + 5)/6)
  ln|R|. Principal axis factoring starts from squared multiple
  correlations and stops when no communality changes by `convergence` or
  more (SPSS's .001, 25 iterations). Unrotated factors are reflected so
  their loadings sum positive. Varimax (Kaiser normalization) rotates
  pairs of factors to full convergence, then reflects and orders the
  factors by their sums of squared loadings, as SPSS. Promax is SPSS's
  (row-normalized varimax target raised to `kappa`); direct oblimin
  minimizes the oblimin criterion with `delta` (gradient projection), and
  oblique factors are reflected to positive sums. Oblique rotation sums of
  squared loadings are the structure matrix's.
- **Two-way ANOVA** (SPSS UNIANOVA): Type III sums of squares by effect
  coding (every cell needs cases); partial eta² = SS / (SS + SS error);
  Levene across the cells; Tukey HSD on a factor's observed means with the
  model's error mean square (SPSS's Post Hoc Tests).
- **Repeated measures** (SPSS GLM, one within-subjects factor): Mauchly's W
  of the orthonormal polynomial contrasts with SPSS's chi-square
  approximation (R's `mauchly.test` omits its ω₂ term, a difference in the
  fourth decimal); Greenhouse–Geisser, Huynh–Feldt (1976, capped at 1) and
  lower-bound epsilons; the multivariate tests are Hotelling's T² (one
  factor: all four give the same F); pairwise comparisons are paired t
  tests with Bonferroni-adjusted Sig. and intervals.
- **PROCESS models 4 and 1**: OLS with t-based intervals; indirect effects
  aⱼbⱼ with percentile bootstrap intervals (cases resampled with a seeded
  generator, so a run repeats; the bounds are the ⌈Bα/2⌉-th and
  (⌊B(1 − α/2)⌋ + 1)-th sorted estimates) and Sobel's test; moderation's
  conditional effects at W's mean ± 1 SD (or its two values) and the
  Johnson–Neyman points where X's effect is just significant, with a table
  over W's range.

### Codes

Errors and notes carry a `code` and `args` so the Sheets UI can word them in
Indonesian; `message` is the English text. `unknown_column` [column],
`text_as_missing` [column, count], `too_few_cases` [what, n, minimum],
`constant` [column], `no_variables` [analysis], `two_groups` [group, found],
`min_groups` [group, found], `group_not_found` [group, value],
`collinear_excluded` [predictor, tolerance], `no_predictors`,
`negative_alpha`, `sw_range` [column, n], `expected_below_5` [cells,
percent, minimum], `unmapped_answer` [column, answer, count], `all_ties`
[first, second], `single_case_group` [group], `invalid_spec` [detail],
`no_residual_df` [cases, predictors], `reverse_without_range` [column],
`two_values` [column, found], `not_converged` [what], `separation`,
`not_positive_definite`, `extraction_iterations` [iterations], `heywood`,
`one_factor`, `empty_cell`.

## Validation

`crates/kantor_stats/tests/goldens.rs` compares every result with R
(`tools/stats/goldens.R`: stats, car, nortest, lmtest, psych, GPArotation)
on mtcars, ToothGrowth, sleep, a synthetic 160-respondent questionnaire
with text answers, a reversed item and missing values, and synthetic data
for logistic regression, factor analysis, repeated measures and PROCESS,
to 10⁻⁶ (Tukey intervals to 10⁻⁴, Durbin–Watson's exact p to 10⁻⁵;
bootstrap intervals aren't compared). `tests/spss_refs.rs` checks SPSS's own printed output for the UCLA
hsb2 examples (t-tests, Mann–Whitney, chi-square with Fisher, ANOVA,
Kruskal–Wallis, Wilcoxon, multiple regression, correlations) to the last
printed digit. CI regenerates the goldens with R and runs both.
