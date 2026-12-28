//! `kantor FILE` while Kantor runs: the real binary hands the file to a
//! stand-in for the running app (see `src/handover.rs`) and ends without
//! opening a window.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Answer one connection as the app would; hand-over requests go to `tx`.
fn serve(stream: impl Read, mut writer: impl Write, token: bool, tx: &mpsc::Sender<Value>) {
    let mut lines = BufReader::new(stream).lines();
    if token {
        assert_eq!(lines.next().unwrap().unwrap(), "sesame");
    }
    while let Some(Ok(line)) = lines.next() {
        let req: Value = serde_json::from_str(&line).unwrap();
        let result = match req["tool"].as_str() {
            Some("window_state") => {
                json!({"used": 1, "display": {"wayland": null, "x11": null}})
            }
            Some("open_files") => {
                tx.send(req["args"].clone()).unwrap();
                json!({"opened": true})
            }
            other => panic!("unexpected {other:?}"),
        };
        writeln!(writer, "{}", json!({"id": req["id"], "result": result})).unwrap();
    }
}

#[cfg(unix)]
fn stand_in(dir: &Path, tx: mpsc::Sender<Value>) {
    let listener = std::os::unix::net::UnixListener::bind(dir.join("kantor-1.sock")).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            serve(stream.try_clone().unwrap(), stream, false, &tx);
        }
    });
}

#[cfg(windows)]
fn stand_in(dir: &Path, tx: mpsc::Sender<Value>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::fs::write(dir.join("kantor-1.port"), format!("{addr} sesame\n")).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            serve(stream.try_clone().unwrap(), stream, true, &tx);
        }
    });
}

#[test]
fn a_second_kantor_hands_its_files_over() {
    let dir = tempfile::tempdir().unwrap();
    let run = dir.path().join("run");
    std::fs::create_dir(&run).unwrap();
    let (tx, rx) = mpsc::channel();
    stand_in(&run, tx);
    let mut child = Command::new(env!("CARGO_BIN_EXE_kantor"))
        .args(["--sheets", "My Budget.xlsx"])
        .current_dir(dir.path())
        .env("KANTOR_SOCKET_DIR", &run)
        .env("XDG_CONFIG_HOME", dir.path())
        .env("XDG_ACTIVATION_TOKEN", "from-the-launcher")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            panic!("still running: it opened a window of its own");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "{status}");
    let args = rx.try_recv().expect("the files were handed over");
    assert_eq!(args["app"], "sheets");
    assert_eq!(args["activation_token"], "from-the-launcher");
    let files = args["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    let file = Path::new(files[0].as_str().unwrap());
    assert!(
        file.is_absolute() && file.ends_with("My Budget.xlsx"),
        "{file:?}"
    );
}

#[test]
fn a_moved_tab_that_makes_no_sense_opens_nothing() {
    for args in [&["--moved-tab"][..], &["--moved-tab", "{\"tab\": 1}"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_kantor"))
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("reading the moved tab"), "{err}");
    }
}
