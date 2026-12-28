//! Other running Kantors (each window is a process of its own), found
//! through their local endpoints (see [`crate::ipc`]). The Windows installer
//! closes every one of them, so an update asks first.

use std::io::{BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::ipc;

/// How long another Kantor may take to say what it has open.
const ANSWER: Duration = Duration::from_secs(3);

/// The endpoints of Kantors other than this process.
fn others_in(dir: &Path) -> Vec<PathBuf> {
    let own = ipc::endpoint_path(dir);
    ipc::sockets_in(dir)
        .into_iter()
        .filter(|p| *p != own)
        .collect()
}

/// Whether another Kantor is running.
pub fn any() -> bool {
    ipc::socket_dir().is_some_and(|dir| any_in(&dir))
}

fn any_in(dir: &Path) -> bool {
    others_in(dir).iter().any(|p| ipc::connect(p).is_ok())
}

/// The documents with unsaved changes in each other running Kantor. One
/// that doesn't answer in time counts with none. Takes up to [`ANSWER`]
/// for each, so not for the main thread.
pub fn unsaved() -> Vec<Vec<String>> {
    ipc::socket_dir().map_or_else(Vec::new, |dir| unsaved_in(&dir))
}

fn unsaved_in(dir: &Path) -> Vec<Vec<String>> {
    others_in(dir)
        .iter()
        .filter_map(|path| ipc::connect(path).ok())
        .map(|stream| ask(stream).unwrap_or_default())
        .collect()
}

fn ask(mut stream: ipc::Stream) -> std::io::Result<Vec<String>> {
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
    fn this_kantor_is_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let (_server, _requests) = ipc::serve(dir.path()).unwrap();
        assert!(!any_in(dir.path()));
        assert!(unsaved_in(dir.path()).is_empty());
    }

    #[test]
    fn another_kantor_tells_what_is_unsaved() {
        use futures::StreamExt as _;
        let dir = tempfile::tempdir().unwrap();
        let (server, mut requests) = ipc::serve(dir.path()).unwrap();
        // The same endpoint under another process's name.
        let ext = server.path.extension().unwrap().to_owned();
        let other = dir.path().join("kantor-1").with_extension(ext);
        std::fs::rename(&server.path, &other).unwrap();
        let app = std::thread::spawn(move || {
            let req = futures::executor::block_on(requests.next()).unwrap();
            assert_eq!(req.tool, "list_documents");
            req.respond(Ok(json!({"documents": [
                {"name": "Letter.docx", "unsaved_changes": true},
            ]})));
            requests
        });
        assert_eq!(unsaved_in(dir.path()), [["Letter.docx"]]);
        drop(app.join().unwrap());
        assert!(any_in(dir.path()));
    }
}
