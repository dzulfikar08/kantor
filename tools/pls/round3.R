# Reference results for kantor_pls's round-3 analyses
# (docs/decisions/0019-pls-round-3.md): quadratic effects, moderated
# mediation, PLSpredict and IPMA with interaction terms and higher-order
# constructs, CVPAT, and multigroup comparisons beyond paths, from seminr
# and cSEM; written to crates/kantor_pls/tests/goldens/round3.json.
#
#   Rscript tools/pls/round3.R
#
# Every value here is deterministic (no resampling), so Kantor must agree
# to 1e-6:
#
# - quadratic effect: seminr's quadratic_term() (two-stage); f² from lm()
#   on its construct scores, as SmartPLS computes it.
# - moderated mediation: seminr's two-stage interaction on a mediated path;
#   the index of moderated mediation (Hayes 2015) and the conditional
#   indirect effects at the moderator's mean and ±1 SD from its paths.
# - PLSpredict leave-one-out on models with an interaction term and with
#   higher-order constructs: no package does it (seminr and cSEM refuse),
#   so each training sample is estimated by seminr here, stage one
#   included, the holdout case's derived columns (product of stage-one
#   scores, dimension scores) made with the training sample's stage one,
#   and predicted as seminr's predict_pls() does. That code is checked
#   against predict_pls() on an ordinary model first.
# - CVPAT (Liengaard et al. 2021) from those leave-one-out predictions: each
#   case's squared error averaged over the indicators, PLS against the
#   indicator averages (IA) and the linear model (LM), paired t test as
#   cSEM's testCVPAT().
# - IPMA with cSEM's doIPMA(): repeated indicators as duplicated columns,
#   a two-stage higher-order construct measured by its dimensions' 0-100
#   performance scores, an interaction term as a single-item construct
#   (left out of the map).
# - multigroup analysis: seminr per group, its loadings, weights, R²,
#   indirect and total effects.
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
r2_lm <- function(sc, y, xs) summary(lm(sc[, y] ~ sc[, xs, drop = FALSE]))$r.squared
total_of <- function(B) { k <- nrow(B); T <- solve(diag(k) - B) - diag(k); dimnames(T) <- dimnames(B); T }
rename <- function(b, from, to) {
  f <- function(x) { x[x == from] <- to; x }
  b$paths <- lapply(b$paths, function(p) { p$from <- f(p$from); p$to <- f(p$to); p })
  b$loadings <- Filter(function(o) o$construct != from, b$loadings)
  b$weights <- Filter(function(o) o$construct != from, b$weights)
  b
}

# An ordinary composite model: blocks (construct -> items), edges (from, to).
fit_pls <- function(d, blocks, edges) {
  mm <- do.call(constructs, unname(lapply(names(blocks), function(n) composite(n, blocks[[n]]))))
  sm <- do.call(relationships, lapply(edges, function(e) paths(from = e[1], to = e[2])))
  suppressMessages(estimate_pls(d, mm, sm))
}

out <- list(sources = list(seminr = as.character(packageVersion("seminr")),
                           cSEM = as.character(packageVersion("cSEM"))))

# Quadratic effect.
mm_data <- data_of("modmed.csv")
items3 <- function(p) multi_items(paste0(p, "_"), 1:3)
mm <- constructs(composite("X", items3("X")), composite("ME", items3("ME")), composite("Y", items3("Y")),
                 quadratic_term("X", method = two_stage))
sm <- relationships(paths(from = "X", to = c("ME", "Y")), paths(from = "ME", to = "Y"), paths(from = "X*X", to = "Y"))
q <- suppressMessages(estimate_pls(mm_data, mm, sm))
b <- rename(basics(q), "X*X", "X x X")
sc <- q$construct_scores
b$f2_quadratic <- (r2_lm(sc, "Y", c("X", "ME", "X*X")) - r2_lm(sc, "Y", c("X", "ME"))) / (1 - r2_lm(sc, "Y", c("X", "ME", "X*X")))
out$quadratic <- b

# Moderated mediation: W moderates X -> ME, ME -> Y.
mm <- constructs(composite("X", items3("X")), composite("W", items3("W")), composite("ME", items3("ME")),
                 composite("Y", items3("Y")), interaction_term(iv = "X", moderator = "W", method = two_stage))
sm <- relationships(paths(from = c("X", "W", "X*W"), to = "ME"), paths(from = c("ME", "X"), to = "Y"))
mmed <- suppressMessages(estimate_pls(mm_data, mm, sm))
B <- mmed$path_coef
b <- rename(basics(mmed), "X*W", "X x W")
b$index <- B["X*W", "ME"] * B["ME", "Y"]
b$conditional <- sapply(c(-1, 0, 1), function(w) (B["X", "ME"] + B["X*W", "ME"] * w) * B["ME", "Y"])
out$moderated_mediation <- b

# PLSpredict, leave-one-out, done by hand.
# build(tr): every row's model columns, derived ones from a stage one
# estimated on the rows tr. Returns predictions per case and item.
loo_predict <- function(build, blocks, edges, targets, approach) {
  full <- build(seq_len(N))
  cols <- unique(unlist(blocks))
  fm <- fit_pls(full[, cols], blocks, edges)
  actual_eta <- fm$construct_scores
  cons <- names(blocks)
  endo <- unique(sapply(edges, `[`, 2))
  exo <- setdiff(cons, endo)
  keys <- unlist(lapply(targets, function(j) paste(j, blocks[[j]], sep = "|")))
  P <- matrix(NA, N, length(keys), dimnames = list(NULL, keys)); L <- P; NV <- P
  E <- matrix(NA, N, length(targets), dimnames = list(NULL, targets)); EN <- E
  for (h in seq_len(N)) {
    tr <- setdiff(seq_len(N), h)
    d <- build(tr)
    m <- fit_pls(d[tr, cols], blocks, edges)
    mu <- colMeans(d[tr, cols]); s <- apply(d[tr, cols], 2, sd)
    z <- (unlist(d[h, cols]) - mu) / s
    score <- sapply(cons, function(j) sum(m$outer_weights[blocks[[j]], j] * z[blocks[[j]]]))
    Bm <- m$path_coef[cons, cons]; Tm <- total_of(Bm)
    for (j in targets) {
      preds <- sapply(Filter(function(e) e[2] == j, edges), `[`, 1)
      eta <- if (approach == "earliest") sum(Tm[exo, j] * score[exo]) else sum(Bm[preds, j] * score[preds])
      E[h, j] <- eta
      EN[h, j] <- mean(actual_eta[tr, j])
      from <- if (approach == "earliest") exo else preds
      xs <- unique(unlist(blocks[from]))
      X <- cbind(1, as.matrix(d[tr, xs]))
      for (i in blocks[[j]]) {
        key <- paste(j, i, sep = "|")
        P[h, key] <- mu[i] + s[i] * m$outer_loadings[i, j] * eta
        NV[h, key] <- mu[i]
        coef <- qr.solve(X, d[tr, i])
        L[h, key] <- sum(c(1, unlist(d[h, xs])) * coef)
      }
    }
  }
  list(P = P, L = L, NV = NV, E = E, EN = EN, actual = full, actual_eta = actual_eta, keys = keys)
}
metrics <- function(pr, skip = character()) {
  items <- list()
  for (key in setdiff(pr$keys, skip)) {
    i <- sub(".*\\|", "", key)
    y <- pr$actual[, i]
    e <- y - pr$P[, key]; l <- y - pr$L[, key]; nb <- y - pr$NV[, key]
    items[[key]] <- list(pls_rmse = sqrt(mean(e^2)), pls_mae = mean(abs(e)), lm_rmse = sqrt(mean(l^2)),
                         lm_mae = mean(abs(l)), q2_predict = 1 - sum(e^2) / sum(nb^2))
  }
  cons <- list()
  for (j in colnames(pr$E)) {
    y <- pr$actual_eta[, j]
    e <- y - pr$E[, j]; nb <- y - pr$EN[, j]
    cons[[j]] <- list(rmse = sqrt(mean(e^2)), mae = mean(abs(e)), q2_predict = 1 - sum(e^2) / sum(nb^2))
  }
  list(indicators = items, constructs = cons)
}
cvpat_test <- function(lp, lb) {
  D <- lp - lb; n <- length(D)
  t <- mean(D) / sqrt(var(D) / n)
  list(loss = mean(lb), diff = mean(D), t = t, p = 2 * (1 - pt(abs(t), n - 1)), p_one_tailed = pt(t, n - 1))
}
# Losses per case: squared errors averaged over the keys.
cvpat <- function(actual, P, NV, L, groups) {
  lapply(groups, function(keys) {
    sq <- function(M) rowMeans((actual[, sub(".*\\|", "", keys), drop = FALSE] - M[, keys, drop = FALSE])^2)
    lp <- sq(P)
    list(pls_loss = mean(lp), ia = cvpat_test(lp, sq(NV)), lm = cvpat_test(lp, sq(L)))
  })
}

# The hand-made prediction against seminr's predict_pls() on ECSI.
ecsi <- data_of("ecsi_synth.csv")
ecsi_model <- fromJSON(file.path(tests, "models", "ecsi.json"), simplifyVector = FALSE)
ecsi_blocks <- setNames(lapply(ecsi_model$constructs, function(c) unlist(c$indicators)), sapply(ecsi_model$constructs, function(c) c$name))
ecsi_edges <- list()
for (p in ecsi_model$paths) {
  if (is.null(names(p))) ecsi_edges[[length(ecsi_edges) + 1]] <- c(p[[1]], p[[2]])
  else for (f in unlist(p$from)) for (t in unlist(p$to)) ecsi_edges[[length(ecsi_edges) + 1]] <- c(f, t)
}
ecsi_endo <- unique(sapply(ecsi_edges, `[`, 2))
N <- nrow(ecsi)
ecsi_m <- fit_pls(ecsi, ecsi_blocks, ecsi_edges)
set.seed(1)
pr_s <- suppressMessages(predict_pls(ecsi_m, technique = predict_EA, noFolds = NULL))
pr_h <- loo_predict(function(tr) ecsi, ecsi_blocks, ecsi_edges, ecsi_endo, "earliest")
for (key in pr_h$keys) {
  i <- sub(".*\\|", "", key)
  stopifnot(max(abs(pr_h$P[, key] - pr_s$items$PLS_out_of_sample[, i])) < 1e-8)
  stopifnot(max(abs(pr_h$L[, key] - pr_s$items$lm_out_of_sample[, i])) < 1e-8)
}
message("hand-made PLSpredict agrees with seminr's predict_pls()")

# CVPAT on ECSI (seminr's predictions), overall and per construct.
ecsi_groups <- c(list(overall = pr_h$keys), lapply(setNames(ecsi_endo, ecsi_endo), function(j) paste(j, ecsi_blocks[[j]], sep = "|")))
loo_mean <- function(v) (sum(v) - v) / (length(v) - 1)
ecsi_items <- sub(".*\\|", "", pr_h$keys)
NVs <- sapply(ecsi_items, function(i) loo_mean(ecsi[, i])); colnames(NVs) <- pr_h$keys
Ps <- pr_s$items$PLS_out_of_sample[, ecsi_items]; colnames(Ps) <- pr_h$keys
Ls <- pr_s$items$lm_out_of_sample[, ecsi_items]; colnames(Ls) <- pr_h$keys
out$cvpat_ecsi <- cvpat(ecsi, Ps, NVs, Ls, ecsi_groups)

# Moderated mediation model: two-stage interaction term.
N <- nrow(mm_data)
main_blocks <- list(X = items3("X"), W = items3("W"), ME = items3("ME"), Y = items3("Y"))
main_edges <- list(c("X", "ME"), c("W", "ME"), c("ME", "Y"), c("X", "Y"))
std_on <- function(v, tr) (v - mean(v[tr])) / sd(v[tr])
build_mod <- function(tr) {
  s1 <- fit_pls(mm_data[tr, ], main_blocks, main_edges)
  sx <- as.matrix(sapply(main_blocks$X, function(i) std_on(mm_data[, i], tr))) %*% s1$outer_weights[main_blocks$X, "X"]
  sw <- as.matrix(sapply(main_blocks$W, function(i) std_on(mm_data[, i], tr))) %*% s1$outer_weights[main_blocks$W, "W"]
  cbind(mm_data, XW = as.vector(sx * sw))
}
mod_blocks <- c(main_blocks, list(XW = "XW"))
mod_edges <- c(main_edges, list(c("XW", "ME")))
for (approach in c("earliest", "direct")) {
  pr <- loo_predict(build_mod, mod_blocks, mod_edges, c("ME", "Y"), approach)
  out[[paste0("predict_modmed_", approach)]] <- metrics(pr)
  if (approach == "earliest") {
    groups <- list(overall = pr$keys, ME = grep("^ME\\|", pr$keys, value = TRUE), Y = grep("^Y\\|", pr$keys, value = TRUE))
    out$cvpat_modmed <- cvpat(pr$actual, pr$P, pr$NV, pr$L, groups)
  }
}

# Higher-order constructs: repeated indicators (H reflective, X -> H -> Y).
hoc_data <- data_of("hoc.csv")
N <- nrow(hoc_data)
items_A <- multi_items("A_", 1:3); items_B <- multi_items("B_", 1:3); items_C <- multi_items("C_", 1:4)
rep_blocks <- list(X = multi_items("X_", 1:3), A = items_A, B = items_B, C = items_C,
                   H = c(items_A, items_B, items_C), Y = multi_items("Y_", 1:3))
rep_edges <- list(c("H", "A"), c("H", "B"), c("H", "C"), c("X", "H"), c("H", "Y"))
pr <- loo_predict(function(tr) hoc_data, rep_blocks, rep_edges, c("H", "Y"), "earliest")
out$predict_hoc_repeated <- metrics(pr)
# Embedded two-stage: H measured by stage one's dimension scores.
build_emb <- function(tr) {
  s1 <- fit_pls(hoc_data[tr, ], rep_blocks, rep_edges)
  d <- hoc_data
  for (j in c("A", "B", "C")) {
    its <- rep_blocks[[j]]
    d[[j]] <- as.vector(as.matrix(sapply(its, function(i) std_on(hoc_data[, i], tr))) %*% s1$outer_weights[its, j])
  }
  d
}
emb_blocks <- list(X = multi_items("X_", 1:3), H = c("A", "B", "C"), Y = multi_items("Y_", 1:3))
emb_edges <- list(c("X", "H"), c("H", "Y"))
pr <- loo_predict(build_emb, emb_blocks, emb_edges, c("H", "Y"), "earliest")
out$predict_hoc_embedded <- metrics(pr, skip = grep("^H\\|", pr$keys, value = TRUE))

# IPMA (cSEM's doIPMA on 0-100 data).
ipma_of <- function(d, blocks, edges, target) {
  lines <- sapply(names(blocks), function(n) paste(n, "<~", paste(blocks[[n]], collapse = " + ")))
  for (e in unique(sapply(edges, `[`, 2))) {
    preds <- sapply(Filter(function(p) p[2] == e, edges), `[`, 1)
    lines <- c(lines, paste(e, "~", paste(preds, collapse = " + ")))
  }
  modes <- setNames(as.list(rep("modeA", length(blocks))), names(blocks))
  r <- csem(d, paste(lines, collapse = "\n"), .PLS_modes = modes, .disattenuate = FALSE,
            .iter_max = 300, .tolerance = 1e-7)
  ip <- suppressWarnings(doIPMA(r))
  list(importance = as.list(ip$Construct$Importance[target, ]), performance = as.list(ip$Construct$Performance),
       indicator_importance = as.list(ip$Indicator$Importance[target, ]),
       indicator_performance = as.list(ip$Indicator$Performance))
}
rescale <- function(d, cols, lo, hi) {
  for (i in cols) {
    a <- if (is.null(lo)) min(d[[i]]) else lo
    b <- if (is.null(hi)) max(d[[i]]) else hi
    d[[i]] <- (d[[i]] - a) / (b - a) * 100
  }
  d
}
hoc_items <- c(multi_items("X_", 1:3), items_A, items_B, items_C, multi_items("Y_", 1:3))
# Repeated indicators: H's items as copies named "<item>_h".
d <- rescale(hoc_data, hoc_items, 1, 7)
for (i in c(items_A, items_B, items_C)) d[[paste0(i, "_h")]] <- d[[i]]
rep_blocks_h <- rep_blocks; rep_blocks_h$H <- paste0(c(items_A, items_B, items_C), "_h")
out$ipma_hoc_repeated <- ipma_of(d, rep_blocks_h, rep_edges, "Y")
# Embedded two-stage: stage one's weights, unstandardized and normalized,
# make each dimension's 0-100 score.
d <- rescale(hoc_data, hoc_items, 1, 7)
s1 <- fit_pls(hoc_data, rep_blocks, rep_edges)
for (j in c("A", "B", "C")) {
  its <- rep_blocks[[j]]
  u <- s1$outer_weights[its, j] / apply(d[, its], 2, sd)
  d[[j]] <- as.vector(as.matrix(d[, its]) %*% (u / sum(u)))
}
out$ipma_hoc_embedded <- ipma_of(d, emb_blocks, emb_edges, "Y")
# Interaction term (moderation.csv): its product as a single item.
mod_data <- data_of("moderation.csv")
mod_items <- c(multi_items("X_", 1:4), multi_items("M_", 1:3), multi_items("Y_", 1:4))
mb <- list(X = multi_items("X_", 1:4), M = multi_items("M_", 1:3), Y = multi_items("Y_", 1:4))
s1 <- fit_pls(mod_data, mb, list(c("X", "Y"), c("M", "Y")))
z <- scale(mod_data[, mod_items])
d <- rescale(mod_data, mod_items, NULL, NULL)
d$XM_p <- as.vector((z[, mb$X] %*% s1$outer_weights[mb$X, "X"]) * (z[, mb$M] %*% s1$outer_weights[mb$M, "M"]))
out$ipma_moderation <- ipma_of(d, c(mb, list(XM = "XM_p")), list(c("X", "Y"), c("M", "Y"), c("XM", "Y")), "Y")

# Multigroup analysis: groups 1 and 2 of G, beyond paths.
mga_blocks <- mb
mga_edges <- list(c("X", "M"), c("X", "Y"), c("M", "Y"))
groups <- list()
for (g in c(1, 2)) {
  f <- fit_pls(mod_data[mod_data$G == g, mod_items], mga_blocks, mga_edges)
  B <- f$path_coef[c("X", "M", "Y"), c("X", "M", "Y")]
  T <- total_of(B)
  groups[[as.character(g)]] <- list(loadings = outer_of(f, "loading"), weights = outer_of(f, "weight"),
                                    r2 = r2_of(f), total = pairs_of(T), total_indirect = list(list(from = "X", to = "Y", value = T["X", "Y"] - B["X", "Y"])),
                                    specific = B["X", "M"] * B["M", "Y"])
}
out$mga <- list(groups = groups)

# FIMIX-PLS (segments.csv): EM on seminr's construct scores from the start
# Kantor's first start uses (case i in segment i mod K), to convergence.
seg_data <- data_of("segments.csv")
seg_fit <- fit_pls(seg_data, list(A = multi_items("A_", 1:3), B = multi_items("B_", 1:3), Y = multi_items("Y_", 1:3)),
                   list(c("A", "Y"), c("B", "Y")))
S <- seg_fit$construct_scores
fimix_em <- function(K) {
  n <- nrow(S); y <- S[, "Y"]; X <- S[, c("A", "B")]
  P <- matrix(0, n, K); P[cbind(seq_len(n), (seq_len(n) - 1) %% K + 1)] <- 1
  last <- -Inf
  for (it in 1:5000) {
    rho <- colSums(P) / n
    b <- matrix(0, 2, K); psi <- numeric(K)
    for (s in 1:K) {
      w <- P[, s]
      b[, s] <- solve(t(X) %*% (w * X), t(X) %*% (w * y))
      psi[s] <- max(sum(w * (y - X %*% b[, s])^2) / sum(w), 1e-10)
    }
    lf <- sapply(1:K, function(s) log(rho[s]) - 0.5 * (log(2 * pi) + log(psi[s])) - (y - X %*% b[, s])^2 / (2 * psi[s]))
    lf <- matrix(lf, n, K)
    top <- apply(lf, 1, max)
    sums <- rowSums(exp(lf - top))
    lnl <- sum(top + log(sums))
    P <- exp(lf - top) / sums
    if (abs(lnl - last) < 1e-10) break
    last <- lnl
  }
  np <- (K - 1) + K * (2 + 1)
  dev <- -2 * lnl
  ent <- -sum(ifelse(P > 0, P * log(P), 0))
  size <- colSums(P) / n
  ord <- order(-size)
  r2 <- sapply(1:K, function(s) {
    w <- P[, s]; my <- sum(w * y) / sum(w)
    1 - psi[s] / (sum(w * (y - my)^2) / sum(w))
  })
  list(ln_l = lnl, aic = dev + 2 * np, aic3 = dev + 3 * np, aic4 = dev + 4 * np, bic = dev + log(n) * np,
       caic = dev + (log(n) + 1) * np, hq = dev + 2 * log(log(n)) * np, mdl5 = dev + 5 * log(n) * np,
       en = if (K > 1) 1 - ent / (n * log(K)) else NA, size = size[ord],
       a = b[1, ord], b = b[2, ord], r2 = r2[ord])
}
out$fimix <- lapply(setNames(1:3, as.character(1:3)), fimix_em)

write(toJSON(out, auto_unbox = TRUE, digits = NA, pretty = TRUE, null = "null", na = "null"),
      file.path(tests, "goldens", "round3.json"))
message("wrote ", file.path(tests, "goldens", "round3.json"))
