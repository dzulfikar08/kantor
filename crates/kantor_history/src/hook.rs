//! The save hook the app installs ([`kantor_core::save_hook`]): stamps each
//! `.docx` / `.xlsx` / `.pptx` save and keeps the saved file as a version,
//! on a worker thread so saving never waits for the history.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use crate::retention::{self, Policy};
use crate::stamp::{self, Stamp};
use crate::store::{Added, Kind, NewVersion, Store, Version};
use crate::{id, is_ooxml_path, is_template_path};

/// Largest unstamped file whose first save looks for its bytes in the
/// store ([`HistoryHook::imported`]).
const IMPORTED_MAX: u64 = 32 * 1024 * 1024;

/// A version kept, for whoever shows the history.
#[derive(Debug, Clone)]
pub struct Saved {
    pub path: PathBuf,
    pub lineage: String,
    pub version: Version,
}

type Listener = Box<dyn Fn(&Saved) + Send + Sync>;

struct Inner {
    store: Store,
    enabled: AtomicBool,
    author: Mutex<Option<String>>,
    /// Stamps written by `before_write`, waiting for `after_write`.
    pending: Mutex<HashMap<PathBuf, Pending>>,
    /// The last stamp written to each path by this process: a save whose
    /// package carries no stamp (Slides writes from the package it opened)
    /// continues it.
    written: Mutex<HashMap<PathBuf, Stamp>>,
    /// Labels for the next save of a path (Save Version…).
    labels: Mutex<HashMap<PathBuf, String>>,
    listeners: Mutex<Vec<Listener>>,
    jobs: Mutex<Sender<Job>>,
    /// Folders whose files are never stamped or kept (comparison files,
    /// earlier versions opened read-only).
    ignored: Mutex<Vec<PathBuf>>,
}

struct Pending {
    stamp: Stamp,
    /// False for derived files ([`kantor_core::save_hook::derived`]): they
    /// get a lineage of their own but no version.
    keep: bool,
}

enum Job {
    Keep {
        path: PathBuf,
        stamp: Stamp,
        label: Option<String>,
        /// The file as written, when it was read at once (a password-
        /// protected file, whose stamp can't be read back from disk).
        bytes: Option<Vec<u8>>,
    },
    Tidy,
    /// Every job sent before it is done.
    Flush(Sender<()>),
}

/// The app's history hook. Cheap to clone.
#[derive(Clone)]
pub struct HistoryHook {
    inner: Arc<Inner>,
}

impl HistoryHook {
    /// A hook keeping versions in `store` under `policy`, with its worker
    /// thread started (it also tidies the store once at start).
    pub fn new(store: Store, policy: Policy) -> HistoryHook {
        let (tx, rx) = mpsc::channel::<Job>();
        let inner = Arc::new(Inner {
            store,
            enabled: AtomicBool::new(true),
            author: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            written: Mutex::new(HashMap::new()),
            labels: Mutex::new(HashMap::new()),
            listeners: Mutex::new(Vec::new()),
            jobs: Mutex::new(tx),
            ignored: Mutex::new(Vec::new()),
        });
        let weak = Arc::downgrade(&inner);
        let spawned = std::thread::Builder::new()
            .name("kantor-history".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let Some(inner) = weak.upgrade() else { break };
                    inner.run(job, &policy);
                }
            });
        if let Err(e) = spawned {
            log::warn!("version history: can't start its thread: {e}");
        }
        let hook = HistoryHook { inner };
        hook.send(Job::Tidy);
        hook
    }

    /// Install this hook for the process (see [`kantor_core::save_hook`]).
    pub fn install(&self) {
        kantor_core::save_hook::install(Box::new(self.clone()));
    }

    pub fn store(&self) -> &Store {
        &self.inner.store
    }

    /// Turn stamping and keeping versions on or off (Settings).
    pub fn set_enabled(&self, on: bool) {
        self.inner.enabled.store(on, Ordering::Relaxed);
    }

    pub fn enabled(&self) -> bool {
        self.inner.enabled.load(Ordering::Relaxed)
    }

    /// The name versions are recorded under.
    pub fn set_author(&self, author: Option<String>) {
        *lock(&self.inner.author) = author.filter(|a| !a.trim().is_empty());
    }

    /// Never stamp or keep files under `dir`.
    pub fn ignore_under(&self, dir: PathBuf) {
        lock(&self.inner.ignored).push(dir);
    }

    fn ignored(&self, path: &Path) -> bool {
        lock(&self.inner.ignored)
            .iter()
            .any(|d| path.starts_with(d))
    }

    /// Name the version the next save of `path` makes.
    pub fn label_next_save(&self, path: &Path, label: String) {
        lock(&self.inner.labels).insert(path.to_path_buf(), label);
    }

    /// Call `f` (on the history thread) whenever a version is kept.
    pub fn on_saved(&self, f: impl Fn(&Saved) + Send + Sync + 'static) {
        lock(&self.inner.listeners).push(Box::new(f));
    }

    fn send(&self, job: Job) {
        let _ = lock(&self.inner.jobs).send(job);
    }

    /// Wait until the versions of saves made so far are kept (before
    /// something else writes over a saved file, such as Restore). Not on the
    /// history thread itself (an `on_saved` listener).
    pub fn flush(&self) {
        let (tx, rx) = mpsc::channel();
        self.send(Job::Flush(tx));
        let _ = rx.recv_timeout(std::time::Duration::from_secs(60));
    }

    /// The stamp a save of `bytes` to `path` continues.
    fn prior(&self, path: &Path, ours: Option<Stamp>) -> Option<Stamp> {
        let disk = stamp::read_file(path);
        match ours {
            Some(o) => match disk {
                // The file on disk descends from the package being saved
                // (Slides writes from the package it opened): continue the
                // file's chain.
                Some(d)
                    if d.lineage == o.lineage
                        && o.head()
                            .is_some_and(|h| d.chain.iter().any(|l| l.version == h.version)) =>
                {
                    Some(d)
                }
                _ => Some(o),
            },
            None => {
                // Only a stamp this process wrote to this very path; a
                // stamp found on disk alone may be a different document the
                // user is saving over.
                if let Some(w) = lock(&self.inner.written).get(path).cloned() {
                    return (disk.as_ref() == Some(&w)).then_some(w);
                }
                if disk.is_some() {
                    return None;
                }
                self.imported(path)
            }
        }
    }
}

impl HistoryHook {
    /// An unstamped file on disk whose bytes are a version in the store
    /// (imported from a folder, `import`): its first save in Kantor
    /// continues that history instead of starting a new one.
    fn imported(&self, path: &Path) -> Option<Stamp> {
        // Hashing runs inside the save (on the UI thread for Slides): big
        // files start a history of their own instead.
        if std::fs::metadata(path).ok()?.len() > IMPORTED_MAX {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let (m, v) = self.inner.store.find_sha(&id::sha256(&bytes)).ok()??;
        Some(Stamp {
            lineage: m.lineage,
            chain: vec![stamp::Link {
                version: v.id,
                parent: v.parent,
                day: id::day_of(v.time),
            }],
            template: is_template_path(path),
        })
    }
}

impl kantor_core::save_hook::SaveHook for HistoryHook {
    fn before_write(&self, path: &Path, bytes: Vec<u8>) -> Vec<u8> {
        if !self.enabled() || !is_ooxml_path(path) || !stamp::is_zip(&bytes) || self.ignored(path) {
            return bytes;
        }
        // A document started from a template, or a template saved from a
        // document, begins a history of its own (ADR 0010, copies).
        let template = is_template_path(path);
        // A derived file (a mail merge output) is a new document.
        let derived = kantor_core::save_hook::is_derived();
        let prior = if derived {
            None
        } else {
            self.prior(path, stamp::read(&bytes))
                .filter(|p| p.template == template)
        };
        let mut next = Stamp::next(prior.as_ref(), &id::today());
        next.template = template;
        match stamp::write(&bytes, &next) {
            Ok(stamped) => {
                lock(&self.inner.pending).insert(
                    path.to_path_buf(),
                    Pending {
                        stamp: next,
                        keep: !derived,
                    },
                );
                stamped
            }
            Err(e) => {
                log::info!("version history: not stamping {}: {e:#}", path.display());
                bytes
            }
        }
    }

    fn after_write(&self, path: &Path) {
        let Some(Pending { stamp, keep }) = lock(&self.inner.pending).remove(path) else {
            return;
        };
        if !keep {
            return;
        }
        lock(&self.inner.written).insert(path.to_path_buf(), stamp.clone());
        let label = lock(&self.inner.labels).remove(path);
        // A zip is read by the worker, which checks it still carries this
        // save's stamp; an encrypted file can't be checked that way, so
        // what this save wrote is read now.
        let bytes = if file_is_zip(path) {
            None
        } else {
            std::fs::read(path).ok()
        };
        self.send(Job::Keep {
            path: path.to_path_buf(),
            stamp,
            label,
            bytes,
        });
    }
}

impl Inner {
    fn run(&self, job: Job, policy: &Policy) {
        match job {
            Job::Keep {
                path,
                stamp,
                label,
                bytes,
            } => {
                if let Err(e) = self.keep(&path, &stamp, label, bytes, policy) {
                    log::warn!("version history: keeping {}: {e:#}", path.display());
                }
            }
            Job::Tidy => {
                if let Err(e) = retention::enforce_total(&self.store, policy) {
                    log::warn!("version history: tidying: {e:#}");
                }
            }
            Job::Flush(done) => {
                let _ = done.send(());
            }
        }
    }

    fn keep(
        &self,
        path: &Path,
        stamp: &Stamp,
        label: Option<String>,
        bytes: Option<Vec<u8>>,
        policy: &Policy,
    ) -> anyhow::Result<()> {
        let head = stamp.head();
        let bytes = match bytes {
            Some(b) => b,
            None => {
                let b = std::fs::read(path)?;
                // Saved over again (or restored) since: that save's job
                // keeps what is there now, under its own stamp.
                let on_disk = crate::stamp::read(&b);
                if on_disk.as_ref().and_then(|s| s.head()).map(|l| &l.version)
                    != head.map(|l| &l.version)
                {
                    return Ok(());
                }
                b
            }
        };
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let now = id::now_secs();
        let added = self.store.add(
            &stamp.lineage,
            &title,
            &bytes,
            NewVersion {
                id: head.map(|h| h.version.clone()),
                parent: head.and_then(|h| h.parent.clone()),
                time: now,
                author: lock(&self.author).clone(),
                label,
                kind: Kind::Auto,
                path: Some(path.to_path_buf()),
            },
        )?;
        retention::enforce_document(&self.store, &stamp.lineage, policy, now)?;
        let version = match added {
            Added::New(v) | Added::Existing(v) => v,
        };
        let saved = Saved {
            path: path.to_path_buf(),
            lineage: stamp.lineage.clone(),
            version,
        };
        for f in lock(&self.listeners).iter() {
            f(&saved);
        }
        Ok(())
    }
}

/// Before something writes over the file at `path` (Restore): keep its
/// `bytes` (stamped `current`, if readable) as a version of `lineage`
/// unless they already are one (edited in another program, saved with the
/// history off). Returns the version kept, if any.
pub fn keep_unkept(
    store: &Store,
    lineage: &str,
    path: &Path,
    bytes: &[u8],
    current: Option<&Stamp>,
    author: Option<String>,
) -> anyhow::Result<Option<Version>> {
    let sha = id::sha256(bytes);
    let m = store.manifest(lineage)?;
    if m.iter().flat_map(|m| &m.versions).any(|v| v.sha256 == sha) {
        return Ok(None);
    }
    // Its own version ID when it carries this document's stamp; otherwise
    // it follows the newest version.
    let head = current
        .filter(|s| s.lineage == lineage)
        .and_then(|s| s.head());
    let parent = match head {
        Some(h) => h.parent.clone(),
        None => m.as_ref().and_then(|m| m.newest()).map(|v| v.id.clone()),
    };
    let added = store.add(
        lineage,
        "",
        bytes,
        NewVersion {
            id: head.map(|h| h.version.clone()),
            parent,
            time: id::now_secs(),
            author,
            label: None,
            kind: Kind::Imported,
            path: Some(path.to_path_buf()),
        },
    )?;
    Ok(match added {
        Added::New(v) => Some(v),
        Added::Existing(_) => None,
    })
}

/// Whether the file at `path` starts like a zip package.
fn file_is_zip(path: &Path) -> bool {
    use std::io::Read as _;
    let mut magic = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok_and(|_| stamp::is_zip(&magic))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
