# Reference results for kantor_pls's round-2 analyses (moderation,
# higher-order constructs, PLSpredict, IPMA, multigroup analysis and
# MICOM), from seminr and cSEM, written to
# crates/kantor_pls/tests/goldens/round2.json.
#
#   Rscript tools/pls/round2.R
#
# Every value here is deterministic (no resampling), so Kantor must agree
# to 1e-6:
#
# - moderation: seminr's two_stage and product_indicator interaction terms;
#   f² as SmartPLS computes it (R² with and without the interaction from
#   the same construct scores, lm()).
# - higher-order constructs: repeated indicators (seminr with the items
#   listed twice); embedded two-stage (stage two estimated by seminr on the
#   repeated-indicators model's dimension scores); disjoint two-stage
#   (seminr's higher_composite()).
# - PLSpredict: seminr's predict_pls() with leave-one-out (no random
#   folds), earliest and direct antecedents; Q²predict from its
#   predictions against the leave-one-out training mean.
# - IPMA: cSEM's doIPMA() on the indicators rescaled to 0-100, the
#   rescaling SmartPLS does first.
# - MGA: seminr in each group; MICOM's c and step 3's statistics computed
#   here from seminr's weights on the pooled, standardized data (Henseler,
#   Ringle & Sarstedt 2016).
#
# Only R packages are run (GPL-3); no code of theirs is copied into Kantor.

suppressPackageStartupMessages({
  library(jsonlite)
  library(seminr)
  library(cSEM)
})

script_dir <- dirname(normalizePath(sub("--file=", "", grep("--file=", commandArgs(FALSE), value = TRUE))))
root <- normalizePath(file.path(script_dir, "..", ".."))
tests <- file.path(root, "crates", "kantor_pls", "tests")
data_of <- function(f) read.csv(file.path(tests, "data", f), check.names = FALSE)

pairs_of <- function(pc) {
  out <- list()
  for (f in rownames(pc)) for (t in colnames(pc)) if (pc[f, t] != 0) out[[length(out) + 1]] <- list(from = f, to = t, value = pc[f, t])
  out
}
outer_of <- function(m, what) {
  w <- if (what == "loading") m$outer_loadings else m$outer_weights
  out <- list()
  for (con in colnames(w)) for (ind in rownames(w)) if (w[ind, con] != 0) out[[length(out) + 1]] <- list(construct = con, indicator = ind, value = w[ind, con])
  out
}
r2_of <- function(m) setNames(as.list(m$rSquared["Rsq", ]), colnames(m$rSquared))
basics <- function(m) list(paths = pairs_of(m$path_coef), loadings = outer_of(m, "loading"),
                           weights = outer_of(m, "weight"), r2 = r2_of(m))
# R² of `y` on `xs` from construct scores (SmartPLS's f²).
r2_lm <- function(sc, y, xs) summary(lm(sc[, y] ~ sc[, xs, drop = FALSE]))$r.squared

out <- list(sources = list(seminr = as.character(packageVersion("seminr")),
                           cSEM = as.character(packageVersion("cSEM"))))

# Moderation.
mod_data <- data_of("moderation.csv")
for (method in c("two_stage", "product_indicator")) {
  mm <- constructs(
    composite("X", multi_items("X_", 1:4)),
    composite("M", multi_items("M_", 1:3)),
    composite("Y", multi_items("Y_", 1:4)),
    interaction_term(iv = "X", moderator = "M", method = if (method == "two_stage") two_stage else product_indicator))
  sm <- relationships(paths(from = c("X", "M", "X*M"), to = "Y"))
  m <- suppressMessages(estimate_pls(mod_data, mm, sm))
  sc <- m$construct_scores
  r2_full <- r2_lm(sc, "Y", c("X", "M", "X*M"))
  r2_less <- r2_lm(sc, "Y", c("X", "M"))
  b <- basics(m)
  b$paths <- lapply(b$paths, function(p) { p$from <- sub("X\\*M", "X x M", p$from); p })
  # Product-indicator items are named "X_1*M_1" in both.
  b$loadings <- Filter(function(o) o$construct != "X*M", b$loadings)
  b$weights <- Filter(function(o) o$construct != "X*M", b$weights)
  b$f2_interaction <- (r2_full - r2_less) / (1 - r2_full)
  out[[paste0("moderation_", method)]] <- b
}

# Higher-order constructs.
hoc_data <- data_of("hoc.csv")
items_A <- multi_items("A_", 1:3); items_B <- multi_items("B_", 1:3); items_C <- multi_items("C_", 1:4)
repeated <- function(mode_h) {
  mm <- constructs(
    composite("X", multi_items("X_", 1:3)),
    composite("A", items_A), composite("B", items_B), composite("C", items_C),
    composite("H", c(items_A, items_B, items_C), weights = mode_h),
    composite("Y", multi_items("Y_", 1:3)))
  sm <- if (identical(mode_h, mode_A)) {
    relationships(paths(from = "X", to = "H"), paths(from = "H", to = c("A", "B", "C", "Y")))
  } else {
    relationships(paths(from = c("A", "B", "C"), to = "H"), paths(from = "X", to = "H"), paths(from = "H", to = "Y"))
  }
  suppressMessages(estimate_pls(hoc_data, mm, sm))
}
rep_a <- repeated(mode_A)
out$hoc_repeated <- basics(rep_a)
# Embedded two-stage: stage two on stage one's dimension scores.
stage2 <- function(stage1, mode_h) {
  d2 <- cbind(hoc_data, A_s = stage1$construct_scores[, "A"], B_s = stage1$construct_scores[, "B"],
              C_s = stage1$construct_scores[, "C"])
  mm <- constructs(
    composite("X", multi_items("X_", 1:3)),
    composite("H", c("A_s", "B_s", "C_s"), weights = mode_h),
    composite("Y", multi_items("Y_", 1:3)))
  sm <- relationships(paths(from = "X", to = "H"), paths(from = "H", to = "Y"))
  m <- suppressMessages(estimate_pls(d2, mm, sm))
  b <- basics(m)
  ren <- function(o) { o$indicator <- sub("_s$", "", o$indicator); o }
  b$loadings <- lapply(b$loadings, ren)
  b$weights <- lapply(b$weights, ren)
  b
}
out$hoc_embedded <- stage2(rep_a, mode_A)
out$hoc_embedded$stage1 <- basics(rep_a)
out$hoc_formative <- stage2(repeated(mode_B), mode_B)
# Disjoint two-stage: seminr's own higher_composite().
mm <- constructs(
  composite("X", multi_items("X_", 1:3)),
  composite("A", items_A), composite("B", items_B), composite("C", items_C),
  higher_composite("H", c("A", "B", "C"), method = two_stage),
  composite("Y", multi_items("Y_", 1:3)))
sm <- relationships(paths(from = "X", to = "H"), paths(from = "H", to = "Y"))
dis <- suppressMessages(estimate_pls(hoc_data, mm, sm))
b <- basics(dis)
b$loadings <- Filter(function(o) o$construct == "H" || o$construct %in% c("X", "Y"), b$loadings)
b$weights <- Filter(function(o) o$construct == "H" || o$construct %in% c("X", "Y"), b$weights)
b$paths <- Filter(function(p) p$from %in% c("X", "H") && p$to %in% c("H", "Y"), b$paths)
out$hoc_disjoint <- b

# PLSpredict, leave-one-out.
ecsi <- data_of("ecsi_synth.csv")
ecsi_model <- fromJSON(file.path(tests, "models", "ecsi.json"), simplifyVector = FALSE)
ecsi_mm <- do.call(constructs, lapply(ecsi_model$constructs, function(c) composite(c$name, unlist(c$indicators))))
expand <- function(paths) {
  o <- list()
  for (p in paths) {
    if (is.null(names(p))) o[[length(o) + 1]] <- c(p[[1]], p[[2]])
    else for (f in unlist(p$from)) for (t in unlist(p$to)) o[[length(o) + 1]] <- c(f, t)
  }
  o
}
ecsi_paths <- expand(ecsi_model$paths)
ecsi_sm <- do.call(relationships, lapply(ecsi_paths, function(p) paths(from = p[1], to = p[2])))
ecsi_m <- suppressMessages(estimate_pls(ecsi[, unlist(lapply(ecsi_model$constructs, function(c) unlist(c$indicators)))], ecsi_mm, ecsi_sm))
n <- nrow(ecsi)
loo_mean <- function(v) (sum(v) - v) / (length(v) - 1)
for (tech in c("earliest", "direct")) {
  set.seed(1)
  pr <- suppressMessages(predict_pls(ecsi_m, technique = if (tech == "earliest") predict_EA else predict_DA, noFolds = NULL))
  act <- pr$items$item_actuals
  items <- list()
  for (it in colnames(pr$items$PLS_out_of_sample)) {
    y <- act[, it]
    e <- y - pr$items$PLS_out_of_sample[, it]
    l <- y - pr$items$lm_out_of_sample[, it]
    nb <- y - loo_mean(y)
    items[[it]] <- list(pls_rmse = sqrt(mean(e^2)), pls_mae = mean(abs(e)),
                        lm_rmse = sqrt(mean(l^2)), lm_mae = mean(abs(l)),
                        q2_predict = 1 - sum(e^2) / sum(nb^2))
  }
  cons <- list()
  endo <- unique(sapply(ecsi_paths, `[`, 2))
  for (c in endo) {
    y <- pr$composites$actuals_star[, c]
    e <- y - pr$composites$composite_out_of_sample[, c]
    nb <- y - loo_mean(y)
    cons[[c]] <- list(rmse = sqrt(mean(e^2)), mae = mean(abs(e)), q2_predict = 1 - sum(e^2) / sum(nb^2))
  }
  out[[paste0("predict_", tech)]] <- list(indicators = items, constructs = cons)
}

# IPMA (cSEM on data rescaled to 0-100).
ecsi_items <- unlist(lapply(ecsi_model$constructs, function(c) unlist(c$indicators)))
lines <- c(sapply(ecsi_model$constructs, function(c) paste(c$name, "<~", paste(unlist(c$indicators), collapse = " + "))))
for (e in unique(sapply(ecsi_paths, `[`, 2))) {
  preds <- sapply(Filter(function(p) p[2] == e, ecsi_paths), `[`, 1)
  lines <- c(lines, paste(e, "~", paste(preds, collapse = " + ")))
}
modes <- setNames(as.list(rep("modeA", length(ecsi_model$constructs))), sapply(ecsi_model$constructs, function(c) c$name))
ipma_case <- function(lo, hi) {
  d <- ecsi[, ecsi_items]
  for (i in ecsi_items) {
    a <- if (is.null(lo)) min(d[[i]]) else lo
    b <- if (is.null(hi)) max(d[[i]]) else hi
    d[[i]] <- (d[[i]] - a) / (b - a) * 100
  }
  r <- csem(d, paste(lines, collapse = "\n"), .PLS_modes = modes, .disattenuate = FALSE,
            .iter_max = 300, .tolerance = 1e-7)
  ip <- suppressWarnings(doIPMA(r))
  imp <- ip$Construct$Importance
  list(importance = as.list(imp["LOY", ]), performance = as.list(ip$Construct$Performance),
       indicator_importance = as.list(ip$Indicator$Importance["LOY", ]),
       indicator_performance = as.list(ip$Indicator$Performance))
}
out$ipma_scale <- ipma_case(1, 10)
out$ipma_observed <- ipma_case(NULL, NULL)

# Multigroup analysis and MICOM (groups 1 and 2 of G).
mga_mm <- constructs(composite("X", multi_items("X_", 1:4)), composite("M", multi_items("M_", 1:3)),
                     composite("Y", multi_items("Y_", 1:4)))
mga_sm <- relationships(paths(from = "X", to = c("M", "Y")), paths(from = "M", to = "Y"))
mga_items <- c(multi_items("X_", 1:4), multi_items("M_", 1:3), multi_items("Y_", 1:4))
groups <- list()
fits <- list()
for (g in c(1, 2)) {
  dg <- mod_data[mod_data$G == g, mga_items]
  fits[[g]] <- suppressMessages(estimate_pls(dg, mga_mm, mga_sm))
  groups[[as.character(g)]] <- list(n = nrow(dg), paths = pairs_of(fits[[g]]$path_coef), r2 = r2_of(fits[[g]]))
}
pooled <- mod_data[mod_data$G %in% c(1, 2), mga_items]
z <- scale(pooled)
pool_fit <- suppressMessages(estimate_pls(pooled, mga_mm, mga_sm))
micom <- list()
for (c in c("X", "M", "Y")) {
  w1 <- fits[[1]]$outer_weights[, c]; w2 <- fits[[2]]$outer_weights[, c]
  cc <- cor(z[, names(w1)] %*% w1, z[, names(w2)] %*% w2)[1, 1]
  s <- pool_fit$construct_scores[, c]
  g1 <- mod_data$G[mod_data$G %in% c(1, 2)] == 1
  micom[[c]] <- list(c = cc, mean_diff = mean(s[g1]) - mean(s[!g1]),
                     var_diff = log(var(s[g1])) - log(var(s[!g1])))
}
out$mga <- list(groups = groups, micom = micom)

write(toJSON(out, auto_unbox = TRUE, digits = NA, pretty = TRUE, null = "null", na = "null"),
      file.path(tests, "goldens", "round2.json"))
message("wrote ", file.path(tests, "goldens", "round2.json"))
