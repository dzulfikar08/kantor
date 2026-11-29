//! Import versions from a folder (ADR 0009 §4, "Tidying an existing mess"):
//! a pile like `Proposal.docx`, `Proposal_v2.docx`, `Proposal FINAL.docx`,
//! `Proposal_FINAL_revisi (1).docx` and `Copy of Proposal - fix.docx`
//! becomes one document's history.
//!
//! [`plan`] reads the folder and proposes the documents; nothing is written.
//! [`apply`] adds the files of the chosen groups to the store as
//! [`Kind::Imported`] versions (time: the file's modified time, label: its
//! name). The user's files are only read, never changed or deleted.
//!
//! # Grouping
//!
//! 1. **By the Kantor stamp:** files carrying the same lineage ID are one
//!    document, whatever their names. So are files whose bytes are already
//!    a version in the store. Files with different lineage IDs are never put
//!    together, even when their names match.
//! 2. **By name:** other files are grouped by [`base_name`] and app (a
//!    `.docx` never joins an `.xlsx`). A name group joins a stamped
//!    document when exactly one stamped document in the folder has that
//!    name; when several do, it stays a document of its own.
//!
//! A file that is alone (no other file of its document in the folder, and
//! no history here yet) isn't imported: there is nothing to tidy.
//!
//! # Order
//!
//! Oldest first by the stamp chain where two files of a document carry one
//! (a version that is in another file's chain came before it), otherwise by
//! modified time (then name).
//!
//! # What counts as version noise in a name
//!
//! See [`base_name`]. The rule for numbers that matter: **a year alone, or
//! a month with a year, is part of the name** (it names a period:
//! `Budget 2025.xlsx` and `Budget 2026.xlsx`, `Laporan November 2026` and
//! `Laporan Oktober 2026` are different documents). Only a full date (day,
//! month and year, or day and month) is noise, since that is when a copy
//! was saved. A bare number is also kept (`Bab 2` and `Bab 3` are different
//! chapters), except right after a version word (`FINAL_2`, `rev 3`,
//! `v.2`) or alone in brackets (`(1)`, a browser's second download).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context as _, Result};
use serde::Serialize;

use crate::id;
use crate::stamp::{self, Stamp};
use crate::store::{Added, Kind, NewVersion, Store};

/// Which app a file belongs to; documents never mix apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum App {
    Docs,
    Sheets,
    Slides,
}

impl App {
    /// The app of a `.docx` / `.xlsx` / `.pptx` path (and their macro and
    /// template forms).
    pub fn of(path: &Path) -> Option<App> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "docx" | "docm" | "dotx" | "dotm" => Some(App::Docs),
            "xlsx" | "xlsm" | "xltx" | "xltm" => Some(App::Sheets),
            "pptx" | "pptm" | "potx" | "potm" => Some(App::Slides),
            _ => None,
        }
    }
}

/// How to read the folder.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Also read the folders inside it.
    pub recursive: bool,
}

/// What importing a folder would do.
#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub dir: PathBuf,
    /// Documents to import, the ones with the most files first.
    pub groups: Vec<Group>,
    /// Files left out, and why.
    pub skipped: Vec<Skipped>,
}

/// One document: the files that are its versions.
#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub app: App,
    /// The newest file's name.
    pub title: String,
    /// The name with the version noise taken out ([`base_name`]).
    pub base: String,
    /// The document's lineage ID when its files carry one or are already
    /// in the store; `None`: a new history is made.
    pub lineage: Option<String>,
    /// Versions this document already has in the store.
    pub existing_versions: usize,
    /// Oldest first.
    pub files: Vec<PlanFile>,
}

impl Group {
    /// The newest file (the one to open afterwards).
    pub fn newest(&self) -> Option<&PlanFile> {
        self.files.last()
    }

    /// Files that would become new versions.
    pub fn new_files(&self) -> usize {
        self.files
            .iter()
            .filter(|f| f.status == FileStatus::New)
            .count()
    }
}

/// A file in a [`Group`].
#[derive(Debug, Clone, Serialize)]
pub struct PlanFile {
    pub path: PathBuf,
    pub name: String,
    /// Modified time, Unix seconds.
    pub time: u64,
    pub len: u64,
    pub sha256: String,
    /// The version ID in the file's Kantor stamp.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stamped_version: Option<String>,
    pub status: FileStatus,
}

/// What happens to a file of a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "status", content = "of")]
pub enum FileStatus {
    /// Added as a version.
    New,
    /// Its bytes are already a version of this document.
    AlreadyKept,
    /// The same bytes as an earlier file of the group (its name here).
    SameAs(String),
}

/// A file left out of the import.
#[derive(Debug, Clone, Serialize)]
pub struct Skipped {
    pub path: PathBuf,
    pub name: String,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// Not a `.docx`, `.xlsx` or `.pptx` file.
    NotADocument,
    /// An Office or LibreOffice lock file, or a hidden file.
    LockOrHidden,
    Empty,
    Unreadable,
    /// No other version of it in the folder, and no history here.
    Alone,
}

impl SkipReason {
    /// In plain English (the CLI; the app has its own words).
    pub fn text(self) -> &'static str {
        match self {
            SkipReason::NotADocument => "not a .docx, .xlsx or .pptx file",
            SkipReason::LockOrHidden => "a lock file or a hidden file",
            SkipReason::Empty => "empty",
            SkipReason::Unreadable => "can't be read",
            SkipReason::Alone => "no other versions of it here",
        }
    }
}

/// A file read for the plan.
struct Candidate {
    path: PathBuf,
    name: String,
    app: App,
    base: String,
    time: u64,
    len: u64,
    sha: String,
    stamp: Option<Stamp>,
    /// Its lineage: from the stamp, or the store holding its bytes.
    lineage: Option<String>,
}

/// Read `dir` and propose its documents. Reads every file in full (to hash
/// it); writes nothing.
pub fn plan(store: &Store, dir: &Path, opts: Options) -> Result<Plan> {
    let mut files = Vec::new();
    list_files(dir, opts.recursive, &mut files)
        .with_context(|| format!("reading {}", dir.display()))?;
    files.sort();

    // Which lineage holds each version's bytes.
    let mut known: HashMap<String, String> = HashMap::new();
    let mut existing: HashMap<String, usize> = HashMap::new();
    for lineage in store.lineages()? {
        if let Some(m) = store.manifest(&lineage)? {
            for v in &m.versions {
                known.entry(v.sha256.clone()).or_insert(lineage.clone());
            }
            existing.insert(lineage, m.versions.len());
        }
    }

    let mut skipped = Vec::new();
    let mut cands = Vec::new();
    for path in files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let skip = |reason| Skipped {
            path: path.clone(),
            name: name.clone(),
            reason,
        };
        if name.starts_with('.') || name.starts_with("~$") {
            skipped.push(skip(SkipReason::LockOrHidden));
            continue;
        }
        let Some(app) = App::of(&path) else {
            skipped.push(skip(SkipReason::NotADocument));
            continue;
        };
        let (Ok(bytes), Ok(time)) = (std::fs::read(&path), mtime(&path)) else {
            skipped.push(skip(SkipReason::Unreadable));
            continue;
        };
        if bytes.is_empty() {
            skipped.push(skip(SkipReason::Empty));
            continue;
        }
        let sha = id::sha256(&bytes);
        let stamp = stamp::read(&bytes);
        let lineage = known
            .get(&sha)
            .cloned()
            .or_else(|| stamp.as_ref().map(|s| s.lineage.clone()));
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        cands.push(Candidate {
            base: base_name(&stem),
            path,
            name,
            app,
            time,
            len: bytes.len() as u64,
            sha,
            stamp,
            lineage,
        });
    }

    // Stamped documents, and which of them each (app, name) appears in.
    let mut by_lineage: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut names_in: HashMap<(App, String), HashSet<String>> = HashMap::new();
    let mut by_name: BTreeMap<(App, String), Vec<usize>> = BTreeMap::new();
    for (i, c) in cands.iter().enumerate() {
        match &c.lineage {
            Some(l) => {
                by_lineage.entry(l.clone()).or_default().push(i);
                names_in
                    .entry((c.app, c.base.clone()))
                    .or_default()
                    .insert(l.clone());
            }
            None => by_name.entry((c.app, c.base.clone())).or_default().push(i),
        }
    }
    let mut raw: Vec<(Option<String>, Vec<usize>)> = Vec::new();
    let mut lineage_slot: HashMap<String, usize> = HashMap::new();
    for (l, members) in by_lineage {
        lineage_slot.insert(l.clone(), raw.len());
        raw.push((Some(l), members));
    }
    for (key, members) in by_name {
        match names_in.get(&key) {
            Some(ls) if ls.len() == 1 => {
                let l = ls.iter().next().expect("one");
                raw[lineage_slot[l]].1.extend(members);
            }
            _ => raw.push((None, members)),
        }
    }

    let mut groups = Vec::new();
    for (lineage, members) in raw {
        let existing_versions = lineage
            .as_ref()
            .and_then(|l| existing.get(l).copied())
            .unwrap_or(0);
        let order = order(&cands, &members);
        if order.len() < 2 && existing_versions == 0 {
            for i in order {
                let c = &cands[i];
                skipped.push(Skipped {
                    path: c.path.clone(),
                    name: c.name.clone(),
                    reason: SkipReason::Alone,
                });
            }
            continue;
        }
        let mut seen: HashMap<&str, &str> = HashMap::new();
        let mut files = Vec::new();
        for &i in &order {
            let c = &cands[i];
            let status = if lineage.is_some() && known.get(&c.sha) == lineage.as_ref() {
                FileStatus::AlreadyKept
            } else if let Some(first) = seen.get(c.sha.as_str()) {
                FileStatus::SameAs((*first).to_owned())
            } else {
                FileStatus::New
            };
            seen.entry(&c.sha).or_insert(&c.name);
            files.push(PlanFile {
                path: c.path.clone(),
                name: c.name.clone(),
                time: c.time,
                len: c.len,
                sha256: c.sha.clone(),
                stamped_version: c
                    .stamp
                    .as_ref()
                    .and_then(|s| s.head())
                    .map(|h| h.version.clone()),
                status,
            });
        }
        let newest = &cands[*order.last().expect("not empty")];
        groups.push(Group {
            app: newest.app,
            title: newest.name.clone(),
            base: newest.base.clone(),
            lineage,
            existing_versions,
            files,
        });
    }
    groups.sort_by(|a, b| {
        b.files
            .len()
            .cmp(&a.files.len())
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    skipped.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Plan {
        dir: dir.to_path_buf(),
        groups,
        skipped,
    })
}

fn list_files(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let ty = e.file_type()?;
        let path = e.path();
        if ty.is_dir() {
            let hidden = e.file_name().to_string_lossy().starts_with('.');
            if recursive && !hidden {
                list_files(&path, true, out)?;
            }
        } else if ty.is_file() || (ty.is_symlink() && path.is_file()) {
            out.push(path);
        }
    }
    Ok(())
}

fn mtime(path: &Path) -> std::io::Result<u64> {
    let t = std::fs::metadata(path)?.modified()?;
    Ok(t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0))
}

/// `members` oldest first: a file whose stamped version is in another's
/// chain comes before it; otherwise by modified time, then name.
fn order(cands: &[Candidate], members: &[usize]) -> Vec<usize> {
    let n = members.len();
    // before[a] contains b: a must come before b.
    let mut indegree = vec![0usize; n];
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (a, &ia) in members.iter().enumerate() {
        let Some(sa) = &cands[ia].stamp else { continue };
        let Some(ha) = sa.head() else { continue };
        for (b, &ib) in members.iter().enumerate() {
            if a == b {
                continue;
            }
            let Some(sb) = &cands[ib].stamp else { continue };
            if sb.lineage != sa.lineage || sb.head().map(|h| &h.version) == Some(&ha.version) {
                continue;
            }
            if sb.chain.iter().any(|l| l.version == ha.version) {
                after[a].push(b);
                indegree[b] += 1;
            }
        }
    }
    let key = |k: usize| {
        let c = &cands[members[k]];
        (c.time, c.name.to_lowercase())
    };
    let mut done = vec![false; n];
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        // The oldest file that nothing still waiting must precede; on a
        // cycle (damaged stamps), the oldest of the rest.
        let pick = (0..n)
            .filter(|&k| !done[k] && indegree[k] == 0)
            .min_by_key(|&k| key(k))
            .or_else(|| (0..n).filter(|&k| !done[k]).min_by_key(|&k| key(k)))
            .expect("some left");
        done[pick] = true;
        for &b in &after[pick] {
            indegree[b] = indegree[b].saturating_sub(1);
        }
        out.push(members[pick]);
    }
    out
}

/// What [`apply`] did to one group.
#[derive(Debug, Clone, Serialize)]
pub struct Applied {
    pub lineage: String,
    pub title: String,
    /// Versions added.
    pub added: usize,
    /// Files whose bytes were already a version (or repeated in the folder).
    pub already: usize,
    /// The newest file of the group.
    pub newest: PathBuf,
}

/// Add the files of `plan.groups[i]` for each `i` in `which` (all groups
/// when `None`) to the store. Files are read again (a file changed since
/// the plan is added as it is now); none is written.
pub fn apply(store: &Store, plan: &Plan, which: Option<&[usize]>) -> Result<Vec<Applied>> {
    let mut out = Vec::new();
    for (gi, g) in plan.groups.iter().enumerate() {
        if which.is_some_and(|w| !w.contains(&gi)) {
            continue;
        }
        out.push(apply_group(store, g)?);
    }
    Ok(out)
}

fn apply_group(store: &Store, g: &Group) -> Result<Applied> {
    let lineage = g.lineage.clone().unwrap_or_else(id::new_lineage);
    let manifest = store.manifest(&lineage)?;
    let mut kept: HashMap<String, String> = HashMap::new();
    let mut ids: HashSet<String> = HashSet::new();
    let mut newest_time = 0;
    if let Some(m) = &manifest {
        for v in &m.versions {
            kept.insert(v.sha256.clone(), v.id.clone());
            ids.insert(v.id.clone());
            newest_time = newest_time.max(v.time);
        }
    }
    let (mut added, mut already) = (0, 0);
    let mut prev: Option<String> = None;
    for f in &g.files {
        let bytes =
            std::fs::read(&f.path).with_context(|| format!("reading {}", f.path.display()))?;
        let sha = id::sha256(&bytes);
        if let Some(v) = kept.get(&sha) {
            prev = Some(v.clone());
            already += 1;
            continue;
        }
        let head = stamp::read(&bytes)
            .filter(|s| s.lineage == lineage)
            .and_then(|s| s.head().cloned());
        let (vid, parent) = match head {
            // The version the file says it is.
            Some(h) if !ids.contains(&h.version) => {
                let parent = h.parent.or_else(|| prev.clone());
                (Some(h.version), parent)
            }
            // That version is kept with other bytes: edited elsewhere since.
            Some(h) => (None, Some(h.version)),
            None => (None, prev.clone()),
        };
        // The document's name is its newest file's.
        let title = if f.time >= newest_time {
            f.name.as_str()
        } else {
            ""
        };
        let path = std::path::absolute(&f.path).unwrap_or_else(|_| f.path.clone());
        let v = match store.add(
            &lineage,
            title,
            &bytes,
            NewVersion {
                id: vid,
                parent,
                time: f.time,
                author: None,
                label: Some(f.name.clone()),
                kind: Kind::Imported,
                path: Some(path),
            },
        )? {
            Added::New(v) => {
                added += 1;
                v
            }
            Added::Existing(v) => {
                already += 1;
                v
            }
        };
        newest_time = newest_time.max(f.time);
        kept.insert(sha, v.id.clone());
        ids.insert(v.id.clone());
        prev = Some(v.id);
    }
    Ok(Applied {
        lineage,
        title: g.title.clone(),
        added,
        already,
        newest: g
            .newest()
            .map(|f| f.path.clone())
            .unwrap_or_else(|| PathBuf::from(&g.title)),
    })
}

// ---- Names ------------------------------------------------------------

/// Words that mark a copy or a version, not the document (English and
/// Indonesian). Also matched with a number joined on: `final2`, `v3`,
/// `rev1`, `revisi2`.
const NOISE: &[&str] = &[
    "final", "finale", "fix", "fixed", "fixx", "latest", "terbaru", "terakhir", "rev", "revisi",
    "revisian", "revised", "revision", "ver", "versi", "version", "v", "copy", "kopi", "salinan",
    "draft", "draf", "new", "baru", "edit", "edited", "editan", "update", "updated", "upd",
    "clean", "acc", "approved", "ok", "oke", "done",
];

/// Version words after which the rest of the name is a note about who or
/// why (`revisi pak Budi`, `comments from Ani`), dropped unless it holds a
/// number (`revisi Bab 3` keeps `bab 3`).
const NOTE_OPENERS: &[&str] = &[
    "rev",
    "revisi",
    "revisian",
    "revised",
    "revision",
    "koreksi",
    "perbaikan",
    "review",
    "reviewed",
    "komentar",
    "comment",
    "comments",
    "catatan",
    "masukan",
    "edit",
    "edited",
    "editan",
    "acc",
    "approved",
];

/// Words that are noise only at the very start: `Copy of X`, `Salinan dari
/// X`, `Salinan X`, `New X` is kept (it may be the name).
const LEADING_COPY: &[&str] = &["copy", "salinan", "kopi"];
const LEADING_OF: &[&str] = &["of", "dari"];

const MONTHS: &[&str] = &[
    "jan",
    "januari",
    "january",
    "feb",
    "februari",
    "february",
    "mar",
    "maret",
    "march",
    "apr",
    "april",
    "mei",
    "may",
    "jun",
    "juni",
    "june",
    "jul",
    "juli",
    "july",
    "agu",
    "agt",
    "agustus",
    "aug",
    "august",
    "sep",
    "sept",
    "september",
    "okt",
    "oktober",
    "oct",
    "october",
    "nov",
    "november",
    "des",
    "desember",
    "dec",
    "december",
];

#[derive(Debug, Clone)]
struct Token {
    text: String,
    /// Alone in brackets: `(1)`, `[2]`.
    bracketed: bool,
    /// The separator before it was a dot, dash, underscore or slash (a date
    /// part), not a space.
    joined: bool,
}

fn tokens(s: &str) -> Vec<Token> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut sep_before = ' ';
    while i < chars.len() {
        let c = chars[i];
        if c.is_alphanumeric() {
            let start = i;
            while i < chars.len() && chars[i].is_alphanumeric() {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect::<String>().to_lowercase();
            let open = start > 0 && matches!(chars[start - 1], '(' | '[' | '{');
            let close = i < chars.len() && matches!(chars[i], ')' | ']' | '}');
            out.push(Token {
                text,
                bracketed: open && close,
                joined: matches!(sep_before, '.' | '-' | '_' | '/'),
            });
            sep_before = ' ';
        } else {
            // The last separator wins, except a space beside a dash
            // (`29 - 11`) still reads as a dash.
            if !(c.is_whitespace() && sep_before != ' ') {
                sep_before = if c.is_whitespace() { ' ' } else { c };
            }
            i += 1;
        }
    }
    out
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn num(s: &str) -> Option<u32> {
    if is_digits(s) && s.len() <= 4 {
        s.parse().ok()
    } else {
        None
    }
}

fn day_month(d: u32, m: u32) -> bool {
    (1..=31).contains(&d) && (1..=12).contains(&m)
}

fn year4(s: &str) -> bool {
    s.len() == 4 && num(s).is_some_and(|y| (1990..=2099).contains(&y))
}

/// A single token that is a whole date: `20261129`, `29112026`, `291126`,
/// `261129`.
fn compact_date(s: &str) -> bool {
    if !is_digits(s) {
        return false;
    }
    let part = |a: usize, b: usize| s[a..b].parse::<u32>().unwrap_or(0);
    match s.len() {
        8 => {
            (year4(&s[..4]) && day_month(part(6, 8), part(4, 6)))
                || (year4(&s[4..]) && day_month(part(0, 2), part(2, 4)))
        }
        6 => day_month(part(0, 2), part(2, 4)) || day_month(part(4, 6), part(2, 4)),
        _ => false,
    }
}

fn is_month(s: &str) -> bool {
    MONTHS.contains(&s)
}

/// How many tokens from `i` make a full date (day and month, with or
/// without a year), or 0.
fn date_len(t: &[Token], i: usize) -> usize {
    let at = |k: usize| t.get(i + k).map(|x| x.text.as_str());
    let joined = |k: usize| t.get(i + k).is_some_and(|x| x.joined);
    let Some(a) = at(0) else { return 0 };
    if compact_date(a) {
        return 1;
    }
    let (b, c) = (at(1), at(2));
    // 2026-11-29
    if year4(a)
        && let (Some(b), Some(c)) = (b, c)
        && joined(1)
        && joined(2)
        && let (Some(m), Some(d)) = (num(b), num(c))
        && b.len() <= 2
        && c.len() <= 2
        && day_month(d, m)
    {
        return 3;
    }
    if let Some(d) = num(a).filter(|_| a.len() <= 2) {
        // 29-11-2026, 29.11.26
        if let (Some(b), Some(c)) = (b, c)
            && joined(1)
            && joined(2)
            && let Some(m) = num(b)
            && b.len() <= 2
            && (year4(c) || (c.len() == 2 && is_digits(c)))
            && day_month(d, m)
        {
            return 3;
        }
        // 29 Nov 2026, 29 November
        if let Some(b) = b
            && is_month(b)
            && (1..=31).contains(&d)
        {
            return if c.is_some_and(year4) { 3 } else { 2 };
        }
    }
    0
}

fn noise_word(s: &str) -> bool {
    let word = s.trim_end_matches(|c: char| c.is_ascii_digit());
    !word.is_empty() && NOISE.contains(&word)
}

fn note_opener(s: &str) -> bool {
    let word = s.trim_end_matches(|c: char| c.is_ascii_digit());
    NOTE_OPENERS.contains(&word)
}

/// A file name (without its extension) with the version noise taken out:
/// lower case, words joined by single spaces. `Proposal_FINAL_revisi (1)`,
/// `Copy of Proposal - fix`, `proposal v2 2026-11-29` all give `proposal`.
///
/// Taken out:
/// * version words, alone or with a number joined on ([`NOISE`]: final,
///   fix, latest, rev, revisi, revisian, v2, ver, versi, copy, salinan,
///   draft, new, baru, edit, update…), and a number right after one
///   (`FINAL_2`, `ver 3`, `revisi ke-2`);
/// * `Copy of` / `Salinan dari` at the start;
/// * a number alone in brackets: `(1)`, `[2]`;
/// * full dates: `2026-11-29`, `29-11-2026`, `29.11.26`, `20261129`,
///   `291126`, `29 Nov 2026`, `29 November`;
/// * after a revision word (`revisi`, `review`, `komentar`, `edit`…), the
///   rest of the name when it has no number: a note about who or why
///   (`revisi pak Budi`).
///
/// Kept: everything else, including years and month-and-year periods
/// (`Budget 2025`, `Laporan November 2026`) and bare numbers (`Bab 2`).
/// A name that is all noise (`final (1)`) keeps its words instead, so it
/// only matches the same words.
pub fn base_name(stem: &str) -> String {
    let t = tokens(stem);
    let mut i = 0;
    // Copy of / Salinan dari, possibly repeated (`Copy of Copy of X`).
    while i < t.len() && LEADING_COPY.contains(&t[i].text.as_str()) {
        i += 1;
        if i < t.len() && LEADING_OF.contains(&t[i].text.as_str()) {
            i += 1;
        }
    }
    let mut kept: Vec<&str> = Vec::new();
    let mut after_version_word = false;
    while i < t.len() {
        let n = date_len(&t, i);
        if n > 0 {
            i += n;
            after_version_word = false;
            continue;
        }
        let tok = &t[i];
        let w = tok.text.as_str();
        if after_version_word && (is_digits(w) || w == "ke") {
            // `rev 2`, `revisi ke-2`, `FINAL_2`, `v.2.1`
            i += 1;
            continue;
        }
        after_version_word = false;
        if tok.bracketed && is_digits(w) {
            i += 1;
            continue;
        }
        if noise_word(w) || note_opener(w) {
            if note_opener(w) && !kept.is_empty() {
                // The note after it: skip a revision number, then drop the
                // rest unless it has a number of its own.
                let mut j = i + 1;
                while j < t.len() && (t[j].text == "ke" || is_digits(&t[j].text)) {
                    j += 1;
                }
                let rest_has_number = t[j..].iter().enumerate().any(|(k, x)| {
                    x.text.bytes().any(|b| b.is_ascii_digit())
                        && !(x.bracketed && is_digits(&x.text))
                        && date_len(&t, j + k) == 0
                        && !compact_date(&x.text)
                        && !noise_word(&x.text)
                });
                if !rest_has_number {
                    break;
                }
            }
            after_version_word = true;
            i += 1;
            continue;
        }
        kept.push(w);
        i += 1;
    }
    if kept.is_empty() {
        return t
            .iter()
            .map(|x| x.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
    }
    kept.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[track_caller]
    fn same(names: &[&str]) {
        let first = base_name(names[0]);
        assert!(!first.is_empty(), "{}", names[0]);
        for n in &names[1..] {
            assert_eq!(base_name(n), first, "{n} vs {}", names[0]);
        }
    }

    #[track_caller]
    fn different(a: &str, b: &str) {
        assert_ne!(base_name(a), base_name(b), "{a} vs {b}");
    }

    #[test]
    fn version_noise_is_taken_out() {
        same(&[
            "Proposal",
            "Proposal_v2",
            "Proposal FINAL",
            "Proposal_FINAL_revisi (1)",
            "Copy of Proposal - fix",
            "proposal-final-FINAL",
            "Proposal FINAL2",
            "Proposal ver 3",
            "Proposal versi 2",
            "Proposal v.2.1",
            "Proposal (2)",
            "Proposal - Copy",
            "Proposal - Copy (3)",
            "Salinan Proposal",
            "Salinan dari Proposal",
            "Copy of Copy of Proposal",
            "Proposal latest",
            "Proposal terbaru",
            "Proposal draft",
            "Proposal draf 2",
            "Proposal new",
            "Proposal baru",
            "Proposal edit",
            "Proposal fixed",
            "PROPOSAL rev1",
            "Proposal revisi ke-2",
            "Proposal revisian",
            "Proposal_2026-11-29",
            "Proposal 29-11-2026",
            "Proposal 29.11.26",
            "Proposal 291126",
            "Proposal 20261129",
            "Proposal 29 Nov 2026",
            "Proposal 29 November",
            "Proposal revisi pak Budi",
            "Proposal revisi 2 dari Bu Ani",
            "Proposal FINAL_2_revisi pak Budi (1)",
            "Proposal ACC dosen",
            "Proposal [1]",
            "proposal.final",
        ]);
        same(&[
            "Laporan Q3",
            "Laporan Q3 FINAL",
            "Laporan Q3 FINAL_2",
            "Laporan Q3 FINAL_2_revisi pak Budi (1)",
            "laporan_q3_v4",
        ]);
        same(&["Budget 2025", "Budget 2025 final", "Budget 2025 (1)"]);
        same(&[
            "Skripsi Bab 3",
            "Skripsi Bab 3 revisi",
            "Skripsi Bab 3 revisi pembimbing",
            "skripsi_bab_3_fix",
        ]);
        assert_eq!(base_name("Proposal_FINAL_revisi (1)"), "proposal");
        assert_eq!(base_name("Laporan Q3 FINAL_2"), "laporan q3");
    }

    #[test]
    fn meaningful_differences_stay() {
        different("Budget 2025", "Budget 2026");
        different("Laporan November 2026", "Laporan Oktober 2026");
        different("Laporan 2026-11", "Laporan 2026-10");
        different("Bab 2", "Bab 3");
        different("Skripsi Bab 2 revisi", "Skripsi Bab 3 revisi");
        different("Proposal", "Proposal Lampiran");
        different("Invoice 123456", "Invoice 123457");
        different("Laporan Akhir", "Laporan Kemajuan");
        different("Laporan Akhir", "Laporan");
        different("Q3", "Q4");
        different("Surat Tugas 01", "Surat Tugas 02");
    }

    #[test]
    fn all_noise_names_keep_their_words() {
        assert_eq!(base_name("final (1)"), "final 1");
        different("final", "draft");
        assert_eq!(base_name("Copy"), "copy");
        assert_eq!(base_name(""), "");
    }

    #[test]
    fn dates() {
        assert!(compact_date("20261129"));
        assert!(compact_date("29112026"));
        assert!(compact_date("291126"));
        assert!(!compact_date("123456"));
        assert!(!compact_date("2026"));
        assert_eq!(base_name("Notulen 2026-11-29 rapat"), "notulen rapat");
        // A year with a month is a period, kept.
        assert_eq!(base_name("Laporan Nov 2026"), "laporan nov 2026");
    }

    fn write(dir: &Path, name: &str, bytes: &[u8], age_days: u64) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let t = SystemTime::now() - Duration::from_secs(age_days * 86_400);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(t)
            .unwrap();
        path
    }

    fn names(g: &Group) -> Vec<&str> {
        g.files.iter().map(|f| f.name.as_str()).collect()
    }

    fn group<'a>(plan: &'a Plan, name: &str) -> &'a Group {
        plan.groups
            .iter()
            .find(|g| g.files.iter().any(|f| f.name == name))
            .unwrap_or_else(|| panic!("no group with {name}: {plan:#?}"))
    }

    #[test]
    fn groups_a_messy_folder() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let store = Store::new(d.join(".history"));
        let docx = crate::tests::docx;
        write(d, "Proposal.docx", &docx("one"), 9);
        write(d, "Proposal_v2.docx", &docx("two"), 7);
        write(d, "Proposal FINAL.docx", &docx("three"), 5);
        let four = docx("four");
        write(d, "Proposal_FINAL_revisi (1).docx", &four, 3);
        write(d, "Copy of Proposal - fix.docx", &four, 1);
        // Same name, other app.
        write(d, "Proposal.xlsx", b"sheet", 8);
        write(d, "Proposal final.xlsx", b"sheet 2", 2);
        // Years differ: two documents, each alone.
        write(d, "Budget 2025.xlsx", b"b25", 4);
        write(d, "Budget 2026.xlsx", b"b26", 4);
        write(d, "notes.txt", b"x", 1);
        write(d, "~$oposal.docx", b"lock", 1);
        write(d, "Empty.docx", b"", 1);
        std::fs::create_dir(d.join("old")).unwrap();
        write(&d.join("old"), "Proposal v0.docx", &docx("zero"), 20);

        let plan = plan(&store, d, Options::default()).unwrap();
        let p = group(&plan, "Proposal.docx");
        assert_eq!(p.app, App::Docs);
        assert_eq!(
            names(p),
            [
                "Proposal.docx",
                "Proposal_v2.docx",
                "Proposal FINAL.docx",
                "Proposal_FINAL_revisi (1).docx",
                "Copy of Proposal - fix.docx",
            ]
        );
        assert_eq!(
            p.files[4].status,
            FileStatus::SameAs("Proposal_FINAL_revisi (1).docx".into())
        );
        assert_eq!(p.new_files(), 4);
        assert_eq!(p.title, "Copy of Proposal - fix.docx");
        assert!(p.lineage.is_none());

        let s = group(&plan, "Proposal.xlsx");
        assert_eq!(s.app, App::Sheets);
        assert_eq!(s.files.len(), 2);
        assert_eq!(plan.groups.len(), 2, "{plan:#?}");

        let reason = |n: &str| {
            plan.skipped
                .iter()
                .find(|s| s.name == n)
                .map(|s| s.reason)
                .unwrap_or_else(|| panic!("{n} not skipped"))
        };
        assert_eq!(reason("Budget 2025.xlsx"), SkipReason::Alone);
        assert_eq!(reason("Budget 2026.xlsx"), SkipReason::Alone);
        assert_eq!(reason("notes.txt"), SkipReason::NotADocument);
        assert_eq!(reason("~$oposal.docx"), SkipReason::LockOrHidden);
        assert_eq!(reason("Empty.docx"), SkipReason::Empty);
        assert!(!plan.skipped.iter().any(|s| s.name == "Proposal v0.docx"));

        // Recursive: the old one joins, first.
        let deep = super::plan(&store, d, Options { recursive: true }).unwrap();
        assert_eq!(
            group(&deep, "Proposal.docx").files[0].name,
            "Proposal v0.docx"
        );

        // Planning wrote nothing.
        assert!(!d.join(".history").exists());

        // Apply: one history, labelled by file name, at the files' times.
        let before: Vec<_> = ["Proposal.docx", "Copy of Proposal - fix.docx"]
            .iter()
            .map(|n| std::fs::read(d.join(n)).unwrap())
            .collect();
        let gi = plan.groups.iter().position(|g| g.app == App::Docs).unwrap();
        let applied = apply(&store, &plan, Some(&[gi])).unwrap();
        assert_eq!(applied.len(), 1);
        assert_eq!((applied[0].added, applied[0].already), (4, 1));
        assert_eq!(applied[0].newest, d.join("Copy of Proposal - fix.docx"));
        let m = store.manifest(&applied[0].lineage).unwrap().unwrap();
        assert_eq!(m.versions.len(), 4);
        assert!(m.versions.iter().all(|v| v.kind == Kind::Imported));
        assert_eq!(
            m.versions
                .iter()
                .map(|v| v.label.as_deref().unwrap())
                .collect::<Vec<_>>(),
            [
                "Proposal.docx",
                "Proposal_v2.docx",
                "Proposal FINAL.docx",
                "Proposal_FINAL_revisi (1).docx",
            ]
        );
        for w in m.versions.windows(2) {
            assert_eq!(w[1].parent.as_deref(), Some(w[0].id.as_str()));
        }
        assert_eq!(m.versions[0].time, p.files[0].time);
        assert_eq!(m.title, "Proposal_FINAL_revisi (1).docx");
        assert_eq!(
            store.read(&m.lineage, &m.versions[0].id).unwrap(),
            before[0]
        );
        // The user's files are untouched.
        assert_eq!(std::fs::read(d.join("Proposal.docx")).unwrap(), before[0]);
        assert_eq!(
            std::fs::read(d.join("Copy of Proposal - fix.docx")).unwrap(),
            before[1]
        );

        // Planning again: the same document, known now, nothing new.
        let again = super::plan(&store, d, Options::default()).unwrap();
        let p2 = group(&again, "Proposal.docx");
        assert_eq!(p2.lineage.as_deref(), Some(m.lineage.as_str()));
        assert_eq!(p2.existing_versions, 4);
        assert_eq!(p2.new_files(), 0);
        let applied = apply(&store, &again, None).unwrap();
        let docs = applied.iter().find(|a| a.lineage == m.lineage).unwrap();
        assert_eq!(docs.added, 0);
        assert_eq!(
            store.manifest(&m.lineage).unwrap().unwrap().versions.len(),
            4
        );

        // Saving the newest file in Kantor continues the imported history.
        use kantor_core::save_hook::SaveHook as _;
        let hook = crate::hook::HistoryHook::new(store.clone(), Default::default());
        let newest = d.join("Copy of Proposal - fix.docx");
        let out = hook.before_write(&newest, docx("five"));
        let s = stamp::read(&out).unwrap();
        assert_eq!(s.lineage, m.lineage);
        assert_eq!(s.chain.len(), 2);
        assert_eq!(s.chain[0].version, m.versions[3].id);
    }

    #[test]
    fn stamps_group_and_order_before_names() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let store = Store::new(dir.path().join(".history"));
        let docx = crate::tests::docx;
        let s1 = Stamp::next(None, "2026-11-01");
        let s2 = Stamp::next(Some(&s1), "2026-11-02");
        let s3 = Stamp::next(Some(&s2), "2026-11-03");
        let other = Stamp::next(None, "2026-11-01");
        let st = |text: &str, s: &Stamp| stamp::write(&docx(text), s).unwrap();
        // The newest version has the oldest file time (copied back from a
        // USB stick): the chain wins.
        write(d, "Rencana Kerja.docx", &st("a", &s1), 5);
        write(d, "RK kirim ke klien.docx", &st("b", &s2), 4);
        write(d, "Rencana Kerja FINAL.docx", &st("c", &s3), 9);
        // An unstamped file with the same name joins the one stamped
        // document that has it, placed by its time (after FINAL: once the
        // stamped ones are in chain order, the oldest waiting goes first).
        write(d, "Rencana Kerja (1).docx", &docx("d"), 1);
        // The same name, another document: its own group.
        write(d, "Laporan.docx", &st("x", &other), 3);
        write(
            d,
            "Laporan v2.docx",
            &st("y", &Stamp::next(Some(&other), "2026-11-02")),
            2,
        );
        let third = Stamp::next(None, "2026-11-01");
        write(d, "Laporan final.docx", &st("z", &third), 1);
        write(
            d,
            "Laporan revisi.docx",
            &st("w", &Stamp::next(Some(&third), "2026-11-05")),
            0,
        );
        // Unstamped Laporan copy: two stamped documents share the name, so
        // it stays on its own (and alone, skipped).
        write(d, "Laporan (1).docx", &docx("u"), 0);

        let plan = plan(&store, d, Options::default()).unwrap();
        let rk = group(&plan, "Rencana Kerja.docx");
        assert_eq!(rk.lineage.as_deref(), Some(s1.lineage.as_str()));
        assert_eq!(
            names(rk),
            [
                "Rencana Kerja.docx",
                "RK kirim ke klien.docx",
                "Rencana Kerja FINAL.docx",
                "Rencana Kerja (1).docx",
            ]
        );
        let l1 = group(&plan, "Laporan.docx");
        let l2 = group(&plan, "Laporan final.docx");
        assert_eq!(l1.lineage.as_deref(), Some(other.lineage.as_str()));
        assert_eq!(l2.lineage.as_deref(), Some(third.lineage.as_str()));
        assert_eq!(names(l1), ["Laporan.docx", "Laporan v2.docx"]);
        assert!(
            plan.skipped
                .iter()
                .any(|s| s.name == "Laporan (1).docx" && s.reason == SkipReason::Alone)
        );

        let applied = apply(&store, &plan, None).unwrap();
        let a = applied.iter().find(|a| a.lineage == s1.lineage).unwrap();
        assert_eq!(a.added, 4);
        let m = store.manifest(&s1.lineage).unwrap().unwrap();
        // Stamped files keep their own version IDs.
        assert!(m.version(&s3.head().unwrap().version).is_some());
        assert_eq!(
            m.version(&s2.head().unwrap().version)
                .unwrap()
                .parent
                .as_deref(),
            Some(s1.head().unwrap().version.as_str())
        );
    }
}
