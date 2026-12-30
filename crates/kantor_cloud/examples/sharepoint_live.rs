//! Drives a SharePoint library the way Kantor's Save to Cloud does, signed
//! in with the browser's session (remote debugging on, port from
//! `KANTOR_SP_CDP`, default 9223). Only touches the folder given.
//!
//! ```sh
//! cargo run -p kantor_cloud --example sharepoint_live -- \
//!   "https://contoso.sharepoint.com/sites/team/Shared%20Documents" Kantor-test/coauth-test.docx new.docx
//! ```
//! Lists the file's folder, opens the file, saves `new.docx` over it with
//! the version it was opened at (If-Match; or the ETag given last, to see
//! a conflict), and opens it again.

use std::sync::Arc;

use kantor_cloud::sharepoint::browser::{BrowserSession, endpoint};
use kantor_cloud::{Client, Precondition};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (library, path, local, etag_override) = match args.as_slice() {
        [l, p, f] => (l, p, f, None),
        [l, p, f, e] => (l, p, f, Some(e.clone())),
        _ => anyhow::bail!(
            "usage: sharepoint_live <library url> <path in library> <local file> [etag to save against]"
        ),
    };
    let (site, _) = kantor_cloud::spdrive::library_of(library)
        .ok_or_else(|| anyhow::anyhow!("not a library"))?;
    let session = Arc::new(BrowserSession::new(
        &endpoint(&std::env::var("KANTOR_SP_CDP").unwrap_or_default()),
        &format!("{}{}", site.origin, site.web),
    )?);
    let ua = session.user_agent()?;
    let client = Client::sharepoint(library, session, &ua)?;
    let dir = path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    for e in client.list(dir)? {
        println!(
            "list   {}{} {:?} {:?}",
            e.name,
            if e.is_dir { "/" } else { "" },
            e.size,
            e.etag
        );
    }
    let opened = client.get(path)?;
    println!(
        "open   {} bytes, etag {:?}",
        opened.bytes.len(),
        opened.etag
    );
    let bytes = std::fs::read(local)?;
    let t = std::time::Instant::now();
    let want = etag_override.or(opened.etag.clone()).unwrap_or_default();
    let etag = client.put(path, &bytes, Precondition::IfMatch(&want), None);
    println!("save   {:?} in {:.1}s", etag, t.elapsed().as_secs_f32());
    let again = client.get(path)?;
    println!("reopen {} bytes, etag {:?}", again.bytes.len(), again.etag);
    for r in client.revisions(path)?.iter().take(3) {
        println!(
            "rev    {} {:?} {:?} current={}",
            r.id, r.time, r.author, r.current
        );
    }
    Ok(())
}
