//! Saving to SharePoint / OneDrive for Business past a stale "locked for
//! shared use" lock.
//!
//! When a file is open in Word (on the web or desktop), SharePoint holds a
//! shared co-authoring lock on it and refuses every REST or Graph write
//! with `423 Locked`. The lock outlives the editor: closing Word leaves it in
//! place until it expires, up to about 18 minutes later. This module tells a
//! lock that a live editor keeps renewing from one that is only waiting to
//! expire, and in the second case saves through cell storage
//! ([MS-FSSHTTP], the protocol Office itself co-authors with) as another
//! co-author of the same shared lock.
//!
//! It never writes past a live editor. Word on the web keeps its own copy of
//! the file while it's open and writes it back, so a save made under its
//! feet can be undone a moment later (tested on SharePoint Online,
//! 2026-12-30). The rule comes from the lock itself: Word on the web renews
//! it every 10 minutes to 18 minutes ahead, so a live lock never has less
//! than about 8 minutes left; one with less than [`STALE_BELOW`] left has
//! no live editor behind it.
//!
//! After a save, the file's version tag (ETag) is read back at once and
//! again after [`SaveOptions::verify_after`]; if anything wrote the file in
//! between, the save is reported as overwritten.
//!
//! Sign-in is pluggable ([`Auth`]): the browser's session cookies (the `sp`
//! tool) or an access token for the SharePoint host.

pub mod browser;
pub mod fsshttpb;
pub mod rest;
pub mod soap;

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use soap::SubRequest;

/// A lock with less time than this left isn't being renewed by an editor.
pub const STALE_BELOW: Duration = Duration::from_secs(6 * 60);

/// How a request signs in.
#[derive(Clone)]
pub enum Auth {
    /// The `Cookie` header of a signed-in browser session (`FedAuth`,
    /// `rtFa`, ...).
    Cookies(String),
    /// An access token for the SharePoint host (audience
    /// `https://<tenant>.sharepoint.com`).
    Bearer(String),
}

/// Credentials that can be renewed (a browser session, see
/// [`browser::BrowserSession`]).
pub trait AuthSource: Send + Sync {
    /// The credentials to send now.
    fn auth(&self) -> Result<Auth, Error>;
    /// SharePoint refused them: get fresh ones.
    fn renew(&self) -> Result<(), Error>;
}

enum Creds {
    Fixed(Auth),
    Source(Arc<dyn AuthSource>),
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Auth::Cookies(_) => f.write_str("Cookies(***)"),
            Auth::Bearer(_) => f.write_str("Bearer(***)"),
        }
    }
}

/// A file on a SharePoint site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRef {
    /// `https://tenant.sharepoint.com`
    pub origin: String,
    /// The site's server-relative path (`/sites/presales`, `""` for the
    /// root site).
    pub web: String,
    /// The file's server-relative path, decoded
    /// (`/sites/presales/Shared Documents/a.docx`).
    pub path: String,
}

impl FileRef {
    /// From a file's address (`https://t.sharepoint.com/sites/x/Shared%20Documents/a.docx`).
    /// The site is taken from the address: `/sites/<name>`, `/teams/<name>`
    /// or `/personal/<name>`, else the root site.
    pub fn from_url(url: &str) -> Option<FileRef> {
        let url = url.split(['?', '#']).next()?;
        // Plain http only for this computer (test servers).
        let (scheme, rest) = match url.strip_prefix("https://") {
            Some(rest) => ("https", rest),
            None => ("http", url.strip_prefix("http://")?),
        };
        let (host, path) = rest.split_once('/')?;
        if scheme == "http" && !crate::is_loopback(&format!("http://{host}/")) {
            return None;
        }
        let path = format!("/{}", percent_decode(path));
        let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let web = match segs.as_slice() {
            [kind, name, _, ..] if ["sites", "teams", "personal"].contains(kind) => {
                format!("/{kind}/{name}")
            }
            _ => String::new(),
        };
        Some(FileRef {
            origin: format!("{scheme}://{host}"),
            web,
            path,
        })
    }

    fn api(&self, tail: &str) -> String {
        format!(
            "{}{}/_api/web/GetFileByServerRelativePath(decodedurl=@p){tail}{}@p='{}'",
            self.origin,
            self.web,
            if tail.contains('?') { "&" } else { "?" },
            percent_encode(&self.path.replace('\'', "''"))
        )
    }

    /// The decoded absolute address cell storage expects in `Request Url`.
    fn absolute(&self) -> String {
        format!("{}{}", self.origin, self.path)
    }
}

/// An HTTP reply.
#[derive(Debug, Clone, Default)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Sends HTTP requests (swapped for recorded replies in tests).
pub trait Transport: Send + Sync {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, String)],
        body: Option<&[u8]>,
    ) -> Result<Reply, String>;
}

/// The real transport: ureq with Kantor's TLS roots, no redirects (a
/// redirect to the sign-in page means the session ended).
pub struct Http {
    agent: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_body(Some(Duration::from_secs(600)))
            .timeout_send_body(Some(Duration::from_secs(600)))
            .tls_config(crate::tls::tls_config())
            .build();
        Http {
            agent: config.into(),
        }
    }
}

impl Transport for Http {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, String)],
        body: Option<&[u8]>,
    ) -> Result<Reply, String> {
        let mut req = ureq::http::Request::builder().method(method).uri(url);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let req = req
            .body(body.unwrap_or_default().to_vec())
            .map_err(|e| e.to_string())?;
        let mut r = self.agent.run(req).map_err(|e| e.to_string())?;
        let mut out = Reply {
            status: r.status().as_u16(),
            headers: r
                .headers()
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_owned()))
                .collect(),
            body: Vec::new(),
        };
        r.body_mut()
            .as_reader()
            .read_to_end(&mut out.body)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// Why a save past a lock didn't happen (or didn't hold).
#[derive(Debug)]
pub enum Error {
    /// The file isn't locked: save it the usual way.
    NotLocked,
    /// Someone has the file open and their editor keeps the lock alive.
    InUse(Box<Lock>),
    /// Checked out (not a co-authoring lock): only its owner can save.
    CheckedOut(String),
    /// The lock isn't a co-authoring lock this module can share.
    ForeignLock(String),
    /// The session ended or doesn't reach this site (401/403, or a
    /// redirect to the sign-in page).
    Auth(u16),
    /// Cell storage refused the save.
    Refused(String),
    /// The save went through but something else wrote the file
    /// right after (an editor that was still open).
    Overwritten {
        saved: String,
        now: String,
    },
    /// What came back isn't what was sent.
    Mismatch(String),
    /// SharePoint answered with an error (`message` from its reply).
    Http {
        status: u16,
        message: String,
    },
    /// No such file or folder.
    NotFound,
    /// The browser holds no Microsoft 365 session for this host.
    NotSignedIn(String),
    /// The browser's DevTools endpoint can't be reached or misbehaved.
    Browser(String),
    Network(String),
    Protocol(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotLocked => f.write_str("the file isn't locked"),
            Error::InUse(lock) => write!(f, "{}", lock.in_use_message()),
            Error::CheckedOut(by) => write!(
                f,
                "the file is checked out to {by}; only they can save it until they check it in"
            ),
            Error::ForeignLock(id) => write!(
                f,
                "the file has a lock that isn't a co-authoring lock ({id}); close the app that holds it and retry"
            ),
            Error::Auth(s) => write!(f, "SharePoint refused the session ({s}); sign in again"),
            Error::Refused(why) => write!(f, "SharePoint refused the save: {why}"),
            Error::Overwritten { saved, now } => write!(
                f,
                "the save went through ({saved}) but the file was written again right after ({now}), \
                 most likely by an editor that still had it open; your version is in the file's \
                 version history"
            ),
            Error::Mismatch(why) => write!(f, "the file on SharePoint isn't what was saved: {why}"),
            Error::Http { status, message } => write!(f, "{status}: {message}"),
            Error::NotFound => f.write_str("not found"),
            Error::NotSignedIn(origin) => write!(
                f,
                "the browser is not signed in to Microsoft 365 for {origin}; open {origin} in it, sign in, and try again"
            ),
            Error::Browser(e) => write!(
                f,
                "can't reach the browser's DevTools endpoint at {e}. Is the browser running with \"Allow remote debugging\" on (chrome://inspect/#remote-debugging)?"
            ),
            Error::Network(e) => write!(f, "couldn't reach SharePoint: {e}"),
            Error::Protocol(e) => write!(f, "unexpected reply from SharePoint: {e}"),
        }
    }
}

impl std::error::Error for Error {}

/// A file's lock, as SharePoint reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lock {
    /// The lock id (`vti_sourcecontrollockid`); for Office co-authoring the
    /// shared schema lock id.
    pub id: Option<String>,
    /// When the lock runs out, Unix seconds (UTC).
    pub expires: Option<i64>,
    /// When it was first taken, Unix seconds (UTC).
    pub since: Option<i64>,
    /// Who holds it: "Name <email>".
    pub holder: Option<String>,
    /// Set when the file is checked out (not just locked): to whom.
    pub checked_out_to: Option<String>,
    /// The server's clock when this was read, Unix seconds.
    pub server_now: i64,
    pub etag: Option<String>,
}

/// What a [`Lock`] means for a save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockState {
    Unlocked,
    CheckedOut,
    /// An editor renews it: don't write.
    Live {
        remaining: Duration,
    },
    /// Only waiting to expire: safe to save past.
    Stale {
        remaining: Duration,
    },
}

impl Lock {
    pub fn remaining(&self) -> Option<Duration> {
        self.expires
            .map(|e| Duration::from_secs((e - self.server_now).max(0) as u64))
    }

    pub fn state(&self) -> LockState {
        if self.checked_out_to.is_some() {
            return LockState::CheckedOut;
        }
        match (self.id.as_deref(), self.remaining()) {
            (None, _) | (_, None) => LockState::Unlocked,
            (_, Some(r)) if r.is_zero() => LockState::Unlocked,
            (_, Some(remaining)) if remaining < STALE_BELOW => LockState::Stale { remaining },
            (_, Some(remaining)) => LockState::Live { remaining },
        }
    }

    /// "in use by Name <email> since 03:48 UTC; ..." for a refusal.
    pub fn in_use_message(&self) -> String {
        let who = self.holder.as_deref().unwrap_or("another user");
        let since = self
            .since
            .map(|s| format!(" since {} UTC", clock(s)))
            .unwrap_or_default();
        let wait = match (self.remaining(), self.state()) {
            (Some(r), LockState::Live { .. }) => {
                let stale_in = r.saturating_sub(STALE_BELOW).as_secs().div_ceil(60).max(1);
                format!(
                    "; close Word (or the Office app) there and retry in about {stale_in} min, \
                     or wait for the lock to lapse"
                )
            }
            _ => String::new(),
        };
        format!("the file is open for editing by {who}{since}{wait}")
    }
}

/// Settings for [`SharePoint::save_locked`].
#[derive(Clone, Debug)]
pub struct SaveOptions {
    /// How long to wait before the second ETag check.
    pub verify_after: Duration,
}

impl Default for SaveOptions {
    fn default() -> Self {
        SaveOptions {
            verify_after: Duration::from_secs(20),
        }
    }
}

/// A finished save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub etag: String,
    pub size: usize,
}

/// A SharePoint session.
pub struct SharePoint {
    transport: Box<dyn Transport>,
    creds: Creds,
    user_agent: String,
    sleep: fn(Duration),
    /// Form digests by site (`origin + web`), for writes with cookies.
    digests: Mutex<HashMap<String, (String, Instant)>>,
}

impl SharePoint {
    pub fn new(auth: Auth, user_agent: impl Into<String>) -> Self {
        Self::with_transport(Box::new(Http::default()), auth, user_agent)
    }

    /// A session whose credentials come from `source` and are renewed once
    /// when SharePoint refuses them.
    pub fn with_source(source: Arc<dyn AuthSource>, user_agent: impl Into<String>) -> Self {
        let mut sp = Self::new(Auth::Bearer(String::new()), user_agent);
        sp.creds = Creds::Source(source);
        sp
    }

    pub fn with_transport(
        transport: Box<dyn Transport>,
        auth: Auth,
        user_agent: impl Into<String>,
    ) -> Self {
        SharePoint {
            transport,
            creds: Creds::Fixed(auth),
            user_agent: user_agent.into(),
            sleep: std::thread::sleep,
            digests: Mutex::new(HashMap::new()),
        }
    }

    /// Replaces the pause between checks (tests).
    pub fn with_sleep(mut self, sleep: fn(Duration)) -> Self {
        self.sleep = sleep;
        self
    }

    fn auth(&self) -> Result<Auth, Error> {
        match &self.creds {
            Creds::Fixed(a) => Ok(a.clone()),
            Creds::Source(s) => s.auth(),
        }
    }

    fn send(
        &self,
        method: &str,
        url: &str,
        extra: &[(&str, String)],
        body: Option<&[u8]>,
    ) -> Result<Reply, Error> {
        let r = self.request(method, url, extra, body)?;
        match r.status {
            300..=399 => Err(Error::Auth(r.status)),
            401 | 403 => Err(Error::Auth(r.status)),
            _ => Ok(r),
        }
    }

    /// One request with the session. A refused session (401, a forms-auth
    /// 403, or a redirect to the sign-in page) is renewed once and the
    /// request sent again; other statuses are the caller's to read.
    pub fn request(
        &self,
        method: &str,
        url: &str,
        extra: &[(&str, String)],
        body: Option<&[u8]>,
    ) -> Result<Reply, Error> {
        let mut renewed = false;
        loop {
            let mut headers: Vec<(&str, String)> = vec![("User-Agent", self.user_agent.clone())];
            match self.auth()? {
                Auth::Cookies(c) => headers.push(("Cookie", c)),
                Auth::Bearer(t) => headers.push(("Authorization", format!("Bearer {t}"))),
            }
            headers.extend(extra.iter().cloned());
            let r = self
                .transport
                .send(method, url, &headers, body)
                .map_err(Error::Network)?;
            let refused = r.status == 401
                || (r.status == 403 && r.header("X-Forms_Based_Auth_Required").is_some())
                || ((300..400).contains(&r.status) && is_login(r.header("Location").unwrap_or("")));
            if !refused {
                return Ok(r);
            }
            match &self.creds {
                Creds::Source(s) if !renewed => {
                    s.renew()?;
                    self.digests
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clear();
                    renewed = true;
                }
                _ => return Err(Error::Auth(r.status)),
            }
        }
    }

    /// The `X-RequestDigest` for writes on a site (cookie sessions need
    /// one; bearer tokens don't).
    pub(crate) fn digest(&self, origin: &str, web: &str) -> Result<Option<String>, Error> {
        if matches!(self.auth()?, Auth::Bearer(_)) {
            return Ok(None);
        }
        let key = format!("{origin}{web}");
        if let Some((d, t)) = self
            .digests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            && t.elapsed() < Duration::from_secs(20 * 60)
        {
            return Ok(Some(d.clone()));
        }
        let r = self.request(
            "POST",
            &format!("{key}/_api/contextinfo"),
            &[
                ("Accept", "application/json;odata=nometadata".into()),
                ("Content-Length", "0".into()),
            ],
            Some(&[]),
        )?;
        let v: serde_json::Value = serde_json::from_slice(&r.body)
            .map_err(|_| Error::Protocol(format!("{} from /_api/contextinfo", r.status)))?;
        let d = v["FormDigestValue"]
            .as_str()
            .ok_or_else(|| Error::Protocol("no FormDigestValue".into()))?
            .to_owned();
        self.digests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, (d.clone(), Instant::now()));
        Ok(Some(d))
    }

    pub(crate) fn forget_digest(&self, origin: &str, web: &str) {
        self.digests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&format!("{origin}{web}"));
    }

    fn json(&self, url: &str) -> Result<(serde_json::Value, Reply), Error> {
        let r = self.send(
            "GET",
            url,
            &[("Accept", "application/json;odata=nometadata".into())],
            None,
        )?;
        if r.status != 200 {
            return Err(Error::Protocol(format!(
                "{} from {}",
                r.status,
                url.split('?').next().unwrap_or(url)
            )));
        }
        let v = serde_json::from_slice(&r.body).map_err(|e| Error::Protocol(e.to_string()))?;
        Ok((v, r))
    }

    /// Reads the file's lock.
    pub fn lock(&self, file: &FileRef) -> Result<Lock, Error> {
        let (v, r) = self
            .json(&file.api("?$select=CheckOutType,ETag&$expand=LockedByUser,CheckedOutByUser"))?;
        let (props, _) = self.json(&file.api("/Properties"))?;
        let server_now = r
            .header("Date")
            .and_then(parse_http_date)
            .unwrap_or_else(now);
        Ok(lock_from(&v, &props, server_now))
    }

    /// The file with list item `unique_id` on the site at `site_url`
    /// (Graph's `sharepointIds`).
    pub fn resolve(&self, site_url: &str, unique_id: &str) -> Result<FileRef, Error> {
        let site_url = site_url.trim_end_matches('/');
        let id = unique_id.trim_matches(['{', '}']);
        if fsshttpb::Guid::parse(id).is_none() {
            return Err(Error::Protocol(format!("not a file id: {unique_id}")));
        }
        let (v, _) = self.json(&format!(
            "{site_url}/_api/web/GetFileById('{id}')?$select=ServerRelativeUrl"
        ))?;
        let path = v["ServerRelativeUrl"]
            .as_str()
            .ok_or_else(|| Error::Protocol("no ServerRelativeUrl for the file".into()))?;
        let mut file = FileRef::from_url(&format!(
            "{}{}",
            site_url.split('/').take(3).collect::<Vec<_>>().join("/"),
            percent_encode(path)
        ))
        .ok_or_else(|| Error::Protocol(format!("bad site address {site_url}")))?;
        // The site Graph names wins over the one guessed from the path.
        file.web = site_url
            .split('/')
            .skip(3)
            .fold(String::new(), |acc, seg| format!("{acc}/{seg}"));
        Ok(file)
    }

    /// Polls [`Self::lock`] until the lock is stale or gone, at most `max`.
    /// `tick` sees each reading.
    pub fn wait_until_stale(
        &self,
        file: &FileRef,
        max: Duration,
        mut tick: impl FnMut(&Lock),
    ) -> Result<Lock, Error> {
        let mut waited = Duration::ZERO;
        loop {
            let lock = self.lock(file)?;
            tick(&lock);
            match lock.state() {
                LockState::Live { remaining } if waited < max => {
                    // Check again when it would turn stale, or sooner.
                    let step = remaining
                        .saturating_sub(STALE_BELOW)
                        .clamp(Duration::from_secs(15), Duration::from_secs(60))
                        .min(max - waited);
                    (self.sleep)(step);
                    waited += step;
                }
                _ => return Ok(lock),
            }
        }
    }

    /// Saves `bytes` as the file's new content past a stale co-authoring
    /// lock. Refuses when the lock is live, the file is checked out or not
    /// locked at all, and checks that the save held.
    pub fn save_locked(
        &self,
        file: &FileRef,
        bytes: &[u8],
        opts: &SaveOptions,
    ) -> Result<Saved, Error> {
        let lock = self.lock(file)?;
        match lock.state() {
            LockState::Unlocked => return Err(Error::NotLocked),
            LockState::CheckedOut => {
                return Err(Error::CheckedOut(
                    lock.checked_out_to.clone().unwrap_or_default(),
                ));
            }
            LockState::Live { .. } => return Err(Error::InUse(Box::new(lock))),
            LockState::Stale { .. } => {}
        }
        let lock_id = lock.id.clone().unwrap_or_default();
        if fsshttpb::Guid::parse(&lock_id).is_none() {
            return Err(Error::ForeignLock(lock_id));
        }
        let etag = self.put_cell(file, bytes, &lock_id)?;
        self.verify(file, bytes, &etag, opts)?;
        Ok(Saved {
            etag,
            size: bytes.len(),
        })
    }

    /// Joins the co-authoring session of `lock_id`, writes the file with the
    /// lock bypassed, and leaves. Returns the new ETag.
    fn put_cell(&self, file: &FileRef, bytes: &[u8], lock_id: &str) -> Result<String, Error> {
        let client = fsshttpb::Guid::random().to_string_hyphenated();
        let lock = || {
            vec![
                ("ClientID", client.clone()),
                ("SchemaLockID", lock_id.to_owned()),
            ]
        };
        let mut join = lock();
        join.insert(0, ("CoauthRequestType", "JoinCoauthoring".into()));
        join.extend([
            ("Timeout", "60".into()),
            ("AllowFallbackToExclusive", "false".into()),
        ]);
        let mut cell = lock();
        cell.extend([
            ("Coalesce", "true".into()),
            ("CoauthVersioning", "true".into()),
            ("BypassLockID", lock_id.to_owned()),
        ]);
        let mut exit = lock();
        exit.insert(0, ("CoauthRequestType", "ExitCoauthoring".into()));
        let subs = [
            SubRequest {
                token: 1,
                kind: "Coauth",
                extra: String::new(),
                data: join,
                binary: None,
            },
            SubRequest {
                token: 2,
                kind: "Cell",
                extra: " DependsOn=\"1\" DependencyType=\"OnSuccess\"".into(),
                data: cell,
                binary: Some(fsshttpb::put_changes(bytes)),
            },
            SubRequest {
                token: 3,
                kind: "Coauth",
                extra: " DependsOn=\"2\" DependencyType=\"OnExecute\"".into(),
                data: exit,
                binary: None,
            },
        ];
        let replies = self.cell_storage(file, &subs)?;
        let get = |t: u32| replies.iter().find(|s| s.token == t);
        let join = get(1).ok_or_else(|| Error::Protocol("no reply to the join".into()))?;
        if !join.ok() {
            return Err(Error::Refused(format!(
                "joining the co-authoring session: {}",
                join.error_code
            )));
        }
        let put = get(2).ok_or_else(|| Error::Protocol("no reply to the save".into()))?;
        let detail = put
            .binary
            .as_deref()
            .map(fsshttpb::reply_errors)
            .transpose()
            .map_err(Error::Protocol)?
            .filter(|e| !e.is_empty());
        if !put.ok() || detail.is_some() {
            return Err(Error::Refused(match detail {
                Some(d) => format!("{} ({d})", put.error_code),
                None => put.error_code.clone(),
            }));
        }
        put.attr("Etag")
            .map(str::to_owned)
            .ok_or_else(|| Error::Protocol("the save's reply has no ETag".into()))
    }

    /// Runs sub-requests against the site's cell storage endpoint.
    pub fn cell_storage(
        &self,
        file: &FileRef,
        subs: &[SubRequest],
    ) -> Result<Vec<soap::SubResponse>, Error> {
        let (body, content_type) = soap::envelope(&file.absolute(), subs);
        let url = format!(
            "{}{}/_vti_bin/cellstorage.svc/CellStorageService",
            file.origin, file.web
        );
        let r = self.send(
            "POST",
            &url,
            &[
                ("Content-Type", content_type),
                ("SOAPAction", soap::SOAP_ACTION.into()),
            ],
            Some(&body),
        )?;
        if r.status != 200 {
            return Err(Error::Refused(format!(
                "{}: {}",
                r.status,
                String::from_utf8_lossy(&r.body)
                    .chars()
                    .take(200)
                    .collect::<String>()
            )));
        }
        soap::parse_reply(r.header("Content-Type").unwrap_or(""), &r.body).map_err(Error::Protocol)
    }

    /// Who has the file open in Office, from the co-authoring editors
    /// table: `(name, app, timeout as Unix seconds)`.
    pub fn editors(&self, file: &FileRef) -> Result<Vec<Editor>, Error> {
        let subs = [SubRequest {
            token: 1,
            kind: "Cell",
            extra: String::new(),
            data: vec![("PartitionID", EDITORS_PARTITION.into())],
            binary: Some(fsshttpb::query_changes()),
        }];
        let replies = self.cell_storage(file, &subs)?;
        let Some(bin) = replies.first().and_then(|r| r.binary.as_deref()) else {
            return Ok(Vec::new());
        };
        Ok(fsshttpb::object_data(bin)
            .iter()
            .find_map(|b| editors_xml(b))
            .map(|xml| parse_editors(&xml))
            .unwrap_or_default())
    }

    /// Reads the file back and checks the save held: the ETag the save
    /// returned is current now and still current after `verify_after`, and
    /// the content is what was sent (for Office packages, every part
    /// SharePoint doesn't rewrite on its own).
    fn verify(
        &self,
        file: &FileRef,
        bytes: &[u8],
        etag: &str,
        opts: &SaveOptions,
    ) -> Result<(), Error> {
        // `/$value` sends no ETag, so the version is read beside it: the
        // same before the download and after the pause means the download
        // was of the saved version and nothing wrote over it since.
        let check = |now: String| {
            if same_etag(&now, etag) {
                Ok(())
            } else {
                Err(Error::Overwritten {
                    saved: etag.to_owned(),
                    now,
                })
            }
        };
        check(self.etag(file)?)?;
        let r = self.send("GET", &file.api("/$value"), &[], None)?;
        if r.status != 200 {
            return Err(Error::Protocol(format!(
                "{} reading the file back",
                r.status
            )));
        }
        same_content(bytes, &r.body).map_err(Error::Mismatch)?;
        (self.sleep)(opts.verify_after);
        check(self.etag(file)?)
    }

    /// The file's current ETag.
    pub fn etag(&self, file: &FileRef) -> Result<String, Error> {
        let (v, _) = self.json(&file.api("?$select=ETag"))?;
        Ok(v["ETag"].as_str().unwrap_or("").to_owned())
    }
}

/// The co-authoring editors table's partition ([MS-FSSHTTP] 3.1.4.8).
const EDITORS_PARTITION: &str = "7808F4DD-2385-49d6-B7CE-37ACA5E43602";

/// One row of the editors table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editor {
    pub name: String,
    pub login: String,
    /// "Word Web", ...
    pub app: Option<String>,
    /// Unix seconds.
    pub timeout: i64,
}

fn editors_xml(blob: &[u8]) -> Option<String> {
    let looks = |s: &str| s.contains("<EditorsTable");
    let plain = String::from_utf8_lossy(blob);
    if looks(&plain) {
        return Some(plain.into_owned());
    }
    // Stored deflated after a small header.
    (0..blob.len().min(64)).find_map(|i| {
        let mut out = String::new();
        flate2::read::DeflateDecoder::new(&blob[i..])
            .read_to_string(&mut out)
            .ok()
            .filter(|_| looks(&out))
            .map(|_| out)
    })
}

fn parse_editors(xml: &str) -> Vec<Editor> {
    let xml = xml.trim_start_matches('\u{feff}');
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| n.has_tag_name("Editor"))
        .map(|e| {
            let text = |k: &str| {
                e.descendants()
                    .find(|n| n.has_tag_name(k))
                    .and_then(|n| n.text())
                    .unwrap_or("")
                    .to_owned()
            };
            let ticks: i64 = text("Timeout").parse().unwrap_or(0);
            let app = base64::Engine::decode(
                &base64::engine::general_purpose::STANDARD,
                text("SessionMetadata"),
            )
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| v["E"].as_str().map(str::to_owned));
            Editor {
                name: text("FriendlyName"),
                login: text("LoginName")
                    .rsplit('|')
                    .next()
                    .unwrap_or("")
                    .to_owned(),
                app,
                // .NET ticks (100 ns since 0001-01-01) to Unix seconds.
                timeout: ticks / 10_000_000 - 62_135_596_800,
            }
        })
        .collect()
}

fn lock_from(file: &serde_json::Value, props: &serde_json::Value, server_now: i64) -> Lock {
    let s = |v: &serde_json::Value| v.as_str().map(str::to_owned).filter(|s| !s.is_empty());
    let person = |u: &serde_json::Value| {
        let name = s(&u["Title"])?;
        Some(match s(&u["Email"]) {
            Some(mail) => format!("{name} <{mail}>"),
            None => name,
        })
    };
    // SP.CheckOutType: 0 online, 1 offline, 2 none.
    let checked_out = file["CheckOutType"].as_i64().is_some_and(|t| t != 2);
    Lock {
        id: s(&props["vti_x005f_sourcecontrollockid"]),
        expires: s(&props["vti_x005f_sourcecontrollockexpires"])
            .as_deref()
            .and_then(parse_iso),
        since: s(&props["vti_x005f_sourcecontroltimecheckedout"])
            .as_deref()
            .and_then(parse_iso),
        holder: person(&file["LockedByUser"]).or_else(|| {
            s(&props["vti_x005f_sourcecontrolcheckedoutby"])
                .map(|l| l.rsplit('|').next().unwrap_or(&l).to_owned())
        }),
        checked_out_to: checked_out
            .then(|| person(&file["CheckedOutByUser"]).unwrap_or_else(|| "another user".into())),
        server_now,
        etag: s(&file["ETag"]),
    }
}

/// ETags compare by their `{guid},version` core (quotes vary).
fn same_etag(a: &str, b: &str) -> bool {
    let core = |s: &str| s.trim().trim_matches('"').to_ascii_lowercase();
    !a.is_empty() && core(a) == core(b)
}

/// Parts of an Office package SharePoint rewrites when it stores a file
/// (properties it promotes, its own customXml items).
fn rewritten_by_server(name: &str) -> bool {
    name == "[Content_Types].xml"
        || name.ends_with(".rels")
        || name.starts_with("docProps/")
        || name.starts_with("customXml/")
        || name.starts_with("[trash]/")
        || name.starts_with("package/")
}

/// Checks the stored file against what was sent: byte for byte, or for
/// ZIP packages part by part, skipping what SharePoint rewrites.
fn same_content(sent: &[u8], stored: &[u8]) -> Result<(), String> {
    if sent == stored {
        return Ok(());
    }
    let open = |b: &[u8]| zip::ZipArchive::new(std::io::Cursor::new(b.to_vec())).ok();
    let (Some(mut a), Some(mut b)) = (open(sent), open(stored)) else {
        return Err(format!(
            "{} bytes were sent, {} came back, and they differ",
            sent.len(),
            stored.len()
        ));
    };
    for i in 0..a.len() {
        let mut part = a.by_index(i).map_err(|e| e.to_string())?;
        let name = part.name().map_err(|e| e.to_string())?.into_owned();
        if rewritten_by_server(&name) || part.is_dir() {
            continue;
        }
        let mut mine = Vec::new();
        part.read_to_end(&mut mine).map_err(|e| e.to_string())?;
        drop(part);
        let mut theirs = Vec::new();
        b.by_name(&name)
            .map_err(|_| format!("{name} is missing"))?
            .read_to_end(&mut theirs)
            .map_err(|e| e.to_string())?;
        if mine != theirs {
            return Err(format!("{name} differs"));
        }
    }
    Ok(())
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Days since 1970-01-01 of a civil date.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `2026-12-30T04:10:54` (UTC; a trailing `Z` or fraction is allowed).
fn parse_iso(s: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    if s.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    Some(
        days(n(0..4)?, n(5..7)?, n(8..10)?) * 86_400
            + n(11..13)? * 3600
            + n(14..16)? * 60
            + n(17..19)?,
    )
}

/// [`parse_iso`] for other modules (SharePoint's `TimeLastModified`).
pub(crate) fn parse_iso_utc(s: &str) -> Option<i64> {
    parse_iso(s)
}

/// `Wed, 30 Dec 2026 04:03:57 GMT`.
fn parse_http_date(s: &str) -> Option<i64> {
    let p: Vec<&str> = s.split_whitespace().collect();
    let [_, d, mon, y, t, ..] = p.as_slice() else {
        return None;
    };
    let m = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|x| x == mon)? as i64
        + 1;
    let t: Vec<i64> = t.split(':').filter_map(|x| x.parse().ok()).collect();
    let [h, mi, se] = t.as_slice() else {
        return None;
    };
    Some(days(y.parse().ok()?, m, d.parse().ok()?) * 86_400 + h * 3600 + mi * 60 + se)
}

/// `HH:MM` of a Unix time (UTC).
fn clock(t: i64) -> String {
    let s = t.rem_euclid(86_400);
    format!("{:02}:{:02}", s / 3600, (s % 3600) / 60)
}

/// A redirect to Microsoft 365's sign-in.
fn is_login(location: &str) -> bool {
    location.contains("login.microsoftonline")
        || location.contains("login.windows.net")
        || location.contains("/_forms/default.aspx")
        || location.contains("/_layouts/15/Authenticate")
}

pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests;
