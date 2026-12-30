//! OneDrive for work or school saves that hit "423 Locked" because the
//! file is open in Office: a local server plays Graph and SharePoint
//! (REST + cell storage) so `Client::put` can be followed through the
//! stale-lock save, the refusal of a live lock, and the version check.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use kantor_cloud::{Auth, Client, Error, Precondition, sharepoint};
use serde_json::json;

const LOCK_ID: &str = "29358ec1-e813-4793-8e70-ed0344e7b73c";
const ITEM_ID: &str = "6c64b004-4e86-48fc-afa1-9e61702cc102";
/// The mock's clock: every reply carries this `Date`.
const NOW: &str = "Wed, 30 Dec 2026 04:18:00 GMT";

struct State {
    /// When the lock runs out (`vti_sourcecontrollockexpires`).
    expires: String,
    version: u32,
    content: Vec<u8>,
    /// Requests seen: `METHOD path`.
    log: Vec<String>,
    /// The `Authorization` header cell storage got.
    cell_auth: Option<String>,
}

fn etag(v: u32) -> String {
    format!("\"{{{}}},{v}\"", ITEM_ID.to_uppercase())
}

fn serve(state: Arc<Mutex<State>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let site = format!("{origin}/sites/presales");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut r = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            if r.read_line(&mut first).is_err() {
                continue;
            }
            let mut parts = first.split_whitespace();
            let method = parts.next().unwrap_or("").to_owned();
            let target = parts.next().unwrap_or("").to_owned();
            let mut len = 0;
            let mut auth = None;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let line = line.trim_end();
                if line.is_empty() {
                    break;
                }
                let (k, v) = line.split_once(':').unwrap();
                match k.to_ascii_lowercase().as_str() {
                    "content-length" => len = v.trim().parse().unwrap(),
                    "authorization" => auth = Some(v.trim().to_owned()),
                    _ => {}
                }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            let (status, ct, reply) = answer(&state, &site, &method, &target, auth, &body);
            let head = format!(
                "HTTP/1.1 {status} X\r\nDate: {NOW}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                reply.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&reply);
        }
    });
    origin
}

fn answer(
    state: &Mutex<State>,
    site: &str,
    method: &str,
    target: &str,
    auth: Option<String>,
    body: &[u8],
) -> (u16, &'static str, Vec<u8>) {
    let mut s = state.lock().unwrap();
    let path = target.split('?').next().unwrap_or("");
    s.log.push(format!("{method} {path}"));
    let j = |v: serde_json::Value| (200, "application/json", v.to_string().into_bytes());
    let locked = s.expires.as_str() > "2026-12-30T04:18:00";
    match (method, path) {
        // Graph: the drive item.
        ("PUT", p) if p.ends_with("/content") => {
            if locked {
                (
                    423,
                    "application/json",
                    br#"{"error":{"code":"resourceLocked"}}"#.to_vec(),
                )
            } else {
                s.version += 1;
                s.content = body.to_vec();
                j(json!({"name": "a.docx", "eTag": etag(s.version)}))
            }
        }
        ("GET", p) if p.starts_with("/v1.0/me/drive/root:") => j(json!({
            "name": "a.docx",
            "eTag": etag(s.version),
            "size": s.content.len(),
            "file": {},
            "sharepointIds": {"siteUrl": site, "listItemUniqueId": ITEM_ID},
        })),
        // SharePoint REST.
        ("GET", p) if p.contains("GetFileById") => j(json!({
            "ServerRelativeUrl": "/sites/presales/Shared Documents/a.docx"
        })),
        ("GET", p) if p.ends_with("/Properties") => j(json!({
            "vti_x005f_sourcecontrollockid": LOCK_ID,
            "vti_x005f_sourcecontrollockexpires": s.expires,
            "vti_x005f_sourcecontroltimecheckedout": "2026-12-30T03:48:19",
        })),
        ("GET", p) if p.ends_with("/$value") => {
            (200, "application/octet-stream", s.content.clone())
        }
        ("GET", p) if p.contains("GetFileByServerRelativePath") => j(json!({
            "CheckOutType": 2,
            "ETag": etag(s.version),
            "LockedByUser": {"Title": "Ada Example", "Email": "ada@example.com"},
        })),
        // Cell storage. The mock doesn't decode the PutChanges data
        // elements; it stores SAVED, which is what the tests send.
        ("POST", p) if p.ends_with("/_vti_bin/cellstorage.svc/CellStorageService") => {
            s.cell_auth = auth;
            let text = String::from_utf8_lossy(body);
            assert!(
                text.starts_with("\r\n--"),
                "MTOM body must open with a blank line"
            );
            assert!(text.contains(&format!("BypassLockID=\"{LOCK_ID}\"")));
            s.version += 1;
            s.content = SAVED.to_vec();
            let xml = format!(
                r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><ResponseCollection xmlns="http://schemas.microsoft.com/sharepoint/soap/"><Response RequestToken="1"><SubResponse SubRequestToken="1" ErrorCode="Success" HResult="0"><SubResponseData LockType="SchemaLock" CoauthStatus="Coauthoring"/></SubResponse><SubResponse SubRequestToken="2" ErrorCode="Success" HResult="0"><SubResponseData Etag="{}"/></SubResponse><SubResponse SubRequestToken="3" ErrorCode="Success" HResult="0"><SubResponseData/></SubResponse></Response></ResponseCollection></s:Body></s:Envelope>"#,
                etag(s.version).replace('"', "&quot;")
            );
            (200, "text/xml; charset=utf-8", xml.into_bytes())
        }
        _ => (404, "text/plain", b"not found".to_vec()),
    }
}

/// What the mock stores for a cell storage save (it doesn't decode the
/// data elements), so the tests save exactly these bytes.
const SAVED: &[u8] = b"new content";

fn setup(expires: &str) -> (Client, Arc<Mutex<State>>, String) {
    let state = Arc::new(Mutex::new(State {
        expires: expires.into(),
        version: 7,
        content: b"old content".to_vec(),
        log: Vec::new(),
        cell_auth: None,
    }));
    let origin = serve(state.clone());
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let drive = format!("{origin}/v1.0/me/drive/");
    let client = Client::graph_at(&drive, Auth::Bearer("graph".into())).with_sharepoint(Arc::new(
        move |host: &str| {
            asked.lock().unwrap().push(host.to_owned());
            Ok(sharepoint::Auth::Bearer("sharepoint-token".into()))
        },
    ));
    (client, state, drive)
}

#[test]
fn a_stale_office_lock_is_saved_past() {
    // 4 min 48 s left on the lock: nobody renews it.
    let (client, state, _) = setup("2026-12-30T04:22:48");
    let tag = client
        .put("a.docx", SAVED, Precondition::IfMatch(&etag(7)), None)
        .unwrap();
    assert_eq!(tag, Some(etag(8)));
    let s = state.lock().unwrap();
    assert_eq!(s.content, SAVED);
    assert_eq!(s.cell_auth.as_deref(), Some("Bearer sharepoint-token"));
    assert!(
        s.log
            .iter()
            .any(|l| l.ends_with("/_vti_bin/cellstorage.svc/CellStorageService"))
    );
}

#[test]
fn a_live_office_lock_is_refused_with_who_has_it() {
    // 12 min left: Word still renews it.
    let (client, state, _) = setup("2026-12-30T04:30:00");
    let err = client
        .put("a.docx", SAVED, Precondition::IfMatch(&etag(7)), None)
        .unwrap_err();
    let Error::Http { status: 423, body } = &err else {
        panic!("{err:?}");
    };
    assert!(
        body.contains("open for editing by Ada Example <ada@example.com>"),
        "{body}"
    );
    let s = state.lock().unwrap();
    assert_eq!(s.content, b"old content");
    assert!(
        !s.log.iter().any(|l| l.starts_with("POST")),
        "nothing was written"
    );
}

#[test]
fn a_file_changed_since_it_was_opened_is_a_conflict() {
    let (client, state, _) = setup("2026-12-30T04:22:48");
    let err = client
        .put("a.docx", SAVED, Precondition::IfMatch(&etag(6)), None)
        .unwrap_err();
    assert!(matches!(err, Error::Conflict), "{err:?}");
    assert!(
        !state
            .lock()
            .unwrap()
            .log
            .iter()
            .any(|l| l.starts_with("POST"))
    );
}

#[test]
fn without_sharepoint_credentials_the_423_stands() {
    let (_, state, drive) = setup("2026-12-30T04:22:48");
    let plain = Client::graph_at(&drive, Auth::Bearer("graph".into()));
    let err = plain
        .put("a.docx", SAVED, Precondition::Overwrite, None)
        .unwrap_err();
    assert!(matches!(err, Error::Http { status: 423, .. }), "{err:?}");
    assert!(
        !state
            .lock()
            .unwrap()
            .log
            .iter()
            .any(|l| l.starts_with("POST"))
    );
}
