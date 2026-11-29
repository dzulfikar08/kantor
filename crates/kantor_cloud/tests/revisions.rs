//! Earlier versions kept by the drive (OneDrive, Google Drive, Nextcloud)
//! against canned replies from a local server: listing (with paging),
//! downloading one, and drives that keep none.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use kantor_cloud::{Auth, Client, Error, gdrive};
use serde_json::json;

struct Req {
    method: String,
    path: String,
    query: String,
    headers: HashMap<String, String>,
}

/// `(status, headers, body)`.
type Resp = (u16, Vec<(String, String)>, Vec<u8>);
type Handler = Arc<dyn Fn(&Req, &str) -> Resp + Send + Sync>;

fn read_req(stream: &TcpStream) -> Option<Req> {
    let mut r = BufReader::new(stream.try_clone().ok()?);
    let mut first = String::new();
    r.read_line(&mut first).ok()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();
    let mut headers = HashMap::new();
    loop {
        let mut l = String::new();
        r.read_line(&mut l).ok()?;
        if l == "\r\n" || l.is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    if let Some(n) = headers.get("content-length") {
        let mut body = vec![0; n.parse().ok()?];
        r.read_exact(&mut body).ok()?;
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_owned(), q.to_owned()),
        None => (target, String::new()),
    };
    Some(Req {
        method,
        path,
        query,
        headers,
    })
}

/// Serve `handler`; also returns every request's `METHOD path` in order.
fn serve(handler: Handler) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let log = Arc::new(Mutex::new(Vec::new()));
    let (o, l) = (origin.clone(), log.clone());
    std::thread::spawn(move || {
        for s in listener.incoming() {
            let Ok(mut s) = s else { continue };
            let (handler, origin, log) = (handler.clone(), o.clone(), l.clone());
            std::thread::spawn(move || {
                let Some(req) = read_req(&s) else { return };
                log.lock()
                    .unwrap()
                    .push(format!("{} {}", req.method, req.path));
                let (status, headers, body) = handler(&req, &origin);
                let mut head = format!("HTTP/1.1 {status} X\r\n");
                for (k, v) in headers {
                    head.push_str(&format!("{k}: {v}\r\n"));
                }
                head.push_str(&format!(
                    "content-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                ));
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            });
        }
    });
    (origin, log)
}

fn json_reply(status: u16, v: serde_json::Value) -> Resp {
    (
        status,
        vec![("content-type".into(), "application/json".into())],
        v.to_string().into_bytes(),
    )
}

fn not_found() -> Resp {
    (404, vec![], b"nope".to_vec())
}

fn has_token(req: &Req) -> bool {
    req.headers.get("authorization").map(String::as_str) == Some("Bearer tok")
}

// ── OneDrive ───────────────────────────────────────────────────────────────

#[test]
fn onedrive_lists_and_downloads_versions() {
    let token_on_download = Arc::new(Mutex::new(false));
    let leak = token_on_download.clone();
    let (origin, log) = serve(Arc::new(move |req, origin| {
        let item = "/v1.0/me/drive/root:/Laporan/Q3%202026.xlsx:";
        if req.path.starts_with("/dl/") {
            if req.headers.contains_key("authorization") {
                *leak.lock().unwrap() = true;
            }
            return (200, vec![], b"bytes of 1.0".to_vec());
        }
        if !has_token(req) {
            return json_reply(
                401,
                json!({"error": {"code": "InvalidAuthenticationToken"}}),
            );
        }
        if req.path == format!("{item}/versions") && req.query.is_empty() {
            return json_reply(
                200,
                json!({
                    "value": [
                        {"id": "3.0", "lastModifiedDateTime": "2026-11-28T10:00:00Z", "size": 300,
                         "lastModifiedBy": {"user": {"displayName": "Budi Santoso", "email": "budi@contoso.com"}}},
                        {"id": "2.0", "lastModifiedDateTime": "2026-11-27T09:00:00Z", "size": 200,
                         "lastModifiedBy": {"user": {"email": "sari@contoso.com"}}}
                    ],
                    "@odata.nextLink": format!("{origin}{item}/versions?$skiptoken=2")
                }),
            );
        }
        if req.path == format!("{item}/versions") {
            return json_reply(
                200,
                json!({"value": [
                    {"id": "1.0", "lastModifiedDateTime": "2026-11-26T08:00:00Z", "size": 100,
                     "lastModifiedBy": {"user": {"displayName": "Budi Santoso"}}}
                ]}),
            );
        }
        if req.path == format!("{item}/versions/1.0/content") {
            return (
                302,
                vec![("location".into(), format!("{origin}/dl/1.0"))],
                vec![],
            );
        }
        not_found()
    }));
    let c = Client::graph_at(
        &format!("{origin}/v1.0/me/drive"),
        Auth::Bearer("tok".into()),
    );
    assert!(c.has_revisions());
    let revs = c.revisions("Laporan/Q3 2026.xlsx").unwrap();
    let ids: Vec<_> = revs.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["3.0", "2.0", "1.0"], "newest first, every page");
    assert!(revs[0].current && !revs[1].current && !revs[2].current);
    assert_eq!(revs[0].author.as_deref(), Some("Budi Santoso"));
    assert_eq!(revs[1].author.as_deref(), Some("sari@contoso.com"));
    assert_eq!(revs[0].size, Some(300));
    assert_eq!(
        revs[2].time,
        kantor_cloud::revisions::parse_time("2026-11-26T08:00:00Z")
    );

    let bytes = c.revision_content("Laporan/Q3 2026.xlsx", "1.0").unwrap();
    assert_eq!(bytes, b"bytes of 1.0");
    assert!(
        !*token_on_download.lock().unwrap(),
        "the token isn't sent to the pre-authorised address"
    );
    assert!(matches!(
        c.revision_content("Laporan/Q3 2026.xlsx", "9.0"),
        Err(Error::NotFound)
    ));
    assert!(log.lock().unwrap().iter().all(|l| l.starts_with("GET ")));
}

// ── Google Drive ───────────────────────────────────────────────────────────

#[test]
fn gdrive_lists_and_downloads_revisions() {
    let (origin, _log) = serve(Arc::new(move |req, _| {
        if !has_token(req) {
            return json_reply(401, json!({"error": {"code": 401}}));
        }
        if req.path == "/drive/v3/files/F1/revisions" {
            assert!(req.query.contains("lastModifyingUser"), "{}", req.query);
            assert!(req.query.contains("keepForever"), "{}", req.query);
            if !req.query.contains("pageToken=p2") {
                // Drive lists oldest first.
                return json_reply(
                    200,
                    json!({
                        "revisions": [
                            {"id": "r1", "modifiedTime": "2026-11-26T08:00:00.000Z", "size": "100",
                             "keepForever": true,
                             "lastModifyingUser": {"displayName": "Budi", "emailAddress": "budi@gmail.com"}},
                            {"id": "r2", "modifiedTime": "2026-11-27T08:00:00.000Z", "size": "200",
                             "lastModifyingUser": {"emailAddress": "sari@gmail.com"}}
                        ],
                        "nextPageToken": "p2"
                    }),
                );
            }
            return json_reply(
                200,
                json!({"revisions": [
                    {"id": "r3", "modifiedTime": "2026-11-28T08:00:00.000Z", "size": "300",
                     "lastModifyingUser": {"displayName": "Budi"}}
                ]}),
            );
        }
        if req.path == "/drive/v3/files/F1/revisions/r1" && req.query == "alt=media" {
            return (200, vec![], b"bytes of r1".to_vec());
        }
        not_found()
    }));
    let ids = Arc::new(gdrive::Ids::default());
    ids.set("Kantor/Laporan.docx", "F1");
    let c = Client::google_drive_at(
        &format!("{origin}/drive/v3/"),
        &format!("{origin}/upload/drive/v3/"),
        Auth::Bearer("tok".into()),
        ids,
    );
    assert!(c.has_revisions());
    let revs = c.revisions("Kantor/Laporan.docx").unwrap();
    let got: Vec<_> = revs
        .iter()
        .map(|r| (r.id.as_str(), r.current, r.keep_forever, r.size))
        .collect();
    assert_eq!(
        got,
        [
            ("r3", true, false, Some(300)),
            ("r2", false, false, Some(200)),
            ("r1", false, true, Some(100)),
        ]
    );
    assert_eq!(revs[1].author.as_deref(), Some("sari@gmail.com"));
    assert_eq!(revs[2].author.as_deref(), Some("Budi"));
    assert_eq!(
        c.revision_content("Kantor/Laporan.docx", "r1").unwrap(),
        b"bytes of r1"
    );
    assert!(matches!(
        c.revision_content("Kantor/Laporan.docx", "r9"),
        Err(Error::NotFound)
    ));
}

// ── Nextcloud ──────────────────────────────────────────────────────────────

const FILEID_REPLY: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns">
 <d:response><d:href>/remote.php/dav/files/alice/Laporan/Q3.xlsx</d:href>
  <d:propstat><d:prop><oc:fileid>42</oc:fileid></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
</d:multistatus>"#;

const VERSIONS_REPLY: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:nc="http://nextcloud.org/ns">
 <d:response><d:href>/remote.php/dav/versions/alice/versions/42/</d:href>
  <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
 <d:response><d:href>/remote.php/dav/versions/alice/versions/42/1795600000</d:href>
  <d:propstat><d:prop><d:getcontentlength>100</d:getcontentlength>
   <d:getlastmodified>Wed, 25 Nov 2026 09:46:40 GMT</d:getlastmodified></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  <d:propstat><d:prop><nc:version-author/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
 </d:response>
 <d:response><d:href>/remote.php/dav/versions/alice/versions/42/1795741323</d:href>
  <d:propstat><d:prop><d:getcontentlength>200</d:getcontentlength>
   <d:getlastmodified>Fri, 27 Nov 2026 01:02:03 GMT</d:getlastmodified>
   <nc:version-author>bob</nc:version-author></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
 </d:response>
</d:multistatus>"#;

fn xml(body: &str) -> Resp {
    (
        207,
        vec![("content-type".into(), "application/xml".into())],
        body.as_bytes().to_vec(),
    )
}

#[test]
fn nextcloud_lists_and_downloads_versions() {
    let (origin, _log) = serve(Arc::new(|req, _| {
        match (req.method.as_str(), req.path.as_str()) {
            ("PROPFIND", "/remote.php/dav/files/alice/Laporan/Q3.xlsx") => {
                assert_eq!(req.headers.get("depth").map(String::as_str), Some("0"));
                xml(FILEID_REPLY)
            }
            ("PROPFIND", "/remote.php/dav/versions/alice/versions/42/") => {
                assert_eq!(req.headers.get("depth").map(String::as_str), Some("1"));
                xml(VERSIONS_REPLY)
            }
            ("GET", "/remote.php/dav/versions/alice/versions/42/1795600000") => {
                (200, vec![], b"old bytes".to_vec())
            }
            _ => not_found(),
        }
    }));
    let c = Client::new(
        &format!("{origin}/remote.php/dav/files/alice/"),
        Auth::Basic {
            user: "alice".into(),
            password: "pw".into(),
        },
    );
    assert!(c.has_revisions());
    let revs = c.revisions("Laporan/Q3.xlsx").unwrap();
    assert_eq!(revs.len(), 2, "the folder itself isn't a version");
    assert_eq!(
        revs[0].id,
        "/remote.php/dav/versions/alice/versions/42/1795741323"
    );
    assert_eq!(revs[0].time, Some(1_795_741_323));
    assert_eq!(revs[0].author.as_deref(), Some("bob"));
    assert_eq!(revs[0].size, Some(200));
    assert!(!revs[0].current, "Nextcloud lists only earlier versions");
    assert_eq!(revs[1].author, None);
    assert_eq!(revs[1].time, Some(1_795_600_000));
    assert_eq!(
        c.revision_content("Laporan/Q3.xlsx", &revs[1].id).unwrap(),
        b"old bytes"
    );
}

#[test]
fn webdav_without_versions_says_unsupported() {
    // A Nextcloud layout whose server has no versions folder.
    let (origin, _log) = serve(Arc::new(|req, _| {
        match (req.method.as_str(), req.path.as_str()) {
            ("PROPFIND", "/remote.php/dav/files/alice/a.docx") => xml(FILEID_REPLY),
            _ => not_found(),
        }
    }));
    let c = Client::new(&format!("{origin}/remote.php/dav/files/alice/"), Auth::None);
    assert!(matches!(c.revisions("a.docx"), Err(Error::Unsupported)));
    // The file itself is missing: that's not "unsupported".
    assert!(matches!(c.revisions("gone.docx"), Err(Error::NotFound)));

    // Another WebDAV layout: not even asked.
    let (origin, log) = serve(Arc::new(|_, _| not_found()));
    let c = Client::new(&format!("{origin}/webdav/"), Auth::None);
    assert!(!c.has_revisions());
    assert!(matches!(c.revisions("a.docx"), Err(Error::Unsupported)));
    assert!(log.lock().unwrap().is_empty());
}

// ── Addresses from the server ──────────────────────────────────────────────

#[test]
fn nextcloud_version_on_another_host_is_fetched_from_this_server() {
    let (other, other_log) = serve(Arc::new(|_, _| (200, vec![], b"elsewhere".to_vec())));
    let (origin, _log) = serve(Arc::new(|req, _| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/remote.php/dav/versions/alice/versions/42/1795600000") => {
                (200, vec![], b"old bytes".to_vec())
            }
            _ => not_found(),
        }
    }));
    let c = Client::new(
        &format!("{origin}/remote.php/dav/files/alice/"),
        Auth::Basic {
            user: "alice".into(),
            password: "pw".into(),
        },
    );
    let href = format!("{other}/remote.php/dav/versions/alice/versions/42/1795600000");
    assert_eq!(
        c.revision_content("Laporan/Q3.xlsx", &href).unwrap(),
        b"old bytes"
    );
    assert!(
        other_log.lock().unwrap().is_empty(),
        "no credentials to another host"
    );
}

#[test]
fn gdrive_repeating_page_token_stops() {
    let (origin, _log) = serve(Arc::new(|req, _| {
        if req.path == "/drive/v3/files/F1/revisions" {
            return json_reply(
                200,
                json!({"revisions": [{"id": "r1", "modifiedTime": "2026-11-26T08:00:00.000Z"}],
                       "nextPageToken": "same"}),
            );
        }
        not_found()
    }));
    let ids = Arc::new(gdrive::Ids::default());
    ids.set("Kantor/Laporan.docx", "F1");
    let c = Client::google_drive_at(
        &format!("{origin}/drive/v3/"),
        &format!("{origin}/upload/drive/v3/"),
        Auth::Bearer("tok".into()),
        ids,
    );
    assert!(matches!(
        c.revisions("Kantor/Laporan.docx"),
        Err(Error::Protocol(_))
    ));
}

#[test]
fn onedrive_next_page_on_another_host_is_refused() {
    let (other, other_log) = serve(Arc::new(|_, _| json_reply(200, json!({"value": []}))));
    let (origin, _log) = serve(Arc::new(move |req, _| {
        if req.path.ends_with("/versions") {
            return json_reply(
                200,
                json!({"value": [{"id": "2.0", "lastModifiedDateTime": "2026-11-27T09:00:00Z"}],
                       "@odata.nextLink": format!("{other}/v1.0/me/drive/versions?$skiptoken=2")}),
            );
        }
        not_found()
    }));
    let c = Client::graph_at(
        &format!("{origin}/v1.0/me/drive"),
        Auth::Bearer("tok".into()),
    );
    assert!(matches!(c.revisions("a.docx"), Err(Error::Protocol(_))));
    assert!(other_log.lock().unwrap().is_empty(), "the token stays home");
}
