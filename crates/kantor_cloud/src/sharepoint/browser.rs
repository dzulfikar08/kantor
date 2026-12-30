//! Signing in to SharePoint with a browser's Microsoft 365 session.
//!
//! For tenants that don't let users consent to third-party apps (so no
//! OAuth sign-in for Kantor), the session the user already has in their
//! browser is the only way in. A Chromium-family browser with remote
//! debugging on (`chrome://inspect/#remote-debugging`, "Allow remote
//! debugging", which listens on `127.0.0.1`) hands out its cookies over the
//! DevTools protocol. They are only ever held in memory.
//!
//! When the session has expired, a background tab of Kantor's own loads
//! the site so the browser runs the Microsoft 365 sign-in redirects by
//! itself, then the cookies are read again and the tab is closed. The
//! user's own tabs are never touched and the browser is never closed.

use std::net::TcpStream;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::{Message, WebSocket, stream::MaybeTlsStream};

use super::{Auth, AuthSource, Error};

/// The DevTools address: a port, `host:port` or a URL (`ws://` is taken
/// as `http://`). Empty means the default, port 9223.
pub fn endpoint(spec: &str) -> String {
    let v = spec.trim().trim_end_matches('/');
    let v = if v.is_empty() { "9223" } else { v };
    if v.chars().all(|c| c.is_ascii_digit()) {
        format!("http://127.0.0.1:{v}")
    } else if v.contains("://") {
        v.replacen("ws://", "http://", 1)
    } else {
        format!("http://{v}")
    }
}

/// A Microsoft 365 session borrowed from a browser, for one SharePoint
/// host.
pub struct BrowserSession {
    endpoint: String,
    origin: String,
    host: String,
    /// The site the renewal tab opens (any page on the host would do).
    site: String,
    state: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    cookie: Option<String>,
    user_agent: Option<String>,
}

impl BrowserSession {
    /// `endpoint` from [`endpoint`]; `site_url` is a SharePoint address on
    /// the host (`https://contoso.sharepoint.com/sites/presales`).
    pub fn new(endpoint: &str, site_url: &str) -> Result<BrowserSession, Error> {
        let rest = site_url
            .strip_prefix("https://")
            .ok_or_else(|| Error::Protocol(format!("not an https address: {site_url}")))?;
        let host = rest.split('/').next().unwrap_or_default().to_owned();
        Ok(BrowserSession {
            endpoint: endpoint.to_owned(),
            origin: format!("https://{host}"),
            host,
            site: site_url.trim_end_matches('/').to_owned(),
            state: Mutex::new(Held::default()),
        })
    }

    /// The browser's user agent (sent with every request, so SharePoint
    /// sees the same client the session belongs to).
    pub fn user_agent(&self) -> Result<String, Error> {
        if let Some(ua) = self.held().user_agent.clone() {
            return Ok(ua);
        }
        let (_, ua) = version(&self.endpoint)?;
        self.held().user_agent = Some(ua.clone());
        Ok(ua)
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reads the cookies; when there is no SharePoint session yet, lets the
    /// browser make one first.
    fn read(&self) -> Result<String, Error> {
        let (ws, ua) = version(&self.endpoint)?;
        self.held().user_agent = Some(ua);
        let mut cdp = Cdp::connect(&ws)?;
        let (cookie, fed) = cdp.cookies_for(&self.host)?;
        if fed {
            return Ok(cookie);
        }
        self.renew_with(&mut cdp)
    }

    fn renew_with(&self, cdp: &mut Cdp) -> Result<String, Error> {
        let url = format!("{}/_api/web/title", self.site);
        cdp.with_page(&url, &self.origin)?;
        let (cookie, fed) = cdp.cookies_for(&self.host)?;
        if !fed {
            return Err(not_signed_in(&self.origin));
        }
        Ok(cookie)
    }
}

impl AuthSource for BrowserSession {
    fn auth(&self) -> Result<Auth, Error> {
        if let Some(c) = self.held().cookie.clone() {
            return Ok(Auth::Cookies(c));
        }
        let c = self.read()?;
        self.held().cookie = Some(c.clone());
        Ok(Auth::Cookies(c))
    }

    fn renew(&self) -> Result<(), Error> {
        let (ws, _) = version(&self.endpoint)?;
        let mut cdp = Cdp::connect(&ws)?;
        let c = self.renew_with(&mut cdp)?;
        self.held().cookie = Some(c);
        Ok(())
    }
}

fn not_signed_in(origin: &str) -> Error {
    Error::NotSignedIn(origin.to_owned())
}

/// `(WebSocket address, user agent)` of the browser.
fn version(endpoint: &str) -> Result<(String, String), Error> {
    let fail = |e: String| Error::Browser(format!("{endpoint} ({e})"));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .proxy(None)
        .build()
        .into();
    let body = agent
        .get(&format!("{endpoint}/json/version"))
        .call()
        .map_err(|e| fail(e.to_string()))?
        .body_mut()
        .read_to_string()
        .map_err(|e| fail(e.to_string()))?;
    let v: Value = serde_json::from_str(&body).map_err(|e| fail(e.to_string()))?;
    let ws = v["webSocketDebuggerUrl"]
        .as_str()
        .ok_or_else(|| fail("no webSocketDebuggerUrl".into()))?
        .to_owned();
    let ua = v["User-Agent"].as_str().unwrap_or("Mozilla/5.0").to_owned();
    Ok((ws, ua))
}

/// A minimal DevTools protocol client.
struct Cdp {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    next: u64,
}

impl Cdp {
    fn connect(ws_url: &str) -> Result<Cdp, Error> {
        let (ws, _) =
            tungstenite::connect(ws_url).map_err(|e| Error::Browser(format!("{ws_url}: {e}")))?;
        if let MaybeTlsStream::Plain(s) = ws.get_ref() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
        }
        Ok(Cdp { ws, next: 1 })
    }

    fn call(&mut self, session: Option<&str>, method: &str, params: Value) -> Result<Value, Error> {
        let id = self.next;
        self.next += 1;
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = json!(s);
        }
        let fail = |e: String| Error::Browser(format!("{method}: {e}"));
        self.ws
            .send(Message::text(msg.to_string()))
            .map_err(|e| fail(e.to_string()))?;
        loop {
            let text = match self.ws.read().map_err(|e| fail(e.to_string()))? {
                Message::Text(t) => t.to_string(),
                Message::Close(_) => return Err(fail("connection closed".into())),
                _ => continue,
            };
            let Ok(v) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if v["id"].as_u64() != Some(id) {
                continue; // events and other replies
            }
            if let Some(e) = v.get("error") {
                return Err(fail(e["message"].as_str().unwrap_or("error").to_owned()));
            }
            return Ok(v["result"].clone());
        }
    }

    /// The `Cookie` header for `host`, and whether it holds a `FedAuth`
    /// session cookie.
    fn cookies_for(&mut self, host: &str) -> Result<(String, bool), Error> {
        let r = self.call(None, "Storage.getCookies", json!({}))?;
        Ok(cookie_header(&r, host))
    }

    /// Opens a background tab of our own on `url`, waits until it has
    /// loaded on `origin` (past the sign-in redirects), and closes it.
    fn with_page(&mut self, url: &str, origin: &str) -> Result<(), Error> {
        let t = self.call(
            None,
            "Target.createTarget",
            json!({ "url": url, "background": true }),
        )?;
        let target = t["targetId"]
            .as_str()
            .ok_or_else(|| Error::Browser("no targetId".into()))?
            .to_owned();
        let out = self.wait_loaded(&target, origin);
        let _ = self.call(None, "Target.closeTarget", json!({ "targetId": target }));
        out
    }

    fn wait_loaded(&mut self, target: &str, origin: &str) -> Result<(), Error> {
        let a = self.call(
            None,
            "Target.attachToTarget",
            json!({ "targetId": target, "flatten": true }),
        )?;
        let session = a["sessionId"]
            .as_str()
            .ok_or_else(|| Error::Browser("no sessionId".into()))?
            .to_owned();
        let start = Instant::now();
        let mut last = String::new();
        loop {
            std::thread::sleep(Duration::from_millis(400));
            if let Ok(r) = self.call(
                Some(&session),
                "Runtime.evaluate",
                json!({ "expression": "location.href + ' ' + document.readyState", "returnByValue": true }),
            ) {
                last = r["result"]["value"].as_str().unwrap_or("").to_owned();
                let (href, state) = last.rsplit_once(' ').unwrap_or((&last, ""));
                let on_site = href.starts_with(origin)
                    && !href.contains("/_forms/")
                    && !href.contains("/_layouts/15/Authenticate");
                if on_site && state == "complete" {
                    return Ok(());
                }
            }
            if start.elapsed() > Duration::from_secs(30) {
                let href = last.rsplit_once(' ').map(|x| x.0).unwrap_or(&last);
                let host = href.split('/').nth(2).unwrap_or(href);
                return Err(
                    if host.contains("login.")
                        || host.contains("microsoftonline")
                        || host.contains("live.com")
                    {
                        not_signed_in(origin)
                    } else {
                        Error::Browser(format!("timed out loading {origin} (stuck on {host})"))
                    },
                );
            }
        }
    }
}

/// The `Cookie` header for `host` out of a `Storage.getCookies` reply.
fn cookie_header(reply: &Value, host: &str) -> (String, bool) {
    let mut parts = Vec::new();
    let mut fed = false;
    for c in reply["cookies"].as_array().into_iter().flatten() {
        let domain = c["domain"].as_str().unwrap_or("").trim_start_matches('.');
        if domain.is_empty() || !(host == domain || host.ends_with(&format!(".{domain}"))) {
            continue;
        }
        let (Some(name), Some(value)) = (c["name"].as_str(), c["value"].as_str()) else {
            continue;
        };
        fed |= name == "FedAuth";
        parts.push(format!("{name}={value}"));
    }
    (parts.join("; "), fed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints() {
        assert_eq!(endpoint(""), "http://127.0.0.1:9223");
        assert_eq!(endpoint("9222"), "http://127.0.0.1:9222");
        assert_eq!(endpoint("localhost:9333/"), "http://localhost:9333");
        assert_eq!(endpoint("ws://127.0.0.1:9223"), "http://127.0.0.1:9223");
    }

    #[test]
    fn cookies_for_the_host_only() {
        let reply = json!({"cookies": [
            {"domain": "contoso.sharepoint.com", "name": "FedAuth", "value": "a"},
            {"domain": ".sharepoint.com", "name": "rtFa", "value": "b"},
            {"domain": "contoso-my.sharepoint.com", "name": "FedAuth", "value": "other"},
            {"domain": "example.com", "name": "x", "value": "y"},
        ]});
        assert_eq!(
            cookie_header(&reply, "contoso.sharepoint.com"),
            ("FedAuth=a; rtFa=b".into(), true)
        );
        assert_eq!(
            cookie_header(&reply, "fabrikam.sharepoint.com"),
            ("rtFa=b".into(), false)
        );
    }
}
