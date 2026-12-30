//! SharePoint REST (`/_api`) for files and folders: what Kantor's
//! SharePoint drive and `kantor sharepoint` need. Paths are server-relative
//! and decoded (`/sites/presales/Shared Documents/2026`); `web` is the site
//! the call goes to (`/sites/presales`).

use serde_json::{Value, json};

use super::{Error, FileRef, SharePoint, percent_encode};

/// A site on a tenant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    /// `https://contoso.sharepoint.com`
    pub origin: String,
    /// `/sites/presales`, `""` for the root site.
    pub web: String,
}

impl Site {
    pub fn file(&self, path: &str) -> FileRef {
        FileRef {
            origin: self.origin.clone(),
            web: self.web.clone(),
            path: path.to_owned(),
        }
    }
}

/// A request body.
pub enum Body<'a> {
    None,
    Json(&'a Value),
    Bytes(&'a [u8]),
}

/// What a path is.
#[derive(Debug, Clone)]
pub enum Stat {
    File(Value),
    Folder(Value),
    Missing,
}

/// An OData string literal for an `@p` parameter (`'a%20b'`).
pub fn odata(s: &str) -> String {
    format!("'{}'", percent_encode(&s.replace('\'', "''")))
}

/// `value` of an OData collection reply.
pub fn values(v: Value) -> Vec<Value> {
    match v {
        Value::Object(mut m) => match m.remove("value") {
            Some(Value::Array(a)) => a,
            _ => Vec::new(),
        },
        Value::Array(a) => a,
        _ => Vec::new(),
    }
}

/// Files bigger than this go up in chunks (StartUpload/ContinueUpload/
/// FinishUpload).
pub const CHUNK: usize = 32 << 20;

impl SharePoint {
    /// A JSON call to `{origin}{web}/_api/{rest}`. Writes carry the site's
    /// form digest (renewed once if SharePoint says it expired).
    pub fn api(&self, method: &str, site: &Site, rest: &str, body: Body) -> Result<Value, Error> {
        let url = format!("{}{}/_api/{rest}", site.origin, site.web);
        let mut retried = false;
        loop {
            let mut headers: Vec<(&str, String)> =
                vec![("Accept", "application/json;odata=nometadata".into())];
            if method != "GET"
                && let Some(d) = self.digest(&site.origin, &site.web)?
            {
                headers.push(("X-RequestDigest", d));
            }
            let bytes;
            let payload = match &body {
                Body::None if method == "GET" => None,
                Body::None => Some(&[][..]),
                Body::Json(v) => {
                    headers.push(("Content-Type", "application/json;odata=nometadata".into()));
                    bytes = v.to_string().into_bytes();
                    Some(&bytes[..])
                }
                Body::Bytes(b) => Some(*b),
            };
            if let Some(p) = payload {
                headers.push(("Content-Length", p.len().to_string()));
            }
            let r = self.request(method, &url, &headers, payload)?;
            if (200..300).contains(&r.status) {
                let text = String::from_utf8_lossy(&r.body);
                return Ok(if text.trim().is_empty() {
                    Value::Null
                } else {
                    serde_json::from_str(&text).unwrap_or(Value::String(text.into_owned()))
                });
            }
            let message = error_message(&r.body);
            if r.status == 403 && message.contains("security validation") && !retried {
                self.forget_digest(&site.origin, &site.web);
                retried = true;
                continue;
            }
            return Err(match r.status {
                404 => Error::NotFound,
                423 => Error::Http {
                    status: 423,
                    message,
                },
                status => Error::Http { status, message },
            });
        }
    }

    pub fn get_json(&self, site: &Site, rest: &str) -> Result<Value, Error> {
        self.api("GET", site, rest, Body::None)
    }

    pub fn post_json(&self, site: &Site, rest: &str, body: Body) -> Result<Value, Error> {
        self.api("POST", site, rest, body)
    }

    /// The file at `path`, with `expand` (`Author,ModifiedBy`), or `None`.
    pub fn file(&self, site: &Site, path: &str, expand: &str) -> Result<Option<Value>, Error> {
        let mut rest = format!(
            "web/GetFileByServerRelativePath(decodedurl=@p)?@p={}",
            odata(path)
        );
        if !expand.is_empty() {
            rest.push_str("&$expand=");
            rest.push_str(expand);
        }
        exists(self.get_json(site, &rest))
    }

    pub fn folder(&self, site: &Site, path: &str) -> Result<Option<Value>, Error> {
        let rest = format!(
            "web/GetFolderByServerRelativePath(decodedurl=@p)?@p={}",
            odata(path)
        );
        exists(self.get_json(site, &rest))
    }

    pub fn stat(&self, site: &Site, path: &str) -> Result<Stat, Error> {
        if let Some(f) = self.file(site, path, "Author,ModifiedBy")? {
            return Ok(Stat::File(f));
        }
        if let Some(d) = self.folder(site, path)? {
            return Ok(Stat::Folder(d));
        }
        Ok(Stat::Missing)
    }

    /// `(folders, files)` in a folder.
    pub fn list(&self, site: &Site, path: &str) -> Result<(Vec<Value>, Vec<Value>), Error> {
        let p = odata(path);
        let folders = self.get_json(
            site,
            &format!("web/GetFolderByServerRelativePath(decodedurl=@p)/Folders?@p={p}"),
        )?;
        let files = self.get_json(
            site,
            &format!(
                "web/GetFolderByServerRelativePath(decodedurl=@p)/Files?@p={p}&$expand=ModifiedBy"
            ),
        )?;
        Ok((values(folders), values(files)))
    }

    pub fn file_by_id(&self, site: &Site, id: &str) -> Result<Value, Error> {
        self.get_json(
            site,
            &format!("web/GetFileById('{}')", id.replace('\'', "")),
        )
    }

    /// The file's bytes.
    pub fn download(&self, site: &Site, path: &str) -> Result<Vec<u8>, Error> {
        let url = format!(
            "{}{}/_api/web/GetFileByServerRelativePath(decodedurl=@p)/$value?@p={}",
            site.origin,
            site.web,
            odata(path)
        );
        let r = self.request("GET", &url, &[], None)?;
        match r.status {
            200 => Ok(r.body),
            404 => Err(Error::NotFound),
            status => Err(Error::Http {
                status,
                message: error_message(&r.body),
            }),
        }
    }

    /// Creates `path` (and missing parents).
    pub fn mkdir(&self, site: &Site, path: &str) -> Result<Value, Error> {
        self.post_json(
            site,
            &format!("web/Folders/AddUsingPath(decodedurl=@p)?@p={}", odata(path)),
            Body::None,
        )
    }

    /// Uploads `data` as `folder/name`. `overwrite: false` fails when the
    /// file exists. Big files go up in chunks; `progress` sees bytes sent.
    pub fn upload(
        &self,
        site: &Site,
        folder: &str,
        name: &str,
        data: &[u8],
        overwrite: bool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<Value, Error> {
        let add = |bytes: &[u8]| {
            self.post_json(
                site,
                &format!(
                    "web/GetFolderByServerRelativePath(decodedurl=@f)/Files/AddUsingPath(decodedurl=@n,overwrite={overwrite})?@f={}&@n={}",
                    odata(folder),
                    odata(name)
                ),
                Body::Bytes(bytes),
            )
        };
        if data.len() <= CHUNK {
            let v = add(data)?;
            progress(data.len() as u64);
            return Ok(v);
        }
        add(&[])?;
        let path = format!("{}/{name}", folder.trim_end_matches('/'));
        let base = "web/GetFileByServerRelativePath(decodedurl=@p)";
        let q = format!("@p={}", odata(&path));
        let id = super::fsshttpb::Guid::random().to_string_hyphenated();
        let mut offset = 0usize;
        let res = (|| -> Result<Value, Error> {
            let parts: Vec<&[u8]> = data.chunks(CHUNK).collect();
            let n = parts.len();
            for (i, part) in parts.into_iter().enumerate() {
                let op = match i {
                    0 => format!("StartUpload(uploadId=guid'{id}')"),
                    _ if i + 1 == n => {
                        format!("FinishUpload(uploadId=guid'{id}',fileOffset={offset})")
                    }
                    _ => format!("ContinueUpload(uploadId=guid'{id}',fileOffset={offset})"),
                };
                let v = self.post_json(site, &format!("{base}/{op}?{q}"), Body::Bytes(part))?;
                offset += part.len();
                progress(offset as u64);
                if i + 1 == n {
                    return Ok(v);
                }
            }
            unreachable!("data.len() > CHUNK gives at least two parts")
        })();
        if res.is_err() {
            let _ = self.post_json(
                site,
                &format!("{base}/CancelUpload(uploadId=guid'{id}')?{q}"),
                Body::None,
            );
        }
        res
    }

    /// Moves a file or folder to the site's recycle bin.
    pub fn recycle(&self, site: &Site, path: &str, folder: bool) -> Result<Value, Error> {
        let kind = if folder { "Folder" } else { "File" };
        self.post_json(
            site,
            &format!(
                "web/Get{kind}ByServerRelativePath(decodedurl=@p)/recycle()?@p={}",
                odata(path)
            ),
            Body::None,
        )
    }

    /// `op` is `Move` or `Copy`; `src` and `dst` are absolute, decoded
    /// addresses.
    pub fn move_copy(
        &self,
        site: &Site,
        op: &str,
        folder: bool,
        src: &str,
        dst: &str,
        overwrite: bool,
    ) -> Result<Value, Error> {
        let kind = if folder { "Folder" } else { "File" };
        let mut body = json!({
            "srcPath": { "DecodedUrl": src },
            "destPath": { "DecodedUrl": dst },
            "options": { "KeepBoth": false, "ResetAuthorAndCreatedOnCopy": false, "ShouldBypassSharedLocks": false }
        });
        if !folder {
            body["overwrite"] = json!(overwrite);
        }
        self.post_json(
            site,
            &format!("SP.MoveCopyUtil.{op}{kind}ByPath()"),
            Body::Json(&body),
        )
    }

    /// Earlier versions of a file (not the current one), oldest first.
    pub fn versions(&self, site: &Site, path: &str) -> Result<Vec<Value>, Error> {
        Ok(values(self.get_json(
            site,
            &format!(
                "web/GetFileByServerRelativePath(decodedurl=@p)/Versions?@p={}&$expand=CreatedBy",
                odata(path)
            ),
        )?))
    }

    /// An earlier version's bytes (`id` from [`Self::versions`]).
    pub fn version_content(&self, site: &Site, path: &str, id: &str) -> Result<Vec<u8>, Error> {
        let url = format!(
            "{}{}/_api/web/GetFileByServerRelativePath(decodedurl=@p)/Versions({})/$value?@p={}",
            site.origin,
            site.web,
            id.trim().parse::<u64>().map_err(|_| Error::NotFound)?,
            odata(path)
        );
        let r = self.request("GET", &url, &[], None)?;
        match r.status {
            200 => Ok(r.body),
            404 => Err(Error::NotFound),
            status => Err(Error::Http {
                status,
                message: error_message(&r.body),
            }),
        }
    }

    /// The signed-in user (`Title`, `Email`, `LoginName`).
    pub fn whoami(&self, site: &Site) -> Result<Value, Error> {
        self.get_json(site, "web/currentuser")
    }

    /// Search below `scope_url` (an absolute address): rows with
    /// `path`, `title`, `size`, `modified`, `author`.
    pub fn search(&self, site: &Site, scope_url: &str, query: &str) -> Result<Vec<Value>, Error> {
        let qt = format!("{query} path:\"{scope_url}\"");
        let v = self.get_json(
            site,
            &format!(
                "search/query?querytext={}&rowlimit=100&trimduplicates=false&selectproperties='Title,Path,Size,LastModifiedTime,Author,IsDocument'",
                odata(&qt)
            ),
        )?;
        let rows = v
            .pointer("/PrimaryQueryResult/RelevantResults/Table/Rows")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(rows
            .iter()
            .map(|r| {
                let cell = |k: &str| {
                    r["Cells"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|c| c["Key"].as_str() == Some(k))
                        .and_then(|c| c["Value"].as_str())
                        .unwrap_or("")
                        .to_owned()
                };
                json!({
                    "path": super::percent_decode(&cell("Path")),
                    "title": cell("Title"),
                    "size": cell("Size").parse::<u64>().unwrap_or(0),
                    "modified": cell("LastModifiedTime"),
                    "author": cell("Author"),
                })
            })
            .collect())
    }

    /// A plain GET of any address on the tenant (sharing links): status and
    /// `Location`.
    pub fn probe(&self, url: &str) -> Result<(u16, Option<String>), Error> {
        let r = self.request("GET", url, &[], None)?;
        Ok((r.status, r.header("Location").map(str::to_owned)))
    }
}

/// `None` for a missing item (404, or `Exists: false`).
fn exists(r: Result<Value, Error>) -> Result<Option<Value>, Error> {
    match r {
        Ok(v) if v["Exists"].as_bool() == Some(false) => Ok(None),
        Ok(v) => Ok(Some(v)),
        Err(Error::NotFound) => Ok(None),
        // "File Not Found." / folder lookups on a file path answer 400/500.
        Err(Error::Http { message, .. })
            if message.contains("Not Found")
                || message.contains("does not exist")
                || message.contains("-2147024894")
                || message.contains("-2130575338") =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// The message in a SharePoint error reply (`odata.error.message.value`).
pub fn error_message(body: &[u8]) -> String {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let m = v
        .pointer("/odata.error/message/value")
        .or_else(|| v.pointer("/error/message/value"))
        .or_else(|| v.pointer("/error/message"))
        .and_then(Value::as_str);
    match m {
        Some(m) => m.to_owned(),
        None => String::from_utf8_lossy(body)
            .chars()
            .take(300)
            .collect::<String>()
            .trim()
            .to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odata_literals() {
        assert_eq!(
            odata("/sites/a/Shared Documents/O'Neil.docx"),
            "'/sites/a/Shared%20Documents/O%27%27Neil.docx'"
        );
        assert_eq!(values(json!({"value": [1, 2]})), vec![json!(1), json!(2)]);
        assert!(values(json!({})).is_empty());
    }

    #[test]
    fn error_messages() {
        let body = br#"{"odata.error":{"code":"-2130575306, Microsoft.SharePoint.SPFileLockException","message":{"lang":"en-US","value":"The file is locked for shared use by ada@example.com [membership]."}}}"#;
        assert_eq!(
            error_message(body),
            "The file is locked for shared use by ada@example.com [membership]."
        );
        assert_eq!(error_message(b"plain"), "plain");
    }
}
