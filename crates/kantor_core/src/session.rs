//! The saved workspace: panel sizes, recent files. The open tabs (with their
//! split layouts) are kept per window, see [`crate::open_windows`].
//!
//! Stored as JSON in `$XDG_STATE_HOME/kantor/workspace.json`. Written atomically on
//! quit; a missing or corrupt file means "start fresh" (it is not overwritten
//! until the next successful save).

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::layout::{Layout, PaneId};
use crate::open_windows::WindowTabs;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiState {
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub inspector_open: bool,
    pub inspector_width: f32,
    /// The inspector shows the focused document's version history.
    pub inspector_history: bool,
    /// Paparan AI's chat panel, docked on the right.
    pub chat_open: bool,
    pub chat_width: f32,
    /// How Docs, Sheets and Slides show their commands.
    pub ribbon: RibbonMode,
    /// The "Kantor has a ribbon now" bar was answered (or never applied:
    /// Kantor was first installed with the ribbon).
    pub ribbon_notice_done: bool,
}

/// How Docs, Sheets and Slides show their commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RibbonMode {
    /// Tabs over groups of labelled buttons, as in Office.
    #[default]
    Ribbon,
    /// Only the tabs; a click on one shows its groups until used.
    Tabs,
    /// One row of icons in each document, as before the ribbon.
    Compact,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            sidebar_open: false,
            sidebar_width: 248.,
            inspector_open: false,
            inspector_width: 300.,
            inspector_history: false,
            chat_open: false,
            chat_width: 380.,
            ribbon: RibbonMode::default(),
            ribbon_notice_done: false,
        }
    }
}

impl UiState {
    pub const MIN_PANEL: f32 = 180.;
    pub const MAX_PANEL: f32 = 520.;

    pub fn clamp(w: f32) -> f32 {
        w.clamp(Self::MIN_PANEL, Self::MAX_PANEL)
    }
}

/// One pane: the file it shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaneState {
    pub id: PaneId,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    pub layout: Layout,
    pub focused: PaneId,
    pub panes: Vec<PaneState>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// The open tabs as Kantor up to 0.43 saved them. Read once after an
    /// update, written empty.
    #[serde(flatten)]
    pub legacy: WindowTabs,
    pub ui: UiState,
    /// Most recently opened files, newest first.
    pub recent: Vec<PathBuf>,
}

pub const MAX_RECENT: usize = 12;

/// `$XDG_STATE_HOME/kantor` (default `~/.local/state/kantor`): the session,
/// the update checker's state. On Windows `%LOCALAPPDATA%\Kantor` (see [`crate::dirs`]).
pub fn state_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return crate::dirs::windows_state_dir();
    }
    let base = crate::dirs::xdg_dir("XDG_STATE_HOME")
        .or_else(|| Some(crate::dirs::home_dir()?.join(".local/state")))?;
    Some(base.join("kantor"))
}

/// `$XDG_STATE_HOME/kantor/workspace.json` (default `~/.local/state/kantor/workspace.json`).
pub fn session_path() -> Option<PathBuf> {
    Some(state_dir()?.join("workspace.json"))
}

impl Session {
    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn load() -> Self {
        session_path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)
            .with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
        Ok(())
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&session_path().context("no home directory")?)
    }

    /// Record `path` as most recently opened.
    pub fn touch_recent(recent: &mut Vec<PathBuf>, path: &Path) {
        recent.retain(|p| p != path);
        recent.insert(0, path.to_path_buf());
        recent.truncate(MAX_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Axis;

    #[test]
    fn round_trip_and_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state/workspace.json");
        assert_eq!(Session::load_from(&path), Session::default());

        let layout = Layout::Leaf(1).split(1, 2, Axis::Horizontal).unwrap();
        let s = Session {
            legacy: WindowTabs {
                tabs: vec![TabState {
                    layout,
                    focused: 2,
                    panes: vec![
                        PaneState {
                            id: 1,
                            path: "/a.xlsx".into(),
                        },
                        PaneState {
                            id: 2,
                            path: "/b.xlsx".into(),
                        },
                    ],
                }],
                active: Some(0),
            },
            ui: UiState {
                sidebar_open: true,
                ..UiState::default()
            },
            recent: vec!["/a.xlsx".into()],
        };
        s.save_to(&path).unwrap();
        assert_eq!(Session::load_from(&path), s);
        // As Kantor 0.43 wrote it.
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(json["tabs"].is_array() && json["active"] == 0);

        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Session::load_from(&path), Session::default());
    }

    #[test]
    fn recent_is_deduplicated_and_bounded() {
        let mut r = Vec::new();
        for i in 0..20 {
            Session::touch_recent(&mut r, Path::new(&format!("/f{i}.xlsx")));
        }
        Session::touch_recent(&mut r, Path::new("/f15.xlsx"));
        assert_eq!(r.len(), MAX_RECENT);
        assert_eq!(r[0], PathBuf::from("/f15.xlsx"));
        assert_eq!(r.iter().filter(|p| p.ends_with("f15.xlsx")).count(), 1);
    }
}
