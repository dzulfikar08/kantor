//! A SharePoint document library as a drive (see [`Client::sharepoint`]):
//! SharePoint REST for listing, opening and saving, and a save that hits
//! "423 locked for shared use" goes through cell storage when the lock is
//! stale (see [`crate::sharepoint`]).

use std::sync::Arc;

use serde_json::Value;

use crate::revisions::Revision;
use crate::sharepoint::rest::{Site, Stat};
use crate::sharepoint::{self, AuthSource, SaveOptions, SharePoint};
use crate::{Client, Entry, Error, Fetched, Precondition, Progress};

/// The library a [`Client`] works in.
pub(crate) struct SpDrive {
    sp: SharePoint,
    site: Site,
    /// The library (or a folder in it) that paths are relative to:
    /// server-relative, decoded, no trailing `/`.
    root: String,
}

/// A library's address: a plain path URL
/// (`https://t.sharepoint.com/sites/x/Shared%20Documents`) or a library
/// view (`…/Forms/AllItems.aspx?id=%2Fsites%2Fx%2FShared%20Documents%2F2026`).
/// Returns the site and the folder.
pub fn library_of(url: &str) -> Option<(Site, String)> {
    let url = url.trim();
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    let mut file = sharepoint::FileRef::from_url(base)?;
    let id = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("id="))
        .map(sharepoint::percent_decode)
        .filter(|id| id.starts_with('/'));
    if let Some(id) = id {
        file.path = id;
    } else if let Some(i) = file.path.find("/Forms/") {
        file.path.truncate(i);
    }
    let root = file.path.trim_end_matches('/').to_owned();
    let segs: Vec<&str> = root.trim_start_matches('/').split('/').collect();
    let site_only = segs.len() <= 2 && ["sites", "teams", "personal"].contains(&segs[0]);
    if root.len() <= file.web.len() || site_only || root.is_empty() {
        // A site, not a library in it.
        return None;
    }
    Some((
        Site {
            origin: file.origin,
            web: file.web,
        },
        root,
    ))
}

fn sp_err(e: sharepoint::Error) -> Error {
    use sharepoint::Error as E;
    match e {
        E::NotFound => Error::NotFound,
        E::Auth(s) => Error::Auth(s),
        E::NotSignedIn(_) | E::Browser(_) => Error::Auth(401),
        E::Network(m) => Error::Network(m),
        E::Http { status: 412, .. } => Error::Conflict,
        E::Http { status, message } => Error::Http {
            status,
            body: message,
        },
        // Lock refusals and checks name who and when: keep the text.
        e => Error::Http {
            status: 423,
            body: e.to_string(),
        },
    }
}

fn entry(v: &Value, is_dir: bool) -> Entry {
    let s = |k: &str| v[k].as_str().map(str::to_owned).filter(|s| !s.is_empty());
    Entry {
        href: s("ServerRelativeUrl").unwrap_or_default(),
        name: s("Name").unwrap_or_default(),
        is_dir,
        size: (!is_dir)
            .then(|| {
                v["Length"]
                    .as_str()
                    .and_then(|l| l.parse().ok())
                    .or_else(|| v["Length"].as_u64())
            })
            .flatten(),
        etag: s("ETag"),
        last_modified: s("TimeLastModified"),
        content_type: None,
        checksums: None,
    }
}

impl SpDrive {
    pub(crate) fn new(
        source: Arc<dyn AuthSource>,
        user_agent: String,
        site: Site,
        root: String,
    ) -> Self {
        SpDrive {
            sp: SharePoint::with_source(source, user_agent),
            site,
            root,
        }
    }

    fn path(&self, rel: &str) -> String {
        let rel = rel.trim_matches('/');
        if rel.is_empty() {
            self.root.clone()
        } else {
            format!("{}/{rel}", self.root)
        }
    }

    pub(crate) fn list(&self, dir: &str) -> Result<Vec<Entry>, Error> {
        let (folders, files) = self.sp.list(&self.site, &self.path(dir)).map_err(sp_err)?;
        let at_root = dir.trim_matches('/').is_empty();
        Ok(folders
            .iter()
            // The library's own view pages.
            .filter(|f| !(at_root && f["Name"].as_str() == Some("Forms")))
            .map(|f| entry(f, true))
            .chain(files.iter().map(|f| entry(f, false)))
            .collect())
    }

    pub(crate) fn stat(&self, path: &str) -> Result<Entry, Error> {
        match self.sp.stat(&self.site, &self.path(path)).map_err(sp_err)? {
            Stat::File(v) => Ok(entry(&v, false)),
            Stat::Folder(v) => Ok(entry(&v, true)),
            Stat::Missing => Err(Error::NotFound),
        }
    }

    pub(crate) fn get(&self, path: &str) -> Result<Fetched, Error> {
        let p = self.path(path);
        let etag = self
            .sp
            .file(&self.site, &p, "")
            .map_err(sp_err)?
            .ok_or(Error::NotFound)?["ETag"]
            .as_str()
            .map(str::to_owned);
        let bytes = self.sp.download(&self.site, &p).map_err(sp_err)?;
        Ok(Fetched { bytes, etag })
    }

    fn etag(&self, p: &str) -> Result<Option<String>, Error> {
        Ok(self
            .sp
            .file(&self.site, p, "")
            .map_err(sp_err)?
            .and_then(|v| v["ETag"].as_str().map(str::to_owned)))
    }

    pub(crate) fn put(
        &self,
        path: &str,
        bytes: &[u8],
        cond: Precondition,
        progress: Progress,
    ) -> Result<Option<String>, Error> {
        let p = self.path(path);
        let (folder, name) = p.rsplit_once('/').ok_or(Error::NotFound)?;
        let total = bytes.len() as u64;
        let mut sent = |n: u64| progress(n, total);
        let res = match cond {
            Precondition::IfNoneMatch => self
                .sp
                .upload(&self.site, folder, name, bytes, false, &mut sent)
                .map(|_| ())
                .map_err(|e| match e {
                    // "A file with the name … already exists."
                    sharepoint::Error::Http { message, .. }
                        if message.contains("already exists") =>
                    {
                        sharepoint::Error::Http {
                            status: 412,
                            message,
                        }
                    }
                    e => e,
                }),
            Precondition::IfMatch(want) => {
                // SharePoint ignores If-Match on a file's content (seen on
                // SharePoint Online, 2026-12-30), so the version is checked
                // right before the write, as for Google Drive.
                if self.etag(&p)?.as_deref() != Some(want) {
                    return Err(Error::Conflict);
                }
                self.sp
                    .upload(&self.site, folder, name, bytes, true, &mut sent)
                    .map(|_| ())
            }
            Precondition::Overwrite => self
                .sp
                .upload(&self.site, folder, name, bytes, true, &mut sent)
                .map(|_| ()),
        };
        match res {
            Ok(()) => self.etag(&p),
            Err(sharepoint::Error::Http { status: 423, .. }) => self.past_lock(&p, bytes, cond),
            Err(e) => Err(sp_err(e)),
        }
    }

    /// The file is open in Office somewhere: save through cell storage if
    /// that lock is stale, else say who has it open.
    fn past_lock(
        &self,
        p: &str,
        bytes: &[u8],
        cond: Precondition,
    ) -> Result<Option<String>, Error> {
        if matches!(cond, Precondition::IfNoneMatch) {
            return Err(Error::Conflict);
        }
        if let Precondition::IfMatch(want) = cond
            && self.etag(p)?.as_deref() != Some(want)
        {
            return Err(Error::Conflict);
        }
        let file = self.site.file(p);
        log::info!("{p}: saving past a stale Office lock");
        let saved = self
            .sp
            .save_locked(&file, bytes, &SaveOptions::default())
            .map_err(sp_err)?;
        Ok(Some(saved.etag))
    }

    pub(crate) fn mkdir(&self, path: &str) -> Result<(), Error> {
        self.sp
            .mkdir(&self.site, &self.path(path))
            .map(|_| ())
            .map_err(sp_err)
    }

    pub(crate) fn delete(&self, path: &str) -> Result<(), Error> {
        let p = self.path(path);
        let folder = match self.sp.stat(&self.site, &p).map_err(sp_err)? {
            Stat::Folder(_) => true,
            Stat::File(_) => false,
            Stat::Missing => return Err(Error::NotFound),
        };
        self.sp
            .recycle(&self.site, &p, folder)
            .map(|_| ())
            .map_err(sp_err)
    }

    pub(crate) fn revisions(&self, path: &str) -> Result<Vec<Revision>, Error> {
        let p = self.path(path);
        let file = self
            .sp
            .file(&self.site, &p, "ModifiedBy")
            .map_err(sp_err)?
            .ok_or(Error::NotFound)?;
        let time = |s: Option<&str>| {
            s.and_then(crate::sharepoint::parse_iso_utc)
                .map(|t| t as u64)
        };
        let mut out = vec![Revision {
            id: "current".into(),
            time: time(file["TimeLastModified"].as_str()),
            author: file["ModifiedBy"]["Title"].as_str().map(str::to_owned),
            size: file["Length"].as_str().and_then(|l| l.parse().ok()),
            current: false,
            keep_forever: false,
        }];
        for v in self.sp.versions(&self.site, &p).map_err(sp_err)? {
            out.push(Revision {
                id: v["ID"].as_u64().map(|i| i.to_string()).unwrap_or_default(),
                time: time(v["Created"].as_str()),
                author: v["CreatedBy"]["Title"].as_str().map(str::to_owned),
                size: v["Size"].as_u64(),
                current: false,
                keep_forever: false,
            });
        }
        Ok(crate::revisions::newest_first(out, true))
    }

    pub(crate) fn revision_content(&self, path: &str, id: &str) -> Result<Vec<u8>, Error> {
        let p = self.path(path);
        if id == "current" {
            return self.sp.download(&self.site, &p).map_err(sp_err);
        }
        self.sp.version_content(&self.site, &p, id).map_err(sp_err)
    }
}

impl Client {
    /// A client for a SharePoint document library (`library_url`, see
    /// [`library_of`]), signing in with `source` (e.g. a browser session,
    /// [`sharepoint::browser::BrowserSession`]). Paths are relative to the
    /// library.
    pub fn sharepoint(
        library_url: &str,
        source: Arc<dyn AuthSource>,
        user_agent: &str,
    ) -> Result<Client, Error> {
        let (site, root) = library_of(library_url).ok_or_else(|| {
            Error::Protocol(format!("not a SharePoint library address: {library_url}"))
        })?;
        let base = format!("{}{}/", site.origin, sharepoint::percent_encode(&root));
        let drive = SpDrive::new(source, user_agent.to_owned(), site, root);
        Ok(Client::with_backend(
            &base,
            crate::Auth::None,
            crate::Backend::SharePoint(Arc::new(drive)),
            "SharePoint",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_addresses() {
        let (site, root) =
            library_of("https://contoso.sharepoint.com/sites/presales/Shared%20Documents").unwrap();
        assert_eq!(site.origin, "https://contoso.sharepoint.com");
        assert_eq!(site.web, "/sites/presales");
        assert_eq!(root, "/sites/presales/Shared Documents");
        let (_, root) = library_of(
            "https://contoso.sharepoint.com/sites/presales/Shared%20Documents/Forms/AllItems.aspx?id=%2Fsites%2Fpresales%2FShared%20Documents%2F2026&viewid=x",
        )
        .unwrap();
        assert_eq!(root, "/sites/presales/Shared Documents/2026");
        let (_, root) = library_of(
            "https://contoso.sharepoint.com/sites/presales/Shared%20Documents/Forms/AllItems.aspx",
        )
        .unwrap();
        assert_eq!(root, "/sites/presales/Shared Documents");
        assert!(library_of("https://contoso.sharepoint.com/sites/presales").is_none());
        assert!(library_of("http://contoso.sharepoint.com/sites/presales/Docs").is_none());
    }

    #[test]
    fn entries() {
        let f = entry(
            &serde_json::json!({"Name": "a.docx", "Length": "957", "ETag": "\"{X},3\"",
                "ServerRelativeUrl": "/sites/p/Shared Documents/a.docx", "TimeLastModified": "2026-12-30T04:38:00Z"}),
            false,
        );
        assert_eq!(
            (f.name.as_str(), f.size, f.etag.as_deref()),
            ("a.docx", Some(957), Some("\"{X},3\""))
        );
        assert!(entry(&serde_json::json!({"Name": "2026"}), true).is_dir);
    }
}
