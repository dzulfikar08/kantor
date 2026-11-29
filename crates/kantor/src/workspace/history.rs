//! Version history in the app (ADR 0010, `kantor_history`).
//!
//! Every save of a `.docx`, `.xlsx` or `.pptx` is stamped with the
//! document's lineage IDs and kept as a version (the save hook, installed
//! once per process). Here: the Version History panel (in the inspector's
//! place), Save Version…, opening an earlier version read-only, restoring
//! one, and the bar over a document that is an older copy, a newer copy
//! saved elsewhere, or a copy changed in another program.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogDescription, DialogFooter};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_core::layout::PaneId;
use kantor_core::settings::Settings;
use kantor_history::hook::HistoryHook;
use kantor_history::retention::Policy;
use kantor_history::stamp::{self, Stamp};
use kantor_history::{Kind, Manifest, NewVersion, Recognition, Store, Version, id};
use kantor_ui::components::section_label;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::metrics::*;
use kantor_ui::tokens;

use super::Workspace;
use super::read_only::ReadOnly;

mod cloud_revisions;
mod import;

/// The process's hook (one per process, shared by every window).
static HOOK: OnceLock<Option<HistoryHook>> = OnceLock::new();

fn shared_hook() -> Option<HistoryHook> {
    HOOK.get_or_init(|| {
        if std::env::var_os("KANTOR_NO_HISTORY").is_some() {
            return None;
        }
        let store = Store::open_default()?;
        let hook = HistoryHook::new(store, Policy::default());
        let settings = Settings::load();
        hook.set_author(Some(settings.author_name()));
        hook.set_enabled(settings.history.enabled);
        if let Some(dir) = versions_dir() {
            hook.ignore_under(dir);
        }
        hook.install();
        Some(hook)
    })
    .clone()
}

/// The version history's state in a window.
#[derive(Default)]
pub(super) struct History {
    hook: Option<HistoryHook>,
    docs: HashMap<PaneId, DocHistory>,
    /// The version row picked in the panel.
    selected: Option<String>,
    /// The versions the drive keeps of cloud documents.
    cloud: HashMap<PaneId, cloud_revisions::CloudRevs>,
}

#[derive(Clone, Default)]
struct DocHistory {
    path: PathBuf,
    /// The version the file on disk is (its stamp's head).
    head: Option<String>,
    manifest: Option<Manifest>,
    bar: Option<Bar>,
}

/// What the bar over a document says.
#[derive(Clone)]
enum Bar {
    Older { newest: Version },
    NewerCopy { base: Option<Version>, stamp: Stamp },
    Edited { since: Version },
}

/// Where version `v` of `m` (a document at `path`) is written to be opened:
/// `<versions>/<lineage>/<name> (<when>).<ext>`.
fn version_file(path: &Path, m: &Manifest, v: &Version) -> Option<PathBuf> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_else(|| "docx".into());
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Document".into());
    let label = when(v.time).replace(':', ".");
    Some(
        versions_dir()?
            .join(&m.lineage)
            .join(format!("{stem} ({label}).{ext}")),
    )
}

fn write_version(store: &Store, lineage: &str, version: &str, to: &Path) -> anyhow::Result<()> {
    let bytes = store.read(lineage, version)?;
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    kantor_core::fsx::write_atomic(to, &bytes)?;
    Ok(())
}

/// Earlier versions opened read-only are written here.
pub(crate) fn versions_dir() -> Option<PathBuf> {
    Some(kantor_core::dirs::cache_dir()?.join("versions"))
}

fn is_version_copy(path: &Path) -> bool {
    versions_dir().is_some_and(|d| path.starts_with(d))
}

/// A version's time as the user reads it: `14:20` today, `Yesterday 14:20`,
/// `28 Nov 2026, 14:20`.
fn when(secs: u64) -> String {
    use chrono::{Datelike as _, Local, TimeZone as _};
    let Some(t) = Local.timestamp_opt(secs as i64, 0).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let time = t.format("%H:%M").to_string();
    let date = t.date_naive();
    if date == today {
        time
    } else if today.pred_opt() == Some(date) {
        format!("{} {time}", tr("Yesterday", "Kemarin"))
    } else if date.year() == today.year() {
        format!("{}, {time}", t.format("%-d %b"))
    } else {
        format!("{}, {time}", t.format("%-d %b %Y"))
    }
}

/// A version's time of day (`14:20`), for rows under a day heading.
fn clock(secs: u64) -> String {
    use chrono::{Local, TimeZone as _};
    Local
        .timestamp_opt(secs as i64, 0)
        .single()
        .map(|t| t.format("%H:%M").to_string())
        .unwrap_or_default()
}

/// The day heading of a version in the panel.
fn day_heading(secs: u64) -> String {
    use chrono::{Local, TimeZone as _};
    let Some(t) = Local.timestamp_opt(secs as i64, 0).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let date = t.date_naive();
    if date == today {
        tr("Today", "Hari ini").into()
    } else if today.pred_opt() == Some(date) {
        tr("Yesterday", "Kemarin").into()
    } else {
        t.format("%-d %B %Y").to_string()
    }
}

fn kind_text(v: &Version) -> &'static str {
    match v.kind {
        Kind::Auto => tr("Saved", "Disimpan"),
        Kind::Named => tr("Saved version", "Versi disimpan"),
        Kind::Imported => tr("Added from a copy", "Ditambahkan dari salinan"),
    }
}

impl Workspace {
    pub(super) fn init_history(&mut self, cx: &mut Context<Self>) {
        let Some(hook) = shared_hook() else {
            return;
        };
        let (tx, rx) = async_channel::unbounded::<PathBuf>();
        hook.on_saved(move |s| {
            let _ = tx.send_blocking(s.path.clone());
        });
        cx.spawn(async move |this, cx| {
            while let Ok(path) = rx.recv().await {
                if this
                    .update(cx, |ws, cx| ws.history_saved(&path, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        self.history.hook = Some(hook);
    }

    fn history_store(&self) -> Option<Store> {
        self.history.hook.as_ref().map(|h| h.store().clone())
    }

    fn focused_pane_id(&self) -> Option<PaneId> {
        Some(self.tabs.get(self.active?)?.focused)
    }

    /// A version was kept for `path`: panes showing it reload their history.
    fn history_saved(&mut self, path: &Path, cx: &mut Context<Self>) {
        let panes: Vec<PaneId> = self
            .docs
            .iter()
            .filter(|(_, d)| d.view.path(cx).as_deref() == Some(path))
            .map(|(p, _)| *p)
            .collect();
        for pane in panes {
            // The user's own save: nothing to tell about this file.
            if let Some(h) = self.history.docs.get_mut(&pane) {
                h.bar = None;
            }
            self.history_check(pane, false, cx);
        }
    }

    /// Read `pane`'s file against the history (in the background): its
    /// versions for the panel, and, when `tell`, the bar.
    pub(super) fn history_check(&mut self, pane: PaneId, tell: bool, cx: &mut Context<Self>) {
        let Some(store) = self.history_store() else {
            return;
        };
        let Some(path) = self.docs.get(&pane).and_then(|d| d.view.path(cx)) else {
            return;
        };
        if !kantor_history::is_ooxml_path(&path) || is_version_copy(&path) {
            return;
        }
        let read = path.clone();
        let task = cx.background_spawn(async move {
            let bytes = std::fs::read(&read).ok()?;
            let head = stamp::read(&bytes).and_then(|s| s.head().map(|l| l.version.clone()));
            let rec = kantor_history::recognize(&store, &bytes).ok()?;
            Some((head, rec))
        });
        cx.spawn(async move |this, cx| {
            let Some((head, rec)) = task.await else {
                return;
            };
            let _ = this.update(cx, |ws, cx| {
                let still = ws
                    .docs
                    .get(&pane)
                    .is_some_and(|d| d.view.path(cx).as_deref() == Some(path.as_path()));
                if !still {
                    return;
                }
                let old_version = matches!(ws.read_only(pane), Some(ReadOnly::OldVersion { .. }));
                let entry = ws.history.docs.entry(pane).or_default();
                entry.path = path;
                entry.head = head;
                entry.manifest = rec.manifest().cloned();
                if tell && !old_version {
                    entry.bar = match rec {
                        Recognition::Older { newest, .. } => Some(Bar::Older { newest }),
                        Recognition::NewerCopy { base, stamp, .. } => {
                            Some(Bar::NewerCopy { base, stamp })
                        }
                        Recognition::EditedElsewhere { since, .. } => Some(Bar::Edited { since }),
                        _ => None,
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn forget_history(&mut self, pane: PaneId) {
        self.history.docs.remove(&pane);
        self.history.cloud.remove(&pane);
    }

    /// Palette: Version History (the inspector shows the history).
    pub(super) fn toggle_version_history(&mut self, cx: &mut Context<Self>) {
        if self.ui.inspector_open && self.ui.inspector_history {
            self.ui.inspector_open = false;
        } else {
            self.ui.inspector_open = true;
            self.ui.inspector_history = true;
            if let Some(pane) = self.focused_pane_id() {
                self.history_check(pane, false, cx);
                self.fetch_cloud_revisions(pane, true, cx);
            }
        }
        self.persist(cx);
        cx.notify();
    }

    /// Turn version history on or off (palette, panel) and remember it.
    /// Off, saves are written without the stamp and no version is kept;
    /// versions already kept stay.
    pub(super) fn toggle_history_enabled(&mut self, cx: &mut Context<Self>) {
        let Some(hook) = self.history.hook.clone() else {
            self.notice(
                tr(
                    "Version history is turned off for this session (KANTOR_NO_HISTORY).",
                    "Riwayat versi dimatikan untuk sesi ini (KANTOR_NO_HISTORY).",
                )
                .into(),
                cx,
            );
            return;
        };
        let on = !hook.enabled();
        hook.set_enabled(on);
        let mut settings = Settings::load();
        settings.history.enabled = on;
        if let Err(e) = settings.save() {
            log::warn!("saving settings: {e:#}");
        }
        let text = if on {
            tr(
                "Version history on: each save keeps a version",
                "Riwayat versi menyala: setiap penyimpanan menyimpan satu versi",
            )
        } else {
            tr(
                "Version history off: saves keep no versions (earlier ones stay)",
                "Riwayat versi mati: penyimpanan tidak menyimpan versi (versi sebelumnya tetap ada)",
            )
        };
        self.notice(text.into(), cx);
        if on && let Some(pane) = self.focused_pane_id() {
            self.history_check(pane, false, cx);
        }
        cx.notify();
    }

    /// The inspector shows the document's details again.
    pub(super) fn show_details(&mut self, cx: &mut Context<Self>) {
        self.ui.inspector_history = false;
        self.persist(cx);
        cx.notify();
    }

    fn history_unavailable(&mut self, cx: &mut Context<Self>) {
        self.notice(
            tr(
                "Version history is kept for .docx, .xlsx and .pptx files saved in Kantor.",
                "Riwayat versi disimpan untuk berkas .docx, .xlsx dan .pptx yang disimpan di Kantor.",
            )
            .into(),
            cx,
        );
    }

    /// Palette: Save Version… (asks for a name, then saves with it).
    pub(super) fn save_version(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.history.hook.is_none() || self.refuse_if_read_only(cx) {
            return;
        }
        if self.history.hook.as_ref().is_some_and(|h| !h.enabled()) {
            self.notice(
                tr(
                    "Version history is off. Turn it on in the Versions panel or the command palette.",
                    "Riwayat versi mati. Nyalakan di panel Versi atau palet perintah.",
                )
                .into(),
                cx,
            );
            return;
        }
        let Some(pane) = self.focused_pane_id() else {
            return;
        };
        let Some(doc) = self.docs.get(&pane) else {
            return;
        };
        if let Some(path) = doc.view.path(cx)
            && !kantor_history::is_ooxml_path(&path)
        {
            self.history_unavailable(cx);
            return;
        }
        let ws = cx.entity().downgrade();
        ask_name(
            tr("Save Version", "Simpan Versi"),
            tr(
                "Name this version, like “Sent to client” or “Before the director’s review”. The name stays on this computer; it isn’t written into the file.",
                "Beri nama versi ini, misalnya “Dikirim ke klien” atau “Sebelum ditinjau direktur”. Nama ini hanya tersimpan di komputer ini, tidak ditulis ke dalam berkas.",
            ),
            String::new(),
            window,
            cx,
            move |name, window, cx| {
                let _ = ws.update(cx, |ws, cx| ws.save_version_named(pane, name, window, cx));
            },
        );
    }

    fn save_version_named(
        &mut self,
        pane: PaneId,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(hook), Some(doc)) = (self.history.hook.clone(), self.docs.get(&pane)) else {
            return;
        };
        let view = doc.view.clone();
        let path = view.path(cx);
        // Saved and kept already: name the version the file is.
        if let Some(path) = &path
            && !view.is_dirty(cx)
            && let Some(h) = self.history.docs.get(&pane)
            && let (Some(head), Some(m)) = (&h.head, &h.manifest)
            && m.version(head).is_some()
        {
            let (store, lineage, head) = (hook.store().clone(), m.lineage.clone(), head.clone());
            let task =
                cx.background_spawn(async move { store.set_label(&lineage, &head, Some(name)) });
            let path = path.clone();
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |ws, cx| match result {
                    Ok(()) => {
                        ws.notice(tr("Version saved.", "Versi disimpan.").into(), cx);
                        ws.history_saved(&path, cx);
                    }
                    Err(e) => ws.notice(format!("{e:#}"), cx),
                });
            })
            .detach();
            return;
        }
        // Otherwise the save makes the version (Save As first for a new
        // document: the label waits for the path it gets).
        match &path {
            Some(path) => hook.label_next_save(path, name),
            None => {
                self.notice(
                    tr(
                        "Save the document first, then save a version.",
                        "Simpan dokumen dulu, lalu simpan versinya.",
                    )
                    .into(),
                    cx,
                );
                view.save_as(window, cx);
                return;
            }
        }
        view.save(window, cx);
    }

    /// Write version `version` of the focused document's history to a file
    /// and open it read-only.
    fn open_version(
        &mut self,
        pane: PaneId,
        version: Version,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(store), Some(h)) = (self.history_store(), self.history.docs.get(&pane)) else {
            return;
        };
        let Some(m) = h.manifest.clone() else { return };
        let Some(file) = version_file(&h.path, &m, &version) else {
            return;
        };
        let (vid, lineage, target) = (version.id.clone(), m.lineage.clone(), file.clone());
        let task =
            cx.background_spawn(async move { write_version(&store, &lineage, &vid, &target) });
        let title = m.title.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |ws, window, cx| match result {
                Ok(()) => {
                    ws.open_paths(None, vec![file.clone()], window, cx);
                    if let Some((_, pane)) = ws.find_path(&file, cx) {
                        ws.set_read_only(
                            pane,
                            Some(ReadOnly::OldVersion {
                                title,
                                when: when(version.time),
                            }),
                            cx,
                        );
                    }
                }
                Err(e) => ws.notice(format!("{e:#}"), cx),
            });
        })
        .detach();
    }

    /// Compare `old` with `new` and open the comparison read-only (`what`:
    /// the banner's description of the two sides).
    pub(super) fn compare_paths(
        &mut self,
        old: PathBuf,
        new: PathBuf,
        what: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dir) = versions_dir().map(|d| d.join("compare")) else {
            return;
        };
        let stem = new
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Document".into());
        // A protected document: both copies open with its password, and
        // the comparison file is protected with it too.
        let password = self
            .docs
            .values()
            .find(|d| d.view.path(cx).as_deref() == Some(new.as_path()))
            .and_then(|d| d.view.password(cx));
        let password_again = password.clone();
        self.notice(tr("Comparing…", "Membandingkan…").into(), cx);
        let task = cx.background_spawn(async move {
            let cmp = crate::compare::compare_files_with(&old, &new, password.as_deref())?;
            let out = dir.join(format!(
                "{stem} ({}).{}",
                tr("changes", "perubahan"),
                cmp.kind.extension()
            ));
            std::fs::create_dir_all(&dir)?;
            let (summary, identical) = (cmp.summary.clone(), cmp.identical);
            if !identical {
                cmp.write(&out)?;
            }
            anyhow::Ok((out, summary, identical))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |ws, window, cx| match result {
                Ok((_, _, true)) => ws.notice(
                    tr(
                        "No differences: the two versions are the same.",
                        "Tidak ada perbedaan: kedua versi sama.",
                    )
                    .into(),
                    cx,
                ),
                Ok((out, summary, false)) => {
                    if let Some(pw) = password_again {
                        kantor_ui::office_password::remember(&out, pw);
                    }
                    // A comparison already open shows the new file.
                    if let Some((_, pane)) = ws.find_path(&out, cx) {
                        ws.reload_view(pane, window, cx);
                    } else {
                        ws.open_paths(None, vec![out.clone()], window, cx);
                    }
                    if let Some((_, pane)) = ws.find_path(&out, cx) {
                        ws.set_read_only(pane, Some(ReadOnly::Comparison { what, summary }), cx);
                    }
                }
                Err(e) => ws.notice(format!("{e:#}"), cx),
            });
        })
        .detach();
    }

    /// Compare version `version` with the document's saved file.
    fn compare_version(
        &mut self,
        pane: PaneId,
        version: Version,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(store), Some(h)) = (self.history_store(), self.history.docs.get(&pane)) else {
            return;
        };
        let Some(m) = h.manifest.clone() else { return };
        let Some(file) = version_file(&h.path, &m, &version) else {
            return;
        };
        let new = h.path.clone();
        if self.docs.get(&pane).is_some_and(|d| d.view.is_dirty(cx)) {
            self.notice(
                tr(
                    "Comparing with the saved file: changes not saved yet aren't included.",
                    "Membandingkan dengan berkas tersimpan: perubahan yang belum disimpan tidak disertakan.",
                )
                .into(),
                cx,
            );
        }
        let what = fill(
            tr(
                "Changes from the version saved {} to the current file",
                "Perubahan dari versi yang disimpan {} ke berkas saat ini",
            ),
            &[&when(version.time)],
        );
        let (vid, lineage, target) = (version.id.clone(), m.lineage.clone(), file.clone());
        let task =
            cx.background_spawn(async move { write_version(&store, &lineage, &vid, &target) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |ws, window, cx| match result {
                Ok(()) => ws.compare_paths(file, new, what, window, cx),
                Err(e) => ws.notice(format!("{e:#}"), cx),
            });
        })
        .detach();
    }

    /// The bar's Compare: the version this copy came from, with this copy.
    fn compare_bar(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let base = match self.history.docs.get(&pane).and_then(|h| h.bar.clone()) {
            Some(Bar::Edited { since }) => Some(since),
            Some(Bar::NewerCopy { base, .. }) => base,
            _ => None,
        };
        let base = base.or_else(|| {
            self.history
                .docs
                .get(&pane)
                .and_then(|h| h.manifest.as_ref())
                .and_then(|m| m.newest().cloned())
        });
        if let Some(v) = base {
            self.compare_version(pane, v, window, cx);
        }
    }

    /// Palette: Compare with File… (the picked file is the older side).
    pub(super) fn compare_with_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.focused_pane_id() else {
            return;
        };
        let Some(new) = self.docs.get(&pane).and_then(|d| d.view.path(cx)) else {
            self.notice(
                tr("Save the document first.", "Simpan dokumen dulu.").into(),
                cx,
            );
            return;
        };
        if crate::compare::Kind::of(&new).is_none() {
            self.notice(
                tr(
                    "Only .docx, .xlsx and .pptx files can be compared.",
                    "Hanya berkas .docx, .xlsx dan .pptx yang dapat dibandingkan.",
                )
                .into(),
                cx,
            );
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Compare with", "Bandingkan dengan").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(old) = paths.into_iter().next() else {
                return;
            };
            let name = |p: &Path| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            let what = fill(
                tr("Changes from “{}” to “{}”", "Perubahan dari “{}” ke “{}”"),
                &[&name(&old), &name(&new)],
            );
            let _ = this.update_in(cx, |ws, window, cx| {
                ws.compare_paths(old, new, what, window, cx)
            });
        })
        .detach();
    }

    /// Put version `version` back as the document's content. The current
    /// file stays in the history; the restored content is saved as a new
    /// version on top, so nothing is lost.
    fn restore_version(
        &mut self,
        pane: PaneId,
        version: Version,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Read-only (a cloud file someone else is editing, an earlier
        // version): nothing may be written over it.
        if self.read_only(pane).is_some() {
            self.refused(cx);
            return;
        }
        let Some(doc) = self.docs.get(&pane) else {
            return;
        };
        if doc.view.is_dirty(cx) {
            self.notice(
                tr(
                    "Save or discard your changes first.",
                    "Simpan atau buang perubahan Anda dulu.",
                )
                .into(),
                cx,
            );
            return;
        }
        let password = doc.view.password(cx);
        let cloud = self.cloud_autosaves(pane).is_some();
        let (Some(hook), Some(h)) = (self.history.hook.clone(), self.history.docs.get(&pane))
        else {
            return;
        };
        let Some(m) = h.manifest.clone() else { return };
        let path = h.path.clone();
        let restored_from = when(version.time);
        let label = fill(
            tr("Restored from {}", "Dipulihkan dari {}"),
            &[&restored_from],
        );
        let author = Settings::load().author_name();
        let password_again = password.clone();
        let task = cx.background_spawn(async move {
            let store = hook.store();
            let bytes = store.read(&m.lineage, &version.id)?;
            // A password-protected document is kept as written (encrypted):
            // open it with the document's password, and protect the
            // restored file with that password again.
            let plain = if stamp::is_zip(&bytes) {
                bytes
            } else {
                let different = || {
                    anyhow::anyhow!(
                        "{}",
                        tr(
                            "This version has a different password than the document now: open it, then use Save As.",
                            "Versi ini memakai kata sandi yang berbeda dari dokumen sekarang: buka versinya, lalu gunakan Simpan Sebagai.",
                        )
                    )
                };
                let pw = password.as_deref().ok_or_else(different)?;
                kantor_crypt::decrypt(&bytes, pw).map_err(|_| different())?
            };
            // The file as it is now must be in the history before it is
            // written over: saves still being kept first, then the file
            // itself if it isn't a version (edited in another program, or
            // saved with the history off).
            hook.flush();
            let on_disk = std::fs::read(&path).ok();
            let current = on_disk.as_ref().and_then(|b| match password.as_deref() {
                Some(pw) => kantor_crypt::decrypt(b, pw)
                    .ok()
                    .and_then(|b| stamp::read(&b)),
                None => stamp::read(b),
            });
            if let Some(b) = &on_disk {
                kantor_history::hook::keep_unkept(
                    store,
                    &m.lineage,
                    &path,
                    b,
                    current.as_ref(),
                    Some(author.clone()),
                )?;
            }
            // A new version on top of the file as it is now.
            let prior = current
                .filter(|s| s.lineage == m.lineage)
                .or_else(|| stamp::read(&plain));
            let mut next = Stamp::next(prior.as_ref(), &id::today());
            // A template stays one (its documents start their own history).
            next.template = kantor_history::is_template_path(&path);
            let out = stamp::write(&plain, &next).unwrap_or(plain);
            let out = match password.as_deref() {
                Some(pw) => kantor_crypt::encrypt(&out, pw)?,
                None => out,
            };
            kantor_core::fsx::write_atomic(&path, &out)?;
            let head = next.head().cloned();
            store.add(
                &next.lineage,
                &m.title,
                &out,
                NewVersion {
                    id: head.as_ref().map(|h| h.version.clone()),
                    parent: head.and_then(|h| h.parent),
                    time: id::now_secs(),
                    author: Some(author),
                    label: Some(label),
                    kind: Kind::Named,
                    path: Some(path.clone()),
                },
            )?;
            anyhow::Ok(path)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |ws, window, cx| match result {
                Ok(path) => {
                    if let Some(pw) = password_again {
                        kantor_ui::office_password::remember(&path, pw);
                    }
                    ws.reload_view(pane, window, cx);
                    ws.history_saved(&path, cx);
                    // A cloud document: the restored working copy goes up
                    // like any save.
                    if cloud {
                        ws.cloud_doc_changed(pane, window, cx);
                    }
                    ws.notice(
                        fill(
                            tr("Restored the version of {}.", "Versi {} dipulihkan."),
                            &[&restored_from],
                        ),
                        cx,
                    );
                }
                Err(e) => ws.notice(format!("{e:#}"), cx),
            });
        })
        .detach();
    }

    /// Rename (or name) a version.
    fn name_version(
        &mut self,
        pane: PaneId,
        version: Version,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(store), Some(m)) = (
            self.history_store(),
            self.history
                .docs
                .get(&pane)
                .and_then(|h| h.manifest.clone()),
        ) else {
            return;
        };
        let ws = cx.entity().downgrade();
        ask_name(
            tr("Name Version", "Beri Nama Versi"),
            tr(
                "Named versions are kept until you delete them. An empty name lets the version be thinned out like other automatic ones.",
                "Versi bernama disimpan sampai Anda menghapusnya. Nama kosong membuat versi ini dapat dirampingkan seperti versi otomatis lainnya.",
            ),
            version.label.clone().unwrap_or_default(),
            window,
            cx,
            move |name, _, cx| {
                let (store, lineage, vid) = (store.clone(), m.lineage.clone(), version.id.clone());
                let _ = ws.update(cx, |_, cx| {
                    let task =
                        cx.background_spawn(
                            async move { store.set_label(&lineage, &vid, Some(name)) },
                        );
                    cx.spawn(async move |this, cx| {
                        let result = task.await;
                        let _ = this.update(cx, |ws, cx| {
                            if let Err(e) = result {
                                ws.notice(format!("{e:#}"), cx);
                            }
                            ws.history_check(pane, false, cx);
                        });
                    })
                    .detach();
                });
            },
        );
    }

    /// The bar's Add to History: keep the file as it is as a version.
    fn add_to_history(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        let (Some(store), Some(h)) = (self.history_store(), self.history.docs.get(&pane).cloned())
        else {
            return;
        };
        let (Some(bar), Some(m)) = (h.bar.clone(), h.manifest.clone()) else {
            return;
        };
        let (id, parent) = match &bar {
            Bar::NewerCopy { base, stamp } => (
                stamp.head().map(|l| l.version.clone()),
                stamp
                    .head()
                    .and_then(|l| l.parent.clone())
                    .or_else(|| base.as_ref().map(|b| b.id.clone())),
            ),
            Bar::Edited { since } => (None, Some(since.id.clone())),
            Bar::Older { .. } => return,
        };
        let author = Settings::load().author_name();
        let path = h.path.clone();
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let task = cx.background_spawn(async move {
            let bytes = std::fs::read(&path)?;
            store.add(
                &m.lineage,
                &title,
                &bytes,
                NewVersion {
                    id,
                    parent,
                    time: id::now_secs(),
                    author: Some(author),
                    label: None,
                    kind: Kind::Imported,
                    path: Some(path.clone()),
                },
            )
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |ws, cx| {
                match result {
                    Ok(_) => ws.notice(
                        tr(
                            "Added to the version history.",
                            "Ditambahkan ke riwayat versi.",
                        )
                        .into(),
                        cx,
                    ),
                    Err(e) => ws.notice(format!("{e:#}"), cx),
                }
                if let Some(h) = ws.history.docs.get_mut(&pane) {
                    h.bar = None;
                }
                ws.history_check(pane, false, cx);
            });
        })
        .detach();
    }

    /// The bar's Open Newest.
    fn open_newest(
        &mut self,
        pane: PaneId,
        newest: Version,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The newest version is still where it was saved: open that file
        // (hashed in the background: it can be big).
        let saved = newest.path.as_deref().map(PathBuf::from);
        let sha = newest.sha256.clone();
        let task = cx.background_spawn(async move {
            saved.filter(|p| std::fs::read(p).is_ok_and(|b| id::sha256(&b) == sha))
        });
        cx.spawn_in(window, async move |this, cx| {
            let saved = task.await;
            let _ = this.update_in(cx, |ws, window, cx| match saved {
                Some(p) => ws.open_paths(None, vec![p], window, cx),
                None => ws.open_version(pane, newest, window, cx),
            });
        })
        .detach();
    }

    fn dismiss_history_bar(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(h) = self.history.docs.get_mut(&pane) {
            h.bar = None;
            cx.notify();
        }
    }

    /// The bar over `pane` (an older copy, a newer copy, changed elsewhere).
    pub(super) fn render_history_bar(&self, pane: PaneId, cx: &mut Context<Self>) -> Option<Div> {
        let bar = self.history.docs.get(&pane)?.bar.clone()?;
        let t = tokens(cx);
        let title = self
            .history
            .docs
            .get(&pane)
            .and_then(|h| h.manifest.as_ref())
            .map(|m| m.title.clone())
            .unwrap_or_default();
        let (text, action): (String, Option<&'static str>) = match &bar {
            Bar::Older { newest } => (
                fill(
                    tr(
                        "A newer version of this document exists (saved {}).",
                        "Ada versi yang lebih baru dari dokumen ini (disimpan {}).",
                    ),
                    &[&when(newest.time)],
                ),
                Some(tr("Open Newest", "Buka yang Terbaru")),
            ),
            Bar::NewerCopy { .. } => (
                fill(
                    tr(
                        "This is a newer copy of “{}”, saved in Kantor elsewhere.",
                        "Ini salinan yang lebih baru dari “{}”, disimpan di Kantor lain.",
                    ),
                    &[&title],
                ),
                Some(tr("Add to History", "Tambahkan ke Riwayat")),
            ),
            Bar::Edited { since } => (
                fill(
                    tr(
                        "Changed in another program since the version saved {}.",
                        "Diubah di program lain sejak versi yang disimpan {}.",
                    ),
                    &[&when(since.time)],
                ),
                Some(tr("Add to History", "Tambahkan ke Riwayat")),
            ),
        };
        let ws = cx.entity().downgrade();
        let ws2 = ws.clone();
        let ws3 = ws.clone();
        let can_compare = !matches!(bar, Bar::Older { .. });
        Some(
            h_flex()
                .flex_none()
                .w_full()
                .px(SPACE_6)
                .py(SPACE_3)
                .gap(SPACE_4)
                .bg(t.info.opacity(0.14))
                .border_b_1()
                .border_color(t.info.opacity(0.4))
                .text_size(FONT_SMALL)
                .text_color(t.fg)
                .child(div().flex_1().min_w_0().child(text))
                .when_some(action, |d, label| {
                    d.child(
                        Button::new(("history-bar-action", pane as usize))
                            .small()
                            .primary()
                            .label(label)
                            .on_click(move |_, window, cx| {
                                let bar = bar.clone();
                                let _ = ws.update(cx, |ws, cx| match bar {
                                    Bar::Older { newest } => {
                                        ws.open_newest(pane, newest, window, cx)
                                    }
                                    _ => ws.add_to_history(pane, cx),
                                });
                            }),
                    )
                })
                .when(can_compare, |d| {
                    d.child(
                        Button::new(("history-bar-compare", pane as usize))
                            .small()
                            .outline()
                            .label(tr("Compare", "Bandingkan"))
                            .on_click(move |_, window, cx| {
                                let _ = ws3.update(cx, |ws, cx| ws.compare_bar(pane, window, cx));
                            }),
                    )
                })
                .child(
                    Button::new(("history-bar-dismiss", pane as usize))
                        .small()
                        .ghost()
                        .label(tr("Dismiss", "Tutup"))
                        .on_click(move |_, _, cx| {
                            let _ = ws2.update(cx, |ws, cx| ws.dismiss_history_bar(pane, cx));
                        }),
                ),
        )
    }

    /// The Version History panel's body, for the focused document.
    pub(super) fn render_history_body(&self, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        let ws = cx.entity().downgrade();
        let note =
            |text: &'static str| div().text_size(FONT_SMALL).text_color(t.fg_dim).child(text);
        if self.history.hook.is_none() {
            return v_flex().child(note(tr(
                "Version history is off.",
                "Riwayat versi dimatikan.",
            )));
        }
        if self.history.hook.as_ref().is_some_and(|h| !h.enabled()) {
            let ws = ws.clone();
            return v_flex()
                .gap(SPACE_2)
                .child(note(tr(
                    "Version history is off: saves keep no versions.",
                    "Riwayat versi mati: penyimpanan tidak menyimpan versi.",
                )))
                .child(
                    Button::new("history-turn-on")
                        .small()
                        .outline()
                        .label(tr("Turn On", "Nyalakan"))
                        .on_click(move |_, _, cx| {
                            let _ = ws.update(cx, |ws, cx| ws.toggle_history_enabled(cx));
                        }),
                );
        }
        let Some(pane) = self.focused_pane_id() else {
            return v_flex().child(note(tr(
                "Open a document to see its versions here.",
                "Buka dokumen untuk melihat versinya di sini.",
            )));
        };
        let path = self.docs.get(&pane).and_then(|d| d.view.path(cx));
        if path
            .as_deref()
            .is_some_and(|p| !kantor_history::is_ooxml_path(p))
        {
            return v_flex().child(note(tr(
                "Version history is kept for .docx, .xlsx and .pptx files saved in Kantor.",
                "Riwayat versi disimpan untuk berkas .docx, .xlsx dan .pptx yang disimpan di Kantor.",
            )));
        }
        // An earlier version or a comparison opened from the history: a
        // read-only copy with no versions of its own.
        if path.as_deref().is_some_and(is_version_copy) {
            return v_flex().child(note(tr(
                "This is a read-only copy from the version history; it has no versions of its own. Its document's versions are in that document's tab.",
                "Ini salinan hanya-baca dari riwayat versi; salinan ini tidak punya versi sendiri. Versi dokumennya ada di tab dokumen tersebut.",
            )));
        }
        let save_button = {
            let ws = ws.clone();
            Button::new("history-save-version")
                .small()
                .outline()
                .label(tr("Save Version…", "Simpan Versi…"))
                .on_click(move |_, window, cx| {
                    let _ = ws.update(cx, |ws, cx| ws.save_version(window, cx));
                })
        };
        let h = self.history.docs.get(&pane);
        let versions: Vec<Version> = h
            .and_then(|h| h.manifest.as_ref())
            .map(|m| m.versions.iter().rev().cloned().collect())
            .unwrap_or_default();
        let head = h.and_then(|h| h.head.clone());
        self.want_cloud_revisions(pane, cx);
        let items = cloud_revisions::timeline(versions, self.cloud_revisions(pane));
        let mut list = v_flex().gap(SPACE_1);
        if items.is_empty() {
            list = list.child(note(tr(
                "No versions yet. Each save keeps one; Save Version… keeps one with a name.",
                "Belum ada versi. Setiap penyimpanan menyimpan satu; Simpan Versi… menyimpan satu dengan nama.",
            )));
        }
        let mut last_day = String::new();
        for item in items {
            let day = day_heading(item.time());
            if day != last_day {
                list = list.child(
                    div()
                        .pt(SPACE_4)
                        .pb(SPACE_1)
                        .child(section_label(day.clone(), cx)),
                );
                last_day = day;
            }
            let v = match item {
                cloud_revisions::Item::Local(v) => v,
                cloud_revisions::Item::Cloud(r) => {
                    list = list.child(self.render_cloud_revision(pane, r, cx));
                    continue;
                }
            };
            let selected = self.history.selected.as_deref() == Some(v.id.as_str());
            let current = head.as_deref() == Some(v.id.as_str());
            let title = v.label.clone().unwrap_or_else(|| kind_text(&v).to_owned());
            let mut meta = clock(v.time);
            if let Some(a) = &v.author {
                meta.push_str(" · ");
                meta.push_str(a);
            }
            if current {
                meta.push_str(" · ");
                meta.push_str(tr("this file", "berkas ini"));
            }
            let pick = {
                let (ws, id) = (ws.clone(), v.id.clone());
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let id = id.clone();
                    let _ = ws.update(cx, |ws, cx| {
                        ws.history.selected = Some(id);
                        cx.notify();
                    });
                }
            };
            let row = v_flex()
                .id(SharedString::from(format!("version-{}", v.id)))
                .px(SPACE_4)
                .py(SPACE_2)
                .gap(SPACE_1)
                .rounded(RADIUS_MD)
                .cursor_pointer()
                .when_else(
                    selected,
                    |d| d.bg(t.selected),
                    |d| d.hover(|s| s.bg(t.hover)),
                )
                .on_click(pick)
                .child(
                    div()
                        .text_size(FONT_SMALL)
                        .text_color(t.fg)
                        .when(v.kind == Kind::Named, |d| {
                            d.font_weight(FontWeight::SEMIBOLD)
                        })
                        .child(title),
                )
                .child(
                    div()
                        .text_size(FONT_CAPTION)
                        .text_color(t.fg_dim)
                        .child(meta),
                )
                .when(selected, |d| {
                    let button = |id: &'static str,
                                  label: &'static str,
                                  f: fn(
                        &mut Workspace,
                        PaneId,
                        Version,
                        &mut Window,
                        &mut Context<Workspace>,
                    )| {
                        let (ws, v) = (ws.clone(), v.clone());
                        Button::new(SharedString::from(format!("{id}-{}", v.id)))
                            .xsmall()
                            .outline()
                            .label(label)
                            .on_click(move |_, window, cx| {
                                let v = v.clone();
                                let _ = ws.update(cx, |ws, cx| f(ws, pane, v, window, cx));
                            })
                    };
                    d.child(
                        h_flex()
                            .pt(SPACE_2)
                            .gap(SPACE_2)
                            .flex_wrap()
                            .child(button(
                                "version-open",
                                tr("Open", "Buka"),
                                Workspace::open_version,
                            ))
                            .when(!current, |d| {
                                d.child(button(
                                    "version-compare",
                                    tr("Compare", "Bandingkan"),
                                    Workspace::compare_version,
                                ))
                            })
                            .when(!current, |d| {
                                d.child(button(
                                    "version-restore",
                                    tr("Restore", "Pulihkan"),
                                    Workspace::restore_version,
                                ))
                            })
                            .child(button(
                                "version-name",
                                tr("Name…", "Beri Nama…"),
                                Workspace::name_version,
                            )),
                    )
                });
            list = list.child(row);
        }
        if let Some(status) = self.render_cloud_status(pane, cx) {
            list = list.child(status);
        }
        v_flex().gap(SPACE_5).child(save_button).child(list)
    }
}

/// What [`ask_name`] calls with the name.
type NameDone = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Ask for a name (`initial` filled in); `done` gets the trimmed name, not
/// called on Cancel.
fn ask_name(
    title: &'static str,
    detail: &'static str,
    initial: String,
    window: &mut Window,
    cx: &mut App,
    done: impl Fn(String, &mut Window, &mut App) + 'static,
) {
    let done: NameDone = Rc::new(done);
    let input = cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(tr("Version name", "Nama versi"));
        s.set_value(initial, window, cx);
        s
    });
    let finished = Rc::new(RefCell::new(false));
    let submit = {
        let (input, done, finished) = (input.clone(), done.clone(), finished.clone());
        Rc::new(move |window: &mut Window, cx: &mut App| {
            if *finished.borrow() {
                return;
            }
            *finished.borrow_mut() = true;
            let name = input.read(cx).value().trim().to_owned();
            window.close_dialog(cx);
            let done = done.clone();
            window.defer(cx, move |window, cx| done(name, window, cx));
        })
    };
    let sub = window.subscribe(&input, cx, {
        let submit = submit.clone();
        move |_, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                submit(window, cx);
            }
        }
    });
    // `open_dialog` focuses the dialog itself and gives focus back on close
    // to what had it before (gpui-component root.rs): focus the field once
    // the dialog is open, not before.
    {
        let input = input.clone();
        window.defer(cx, move |window, cx| {
            input.update(cx, |i, cx| i.focus(window, cx));
        });
    }
    window.open_dialog(cx, move |dialog, _, _| {
        let _keep = &sub;
        let ok = {
            let submit = submit.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| submit(window, cx)
        };
        dialog
            .w(px(440.))
            .title(title)
            .child(
                v_flex()
                    .gap_3()
                    .child(DialogDescription::new().child(detail))
                    .child(Input::new(&input).cleanable(false)),
            )
            .footer(
                DialogFooter::new()
                    .child(
                        Button::new("version-name-cancel")
                            .outline()
                            .label(tr("Cancel", "Batal"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("version-name-ok")
                            .primary()
                            .label(tr("Save", "Simpan"))
                            .on_click(ok),
                    ),
            )
    });
}
