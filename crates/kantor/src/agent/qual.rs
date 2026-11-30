//! Qualitative coding projects on files (`.kqual`, see
//! docs/decisions/0016-qualitative-coding.md): make one, import
//! transcripts, code text, list the codebook, retrieve segments, the
//! matrices and word frequencies, merge a second coder's copy, agreement,
//! and the exports (the Bab 4 report, the workbook, REFI-QDA). Shared by
//! `kantor qual` and the MCP tool `qual_run`.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use qual_engine::{By, Lang, Matrix, Project, ReportOptions};
use serde_json::{Value, json};

use super::{opt_bool, opt_str, path_arg, req_str};

/// The report/table language.
fn lang(args: &Value) -> Result<Lang> {
    match opt_str(args, "lang")?.map(str::trim) {
        None | Some("") | Some("id") => Ok(Lang::Id),
        Some("en") => Ok(Lang::En),
        Some(other) => bail!("lang {other}: give id or en"),
    }
}

fn coder(args: &Value) -> Result<String> {
    Ok(opt_str(args, "coder")?
        .map(str::to_owned)
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_else(|| "Coder 1".to_owned()))
}

fn load(path: &Path, args: &Value) -> Result<Project> {
    qual_engine::load(path, &coder(args)?)
}

/// Write `bytes` to `out` unless it exists (`overwrite`).
fn check_out(out: &Path, args: &Value) -> Result<()> {
    if out.exists() && opt_bool(args, "overwrite")? != Some(true) {
        bail!("{} exists (set overwrite)", out.display());
    }
    Ok(())
}

pub fn write_docx_for_ui(doc: &Value, path: &Path) -> Result<()> {
    let built = super::docs_author::build(doc, None)?;
    crate::cli::slides::write_file(path, &built.bytes)
}

pub fn write_xlsx_for_ui(book: &Value, path: &Path) -> Result<()> {
    let wb = super::sheets_author::build(book, None)?;
    crate::cli::slides::write_file(path, &super::sheets_author::to_bytes(&wb)?)
}

/// A questionnaire export as a grid, for the view.
pub fn read_grid_for_ui(path: &Path) -> Result<Vec<Vec<kantor_stats::Cell>>> {
    sheets_ui::stats::survey::read_file(path)
}

fn matrix_json(m: &Matrix) -> Value {
    json!({
        "rows": m.rows,
        "depth": m.depth,
        "columns": m.cols,
        "cells": m.cells,
    })
}

/// The matrix as text: a row per code, indented, a column per case.
pub fn matrix_text(m: &Matrix) -> String {
    let mut s = String::new();
    let w = m
        .rows
        .iter()
        .zip(&m.depth)
        .map(|(r, d)| r.chars().count() + 2 * d)
        .max()
        .unwrap_or(4)
        .max(4);
    s.push_str(&format!("{:w$}", ""));
    for c in &m.cols {
        s.push_str(&format!("  {c}"));
    }
    s.push('\n');
    for (r, name) in m.rows.iter().enumerate() {
        let label = format!("{}{}", "  ".repeat(m.depth[r]), name);
        s.push_str(&format!("{label:w$}"));
        for (c, v) in m.cells[r].iter().enumerate() {
            let cw = m.cols[c].chars().count();
            s.push_str(&format!("  {v:>cw$}"));
        }
        s.push('\n');
    }
    s
}

/// The codebook as text: the tree with counts and descriptions.
pub fn codebook_text(p: &Project) -> String {
    let mut s = String::new();
    for (c, depth) in p.tree() {
        let Some(code) = p.code(c) else { continue };
        let n = p.code_counts(c);
        s.push_str(&format!(
            "{}{}  (segments: {}, cases: {})\n",
            "  ".repeat(depth),
            code.name,
            n.segments,
            n.cases
        ));
        if !code.description.is_empty() {
            s.push_str(&format!("{}  {}\n", "  ".repeat(depth), code.description));
        }
    }
    s
}

fn code_id(p: &Project, name: &str) -> Result<u32> {
    p.find_code(name).with_context(|| {
        format!(
            "no code \"{name}\" (codes: {})",
            p.codes
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })
}

fn save(p: &Project, path: &Path) -> Result<()> {
    qual_engine::save(p, path)
}

/// The MCP tool `qual_run` (and the CLI's verbs).
pub fn run_tool(args: &Value) -> Result<Value> {
    let action = req_str(args, "action")?;
    let project = path_arg(req_str(args, "project")?)?;
    match action {
        "new" => {
            check_out(&project, args)?;
            let name = opt_str(args, "name")?
                .map(str::to_owned)
                .or_else(|| {
                    project
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| "Project".to_owned());
            let p = Project::new(&name, &coder(args)?);
            save(&p, &project)?;
            Ok(json!({"project": project.display().to_string(), "name": name}))
        }
        "import" => {
            let mut p = load(&project, args)?;
            let files: Vec<PathBuf> = match args.get("files") {
                Some(Value::Array(v)) => v
                    .iter()
                    .map(|f| f.as_str().context("`files` are paths").and_then(path_arg))
                    .collect::<Result<_>>()?,
                Some(Value::String(f)) => vec![path_arg(f)?],
                _ => bail!("`files` (transcripts or a questionnaire export) is required"),
            };
            let survey = opt_bool(args, "survey")? == Some(true);
            let speakers = opt_bool(args, "speakers")? == Some(true);
            let mut added = Vec::new();
            for f in &files {
                if survey {
                    let grid = sheets_ui::stats::survey::read_file(f)?;
                    for id in p.import_survey(&grid, lang(args)?)? {
                        added.push(p.source(id).map(|s| s.name.clone()).unwrap_or_default());
                    }
                } else {
                    let id = p.import_file(f, speakers)?;
                    added.push(p.source(id).map(|s| s.name.clone()).unwrap_or_default());
                }
            }
            save(&p, &project)?;
            Ok(
                json!({"added": added, "cases": p.cases.iter().map(|c| c.name.clone()).collect::<Vec<_>>()}),
            )
        }
        "code" => {
            let mut p = load(&project, args)?;
            let source = req_str(args, "transcript")?;
            let src = p
                .find_source(source)
                .with_context(|| format!("no transcript \"{source}\""))?;
            let text = req_str(args, "text")?;
            let name = req_str(args, "code")?;
            let code = match p.find_code(name) {
                Some(c) => c,
                None => {
                    let parent = match opt_str(args, "parent")? {
                        Some(par) => Some(match p.find_code(par) {
                            Some(c) => c,
                            None => p.add_code(par, None)?,
                        }),
                        None => None,
                    };
                    p.add_code(name, parent)?
                }
            };
            let body = p.source(src).map(|s| s.text.clone()).unwrap_or_default();
            let at = body
                .find(text)
                .with_context(|| format!("\"{text}\" isn't in {source} (quote it exactly)"))?;
            let seg = p.apply_code(src, at..at + text.len(), code)?;
            save(&p, &project)?;
            let q = p.quote(p.segment(seg).context("segment")?);
            Ok(json!({"segment": seg, "line": q.line, "case": q.case_name}))
        }
        "describe" => {
            let mut p = load(&project, args)?;
            let code = code_id(&p, req_str(args, "code")?)?;
            p.set_code_description(code, req_str(args, "description")?)?;
            save(&p, &project)?;
            Ok(json!({"code": p.path(code).join(" / ")}))
        }
        "list" => {
            let p = load(&project, args)?;
            let codes: Vec<Value> = p
                .tree()
                .into_iter()
                .filter_map(|(c, depth)| {
                    let code = p.code(c)?;
                    let n = p.code_counts(c);
                    Some(json!({
                        "code": code.name, "path": p.path(c).join(" / "), "depth": depth,
                        "description": code.description, "segments": n.segments,
                        "transcripts": n.sources, "cases": n.cases,
                    }))
                })
                .collect();
            let sources: Vec<Value> = p
                .sources
                .iter()
                .map(|s| {
                    json!({
                        "name": s.name, "lines": s.text.lines().count(),
                        "segments": p.segments.iter().filter(|x| x.source == s.id).count(),
                        "coverage": (p.coverage(s.id) * 1000.0).round() / 10.0,
                    })
                })
                .collect();
            Ok(json!({
                "name": p.name, "codes": codes, "transcripts": sources,
                "cases": p.cases.iter().map(|c| json!({"name": c.name, "attributes": c.attrs})).collect::<Vec<_>>(),
                "coders": p.coders.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
                "text": codebook_text(&p),
            }))
        }
        "segments" => {
            let p = load(&project, args)?;
            let code = code_id(&p, req_str(args, "code")?)?;
            let sub = opt_bool(args, "sub_codes")? != Some(false);
            let l = lang(args)?;
            let quotes: Vec<Value> = p
                .retrieve(code, sub)
                .iter()
                .map(|q| {
                    json!({
                        "code": q.code_name, "transcript": q.source_name, "case": q.case_name,
                        "line": q.line, "text": q.text, "coder": q.coder,
                        "cite": qual_engine::report::citation(q, l),
                    })
                })
                .collect();
            Ok(json!({"segments": quotes}))
        }
        "matrix" => {
            let p = load(&project, args)?;
            let m = match opt_str(args, "by")?.unwrap_or("case") {
                "case" | "cases" => p.code_matrix(By::Case, None),
                "transcript" | "source" | "transcripts" => p.code_matrix(By::Source, None),
                "cooccurrence" | "co-occurrence" => p.cooccurrence(None),
                other => bail!("by {other}: give case, transcript or cooccurrence"),
            };
            let mut v = matrix_json(&m);
            v["text"] = json!(matrix_text(&m));
            Ok(v)
        }
        "words" => {
            let p = load(&project, args)?;
            let code = match opt_str(args, "code")? {
                Some(c) => Some(code_id(&p, c)?),
                None => None,
            };
            let top = super::opt_count(args, "top", 1)?.unwrap_or(30) as usize;
            let words: Vec<Value> = p
                .word_frequencies(code, top)
                .into_iter()
                .map(|(w, n)| json!([w, n]))
                .collect();
            Ok(json!({"words": words}))
        }
        "merge" => {
            let mut p = load(&project, args)?;
            let other_path = path_arg(req_str(args, "other")?)?;
            let other = qual_engine::load(&other_path, "Coder 2")?;
            let m = p.merge_from(&other, opt_str(args, "as")?)?;
            save(&p, &project)?;
            Ok(serde_json::to_value(m)?)
        }
        "agreement" => {
            let p = load(&project, args)?;
            let names: Vec<String> = match args.get("coders") {
                Some(Value::Array(v)) => v
                    .iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect(),
                Some(Value::String(s)) => s.split(',').map(|x| x.trim().to_owned()).collect(),
                _ => p.coders.iter().take(2).map(|c| c.name.clone()).collect(),
            };
            let id = |n: &str| {
                p.coders
                    .iter()
                    .find(|c| qual_engine::model::fold(&c.name) == qual_engine::model::fold(n))
                    .map(|c| c.id)
                    .with_context(|| format!("no coder \"{n}\""))
            };
            if names.len() != 2 {
                bail!("give two coders");
            }
            let (a, b) = (id(&names[0])?, id(&names[1])?);
            Ok(json!({"coders": names, "codes": p.agreement(a, b)}))
        }
        "export" => {
            let p = load(&project, args)?;
            let out = path_arg(req_str(args, "output")?)?;
            check_out(&out, args)?;
            let ext = out
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let l = lang(args)?;
            match ext.as_str() {
                "docx" => {
                    let quotes = super::opt_count(args, "quotes", 1)?.unwrap_or(3) as usize;
                    let doc = qual_engine::report::report_doc(
                        &p,
                        &ReportOptions {
                            lang: l,
                            quotes,
                            ..ReportOptions::default()
                        },
                    );
                    write_docx_for_ui(&doc, &out)?;
                }
                "xlsx" => write_xlsx_for_ui(&qual_engine::report::workbook(&p, l), &out)?,
                "qdpx" => crate::cli::slides::write_file(&out, &qual_engine::qdpx::export(&p)?)?,
                _ => bail!(
                    "export to .docx (report), .xlsx (codebook and matrices) or .qdpx (REFI-QDA)"
                ),
            }
            Ok(json!({"path": out.display().to_string()}))
        }
        other => bail!(
            "action {other}: give new, import, code, describe, list, segments, matrix, words, merge, agreement or export"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn a_project_from_the_cli_side() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("Guru.kqual");
        let t1 = dir.path().join("Informan 1.txt");
        std::fs::write(
            &t1,
            "P: Apa tantangan mengajar daring?\nI: Sinyal sering putus, siswa jarang menyalakan kamera.\nP: Dukungan sekolah?\nI: Kepala sekolah memberi kuota tiap bulan.",
        )
        .unwrap();
        let p = project.display().to_string();
        run_tool(&json!({"action": "new", "project": p, "coder": "Ani"})).unwrap();
        run_tool(&json!({"action": "import", "project": p, "files": [t1.display().to_string()]}))
            .unwrap();
        for (text, code, parent) in [
            ("Sinyal sering putus", "Kendala jaringan", "Hambatan"),
            (
                "siswa jarang menyalakan kamera",
                "Partisipasi rendah",
                "Hambatan",
            ),
            (
                "Kepala sekolah memberi kuota",
                "Dukungan sekolah",
                "Dukungan",
            ),
        ] {
            run_tool(
                &json!({"action": "code", "project": p, "transcript": "Informan 1",
                "text": text, "code": code, "parent": parent}),
            )
            .unwrap();
        }
        let list = run_tool(&json!({"action": "list", "project": p})).unwrap();
        assert_eq!(list["codes"][0]["code"], "Hambatan");
        assert_eq!(list["codes"][0]["segments"], 2);
        let seg =
            run_tool(&json!({"action": "segments", "project": p, "code": "Hambatan"})).unwrap();
        assert_eq!(seg["segments"][0]["cite"], "(Informan 1, baris 2)");
        let m = run_tool(&json!({"action": "matrix", "project": p})).unwrap();
        assert_eq!(m["cells"][0][0], 2);
        for out in ["r.docx", "t.xlsx", "x.qdpx"] {
            let o = dir.path().join(out).display().to_string();
            run_tool(&json!({"action": "export", "project": p, "output": o})).unwrap();
            assert!(std::fs::metadata(&o).unwrap().len() > 500, "{out}");
        }
        let wb = sheets_engine::Workbook::open(dir.path().join("t.xlsx")).unwrap();
        assert_eq!(wb.sheet_names()[0], "Buku Kode");
        let doc = docs_engine::Document::open(&dir.path().join("r.docx")).unwrap();
        let text: Vec<&str> = doc.paragraphs().iter().map(|p| p.text.as_str()).collect();
        assert!(
            text.iter().any(|t| t.contains("Tema 1: Hambatan")),
            "{text:?}"
        );
        assert!(
            text.iter().any(|t| t.contains("Sinyal sering putus")),
            "{text:?}"
        );
        // Exports don't overwrite.
        let o = dir.path().join("r.docx").display().to_string();
        assert!(run_tool(&json!({"action": "export", "project": p, "output": o})).is_err());
    }
}
