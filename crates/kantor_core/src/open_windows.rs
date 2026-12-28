//! The tabs of every open Kantor window.
//!
//! A window is a process of its own (a double-clicked file starts another
//! Kantor), so each keeps its own record in `<state dir>/windows/`:
//! `<id>.json` with its tabs, and `<id>.lock`, locked for as long as the
//! process lives. The system drops the lock however the process ends, so a
//! record whose lock is free belongs to a window that is gone. (All windows
//! once shared `workspace.json`: the last one to save won, and after a
//! restart of the computer only its tabs came back.)
//!
//! Windows open at the same time belong to one *run*. A plain start brings
//! back the last run's windows that are gone, as tabs of the new window:
//!
//! - all that ended without being closed: a restart of the computer, a
//!   crash, an update;
//! - of those the user closed, the last one and any closed within
//!   [`CLOSED_TOGETHER`] of it ("Close all windows"). One closed earlier,
//!   while others stayed open, was done with.
//!
//! Tabs of a window that is still open are never opened a second time.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::session::TabState;

/// Windows closed this close to the last one were closed together with it.
pub const CLOSED_TOGETHER: Duration = Duration::from_secs(10);
/// The longest a start waits for another one going through the records.
const START_WAIT: Duration = Duration::from_secs(2);
const START_LOCK: &str = "start";

/// The tabs of one window.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowTabs {
    pub tabs: Vec<TabState>,
    /// Index into `tabs`; `None` = Home.
    pub active: Option<usize>,
}

/// `<id>.json`. Times are milliseconds since 1970.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
struct Record {
    /// When the first window of this run started; the same in all of them.
    run: u64,
    started: u64,
    saved: u64,
    /// When the user closed the window; `None` while it is open, and for
    /// good if it ended any other way.
    closed: Option<u64>,
    #[serde(flatten)]
    window: WindowTabs,
}

/// This process's window.
#[derive(Debug)]
pub struct OpenWindow {
    dir: PathBuf,
    id: String,
    run: u64,
    started: u64,
    /// Held while the window is open; `None` once handed over.
    lock: Option<File>,
}

/// Where the records are kept.
pub fn windows_dir() -> Option<PathBuf> {
    Some(crate::session::state_dir()?.join("windows"))
}

impl OpenWindow {
    /// Register this process's window in `dir`. With `restore` (Kantor was
    /// started without documents) also take over the tabs to bring back:
    /// they are in this window's record before the old records go, so a
    /// crash right now loses nothing. `legacy` is what Kantor up to 0.43
    /// left in `workspace.json`.
    pub fn start(dir: &Path, restore: bool, legacy: WindowTabs) -> io::Result<(Self, WindowTabs)> {
        Self::start_at(dir, restore, legacy, now())
    }

    fn start_at(
        dir: &Path,
        restore: bool,
        legacy: WindowTabs,
        now: u64,
    ) -> io::Result<(Self, WindowTabs)> {
        fs::create_dir_all(dir)?;
        let _turn = wait_for_turn(dir);
        let Found { open, mut gone } = scan(dir)?;
        if !legacy.tabs.is_empty() {
            gone.push((
                String::new(),
                Record {
                    window: legacy,
                    ..Record::default()
                },
            ));
        }

        let last_run = gone.iter().map(|(_, r)| r.run).max();
        let run = open.iter().map(|r| r.run).max().filter(|&run| run > 0);
        let run = run.unwrap_or_else(|| now.max(last_run.map_or(0, |r| r + 1)));
        let in_last_run = |r: &Record| Some(r.run) == last_run;

        // Still to come back, now or at a later start.
        let last: Vec<&Record> = gone
            .iter()
            .map(|(_, r)| r)
            .filter(|r| in_last_run(r))
            .collect();
        let killed = last.iter().any(|r| r.closed.is_none());
        let last_closed = last.iter().filter_map(|r| r.closed).max();
        let others_open = open.iter().any(|r| Some(r.run) == last_run);
        let comes_back = |r: &Record| {
            in_last_run(r)
                && r.closed.is_none_or(|closed| {
                    // With a window of the run still open, or ended later
                    // by something else, this one was closed on its own.
                    !killed
                        && !others_open
                        && last_closed.is_some_and(|last| {
                            last.saturating_sub(closed) <= CLOSED_TOGETHER.as_millis() as u64
                        })
                })
        };

        let tabs = if restore {
            merge(gone.iter().map(|(_, r)| r).filter(|r| comes_back(r)))
        } else {
            WindowTabs::default()
        };
        let window = Self::create(dir, run, now)?;
        window.write(&tabs, None)?;
        for (id, r) in &gone {
            // Closed a moment ago with others open: those may be closing too.
            let maybe_later = in_last_run(r)
                && r.closed.is_some_and(|closed| {
                    now.saturating_sub(closed) <= CLOSED_TOGETHER.as_millis() as u64
                });
            if !id.is_empty() && (restore || !(comes_back(r) || maybe_later)) {
                for ext in ["json", "tmp", "lock"] {
                    let _ = fs::remove_file(dir.join(format!("{id}.{ext}")));
                }
            }
        }
        Ok((window, tabs))
    }

    fn create(dir: &Path, run: u64, now: u64) -> io::Result<Self> {
        let pid = std::process::id();
        for n in 0..100 {
            let id = format!("{now}-{pid}-{n}");
            if dir.join(format!("{id}.json")).exists() {
                continue;
            }
            if let Some(lock) = try_lock(&dir.join(format!("{id}.lock")))? {
                return Ok(Self {
                    dir: dir.to_path_buf(),
                    id,
                    run,
                    started: now,
                    lock: Some(lock),
                });
            }
        }
        Err(io::Error::other("no free window record"))
    }

    /// Record the window's tabs.
    pub fn save(&self, tabs: &WindowTabs) -> io::Result<()> {
        self.write(tabs, None)
    }

    /// Whether another window is open now.
    pub fn others_are_open(&self) -> bool {
        // (This window's own lock is taken too, unless handed over.)
        scan(&self.dir).is_ok_and(|found| found.open.len() > usize::from(self.lock.is_some()))
    }

    /// Record the window's tabs as the user closes it.
    pub fn close(&self, tabs: &WindowTabs) -> io::Result<()> {
        self.write(tabs, Some(now()))
    }

    /// Let the next start take the tabs over although this process still
    /// runs (an update starts the new Kantor first). Nothing is saved from
    /// here on.
    pub fn hand_over(&mut self) {
        self.lock = None;
    }

    /// The new Kantor didn't start after all: this window goes on.
    pub fn take_back(&mut self) {
        self.lock = try_lock(&self.path("lock")).ok().flatten();
    }

    fn path(&self, ext: &str) -> PathBuf {
        self.dir.join(format!("{}.{ext}", self.id))
    }

    fn write(&self, tabs: &WindowTabs, closed: Option<u64>) -> io::Result<()> {
        if self.lock.is_none() {
            return Ok(());
        }
        let record = Record {
            run: self.run,
            started: self.started,
            saved: now(),
            closed,
            window: tabs.clone(),
        };
        let tmp = self.path("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&record)?)?;
        fs::rename(&tmp, self.path("json"))
    }
}

/// The processes of the other windows open now, by the locks in `dir`.
pub fn other_processes(dir: &Path) -> Vec<u32> {
    let own = std::process::id();
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut pids: Vec<u32> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "lock"))
        .filter_map(|p| Some((process_of(p.file_stem()?.to_str()?)?, p)))
        .filter(|(pid, path)| *pid != own && matches!(try_lock(path), Ok(None)))
        .map(|(pid, _)| pid)
        .collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// The process in a window's id (`<time>-<process>-<n>`).
fn process_of(id: &str) -> Option<u32> {
    id.split('-').nth(1)?.parse().ok()
}

/// What [`scan`] found.
#[derive(Default)]
struct Found {
    open: Vec<Record>,
    /// Windows that are gone, with their ids.
    gone: Vec<(String, Record)>,
}

/// The records in `dir`. An unreadable one counts as empty.
fn scan(dir: &Path) -> io::Result<Found> {
    let mut ids = BTreeSet::new();
    for entry in fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str());
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && matches!(ext, Some("json" | "lock"))
            && stem != START_LOCK
        {
            ids.insert(stem.to_owned());
        }
    }
    let mut found = Found::default();
    for id in ids {
        let record = fs::read(dir.join(format!("{id}.json")))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // A file system without locks: as if every window were gone, which
        // is how Kantor always behaved.
        let is_open = matches!(try_lock(&dir.join(format!("{id}.lock"))), Ok(None));
        if is_open {
            found.open.push(record);
        } else {
            found.gone.push((id, record));
        }
    }
    Ok(found)
}

/// One window with the tabs of all of `records`: the oldest window's first,
/// each document once, showing what the window used last showed.
fn merge<'a>(records: impl Iterator<Item = &'a Record>) -> WindowTabs {
    let mut records: Vec<&Record> = records.collect();
    records.sort_by_key(|r| r.started);
    let mut all = WindowTabs::default();
    let mut newest = None;
    for r in records {
        let is_newest = newest.is_none_or(|saved| r.saved >= saved);
        if is_newest {
            newest = Some(r.saved);
            all.active = None;
        }
        for (i, tab) in r.window.tabs.iter().enumerate() {
            let shows_all = |open: &TabState| {
                tab.panes
                    .iter()
                    .all(|p| open.panes.iter().any(|o| o.path == p.path))
            };
            let at = all.tabs.iter().position(shows_all).unwrap_or_else(|| {
                all.tabs.push(tab.clone());
                all.tabs.len() - 1
            });
            if is_newest && r.window.active == Some(i) {
                all.active = Some(at);
            }
        }
    }
    all
}

/// Starts go through the records one at a time. Gives up waiting rather
/// than keep Kantor from opening.
fn wait_for_turn(dir: &Path) -> Option<File> {
    let path = dir.join(format!("{START_LOCK}.lock"));
    let step = Duration::from_millis(20);
    for _ in 0..START_WAIT.as_millis() / step.as_millis() {
        match try_lock(&path) {
            Ok(None) => std::thread::sleep(step),
            Ok(lock) => return lock,
            Err(_) => return None,
        }
    }
    None
}

/// Lock `path`, creating it; `None` when another process has it.
fn try_lock(path: &Path) -> io::Result<Option<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Layout;
    use crate::session::PaneState;

    fn tabs(paths: &[&str], active: Option<usize>) -> WindowTabs {
        WindowTabs {
            tabs: paths
                .iter()
                .map(|p| TabState {
                    layout: Layout::Leaf(1),
                    focused: 1,
                    panes: vec![PaneState {
                        id: 1,
                        path: p.into(),
                    }],
                })
                .collect(),
            active,
        }
    }

    fn paths(w: &WindowTabs) -> Vec<String> {
        w.tabs
            .iter()
            .flat_map(|t| &t.panes)
            .map(|p| p.path.to_string_lossy().into_owned())
            .collect()
    }

    fn documents(dir: &Path, files: &[&str]) -> OpenWindow {
        let (w, back) = OpenWindow::start(dir, false, WindowTabs::default()).unwrap();
        assert!(back.tabs.is_empty(), "documents open on their own");
        w.save(&tabs(files, Some(files.len() - 1))).unwrap();
        w
    }

    fn plain(dir: &Path) -> (OpenWindow, WindowTabs) {
        OpenWindow::start(dir, true, WindowTabs::default()).unwrap()
    }

    /// As if the window had been closed `ago` before now.
    fn close_ago(w: OpenWindow, t: &WindowTabs, ago: Duration) {
        w.write(t, Some(now() - ago.as_millis() as u64)).unwrap();
    }

    fn records(dir: &Path) -> usize {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .count()
    }

    #[test]
    fn a_window_knows_whether_it_is_the_only_one() {
        let dir = tempfile::tempdir().unwrap();
        let a = documents(dir.path(), &["/a.xlsx"]);
        assert!(!a.others_are_open());
        let b = documents(dir.path(), &["/b.docx"]);
        assert!(a.others_are_open() && b.others_are_open());
        drop(a);
        assert!(!b.others_are_open());
    }

    #[test]
    fn other_open_windows_by_process() {
        let dir = tempfile::tempdir().unwrap();
        let (_own, _) = OpenWindow::start(dir.path(), true, WindowTabs::default()).unwrap();
        assert!(other_processes(dir.path()).is_empty());
        let open = try_lock(&dir.path().join("5-4000000001-0.lock")).unwrap();
        // One that is gone, and a file that is no window.
        drop(try_lock(&dir.path().join("6-4000000002-0.lock")).unwrap());
        let _start = try_lock(&dir.path().join("start.lock")).unwrap();
        assert_eq!(other_processes(dir.path()), [4_000_000_001]);
        drop(open);
        assert!(other_processes(dir.path()).is_empty());
        assert!(other_processes(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn every_window_comes_back_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let a = documents(dir.path(), &["/a.xlsx", "/b.docx", "/c.pptx"]);
        std::thread::sleep(Duration::from_millis(5));
        let b = documents(dir.path(), &["/d.pdf"]);
        // The computer restarts: both processes end, nobody closed them.
        drop((a, b));
        let (w, back) = plain(dir.path());
        assert_eq!(paths(&back), ["/a.xlsx", "/b.docx", "/c.pptx", "/d.pdf"]);
        assert_eq!(back.active, Some(3), "the window used last");
        // Taken over: Kantor crashing right here loses nothing.
        assert_eq!(records(dir.path()), 1);
        drop(w);
        assert_eq!(plain(dir.path()).1, back);
    }

    #[test]
    fn a_window_closed_while_others_stay_open_does_not_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let (ta, tb) = (tabs(&["/a.xlsx"], Some(0)), tabs(&["/b.docx"], Some(0)));
        for b_killed in [false, true] {
            let a = documents(dir.path(), &["/a.xlsx"]);
            let b = documents(dir.path(), &["/b.docx"]);
            close_ago(a, &ta, Duration::from_secs(60));
            if b_killed {
                drop(b);
            } else {
                b.close(&tb).unwrap();
                drop(b);
            }
            let (w, back) = plain(dir.path());
            assert_eq!(paths(&back), ["/b.docx"], "b killed: {b_killed}");
            w.close(&WindowTabs::default()).unwrap();
        }
    }

    #[test]
    fn windows_closed_together_come_back_together() {
        let dir = tempfile::tempdir().unwrap();
        let a = documents(dir.path(), &["/a.xlsx"]);
        let b = documents(dir.path(), &["/b.docx"]);
        a.close(&tabs(&["/a.xlsx"], Some(0))).unwrap();
        drop(a);
        b.close(&tabs(&["/b.docx"], Some(0))).unwrap();
        drop(b);
        assert_eq!(paths(&plain(dir.path()).1), ["/a.xlsx", "/b.docx"]);
    }

    #[test]
    fn an_open_window_keeps_its_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let a = documents(dir.path(), &["/a.xlsx"]);
        let crashed = documents(dir.path(), &["/b.docx"]);
        drop(crashed);
        // Only the crashed window's tabs, not a second copy of a.xlsx.
        let (second, back) = plain(dir.path());
        assert_eq!(paths(&back), ["/b.docx"]);
        // Closing a window with others open: gone at the next plain start.
        second.close(&back).unwrap();
        drop(second);
        let (third, back) = plain(dir.path());
        assert!(back.tabs.is_empty());
        drop((a, third));
        assert_eq!(paths(&plain(dir.path()).1), ["/a.xlsx"]);
    }

    /// Starting for a document neither restores nor forgets the last run;
    /// once that window is the last run, older ones are forgotten.
    #[test]
    fn only_the_last_run_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        drop(documents(dir.path(), &["/old.xlsx"]));
        let doc = documents(dir.path(), &["/new.docx"]);
        let (w, back) = plain(dir.path());
        assert_eq!(paths(&back), ["/old.xlsx"]);
        w.close(&WindowTabs::default()).unwrap();
        drop((w, doc));

        for i in 0..5 {
            drop(documents(dir.path(), &[&format!("/{i}.pdf")]));
        }
        assert!(records(dir.path()) <= 2, "records don't pile up");
        assert_eq!(paths(&plain(dir.path()).1), ["/4.pdf"]);
    }

    #[test]
    fn a_window_closed_on_home_restores_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let w = documents(dir.path(), &["/a.xlsx"]);
        w.close(&WindowTabs::default()).unwrap();
        drop(w);
        assert_eq!(plain(dir.path()).1, WindowTabs::default());
    }

    #[test]
    fn one_document_open_in_two_windows_comes_back_once() {
        let dir = tempfile::tempdir().unwrap();
        let a = documents(dir.path(), &["/a.xlsx", "/b.docx"]);
        std::thread::sleep(Duration::from_millis(5));
        let b = documents(dir.path(), &["/c.pdf", "/a.xlsx"]);
        drop((a, b));
        let back = plain(dir.path()).1;
        assert_eq!(paths(&back), ["/a.xlsx", "/b.docx", "/c.pdf"]);
        assert_eq!(back.active, Some(0), "b showed a.xlsx");
    }

    /// An update starts the new Kantor while the old one is still quitting.
    #[test]
    fn an_update_hands_the_tabs_over() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = documents(dir.path(), &["/a.xlsx"]);
        old.hand_over();
        old.take_back();
        assert!(plain(dir.path()).1.tabs.is_empty(), "taken back");
        old.hand_over();
        let (new, back) = plain(dir.path());
        assert_eq!(paths(&back), ["/a.xlsx"]);
        old.save(&tabs(&["/late.xlsx"], None)).unwrap();
        drop((old, new));
        assert_eq!(paths(&plain(dir.path()).1), ["/a.xlsx"]);
    }

    #[test]
    fn tabs_from_workspace_json_and_damaged_records() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = tabs(&["/a.xlsx"], Some(0));
        let (w, back) = OpenWindow::start(dir.path(), true, legacy.clone()).unwrap();
        assert_eq!(back, legacy);
        drop(w);
        fs::write(dir.path().join("1-1-0.json"), "{ not json").unwrap();
        assert_eq!(plain(dir.path()).1, legacy);
        assert!(!dir.path().join("1-1-0.json").exists());
    }
}
