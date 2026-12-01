# Reference results for kantor_sem (CB-SEM) from lavaan, written to
# crates/kantor_sem/tests/goldens/*.json, with the datasets in
# crates/kantor_sem/tests/data/.
#
#   Rscript tools/sem/goldens.R
#
# Data: HolzingerSwineford1939 and PoliticalDemocracy as lavaan ships
# them (Holzinger & Swineford 1939; Bollen 1989), and a synthetic
# 250-respondent Likert questionnaire (simulated here with a fixed seed,
# answers cut to 1-5).
#
# lavaan is run with likelihood = "wishart" (AMOS's and LISREL's default:
# S with N - 1, chi² = (N - 1) F) unless a case says "normal", expected
# information, and its Gauss-Newton optimizer with tight tolerances so
# the estimates are exact to 1e-9. Robust cases use estimator = "MLM"
# (Satorra-Bentler). Every value is deterministic.
#
# Missing answers (FIML) are lavaan's missing = "ml" with its observed
# information; MLR is estimator = "MLR" (Yuan-Bentler, Mplus' variant);
# ordinal indicators are estimator = "WLSMV" with ordered = (polychoric
# correlations, DWLS, scaled-shifted chi²). Missing answers are blanked
# with a fixed seed.
#
# Some AMOS outputs have no lavaan function: Mardia's multivariate
# kurtosis and its critical ratio, univariate skewness and kurtosis with
# critical ratios, Mahalanobis d², construct reliability, AVE and HTMT are
# computed here from their published formulas, independently of Kantor's
# code.
#
# Only R packages are run (lavaan is GPL); no code of theirs is copied.

suppressPackageStartupMessages({
  library(jsonlite)
  library(lavaan)
})

script_dir <- dirname(normalizePath(sub("--file=", "", grep("--file=", commandArgs(FALSE), value = TRUE))))
root <- normalizePath(file.path(script_dir, "..", ".."))
tests <- file.path(root, "crates", "kantor_sem", "tests")
dir.create(file.path(tests, "data"), showWarnings = FALSE)
dir.create(file.path(tests, "goldens"), showWarnings = FALSE)
# KANTOR_SEM_GOLDENS: write the goldens there instead (CI's sem-goldens job).
goldens_dir <- Sys.getenv("KANTOR_SEM_GOLDENS", file.path(tests, "goldens"))
dir.create(goldens_dir, showWarnings = FALSE, recursive = TRUE)

write_data <- function(df, name) {
  write.csv(df, file.path(tests, "data", name), row.names = FALSE, quote = FALSE, na = "")
}

hs <- HolzingerSwineford1939[, c("id", "sex", "school", paste0("x", 1:9))]
hs$school <- as.character(hs$school)
write_data(hs, "hs.csv")
pd <- PoliticalDemocracy
write_data(pd, "poldem.csv")

# A questionnaire: Quality (QU1-4) and Trust (TR1-4) -> Satisfaction
# (SA1-4) -> Loyalty (LO1-4), Quality -> Loyalty; 5-point answers.
set.seed(20261130)
pop <- '
  QU =~ 0.8*QU1 + 0.75*QU2 + 0.7*QU3 + 0.65*QU4
  TR =~ 0.8*TR1 + 0.7*TR2 + 0.75*TR3 + 0.6*TR4
  SA =~ 0.85*SA1 + 0.8*SA2 + 0.7*SA3 + 0.75*SA4
  LO =~ 0.8*LO1 + 0.75*LO2 + 0.8*LO3 + 0.55*LO4
  SA ~ 0.4*QU + 0.3*TR
  LO ~ 0.5*SA + 0.2*QU
  QU ~~ 0.4*TR
  QU1 ~~ 0.15*QU2
'
raw <- simulateData(pop, sample.nobs = 250, standardized = TRUE)
cut5 <- function(v) as.integer(cut(v, breaks = c(-Inf, -1.5, -0.5, 0.4, 1.3, Inf)))
lk <- as.data.frame(lapply(raw, cut5))
lk <- lk[, c(paste0("QU", 1:4), paste0("TR", 1:4), paste0("SA", 1:4), paste0("LO", 1:4))]
lk$gender <- ifelse(seq_len(nrow(lk)) %% 2 == 0, "F", "M")
write_data(lk, "likert.csv")

gn <- list(optim.method = "GN", gn.args = list(tol_x = 1e-13, tol_g = 1e-12, max_iter = 2000))

params_of <- function(fit) {
  pe <- parameterEstimates(fit, standardized = TRUE)
  pe <- pe[pe$op %in% c("=~", "~", "~~", "~1", "|"), ]
  lapply(seq_len(nrow(pe)), function(i) list(
    lhs = pe$lhs[i], op = pe$op[i], rhs = pe$rhs[i], group = if (is.null(pe$group)) 1 else pe$group[i],
    est = pe$est[i], se = pe$se[i], z = if (is.na(pe$z[i])) NULL else pe$z[i],
    std = pe$std.all[i], free = pe$se[i] > 0))
}
fit_of <- function(fit) {
  f <- unclass(fitMeasures(fit))
  keep <- c("npar", "chisq", "df", "pvalue", "baseline.chisq", "baseline.df", "cfi", "tli", "nfi", "rfi",
            "ifi", "pnfi", "rmsea", "rmsea.ci.lower", "rmsea.ci.upper", "rmsea.pvalue", "rmr", "srmr_bentler",
            "gfi_lisrel", "agfi_lisrel", "pgfi", "ecvi", "cn_05", "cn_01", "srmr_bentler_nomean", "rmr_nomean",
            "chisq.scaled", "chisq.scaling.factor", "pvalue.scaled", "baseline.chisq.scaled",
            "baseline.chisq.scaling.factor", "cfi.scaled", "tli.scaled", "rmsea.scaled",
            "rmsea.ci.lower.scaled", "rmsea.ci.upper.scaled")
  as.list(f[intersect(keep, names(f))])
}
mat_of <- function(m) list(names = rownames(m), values = unname(lapply(seq_len(nrow(m)), function(i) unname(m[i, ]))))

# AMOS-style statistics from their formulas.
amos_extra <- function(x, fit) {
  x <- as.matrix(x)
  n <- nrow(x); p <- ncol(x)
  ctr <- scale(x, scale = FALSE)
  m2 <- colMeans(ctr^2); m3 <- colMeans(ctr^3); m4 <- colMeans(ctr^4)
  skew <- m3 / m2^1.5; kurt <- m4 / m2^2 - 3
  S <- crossprod(ctr) / n
  d <- ctr %*% solve(S) %*% t(ctr)
  b2 <- mean(diag(d)^2); b1 <- sum(d^3) / n^2
  mk <- b2 - p * (p + 2)
  md <- mahalanobis(x, colMeans(x), cov(x))
  ord <- order(-md)
  std <- standardizedSolution(fit)
  lam <- std[std$op == "=~", ]
  rel <- lapply(unique(lam$lhs), function(f) {
    l <- lam$est.std[lam$lhs == f]
    list(name = f, cr = sum(l)^2 / (sum(l)^2 + sum(1 - l^2)), ave = mean(l^2))
  })
  R <- abs(cor(x))
  blocks <- split(lam$rhs, lam$lhs)
  facs <- unique(lam$lhs)
  mono <- function(b) if (length(b) < 2) 1 else mean(R[b, b][upper.tri(R[b, b])])
  htmt <- list()
  for (a in seq_along(facs)) for (b in seq_len(a - 1)) {
    ba <- blocks[[facs[a]]]; bb <- blocks[[facs[b]]]
    htmt[[length(htmt) + 1]] <- list(a = facs[a], b = facs[b],
      value = mean(R[ba, bb]) / sqrt(mono(ba) * mono(bb)))
  }
  list(skew = unname(skew), skew_cr = unname(skew / sqrt(6 / n)), kurtosis = unname(kurt),
       kurtosis_cr = unname(kurt / sqrt(24 / n)), multivariate_kurtosis = mk,
       multivariate_cr = mk / sqrt(8 * p * (p + 2) / n), mardia_skewness = b1,
       mahalanobis_rows = ord[1:10], mahalanobis = unname(md[ord[1:10]]),
       reliability = rel, htmt = htmt)
}

indirect_of <- function(fit) {
  B <- lavInspect(fit, "est")$beta
  if (is.null(B)) return(list())
  A <- solve(diag(nrow(B)) - B)
  Ind <- A - diag(nrow(B)) - B
  out <- list()
  for (t in rownames(B)) for (f in colnames(B)) if (abs(Ind[t, f]) > 1e-12)
    out[[length(out) + 1]] <- list(from = f, to = t, value = Ind[t, f])
  out
}

run_case <- function(name, data_file, model, syntax, data, extra = FALSE, ...) {
  args <- c(list(syntax, data = data), gn, list(...))
  fit <- do.call(sem, args)
  stopifnot(lavInspect(fit, "converged"))
  mi <- tryCatch(modindices(fit, minimum.value = 0), error = function(e) data.frame(lhs = character(0)))
  if (nrow(mi) == 0 || lavInspect(fit, "categorical"))
    mi <- data.frame(lhs = character(0), op = character(0), rhs = character(0), mi = numeric(0), epc = numeric(0))
  shift <- lavInspect(fit, "test")$scaled.shifted$shift.parameter
  out <- list(
    case = name, data = data_file, model = model, lavaan = syntax,
    params = params_of(fit), fit = fit_of(fit),
    r2 = as.list(lavInspect(fit, "r2")),
    mi = lapply(seq_len(nrow(mi)), function(i) list(lhs = mi$lhs[i], op = mi$op[i], rhs = mi$rhs[i],
                                                    mi = mi$mi[i], epc = mi$epc[i])),
    implied = mat_of(fitted(fit)$cov),
    # AMOS's (and LISREL's) standardized residual covariances: the residual
    # over the normal-theory S.E. of a covariance at the fitted Σ, with
    # N - 1 (lavaan's "normalized" residuals use S and N instead).
    std_residuals = local({
      S <- lavInspect(fit, "sampstat")$cov; Sig <- fitted(fit)$cov; N <- lavInspect(fit, "nobs")
      if (lavInspect(fit, "options")$missing == "ml") S <- Sig
      mat_of((S - Sig) / sqrt((outer(diag(Sig), diag(Sig)) + Sig^2) / (N - 1)))
    }),
    indirect = indirect_of(fit))
  if (!is.null(shift)) out$fit$shift <- shift
  if (extra) out$amos <- amos_extra(data[, lavNames(fit, "ov")], fit)
  write(toJSON(out, auto_unbox = TRUE, digits = NA, null = "null", na = "null"),
        file.path(goldens_dir, paste0(name, ".json")))
  invisible(fit)
}

hs_model <- list(constructs = list(
  list(name = "visual", indicators = c("x1", "x2", "x3")),
  list(name = "textual", indicators = c("x4", "x5", "x6")),
  list(name = "speed", indicators = c("x7", "x8", "x9"))), paths = list())
hs_syntax <- "visual =~ x1 + x2 + x3\n textual =~ x4 + x5 + x6\n speed =~ x7 + x8 + x9"

run_case("hs_cfa", "hs.csv", c(hs_model, list(sem = list(likelihood = "wishart"))), hs_syntax, hs,
         extra = TRUE, likelihood = "wishart")
run_case("hs_cfa_normal", "hs.csv", c(hs_model, list(sem = list(likelihood = "normal"))), hs_syntax, hs,
         likelihood = "normal")
run_case("hs_cfa_unit_variance", "hs.csv",
         c(hs_model, list(sem = list(likelihood = "wishart", identification = "unit_variance"))),
         hs_syntax, hs, likelihood = "wishart", std.lv = TRUE)
run_case("hs_cfa_correlated_errors", "hs.csv",
         c(hs_model, list(covariances = list(c("x7", "x8")), sem = list(likelihood = "wishart"))),
         paste(hs_syntax, "\n x7 ~~ x8"), hs, likelihood = "wishart")
run_case("hs_cfa_mlm", "hs.csv", c(hs_model, list(sem = list(likelihood = "normal", robust = TRUE))),
         hs_syntax, hs, estimator = "MLM")

pd_model <- list(constructs = list(
  list(name = "ind60", indicators = c("x1", "x2", "x3")),
  list(name = "dem60", indicators = c("y1", "y2", "y3", "y4")),
  list(name = "dem65", indicators = c("y5", "y6", "y7", "y8"))),
  paths = list(c("ind60", "dem60"), c("ind60", "dem65"), c("dem60", "dem65")),
  covariances = list(c("y1", "y5"), c("y2", "y4"), c("y2", "y6"), c("y3", "y7"), c("y4", "y8"), c("y6", "y8")),
  sem = list(likelihood = "wishart"))
pd_syntax <- "ind60 =~ x1 + x2 + x3
 dem60 =~ y1 + y2 + y3 + y4
 dem65 =~ y5 + y6 + y7 + y8
 dem60 ~ ind60
 dem65 ~ ind60 + dem60
 y1 ~~ y5
 y2 ~~ y4 + y6
 y3 ~~ y7
 y4 ~~ y8
 y6 ~~ y8"
run_case("poldem", "poldem.csv", pd_model, pd_syntax, pd, extra = TRUE, likelihood = "wishart")

lk_model <- list(constructs = list(
  list(name = "Quality", indicators = paste0("QU", 1:4)),
  list(name = "Trust", indicators = paste0("TR", 1:4)),
  list(name = "Satisfaction", indicators = paste0("SA", 1:4)),
  list(name = "Loyalty", indicators = paste0("LO", 1:4))),
  paths = list(c("Quality", "Satisfaction"), c("Trust", "Satisfaction"), c("Satisfaction", "Loyalty"),
               c("Quality", "Loyalty")),
  sem = list(likelihood = "wishart"))
lk_syntax <- "Quality =~ QU1 + QU2 + QU3 + QU4
 Trust =~ TR1 + TR2 + TR3 + TR4
 Satisfaction =~ SA1 + SA2 + SA3 + SA4
 Loyalty =~ LO1 + LO2 + LO3 + LO4
 Satisfaction ~ Quality + Trust
 Loyalty ~ Satisfaction + Quality"
run_case("likert", "likert.csv", lk_model, lk_syntax, lk, extra = TRUE, likelihood = "wishart")

# Multigroup (HS by school): configural, metric, scalar, strict (lavaan's
# measurementInvariance sequence; no paths, so no structural step), with
# lavaan's mean structure; the scalar model's latent means.
lrt_method <- function(lrt) {
  h <- attr(lrt, "heading")
  for (m in c("satorra.bentler.2001", "satorra.2000")) if (grepl(m, h, fixed = TRUE)) return(m)
  "standard"
}

# With a robust estimator each step's scaled statistics and lavTestLRT's
# scaled difference against the step before (Satorra-Bentler 2001).
mg_case <- function(name, data_file, model, data, ...) {
  mg <- list()
  steps <- list(configural = "", metric = "loadings", scalar = c("loadings", "intercepts"),
                strict = c("loadings", "intercepts", "residuals"))
  prev <- NULL
  for (step in names(steps)) {
    args <- c(list(hs_syntax, data = data, group = "school", group.equal = steps[[step]]), gn, list(...))
    fit <- do.call(cfa, args)
    stopifnot(lavInspect(fit, "converged"))
    f <- unclass(fitMeasures(fit))
    mg[[step]] <- list(chisq = f[["chisq"]], df = f[["df"]], cfi = f[["cfi"]], rmsea = f[["rmsea"]],
                       srmr = f[["srmr_bentler_nomean"]], params = params_of(fit),
                       groups = lavInspect(fit, "group.label"))
    if ("chisq.scaled" %in% names(f)) {
      rob <- list(chisq = f[["chisq.scaled"]], scaling = f[["chisq.scaling.factor"]],
                  pvalue = f[["pvalue.scaled"]], cfi = f[["cfi.scaled"]], tli = f[["tli.scaled"]],
                  rmsea = f[["rmsea.scaled"]])
      if (!is.null(prev)) {
        lrt <- lavTestLRT(prev, fit)
        rob$delta_chisq <- lrt[2, "Chisq diff"]
        rob$delta_p <- lrt[2, "Pr(>Chisq)"]
        rob$method <- lrt_method(lrt)
      }
      mg[[step]]$robust <- rob
    }
    prev <- fit
  }
  write(toJSON(list(case = name, data = data_file, model = model, steps = mg),
               auto_unbox = TRUE, digits = NA, null = "null", na = "null"),
        file.path(goldens_dir, paste0(name, ".json")))
}
mg_case("hs_multigroup", "hs.csv", c(hs_model, list(sem = list(likelihood = "wishart", group = "school"))),
        hs, likelihood = "wishart")

# Mean structure in one group (AMOS's "Estimate means and intercepts").
run_case("hs_means", "hs.csv", c(hs_model, list(sem = list(likelihood = "wishart", means = TRUE))),
         hs_syntax, hs, likelihood = "wishart", meanstructure = TRUE)

# Labels: equal loadings and error variances, a loading fixed at 1.
run_case("hs_labels", "hs.csv",
         c(hs_model, list(labels = list("visual -> x2" = "a", "visual =~ x3" = "a", "textual -> x5" = "b",
                                        "textual -> x6" = "b", "speed -> x9" = "1", "x7" = "e", "x8 ~~ x8" = "e"),
                          sem = list(likelihood = "wishart"))),
         "visual =~ x1 + a*x2 + a*x3\n textual =~ x4 + b*x5 + b*x6\n speed =~ x7 + x8 + 1*x9\n x7 ~~ e*x7\n x8 ~~ e*x8",
         hs, likelihood = "wishart")

# A cross-loading: x9 on visual and speed.
run_case("hs_cross_loading", "hs.csv",
         list(constructs = list(
           list(name = "visual", indicators = c("x1", "x2", "x3", "x9")),
           list(name = "textual", indicators = c("x4", "x5", "x6")),
           list(name = "speed", indicators = c("x7", "x8", "x9"))), paths = list(),
           sem = list(likelihood = "wishart")),
         "visual =~ x1 + x2 + x3 + x9\n textual =~ x4 + x5 + x6\n speed =~ x7 + x8 + x9", hs,
         likelihood = "wishart")

# Missing answers: 8% of each indicator blanked, one row empty.
set.seed(20261201)
hsm <- hs
for (v in paste0("x", 1:9)) hsm[[v]][runif(nrow(hsm)) < 0.08] <- NA
hsm[5, paste0("x", 1:9)] <- NA
write_data(hsm, "hs_missing.csv")
em <- list(em.h1.args = list(tol = 1e-13, max_iter = 100000))
run_case("hs_fiml", "hs_missing.csv", c(hs_model, list(sem = list(missing = "fiml")))[c("constructs", "paths", "sem")],
         hs_syntax, hsm, missing = "ml", em.h1.args = em$em.h1.args)
run_case("hs_fiml_mlr", "hs_missing.csv", c(hs_model, list(sem = list(missing = "fiml", estimator = "mlr"))),
         hs_syntax, hsm, missing = "ml", estimator = "MLR", em.h1.args = em$em.h1.args)
run_case("hs_mlr", "hs.csv", c(hs_model, list(sem = list(estimator = "mlr"))), hs_syntax, hs, estimator = "MLR")
mg_case("hs_multigroup_fiml", "hs_missing.csv",
        c(hs_model, list(sem = list(missing = "fiml", group = "school"))), hsm, missing = "ml",
        em.h1.args = em$em.h1.args)

# The questionnaire with missing answers (5%), FIML, and its answers as
# ordinal (WLSMV).
lkm <- lk
set.seed(20261202)
for (v in names(lkm)[1:16]) lkm[[v]][runif(nrow(lkm)) < 0.05] <- NA
write_data(lkm, "likert_missing.csv")
run_case("likert_fiml", "likert_missing.csv", c(lk_model[c("constructs", "paths")], list(sem = list(missing = "fiml"))),
         lk_syntax, lkm, missing = "ml", em.h1.args = em$em.h1.args)
run_case("likert_wlsmv", "likert.csv", c(lk_model[c("constructs", "paths")], list(sem = list(estimator = "wlsmv"))),
         lk_syntax, lk, ordered = names(lk)[1:16], estimator = "WLSMV")

# Round 3 (docs/decisions/0020-cb-sem-round-3.md).

# Invariance with robust estimators: scaled steps and scaled differences.
mg_case("hs_multigroup_mlr", "hs.csv", c(hs_model, list(sem = list(estimator = "mlr", group = "school"))),
        hs, estimator = "MLR")
mg_case("hs_multigroup_mlm", "hs.csv", c(hs_model, list(sem = list(estimator = "mlm", likelihood = "normal", group = "school"))),
        hs, estimator = "MLM")

# Nested models: the three-factor CFA against one with each factor's
# loadings equal (labels), MLR and FIML; lavTestLRT's scaled difference.
nested_case <- function(name, data_file, model, other, syntax, other_syntax, data, ...) {
  a <- do.call(cfa, c(list(syntax, data = data), gn, list(...)))
  b <- do.call(cfa, c(list(other_syntax, data = data), gn, list(...)))
  stopifnot(lavInspect(a, "converged"), lavInspect(b, "converged"))
  lrt <- lavTestLRT(a, b)
  fa <- unclass(fitMeasures(a)); fb <- unclass(fitMeasures(b))
  out <- list(case = name, data = data_file, model = model, other = other,
              chisq = fa[["chisq"]], df = fa[["df"]], other_chisq = fb[["chisq"]], other_df = fb[["df"]],
              delta_chisq = lrt[2, "Chisq diff"], delta_df = lrt[2, "Df diff"], p = lrt[2, "Pr(>Chisq)"],
              aic = fa[["aic"]], other_aic = fb[["aic"]], method = lrt_method(lrt))
  write(toJSON(out, auto_unbox = TRUE, digits = NA, null = "null", na = "null"),
        file.path(goldens_dir, paste0(name, ".json")))
}
eq_model <- c(hs_model, list(labels = list("visual -> x2" = "a", "visual -> x3" = "a",
                                           "textual -> x5" = "b", "textual -> x6" = "b",
                                           "speed -> x8" = "c", "speed -> x9" = "c")))
eq_syntax <- "visual =~ x1 + a*x2 + a*x3\n textual =~ x4 + b*x5 + b*x6\n speed =~ x7 + c*x8 + c*x9"
nested_case("hs_nested_mlr", "hs_missing.csv", c(hs_model, list(sem = list(estimator = "mlr", missing = "fiml"))),
            c(eq_model, list(sem = list(estimator = "mlr", missing = "fiml"))), hs_syntax, eq_syntax, hsm,
            estimator = "MLR", missing = "ml", em.h1.args = em$em.h1.args)
nested_case("hs_nested_ml", "hs.csv", c(hs_model, list(sem = list(likelihood = "wishart"))),
            c(eq_model, list(sem = list(likelihood = "wishart"))), hs_syntax, eq_syntax, hs,
            likelihood = "wishart")

# Second-order factors: g of the three HS factors (the same fit as the
# correlated factors), and the questionnaire's Experience of Quality,
# Trust and Satisfaction predicting Loyalty.
run_case("hs_second_order", "hs.csv",
         list(constructs = list(
           list(name = "visual", indicators = c("x1", "x2", "x3")),
           list(name = "textual", indicators = c("x4", "x5", "x6")),
           list(name = "speed", indicators = c("x7", "x8", "x9")),
           list(name = "g", dimensions = c("visual", "textual", "speed"))), paths = list(),
           sem = list(likelihood = "wishart")),
         paste(hs_syntax, "\n g =~ visual + textual + speed"), hs, likelihood = "wishart")
run_case("likert_second_order", "likert.csv",
         list(constructs = c(lk_model$constructs[1:4],
                             list(list(name = "Experience", dimensions = c("Quality", "Trust", "Satisfaction")))),
              paths = list(c("Experience", "Loyalty")), sem = list(likelihood = "wishart")),
         "Quality =~ QU1 + QU2 + QU3 + QU4
 Trust =~ TR1 + TR2 + TR3 + TR4
 Satisfaction =~ SA1 + SA2 + SA3 + SA4
 Loyalty =~ LO1 + LO2 + LO3 + LO4
 Experience =~ Quality + Trust + Satisfaction
 Loyalty ~ Experience", lk, likelihood = "wishart")
run_case("likert_second_order_mlr", "likert_missing.csv",
         list(constructs = c(lk_model$constructs[1:4],
                             list(list(name = "Experience", dimensions = c("Quality", "Trust", "Satisfaction")))),
              paths = list(c("Experience", "Loyalty")), sem = list(estimator = "mlr", missing = "fiml")),
         "Quality =~ QU1 + QU2 + QU3 + QU4
 Trust =~ TR1 + TR2 + TR3 + TR4
 Satisfaction =~ SA1 + SA2 + SA3 + SA4
 Loyalty =~ LO1 + LO2 + LO3 + LO4
 Experience =~ Quality + Trust + Satisfaction
 Loyalty ~ Experience", lkm, estimator = "MLR", missing = "ml", em.h1.args = em$em.h1.args)

# WLSMV with ordinal and continuous indicators: Quality and Trust's
# answers ordinal, Satisfaction and Loyalty's treated as continuous
# (polyserial and Pearson correlations, the continuous variances fitted).
run_case("likert_wlsmv_mixed", "likert.csv",
         c(lk_model[c("constructs", "paths")],
           list(sem = list(estimator = "wlsmv", ordinal = c(paste0("QU", 1:4), paste0("TR", 1:4))))),
         lk_syntax, lk, ordered = c(paste0("QU", 1:4), paste0("TR", 1:4)), estimator = "WLSMV")

# WLSMV across groups: an unequal split of the questionnaire (age), the
# ordinal and continuous indicators as above; lavaan's steps
# (group.equal) and lavTestLRT's scaled-shifted differences (Satorra
# 2000).
lkg <- lk
lkg$age <- ifelse(seq_len(nrow(lkg)) %% 3 == 0, "young", "older")
write_data(lkg, "likert_groups.csv")
wl_ord <- c(paste0("QU", 1:4), paste0("TR", 1:4))
wl_steps <- list(configural = list(eq = "", against = NULL),
                 metric = list(eq = c("thresholds", "loadings"), against = "configural"),
                 scalar = list(eq = c("thresholds", "loadings", "intercepts"), against = "metric"),
                 strict = list(eq = c("thresholds", "loadings", "intercepts", "residuals"), against = "scalar"),
                 structural = list(eq = c("thresholds", "loadings", "regressions"), against = "metric"))
wl <- list(); wl_fits <- list()
for (step in names(wl_steps)) {
  fit <- do.call(sem, c(list(lk_syntax, data = lkg, ordered = wl_ord, estimator = "WLSMV", group = "age",
                             group.equal = wl_steps[[step]]$eq), gn))
  stopifnot(lavInspect(fit, "converged"))
  f <- unclass(fitMeasures(fit))
  out <- list(chisq = f[["chisq"]], df = f[["df"]], cfi = f[["cfi"]], rmsea = f[["rmsea"]],
              robust = list(chisq = f[["chisq.scaled"]], scaling = f[["chisq.scaling.factor"]],
                            pvalue = f[["pvalue.scaled"]], cfi = f[["cfi.scaled"]], tli = f[["tli.scaled"]],
                            rmsea = f[["rmsea.scaled"]]),
              params = params_of(fit), groups = lavInspect(fit, "group.label"))
  a <- wl_steps[[step]]$against
  if (!is.null(a)) {
    lrt <- lavTestLRT(wl_fits[[a]], fit)
    out$robust$delta_chisq <- lrt[2, "Chisq diff"]
    out$robust$delta_p <- lrt[2, "Pr(>Chisq)"]
    out$robust$method <- lrt_method(lrt)
  }
  wl[[step]] <- out; wl_fits[[step]] <- fit
}
write(toJSON(list(case = "likert_wlsmv_multigroup", data = "likert_groups.csv",
                  model = c(lk_model[c("constructs", "paths")],
                            list(sem = list(estimator = "wlsmv", ordinal = wl_ord, group = "age"))),
                  steps = wl), auto_unbox = TRUE, digits = NA, null = "null", na = "null"),
      file.path(goldens_dir, "likert_wlsmv_multigroup.json"))

# Latent interactions by double-mean-centred product indicators (Lin et
# al. 2010): Quality × Trust on Satisfaction, matched pairs (4 × 4), and
# every pair (4 × 3) with the errors of products sharing an item
# correlated. Products are named QU1.x.TR1 here and QU1×TR1 in Kantor.
dmc <- function(a, b) { p <- (a - mean(a)) * (b - mean(b)); p - mean(p) }
inter_case <- function(name, trust, matched) {
  d <- lk
  pairs <- if (matched) cbind(paste0("QU", 1:4), trust) else
    as.matrix(expand.grid(paste0("QU", 1:4), trust, stringsAsFactors = FALSE))
  prods <- paste0(pairs[, 1], ".x.", pairs[, 2])
  for (k in seq_len(nrow(pairs))) d[[prods[k]]] <- dmc(d[[pairs[k, 1]]], d[[pairs[k, 2]]])
  cov_lines <- character(0)
  if (!matched) for (i in seq_len(nrow(pairs) - 1)) for (j in (i + 1):nrow(pairs))
    if (pairs[i, 1] == pairs[j, 1] || pairs[i, 2] == pairs[j, 2])
      cov_lines <- c(cov_lines, paste(prods[i], "~~", prods[j]))
  syntax <- paste0("Quality =~ QU1 + QU2 + QU3 + QU4\n Trust =~ ", paste(trust, collapse = " + "),
                   "\n Satisfaction =~ SA1 + SA2 + SA3 + SA4\n Loyalty =~ LO1 + LO2 + LO3 + LO4\n QxT =~ ",
                   paste(prods, collapse = " + "),
                   "\n Satisfaction ~ Quality + Trust + QxT\n Loyalty ~ Satisfaction + Quality\n",
                   paste(cov_lines, collapse = "\n"))
  model <- list(constructs = list(
    list(name = "Quality", indicators = paste0("QU", 1:4)),
    list(name = "Trust", indicators = trust),
    list(name = "Satisfaction", indicators = paste0("SA", 1:4)),
    list(name = "Loyalty", indicators = paste0("LO", 1:4)),
    list(name = "QxT", interaction = list(of = c("Quality", "Trust"), method = "product_indicator"))),
    paths = list(c("Quality", "Satisfaction"), c("Trust", "Satisfaction"), c("QxT", "Satisfaction"),
                 c("Satisfaction", "Loyalty"), c("Quality", "Loyalty")),
    sem = list(likelihood = "wishart"))
  run_case(name, "likert.csv", model, syntax, d, likelihood = "wishart")
  f <- file.path(goldens_dir, paste0(name, ".json"))
  writeLines(gsub(".x.", "\u00d7", readLines(f, warn = FALSE), fixed = TRUE), f, useBytes = TRUE)
}
inter_case("likert_interaction", paste0("TR", 1:4), TRUE)
inter_case("likert_interaction_all_pairs", paste0("TR", 1:3), FALSE)

# The bootstrap with FIML (lavaan resamples every case and refits by
# FIML): its standard errors, for a loose comparison (other random
# numbers).
set.seed(20261203)
fb <- cfa(hs_syntax, data = hsm, missing = "ml", se = "bootstrap", bootstrap = 500, h1 = FALSE,
          baseline = FALSE)
write(toJSON(list(case = "hs_fiml_bootstrap", data = "hs_missing.csv",
                  model = c(hs_model, list(sem = list(missing = "fiml",
                                                      bootstrap = list(samples = 500, seed = 3)))),
                  params = params_of(fb)),
             auto_unbox = TRUE, digits = NA, null = "null", na = "null"),
      file.path(goldens_dir, "hs_fiml_bootstrap.json"))

cat("lavaan", format(packageVersion("lavaan")), "\n")
