//! Vaults: folders of notes shared by every note view opened in them.
//!
//! A [`VaultState`] entity holds the folder's link index
//! ([`notes_engine::vault::Vault`]), read in the background when the vault
//! opens and kept up to date as notes are saved, created and renamed. The
//! app keeps one per folder ([`Vaults`]); a note opened inside a known
//! vault, or inside a folder with Obsidian's `.obsidian` settings folder,
//! joins it. A note's views ([`crate::NotesView`]) register themselves so
//! renames can edit open notes through their editors (one undo step each)
//! instead of behind their backs.
//!
//! The folder is watched ([`notify`]: inotify, FSEvents,
//! ReadDirectoryChangesW). Events are gathered until the folder is quiet
//! for a moment, then the files they name are read in the background and
//! compared with the index ([`notes_engine::watch`]): Kantor's own saves
//! match it already and change nothing. Open notes changed outside Kantor
//! reload, or ask first when they have unsaved edits ([`crate::disk`]).

use std::hash::{Hash as _, Hasher as _};
use std::path::{Path, PathBuf};

use gpui_kit::*;
use notes_engine::vault::{Splice, Vault};
use notes_engine::watch::{self, DiskChange};

use crate::NotesView;

/// One folder of notes.
pub struct VaultState {
    pub index: Vault,
    /// Still reading the folder.
    pub loading: bool,
    /// Counts changes to the index (graphs and panels rebuild on it).
    pub revision: u64,
    /// Note views open in this vault.
    views: Vec<WeakEntity<NotesView>>,
    /// The last rename, for Undo Rename.
    pub last_rename: Option<RenameUndo>,
    /// Watches the folder (dropped with the vault).
    _watcher: Option<notify::RecommendedWatcher>,
    _watch_task: Option<Task<()>>,
}

/// How long the folder must be quiet before changes are read (a sync
/// client or `git checkout` writes many files in a burst).
const QUIET: std::time::Duration = std::time::Duration::from_millis(300);
/// Read the changes after this long even if events keep coming.
const MAX_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// What undoes a rename: the file's move and the link splices.
#[derive(Clone, Debug)]
pub struct RenameUndo {
    pub old_path: PathBuf,
    pub new_path: PathBuf,
    /// Per changed file (its path after the rename): the splices that put
    /// its links back, and a hash of the text they apply to.
    pub files: Vec<(PathBuf, Vec<Splice>, u64)>,
}

/// What an open note hears about its file.
enum ViewNews {
    Bytes(Vec<u8>),
    Deleted,
    Moved(PathBuf),
}

/// The app's open vaults.
#[derive(Default)]
pub struct Vaults(pub Vec<Entity<VaultState>>);

impl Global for Vaults {}

/// A hash of a note's text (to check a file is as a rename left it).
pub fn text_hash(text: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// `p` with symlinks and `..` resolved (as given if that fails).
pub fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// The open vault holding `path`, or the folder with Obsidian settings
/// above it (opened as a vault).
pub fn vault_for(path: &Path, cx: &mut App) -> Option<Entity<VaultState>> {
    let path = canonical(path);
    if let Some(v) = cx.try_global::<Vaults>().and_then(|vs| {
        vs.0.iter()
            .filter(|v| path.starts_with(&v.read(cx).index.root))
            // The innermost vault wins.
            .max_by_key(|v| v.read(cx).index.root.components().count())
            .cloned()
    }) {
        return Some(v);
    }
    let root = path
        .ancestors()
        .skip(1)
        .find(|d| d.join(".obsidian").is_dir())?
        .to_path_buf();
    Some(open_vault(root, cx))
}

/// The vault for folder `root` (read in the background the first time).
pub fn open_vault(root: PathBuf, cx: &mut App) -> Entity<VaultState> {
    let root = canonical(&root);
    if let Some(v) = cx
        .try_global::<Vaults>()
        .and_then(|vs| vs.0.iter().find(|v| v.read(cx).index.root == root).cloned())
    {
        return v;
    }
    let entity = cx.new(|_| VaultState {
        index: Vault::from_notes(&root, Vec::new()),
        loading: true,
        revision: 0,
        views: Vec::new(),
        last_rename: None,
        _watcher: None,
        _watch_task: None,
    });
    entity.update(cx, |v, cx| v.watch(cx));
    cx.default_global::<Vaults>().0.push(entity.clone());
    let weak = entity.downgrade();
    let scan = cx.background_spawn(async move { Vault::scan(&root) });
    cx.spawn(async move |cx| {
        let index = scan.await;
        let _ = weak.update(cx, |v, cx| {
            v.index = index;
            v.loading = false;
            v.revision += 1;
            cx.notify();
        });
    })
    .detach();
    entity
}

impl VaultState {
    pub fn root(&self) -> &Path {
        &self.index.root
    }

    pub(crate) fn add_view(&mut self, view: WeakEntity<NotesView>) {
        self.views.retain(|v| v.upgrade().is_some());
        self.views.push(view);
    }

    /// The open view of the note at `path`, other than `skip` (a view
    /// being updated can't be read).
    pub(crate) fn view_of(
        &self,
        path: &Path,
        cx: &App,
        skip: Option<EntityId>,
    ) -> Option<Entity<NotesView>> {
        let path = canonical(path);
        self.views
            .iter()
            .filter_map(WeakEntity::upgrade)
            .filter(|v| Some(v.entity_id()) != skip)
            .find(|v| v.read(cx).path(cx).is_some_and(|p| canonical(&p) == path))
    }

    /// Vault path of `path`.
    pub fn rel(&self, path: &Path) -> Option<String> {
        notes_engine::vault::rel_path(&self.index.root, &canonical(path))
    }

    /// A note was saved (or created) with `text`.
    pub fn note_saved(&mut self, path: &Path, text: &str, bom: bool, cx: &mut Context<Self>) {
        if let Some(rel) = self.rel(path)
            && notes_engine::is_note_path(path)
        {
            self.index.upsert(&rel, text, bom);
            self.revision += 1;
            cx.notify();
        }
    }

    /// Start watching the folder for changes made outside Kantor. If the
    /// system can't (too many watches, a network folder), "Read the folder
    /// again" still works.
    fn watch(&mut self, cx: &mut Context<Self>) {
        use notify::Watcher as _;
        let (tx, rx) = async_channel::unbounded::<Vec<PathBuf>>();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res
                && !matches!(ev.kind, notify::EventKind::Access(_))
                && !ev.paths.is_empty()
            {
                let _ = tx.try_send(ev.paths);
            }
        });
        let root = self.index.root.clone();
        let mut watcher = match watcher {
            Ok(w) => w,
            Err(e) => {
                log::warn!("can't watch {}: {e}", root.display());
                return;
            }
        };
        if let Err(e) = watcher.watch(&root, notify::RecursiveMode::Recursive) {
            log::warn!("can't watch {}: {e}", root.display());
            return;
        }
        self._watcher = Some(watcher);
        self._watch_task = Some(cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let mut paths = first;
                let began = std::time::Instant::now();
                // Wait for a quiet moment.
                loop {
                    cx.background_executor().timer(QUIET).await;
                    let mut more = false;
                    while let Ok(p) = rx.try_recv() {
                        paths.extend(p);
                        more = true;
                    }
                    if !more || began.elapsed() > MAX_WAIT {
                        break;
                    }
                }
                paths.sort();
                paths.dedup();
                let root = root.clone();
                let touched = cx
                    .background_executor()
                    .spawn(async move { watch::read_touched(&root, &paths) })
                    .await;
                let Ok(actions) = this.update(cx, |v, cx| v.apply_outside(touched, cx)) else {
                    break;
                };
                cx.update(|cx| {
                    for (view, news) in actions {
                        view.update(cx, |v, cx| match news {
                            ViewNews::Bytes(b) => v.changed_on_disk(b, cx),
                            ViewNews::Deleted => v.deleted_on_disk(cx),
                            ViewNews::Moved(p) => {
                                v.moved_to(p);
                                cx.notify();
                            }
                        });
                    }
                });
            }
        }));
    }

    /// Take changes read from disk into the index; returns what the open
    /// views of changed notes must hear (told after this update, as a view
    /// may read the vault).
    fn apply_outside(
        &mut self,
        touched: Vec<watch::Touched>,
        cx: &mut Context<Self>,
    ) -> Vec<(Entity<NotesView>, ViewNews)> {
        if self.loading {
            // The scan in progress reads the files as they are now.
            return Vec::new();
        }
        let changes = self.index.apply_disk(touched);
        if changes.is_empty() {
            return Vec::new();
        }
        self.revision += 1;
        cx.notify();
        let root = self.index.root.clone();
        let mut out = Vec::new();
        for c in changes {
            match c {
                DiskChange::Changed { rel, text, bom } => {
                    if let Some(view) = self.view_of(&root.join(&rel), cx, None) {
                        let mut bytes = Vec::with_capacity(text.len() + 3);
                        if bom {
                            bytes.extend_from_slice("\u{feff}".as_bytes());
                        }
                        bytes.extend_from_slice(text.as_bytes());
                        out.push((view, ViewNews::Bytes(bytes)));
                    }
                }
                DiskChange::Deleted { rel } => {
                    if let Some(view) = self.view_of(&root.join(&rel), cx, None) {
                        out.push((view, ViewNews::Deleted));
                    }
                }
                DiskChange::Renamed { from, to } => {
                    if let Some(view) = self.view_of(&root.join(&from), cx, None) {
                        out.push((view, ViewNews::Moved(root.join(&to))));
                    }
                }
                DiskChange::Created { .. } => {}
            }
        }
        out
    }

    /// Read the whole folder again (files changed outside Kantor).
    pub fn rescan(&mut self, cx: &mut Context<Self>) {
        let root = self.index.root.clone();
        self.loading = true;
        cx.notify();
        let scan = cx.background_spawn(async move { Vault::scan(&root) });
        cx.spawn(async move |this, cx| {
            let index = scan.await;
            let _ = this.update(cx, |v, cx| {
                v.index = index;
                v.loading = false;
                v.revision += 1;
                cx.notify();
            });
        })
        .detach();
    }
}

/// Write `text` to `path` (with a byte-order mark when `bom`).
pub(crate) fn write_note(path: &Path, text: &str, bom: bool) -> anyhow::Result<()> {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if bom {
        bytes.extend_from_slice("\u{feff}".as_bytes());
    }
    bytes.extend_from_slice(text.as_bytes());
    Ok(kantor_core::fsx::write_atomic(path, &bytes)?)
}

/// A file's text and whether it had a byte-order mark.
pub(crate) fn read_note(path: &Path) -> Option<(String, bool)> {
    let bytes = std::fs::read(path).ok()?;
    let b = notes_engine::Buffer::from_bytes(&bytes).ok()?;
    Some((b.text().to_owned(), b.has_bom()))
}
