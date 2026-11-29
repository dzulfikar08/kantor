//! `kantor docs`: write and revise Word documents without a window.
//!
//! ```text
//! kantor docs build doc.json -o doc.docx
//! kantor docs list doc.docx [--text]
//! kantor docs check doc.docx [--json] [--thesis [PROFILE]]
//! kantor docs thesis new|apply|profile …
//! kantor docs edit doc.docx [-o out.docx] TOOL ARGS | --ops ops.json
//! kantor docs schema > docs-json.schema.json
//! kantor docs citations list|refresh|style|import FILE.docx …
//! ```
//!
//! The JSON is described in docs/docs-json.md.

use std::ffi::OsString;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use serde_json::Value;

use crate::agent::docs_author;

pub const USAGE: &str = "usage: kantor docs build DOC.json -o OUT.docx [-f] [--check [--json]]\n\
    \x20      kantor docs list FILE.docx [--text [--start N] [--limit N]]\n\
    \x20      kantor docs check FILE.docx [--json] [--thesis [PROFILE]]\n\
    \x20      kantor docs thesis new -o OUT.docx [--profile PROFILE] [--details DETAILS.json]\n\
    \x20      kantor docs thesis apply FILE.docx [-o OUT.docx] [-f] [--profile PROFILE]\n\
    \x20      kantor docs thesis profile [PROFILE]\n\
    \x20      kantor docs edit FILE.docx [-o OUT.docx] [-f] [--track AUTHOR] TOOL ARGS\n\
    \x20      kantor docs edit FILE.docx [-o OUT.docx] [-f] [--track AUTHOR] --ops OPS.json\n\
    \x20      kantor docs schema\n\
    \x20      kantor docs citations list FILE.docx\n\
    \x20      kantor docs citations refresh FILE.docx [-o OUT.docx] [-f] [--locale L]\n\
    \x20      kantor docs citations style FILE.docx [STYLE] [--locale L] [-o OUT.docx] [-f]\n\
    \x20      kantor docs citations import FILE.docx SOURCES.bib… [-o OUT.docx] [-f]\n\
    \x20      kantor docs merge TEMPLATE.docx [DATA] -o DIR [options]\n\
    \n\
    Write and revise Word documents without opening a window, with JSON\n\
    (docs/docs-json.md).\n\
    \n\
    \x20 build    write a .docx from a document description: a preset look\n\
    \x20          (report, proposal, letter) with your accent colour and\n\
    \x20          fonts, real styles, numbered headings, cover, table of\n\
    \x20          contents, lists, tables, pictures, charts, callouts,\n\
    \x20          captions, cross-references, footnotes, sections (landscape\n\
    \x20          pages), headers and footers with page numbers. Fields (the\n\
    \x20          table of contents, page references) are updated from\n\
    \x20          Kantor's layout. DOC.json may be - (standard input);\n\
    \x20          relative picture paths start from its folder. The same JSON\n\
    \x20          always gives the same file. --check then checks it.\n\
    \x20 list     the document's outline as JSON: sections, the headings\n\
    \x20          tree with paragraph ids, styles used and direct formatting,\n\
    \x20          tables, pictures, charts, fields, comments, tracked changes,\n\
    \x20          footnotes, pages. --text prints the paragraphs (id, style,\n\
    \x20          text), --start/--limit page through long documents.\n\
    \x20 check    lay the document out as Kantor draws it (PDF, PNG) and report\n\
    \x20          problems with paragraph ids and pages: empty or skipped\n\
    \x20          heading levels, hand-made headings, direct formatting, broken\n\
    \x20          references, stale table of contents, caption numbers,\n\
    \x20          pictures without alt text, tables without a header row, text\n\
    \x20          past cells or the page, headings alone at a page bottom,\n\
    \x20          mixed fonts, placeholder text, double spaces, open comments\n\
    \x20          and changes, low contrast, fonts not installed. Exit status 1\n\
    \x20          when there are errors. --thesis checks it against a thesis\n\
    \x20          format instead (skripsi, tesis, thesis, a profile .json, or\n\
    \x20          the one saved in the document): margins, fonts, spacing,\n\
    \x20          headings typed as text, chapters on new pages, captions,\n\
    \x20          references, citations against the bibliography, contents,\n\
    \x20          page numbers, double spaces, mixed decimal separators.\n\
    \x20 thesis   new: a thesis from the profile's template (front matter,\n\
    \x20          chapters, contents, lists, bibliography; DETAILS.json has\n\
    \x20          title, name, nim, program, faculty, university, city, year);\n\
    \x20          apply: format a document as the profile says (styles, page\n\
    \x20          setup, headings, captions, sections and page numbers);\n\
    \x20          profile: print a profile's JSON (to edit and share).\n\
    \x20 edit     run tools on a file and save it (in place unless -o): the\n\
    \x20          MCP docs tools (get_paragraphs, insert_paragraphs,\n\
    \x20          replace_paragraph, delete_paragraphs, find_replace) and\n\
    \x20          insert_blocks, replace_blocks, delete_blocks, move_section,\n\
    \x20          set_style, restyle, format, add_comment, resolve_comment,\n\
    \x20          accept_changes, reject_changes, update_fields, set_header,\n\
    \x20          set_footer, page_setup, list_citations, refresh_citations,\n\
    \x20          citation_style (docs/docs-json.md). ARGS is JSON or\n\
    \x20          @FILE; --ops runs [{\"tool\", \"args\"}, …]. --track AUTHOR\n\
    \x20          makes the edits tracked changes by AUTHOR.\n\
    \x20 schema   print the JSON Schema of documents and blocks\n\
    \x20 citations  Zotero, Mendeley, Word and EndNote citations: list them\n\
    \x20          (JSON: style, citations with their sources, bibliographies,\n\
    \x20          the document's source list); refresh the Zotero and\n\
    \x20          Mendeley ones and the bibliography in the document's style;\n\
    \x20          style shows the style or sets it (apa, ieee, harvard-cite-\n\
    \x20          them-right, chicago-author-date, vancouver, mla, a Zotero\n\
    \x20          style id, or a .csl file) and refreshes; import adds .bib,\n\
    \x20          RIS or CSL-JSON sources to the document's source list.\n\
    \x20 merge    one document per record of a workbook or CSV file (kantor\n\
    \x20          docs merge --help)\n\
    \n\
    See the pages: kantor convert FILE.docx -o DIR --to png [--contact-sheet].\n\
    \n\
    Options:\n\
    \x20 -o, --output FILE   the .docx to write\n\
    \x20 -f, --force         overwrite an existing output file\n\
    \x20     --check         build: check the document it wrote\n\
    \x20     --json          check: findings as JSON\n\
    \x20     --text          list: the paragraphs\n\
    \x20     --track AUTHOR  edit: tracked changes by AUTHOR\n\
    \x20     --locale L      citations: the language of the citations (id-ID,\n\
    \x20                     en-US…; default: the document's, else en-US)\n\
    \x20 -h, --help          show this help\n\
    \n\
    Exit status: 0 on success, 1 when the work failed, 2 for usage errors.";

/// A usage error (exit status 2).
struct Usage(String);

impl From<&str> for Usage {
    fn from(s: &str) -> Self {
        Usage(s.to_owned())
    }
}

fn is_docx(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
}

/// Read JSON from a file, `-` (standard input), or `@FILE`.
pub fn read_json(arg: &str) -> Result<Value> {
    let text = if arg == "-" {
        let mut s = String::new();
        std::io::stdin()
            .read_to_string(&mut s)
            .context("reading standard input")?;
        s
    } else {
        let path = arg.strip_prefix('@').unwrap_or(arg);
        std::fs::read_to_string(path).with_context(|| format!("can't read {path}"))?
    };
    serde_json::from_str(&text).with_context(|| format!("{arg} is not valid JSON"))
}

#[derive(Default)]
struct Opts {
    output: Option<PathBuf>,
    force: bool,
    ops: Option<String>,
    check: bool,
    json: bool,
    text: bool,
    start: Option<usize>,
    limit: Option<usize>,
    track: Option<String>,
    locale: Option<String>,
    /// `--thesis [PROFILE]`: `Some(None)` for the document's own.
    thesis: Option<Option<String>>,
    profile: Option<String>,
    details: Option<String>,
    rest: Vec<String>,
}

fn parse(args: &[OsString]) -> Result<Opts, Usage> {
    let mut o = Opts::default();
    let mut it = args.iter();
    let num = |v: Option<&OsString>, what: &str| -> Result<usize, Usage> {
        v.and_then(|v| v.to_str())
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| Usage(format!("{what} needs a number")))
    };
    while let Some(a) = it.next() {
        let a = a
            .to_str()
            .ok_or_else(|| Usage("arguments must be valid UTF-8".into()))?;
        match a {
            "-o" | "--output" => {
                let v = it.next().ok_or(Usage::from("-o needs a file"))?;
                o.output = Some(PathBuf::from(v));
            }
            "-f" | "--force" => o.force = true,
            "--check" => o.check = true,
            "--json" => o.json = true,
            "--text" => o.text = true,
            // kantor docs bench (see cli/docs_bench.rs).
            "--verify" => {}
            "--start" => o.start = Some(num(it.next(), "--start")?),
            "--limit" => o.limit = Some(num(it.next(), "--limit")?),
            "--track" => {
                let v = it
                    .next()
                    .ok_or(Usage::from("--track needs an author name"))?;
                o.track = Some(v.to_string_lossy().into_owned());
            }
            "--locale" => {
                let v = it
                    .next()
                    .ok_or(Usage::from("--locale needs a language such as id-ID"))?;
                o.locale = Some(v.to_string_lossy().into_owned());
            }
            "--ops" => {
                let v = it.next().ok_or(Usage::from("--ops needs a file"))?;
                o.ops = Some(v.to_string_lossy().into_owned());
            }
            "--thesis" => {
                // An optional profile: a built-in id or a profile file.
                let next = it
                    .clone()
                    .next()
                    .and_then(|v| v.to_str())
                    .map(str::to_owned);
                match next {
                    Some(n)
                        if docs_engine::thesis::Profile::by_id(&n).is_some()
                            || n.to_ascii_lowercase().ends_with(".json") =>
                    {
                        it.next();
                        o.thesis = Some(Some(n));
                    }
                    _ => o.thesis = Some(None),
                }
            }
            "--profile" => {
                let v = it.next().ok_or(Usage::from(
                    "--profile needs skripsi, tesis, thesis or a .json file",
                ))?;
                o.profile = Some(v.to_string_lossy().into_owned());
            }
            "--details" => {
                let v = it
                    .next()
                    .ok_or(Usage::from("--details needs a .json file"))?;
                o.details = Some(v.to_string_lossy().into_owned());
            }
            "-" => o.rest.push(a.to_owned()),
            s if s.starts_with('-') && !s.starts_with("-{") => {
                return Err(Usage(format!("unknown option {s}")));
            }
            s => o.rest.push(s.to_owned()),
        }
    }
    Ok(o)
}

/// Run `kantor docs …`; returns the exit status.
pub fn main(args: &[OsString]) -> i32 {
    let Some(cmd) = args.first().and_then(|a| a.to_str()) else {
        eprintln!("{USAGE}");
        return 2;
    };
    if cmd == "merge" {
        return super::merge::main(super::merge::App::Docs, &args[1..]);
    }
    if matches!(cmd, "-h" | "--help" | "help") || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return 0;
    }
    let opts = match parse(&args[1..]) {
        Ok(o) => o,
        Err(Usage(msg)) => {
            eprintln!("kantor docs: {msg}\n\n{USAGE}");
            return 2;
        }
    };
    if cmd == "bench" {
        let [file] = opts.rest.as_slice() else {
            eprintln!("kantor docs bench: bench takes one FILE.docx");
            return 2;
        };
        let verify = args.iter().any(|a| a == "--verify");
        return match super::docs_bench::run(Path::new(file), opts.limit.unwrap_or(30), verify) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("kantor docs bench: {e:#}");
                1
            }
        };
    }
    if cmd == "check" {
        let [file] = opts.rest.as_slice() else {
            eprintln!("kantor docs check: check takes one FILE.docx\n\n{USAGE}");
            return 2;
        };
        if let Some(profile) = &opts.thesis {
            return check_thesis(Path::new(file), profile.as_deref(), opts.json);
        }
        return check(Path::new(file), opts.json);
    }
    let result = match cmd {
        "build" => build(&opts),
        "list" => list(&opts),
        "edit" => edit(&opts),
        "citations" => citations(&opts),
        "thesis" => thesis(&opts),
        "schema" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&crate::agent::docs_schema::document())
                    .unwrap_or_default()
            );
            Ok(Ok(()))
        }
        other => Ok(Err(Usage(format!("unknown command {other}")))),
    };
    match result {
        Ok(Ok(())) if cmd == "build" && opts.check => match &opts.output {
            Some(out) => check(out, opts.json),
            None => 0,
        },
        Ok(Ok(())) => 0,
        Ok(Err(Usage(msg))) => {
            eprintln!("kantor docs {cmd}: {msg}\n\n{USAGE}");
            2
        }
        Err(e) => {
            eprintln!("kantor docs {cmd}: {e:#}");
            1
        }
    }
}

type Outcome = Result<Result<(), Usage>>;

fn build(o: &Opts) -> Outcome {
    let [doc] = o.rest.as_slice() else {
        return Ok(Err("build takes one DOC.json".into()));
    };
    let Some(out) = &o.output else {
        return Ok(Err("build needs -o OUT.docx".into()));
    };
    if !is_docx(out) {
        return Ok(Err("the output must be a .docx file".into()));
    }
    if out.exists() && !o.force {
        bail!("{} exists (use -f to overwrite)", out.display());
    }
    let json = read_json(doc)?;
    let base = if doc == "-" {
        std::env::current_dir().ok()
    } else {
        Path::new(doc)
            .canonicalize()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
    };
    let built = docs_author::build(&json, base.as_deref())?;
    super::slides::write_file(out, &built.bytes)?;
    let line = format!(
        "{doc} -> {} ({} page{})",
        out.display(),
        built.pages,
        if built.pages == 1 { "" } else { "s" }
    );
    let log = |s: &str| {
        if o.check && o.json {
            eprintln!("{s}");
        } else {
            println!("{s}");
        }
    };
    log(&line);
    for w in &built.warnings {
        log(&format!("note: {w}"));
    }
    Ok(Ok(()))
}

fn list(o: &Opts) -> Outcome {
    let [file] = o.rest.as_slice() else {
        return Ok(Err("list takes one FILE.docx".into()));
    };
    let doc = crate::agent::docs_edit::open(Path::new(file))?;
    let out = if o.text {
        crate::agent::docs_list::text(&doc, o.start.unwrap_or(0), o.limit.unwrap_or(500))
    } else {
        crate::agent::docs_list::outline(&doc)
    };
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(Ok(()))
}

fn check(file: &Path, json: bool) -> i32 {
    let doc = match crate::agent::docs_edit::open(file) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("kantor docs check: {}: {e:#}", file.display());
            return 1;
        }
    };
    let report = crate::agent::docs_check::check(&doc);
    if json {
        let mut v = report.json();
        v["file"] = serde_json::json!(file.display().to_string());
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        print!("{}", report.text(&file.display().to_string()));
    }
    i32::from(report.has_errors())
}

/// `kantor docs check FILE --thesis [PROFILE]`.
fn check_thesis(file: &Path, profile: Option<&str>, json: bool) -> i32 {
    let run = || -> Result<serde_json::Value> {
        let doc = crate::agent::docs_edit::open(file)?;
        let p = crate::agent::docs_thesis::profile_for(&doc, profile)?;
        Ok(crate::agent::docs_thesis::report(&doc, &p))
    };
    match run() {
        Ok(mut v) => {
            if json {
                v["file"] = serde_json::json!(file.display().to_string());
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                print!(
                    "{}",
                    crate::agent::docs_thesis::report_text(&file.display().to_string(), &v)
                );
            }
            i32::from(v["errors"].as_u64().unwrap_or(0) > 0)
        }
        Err(e) => {
            eprintln!("kantor docs check: {}: {e:#}", file.display());
            1
        }
    }
}

/// `kantor docs thesis new|apply|profile`.
fn thesis(o: &Opts) -> Outcome {
    use crate::agent::docs_thesis;
    use docs_engine::thesis::Profile;
    let built_in = |id: &str| -> Result<Profile> {
        match Profile::by_id(id) {
            Some(p) => Ok(p),
            None => Profile::from_json(
                &std::fs::read_to_string(id).with_context(|| format!("can't read {id}"))?,
            ),
        }
    };
    match o.rest.first().map(String::as_str) {
        Some("profile") => {
            let p = built_in(o.rest.get(1).map_or("skripsi", String::as_str))?;
            println!("{}", p.to_json());
            Ok(Ok(()))
        }
        Some("new") => {
            let Some(out) = &o.output else {
                return Ok(Err("thesis new needs -o OUT.docx".into()));
            };
            if out.exists() && !o.force {
                bail!("{} exists (use -f to overwrite)", out.display());
            }
            let p = built_in(o.profile.as_deref().unwrap_or("skripsi"))?;
            let mut d = docs_thesis::Details::default();
            if let Some(path) = &o.details {
                let v = read_json(path)?;
                let get = |k: &str| {
                    v.get(k)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                d = docs_thesis::Details {
                    title: get("title"),
                    name: get("name"),
                    nim: get("nim"),
                    program: get("program"),
                    faculty: get("faculty"),
                    university: get("university"),
                    city: get("city"),
                    year: get("year"),
                };
            }
            let bytes = docs_thesis::build(&p, &d)?;
            super::slides::write_file(out, &bytes)?;
            println!("{} ({})", out.display(), p.name);
            Ok(Ok(()))
        }
        Some("apply") => {
            let Some(file) = o.rest.get(1) else {
                return Ok(Err("thesis apply takes FILE.docx".into()));
            };
            let out = o.output.clone().unwrap_or_else(|| PathBuf::from(file));
            if o.output.is_some() && out.exists() && !o.force {
                bail!("{} exists (use -f to overwrite)", out.display());
            }
            let mut doc = crate::agent::docs_edit::open(Path::new(file))?;
            let p = docs_thesis::profile_for(&doc, o.profile.as_deref())?;
            let mut engine = docs_layout::Engine::new();
            let cx = docs_engine::FieldContext {
                now: chrono::Local::now().naive_local(),
                offset: chrono::Offset::fix(&chrono::Utc),
            };
            let sel = docs_engine::Selection::caret(docs_engine::Position::new(0, 0));
            let s = doc
                .apply_thesis_format(&p, sel, &cx, &mut |d| docs_pdf::field_pages(d, &mut engine));
            // Page numbers in the contents settle once it has its entries.
            docs_author::update_all_fields(&mut doc, &mut engine, cx.now);
            doc.save_as(&out)?;
            println!(
                "{}",
                serde_json::json!({
                    "file": out.display().to_string(), "profile": p.id, "changed": s.changed,
                    "styles": s.styles, "pages": s.pages, "headings": s.headings, "captions": s.captions,
                    "paragraphs": s.paragraphs, "page_numbers": s.page_numbers, "contents": s.contents,
                    "fitted": s.fitted, "moved": s.moved,
                    "kept": s.kept.iter().map(|k| serde_json::json!({
                        "part": if k.footer { "footer" } else { "header" }, "text": k.text,
                        "number_in_text": k.number_in_text, "locked": k.locked,
                    })).collect::<Vec<_>>(),
                })
            );
            Ok(Ok(()))
        }
        _ => Ok(Err("thesis takes new, apply or profile".into())),
    }
}

fn edit(o: &Opts) -> Outcome {
    let (file, ops) = match (o.rest.as_slice(), &o.ops) {
        ([file], Some(ops)) => {
            let list = read_json(ops)?;
            (file, crate::agent::docs_edit::ops_of(&list)?)
        }
        ([file, tool, args], None) => {
            let args = if args.starts_with('@') || args == "-" {
                read_json(args)?
            } else {
                serde_json::from_str(args).context("ARGS is not valid JSON")?
            };
            (file, vec![(tool.clone(), args)])
        }
        ([file, tool], None) => (file, vec![(tool.clone(), serde_json::json!({}))]),
        _ => {
            return Ok(Err(
                "edit takes FILE.docx and TOOL ARGS, or --ops OPS.json".into()
            ));
        }
    };
    let out = o.output.clone().unwrap_or_else(|| PathBuf::from(file));
    if !is_docx(&out) {
        return Ok(Err("the output must be a .docx file (give -o)".into()));
    }
    if o.output.is_some() && out.exists() && !o.force {
        bail!("{} exists (use -f to overwrite)", out.display());
    }
    let base = std::env::current_dir().ok();
    let mut session =
        crate::agent::docs_edit::Session::open(Path::new(file), base, o.track.clone())?;
    if o.output.is_none() && session.read_only() {
        bail!("{file} can't be saved in place (it isn't a .docx); give -o NEW.docx");
    }
    for (n, (tool, args)) in ops.iter().enumerate() {
        let result = session
            .run(tool, args)
            .with_context(|| format!("operation {} ({tool})", n + 1))?;
        println!("{result}");
    }
    let bytes = session.save()?;
    super::slides::write_file(&out, &bytes)?;
    println!("saved {}", out.display());
    Ok(Ok(()))
}

/// `kantor docs citations list|refresh|style|import`.
fn citations(o: &Opts) -> Outcome {
    let Some((sub, args)) = o.rest.split_first() else {
        return Ok(Err(
            "citations takes list, refresh, style or import, then FILE.docx".into(),
        ));
    };
    let Some((file, more)) = args.split_first() else {
        return Ok(Err(format!("citations {sub} needs FILE.docx")
            .as_str()
            .into()));
    };
    let path = Path::new(file);
    let mut doc = crate::agent::docs_edit::open(path)?;
    let locale = o.locale.as_deref();
    let save = |doc: &docs_engine::Document| -> Result<()> {
        let out = o.output.clone().unwrap_or_else(|| PathBuf::from(file));
        if !is_docx(&out) {
            bail!("the output must be a .docx file (give -o)");
        }
        if o.output.is_some() && out.exists() && !o.force {
            bail!("{} exists (use -f to overwrite)", out.display());
        }
        if o.output.is_none() && doc.needs_save_as() {
            bail!("{file} can't be saved in place; give -o NEW.docx");
        }
        super::slides::write_file(&out, &doc.to_docx_bytes()?)?;
        println!("saved {}", out.display());
        Ok(())
    };
    match sub.as_str() {
        "list" => {
            if !more.is_empty() {
                return Ok(Err("citations list takes one FILE.docx".into()));
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&crate::agent::docs_edit::citations_json(
                    &doc, locale
                ))?
            );
        }
        "refresh" => {
            if !more.is_empty() {
                return Ok(Err("citations refresh takes one FILE.docx".into()));
            }
            let (_, r) = doc.refresh_citations(docs_engine::Selection::default(), locale)?;
            println!(
                "{} citations, {} changed, {} kept as edited by hand, {} bibliograph{}; {} Word/EndNote citations left as they are",
                r.citations,
                r.changed,
                r.kept,
                r.bibliographies,
                if r.bibliographies == 1 { "y" } else { "ies" },
                r.other
            );
            save(&doc)?;
        }
        "style" => match more {
            [] => {
                let p = doc.citation_prefs(locale);
                println!(
                    "{} ({}){}",
                    kantor_cite::styles::display_name(&p.style),
                    p.style,
                    p.locale.map(|l| format!(", {l}")).unwrap_or_default()
                );
            }
            [style] => {
                let (id, r) = crate::agent::docs_edit::set_citation_style(&mut doc, style, locale)?;
                println!(
                    "style {} ({id}): {} citations, {} changed",
                    kantor_cite::styles::display_name(&id),
                    r.citations,
                    r.changed
                );
                save(&doc)?;
            }
            _ => return Ok(Err("citations style takes FILE.docx and one STYLE".into())),
        },
        "import" => {
            if more.is_empty() {
                return Ok(Err(
                    "citations import needs a .bib, RIS or CSL-JSON file".into()
                ));
            }
            let mut items = Vec::new();
            for f in more {
                items.extend(kantor_cite::import::read_file(Path::new(f))?);
            }
            let n = items.len();
            let added = doc.add_sources(items);
            println!(
                "{n} sources read, {added} new; {} in the document's list",
                doc.sources().len()
            );
            save(&doc)?;
        }
        other => {
            return Ok(Err(format!(
                "citations takes list, refresh, style or import, not {other}"
            )
            .as_str()
            .into()));
        }
    }
    Ok(Ok(()))
}
