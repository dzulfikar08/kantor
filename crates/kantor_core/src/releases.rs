//! Release notes for the What's New page: `releases/releases.json` at the
//! repository root (written by `tools/release/notes.py release`, see
//! `changes/README.md`), built into the binary so it works offline.
//!
//! Also the "last seen" state: the newest release whose notes this user has
//! opened, kept in `$XDG_STATE_HOME/kantor/whats-new.json`. The status bar's
//! version label has a dot while it is older than the newest release, and
//! the first launch after an update opens What's New once.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const RELEASES_JSON: &str = include_str!("../../../releases/releases.json");

/// The app a note is about, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteApp {
    /// The shared shell: Home, tabs, palette, settings, cloud, updates.
    Kantor,
    Docs,
    Sheets,
    Slides,
    Pdf,
    Notes,
    Paparan,
}

impl NoteApp {
    pub const ALL: [Self; 7] = [
        Self::Kantor,
        Self::Docs,
        Self::Sheets,
        Self::Slides,
        Self::Pdf,
        Self::Notes,
        Self::Paparan,
    ];

    /// Product names: the same in every language.
    pub fn label(self) -> &'static str {
        match self {
            Self::Kantor => "Kantor",
            Self::Docs => "Docs",
            Self::Sheets => "Sheets",
            Self::Slides => "Slides",
            Self::Pdf => "PDF",
            Self::Notes => "Notes",
            Self::Paparan => "Paparan AI",
        }
    }
}

/// What kind of change a note describes, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteType {
    Breaking,
    Feat,
    Fix,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Note {
    pub app: NoteApp,
    #[serde(rename = "type")]
    pub kind: NoteType,
    pub en: String,
    pub id: String,
}

impl Note {
    /// The text in Indonesian (`indonesian`) or English.
    pub fn text(&self, indonesian: bool) -> &str {
        if indonesian { &self.id } else { &self.en }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Release {
    pub version: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    pub notes: Vec<Note>,
}

#[derive(Debug, Deserialize)]
struct File {
    releases: Vec<Release>,
}

/// Parse a releases.json document.
pub fn parse(json: &str) -> anyhow::Result<Vec<Release>> {
    Ok(serde_json::from_str::<File>(json)?.releases)
}

/// The releases built into this binary, newest first (empty if the file
/// could not be read, which a test rules out).
pub fn all() -> &'static [Release] {
    static RELEASES: OnceLock<Vec<Release>> = OnceLock::new();
    RELEASES.get_or_init(|| {
        parse(RELEASES_JSON).unwrap_or_else(|e| {
            log::warn!("releases.json: {e}");
            Vec::new()
        })
    })
}

/// The newest release's version.
pub fn latest() -> Option<&'static str> {
    all().first().map(|r| r.version.as_str())
}

/// One app's notes in a release, breaking first, then new, then fixed.
#[derive(Debug, PartialEq)]
pub struct AppNotes<'a> {
    pub app: NoteApp,
    pub notes: Vec<&'a Note>,
}

/// A release's notes grouped by app in display order; apps with no notes
/// are left out.
pub fn grouped(release: &Release) -> Vec<AppNotes<'_>> {
    NoteApp::ALL
        .iter()
        .filter_map(|&app| {
            let mut notes: Vec<&Note> = release.notes.iter().filter(|n| n.app == app).collect();
            // Stable: notes of one kind keep the file's order.
            notes.sort_by_key(|n| n.kind);
            (!notes.is_empty()).then_some(AppNotes { app, notes })
        })
        .collect()
}

/// Compare `x.y.z` versions numerically (a missing or odd part counts as 0).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    fn parts(v: &str) -> [u64; 3] {
        let mut out = [0; 3];
        let core = v.trim().trim_start_matches('v');
        let core = core.split(['-', '+']).next().unwrap_or("");
        for (slot, part) in out.iter_mut().zip(core.split('.')) {
            *slot = part.parse().unwrap_or(0);
        }
        out
    }
    parts(a).cmp(&parts(b))
}

/// The dot on the version label: the newest release is newer than the one
/// last opened. Nothing recorded yet counts as unread.
pub fn is_unread(latest: Option<&str>, seen: Option<&str>) -> bool {
    match (latest, seen) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(latest), Some(seen)) => compare_versions(seen, latest) == Ordering::Less,
    }
}

/// What to do about What's New when Kantor starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnLaunch {
    /// A fresh install: record the newest release as seen, quietly.
    FirstRun,
    /// The first launch after an update: open What's New.
    Updated,
    /// Nothing new.
    Current,
}

/// Decide [`OnLaunch`]. `had_state` says whether Kantor ran here before
/// (its saved session exists): an install that predates What's New has no
/// `seen` yet, but it was updated, not freshly installed.
pub fn on_launch(latest: Option<&str>, seen: Option<&str>, had_state: bool) -> OnLaunch {
    let Some(latest) = latest else {
        return OnLaunch::Current;
    };
    match seen {
        None if had_state => OnLaunch::Updated,
        None => OnLaunch::FirstRun,
        Some(seen) if compare_versions(seen, latest) == Ordering::Less => OnLaunch::Updated,
        Some(_) => OnLaunch::Current,
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SeenFile {
    seen: Option<String>,
}

/// `$XDG_STATE_HOME/kantor/whats-new.json`.
pub fn seen_path() -> Option<PathBuf> {
    Some(crate::session::state_dir()?.join("whats-new.json"))
}

/// The newest release whose notes were opened, if any.
pub fn load_seen_from(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<SeenFile>(&text).ok()?.seen
}

pub fn save_seen_to(path: &Path, version: &str) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = SeenFile {
        seen: Some(version.to_owned()),
    };
    crate::fsx::write_atomic(path, &serde_json::to_vec_pretty(&file)?)?;
    Ok(())
}

pub fn load_seen() -> Option<String> {
    load_seen_from(&seen_path()?)
}

pub fn save_seen(version: &str) {
    let Some(path) = seen_path() else { return };
    if let Err(e) = save_seen_to(&path, version) {
        log::warn!("whats-new: can't record {version} as seen: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_releases_parse_and_match_the_workspace_version() {
        let releases = parse(RELEASES_JSON).expect("releases/releases.json parses");
        assert!(!releases.is_empty());
        // A release must add its entry: `tools/release/notes.py release X.Y.Z`.
        assert_eq!(
            releases[0].version,
            env!("CARGO_PKG_VERSION"),
            "the newest release in releases/releases.json is not Cargo.toml's version"
        );
        assert_eq!(latest(), Some(env!("CARGO_PKG_VERSION")));
        for pair in releases.windows(2) {
            assert_eq!(
                compare_versions(&pair[0].version, &pair[1].version),
                Ordering::Greater,
                "releases must be newest first: {} then {}",
                pair[0].version,
                pair[1].version
            );
        }
        for r in &releases {
            assert_eq!(r.date.len(), 10, "{}: date {}", r.version, r.date);
            for n in &r.notes {
                assert!(
                    !n.en.trim().is_empty() && !n.id.trim().is_empty(),
                    "{}",
                    r.version
                );
            }
        }
    }

    const SAMPLE: &str = r#"{"releases": [
        {"version": "0.2.0", "date": "2026-11-30", "notes": [
            {"app": "sheets", "type": "fix", "en": "S fix", "id": "S perbaikan"},
            {"app": "kantor", "type": "feat", "en": "K feat", "id": "K fitur"},
            {"app": "sheets", "type": "breaking", "en": "S break", "id": "S ubah"},
            {"app": "sheets", "type": "feat", "en": "S feat 1", "id": "x"},
            {"app": "paparan", "type": "feat", "en": "P feat", "id": "x"},
            {"app": "sheets", "type": "feat", "en": "S feat 2", "id": "x"}
        ]},
        {"version": "0.1.0", "date": "2026-11-01", "notes": []}
    ]}"#;

    #[test]
    fn groups_by_app_then_type() {
        let releases = parse(SAMPLE).unwrap();
        let groups = grouped(&releases[0]);
        let apps: Vec<NoteApp> = groups.iter().map(|g| g.app).collect();
        assert_eq!(apps, [NoteApp::Kantor, NoteApp::Sheets, NoteApp::Paparan]);
        let sheets: Vec<&str> = groups[1].notes.iter().map(|n| n.en.as_str()).collect();
        assert_eq!(sheets, ["S break", "S feat 1", "S feat 2", "S fix"]);
        assert!(grouped(&releases[1]).is_empty());
        assert_eq!(groups[0].notes[0].text(true), "K fitur");
        assert_eq!(groups[0].notes[0].text(false), "K feat");
    }

    #[test]
    fn rejects_unknown_apps_and_types() {
        let bad = SAMPLE.replace(r#""app": "paparan""#, r#""app": "excel""#);
        assert!(parse(&bad).is_err());
        let bad = SAMPLE.replace(r#""type": "breaking""#, r#""type": "internal""#);
        assert!(parse(&bad).is_err());
    }

    #[test]
    fn versions_compare_numerically() {
        assert_eq!(compare_versions("0.10.0", "0.9.9"), Ordering::Greater);
        assert_eq!(compare_versions("v0.30.1", "0.30.1"), Ordering::Equal);
        assert_eq!(
            compare_versions("0.30.1-nightly", "0.30.1"),
            Ordering::Equal
        );
        assert_eq!(compare_versions("1.0", "0.99.0"), Ordering::Greater);
    }

    #[test]
    fn unread_until_the_newest_is_seen() {
        assert!(is_unread(Some("0.31.0"), Some("0.30.1")));
        assert!(is_unread(Some("0.31.0"), None));
        assert!(!is_unread(Some("0.31.0"), Some("0.31.0")));
        // Ran a newer build once, then went back: nothing unread.
        assert!(!is_unread(Some("0.30.1"), Some("0.31.0")));
        assert!(!is_unread(None, None));
    }

    #[test]
    fn opens_once_after_an_update_not_on_a_fresh_install() {
        assert_eq!(on_launch(Some("0.31.0"), None, false), OnLaunch::FirstRun);
        assert_eq!(on_launch(Some("0.31.0"), None, true), OnLaunch::Updated);
        assert_eq!(
            on_launch(Some("0.31.0"), Some("0.30.1"), true),
            OnLaunch::Updated
        );
        assert_eq!(
            on_launch(Some("0.31.0"), Some("0.31.0"), true),
            OnLaunch::Current
        );
        assert_eq!(
            on_launch(Some("0.30.1"), Some("0.31.0"), true),
            OnLaunch::Current
        );
        assert_eq!(on_launch(None, None, true), OnLaunch::Current);
    }

    #[test]
    fn seen_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state/whats-new.json");
        assert_eq!(load_seen_from(&path), None);
        save_seen_to(&path, "0.30.1").unwrap();
        assert_eq!(load_seen_from(&path).as_deref(), Some("0.30.1"));
        save_seen_to(&path, "0.31.0").unwrap();
        assert_eq!(load_seen_from(&path).as_deref(), Some("0.31.0"));
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(load_seen_from(&path), None);
    }
}
