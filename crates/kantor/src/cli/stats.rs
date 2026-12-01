//! `kantor stats`: SPSS-style statistics on a workbook, CSV file or inline
//! data.
//!
//! ```text
//! kantor stats run --spec spec.json [--data survey.xlsx] [--sheet S] [--range A1:K300]
//!                  [--json] [--out results.json] [--save-data prepared.csv]
//! kantor stats schema > stats-json.schema.json
//! kantor stats import-survey answers.csv -o data.xlsx [--lang id|en] [--plan plan.json]
//!                  [--plan-out plan.json] [--json]
//! ```
//!
//! The spec JSON and the results are described in docs/stats-json.md.

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};

use crate::agent::stats;

pub const SCHEMA: &str = include_str!("../../../../docs/stats-json.schema.json");

pub const USAGE: &str = "usage: kantor stats run --spec SPEC.json [--data DATA] [options]\n\
    \x20      kantor stats import-survey ANSWERS [-o DATA.xlsx] [--lang id|en] [--plan PLAN.json]\n\
    \x20      kantor stats schema\n\
    \n\
    SPSS-style statistics on survey or thesis data in a workbook or CSV file.\n\
    SPEC.json lists the analyses (docs/stats-json.md): descriptives,\n\
    frequencies, validity (item-total r against the r table), reliability\n\
    (Cronbach's alpha), correlation (Pearson, Spearman), normality\n\
    (Kolmogorov-Smirnov with Lilliefors correction, Shapiro-Wilk),\n\
    regression (with Durbin-Watson, VIF, residual normality, Glejser and\n\
    Breusch-Pagan), one_sample_t, independent_t, paired_t, anova (with\n\
    Levene and Tukey HSD), crosstab (chi-square, Fisher), mann_whitney,\n\
    wilcoxon, kruskal_wallis, logistic (binary logistic regression),\n\
    factor (KMO, Bartlett, PCA or principal axis, varimax/promax/oblimin),\n\
    factorial_anova (two-way, Type III), repeated_anova (Mauchly,\n\
    Greenhouse-Geisser), mediation and moderation (PROCESS models 4 and 1).\n\
    Durbin-Watson comes with its dL/dU bounds and exact p. Its `recode`\n\
    turns Likert answers (Sangat Setuju ... Sangat Tidak Setuju,\n\
    SS/S/N/TS/STS) into numbers and its `scores` add totals.\n\
    \n\
    \x20 run            run the analyses; prints SPSS-style tables (or --json)\n\
    \x20 import-survey  a Google Forms or Microsoft Forms export (.csv, .xlsx) to\n\
    \x20                coded data: prints the columns found (kind, variable name,\n\
    \x20                construct from codes such as X1.1 or grid titles, Likert\n\
    \x20                scale), reverse-coding hints and the respondents flagged\n\
    \x20                (duplicates, same answer to every item, very fast); -o\n\
    \x20                writes a .xlsx with the answers, the coded data, the\n\
    \x20                codebook and the checks. --plan-out writes the plan to\n\
    \x20                edit (kind, name, construct, reverse per column), --plan\n\
    \x20                imports with it\n\
    \x20 schema         print the JSON Schema of spec files\n\
    \n\
    Options:\n\
    \x20     --spec FILE         the spec (JSON)\n\
    \x20     --data FILE         .xlsx, .xlsm, .xls, .xlsb, .ods, .csv or .tsv: column\n\
    \x20                         names in the first row of the range, one row per case\n\
    \x20                         (default: the spec's \"data\")\n\
    \x20     --sheet S           the data's sheet (name or number from 1)\n\
    \x20     --range R           the cells to read (A1:K300; default: the used area)\n\
    \x20     --alpha A           significance level (default 0.05)\n\
    \x20     --json              print the results as JSON\n\
    \x20 -o, --out FILE          also write the results as JSON\n\
    \x20     --save-data FILE    write the data after recodes and scores as CSV\n\
    \x20 -f, --force             overwrite existing output files\n\
    \x20     --lang id|en        import-survey: language of the codebook and checks\n\
    \x20     --plan FILE         import-survey: the plan to import with\n\
    \x20     --plan-out FILE     import-survey: write the plan (JSON)\n\
    \x20 -h, --help              show this help\n\
    \n\
    Exit status: 0 when every analysis ran, 1 when one failed or the work\n\
    failed, 2 for usage errors.";

#[derive(Default)]
struct Opts {
    spec: Option<String>,
    data: Option<String>,
    sheet: Option<String>,
    range: Option<String>,
    alpha: Option<f64>,
    json: bool,
    out: Option<PathBuf>,
    save_data: Option<PathBuf>,
    force: bool,
    input: Option<String>,
    lang: Option<String>,
    plan: Option<PathBuf>,
    plan_out: Option<PathBuf>,
}

fn parse(args: &[OsString]) -> Result<Opts, String> {
    let mut o = Opts::default();
    let mut it = args.iter();
    let value = |it: &mut std::slice::Iter<OsString>, flag: &str| -> Result<String, String> {
        it.next()
            .map(|v| v.to_string_lossy().into_owned())
            .ok_or_else(|| format!("{flag} needs a value"))
    };
    while let Some(a) = it.next() {
        let a = a.to_str().ok_or("arguments must be valid UTF-8")?;
        match a {
            "--spec" => o.spec = Some(value(&mut it, a)?),
            "--data" => o.data = Some(value(&mut it, a)?),
            "--sheet" => o.sheet = Some(value(&mut it, a)?),
            "--range" => o.range = Some(value(&mut it, a)?),
            "--alpha" => {
                let v = value(&mut it, a)?;
                let x: f64 = v
                    .parse()
                    .map_err(|_| format!("--alpha {v}: give a number"))?;
                if !(x > 0.0 && x < 1.0) {
                    return Err(format!("--alpha {v}: between 0 and 1"));
                }
                o.alpha = Some(x);
            }
            "--json" => o.json = true,
            "-o" | "--out" | "--output" => o.out = Some(PathBuf::from(value(&mut it, a)?)),
            "--save-data" => o.save_data = Some(PathBuf::from(value(&mut it, a)?)),
            "-f" | "--force" => o.force = true,
            "--lang" => o.lang = Some(value(&mut it, a)?),
            "--plan" => o.plan = Some(PathBuf::from(value(&mut it, a)?)),
            "--plan-out" => o.plan_out = Some(PathBuf::from(value(&mut it, a)?)),
            s if !s.starts_with('-') && o.input.is_none() => o.input = Some(s.to_owned()),
            s => return Err(format!("unknown argument {s}")),
        }
    }
    Ok(o)
}

/// Run `kantor stats …`; returns the exit status.
pub fn main(args: &[OsString]) -> i32 {
    let Some(cmd) = args.first().and_then(|a| a.to_str()) else {
        eprintln!("{USAGE}");
        return 2;
    };
    if matches!(cmd, "-h" | "--help" | "help") || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return 0;
    }
    let opts = match parse(&args[1..]) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!("kantor stats: {msg}\n\n{USAGE}");
            return 2;
        }
    };
    if cmd == "schema" {
        print!("{SCHEMA}");
        return 0;
    }
    if cmd == "import-survey" {
        return match import_survey(&opts) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("kantor stats import-survey: {e:#}");
                1
            }
        };
    }
    if cmd != "run" {
        eprintln!("kantor stats: unknown command {cmd}\n\n{USAGE}");
        return 2;
    }
    let Some(spec) = &opts.spec else {
        eprintln!("kantor stats run: give --spec SPEC.json\n\n{USAGE}");
        return 2;
    };
    match run(&opts, spec) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("kantor stats run: {e:#}");
            1
        }
    }
}

/// `kantor stats import-survey`.
fn import_survey(opts: &Opts) -> Result<()> {
    use crate::agent::survey;
    let Some(input) = &opts.input else {
        bail!("give the answers file: kantor stats import-survey answers.csv -o data.xlsx");
    };
    let input = std::path::absolute(input).with_context(|| input.clone())?;
    for out in [&opts.out, &opts.plan_out].into_iter().flatten() {
        if out.exists() && !opts.force {
            bail!("{} exists (use -f to overwrite)", out.display());
        }
    }
    let lang = survey::lang_arg(opts.lang.as_deref())?;
    let plan = match &opts.plan {
        Some(p) => {
            let abs = std::path::absolute(p).with_context(|| p.display().to_string())?;
            Some(survey::plan_from(&json!(abs))?)
        }
        None => None,
    };
    let (grid, plan, imp) = survey::prepare(&input, lang, plan)?;
    if let Some(p) = &opts.plan_out {
        std::fs::write(p, serde_json::to_string_pretty(&plan)?)
            .with_context(|| format!("can't write {}", p.display()))?;
    }
    let sheets = match &opts.out {
        Some(out) => Some(survey::write_book(&grid, &imp, out)?),
        None => None,
    };
    if opts.json {
        let mut v = serde_json::to_value(&plan)?;
        if let Some(s) = &sheets {
            v["sheets"] = json!(s);
        }
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        print!("{}", survey::text_summary(&plan, lang));
        match (&opts.out, &sheets) {
            (Some(out), Some(s)) => println!("\nwrote {}: {}", out.display(), s.join(", ")),
            _ => println!("\n(no file written: give -o DATA.xlsx)"),
        }
    }
    Ok(())
}

fn run(opts: &Opts, spec_path: &str) -> Result<i32> {
    for out in [&opts.out, &opts.save_data].into_iter().flatten() {
        if out.exists() && !opts.force {
            bail!("{} exists (use -f to overwrite)", out.display());
        }
    }
    let spec_file = std::path::absolute(spec_path).with_context(|| spec_path.to_owned())?;
    let mut v = stats::spec_value(&json!(spec_file), None)?;
    let base = spec_file.parent().map(std::path::Path::to_path_buf);
    if let Some(o) = v.as_object_mut() {
        if let Some(d) = &opts.data {
            let abs = std::path::absolute(d).with_context(|| d.clone())?;
            o.insert("data".into(), json!(abs));
        }
        if let Some(s) = &opts.sheet {
            o.insert("sheet".into(), json!(s));
        }
        if let Some(r) = &opts.range {
            o.insert("range".into(), json!(r));
        }
        if let Some(a) = opts.alpha {
            o.insert("alpha".into(), json!(a));
        }
    }
    let data = v
        .get("data")
        .cloned()
        .filter(|d| !d.is_null())
        .context("give --data FILE (or \"data\" in the spec)")?;
    let spec = stats::spec_from(&v)?;
    if spec.analyses.is_empty() {
        bail!("the spec lists no analyses");
    }
    let (table, about) = stats::load(stats::source(&data, &v, base.as_deref())?)?;
    let out = kantor_stats::run(&table, &spec).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut full = serde_json::to_value(&out)?;
    full["data"] = about.clone();
    if let Some(p) = &opts.out {
        std::fs::write(p, serde_json::to_string_pretty(&full)?)
            .with_context(|| format!("can't write {}", p.display()))?;
    }
    if let Some(p) = &opts.save_data {
        std::fs::write(p, stats::prepared_csv(&table, &spec)?)
            .with_context(|| format!("can't write {}", p.display()))?;
    }
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&full)?);
    } else {
        if let Value::Object(o) = &about {
            println!(
                "{}: sheet {}, {} ({} cases)\n",
                o.get("file").and_then(Value::as_str).unwrap_or_default(),
                o.get("sheet").and_then(Value::as_str).unwrap_or_default(),
                o.get("range").and_then(Value::as_str).unwrap_or_default(),
                out.cases
            );
        }
        print!("{}", stats::text_report(&out, &spec));
    }
    Ok(i32::from(out.failures() > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn schema_is_json_and_the_docs_example_parses() {
        let v: Value = serde_json::from_str(SCHEMA).unwrap();
        assert_eq!(v["type"], "object");
        let docs = include_str!("../../../../docs/stats-json.md").replace("\r\n", "\n");
        // The first ```json block of docs/stats-json.md is a whole spec.
        let start = docs.find("```json\n").unwrap() + 8;
        let end = start + docs[start..].find("```").unwrap();
        let example: Value = serde_json::from_str(&docs[start..end]).unwrap();
        let spec = stats::spec_from(&example).unwrap();
        assert!(spec.analyses.len() >= 5);
        let names: Vec<&str> = v["$defs"]["analysis"]["properties"]["analysis"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(names, kantor_stats::Analysis::NAMES);
        let o = parse(&[
            OsString::from("--alpha"),
            OsString::from("0.1"),
            OsString::from("--json"),
        ])
        .unwrap();
        assert_eq!(o.alpha, Some(0.1));
        assert!(parse(&[OsString::from("--alpha"), OsString::from("2")]).is_err());
    }
}
