//! The version history tools (ADR 0010) for agents: `history_list` and
//! `history_compare` over MCP (`mcp/client.rs`), `history` and `compare` in
//! Paparan AI's work folder (`harness`). Read-only on the history store:
//! nothing here restores, names or deletes versions.
//!
//! Callers check where files may be read and written (absolute paths over
//! MCP, the work folder in the harness); this module takes the store as an
//! argument so tests use their own.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use kantor_history::{Recognition, Store, Version};
use serde_json::{Value, json};

use crate::cli::history::{find_version, kind_name, local_time, manifest_of};

/// Versions `list` returns unless asked for more (newest first).
pub const DEFAULT_LIMIT: usize = 50;

/// What `file` is to the history, in a word.
fn state(rec: &Recognition) -> &'static str {
    match rec {
        Recognition::Unknown => "unknown",
        Recognition::Current { .. } => "current",
        Recognition::Older { .. } => "older",
        Recognition::NewerCopy { .. } => "newer-copy",
        Recognition::EditedElsewhere { .. } => "edited-elsewhere",
    }
}

/// The same in a sentence.
fn describe(rec: &Recognition) -> String {
    match rec {
        Recognition::Unknown => {
            "The file has no version history on this computer (Kantor keeps a version each time it saves a .docx, .xlsx or .pptx).".to_owned()
        }
        Recognition::Current { version, .. } => format!(
            "The file is the newest version ({}, saved {}).",
            version.id,
            local_time(version.time)
        ),
        Recognition::Older {
            version, newest, ..
        } => format!(
            "The file is an older version ({}, saved {}); the newest is {} (saved {}).",
            version.id,
            local_time(version.time),
            newest.id,
            local_time(newest.time)
        ),
        Recognition::NewerCopy { base, .. } => match base {
            Some(b) => format!(
                "The file is a copy saved in Kantor elsewhere (another computer or person), from version {} (saved {}).",
                b.id,
                local_time(b.time)
            ),
            None => "The file is a copy of this document saved in Kantor elsewhere.".to_owned(),
        },
        Recognition::EditedElsewhere { since, .. } => format!(
            "The file was changed in another program since version {} (saved {}).",
            since.id,
            local_time(since.time)
        ),
    }
}

/// `history_list`: the versions of `file`'s document, newest first (at most
/// `limit`), and what `file` is among them.
pub fn list(store: &Store, file: &Path, limit: Option<usize>) -> Result<Value> {
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let rec = kantor_history::recognize(store, &bytes)?;
    let mut out = json!({
        "file": file.display().to_string(),
        "state": state(&rec),
        "message": describe(&rec),
    });
    let file_version = match &rec {
        Recognition::Current { version, .. } | Recognition::Older { version, .. } => {
            Some(version.id.clone())
        }
        _ => None,
    };
    let based_on = match &rec {
        Recognition::EditedElsewhere { since, .. } => Some(since.id.clone()),
        Recognition::NewerCopy { base, .. } => base.as_ref().map(|b| b.id.clone()),
        _ => None,
    };
    out["file_version"] = json!(file_version);
    out["based_on"] = json!(based_on);
    let Some(m) = rec.manifest() else {
        out["versions"] = json!([]);
        return Ok(out);
    };
    let limit = limit.unwrap_or(DEFAULT_LIMIT).max(1);
    let mut versions: Vec<&Version> = m.versions.iter().collect();
    versions.sort_by_key(|v| std::cmp::Reverse(v.time));
    out["document"] = json!(m.lineage);
    out["title"] = json!(m.title);
    out["newest"] = json!(m.newest().map(|v| v.id.clone()));
    out["total"] = json!(versions.len());
    out["versions"] = versions
        .iter()
        .take(limit)
        .map(|v| {
            json!({
                "id": v.id,
                "time": v.time,
                "local_time": local_time(v.time),
                "label": v.label,
                "kind": kind_name(v.kind),
                "author": v.author,
                "bytes": v.len,
                "is_file": file_version.as_deref() == Some(v.id.as_str()),
            })
        })
        .collect();
    if versions.len() > limit {
        out["more"] = json!(versions.len() - limit);
    }
    Ok(out)
}

/// What `history_compare` compares.
#[derive(Debug, Default)]
pub struct CompareRequest {
    /// The document: its history, and the newer side unless `new` is set.
    pub path: PathBuf,
    /// The older side: a version of `path`'s document (an ID, the start of
    /// one, or `newest`)…
    pub old: Option<String>,
    /// …or another file.
    pub old_path: Option<PathBuf>,
    /// The newer side as a version; `None`: the file at `path`.
    pub new: Option<String>,
    /// Where to write the comparison file.
    pub out: Option<PathBuf>,
    pub overwrite: bool,
}

/// A folder the app's history hook ignores (`workspace/history.rs`), so the
/// comparison file written there isn't kept as a version of the document
/// it was made from; removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Scratch> {
        let root = crate::workspace::history::versions_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("kantor-versions"))
            .join("tools");
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or_default();
        let dir = root.join(format!(
            "{}-{}-{nanos}",
            std::process::id(),
            kantor_history::id::now_secs()
        ));
        std::fs::create_dir_all(&dir).with_context(|| format!("making {}", dir.display()))?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// One side of a comparison, as the result describes it.
fn version_side(v: &Version) -> Value {
    json!({"version": v.id, "time": v.time, "local_time": local_time(v.time), "label": v.label})
}

/// `history_compare`: the changes from the older side to the newer one,
/// and the comparison file at `out` when asked.
pub fn compare(store: &Store, req: &CompareRequest) -> Result<Value> {
    let path = &req.path;
    if !path.is_file() {
        bail!("{} is not a file", path.display());
    }
    let kind = crate::compare::Kind::of(path).with_context(|| {
        format!(
            "{}: only .docx, .xlsx and .pptx files have versions to compare",
            path.display()
        )
    })?;
    // The extension the versions are written with (keeps .docm a .docm).
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| kind.extension().to_owned());
    if let Some(out) = &req.out {
        let out_ext = out
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase());
        if crate::compare::Kind::of(out) != Some(kind) {
            bail!(
                "`out` must be a .{} file (got {})",
                kind.extension(),
                out_ext.map_or("no extension".to_owned(), |e| format!(".{e}"))
            );
        }
        let inputs = std::iter::once(path.as_path()).chain(req.old_path.as_deref());
        for input in inputs {
            if same_file(out, input) {
                bail!(
                    "`out` is one of the files compared ({}); write the comparison to a new file",
                    out.display()
                );
            }
        }
        if out.exists() && !req.overwrite {
            bail!(
                "{} exists; pass overwrite=true to replace it",
                out.display()
            );
        }
        if !out.parent().is_some_and(Path::is_dir) {
            bail!("the folder for {} doesn't exist", out.display());
        }
    }
    let scratch = Scratch::new()?;
    let (old_file, old_side, new_file, new_side) = match (&req.old, &req.old_path) {
        (Some(_), Some(_)) => bail!("give `old` (a version) or `old_path` (a file), not both"),
        (None, None) => {
            bail!(
                "give `old`: the version to compare from (history_list shows them), or `old_path`: another file"
            )
        }
        (None, Some(other)) => {
            if req.new.is_some() {
                bail!(
                    "`new` goes with `old` (two versions); with `old_path` the file at `path` is the newer side"
                );
            }
            if !other.is_file() {
                bail!("{} is not a file", other.display());
            }
            (
                other.clone(),
                json!({"file": other.display().to_string()}),
                path.clone(),
                json!({"file": path.display().to_string()}),
            )
        }
        (Some(old), None) => {
            let m = manifest_of(store, path)?;
            let write = |v: &Version, side: &str| -> Result<PathBuf> {
                let bytes = store.read(&m.lineage, &v.id)?;
                let to = scratch.0.join(format!("{side}.{ext}"));
                std::fs::write(&to, bytes).with_context(|| format!("writing {}", to.display()))?;
                Ok(to)
            };
            let ov = find_version(&m, old)?;
            let old_file = write(ov, "old")?;
            match &req.new {
                Some(new) => {
                    let nv = find_version(&m, new)?;
                    (
                        old_file,
                        version_side(ov),
                        write(nv, "new")?,
                        version_side(nv),
                    )
                }
                None => (
                    old_file,
                    version_side(ov),
                    path.clone(),
                    json!({"file": path.display().to_string()}),
                ),
            }
        }
    };
    let cmp = crate::compare::compare_files(&old_file, &new_file)?;
    let mut out = json!({
        "old": old_side,
        "new": new_side,
        "identical": cmp.identical,
        "summary": cmp.summary,
        "changes": cmp.json,
    });
    if let Some(to) = &req.out {
        // Written in the scratch folder (no version kept), then copied.
        let tmp = scratch.0.join(format!("comparison.{}", kind.extension()));
        cmp.write(&tmp)?;
        std::fs::copy(&tmp, to).with_context(|| format!("writing {}", to.display()))?;
        out["out"] = json!(to.display().to_string());
    }
    Ok(out)
}

/// `history_list` and `history_compare` over MCP (`kantor mcp`, outside the
/// app): absolute paths, the store in the data directory.
pub fn mcp_tool(tool: &str, args: &Value) -> Result<Value, String> {
    let go = || -> Result<Value> {
        if kantor_core::SANDBOXED {
            // As `kantor history` / `kantor diff`: the App Store sandbox
            // opens only files the user chose in Kantor's own windows.
            bail!(
                "{tool} isn't available in the Mac App Store version of Kantor: its sandbox lets Kantor open only files the user chooses in Kantor's own windows. The user can see and compare versions in Kantor's Versions panel."
            );
        }
        let store = Store::open_default().context("no data directory for the version history")?;
        mcp_tool_with(&store, tool, args)
    };
    go().map_err(|e| format!("{e:#}"))
}

fn mcp_tool_with(store: &Store, tool: &str, args: &Value) -> Result<Value> {
    use super::{opt_bool, opt_int, opt_str, path_arg, req_str};
    let path = path_arg(req_str(args, "path")?)?;
    match tool {
        "history_list" => {
            let limit = opt_int(args, "limit")?.map(|n| n.clamp(1, 10_000) as usize);
            list(store, &path, limit)
        }
        "history_compare" => {
            let req = CompareRequest {
                path,
                old: opt_str(args, "old")?.map(str::to_owned),
                old_path: opt_str(args, "old_path")?.map(path_arg).transpose()?,
                new: opt_str(args, "new")?.map(str::to_owned),
                out: opt_str(args, "out")?.map(path_arg).transpose()?,
                overwrite: opt_bool(args, "overwrite")?.unwrap_or(false),
            };
            compare(store, &req)
        }
        other => bail!("unknown tool {other}"),
    }
}

#[cfg(test)]
mod tests {
    use kantor_history::store::NewVersion;
    use kantor_history::{Kind, Stamp, stamp};

    use super::*;

    /// A stamped .docx with `text`, kept in `store` as the next version
    /// after `prior`; returns its bytes and stamp.
    fn keep(store: &Store, prior: Option<&Stamp>, text: &str, time: u64) -> (Vec<u8>, Stamp) {
        let built =
            crate::agent::docs_author::build(&json!({"blocks": [{"h1": "Report"}, text]}), None)
                .unwrap();
        let s = Stamp::next(prior, "2026-11-29");
        let bytes = stamp::write(&built.bytes, &s).unwrap();
        let head = s.head().unwrap();
        store
            .add(
                &s.lineage,
                "report.docx",
                &bytes,
                NewVersion {
                    id: Some(head.version.clone()),
                    parent: head.parent.clone(),
                    time,
                    author: Some("Ana".into()),
                    label: None,
                    kind: Kind::Auto,
                    path: None,
                },
            )
            .unwrap();
        (bytes, s)
    }

    #[std::prelude::v1::test]
    fn list_tells_what_the_file_is() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("history"));
        let file = dir.path().join("report.docx");
        let (v1, s1) = keep(&store, None, "First draft.", 1_000);
        let (v2, s2) = keep(&store, Some(&s1), "Second draft.", 2_000);
        let id1 = s1.head().unwrap().version.clone();
        let id2 = s2.head().unwrap().version.clone();

        std::fs::write(&file, &v2).unwrap();
        let out = list(&store, &file, None).unwrap();
        assert_eq!(out["state"], "current", "{out}");
        assert_eq!(out["file_version"], json!(id2));
        assert_eq!(out["total"], 2);
        assert_eq!(out["versions"][0]["id"], json!(id2));
        assert_eq!(out["versions"][0]["is_file"], true);
        assert_eq!(out["versions"][1]["id"], json!(id1));
        assert_eq!(out["versions"][1]["author"], "Ana");
        assert_eq!(out["versions"][1]["kind"], "auto");

        std::fs::write(&file, &v1).unwrap();
        let out = list(&store, &file, Some(1)).unwrap();
        assert_eq!(out["state"], "older");
        assert_eq!(out["newest"], json!(id2));
        assert_eq!(out["versions"].as_array().unwrap().len(), 1);
        assert_eq!(out["more"], 1);

        // Same stamp, other bytes: changed in another program.
        let other = crate::agent::docs_author::build(&json!({"blocks": ["Edited in Word."]}), None)
            .unwrap()
            .bytes;
        std::fs::write(&file, stamp::write(&other, &s2).unwrap()).unwrap();
        let out = list(&store, &file, None).unwrap();
        assert_eq!(out["state"], "edited-elsewhere");
        assert_eq!(out["based_on"], json!(id2));

        std::fs::write(&file, &other).unwrap();
        let out = list(&store, &file, None).unwrap();
        assert_eq!(out["state"], "unknown");
        assert_eq!(out["versions"], json!([]));
    }

    #[std::prelude::v1::test]
    fn compare_versions_files_and_the_file_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("history"));
        let file = dir.path().join("report.docx");
        let (_, s1) = keep(&store, None, "First draft.", 1_000);
        let (v2, s2) = keep(&store, Some(&s1), "Second draft.", 2_000);
        let id1 = s1.head().unwrap().version.clone();
        let id2 = s2.head().unwrap().version.clone();
        std::fs::write(&file, &v2).unwrap();

        // Two versions, by the start of their IDs.
        let req = CompareRequest {
            path: file.clone(),
            old: Some(id1[..8].to_owned()),
            new: Some(id2.clone()),
            ..Default::default()
        };
        let out = compare(&store, &req).unwrap();
        assert_eq!(out["identical"], false, "{out}");
        assert_eq!(out["old"]["version"], json!(id1));
        assert_eq!(out["new"]["version"], json!(id2));
        assert!(!out["summary"].as_str().unwrap().is_empty());

        // A version with the file on disk (the same as the newest).
        let req = CompareRequest {
            path: file.clone(),
            old: Some("newest".into()),
            ..Default::default()
        };
        let out = compare(&store, &req).unwrap();
        assert_eq!(out["identical"], true, "{out}");
        assert_eq!(out["new"]["file"], json!(file.display().to_string()));

        // Two files, with a comparison file written.
        let older = dir.path().join("older.docx");
        std::fs::write(&older, store.read(&s1.lineage, &id1).unwrap()).unwrap();
        let cmp = dir.path().join("changes.docx");
        let req = CompareRequest {
            path: file.clone(),
            old_path: Some(older.clone()),
            out: Some(cmp.clone()),
            ..Default::default()
        };
        let out = compare(&store, &req).unwrap();
        assert_eq!(out["identical"], false);
        assert!(stamp::is_zip(&std::fs::read(&cmp).unwrap()));
        // Not again without overwrite, never over an input, only the same kind.
        assert!(
            compare(&store, &req)
                .unwrap_err()
                .to_string()
                .contains("overwrite")
        );
        let over_input = CompareRequest {
            out: Some(older.clone()),
            overwrite: true,
            old_path: Some(older.clone()),
            path: file.clone(),
            ..Default::default()
        };
        assert!(compare(&store, &over_input).is_err());
        let wrong_kind = CompareRequest {
            out: Some(dir.path().join("changes.xlsx")),
            old_path: Some(older.clone()),
            path: file.clone(),
            ..Default::default()
        };
        assert!(compare(&store, &wrong_kind).is_err());
        // The comparison wasn't kept as a version.
        assert_eq!(
            store.manifest(&s1.lineage).unwrap().unwrap().versions.len(),
            2
        );

        // Bad requests.
        let neither = CompareRequest {
            path: file.clone(),
            ..Default::default()
        };
        assert!(compare(&store, &neither).is_err());
        let missing = CompareRequest {
            path: file.clone(),
            old: Some("zzzz".into()),
            ..Default::default()
        };
        assert!(compare(&store, &missing).is_err());
    }

    #[std::prelude::v1::test]
    fn mcp_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("history"));
        let file = dir.path().join("report.docx");
        let (_, s1) = keep(&store, None, "First draft.", 1_000);
        let (v2, _) = keep(&store, Some(&s1), "Second draft.", 2_000);
        std::fs::write(&file, &v2).unwrap();
        let out = mcp_tool_with(&store, "history_list", &json!({"path": file})).unwrap();
        assert_eq!(out["versions"].as_array().unwrap().len(), 2);
        let out = mcp_tool_with(
            &store,
            "history_compare",
            &json!({"path": file, "old": s1.head().unwrap().version}),
        )
        .unwrap();
        assert_eq!(out["identical"], false);
        assert!(mcp_tool_with(&store, "history_list", &json!({"path": "relative.docx"})).is_err());
        for t in ["history_list", "history_compare"] {
            assert!(crate::mcp::tools::exists(t));
            assert_eq!(crate::mcp::tools::is_read_only(t), t == "history_list");
        }
    }
}
