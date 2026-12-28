//! The running app as the MCP server's [`Backend`]: tool calls go over
//! the instance's socket (see [`crate::ipc`]). If no Kantor is running,
//! the first call starts one (unless `--no-launch`) and waits for it.

use std::io::{BufReader, Write as _};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::protocol::Backend;
use crate::ipc;

/// How long a freshly started Kantor gets to open its socket.
const LAUNCH_WAIT: Duration = Duration::from_secs(20);

struct Conn {
    reader: BufReader<ipc::Stream>,
    writer: ipc::Stream,
}

pub struct AppClient {
    conn: Option<Conn>,
    next_id: u64,
    launch: bool,
}

impl AppClient {
    pub fn new(launch: bool) -> Self {
        Self {
            conn: None,
            next_id: 1,
            launch,
        }
    }

    fn dir() -> Result<PathBuf, String> {
        ipc::socket_dir()
            .ok_or_else(|| "can't tell where Kantor's socket is: HOME is not set".into())
    }

    /// Connect to the newest running instance.
    fn find() -> Option<Conn> {
        let dir = Self::dir().ok()?;
        ipc::sockets_in(&dir).into_iter().find_map(|path| {
            let stream = ipc::connect(&path).ok()?;
            // Above the app's own reply timeout, so its message arrives.
            stream
                .set_read_timeout(Some(ipc::REPLY_TIMEOUT + Duration::from_secs(10)))
                .ok()?;
            Some(Conn {
                reader: BufReader::new(stream.try_clone().ok()?),
                writer: stream,
            })
        })
    }

    fn connect(&mut self) -> Result<&mut Conn, String> {
        if self.conn.is_none() {
            self.conn = match Self::find() {
                Some(conn) => Some(conn),
                None if self.launch => Some(Self::launch()?),
                None => {
                    return Err(
                        "Kantor isn't running. Ask the user to start Kantor, then try again."
                            .into(),
                    );
                }
            };
        }
        Ok(self.conn.as_mut().expect("just connected"))
    }

    /// Start Kantor (detached, its Home screen and last session) and wait
    /// for its socket.
    fn launch() -> Result<Conn, String> {
        let exe = super::exe_path().map_err(|e| format!("can't find the kantor binary: {e}"))?;
        log::info!("starting {}", exe.display());
        let mut cmd = std::process::Command::new(&exe);
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: outlives this
            // `kantor mcp`, and the agent's Ctrl+C doesn't reach it.
            cmd.creation_flags(0x0000_0008 | 0x0000_0200);
        }
        cmd.spawn()
            .map_err(|e| format!("can't start Kantor ({}): {e}", exe.display()))?;
        let start = Instant::now();
        while start.elapsed() < LAUNCH_WAIT {
            std::thread::sleep(Duration::from_millis(200));
            if let Some(conn) = Self::find() {
                return Ok(conn);
            }
        }
        Err("started Kantor, but it didn't become ready within 20 seconds (no display?)".into())
    }

    fn round_trip(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let conn = self.connect()?;
        let line = json!({"id": id, "tool": tool, "args": args}).to_string();
        let sent = writeln!(conn.writer, "{line}").and_then(|()| conn.writer.flush());
        if let Err(e) = sent {
            self.conn = None;
            return Err(format!("lost the connection to Kantor ({e}); try again"));
        }
        let reply = match ipc::read_line(&mut conn.reader, ipc::MAX_MESSAGE) {
            Ok(Some(reply)) => reply,
            Ok(None) => {
                self.conn = None;
                return Err("Kantor closed the connection (did it quit?)".into());
            }
            Err(e) => {
                self.conn = None;
                return Err(format!("no answer from Kantor: {e}"));
            }
        };
        let reply: Value =
            serde_json::from_str(&reply).map_err(|e| format!("bad answer from Kantor: {e}"))?;
        if let Some(error) = reply.get("error").and_then(Value::as_str) {
            return Err(error.to_owned());
        }
        Ok(reply.get("result").cloned().unwrap_or(Value::Null))
    }
}

/// `slides_build`: write the deck's `.pptx` here, without the app.
pub fn build_deck(args: &Value) -> Result<Value, String> {
    let run = || -> anyhow::Result<Value> {
        use anyhow::{Context as _, bail};
        let thesis = crate::agent::opt_str(args, "from_thesis")?;
        let deck = args.get("deck").filter(|d| !d.is_null());
        if thesis.is_none() && deck.is_none() {
            bail!("give `deck` (or `from_thesis`, a thesis .docx)");
        }
        let path = crate::agent::path_arg(crate::agent::req_str(args, "path")?)?;
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pptx"))
        {
            bail!("`path` must end in .pptx");
        }
        let base = crate::agent::opt_str(args, "base_dir")?
            .map(crate::agent::path_arg)
            .transpose()?;
        let overwrite = crate::agent::opt_bool(args, "overwrite")?.unwrap_or(false);
        if path.exists() && !overwrite {
            bail!(
                "{} exists; pass overwrite=true to replace it",
                path.display()
            );
        }
        let p = match (thesis, deck) {
            (Some(t), _) => {
                let opts = crate::agent::slides_thesis::Options {
                    lang: crate::agent::opt_str(args, "lang")?.map(str::to_owned),
                    look: crate::agent::opt_str(args, "look")?
                        .unwrap_or("editorial")
                        .to_owned(),
                    slides: crate::agent::opt_count(args, "slides", 1)?
                        .map_or(crate::agent::slides_thesis::DEFAULT_SLIDES, |n| n as usize),
                };
                let file = crate::agent::path_arg(t)?;
                let doc = docs_engine::Document::open(&file)
                    .with_context(|| format!("can't open {}", file.display()))?;
                let profile = crate::agent::slides_thesis::profile_of(&doc);
                crate::agent::slides_thesis::build(&doc, &profile, &opts)?.0
            }
            (None, Some(deck)) => crate::agent::slides_author::build(deck, base.as_deref())?,
            (None, None) => unreachable!(),
        };
        let bytes = p.to_bytes()?;
        crate::cli::slides::write_file(&path, &bytes)?;
        Ok(json!({"path": path, "slides": p.len(), "bytes": bytes.len()}))
    };
    run().map_err(|e| format!("{e:#}"))
}

/// `sheets_build`: write the workbook's `.xlsx` here, without the app.
pub fn build_book(args: &Value) -> Result<Value, String> {
    let run = || -> anyhow::Result<Value> {
        use anyhow::{Context as _, bail};
        let desc = args.get("workbook").context("`workbook` is required")?;
        let path = crate::agent::path_arg(crate::agent::req_str(args, "path")?)?;
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
        {
            bail!("`path` must end in .xlsx");
        }
        let overwrite = crate::agent::opt_bool(args, "overwrite")?.unwrap_or(false);
        if path.exists() && !overwrite {
            bail!(
                "{} exists; pass overwrite=true to replace it",
                path.display()
            );
        }
        let book = crate::agent::sheets_author::build(desc, None)?;
        let bytes = crate::agent::sheets_author::to_bytes(&book)?;
        crate::cli::slides::write_file(&path, &bytes)?;
        let check = crate::agent::sheets_check::check(&book, None).json();
        Ok(
            json!({"path": path, "sheets": book.sheet_names(), "bytes": bytes.len(),
            "errors": check["errors"], "warnings": check["warnings"]}),
        )
    };
    run().map_err(|e| format!("{e:#}"))
}

/// `sheets_list` / `sheets_check` with a `path`: read the file without the
/// app.
fn sheets_file(tool: &str, args: &Value) -> Result<Value, String> {
    let go = || -> anyhow::Result<Value> {
        let path = crate::agent::path_arg(crate::agent::req_str(args, "path")?)?;
        if !path.is_file() {
            anyhow::bail!("{} is not a file", path.display());
        }
        let book = sheets_engine::Workbook::open(&path)?;
        let mut out = crate::agent::sheets_author::read_tool(&book, tool, args)?;
        out["file"] = json!(path.display().to_string());
        Ok(out)
    };
    go().map_err(|e| format!("{e:#}"))
}

/// `docs_build`: write the document here, without the app.
pub fn build_doc(args: &Value) -> Result<Value, String> {
    let run = || -> anyhow::Result<Value> {
        use anyhow::{Context as _, bail};
        let doc = args.get("doc").context("`doc` is required")?;
        let path = crate::agent::path_arg(crate::agent::req_str(args, "path")?)?;
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
        {
            bail!("`path` must end in .docx");
        }
        let base = crate::agent::opt_str(args, "base_dir")?
            .map(crate::agent::path_arg)
            .transpose()?;
        let overwrite = crate::agent::opt_bool(args, "overwrite")?.unwrap_or(false);
        if path.exists() && !overwrite {
            bail!(
                "{} exists; pass overwrite=true to replace it",
                path.display()
            );
        }
        let built = crate::agent::docs_author::build(doc, base.as_deref())?;
        crate::cli::slides::write_file(&path, &built.bytes)?;
        Ok(
            json!({"path": path, "pages": built.pages, "bytes": built.bytes.len(), "notes": built.warnings}),
        )
    };
    run().map_err(|e| format!("{e:#}"))
}

/// `docs_edit`: revise a file here, without the app.
pub fn edit_doc(args: &Value) -> Result<Value, String> {
    let run = || -> anyhow::Result<Value> {
        use anyhow::{Context as _, bail};
        let path = crate::agent::path_arg(crate::agent::req_str(args, "path")?)?;
        let out = match crate::agent::opt_str(args, "output")? {
            Some(o) => crate::agent::path_arg(o)?,
            None => path.clone(),
        };
        if !out
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
        {
            bail!("the output must be a .docx file");
        }
        let overwrite = crate::agent::opt_bool(args, "overwrite")?.unwrap_or(false);
        if out != path && out.exists() && !overwrite {
            bail!(
                "{} exists; pass overwrite=true to replace it",
                out.display()
            );
        }
        let ops = crate::agent::docs_edit::ops_of(args.get("ops").context("`ops` is required")?)?;
        let base = crate::agent::opt_str(args, "base_dir")?
            .map(crate::agent::path_arg)
            .transpose()?;
        let track = crate::agent::opt_str(args, "track")?.map(str::to_owned);
        let mut s = crate::agent::docs_edit::Session::open(&path, base, track)?;
        if out == path && s.read_only() {
            bail!("{} isn't a .docx: give `output`", path.display());
        }
        let mut results = Vec::new();
        for (n, (tool, a)) in ops.iter().enumerate() {
            results.push(
                s.run(tool, a)
                    .with_context(|| format!("operation {} ({tool})", n + 1))?,
            );
        }
        let bytes = s.save()?;
        crate::cli::slides::write_file(&out, &bytes)?;
        Ok(json!({"path": out, "results": results}))
    };
    run().map_err(|e| format!("{e:#}"))
}

/// `docs_check`: check a file here, without the app.
pub fn check_doc(args: &Value) -> Result<Value, String> {
    let run = || -> anyhow::Result<Value> {
        let path = crate::agent::path_arg(crate::agent::req_str(args, "path")?)?;
        let doc = crate::agent::docs_edit::open(&path)?;
        // A thesis format: `thesis` is a profile id, a profile file, or
        // true for the document's own.
        let thesis = match args.get("thesis") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => None,
            Some(Value::Bool(true)) => Some(None),
            Some(Value::String(s)) => Some(Some(s.clone())),
            Some(_) => anyhow::bail!(
                "`thesis` is true or a profile (skripsi, tesis, thesis, a .json file)"
            ),
        };
        let mut out = match thesis {
            Some(p) => {
                let p = p.map(|p| {
                    if p.ends_with(".json") {
                        crate::agent::path_arg(&p).map(|x| x.display().to_string())
                    } else {
                        Ok(p)
                    }
                });
                let p = p.transpose()?;
                let profile = crate::agent::docs_thesis::profile_for(&doc, p.as_deref())?;
                crate::agent::docs_thesis::report(&doc, &profile)
            }
            None => crate::agent::docs_check::check(&doc).json(),
        };
        out["file"] = json!(path.display().to_string());
        if crate::agent::opt_bool(args, "outline")? == Some(true) {
            out["outline"] = crate::agent::docs_list::outline(&doc);
        }
        Ok(out)
    };
    run().map_err(|e| format!("{e:#}"))
}

/// `mail_merge`: run the merge here, without the app.
pub fn mail_merge(args: &Value) -> Result<Value, String> {
    use crate::cli::merge::{App, Request, run};
    let go = || -> anyhow::Result<Value> {
        use anyhow::bail;
        let a = crate::agent::req_str(args, "template")?;
        let template = crate::agent::path_arg(a)?;
        let path = |k: &str| -> anyhow::Result<Option<std::path::PathBuf>> {
            crate::agent::opt_str(args, k)?
                .map(crate::agent::path_arg)
                .transpose()
        };
        let app = match template
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "pptx" => App::Slides,
            "xlsx" => App::Sheets,
            "docx" | "docm" | "dotx" | "doc" | "dot" | "rtf" | "odt" | "ott" | "wpd" | "wp"
            | "wp5" | "wp6" => App::Docs,
            _ => bail!("the template must be a .docx, .pptx or .xlsx file"),
        };
        let strings = |k: &str| -> Vec<String> {
            args.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default()
        };
        let formats = strings("formats");
        let sheet = match args.get("sheet") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Number(n)) => Some(n.to_string()),
            _ => None,
        };
        let req = Request {
            template,
            data: path("data")?,
            sheet,
            header_row: args
                .get("header_row")
                .and_then(Value::as_u64)
                .map(|n| n.max(1) as u32),
            filters: strings("where"),
            sort: strings("sort"),
            dir: path("output_dir")?,
            native: formats.iter().any(|f| f != "pdf"),
            pdf: formats.iter().any(|f| f == "pdf"),
            name: crate::agent::opt_str(args, "name")?.map(str::to_owned),
            single: path("single")?,
            force: crate::agent::opt_bool(args, "overwrite")?.unwrap_or(false),
        };
        if req.dir.is_none() && req.single.is_none() {
            bail!("give `output_dir` (or `single` for one merged .docx)");
        }
        if req.data.is_none() && app != App::Docs {
            bail!("give `data`, the workbook or CSV file");
        }
        let mut engine = None;
        let report = run(app, &req, &mut engine)?;
        Ok(json!({
            "records": report.records,
            "files": report.files,
            "notes": report.notes,
        }))
    };
    go().map_err(|e| format!("{e:#}"))
}

/// `pls_run` with `check: true`: a model against a data file.
fn pls_check(args: &Value) -> Result<Value, String> {
    let go = || -> anyhow::Result<Value> {
        use anyhow::Context as _;
        let pls = crate::agent::pls::Settings::from_args(args)?;
        let model =
            crate::agent::pls::model_from(args.get("model").context("`model` is required")?, None)?;
        let opts = pls.options(&model)?;
        let data = crate::agent::path_arg(crate::agent::req_str(args, "data")?)?;
        let sheet = crate::agent::pls::sheet_arg(args);
        let mut loaded = crate::agent::pls::read_data(
            &data,
            sheet.as_deref(),
            crate::agent::opt_str(args, "range")?,
        )?;
        loaded.code_groups(&opts);
        Ok(crate::agent::pls::check_json(&loaded, &model, &opts))
    };
    go().map_err(|e| format!("{e:#}"))
}

/// `slides_check` with a `path`: check the file without the app.
fn check_file(args: &Value) -> Result<Value, String> {
    let go = || -> anyhow::Result<Value> {
        let path = crate::agent::path_arg(crate::agent::req_str(args, "path")?)?;
        if !path.is_file() {
            anyhow::bail!("{} is not a file", path.display());
        }
        let pres = slides_engine::Presentation::open(&path)?;
        let mut out = crate::agent::slides_check::tool(&pres, args)?;
        out["file"] = json!(path.display().to_string());
        Ok(out)
    };
    go().map_err(|e| format!("{e:#}"))
}

impl Backend for AppClient {
    fn call(&mut self, tool: &str, args: Value) -> Result<Value, String> {
        if tool == "mail_merge" {
            return mail_merge(&args);
        }
        if matches!(tool, "history_list" | "history_compare") {
            return crate::agent::history::mcp_tool(tool, &args);
        }
        if tool == "pls_run" {
            if crate::agent::sem::wants_cb_sem(&args, None) {
                return crate::agent::sem::run_tool(&args, None).map_err(|e| format!("{e:#}"));
            }
            if args.get("check").and_then(Value::as_bool) == Some(true) {
                return pls_check(&args);
            }
            return crate::agent::pls::run_tool(&args, None).map_err(|e| format!("{e:#}"));
        }
        if tool == "stats_run" {
            return crate::agent::stats::run_tool(&args, None).map_err(|e| format!("{e:#}"));
        }
        if tool == "qual_run" {
            return crate::agent::qual::run_tool(&args).map_err(|e| format!("{e:#}"));
        }
        if tool == "stats_import_survey" {
            return crate::agent::survey::run_tool(&args).map_err(|e| format!("{e:#}"));
        }
        if tool == "slides_check" && args.get("path").is_some_and(|p| !p.is_null()) {
            return check_file(&args);
        }
        if matches!(tool, "sheets_list" | "sheets_check" | "sheets_macros")
            && args.get("path").is_some_and(|p| !p.is_null())
        {
            return sheets_file(tool, &args);
        }
        if tool == "sheets_build" {
            let mut out = build_book(&args)?;
            if args.get("open").and_then(Value::as_bool) == Some(true) {
                let opened = self.call("open_document", json!({"path": out["path"]}))?;
                out["opened"] = opened;
            }
            return Ok(out);
        }
        match tool {
            "docs_edit" => return edit_doc(&args),
            "docs_check" => return check_doc(&args),
            "docs_build" => {
                let mut out = build_doc(&args)?;
                if args.get("open").and_then(Value::as_bool) == Some(true) {
                    let opened = self.call("open_document", json!({"path": out["path"]}))?;
                    out["opened"] = opened;
                }
                return Ok(out);
            }
            _ => {}
        }
        if tool == "slides_build" {
            let mut out = build_deck(&args)?;
            if args.get("open").and_then(Value::as_bool) == Some(true) {
                let opened = self.call("open_document", json!({"path": out["path"]}))?;
                out["opened"] = opened;
            }
            return Ok(out);
        }
        // A connection to an instance that has quit since the last call
        // fails on first use; one fresh connection is tried (that instance
        // is gone, so nothing runs twice). A timeout is not retried.
        let had_conn = self.conn.is_some();
        match self.round_trip(tool, &args) {
            Err(e) if had_conn && self.conn.is_none() && !e.starts_with("no answer") => {
                self.round_trip(tool, &args)
            }
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn slides_build_writes_a_deck_and_keeps_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deck.pptx");
        let args = json!({
            "path": path,
            "deck": {"units": "in", "slides": [{"title": "Hello", "elements": [
                {"type": "shape", "geometry": "chevron", "x": 1, "y": 2, "w": 3, "h": 1, "text": "Go"}
            ]}]},
        });
        let out = build_deck(&args).unwrap();
        assert_eq!(out["slides"], 1);
        let first = std::fs::read(&path).unwrap();
        assert!(build_deck(&args).unwrap_err().contains("overwrite"));
        let mut again = args.clone();
        again["overwrite"] = json!(true);
        build_deck(&again).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), first);
        let mut bad = args.clone();
        bad["path"] = json!("relative.pptx");
        assert!(build_deck(&bad).is_err());
    }

    #[std::prelude::v1::test]
    fn docs_build_edit_and_check_work_on_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.docx");
        let args = json!({"path": path, "doc": {"blocks": [{"h1": "Hello"}, "World. TBD"]}});
        let out = build_doc(&args).unwrap();
        assert_eq!(out["pages"], 1);
        assert!(build_doc(&args).unwrap_err().contains("overwrite"));
        let edited = edit_doc(&json!({"path": path, "ops": [
            {"tool": "find_replace", "args": {"find": "TBD", "replace": "soon"}},
            {"tool": "insert_blocks", "args": {"after_heading": "Hello", "blocks": ["Inserted."]}}
        ]}))
        .unwrap();
        assert_eq!(edited["results"].as_array().unwrap().len(), 2);
        let c = check_doc(&json!({"path": path, "outline": true})).unwrap();
        assert_eq!(c["errors"], 0, "{c}");
        assert_eq!(c["outline"]["headings"][0]["text"], "Hello");
        for t in ["docs_build", "docs_edit", "docs_check"] {
            assert!(super::super::tools::exists(t));
        }
    }

    #[std::prelude::v1::test]
    fn every_slides_editing_tool_is_offered() {
        for t in crate::agent::slides_author::EDIT_TOOLS {
            assert!(super::super::tools::exists(t), "{t}");
        }
        assert!(super::super::tools::exists("slides_build"));
        assert!(super::super::tools::exists("slides_check"));
    }

    #[std::prelude::v1::test]
    fn slides_check_reads_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deck.pptx");
        build_deck(&json!({
            "path": path,
            "deck": {"units": "in", "slides": [{"title": "Hi", "elements": [
                {"type": "text", "x": 20, "y": 1, "w": 2, "h": 1, "text": "Lost"}
            ]}]},
        }))
        .unwrap();
        let out = check_file(&json!({"path": path})).unwrap();
        assert!(out["errors"].as_u64().unwrap() >= 1, "{out}");
        assert!(
            out["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["check"] == "off_slide")
        );
        assert!(check_file(&json!({"path": path, "slide": 3})).is_err());
    }
}
