//! MCP tool calls (from `kantor mcp`, through [`crate::ipc`]) run here on
//! the main thread: find the document, run the tool through the view's
//! `agent_*` hooks (so edits are undoable, mark the document unsaved and
//! redraw like the user's own) and answer with JSON.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use gpui_kit::*;
use kantor_core::layout::PaneId;
use kantor_core::session::Session;
use serde_json::{Value, json};
use sheets_engine::CellRange;

use crate::agent::path_arg;

/// The Mac App Store build may use only files the user chose (agent tool
/// results stay English).
const SANDBOX_NO_ACCESS: &str = "Kantor isn't allowed to use {} yet: the Mac App Store version of Kantor may only use files and folders the user has chosen. Kantor is now asking the user to grant access; try again once they have, or ask them to open the file in Kantor.";

use super::doc::DocView;
use super::notices::NoticeKind;
use super::{AppKind, Workspace};
use crate::agent::{self, docs, sheets, slides};

const COPIED_SETUP: &str =
    kantor_ui::i18n::tk("Copied: {}  (run it in a terminal; `kantor mcp --print-config` has more)");

/// How long an agent's message stays in the status bar.
const NOTICE_TIME: Duration = Duration::from_secs(6);

fn kind_name(kind: AppKind) -> &'static str {
    match kind {
        AppKind::Sheets => "sheets",
        AppKind::Docs => "docs",
        AppKind::Slides => "slides",
        AppKind::Pdf => "pdf",
        AppKind::Notes => "notes",
        AppKind::Qual => "qual",
    }
}

/// Extensions each app can save to.
fn saves_as(kind: AppKind) -> &'static [&'static str] {
    match kind {
        AppKind::Sheets => &["xlsx", "csv", "tsv"],
        AppKind::Docs => &["docx"],
        AppKind::Slides => &["pptx"],
        // The viewer doesn't write PDFs.
        AppKind::Pdf => &[],
        AppKind::Notes => &["md", "markdown"],
        AppKind::Qual => &["kqual"],
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

impl Workspace {
    /// Run one tool call; errors are messages for the agent.
    pub fn agent_call(
        &mut self,
        tool: &str,
        args: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let args = if args.is_null() { json!({}) } else { args };
        if !args.is_object() {
            return Err("arguments must be an object".into());
        }
        self.dispatch(tool, &args, window, cx)
            .map_err(|e| format!("{e:#}"))
    }

    fn dispatch(
        &mut self,
        tool: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        // Edits and saves of a read-only document are refused.
        let edits_document = tool == "save_document"
            || (["sheets_", "docs_", "slides_", "notes_"]
                .iter()
                .any(|p| tool.starts_with(p))
                && !crate::mcp::tools::is_read_only(tool));
        if edits_document {
            let pane = self.agent_pane(agent::opt_int(args, "document")?)?;
            if self.read_only(pane).is_some() {
                bail!(
                    "document {pane} is read-only in Kantor (locked by someone else, or made read-only by the user); it can be read but not changed"
                );
            }
        }
        match tool {
            "list_documents" => Ok(self.list_documents(cx)),
            "open_document" => self.agent_open(args, window, cx),
            "new_document" => {
                let kind = match agent::req_str(args, "kind")? {
                    "sheets" => AppKind::Sheets,
                    "docs" => AppKind::Docs,
                    "slides" => AppKind::Slides,
                    "notes" => AppKind::Notes,
                    other => bail!("`kind` must be sheets, docs, slides or notes, not \"{other}\""),
                };
                self.launch(kind, None, window, cx);
                let pane = self
                    .focused_pane()
                    .context("the new document didn't open")?;
                self.notice(kantor_ui::i18n::tf("Agent: new {}", &[&kind.name()]), cx);
                Ok(self.doc_json(pane, cx))
            }
            "save_document" => self.agent_save(args, window, cx),
            "activate_document" => {
                let id = agent::req_int(args, "document")?;
                let pane = self.agent_pane(Some(id))?;
                self.show_pane(pane, window, cx);
                Ok(self.doc_json(pane, cx))
            }
            "get_selection" => {
                let (_, view) = self.agent_target(args, None)?;
                Ok(match view {
                    DocView::Sheets(e) => {
                        let v = e.read(cx);
                        v.agent_ready()?;
                        let (sheet, range, active) = v.agent_selection(cx);
                        v.agent_read(cx, |book, _| sheets::selection(book, sheet, range, active))
                    }
                    DocView::Docs(e) => e.read(cx).agent_read(docs::selection),
                    DocView::Slides(e) => e
                        .read(cx)
                        .agent_read(|p, current| json!({"slide": current + 1, "of": p.len()})),
                    DocView::Pdf(e) => {
                        let v = e.read(cx);
                        json!({"page": v.current_page() + 1, "of": v.page_count()})
                    }
                    DocView::Notes(e) => {
                        let v = e.read(cx);
                        let ed = v.editor();
                        let sel = ed.selection();
                        json!({
                            "line": ed.buffer().line_of(sel.head) + 1,
                            "selected_text": ed.selected_text(),
                        })
                    }
                    DocView::Qual(e) => e.read(cx).agent_selection(),
                })
            }
            t if t.starts_with("sheets_") => self.sheets_tool(t, args, window, cx),
            t if t.starts_with("docs_") => self.docs_tool(t, args, window, cx),
            t if t.starts_with("slides_") => self.slides_tool(t, args, window, cx),
            t if t.starts_with("notes_") => self.notes_tool(t, args, cx),
            "hello" => Ok(json!({"app": "kantor", "version": env!("CARGO_PKG_VERSION")})),
            other => bail!("unknown tool {other}"),
        }
    }

    /// Palette: put the `claude mcp add …` command on the clipboard.
    pub(super) fn copy_mcp_setup(&mut self, cx: &mut Context<Self>) {
        let command = crate::mcp::claude_code_command();
        cx.write_to_clipboard(ClipboardItem::new_string(command.clone()));
        self.notice(
            kantor_ui::i18n::fill(kantor_ui::i18n::t(COPIED_SETUP), &[&command]),
            cx,
        );
    }

    // ── documents ──────────────────────────────────────────────────────────

    fn focused_pane(&self) -> Option<PaneId> {
        Some(self.tabs.get(self.active?)?.focused)
    }

    /// Documents in tab order.
    fn all_panes(&self) -> Vec<PaneId> {
        self.tabs.iter().flat_map(|t| t.layout.panes()).collect()
    }

    fn doc_json(&self, pane: PaneId, cx: &App) -> Value {
        let Some(doc) = self.docs.get(&pane) else {
            return Value::Null;
        };
        let v = &doc.view;
        json!({
            "id": pane,
            "kind": kind_name(v.kind()),
            "name": v.doc_name(cx),
            "path": v.path(cx),
            "unsaved_changes": v.is_dirty(cx),
            "in_front": self.focused_pane() == Some(pane),
        })
    }

    fn list_documents(&self, cx: &App) -> Value {
        let docs: Vec<Value> = self
            .all_panes()
            .into_iter()
            .map(|p| self.doc_json(p, cx))
            .collect();
        let hint = if docs.is_empty() {
            "No documents are open; use open_document or new_document."
        } else {
            "Tools act on the document in front unless given `document`."
        };
        json!({"documents": docs, "note": hint})
    }

    fn agent_pane(&self, id: Option<i64>) -> Result<PaneId> {
        match id {
            Some(id) => {
                let pane = u64::try_from(id).ok().filter(|p| self.docs.contains_key(p));
                pane.with_context(|| format!("no open document has id {id}; see list_documents"))
            }
            None => self.focused_pane().context(
                "no document is in front (Kantor shows its Home screen); pass `document`, or use open_document / new_document",
            ),
        }
    }

    /// The document a tool works on, checked to be of app `kind`.
    fn agent_target(&self, args: &Value, kind: Option<AppKind>) -> Result<(PaneId, DocView)> {
        let pane = self.agent_pane(agent::opt_int(args, "document")?)?;
        let view = self.docs[&pane].view.clone();
        if let Some(kind) = kind
            && view.kind() != kind
        {
            bail!(
                "document {pane} is a {} document; this tool works on {} documents",
                view.kind().name(),
                kind.name()
            );
        }
        Ok((pane, view))
    }

    /// Bring `pane`'s tab to front and focus it.
    fn show_pane(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ti) = self.tabs.iter().position(|t| t.layout.contains(pane)) {
            self.tabs[ti].focused = pane;
            self.activate(Some(ti), window, cx);
        }
    }

    /// Show `text` in the status bar for a few seconds, whichever document
    /// is in front.
    pub(super) fn notice(&mut self, text: String, cx: &mut Context<Self>) {
        self.notice_as(text, NoticeKind::Info, cx);
    }

    /// Show `text` in the status bar as `kind` (see
    /// [`super::notices::Notices`]): an info message for a few seconds,
    /// progress until the next message, an error until the user's next
    /// action. Returns its id.
    pub(super) fn notice_as(
        &mut self,
        text: String,
        kind: NoticeKind,
        cx: &mut Context<Self>,
    ) -> u64 {
        let id = self.notices.post(text.into(), kind);
        cx.notify();
        if kind == NoticeKind::Info {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(NOTICE_TIME).await;
                let _ = this.update(cx, |ws, cx| {
                    if ws.notices.expire(id) {
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        id
    }

    /// After an agent edit: the notice, naming the document when it isn't
    /// the one in front.
    fn edited(&mut self, pane: PaneId, what: &str, cx: &mut Context<Self>) {
        let text = if self.focused_pane() == Some(pane) {
            kantor_ui::i18n::tf("Agent: {}", &[&what])
        } else {
            let name = self
                .docs
                .get(&pane)
                .map(|d| d.view.doc_name(cx))
                .unwrap_or_default();
            kantor_ui::i18n::tf("Agent: {} in {}", &[&what, &name])
        };
        self.notice(text, cx);
    }

    fn agent_open(
        &mut self,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let path = path_arg(agent::req_str(args, "path")?)?;
        if !kantor_sandbox::access(&path) {
            // Mac App Store build: ask the user (Grant File Access).
            if let Some(kind) = AppKind::for_path(&path) {
                self.launch(kind, Some(path.clone()), window, cx);
            }
            bail!(
                "{}",
                SANDBOX_NO_ACCESS.replace("{}", &path.display().to_string())
            );
        }
        if !path.is_file() {
            bail!("{} is not a file", path.display());
        }
        let path = path.canonicalize().unwrap_or(path);
        let Some(kind) = AppKind::for_path(&path) else {
            bail!(
                "Kantor can't open {} (use .xlsx, .csv, .ods, .xls, .xlt, .docx, .rtf, .doc, .odt, .wpd, .pptx, .ppt or .odp)",
                path.display()
            );
        };
        // A protected file opens only with its password (checked here, so a
        // wrong one never opens a dialog or an empty tab).
        if matches!(kind, AppKind::Docs | AppKind::Sheets | AppKind::Slides)
            && self.find_path(&path, cx).is_none()
            && kantor_ui::office_password::is_protected(&path)
        {
            let Some(password) = args.get("password").and_then(Value::as_str) else {
                bail!(
                    "{} is password-protected: ask the user for the password and pass it as `password`",
                    path.display()
                );
            };
            let bytes = std::fs::read(&path)?;
            match kantor_crypt::check_password(&bytes, password) {
                Ok(()) => kantor_ui::office_password::remember(&path, password.to_owned()),
                Err(kantor_crypt::Error::WrongPassword | kantor_crypt::Error::PasswordNeeded) => {
                    bail!("the password for {} is incorrect", path.display())
                }
                Err(e) => bail!("couldn't open {}: {e}", path.display()),
            }
        }
        self.launch(kind, Some(path.clone()), window, cx);
        let pane = self.focused_pane().context("the document didn't open")?;
        let opened = self.docs.get(&pane).and_then(|d| d.view.path(cx));
        if opened.as_deref().is_none_or(|p| !same_file(p, &path)) {
            // The view fell back to an empty document; its status says why.
            let why = self
                .docs
                .get(&pane)
                .map(|d| d.view.status(cx))
                .unwrap_or_default();
            if let Some(ti) = self.active {
                self.remove_pane(ti, pane, window, cx);
            }
            bail!("couldn't open {}: {why}", path.display());
        }
        self.notice(
            kantor_ui::i18n::tf("Agent: opened {}", &[&path.display()]),
            cx,
        );
        Ok(self.doc_json(pane, cx))
    }

    fn agent_save(
        &mut self,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let (pane, view) = self.agent_target(args, None)?;
        let path = match agent::opt_str(args, "path")? {
            None => None,
            Some(text) => {
                let mut path = path_arg(text)?;
                let allowed = saves_as(view.kind());
                match path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase)
                {
                    None => {
                        path.set_extension(allowed[0]);
                    }
                    Some(ext) if allowed.contains(&ext.as_str()) => {}
                    Some(ext) => bail!(
                        "a {} document can't be saved as .{ext}; use .{}",
                        view.kind().name(),
                        allowed.join(" or .")
                    ),
                }
                let own = view.path(cx).is_some_and(|p| same_file(&p, &path));
                if path.exists() && !own && !agent::opt_bool(args, "overwrite")?.unwrap_or(false) {
                    bail!(
                        "{} already exists; pass overwrite=true to replace it",
                        path.display()
                    );
                }
                if !kantor_sandbox::access(&path) && !kantor_sandbox::access_dir_of(&path) {
                    // Mac App Store build: ask the user (Grant File Access).
                    kantor_ui::file_access::with_folder_of(path.clone(), window, cx, |_, _, _| {});
                    bail!(
                        "{}",
                        SANDBOX_NO_ACCESS.replace("{}", &path.display().to_string())
                    );
                }
                if !path.parent().is_some_and(Path::is_dir) {
                    bail!("the folder for {} doesn't exist", path.display());
                }
                Some(path)
            }
        };
        let status = match &view {
            DocView::Sheets(e) => e.update(cx, |v, cx| v.agent_save(path.as_deref(), window, cx)),
            DocView::Docs(e) => e.update(cx, |v, cx| v.agent_save(path.as_deref(), window, cx)),
            DocView::Slides(e) => e.update(cx, |v, cx| v.agent_save(path.as_deref(), window, cx)),
            DocView::Pdf(_) => {
                bail!("saving PDFs isn't available to the assistant yet; use Save in Kantor")
            }
            DocView::Notes(e) => e.update(cx, |v, cx| v.agent_save(path.as_deref(), window, cx)),
            DocView::Qual(e) => e.update(cx, |v, cx| v.agent_save(path.as_deref(), window, cx)),
        }?;
        if let Some(p) = view.path(cx) {
            Session::touch_recent(&mut self.recent, &p);
        }
        self.persist(cx);
        self.edited(pane, &status, cx);
        let mut out = self.doc_json(pane, cx);
        out["status"] = json!(status);
        Ok(out)
    }

    // ── Notes ──────────────────────────────────────────────────────────────

    fn notes_tool(&mut self, tool: &str, args: &Value, cx: &mut Context<Self>) -> Result<Value> {
        let (pane, view) = self.agent_target(args, Some(AppKind::Notes))?;
        let DocView::Notes(e) = view else {
            unreachable!("checked by agent_target")
        };
        match tool {
            "notes_read" => {
                let v = e.read(cx);
                let ed = v.editor();
                let headings: Vec<Value> = ed
                    .parsed()
                    .headings
                    .iter()
                    .map(|h| json!({"level": h.level, "line": h.line + 1, "text": h.text}))
                    .collect();
                Ok(json!({
                    "name": v.doc_name(cx),
                    "path": v.path(cx),
                    "text": ed.text(),
                    "lines": ed.buffer().line_count(),
                    "headings": headings,
                }))
            }
            "notes_write" => {
                let text = agent::req_str(args, "text")?.to_owned();
                e.update(cx, |v, cx| v.agent_set_text(&text, cx));
                self.edited(pane, kantor_ui::i18n::t("changed the note"), cx);
                Ok(self.doc_json(pane, cx))
            }
            "notes_replace" => {
                let find = agent::req_str(args, "find")?.to_owned();
                let with = agent::req_str(args, "replace")?.to_owned();
                let all = agent::opt_bool(args, "all")?.unwrap_or(true);
                let n = e.update(cx, |v, cx| v.agent_replace(&find, &with, all, cx));
                if n > 0 {
                    self.edited(pane, kantor_ui::i18n::t("changed the note"), cx);
                }
                Ok(json!({"replaced": n}))
            }
            other => bail!("unknown tool {other}"),
        }
    }

    // ── Sheets ─────────────────────────────────────────────────────────────

    fn sheets_tool(
        &mut self,
        tool: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let (pane, view) = self.agent_target(args, Some(AppKind::Sheets))?;
        let DocView::Sheets(e) = view else {
            unreachable!("checked by agent_target")
        };
        e.read(cx).agent_ready()?;
        let sheet = e
            .read(cx)
            .agent_read(cx, |book, shown| sheets::sheet_index(book, args, shown))?;
        let name = e.read(cx).agent_read(cx, |book, _| {
            book.sheet_names()
                .get(sheet as usize)
                .cloned()
                .unwrap_or_default()
        });
        // `(what, range to show)` and the edit, for the writing tools.
        type Edit = Box<dyn FnOnce(&mut sheets_engine::Workbook) -> Result<()>>;
        let (what, show, edit): (String, Option<CellRange>, Edit) = match tool {
            "sheets_list_sheets" => {
                return Ok(e.read(cx).agent_read(cx, sheets::list_sheets));
            }
            "sheets_read_range" => {
                return e
                    .read(cx)
                    .agent_read(cx, |book, _| sheets::read_range(book, sheet, args));
            }
            "sheets_list" | "sheets_check" | "sheets_macros" => {
                return e.read(cx).agent_read(cx, |book, _| {
                    crate::agent::sheets_author::read_tool(book, tool, args)
                });
            }
            "sheets_edit" => {
                let ops = args.get("ops").cloned().unwrap_or(Value::Null);
                let done = e.update(cx, |v, cx| {
                    v.agent_edit("edited the workbook", None, window, cx, |b| {
                        crate::agent::sheets_author::run_ops(b, &ops, None)
                    })
                })?;
                let what = format!("ran {} sheets tool(s)", done.len());
                self.edited(pane, &what, cx);
                let mut out = json!({"done": what, "results": done});
                if self.focused_pane() != Some(pane) {
                    out["note"] = json!(
                        "This document isn't in front; activate_document shows it to the user."
                    );
                }
                return Ok(out);
            }
            "sheets_select" => {
                let range = sheets::range_arg(args, "range")?;
                self.show_pane(pane, window, cx);
                e.update(cx, |v, cx| v.agent_select(sheet, range, window, cx))?;
                return Ok(json!({"selected": range.name(), "sheet": name}));
            }
            "sheets_write_range" => {
                let plan = sheets::plan_write(args)?;
                let what = format!("wrote {}", plan.range.name());
                let cells = plan.cells;
                (
                    what,
                    Some(plan.range),
                    Box::new(move |b| b.set_inputs(sheet, &cells)),
                )
            }
            "sheets_format" => {
                let plan = sheets::plan_format(args)?;
                let range = plan.range;
                let what = format!("formatted {}", range.name());
                let edit: Edit = Box::new(move |b| {
                    for c in plan.changes {
                        b.set_range_style(sheet, range, c)?;
                    }
                    if let Some(preset) = plan.borders {
                        b.set_range_borders(sheet, range, preset)?;
                    }
                    match plan.merge {
                        Some(true) => b.merge_range(sheet, range)?,
                        Some(false) => {
                            b.unmerge_range(sheet, range)?;
                        }
                        None => {}
                    }
                    Ok(())
                });
                (what, Some(range), edit)
            }
            "sheets_insert_rows" => {
                let row =
                    sheets::row_arg(args, "before_row")?.context("`before_row` is required")?;
                let count = agent::opt_count(args, "count", 1)?.unwrap_or(1).min(10_000) as u32;
                let range = CellRange::rows(row, row + count - 1);
                let what = format!("inserted {count} row(s) at {}", row + 1);
                (
                    what,
                    Some(range),
                    Box::new(move |b| b.insert_rows(sheet, row, count)),
                )
            }
            "sheets_delete_rows" => {
                let first =
                    sheets::row_arg(args, "first_row")?.context("`first_row` is required")?;
                let last = sheets::row_arg(args, "last_row")?.unwrap_or(first);
                if last < first {
                    bail!("`last_row` is before `first_row`");
                }
                let what = format!("deleted rows {}–{}", first + 1, last + 1);
                let show = CellRange::rows(first, first);
                (
                    what,
                    Some(show),
                    Box::new(move |b| b.delete_rows(sheet, first, last)),
                )
            }
            "sheets_insert_columns" => {
                let col = sheets::column_arg(args, "before_column")?
                    .context("`before_column` is required")?;
                let count = agent::opt_count(args, "count", 1)?.unwrap_or(1).min(1_000) as u32;
                let range = CellRange::columns(col, col + count - 1);
                let what = format!(
                    "inserted columns {}",
                    sheets::columns_name(col, col + count - 1)
                );
                (
                    what,
                    Some(range),
                    Box::new(move |b| b.insert_columns(sheet, col, count)),
                )
            }
            "sheets_delete_columns" => {
                let first = sheets::column_arg(args, "first_column")?
                    .context("`first_column` is required")?;
                let last = sheets::column_arg(args, "last_column")?.unwrap_or(first);
                if last < first {
                    bail!("`last_column` is before `first_column`");
                }
                let what = format!("deleted columns {}", sheets::columns_name(first, last));
                let show = CellRange::columns(first, first);
                (
                    what,
                    Some(show),
                    Box::new(move |b| b.delete_columns(sheet, first, last)),
                )
            }
            other => bail!("unknown tool {other}"),
        };
        let show = show.map(|r| (sheet, r));
        e.update(cx, |v, cx| v.agent_edit(&what, show, window, cx, edit))?;
        self.edited(pane, &what, cx);
        let mut out = json!({"done": what, "sheet": name});
        if tool == "sheets_write_range" {
            // Formulas' results, so the agent sees errors such as #NAME?.
            out["values"] = e.read(cx).agent_read(cx, |book, _| {
                let range = show.map(|s| s.1).expect("write shows its range");
                let args = json!({"range": range.name(), "include": "values", "max_cells": 400});
                sheets::read_range(book, sheet, &args).map_or(Value::Null, |r| {
                    if r.get("truncated").is_some() {
                        Value::Null
                    } else {
                        r["values"].clone()
                    }
                })
            });
        }
        if self.focused_pane() != Some(pane) {
            out["note"] =
                json!("This document isn't in front; activate_document shows it to the user.");
        }
        Ok(out)
    }

    // ── Docs ───────────────────────────────────────────────────────────────

    fn docs_tool(
        &mut self,
        tool: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let (pane, view) = self.agent_target(args, Some(AppKind::Docs))?;
        let DocView::Docs(e) = view else {
            unreachable!("checked by agent_target")
        };
        if tool == "docs_get_paragraphs" {
            return e.read(cx).agent_read(|doc, _| docs::paragraphs(doc, args));
        }
        let (what, out) = match tool {
            "docs_insert_paragraphs" => {
                let (after, items) = e
                    .read(cx)
                    .agent_read(|doc, _| docs::plan_insert(doc, args))?;
                let range = e.update(cx, |v, cx| {
                    v.agent_edit("inserted paragraphs", window, cx, |doc, sel| {
                        let range = doc
                            .insert_paragraphs(after, &items, sel)
                            .map_err(anyhow::Error::msg)?;
                        let end = doc.paragraph(range.end - 1).text.len();
                        let shown = docs_engine::Selection {
                            anchor: docs_engine::Position::new(range.start, 0),
                            head: docs_engine::Position::new(range.end - 1, end),
                        };
                        Ok((range, shown))
                    })
                })?;
                let what = format!("inserted {} paragraph(s) at {}", range.len(), range.start);
                (
                    what,
                    json!({"first_index": range.start, "count": range.len()}),
                )
            }
            "docs_replace_paragraph" => {
                let index = usize::try_from(agent::req_int(args, "index")?)
                    .context("`index` must be 0 or more")?;
                let text = agent::req_str(args, "text")?;
                agent::check_len("`text`", text)?;
                let range = e.update(cx, |v, cx| {
                    v.agent_edit("replaced a paragraph", window, cx, |doc, sel| {
                        let range = doc
                            .replace_paragraph_text(index, text, sel)
                            .map_err(anyhow::Error::msg)?;
                        let end = doc.paragraph(range.end - 1).text.len();
                        let shown = docs_engine::Selection {
                            anchor: docs_engine::Position::new(range.start, 0),
                            head: docs_engine::Position::new(range.end - 1, end),
                        };
                        Ok((range, shown))
                    })
                })?;
                (
                    format!("replaced paragraph {index}"),
                    json!({"first_index": range.start, "count": range.len()}),
                )
            }
            "docs_delete_paragraphs" => {
                let index = usize::try_from(agent::req_int(args, "index")?)
                    .context("`index` must be 0 or more")?;
                let count = agent::opt_count(args, "count", 1)?.unwrap_or(1) as usize;
                e.update(cx, |v, cx| {
                    v.agent_edit("deleted paragraphs", window, cx, |doc, sel| {
                        doc.delete_paragraphs(index, count, sel)
                            .map_err(anyhow::Error::msg)?;
                        let at = index.min(doc.len() - 1);
                        Ok((
                            (),
                            docs_engine::Selection::caret(docs_engine::Position::new(at, 0)),
                        ))
                    })
                })?;
                (
                    format!("deleted {count} paragraph(s) at {index}"),
                    json!({"paragraphs_now": e.read(cx).agent_read(|d, _| d.len())}),
                )
            }
            "docs_find_replace" => {
                let n = e.update(cx, |v, cx| {
                    v.agent_edit("replaced text", window, cx, |doc, sel| {
                        docs::find_replace(doc, sel, args)
                    })
                })?;
                if n == 0 {
                    return Ok(json!({"replaced": 0}));
                }
                (format!("replaced {n} match(es)"), json!({"replaced": n}))
            }
            other => bail!("unknown tool {other}"),
        };
        self.edited(pane, &what, cx);
        let mut out = out;
        out["done"] = json!(what);
        if self.focused_pane() != Some(pane) {
            out["note"] =
                json!("This document isn't in front; activate_document shows it to the user.");
        }
        Ok(out)
    }

    // ── Slides ─────────────────────────────────────────────────────────────

    fn slides_tool(
        &mut self,
        tool: &str,
        args: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let (pane, view) = self.agent_target(args, Some(AppKind::Slides))?;
        let DocView::Slides(e) = view else {
            unreachable!("checked by agent_target")
        };
        let (what, out) = match tool {
            "slides_list" => return Ok(e.read(cx).agent_read(slides::list)),
            "slides_check" => {
                return e
                    .read(cx)
                    .agent_read(|p, _| crate::agent::slides_check::tool(p, args));
            }
            "slides_go_to" => {
                let i = e
                    .read(cx)
                    .agent_read(|p, _| slides::slide_arg(p, args, "slide"))?;
                self.show_pane(pane, window, cx);
                e.update(cx, |v, cx| v.agent_go_to(i, cx));
                return Ok(json!({"slide": i + 1}));
            }
            t if crate::agent::slides_author::EDIT_TOOLS.contains(&t) => {
                let (what, out) = e.update(cx, |v, cx| {
                    v.agent_edit("changed the presentation", window, cx, |p, _| {
                        let (what, out, focus) =
                            crate::agent::slides_author::run_tool(p, t, args, None)?;
                        Ok(((what, out), focus))
                    })
                })?;
                (what, out)
            }
            other => bail!("unknown tool {other}"),
        };
        self.edited(pane, &what, cx);
        let mut out = out;
        out["done"] = json!(what);
        if self.focused_pane() != Some(pane) {
            out["note"] =
                json!("This document isn't in front; activate_document shows it to the user.");
        }
        Ok(out)
    }
}
