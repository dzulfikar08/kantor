//! Round 2 (ADR 0018): binary logistic regression, factor analysis,
//! factorial and repeated-measures ANOVA, and PROCESS models 4 and 1, as
//! SPSS (and the PROCESS macro) print them.

use kantor_stats::factor::{Extraction, Rotation};
use kantor_stats::{Analysis, glm, logistic, process};

use super::{
    Cell, Chart, Fmt, Hypothesis, OutTable, Rendered, SUP_A, SUP_B, good, h, heads, plain, poor,
    span,
};

fn ci_head(f: &Fmt, alpha: f64) -> String {
    f.tf(
        "{}% Confidence Interval",
        &[&f.level((1.0 - alpha) * 100.0)],
    )
}

// ------------------------------------------------------- logistic ----

pub(super) fn logistic(d: &logistic::LogisticResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let level = f.level(alpha);
    let dep = &d.dependent;
    let total = d.n + d.missing;
    let pct = |k: usize| 100.0 * k as f64 / total.max(1) as f64;
    let mut cases = OutTable::new(f.t("Case Processing Summary"), 1);
    cases.header = vec![heads(&["Unweighted Cases", "N", "Percent"])];
    for (label, k) in [
        ("Included in Analysis", d.n),
        ("Missing Cases", d.missing),
        ("Total", total),
    ] {
        cases.row(vec![
            Cell::text(label),
            Cell::int(k),
            Cell::num(f, pct(k), 1),
        ]);
    }
    out.tables.push(cases);
    let mut enc = OutTable::new(f.t("Dependent Variable Encoding"), 1);
    enc.header = vec![heads(&["Original Value", "Internal Value"])];
    for (i, v) in d.encoding.iter().enumerate() {
        enc.row(vec![Cell::text(v), Cell::int(i)]);
    }
    out.tables.push(enc);

    let class_table = |title: String, c: &logistic::Classification, step: &str| {
        let mut t = OutTable::new(title, 3);
        t.header = vec![
            vec![h(""), h(""), h(""), span("Predicted", 3)],
            vec![
                h(""),
                h(""),
                h("Observed"),
                h(&d.encoding[0]),
                h(&d.encoding[1]),
                h("Percentage Correct"),
            ],
        ];
        for o in 0..2 {
            t.row(vec![
                Cell::text(if o == 0 { step } else { "" }),
                Cell::text(if o == 0 { dep.as_str() } else { "" }),
                Cell::text(&d.encoding[o]),
                Cell::int(c.counts[o][0]),
                Cell::int(c.counts[o][1]),
                Cell::num(f, c.percent_correct[o], 1),
            ]);
        }
        t.row(vec![
            Cell::blank(),
            Cell::text("Overall Percentage"),
            Cell::blank(),
            Cell::blank(),
            Cell::blank(),
            Cell::num(f, c.overall, 1),
        ]);
        t.footnotes
            .push(f.tf("The cut value is {}", &[&f.spss(c.cut, 3)]));
        t
    };
    let b0 = &d.block0;
    out.tables.push(class_table(
        f.t("Block 0: Classification Table").to_owned(),
        &b0.classification,
        "Step 0",
    ));
    let mut v0 = OutTable::new(f.t("Block 0: Variables in the Equation"), 2);
    v0.header = vec![heads(&[
        "", "", "B", "S.E.", "Wald", "df", "Sig.", "Exp(B)",
    ])];
    let c = &b0.constant;
    v0.row(vec![
        Cell::text("Step 0"),
        Cell::text("Constant"),
        Cell::num(f, c.b, 3),
        Cell::num(f, c.se, 3),
        Cell::num(f, c.wald, 3),
        Cell::int(c.df),
        Cell::num(f, c.sig, 3),
        Cell::num(f, c.exp_b, 3),
    ]);
    out.tables.push(v0);
    let mut nv = OutTable::new(f.t("Block 0: Variables not in the Equation"), 3);
    nv.header = vec![heads(&["", "", "", "Score", "df", "Sig."])];
    for (i, s) in b0.score.iter().enumerate() {
        nv.row(vec![
            Cell::text(if i == 0 { "Step 0" } else { "" }),
            Cell::text(if i == 0 { "Variables" } else { "" }),
            Cell::text(&s.variable),
            Cell::num(f, s.score, 3),
            Cell::int(s.df),
            Cell::sig(f, s.sig, alpha),
        ]);
    }
    let o = &b0.overall_score;
    nv.row(vec![
        Cell::blank(),
        Cell::text("Overall Statistics"),
        Cell::blank(),
        Cell::num(f, o.score, 3),
        Cell::int(o.df),
        Cell::sig(f, o.sig, alpha),
    ]);
    out.tables.push(nv);

    let mut om = OutTable::new(f.t("Omnibus Tests of Model Coefficients"), 2);
    om.header = vec![heads(&["", "", "Chi-square", "df", "Sig."])];
    for (i, label) in ["Step", "Block", "Model"].into_iter().enumerate() {
        om.row(vec![
            Cell::text(if i == 0 { "Step 1" } else { "" }),
            Cell::text(label),
            Cell::num(f, d.omnibus.chi_square, 3),
            Cell::int(d.omnibus.df),
            Cell::sig(f, d.omnibus.sig, alpha),
        ]);
    }
    out.tables.push(om);
    let mut ms = OutTable::new(f.t("Model Summary"), 1);
    ms.header = vec![heads(&[
        "Step",
        "-2 Log likelihood",
        "Cox & Snell R Square",
        "Nagelkerke R Square",
    ])];
    ms.row(vec![
        Cell::text("1"),
        Cell::num(f, d.summary.minus2ll, 3).mark(SUP_A),
        Cell::num(f, d.summary.cox_snell, 3),
        Cell::num(f, d.summary.nagelkerke, 3),
    ]);
    ms.footnotes.push(f.tf(
        "a. Estimation terminated at iteration number {}.",
        &[&d.summary.iterations],
    ));
    out.tables.push(ms);
    if let Some(hl) = &d.hosmer_lemeshow {
        let mut t = OutTable::new(f.t("Hosmer and Lemeshow Test"), 1);
        t.header = vec![heads(&["Step", "Chi-square", "df", "Sig."])];
        t.row(vec![
            Cell::text("1"),
            Cell::num(f, hl.chi_square, 3),
            Cell::int(hl.df),
            Cell::num(f, hl.sig, 3).bad(hl.sig < alpha),
        ]);
        out.tables.push(t);
        let mut ct = OutTable::new(f.t("Contingency Table for Hosmer and Lemeshow Test"), 2);
        ct.header = vec![
            vec![
                h(""),
                h(""),
                span(format!("{dep} = {}", d.encoding[0]), 2),
                span(format!("{dep} = {}", d.encoding[1]), 2),
                h(""),
            ],
            heads(&[
                "", "", "Observed", "Expected", "Observed", "Expected", "Total",
            ]),
        ];
        for (i, g) in hl.groups.iter().enumerate() {
            ct.row(vec![
                Cell::text(if i == 0 { "Step 1" } else { "" }),
                Cell::int(i + 1),
                Cell::int(g.observed0),
                Cell::num(f, g.expected0, 3),
                Cell::int(g.observed1),
                Cell::num(f, g.expected1, 3),
                Cell::int(g.n),
            ]);
        }
        out.tables.push(ct);
    }
    out.tables.push(class_table(
        f.t("Classification Table").to_owned(),
        &d.classification,
        "Step 1",
    ));
    let mut ve = OutTable::new(f.t("Variables in the Equation"), 2);
    ve.header = vec![
        vec![
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            span(
                format!("{} C.I.for EXP(B)", f.level((1.0 - alpha) * 100.0) + "%"),
                2,
            ),
        ],
        heads(&[
            "", "", "B", "S.E.", "Wald", "df", "Sig.", "Exp(B)", "Lower", "Upper",
        ]),
    ];
    for (i, c) in d.coefficients.iter().enumerate() {
        let constant = c.term == "Constant";
        ve.row(vec![
            Cell::text(if i == 0 { "Step 1" } else { "" }),
            Cell::text(&c.term),
            Cell::num(f, c.b, 3),
            Cell::num(f, c.se, 3),
            Cell::num(f, c.wald, 3),
            Cell::int(c.df),
            if constant {
                Cell::num(f, c.sig, 3)
            } else {
                Cell::sig(f, c.sig, alpha)
            },
            Cell::num(f, c.exp_b, 3),
            if constant {
                Cell::blank()
            } else {
                Cell::num(f, c.ci_lower, 3)
            },
            if constant {
                Cell::blank()
            } else {
                Cell::num(f, c.ci_upper, 3)
            },
        ]);
    }
    ve.footnotes.push(f.tf(
        "a. Variable(s) entered on step 1: {}.",
        &[&d.predictors.join(", ")],
    ));
    out.tables.push(ve);

    // Findings.
    let together = f.and_list(&d.predictors);
    let om = &d.omnibus;
    let args: [&dyn std::fmt::Display; 5] = [
        &f.plain(om.chi_square, 3),
        &f.plain(om.sig, 3),
        &level,
        &together,
        dep,
    ];
    out.findings.push(if om.sig < alpha {
        good(f.tf(
            "Omnibus test: chi-square = {}, Sig. {} < {}: {} together have a significant effect on {}",
            &args,
        ))
    } else {
        poor(f.tf(
            "Omnibus test: chi-square = {}, Sig. {} > {}: {} together have no significant effect on {}",
            &args,
        ))
    });
    if let Some(hl) = &d.hosmer_lemeshow {
        let a: [&dyn std::fmt::Display; 2] = [&f.plain(hl.sig, 3), &level];
        out.findings.push(if hl.sig >= alpha {
            good(f.tf(
                "Hosmer and Lemeshow: Sig. {} > {}, so the model fits the data",
                &a,
            ))
        } else {
            poor(f.tf(
                "Hosmer and Lemeshow: Sig. {} < {}, so the model does not fit the data well",
                &a,
            ))
        });
    }
    out.findings.push(plain(f.tf(
        "Nagelkerke R Square = {}: {} explain {}% of the variation of {} (Cox & Snell R Square {})",
        &[
            &f.plain(d.summary.nagelkerke, 3),
            &together,
            &f.pct(d.summary.nagelkerke * 100.0),
            dep,
            &f.plain(d.summary.cox_snell, 3),
        ],
    )));
    out.findings.push(plain(f.tf(
        "The model classifies {}% of the cases correctly (the constant alone: {}%)",
        &[
            &f.pct(d.classification.overall),
            &f.pct(d.block0.classification.overall),
        ],
    )));
    for c in d.coefficients.iter().filter(|c| c.term != "Constant") {
        let wald = f.plain(c.wald, 3);
        let p = f.plain(c.sig, 3);
        out.findings.push(if c.sig < alpha {
            good(f.tf(
                "{}: Wald = {}, Sig. {} < {}: a significant effect on {}; Exp(B) = {}, so each one-unit increase multiplies the odds of {} = {} by {}",
                &[
                    &c.term,
                    &wald,
                    &p,
                    &level,
                    dep,
                    &f.plain(c.exp_b, 3),
                    dep,
                    &d.encoding[1],
                    &f.plain(c.exp_b, 3),
                ],
            ))
        } else {
            poor(f.tf(
                "{}: Wald = {}, Sig. {} > {}: no significant effect on {}",
                &[&c.term, &wald, &p, &level, dep],
            ))
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf("{} has a significant effect on {}", &[&c.term, dep]),
            sig: c.sig,
            accepted: c.sig < alpha,
        });
    }
    if d.predictors.len() > 1 {
        out.hypotheses.push(Hypothesis {
            statement: f.tf(
                "{} together have a significant effect on {}",
                &[&together, dep],
            ),
            sig: om.sig,
            accepted: om.sig < alpha,
        });
    }
}

// --------------------------------------------------------- factor ----

pub(super) fn factor(
    d: &kantor_stats::factor::FactorResult,
    analysis: &Analysis,
    f: &Fmt,
    alpha: f64,
    out: &mut Rendered,
) {
    let (suppress, sort) = match analysis {
        Analysis::Factor { suppress, sort, .. } => (suppress.unwrap_or(0.0), *sort),
        _ => (0.0, true),
    };
    let level = f.level(alpha);
    let pc = d.extraction == Extraction::Pc;
    let word = if pc { "Component" } else { "Factor" };
    let word_t = if pc { f.t("Component") } else { f.t("Factor") };
    let method = if pc {
        f.t("Extraction Method: Principal Component Analysis.")
    } else {
        f.t("Extraction Method: Principal Axis Factoring.")
    };
    let rotation = match d.rotation {
        Rotation::None => None,
        Rotation::Varimax => Some(f.t("Rotation Method: Varimax with Kaiser Normalization.")),
        Rotation::Promax => Some(f.t("Rotation Method: Promax with Kaiser Normalization.")),
        Rotation::Oblimin => Some(f.t("Rotation Method: Oblimin with Kaiser Normalization.")),
    };
    let mut kmo = OutTable::new(f.t("KMO and Bartlett's Test"), 2);
    kmo.row(vec![
        Cell::text("Kaiser-Meyer-Olkin Measure of Sampling Adequacy."),
        Cell::blank(),
        Cell::num(f, d.kmo, 3).bad(d.kmo < 0.5),
    ]);
    kmo.row(vec![
        Cell::text("Bartlett's Test of Sphericity"),
        Cell::text("Approx. Chi-Square"),
        Cell::num(f, d.bartlett.chi_square, 3),
    ]);
    kmo.row(vec![
        Cell::blank(),
        Cell::text("df"),
        Cell::int(d.bartlett.df),
    ]);
    kmo.row(vec![
        Cell::blank(),
        Cell::text("Sig."),
        Cell::num(f, d.bartlett.sig, 3).bad(d.bartlett.sig >= alpha),
    ]);
    out.tables.push(kmo);
    let mut msa = OutTable::new(f.t("Measures of Sampling Adequacy (MSA)"), 1);
    msa.header = vec![
        vec![h(""), h(""), span("Communalities", 2)],
        heads(&["", "MSA", "Initial", "Extraction"]),
    ];
    for (i, v) in d.variables.iter().enumerate() {
        let c = &d.communalities[i];
        msa.row(vec![
            Cell::text(v),
            Cell::num(f, d.msa[i], 3).bad(d.msa[i] < 0.5),
            Cell::num(f, c.initial, 3),
            Cell::num(f, c.extraction, 3),
        ]);
    }
    msa.footnotes.push(f.t("MSA: the anti-image correlation matrix's diagonal; below 0.5 the item doesn't fit the factor analysis.").to_owned());
    msa.footnotes.push(method.to_owned());
    out.tables.push(msa);

    let m = d.factors;
    let oblique = d.structure.is_some();
    let rotated = !d.rotated_ss.is_empty();
    let mut tv = OutTable::new(f.t("Total Variance Explained"), 1);
    let mut top = vec![
        h(""),
        span("Initial Eigenvalues", 3),
        span("Extraction Sums of Squared Loadings", 3),
    ];
    let mut bottom = heads(&[
        word,
        "Total",
        "% of Variance",
        "Cumulative %",
        "Total",
        "% of Variance",
        "Cumulative %",
    ]);
    if rotated {
        if oblique {
            top.push(span(format!("Rotation Sums of Squared Loadings{SUP_A}"), 1));
            bottom.push(h("Total"));
        } else {
            top.push(span("Rotation Sums of Squared Loadings", 3));
            bottom.extend(heads(&["Total", "% of Variance", "Cumulative %"]));
        }
    }
    tv.header = vec![top, bottom];
    for (i, r) in d.initial.iter().enumerate() {
        let mut row = vec![
            Cell::int(i + 1),
            Cell::num(f, r.total, 3).good(r.total > 1.0),
            Cell::num(f, r.percent, 3),
            Cell::num(f, r.cumulative, 3),
        ];
        if let Some(e) = d.extracted.get(i) {
            row.extend([
                Cell::num(f, e.total, 3),
                Cell::num(f, e.percent, 3),
                Cell::num(f, e.cumulative, 3),
            ]);
        } else {
            row.extend([Cell::blank(), Cell::blank(), Cell::blank()]);
        }
        if rotated {
            match d.rotated_ss.get(i) {
                Some(e) if oblique => row.push(Cell::num(f, e.total, 3)),
                Some(e) => row.extend([
                    Cell::num(f, e.total, 3),
                    Cell::num(f, e.percent, 3),
                    Cell::num(f, e.cumulative, 3),
                ]),
                None if oblique => row.push(Cell::blank()),
                None => row.extend([Cell::blank(), Cell::blank(), Cell::blank()]),
            }
        }
        tv.row(row);
    }
    tv.footnotes.push(method.to_owned());
    if oblique {
        tv.footnotes.push(
            f.t("a. When components are correlated, sums of squared loadings cannot be added to obtain a total variance.")
                .to_owned(),
        );
    }
    out.tables.push(tv);
    out.charts.push(Chart {
        title: f.t("Scree Plot").to_owned(),
        x_title: word_t.to_owned(),
        y_title: f.t("Eigenvalue").to_owned(),
        categories: (1..=d.initial.len()).map(|i| i.to_string()).collect(),
        series: vec![(
            f.t("Eigenvalue").to_owned(),
            d.initial.iter().map(|r| r.total).collect(),
        )],
    });

    // Each matrix sorted by its own loadings (SPSS's "Sorted by size").
    let order_of = |mat: &[Vec<f64>]| -> Vec<usize> {
        let mut idx: Vec<usize> = (0..d.variables.len()).collect();
        if !sort {
            return idx;
        }
        let best = |r: &[f64]| -> usize {
            (0..m)
                .max_by(|&a, &b| r[a].abs().total_cmp(&r[b].abs()))
                .unwrap_or(0)
        };
        idx.sort_by(|&a, &b| {
            let (fa, fb) = (best(&mat[a]), best(&mat[b]));
            fa.cmp(&fb)
                .then(mat[b][fb].abs().total_cmp(&mat[a][fa].abs()))
                .then(a.cmp(&b))
        });
        idx
    };
    let matrix = |title: String, mat: &[Vec<f64>], foot: &[String]| {
        let order = order_of(mat);
        let mut t = OutTable::new(title, 1);
        t.header = vec![
            vec![h(""), span(word, m)],
            std::iter::once(h(""))
                .chain((1..=m).map(|j| h(j.to_string())))
                .collect(),
        ];
        for &i in &order {
            let mut row = vec![Cell::text(&d.variables[i])];
            for &v in mat[i].iter().take(m) {
                row.push(if v.abs() < suppress {
                    Cell::blank()
                } else {
                    Cell::num(f, v, 3).good(v.abs() >= 0.5)
                });
            }
            t.row(row);
        }
        t.footnotes.extend(foot.iter().cloned());
        t
    };
    let extracted_note = if pc {
        f.tf("{} components extracted.", &[&m])
    } else {
        f.tf(
            "{} factors extracted. {} iterations required.",
            &[&m, &d.iterations],
        )
    };
    let mut foot = vec![method.to_owned(), extracted_note];
    if suppress > 0.0 {
        foot.push(f.tf("Loadings below {} are not shown.", &[&f.level(suppress)]));
    }
    out.tables.push(matrix(
        if pc {
            f.t("Component Matrix")
        } else {
            f.t("Factor Matrix")
        }
        .to_owned(),
        &d.loadings,
        &foot,
    ));
    let shown = d.rotated.as_ref().unwrap_or(&d.loadings);
    if let Some(r) = &d.rotated {
        let mut foot = vec![method.to_owned()];
        foot.extend(rotation.map(str::to_owned));
        if suppress > 0.0 {
            foot.push(f.tf("Loadings below {} are not shown.", &[&f.level(suppress)]));
        }
        if oblique {
            out.tables
                .push(matrix(f.t("Pattern Matrix").to_owned(), r, &foot));
            if let Some(s) = &d.structure {
                out.tables
                    .push(matrix(f.t("Structure Matrix").to_owned(), s, &foot));
            }
            if let Some(phi) = &d.factor_correlations {
                let mut t = OutTable::new(
                    if pc {
                        f.t("Component Correlation Matrix")
                    } else {
                        f.t("Factor Correlation Matrix")
                    },
                    1,
                );
                t.header = vec![
                    std::iter::once(h(word))
                        .chain((1..=m).map(|j| h(j.to_string())))
                        .collect(),
                ];
                for (i, row) in phi.iter().enumerate() {
                    let mut cells = vec![Cell::int(i + 1)];
                    cells.extend(row.iter().map(|v| Cell::num(f, *v, 3)));
                    t.row(cells);
                }
                t.footnotes.push(method.to_owned());
                t.footnotes.extend(rotation.map(str::to_owned));
                out.tables.push(t);
            }
        } else {
            out.tables.push(matrix(
                if pc {
                    f.t("Rotated Component Matrix")
                } else {
                    f.t("Rotated Factor Matrix")
                }
                .to_owned(),
                r,
                &foot,
            ));
        }
    }

    // Findings.
    let kmo_s = f.plain(d.kmo, 3);
    out.findings.push(if d.kmo >= 0.5 {
        good(f.tf(
            "KMO = {} ≥ 0.5: the sample is adequate for factor analysis",
            &[&kmo_s],
        ))
    } else {
        poor(f.tf(
            "KMO = {} < 0.5: the sample isn't adequate for factor analysis",
            &[&kmo_s],
        ))
    });
    let bs = f.plain(d.bartlett.sig, 3);
    out.findings.push(if d.bartlett.sig < alpha {
        good(f.tf(
            "Bartlett's test of sphericity: Sig. {} < {}, so the variables are correlated enough to be factored",
            &[&bs, &level],
        ))
    } else {
        poor(f.tf(
            "Bartlett's test of sphericity: Sig. {} > {}, so the variables aren't correlated enough to be factored",
            &[&bs, &level],
        ))
    });
    let low: Vec<String> = d
        .variables
        .iter()
        .zip(&d.msa)
        .filter(|(_, m)| **m < 0.5)
        .map(|(v, _)| v.clone())
        .collect();
    if !low.is_empty() {
        out.findings.push(poor(f.tf(
            "MSA below 0.5: {} (consider leaving these items out and running the analysis again)",
            &[&f.and_list(&low)],
        )));
    }
    let cum = d.extracted.last().map_or(f64::NAN, |r| r.cumulative);
    out.findings.push(plain(f.tf(
        "{} factor(s) extracted, together explaining {}% of the variance",
        &[&m, &f.pct(cum)],
    )));
    // Each variable's factor: where its loading is highest.
    let best = |row: &Vec<f64>| -> usize {
        (0..m)
            .max_by(|&a, &b| row[a].abs().total_cmp(&row[b].abs()))
            .unwrap_or(0)
    };
    for j in 0..m {
        let items: Vec<String> = d
            .sorted
            .iter()
            .filter(|&&i| best(&shown[i]) == j)
            .map(|&i| format!("{} ({})", d.variables[i], f.plain(shown[i][j], 3)))
            .collect();
        if !items.is_empty() {
            out.findings
                .push(plain(format!("{word_t} {}: {}", j + 1, items.join(", "))));
        }
    }
    let weak: Vec<String> = (0..d.variables.len())
        .filter(|&i| shown[i][best(&shown[i])].abs() < 0.5)
        .map(|i| d.variables[i].clone())
        .collect();
    if !weak.is_empty() {
        out.findings.push(poor(
            f.tf("Highest loading below 0.5: {}", &[&f.and_list(&weak)]),
        ));
    }
    let cross: Vec<String> = (0..d.variables.len())
        .filter(|&i| shown[i].iter().filter(|v| v.abs() >= 0.4).count() > 1)
        .map(|i| d.variables[i].clone())
        .collect();
    if !cross.is_empty() {
        out.findings.push(poor(f.tf(
            "Cross-loading (0.4 or more on two factors): {}",
            &[&f.and_list(&cross)],
        )));
    }
}

// ------------------------------------------------ factorial ANOVA ----

pub(super) fn factorial(d: &glm::FactorialResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let level = f.level(alpha);
    let dep = &d.dependent;
    let k = d.factors.len();
    let mut bs = OutTable::new(f.t("Between-Subjects Factors"), 2);
    bs.header = vec![heads(&["", "", "N"])];
    for (i, name) in d.factors.iter().enumerate() {
        for (j, l) in d.levels[i].iter().enumerate() {
            let n: usize = d
                .descriptives
                .iter()
                .filter(|c| {
                    c.levels[i] == *l
                        && c.levels
                            .iter()
                            .enumerate()
                            .all(|(o, x)| o == i || x == "Total")
                })
                .map(|c| c.n)
                .sum();
            bs.row(vec![
                Cell::text(if j == 0 { name.as_str() } else { "" }),
                Cell::text(l),
                Cell::int(n),
            ]);
        }
    }
    out.tables.push(bs);
    let mut ds = OutTable::new(f.t("Descriptive Statistics"), k);
    let mut head: Vec<&str> = d.factors.iter().map(String::as_str).collect();
    head.extend(["Mean", "Std. Deviation", "N"]);
    ds.header = vec![heads(&head)];
    ds.footnotes.push(f.tf("Dependent Variable: {}", &[dep]));
    let mut prev: Vec<String> = vec![String::new(); k];
    for c in &d.descriptives {
        let mut row = Vec::new();
        for (i, l) in c.levels.iter().enumerate() {
            // A level is written once, where it starts.
            let shown = if (0..i).all(|o| c.levels[o] == prev[o]) && *l == prev[i] && i + 1 < k {
                String::new()
            } else if l == "Total" {
                f.t("Total").to_owned()
            } else {
                l.clone()
            };
            row.push(Cell::text(shown));
        }
        row.extend([
            Cell::num(f, c.mean, 2),
            Cell::num(f, c.sd, 3),
            Cell::int(c.n),
        ]);
        ds.row(row);
        prev = c.levels.clone();
    }
    out.tables.push(ds);
    let mut lv = OutTable::new(f.t("Levene's Test of Equality of Error Variances"), 1);
    lv.header = vec![heads(&["", "Levene Statistic", "df1", "df2", "Sig."])];
    for (i, (label, l)) in [
        ("Based on Mean", &d.levene),
        ("Based on Median", &d.levene_median),
    ]
    .into_iter()
    .enumerate()
    {
        lv.row(vec![
            Cell::text(label),
            Cell::num(f, l.f, 3),
            Cell::int(l.df1),
            Cell::int(l.df2),
            Cell::num(f, l.sig, 3).bad(i == 0 && l.sig < alpha),
        ]);
    }
    lv.footnotes.push(f.tf("Dependent Variable: {}", &[dep]));
    out.tables.push(lv);
    let mut te = OutTable::new(f.t("Tests of Between-Subjects Effects"), 1);
    te.header = vec![heads(&[
        "Source",
        "Type III Sum of Squares",
        "df",
        "Mean Square",
        "F",
        "Sig.",
        "Partial Eta Squared",
    ])];
    for e in &d.effects {
        let tail = matches!(e.source.as_str(), "Error" | "Total" | "Corrected Total");
        let mut ss = Cell::num(f, e.ss, 3);
        if e.source == "Corrected Model" {
            ss = ss.mark(SUP_A);
        }
        te.row(vec![
            Cell::text(&e.source),
            ss,
            Cell::int(e.df),
            if e.source == "Total" || e.source == "Corrected Total" {
                Cell::blank()
            } else {
                Cell::num(f, e.ms, 3)
            },
            if tail {
                Cell::blank()
            } else {
                Cell::num(f, e.f, 3)
            },
            if tail {
                Cell::blank()
            } else {
                Cell::sig(f, e.sig, alpha)
            },
            if tail {
                Cell::blank()
            } else {
                Cell::num(f, e.partial_eta_squared, 3)
            },
        ]);
    }
    te.footnotes.push(f.tf(
        "a. R Squared = {} (Adjusted R Squared = {})",
        &[&f.spss(d.r_square, 3), &f.spss(d.adjusted_r_square, 3)],
    ));
    te.footnotes.push(f.tf("Dependent Variable: {}", &[dep]));
    out.tables.push(te);
    for ph in &d.post_hoc {
        let mut t = OutTable::new(
            f.tf("Multiple Comparisons: {} (Tukey HSD)", &[&ph.factor]),
            2,
        );
        t.header = vec![
            vec![
                h(""),
                h(""),
                h(""),
                h(""),
                h(""),
                span(ci_head(f, alpha), 2),
            ],
            vec![
                h(format!("(I) {}", ph.factor)),
                h(format!("(J) {}", ph.factor)),
                h("Mean Difference (I-J)"),
                h("Std. Error"),
                h("Sig."),
                h("Lower Bound"),
                h("Upper Bound"),
            ],
        ];
        let mut last = String::new();
        for r in &ph.rows {
            t.row(vec![
                Cell::text(if r.group_i == last {
                    String::new()
                } else {
                    r.group_i.clone()
                }),
                Cell::text(&r.group_j),
                Cell::num(f, r.mean_difference, 3).mark(if r.sig < alpha { "*" } else { "" }),
                Cell::num(f, r.se, 3),
                Cell::sig(f, r.sig, alpha),
                Cell::num(f, r.ci_lower, 3),
                Cell::num(f, r.ci_upper, 3),
            ]);
            last = r.group_i.clone();
        }
        t.footnotes.push(
            f.t("Based on observed means. The error term is Mean Square(Error).")
                .to_owned(),
        );
        t.footnotes.push(f.tf(
            "*. The mean difference is significant at the {} level.",
            &[&level],
        ));
        out.tables.push(t);
    }
    if let Some(p) = &d.profile {
        out.charts.push(Chart {
            title: f.tf("Estimated Marginal Means of {}", &[dep]),
            x_title: d.factors[0].clone(),
            y_title: f.t("Estimated Marginal Means").to_owned(),
            categories: d.levels[0].clone(),
            series: d.levels[1]
                .iter()
                .enumerate()
                .map(|(j, l)| {
                    (
                        format!("{} = {l}", d.factors[1]),
                        p.iter().map(|r| r[j]).collect(),
                    )
                })
                .collect(),
        });
    }

    // Findings.
    let lp = f.plain(d.levene.sig, 3);
    out.findings.push(if d.levene.sig >= alpha {
        good(f.tf(
            "Levene: Sig. {} > {}, so the error variances are equal across the groups",
            &[&lp, &level],
        ))
    } else {
        poor(f.tf(
            "Levene: Sig. {} < {}, so the error variances differ across the groups",
            &[&lp, &level],
        ))
    });
    for e in d.effects.iter().filter(|e| {
        !matches!(
            e.source.as_str(),
            "Corrected Model" | "Intercept" | "Error" | "Total" | "Corrected Total"
        )
    }) {
        let interaction = e.source.contains(" * ");
        let args: [&dyn std::fmt::Display; 6] = [
            &e.source,
            dep,
            &f.plain(e.f, 3),
            &f.plain(e.sig, 3),
            &level,
            &f.plain(e.partial_eta_squared, 3),
        ];
        out.findings.push(match (interaction, e.sig < alpha) {
            (false, true) => good(f.tf(
                "{} has a significant effect on {} (F = {}, Sig. {} < {}, partial eta squared {})",
                &args,
            )),
            (false, false) => poor(f.tf(
                "{} has no significant effect on {} (F = {}, Sig. {} > {}, partial eta squared {})",
                &args,
            )),
            (true, true) => good(f.tf(
                "The interaction {} has a significant effect on {} (F = {}, Sig. {} < {}, partial eta squared {})",
                &args,
            )),
            (true, false) => poor(f.tf(
                "The interaction {} has no significant effect on {} (F = {}, Sig. {} > {}, partial eta squared {})",
                &args,
            )),
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf("{} has a significant effect on {}", &[&e.source, dep]),
            sig: e.sig,
            accepted: e.sig < alpha,
        });
    }
    out.findings.push(plain(f.tf(
        "R Squared = {}: the model explains {}% of the variance of {}",
        &[&f.plain(d.r_square, 3), &f.pct(d.r_square * 100.0), dep],
    )));
}

// ----------------------------------------------- repeated measures ----

pub(super) fn repeated(d: &glm::RepeatedResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let level = f.level(alpha);
    let name = &d.factor;
    let mut ws = OutTable::new(f.t("Within-Subjects Factors"), 1);
    ws.header = vec![heads(&[name.as_str(), "Dependent Variable"])];
    for (i, l) in d.levels.iter().enumerate() {
        ws.row(vec![Cell::int(i + 1), Cell::text(l)]);
    }
    out.tables.push(ws);
    let mut ds = OutTable::new(f.t("Descriptive Statistics"), 1);
    ds.header = vec![heads(&["", "Mean", "Std. Deviation", "N"])];
    for s in &d.descriptives {
        ds.row(vec![
            Cell::text(&s.level),
            Cell::num(f, s.mean, 2),
            Cell::num(f, s.sd, 3),
            Cell::int(s.n),
        ]);
    }
    out.tables.push(ds);
    if let Some(mv) = &d.multivariate {
        let mut t = OutTable::new(format!("{}{SUP_A}", f.t("Multivariate Tests")), 2);
        t.header = vec![heads(&[
            "Effect",
            "",
            "Value",
            "F",
            "Hypothesis df",
            "Error df",
            "Sig.",
            "Partial Eta Squared",
        ])];
        for (i, r) in mv.iter().enumerate() {
            t.row(vec![
                Cell::text(if i == 0 { name.as_str() } else { "" }),
                Cell::text(r.test),
                Cell::num(f, r.value, 3),
                Cell::num(f, r.f, 3).mark(SUP_B),
                Cell::df(f, r.df1),
                Cell::df(f, r.df2),
                Cell::sig(f, r.sig, alpha),
                Cell::num(f, r.partial_eta_squared, 3),
            ]);
        }
        t.footnotes
            .push(f.tf("a. Design: Intercept. Within Subjects Design: {}", &[name]));
        t.footnotes.push(f.t("b. Exact statistic").to_owned());
        out.tables.push(t);
    }
    let mc = &d.mauchly;
    let mut ma = OutTable::new(format!("{}{SUP_A}", f.t("Mauchly's Test of Sphericity")), 1);
    ma.header = vec![
        vec![
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            span(format!("Epsilon{SUP_B}"), 3),
        ],
        heads(&[
            "Within Subjects Effect",
            "Mauchly's W",
            "Approx. Chi-Square",
            "df",
            "Sig.",
            "Greenhouse-Geisser",
            "Huynh-Feldt",
            "Lower-bound",
        ]),
    ];
    ma.row(vec![
        Cell::text(name),
        Cell::num(f, mc.w, 3),
        Cell::num(f, mc.chi_square, 3),
        Cell::int(mc.df),
        Cell::num(f, mc.sig, 3).bad(mc.sig < alpha),
        Cell::num(f, mc.greenhouse_geisser, 3),
        Cell::num(f, mc.huynh_feldt, 3),
        Cell::num(f, mc.lower_bound, 3),
    ]);
    ma.footnotes.push(f.t("Tests the null hypothesis that the error covariance matrix of the orthonormalized transformed dependent variables is proportional to an identity matrix.").to_owned());
    ma.footnotes.push(f.t("b. May be used to adjust the degrees of freedom for the averaged tests of significance. Corrected tests are displayed in the Tests of Within-Subjects Effects table.").to_owned());
    out.tables.push(ma);
    let mut we = OutTable::new(f.t("Tests of Within-Subjects Effects"), 2);
    we.header = vec![heads(&[
        "Source",
        "",
        "Type III Sum of Squares",
        "df",
        "Mean Square",
        "F",
        "Sig.",
        "Partial Eta Squared",
    ])];
    for (i, r) in d.within.iter().enumerate() {
        we.row(vec![
            Cell::text(if i == 0 { name.as_str() } else { "" }),
            Cell::text(r.correction),
            Cell::num(f, r.ss, 3),
            Cell::df(f, r.df),
            Cell::num(f, r.ms, 3),
            Cell::num(f, r.f, 3),
            Cell::sig(f, r.sig, alpha),
            Cell::num(f, r.partial_eta_squared, 3),
        ]);
    }
    let err = format!("Error({name})");
    for (i, r) in d.within_error.iter().enumerate() {
        we.row(vec![
            Cell::text(if i == 0 { err.as_str() } else { "" }),
            Cell::text(r.correction),
            Cell::num(f, r.ss, 3),
            Cell::df(f, r.df),
            Cell::num(f, r.ms, 3),
            Cell::blank(),
            Cell::blank(),
            Cell::blank(),
        ]);
    }
    out.tables.push(we);
    let mut co = OutTable::new(f.t("Tests of Within-Subjects Contrasts"), 2);
    co.header = vec![heads(&[
        "Source",
        name.as_str(),
        "Type III Sum of Squares",
        "df",
        "Mean Square",
        "F",
        "Sig.",
        "Partial Eta Squared",
    ])];
    for (i, c) in d.contrasts.iter().enumerate() {
        co.row(vec![
            Cell::text(if i == 0 { name.as_str() } else { "" }),
            Cell::text(&c.contrast),
            Cell::num(f, c.ss, 3),
            Cell::int(1),
            Cell::num(f, c.ss, 3),
            Cell::num(f, c.f, 3),
            Cell::sig(f, c.sig, alpha),
            Cell::num(f, c.partial_eta_squared, 3),
        ]);
    }
    for (i, c) in d.contrasts.iter().enumerate() {
        co.row(vec![
            Cell::text(if i == 0 { err.as_str() } else { "" }),
            Cell::text(&c.contrast),
            Cell::num(f, c.error_ss, 3),
            Cell::int(c.df_error),
            Cell::num(f, c.error_ss / c.df_error as f64, 3),
            Cell::blank(),
            Cell::blank(),
            Cell::blank(),
        ]);
    }
    out.tables.push(co);
    let mut be = OutTable::new(f.t("Tests of Between-Subjects Effects"), 1);
    be.header = vec![heads(&[
        "Source",
        "Type III Sum of Squares",
        "df",
        "Mean Square",
        "F",
        "Sig.",
        "Partial Eta Squared",
    ])];
    let ic = &d.intercept;
    be.row(vec![
        Cell::text("Intercept"),
        Cell::num(f, ic.ss, 3),
        Cell::int(ic.df),
        Cell::num(f, ic.ms, 3),
        Cell::num(f, ic.f, 3),
        Cell::num(f, ic.sig, 3),
        Cell::num(f, ic.partial_eta_squared, 3),
    ]);
    let e = &d.between_error;
    be.row(vec![
        Cell::text("Error"),
        Cell::num(f, e.ss, 3),
        Cell::int(e.df),
        Cell::num(f, e.ms, 3),
        Cell::blank(),
        Cell::blank(),
        Cell::blank(),
    ]);
    out.tables.push(be);
    let mut pw = OutTable::new(f.t("Pairwise Comparisons"), 2);
    pw.header = vec![
        vec![
            h(""),
            h(""),
            h(""),
            h(""),
            h(""),
            span(format!("{}{SUP_B}", ci_head(f, alpha)), 2),
        ],
        vec![
            h(format!("(I) {name}")),
            h(format!("(J) {name}")),
            h("Mean Difference (I-J)"),
            h("Std. Error"),
            h(format!("Sig.{SUP_B}")),
            h("Lower Bound"),
            h("Upper Bound"),
        ],
    ];
    let mut last = String::new();
    for r in &d.pairwise {
        pw.row(vec![
            Cell::text(if r.level_i == last {
                String::new()
            } else {
                r.level_i.clone()
            }),
            Cell::text(&r.level_j),
            Cell::num(f, r.mean_difference, 3).mark(if r.sig < alpha { "*" } else { "" }),
            Cell::num(f, r.se, 3),
            Cell::sig(f, r.sig, alpha),
            Cell::num(f, r.ci_lower, 3),
            Cell::num(f, r.ci_upper, 3),
        ]);
        last = r.level_i.clone();
    }
    pw.footnotes.push(f.tf(
        "*. The mean difference is significant at the {} level.",
        &[&level],
    ));
    pw.footnotes.push(
        f.t("b. Adjustment for multiple comparisons: Bonferroni.")
            .to_owned(),
    );
    out.tables.push(pw);
    out.charts.push(Chart {
        title: f.tf("Estimated Marginal Means of {}", &[name]),
        x_title: name.clone(),
        y_title: f.t("Estimated Marginal Means").to_owned(),
        categories: d.levels.clone(),
        series: vec![(
            f.t("Mean").to_owned(),
            d.descriptives.iter().map(|s| s.mean).collect(),
        )],
    });

    // Findings: the row to read follows Mauchly's test.
    let (row, why) = if d.levels.len() < 3 || mc.sig >= alpha {
        (
            0,
            if d.levels.len() < 3 {
                plain(
                    f.t("Two levels: sphericity always holds, so read the Sphericity Assumed row")
                        .to_owned(),
                )
            } else {
                good(f.tf(
                    "Mauchly's test: Sig. {} > {}, so sphericity is assumed: read the Sphericity Assumed row",
                    &[&f.plain(mc.sig, 3), &level],
                ))
            },
        )
    } else if mc.greenhouse_geisser < 0.75 {
        (
            1,
            poor(f.tf(
                "Mauchly's test: Sig. {} < {}, so sphericity is violated: read the Greenhouse-Geisser row (epsilon {} < 0.75)",
                &[&f.plain(mc.sig, 3), &level, &f.plain(mc.greenhouse_geisser, 3)],
            )),
        )
    } else {
        (
            2,
            poor(f.tf(
                "Mauchly's test: Sig. {} < {}, so sphericity is violated: read the Huynh-Feldt row (Greenhouse-Geisser epsilon {} ≥ 0.75)",
                &[&f.plain(mc.sig, 3), &level, &f.plain(mc.greenhouse_geisser, 3)],
            )),
        )
    };
    out.findings.push(why);
    let r = &d.within[row];
    let args: [&dyn std::fmt::Display; 6] = [
        name,
        &f.plain(r.f, 3),
        &f.plain(r.df, 3),
        &f.plain(r.sig, 3),
        &level,
        &f.plain(r.partial_eta_squared, 3),
    ];
    out.findings.push(if r.sig < alpha {
        good(f.tf(
            "The means differ significantly across {} (F = {}, df = {}, Sig. {} < {}, partial eta squared {})",
            &args,
        ))
    } else {
        poor(f.tf(
            "The means do not differ significantly across {} (F = {}, df = {}, Sig. {} > {}, partial eta squared {})",
            &args,
        ))
    });
    let pairs: Vec<String> = d
        .pairwise
        .iter()
        .filter(|p| p.sig < alpha && p.level_i < p.level_j)
        .map(|p| format!("{}–{} ({})", p.level_i, p.level_j, f.plain(p.sig, 3)))
        .collect();
    if !pairs.is_empty() {
        out.findings.push(plain(f.tf(
            "Pairs that differ significantly (Bonferroni): {}",
            &[&pairs.join(", ")],
        )));
    }
    out.hypotheses.push(Hypothesis {
        statement: f.tf("There is a difference in the means across {}", &[name]),
        sig: r.sig,
        accepted: r.sig < alpha,
    });
}

// --------------------------------------------------------- PROCESS ----

fn model_tables(m: &process::ProcessModel, f: &Fmt, alpha: f64, title: String, out: &mut Rendered) {
    let mut s = OutTable::new(format!("{title}: {}", f.t("Model Summary")), 0);
    s.header = vec![heads(&["R", "R-sq", "MSE", "F", "df1", "df2", "p"])];
    s.row(vec![
        Cell::num(f, m.r, 4),
        Cell::num(f, m.r_square, 4),
        Cell::num(f, m.mse, 4),
        Cell::num(f, m.f, 4),
        Cell::int(m.df1),
        Cell::int(m.df2),
        Cell::sig(f, m.p, alpha),
    ]);
    out.tables.push(s);
    let mut c = OutTable::new(format!("{title}: {}", f.t("Model")), 1);
    c.header = vec![heads(&["", "coeff", "se", "t", "p", "LLCI", "ULCI"])];
    for k in &m.coefficients {
        let constant = k.term == "constant";
        c.row(vec![
            Cell::text(&k.term),
            Cell::num(f, k.coeff, 4),
            Cell::num(f, k.se, 4),
            Cell::num(f, k.t, 4),
            if constant {
                Cell::num(f, k.p, 4)
            } else {
                Cell::num(f, k.p, 4).good(k.p < alpha)
            },
            Cell::num(f, k.llci, 4),
            Cell::num(f, k.ulci, 4),
        ]);
    }
    out.tables.push(c);
}

fn effect_row(label: &str, e: &process::Effect, f: &Fmt, alpha: f64) -> Vec<Cell> {
    vec![
        Cell::text(label),
        Cell::num(f, e.effect, 4),
        Cell::num(f, e.se, 4),
        Cell::num(f, e.t, 4),
        Cell::num(f, e.p, 4).good(e.p < alpha),
        Cell::num(f, e.llci, 4),
        Cell::num(f, e.ulci, 4),
    ]
}

pub(super) fn mediation(d: &process::MediationResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let level = f.level(alpha);
    let ci = f.level((1.0 - alpha) * 100.0);
    let k = d.mediators.len();
    let mut info = OutTable::new(f.t("PROCESS Model 4: Mediation"), 1);
    info.header = vec![heads(&["", ""])];
    info.row(vec![Cell::text("Y"), Cell::text(&d.y)]);
    info.row(vec![Cell::text("X"), Cell::text(&d.x)]);
    for (j, m) in d.mediators.iter().enumerate() {
        info.row(vec![Cell::text(format!("M{}", j + 1)), Cell::text(m)]);
    }
    if !d.covariates.is_empty() {
        info.row(vec![
            Cell::text(f.t("Covariates")),
            Cell::text(d.covariates.join(", ")),
        ]);
    }
    info.row(vec![Cell::text(f.t("Sample size")), Cell::int(d.n)]);
    out.tables.push(info);
    for m in &d.models {
        let title = f.tf("Outcome: {}", &[&m.outcome]);
        model_tables(m, f, alpha, title, out);
    }
    model_tables(
        &d.total_model,
        f,
        alpha,
        f.tf("Total effect model: {}", &[&d.y]),
        out,
    );
    let mut te = OutTable::new(
        f.tf(
            "Total, direct and indirect effects of {} on {}",
            &[&d.x, &d.y],
        ),
        1,
    );
    te.header = vec![heads(&["", "Effect", "se", "t", "p", "LLCI", "ULCI"])];
    te.row(effect_row(f.t("Total effect"), &d.total_effect, f, alpha));
    te.row(effect_row(f.t("Direct effect"), &d.direct_effect, f, alpha));
    out.tables.push(te);
    let mut ie = OutTable::new(f.tf("Indirect effect(s) of {} on {}", &[&d.x, &d.y]), 1);
    ie.header = vec![heads(&["", "Effect", "BootSE", "BootLLCI", "BootULCI"])];
    for i in &d.indirect {
        let excludes = i.boot_llci > 0.0 || i.boot_ulci < 0.0;
        ie.row(vec![
            Cell::text(&i.mediator),
            Cell::num(f, i.effect, 4).good(excludes),
            Cell::num(f, i.boot_se, 4),
            Cell::num(f, i.boot_llci, 4),
            Cell::num(f, i.boot_ulci, 4),
        ]);
    }
    ie.footnotes.push(f.tf(
        "Percentile bootstrap confidence intervals ({}%), {} bootstrap samples (seed {}).",
        &[&ci, &d.bootstrap, &d.seed],
    ));
    out.tables.push(ie);
    let mut so = OutTable::new(f.t("Normal theory test for indirect effect (Sobel)"), 1);
    so.header = vec![heads(&["", "Effect", "se", "Z", "p"])];
    for s in &d.sobel {
        so.row(vec![
            Cell::text(&s.mediator),
            Cell::num(f, s.effect, 4),
            Cell::num(f, s.se, 4),
            Cell::num(f, s.z, 4),
            Cell::num(f, s.p, 4).good(s.p < alpha),
        ]);
    }
    out.tables.push(so);

    // Findings.
    let mut any = false;
    for j in 0..k {
        let a = &d.models[j].coefficients[1];
        let b = &d.models[k].coefficients[2 + j];
        let m = &d.mediators[j];
        out.findings.push(plain(f.tf(
            "Path a ({} → {}): {} (p {}); path b ({} → {}): {} (p {})",
            &[
                &d.x,
                m,
                &f.plain(a.coeff, 4),
                &f.plain(a.p, 3),
                m,
                &d.y,
                &f.plain(b.coeff, 4),
                &f.plain(b.p, 3),
            ],
        )));
        let i = &d.indirect[j];
        let excludes = i.boot_llci > 0.0 || i.boot_ulci < 0.0;
        any |= excludes;
        let args: [&dyn std::fmt::Display; 7] = [
            &d.x,
            &d.y,
            m,
            &f.plain(i.effect, 4),
            &ci,
            &f.plain(i.boot_llci, 4),
            &f.plain(i.boot_ulci, 4),
        ];
        out.findings.push(if excludes {
            good(f.tf(
                "The indirect effect of {} on {} through {} is {} ({}% bootstrap CI {} to {}), which excludes zero: {} mediates the effect",
                &[args[0], args[1], args[2], args[3], args[4], args[5], args[6], m],
            ))
        } else {
            poor(f.tf(
                "The indirect effect of {} on {} through {} is {} ({}% bootstrap CI {} to {}), which includes zero: no mediation through {}",
                &[args[0], args[1], args[2], args[3], args[4], args[5], args[6], m],
            ))
        });
        out.hypotheses.push(Hypothesis {
            statement: f.tf("{} mediates the effect of {} on {}", &[m, &d.x, &d.y]),
            sig: d.sobel[j].p,
            accepted: excludes,
        });
    }
    let de = &d.direct_effect;
    let dp = f.plain(de.p, 3);
    out.findings.push(plain(match (any, de.p < alpha) {
        (true, true) => f.tf(
            "The direct effect is significant too (p {} < {}): partial mediation",
            &[&dp, &level],
        ),
        (true, false) => f.tf(
            "The direct effect is not significant (p {} > {}): full mediation",
            &[&dp, &level],
        ),
        (false, true) => f.tf(
            "Only the direct effect is significant (p {} < {}): no mediation",
            &[&dp, &level],
        ),
        (false, false) => f.tf(
            "The direct effect is not significant either (p {} > {})",
            &[&dp, &level],
        ),
    }));
}

pub(super) fn moderation(d: &process::ModerationResult, f: &Fmt, alpha: f64, out: &mut Rendered) {
    let level = f.level(alpha);
    let mut info = OutTable::new(f.t("PROCESS Model 1: Moderation"), 1);
    info.header = vec![heads(&["", ""])];
    info.row(vec![Cell::text("Y"), Cell::text(&d.y)]);
    info.row(vec![Cell::text("X"), Cell::text(&d.x)]);
    info.row(vec![Cell::text("W"), Cell::text(&d.w)]);
    if !d.covariates.is_empty() {
        info.row(vec![
            Cell::text(f.t("Covariates")),
            Cell::text(d.covariates.join(", ")),
        ]);
    }
    info.row(vec![Cell::text(f.t("Sample size")), Cell::int(d.n)]);
    out.tables.push(info);
    model_tables(&d.model, f, alpha, f.tf("Outcome: {}", &[&d.y]), out);
    if let Some(t) = out.tables.last_mut() {
        t.footnotes
            .push(f.tf("Product terms key: Int_1 : {} x {}", &[&d.x, &d.w]));
        if d.centered {
            t.footnotes.push(f.tf(
                "{} and {} were mean-centred before the product.",
                &[&d.x, &d.w],
            ));
        }
    }
    let ic = &d.interaction;
    let mut it = OutTable::new(
        f.t("Test(s) of highest order unconditional interaction(s)"),
        1,
    );
    it.header = vec![heads(&["", "R2-chng", "F", "df1", "df2", "p"])];
    it.row(vec![
        Cell::text("X*W"),
        Cell::num(f, ic.r2_change, 4),
        Cell::num(f, ic.f, 4),
        Cell::int(ic.df1),
        Cell::int(ic.df2),
        Cell::num(f, ic.p, 4).good(ic.p < alpha),
    ]);
    out.tables.push(it);
    let mut ce = OutTable::new(
        f.t("Conditional effects of the focal predictor at values of the moderator(s)"),
        1,
    );
    ce.header = vec![heads(&[
        d.w.as_str(),
        "Effect",
        "se",
        "t",
        "p",
        "LLCI",
        "ULCI",
    ])];
    for c in &d.conditional {
        let mut row = effect_row("", &c.effect, f, alpha);
        row[0] = Cell::num(f, c.w, 4);
        ce.row(row);
    }
    if d.w_values == "sd" {
        ce.footnotes.push(
            f.t("Values of the moderator are the mean and plus/minus one SD from the mean.")
                .to_owned(),
        );
    }
    out.tables.push(ce);
    if let Some(jn) = &d.johnson_neyman {
        let mut jp = OutTable::new(
            f.t("Moderator value(s) defining Johnson-Neyman significance region(s)"),
            0,
        );
        jp.header = vec![heads(&["Value", "% below", "% above"])];
        for p in &jn.points {
            jp.row(vec![
                Cell::num(f, p.value, 4),
                Cell::num(f, p.percent_below, 4),
                Cell::num(f, p.percent_above, 4),
            ]);
        }
        if jn.points.is_empty() {
            jp.footnotes.push(
                f.t("There are no statistical significance transition points within the observed range of the moderator.")
                    .to_owned(),
            );
        }
        out.tables.push(jp);
        let mut jt = OutTable::new(
            f.t("Conditional effect of focal predictor at values of the moderator"),
            1,
        );
        jt.header = vec![heads(&[
            d.w.as_str(),
            "Effect",
            "se",
            "t",
            "p",
            "LLCI",
            "ULCI",
        ])];
        for c in &jn.table {
            let mut row = effect_row("", &c.effect, f, alpha);
            row[0] = Cell::num(f, c.w, 4);
            jt.row(row);
        }
        out.tables.push(jt);
        out.charts.push(Chart {
            title: f.tf("Effect of {} on {} at values of {}", &[&d.x, &d.y, &d.w]),
            x_title: d.w.clone(),
            y_title: f.t("Effect").to_owned(),
            categories: jn.table.iter().map(|c| f.plain(c.w, 2)).collect(),
            series: vec![
                (
                    f.t("Effect").to_owned(),
                    jn.table.iter().map(|c| c.effect.effect).collect(),
                ),
                (
                    "LLCI".to_owned(),
                    jn.table.iter().map(|c| c.effect.llci).collect(),
                ),
                (
                    "ULCI".to_owned(),
                    jn.table.iter().map(|c| c.effect.ulci).collect(),
                ),
            ],
        });
    }

    // Findings.
    let args: [&dyn std::fmt::Display; 7] = [
        &d.w,
        &d.x,
        &d.y,
        &f.plain(ic.r2_change, 4),
        &f.plain(ic.f, 3),
        &f.plain(ic.p, 3),
        &level,
    ];
    out.findings.push(if ic.p < alpha {
        good(f.tf(
            "{} moderates the effect of {} on {}: the interaction adds R² {} (F = {}, p {} < {})",
            &args,
        ))
    } else {
        poor(f.tf(
            "{} does not moderate the effect of {} on {}: the interaction adds R² {} (F = {}, p {} > {})",
            &args,
        ))
    });
    for c in &d.conditional {
        let e = &c.effect;
        out.findings.push(plain(f.tf(
            "At {} = {}, the effect of {} is {} (p {}{})",
            &[
                &d.w,
                &f.plain(c.w, 3),
                &d.x,
                &f.plain(e.effect, 4),
                &f.plain(e.p, 3),
                &if e.p < alpha {
                    f.t(", significant").to_owned()
                } else {
                    String::new()
                },
            ],
        )));
    }
    if let Some(jn) = &d.johnson_neyman {
        for p in &jn.points {
            out.findings.push(plain(f.tf(
                "Johnson-Neyman: the effect of {} changes significance at {} = {} ({}% of the cases below, {}% above)",
                &[
                    &d.x,
                    &d.w,
                    &f.plain(p.value, 3),
                    &f.pct(p.percent_below),
                    &f.pct(p.percent_above),
                ],
            )));
        }
    }
    out.hypotheses.push(Hypothesis {
        statement: f.tf("{} moderates the effect of {} on {}", &[&d.w, &d.x, &d.y]),
        sig: ic.p,
        accepted: ic.p < alpha,
    });
}
