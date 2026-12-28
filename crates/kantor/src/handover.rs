//! Files opened while Kantor runs go to a tab of the open window.
//!
//! On Linux and Windows a double-clicked file starts another Kantor
//! (`kantor %F`, `kantor.exe "%1"`). Before that one makes a window it asks
//! the running ones, through their local endpoints ([`crate::ipc`]), to open
//! its files, and ends once one of them agreed. The window used last gets
//! them. It opens a window of its own when
//!
//! - none is running, or only on another display;
//! - none answers: hung, quitting, or an older version;
//! - the user wants separate windows (`[window] open_files_in_tabs = false`,
//!   or `--new-window` for once).
//!
//! macOS sends files to the running app by itself (`crate::open_files`);
//! this only matters there for `kantor FILE` in a terminal.
//!
//! Several files opened at once start as many processes at once. They take
//! turns ([`Turn`]): the first one opens a window, and the others wait until
//! it can take their files.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::{App, Entity, Window};
use serde_json::{Value, json};

use crate::ipc::{self, Request, WINDOW_STATE};
use crate::workspace::{AppKind, Workspace};

/// The request that hands files over. `kantor mcp` doesn't offer it.
pub const OPEN_FILES: &str = "open_files";

/// A window that didn't get to the request by then no longer takes it (the
/// other Kantor gives up on it and opens the files itself).
const ACCEPT_WITHIN: Duration = Duration::from_secs(5);
/// Longer than [`ACCEPT_WITHIN`], so files never open in both.
const ANSWER_WAIT: Duration = Duration::from_secs(7);
/// The state comes from a background thread, however busy the window is.
const STATE_WAIT: Duration = Duration::from_secs(1);
/// The longest a start waits for the ones before it.
const TURN_WAIT: Duration = Duration::from_secs(15);

/// This start's turn. Kept until its window can take files.
pub struct Turn(#[allow(dead_code)] Option<File>);

/// What a start does.
pub enum Start {
    /// A running Kantor opens the files: nothing left to do.
    HandedOver,
    /// Open a window.
    Window(Turn),
}

/// Hand `files` to a running Kantor, if there is one and the user wants that.
pub fn start(app: Option<AppKind>, files: &[PathBuf], new_window: bool) -> Start {
    let Some(dir) = ipc::socket_dir() else {
        return Start::Window(Turn(None));
    };
    let tabs = !files.is_empty()
        && !new_window
        // The sandbox gives the store build no access to these files.
        && !kantor_core::SANDBOXED
        && kantor_core::settings::Settings::load()
            .window
            .open_files_in_tabs;
    if !tabs {
        // Files opened right after this start still wait for its window.
        return Start::Window(take_turn(&dir, Duration::ZERO));
    }
    let turn = take_turn(&dir, TURN_WAIT);
    if hand_over(&dir, app, files) {
        Start::HandedOver
    } else {
        Start::Window(turn)
    }
}

fn take_turn(dir: &Path, wait: Duration) -> Turn {
    if let Err(e) = ipc::make_private_dir(dir) {
        log::debug!("{}: {e}", dir.display());
        return Turn(None);
    }
    let start = Instant::now();
    loop {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("start.lock"));
        let Ok(file) = file else {
            return Turn(None);
        };
        match file.try_lock() {
            Ok(()) => return Turn(Some(file)),
            Err(TryLockError::WouldBlock) if start.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return Turn(None),
        }
    }
}

/// Ask the windows in `dir`, the one used last first. Whether one agreed.
fn hand_over(dir: &Path, app: Option<AppKind>, files: &[PathBuf]) -> bool {
    let Some(files) = absolute(files) else {
        return false;
    };
    let here = Display::of_this_process();
    let mut windows: Vec<(u64, PathBuf)> = ipc::sockets_in(dir)
        .into_iter()
        .filter_map(|path| {
            let state = ask(&path, WINDOW_STATE, json!({}), STATE_WAIT)?;
            let used = state["used"].as_u64()?;
            here.is_same(&Display::from_json(&state["display"]))
                .then_some((used, path))
        })
        .collect();
    windows.sort_by_key(|(used, _)| std::cmp::Reverse(*used));
    let args = json!({
        "files": files,
        "app": app.map(app_id),
        "activation_token": activation_token(),
    });
    windows
        .iter()
        .any(|(_, path)| ask(path, OPEN_FILES, args.clone(), ANSWER_WAIT).is_some())
}

/// The other Kantor has a working directory of its own. `None` for a name
/// JSON can't carry.
fn absolute(files: &[PathBuf]) -> Option<Vec<String>> {
    files
        .iter()
        .map(|f| Some(std::path::absolute(f).ok()?.to_str()?.to_owned()))
        .collect()
}

/// One request to the Kantor at `path`; `None` for an error or no answer.
fn ask(path: &Path, tool: &str, args: Value, wait: Duration) -> Option<Value> {
    let mut stream = ipc::connect(path).ok()?;
    stream.set_read_timeout(Some(wait)).ok()?;
    stream.set_write_timeout(Some(wait)).ok()?;
    writeln!(stream, "{}", json!({"id": 1, "tool": tool, "args": args})).ok()?;
    let line = ipc::read_line(&mut BufReader::new(stream), ipc::MAX_MESSAGE).ok()??;
    let reply: Value = serde_json::from_str(&line).ok()?;
    reply.get("result").cloned()
}

/// The right to come to the front, which a Wayland launcher gives the
/// program it starts.
fn activation_token() -> Option<String> {
    var("XDG_ACTIVATION_TOKEN")
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The display a Linux process shows its windows on. The same user can have
/// several (`ssh -X`, a nested compositor); elsewhere there is one.
#[derive(Debug, Default, PartialEq)]
pub struct Display {
    wayland: Option<String>,
    x11: Option<String>,
}

impl Display {
    pub fn of_this_process() -> Self {
        if !cfg!(target_os = "linux") {
            return Self::default();
        }
        Self {
            wayland: var("WAYLAND_DISPLAY"),
            x11: var("DISPLAY"),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"wayland": self.wayland, "x11": self.x11})
    }

    fn from_json(v: &Value) -> Self {
        let get = |k: &str| v[k].as_str().map(str::to_owned);
        Self {
            wayland: get("wayland"),
            x11: get("x11"),
        }
    }

    /// Some launchers pass on only one of the two names.
    fn is_same(&self, other: &Self) -> bool {
        self == other
            || (self.wayland.is_some() && self.wayland == other.wayland)
            || (self.x11.is_some() && self.x11 == other.x11)
    }
}

/// As the command line names them (`--sheets`).
pub fn app_id(app: AppKind) -> &'static str {
    match app {
        AppKind::Docs => "docs",
        AppKind::Sheets => "sheets",
        AppKind::Slides => "slides",
        AppKind::Pdf => "pdf",
        AppKind::Notes => "notes",
        AppKind::Qual => "qual",
    }
}

fn app_from_id(id: &str) -> Option<AppKind> {
    [
        AppKind::Docs,
        AppKind::Sheets,
        AppKind::Slides,
        AppKind::Pdf,
        AppKind::Notes,
        AppKind::Qual,
    ]
    .into_iter()
    .find(|app| app_id(*app) == id)
}

/// The app and files of an [`OPEN_FILES`] request.
fn files_in(args: &Value) -> Option<(Option<AppKind>, Vec<PathBuf>)> {
    let app = match &args["app"] {
        Value::Null => None,
        id => Some(app_from_id(id.as_str()?)?),
    };
    let files = args["files"]
        .as_array()?
        .iter()
        .map(|f| f.as_str().map(PathBuf::from))
        .collect::<Option<Vec<_>>>()?;
    (!files.is_empty()).then_some((app, files))
}

/// An [`OPEN_FILES`] request in the running Kantor: answer it, come to the
/// front and open the files in tabs.
pub fn accept(req: Request, workspace: &Entity<Workspace>, window: &mut Window, cx: &mut App) {
    let Some((app, files)) = files_in(&req.args) else {
        return req.respond(Err("no files to open".into()));
    };
    if req.received.elapsed() > ACCEPT_WITHIN {
        return req.respond(Err("too late".into()));
    }
    if workspace.read(cx).is_quitting() {
        return req.respond(Err("Kantor is quitting".into()));
    }
    #[cfg(target_os = "linux")]
    if let Some(token) = req.args["activation_token"].as_str() {
        gpui_linux::set_next_activation_token(token.to_owned());
    }
    // Before opening, which can take a while.
    req.respond(Ok(json!({"opened": true})));
    if cfg!(target_os = "macos") {
        cx.activate(true);
    }
    window.activate_window();
    workspace.update(cx, |ws, cx| ws.open_paths(app, files, window, cx));
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt as _;
    use std::sync::{Arc, Mutex};

    type Seen = Arc<Mutex<Vec<(Option<AppKind>, Vec<PathBuf>)>>>;

    /// A running Kantor without a window: takes the files, or refuses.
    fn running(dir: &Path, takes: bool) -> (ipc::Server, Seen) {
        let (server, mut requests) = ipc::serve(dir).unwrap();
        let seen = Seen::default();
        let log = seen.clone();
        std::thread::spawn(move || {
            futures::executor::block_on(async {
                while let Some(req) = requests.next().await {
                    assert_eq!(req.tool, OPEN_FILES);
                    if takes {
                        log.lock().unwrap().push(files_in(&req.args).unwrap());
                        req.respond(Ok(json!({"opened": true})));
                    } else {
                        req.respond(Err("Kantor is quitting".into()));
                    }
                }
            })
        });
        (server, seen)
    }

    #[test]
    fn a_running_kantor_gets_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let files = [PathBuf::from("a b.xlsx"), PathBuf::from("Laporan—1.csv")];
        assert!(!hand_over(dir.path(), None, &files), "none is running");

        let (_server, seen) = running(dir.path(), true);
        assert!(hand_over(dir.path(), Some(AppKind::Sheets), &files));
        let cwd = std::env::current_dir().unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            [(
                Some(AppKind::Sheets),
                files.iter().map(|f| cwd.join(f)).collect::<Vec<_>>()
            )]
        );
    }

    #[test]
    fn a_kantor_that_refuses_is_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        let (_server, _) = running(dir.path(), false);
        assert!(!hand_over(dir.path(), None, &["a.docx".into()]));
    }

    #[test]
    fn starts_take_turns() {
        let dir = tempfile::tempdir().unwrap();
        let first = take_turn(dir.path(), Duration::ZERO);
        assert!(first.0.is_some());
        assert!(take_turn(dir.path(), Duration::ZERO).0.is_none());
        let path = dir.path().to_path_buf();
        let next = std::thread::spawn(move || take_turn(&path, Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(60));
        assert!(!next.is_finished());
        drop(first);
        assert!(next.join().unwrap().0.is_some());
    }

    #[test]
    fn displays() {
        let d = |w: Option<&str>, x: Option<&str>| Display {
            wayland: w.map(str::to_owned),
            x11: x.map(str::to_owned),
        };
        let here = d(Some("wayland-1"), Some(":0"));
        assert!(here.is_same(&here));
        assert!(here.is_same(&d(None, Some(":0"))));
        assert!(here.is_same(&d(Some("wayland-1"), None)));
        assert!(!here.is_same(&d(None, Some("localhost:10.0"))));
        assert!(!here.is_same(&d(None, None)));
        assert!(d(None, None).is_same(&d(None, None)));
        assert_eq!(Display::from_json(&here.to_json()), here);
    }

    #[test]
    fn requests_that_make_no_sense() {
        assert!(files_in(&json!({})).is_none());
        assert!(files_in(&json!({"files": []})).is_none());
        assert!(files_in(&json!({"files": [1]})).is_none());
        assert!(files_in(&json!({"files": ["/a.xlsx"], "app": "paint"})).is_none());
    }
}
