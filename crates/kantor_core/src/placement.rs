//! Where Kantor's window was: monitor, position, size, maximized.
//!
//! Stored as JSON in `window.json` beside the session's `workspace.json`, but
//! written soon after every move or resize rather than on quit: a document
//! opened from the file manager starts another Kantor, which should open where
//! the window is now. A missing or corrupt file means "no saved placement".

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

/// A rectangle in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    fn is_finite(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|v| v.is_finite())
    }

    /// This window rectangle, made to fit a monitor's usable `area`. One that
    /// is mostly on it stays exactly where it was; one that isn't (the monitor
    /// is gone, or its resolution or scale changed) keeps its size as far as
    /// it fits and is centred, with room for the title bar, which on some
    /// systems is outside the rectangle.
    pub fn fit(self, area: Rect) -> Rect {
        const ROOM: f32 = 40.;
        let (cx, cy) = (self.x + self.width / 2., self.y + self.height / 2.);
        let on_area = cx >= area.x
            && cx <= area.x + area.width
            && cy >= area.y
            && cy <= area.y + area.height
            // A pixel of slack: logical sizes are rounded.
            && self.y >= area.y - 1.
            && self.width <= area.width + 1.
            && self.height <= area.height + 1.;
        if on_area {
            return self;
        }
        let width = self.width.min(area.width - ROOM);
        let height = self.height.min(area.height - 2. * ROOM);
        Rect {
            x: area.x + (area.width - width) / 2.,
            y: area.y + (area.height - height) / 2.,
            width,
            height,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// The monitor's id, as far as the system has a lasting one.
    pub display: Option<String>,
    /// The window when it isn't maximized, from the monitor's top left corner.
    pub rect: Rect,
    pub maximized: bool,
}

/// `window.json` in the state folder (see [`crate::session::state_dir`]).
pub fn placement_path() -> Option<PathBuf> {
    Some(crate::session::state_dir()?.join("window.json"))
}

impl Placement {
    pub fn load_from(path: &Path) -> Option<Self> {
        let saved: Self = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        (saved.rect.is_finite() && saved.rect.width > 0. && saved.rect.height > 0.).then_some(saved)
    }

    pub fn load() -> Option<Self> {
        Self::load_from(&placement_path()?)
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        crate::fsx::write_atomic(path, &serde_json::to_vec_pretty(self)?)
            .with_context(|| format!("writing {}", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&placement_path().context("no home directory")?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = rect(0., 0., 1920., 1040.);

    const fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn round_trip_and_bad_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state/window.json");
        assert_eq!(Placement::load_from(&path), None);

        let mut p = Placement {
            display: Some("a-monitor".into()),
            rect: rect(12.8, 30.4, 1000., 700.),
            maximized: true,
        };
        p.save_to(&path).unwrap();
        assert_eq!(Placement::load_from(&path), Some(p.clone()));

        p.rect.width = 0.;
        p.save_to(&path).unwrap();
        assert_eq!(Placement::load_from(&path), None);

        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Placement::load_from(&path), None);
    }

    #[test]
    fn a_window_on_the_monitor_stays_put() {
        for r in [
            rect(100., 50., 1280., 800.),
            // Partly past the left, right and bottom edges, on purpose.
            rect(-300., 50., 1280., 800.),
            rect(1200., 400., 1280., 800.),
            // The whole area.
            AREA,
        ] {
            assert_eq!(r.fit(AREA), r);
        }
    }

    #[test]
    fn a_window_off_the_monitor_is_centred() {
        let centred = rect(320., 120., 1280., 800.);
        for (x, y) in [(2500., 100.), (-1900., 100.), (100., -500.), (100., 1500.)] {
            assert_eq!(rect(x, y, 1280., 800.).fit(AREA), centred);
        }
        // An area that doesn't start at 0,0 (a taskbar on the left).
        assert_eq!(
            rect(5000., 0., 1280., 800.).fit(rect(100., 0., 1820., 1080.)),
            rect(370., 140., 1280., 800.)
        );
    }

    #[test]
    fn a_window_too_big_for_the_monitor_shrinks() {
        assert_eq!(
            rect(0., 0., 3000., 1800.).fit(AREA),
            rect(20., 40., 1880., 960.)
        );
    }
}
