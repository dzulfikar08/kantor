use super::*;

fn t(s: &str) -> Cell {
    if s.is_empty() {
        Cell::Missing
    } else if let Ok(x) = s.parse::<f64>() {
        Cell::Num(x)
    } else {
        Cell::Text(s.to_owned())
    }
}

fn grid(rows: &[&[&str]]) -> Vec<Vec<Cell>> {
    rows.iter()
        .map(|r| r.iter().map(|s| t(s)).collect())
        .collect()
}

/// Twelve respondents, two constructs written as codes, a negatively
/// worded item answered the other way round.
fn survey() -> Vec<Vec<Cell>> {
    let levels = ["STS", "TS", "N", "S", "SS"];
    let mut rows: Vec<Vec<String>> = vec![
        [
            "Timestamp",
            "Email Address",
            "Jenis Kelamin",
            "X1.1 Saya suka",
            "X1.2 Saya senang",
            "X1.3 Saya tidak suka",
            "X1.4 Saya puas",
            "Y.1 Saya beli",
            "Y.2 Saya beli lagi",
            "Hobi",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect(),
    ];
    for i in 0..12usize {
        let a = i % 5;
        let b = (i + 1) % 5;
        let hobbies = ["Membaca, Musik", "Musik", "Olahraga, Membaca", "Olahraga"][i % 4];
        rows.push(vec![
            format!("2025/03/05 10:{i:02}:00"),
            format!("r{i}@example.com"),
            ["Laki-laki", "Perempuan"][i % 2].to_owned(),
            levels[a].to_owned(),
            levels[a.max(1) - 1].to_owned(),
            levels[4 - a].to_owned(),
            levels[a].to_owned(),
            levels[b].to_owned(),
            levels[b].to_owned(),
            hobbies.to_owned(),
        ]);
    }
    rows.iter()
        .map(|r| r.iter().map(|s| t(s)).collect())
        .collect()
}

#[test]
fn detects_codes_scales_and_kinds() {
    let g = survey();
    let plan = detect(&g, Lang::Id);
    assert_eq!(plan.cases, 12);
    let kinds: Vec<Kind> = plan.columns.iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds,
        vec![
            Kind::Timestamp,
            Kind::Email,
            Kind::Demographic,
            Kind::Likert,
            Kind::Likert,
            Kind::Likert,
            Kind::Likert,
            Kind::Likert,
            Kind::Likert,
            Kind::MultiSelect
        ]
    );
    let names: Vec<&str> = plan.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(&names[3..9], ["X1.1", "X1.2", "X1.3", "X1.4", "Y.1", "Y.2"]);
    assert_eq!(plan.constructs.len(), 2);
    assert_eq!(plan.constructs[0].items.len(), 4);
    let x13 = &plan.columns[5];
    assert_eq!(x13.question, "Saya tidak suka");
    assert_eq!(x13.scale.as_ref().unwrap().points(), 5);
    let hint = x13.info.reverse_hint.as_ref().unwrap();
    assert_eq!(hint.word.as_deref(), Some("tidak"));
    assert!(hint.r.is_some_and(|r| r < -0.5));
    assert_eq!(
        plan.columns[9].options,
        vec!["Membaca".to_owned(), "Musik".into(), "Olahraga".into()]
    );
    // Value labels spell abbreviations out, in the plan's language.
    let labels: Vec<&str> = plan.columns[3]
        .info
        .value_labels
        .iter()
        .map(|v| v.label.as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "Sangat Tidak Setuju",
            "Tidak Setuju",
            "Netral",
            "Setuju",
            "Sangat Setuju"
        ]
    );
}

#[test]
fn import_codes_reverses_and_lays_out() {
    let g = survey();
    let mut plan = detect(&g, Lang::En);
    plan.columns[5].reverse = true;
    let imp = import(&g, &plan).unwrap();
    let col = |n: &str| -> Vec<Option<f64>> {
        imp.data
            .column(n)
            .unwrap()
            .cells
            .iter()
            .map(Cell::number)
            .collect()
    };
    // Row 0: a = 0 → X1.1 "STS" = 1; X1.3 "SS" = 5 reversed = 1.
    assert_eq!(col("X1.1")[0], Some(1.0));
    assert_eq!(col("X1.3")[0], Some(1.0));
    assert_eq!(col("X1.3"), col("X1.1"));
    assert_eq!(col("Hobi_1")[0], Some(1.0));
    assert_eq!(col("Hobi_1")[1], Some(0.0));
    assert!(imp.data.column("Email Address").is_none());
    let x13 = imp.codebook.iter().find(|r| r.name == "X1.3").unwrap();
    assert!(x13.reversed);
    assert!(
        x13.values.starts_with("1 = Strongly agree"),
        "{}",
        x13.values
    );
    let sheets = sheets(&imp);
    assert_eq!(sheets.len(), 2, "no flags, no checks sheet");
    assert_eq!(sheets[1].name, "Codebook");
    assert_eq!(cell_text(&sheets[0].rows[0][0]), "No");
}

#[test]
fn grouping_renumbers_and_kinds_change() {
    let g = grid(&[
        &["Saya suka", "Saya senang", "Saya puas", "Usia"],
        &["SS", "S", "SS", "21"],
        &["S", "S", "N", "22"],
        &["TS", "N", "TS", "23"],
        &["N", "TS", "N", "19"],
        &["SS", "SS", "S", "20"],
        &["STS", "TS", "STS", "25"],
        &["SS", "S", "S", "30"],
    ]);
    let mut plan = detect(&g, Lang::En);
    assert_eq!(plan.columns[0].name, "Q1");
    assert_eq!(plan.columns[3].kind, Kind::Numeric);
    assert!(plan.notices.iter().any(|n| n.code == notices::UNGROUPED));
    set_construct(&mut plan, &[0, 2], "KP");
    assert_eq!(plan.columns[0].name, "KP.1");
    assert_eq!(plan.columns[2].name, "KP.2");
    set_construct(&mut plan, &[1], "KP");
    assert_eq!(plan.columns[1].name, "KP.2");
    assert_eq!(plan.columns[2].name, "KP.3");
    set_construct(&mut plan, &[0], "");
    assert_eq!(plan.columns[0].name, "Q1");
    assert_eq!(plan.columns[1].name, "KP.1");
    set_kind(&g, &mut plan, &[3], Kind::Demographic);
    assert_eq!(
        plan.columns[3].options,
        ["19", "20", "21", "22", "23", "25", "30"]
    );
    set_kind(&g, &mut plan, &[3], Kind::Skip);
    refresh(&g, &mut plan);
    let imp = import(&g, &plan).unwrap();
    assert!(imp.data.column("Usia").is_none());
    assert_eq!(imp.constructs[0].items, ["KP.1", "KP.2"]);
}

#[test]
fn duplicates_straight_lining_and_speeders() {
    let mut rows: Vec<Vec<String>> = vec![
        ["ID", "Start time", "Completion time", "Email"]
            .iter()
            .map(|s| (*s).to_owned())
            .chain((1..=5).map(|k| format!("Q{k} statement")))
            .collect(),
    ];
    for i in 0..10usize {
        let mut r = vec![
            (i + 1).to_string(),
            format!("4/2/25 10:{:02}:00", i * 5),
            format!(
                "4/2/25 10:{:02}:{:02}",
                i * 5 + if i == 3 { 0 } else { 4 },
                if i == 3 { 30 } else { 0 }
            ),
            format!("p{i}@example.com"),
        ];
        for k in 0..5 {
            r.push(["Agree", "Disagree", "Neutral", "Strongly agree"][(i + k) % 4].to_owned());
        }
        rows.push(r);
    }
    // Row 7 straight-lines; row 11 repeats row 2 (same email, same answers).
    for k in 0..5 {
        rows[6][4 + k] = "Agree".into();
    }
    let mut dup = rows[1].clone();
    dup[0] = "11".into();
    rows.push(dup);
    let g: Vec<Vec<Cell>> = rows
        .iter()
        .map(|r| r.iter().map(|s| t(s)).collect())
        .collect();
    let plan = detect(&g, Lang::En);
    let has = |c: Check, row: usize| plan.flags.iter().any(|f| f.check == c && f.row == row);
    assert!(has(Check::StraightLining, 7), "{:?}", plan.flags);
    assert!(has(Check::Duplicate, 12), "{:?}", plan.flags);
    assert!(has(Check::Speeder, 5), "{:?}", plan.flags);
    let f = plan
        .flags
        .iter()
        .find(|f| f.check == Check::Speeder)
        .unwrap();
    assert_eq!(
        f.text(Lang::En),
        "finished in 0:30 (median 4:00): less than a third of the usual time"
    );
    assert!(!plan.notices.iter().any(|n| n.code == notices::NO_DURATION));
}

#[test]
fn checkbox_answers_and_categories() {
    assert!(chose("Instagram, TikTok", "TikTok"));
    assert!(chose("Phone;Laptop;", "Laptop"));
    assert!(!chose("Instagram, TikTok", "Tik"));
    assert_eq!(
        other_part("Instagram, Lainnya: Line", &["Instagram".to_owned()]),
        "Lainnya: Line"
    );
    let all: Vec<String> = ["Instagram", "TikTok", "Facebook", "WhatsApp", "X (Twitter)"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    assert_eq!(
        other_part("Instagram, TikTok, Facebook, WhatsApp, X (Twitter)", &all),
        ""
    );
    assert!(chose("Ya, sering, Tidak", "Ya, sering"));
    assert!(!chose("Ya, sering, Tidak", "sering, Ya"));
    let mut v = vec![
        "> 25 tahun".to_owned(),
        "20 - 22 tahun".into(),
        "< 20 tahun".into(),
        "23 - 25 tahun".into(),
    ];
    sort_categories(&mut v);
    assert_eq!(v[0], "< 20 tahun");
    assert_eq!(v[3], "> 25 tahun");
    assert_eq!(fmt_r(-0.4213), "-.421");
    assert_eq!(number_of(&Cell::Text("21 tahun".into())), Some(21.0));
    assert_eq!(number_of(&Cell::Text("3,5".into())), Some(3.5));
}
