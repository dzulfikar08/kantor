//! Questionnaire import on files: a Google Forms or Microsoft Forms export
//! (.csv, .xlsx…) to a workbook with the answers as they were, the coded
//! data, the codebook and the checks (`kantor_stats::survey`, the same
//! code as Sheets' Import Questionnaire). Shared by `kantor stats
//! import-survey` and the MCP tool `stats_import_survey`.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use kantor_stats::Cell;
use kantor_stats::survey::{self, Imported, Kind, Lang, Plan};
use serde_json::{Value, json};
use sheets_ui::stats::log::OutputLog;
use sheets_ui::stats::survey::{SurveyInfo, book_json, read_file};

/// The answers read, the plan (detected, or `plan` given and checked
/// against the answers) and the import.
pub fn prepare(
    input: &Path,
    lang: Lang,
    plan: Option<Plan>,
) -> Result<(Vec<Vec<Cell>>, Plan, Imported)> {
    let grid = read_file(input)?;
    let mut plan = match plan {
        Some(mut p) => {
            let width = grid.iter().map(Vec::len).max().unwrap_or(0);
            if let Some(c) = p.columns.iter().find(|c| c.source >= width) {
                bail!(
                    "the plan's column {} (\"{}\") isn't in the answers ({} columns)",
                    c.source + 1,
                    c.header,
                    width
                );
            }
            p.lang = lang;
            p
        }
        None => survey::detect(&grid, lang),
    };
    survey::refresh(&grid, &mut plan);
    let imp = survey::import(&grid, &plan).map_err(|e| anyhow::anyhow!("{}", e.0.message))?;
    Ok((grid, plan, imp))
}

/// Write the workbook: the sheets, and the constructs kept for Analyze.
pub fn write_book(grid: &[Vec<Cell>], imp: &Imported, out: &Path) -> Result<Vec<String>> {
    let (book, data) = book_json(grid, imp);
    let mut wb = super::sheets_author::build(&book, None)?;
    let mut log = OutputLog {
        survey: Some(SurveyInfo::of(imp, &data)),
        ..OutputLog::default()
    };
    let cols = imp.data.columns.len().max(1) as u32;
    log.source = Some((
        data.clone(),
        format!(
            "A1:{}{}",
            sheets_ui::pls::data::col_name(cols - 1),
            imp.data.rows() + 1
        ),
    ));
    wb.set_stats_output(Some(log.to_json()));
    crate::cli::slides::write_file(out, &super::sheets_author::to_bytes(&wb)?)?;
    Ok(wb.sheet_names())
}

/// The plan as plain text: one line per column, the constructs, the
/// notices and the respondents flagged.
pub fn text_summary(plan: &Plan, lang: Lang) -> String {
    let mut s = String::new();
    let col = sheets_ui::pls::data::col_name;
    s.push_str(&format!(
        "{} responses, {} columns\n\n",
        plan.cases,
        plan.columns.len()
    ));
    s.push_str("col  type          variable      construct  scale                     question\n");
    for c in &plan.columns {
        let scale = match (&c.scale, c.kind) {
            (Some(sc), Kind::Likert) => sc.describe(lang),
            (_, Kind::MultiSelect | Kind::Demographic) => format!("{} options", c.options.len()),
            _ => String::new(),
        };
        let mut q: String = c.question.chars().take(60).collect();
        if c.reverse {
            q.push_str("  [reversed]");
        } else if let Some(h) = &c.info.reverse_hint {
            match (&h.word, h.r) {
                (_, Some(r)) => q.push_str(&format!("  [check reverse: r = {}]", survey::fmt_r(r))),
                (Some(w), None) => q.push_str(&format!("  [check reverse: \"{w}\"]")),
                _ => {}
            }
        }
        s.push_str(&format!(
            "{:<4} {:<13} {:<13} {:<10} {:<25} {}\n",
            col(c.source as u32),
            c.kind.label(lang),
            if c.kind.written() {
                c.name.as_str()
            } else {
                "-"
            },
            c.construct.as_deref().unwrap_or(""),
            scale,
            q
        ));
    }
    if !plan.constructs.is_empty() {
        s.push_str("\nconstructs\n");
        for c in &plan.constructs {
            s.push_str(&format!(
                "  {:<8} {} item(s): {}{}\n",
                c.name,
                c.items.len(),
                c.items.join(", "),
                c.label
                    .as_ref()
                    .map(|l| format!("  ({l})"))
                    .unwrap_or_default()
            ));
        }
    }
    if !plan.notices.is_empty() {
        s.push_str("\nnotes\n");
        for n in &plan.notices {
            s.push_str(&format!("  {}\n", n.text(lang)));
        }
    }
    if !plan.flags.is_empty() {
        s.push_str("\nchecks (nothing deleted)\n");
        for f in &plan.flags {
            s.push_str(&format!(
                "  row {:<5} {}: {}\n",
                f.row,
                f.check.label(lang),
                f.text(lang)
            ));
        }
    }
    s
}

/// `en` or `id` (default: English).
pub fn lang_arg(v: Option<&str>) -> Result<Lang> {
    match v.map(str::trim) {
        None | Some("") | Some("en") => Ok(Lang::En),
        Some("id") => Ok(Lang::Id),
        Some(other) => bail!("lang {other}: give en or id"),
    }
}

/// A plan from JSON text or a file.
pub fn plan_from(v: &Value) -> Result<Plan> {
    let v = match v {
        Value::String(p) => {
            let path = super::path_arg(p)?;
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("can't read {}", path.display()))?;
            serde_json::from_str(&text).with_context(|| format!("{}: not JSON", path.display()))?
        }
        v => v.clone(),
    };
    serde_json::from_value(v).context(
        "plan: {\"columns\": [{source, header, question, kind, name, …}]} as `plan_json` writes it",
    )
}

/// The MCP tool `stats_import_survey`.
pub fn run_tool(args: &Value) -> Result<Value> {
    let input = super::path_arg(
        args.get("path")
            .and_then(Value::as_str)
            .context("`path` (the answers file) is required")?,
    )?;
    let lang = lang_arg(args.get("lang").and_then(Value::as_str))?;
    let plan = match args.get("plan") {
        Some(p) if !p.is_null() => Some(plan_from(p)?),
        _ => None,
    };
    let (grid, plan, imp) = prepare(&input, lang, plan)?;
    let mut out = json!({
        "cases": plan.cases,
        "summary": text_summary(&plan, lang),
        "constructs": plan.constructs,
        "flags": plan.flags.iter().map(|f| json!({
            "row": f.row, "check": f.check, "text": f.text(lang)
        })).collect::<Vec<_>>(),
        "notes": plan.notices.iter().map(|n| n.text(lang)).collect::<Vec<_>>(),
        "plan": plan,
    });
    if let Some(o) = args.get("output").and_then(Value::as_str) {
        let path: PathBuf = super::path_arg(o)?;
        let overwrite = args.get("overwrite").and_then(Value::as_bool) == Some(true);
        if path.exists() && !overwrite {
            bail!("{} exists (set overwrite)", path.display());
        }
        let sheets = write_book(&grid, &imp, &path)?;
        out["path"] = json!(path.display().to_string());
        out["sheets"] = json!(sheets);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kantor_stats::{Analysis, AnalysisResult, Context, run_analysis};
    use sheets_engine::Workbook;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../kantor_stats/tests/data/survey_import")
            .join(name)
    }

    /// The CSV reader (byte order mark, semicolons), the workbook written,
    /// and the analyses on its data sheet as `kantor stats run` reads it.
    #[std::prelude::v1::test]
    fn csv_to_workbook_then_reliability() {
        let dir = tempfile::tempdir().unwrap();
        for (file, lang) in [("gforms_id.csv", Lang::Id), ("messy_id.csv", Lang::Id)] {
            // Confirm the reverse-coding hints backed by a negative r, as
            // the person would.
            let (_, mut first, _) = prepare(&fixture(file), lang, None).unwrap();
            for c in &mut first.columns {
                c.reverse = c.info.reverse_hint.as_ref().is_some_and(|h| h.r.is_some());
            }
            let (grid, plan, imp) = prepare(&fixture(file), lang, Some(first)).unwrap();
            assert!(plan.cases >= 50, "{file}");
            assert!(grid[0].len() >= 8, "{file}: {} columns", grid[0].len());
            let out = dir.path().join(file.replace(".csv", ".xlsx"));
            let sheets = write_book(&grid, &imp, &out).unwrap();
            assert_eq!(sheets[0], "Jawaban");
            assert_eq!(sheets[1], "Data");
            assert_eq!(sheets[2], "Buku Kode");
            let wb = Workbook::open(&out).unwrap();
            let log = OutputLog::from_json(&wb.stats_output().unwrap().unwrap()).unwrap();
            let info = log.survey.unwrap();
            assert_eq!(info.sheet, "Data");
            let data = super::super::stats::read_data(&out, Some("Data"), None).unwrap();
            assert_eq!(data.table.rows(), plan.cases);
            for c in &info.constructs {
                let Ok(AnalysisResult::Reliability(r)) = run_analysis(
                    &Context::new(),
                    &data.table,
                    &Analysis::Reliability {
                        items: c.items.clone(),
                    },
                ) else {
                    panic!("{file} {}", c.name);
                };
                assert!(r.alpha > 0.5, "{file} {}: {}", c.name, r.alpha);
            }
        }
        // gforms_id: the constructs found from the codes, X1.4 hinted.
        let (_, plan, _) = prepare(&fixture("gforms_id.csv"), Lang::En, None).unwrap();
        let names: Vec<&str> = plan.constructs.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["X1", "X2", "Y"]);
        let text = text_summary(&plan, Lang::En);
        assert!(text.contains("check reverse"), "{text}");
        assert!(text.contains("Duplicate"), "{text}");
    }

    #[std::prelude::v1::test]
    fn tool_with_an_edited_plan() {
        let dir = tempfile::tempdir().unwrap();
        let path = fixture("msforms_en.csv");
        let first = run_tool(&json!({"path": path})).unwrap();
        let mut plan: Plan = serde_json::from_value(first["plan"].clone()).unwrap();
        survey::set_construct(&mut plan, &[8, 9, 10, 11], "USE");
        survey::set_construct(&mut plan, &[12, 13, 14, 15], "SAT");
        let out = dir.path().join("data.xlsx");
        let v = run_tool(&json!({
            "path": path,
            "plan": serde_json::to_value(&plan).unwrap(),
            "output": out,
        }))
        .unwrap();
        assert_eq!(v["constructs"][0]["name"], "USE");
        assert_eq!(v["constructs"][1]["items"][3], "SAT.4");
        assert!(
            v["sheets"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s == "Checks")
        );
        assert!(
            run_tool(&json!({"path": path, "output": out})).is_err(),
            "exists"
        );
        assert!(lang_arg(Some("fr")).is_err());
    }
}
