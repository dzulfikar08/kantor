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
       kantor qual read PROJECT.kqual --transcript NAME [--lines 10-40] [--json]
       kantor qual code PROJECT.kqual --transcript NAME --text \"QUOTE\" --code CODE [--parent THEME]
       kantor qual code PROJECT.kqual --transcript NAME --region PAGE,X,Y,W,H --code CODE
       kantor qual search PROJECT.kqual --text \"WORDS\" [--whole-word] [--transcript NAME]
                         [--code CODE [--spread hit|sentence|paragraph]] [--json]
       kantor qual describe PROJECT.kqual --code CODE --description TEXT
       kantor qual list PROJECT.kqual [--filter F] [--json]
       kantor qual segments PROJECT.kqual --code CODE [--no-sub] [--filter F] [--lang id|en] [--json]
       kantor qual matrix PROJECT.kqual [--by case|transcript|cooccurrence] [--filter F] [--json]
       kantor qual words PROJECT.kqual [--code CODE] [--top N] [--filter F] [--json]
       kantor qual merge PROJECT.kqual OTHER.kqual|OTHER.qdpx [--as NAME]
       kantor qual agreement PROJECT.kqual [--coders A,B] [--json]
       kantor qual suggest PROJECT.kqual --transcript NAME --text \"QUOTE\" --code CODE [--reason TEXT]
       kantor qual suggestions|accept|reject PROJECT.kqual [--ids 3,5]
       kantor qual export PROJECT.kqual -o OUT.docx|OUT.xlsx|OUT.qdpx [--filter F] [--lang id|en]
                         [--quotes N] [-f]
       kantor qual link PROJECT.kqual [--from ITEM --to ITEM [--as RELATION] [--description NOTE]]
                         [--ids 4,7 (remove)]
       kantor qual memo PROJECT.kqual --text TEXT [--to ITEM] [--as TITLE] [--items ITEM,ITEM]
       kantor qual set PROJECT.kqual [--as NAME --items ITEM,ITEM]
       kantor qual map PROJECT.kqual [--as NAME [--items ITEM,ITEM] [-o MAP.svg|MAP.png]]
       kantor qual import PROJECT.kqual RECORDING.m4a --transcript NAME

import: transcripts (.docx, .odt, .rtf, .txt, .pdf) and pictures (.png, .jpg) are read,
never written; a PDF's text is coded as text (cited by page), areas of its pages and of
pictures as regions (--region: page from 1, then x, y, width, height as fractions of the
page from its top left); --speakers
makes each speaker label (\"Informan 2:\") of an FGD a case; --survey reads the open-ended
answers of a Google Forms / Microsoft Forms export (.xlsx, .csv) as one transcript per
question and one case per respondent.
export: .docx is the thematic analysis report for Chapter 4 (themes, codes, descriptions,
quotes with participant and line), .xlsx the codebook, matrices and segments, .qdpx a
REFI-QDA project for NVivo, ATLAS.ti and MAXQDA. --lang defaults to id.
--filter: whose coding and which cases count, conditions separated by \";\":
\"coder = Ani|Budi; gender = P; semester >= 8\" (=, !=, <, <=, >, >=, ~ contains).
search: every place the words are (any case, a phrase across line breaks); with --code
each hit is coded (--spread: the hit, its sentence or its paragraph).
suggest: a code suggestion the user accepts or rejects in Kantor (accept/reject without
--ids: all).
ITEM: code:Theme/Code, segment:ID, case:NAME, memo:ID (or its title), transcript:NAME; a bare
name is a code, else a case, else a transcript.
link: a relation between two items (\"contradicts\", \"is cause of\"…; none: see also) with a
note. memo: a memo on an item (none: the project) linked to --items. set: a named group of
transcripts and cases (filter with \"set = NAME\"). map: a concept map; --items puts each item
and the items related to it on it; -o writes it as SVG or PNG.
A recording (.mp3, .m4a, .wav, .mp4…) imported with --transcript is opened at a timestamp's
time from Kantor (in VLC, mpv or IINA when installed).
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
            "--whole-word" => v["whole_word"] = json!(true),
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
            | "--lang" | "--coders" | "--as" | "--description" | "--filter" | "--spread"
            | "--region" | "--ids" | "--reason" | "--lines" | "--from" | "--to" | "--items" => {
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
    if verb == "suggest" {
        let mut one = json!({});
        for k in ["transcript", "text", "code", "reason"] {
            if let Some(x) = v.get(k).cloned() {
                one[k] = x;
            }
        }
        v["suggestions"] = json!([one]);
    }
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
        "read",
        "code",
        "search",
        "describe",
        "list",
        "segments",
        "matrix",
        "words",
        "merge",
        "agreement",
        "suggest",
        "suggestions",
        "accept",
        "reject",
        "export",
        "link",
        "memo",
        "set",
        "map",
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
        "link" => out["links"]
            .as_array()
            .map(|v| {
                v.iter()
                    .map(|l| {
                        format!(
                            "{:>4}  {} —{}→ {}{}\n",
                            l["id"],
                            l["from"].as_str().unwrap_or(""),
                            l["relation"].as_str().unwrap_or(""),
                            l["to"].as_str().unwrap_or(""),
                            l["note"]
                                .as_str()
                                .filter(|n| !n.is_empty())
                                .map(|n| format!("  ({n})"))
                                .unwrap_or_default()
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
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
        "read" => out["lines"]
            .as_array()
            .map(|v| {
                v.iter()
                    .map(|l| format!("{:>5}  {}\n", l[0], l[1].as_str().unwrap_or("")))
                    .collect()
            })
            .unwrap_or_default(),
        "search" => {
            let mut s: String = out["list"]
                .as_array()
                .map(|v| {
                    v.iter()
                        .map(|h| {
                            format!(
                                "{} {}: {}[{}]{}\n",
                                h["transcript"].as_str().unwrap_or(""),
                                h["line"],
                                h["before"].as_str().unwrap_or(""),
                                h["found"].as_str().unwrap_or(""),
                                h["after"].as_str().unwrap_or("")
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            s.push_str(&format!("{} hits", out["hits"]));
            if let Some(n) = out["coded"].as_u64() {
                s.push_str(&format!(", {n} coded"));
            }
            s.push('\n');
            s
        }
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
                        let n =
                            |k: &str| a[k].as_f64().map_or("–".to_owned(), |k| format!("{k:.3}"));
                        let seg = a["segment_agreement"]
                            .as_f64()
                            .map_or("–".to_owned(), |k| format!("{:.1}%", k * 100.0));
                        format!(
                            "{name}: agreement {:.1}%, kappa {}, alpha {}, segments {seg}\n",
                            a["agreement"].as_f64().unwrap_or(0.0) * 100.0,
                            n("kappa"),
                            n("alpha"),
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
        let (v, _) = parse(
            "suggest",
            &os(&[
                "/p.kqual",
                "--transcript",
                "I1",
                "--text",
                "x",
                "--code",
                "K",
            ]),
        )
        .unwrap();
        assert_eq!(v["suggestions"][0]["code"], "K");
        let (v, _) = parse("search", &os(&["/p.kqual", "--text", "x", "--whole-word"])).unwrap();
        assert_eq!(v["whole_word"], true);
        assert!(parse("list", &os(&[])).is_err());
        let (v, _) = parse(
            "link",
            &os(&[
                "/p.kqual",
                "--from",
                "code:A",
                "--to",
                "case:B",
                "--as",
                "contradicts",
            ]),
        )
        .unwrap();
        assert_eq!(
            (v["from"].as_str(), v["to"].as_str()),
            (Some("code:A"), Some("case:B"))
        );
    }
}
