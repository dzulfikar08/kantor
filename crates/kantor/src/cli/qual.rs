//! `kantor qual`: qualitative coding projects (`.kqual`) from the command
//! line, through the same code as the MCP tool `qual_run`
//! ([`crate::agent::qual`]).

use std::ffi::OsString;

use serde_json::{Value, json};

use crate::agent::qual::run_tool;

pub const USAGE: &str = "\
kantor qual: qualitative coding projects (.kqual) of interview, FGD and
open questionnaire transcripts (docs/decisions/0016-qualitative-coding.md).

usage: kantor qual new PROJECT.kqual [--name NAME] [--coder NAME]
       kantor qual import PROJECT.kqual FILE... [--speakers] [--survey] [--lang id|en]
       kantor qual code PROJECT.kqual --transcript NAME --text \"QUOTE\" --code CODE [--parent THEME]
       kantor qual describe PROJECT.kqual --code CODE --description TEXT
       kantor qual list PROJECT.kqual [--json]
       kantor qual segments PROJECT.kqual --code CODE [--no-sub] [--lang id|en] [--json]
       kantor qual matrix PROJECT.kqual [--by case|transcript|cooccurrence] [--json]
       kantor qual words PROJECT.kqual [--code CODE] [--top N] [--json]
       kantor qual merge PROJECT.kqual OTHER.kqual|OTHER.qdpx [--as NAME]
       kantor qual agreement PROJECT.kqual [--coders A,B] [--json]
       kantor qual export PROJECT.kqual -o OUT.docx|OUT.xlsx|OUT.qdpx [--lang id|en] [--quotes N] [-f]

import: transcripts (.docx, .odt, .rtf, .txt) are read, never written; --speakers
makes each speaker label (\"Informan 2:\") of an FGD a case; --survey reads the open-ended
answers of a Google Forms / Microsoft Forms export (.xlsx, .csv) as one transcript per
question and one case per respondent.
export: .docx is the thematic analysis report for Chapter 4 (themes, codes, descriptions,
quotes with participant and line), .xlsx the codebook, matrices and segments, .qdpx a
REFI-QDA project for NVivo, ATLAS.ti and MAXQDA. --lang defaults to id.
Exit status: 0 ok, 1 failure, 2 usage error.";

fn abs(s: &str) -> String {
    std::path::absolute(s).map_or_else(|_| s.to_owned(), |p| p.display().to_string())
}

fn parse(verb: &str, args: &[OsString]) -> Result<(Value, bool), String> {
    let mut v = json!({"action": verb});
    let mut json_out = false;
    let mut files: Vec<String> = Vec::new();
    let mut it = args.iter();
    let value = |it: &mut std::slice::Iter<OsString>, flag: &str| -> Result<String, String> {
        it.next()
            .map(|v| v.to_string_lossy().into_owned())
            .ok_or_else(|| format!("{flag} needs a value"))
    };
    while let Some(a) = it.next() {
        let a = a.to_str().ok_or("arguments must be valid UTF-8")?;
        match a {
            "--json" => json_out = true,
            "--speakers" => v["speakers"] = json!(true),
            "--survey" => v["survey"] = json!(true),
            "--no-sub" => v["sub_codes"] = json!(false),
            "-f" | "--force" => v["overwrite"] = json!(true),
            "-o" | "--out" | "--output" => v["output"] = json!(abs(&value(&mut it, a)?)),
            "--top" | "--quotes" => {
                let s = value(&mut it, a)?;
                let n: u64 = s.parse().map_err(|_| format!("{a} {s}: give a number"))?;
                v[&a[2..]] = json!(n);
            }
            "--name" | "--coder" | "--transcript" | "--text" | "--code" | "--parent" | "--by"
            | "--lang" | "--coders" | "--as" | "--description" => {
                let s = value(&mut it, a)?;
                v[&a[2..]] = json!(s);
            }
            s if !s.starts_with('-') => files.push(s.to_owned()),
            s => return Err(format!("unknown argument {s}")),
        }
    }
    let mut files = files.into_iter();
    let project = files.next().ok_or("give the project file (.kqual)")?;
    v["project"] = json!(abs(&project));
    let rest: Vec<String> = files.map(|f| abs(&f)).collect();
    match verb {
        "import" if rest.is_empty() => return Err("give the transcripts to import".into()),
        "import" => v["files"] = json!(rest),
        "merge" => match rest.as_slice() {
            [other] => v["other"] = json!(other),
            _ => return Err("give the other coder's project".into()),
        },
        _ if !rest.is_empty() => return Err(format!("unexpected {}", rest.join(" "))),
        _ => {}
    }
    Ok((v, json_out))
}

/// Run `kantor qual …`; returns the exit status.
pub fn main(args: &[OsString]) -> i32 {
    let Some(verb) = args.first().and_then(|a| a.to_str()) else {
        eprintln!("{USAGE}");
        return 2;
    };
    if matches!(verb, "-h" | "--help" | "help") || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return 0;
    }
    let known = [
        "new",
        "import",
        "code",
        "describe",
        "list",
        "segments",
        "matrix",
        "words",
        "merge",
        "agreement",
        "export",
    ];
    if !known.contains(&verb) {
        eprintln!("kantor qual: unknown command {verb}\n\n{USAGE}");
        return 2;
    }
    let (v, json_out) = match parse(verb, &args[1..]) {
        Ok(x) => x,
        Err(msg) => {
            eprintln!("kantor qual {verb}: {msg}\n\n{USAGE}");
            return 2;
        }
    };
    match run_tool(&v) {
        Ok(out) => {
            print!("{}", render(verb, &out, json_out));
            0
        }
        Err(e) => {
            eprintln!("kantor qual {verb}: {e:#}");
            1
        }
    }
}

/// Text for people (or JSON with --json).
fn render(verb: &str, out: &Value, json_out: bool) -> String {
    if json_out {
        return format!(
            "{}\n",
            serde_json::to_string_pretty(out).unwrap_or_default()
        );
    }
    match verb {
        "list" | "matrix" => out["text"].as_str().unwrap_or("").to_owned(),
        "segments" => out["segments"]
            .as_array()
            .map(|v| {
                v.iter()
                    .map(|q| {
                        format!(
                            "[{}] “{}” {}\n",
                            q["code"].as_str().unwrap_or(""),
                            q["text"].as_str().unwrap_or(""),
                            q["cite"].as_str().unwrap_or("")
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
        "words" => out["words"]
            .as_array()
            .map(|v| {
                v.iter()
                    .map(|w| format!("{:>5}  {}\n", w[1], w[0].as_str().unwrap_or("")))
                    .collect()
            })
            .unwrap_or_default(),
        "agreement" => out["codes"]
            .as_array()
            .map(|v| {
                v.iter()
                    .map(|a| {
                        let name = a["name"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("All codes");
                        let kappa = a["kappa"]
                            .as_f64()
                            .map_or("–".to_owned(), |k| format!("{k:.3}"));
                        format!(
                            "{name}: agreement {:.1}%, kappa {kappa}\n",
                            a["agreement"].as_f64().unwrap_or(0.0) * 100.0
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => format!(
            "{}\n",
            serde_json::to_string_pretty(out).unwrap_or_default()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn arguments() {
        let os = |v: &[&str]| v.iter().map(OsString::from).collect::<Vec<_>>();
        let (v, j) = parse(
            "import",
            &os(&["/p.kqual", "/a.docx", "--speakers", "--json"]),
        )
        .unwrap();
        assert!(j);
        assert_eq!(v["files"][0], abs("/a.docx"));
        assert_eq!(v["speakers"], true);
        let (v, _) = parse(
            "export",
            &os(&["/p.kqual", "-o", "/r.docx", "--quotes", "2"]),
        )
        .unwrap();
        assert_eq!(v["output"], abs("/r.docx"));
        assert_eq!(v["quotes"], 2);
        assert!(parse("merge", &os(&["/p.kqual"])).is_err());
        assert!(parse("list", &os(&[])).is_err());
    }
}
