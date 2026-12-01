//! Qualitative coding projects on files (`.kqual`, see
//! docs/decisions/0016-qualitative-coding.md): make one, import
//! transcripts, code text, list the codebook, retrieve segments, the
//! matrices and word frequencies, merge a second coder's copy, agreement,
//! and the exports (the Bab 4 report, the workbook, REFI-QDA). Shared by
//! `kantor qual` and the MCP tool `qual_run`.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use qual_engine::{By, Filter, Item, Lang, Matrix, Project, Region, ReportOptions, Spread};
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

/// The `filter` argument (`coder = Ani; gender = P; semester >= 8`).
fn filter(p: &Project, args: &Value) -> Result<Filter> {
    match opt_str(args, "filter")? {
        Some(f) if !f.trim().is_empty() => Filter::parse(p, f),
        _ => Ok(Filter::default()),
    }
}

fn transcript(p: &Project, args: &Value) -> Result<u32> {
    let name = req_str(args, "transcript")?;
    p.find_source(name).with_context(|| {
        format!(
            "no transcript \"{name}\" (transcripts: {})",
            p.sources
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })
}

/// A code by name or path, made (under `parent`) when there is none.
fn code_or_new(p: &mut Project, name: &str, args: &Value) -> Result<u32> {
    if let Some(c) = p.find_code(name) {
        return Ok(c);
    }
    let parent = match opt_str(args, "parent")? {
        Some(par) => Some(match p.find_code(par) {
            Some(c) => c,
            None => p.add_code(par, None)?,
        }),
        None => None,
    };
    p.add_code(name, parent)
}

/// `region`: `[page, x, y, w, h]`, fractions of the page (or picture)
/// from its top left, page from 1.
fn region(args: &Value) -> Result<Option<Region>> {
    let Some(v) = args.get("region").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let n: Vec<f64> = match v {
        Value::Array(a) => a.iter().filter_map(Value::as_f64).collect(),
        Value::String(s) => s
            .split([',', ' '])
            .filter(|x| !x.is_empty())
            .map(|x| x.trim().parse::<f64>())
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| anyhow::anyhow!("region: give page, x, y, w, h"))?,
        _ => bail!("region: give [page, x, y, w, h]"),
    };
    let [page, x, y, w, h] = n[..] else {
        bail!("region: give [page, x, y, w, h] (fractions of the page, page from 1)");
    };
    Ok(Some(Region {
        page: (page.max(1.0) as usize) - 1,
        x: x as f32,
        y: y as f32,
        w: w as f32,
        h: h as f32,
    }))
}

fn quote_json(q: &qual_engine::Quote, l: Lang) -> Value {
    let mut v = json!({
        "code": q.code_name, "transcript": q.source_name, "case": q.case_name,
        "line": q.line, "text": q.text, "coder": q.coder,
        "cite": qual_engine::report::citation(q, l),
    });
    if let Some(page) = q.page {
        v["page"] = json!(page);
    }
    if let Some(r) = q.region {
        v["region"] = json!([r.page + 1, r.x, r.y, r.w, r.h]);
    }
    if let Some(t) = q.time {
        v["time"] = json!(qual_engine::time::format(t));
    }
    v
}

fn ids(args: &Value) -> Result<Vec<u32>> {
    match args.get("ids") {
        Some(Value::Array(v)) => v
            .iter()
            .map(|x| x.as_u64().map(|n| n as u32).context("`ids` are numbers"))
            .collect(),
        Some(Value::String(s)) if s.trim() == "all" => Ok(Vec::new()),
        Some(Value::String(s)) => s
            .split(',')
            .map(|x| x.trim().parse::<u32>().context("`ids` are numbers"))
            .collect(),
        _ => Ok(Vec::new()),
    }
}

/// `items`: item names (`code:Name`, `case:Name`, `segment:12`…).
fn items(p: &Project, args: &Value) -> Result<Vec<Item>> {
    match args.get("items") {
        Some(Value::Array(v)) => v
            .iter()
            .map(|x| p.parse_item(x.as_str().context("`items` are names like code:Name")?))
            .collect(),
        Some(Value::String(s)) => s.split(',').map(|x| p.parse_item(x)).collect(),
        _ => Ok(Vec::new()),
    }
}

fn links_json(p: &Project, l: Lang) -> Vec<Value> {
    p.links
        .iter()
        .map(|x| {
            json!({"id": x.id, "from": p.item_label(x.from, l, 80), "relation": qual_engine::links::relation_label(&x.relation, l),
                "to": p.item_label(x.to, l, 80), "note": x.note})
        })
        .collect()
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
                if qual_engine::time::is_media(f) {
                    let src = transcript(&p, args).context(
                        "a recording (.mp3, .m4a, .mp4…) goes with a `transcript`: its timestamps open it",
                    )?;
                    p.set_media(src, Some(f))?;
                    added.push(f.display().to_string());
                    continue;
                }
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
            let src = transcript(&p, args)?;
            let name = req_str(args, "code")?;
            let code = code_or_new(&mut p, name, args)?;
            let seg = if let Some(r) = region(args)? {
                p.apply_region(src, r, code)?
            } else {
                let text = req_str(args, "text")?;
                let body = p.source(src).map(|s| s.text.clone()).unwrap_or_default();
                let at = body.find(text).with_context(|| {
                    format!("\"{text}\" isn't in the transcript (quote it exactly)")
                })?;
                p.apply_code(src, at..at + text.len(), code)?
            };
            save(&p, &project)?;
            let q = p.quote(p.segment(seg).context("segment")?);
            Ok(json!({"segment": seg, "line": q.line, "page": q.page, "case": q.case_name}))
        }
        "read" => {
            let p = load(&project, args)?;
            let src = transcript(&p, args)?;
            let s = p.source(src).context("transcript")?;
            let all = s.lines();
            let (from, to) = match opt_str(args, "lines")? {
                Some(r) => {
                    let (a, b) = r.split_once(['-', '–']).unwrap_or((r, r));
                    let n = |x: &str| x.trim().parse::<usize>().ok();
                    (n(a).unwrap_or(1).max(1), n(b).unwrap_or(all.len()))
                }
                None => (1, all.len()),
            };
            let lines: Vec<Value> = all
                .iter()
                .enumerate()
                .skip(from - 1)
                .take(to.saturating_sub(from - 1).min(400))
                .filter(|(_, r)| !s.text[(*r).clone()].trim().is_empty())
                .map(|(i, r)| json!([i + 1, &s.text[r.clone()]]))
                .collect();
            Ok(
                json!({"transcript": s.name, "kind": s.kind, "line_count": all.len(), "lines": lines}),
            )
        }
        "search" => {
            let mut p = load(&project, args)?;
            let query = req_str(args, "text")?;
            let whole = opt_bool(args, "whole_word")? == Some(true);
            let only = match opt_str(args, "transcript")? {
                Some(_) => Some(vec![transcript(&p, args)?]),
                None => None,
            };
            let hits = p.search(query, whole, only.as_deref());
            let list: Vec<Value> = hits
                .iter()
                .take(500)
                .map(|h| {
                    json!({"transcript": h.source_name, "case": h.case_name, "line": h.line,
                        "before": h.before, "found": h.found, "after": h.after})
                })
                .collect();
            let mut out = json!({"hits": hits.len(), "list": list});
            if let Some(name) = opt_str(args, "code")? {
                let spread = Spread::parse(opt_str(args, "spread")?.unwrap_or("hit"))?;
                let code = code_or_new(&mut p, name, args)?;
                let n = p.code_hits(&hits, spread, code)?;
                save(&p, &project)?;
                out["coded"] = json!(n);
            }
            Ok(out)
        }
        "suggest" => {
            let mut p = load(&project, args)?;
            let Some(Value::Array(list)) = args.get("suggestions") else {
                bail!("`suggestions`: [{{transcript, text, code, reason}}]");
            };
            let mut made = Vec::new();
            let mut errors = Vec::new();
            for g in list {
                let get = |k: &str| g.get(k).and_then(Value::as_str).unwrap_or("");
                let r = p
                    .find_source(get("transcript"))
                    .with_context(|| format!("no transcript \"{}\"", get("transcript")))
                    .and_then(|src| {
                        p.suggest(src, get("text"), get("code"), get("reason"), "Paparan AI")
                    });
                match r {
                    Ok(id) => made.push(id),
                    Err(e) => errors.push(format!("{e:#}")),
                }
            }
            save(&p, &project)?;
            Ok(json!({"suggested": made, "errors": errors,
                "note": "Not coded yet: the user accepts or rejects each in Kantor."}))
        }
        "suggestions" | "accept" | "reject" => {
            let mut p = load(&project, args)?;
            if action != "suggestions" {
                let mut chosen = ids(args)?;
                if chosen.is_empty() {
                    chosen = p.suggestions.iter().map(|g| g.id).collect();
                }
                for id in &chosen {
                    if action == "accept" {
                        p.accept_suggestion(*id)?;
                    } else {
                        p.reject_suggestion(*id)?;
                    }
                }
                save(&p, &project)?;
            }
            let list: Vec<Value> = p
                .suggestions
                .iter()
                .map(|g| {
                    json!({"id": g.id, "transcript": p.source(g.source).map(|s| s.name.clone()),
                        "text": p.source(g.source).map(|s| s.slice(g.range()).to_owned()),
                        "code": g.code, "reason": g.reason})
                })
                .collect();
            Ok(json!({"suggestions": list}))
        }
        "link" => {
            let mut p = load(&project, args)?;
            let l = lang(args)?;
            let removed = ids(args)?;
            for id in &removed {
                p.remove_link(*id)?;
            }
            let mut made = None;
            if let (Some(a), Some(b)) = (opt_str(args, "from")?, opt_str(args, "to")?) {
                let (a, b) = (p.parse_item(a)?, p.parse_item(b)?);
                made = Some(p.add_link(
                    a,
                    b,
                    opt_str(args, "as")?.unwrap_or(""),
                    opt_str(args, "description")?.unwrap_or(""),
                )?);
            }
            if made.is_some() || !removed.is_empty() {
                save(&p, &project)?;
            }
            Ok(json!({"link": made, "links": links_json(&p, l)}))
        }
        "memo" => {
            let mut p = load(&project, args)?;
            let text = req_str(args, "text")?;
            let title = opt_str(args, "as")?.unwrap_or("");
            let target = match opt_str(args, "to")? {
                Some(t) => Some(p.parse_item(t)?),
                None => None,
            };
            let on = match target {
                None => qual_engine::MemoTarget::Project,
                Some(Item::Code(i)) => qual_engine::MemoTarget::Code(i),
                Some(Item::Segment(i)) => qual_engine::MemoTarget::Segment(i),
                Some(Item::Case(i)) => qual_engine::MemoTarget::Case(i),
                Some(Item::Source(i)) => qual_engine::MemoTarget::Source(i),
                Some(Item::Memo(_)) => {
                    bail!("a memo is written on a code, segment, case or transcript")
                }
            };
            let id = p.add_memo(on, title, text);
            // More items it is about: linked.
            for i in items(&p, args)? {
                p.add_link(Item::Memo(id), i, "", "")?;
            }
            save(&p, &project)?;
            Ok(json!({"memo": id}))
        }
        "set" => {
            let mut p = load(&project, args)?;
            if let Some(name) = opt_str(args, "as")? {
                let add = items(&p, args)?;
                let id = p.set_named(name)?;
                p.add_to_set(id, &add)?;
                save(&p, &project)?;
            }
            let l = lang(args)?;
            let sets: Vec<Value> = p
                .sets
                .iter()
                .map(|s| {
                    json!({"name": s.name, "members": s.members.iter().map(|&m| p.item_label(m, l, 60)).collect::<Vec<_>>()})
                })
                .collect();
            Ok(json!({"sets": sets, "note": "Filter by a set with filter \"set = Name\"."}))
        }
        "map" => {
            let mut p = load(&project, args)?;
            let l = lang(args)?;
            let mut out = json!({});
            if let Some(name) = opt_str(args, "as")? {
                let id = match p.find_map(name) {
                    Some(id) => id,
                    None => p.add_map(name)?,
                };
                let add = items(&p, args)?;
                let mut n = 0;
                for i in add {
                    n += p.map_add_related(id, i)?;
                }
                save(&p, &project)?;
                out["added"] = json!(n);
                if let Some(o) = opt_str(args, "output")? {
                    let o = path_arg(o)?;
                    check_out(&o, args)?;
                    let bytes = match o
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(str::to_ascii_lowercase)
                        .as_deref()
                    {
                        Some("svg") => qual_engine::map::svg(&p, id, l).into_bytes(),
                        Some("png") => qual_engine::map::png(&p, id, l, 4000)
                            .context("the map couldn't be drawn")?,
                        _ => bail!("export a map to .svg or .png"),
                    };
                    crate::cli::slides::write_file(&o, &bytes)?;
                    out["path"] = json!(o.display().to_string());
                }
            }
            out["maps"] = json!(
                p.maps
                    .iter()
                    .map(|m| json!({"name": m.name, "items": m.nodes.iter().map(|n| p.item_label(n.item, l, 60)).collect::<Vec<_>>()}))
                    .collect::<Vec<_>>()
            );
            Ok(out)
        }
        "describe" => {
            let mut p = load(&project, args)?;
            let code = code_id(&p, req_str(args, "code")?)?;
            p.set_code_description(code, req_str(args, "description")?)?;
            save(&p, &project)?;
            Ok(json!({"code": p.path(code).join(" / ")}))
        }
        "list" => {
            let all = load(&project, args)?;
            let p = all.filtered(&filter(&all, args)?);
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
                        "name": s.name, "kind": s.kind, "lines": s.text.lines().count(),
                        "segments": p.segments.iter().filter(|x| x.source == s.id).count(),
                        "coverage": (p.coverage(s.id) * 1000.0).round() / 10.0,
                    })
                })
                .collect();
            Ok(json!({
                "name": p.name, "codes": codes, "transcripts": sources,
                "cases": p.cases.iter().map(|c| json!({"name": c.name, "attributes": c.attrs})).collect::<Vec<_>>(),
                "coders": p.coders.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
                "links": links_json(&p, lang(args)?),
                "sets": p.sets.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
                "maps": p.maps.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
                "text": codebook_text(&p),
            }))
        }
        "segments" => {
            let all = load(&project, args)?;
            let p = all.filtered(&filter(&all, args)?);
            let code = code_id(&p, req_str(args, "code")?)?;
            let sub = opt_bool(args, "sub_codes")? != Some(false);
            let l = lang(args)?;
            let quotes: Vec<Value> = p
                .retrieve(code, sub)
                .iter()
                .map(|q| quote_json(q, l))
                .collect();
            Ok(json!({"segments": quotes}))
        }
        "matrix" => {
            let all = load(&project, args)?;
            let p = all.filtered(&filter(&all, args)?);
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
            let f = filter(&p, args)?;
            let code = match opt_str(args, "code")? {
                Some(c) => Some(code_id(&p, c)?),
                None => None,
            };
            let top = super::opt_count(args, "top", 1)?.unwrap_or(30) as usize;
            let words: Vec<Value> = p
                .word_frequencies_where(code, top, &f)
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
            let codes: Vec<Value> = p
                .agreement(a, b)
                .into_iter()
                .map(|ag| {
                    let mut v = serde_json::to_value(&ag).unwrap_or_default();
                    v["segment_agreement"] = json!(ag.segment_agreement());
                    v
                })
                .collect();
            Ok(json!({"coders": names, "codes": codes}))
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
            let f = filter(&p, args)?;
            match ext.as_str() {
                "docx" => {
                    let quotes = super::opt_count(args, "quotes", 1)?.unwrap_or(3) as usize;
                    qual_engine::report::with_map_pictures(&p, l, |maps| {
                        let doc = qual_engine::report::report_doc(
                            &p,
                            &ReportOptions {
                                lang: l,
                                quotes,
                                filter: f,
                                maps,
                                ..ReportOptions::default()
                            },
                        );
                        write_docx_for_ui(&doc, &out)
                    })?;
                }
                "xlsx" => write_xlsx_for_ui(&qual_engine::report::workbook_where(&p, l, &f), &out)?,
                "qdpx" => crate::cli::slides::write_file(
                    &out,
                    &qual_engine::qdpx::export_from(&p, Some(&project))?,
                )?,
                _ => bail!(
                    "export to .docx (report), .xlsx (codebook and matrices) or .qdpx (REFI-QDA)"
                ),
            }
            Ok(json!({"path": out.display().to_string()}))
        }
        other => bail!(
            "action {other}: give new, import, read, code, search, describe, list, segments, matrix, words, merge, agreement, suggest, suggestions, accept, reject, link, memo, set, map or export"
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

    #[std::prelude::v1::test]
    fn search_filters_regions_suggestions_and_formatting() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("Riset.kqual");
        let p = project.display().to_string();
        // A Word transcript with a heading and bold speaker labels.
        let docx = dir.path().join("Rara.docx");
        write_docx_for_ui(
            &json!({"blocks": [
                {"h1": "Wawancara Rara"},
                "**Peneliti:** Bagaimana kuliah daring?",
                "**Rara:** Sinyal sering putus. Tugas menumpuk setiap minggu.",
            ]}),
            &docx,
        )
        .unwrap();
        let txt = dir.path().join("Bimo.txt");
        std::fs::write(
            &txt,
            "[00:01:05] P: Bagaimana?\n[00:01:20] I: Sinyal sering putus juga.",
        )
        .unwrap();
        let pdf = dir.path().join("Notulen.pdf");
        std::fs::write(&pdf, kantor_pdf::testing::sample_pdf(2)).unwrap();
        run_tool(&json!({"action": "new", "project": p, "coder": "Ani"})).unwrap();
        let files: Vec<String> = [&docx, &txt, &pdf]
            .iter()
            .map(|f| f.display().to_string())
            .collect();
        run_tool(&json!({"action": "import", "project": p, "files": files})).unwrap();
        let q = qual_engine::load(&project, "Ani").unwrap();
        let rara = &q.sources[0];
        assert!(rara.text.starts_with("Wawancara Rara\n"), "{:?}", rara.text);
        assert!(
            rara.marks.iter().any(|m| m.heading == 1),
            "{:?}",
            rara.marks
        );
        assert!(
            rara.marks
                .iter()
                .any(|m| m.bold && &rara.text[m.start..m.end] == "Rara:"),
            "{:?}",
            rara.marks
        );
        // Gender for the filter.
        let mut q = q;
        let (r, b) = (q.find_case("Rara").unwrap(), q.find_case("Bimo").unwrap());
        q.set_attr(r, "Gender", "P").unwrap();
        q.set_attr(b, "Gender", "L").unwrap();
        qual_engine::save(&q, &project).unwrap();
        // Search and code every hit's sentence.
        let s = run_tool(
            &json!({"action": "search", "project": p, "text": "sinyal sering putus",
            "code": "Jaringan", "spread": "sentence"}),
        )
        .unwrap();
        assert_eq!(s["hits"], 2);
        assert_eq!(s["coded"], 2);
        let seg =
            run_tool(&json!({"action": "segments", "project": p, "code": "Jaringan"})).unwrap();
        assert_eq!(seg["segments"][1]["time"], "00:01:20");
        assert_eq!(seg["segments"][1]["text"], "Sinyal sering putus juga.");
        let only = run_tool(
            &json!({"action": "segments", "project": p, "code": "Jaringan",
            "filter": "gender = P"}),
        )
        .unwrap();
        assert_eq!(only["segments"].as_array().unwrap().len(), 1);
        let m =
            run_tool(&json!({"action": "matrix", "project": p, "filter": "gender = L"})).unwrap();
        assert_eq!(m["columns"], json!(["Bimo"]));
        // A PDF region and a PDF quote cited by page.
        run_tool(
            &json!({"action": "code", "project": p, "transcript": "Notulen",
            "region": [2, 0.1, 0.1, 0.5, 0.3], "code": "Bukti"}),
        )
        .unwrap();
        run_tool(
            &json!({"action": "code", "project": p, "transcript": "Notulen",
            "text": "Page 2", "code": "Bukti"}),
        )
        .unwrap();
        let seg = run_tool(&json!({"action": "segments", "project": p, "code": "Bukti"})).unwrap();
        let cites: Vec<&str> = seg["segments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|q| q["cite"].as_str().unwrap())
            .collect();
        assert!(cites.iter().all(|c| c.contains("hlm. 2")), "{cites:?}");
        // Suggestions code nothing until accepted.
        let g = run_tool(&json!({"action": "suggest", "project": p, "suggestions": [
            {"transcript": "Rara", "text": "Tugas menumpuk", "code": "Beban/Tugas", "reason": "beban akademik"},
            {"transcript": "Rara", "text": "tidak ada", "code": "X"},
        ]}))
        .unwrap();
        assert_eq!(g["suggested"].as_array().unwrap().len(), 1);
        assert_eq!(g["errors"].as_array().unwrap().len(), 1);
        let list = run_tool(&json!({"action": "list", "project": p})).unwrap();
        assert!(
            list["codes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["code"] != "Tugas")
        );
        run_tool(&json!({"action": "accept", "project": p})).unwrap();
        let list = run_tool(&json!({"action": "list", "project": p})).unwrap();
        assert!(
            list["codes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["code"] == "Tugas")
        );
        // The report and workbook with a filter, and the .qdpx with the PDF.
        for out in ["r.docx", "t.xlsx", "x.qdpx"] {
            let o = dir.path().join(out).display().to_string();
            run_tool(&json!({"action": "export", "project": p, "output": o, "filter": "gender = P", "lang": "en"}))
                .unwrap();
        }
        let doc = docs_engine::Document::open(&dir.path().join("r.docx")).unwrap();
        let text: Vec<&str> = doc.paragraphs().iter().map(|p| p.text.as_str()).collect();
        assert!(text.iter().any(|t| t.contains("Gender = P")), "{text:?}");
        let (back, skipped) =
            qual_engine::qdpx::import(&std::fs::read(dir.path().join("x.qdpx")).unwrap(), "Ani")
                .unwrap();
        assert_eq!(skipped.skipped_sources, 0);
        assert_eq!(back.sources[2].kind, qual_engine::SourceKind::Pdf);
        assert!(back.segments.iter().any(|s| s.region.is_some()));
    }

    #[std::prelude::v1::test]
    fn links_memos_sets_maps_and_recordings() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("Riset.kqual");
        let p = project.display().to_string();
        let a = dir.path().join("Rara.txt");
        std::fs::write(
            &a,
            "[00:00:10] Rara: Sinyal sering putus.\n[00:00:30] Rara: Dosen membantu.",
        )
        .unwrap();
        let b = dir.path().join("Bimo.txt");
        std::fs::write(&b, "Bimo: Tugas menumpuk.").unwrap();
        run_tool(&json!({"action": "new", "project": p, "coder": "Tomi"})).unwrap();
        let files = [a.display().to_string(), b.display().to_string()];
        run_tool(&json!({"action": "import", "project": p, "files": files})).unwrap();
        for (t, text, code) in [
            ("Rara", "Sinyal sering putus", "Hambatan"),
            ("Rara", "Dosen membantu", "Dukungan"),
            ("Bimo", "Tugas menumpuk", "Hambatan"),
        ] {
            run_tool(&json!({"action": "code", "project": p, "transcript": t, "text": text, "code": code}))
                .unwrap();
        }
        let l = run_tool(
            &json!({"action": "link", "project": p, "from": "code:Dukungan",
            "to": "code:Hambatan", "as": "contradicts", "description": "dua sisi"}),
        )
        .unwrap();
        assert_eq!(l["links"][0]["relation"], "bertentangan dengan");
        assert!(
            run_tool(&json!({"action": "link", "project": p, "from": "code:Nope", "to": "Rara"}))
                .is_err()
        );
        run_tool(
            &json!({"action": "memo", "project": p, "text": "Jaringan kampus lemah",
            "to": "code:Hambatan", "as": "Ide", "items": ["case:Rara"]}),
        )
        .unwrap();
        let s = run_tool(
            &json!({"action": "set", "project": p, "as": "Semester akhir", "items": ["case:Rara"]}),
        )
        .unwrap();
        assert_eq!(s["sets"][0]["members"][0], "Rara");
        let m =
            run_tool(&json!({"action": "matrix", "project": p, "filter": "set = Semester akhir"}))
                .unwrap();
        assert_eq!(m["columns"], json!(["Rara"]));
        let svg = dir.path().join("peta.svg").display().to_string();
        let map = run_tool(&json!({"action": "map", "project": p, "as": "Model", "items": ["code:Hambatan"], "output": svg}))
            .unwrap();
        assert!(map["added"].as_u64().unwrap() >= 3, "{map}");
        assert!(std::fs::read_to_string(&svg).unwrap().contains("Hambatan"));
        let png = dir.path().join("peta.png").display().to_string();
        run_tool(&json!({"action": "map", "project": p, "as": "Model", "output": png})).unwrap();
        assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));
        // A recording goes with its transcript.
        let rec = dir.path().join("Rara.m4a");
        std::fs::write(&rec, b"not really audio").unwrap();
        assert!(
            run_tool(
                &json!({"action": "import", "project": p, "files": [rec.display().to_string()]})
            )
            .is_err()
        );
        run_tool(&json!({"action": "import", "project": p, "files": [rec.display().to_string()], "transcript": "Rara"}))
            .unwrap();
        let q = qual_engine::load(&project, "Tomi").unwrap();
        assert_eq!(q.sources[0].media.as_deref(), Some("Rara.m4a"));
        assert_eq!(q.sources.len(), 2);
        // The report has the relations and the map; the .qdpx keeps them.
        let out = dir.path().join("r.docx");
        run_tool(&json!({"action": "export", "project": p, "output": out.display().to_string(), "lang": "en"})).unwrap();
        let doc = docs_engine::Document::open(&out).unwrap();
        let text: Vec<&str> = doc.paragraphs().iter().map(|p| p.text.as_str()).collect();
        assert!(
            text.iter().any(|t| t.contains("Relations and links")),
            "{text:?}"
        );
        assert!(text.iter().any(|t| t.contains("Concept maps")), "{text:?}");
        let x = dir.path().join("x.qdpx");
        run_tool(&json!({"action": "export", "project": p, "output": x.display().to_string()}))
            .unwrap();
        let (back, _) = qual_engine::qdpx::import(&std::fs::read(&x).unwrap(), "Tomi").unwrap();
        assert_eq!(back.links.len(), q.links.len());
        assert_eq!(back.sets.len(), 1);
        assert_eq!(back.maps.len(), 1);
        let list = run_tool(&json!({"action": "list", "project": p})).unwrap();
        assert_eq!(list["maps"], json!(["Model"]));
    }
}
