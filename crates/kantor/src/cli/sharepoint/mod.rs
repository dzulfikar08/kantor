//! `kantor sharepoint`: SharePoint from the command line, as the user
//! signed in to their browser (a Chromium-family browser with remote
//! debugging on; cookies are read over the DevTools protocol and held in
//! memory only). For tenants that don't let users consent to apps, so no
//! OAuth sign-in. Saving a file someone left open in Word goes past the
//! lock once it is stale (see `kantor_cloud::sharepoint`).

mod client;
mod paths;

use client::{Error, R, Sp, Stat, values};
use paths::{Loc, Parsed};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

const USAGE: &str = "\
kantor sharepoint - SharePoint from the command line, signed in with your browser's Microsoft 365 session

usage: kantor sharepoint <command> ...
  ls <folder> [--json]                  list a folder
  put <folder> <file>[=<name>]... [-r] [--no-overwrite] [--wait]
                                        upload (overwrites by default; SharePoint keeps versions)
  get <file> [dest|-]                   download a file (- = stdout)
  get -r <folder> [dest]                download a folder recursively
  mkdir <folder>...                     create folders (and missing parents)
  rm [-r] <item>...                     move to the recycle bin (folders need -r); never deletes for good
  mv [-f] <src> <dst>                   move/rename (dst: folder, new path, or a bare name = rename in place)
  cp [-f] <src> <dst>                   copy
  info <item> [--json]                  file or folder properties
  versions <file> [--json]              version history
  link <item>                           browser address to open or share (no anonymous links)
  search <scope> <query...> [--json]    search below a site or folder
  whoami <site>                         the signed-in user
  alias add <name> <url> | rm <name> | ls
                                        shortcuts: `kantor sharepoint ls team:2026/Reports`

<item> is a browser address (Forms/AllItems.aspx?id=..., a plain path, /:f:/r/... or a sharing link),
<alias>:<path>, or a path with --site <site-url> (`Shared Documents/2026` or `/sites/x/Shared Documents/2026`).

The browser (Chrome, Edge, Brave, Helium...) needs remote debugging on: chrome://inspect/#remote-debugging,
\"Allow remote debugging\". Its cookies are read over that port when needed and never written anywhere.

A file someone has open in Word is locked: put saves past the lock once Word has let go of it (the lock is
no longer renewed), checks that the save held, and otherwise says who has the file open.

options:
  --site <url>      site for plain paths (env KANTOR_SP_SITE)
  --port <n>        browser DevTools port (default 9223), or --cdp <url> / env KANTOR_SP_CDP
  -f, --force       mv/cp: replace an existing file
  --wait            put: if the file is open in Word, wait (up to 25 min) for its lock to lapse, then save
  --json            machine-readable output
";

struct Opts {
    json: bool,
    recursive: bool,
    force: bool,
    no_overwrite: bool,
    chunk_mb: usize,
    wait: bool,
    site: Option<String>,
    cdp: String,
}

struct Ctx {
    o: Opts,
    aliases: BTreeMap<String, String>,
    sessions: HashMap<String, Sp>,
}

impl Ctx {
    fn sp(&mut self, origin: &str, site: &str) -> R<&mut Sp> {
        if !self.sessions.contains_key(origin) {
            let s = Sp::open(&self.o.cdp, origin, site)?;
            self.sessions.insert(origin.to_string(), s);
        }
        Ok(self.sessions.get_mut(origin).unwrap())
    }

    fn loc(&mut self, spec: &str) -> R<Loc> {
        let mut p = paths::resolve(spec, self.o.site.as_deref(), &self.aliases)?;
        for _ in 0..8 {
            match p {
                Parsed::Loc(l) => return Ok(l),
                Parsed::ById { origin, site, id } => {
                    let v = self.sp(&origin, &site)?.file_by_id(&site, &id)?;
                    let path = s(&v, "ServerRelativeUrl").to_string();
                    return Ok(Loc {
                        origin,
                        site: paths::site_of(&path),
                        path,
                    });
                }
                Parsed::Redirect(url) => {
                    let origin = url
                        .splitn(4, '/')
                        .take(3)
                        .collect::<Vec<_>>()
                        .join("/")
                        .to_ascii_lowercase();
                    let (status, next) = self.sp(&origin, "")?.probe(&url)?;
                    let next = next.ok_or_else(|| {
                        format!("sharing link did not redirect ({status}): {url}")
                    })?;
                    let next = if next.starts_with('/') {
                        format!("{origin}{next}")
                    } else {
                        next
                    };
                    p = paths::parse_url(&next)?;
                }
            }
        }
        Err(format!("too many redirects resolving {spec}").into())
    }
}

/// Runs `kantor sharepoint <args>`; the exit code.
pub fn main(args: &[std::ffi::OsString]) -> i32 {
    let args: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("kantor sharepoint: {e}");
            1
        }
    }
}

fn run(args: Vec<String>) -> R<()> {
    let mut o = Opts {
        json: false,
        recursive: false,
        force: false,
        no_overwrite: false,
        chunk_mb: 0,
        wait: false,
        site: env("KANTOR_SP_SITE", "SP_SITE"),
        cdp: String::new(),
    };
    let mut cdp_arg: Option<String> = None;
    let mut pos: Vec<String> = Vec::new();
    let mut it = args.into_iter();
    let mut only_pos = false;
    while let Some(a) = it.next() {
        if only_pos || !a.starts_with('-') || a == "-" {
            pos.push(a);
            continue;
        }
        let mut val = |name: &str| {
            it.next()
                .ok_or_else(|| Error::from(format!("{name} needs a value")))
        };
        match a.as_str() {
            "--" => only_pos = true,
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("kantor {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--json" => o.json = true,
            "-r" | "-R" | "--recursive" => o.recursive = true,
            "-f" | "--force" => o.force = true,
            "--no-overwrite" => o.no_overwrite = true,
            "--wait" => o.wait = true,
            "--site" => o.site = Some(val("--site")?),
            "--port" | "--cdp" => cdp_arg = Some(val(&a)?),
            "--chunk-size" => {
                o.chunk_mb = val("--chunk-size")?
                    .parse()
                    .map_err(|_| Error::from("--chunk-size takes megabytes"))?
            }
            "-rf" | "-fr" => {
                o.recursive = true;
                o.force = true
            }
            _ => return Err(format!("unknown option {a} (see kantor sharepoint --help)").into()),
        }
    }
    o.cdp = kantor_cloud::sharepoint::browser::endpoint(
        &cdp_arg
            .or_else(|| env("KANTOR_SP_CDP", "SP_CDP"))
            .unwrap_or_default(),
    );
    if pos.is_empty() {
        print!("{USAGE}");
        return Ok(());
    }
    let cmd = pos.remove(0);
    let mut ctx = Ctx {
        o,
        aliases: load_aliases(),
        sessions: HashMap::new(),
    };
    let need = |n: usize| -> R<()> {
        if pos.len() < n {
            Err(format!("{cmd}: missing arguments (see kantor sharepoint --help)").into())
        } else {
            Ok(())
        }
    };
    match cmd.as_str() {
        "ls" | "list" => {
            need(1)?;
            ls(&mut ctx, &pos[0])
        }
        "put" | "upload" => {
            need(2)?;
            put(&mut ctx, &pos[0], &pos[1..])
        }
        "get" | "download" => {
            need(1)?;
            get(&mut ctx, &pos[0], pos.get(1).map(String::as_str))
        }
        "mkdir" => {
            need(1)?;
            pos.iter().try_for_each(|p| mkdir(&mut ctx, p))
        }
        "rm" => {
            need(1)?;
            pos.iter().try_for_each(|p| rm(&mut ctx, p))
        }
        "mv" | "move" => {
            need(2)?;
            move_copy(&mut ctx, "Move", &pos[0], &pos[1])
        }
        "cp" | "copy" => {
            need(2)?;
            move_copy(&mut ctx, "Copy", &pos[0], &pos[1])
        }
        "info" | "stat" => {
            need(1)?;
            info(&mut ctx, &pos[0])
        }
        "versions" => {
            need(1)?;
            versions(&mut ctx, &pos[0])
        }
        "link" | "url" => {
            need(1)?;
            link(&mut ctx, &pos[0])
        }
        "search" => {
            need(2)?;
            search(&mut ctx, &pos[0], &pos[1..].join(" "))
        }
        "whoami" => {
            need(1)?;
            whoami(&mut ctx, &pos[0])
        }
        "alias" => alias(&mut ctx, &pos),
        _ => Err(format!("unknown command {cmd} (see kantor sharepoint --help)").into()),
    }
}

// ---------- helpers ----------

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn num(v: &Value, k: &str) -> u64 {
    match &v[k] {
        Value::Number(n) => n.as_u64().unwrap_or(0),
        Value::String(x) => x.parse().unwrap_or(0),
        _ => 0,
    }
}

fn human(n: u64) -> String {
    let units = ["B", "K", "M", "G", "T"];
    let mut f = n as f64;
    let mut i = 0;
    while f >= 1024.0 && i < units.len() - 1 {
        f /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n}B")
    } else if f < 10.0 {
        format!("{f:.1}{}", units[i])
    } else {
        format!("{f:.0}{}", units[i])
    }
}

/// `2026-12-01T03:04:05Z` → `2026-12-01 03:04`.
fn when(t: &str) -> String {
    if t.len() >= 16 {
        format!("{} {}", &t[..10], &t[11..16])
    } else {
        t.to_string()
    }
}

fn print_json(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
}

fn need_existing(sp: &mut Sp, l: &Loc) -> R<Stat> {
    match sp.stat(&l.site, &l.path)? {
        Stat::Missing => Err(format!("not found: {}", l.path).into()),
        st => Ok(st),
    }
}

// ---------- commands ----------

fn ls(ctx: &mut Ctx, spec: &str) -> R<()> {
    let l = ctx.loc(spec)?;
    let json = ctx.o.json;
    let sp = ctx.sp(&l.origin, &l.site)?;
    let (folders, files) = match sp.list(&l.site, &l.path) {
        Ok(x) => x,
        Err(Error {
            status: Some(404), ..
        }) => return Err(format!("folder not found: {}", l.path).into()),
        Err(e) => return Err(e),
    };
    // SharePoint lists a missing folder as empty, and a file path as an empty folder.
    if folders.is_empty() && files.is_empty() {
        match sp.stat(&l.site, &l.path)? {
            Stat::Missing => return Err(format!("folder not found: {}", l.path).into()),
            Stat::File(_) => {
                return Err(format!("{} is a file (see kantor sharepoint info)", l.path).into());
            }
            Stat::Folder(_) => {}
        }
    }
    let lib_root = l.depth() == 1;
    let mut folders: Vec<Value> = folders
        .into_iter()
        .filter(|f| !(lib_root && s(f, "Name") == "Forms"))
        .collect();
    let mut files = files;
    folders.sort_by_key(|f| s(f, "Name").to_lowercase());
    files.sort_by_key(|f| s(f, "Name").to_lowercase());
    if json {
        let mut out = Vec::new();
        for f in &folders {
            out.push(json!({
                "type": "folder", "name": s(f, "Name"), "path": s(f, "ServerRelativeUrl"),
                "items": num(f, "ItemCount"), "modified": s(f, "TimeLastModified"),
            }));
        }
        for f in &files {
            out.push(json!({
                "type": "file", "name": s(f, "Name"), "path": s(f, "ServerRelativeUrl"), "size": num(f, "Length"),
                "modified": s(f, "TimeLastModified"), "modifiedBy": f["ModifiedBy"]["Title"].as_str().unwrap_or(""),
                "version": s(f, "UIVersionLabel"),
            }));
        }
        print_json(&Value::Array(out));
        return Ok(());
    }
    if folders.is_empty() && files.is_empty() {
        eprintln!("(empty)");
    }
    for f in &folders {
        println!(
            "{}  {:>7}  {:<22}  {}/",
            when(s(f, "TimeLastModified")),
            "-",
            "",
            s(f, "Name")
        );
    }
    for f in &files {
        let by: String = f["ModifiedBy"]["Title"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(22)
            .collect();
        println!(
            "{}  {:>7}  {:<22}  {}",
            when(s(f, "TimeLastModified")),
            human(num(f, "Length")),
            by,
            s(f, "Name")
        );
    }
    Ok(())
}

fn put(ctx: &mut Ctx, folder_spec: &str, specs: &[String]) -> R<()> {
    let dest = ctx.loc(folder_spec)?;
    let overwrite = !ctx.o.no_overwrite;
    let recursive = ctx.o.recursive;
    let chunk = if ctx.o.chunk_mb > 0 {
        ctx.o.chunk_mb << 20
    } else {
        32 << 20
    };
    let wait = ctx.o.wait;
    let sp = ctx.sp(&dest.origin, &dest.site)?;
    match sp.stat(&dest.site, &dest.path)? {
        Stat::Folder(_) => {}
        Stat::File(_) => return Err(format!("not a folder: {}", dest.path).into()),
        Stat::Missing => {
            return Err(format!(
                "folder not found: {} (create it with kantor sharepoint mkdir)",
                dest.path
            )
            .into());
        }
    }
    let mut failed = 0;
    for spec in specs {
        let (local, remote) = if Path::new(spec).exists() {
            (PathBuf::from(spec), None)
        } else if let Some((a, b)) = spec.split_once('=') {
            (PathBuf::from(a), Some(b.to_string()))
        } else {
            (PathBuf::from(spec), None)
        };
        let name = remote.unwrap_or_else(|| {
            local
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        if name.is_empty() || name.contains('/') {
            eprintln!("FAILED  {spec}: bad remote name");
            failed += 1;
            continue;
        }
        if local.is_dir() {
            if !recursive {
                eprintln!("FAILED  {}: is a directory (use -r)", local.display());
                failed += 1;
                continue;
            }
            failed += put_dir(sp, &dest, &local, &name, overwrite, chunk, wait);
            continue;
        }
        if let Err(e) = put_file(sp, &dest, &local, &name, overwrite, chunk, wait) {
            eprintln!("FAILED  {name}: {e}");
            failed += 1;
        }
    }
    if failed > 0 {
        return Err(format!("{failed} upload(s) failed").into());
    }
    Ok(())
}

fn put_dir(
    sp: &mut Sp,
    parent: &Loc,
    local: &Path,
    name: &str,
    overwrite: bool,
    chunk: usize,
    wait: bool,
) -> usize {
    let target = parent.join(name);
    let mut failed = 0;
    let ok = match sp.folder(&target.site, &target.path) {
        Ok(Some(_)) => true,
        Ok(None) => match sp.mkdir(&target.site, &target.path) {
            Ok(_) => {
                println!("created   {}/", target.rel());
                true
            }
            Err(e) => {
                eprintln!("FAILED  {}: {e}", target.path);
                false
            }
        },
        Err(e) => {
            eprintln!("FAILED  {}: {e}", target.path);
            false
        }
    };
    if !ok {
        return 1;
    }
    let mut entries: Vec<_> = match std::fs::read_dir(local) {
        Ok(rd) => rd.filter_map(Result::ok).collect(),
        Err(e) => {
            eprintln!("FAILED  {}: {e}", local.display());
            return 1;
        }
    };
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let n = e.file_name().to_string_lossy().into_owned();
        let p = e.path();
        if p.is_dir() {
            failed += put_dir(sp, &target, &p, &n, overwrite, chunk, wait);
        } else if let Err(err) = put_file(sp, &target, &p, &n, overwrite, chunk, wait) {
            eprintln!("FAILED  {n}: {err}");
            failed += 1;
        }
    }
    failed
}

fn put_file(
    sp: &mut Sp,
    dest: &Loc,
    local: &Path,
    name: &str,
    overwrite: bool,
    _chunk: usize,
    wait: bool,
) -> R<()> {
    let data = std::fs::read(local).map_err(|e| format!("{}: {e}", local.display()))?;
    let size = data.len() as u64;
    let target = dest.join(name);
    if !overwrite && sp.file(&dest.site, &target.path, "")?.is_some() {
        println!("skipped   (exists)  {}", target.rel());
        return Ok(());
    }
    let tty = is_tty() && size as usize > kantor_cloud::sharepoint::rest::CHUNK;
    let mut progress = |done: u64| {
        if tty {
            eprint!("\r{name}: {}/{} ", human(done), human(size));
            let _ = std::io::stderr().flush();
        }
    };
    let res = sp.upload(
        &dest.site,
        &dest.path,
        name,
        &data,
        overwrite,
        &mut progress,
    );
    if tty {
        eprint!("\r\x1b[K");
    }
    let v = match res {
        Err(e) if e.status == Some(423) && overwrite => {
            return put_past_lock(sp, &target, &data, wait);
        }
        r => r?,
    };
    let ver = if s(&v, "UIVersionLabel").is_empty() {
        "?".to_string()
    } else {
        s(&v, "UIVersionLabel").to_string()
    };
    println!("uploaded  v{ver:<5} {:>7}  {}", human(size), target.rel());
    Ok(())
}

/// The file is locked for shared use (open in Word somewhere): if the lock is only waiting to expire, save past
/// it through cell storage and check the save held; if an editor still renews it, say who (or wait with --wait).
fn put_past_lock(sp: &mut Sp, target: &Loc, data: &[u8], wait: bool) -> R<()> {
    use kantor_cloud::sharepoint::{Error as CoErr, FileRef, LockState, SaveOptions};
    let file = FileRef {
        origin: target.origin.clone(),
        web: target.site.clone(),
        path: target.path.clone(),
    };
    let co = sp.coauth();
    let fail = |e: CoErr| -> Error {
        Error {
            status: Some(423),
            msg: e.to_string(),
        }
    };
    if wait {
        let mut said = false;
        let lock = co
            .wait_until_stale(&file, std::time::Duration::from_secs(25 * 60), |l| {
                if let (LockState::Live { remaining }, false) = (l.state(), said) {
                    let stale_in = remaining.saturating_sub(kantor_cloud::sharepoint::STALE_BELOW).as_secs().div_ceil(60);
                    eprintln!("waiting   {}: {}; checking again until the lock lapses (about {stale_in} min)", target.rel(), l.in_use_message());
                    said = true;
                }
            })
            .map_err(fail)?;
        if let LockState::Live { .. } = lock.state() {
            return Err(fail(CoErr::InUse(Box::new(lock))));
        }
    }
    let saved = co
        .save_locked(&file, data, &SaveOptions::default())
        .map_err(|e| match e {
            // The lock lapsed between the 423 and now: a plain upload works again.
            CoErr::NotLocked => Error {
                status: Some(423),
                msg: "the lock was released just now; run the command again".into(),
            },
            e => fail(e),
        })?;
    println!(
        "uploaded  {:>7}  {}  (past a stale Office co-authoring lock; checked: {})",
        human(saved.size as u64),
        target.rel(),
        saved.etag.trim_matches('"')
    );
    Ok(())
}

/// Why `rm`/`mv` hit 423: who holds the lock and until when.
fn locked_message(sp: &mut Sp, l: &Loc, op: &str) -> String {
    use kantor_cloud::sharepoint::{FileRef, LockState};
    let file = FileRef {
        origin: l.origin.clone(),
        web: l.site.clone(),
        path: l.path.clone(),
    };
    match sp.coauth().lock(&file) {
        Ok(lock) => match lock.state() {
            LockState::Live { .. } => format!("can't {op} {}: {}", l.rel(), lock.in_use_message()),
            LockState::Stale { remaining } => format!(
                "can't {op} {}: it was open for editing by {} and the lock lapses in about {} min (no editor renews it any more); retry then",
                l.rel(),
                lock.holder.as_deref().unwrap_or("another user"),
                remaining.as_secs().div_ceil(60).max(1)
            ),
            LockState::CheckedOut => format!(
                "can't {op} {}: checked out to {}",
                l.rel(),
                lock.checked_out_to.unwrap_or_default()
            ),
            LockState::Unlocked => format!(
                "can't {op} {}: it was locked; the lock is gone now, run the command again",
                l.rel()
            ),
        },
        Err(e) => format!(
            "can't {op} {}: the file is locked for editing ({e})",
            l.rel()
        ),
    }
}

fn is_tty() -> bool {
    std::env::var("TERM").map(|t| t != "dumb").unwrap_or(false)
}

fn get(ctx: &mut Ctx, spec: &str, dest: Option<&str>) -> R<()> {
    let l = ctx.loc(spec)?;
    let recursive = ctx.o.recursive;
    let sp = ctx.sp(&l.origin, &l.site)?;
    match need_existing(sp, &l)? {
        Stat::File(_) => {
            if dest == Some("-") {
                let bytes = sp.download(&l.site, &l.path)?;
                std::io::stdout()
                    .lock()
                    .write_all(&bytes)
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
            let out = match dest {
                None => PathBuf::from(l.name()),
                Some(d) if Path::new(d).is_dir() || d.ends_with('/') => Path::new(d).join(l.name()),
                Some(d) => PathBuf::from(d),
            };
            let n = download(sp, &l, &out)?;
            println!("downloaded {:>7}  {}", human(n), out.display());
            Ok(())
        }
        Stat::Folder(_) => {
            if !recursive {
                return Err(format!("{} is a folder (use get -r)", l.path).into());
            }
            let base = match dest {
                None => PathBuf::from(l.name()),
                Some(d) if Path::new(d).is_dir() => Path::new(d).join(l.name()),
                Some(d) => PathBuf::from(d),
            };
            get_dir(sp, &l, &base)
        }
        Stat::Missing => unreachable!(),
    }
}

fn get_dir(sp: &mut Sp, l: &Loc, out: &Path) -> R<()> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let (folders, files) = sp.list(&l.site, &l.path)?;
    for f in &files {
        let name = s(f, "Name");
        let p = out.join(name);
        let n = download(sp, &l.join(name), &p)?;
        println!("downloaded {:>7}  {}", human(n), p.display());
    }
    let lib_root = l.depth() == 1;
    for d in &folders {
        let name = s(d, "Name");
        if lib_root && name == "Forms" {
            continue;
        }
        get_dir(sp, &l.join(name), &out.join(name))?;
    }
    Ok(())
}

fn download(sp: &mut Sp, l: &Loc, out: &Path) -> R<u64> {
    let bytes = sp.download(&l.site, &l.path)?;
    let tmp = out.with_file_name(format!(
        ".{}.part",
        out.file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default()
    ));
    std::fs::write(&tmp, &bytes).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", tmp.display())
    })?;
    std::fs::rename(&tmp, out).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(bytes.len() as u64)
}

fn mkdir(ctx: &mut Ctx, spec: &str) -> R<()> {
    let l = ctx.loc(spec)?;
    if l.depth() < 2 {
        return Err(format!("refusing to create a library or site: {}", l.path).into());
    }
    let sp = ctx.sp(&l.origin, &l.site)?;
    // Walk from the library root down, creating what is missing.
    let segs: Vec<String> = l.rel().split('/').map(str::to_string).collect();
    let mut cur = Loc {
        path: l.site.clone(),
        ..l.clone()
    }
    .join(&segs[0]);
    for seg in &segs[1..] {
        cur = cur.join(seg);
        match sp.stat(&cur.site, &cur.path)? {
            Stat::Folder(_) => continue,
            Stat::File(_) => return Err(format!("a file is in the way: {}", cur.path).into()),
            Stat::Missing => {
                sp.mkdir(&cur.site, &cur.path)?;
                println!("created   {}/", cur.rel());
            }
        }
    }
    Ok(())
}

fn rm(ctx: &mut Ctx, spec: &str) -> R<()> {
    let l = ctx.loc(spec)?;
    if l.depth() < 2 {
        return Err(format!("refusing to remove a library or site: {}", l.path).into());
    }
    let recursive = ctx.o.recursive;
    let sp = ctx.sp(&l.origin, &l.site)?;
    let folder = match need_existing(sp, &l)? {
        Stat::Folder(_) if !recursive => {
            return Err(format!("{} is a folder (use rm -r)", l.path).into());
        }
        Stat::Folder(_) => true,
        _ => false,
    };
    if let Err(e) = sp.recycle(&l.site, &l.path, folder) {
        if e.status == Some(423) && !folder {
            return Err(locked_message(sp, &l, "remove").into());
        }
        return Err(e);
    }
    println!("recycled  {}{}", l.rel(), if folder { "/" } else { "" });
    Ok(())
}

fn move_copy(ctx: &mut Ctx, op: &str, src_spec: &str, dst_spec: &str) -> R<()> {
    let src = ctx.loc(src_spec)?;
    if src.depth() < 2 {
        return Err(format!(
            "refusing to {} a library or site: {}",
            op.to_lowercase(),
            src.path
        )
        .into());
    }
    // A bare name (no URL, alias or slash) renames within the same folder.
    let bare =
        !dst_spec.contains('/') && !dst_spec.contains(':') && !ctx.aliases.contains_key(dst_spec);
    let mut dst = if bare {
        src.parent().join(dst_spec)
    } else {
        ctx.loc(dst_spec)?
    };
    if dst.origin != src.origin {
        return Err("source and destination must be on the same SharePoint tenant".into());
    }
    let force = ctx.o.force;
    let sp = ctx.sp(&src.origin, &src.site)?;
    let folder = matches!(need_existing(sp, &src)?, Stat::Folder(_));
    match sp.stat(&dst.site, &dst.path)? {
        Stat::Folder(_) => {
            dst = dst.join(src.name());
            match sp.stat(&dst.site, &dst.path)? {
                Stat::Missing => {}
                Stat::File(_) if !folder && force => {}
                _ => {
                    return Err(
                        format!("already exists: {} (use -f to replace a file)", dst.path).into(),
                    );
                }
            }
        }
        Stat::File(_) if !folder && force => {}
        Stat::File(_) => {
            return Err(format!("already exists: {} (use -f to replace it)", dst.path).into());
        }
        Stat::Missing => {}
    }
    if dst.path == src.path {
        return Err("source and destination are the same".into());
    }
    if let Err(e) = sp.move_copy(
        &src.site,
        op,
        folder,
        &src.decoded_url(),
        &dst.decoded_url(),
        force,
    ) {
        if e.status == Some(423) && !folder {
            // The locked one may be the source (move) or a file being replaced (-f).
            let locked = if op == "Move" {
                src.clone()
            } else {
                dst.clone()
            };
            return Err(locked_message(sp, &locked, &op.to_lowercase()).into());
        }
        return Err(e);
    }
    let verb = if op == "Move" { "moved" } else { "copied" };
    println!("{verb:<9} {} -> {}", src.rel(), dst.rel());
    Ok(())
}

fn info(ctx: &mut Ctx, spec: &str) -> R<()> {
    let l = ctx.loc(spec)?;
    let json = ctx.o.json;
    let sp = ctx.sp(&l.origin, &l.site)?;
    let st = need_existing(sp, &l)?;
    let out = match &st {
        Stat::File(f) => json!({
            "type": "file",
            "name": s(f, "Name"),
            "path": s(f, "ServerRelativeUrl"),
            "url": l.url(),
            "size": num(f, "Length"),
            "version": s(f, "UIVersionLabel"),
            "created": s(f, "TimeCreated"),
            "createdBy": f["Author"]["Title"].as_str().unwrap_or(""),
            "modified": s(f, "TimeLastModified"),
            "modifiedBy": f["ModifiedBy"]["Title"].as_str().unwrap_or(""),
            "checkedOut": num(f, "CheckOutType") != 2,
            "uniqueId": s(f, "UniqueId"),
        }),
        Stat::Folder(d) => json!({
            "type": "folder",
            "name": s(d, "Name"),
            "path": s(d, "ServerRelativeUrl"),
            "url": l.url(),
            "items": num(d, "ItemCount"),
            "created": s(d, "TimeCreated"),
            "modified": s(d, "TimeLastModified"),
            "uniqueId": s(d, "UniqueId"),
        }),
        Stat::Missing => unreachable!(),
    };
    if json {
        print_json(&out);
    } else {
        for (k, v) in out.as_object().unwrap() {
            let v = match v {
                Value::String(x) => x.clone(),
                other => other.to_string(),
            };
            let v = if k == "size" {
                format!("{v} ({})", human(num(&out, "size")))
            } else {
                v
            };
            println!("{k:<11} {v}");
        }
    }
    Ok(())
}

fn versions(ctx: &mut Ctx, spec: &str) -> R<()> {
    let l = ctx.loc(spec)?;
    let json = ctx.o.json;
    let sp = ctx.sp(&l.origin, &l.site)?;
    let cur = match need_existing(sp, &l)? {
        Stat::File(f) => f,
        _ => return Err(format!("{} is a folder", l.path).into()),
    };
    let rest = format!(
        "web/GetFileByServerRelativePath(decodedurl=@p)/Versions?@p={}&$expand=CreatedBy",
        paths::odata(&l.path)
    );
    let mut rows: Vec<Value> = values(sp.get_json(&l.site, &rest)?)
        .iter()
        .map(|v| {
            json!({
                "version": s(v, "VersionLabel"), "created": s(v, "Created"), "size": num(v, "Size"),
                "by": v["CreatedBy"]["Title"].as_str().unwrap_or(""), "comment": s(v, "CheckInComment"), "current": false,
            })
        })
        .collect();
    rows.push(json!({
        "version": s(&cur, "UIVersionLabel"), "created": s(&cur, "TimeLastModified"), "size": num(&cur, "Length"),
        "by": cur["ModifiedBy"]["Title"].as_str().unwrap_or(""), "comment": s(&cur, "CheckInComment"), "current": true,
    }));
    if json {
        print_json(&Value::Array(rows));
        return Ok(());
    }
    for r in rows.iter().rev() {
        println!(
            "v{:<6} {}  {:>7}  {:<22}  {}{}",
            s(r, "version"),
            when(s(r, "created")),
            human(num(r, "size")),
            s(r, "by").chars().take(22).collect::<String>(),
            if r["current"] == true {
                "(current) "
            } else {
                ""
            },
            s(r, "comment")
        );
    }
    Ok(())
}

fn link(ctx: &mut Ctx, spec: &str) -> R<()> {
    let l = ctx.loc(spec)?;
    let sp = ctx.sp(&l.origin, &l.site)?;
    match need_existing(sp, &l)? {
        Stat::File(f) => {
            let linking = s(&f, "LinkingUrl");
            if !linking.is_empty() {
                println!("{}", linking.replace(' ', "%20"));
            } else {
                println!("{}?web=1", l.url());
            }
        }
        _ => println!("{}", l.url()),
    }
    Ok(())
}

fn search(ctx: &mut Ctx, scope: &str, query: &str) -> R<()> {
    let l = ctx.loc(scope)?;
    let json = ctx.o.json;
    let sp = ctx.sp(&l.origin, &l.site)?;
    let scope_url = if l.path.is_empty() {
        l.origin.clone()
    } else {
        l.decoded_url()
    };
    let qt = format!("{query} path:\"{scope_url}\"");
    let rest = format!(
        "search/query?querytext={}&rowlimit=100&trimduplicates=false&selectproperties='Title,Path,Size,LastModifiedTime,Author,IsDocument'",
        paths::odata(&qt)
    );
    let v = sp.get_json(&l.site, &rest)?;
    let rows = v
        .pointer("/PrimaryQueryResult/RelevantResults/Table/Rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for r in rows {
        let mut m = serde_json::Map::new();
        for c in r["Cells"].as_array().into_iter().flatten() {
            if let Some(k) = c["Key"].as_str() {
                m.insert(k.to_string(), c["Value"].clone());
            }
        }
        out.push(json!({
            "path": paths::decode(m.get("Path").and_then(Value::as_str).unwrap_or(""), false),
            "title": m.get("Title").and_then(Value::as_str).unwrap_or(""),
            "size": m.get("Size").and_then(Value::as_str).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0),
            "modified": m.get("LastModifiedTime").and_then(Value::as_str).unwrap_or(""),
            "author": m.get("Author").and_then(Value::as_str).unwrap_or(""),
        }));
    }
    if json {
        print_json(&Value::Array(out));
        return Ok(());
    }
    if out.is_empty() {
        eprintln!("no results");
    }
    for r in &out {
        println!(
            "{}  {:>7}  {}",
            when(s(r, "modified")),
            human(num(r, "size")),
            s(r, "path")
        );
    }
    Ok(())
}

fn whoami(ctx: &mut Ctx, spec: &str) -> R<()> {
    let l = ctx.loc(spec)?;
    let sp = ctx.sp(&l.origin, &l.site)?;
    let v = sp.get_json(&l.site, "web/currentuser")?;
    println!(
        "{} <{}> on {}",
        s(&v, "Title"),
        s(&v, "Email"),
        l.site_url()
    );
    Ok(())
}

// ---------- aliases ----------

fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
}

/// `~/.config/kantor/sharepoint-aliases.json`.
fn config_file() -> PathBuf {
    config_dir().join("kantor").join("sharepoint-aliases.json")
}

/// Aliases made with the old `sp` tool, read until there is a file of our own.
fn old_sp_file() -> PathBuf {
    config_dir().join("sp").join("aliases.json")
}

/// An option's environment variable, or the old `sp` tool's.
fn env(name: &str, old: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .or_else(|| std::env::var(old).ok())
        .filter(|s| !s.trim().is_empty())
}

fn load_aliases() -> BTreeMap<String, String> {
    let file = if config_file().exists() {
        config_file()
    } else {
        old_sp_file()
    };
    let Ok(text) = std::fs::read_to_string(&file) else {
        return BTreeMap::new();
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(m)) => m
            .into_iter()
            .filter_map(|(k, v)| v.as_str().map(|v| (k, v.to_string())))
            .collect(),
        _ => {
            eprintln!("kantor sharepoint: ignoring unreadable {}", file.display());
            BTreeMap::new()
        }
    }
}

fn save_aliases(a: &BTreeMap<String, String>) -> R<()> {
    let f = config_file();
    std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    let v: serde_json::Map<String, Value> = a.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    std::fs::write(
        &f,
        serde_json::to_string_pretty(&Value::Object(v)).unwrap() + "\n",
    )
    .map_err(|e| format!("{}: {e}", f.display()))?;
    Ok(())
}

fn alias(ctx: &mut Ctx, pos: &[String]) -> R<()> {
    match pos.first().map(String::as_str).unwrap_or("ls") {
        "ls" | "list" => {
            for (k, v) in &ctx.aliases {
                println!("{k}\t{v}");
            }
            Ok(())
        }
        "add" | "set" => {
            let (Some(name), Some(url)) = (pos.get(1), pos.get(2)) else {
                return Err("usage: kantor sharepoint alias add <name> <folder-url>".into());
            };
            if !paths::valid_alias(name) {
                return Err("alias names use letters, digits, - and _".into());
            }
            // Store a canonical path URL (also resolves sharing links, which need the browser session).
            let l = ctx.loc(url)?;
            let canon = l.url();
            ctx.aliases.insert(name.clone(), canon.clone());
            save_aliases(&ctx.aliases)?;
            println!("{name} -> {canon}");
            Ok(())
        }
        "rm" | "remove" => {
            let name = pos
                .get(1)
                .ok_or("usage: kantor sharepoint alias rm <name>")?;
            if ctx.aliases.remove(name).is_none() {
                return Err(format!("no alias {name}").into());
            }
            save_aliases(&ctx.aliases)
        }
        other => Err(format!("unknown alias command {other}").into()),
    }
}
