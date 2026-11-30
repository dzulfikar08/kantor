//! Questionnaire import end to end: synthetic Google Forms and Microsoft
//! Forms exports (tools/stats/survey_fixtures.py) are detected, corrected
//! as a person would (grouping items, confirming a reverse-coded item),
//! coded, and the coded data gives the Cronbach's alpha computed by the
//! generator from the answers it made, with every item valid.

use std::path::Path;

use kantor_stats::survey::{self, Check, Kind, Lang};
use kantor_stats::{Analysis, AnalysisResult, Cell, Context, run_analysis};
use serde_json::Value;

fn dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/survey_import")
}

/// Split a CSV record, honouring double quotes.
fn split(line: &str, delim: char) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut was_quoted) = (false, false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => {
                quoted = !quoted;
                was_quoted = true;
            }
            c if c == delim && !quoted => {
                out.push((std::mem::take(&mut cur), was_quoted));
                was_quoted = false;
            }
            c => cur.push(c),
        }
    }
    out.push((cur, was_quoted));
    out
}

/// A CSV export as a grid: the byte order mark dropped, `;` or `,` as the
/// first line shows, numbers as numbers.
fn grid(name: &str) -> Vec<Vec<Cell>> {
    let text = std::fs::read_to_string(dir().join(name)).unwrap();
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap();
    let delim = if first.matches(';').count() > first.matches(',').count() {
        ';'
    } else {
        ','
    };
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            split(l.trim_end_matches('\r'), delim)
                .into_iter()
                .map(|(s, quoted)| {
                    if s.is_empty() {
                        Cell::Missing
                    } else if let (false, Ok(x)) = (quoted, s.parse::<f64>()) {
                        Cell::Num(x)
                    } else {
                        Cell::Text(s)
                    }
                })
                .collect()
        })
        .collect()
}

fn expected() -> Vec<Value> {
    serde_json::from_str(&std::fs::read_to_string(dir().join("expected.json")).unwrap()).unwrap()
}

fn kind_of(plan: &survey::Plan, header_start: &str) -> Kind {
    plan.columns
        .iter()
        .find(|c| c.header.starts_with(header_start))
        .unwrap_or_else(|| panic!("no column {header_start}"))
        .kind
}

#[test]
fn imports_then_validity_and_reliability() {
    for e in expected() {
        let file = e["file"].as_str().unwrap();
        let lang = if file.contains("_id") || file.starts_with("paper") {
            Lang::Id
        } else {
            Lang::En
        };
        let g = grid(file);
        let mut plan = survey::detect(&g, lang);
        assert_eq!(plan.cases, e["cases"].as_u64().unwrap() as usize, "{file}");
        // What the person does in the dialog.
        if let Some(groups) = e.get("group").and_then(Value::as_object) {
            for (name, idx) in groups {
                let idx: Vec<usize> = idx
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap() as usize)
                    .collect();
                for &i in &idx {
                    assert_eq!(plan.columns[i].kind, Kind::Likert, "{file} column {i}");
                }
                survey::set_construct(&mut plan, &idx, name);
            }
        }
        for r in e["reverse"].as_array().unwrap() {
            let col = plan
                .columns
                .iter_mut()
                .find(|c| c.name == r.as_str().unwrap())
                .unwrap();
            assert!(
                col.info.reverse_hint.is_some(),
                "{file}: {} has no hint",
                col.name
            );
            col.reverse = true;
        }
        survey::refresh(&g, &mut plan);
        let want: Vec<(String, Vec<String>)> = match e.get("group") {
            Some(Value::Object(groups)) => groups
                .keys()
                .map(|k| {
                    let items = plan
                        .columns
                        .iter()
                        .filter(|c| c.construct.as_deref() == Some(k.as_str()))
                        .map(|c| c.name.clone())
                        .collect();
                    (k.clone(), items)
                })
                .collect(),
            _ => e["constructs"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.as_array()
                            .unwrap()
                            .iter()
                            .map(|s| s.as_str().unwrap().to_owned())
                            .collect(),
                    )
                })
                .collect(),
        };
        for (name, items) in &want {
            let got = plan
                .constructs
                .iter()
                .find(|c| c.name == *name)
                .unwrap_or_else(|| panic!("{file}: no construct {name}: {:?}", plan.constructs));
            assert_eq!(&got.items, items, "{file} {name}");
        }
        let imp = survey::import(&g, &plan).unwrap();
        assert_eq!(imp.data.rows(), plan.cases);
        let ctx = Context::new();
        for (name, items) in &want {
            let a = &e["alpha"][name];
            let Ok(AnalysisResult::Reliability(rel)) = run_analysis(
                &ctx,
                &imp.data,
                &Analysis::Reliability {
                    items: items.clone(),
                },
            ) else {
                panic!("{file} {name}: reliability failed");
            };
            assert_eq!(rel.n, a["n"].as_u64().unwrap() as usize, "{file} {name}");
            let want_alpha = a["alpha"].as_f64().unwrap();
            assert!(
                (rel.alpha - want_alpha).abs() < 1e-9,
                "{file} {name}: alpha {} vs {want_alpha}",
                rel.alpha
            );
            let Ok(AnalysisResult::Validity(v)) = run_analysis(
                &ctx,
                &imp.data,
                &Analysis::Validity {
                    items: items.clone(),
                    criterion: Default::default(),
                },
            ) else {
                panic!("{file} {name}: validity failed");
            };
            for row in &v.items {
                assert!(row.valid, "{file}: {} r = {} not valid", row.item, row.r);
            }
        }
        // The flags the generator planted.
        let checks = e["checks"].as_object().unwrap();
        for (check, rows) in checks {
            let check = match check.as_str() {
                "duplicate" => Check::Duplicate,
                "same_respondent" => Check::SameRespondent,
                "straight_lining" => Check::StraightLining,
                "incomplete" => Check::Incomplete,
                "speeder" => Check::Speeder,
                other => panic!("{other}"),
            };
            let flagged: Vec<usize> = plan
                .flags
                .iter()
                .filter(|f| f.check == check)
                .map(|f| f.row)
                .collect();
            for r in rows.as_array().unwrap() {
                let r = r.as_u64().unwrap() as usize;
                assert!(
                    flagged.contains(&r),
                    "{file}: {check:?} not on row {r}: {flagged:?}"
                );
            }
            if check == Check::Speeder {
                assert_eq!(flagged.len(), rows.as_array().unwrap().len(), "{file}");
            }
        }
        // Sheets: data, codebook (and checks when flagged).
        let sheets = survey::sheets(&imp);
        assert_eq!(sheets[0].rows.len(), plan.cases + 1);
        assert!(sheets[1].rows.len() > plan.columns.iter().filter(|c| c.kind.written()).count());
    }
}

#[test]
fn kinds_of_the_google_and_microsoft_exports() {
    let g = grid("gforms_id.csv");
    let plan = survey::detect(&g, Lang::Id);
    assert_eq!(kind_of(&plan, "Stempel waktu"), Kind::Timestamp);
    assert_eq!(kind_of(&plan, "Alamat email"), Kind::Email);
    assert_eq!(kind_of(&plan, "Nama Lengkap"), Kind::Name);
    assert_eq!(kind_of(&plan, "Jenis Kelamin"), Kind::Demographic);
    assert_eq!(kind_of(&plan, "Usia"), Kind::Demographic);
    assert_eq!(kind_of(&plan, "Semester"), Kind::Demographic);
    assert_eq!(kind_of(&plan, "Media sosial"), Kind::MultiSelect);
    assert_eq!(kind_of(&plan, "Saran"), Kind::Text);
    assert_eq!(kind_of(&plan, "X1.1"), Kind::Likert);
    let usia = plan.columns.iter().find(|c| c.header == "Usia").unwrap();
    assert_eq!(usia.options[0], "< 20 tahun");
    assert_eq!(usia.options[3], "> 25 tahun");
    let x = plan.columns.iter().find(|c| c.name == "X1.1").unwrap();
    let s = x.scale.as_ref().unwrap();
    assert_eq!((s.points(), s.min, s.max), (5, 1.0, 5.0));
    assert_eq!(x.question, "Tampilan aplikasi mudah dipahami");
    assert_eq!(x.info.value_labels.last().unwrap().label, "Sangat Setuju");
    let x14 = plan.columns.iter().find(|c| c.name == "X1.4").unwrap();
    let hint = x14.info.reverse_hint.as_ref().unwrap();
    assert_eq!(hint.word.as_deref(), Some("tidak"));
    assert!(hint.r.is_some_and(|r| r < 0.0), "{hint:?}");
    assert!(!x14.reverse, "never reversed by itself");
    assert!(
        plan.notices
            .iter()
            .any(|n| n.code == survey::notices::NO_DURATION)
    );
    let social = plan
        .columns
        .iter()
        .find(|c| c.kind == Kind::MultiSelect)
        .unwrap();
    assert!(social.options.contains(&"X (Twitter)".to_owned()));
    let imp = survey::import(&g, &plan).unwrap();
    // Email and name aren't written; checkboxes become 0/1 columns.
    assert!(imp.data.column("Alamat email").is_none());
    let dummy = imp.data.column(&format!("{}_1", social.name)).unwrap();
    assert!(
        dummy
            .cells
            .iter()
            .all(|c| matches!(c, Cell::Num(x) if *x == 0.0 || *x == 1.0))
    );
    assert_eq!(imp.data.columns[0].name, "No");

    let g = grid("msforms_en.csv");
    let plan = survey::detect(&g, Lang::En);
    assert_eq!(kind_of(&plan, "ID"), Kind::Id);
    assert_eq!(kind_of(&plan, "Start time"), Kind::Timestamp);
    assert_eq!(kind_of(&plan, "Last modified"), Kind::Skip);
    assert_eq!(kind_of(&plan, "Which devices"), Kind::MultiSelect);
    assert_eq!(kind_of(&plan, "How often do you study"), Kind::Likert);
    let f = plan
        .columns
        .iter()
        .find(|c| c.header.starts_with("How often"))
        .unwrap();
    assert_eq!(f.scale.as_ref().unwrap().family, survey::Family::Frequency);
    assert_eq!(f.name, "Q9");
    let s = plan
        .columns
        .iter()
        .find(|c| c.header.starts_with("How satisfied"))
        .unwrap();
    assert_eq!(
        s.scale.as_ref().unwrap().family,
        survey::Family::Satisfaction
    );
    assert!(
        plan.notices
            .iter()
            .any(|n| n.code == survey::notices::UNGROUPED)
    );

    let g = grid("messy_id.csv");
    let plan = survey::detect(&g, Lang::Id);
    assert_eq!(kind_of(&plan, "JK"), Kind::Demographic);
    let p1 = plan
        .columns
        .iter()
        .find(|c| c.header.starts_with("P1"))
        .unwrap();
    assert_eq!(p1.name, "P1");
    assert_eq!(p1.question, "Guru menjelaskan materi dengan jelas");
    assert_eq!(p1.scale.as_ref().unwrap().points(), 4);
    let p2 = plan.columns.iter().find(|c| c.name == "P2").unwrap();
    assert_eq!(p2.info.off_scale, vec![("Tidak tahu".to_owned(), 1)]);

    let g = grid("paper_sections.csv");
    let plan = survey::detect(&g, Lang::Id);
    assert_eq!(plan.header_rows, 2);
    assert_eq!(kind_of(&plan, "No"), Kind::Id);
    let pb = plan.columns.iter().find(|c| c.name == "PB.1").unwrap();
    assert_eq!(pb.section.as_deref(), Some("Prestasi Belajar"));
    assert_eq!(pb.scale.as_ref().unwrap().family, survey::Family::Numbers);
}
