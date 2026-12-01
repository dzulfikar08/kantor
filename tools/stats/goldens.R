# Reference results for kantor_stats's golden tests, from R.
#
#   Rscript tools/stats/goldens.R data      # (re)write tests/data/*.csv
#   Rscript tools/stats/goldens.R [CASE...] # write tests/goldens/CASE.json
#
# Reads crates/kantor_stats/tests/cases.json (each case: a CSV under
# tests/data and a spec in the docs/stats-json.md format), computes every
# analysis with R's reference functions (stats; car for Levene and VIF;
# nortest::lillie.test; lmtest for Durbin-Watson and Breusch-Pagan; psych
# for alpha, SMC, type-2 skewness/kurtosis, KMO and Bartlett's test;
# GPArotation for direct oblimin; glm for logistic regression) and writes the values in the
# shape of kantor_stats' results JSON, so the test compares leaf by leaf.
# Only R packages are run here; no code of theirs is copied into Kantor.
#
# Where SPSS differs from R's defaults, this script asks R for SPSS's
# variant: type-2 skewness/kurtosis, Levene based on the mean, Wilcoxon and
# Mann-Whitney without continuity correction, Spearman's t approximation.
# K-S Lilliefors p values are written only below 0.1, where nortest and
# SPSS both use Dallal and Wilkinson's formula.
#
# Versions used for the committed goldens (conda-forge, ~/.cache/stats-oracle):
# R 4.5.3, car 3.1-5, nortest 1.0-4, lmtest 0.9-40, psych 2.6.9, GPArotation 2026.8-2,
# jsonlite 2.0.0.
# CI installs the same versions (.github/workflows/ci.yml, stats-goldens).

suppressPackageStartupMessages({
  library(jsonlite)
  library(car)
  library(nortest)
  library(lmtest)
  library(psych)
  library(GPArotation)
})

args <- commandArgs(trailingOnly = TRUE)
script_dir <- dirname(normalizePath(sub("--file=", "", grep("--file=", commandArgs(FALSE), value = TRUE))))
root <- normalizePath(file.path(script_dir, "..", ".."))
tests <- file.path(root, "crates", "kantor_stats", "tests")
out_dir <- Sys.getenv("KANTOR_STATS_GOLDENS", file.path(tests, "goldens"))

# ---------------------------------------------------------------- data ----

write_data <- function() {
  d <- file.path(tests, "data")
  dir.create(d, showWarnings = FALSE)
  m <- cbind(model = rownames(mtcars), mtcars)
  m$wt_lb <- m$wt * 1000  # exactly collinear with wt
  write.csv(m, file.path(d, "mtcars.csv"), row.names = FALSE)
  write.csv(ToothGrowth, file.path(d, "toothgrowth.csv"), row.names = FALSE)
  s <- data.frame(id = 1:10, extra1 = sleep$extra[1:10], extra2 = sleep$extra[11:20])
  write.csv(s, file.path(d, "sleep_wide.csv"), row.names = FALSE)

  # A synthetic questionnaire: 160 respondents, X1 (5 items, answers as
  # SS/S/N/TS/STS), X2 (4 items, answers in words, X2_4 negatively worded),
  # Y (5 items, numbers 1-5 with 9 = no answer), blanks and a few answers
  # off the scale.
  set.seed(20261129)
  n <- 160
  x1 <- rnorm(n)
  x2 <- 0.4 * x1 + rnorm(n, sd = 0.9)
  y <- 0.5 * x1 + 0.3 * x2 + rnorm(n, sd = 0.8)
  item <- function(lat, load) {
    v <- load * lat + rnorm(n, sd = sqrt(1 - load^2))
    as.integer(cut(v, c(-Inf, -1.4, -0.5, 0.4, 1.3, Inf)))
  }
  abbr <- c("STS", "TS", "N", "S", "SS")
  words <- c("Sangat Tidak Setuju", "Tidak Setuju", "Ragu-ragu", "Setuju", "Sangat Setuju")
  out <- data.frame(resp = 1:n)
  for (i in 1:5) out[[paste0("X1_", i)]] <- abbr[item(x1, c(.8, .75, .7, .65, .3)[i])]
  for (i in 1:4) {
    v <- item(x2, c(.8, .7, .7, .6)[i])
    if (i == 4) v <- 6L - v
    w <- words[v]
    w[sample(n, 20)] <- toupper(w[sample(n, 20)])
    out[[paste0("X2_", i)]] <- w
  }
  for (i in 1:5) out[[paste0("Y_", i)]] <- item(y, c(.8, .75, .75, .7, .65)[i])
  out$gender <- sample(c("Laki-laki", "Perempuan"), n, replace = TRUE, prob = c(.45, .55))
  out$education <- sample(c("SMA", "D3", "S1", "S2"), n, replace = TRUE, prob = c(.25, .2, .4, .15))
  out$age <- round(rnorm(n, 30, 6))
  blank <- function(col, k) { out[[col]][sample(n, k)] <<- NA }
  blank("X1_2", 3); blank("X2_3", 2); blank("Y_4", 2); blank("age", 4)
  out$Y_2[sample(n, 3)] <- 9L
  out$X1_5[c(17, 88)] <- c("tidak tahu", "-")
  write.csv(out, file.path(d, "survey.csv"), row.names = FALSE, na = "")
  write_data_round2(d)
  message("wrote ", d)
}

# Round 2 (ADR 0018): logistic regression, factor analysis, repeated
# measures, PROCESS. Synthetic data, each set with its own seed.
write_data_round2 <- function(d) {
  set.seed(20261201)
  n <- 200
  x1 <- round(rnorm(n, 3.5, 0.8), 2); x2 <- round(rnorm(n, 30, 6)); x3 <- rbinom(n, 1, 0.45)
  eta <- -6 + 1.1 * x1 + 0.08 * x2 + 0.7 * x3
  buy <- ifelse(runif(n) < plogis(eta), "Ya", "Tidak")
  lg <- data.frame(resp = 1:n, income = x1, age = x2, member = x3, buy = buy)
  lg$income[c(5, 77)] <- NA; lg$buy[150] <- NA
  write.csv(lg, file.path(d, "logit.csv"), row.names = FALSE, na = "")

  set.seed(11)
  n <- 300
  f <- matrix(rnorm(n * 3), n) %*% chol(matrix(c(1, .3, .2, .3, 1, .25, .2, .25, 1), 3))
  L <- matrix(0, 12, 3); L[1:4, 1] <- c(.8, .7, .65, .6); L[5:8, 2] <- c(.75, .7, .6, .55)
  L[9:12, 3] <- c(.7, .65, .6, .5); L[4, 2] <- .3
  X <- f %*% t(L) + matrix(rnorm(n * 12), n) %*% diag(sqrt(1 - rowSums(L^2)))
  efa <- as.data.frame(apply(X, 2, function(v) as.integer(cut(v, c(-Inf, -1.3, -0.45, 0.45, 1.3, Inf)))))
  names(efa) <- c(paste0("SAT", 1:4), paste0("LOY", 1:4), paste0("TRU", 1:4))
  efa$LOY3[c(10, 200)] <- NA
  write.csv(efa, file.path(d, "efa.csv"), row.names = FALSE, na = "")

  set.seed(7)
  n <- 24
  s <- rnorm(n, 50, 8)
  rm <- data.frame(id = 1:n, pre = round(s + rnorm(n, 0, 4), 1), mid = round(s + 3 + rnorm(n, 0, 5), 1),
                   post = round(s + 5 + rnorm(n, 0, 7), 1), followup = round(s + 4 + rnorm(n, 0, 9), 1))
  rm$mid[9] <- NA
  write.csv(rm, file.path(d, "repeated.csv"), row.names = FALSE, na = "")

  set.seed(4)
  n <- 200
  x <- round(rnorm(n, 3.4, 0.7), 2); w <- round(rnorm(n, 3, 0.9), 2); age <- round(rnorm(n, 25, 4))
  m1 <- round(1 + 0.5 * x + rnorm(n, 0, 0.6), 2); m2 <- round(2 + 0.3 * x + rnorm(n, 0, 0.7), 2)
  y <- round(0.5 + 0.2 * x + 0.4 * m1 + 0.25 * m2 + 0.15 * w + 0.18 * x * w - 0.01 * age + rnorm(n, 0, 0.8), 2)
  pr <- data.frame(resp = 1:n, X = x, M1 = m1, M2 = m2, W = w, Y = y, age = age)
  pr$M2[c(3, 99)] <- NA
  write.csv(pr, file.path(d, "process.csv"), row.names = FALSE, na = "")
}

if (length(args) && args[1] == "data") {
  write_data()
  quit(save = "no")
}
if (length(args) && args[1] == "data2") {
  write_data_round2(file.path(tests, "data"))
  quit(save = "no")
}

# ----------------------------------------------------------- the spec ----

cases <- fromJSON(file.path(tests, "cases.json"), simplifyVector = FALSE)

agree5 <- c("sangat setuju" = 5, "ss" = 5, "strongly agree" = 5, "setuju" = 4, "s" = 4, "agree" = 4,
            "netral" = 3, "n" = 3, "ragu ragu" = 3, "ragu" = 3, "rr" = 3, "kurang setuju" = 3, "ks" = 3,
            "cukup setuju" = 3, "cs" = 3, "neutral" = 3, "neither agree nor disagree" = 3, "undecided" = 3,
            "tidak setuju" = 2, "ts" = 2, "disagree" = 2, "sangat tidak setuju" = 1, "sts" = 1,
            "strongly disagree" = 1)

norm_answer <- function(s) {
  s <- tolower(trimws(sub("\\.$", "", trimws(s))))
  s <- gsub("[-_]", " ", s)
  gsub("\\s+", " ", trimws(s))
}

# The data as the engine sees it: numbers, text, NA; then user-missing
# codes, recodes and scores.
prepare <- function(case) {
  d <- read.csv(file.path(tests, "data", case$data), check.names = FALSE,
                stringsAsFactors = FALSE, na.strings = "")
  spec <- case$spec
  for (r in spec$recode) {
    for (col in unlist(r$items)) {
      v <- d[[col]]
      num <- suppressWarnings(as.numeric(v))
      txt <- is.na(num) & !is.na(v)
      num[txt] <- unname(agree5[norm_answer(v[txt])])
      d[[col]] <- num
    }
    for (col in unlist(r$reverse)) {
      v <- d[[col]]
      keep <- v %in% unlist(spec$missing_values)
      d[[col]] <- ifelse(keep, v, 6 - v)
    }
  }
  for (col in names(d)) {
    if (is.numeric(d[[col]])) d[[col]][d[[col]] %in% unlist(spec$missing_values)] <- NA
  }
  for (s in spec$scores) {
    items <- unlist(s$items)
    m <- as.matrix(d[, items])
    d[[s$name]] <- if (identical(s$method, "mean")) rowMeans(m) else rowSums(m)
  }
  d
}

num <- function(x) as.numeric(x)
alpha_of <- function(case) if (is.null(case$spec$alpha)) 0.05 else case$spec$alpha

key <- function(x) {
  if (is.numeric(x)) {
    ifelse(x == round(x), format(round(x), scientific = FALSE, trim = TRUE), as.character(x))
  } else trimws(x)
}

group_keys <- function(g) {
  k <- unique(key(g[!is.na(g) & key(g) != ""]))
  isnum <- suppressWarnings(!is.na(as.numeric(k)))
  c(k[isnum][order(as.numeric(k[isnum]))], sort(k[!isnum], method = "radix"))
}

# --------------------------------------------------------- analyses ----

descriptives <- function(d, a, case) {
  rows <- lapply(unlist(a$variables), function(v) {
    x <- d[[v]]; x <- x[!is.na(x)]; n <- length(x)
    ses <- sqrt(6 * n * (n - 1) / ((n - 2) * (n + 1) * (n + 3)))
    list(variable = v, n = n, missing = nrow(d) - n, minimum = min(x), maximum = max(x),
         range = max(x) - min(x), sum = sum(x), mean = mean(x), se_mean = sd(x) / sqrt(n),
         median = median(x), sd = sd(x), variance = var(x),
         skewness = psych::skew(x, type = 2), se_skewness = ses,
         kurtosis = psych::kurtosi(x, type = 2),
         se_kurtosis = sqrt(4 * (n^2 - 1) * ses^2 / ((n - 3) * (n + 5))))
  })
  list(analysis = "descriptives", variables = rows,
       valid_n_listwise = sum(complete.cases(d[, unlist(a$variables)])))
}

frequencies <- function(d, a, case) {
  tabs <- lapply(unlist(a$variables), function(v) {
    x <- d[[v]]
    k <- key(x[!is.na(x)])
    order <- group_keys(x)
    total <- nrow(d); valid <- length(k)
    cum <- 0
    rows <- lapply(order, function(o) {
      f <- sum(k == o); cum <<- cum + f
      list(value = o, frequency = f, percent = 100 * f / total, valid_percent = 100 * f / valid,
           cumulative_percent = 100 * cum / valid)
    })
    list(variable = v, rows = rows, valid = valid, missing = total - valid, total = total)
  })
  list(analysis = "frequencies", tables = tabs)
}

items_matrix <- function(d, items) {
  m <- d[, items]
  m[complete.cases(m), , drop = FALSE]
}

validity <- function(d, a, case) {
  items <- unlist(a$items)
  m <- items_matrix(d, items); n <- nrow(m)
  total <- rowSums(m)
  al <- alpha_of(case)
  tcrit <- qt(1 - al / 2, n - 2)
  rt <- tcrit / sqrt(n - 2 + tcrit^2)
  crit <- if (is.null(a$criterion)) "pearson" else a$criterion
  rows <- lapply(items, function(i) {
    ct <- cor.test(m[[i]], total)
    rc <- cor(m[[i]], total - m[[i]])
    chosen <- if (crit == "corrected") rc else unname(ct$estimate)
    list(item = i, r = unname(ct$estimate), sig = ct$p.value, corrected_r = rc, valid = chosen > rt)
  })
  list(analysis = "validity", n = n, df = n - 2, alpha = al, r_table = rt, criterion = crit, items = rows)
}

reliability <- function(d, a, case) {
  items <- unlist(a$items)
  m <- items_matrix(d, items); n <- nrow(m)
  ps <- suppressWarnings(suppressMessages(psych::alpha(m, check.keys = FALSE, warnings = FALSE)))
  smc <- psych::smc(cor(m))
  total <- rowSums(m)
  r <- cor(m); k <- length(items)
  rbar <- (sum(r) - k) / (k * (k - 1))
  list(analysis = "reliability", n = n, excluded = nrow(d) - n, items_count = k,
       alpha = ps$total$raw_alpha, alpha_standardized = ps$total$std.alpha,
       mean_inter_item_r = rbar,
       item_statistics = lapply(items, function(i) list(item = i, mean = mean(m[[i]]), sd = sd(m[[i]]), n = n)),
       item_total = lapply(items, function(i) {
         rest <- total - m[[i]]
         list(item = i, scale_mean_if_deleted = mean(rest), scale_variance_if_deleted = var(rest),
              corrected_item_total_r = ps$item.stats[i, "r.drop"],
              squared_multiple_r = unname(smc[i]),
              alpha_if_deleted = ps$alpha.drop[i, "raw_alpha"])
       }),
       scale = list(mean = mean(total), variance = var(total), sd = sd(total), items = k))
}

correlation <- function(d, a, case) {
  vars <- unlist(a$variables)
  method <- if (is.null(a$method)) "pearson" else a$method
  missing <- if (is.null(a$missing)) "pairwise" else a$missing
  m <- d[, vars]
  if (missing == "listwise") m <- m[complete.cases(m), ]
  p <- length(vars)
  r <- matrix(NA, p, p); s <- matrix(NA, p, p); nn <- matrix(0, p, p)
  for (i in 1:p) for (j in 1:p) {
    ok <- complete.cases(m[, c(i, j)])
    nn[i, j] <- sum(ok)
    if (i == j) { r[i, j] <- 1; next }
    ct <- suppressWarnings(cor.test(m[ok, i], m[ok, j], method = method, exact = FALSE))
    r[i, j] <- unname(ct$estimate); s[i, j] <- ct$p.value
  }
  list(analysis = "correlation", method = method, missing = missing, variables = vars,
       r = lapply(1:p, function(i) r[i, ]), sig = lapply(1:p, function(i) s[i, ]),
       n = lapply(1:p, function(i) nn[i, ]))
}

ks_fields <- function(x) {
  x <- x[!is.na(x)]
  lt <- nortest::lillie.test(x)
  ks <- suppressWarnings(ks.test(x, "pnorm", mean(x), sd(x), exact = FALSE))
  z <- sqrt(length(x)) * unname(ks$statistic)
  # The Kolmogorov limit summed in full: ks.test's own p value stops the
  # series at a 1e-6 tolerance, SPSS doesn't.
  k <- 1:100
  out <- list(ks_statistic = unname(lt$statistic), ks_df = length(x),
              ks_z = z, ks_asymp_sig = min(1, max(0, 2 * sum((-1)^(k - 1) * exp(-2 * k^2 * z^2)))))
  if (lt$p.value < 0.1) out$ks_sig <- lt$p.value
  out
}

sw_fields <- function(x) {
  s <- shapiro.test(x)
  list(sw_statistic = unname(s$statistic), sw_sig = s$p.value)
}

normality <- function(d, a, case) {
  vars <- unlist(a$variables)
  rows <- d[complete.cases(d[, vars]), , drop = FALSE]
  groups <- if (is.null(a$by)) list(NULL) else as.list(group_keys(rows[[a$by]]))
  tests <- list()
  for (v in vars) for (g in groups) {
    x <- if (is.null(g)) rows[[v]] else rows[[v]][key(rows[[a$by]]) == g & !is.na(rows[[a$by]])]
    t <- c(list(variable = v, n = length(x), mean = mean(x), sd = sd(x)), ks_fields(x), sw_fields(x),
           list(sw_df = length(x)))
    if (!is.null(g)) t$group <- g
    tests[[length(tests) + 1]] <- t
  }
  list(analysis = "normality", tests = tests)
}

coef_rows <- function(fit, d_x, y, alpha, with_beta = TRUE) {
  s <- summary(fit)$coefficients
  ci <- confint(fit, level = 1 - alpha)
  vifs <- if (ncol(d_x) > 1) car::vif(fit) else setNames(1, colnames(d_x))
  lapply(rownames(s), function(term) {
    row <- list(term = if (term == "(Intercept)") "(Constant)" else term,
                b = s[term, 1], se = s[term, 2], t = s[term, 3], sig = s[term, 4],
                ci_lower = ci[term, 1], ci_upper = ci[term, 2])
    if (term != "(Intercept)") {
      if (with_beta) row$beta <- s[term, 1] * sd(d_x[[term]]) / sd(y)
      row$vif <- unname(vifs[term]); row$tolerance <- 1 / unname(vifs[term])
    }
    row
  })
}

# Durbin-Watson bounds: the alpha quantile of sum(nu_i z_i^2) / sum(z_i^2)
# over the eigenvalues nu_j = 2(1 - cos(pi j / n)) of the differencing
# matrix (lower: nu_1..nu_{n-k}; upper: nu_k..nu_{n-1}; k coefficients with
# the constant), by Imhof's integral (base R integrate and uniroot). These
# reproduce Savin and White's printed tables.
imhof_below_zero <- function(lam) {
  f <- function(u) sapply(u, function(u) {
    th <- 0.5 * sum(atan(lam * u)); rho <- prod((1 + lam^2 * u^2)^0.25); sin(th) / (u * rho) })
  0.5 - integrate(f, 0, Inf, rel.tol = 1e-12, subdivisions = 10000)$value / pi
}
dw_bound <- function(n, k, alpha, upper) {
  nu <- 2 * (1 - cos(pi * (0:(n - 1)) / n))
  lam <- if (upper) nu[(k + 1):n] else nu[2:(n - k + 1)]
  uniroot(function(c) imhof_below_zero(lam - c) - alpha, range(lam), tol = 1e-13)$root
}

regression <- function(d, a, case) {
  dep <- a$dependent
  ind <- unlist(if (is.null(a$independents)) a$predictors else a$independents)
  m <- d[complete.cases(d[, c(ind, dep)]), c(ind, dep)]
  full <- lm(reformulate(ind, dep), data = m)
  # Collinear predictors: lm gives NA; refit without them, as SPSS leaves them out.
  keep <- ind[!is.na(coef(full)[ind])]
  fit <- lm(reformulate(keep, dep), data = m)
  y <- m[[dep]]; e <- residuals(fit); n <- nrow(m)
  s <- summary(fit); an <- anova(fit)
  ssr <- sum((fitted(fit) - mean(y))^2); sse <- sum(e^2); k <- length(keep)
  al <- alpha_of(case)
  out <- list(analysis = "regression", dependent = dep, predictors = I(keep),
              excluded = lapply(setdiff(ind, keep), function(v) list(variable = v)), n = n,
              summary = list(r = sqrt(s$r.squared), r_square = s$r.squared,
                             adjusted_r_square = s$adj.r.squared, se_estimate = s$sigma,
                             durbin_watson = unname(lmtest::dwtest(fit)$statistic)),
              anova = list(regression_ss = ssr, regression_df = k, regression_ms = ssr / k,
                           residual_ss = sse, residual_df = n - k - 1, residual_ms = sse / (n - k - 1),
                           total_ss = sum((y - mean(y))^2), total_df = n - 1,
                           f = unname(s$fstatistic[1]),
                           sig = pf(s$fstatistic[1], s$fstatistic[2], s$fstatistic[3], lower.tail = FALSE)),
              coefficients = coef_rows(fit, m[, keep, drop = FALSE], y, al),
              residual_statistics = list(predicted_min = min(fitted(fit)), predicted_max = max(fitted(fit)),
                                         predicted_mean = mean(fitted(fit)), predicted_sd = sd(fitted(fit)),
                                         residual_min = min(e), residual_max = max(e), residual_sd = sd(e)))
  out$residual_normality <- c(list(n = n, mean = mean(e), sd = sd(e)), ks_fields(e), sw_fields(e))
  mx <- m[, keep, drop = FALSE]
  g <- lm(reformulate(keep, "abs_e"), data = cbind(mx, abs_e = abs(e)))
  gs <- summary(g)
  out$glejser <- list(coefficients = coef_rows(g, mx, abs(e), al, with_beta = FALSE),
                      f = unname(gs$fstatistic[1]),
                      sig = pf(gs$fstatistic[1], gs$fstatistic[2], gs$fstatistic[3], lower.tail = FALSE),
                      r_square = gs$r.squared)
  aux <- summary(lm(reformulate(keep, "e2"), data = cbind(mx, e2 = e^2)))
  bp <- lmtest::bptest(fit, studentize = FALSE)
  bpk <- lmtest::bptest(fit)
  out$breusch_pagan <- list(chi_square = unname(bp$statistic), df = unname(bp$parameter), sig = bp$p.value,
                            koenker_chi_square = unname(bpk$statistic), koenker_sig = bpk$p.value,
                            f = unname(aux$fstatistic[1]),
                            f_sig = pf(aux$fstatistic[1], aux$fstatistic[2], aux$fstatistic[3], lower.tail = FALSE))
  dw <- lmtest::dwtest(fit)
  kk <- length(keep) + 1
  out$durbin_watson_test <- list(d = unname(dw$statistic), sig = dw$p.value,
                                 method = if (n < 100) "exact" else "normal",
                                 lower = dw_bound(n, kk, al, FALSE), upper = dw_bound(n, kk, al, TRUE),
                                 k = kk, n = n)
  if (isTRUE(a$residuals)) {
    rows <- which(complete.cases(d[, c(ind, dep)])) - 1
    out$residuals <- lapply(seq_len(n), function(i) list(row = rows[i], predicted = unname(fitted(fit)[i]),
                                                         residual = unname(e[i]), standardized = unname(e[i]) / s$sigma))
  }
  out
}

two_groups <- function(d, a) {
  g <- d[[a$group]]
  keys <- if (is.null(a$groups)) group_keys(g) else sapply(a$groups, function(v) key(v))
  list(keys = keys, k = key(g))
}

tstats <- function(label, x) list(group = label, n = length(x), mean = mean(x), sd = sd(x), se_mean = sd(x) / sqrt(length(x)))

trow <- function(tt, diff, se) list(t = unname(tt$statistic), df = unname(tt$parameter), sig = tt$p.value,
                                    sig_one_sided = tt$p.value / 2, mean_difference = diff, se_difference = se,
                                    ci_lower = tt$conf.int[1], ci_upper = tt$conf.int[2])

one_sample_t <- function(d, a, case) {
  mu <- if (is.null(a$test_value)) 0 else a$test_value
  tests <- lapply(unlist(a$variables), function(v) {
    x <- d[[v]]; x <- x[!is.na(x)]
    tt <- t.test(x, mu = mu, conf.level = 1 - alpha_of(case))
    tt$conf.int <- tt$conf.int - mu  # SPSS: the interval of the difference
    c(list(variable = v), tstats(v, x), trow(tt, mean(x) - mu, sd(x) / sqrt(length(x))),
      list(cohen_d = (mean(x) - mu) / sd(x)))
  })
  list(analysis = "one_sample_t", test_value = mu, tests = tests)
}

levene <- function(y, g, center) {
  lt <- car::leveneTest(y, factor(g), center = center)
  list(f = lt[1, "F value"], df1 = lt[1, "Df"], df2 = lt[2, "Df"], sig = lt[1, "Pr(>F)"])
}

independent_t <- function(d, a, case) {
  gg <- two_groups(d, a)
  tests <- lapply(unlist(a$variables), function(v) {
    x1 <- d[[v]][gg$k == gg$keys[1] & !is.na(gg$k) & !is.na(d[[v]])]
    x2 <- d[[v]][gg$k == gg$keys[2] & !is.na(gg$k) & !is.na(d[[v]])]
    al <- alpha_of(case)
    te <- t.test(x1, x2, var.equal = TRUE, conf.level = 1 - al)
    tu <- t.test(x1, x2, var.equal = FALSE, conf.level = 1 - al)
    n1 <- length(x1); n2 <- length(x2)
    pooled <- ((n1 - 1) * var(x1) + (n2 - 1) * var(x2)) / (n1 + n2 - 2)
    diff <- mean(x1) - mean(x2)
    list(variable = v, group_statistics = list(tstats(gg$keys[1], x1), tstats(gg$keys[2], x2)),
         levene = levene(c(x1, x2), rep(1:2, c(n1, n2)), mean),
         equal_variances = trow(te, diff, sqrt(pooled * (1 / n1 + 1 / n2))),
         unequal_variances = trow(tu, diff, sqrt(var(x1) / n1 + var(x2) / n2)),
         cohen_d = diff / sqrt(pooled))
  })
  list(analysis = "independent_t", group = a$group, groups = gg$keys, tests = tests)
}

paired_t <- function(d, a, case) {
  tests <- lapply(a$pairs, function(p) {
    p <- unlist(p)
    ok <- complete.cases(d[, p])
    x <- d[[p[1]]][ok]; y <- d[[p[2]]][ok]; dd <- x - y
    tt <- t.test(x, y, paired = TRUE, conf.level = 1 - alpha_of(case))
    ct <- cor.test(x, y)
    c(list(first = tstats(p[1], x), second = tstats(p[2], y), n = length(x),
           correlation = unname(ct$estimate), correlation_sig = ct$p.value,
           mean = mean(dd), sd = sd(dd), se_mean = sd(dd) / sqrt(length(dd))),
      trow(tt, mean(dd), sd(dd) / sqrt(length(dd))), list(cohen_d = mean(dd) / sd(dd)))
  })
  list(analysis = "paired_t", tests = tests)
}

anova_one <- function(d, a, case) {
  al <- alpha_of(case)
  g0 <- d[[a$group]]
  tests <- lapply(unlist(a$variables), function(v) {
    ok <- !is.na(d[[v]]) & !is.na(g0)
    y <- d[[v]][ok]; g <- key(g0[ok])
    keys <- group_keys(g0[ok])
    gf <- factor(g, levels = keys)
    desc <- lapply(c(keys, "Total"), function(k) {
      x <- if (k == "Total") y else y[g == k]
      tq <- qt(1 - al / 2, length(x) - 1)
      list(group = k, n = length(x), mean = mean(x), sd = sd(x), se = sd(x) / sqrt(length(x)),
           ci_lower = mean(x) - tq * sd(x) / sqrt(length(x)), ci_upper = mean(x) + tq * sd(x) / sqrt(length(x)),
           minimum = min(x), maximum = max(x))
    })
    fit <- aov(y ~ gf)
    at <- summary(fit)[[1]]
    th <- TukeyHSD(fit, conf.level = 1 - al)$gf
    tk <- list()
    for (i in seq_along(keys)) for (j in seq_along(keys)) {
      if (i == j) next
      mi <- mean(y[g == keys[i]]); mj <- mean(y[g == keys[j]])
      ni <- sum(g == keys[i]); nj <- sum(g == keys[j])
      lab <- if (i > j) paste(keys[i], keys[j], sep = "-") else paste(keys[j], keys[i], sep = "-")
      row <- th[lab, ]
      ci <- if (i > j) c(row["lwr"], row["upr"]) else c(-row["upr"], -row["lwr"])
      tk[[length(tk) + 1]] <- list(group_i = keys[i], group_j = keys[j], mean_difference = mi - mj,
                                   se = sqrt(at[2, "Mean Sq"] * (1 / ni + 1 / nj)), sig = unname(row["p adj"]),
                                   ci_lower = unname(ci[1]), ci_upper = unname(ci[2]))
    }
    list(variable = v, descriptives = desc, levene = levene(y, gf, mean), levene_median = levene(y, gf, median),
         between_ss = at[1, "Sum Sq"], between_df = at[1, "Df"], between_ms = at[1, "Mean Sq"],
         within_ss = at[2, "Sum Sq"], within_df = at[2, "Df"], within_ms = at[2, "Mean Sq"],
         total_ss = sum(at[, "Sum Sq"]), total_df = sum(at[, "Df"]),
         f = at[1, "F value"], sig = at[1, "Pr(>F)"], eta_squared = at[1, "Sum Sq"] / sum(at[, "Sum Sq"]),
         tukey = tk)
  })
  list(analysis = "anova", group = a$group, tests = tests)
}

crosstab <- function(d, a, case) {
  ok <- !is.na(d[[a$row]]) & !is.na(d[[a$column]])
  r <- key(d[[a$row]][ok]); cc <- key(d[[a$column]][ok])
  rk <- group_keys(d[[a$row]][ok]); ck <- group_keys(d[[a$column]][ok])
  tab <- table(factor(r, levels = rk), factor(cc, levels = ck))
  n <- sum(tab)
  ch <- suppressWarnings(chisq.test(tab, correct = FALSE))
  e <- ch$expected
  g2 <- 2 * sum(ifelse(tab > 0, tab * log(tab / e), 0))
  df <- (nrow(tab) - 1) * (ncol(tab) - 1)
  score <- function(v, keys) if (all(!is.na(suppressWarnings(as.numeric(keys))))) as.numeric(v) else match(v, keys)
  lbl <- (n - 1) * cor(score(r, rk), score(cc, ck))^2
  out <- list(analysis = "crosstab", row = a$row, column = a$column, row_categories = rk, column_categories = ck,
              counts = lapply(seq_len(nrow(tab)), function(i) as.integer(tab[i, ])),
              expected = lapply(seq_len(nrow(e)), function(i) unname(e[i, ])),
              row_totals = as.integer(rowSums(tab)), column_totals = as.integer(colSums(tab)), n = n,
              pearson = list(value = unname(ch$statistic), df = df, sig = ch$p.value),
              likelihood_ratio = list(value = g2, df = df, sig = pchisq(g2, df, lower.tail = FALSE)),
              linear_by_linear = list(value = lbl, df = 1, sig = pchisq(lbl, 1, lower.tail = FALSE)),
              cells_expected_below_5 = sum(e < 5), min_expected = min(e),
              cramers_v = sqrt(unname(ch$statistic) / (n * (min(dim(tab)) - 1))),
              contingency_coefficient = sqrt(unname(ch$statistic) / (unname(ch$statistic) + n)))
  if (all(dim(tab) == 2)) {
    cy <- suppressWarnings(chisq.test(tab, correct = TRUE))
    out$continuity_correction <- list(value = unname(cy$statistic), df = 1, sig = cy$p.value)
    f2 <- fisher.test(tab)
    fl <- fisher.test(tab, alternative = "less")$p.value
    fg <- fisher.test(tab, alternative = "greater")$p.value
    out$fisher <- list(sig_two_sided = f2$p.value, sig_one_sided = min(fl, fg))
    out$phi <- (tab[1, 1] * tab[2, 2] - tab[1, 2] * tab[2, 1]) / sqrt(prod(rowSums(tab)) * prod(colSums(tab)))
  } else {
    out$phi <- sqrt(unname(ch$statistic) / n)
  }
  out
}

tie_sum <- function(x) { t <- table(x); sum(t^3 - t) }

mann_whitney <- function(d, a, case) {
  gg <- two_groups(d, a)
  tests <- lapply(unlist(a$variables), function(v) {
    x1 <- d[[v]][gg$k == gg$keys[1] & !is.na(gg$k) & !is.na(d[[v]])]
    x2 <- d[[v]][gg$k == gg$keys[2] & !is.na(gg$k) & !is.na(d[[v]])]
    n1 <- length(x1); n2 <- length(x2); N <- n1 + n2
    r <- rank(c(x1, x2)); r1 <- sum(r[1:n1]); r2 <- sum(r[-(1:n1)])
    wt <- wilcox.test(x1, x2, exact = FALSE, correct = FALSE)
    u1 <- unname(wt$statistic); u <- min(u1, n1 * n2 - u1)
    w <- if (n1 < n2) r1 else if (n2 < n1) r2 else if (u1 <= n1 * n2 - u1) r1 else r2
    z <- (u - n1 * n2 / 2) / sqrt(n1 * n2 / (N * (N - 1)) * ((N^3 - N) / 12 - tie_sum(c(x1, x2)) / 12))
    row <- list(variable = v,
                ranks = list(list(group = gg$keys[1], n = n1, mean_rank = r1 / n1, sum_of_ranks = r1),
                             list(group = gg$keys[2], n = n2, mean_rank = r2 / n2, sum_of_ranks = r2)),
                u = u, w = w, z = z, sig = wt$p.value)
    if (n1 * n2 <= 400 && n1 * n2 / 2 + min(n1, n2) <= 220) row$exact_sig <- min(1, 2 * pwilcox(floor(u), n1, n2))
    row
  })
  list(analysis = "mann_whitney", group = a$group, tests = tests)
}

wilcoxon <- function(d, a, case) {
  tests <- lapply(a$pairs, function(p) {
    p <- unlist(p)
    ok <- complete.cases(d[, p])
    x <- d[[p[1]]][ok]; y <- d[[p[2]]][ok]
    dd <- y - x; nz <- dd[dd != 0]; n <- length(nz)
    r <- rank(abs(nz)); sp <- sum(r[nz > 0]); sm <- sum(r[nz < 0])
    wt <- wilcox.test(y, x, paired = TRUE, exact = FALSE, correct = FALSE)
    z <- (min(sp, sm) - n * (n + 1) / 4) / sqrt(n * (n + 1) * (2 * n + 1) / 24 - tie_sum(abs(nz)) / 48)
    list(first = p[1], second = p[2],
         negative = list(n = sum(nz < 0), mean_rank = sm / sum(nz < 0), sum_of_ranks = sm),
         positive = list(n = sum(nz > 0), mean_rank = sp / sum(nz > 0), sum_of_ranks = sp),
         ties = sum(ok) - n, total = sum(ok), z = z, sig = wt$p.value,
         based_on = if (sp < sm) "positive" else "negative")
  })
  list(analysis = "wilcoxon", tests = tests)
}

kruskal_wallis <- function(d, a, case) {
  g0 <- d[[a$group]]
  tests <- lapply(unlist(a$variables), function(v) {
    ok <- !is.na(d[[v]]) & !is.na(g0)
    y <- d[[v]][ok]; g <- key(g0[ok]); keys <- group_keys(g0[ok])
    kt <- kruskal.test(y, factor(g, levels = keys))
    r <- rank(y)
    list(variable = v,
         ranks = lapply(keys, function(k) list(group = k, n = sum(g == k), mean_rank = mean(r[g == k]),
                                               sum_of_ranks = sum(r[g == k]))),
         h = unname(kt$statistic), df = unname(kt$parameter), sig = kt$p.value)
  })
  list(analysis = "kruskal_wallis", group = a$group, tests = tests)
}


# ----------------------------------------------------- round 2 (0018) ----

logistic <- function(d, a, case) {
  dep <- a$dependent; ind <- unlist(a$independents)
  ok <- complete.cases(d[, c(dep, ind)]) & key(d[[dep]]) != ""
  m <- d[ok, c(dep, ind)]; n <- nrow(m)
  keys <- group_keys(m[[dep]])
  y <- as.numeric(key(m[[dep]]) == keys[2])
  al <- alpha_of(case); z <- qnorm(1 - al / 2)
  dat <- cbind(m[, ind, drop = FALSE], .y = y)
  fit <- glm(reformulate(ind, ".y"), family = binomial, data = dat,
             control = glm.control(epsilon = 1e-14, maxit = 100))
  null <- glm(.y ~ 1, family = binomial, data = dat, control = glm.control(epsilon = 1e-14, maxit = 100))
  cut <- if (is.null(a$cut)) 0.5 else a$cut
  classify <- function(p) {
    tab <- matrix(0, 2, 2)
    for (i in seq_along(y)) tab[y[i] + 1, (p[i] > cut) + 1] <- tab[y[i] + 1, (p[i] > cut) + 1] + 1
    list(cut = cut, counts = lapply(1:2, function(i) tab[i, ]),
         percent_correct = c(100 * tab[1, 1] / sum(tab[1, ]), 100 * tab[2, 2] / sum(tab[2, ])),
         overall = 100 * (tab[1, 1] + tab[2, 2]) / n)
  }
  ybar <- mean(y)
  score <- lapply(ind, function(v) {
    r <- anova(null, glm(reformulate(v, ".y"), family = binomial, data = dat,
                         control = glm.control(epsilon = 1e-14, maxit = 100)), test = "Rao")
    list(variable = v, score = r$Rao[2], df = 1, sig = r[2, "Pr(>Chi)"])
  })
  ro <- anova(null, fit, test = "Rao")
  cf <- coef(fit); se <- sqrt(diag(vcov(fit)))
  crow <- function(term, j, ci) {
    w <- (cf[j] / se[j])^2
    list(term = term, b = unname(cf[j]), se = unname(se[j]), wald = unname(w), df = 1,
         sig = pchisq(unname(w), 1, lower.tail = FALSE), exp_b = unname(exp(cf[j])),
         ci_lower = if (ci) unname(exp(cf[j] - z * se[j])) else NULL,
         ci_upper = if (ci) unname(exp(cf[j] + z * se[j])) else NULL)
  }
  p <- fitted(fit)
  # Hosmer-Lemeshow groups: sorted by probability, ties together, a group
  # closed when it reaches the next tenth of the cases.
  o <- order(p); ps <- p[o]; ys <- y[o]
  groups <- list(); cur <- c(); k <- 1; done <- 0; i <- 1
  while (i <= n) {
    j <- i
    while (j < n && abs(ps[j + 1] - ps[i]) <= 1e-12) j <- j + 1
    cur <- c(cur, i:j); done <- done + (j - i + 1); i <- j + 1
    if (done >= k * n / 10 - 1e-9 || i > n) {
      groups[[length(groups) + 1]] <- cur; cur <- c()
      while (k < 10 && done >= k * n / 10 - 1e-9) k <- k + 1
    }
  }
  hg <- lapply(groups, function(g) list(n = length(g), observed0 = sum(ys[g] == 0), expected0 = sum(1 - ps[g]),
                                         observed1 = sum(ys[g] == 1), expected1 = sum(ps[g])))
  hl <- sum(sapply(hg, function(g) (g$observed1 - g$expected1)^2 / (g$expected1 * (1 - g$expected1 / g$n))))
  ll <- deviance(fit); ll0 <- deviance(null)
  cs <- 1 - exp(-(ll0 - ll) / n)
  list(analysis = "logistic", dependent = dep, predictors = I(ind), n = n, missing = nrow(d) - n,
       encoding = keys,
       block0 = list(minus2ll = ll0, classification = classify(rep(ybar, n)),
                     constant = list(term = "Constant", b = log(ybar / (1 - ybar)), se = sqrt(1 / (n * ybar * (1 - ybar))),
                                     exp_b = ybar / (1 - ybar)),
                     score = score,
                     overall_score = list(score = ro$Rao[2], df = length(ind), sig = ro[2, "Pr(>Chi)"])),
       omnibus = list(chi_square = ll0 - ll, df = length(ind), sig = pchisq(ll0 - ll, length(ind), lower.tail = FALSE)),
       summary = list(minus2ll = ll, cox_snell = cs, nagelkerke = cs / (1 - exp(-ll0 / n))),
       hosmer_lemeshow = list(chi_square = hl, df = length(hg) - 2, sig = pchisq(hl, length(hg) - 2, lower.tail = FALSE),
                              groups = hg),
       classification = classify(p),
       coefficients = c(lapply(seq_along(ind), function(j) crow(ind[j], j + 1, TRUE)), list(crow("Constant", 1, FALSE))))
}

factor_rows <- function(tot, p, percent = TRUE) {
  pc <- 100 * tot / p
  lapply(seq_along(tot), function(i) list(total = tot[i], percent = if (percent) pc[i] else NA,
                                          cumulative = if (percent) sum(pc[1:i]) else NA))
}
reflect <- function(L) L %*% diag(ifelse(colSums(L) < 0, -1, 1), ncol(L))
# Principal axis factoring as SPSS's algorithms document describes it:
# SMC start, stop when no communality changes by the criterion or more.
paf_spss <- function(R, m, maxit, eps) {
  h <- 1 - 1 / diag(solve(R)); it <- 0
  repeat {
    Rr <- R; diag(Rr) <- h; e <- eigen(Rr, symmetric = TRUE)
    L <- e$vectors[, 1:m, drop = FALSE] %*% diag(sqrt(pmax(e$values[1:m], 0)), m)
    hn <- rowSums(L^2); it <- it + 1; ch <- max(abs(hn - h)); h <- hn
    if (ch < eps || it >= maxit) break
  }
  list(L = reflect(L), it = it, smc = 1 - 1 / diag(solve(R)))
}
# SPSS's promax (row-normalised target; FACTOR algorithms), from varimax.
promax_spss <- function(V, k) {
  h <- sqrt(rowSums(V^2)); P <- (abs(V / h))^(k + 1) / (V / h)
  Lm <- solve(crossprod(V), crossprod(V, P)); Q <- Lm %*% diag(1 / sqrt(diag(crossprod(Lm))))
  QQi <- solve(crossprod(Q)); C <- diag(1 / sqrt(diag(QQi)))
  list(pattern = V %*% Q %*% solve(C), phi = C %*% QQi %*% C)
}
sorted_order <- function(L) {
  best <- apply(abs(L), 1, which.max); top <- abs(L)[cbind(seq_len(nrow(L)), best)]
  order(best, -top, seq_len(nrow(L))) - 1
}
rows_of <- function(M) lapply(seq_len(nrow(M)), function(i) unname(M[i, ]))

factor_an <- function(d, a, case) {
  vars <- unlist(a$variables)
  X <- d[complete.cases(d[, vars]), vars]; n <- nrow(X); p <- length(vars)
  R <- cor(X)
  ext <- if (is.null(a$extraction)) "pc" else a$extraction
  rot <- if (is.null(a$rotation)) "varimax" else a$rotation
  e <- eigen(R, symmetric = TRUE)
  m <- if (is.null(a$factors)) sum(e$values > 1) else a$factors
  maxit <- if (is.null(a$iterations)) 25 else a$iterations
  eps <- if (is.null(a$convergence)) 0.001 else a$convergence
  if (ext == "pc") {
    L <- reflect(e$vectors[, 1:m, drop = FALSE] %*% diag(sqrt(e$values[1:m]), m)); init <- rep(1, p); it <- 0
  } else {
    pf <- paf_spss(R, m, maxit, eps); L <- pf$L; init <- pf$smc; it <- pf$it
    if (eps < 1e-8) {
      # Converged fully, principal axis factoring is psych::fa's fixed point.
      ref <- unclass(psych::fa(R, m, n.obs = n, fm = "pa", rotate = "none", min.err = 1e-14, max.iter = 10000)$loadings)
      stopifnot(max(abs(abs(L) - abs(ref))) < 1e-7)
    }
  }
  km <- psych::KMO(R); bt <- psych::cortest.bartlett(R, n = n)
  out <- list(analysis = "factor", variables = I(vars), n = n, extraction = ext,
              kmo = km$MSA, msa = unname(km$MSAi),
              bartlett = list(chi_square = bt$chisq, df = bt$df, sig = bt$p.value),
              determinant = det(R),
              communalities = lapply(seq_len(p), function(i) list(variable = vars[i], initial = init[i],
                                                                 extraction = sum(L[i, ]^2))),
              initial = factor_rows(e$values, p), extracted = factor_rows(colSums(L^2), p),
              factors = m, iterations = it, loadings = rows_of(L))
  shown <- L
  if (m >= 2 && rot != "none") {
    # stats::varimax stops on the criterion's change; rotating its result
    # again until nothing moves gives the loadings to full precision.
    V <- unclass(varimax(L, normalize = TRUE, eps = 1e-15)$loadings)
    for (again in 1:50) {
      V2 <- unclass(varimax(V, normalize = TRUE, eps = 1e-15)$loadings)
      if (max(abs(V2 - V)) < 1e-14) break
      V <- V2
    }
    V <- reflect(V); V <- V[, order(-colSums(V^2)), drop = FALSE]
    if (rot == "varimax") {
      out$rotated <- rows_of(V); out$rotated_ss <- factor_rows(colSums(V^2), p); shown <- V
    } else {
      if (rot == "promax") {
        pr <- promax_spss(V, if (is.null(a$kappa)) 4 else a$kappa); pat <- pr$pattern; phi <- pr$phi
      } else {
        ob <- GPArotation::oblimin(L, normalize = TRUE, eps = 1e-13, maxit = 100000,
                                   gam = if (is.null(a$delta)) 0 else a$delta)
        pat <- unclass(ob$loadings); phi <- ob$Phi
      }
      sg <- ifelse(colSums(pat) < 0, -1, 1)
      pat <- pat %*% diag(sg, m); phi <- diag(sg, m) %*% phi %*% diag(sg, m)
      st <- pat %*% phi
      out$rotated <- rows_of(pat); out$structure <- rows_of(st); out$factor_correlations <- rows_of(phi)
      out$rotated_ss <- factor_rows(colSums(st^2), p, FALSE); shown <- pat
    }
    out$rotation <- rot
  } else {
    out$rotation <- "none"
  }
  out$sorted <- sorted_order(shown)
  out
}

factorial_an <- function(d, a, case) {
  dep <- a$dependent; fs <- unlist(a$factors); al <- alpha_of(case)
  ok <- complete.cases(d[, c(dep, fs)])
  y <- d[[dep]][ok]; n <- length(y)
  fac <- lapply(fs, function(f) { g <- d[[f]][ok]; factor(key(g), levels = group_keys(g)) })
  names(fac) <- fs
  dat <- data.frame(fac, .y = y, check.names = FALSE)
  ct <- setNames(rep(list(contr.sum), length(fs)), fs)
  form <- as.formula(paste(".y ~", paste(sprintf("`%s`", fs), collapse = " * ")))
  fit <- lm(form, data = dat, contrasts = ct)
  av <- car::Anova(fit, type = 3)
  sse <- av["Residuals", "Sum Sq"]; dfe <- av["Residuals", "Df"]; mse <- sse / dfe
  er <- function(src, ss, df) list(source = src, ss = ss, df = df, ms = ss / df, f = (ss / df) / mse,
                                   sig = pf((ss / df) / mse, df, dfe, lower.tail = FALSE),
                                   partial_eta_squared = ss / (ss + sse))
  sst <- sum((y - mean(y))^2)
  eff <- list(er("Corrected Model", sst - sse, length(coef(fit)) - 1))
  labs <- rownames(av)
  for (r in labs[labs != "Residuals"]) {
    src <- if (r == "(Intercept)") "Intercept" else gsub(":", " * ", gsub("`", "", r))
    eff[[length(eff) + 1]] <- er(src, av[r, "Sum Sq"], av[r, "Df"])
  }
  eff[[length(eff) + 1]] <- list(source = "Error", ss = sse, df = dfe, ms = mse, f = NA, sig = NA, partial_eta_squared = NA)
  eff[[length(eff) + 1]] <- list(source = "Total", ss = sum(y^2), df = n, ms = NA, f = NA, sig = NA, partial_eta_squared = NA)
  eff[[length(eff) + 1]] <- list(source = "Corrected Total", ss = sst, df = n - 1, ms = NA, f = NA, sig = NA, partial_eta_squared = NA)
  lv <- lapply(fac, levels)
  grid <- expand.grid(rev(lapply(lv, function(l) c(l, "Total"))), stringsAsFactors = FALSE)[, length(fs):1, drop = FALSE]
  desc <- lapply(seq_len(nrow(grid)), function(i) {
    sel <- rep(TRUE, n)
    for (f in seq_along(fs)) if (grid[i, f] != "Total") sel <- sel & fac[[f]] == grid[i, f]
    list(levels = unname(unlist(grid[i, ])), mean = mean(y[sel]), sd = sd(y[sel]), n = sum(sel))
  })
  cell <- interaction(fac, drop = TRUE)
  ph <- list()
  if (!identical(a$tukey, FALSE)) for (f in seq_along(fs)) {
    l <- lv[[f]]; k <- length(l); if (k < 3) next
    q <- qtukey(1 - al, k, dfe); rows <- list()
    for (i in 1:k) for (j in 1:k) {
      if (i == j) next
      yi <- y[fac[[f]] == l[i]]; yj <- y[fac[[f]] == l[j]]
      diff <- mean(yi) - mean(yj); se <- sqrt(mse * (1 / length(yi) + 1 / length(yj)))
      rows[[length(rows) + 1]] <- list(group_i = l[i], group_j = l[j], mean_difference = diff, se = se,
        sig = ptukey(abs(diff) / (se / sqrt(2)), k, dfe, lower.tail = FALSE),
        ci_lower = diff - q * se / sqrt(2), ci_upper = diff + q * se / sqrt(2))
    }
    ph[[length(ph) + 1]] <- list(factor = fs[f], rows = rows)
  }
  out <- list(analysis = "factorial_anova", dependent = dep, factors = I(fs), levels = unname(lv), n = n,
              descriptives = desc, levene = levene(y, cell, mean), levene_median = levene(y, cell, median),
              effects = eff, r_square = 1 - sse / sst, adjusted_r_square = 1 - (sse / dfe) / (sst / (n - 1)),
              post_hoc = ph)
  if (length(fs) >= 2) out$profile <- lapply(lv[[1]], function(a1) sapply(lv[[2]], function(b1)
    mean(y[fac[[1]] == a1 & fac[[2]] == b1]), USE.NAMES = FALSE))
  out
}

repeated_an <- function(d, a, case) {
  lev <- unlist(a$levels); al <- alpha_of(case)
  Y <- as.matrix(d[complete.cases(d[, lev]), lev]); n <- nrow(Y); k <- ncol(Y); dd <- k - 1
  C <- contr.poly(k); Z <- Y %*% C
  S <- crossprod(scale(Z, scale = FALSE))
  gg <- sum(diag(S))^2 / (dd * sum(diag(S %*% S)))
  hf <- min(1, (n * dd * gg - 2) / (dd * (n - 1) - dd^2 * gg))
  if (dd >= 2) {
    W <- det(S) / (sum(diag(S)) / dd)^dd
    stopifnot(abs(W - mauchly.test(lm(Y ~ 1), X = ~1)$statistic) < 1e-10)
    rho <- 1 - (2 * dd^2 + dd + 2) / (6 * dd * (n - 1)); chi <- -rho * (n - 1) * log(W); f <- dd * (dd + 1) / 2 - 1
    w2 <- (dd + 2) * (dd - 1) * (dd - 2) * (2 * dd^3 + 6 * dd^2 + 3 * dd + 2) / (288 * dd^2 * (n - 1)^2 * rho^2)
    sig <- 1 - (pchisq(chi, f) + w2 * (pchisq(chi, f + 4) - pchisq(chi, f)))
    mau <- list(w = W, chi_square = chi, df = f, sig = sig, greenhouse_geisser = gg, huynh_feldt = hf, lower_bound = 1 / dd)
  } else {
    mau <- list(w = 1, chi_square = 0, df = 0, greenhouse_geisser = 1, huynh_feldt = 1, lower_bound = 1)
  }
  idata <- data.frame(level = factor(lev, levels = lev))
  av <- car::Anova(lm(Y ~ 1), idata = idata, idesign = ~level, type = 3)
  ut <- summary(av, multivariate = FALSE)$univariate.tests
  ssf <- ut["level", "Sum Sq"]; sse <- ut["level", "Error SS"]
  F <- (ssf / dd) / (sse / (dd * (n - 1)))
  eps <- c(1, gg, hf, 1 / dd); lab <- c("Sphericity Assumed", "Greenhouse-Geisser", "Huynh-Feldt", "Lower-bound")
  within <- lapply(1:4, function(i) list(correction = lab[i], ss = ssf, df = dd * eps[i], ms = ssf / (dd * eps[i]), f = F,
    sig = pf(F, dd * eps[i], dd * (n - 1) * eps[i], lower.tail = FALSE), partial_eta_squared = ssf / (ssf + sse)))
  werr <- lapply(1:4, function(i) list(correction = lab[i], ss = sse, df = dd * (n - 1) * eps[i],
    ms = sse / (dd * (n - 1) * eps[i])))
  # One within factor: the multivariate tests are Hotelling's T-squared
  # test of the contrasts' means (the intercept of Z ~ 1); with two levels
  # it is the paired t test squared.
  names_spss <- c("Pillai's Trace", "Wilks' Lambda", "Hotelling's Trace", "Roy's Largest Root")
  zbar <- colMeans(Z); Sz <- cov(Z)
  T2 <- n * drop(t(zbar) %*% solve(Sz) %*% zbar); lam <- T2 / (n - 1)
  Fm <- (n - dd) / (dd * (n - 1)) * T2
  vals <- c(lam / (1 + lam), 1 / (1 + lam), lam, lam)
  multi <- lapply(1:4, function(i) list(test = names_spss[i], value = vals[i], f = Fm, df1 = dd, df2 = n - dd,
                                        sig = pf(Fm, dd, n - dd, lower.tail = FALSE), partial_eta_squared = vals[1]))
  if (dd >= 2) {
    fz <- lm(Z ~ 1)
    for (i in 1:4) {
      st <- anova(fz, test = c("Pillai", "Wilks", "Hotelling-Lawley", "Roy")[i])
      stopifnot(abs(st[1, 2] - vals[i]) < 1e-10, abs(st[1, 3] - Fm) < 1e-8 * Fm)
    }
  } else {
    stopifnot(abs(Fm - t.test(Y[, 1], Y[, 2], paired = TRUE)$statistic^2) < 1e-8 * Fm)
  }
  zb <- colMeans(Z)
  orders <- c("Linear", "Quadratic", "Cubic")
  contrasts <- lapply(1:dd, function(j) {
    ss <- n * zb[j]^2; er <- S[j, j]; f <- ss / (er / (n - 1))
    list(contrast = if (j <= 3) orders[j] else paste("Order", j), ss = unname(ss), error_ss = er, df_error = n - 1, f = unname(f),
         sig = unname(pf(f, 1, n - 1, lower.tail = FALSE)), partial_eta_squared = unname(ss / (ss + er)))
  })
  gm <- mean(Y); sm <- rowMeans(Y)
  ssi <- n * k * gm^2; sss <- k * sum((sm - gm)^2)
  m <- k * (k - 1) / 2; pw <- list()
  for (i in 1:k) for (j in 1:k) {
    if (i == j) next
    tt <- t.test(Y[, i], Y[, j], paired = TRUE)
    se <- sd(Y[, i] - Y[, j]) / sqrt(n); md <- mean(Y[, i] - Y[, j]); q <- qt(1 - al / (2 * m), n - 1)
    pw[[length(pw) + 1]] <- list(level_i = lev[i], level_j = lev[j], mean_difference = md, se = se,
                                 sig = min(1, tt$p.value * m), ci_lower = md - q * se, ci_upper = md + q * se)
  }
  list(analysis = "repeated_anova", factor = if (is.null(a$factor)) "factor1" else a$factor, levels = I(lev), n = n,
       descriptives = lapply(1:k, function(j) list(level = lev[j], mean = mean(Y[, j]), sd = sd(Y[, j]), n = n)),
       multivariate = multi, mauchly = mau, within = within, within_error = werr, contrasts = contrasts,
       intercept = list(source = "Intercept", ss = ssi, df = 1, ms = ssi, f = ssi / (sss / (n - 1)),
                        sig = pf(ssi / (sss / (n - 1)), 1, n - 1, lower.tail = FALSE), partial_eta_squared = ssi / (ssi + sss)),
       between_error = list(source = "Error", ss = sss, df = n - 1, ms = sss / (n - 1)),
       pairwise = pw)
}

pmodel <- function(fit, outcome, terms, al) {
  s <- summary(fit); cf <- s$coefficients; ci <- confint(fit, level = 1 - al)
  fs <- s$fstatistic
  list(outcome = outcome, r = sqrt(s$r.squared), r_square = s$r.squared, mse = s$sigma^2,
       f = unname(fs[1]), df1 = unname(fs[2]), df2 = unname(fs[3]),
       p = unname(pf(fs[1], fs[2], fs[3], lower.tail = FALSE)),
       coefficients = lapply(seq_len(nrow(cf)), function(i) list(term = terms[i], coeff = cf[i, 1], se = cf[i, 2],
         t = cf[i, 3], p = cf[i, 4], llci = ci[i, 1], ulci = ci[i, 2])))
}
peffect <- function(m, i) { c <- m$coefficients[[i]]; list(effect = c$coeff, se = c$se, t = c$t, p = c$p, llci = c$llci, ulci = c$ulci) }

mediation <- function(d, a, case) {
  x <- a$x; ms <- unlist(a$mediators); y <- a$y; cv <- unlist(a$covariates); al <- alpha_of(case)
  dat <- d[complete.cases(d[, c(x, ms, y, cv)]), c(x, ms, y, cv)]
  models <- lapply(ms, function(m) pmodel(lm(reformulate(c(x, cv), m), dat), m, c("constant", x, cv), al))
  ym <- pmodel(lm(reformulate(c(x, ms, cv), y), dat), y, c("constant", x, ms, cv), al)
  tm <- pmodel(lm(reformulate(c(x, cv), y), dat), y, c("constant", x, cv), al)
  ab <- sapply(seq_along(ms), function(j) models[[j]]$coefficients[[2]]$coeff * ym$coefficients[[2 + j]]$coeff)
  ind <- lapply(seq_along(ms), function(j) list(mediator = ms[j], effect = ab[j]))
  if (length(ms) > 1) ind[[length(ind) + 1]] <- list(mediator = "TOTAL", effect = sum(ab))
  sob <- lapply(seq_along(ms), function(j) {
    aa <- models[[j]]$coefficients[[2]]; bb <- ym$coefficients[[2 + j]]
    se <- sqrt(bb$coeff^2 * aa$se^2 + aa$coeff^2 * bb$se^2); z <- aa$coeff * bb$coeff / se
    list(mediator = ms[j], effect = aa$coeff * bb$coeff, se = se, z = z, p = 2 * pnorm(-abs(z)))
  })
  list(analysis = "mediation", x = x, mediators = I(ms), y = y, covariates = I(if (is.null(cv)) character(0) else cv),
       n = nrow(dat), models = c(models, list(ym)), total_model = tm, total_effect = peffect(tm, 2),
       direct_effect = peffect(ym, 2), indirect = ind, sobel = sob)
}

moderation <- function(d, a, case) {
  x <- a$x; w <- a$w; y <- a$y; cv <- unlist(a$covariates); al <- alpha_of(case)
  dat <- d[complete.cases(d[, c(x, w, y, cv)]), c(x, w, y, cv)]; n <- nrow(dat)
  if (isTRUE(a$center)) { dat[[x]] <- dat[[x]] - mean(dat[[x]]); dat[[w]] <- dat[[w]] - mean(dat[[w]]) }
  dat$Int_1 <- dat[[x]] * dat[[w]]
  full <- lm(reformulate(c(x, w, "Int_1", cv), y), dat); red <- lm(reformulate(c(x, w, cv), y), dat)
  mod <- pmodel(full, y, c("constant", x, w, "Int_1", cv), al)
  r2f <- summary(full)$r.squared; r2r <- summary(red)$r.squared; df2 <- full$df.residual
  fch <- (r2f - r2r) / ((1 - r2f) / df2)
  b <- coef(full); V <- vcov(full); tq <- qt(1 - al / 2, df2)
  at <- function(wv) { e <- unname(b[x] + b["Int_1"] * wv)
    se <- sqrt(V[x, x] + 2 * wv * V[x, "Int_1"] + wv^2 * V["Int_1", "Int_1"]); t <- e / se
    list(w = wv, effect = e, se = se, t = t, p = 2 * pt(-abs(t), df2), llci = e - tq * se, ulci = e + tq * se) }
  wv <- dat[[w]]; u <- sort(unique(wv))
  out <- list(analysis = "moderation", x = x, w = w, y = y, covariates = I(if (is.null(cv)) character(0) else cv), n = n,
              centered = isTRUE(a$center), model = mod,
              interaction = list(r2_change = r2f - r2r, f = fch, df1 = 1, df2 = df2, p = pf(fch, 1, df2, lower.tail = FALSE)))
  if (length(u) == 2) {
    out$w_values <- "values"; out$conditional <- lapply(u, at)
  } else {
    out$w_values <- "sd"; out$conditional <- lapply(c(mean(wv) - sd(wv), mean(wv), mean(wv) + sd(wv)), at)
    qa <- b["Int_1"]^2 - tq^2 * V["Int_1", "Int_1"]; qb <- 2 * (b[x] * b["Int_1"] - tq^2 * V[x, "Int_1"])
    qc <- b[x]^2 - tq^2 * V[x, x]; disc <- qb^2 - 4 * qa * qc
    roots <- if (disc >= 0) sort(unname(c((-qb - sqrt(disc)) / (2 * qa), (-qb + sqrt(disc)) / (2 * qa)))) else numeric(0)
    roots <- roots[roots >= min(u) & roots <= max(u)]
    ws <- sort(c(min(u) + (max(u) - min(u)) * (0:20) / 20, roots))
    out$johnson_neyman <- list(points = lapply(roots, function(r) list(value = r, percent_below = 100 * mean(wv < r),
                                                                       percent_above = 100 * mean(wv > r))),
                               table = lapply(ws, at))
  }
  out
}

run_analysis <- function(d, a, case) {
  f <- switch(a$analysis,
              descriptives = descriptives, frequencies = frequencies, validity = validity,
              reliability = reliability, correlation = correlation, normality = normality,
              regression = regression, one_sample_t = one_sample_t, independent_t = independent_t,
              paired_t = paired_t, anova = anova_one, crosstab = crosstab, mann_whitney = mann_whitney,
              wilcoxon = wilcoxon, kruskal_wallis = kruskal_wallis, logistic = logistic,
              factor = factor_an, factorial_anova = factorial_an, repeated_anova = repeated_an,
              mediation = mediation, moderation = moderation,
              stop("unknown analysis ", a$analysis))
  f(d, a, case)
}

dir.create(out_dir, showWarnings = FALSE, recursive = TRUE)
for (case in cases) {
  if (length(args) && !(case$name %in% args)) next
  message("case ", case$name)
  d <- prepare(case)
  g <- list(case = case$name,
            sources = list(R = paste(R.version$major, R.version$minor, sep = "."),
                           car = as.character(packageVersion("car")),
                           nortest = as.character(packageVersion("nortest")),
                           lmtest = as.character(packageVersion("lmtest")),
                           psych = as.character(packageVersion("psych")),
                           GPArotation = as.character(packageVersion("GPArotation"))),
            cases = nrow(d),
            results = lapply(case$spec$analyses, function(a) run_analysis(d, a, case)))
  write(toJSON(g, auto_unbox = TRUE, digits = NA, pretty = TRUE, null = "null", na = "null"),
        file.path(out_dir, paste0(case$name, ".json")))
}
