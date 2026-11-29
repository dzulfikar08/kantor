# Reference results for kantor_stats's golden tests, from R.
#
#   Rscript tools/stats/goldens.R data      # (re)write tests/data/*.csv
#   Rscript tools/stats/goldens.R [CASE...] # write tests/goldens/CASE.json
#
# Reads crates/kantor_stats/tests/cases.json (each case: a CSV under
# tests/data and a spec in the docs/stats-json.md format), computes every
# analysis with R's reference functions (stats; car for Levene and VIF;
# nortest::lillie.test; lmtest for Durbin-Watson and Breusch-Pagan; psych
# for alpha, SMC and type-2 skewness/kurtosis) and writes the values in the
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
# R 4.5.3, car 3.1-5, nortest 1.0-4, lmtest 0.9-40, psych 2.6.9, jsonlite 2.0.0.
# CI installs the same versions (.github/workflows/ci.yml, stats-goldens).

suppressPackageStartupMessages({
  library(jsonlite)
  library(car)
  library(nortest)
  library(lmtest)
  library(psych)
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
  message("wrote ", d)
}

if (length(args) && args[1] == "data") {
  write_data()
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

run_analysis <- function(d, a, case) {
  f <- switch(a$analysis,
              descriptives = descriptives, frequencies = frequencies, validity = validity,
              reliability = reliability, correlation = correlation, normality = normality,
              regression = regression, one_sample_t = one_sample_t, independent_t = independent_t,
              paired_t = paired_t, anova = anova_one, crosstab = crosstab, mann_whitney = mann_whitney,
              wilcoxon = wilcoxon, kruskal_wallis = kruskal_wallis,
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
                           psych = as.character(packageVersion("psych"))),
            cases = nrow(d),
            results = lapply(case$spec$analyses, function(a) run_analysis(d, a, case)))
  write(toJSON(g, auto_unbox = TRUE, digits = NA, pretty = TRUE, null = "null", na = "null"),
        file.path(out_dir, paste0(case$name, ".json")))
}
