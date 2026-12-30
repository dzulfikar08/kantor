//! Replays of SharePoint Online replies recorded on 2026-12-30 (tenant,
//! people and ids replaced; no cookies are ever recorded).

use std::sync::Mutex;

use super::*;

const LOCK_ID: &str = "29358ec1-e813-4793-8e70-ed0344e7b73c";
const ETAG: &str = "\"{6C64B004-4E86-48FC-AFA1-9E61702CC102},17\"";

/// Answers requests in order; each expected request names its method and
/// a piece of its URL.
/// A request as sent: method, URL, headers, body.
type Sent = (String, String, Vec<(String, String)>, Vec<u8>);

struct Replay {
    script: Mutex<Vec<(&'static str, &'static str, Reply)>>,
    seen: Mutex<Vec<Sent>>,
}

impl Replay {
    fn new(script: Vec<(&'static str, &'static str, Reply)>) -> Replay {
        Replay {
            script: Mutex::new(script),
            seen: Mutex::new(Vec::new()),
        }
    }
}

impl Transport for &'static Replay {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, String)],
        body: Option<&[u8]>,
    ) -> Result<Reply, String> {
        self.seen.lock().unwrap().push((
            method.into(),
            url.into(),
            headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
            body.unwrap_or_default().to_vec(),
        ));
        let mut script = self.script.lock().unwrap();
        assert!(!script.is_empty(), "unexpected request {method} {url}");
        let (m, part, reply) = script.remove(0);
        assert_eq!(m, method, "{url}");
        assert!(url.contains(part), "{url} should contain {part}");
        Ok(reply)
    }
}

fn file() -> FileRef {
    FileRef::from_url(
        "https://contoso.sharepoint.com/sites/presales/Shared%20Documents/Kantor-test/coauth-test.docx",
    )
    .unwrap()
}

fn json(v: serde_json::Value, date: &str) -> Reply {
    Reply {
        status: 200,
        headers: vec![
            ("Date".into(), date.into()),
            (
                "Content-Type".into(),
                "application/json;odata=nometadata".into(),
            ),
        ],
        body: v.to_string().into_bytes(),
    }
}

/// The file and its properties while Word on the web holds the shared
/// lock (expiry 04:22:48), read at `date`.
fn locked(date: &str, expires: &str) -> [(&'static str, &'static str, Reply); 2] {
    [
        (
            "GET",
            "CheckOutType",
            json(
                serde_json::json!({
                    "LockedByUser": {"Title": "Ada Example", "Email": "ada@example.com",
                        "LoginName": "i:0#.f|membership|ada@example.com"},
                    "CheckOutType": 2,
                    "ETag": ETAG,
                }),
                date,
            ),
        ),
        (
            "GET",
            "/Properties",
            json(
                serde_json::json!({
                    "vti_x005f_sourcecontrollockid": LOCK_ID,
                    "vti_x005f_sourcecontrollockexpires": expires,
                    "vti_x005f_sourcecontroltimecheckedout": "2026-12-30T03:48:19",
                    "vti_x005f_sourcecontrolcheckedoutby": "i:0#.f|membership|ada@example.com",
                    "vti_x005f_sourcecontrollocktype": 1,
                }),
                date,
            ),
        ),
    ]
}

fn cell_reply(put_ok: bool) -> Reply {
    let put = if put_ok {
        format!(
            r#"<SubResponse SubRequestToken="2" ErrorCode="Success" HResult="0"><SubResponseData Etag="{}"/></SubResponse>"#,
            ETAG.replace('"', "&quot;")
        )
    } else {
        // The FSSHTTPB reply of a write refused by a lock (0x80071779).
        r#"<SubResponse SubRequestToken="2" ErrorCode="CellRequestFail" HResult="2147500037"><SubResponseData>DQALAJ3PKfM5lAabFgMCAACsAgBVDgIGAAMLAW4CIADyyFSEAeRaQKGYoQtpkbVukgIIAHkXB4BuAiAA8shUhAHkWkChmKELaZG1bpICCAByFweANwE3AQcBiwE=</SubResponseData></SubResponse>"#.to_owned()
    };
    let xml = format!(
        r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><ResponseCollection WebUrl="https://contoso.sharepoint.com/sites/presales" xmlns="http://schemas.microsoft.com/sharepoint/soap/"><Response Url="https://contoso.sharepoint.com/sites/presales/Shared Documents/Kantor-test/coauth-test.docx" RequestToken="1">{put}<SubResponse SubRequestToken="1" ErrorCode="Success" HResult="0"><SubResponseData LockType="SchemaLock" CoauthStatus="Coauthoring" TransitionID="6c64b004-4e86-48fc-afa1-9e61702cc102"/></SubResponse><SubResponse SubRequestToken="3" ErrorCode="Success" HResult="0"><SubResponseData/></SubResponse></Response></ResponseCollection></s:Body></s:Envelope>"#
    );
    Reply {
        status: 200,
        headers: vec![("Content-Type".into(), "text/xml; charset=utf-8".into())],
        body: xml.into_bytes(),
    }
}

fn session(replay: Vec<(&'static str, &'static str, Reply)>) -> (SharePoint, &'static Replay) {
    let replay: &'static Replay = Box::leak(Box::new(Replay::new(replay)));
    let sp = SharePoint::with_transport(
        Box::new(replay),
        Auth::Cookies("FedAuth=redacted".into()),
        "kantor-test",
    )
    .with_sleep(|_| {});
    (sp, replay)
}

const DATE_LIVE: &str = "Wed, 30 Dec 2026 04:09:51 GMT"; // 12m57s left
const DATE_STALE: &str = "Wed, 30 Dec 2026 04:18:00 GMT"; // 4m48s left
const EXPIRES: &str = "2026-12-30T04:22:48";

#[test]
fn file_refs_from_addresses() {
    let f = file();
    assert_eq!(f.origin, "https://contoso.sharepoint.com");
    assert_eq!(f.web, "/sites/presales");
    assert_eq!(
        f.path,
        "/sites/presales/Shared Documents/Kantor-test/coauth-test.docx"
    );
    assert!(
        f.api("/$value")
            .contains("@p='/sites/presales/Shared%20Documents/")
    );
    let root = FileRef::from_url("https://contoso.sharepoint.com/Shared%20Documents/a.docx?web=1")
        .unwrap();
    assert_eq!(root.web, "");
    let me = FileRef::from_url(
        "https://contoso-my.sharepoint.com/personal/ada_contoso_com/Documents/a.docx",
    )
    .unwrap();
    assert_eq!(me.web, "/personal/ada_contoso_com");
    assert!(FileRef::from_url("http://insecure/x").is_none());
}

#[test]
fn dates() {
    assert_eq!(parse_iso("1970-01-01T00:00:00"), Some(0));
    assert_eq!(parse_iso("2026-12-30T04:22:48"), Some(1_798_604_568));
    assert_eq!(parse_http_date(DATE_LIVE), Some(1_798_603_791));
    assert_eq!(clock(1_798_604_568), "04:22");
}

#[test]
fn lock_states_follow_the_time_left() {
    let lock = |now: &str| {
        let [(_, _, f), (_, _, p)] = locked(now, EXPIRES);
        lock_from(
            &serde_json::from_slice(&f.body).unwrap(),
            &serde_json::from_slice(&p.body).unwrap(),
            parse_http_date(now).unwrap(),
        )
    };
    let live = lock(DATE_LIVE);
    assert!(matches!(live.state(), LockState::Live { .. }));
    assert_eq!(
        live.holder.as_deref(),
        Some("Ada Example <ada@example.com>")
    );
    let msg = live.in_use_message();
    assert!(
        msg.contains("Ada Example <ada@example.com> since 03:48 UTC"),
        "{msg}"
    );
    assert!(msg.contains("retry in about 7 min"), "{msg}");
    assert!(matches!(lock(DATE_STALE).state(), LockState::Stale { .. }));
    assert_eq!(
        lock("Wed, 30 Dec 2026 04:30:00 GMT").state(),
        LockState::Unlocked
    );
    let none = lock_from(
        &serde_json::json!({"CheckOutType": 2}),
        &serde_json::json!({}),
        0,
    );
    assert_eq!(none.state(), LockState::Unlocked);
    let out = lock_from(
        &serde_json::json!({"CheckOutType": 0, "CheckedOutByUser": {"Title": "Bo"}}),
        &serde_json::json!({}),
        0,
    );
    assert_eq!(out.state(), LockState::CheckedOut);
}

#[test]
fn a_live_lock_is_refused_without_writing() {
    let (sp, replay) = session(locked(DATE_LIVE, EXPIRES).into());
    let err = sp
        .save_locked(&file(), b"x", &SaveOptions::default())
        .unwrap_err();
    assert!(matches!(err, Error::InUse(_)), "{err}");
    assert!(err.to_string().contains("open for editing by Ada Example"));
    assert_eq!(
        replay.seen.lock().unwrap().len(),
        2,
        "only the lock was read"
    );
}

#[test]
fn a_stale_lock_is_saved_past_and_checked() {
    let content = b"plain bytes".to_vec();
    let mut script: Vec<_> = locked(DATE_STALE, EXPIRES).into();
    script.push((
        "POST",
        "/sites/presales/_vti_bin/cellstorage.svc/CellStorageService",
        cell_reply(true),
    ));
    script.push((
        "GET",
        "$select=ETag",
        json(serde_json::json!({"ETag": ETAG}), DATE_STALE),
    ));
    script.push((
        "GET",
        "/$value",
        Reply {
            status: 200,
            headers: Vec::new(),
            body: content.clone(),
        },
    ));
    script.push((
        "GET",
        "$select=ETag",
        json(serde_json::json!({"ETag": ETAG}), DATE_STALE),
    ));
    let (sp, replay) = session(script);
    let saved = sp
        .save_locked(&file(), &content, &SaveOptions::default())
        .unwrap();
    assert_eq!(saved.etag, ETAG);

    let seen = replay.seen.lock().unwrap();
    let (_, _, headers, body) = &seen[2];
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "Cookie" && v == "FedAuth=redacted")
    );
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "SOAPAction" && v.contains("ExecuteCellStorageRequest"))
    );
    let text = String::from_utf8_lossy(body);
    assert!(body.starts_with(b"\r\n--"));
    assert!(text.contains(r#"CoauthRequestType="JoinCoauthoring""#));
    assert!(text.contains(&format!(r#"BypassLockID="{LOCK_ID}""#)));
    assert!(text.contains(&format!(r#"SchemaLockID="{LOCK_ID}""#)));
    assert!(text.contains(r#"CoauthVersioning="true""#));
    assert!(text.contains(r#"CoauthRequestType="ExitCoauthoring""#));
    assert!(text.contains("Request Url=\"https://contoso.sharepoint.com/sites/presales/Shared Documents/Kantor-test/coauth-test.docx\""));
}

#[test]
fn a_save_written_over_afterwards_is_reported() {
    let content = b"plain bytes".to_vec();
    let mut script: Vec<_> = locked(DATE_STALE, EXPIRES).into();
    script.push(("POST", "cellstorage", cell_reply(true)));
    script.push((
        "GET",
        "$select=ETag",
        json(serde_json::json!({"ETag": ETAG}), DATE_STALE),
    ));
    script.push((
        "GET",
        "/$value",
        Reply {
            status: 200,
            headers: Vec::new(),
            body: content.clone(),
        },
    ));
    let later = "\"{6C64B004-4E86-48FC-AFA1-9E61702CC102},18\"";
    script.push((
        "GET",
        "$select=ETag",
        json(serde_json::json!({"ETag": later}), DATE_STALE),
    ));
    let (sp, _) = session(script);
    let err = sp
        .save_locked(&file(), &content, &SaveOptions::default())
        .unwrap_err();
    assert!(matches!(err, Error::Overwritten { .. }), "{err}");
    assert!(err.to_string().contains("version history"));
}

#[test]
fn a_refused_cell_write_reports_its_hresult() {
    let mut script: Vec<_> = locked(DATE_STALE, EXPIRES).into();
    script.push(("POST", "cellstorage", cell_reply(false)));
    let (sp, _) = session(script);
    let err = sp
        .save_locked(&file(), b"x", &SaveOptions::default())
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("CellRequestFail (HRESULT 0x80071779"),
        "{err}"
    );
}

#[test]
fn unlocked_and_signed_out() {
    let (sp, _) = session(vec![
        (
            "GET",
            "CheckOutType",
            json(serde_json::json!({"CheckOutType": 2}), DATE_LIVE),
        ),
        ("GET", "/Properties", json(serde_json::json!({}), DATE_LIVE)),
    ]);
    assert!(matches!(
        sp.save_locked(&file(), b"x", &SaveOptions::default()),
        Err(Error::NotLocked)
    ));
    let (sp, _) = session(vec![(
        "GET",
        "CheckOutType",
        Reply {
            status: 302,
            headers: vec![(
                "Location".into(),
                "https://login.microsoftonline.com/".into(),
            )],
            body: Vec::new(),
        },
    )]);
    assert!(matches!(sp.lock(&file()), Err(Error::Auth(302))));
}

#[test]
fn waits_until_the_lock_is_stale() {
    let mut script: Vec<_> = locked(DATE_LIVE, EXPIRES).into();
    script.extend(locked(DATE_STALE, EXPIRES));
    let (sp, _) = session(script);
    let mut readings = 0;
    let lock = sp
        .wait_until_stale(&file(), Duration::from_secs(20 * 60), |_| readings += 1)
        .unwrap();
    assert_eq!(readings, 2);
    assert!(matches!(lock.state(), LockState::Stale { .. }));
    // A wait of zero gives up at once.
    let (sp, _) = session(locked(DATE_LIVE, EXPIRES).into());
    let lock = sp
        .wait_until_stale(&file(), Duration::ZERO, |_| {})
        .unwrap();
    assert!(matches!(lock.state(), LockState::Live { .. }));
}

#[test]
fn office_packages_compare_without_server_parts() {
    use std::io::Write;
    let pkg = |doc: &str, props: &str| {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        for (n, d) in [
            ("[Content_Types].xml", "<Types/>"),
            ("word/document.xml", doc),
            ("docProps/core.xml", props),
        ] {
            w.start_file(n, o).unwrap();
            w.write_all(d.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    let sent = pkg("<w:document>v1</w:document>", "<a/>");
    assert!(same_content(&sent, &pkg("<w:document>v1</w:document>", "<b/>")).is_ok());
    let err = same_content(&sent, &pkg("<w:document>v2</w:document>", "<a/>")).unwrap_err();
    assert_eq!(err, "word/document.xml differs");
    assert!(same_content(b"abc", b"abd").is_err());
}

#[test]
fn editors_table_rows() {
    let meta = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        r#"{"E":"Word Web","ST":"2026-12-30T03:48:18Z"}"#,
    );
    let xml = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<EditorsTable><Editor><CacheID>{{460c614f}}</CacheID>\
         <FriendlyName>Ada Example</FriendlyName><LoginName>i:0#.f|membership|ada@example.com</LoginName>\
         <Timeout>639342028995800000</Timeout><Metadata><SessionMetadata>{meta}</SessionMetadata></Metadata></Editor></EditorsTable>"
    );
    let mut deflated = vec![0u8; 3];
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut enc, xml.as_bytes()).unwrap();
    deflated.extend(enc.finish().unwrap());
    let rows = parse_editors(&editors_xml(&deflated).unwrap());
    assert_eq!(
        rows,
        vec![Editor {
            name: "Ada Example".into(),
            login: "ada@example.com".into(),
            app: Some("Word Web".into()),
            timeout: 1_798_606_099,
        }]
    );
}
