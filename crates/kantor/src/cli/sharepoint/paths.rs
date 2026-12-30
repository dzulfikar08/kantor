//! Turning what the user types (browser URLs, sharing links, aliases, site + path) into a SharePoint location.

use std::collections::BTreeMap;

/// A file or folder: `origin` (`https://tenant.sharepoint.com`), `site` (`/sites/x`, `/teams/x` or `""` for the root
/// site) and the decoded server-relative `path` (`/sites/x/Shared Documents/2026`, no trailing slash).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loc {
    pub origin: String,
    pub site: String,
    pub path: String,
}

/// What a URL turned into. Sharing links (`/:f:/s/...`) and `Doc.aspx?sourcedoc=` pages need a request to resolve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    Loc(Loc),
    /// A file known only by its UniqueId (Office web viewer URLs).
    ById {
        origin: String,
        site: String,
        id: String,
    },
    /// A sharing link to follow (its redirect leads to a path URL).
    Redirect(String),
}

impl Loc {
    pub fn site_url(&self) -> String {
        format!("{}{}", self.origin, self.site)
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or("")
    }

    /// Path below the site, e.g. `Shared Documents/2026` (`""` for the site itself).
    pub fn rel(&self) -> &str {
        self.path[self.site.len().min(self.path.len())..].trim_start_matches('/')
    }

    /// Number of path segments below the site: 1 = a library root.
    pub fn depth(&self) -> usize {
        self.rel().split('/').filter(|s| !s.is_empty()).count()
    }

    pub fn parent(&self) -> Loc {
        let p = match self.path.rfind('/') {
            Some(i) => self.path[..i].to_string(),
            None => String::new(),
        };
        Loc {
            origin: self.origin.clone(),
            site: self.site.clone(),
            path: p,
        }
    }

    /// Appends a relative path (`a/b`, `./c`, `..` allowed).
    pub fn join(&self, rel: &str) -> Loc {
        let mut segs: Vec<&str> = self.path.split('/').filter(|s| !s.is_empty()).collect();
        for s in rel.split('/') {
            match s {
                "" | "." => {}
                ".." => {
                    segs.pop();
                }
                s => segs.push(s),
            }
        }
        let path = if segs.is_empty() {
            String::new()
        } else {
            format!("/{}", segs.join("/"))
        };
        Loc {
            origin: self.origin.clone(),
            site: self.site.clone(),
            path,
        }
    }

    /// Browser URL of the item (percent-encoded path).
    pub fn url(&self) -> String {
        format!("{}{}", self.origin, encode_path(&self.path))
    }

    /// Absolute URL, not encoded (what `DecodedUrl` parameters take).
    pub fn decoded_url(&self) -> String {
        format!("{}{}", self.origin, self.path)
    }
}

pub fn is_url(s: &str) -> bool {
    s.starts_with("https://") || s.starts_with("http://")
}

/// Parses a SharePoint browser URL: a library view (`Forms/AllItems.aspx?id=...`), a plain path URL, a `/:x:/r/` link
/// or a sharing link / Office viewer URL (returned unresolved).
pub fn parse_url(u: &str) -> Result<Parsed, String> {
    let u = u.trim();
    let rest = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("http://"))
        .ok_or_else(|| format!("not a URL: {u}"))?;
    let cut = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..cut].to_ascii_lowercase();
    if host.is_empty() {
        return Err(format!("no host in {u}"));
    }
    let origin = format!("https://{host}");
    let tail = rest[cut..].split('#').next().unwrap_or("");
    let (raw_path, query) = tail.split_once('?').unwrap_or((tail, ""));
    let mut path = decode(raw_path, false);

    // `/:f:/r/sites/x/...` is a plain path behind a prefix; `/:f:/s/...`, `/:w:/g/...` etc. are opaque tokens.
    let b = path.as_bytes();
    if b.len() >= 5
        && b[0] == b'/'
        && b[1] == b':'
        && b[2].is_ascii_alphabetic()
        && b[3] == b':'
        && b[4] == b'/'
    {
        let after = &path[5..];
        if let Some(r) = after.strip_prefix("r/") {
            path = format!("/{r}");
        } else {
            return Ok(Parsed::Redirect(u.to_string()));
        }
    }

    let q = parse_query(query);
    let site = site_of(&path);
    let lower = path.to_ascii_lowercase();
    if lower.contains("/_layouts/") {
        if let Some(id) = q.get("sourcedoc") {
            let id = id.trim_matches(|c| c == '{' || c == '}').to_string();
            return Ok(Parsed::ById { origin, site, id });
        }
        if let Some(id) = q.get("id") {
            return Ok(Parsed::Loc(Loc {
                origin,
                site,
                path: clean(id),
            }));
        }
        return Err(format!(
            "unsupported SharePoint page URL (open the file or folder itself): {u}"
        ));
    }
    if let Some(id) = q.get("id").or_else(|| q.get("RootFolder")) {
        return Ok(Parsed::Loc(Loc {
            origin,
            site,
            path: clean(id),
        }));
    }
    // A library view without ?id= is the library root.
    if lower.ends_with(".aspx")
        && let Some(i) = lower.rfind("/forms/")
        && !lower[i + 7..].contains('/')
    {
        path.truncate(i);
    }
    Ok(Parsed::Loc(Loc {
        origin,
        site,
        path: clean(&path),
    }))
}

fn clean(p: &str) -> String {
    let t = p.trim_end_matches('/');
    if t.is_empty() {
        String::new()
    } else if t.starts_with('/') {
        t.to_string()
    } else {
        format!("/{t}")
    }
}

/// `/sites/x` or `/teams/x` at the start of a server-relative path, else `""` (root site).
pub fn site_of(path: &str) -> String {
    let mut it = path.split('/').filter(|s| !s.is_empty());
    match (it.next(), it.next()) {
        (Some(a), Some(b))
            if a.eq_ignore_ascii_case("sites") || a.eq_ignore_ascii_case("teams") =>
        {
            format!("/{a}/{b}")
        }
        _ => String::new(),
    }
}

fn parse_query(q: &str) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    for kv in q.split('&').filter(|s| !s.is_empty()) {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        m.entry(decode(k, true)).or_insert_with(|| decode(v, true));
    }
    m
}

/// Percent-decoding; `plus` also turns `+` into a space (query strings).
pub fn decode(s: &str, plus: bool) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push(h * 16 + l);
                    i += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' if plus => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

fn encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for &c in s.as_bytes() {
        if c.is_ascii_alphanumeric()
            || matches!(c, b'-' | b'.' | b'_' | b'~')
            || (keep_slash && c == b'/')
        {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

pub fn encode_path(s: &str) -> String {
    encode(s, true)
}

pub fn encode_component(s: &str) -> String {
    encode(s, false)
}

/// An OData string literal for a query-string parameter alias: `'...'`, quotes doubled, percent-encoded.
pub fn odata(s: &str) -> String {
    format!("'{}'", encode_component(&s.replace('\'', "''")))
}

/// Alias names: letters, digits, `-`, `_` (and not `http`/`https`).
pub fn valid_alias(name: &str) -> bool {
    !name.is_empty()
        && name != "http"
        && name != "https"
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Resolves a command-line argument: URL, `alias`, `alias:sub/path`, or (with `--site`) a path below the site or a
/// server-relative `/sites/...` path.
pub fn resolve(
    spec: &str,
    site: Option<&str>,
    aliases: &BTreeMap<String, String>,
) -> Result<Parsed, String> {
    if is_url(spec) {
        return parse_url(spec);
    }
    let (name, sub) = spec.split_once(':').unwrap_or((spec, ""));
    if valid_alias(name) {
        if let Some(url) = aliases.get(name) {
            return match parse_url(url)? {
                Parsed::Loc(base) => Ok(Parsed::Loc(base.join(sub))),
                _ => Err(format!(
                    "alias {name} must point at a folder URL, not a sharing link"
                )),
            };
        } else if spec.contains(':') && site.is_none() {
            return Err(format!(
                "unknown alias: {name} (see `kantor sharepoint alias ls`)"
            ));
        }
    }
    if let Some(site) = site {
        let base = match parse_url(site)? {
            Parsed::Loc(l) => l,
            _ => return Err("--site must be a site URL".into()),
        };
        let site_path = site_of(&base.path);
        let site_path = if site_path.is_empty() {
            base.path.clone()
        } else {
            site_path
        };
        let root = Loc {
            origin: base.origin,
            site: site_path.clone(),
            path: site_path,
        };
        return Ok(Parsed::Loc(if spec.starts_with('/') {
            Loc {
                path: clean(spec),
                ..root
            }
        } else {
            root.join(spec)
        }));
    }
    Err(format!(
        "not a SharePoint URL or alias: {spec} (give a URL, alias:path, or --site <url> with a path)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loc(p: Parsed) -> Loc {
        match p {
            Parsed::Loc(l) => l,
            other => panic!("expected Loc, got {other:?}"),
        }
    }

    const O: &str = "https://contoso.sharepoint.com";

    #[test]
    fn allitems_view_with_id() {
        let l = loc(parse_url("https://contoso.sharepoint.com/sites/presales/Shared%20Documents/Forms/AllItems.aspx?id=%2Fsites%2Fpresales%2FShared%20Documents%2F2026%2FClient%20A&viewid=abc-123").unwrap());
        assert_eq!(l.origin, O);
        assert_eq!(l.site, "/sites/presales");
        assert_eq!(l.path, "/sites/presales/Shared Documents/2026/Client A");
        assert_eq!(l.name(), "Client A");
        assert_eq!(l.rel(), "Shared Documents/2026/Client A");
        assert_eq!(l.depth(), 3);
    }

    #[test]
    fn plain_path_url() {
        let l = loc(parse_url(
            "https://CONTOSO.sharepoint.com/sites/presales/Shared%20Documents/2026/Client%20A/",
        )
        .unwrap());
        assert_eq!(l.origin, O);
        assert_eq!(l.path, "/sites/presales/Shared Documents/2026/Client A");
    }

    #[test]
    fn library_view_without_id_is_library_root() {
        let l = loc(parse_url(
            "https://contoso.sharepoint.com/sites/presales/Shared%20Documents/Forms/AllItems.aspx",
        )
        .unwrap());
        assert_eq!(l.path, "/sites/presales/Shared Documents");
        assert_eq!(l.depth(), 1);
    }

    #[test]
    fn r_style_link() {
        let l = loc(parse_url("https://contoso.sharepoint.com/:f:/r/sites/presales/Shared%20Documents/2026?csf=1&web=1&e=AbC123").unwrap());
        assert_eq!(l.site, "/sites/presales");
        assert_eq!(l.path, "/sites/presales/Shared Documents/2026");
        let l = loc(parse_url(
            "https://contoso.sharepoint.com/:x:/r/teams/ops/Docs/a%20b.xlsx?d=w123",
        )
        .unwrap());
        assert_eq!(l.site, "/teams/ops");
        assert_eq!(l.path, "/teams/ops/Docs/a b.xlsx");
    }

    #[test]
    fn sharing_token_needs_redirect() {
        let u = "https://contoso.sharepoint.com/:f:/s/presales/EnAbCdEf?e=xyz";
        assert_eq!(parse_url(u).unwrap(), Parsed::Redirect(u.into()));
    }

    #[test]
    fn office_viewer_url() {
        let p = parse_url("https://contoso.sharepoint.com/sites/presales/_layouts/15/Doc.aspx?sourcedoc=%7B1234ABCD-0000-1111-2222-333344445555%7D&file=Deck.pptx&action=edit").unwrap();
        assert_eq!(
            p,
            Parsed::ById {
                origin: O.into(),
                site: "/sites/presales".into(),
                id: "1234ABCD-0000-1111-2222-333344445555".into()
            }
        );
    }

    #[test]
    fn root_site() {
        let l = loc(parse_url("https://contoso.sharepoint.com/Shared%20Documents/x.txt").unwrap());
        assert_eq!(l.site, "");
        assert_eq!(l.path, "/Shared Documents/x.txt");
        assert_eq!(l.depth(), 2);
    }

    #[test]
    fn percent_and_plus() {
        assert_eq!(decode("a%20b+c%2B%", false), "a b+c+%");
        assert_eq!(decode("a+b", true), "a b");
        assert_eq!(decode("%E2%82%AC", false), "€");
        assert_eq!(decode("100%", false), "100%");
        assert_eq!(decode("%zz", false), "%zz");
    }

    #[test]
    fn encoding() {
        assert_eq!(
            encode_path("/sites/a/Shared Documents/b#1.txt"),
            "/sites/a/Shared%20Documents/b%231.txt"
        );
        assert_eq!(
            odata("/sites/a/O'Brien.docx"),
            "'%2Fsites%2Fa%2FO%27%27Brien.docx'"
        );
    }

    #[test]
    fn join_and_parent() {
        let base = Loc {
            origin: O.into(),
            site: "/sites/p".into(),
            path: "/sites/p/Shared Documents".into(),
        };
        assert_eq!(
            base.join("2026/./ClientA/").path,
            "/sites/p/Shared Documents/2026/ClientA"
        );
        assert_eq!(base.join("a/../b").path, "/sites/p/Shared Documents/b");
        assert_eq!(base.join("").path, base.path);
        assert_eq!(base.join("x").parent(), base);
    }

    #[test]
    fn aliases_and_site() {
        let mut a = BTreeMap::new();
        a.insert(
            "presales".to_string(),
            "https://contoso.sharepoint.com/sites/presales/Shared%20Documents/Forms/AllItems.aspx"
                .to_string(),
        );
        let l = loc(resolve("presales:2026/Client A", None, &a).unwrap());
        assert_eq!(l.path, "/sites/presales/Shared Documents/2026/Client A");
        assert_eq!(l.site, "/sites/presales");
        assert_eq!(
            loc(resolve("presales", None, &a).unwrap()).path,
            "/sites/presales/Shared Documents"
        );
        assert_eq!(
            loc(resolve("presales:", None, &a).unwrap()).path,
            "/sites/presales/Shared Documents"
        );
        assert!(resolve("nope:x", None, &a).is_err());
        assert!(resolve("just/a/path", None, &a).is_err());

        let site = Some("https://contoso.sharepoint.com/sites/presales");
        let l = loc(resolve("Shared Documents/2026", site, &a).unwrap());
        assert_eq!(l.site, "/sites/presales");
        assert_eq!(l.path, "/sites/presales/Shared Documents/2026");
        let l = loc(resolve("/sites/presales/Shared Documents/x.pdf", site, &a).unwrap());
        assert_eq!(l.path, "/sites/presales/Shared Documents/x.pdf");
        // A URL wins over an alias of the same name.
        assert!(matches!(
            resolve("https://x.sharepoint.com/sites/a/b", None, &a).unwrap(),
            Parsed::Loc(_)
        ));
    }

    #[test]
    fn alias_names() {
        assert!(valid_alias("presales"));
        assert!(valid_alias("ops_2026-a"));
        assert!(!valid_alias("https"));
        assert!(!valid_alias("a b"));
        assert!(!valid_alias(""));
    }
}
