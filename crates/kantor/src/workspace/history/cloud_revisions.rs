//! The versions a cloud drive keeps of a cloud document (OneDrive, Google
//! Drive, Nextcloud: `kantor_cloud::revisions`), listed in the Version
//! History panel next to Kantor's own. The list is fetched on a worker
//! thread when the panel shows the document; a version is downloaded into
//! the versions folder (which the history hook ignores) only when opened or
//! compared. Offline or refused: one quiet line in the panel.

use std::path::{Path, PathBuf};

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_cloud::Revision;
use kantor_core::layout::PaneId;
use kantor_core::settings::CloudAccount;
use kantor_history::Version;
use kantor_ui::i18n::{t, tf};
use kantor_ui::metrics::*;
use kantor_ui::tokens;

use super::super::Workspace;
use super::super::cloud::{jobs, remote_for};
use super::super::read_only::ReadOnly;
use super::{versions_dir, when};

/// The drive's versions of one cloud document.
#[derive(Clone, Debug)]
pub(in crate::workspace) struct CloudRevs {
    /// "OneDrive", "Google Drive", or the server's host name.
    pub drive: String,
    pub account: String,
    pub remote: String,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::workspace) enum State {
    Loading,
    Loaded(Vec<Revision>),
    /// Offline, signed out, or the drive refused.
    Failed,
    /// The drive keeps no versions (plain WebDAV).
    Unsupported,
}

impl State {
    fn of(result: Result<Vec<Revision>, String>) -> Self {
        match result {
            Ok(revs) => State::Loaded(revs.into_iter().filter(|r| r.time.is_some()).collect()),
            Err(e) if e == UNSUPPORTED => State::Unsupported,
            Err(_) => State::Failed,
        }
    }
}

const UNSUPPORTED: &str = "unsupported";

/// What the panel lists, newest first.
#[derive(Clone, Debug)]
pub(in crate::workspace) enum Item {
    Local(Version),
    Cloud(Revision),
}

impl Item {
    pub fn time(&self) -> u64 {
        match self {
            Item::Local(v) => v.time,
            Item::Cloud(r) => r.time.unwrap_or(0),
        }
    }
}

/// Kantor's versions and the drive's, newest first (`local` is newest
/// first already; a local version and a drive version of the same second
/// keep the local one first).
pub(in crate::workspace) fn timeline(local: Vec<Version>, cloud: &[Revision]) -> Vec<Item> {
    let mut items: Vec<Item> = local.into_iter().map(Item::Local).collect();
    items.extend(cloud.iter().cloned().map(Item::Cloud));
    items.sort_by_key(|i| std::cmp::Reverse(i.time()));
    items
}

/// The drive's name as the user knows it.
pub(in crate::workspace) fn drive_name(account: &CloudAccount) -> String {
    if let Some(p) = account.provider_name() {
        return p.to_owned();
    }
    let host = account
        .server
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    host.split('/').next().unwrap_or(host).to_owned()
}

/// Where revision `rev` of the cloud document `remote` (on account
/// `account`) is downloaded to be opened:
/// `<versions>/cloud/<key>/<name> (<drive>, <when>).<ext>`.
pub(in crate::workspace) fn revision_file(
    versions: &Path,
    account: &str,
    remote: &str,
    drive: &str,
    rev: &Revision,
) -> PathBuf {
    let name = remote.rsplit('/').next().unwrap_or(remote);
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, e),
        _ => (name, "docx"),
    };
    let key = kantor_history::id::sha256(format!("{account}\n{remote}\n{}", rev.id).as_bytes());
    let label = when(rev.time.unwrap_or(0)).replace(':', ".");
    let drive = drive.replace(['/', '\\', ':'], "-");
    versions
        .join("cloud")
        .join(&key[..16.min(key.len())])
        .join(format!("{stem} ({drive}, {label}).{ext}"))
}

impl Workspace {
    /// The drive's versions of `pane`'s document, fetched in the
    /// background when not known yet (or always, with `force`).
    pub(in crate::workspace) fn fetch_cloud_revisions(
        &mut self,
        pane: PaneId,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((account, remote)) = self.cloud_source(pane) else {
            return;
        };
        if let Some(c) = self.history.cloud.get(&pane)
            && c.account == account.id
            && c.remote == remote
            && (!force || c.state == State::Loading)
        {
            return;
        }
        self.history.cloud.insert(
            pane,
            CloudRevs {
                drive: drive_name(&account),
                account: account.id.clone(),
                remote: remote.clone(),
                state: State::Loading,
            },
        );
        let job_remote = remote.clone();
        jobs::spawn(
            cx,
            move |_: &dyn Fn(())| {
                let r = remote_for(&account)?;
                r.client.revisions(&job_remote).map_err(|e| match e {
                    kantor_cloud::Error::Unsupported => UNSUPPORTED.to_owned(),
                    e => {
                        log::info!("cloud versions of {job_remote}: {e}");
                        e.to_string()
                    }
                })
            },
            |_, _, _| {},
            move |ws: &mut Self, result, cx| {
                let Some(c) = ws.history.cloud.get_mut(&pane) else {
                    return;
                };
                if c.remote != remote {
                    return;
                }
                c.state = State::of(result);
                cx.notify();
            },
        );
    }

    /// Fetch the focused cloud document's versions once the panel shows it
    /// (deferred: called while rendering).
    pub(in crate::workspace) fn want_cloud_revisions(&self, pane: PaneId, cx: &mut Context<Self>) {
        if self.history.cloud.contains_key(&pane) || self.cloud_source(pane).is_none() {
            return;
        }
        let ws = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = ws.update(cx, |ws, cx| ws.fetch_cloud_revisions(pane, false, cx));
        });
    }

    /// Download revision `rev` (if not downloaded before), then open it
    /// read-only, or compare it with the document's file.
    fn open_cloud_revision(
        &mut self,
        pane: PaneId,
        rev: Revision,
        compare: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some((account, remote)), Some(c), Some(dir)) = (
            self.cloud_source(pane),
            self.history.cloud.get(&pane).cloned(),
            versions_dir(),
        ) else {
            return;
        };
        let Some(local) = self.docs.get(&pane).and_then(|d| d.view.path(cx)) else {
            return;
        };
        let file = revision_file(&dir, &account.id, &remote, &c.drive, &rev);
        let saved = tf("{} on {}", &[&when(rev.time.unwrap_or(0)), &c.drive]);
        let title = remote.rsplit('/').next().unwrap_or(&remote).to_owned();
        let drive = c.drive.clone();
        let (target, rev_id) = (file.clone(), rev.id.clone());
        jobs::spawn_in(
            cx,
            window,
            move |_: &dyn Fn(())| -> Result<(), String> {
                if target.is_file() {
                    return Ok(());
                }
                let r = remote_for(&account)?;
                let bytes = r
                    .client
                    .revision_content(&remote, &rev_id)
                    .map_err(|e| e.to_string())?;
                if let Some(d) = target.parent() {
                    std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
                }
                kantor_core::fsx::write_atomic(&target, &bytes).map_err(|e| e.to_string())
            },
            |_, _, _, _| {},
            move |ws: &mut Self, result, window, cx| {
                if let Err(e) = result {
                    ws.notice(
                        tf("Couldn't download the version from {}: {}", &[&drive, &e]),
                        cx,
                    );
                    return;
                }
                if compare {
                    let what = tf(
                        "Changes from the version saved {} to the current file",
                        &[&saved],
                    );
                    ws.compare_paths(file, local, what, window, cx);
                    return;
                }
                ws.open_paths(None, vec![file.clone()], window, cx);
                if let Some((_, opened)) = ws.find_path(&file, cx) {
                    ws.set_read_only(
                        opened,
                        Some(ReadOnly::OldVersion { title, when: saved }),
                        cx,
                    );
                }
            },
        );
    }

    /// The panel's quiet line about the drive's versions, if any.
    pub(in crate::workspace) fn render_cloud_status(
        &self,
        pane: PaneId,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let c = self.history.cloud.get(&pane)?;
        let text = match &c.state {
            State::Loading => tf("Getting the versions kept on {}…", &[&c.drive]),
            State::Failed => tf(
                "Couldn't get the versions kept on {}. Check your connection.",
                &[&c.drive],
            ),
            State::Loaded(_) | State::Unsupported => return None,
        };
        let t = tokens(cx);
        Some(
            div()
                .pt(SPACE_3)
                .text_size(FONT_CAPTION)
                .text_color(t.fg_dim)
                .child(text),
        )
    }

    /// The drive's revisions of `pane`'s document (once fetched).
    pub(in crate::workspace) fn cloud_revisions(&self, pane: PaneId) -> &[Revision] {
        match self.history.cloud.get(&pane).map(|c| &c.state) {
            Some(State::Loaded(revs)) => revs,
            _ => &[],
        }
    }

    /// One of the drive's versions in the panel.
    pub(in crate::workspace) fn render_cloud_revision(
        &self,
        pane: PaneId,
        rev: Revision,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let tk = tokens(cx);
        let ws = cx.entity().downgrade();
        let drive = self
            .history
            .cloud
            .get(&pane)
            .map(|c| c.drive.clone())
            .unwrap_or_default();
        let key = format!("cloud:{}", rev.id);
        let selected = self.history.selected.as_deref() == Some(key.as_str());
        let title = if rev.current {
            tf("Current on {}", &[&drive])
        } else {
            tf("Saved on {}", &[&drive])
        };
        let mut meta = when(rev.time.unwrap_or(0));
        if let Some(a) = &rev.author {
            meta.push_str(" · ");
            meta.push_str(a);
        }
        if rev.keep_forever {
            meta.push_str(" · ");
            meta.push_str(t("kept forever"));
        }
        let pick = {
            let (ws, key) = (ws.clone(), key.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let key = key.clone();
                let _ = ws.update(cx, |ws, cx| {
                    ws.history.selected = Some(key);
                    cx.notify();
                });
            }
        };
        let id_hash = kantor_history::id::sha256(rev.id.as_bytes());
        let id_hash = id_hash[..12.min(id_hash.len())].to_owned();
        v_flex()
            .id(SharedString::from(format!("cloud-version-{id_hash}")))
            .px(SPACE_4)
            .py(SPACE_2)
            .gap(SPACE_1)
            .rounded(RADIUS_MD)
            .cursor_pointer()
            .when_else(
                selected,
                |d| d.bg(tk.selected),
                |d| d.hover(|s| s.bg(tk.hover)),
            )
            .on_click(pick)
            .child(
                h_flex()
                    .gap(SPACE_2)
                    .text_size(FONT_SMALL)
                    .text_color(tk.fg)
                    .child(title),
            )
            .child(
                div()
                    .text_size(FONT_CAPTION)
                    .text_color(tk.fg_dim)
                    .child(meta),
            )
            .when(selected, |d| {
                let button = |id: &str, label: &'static str, compare: bool| {
                    let (ws, rev) = (ws.clone(), rev.clone());
                    Button::new(SharedString::from(format!("{id}-{id_hash}")))
                        .xsmall()
                        .outline()
                        .label(label)
                        .on_click(move |_, window, cx| {
                            let rev = rev.clone();
                            let _ = ws.update(cx, |ws, cx| {
                                ws.open_cloud_revision(pane, rev, compare, window, cx)
                            });
                        })
                };
                d.child(
                    h_flex()
                        .pt(SPACE_2)
                        .gap(SPACE_2)
                        .flex_wrap()
                        .child(button("cloud-version-open", t("Open"), false))
                        .when(!rev.current, |d| {
                            d.child(button("cloud-version-compare", t("Compare"), true))
                        }),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kantor_history::Kind;

    fn local(id: &str, time: u64) -> Version {
        Version {
            id: id.into(),
            parent: None,
            time,
            author: None,
            label: None,
            kind: Kind::Auto,
            path: None,
            len: 0,
            sha256: String::new(),
        }
    }

    fn rev(id: &str, time: u64) -> Revision {
        Revision {
            id: id.into(),
            time: Some(time),
            ..Default::default()
        }
    }

    #[std::prelude::v1::test]
    fn timeline_interleaves_by_time() {
        let items = timeline(
            vec![local("l3", 300), local("l1", 100)],
            &[rev("c4", 400), rev("c2", 200), rev("c0", 50)],
        );
        let ids: Vec<String> = items
            .iter()
            .map(|i| match i {
                Item::Local(v) => v.id.clone(),
                Item::Cloud(r) => r.id.clone(),
            })
            .collect();
        assert_eq!(ids, ["c4", "l3", "c2", "l1", "c0"]);
    }

    #[std::prelude::v1::test]
    fn states_from_results() {
        assert_eq!(State::of(Err(UNSUPPORTED.to_owned())), State::Unsupported);
        assert_eq!(State::of(Err("network error: x".into())), State::Failed);
        let no_time = Revision {
            id: "x".into(),
            ..Default::default()
        };
        assert_eq!(
            State::of(Ok(vec![rev("a", 1), no_time])),
            State::Loaded(vec![rev("a", 1)])
        );
    }

    #[std::prelude::v1::test]
    fn names_and_files() {
        let mut a = CloudAccount {
            provider: "onedrive".into(),
            ..Default::default()
        };
        assert_eq!(drive_name(&a), "OneDrive");
        a.provider = String::new();
        a.server = "https://drive.example.go.id/nextcloud".into();
        assert_eq!(drive_name(&a), "drive.example.go.id");

        let dir = Path::new("/v");
        let f = revision_file(
            dir,
            "acc",
            "Laporan/Q3 2026.xlsx",
            "OneDrive",
            &rev("2.0", 0),
        );
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("Q3 2026 (OneDrive, "), "{name}");
        assert!(name.ends_with(".xlsx") && !name.contains(':'), "{name}");
        assert!(f.starts_with("/v/cloud"));
        // Another revision, another folder: the same minute can't clash.
        let g = revision_file(
            dir,
            "acc",
            "Laporan/Q3 2026.xlsx",
            "OneDrive",
            &rev("3.0", 0),
        );
        assert_ne!(f.parent(), g.parent());
    }
}
