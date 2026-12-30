//! The session `kantor sharepoint` works with: `kantor_cloud::sharepoint`
//! signed in with the browser's Microsoft 365 session (cookies over the
//! DevTools protocol, held in memory only), with the call shapes the
//! commands use (`site` is the server-relative site path).

use std::sync::Arc;

use kantor_cloud::sharepoint::browser::BrowserSession;
use kantor_cloud::sharepoint::rest::{Site, Stat as RStat};
use kantor_cloud::sharepoint::{self, AuthSource, SharePoint};
use serde_json::Value;

pub use kantor_cloud::sharepoint::rest::values;

#[derive(Debug)]
pub struct Error {
    pub status: Option<u16>,
    pub msg: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.status {
            Some(s) => write!(f, "{s}: {}", self.msg),
            None => write!(f, "{}", self.msg),
        }
    }
}

impl From<String> for Error {
    fn from(msg: String) -> Self {
        Error { status: None, msg }
    }
}

impl From<&str> for Error {
    fn from(msg: &str) -> Self {
        Error {
            status: None,
            msg: msg.into(),
        }
    }
}

impl From<sharepoint::Error> for Error {
    fn from(e: sharepoint::Error) -> Self {
        match e {
            sharepoint::Error::Http { status, message } => Error {
                status: Some(status),
                msg: message,
            },
            sharepoint::Error::NotFound => Error {
                status: Some(404),
                msg: "not found".into(),
            },
            e => Error {
                status: None,
                msg: e.to_string(),
            },
        }
    }
}

pub type R<T> = Result<T, Error>;

pub enum Stat {
    File(Value),
    Folder(Value),
    Missing,
}

/// A browser-signed-in session on one tenant.
pub struct Sp {
    pub origin: String,
    sp: SharePoint,
    session: Arc<BrowserSession>,
}

impl Sp {
    /// Reads the browser's cookies for the tenant at `origin`; if there is
    /// no SharePoint session yet, lets the browser make one in a tab of its
    /// own first.
    pub fn open(cdp: &str, origin: &str, site: &str) -> R<Sp> {
        let session = Arc::new(BrowserSession::new(cdp, &format!("{origin}{site}"))?);
        let ua = session.user_agent()?;
        // Sign-in problems show up now, not in the middle of a command.
        session.auth()?;
        if std::env::var("KANTOR_SP_REFRESH").is_ok_and(|v| v == "1") {
            session.renew()?;
        }
        Ok(Sp {
            origin: origin.to_owned(),
            sp: SharePoint::with_source(session.clone(), ua),
            session,
        })
    }

    fn site(&self, site: &str) -> Site {
        Site {
            origin: self.origin.clone(),
            web: site.to_owned(),
        }
    }

    /// The shared session, for the co-authoring lock calls.
    pub fn coauth(&self) -> &SharePoint {
        &self.sp
    }

    pub fn get_json(&mut self, site: &str, rest: &str) -> R<Value> {
        Ok(self.sp.get_json(&self.site(site), rest)?)
    }

    pub fn probe(&mut self, url: &str) -> R<(u16, Option<String>)> {
        Ok(self.sp.probe(url)?)
    }

    pub fn download(&mut self, site: &str, path: &str) -> R<Vec<u8>> {
        Ok(self.sp.download(&self.site(site), path)?)
    }

    pub fn file(&mut self, site: &str, path: &str, expand: &str) -> R<Option<Value>> {
        Ok(self.sp.file(&self.site(site), path, expand)?)
    }

    pub fn folder(&mut self, site: &str, path: &str) -> R<Option<Value>> {
        Ok(self.sp.folder(&self.site(site), path)?)
    }

    pub fn stat(&mut self, site: &str, path: &str) -> R<Stat> {
        Ok(match self.sp.stat(&self.site(site), path)? {
            RStat::File(v) => Stat::File(v),
            RStat::Folder(v) => Stat::Folder(v),
            RStat::Missing => Stat::Missing,
        })
    }

    pub fn list(&mut self, site: &str, path: &str) -> R<(Vec<Value>, Vec<Value>)> {
        Ok(self.sp.list(&self.site(site), path)?)
    }

    pub fn file_by_id(&mut self, site: &str, id: &str) -> R<Value> {
        Ok(self.sp.file_by_id(&self.site(site), id)?)
    }

    pub fn mkdir(&mut self, site: &str, path: &str) -> R<Value> {
        Ok(self.sp.mkdir(&self.site(site), path)?)
    }

    pub fn upload(
        &mut self,
        site: &str,
        folder: &str,
        name: &str,
        data: &[u8],
        overwrite: bool,
        progress: &mut dyn FnMut(u64),
    ) -> R<Value> {
        Ok(self
            .sp
            .upload(&self.site(site), folder, name, data, overwrite, progress)?)
    }

    pub fn recycle(&mut self, site: &str, path: &str, folder: bool) -> R<Value> {
        Ok(self.sp.recycle(&self.site(site), path, folder)?)
    }

    pub fn move_copy(
        &mut self,
        site: &str,
        op: &str,
        folder: bool,
        src: &str,
        dst: &str,
        overwrite: bool,
    ) -> R<Value> {
        Ok(self
            .sp
            .move_copy(&self.site(site), op, folder, src, dst, overwrite)?)
    }

    #[allow(dead_code)]
    pub fn session(&self) -> &BrowserSession {
        &self.session
    }
}
