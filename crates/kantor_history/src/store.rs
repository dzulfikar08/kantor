//! The local history store (ADR 0010 §2).
//!
//! ```text
//! <root>/                       <data dir>/history by default
//!   blobs/ab/abcdef…            shared pieces of files, named by SHA-256
//!   docs/<lineage>/
//!     lock                      OS lock while a process changes this history
//!     manifest.json             the versions (see [`Manifest`])
//!     recipes/<version>.json    how to put a version's file back together
//! ```
//!
//! Writes go blobs first, then the recipe, then the manifest through a
//! temporary file and a rename (the commit point), so a crash leaves at most
//! blobs nothing uses; [`Store::collect_garbage`] removes those (only ones
//! older than an hour, so it never races a version being added).

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use crate::id;
use crate::zipsplit;

/// Manifest format; newer ones are refused rather than misread.
pub const FORMAT: u32 = 1;
const MANIFEST: &str = "manifest.json";
const LOCK: &str = "lock";
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// How a version came to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Taken on a save; thinned over time.
    Auto,
    /// Saved with a name by the user; kept until deleted.
    Named,
    /// A copy added from outside (a returned file, a folder import); kept.
    Imported,
}

/// One version of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Unix seconds.
    pub time: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub kind: Kind,
    /// Where the file was when this version was taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub len: u64,
    pub sha256: String,
}

/// A document's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub lineage: String,
    /// The file name it was last saved as, for lists.
    #[serde(default)]
    pub title: String,
    /// Oldest first.
    pub versions: Vec<Version>,
}

impl Manifest {
    pub fn newest(&self) -> Option<&Version> {
        self.versions.iter().max_by_key(|v| v.time)
    }

    pub fn version(&self, id: &str) -> Option<&Version> {
        self.versions.iter().find(|v| v.id == id)
    }
}

/// A version to add.
#[derive(Debug, Clone)]
pub struct NewVersion {
    /// The ID stamped into the file; a new one when `None`.
    pub id: Option<String>,
    pub parent: Option<String>,
    pub time: u64,
    pub author: Option<String>,
    pub label: Option<String>,
    pub kind: Kind,
    pub path: Option<PathBuf>,
}

/// What [`Store::add`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Added {
    New(Version),
    /// The same bytes were already there (as this version).
    Existing(Version),
}

#[derive(Debug, Serialize, Deserialize)]
struct Recipe {
    len: u64,
    sha256: String,
    pieces: Vec<RecipePiece>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum RecipePiece {
    Inline(String),
    Blob { sha256: String, len: u64 },
}

/// The history store at a root directory.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: impl Into<PathBuf>) -> Store {
        Store { root: root.into() }
    }

    /// `<data dir>/history`.
    pub fn open_default() -> Option<Store> {
        Some(Store::new(kantor_core::dirs::data_dir()?.join("history")))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn doc_dir(&self, lineage: &str) -> Result<PathBuf> {
        if !id::is_id(lineage) {
            bail!("not a document ID: {lineage}");
        }
        Ok(self.root.join("docs").join(lineage))
    }

    fn blob_path(&self, sha: &str) -> PathBuf {
        self.root.join("blobs").join(&sha[..2]).join(sha)
    }

    fn recipe_path(&self, lineage: &str, version: &str) -> Result<PathBuf> {
        if !id::is_id(version) {
            bail!("not a version ID: {version}");
        }
        Ok(self
            .doc_dir(lineage)?
            .join("recipes")
            .join(format!("{version}.json")))
    }

    fn lock(&self, lineage: &str) -> Result<File> {
        let dir = self.doc_dir(lineage)?;
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join(LOCK))?;
        file.lock()?;
        Ok(file)
    }

    /// The documents with a history.
    pub fn lineages(&self) -> Result<Vec<String>> {
        let dir = self.root.join("docs");
        let mut out = Vec::new();
        match fs::read_dir(&dir) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if id::is_id(&name) && e.path().join(MANIFEST).is_file() {
                        out.push(name);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        out.sort();
        Ok(out)
    }

    /// A document's history, if it has one.
    pub fn manifest(&self, lineage: &str) -> Result<Option<Manifest>> {
        let path = self.doc_dir(lineage)?.join(MANIFEST);
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let m: Manifest =
            serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
        if m.format > FORMAT {
            bail!("{} was written by a newer Kantor", path.display());
        }
        Ok(Some(m))
    }

    fn write_manifest(&self, m: &Manifest) -> Result<()> {
        let path = self.doc_dir(&m.lineage)?.join(MANIFEST);
        write_atomic(&path, serde_json::to_string_pretty(m)?.as_bytes())
    }

    /// The version whose file is `sha256`, in any history.
    pub fn find_sha(&self, sha256: &str) -> Result<Option<(Manifest, Version)>> {
        for lineage in self.lineages()? {
            if let Some(m) = self.manifest(&lineage)?
                && let Some(v) = m.versions.iter().find(|v| v.sha256 == sha256).cloned()
            {
                return Ok(Some((m, v)));
            }
        }
        Ok(None)
    }

    /// Keep `bytes` as a version of `lineage`. Bytes already kept (same
    /// hash) aren't kept twice: that version gets the newer label if one is
    /// given and turns named.
    pub fn add(&self, lineage: &str, title: &str, bytes: &[u8], new: NewVersion) -> Result<Added> {
        let _lock = self.lock(lineage)?;
        let mut m = self.manifest(lineage)?.unwrap_or_else(|| Manifest {
            format: FORMAT,
            lineage: lineage.to_owned(),
            title: String::new(),
            versions: Vec::new(),
        });
        if !title.is_empty() {
            m.title = title.to_owned();
        }
        let sha = id::sha256(bytes);
        if let Some(i) = m.versions.iter().position(|v| v.sha256 == sha) {
            let v = &mut m.versions[i];
            if new.label.is_some() {
                v.label = new.label.clone();
                v.kind = Kind::Named;
            }
            if let Some(p) = &new.path {
                v.path = Some(p.to_string_lossy().into_owned());
            }
            let v = v.clone();
            self.write_manifest(&m)?;
            return Ok(Added::Existing(v));
        }
        let vid = new
            .id
            .filter(|i| id::is_id(i) && m.version(i).is_none())
            .unwrap_or_else(id::new_version);
        self.write_recipe(lineage, &vid, bytes, &sha)?;
        let v = Version {
            id: vid,
            parent: new.parent.filter(|p| id::is_id(p)),
            time: new.time,
            author: new.author,
            label: new.label.clone(),
            kind: if new.label.is_some() && new.kind == Kind::Auto {
                Kind::Named
            } else {
                new.kind
            },
            path: new.path.map(|p| p.to_string_lossy().into_owned()),
            len: bytes.len() as u64,
            sha256: sha,
        };
        m.versions.push(v.clone());
        m.versions.sort_by_key(|v| v.time);
        self.write_manifest(&m)?;
        Ok(Added::New(v))
    }

    fn write_recipe(&self, lineage: &str, version: &str, bytes: &[u8], sha: &str) -> Result<()> {
        let mut pieces = Vec::new();
        let mut blobs = Vec::new();
        for p in zipsplit::split(bytes) {
            let data = &bytes[p.range.clone()];
            if p.blob {
                let h = id::sha256(data);
                let path = self.blob_path(&h);
                blobs.push((path.clone(), p.range.clone()));
                // A blob already there gets a fresh time, so garbage
                // collection (which spares recent blobs) can't take it
                // before this recipe is written.
                if !touch(&path) {
                    write_atomic(&path, data)?;
                }
                pieces.push(RecipePiece::Blob {
                    sha256: h,
                    len: data.len() as u64,
                });
            } else {
                pieces.push(RecipePiece::Inline(B64.encode(data)));
            }
        }
        let recipe = Recipe {
            len: bytes.len() as u64,
            sha256: sha.to_owned(),
            pieces,
        };
        write_atomic(
            &self.recipe_path(lineage, version)?,
            serde_json::to_string(&recipe)?.as_bytes(),
        )?;
        // A collection that looked at a reused blob just before it was
        // touched may have removed it: put it back.
        for (path, r) in blobs {
            if !path.is_file() {
                write_atomic(&path, &bytes[r])?;
            }
        }
        Ok(())
    }

    fn read_recipe(&self, lineage: &str, version: &str) -> Result<Recipe> {
        let path = self.recipe_path(lineage, version)?;
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        Ok(serde_json::from_str(&text)?)
    }

    /// The file of a version, byte for byte (checked against its hash).
    pub fn read(&self, lineage: &str, version: &str) -> Result<Vec<u8>> {
        let recipe = self.read_recipe(lineage, version)?;
        let mut out = Vec::with_capacity(recipe.len as usize);
        for p in recipe.pieces {
            match p {
                RecipePiece::Inline(s) => out.extend(B64.decode(s)?),
                RecipePiece::Blob { sha256, .. } => {
                    if !id::is_id(&sha256) {
                        bail!("damaged recipe");
                    }
                    let path = self.blob_path(&sha256);
                    out.extend(
                        fs::read(&path).with_context(|| format!("reading {}", path.display()))?,
                    );
                }
            }
        }
        if id::sha256(&out) != recipe.sha256 {
            bail!("version {version} is damaged (its checksum doesn't match)");
        }
        Ok(out)
    }

    /// Name a version (`None`: remove the name, and the version is thinned
    /// like any automatic one again).
    pub fn set_label(&self, lineage: &str, version: &str, label: Option<String>) -> Result<()> {
        let _lock = self.lock(lineage)?;
        let mut m = self
            .manifest(lineage)?
            .context("no history for this document")?;
        let v = m
            .versions
            .iter_mut()
            .find(|v| v.id == version)
            .context("no such version")?;
        v.label = label.filter(|l| !l.trim().is_empty());
        if v.label.is_some() {
            v.kind = Kind::Named;
        } else if v.kind == Kind::Named {
            v.kind = Kind::Auto;
        }
        self.write_manifest(&m)
    }

    /// Delete versions of a document (their blobs go at the next garbage
    /// collection).
    pub fn delete(&self, lineage: &str, versions: &[String]) -> Result<()> {
        if versions.is_empty() {
            return Ok(());
        }
        let _lock = self.lock(lineage)?;
        let Some(mut m) = self.manifest(lineage)? else {
            return Ok(());
        };
        m.versions.retain(|v| !versions.contains(&v.id));
        self.write_manifest(&m)?;
        for v in versions {
            let _ = fs::remove_file(self.recipe_path(lineage, v)?);
        }
        Ok(())
    }

    /// Delete a document's whole history.
    pub fn forget(&self, lineage: &str) -> Result<()> {
        let dir = self.doc_dir(lineage)?;
        match fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// Disk used by a document's versions: inline bytes plus each distinct
    /// blob once.
    pub fn size_of(&self, lineage: &str, versions: &[Version]) -> u64 {
        let mut seen = HashSet::new();
        let mut total = 0u64;
        for v in versions {
            let Ok(r) = self.read_recipe(lineage, &v.id) else {
                continue;
            };
            for p in r.pieces {
                match p {
                    RecipePiece::Inline(s) => total += s.len() as u64 * 3 / 4,
                    RecipePiece::Blob { sha256, len } => {
                        if seen.insert(sha256) {
                            total += len;
                        }
                    }
                }
            }
        }
        total
    }

    /// The blobs a document's versions use. A recipe that is there but
    /// can't be read is an error: its blobs would look unused.
    fn blobs_of(
        &self,
        lineage: &str,
        versions: &[Version],
        into: &mut HashSet<String>,
    ) -> Result<()> {
        for v in versions {
            let r = match self.read_recipe(lineage, &v.id) {
                Ok(r) => r,
                // Deleted since the manifest was read.
                Err(_) if !self.recipe_path(lineage, &v.id)?.exists() => continue,
                Err(e) => return Err(e),
            };
            for p in r.pieces {
                if let RecipePiece::Blob { sha256, .. } = p {
                    into.insert(sha256);
                }
            }
        }
        Ok(())
    }

    /// Total size of all blobs.
    pub fn blobs_size(&self) -> u64 {
        walk_files(&self.root.join("blobs"))
            .iter()
            .filter_map(|p| p.metadata().ok())
            .map(|m| m.len())
            .sum()
    }

    /// Remove blobs no recipe uses (older than an hour). Returns bytes freed.
    pub fn collect_garbage(&self) -> Result<u64> {
        self.collect_garbage_older_than(Duration::from_secs(3600))
    }

    /// [`Store::collect_garbage`] for blobs older than five minutes: after
    /// deleting versions on purpose. A version being added by another
    /// process writes its recipe milliseconds after its blobs.
    pub fn collect_garbage_now(&self) -> Result<u64> {
        self.collect_garbage_older_than(Duration::from_secs(300))
    }

    fn collect_garbage_older_than(&self, age: Duration) -> Result<u64> {
        let mut used = HashSet::new();
        for lineage in self.lineages()? {
            if let Some(m) = self.manifest(&lineage)? {
                self.blobs_of(&lineage, &m.versions, &mut used)
                    .context("not collecting garbage")?;
            }
        }
        let cutoff = SystemTime::now() - age;
        let mut freed = 0;
        for path in walk_files(&self.root.join("blobs")) {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            let Some(name) = name else { continue };
            if used.contains(&name) {
                continue;
            }
            let Ok(meta) = path.metadata() else { continue };
            if meta.modified().is_ok_and(|t| t > cutoff) {
                continue;
            }
            if fs::remove_file(&path).is_ok() {
                freed += meta.len();
            }
        }
        Ok(freed)
    }
}

fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk_files(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// Set a file's modified time to now; false when it isn't there (or can't
/// be touched).
fn touch(path: &Path) -> bool {
    path.is_file()
        && OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|f| f.set_modified(SystemTime::now()))
            .is_ok()
}

/// Write through `<path>.tmp-<pid>-<n>` and a rename (`n` counts this
/// process's writes, so two threads never share a temporary file).
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = PathBuf::from(tmp);
    let result = (|| -> io::Result<()> {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.with_context(|| format!("writing {}", path.display()))
}
