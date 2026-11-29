//! `kantor history`: the version history from the command line (ADR 0009).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use kantor_history::stamp::{self, Stamp};
use kantor_history::store::Added;
use kantor_history::{Kind, Manifest, NewVersion, Recognition, Store, Version, id};
use serde_json::json;

const USAGE: &str = "\
kantor history: earlier versions of .docx, .xlsx and .pptx documents

Every save in Kantor keeps a version, on this computer (<data dir>/history).
A document is known by the ID Kantor writes into the file, so a copy that
comes back by email or WhatsApp under another name still finds its history.

USAGE:
  kantor history list FILE [--json]       the versions of FILE's document
  kantor history show FILE [--json]       what FILE is: the newest version, an
                                          older one, a newer copy, changed elsewhere
  kantor history save FILE [--name NAME]  keep FILE as it is now as a version
                                          (writes the document ID into FILE
                                          if it has none)
  kantor history restore FILE VERSION --to OUT
                                          write VERSION (an ID or the start of
                                          one, or `newest`) to OUT
  kantor history forget FILE              delete the history of FILE's document
  kantor history docs [--json]            every document with a history
  kantor history import DIR [--apply] [--recursive] [--json]
                                          group the copies in DIR (Proposal.docx,
                                          Proposal_v2.docx, Proposal FINAL (1).docx…)
                                          into documents and show the plan; with
                                          --apply, add them as versions (the
                                          files themselves are never changed)

  KANTOR_DATA_DIR moves the data directory (tests, portable installs).";

struct Opts {
    json: bool,
    apply: bool,
    recursive: bool,
    name: Option<String>,
    to: Option<PathBuf>,
    rest: Vec<String>,
}

fn parse(args: &[OsString]) -> Result<Opts, String> {
    let mut o = Opts {
        json: false,
        apply: false,
        recursive: false,
        name: None,
        to: None,
        rest: Vec::new(),
    };
    let mut it = args.iter().map(|a| a.to_string_lossy().into_owned());
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => o.json = true,
            "--apply" => o.apply = true,
            "--recursive" | "-r" => o.recursive = true,
            "--name" => o.name = Some(it.next().ok_or("--name needs a name")?),
            "--to" => o.to = Some(it.next().ok_or("--to needs a file")?.into()),
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => o.rest.push(a),
        }
    }
    Ok(o)
}

pub fn main(args: &[OsString]) -> i32 {
    let Some(cmd) = args.first().and_then(|a| a.to_str()) else {
        eprintln!("{USAGE}");
        return 2;
    };
    if matches!(cmd, "-h" | "--help" | "help") {
        println!("{USAGE}");
        return 0;
    }
    let opts = match parse(&args[1..]) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!("kantor history: {msg}\n\n{USAGE}");
            return 2;
        }
    };
    let Some(store) = Store::open_default() else {
        eprintln!("kantor history: no data directory");
        return 1;
    };
    let file = opts.rest.first().map(PathBuf::from);
    let result = match (cmd, &file) {
        ("docs", _) => docs(&store, &opts),
        ("list", Some(f)) => list(&store, f, &opts),
        ("show", Some(f)) => show(&store, f, &opts),
        ("save", Some(f)) => save(&store, f, &opts),
        ("restore", Some(f)) => restore(&store, f, &opts),
        ("forget", Some(f)) => forget(&store, f),
        ("import", Some(d)) => import(&store, d, &opts),
        ("import", None) => {
            eprintln!("kantor history import: give a folder\n\n{USAGE}");
            return 2;
        }
        ("list" | "show" | "save" | "restore" | "forget", None) => {
            eprintln!("kantor history {cmd}: give a FILE\n\n{USAGE}");
            return 2;
        }
        _ => {
            eprintln!("kantor history: unknown command {cmd}\n\n{USAGE}");
            return 2;
        }
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("kantor history {cmd}: {e:#}");
            1
        }
    }
}

fn read(file: &Path) -> Result<Vec<u8>> {
    std::fs::read(file).with_context(|| format!("reading {}", file.display()))
}

/// The history `file` belongs to: by its stamp, else by its bytes.
pub(crate) fn manifest_of(store: &Store, file: &Path) -> Result<Manifest> {
    let bytes = read(file)?;
    if let Some(s) = stamp::read(&bytes)
        && let Some(m) = store.manifest(&s.lineage)?
    {
        return Ok(m);
    }
    if let Some((m, _)) = store.find_sha(&id::sha256(&bytes))? {
        return Ok(m);
    }
    bail!("{} has no version history here", file.display())
}

pub(crate) fn local_time(secs: u64) -> String {
    use chrono::{Local, TimeZone as _};
    Local
        .timestamp_opt(secs as i64, 0)
        .single()
        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

pub(crate) fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Auto => "auto",
        Kind::Named => "named",
        Kind::Imported => "imported",
    }
}

fn version_json(v: &Version) -> serde_json::Value {
    json!({
        "id": v.id,
        "parent": v.parent,
        "time": v.time,
        "local_time": local_time(v.time),
        "author": v.author,
        "label": v.label,
        "kind": kind_name(v.kind),
        "path": v.path,
        "bytes": v.len,
        "sha256": v.sha256,
    })
}

fn docs(store: &Store, opts: &Opts) -> Result<()> {
    let mut rows = Vec::new();
    for lineage in store.lineages()? {
        if let Some(m) = store.manifest(&lineage)? {
            rows.push(m);
        }
    }
    if opts.json {
        let list: Vec<_> = rows
            .iter()
            .map(|m| {
                json!({
                    "document": m.lineage,
                    "title": m.title,
                    "versions": m.versions.len(),
                    "newest": m.newest().map(|v| local_time(v.time)),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&list)?);
        return Ok(());
    }
    if rows.is_empty() {
        println!("No version histories yet.");
    }
    for m in rows {
        println!(
            "{}  {:>3} versions  {}  {}",
            &m.lineage[..12],
            m.versions.len(),
            m.newest().map(|v| local_time(v.time)).unwrap_or_default(),
            m.title
        );
    }
    Ok(())
}

fn list(store: &Store, file: &Path, opts: &Opts) -> Result<()> {
    let m = manifest_of(store, file)?;
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "document": m.lineage,
                "title": m.title,
                "versions": m.versions.iter().map(version_json).collect::<Vec<_>>(),
            }))?
        );
        return Ok(());
    }
    println!("{} ({} versions)", m.title, m.versions.len());
    for v in m.versions.iter().rev() {
        let what = v
            .label
            .clone()
            .unwrap_or_else(|| kind_name(v.kind).to_owned());
        println!(
            "  {}  {}  {:<24}  {}",
            v.id,
            local_time(v.time),
            what,
            v.author.as_deref().unwrap_or("")
        );
    }
    Ok(())
}

fn show(store: &Store, file: &Path, opts: &Opts) -> Result<()> {
    let bytes = read(file)?;
    let rec = kantor_history::recognize(store, &bytes)?;
    let (state, detail) = match &rec {
        Recognition::Unknown => ("unknown", json!(null)),
        Recognition::Current { version, .. } => ("current", version_json(version)),
        Recognition::Older {
            version, newest, ..
        } => (
            "older",
            json!({"version": version_json(version), "newest": version_json(newest)}),
        ),
        Recognition::NewerCopy { base, .. } => (
            "newer-copy",
            json!({"base": base.as_ref().map(version_json)}),
        ),
        Recognition::EditedElsewhere { since, .. } => {
            ("edited-elsewhere", json!({"since": version_json(since)}))
        }
    };
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "state": state,
                "document": rec.manifest().map(|m| m.lineage.clone()),
                "detail": detail,
            }))?
        );
        return Ok(());
    }
    let text = match &rec {
        Recognition::Unknown => "Not a document with a version history here.".to_owned(),
        Recognition::Current { version, .. } => {
            format!(
                "The newest version ({}, {}).",
                version.id,
                local_time(version.time)
            )
        }
        Recognition::Older {
            version, newest, ..
        } => format!(
            "An older version ({}, {}). The newest is {} ({}).",
            version.id,
            local_time(version.time),
            newest.id,
            local_time(newest.time)
        ),
        Recognition::NewerCopy { base, .. } => match base {
            Some(b) => format!(
                "A newer copy saved in Kantor elsewhere, from version {} ({}).",
                b.id,
                local_time(b.time)
            ),
            None => "A copy of this document saved in Kantor elsewhere.".to_owned(),
        },
        Recognition::EditedElsewhere { since, .. } => format!(
            "Changed in another program since version {} ({}).",
            since.id,
            local_time(since.time)
        ),
    };
    println!("{text}");
    Ok(())
}

fn save(store: &Store, file: &Path, opts: &Opts) -> Result<()> {
    let mut bytes = read(file)?;
    let title = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let path = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    let rec = kantor_history::recognize(store, &bytes)?;
    let (lineage, new) = match (&rec, stamp::read(&bytes)) {
        // Already kept: only a name to add.
        (
            Recognition::Current { manifest, version }
            | Recognition::Older {
                manifest, version, ..
            },
            _,
        ) => {
            if let Some(name) = &opts.name {
                store.set_label(&manifest.lineage, &version.id, Some(name.clone()))?;
                println!("Named version {}: {name}", version.id);
            } else {
                println!("Already kept as version {}.", version.id);
            }
            return Ok(());
        }
        (Recognition::NewerCopy { stamp, base, .. }, _) => (
            stamp.lineage.clone(),
            NewVersion {
                id: stamp.head().map(|l| l.version.clone()),
                parent: stamp
                    .head()
                    .and_then(|l| l.parent.clone())
                    .or_else(|| base.as_ref().map(|b| b.id.clone())),
                time: id::now_secs(),
                author: None,
                label: opts.name.clone(),
                kind: Kind::Imported,
                path: Some(path.clone()),
            },
        ),
        (Recognition::EditedElsewhere { stamp, since, .. }, _) => (
            stamp.lineage.clone(),
            NewVersion {
                id: None,
                parent: Some(since.id.clone()),
                time: id::now_secs(),
                author: None,
                label: opts.name.clone(),
                kind: Kind::Imported,
                path: Some(path.clone()),
            },
        ),
        // A stamped file whose history isn't here (another computer).
        (Recognition::Unknown, Some(s)) => (
            s.lineage.clone(),
            NewVersion {
                id: s.head().map(|l| l.version.clone()),
                parent: s.head().and_then(|l| l.parent.clone()),
                time: id::now_secs(),
                author: None,
                label: opts.name.clone(),
                kind: Kind::Imported,
                path: Some(path.clone()),
            },
        ),
        // Never seen: write a document ID into the file first.
        (Recognition::Unknown, None) => {
            if !kantor_history::is_ooxml_path(file) || !stamp::is_zip(&bytes) {
                bail!(
                    "{} isn't a .docx, .xlsx or .pptx file Kantor can write a document ID into",
                    file.display()
                );
            }
            let s = Stamp::next(None, &id::today());
            bytes = stamp::write(&bytes, &s)?;
            kantor_core::fsx::write_atomic(file, &bytes)
                .with_context(|| format!("writing {}", file.display()))?;
            let head = s.head().cloned();
            (
                s.lineage.clone(),
                NewVersion {
                    id: head.as_ref().map(|l| l.version.clone()),
                    parent: None,
                    time: id::now_secs(),
                    author: None,
                    label: opts.name.clone(),
                    kind: Kind::Imported,
                    path: Some(path.clone()),
                },
            )
        }
    };
    match store.add(&lineage, &title, &bytes, new)? {
        Added::New(v) | Added::Existing(v) => println!("Kept as version {}.", v.id),
    }
    Ok(())
}

pub(crate) fn find_version<'a>(m: &'a Manifest, which: &str) -> Result<&'a Version> {
    if which == "newest" {
        return m.newest().context("no versions");
    }
    let hits: Vec<&Version> = m
        .versions
        .iter()
        .filter(|v| v.id.starts_with(which))
        .collect();
    match hits.as_slice() {
        [v] => Ok(v),
        [] => bail!("no version {which}"),
        _ => bail!("{which} matches more than one version; give more of the ID"),
    }
}

fn restore(store: &Store, file: &Path, opts: &Opts) -> Result<()> {
    let which = opts.rest.get(1).context("give a VERSION")?;
    let to = opts
        .to
        .as_ref()
        .context("give --to OUT (the file to write)")?;
    let m = manifest_of(store, file)?;
    let v = find_version(&m, which)?;
    let bytes = store.read(&m.lineage, &v.id)?;
    kantor_core::fsx::write_atomic(to, &bytes)
        .with_context(|| format!("writing {}", to.display()))?;
    println!(
        "Wrote version {} ({}) to {}.",
        v.id,
        local_time(v.time),
        to.display()
    );
    Ok(())
}

fn forget(store: &Store, file: &Path) -> Result<()> {
    let m = manifest_of(store, file)?;
    store.forget(&m.lineage)?;
    store.collect_garbage_now()?;
    println!(
        "Deleted the history of {} ({} versions).",
        m.title,
        m.versions.len()
    );
    Ok(())
}

fn import(store: &Store, dir: &Path, opts: &Opts) -> Result<()> {
    use kantor_history::import::{self, App, FileStatus};
    if !dir.is_dir() {
        bail!("{} isn't a folder", dir.display());
    }
    let plan = import::plan(
        store,
        dir,
        import::Options {
            recursive: opts.recursive,
        },
    )?;
    let applied = if opts.apply {
        Some(import::apply(store, &plan, None)?)
    } else {
        None
    };
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "plan": plan,
                "applied": applied,
            }))?
        );
        return Ok(());
    }
    if plan.groups.is_empty() {
        println!(
            "No documents with more than one version found in {}.",
            dir.display()
        );
    }
    for g in &plan.groups {
        let app = match g.app {
            App::Docs => "Docs",
            App::Sheets => "Sheets",
            App::Slides => "Slides",
        };
        let history = if g.existing_versions > 0 {
            format!("adds to a history of {} versions", g.existing_versions)
        } else {
            "new history".to_owned()
        };
        println!("{} ({app}, {} files, {history})", g.title, g.files.len());
        for (i, f) in g.files.iter().enumerate() {
            let note = match &f.status {
                FileStatus::New => String::new(),
                FileStatus::AlreadyKept => "  (already in the history)".to_owned(),
                FileStatus::SameAs(of) => format!("  (same as {of})"),
            };
            println!("  {:>2}. {}  {}{note}", i + 1, local_time(f.time), f.name);
        }
        println!();
    }
    if !plan.skipped.is_empty() {
        println!("Left out:");
        for s in &plan.skipped {
            println!("  {}: {}", s.name, s.reason.text());
        }
        println!();
    }
    match applied {
        None if !plan.groups.is_empty() => {
            println!("Nothing was changed. Run again with --apply to add these versions.")
        }
        None => {}
        Some(done) => {
            for a in done {
                println!(
                    "{}: {} versions added{}.",
                    a.title,
                    a.added,
                    if a.already > 0 {
                        format!(", {} already kept", a.already)
                    } else {
                        String::new()
                    }
                );
            }
        }
    }
    Ok(())
}
