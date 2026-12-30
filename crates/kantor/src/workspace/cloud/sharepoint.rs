//! SharePoint libraries signed in with the browser's Microsoft 365 session
//! (Cloud Accounts → SharePoint). For organisations that don't let users
//! allow apps to sign in: Kantor reads the session cookies of a
//! Chromium-family browser that has remote debugging on, over its DevTools
//! port on this computer, and keeps them in memory only. Nothing is stored
//! in the keychain. Saving a file someone left open in Word goes through
//! once that lock is stale (see `kantor_cloud::sharepoint`).

use std::sync::Arc;

use kantor_cloud::Client;
use kantor_cloud::session::Remote;
use kantor_cloud::sharepoint::browser::{self, BrowserSession};
use kantor_cloud::sharepoint::rest::Site;
use kantor_cloud::sharepoint::{AuthSource, SharePoint};
use kantor_cloud::spdrive::library_of;
use kantor_core::settings::CloudAccount;
use kantor_ui::i18n::tr;

/// The library's address as typed: `https://` added, spaces encoded.
pub fn normalise(url: &str) -> String {
    let url = url.trim();
    let url = if url.starts_with("https://") || url.starts_with("http://") {
        url.to_owned()
    } else {
        format!("https://{url}")
    };
    url.replace(' ', "%20")
}

fn not_a_library() -> String {
    tr(
        "That isn't the address of a SharePoint document library. Open the library in your browser and copy its address (for example https://contoso.sharepoint.com/sites/team/Shared Documents).",
        "Itu bukan alamat pustaka dokumen SharePoint. Buka pustakanya di browser dan salin alamatnya (misalnya https://contoso.sharepoint.com/sites/team/Shared Documents).",
    )
    .to_owned()
}

fn session(library: &str, browser_spec: &str) -> Result<(Arc<BrowserSession>, String), String> {
    let (site, _) = library_of(library).ok_or_else(not_a_library)?;
    let session = BrowserSession::new(
        &browser::endpoint(browser_spec),
        &format!("{}{}", site.origin, site.web),
    )
    .map_err(|e| e.to_string())?;
    let ua = session.user_agent().map_err(|e| e.to_string())?;
    Ok((Arc::new(session), ua))
}

/// A client for a SharePoint account (worker thread: it talks to the
/// browser).
pub fn remote(account: &CloudAccount) -> Result<Remote, String> {
    let (session, ua) = session(&account.server, &account.browser)?;
    let client = Client::sharepoint(&account.server, session, &ua).map_err(|e| e.to_string())?;
    Ok(Remote {
        client,
        account: account.id.clone(),
        owner: format!("{} (Kantor)", account.user),
    })
}

/// Checks `library` with the browser's session and makes the account
/// (worker thread).
pub fn connect(library: &str, browser_spec: &str) -> Result<CloudAccount, String> {
    let library = normalise(library);
    let (site, root) = library_of(&library).ok_or_else(not_a_library)?;
    let (session, ua) = session(&library, browser_spec)?;
    // Signed in? (Lets the browser make a session first if it has none.)
    session.auth().map_err(|e| e.to_string())?;
    let sp = SharePoint::with_source(session.clone(), ua.clone());
    let me = sp
        .whoami(&Site {
            origin: site.origin.clone(),
            web: site.web.clone(),
        })
        .map_err(|e| e.to_string())?;
    let email = me["Email"].as_str().unwrap_or_default().to_owned();
    let login = if email.is_empty() {
        me["LoginName"]
            .as_str()
            .unwrap_or_default()
            .rsplit('|')
            .next()
            .unwrap_or_default()
            .to_owned()
    } else {
        email
    };
    Client::sharepoint(&library, session, &ua)
        .and_then(|c| c.list(""))
        .map_err(|e| match e {
            kantor_cloud::Error::NotFound => not_a_library(),
            e => e.to_string(),
        })?;
    // Host, user and library: two libraries of one tenant are two accounts.
    let id = super::accounts::account_id(&site.origin, &format!("{login}{root}"));
    Ok(CloudAccount {
        id: format!("sharepoint-{id}"),
        server: library,
        user: login,
        name: me["Title"].as_str().unwrap_or_default().to_owned(),
        provider: "sharepoint".into(),
        auth: "browser".into(),
        browser: browser_spec.trim().to_owned(),
        ..CloudAccount::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against a real library with a signed-in browser (remote debugging
    /// on): `KANTOR_SP_LIVE=<library url> cargo test -p kantor sharepoint_live -- --ignored`.
    /// Read-only: connects, then lists the library through `remote_for`.
    #[std::prelude::v1::test]
    #[ignore]
    fn sharepoint_live() {
        let library = std::env::var("KANTOR_SP_LIVE").expect("KANTOR_SP_LIVE=<library url>");
        let account = connect(&library, "").unwrap();
        println!(
            "account {} ({}) id {}",
            account.label(),
            account.name,
            account.id
        );
        assert!(account.is_browser_session() && !account.is_oauth());
        let remote = super::super::remote_for(&account).unwrap();
        let entries = remote.client.list("").unwrap();
        println!(
            "{} entries, e.g. {:?}",
            entries.len(),
            entries.iter().take(3).map(|e| &e.name).collect::<Vec<_>>()
        );
        assert!(!entries.is_empty());
        assert!(entries.iter().all(|e| e.name != "Forms"));
    }

    #[std::prelude::v1::test]
    fn library_addresses_as_typed() {
        assert_eq!(
            normalise(" contoso.sharepoint.com/sites/team/Shared Documents "),
            "https://contoso.sharepoint.com/sites/team/Shared%20Documents"
        );
        assert!(
            library_of(&normalise(
                "contoso.sharepoint.com/sites/team/Shared Documents"
            ))
            .is_some()
        );
    }
}
