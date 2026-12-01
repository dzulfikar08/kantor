# PLS-SEM from JSON: `kantor pls` and the MCP tool `pls_run`

Kantor estimates partial least squares structural equation models (PLS-SEM,
what SmartPLS does) on survey data in a workbook or CSV file, without a
window: PLS or consistent PLS (PLSc), the measurement model's reliability
and validity, the structural model's paths, R², f² and effects, model fit,
and bootstrap inference. The engine is the `kantor_pls` crate (no UI, no
file access; see [decision 0006](decisions/0006-pls-sem.md)).

```sh
kantor pls check --model model.json --data survey.xlsx           # the model against the data
kantor pls run   --model model.json --data survey.xlsx            # estimate, print a summary
kantor pls run   --model model.json --data survey.xlsx --sheet Data --range A1:X251 \
                 --bootstrap 5000 --seed 7 --out report.docx --out results.xlsx --lang id
kantor pls run   --model model.json --data survey.csv --json      # the summary as JSON
kantor pls run   --model model.json --data survey.xlsx --bootstrap 5000 \
                 --predict --ipma LOY --ipma-scale 1,5 --mga gender --fimix 3 --out report.docx
kantor pls schema > pls-json.schema.json
```

The MCP server (`kantor mcp`) offers `pls_run` with the same arguments
(absolute paths; `check: true` runs `check` instead), and Paparan AI's agent has a `pls` tool on the
files of its work folder. `pls_run` returns the summary below; its `report`,
`workbook` and `results_json` arguments write the files.

## The data

The first row of the range names the columns; each row below is one case
(respondent). Any format Kantor opens: `.xlsx`, `.xlsm`, `.xls`, `.xlsb`,
`.ods`, `.csv`, `.tsv`. Empty cells are missing values, and so is text in a
column (`check` counts it). A code such as `-99` is missing with
`missing_value`. Missing values are handled by **listwise deletion** (the
default: rows with a missing value in any indicator the model uses are left
out) or **mean replacement** (`missing: "mean"`, SmartPLS's default).

## The model

```json
{
  "constructs": [
    {"name": "IMAG", "indicators": ["IMAG1", "IMAG2", "IMAG3", "IMAG4", "IMAG5"]},
    {"name": "EXPE", "indicators": ["CUEX1", "CUEX2", "CUEX3"]},
    {"name": "QUAL", "indicators": ["qual_1", "qual_2", "qual_3"], "type": "composite"},
    {"name": "SAT",  "indicators": ["CUSA1", "CUSA2", "CUSA3"]},
    {"name": "LOY",  "indicators": ["CUSL1", "CUSL3"]}
  ],
  "paths": [
    {"from": "IMAG", "to": ["EXPE", "SAT", "LOY"]},
    ["EXPE", "SAT"],
    ["QUAL", "SAT"],
    ["SAT", "LOY"]
  ],
  "options": {"algorithm": "pls", "bootstrap": {"samples": 5000, "seed": 1}}
}
```

- `constructs`: `name`, `indicators` (column names; matched exactly, then
  ignoring case and outer spaces), `type` and `weights`:
  - `reflective` (default): a common factor measured by its indicators,
    Mode A weights; PLSc corrects it for measurement error; reliability,
    AVE and HTMT describe it.
  - `composite` (alias `formative`): a weighted sum of its indicators, Mode B
    (regression) weights unless `"weights": "mode_a"`; no reliability.
  - A single indicator is its construct (loading 1, reliability 1).
- `paths`: `["from", "to"]`, or `{"from": "A" | ["A", "B"], "to": "C" | [...]}`
  (every `from` to every `to`, like seminr's `paths()`). The structural model
  must be recursive (no cycles), and every construct needs a path.
- `options` (each may be overridden by a command-line option or a tool
  argument):

| Key | Default | Meaning |
|---|---|---|
| `algorithm` | `pls` | `pls`, or `plsc` (consistent PLS, Dijkstra & Henseler 2015) |
| `weighting` | `path` | inner weighting scheme: `path`, `centroid`, `factorial` |
| `max_iterations` | 300 | |
| `stop` | 1e-7 | stop when the outer weights change by less (sum of absolute changes) |
| `missing` | `listwise` | or `mean` |
| `missing_value` | none | a number meaning missing (`-99`) |
| `bootstrap` | none | `{samples: 5000, seed: 1, alpha: 0.05, bca: true, sign_changes: "none"}` |
| `predict` | none | PLSpredict: `{folds: 10, repetitions: 10, seed: 1, approach: "earliest"}` (`folds: 0`: leave one out; `approach: "direct"`: direct antecedents) |
| `ipma` | none | `{target: "LOY", scale: [1, 5]}`: importance-performance map for the target (scale: the answer scale; each indicator's observed range when absent) |
| `mga` | none | `{group: "gender", groups: [], permutations: 1000, bootstrap: 1000, seed: 1, micom: true}`: multigroup analysis by a data column (numbers, or text read as categories) |
| `fimix` | none | `{segments: 4, starts: 10, seed: 1, max_iterations: 5000, stop: 1e-10}`: FIMIX-PLS for 1 to `segments` segments |

`layout` (optional) is what the Sheets PLS-SEM editor keeps beside the
model: `name`, `positions` (construct → `[x, y]`, the ellipse's centre),
the data's `sheet` and `range`, `one_tailed`, `sides` (construct → `left`,
`right`, `top` or `bottom`: where its indicators are drawn, when the user
chose; otherwise left of a construct nothing points to, right of one that
points nowhere, above one in between) and `indicators` (indicator →
`[dx, dy]`, the centre of a box the user dragged, measured from its
construct's centre so it follows the construct). Indicators not in
`indicators` are laid out on their construct's side, in two staggered rows
from 8 indicators on. Estimation ignores `layout`, so a model saved from
Sheets runs here unchanged.

```json
"layout": {
  "name": "Model 1",
  "positions": {"X": [280, 190], "M": [600, 430], "Y": [920, 190]},
  "sheet": "survey", "range": "A1:V151",
  "sides": {"M": "bottom"},
  "indicators": {"X_1": [-190, -60]}
}
```

### Moderation: interaction terms

```json
{"name": "CUSA x SC", "interaction": {"of": ["CUSA", "SC"], "method": "two_stage"}}
```

with a path `["CUSA x SC", "CUSL"]`. `of` is `[predictor, moderator]`;
`method` is `two_stage` (default, as SmartPLS 4: the product of the
construct scores of the model without interaction terms) or
`product_indicator` (every product of the two constructs' standardized
indicators). The term has no indicators of its own and no paths into it;
the predictor's and moderator's own paths to the moderated construct are
added when missing (a warning says so). The results add `interactions`
(coefficient, f², the main effects and the simple slopes at the
moderator's mean and ±1 SD). As in SmartPLS and seminr, the interaction
term's path is for the product of the standardized scores as it is (not
standardized again).

A **quadratic effect** (SmartPLS 4's "quadratic effect") is an interaction
term of a construct with itself, `"of": ["X", "X"]`: two-stage, the square
of X's score; product indicators, each product of two of X's standardized
indicators once. Its `interactions` entry has `quadratic: true`, and the
slopes are X's effect at its own level (−1 SD, mean, +1 SD:
b_x + 2 b_xx · x).

When an interaction term moderates a path of an indirect effect (W in
`X × W → M` on `X → M → Y`), the results add `moderated_mediation`: the
chain, the moderator, the **index of moderated mediation** (Hayes 2015:
the interaction term's path times the chain's other paths, when one path
is moderated) and the **conditional indirect effects** at the moderator's
mean and ±1 SD, each with its bootstrap estimate after a bootstrap.

### Higher-order constructs

```json
{"name": "QUALITY", "dimensions": ["SERV", "PROD", "PRICE"], "higher_order": "two_stage"}
```

with no indicators of its own; draw the higher-order construct's own paths
(`["QUALITY", "SAT"]`). `type` reflective (default; reflective-reflective,
the construct points to its dimensions) or composite / formative
(reflective-formative, the dimensions point to it, Mode B). `higher_order`:

- `repeated_indicators`: every dimension's indicators repeated on it, one
  model;
- `two_stage` (embedded two-stage): stage one is the repeated-indicators
  model, its dimension scores become the indicators of the higher-order
  construct in stage two (the dimensions leave the model);
- `disjoint_two_stage`: stage one links the dimensions directly to the
  higher-order construct's neighbours (seminr's approach); stage two as
  embedded.

In two-stage models the dimensions can have no paths of their own. The
results add `higher_order` (each dimension's loading or weight, VIF and its
bootstrap) and, for two-stage models, `stage1` (stage one's full results,
where the dimensions' reliability and validity are judged). Every bootstrap
subsample runs stage one again.

## What is estimated

- **Outer model**: loadings, weights, cross-loadings, outer VIF; per
  reflective construct Cronbach's alpha (standardized), rho_A
  (Dijkstra–Henseler), rho_C (composite reliability), AVE.
- **Discriminant validity**: Fornell–Larcker (√AVE on the diagonal), HTMT
  (absolute correlations, as SmartPLS 4) and HTMT2 (geometric means,
  Roemer et al. 2021); a single indicator's monotrait mean counts as 1, and
  composites have none.
- **Inner model**: path coefficients, R², adjusted R², f², inner VIF, BIC,
  total effects, total indirect effects and each specific indirect effect
  (every chain of paths).
- **Model fit** for the saturated and the estimated model: SRMR, d_ULS,
  d_G, chi² and NFI (below).
- **Bootstrap** (`samples` resamples of the rows, seeded, on every core):
  mean, standard error, t (original / SE), two-tailed p (Student t with
  samples − 1 degrees of freedom) and one-tailed p (half of it), the
  percentile interval and the bias-corrected and accelerated (BCa) interval
  (acceleration from a jackknife), for paths, loadings, weights, R², f²,
  total indirect, specific indirect and total effects, and HTMT (with the
  one-sided upper bound for the HTMT < 0.85/0.90 test). The same seed gives
  the same numbers on any machine and number of threads.
- **Mediation** (after a bootstrap): each specific indirect effect beside
  the direct one, VAF and the type (Zhao et al. 2010, as Hair et al. 2022
  name them): `full` (indirect only), `complementary_partial`,
  `competitive_partial`, `direct_only`, `no_effect`; significant = the
  percentile interval excludes zero.
- **PLSpredict**: per endogenous indicator Q²predict, RMSE and MAE of PLS
  and of the LM benchmark (out of sample, k-fold with repetitions), and per
  endogenous construct Q²predict, RMSE and MAE of its scores; and **CVPAT**
  (Liengaard et al. 2021): each case's squared error averaged over the
  indicators, PLS against the indicator averages (IA) and the LM, overall
  and per construct (`loss`, `diff` = PLS − benchmark, `t`, two-tailed `p`,
  `p_one_tailed`). With interaction terms or two-stage higher-order
  constructs, stage one is estimated again on each training sample and the
  holdout cases' products and dimension scores are made with it; derived
  indicators, the dimensions of repeated-indicator higher-order constructs
  and formative repeated-indicator higher-order constructs aren't
  predicted.
- **IPMA**: per construct with a total effect on the target its importance
  (unstandardized total effect) and performance (0-100), the same per
  indicator, and the target's performance. Interaction terms are left out;
  a two-stage higher-order construct's indicators are its dimensions'
  0-100 performance scores (stage one's weights, unstandardized and
  normalized).
- **MGA**: the model per group (paths, R², `outer` loadings and weights,
  `total_indirect`, `specific_indirect`, `total` effects); per pair of
  groups the difference of each path, and in `loadings`, `weights`, `r2`,
  `total_indirect`, `specific_indirect` (`via`: the constructs between)
  and `total`, with p values of the permutation test, PLS-MGA (one- and
  two-tailed), the parametric and the Welch-Satterthwaite tests; MICOM
  steps 1-3 (c with its 5% quantile, mean and log-variance differences with
  permutation intervals).
- **FIMIX-PLS** (Hahn et al. 2002; Sarstedt et al. 2011): the structural
  model as a finite mixture of regressions on the construct scores, by EM
  from `starts` starts (the first puts case i in segment i mod K, the
  others are random) for 1 to `segments` segments; per solution `ln_l`,
  `aic`, `aic3`, `aic4`, `bic`, `caic`, `hq`, `mdl5`, `en` (normed
  entropy), and per segment its `size`, `cases` (highest posterior),
  `paths` and `r2`.

## Output

`kantor pls run` prints constructs, paths and fit as text (`--json`: the
summary). `--out` (repeatable) writes:

- `.docx`: an APA-style report in English or Indonesian (`--lang id`):
  estimation settings, a reliability and convergent validity table,
  formative indicators (weights, t, p, VIF), HTMT and Fornell–Larcker,
  path coefficients (β, SE, t, p, 95% CI, decision, f², VIF), R², specific
  indirect effects and model fit, each with an APA note giving the usual
  thresholds; with the round-2 analyses also higher-order dimensions (and
  stage one), mediation types, moderating effects with a simple slope
  chart, PLSpredict, IPMA with its map, MICOM and group comparisons; with
  round 3 also quadratic effects (a curve chart), moderated mediation,
  CVPAT, group comparisons of R², effects, loadings and weights, and
  FIMIX-PLS. Built with the docs JSON builder ([docs-json.md](docs-json.md)),
  so it is an ordinary editable Word file.
- `.xlsx`: a sheet per table (constructs, outer model, paths, HTMT, HTMT2,
  Fornell–Larcker, correlations, cross-loadings, effects, model fit), every
  bootstrap estimate, and the construct scores.
- `.json`: the full results (below), with the construct scores.

### The summary (`pls_run`, `--json`)

Compact, rounded to four decimals, for the AI to write the interpretation:

```json
{
  "n": 250, "rows_in_data": 250, "dropped_for_missing": 0, "replaced_missing": 0,
  "algorithm": "pls", "weighting": "path", "converged": true, "iterations": 7,
  "constructs": [{"name": "SAT", "type": "reflective", "indicators": 3,
                  "alpha": 0.779, "rho_a": 0.789, "rho_c": 0.871, "ave": 0.693,
                  "r2": 0.681, "r2_adj": 0.676, "r2_p": 0.0}],
  "outer": [{"construct": "SAT", "indicator": "CUSA1", "loading": 0.79, "vif": 1.5, "loading_p": 0.0}],
  "paths": [{"from": "IMAG", "to": "SAT", "beta": 0.179, "f2": 0.05, "vif": 1.9,
             "se": 0.05, "t": 3.6, "p": 0.0003, "ci": [0.08, 0.28], "ci_bca": [0.08, 0.27]}],
  "htmt": [{"a": "IMAG", "b": "SAT", "htmt": 0.83, "ci": [0.74, 0.91], "upper_one_sided": 0.9}],
  "specific_indirect": [{"path": ["IMAG", "EXPE", "SAT"], "effect": 0.03, "p": 0.2}],
  "total_effects": [{"from": "IMAG", "to": "LOY", "effect": 0.5, "p": 0.0}],
  "fit": {"srmr": 0.075, "d_uls": 1.69, "d_g": 0.65, "nfi": 0.69, "chi2": 918.1, "srmr_estimated": 0.08},
  "rule_of_thumb_flags": ["loading of CUSL2 is 0.548 (below 0.708)", "SRMR is 0.075 ..."],
  "warnings": [],
  "bootstrap": {"samples": 5000, "failed": 0, "seed": 1, "alpha": 0.05},
  "data": {"file": "/home/me/survey.xlsx", "sheet": "Data", "range": "A1:X251"}
}
```

`rule_of_thumb_flags` applies the usual guidelines (Hair et al. 2022):
loadings ≥ 0.708, rho_C between 0.70 and 0.95, AVE ≥ 0.50, Fornell–Larcker,
HTMT < 0.90, VIF < 5, SRMR < 0.08. They are guidelines for the text, not
verdicts.

### The full results (`.json`)

`kantor_pls::Results` serialised: `algorithm`, `weighting`, `n`, `rows`,
`dropped`, `replaced`, `iterations`, `converged`; `constructs` (`name`,
`type`, `weights`, `indicators`, `alpha`, `rho_a`, `rho_c`, `ave`, `r2`,
`r2_adj`, `bic`); `outer` (`construct`, `indicator`, `loading`, `weight`,
`vif`); `paths` (`from`, `to`, `coefficient`, `f2`, `vif`); tables
`correlations`, `fornell_larcker`, `htmt`, `htmt2`, `cross_loadings` as
`{rows, cols, values}` (null where undefined); `effects` (`total`,
`total_indirect`, `specific_indirect`); `fit` (`saturated`, `estimated`:
`srmr`, `d_uls`, `d_g`, `chi2`, `nfi`); `bootstrap` (`samples`, `failed`,
`not_converged`, `seed`, `alpha`, `sign_changes`, and lists of estimates
`paths`, `loadings`, `weights`, `r2`, `f2`, `total_indirect`,
`specific_indirect`, `total`, `htmt`, each with `original`, `mean`, `se`,
`t`, `p`, `p_one_tailed`, `ci`, `ci_bca`); when present `interactions`,
`higher_order`, `mediation`, `moderated_mediation`, `stage1`, `predict`,
`ipma`, `mga`, `fimix`;
`warnings`; `scores` (construct scores, standardized, one row per case
estimated).

## Conventions, and how they compare

Checked against seminr 2.6.0, cSEM 0.7.1 and SmartPLS 4 (the goldens of
`crates/kantor_pls/tests`, made by `tools/pls/`):

- **Estimates** (weights, loadings, paths, R², reliability, HTMT, VIFs,
  effects) agree with seminr and cSEM to 1e-6 and with every value SmartPLS 4
  printed for 14 textbook models (three decimals).
- **Model fit** follows SmartPLS 4: reflective constructs are common factors
  in the implied correlation matrix even in plain PLS (λλ' within a block),
  composites keep their observed block; SmartPLS's printed SRMR, d_ULS, d_G,
  chi² and NFI are the *saturated* model's. d_G uses base-10 logarithms as
  SmartPLS and cSEM do (Dijkstra & Henseler's paper writes ln). The
  estimated model's construct correlations follow cSEM.
- One reference disagrees with itself: the supplement's case 02 (the
  corporate reputation extended model) prints SRMR 0.057 and NFI 0.844,
  while case 09, the same model on the same data with the same settings,
  prints 0.053 and 0.845 (with d_ULS, d_G and chi²). Kantor matches case 09,
  and the test skips case 02's fit values.
- **f²** takes R² without the predictor from the same construct scores, as
  SmartPLS does; seminr re-estimates the model without the path, so its f²
  differs slightly.
- **PLSc's Fornell–Larcker correlations and inner VIFs** come from the
  consistent construct correlations, the matrix the paths are estimated
  from; seminr takes them from the (attenuated) construct scores, so its
  values are lower. Paths, R² and the diagonal (√AVE) agree.
- **rho_A, reliability and HTMT of composites** aren't reported (SmartPLS
  leaves them blank; seminr shows rho_A = 1 and alpha, rho_C, AVE).
- **Iterations** are counted from the first update; SmartPLS sometimes
  reports one more for the same stop criterion. The estimates don't differ.
- **Round 2** (decision [0014](decisions/0014-pls-round-2.md)) agrees with
  seminr and cSEM to 1e-6 on everything deterministic: two-stage and
  product-indicator interaction terms, repeated-indicator, embedded and
  disjoint two-stage higher-order constructs, leave-one-out PLSpredict,
  IPMA (cSEM on the rescaled data) and MICOM's statistics; and with
  SmartPLS 4's moderation example (-0.071). f² of interaction terms as
  SmartPLS; PLSpredict's default is SmartPLS's earliest antecedents
  (seminr's is direct); MICOM pools the data before standardizing (cSEM
  standardizes each group first).
- **Round 3** (decision [0019](decisions/0019-pls-round-3.md)) agrees with
  seminr and cSEM to 1e-6 on the quadratic term (seminr's
  `quadratic_term()`), moderated mediation's index and conditional effects,
  IPMA with higher-order constructs and an interaction term (cSEM on the
  rescaled data), the groups' loadings, weights and effects, and CVPAT on
  leave-one-out predictions; leave-one-out PLSpredict with interaction terms
  and higher-order constructs agrees with seminr run on every training
  sample (no package offers it); FIMIX-PLS agrees with the same EM written
  in R from the same start.
- **Bootstrap** draws different random numbers from SmartPLS or seminr, so
  standard errors and intervals agree only within resampling error. Sign
  changes default to none (SmartPLS 4's default); `construct` and
  `individual` are there for older SmartPLS 3 habits. p values use Student's
  t with samples − 1 degrees of freedom.

## CB-SEM: `kantor sem` (AMOS's job)

The same model JSON runs covariance-based SEM by maximum likelihood, what
AMOS and LISREL do ([decision 0015](decisions/0015-cb-sem.md); engine
`kantor_sem`; round 3 in [decision 0020](decisions/0020-cb-sem-round-3.md)).
Constructs must be reflective. A construct with `dimensions` (and no
indicators) is a second-order factor: its dimensions load on it, the
first loading fixed at 1. An `interaction` construct (`{"of": [X, M]}`)
is a latent interaction measured by double-mean-centred product
indicators (`X1×M1`…: matched pairs when X and M have as many
indicators, else every pair with the errors of products sharing an
indicator correlated). Four fields are CB-SEM's own (PLS ignores them):

```json
{
  "estimator": "cb_sem",
  "constructs": [
    {"name": "Quality", "indicators": ["QU1", "QU2", "QU3", "QU4"]},
    {"name": "Satisfaction", "indicators": ["SA1", "SA2", "SA3", "SA4"]},
    {"name": "Loyalty", "indicators": ["LO1", "LO2", "LO3", "LO4"]}
  ],
  "paths": [["Quality", "Satisfaction"], ["Satisfaction", "Loyalty"], ["Quality", "Loyalty"]],
  "covariances": [["QU1", "QU2"]],
  "labels": {"Quality -> QU2": "a", "Quality -> QU3": "a"},
  "sem": {"likelihood": "wishart", "bootstrap": {"samples": 2000, "seed": 1}}
}
```

- `estimator`: which estimator Kantor's editor shows (`pls` or `cb_sem`);
  `pls_run` with `estimator: "cb_sem"` (argument or model field) runs CB-SEM.
- `covariances`: two-headed arrows, `[a, b]`. Two indicators: their errors
  correlate (e7 ↔ e8 in AMOS). Two endogenous constructs: their
  disturbances correlate. Two exogenous constructs: only needed with
  `sem.exogenous_covariances: false` (by default every pair of exogenous
  constructs covaries, the double arrows AMOS users draw).
- `sem`: `likelihood` `wishart` (default: S with N − 1 and chi² = (N − 1)F,
  AMOS's and LISREL's default) or `normal` (N, lavaan's and Mplus'
  default); `identification` `marker` (first loading 1, AMOS's default) or
  `unit_variance` (exogenous constructs' variances 1; endogenous ones keep a
  marker); `exogenous_covariances` (true); `robust` (Satorra–Bentler);
  `estimator` `ml` (default), `mlm`, `mlr` (Yuan–Bentler scaled chi² and
  Huber–White S.E., lavaan's and Mplus' MLR; with FIML too) or `wlsmv`
  (ordinal answers); `ordinal` (the ordinal indicators; all of them when
  empty with `wlsmv`); `means` (estimate means and intercepts, AMOS's
  option; always on with FIML and across groups); `mi_threshold` (4);
  `missing` (`listwise`, `mean` or `fiml`: full information maximum
  likelihood, every answer of every case with at least one) and
  `missing_value`; `bootstrap` (`samples`, `seed`, `alpha`,
  `bollen_stine`); `group` and `groups` (multigroup invariance). A
  construct with one indicator is an observed variable: loading 1, error
  variance 0.
- `labels`: parameter → label, as AMOS's and lavaan's: parameters with the
  same label are held equal (in every group), a number fixes the
  parameter. Write a parameter as `F -> x1` (a loading; an indicator may
  load on two constructs: list it under both), `A -> B` (a path), `A <->
  B` (a covariance), `x1` or `F` (a variance or error variance), `x1 ~ 1`
  (an intercept); lavaan's `F =~ x1`, `Y ~ X` and `A ~~ B` work too.

```sh
kantor sem check --model model.json --data survey.xlsx
kantor sem run   --model model.json --data survey.xlsx --out laporan.docx --out hasil.xlsx --lang id
kantor sem run   --model model.json --data survey.xlsx --bootstrap 2000 --bollen-stine --robust --json
kantor sem run   --model model.json --data survey.xlsx --group gender
kantor sem run   --model model.json --data survey.xlsx --missing fiml --estimator mlr
kantor sem run   --model model.json --data likert.xlsx --estimator wlsmv
kantor sem run   --model model.json --data survey.xlsx --label "Quality -> QU2=a" --label "Quality -> QU3=a"
kantor sem run   --model model.json --data survey.xlsx --estimator mlr --compare restricted.json
kantor sem run   --model model.json --data likert.xlsx --estimator wlsmv --ordinal QU1,QU2,QU3 --group gender
```

`--compare` (MCP `compare`) tests a nested model against this one: the
chi² difference, scaled as Satorra & Bentler (2001) with MLM or MLR (the
summary's `nested`). With WLSMV, `sem.ordinal` (or `--ordinal`) lists the
ordinal indicators when some are continuous (polyserial and Pearson
correlations); an empty list means every indicator.

What is estimated (AMOS's output, with its names):

- **Estimates**: regression weights (paths and loadings), covariances,
  variances (errors e1…, disturbances d1…), each with Estimate, S.E., C.R.
  and P (AMOS prints *** for p < .001), standardized values (correlations
  for covariances), squared multiple correlations; intercepts with a mean
  structure; thresholds with WLSMV. Standard errors from the expected
  information (complete data) or the observed information (FIML, as
  lavaan); MLR's are Huber–White, WLSMV's robust (E⁻¹ΔᵀWΓWΔE⁻¹).
- **Fit**: CMIN (chi²), DF, P, CMIN/DF, RMR, SRMR, GFI, AGFI, PGFI, NFI,
  RFI, IFI, TLI, CFI, PRATIO, PNFI, PCFI, NCP, RMSEA with its 90% interval
  and PCLOSE, AIC (chi² + 2q), BIC (chi² + q ln N), ECVI, HOELTER .05 and
  .01; with `robust`, the Satorra–Bentler scaled chi², its scaling factor
  and p, robust CFI, TLI and RMSEA and robust S.E.; with
  `bootstrap.bollen_stine`, the Bollen–Stine p. MLR adds the
  Yuan–Bentler scaled chi² and WLSMV the mean- and variance-adjusted
  (scaled-shifted) one, with scaled CFI, TLI and RMSEA, which the checks
  then use. With FIML chi² is −2 times the log-likelihood ratio against the
  saturated model (estimated by EM) and GFI, AGFI and PGFI aren't given (as
  AMOS); WLSMV's chi² is (N − 1) times the DWLS minimum and it has no GFI,
  RMR, AIC or BIC. `fit_checks` in the summary gives each index's usual
  cut-off and verdict (good, marginal, poor).
- **Validity**: construct reliability (CR), AVE, MSV, MaxR(H) from the
  standardized loadings; the constructs' implied correlations, the
  Fornell–Larcker table and HTMT (absolute indicator correlations, as
  SmartPLS 4).
- **Effects**: total, direct and indirect effects (unstandardized and
  standardized), every specific indirect effect along a chain of paths.
- **Modification indices** for correlated errors, cross-loadings, paths
  and construct covariances, with the expected parameter change, from the
  threshold (with FIML from the answer patterns' expected information, as
  lavaan; none with WLSMV); **standardized residual covariances** (residual / its
  normal-theory S.E.).
- **Normality**: AMOS's assessment of normality (min, max, skew and
  kurtosis with critical ratios, Mardia's multivariate kurtosis and its
  c.r.) and the 100 cases farthest from the centroid (Mahalanobis d², p1,
  p2).
- **Bootstrap** (`--bootstrap N`): every estimate, standardized value, SMC
  and indirect effect refitted on N resamples (seeded ChaCha streams, all
  cores): bootstrap S.E., percentile and bias-corrected intervals and the
  bias-corrected two-tailed p (AMOS); a mediation type for each indirect
  effect from the bias-corrected intervals (Zhao, Lynch & Chen 2010). With
  FIML every case is resampled and refitted by FIML (as lavaan); not with
  WLSMV.
- **Multigroup** (`--group`, with a mean structure): configural, metric
  (equal loadings), scalar (and equal intercepts; construct means free
  but in the first group) and strict (and equal error variances) models,
  each against the one before (lavaan's `measurementInvariance`
  sequence), and structural (equal loadings and paths) against metric;
  each step's chi², df, CFI, TLI, RMSEA, SRMR and Δchi², Δdf, p, ΔCFI; the
  configural model's estimates per group and the scalar model's construct
  means (differences from the first group). With MLM or MLR each step is
  scaled too (`robust` per step) and compared by Satorra & Bentler's (2001)
  scaled difference; with WLSMV (ordinal indicators, delta
  parameterization) metric holds loadings and thresholds equal (the later
  groups' scale factors free), each step is scaled-shifted and compared by
  Satorra's (2000) difference, as lavaan's `lavTestLRT`.

The summary (`--json`, `pls_run` with `estimator: "cb_sem"`) holds
`fit` (with `checks`), `loadings`, `paths`, `covariances`, `r2`,
`validity`, `htmt`, `indirect`, `specific_indirect`,
`modification_indices` (the 15 largest), `normality`,
`outliers_p1_below_001`, `bootstrap`, `multigroup` (with
`latent_means` and each step's `scaled`), `second_order_loadings`,
`nested`, `equal_parameters`, `intercepts`, `estimator`,
`missing`, `missing_cases`, `warnings` and `rule_of_thumb_flags`. The full results (`.json`) are `SemResults`
serialised.
