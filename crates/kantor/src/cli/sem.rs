//! `kantor sem`: covariance-based SEM (what AMOS and LISREL do) on a
//! workbook or CSV file.
//!
//! ```text
//! kantor sem run --model model.json --data survey.xlsx [--bootstrap 2000] [--out report.docx]
//! kantor sem run --model model.json --data survey.xlsx --missing fiml --estimator mlr
//! kantor sem run --model model.json --data likert.xlsx --estimator wlsmv
//! kantor sem check --model model.json --data survey.xlsx [--json]
//! kantor sem schema > pls-json.schema.json
//! ```
//!
//! The model is PLS-SEM's JSON (docs/pls-json.md) with `covariances` and
//! `sem` settings.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use kantor_sem::{Likelihood, ParamKind, SemResults};
use serde_json::json;

use crate::agent::pls::Words;
use crate::agent::sem::{self, Settings};

pub const USAGE: &str = "usage: kantor sem run --model MODEL.json --data DATA [options] [--out FILE]...\n\
    \x20      kantor sem check --model MODEL.json --data DATA [--sheet S] [--range R] [--json]\n\
    \x20      kantor sem schema\n\
    \n\
    Covariance-based structural equation modeling (CB-SEM, as AMOS and\n\
    LISREL do): confirmatory factor analysis and structural models with\n\
    latent constructs, estimated by maximum likelihood. MODEL.json is the\n\
    PLS-SEM model format (docs/pls-json.md): constructs with their\n\
    indicators (reflective), paths, and \"covariances\" for correlated\n\
    errors ([\"x7\", \"x8\"]) or disturbances.\n\
    \n\
    \x20 run      estimate: unstandardized and standardized estimates with\n\
    \x20          S.E., C.R. and p, squared multiple correlations, effects,\n\
    \x20          fit (chi², CMIN/DF, GFI, AGFI, RMSEA with 90% CI and\n\
    \x20          PCLOSE, SRMR, RMR, CFI, TLI, NFI, IFI…), construct\n\
    \x20          reliability, AVE, Fornell-Larcker, HTMT, modification\n\
    \x20          indices, standardized residuals, normality (Mardia) and\n\
    \x20          Mahalanobis outliers. --out writes .docx (APA report),\n\
    \x20          .xlsx or .json; repeat for several.\n\
    \x20 check    check the model against the data (identification, missing\n\
    \x20          columns, sample size). Exit status 1 on errors.\n\
    \x20 schema   print the JSON Schema of model files\n\
    \n\
    Options:\n\
    \x20     --model FILE        the model (JSON)\n\
    \x20     --data FILE         .xlsx, .xls, .ods, .csv…: column names in the first row\n\
    \x20     --sheet S           the data's sheet (name or number from 1)\n\
    \x20     --range R           the cells to read (default: the used area)\n\
    \x20     --likelihood L      wishart (default, N - 1 as AMOS) or normal (N, as lavaan)\n\
    \x20     --unit-variance     set exogenous constructs' variances to 1 (default: first loading 1)\n\
    \x20     --bootstrap N       ML bootstrap samples (indirect effects; 2000 recommended)\n\
    \x20     --seed N            the bootstrap's seed (default 1)\n\
    \x20     --alpha A           significance level of the intervals (default 0.05)\n\
    \x20     --bollen-stine      Bollen-Stine bootstrap p of chi² (with --bootstrap)\n\
    \x20     --robust            Satorra-Bentler scaled chi² and robust S.E. (MLM)\n\
    \x20     --estimator E       ml (default), mlm, mlr (Yuan-Bentler, also with FIML) or\n\
    \x20                         wlsmv (ordinal answers: polychoric correlations)\n\
    \x20     --ordinal A,B|all   indicators with ordinal answers (WLSMV)\n\
    \x20     --means             estimate means and intercepts\n\
    \x20     --label P=L         label parameter P (\"F -> x1\", \"A <-> B\", \"x1\");\n\
    \x20                         one label = held equal, a number = fixed; repeatable\n\
    \x20     --group COLUMN      multigroup: configural, metric, scalar, strict and\n\
    \x20                         structural invariance\n\
    \x20     --groups A,B        the groups to compare (default all)\n\
    \x20     --compare FILE      a nested model (JSON) to test against: chi² difference,\n\
    \x20                         scaled (Satorra-Bentler 2001) with MLM or MLR\n\
    \x20     --mi-threshold M    list modification indices from M (default 4)\n\
    \x20     --missing M         listwise (default), mean (replacement) or fiml\n\
    \x20     --missing-value V   a number meaning missing, such as -99\n\
    \x20 -o, --out FILE          write results (.docx, .xlsx, .json); repeatable\n\
    \x20     --lang L            en (default) or id: the report's language\n\
    \x20     --title T           the report's title\n\
    \x20 -f, --force             overwrite existing output files\n\
    \x20     --json              print the summary (run) or findings (check) as JSON\n\
    \x20 -h, --help              show this help\n\
    \n\
    Settings in the model's \"sem\" object apply unless an option above is given.\n\
    Exit status: 0 on success, 1 when the work failed, 2 for usage errors.";

#[derive(Default)]
struct Opts {
    model: Option<String>,
    data: Option<String>,
    compare: Option<String>,
    sheet: Option<String>,
    range: Option<String>,
    settings: Settings,
    out: Vec<PathBuf>,
    lang: Option<String>,
    title: Option<String>,
    force: bool,
    json: bool,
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
            "--model" => o.model = Some(value(&mut it, a)?),
            "--data" => o.data = Some(value(&mut it, a)?),
            "--compare" => o.compare = Some(value(&mut it, a)?),
            "--sheet" => o.sheet = Some(value(&mut it, a)?),
            "--range" => o.range = Some(value(&mut it, a)?),
            "--likelihood" => {
                let v = value(&mut it, a)?;
                o.settings.likelihood = Some(
                    serde_json::from_value(json!(v))
                        .map_err(|_| format!("{a} {v}: wishart or normal"))?,
                );
            }
            "--missing" => {
                let v = value(&mut it, a)?;
                o.settings.missing = Some(
                    serde_json::from_value(json!(v))
                        .map_err(|_| format!("{a} {v}: listwise, mean or fiml"))?,
                );
            }
            "--estimator" => {
                let v = value(&mut it, a)?;
                o.settings.estimator = Some(
                    serde_json::from_value(json!(v.to_ascii_lowercase()))
                        .map_err(|_| format!("{a} {v}: ml, mlm, mlr or wlsmv"))?,
                );
            }
            "--ordinal" => {
                let v = value(&mut it, a)?;
                o.settings.ordinal = Some(if v.trim().eq_ignore_ascii_case("all") {
                    vec!["*".to_owned()]
                } else {
                    v.split(',').map(|g| g.trim().to_owned()).collect()
                });
            }
            "--means" => o.settings.means = Some(true),
            "--label" => {
                let v = value(&mut it, a)?;
                let (k, l) = v
                    .rsplit_once('=')
                    .ok_or_else(|| format!("{a} {v}: write PARAMETER=LABEL"))?;
                o.settings
                    .labels
                    .push((k.trim().to_owned(), l.trim().to_owned()));
            }
            "--unit-variance" => {
                o.settings.identification = Some(kantor_sem::Identification::UnitVariance);
            }
            "--bootstrap" | "--seed" | "--alpha" | "--missing-value" | "--mi-threshold" => {
                let v = value(&mut it, a)?;
                let bad = || format!("{a} {v}: give a number");
                match a {
                    "--bootstrap" => o.settings.bootstrap = Some(v.parse().map_err(|_| bad())?),
                    "--seed" => o.settings.seed = Some(v.parse().map_err(|_| bad())?),
                    "--alpha" => o.settings.alpha = Some(v.parse().map_err(|_| bad())?),
                    "--mi-threshold" => {
                        o.settings.mi_threshold = Some(v.parse().map_err(|_| bad())?)
                    }
                    _ => o.settings.missing_value = Some(v.parse().map_err(|_| bad())?),
                }
            }
            "--bollen-stine" => o.settings.bollen_stine = Some(true),
            "--robust" => o.settings.robust = Some(true),
            "--group" => o.settings.group = Some(value(&mut it, a)?),
            "--groups" => {
                let v = value(&mut it, a)?;
                o.settings.groups = Some(v.split(',').map(|g| g.trim().to_owned()).collect());
            }
            "-o" | "--out" | "--output" => o.out.push(PathBuf::from(value(&mut it, a)?)),
            "--lang" => o.lang = Some(value(&mut it, a)?),
            "--title" => o.title = Some(value(&mut it, a)?),
            "-f" | "--force" => o.force = true,
            "--json" => o.json = true,
            s => return Err(format!("unknown argument {s}")),
        }
    }
    Ok(o)
}

/// Run `kantor sem …`; returns the exit status.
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
            eprintln!("kantor sem: {msg}\n\n{USAGE}");
            return 2;
        }
    };
    if cmd == "schema" {
        print!("{}", super::pls::SCHEMA);
        return 0;
    }
    if !matches!(cmd, "run" | "check") {
        eprintln!("kantor sem: unknown command {cmd}\n\n{USAGE}");
        return 2;
    }
    let (Some(model), Some(data)) = (&opts.model, &opts.data) else {
        eprintln!("kantor sem {cmd}: give --model MODEL.json and --data FILE\n\n{USAGE}");
        return 2;
    };
    if let Some(l) = &opts.lang
        && !matches!(l.as_str(), "en" | "id" | "en-US" | "id-ID")
    {
        eprintln!("kantor sem: --lang {l}: en or id");
        return 2;
    }
    let result = if cmd == "run" {
        run(&opts, model, data)
    } else {
        check(&opts, model, data)
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("kantor sem {cmd}: {e:#}");
            1
        }
    }
}

fn load(
    opts: &Opts,
    model: &str,
    data: &str,
) -> Result<(
    kantor_sem::Model,
    kantor_sem::SemOptions,
    crate::agent::pls::Loaded,
)> {
    let model_path = std::path::absolute(model).with_context(|| model.to_owned())?;
    let mut model = crate::agent::pls::model_from(&json!(model_path), None)?;
    opts.settings.apply_labels(&mut model);
    let options = opts.settings.options(&model)?;
    let mut loaded = crate::agent::pls::read_data(
        Path::new(data),
        opts.sheet.as_deref(),
        opts.range.as_deref(),
    )?;
    sem::code_groups(&mut loaded, &options);
    Ok((model, options, loaded))
}

fn check(opts: &Opts, model: &str, data: &str) -> Result<i32> {
    let (model, options, loaded) = load(opts, model, data)?;
    let report = sem::check_json(&loaded, &model, &options);
    if opts.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "{data}: sheet {}, {} ({} rows)",
            loaded.sheet,
            loaded.range,
            loaded.data.rows()
        );
        for f in report["findings"].as_array().into_iter().flatten() {
            println!(
                "{}: {}",
                f["level"].as_str().unwrap_or_default(),
                f["message"].as_str().unwrap_or_default()
            );
        }
        if report["findings"].as_array().is_none_or(Vec::is_empty) {
            println!("no problems found");
        }
    }
    Ok(i32::from(report["errors"].as_u64().unwrap_or(0) > 0))
}

fn run(opts: &Opts, model: &str, data: &str) -> Result<i32> {
    for out in &opts.out {
        if out.exists() && !opts.force {
            bail!("{} exists (use -f to overwrite)", out.display());
        }
        let ext = out
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "docx" | "xlsx" | "json") {
            bail!("--out {}: give a .docx, .xlsx or .json file", out.display());
        }
    }
    let (model, options, loaded) = load(opts, model, data)?;
    let report = sem::check_json(&loaded, &model, &options);
    for f in report["findings"].as_array().into_iter().flatten() {
        if f["level"] != "info" {
            eprintln!(
                "kantor sem: {}: {}",
                f["level"].as_str().unwrap_or_default(),
                f["message"].as_str().unwrap_or_default()
            );
        }
    }
    if report["errors"].as_u64().unwrap_or(0) > 0 {
        bail!("the model doesn't fit the data (kantor sem check)");
    }
    if let Some(b) = &options.bootstrap {
        eprintln!(
            "kantor sem: bootstrapping {} samples on {} threads…",
            b.samples,
            std::thread::available_parallelism().map_or(1, |n| n.get())
        );
    }
    let started = std::time::Instant::now();
    let mut r =
        kantor_sem::estimate(&loaded.data, &model, &options).map_err(|e| anyhow::anyhow!("{e}"))?;
    if let Some(path) = &opts.compare {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
        let other: kantor_sem::Model =
            serde_json::from_str(&text).with_context(|| format!("{path}: not a model"))?;
        let stem = |p: &str| {
            Path::new(p)
                .file_stem()
                .map_or_else(|| p.to_owned(), |s| s.to_string_lossy().into_owned())
        };
        let names = (
            sem::model_name(&model, &stem(opts.model.as_deref().unwrap_or("model"))),
            sem::model_name(&other, &stem(path)),
        );
        sem::compare_with(&mut r, &loaded.data, &other, &options, (&names.0, &names.1))?;
    }
    let words = Words {
        id: opts.lang.as_deref().is_some_and(|l| l.starts_with("id")),
    };
    for out in &opts.out {
        sem::write_output(&r, out, &words, opts.title.as_deref())?;
        eprintln!("kantor sem: wrote {}", out.display());
    }
    if opts.json {
        let mut v = sem::summary(&r);
        v["data"] = json!({"file": data, "sheet": loaded.sheet, "range": loaded.range});
        println!("{}", serde_json::to_string_pretty(&v)?);
    } else {
        print!("{}", text_summary(&r));
        eprintln!("kantor sem: {:.2} s", started.elapsed().as_secs_f64());
    }
    Ok(0)
}

fn f3(x: f64) -> String {
    if x.is_finite() {
        format!("{x:.3}")
    } else {
        "–".to_owned()
    }
}

/// AMOS-like text tables for the terminal.
fn text_summary(r: &SemResults) -> String {
    let mut s = String::new();
    let lik = match (r.estimator.as_str(), r.likelihood) {
        ("WLSMV", _) => "WLSMV (ordinal: polychoric correlations, DWLS)".to_owned(),
        (e, Likelihood::Wishart) => format!("{e} (Wishart, N - 1)"),
        (e, Likelihood::Normal) => format!("{e} (normal, N)"),
    };
    let lik = match r.missing {
        kantor_sem::Missing::Fiml => format!(
            "{lik}, FIML ({} cases with missing answers)",
            r.missing_cases
        ),
        _ => lik,
    };
    s += &format!(
        "{lik}, N = {}, {} iterations{}\n\n",
        r.n,
        r.iterations,
        if r.converged {
            ""
        } else {
            " (did not converge)"
        }
    );
    let f = &r.fit;
    s += &format!(
        "Chi-square = {} (df = {}, p = {}), CMIN/DF = {}\n",
        f3(f.chi2),
        f.df,
        f3(f.p),
        f3(f.cmin_df)
    );
    s += &format!(
        "GFI {}  AGFI {}  RMSEA {} [{}, {}] PCLOSE {}  SRMR {}  RMR {}\nCFI {}  TLI {}  NFI {}  IFI {}\n",
        f3(f.gfi),
        f3(f.agfi),
        f3(f.rmsea),
        f3(f.rmsea_lo90),
        f3(f.rmsea_hi90),
        f3(f.pclose),
        f3(f.srmr),
        f3(f.rmr),
        f3(f.cfi),
        f3(f.tli),
        f3(f.nfi),
        f3(f.ifi)
    );
    if let Some(rb) = &f.robust {
        let name = match rb.method.as_str() {
            "yuan_bentler" => "Yuan-Bentler",
            "scaled_shifted" => "Scaled-shifted (WLSMV)",
            _ => "Satorra-Bentler",
        };
        s += &format!(
            "{name} chi-square = {} (scaling {}, p = {}), CFI {}  TLI {}  RMSEA {}\n",
            f3(rb.chi2),
            f3(rb.scaling),
            f3(rb.p),
            f3(rb.cfi),
            f3(rb.tli),
            f3(rb.rmsea)
        );
    }
    s += "\nRegression weights                    Estimate  S.E.    C.R.     P      Std.\n";
    for e in r.estimates.iter().filter(|e| e.kind.is_weight()) {
        let p = if !e.free {
            String::new()
        } else if e.p < 0.001 {
            "***".to_owned()
        } else {
            f3(e.p)
        };
        s += &format!(
            "{:<37} {:<9} {:<7} {:<8} {:<6} {}\n",
            format!("{} <--- {}", e.to, e.from),
            f3(e.estimate),
            if e.free { f3(e.se) } else { String::new() },
            if e.free { f3(e.cr) } else { String::new() },
            p,
            f3(e.std)
        );
    }
    s += "\nConstruct         CR      AVE     MSV\n";
    for c in &r.validity.constructs {
        s += &format!(
            "{:<17} {:<7} {:<7} {}\n",
            c.name,
            f3(c.cr),
            f3(c.ave),
            f3(c.msv)
        );
    }
    let smc: Vec<String> = r
        .smc
        .iter()
        .filter(|x| x.construct)
        .map(|x| format!("{} {}", x.name, f3(x.value)))
        .collect();
    if !smc.is_empty() {
        s += &format!("\nR²: {}\n", smc.join(", "));
    }
    for e in &r.indirect {
        s += &format!(
            "Indirect {} -> {}: {} (std {}){}\n",
            e.from,
            e.to,
            f3(e.estimate),
            f3(e.std),
            e.boot_std.as_ref().map_or_else(String::new, |b| format!(
                ", BC 95% CI [{}, {}], p {}",
                f3(b.bc_lo),
                f3(b.bc_hi),
                f3(b.bc_p)
            ))
        );
    }
    if !r.modification.is_empty() {
        s += "\nModification indices (M.I. ≥ threshold)\n";
        for m in r.modification.iter().take(10) {
            let what = match m.kind {
                ParamKind::Loading | ParamKind::Path | ParamKind::HigherLoading => {
                    format!("{} <--- {}", m.to, m.from)
                }
                ParamKind::ErrorCovariance => format!(
                    "{} <--> {}",
                    r.error_label(&m.from).unwrap_or(&m.from),
                    r.error_label(&m.to).unwrap_or(&m.to)
                ),
                _ => format!("{} <--> {}", m.from, m.to),
            };
            s += &format!("{what:<37} {:<9} {}\n", f3(m.mi), f3(m.epc));
        }
    }
    s += &format!(
        "\nMultivariate kurtosis {} (c.r. {})\n",
        f3(r.normality.multivariate_kurtosis),
        f3(r.normality.multivariate_cr)
    );
    if let Some(mg) = &r.multigroup {
        s += &format!("\nInvariance across {}\n", mg.column);
        if let Some(rb) = mg.steps.iter().find_map(|s| s.robust.as_ref()) {
            s += if rb.test == "satorra_2000" {
                "(scaled-shifted chi², robust CFI and RMSEA; Δchi² scaled-shifted as Satorra 2000; metric = equal loadings and thresholds)\n"
            } else {
                "(scaled chi², robust CFI and RMSEA; Δchi² scaled as Satorra-Bentler 2001)\n"
            };
        }
        for st in &mg.steps {
            let sh = mg.shown(st);
            s += &format!(
                "{:<11} chi² {} df {} CFI {} RMSEA {}  Δchi² {} Δdf {} p {} (vs {})\n",
                st.model,
                f3(sh.chi2),
                st.df,
                f3(sh.cfi),
                f3(sh.rmsea),
                f3(sh.delta_chi2),
                st.delta_df,
                f3(sh.delta_p),
                if st.against.is_empty() {
                    "-"
                } else {
                    st.against.as_str()
                }
            );
        }
        for g in mg.groups.iter().skip(1) {
            for e in &g.latent_means {
                s += &format!(
                    "mean of {} in {}: {} (S.E. {}, p {})\n",
                    e.from,
                    g.name,
                    f3(e.estimate),
                    f3(e.se),
                    f3(e.p)
                );
            }
        }
    }
    if let Some(t) = &r.nested {
        s += &format!(
            "\nNested models: {} (chi² {}, df {}) vs {} (chi² {}, df {}): Δchi² {} Δdf {} p {} ({})\n",
            t.model,
            f3(t.chi2),
            t.df,
            t.other,
            f3(t.other_chi2),
            t.other_df,
            f3(t.delta_chi2),
            t.delta_df,
            f3(t.p),
            t.test.replace('_', " ")
        );
    }
    for w in &r.warnings {
        s += &format!("warning: {w}\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn options_parse() {
        let args: Vec<OsString> = [
            "--model",
            "m.json",
            "--data",
            "d.csv",
            "--likelihood",
            "normal",
            "--bootstrap",
            "500",
            "--seed",
            "9",
            "--robust",
            "--group",
            "G",
            "--out",
            "r.docx",
            "--missing",
            "fiml",
            "--estimator",
            "MLR",
            "--means",
            "--label",
            "A -> a2=b",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let o = parse(&args).unwrap();
        assert_eq!(o.out.len(), 1);
        let m: kantor_sem::Model = serde_json::from_value(json!({
            "constructs": [{"name": "A", "indicators": ["a1", "a2", "a3"]}],
        }))
        .unwrap();
        let opts = o.settings.options(&m).unwrap();
        assert_eq!(opts.likelihood, Likelihood::Normal);
        assert_eq!(opts.bootstrap.unwrap().seed, 9);
        assert!(opts.robust);
        assert_eq!(opts.group.as_deref(), Some("G"));
        assert_eq!(opts.missing, kantor_sem::Missing::Fiml);
        assert_eq!(opts.estimator, kantor_sem::SemEstimator::Mlr);
        assert!(opts.means);
        assert_eq!(o.settings.labels, [("A -> a2".to_owned(), "b".to_owned())]);
        assert!(parse(&[OsString::from("--likelihood"), OsString::from("x")]).is_err());
    }
}
