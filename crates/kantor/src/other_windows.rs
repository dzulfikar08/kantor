//! Other open Kantor windows (each is a process of its own, see
//! [`kantor_core::open_windows`]). The Windows installer closes every one of
//! them, so an update asks first.

use std::io::{BufReader, Write as _};
use std::path::Path;
use std::time::Duration;

use kantor_core::open_windows;
use serde_json::{Value, json};

use crate::ipc;

/// How long another Kantor may take to say what it has open.
const ANSWER: Duration = Duration::from_secs(3);

fn processes() -> Vec<u32> {
    open_windows::windows_dir().map_or_else(Vec::new, |dir| open_windows::other_processes(&dir))
}

/// Whether another Kantor window is open.
pub fn any() -> bool {
    !processes().is_empty()
}

/// The names of the documents with unsaved changes in each other open
/// window. One that doesn't answer in time counts with none. Waits up to
/// [`ANSWER`] for each, so not for the main thread.
pub fn unsaved() -> Vec<Vec<String>> {
    let endpoints = ipc::socket_dir();
    processes()
        .into_iter()
        .map(|pid| {
            endpoints
                .as_deref()
                .and_then(|dir| ask(dir, pid).ok())
                .unwrap_or_default()
        })
        .collect()
}

fn ask(dir: &Path, pid: u32) -> std::io::Result<Vec<String>> {
    let mut stream = ipc::connect(&ipc::endpoint_path(dir, pid))?;
    stream.set_read_timeout(Some(ANSWER))?;
    writeln!(
        stream,
        "{}",
        json!({"id": 1, "tool": "list_documents", "args": {}})
    )?;
    let line = ipc::read_line(&mut BufReader::new(stream), ipc::MAX_MESSAGE)?;
    let answer: Value = serde_json::from_str(&line.unwrap_or_default())?;
    Ok(unsaved_names(&answer["result"]))
}

/// The names of the unsaved documents in an answer to `list_documents`.
fn unsaved_names(result: &Value) -> Vec<String> {
    result["documents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["unsaved_changes"] == true)
        .filter_map(|d| d["name"].as_str().map(str::to_owned))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsaved_documents_by_name() {
        let result = json!({"documents": [
            {"name": "Untitled.docx", "unsaved_changes": true},
            {"name": "saved.xlsx", "unsaved_changes": false},
        ]});
        assert_eq!(unsaved_names(&result), ["Untitled.docx"]);
        assert!(unsaved_names(&Value::Null).is_empty());
    }

    #[test]
    fn a_window_tells_what_is_unsaved() {
        use futures::StreamExt as _;
        let dir = tempfile::tempdir().unwrap();
        let (_server, mut requests) = ipc::serve(dir.path()).unwrap();
        let app = std::thread::spawn(move || {
            let req = futures::executor::block_on(requests.next()).unwrap();
            assert_eq!(req.tool, "list_documents");
            req.respond(Ok(json!({"documents": [
                {"name": "Letter.docx", "unsaved_changes": true},
            ]})));
        });
        let names = ask(dir.path(), std::process::id()).unwrap();
        assert_eq!(names, ["Letter.docx"]);
        app.join().unwrap();
        // A process that isn't listening.
        assert!(ask(dir.path(), 4_000_000_001).is_err());
    }
}
