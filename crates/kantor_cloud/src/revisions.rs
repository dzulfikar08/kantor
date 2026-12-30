//! Earlier versions of a file that the drive itself keeps: OneDrive's
//! versions (Graph `…/versions`), Google Drive's revisions
//! (`files/{id}/revisions`) and Nextcloud's versions
//! (`remote.php/dav/versions/{user}/versions/{fileid}`). Other WebDAV
//! servers answer [`Error::Unsupported`].
//!
//! Kantor lists them next to its own version history; a revision is
//! downloaded only when opened or compared.

use crate::{Backend, Client, Error};

/// One earlier version kept by the drive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Revision {
    /// The drive's id for it; pass it back to [`Client::revision_content`].
    pub id: String,
    /// When it was saved (seconds since 1970, UTC).
    pub time: Option<u64>,
    /// Who saved it (display name, else e-mail or account id).
    pub author: Option<String>,
    pub size: Option<u64>,
    /// It is the file as it is now (OneDrive and Google Drive list that
    /// one too).
    pub current: bool,
    /// Google Drive: kept until deleted ("Keep forever").
    pub keep_forever: bool,
}

/// `revs` newest first; with `current`, the newest is marked as the file
/// as it is now.
pub(crate) fn newest_first(mut revs: Vec<Revision>, current: bool) -> Vec<Revision> {
    // Stable: the server's order for equal times (or none).
    revs.sort_by_key(|r| std::cmp::Reverse(r.time));
    if current && let Some(first) = revs.first_mut() {
        first.current = true;
    }
    revs
}

impl Client {
    /// Whether this drive may keep earlier versions of files (WebDAV:
    /// only Nextcloud's layout, `…/remote.php/dav/files/{user}/`, and the
    /// server can still say no).
    pub fn has_revisions(&self) -> bool {
        match self.backend {
            Backend::Graph | Backend::Drive(_) | Backend::SharePoint(_) => true,
            Backend::Dav => nextcloud_versions_root(&self.base).is_some(),
        }
    }

    /// The earlier versions the drive keeps of the file at `path`, newest
    /// first. [`Error::Unsupported`] when the drive keeps none.
    pub fn revisions(&self, path: &str) -> Result<Vec<Revision>, Error> {
        match &self.backend {
            Backend::Graph => self.graph_revisions(path),
            Backend::Drive(d) => d.revisions(self, path),
            Backend::SharePoint(d) => d.revisions(path),
            Backend::Dav => self.dav_revisions(path),
        }
    }

    /// The content of revision `id` (from [`revisions`](Self::revisions))
    /// of the file at `path`.
    pub fn revision_content(&self, path: &str, id: &str) -> Result<Vec<u8>, Error> {
        match &self.backend {
            Backend::Graph => self.graph_revision_content(path, id),
            Backend::Drive(d) => d.revision_content(self, path, id),
            Backend::SharePoint(d) => d.revision_content(path, id),
            Backend::Dav => self.dav_revision_content(id),
        }
    }

    fn dav_revisions(&self, path: &str) -> Result<Vec<Revision>, Error> {
        let root = nextcloud_versions_root(&self.base).ok_or(Error::Unsupported)?;
        const FILEID: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:oc="http://owncloud.org/ns"><d:prop><oc:fileid/></d:prop></d:propfind>"#;
        let text = self.dav_propfind(&self.url(path), 0, FILEID)?;
        let id = crate::xml::parse_file_id(&text).ok_or(Error::Unsupported)?;
        const VERSIONS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:nc="http://nextcloud.org/ns"><d:prop><d:getcontentlength/><d:getlastmodified/><nc:version-author/></d:prop></d:propfind>"#;
        let url = format!("{root}{}/", crate::percent_encode(&id));
        let text = match self.dav_propfind(&url, 1, VERSIONS) {
            // No versions app, or not this server's layout.
            Err(
                Error::NotFound
                | Error::Http {
                    status: 405 | 501, ..
                },
            ) => {
                return Err(Error::Unsupported);
            }
            r => r?,
        };
        Ok(newest_first(crate::xml::parse_versions(&text)?, false))
    }

    /// Nextcloud: a version's id is its address (`/remote.php/dav/versions/…`).
    /// Always fetched from this server: the credentials go with it.
    fn dav_revision_content(&self, href: &str) -> Result<Vec<u8>, Error> {
        let url = format!("{}{}", host_of(&self.base), path_of(href));
        let r = self.send(self.request_url("GET", &url), &[])?;
        if r.status != 200 {
            return Err(r.error());
        }
        Ok(r.bytes)
    }

    fn dav_propfind(&self, url: &str, depth: u8, body: &str) -> Result<String, Error> {
        let req = self
            .request_url("PROPFIND", url)
            .header("depth", depth.to_string())
            .header("accept-encoding", "gzip")
            .header("content-type", "application/xml; charset=utf-8");
        let r = self.send(req, body.as_bytes())?;
        if r.status != 207 {
            return Err(r.error());
        }
        String::from_utf8(r.decoded()?)
            .map_err(|_| Error::Protocol("PROPFIND reply isn't UTF-8".into()))
    }
}

/// `https://drive.example/remote.php/dav/versions/alice/versions/` from the
/// files root `https://drive.example/remote.php/dav/files/alice/`.
pub(crate) fn nextcloud_versions_root(base: &str) -> Option<String> {
    let i = base.find("/dav/files/")?;
    let user = base[i + "/dav/files/".len()..].trim_end_matches('/');
    if user.is_empty() || user.contains('/') {
        return None;
    }
    Some(format!("{}/dav/versions/{user}/versions/", &base[..i]))
}

/// The path (and query) of a URL or of a path: `/a/b` of
/// `https://elsewhere/a/b`.
pub(crate) fn path_of(url: &str) -> &str {
    match url.find("://") {
        Some(i) => url[i + 3..].find('/').map_or("/", |j| &url[i + 3 + j..]),
        None => url,
    }
}

/// `https://host:port` of a URL.
pub(crate) fn host_of(url: &str) -> &str {
    let after = url.find("://").map_or(0, |i| i + 3);
    match url[after..].find('/') {
        Some(i) => &url[..after + i],
        None => url.trim_end_matches('/'),
    }
}

/// Seconds since 1970 (UTC) of an RFC 3339 time (`2026-11-27T01:02:03Z`,
/// `…03.123+07:00`: Graph, Drive) or an HTTP date
/// (`Fri, 27 Nov 2026 01:02:03 GMT`: WebDAV).
pub fn parse_time(s: &str) -> Option<u64> {
    let s = s.trim();
    if s.as_bytes().first()?.is_ascii_digit() {
        rfc3339(s)
    } else {
        http_date(s)
    }
}

fn rfc3339(s: &str) -> Option<u64> {
    let (date, rest) = s.split_once(['T', 't', ' '])?;
    let mut d = date.split('-');
    let y: i64 = d.next()?.parse().ok()?;
    let mo: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    // The time, then a zone: `Z`, `+hh:mm` or `-hh:mm`.
    let zone_at = rest.find(['Z', 'z', '+', '-']).unwrap_or(rest.len());
    let (time, zone) = rest.split_at(zone_at);
    let time = time.split('.').next()?;
    let mut t = time.split(':');
    let h: i64 = t.next()?.parse().ok()?;
    let mi: i64 = t.next()?.parse().ok()?;
    let sec: i64 = t.next().unwrap_or("0").parse().ok()?;
    let offset = match zone.as_bytes().first() {
        Some(b'+') | Some(b'-') => {
            let (zh, zm) = zone[1..].split_once(':').unwrap_or((&zone[1..], "0"));
            let o = zh.parse::<i64>().ok()? * 3600 + zm.parse::<i64>().ok()? * 60;
            if zone.starts_with('-') { -o } else { o }
        }
        _ => 0,
    };
    secs(y, mo, day, h, mi, sec, offset)
}

fn http_date(s: &str) -> Option<u64> {
    // `Fri, 27 Nov 2026 01:02:03 GMT`
    let s = s.split_once(',').map_or(s, |(_, r)| r);
    let mut p = s.split_whitespace();
    let day: u32 = p.next()?.parse().ok()?;
    let mon = p.next()?.to_ascii_lowercase();
    let mo = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|m| mon.starts_with(m))? as u32
        + 1;
    let y: i64 = p.next()?.parse().ok()?;
    let mut t = p.next()?.split(':');
    let h: i64 = t.next()?.parse().ok()?;
    let mi: i64 = t.next()?.parse().ok()?;
    let sec: i64 = t.next().unwrap_or("0").parse().ok()?;
    secs(y, mo, day, h, mi, sec, 0)
}

fn secs(y: i64, mo: u32, d: u32, h: i64, mi: i64, s: i64, offset: i64) -> Option<u64> {
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let days = days_from_civil(y, mo, d);
    let t = days * 86_400 + h * 3600 + mi * 60 + s - offset;
    u64::try_from(t).ok()
}

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-11-27T01:02:03Z"), Some(1_795_741_323));
        assert_eq!(parse_time("2026-11-27T01:02:03.000Z"), Some(1_795_741_323));
        assert_eq!(parse_time("2026-11-27T08:02:03+07:00"), Some(1_795_741_323));
        assert_eq!(
            parse_time("Fri, 27 Nov 2026 01:02:03 GMT"),
            Some(1_795_741_323)
        );
        assert_eq!(parse_time("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(parse_time("yesterday"), None);
        assert_eq!(parse_time(""), None);
    }

    #[test]
    fn nextcloud_roots() {
        assert_eq!(
            nextcloud_versions_root("https://d.example/remote.php/dav/files/alice/").as_deref(),
            Some("https://d.example/remote.php/dav/versions/alice/versions/")
        );
        assert_eq!(
            nextcloud_versions_root("https://d.example/nc/remote.php/dav/files/a%20b/").as_deref(),
            Some("https://d.example/nc/remote.php/dav/versions/a%20b/versions/")
        );
        assert_eq!(
            nextcloud_versions_root("https://d.example/remote.php/webdav/"),
            None
        );
        assert_eq!(
            host_of("http://127.0.0.1:8080/remote.php/dav/"),
            "http://127.0.0.1:8080"
        );
        assert_eq!(path_of("https://evil.example/a/b?c"), "/a/b?c");
        assert_eq!(path_of("https://evil.example"), "/");
        assert_eq!(path_of("/remote.php/x"), "/remote.php/x");
    }

    #[test]
    fn ordering() {
        let r = |id: &str, t| Revision {
            id: id.into(),
            time: Some(t),
            ..Default::default()
        };
        let out = newest_first(vec![r("a", 1), r("c", 3), r("b", 2)], true);
        let ids: Vec<_> = out.iter().map(|r| (r.id.as_str(), r.current)).collect();
        assert_eq!(ids, [("c", true), ("b", false), ("a", false)]);
    }
}
