//! The SOAP half of cell storage ([MS-FSSHTTP]): request envelopes sent as
//! MTOM, and the sub-responses read back out of the reply.

use super::fsshttpb::Guid;

pub const SOAP_ACTION: &str =
    "\"http://schemas.microsoft.com/sharepoint/soap/ICellStorages/ExecuteCellStorageRequest\"";

/// One `<SubRequest>`; `binary` goes in an MTOM part of its own.
pub struct SubRequest {
    pub token: u32,
    /// `Cell`, `Coauth`, ...
    pub kind: &'static str,
    /// Extra attributes of `<SubRequest>` (`DependsOn`, ...).
    pub extra: String,
    /// Attributes of `<SubRequestData>`.
    pub data: Vec<(&'static str, String)>,
    pub binary: Option<Vec<u8>>,
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The HTTP body and its `Content-Type`. SharePoint Online reads the body
/// as a MIME message whose headers it starts itself from the HTTP
/// `Content-Type`, so the body opens with the blank line that ends them,
/// and the boundary must not contain a colon.
pub fn envelope(url: &str, subs: &[SubRequest]) -> (Vec<u8>, String) {
    let boundary = format!(
        "kantor_{}",
        Guid::random().to_string_hyphenated().replace('-', "")
    );
    let mut xml = format!(
        "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>\
         <RequestVersion Version=\"2\" MinorVersion=\"2\" xmlns=\"http://schemas.microsoft.com/sharepoint/soap/\"/>\
         <RequestCollection CorrelationId=\"{}\" xmlns=\"http://schemas.microsoft.com/sharepoint/soap/\">\
         <Request Url=\"{}\" RequestToken=\"1\">",
        Guid::random().to_string_hyphenated(),
        xml_escape(url)
    );
    let mut parts: Vec<&[u8]> = Vec::new();
    for s in subs {
        xml.push_str(&format!(
            "<SubRequest Type=\"{}\" SubRequestToken=\"{}\"{}><SubRequestData",
            s.kind, s.token, s.extra
        ));
        for (k, v) in &s.data {
            xml.push_str(&format!(" {k}=\"{}\"", xml_escape(v)));
        }
        match &s.binary {
            Some(b) => {
                xml.push_str(&format!(
                    " BinaryDataSize=\"{}\"><xop:Include href=\"cid:part{}@kantor\" \
                     xmlns:xop=\"http://www.w3.org/2004/08/xop/include\"/></SubRequestData>",
                    b.len(),
                    parts.len()
                ));
                parts.push(b);
            }
            None => xml.push_str("/>"),
        }
        xml.push_str("</SubRequest>");
    }
    xml.push_str("</Request></RequestCollection></s:Body></s:Envelope>");

    let mut body = format!(
        "\r\n--{boundary}\r\nContent-ID: <root@kantor>\r\nContent-Transfer-Encoding: 8bit\r\n\
         Content-Type: application/xop+xml;charset=utf-8;type=\"text/xml; charset=utf-8\"\r\n\r\n{xml}\r\n"
    )
    .into_bytes();
    for (i, p) in parts.iter().enumerate() {
        body.extend(
            format!(
                "--{boundary}\r\nContent-ID: <part{i}@kantor>\r\nContent-Transfer-Encoding: binary\r\n\
                 Content-Type: application/octet-stream\r\n\r\n"
            )
            .bytes(),
        );
        body.extend_from_slice(p);
        body.extend_from_slice(b"\r\n");
    }
    body.extend(format!("--{boundary}--\r\n").bytes());
    let content_type = format!(
        "multipart/related; type=\"application/xop+xml\"; boundary=\"{boundary}\"; \
         start=\"<root@kantor>\"; start-info=\"text/xml; charset=utf-8\""
    );
    (body, content_type)
}

/// One `<SubResponse>` of a reply.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SubResponse {
    pub token: u32,
    /// `Success`, `CellRequestFail`, `FileAlreadyLockedOnServer`, ...
    pub error_code: String,
    pub hresult: Option<i64>,
    /// Attributes of `<SubResponseData>` (`Etag`, `CoauthStatus`, ...).
    pub data: Vec<(String, String)>,
    /// The binary FSSHTTPB reply of a Cell sub-request.
    pub binary: Option<Vec<u8>>,
}

impl SubResponse {
    pub fn ok(&self) -> bool {
        self.error_code == "Success"
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.data
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// Splits an MTOM reply into its XML and its binary parts (by
/// Content-ID); a plain XML reply is all XML.
fn split_mtom<'a>(content_type: &str, body: &'a [u8]) -> (String, Vec<(String, &'a [u8])>) {
    let Some(boundary) = content_type
        .split(';')
        .map(str::trim)
        .find_map(|p| p.strip_prefix("boundary="))
        .map(|b| b.trim_matches('"').to_owned())
    else {
        return (String::from_utf8_lossy(body).into_owned(), Vec::new());
    };
    let sep = format!("--{boundary}");
    let sep = sep.as_bytes();
    let find = |from: usize| -> Option<usize> {
        body.get(from..)?
            .windows(sep.len())
            .position(|w| w == sep)
            .map(|p| p + from)
    };
    let mut xml = String::new();
    let mut parts = Vec::new();
    let mut at = find(0);
    while let Some(start) = at {
        let Some(next) = find(start + sep.len()) else {
            break;
        };
        let seg = &body[start + sep.len()..next];
        let seg = seg.strip_prefix(b"\r\n").unwrap_or(seg);
        let seg = seg.strip_suffix(b"\r\n").unwrap_or(seg);
        if let Some(h) = seg.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&seg[..h]).to_ascii_lowercase();
            let data = &seg[h + 4..];
            if head.contains("application/xop+xml") {
                xml = String::from_utf8_lossy(data).into_owned();
            } else if let Some(id) = head
                .lines()
                .find_map(|l| l.strip_prefix("content-id:"))
                .map(|v| {
                    v.trim()
                        .trim_start_matches('<')
                        .trim_end_matches('>')
                        .to_owned()
                })
            {
                parts.push((id, data));
            }
        }
        at = Some(next);
    }
    (xml, parts)
}

/// Reads the sub-responses of a cell storage reply.
pub fn parse_reply(content_type: &str, body: &[u8]) -> Result<Vec<SubResponse>, String> {
    let (xml, parts) = split_mtom(content_type, body);
    let doc = roxmltree::Document::parse(&xml)
        .map_err(|e| format!("the cell storage reply isn't XML: {e}"))?;
    if let Some(fault) = doc.descendants().find(|n| n.has_tag_name("faultstring")) {
        return Err(format!(
            "cell storage fault: {}",
            fault.text().unwrap_or("")
        ));
    }
    if let Some(r) = doc.descendants().find(|n| n.has_tag_name("Response"))
        && let Some(code) = r.attribute("ErrorCode")
        && code != "Success"
    {
        return Err(format!("cell storage refused the request: {code}"));
    }
    let mut out = Vec::new();
    for s in doc.descendants().filter(|n| n.has_tag_name("SubResponse")) {
        let mut sub = SubResponse {
            token: s
                .attribute("SubRequestToken")
                .and_then(|t| t.parse().ok())
                .unwrap_or(0),
            error_code: s.attribute("ErrorCode").unwrap_or("").to_owned(),
            hresult: s.attribute("HResult").and_then(|h| h.parse().ok()),
            ..Default::default()
        };
        if let Some(d) = s.children().find(|n| n.has_tag_name("SubResponseData")) {
            sub.data = d
                .attributes()
                .map(|a| (a.name().to_owned(), a.value().to_owned()))
                .collect();
            if let Some(inc) = d.children().find(|n| n.has_tag_name("Include")) {
                let href = inc.attribute("href").unwrap_or("");
                let id = percent_decode(href.trim_start_matches("cid:")).to_ascii_lowercase();
                sub.binary = parts
                    .iter()
                    .find(|(pid, _)| *pid == id)
                    .map(|(_, d)| d.to_vec());
            } else if let Some(text) = d.text().map(str::trim).filter(|t| !t.is_empty()) {
                sub.binary =
                    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, text).ok();
            }
        }
        out.push(sub);
    }
    out.sort_by_key(|s| s.token);
    Ok(out)
}

fn percent_decode(s: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_starts_with_a_blank_line_and_carries_parts() {
        let (body, ct) = envelope(
            "https://x.sharepoint.com/sites/a/Shared Documents/a&b.docx",
            &[
                SubRequest {
                    token: 1,
                    kind: "Coauth",
                    extra: String::new(),
                    data: vec![("CoauthRequestType", "GetCoauthoringStatus".into())],
                    binary: None,
                },
                SubRequest {
                    token: 2,
                    kind: "Cell",
                    extra: " DependsOn=\"1\" DependencyType=\"OnSuccess\"".into(),
                    data: vec![],
                    binary: Some(vec![1, 2, 3]),
                },
            ],
        );
        assert!(body.starts_with(b"\r\n--kantor_"));
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("a&amp;b.docx"));
        assert!(text.contains("BinaryDataSize=\"3\"><xop:Include href=\"cid:part0@kantor\""));
        assert!(text.contains("\r\n\r\n\u{1}\u{2}\u{3}\r\n--kantor_"));
        assert!(
            ct.starts_with("multipart/related; type=\"application/xop+xml\"; boundary=\"kantor_")
        );
        assert!(
            !ct.split("boundary=")
                .nth(1)
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .contains(':')
        );
    }

    /// A reply recorded from SharePoint Online (2026-12-30), shortened.
    #[test]
    fn parses_an_mtom_reply() {
        let ct = "multipart/related; boundary=\"uuid:d5f7+id=1\"; type=\"application/xop+xml\"; start=\"<http://tempuri.org/0>\"; start-info=\"text/xml\"";
        let mut body = b"--uuid:d5f7+id=1\r\nContent-ID: <http://tempuri.org/0>\r\nContent-Transfer-Encoding: 8bit\r\nContent-Type: application/xop+xml;charset=utf-8;type=\"text/xml\"\r\n\r\n".to_vec();
        body.extend(br#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><ResponseVersion Version="2" MinorVersion="3" xmlns="http://schemas.microsoft.com/sharepoint/soap/"/><ResponseCollection WebUrl="https://t.sharepoint.com/sites/p" xmlns="http://schemas.microsoft.com/sharepoint/soap/"><Response Url="https://t.sharepoint.com/sites/p/Shared Documents/a.docx" RequestToken="1"><SubResponse SubRequestToken="2" ErrorCode="Success" HResult="0"><SubResponseData Etag="&quot;{6C64B004-4E86-48FC-AFA1-9E61702CC102},17&quot;"><xop:Include href="cid:http://tempuri.org/1/639341704269024888" xmlns:xop="http://www.w3.org/2004/08/xop/include"/></SubResponseData></SubResponse><SubResponse SubRequestToken="1" ErrorCode="Success" HResult="0"><SubResponseData LockType="SchemaLock" CoauthStatus="Coauthoring"/></SubResponse></Response></ResponseCollection></s:Body></s:Envelope>"#);
        body.extend(b"\r\n--uuid:d5f7+id=1\r\nContent-ID: <http://tempuri.org/1/639341704269024888>\r\nContent-Transfer-Encoding: binary\r\nContent-Type: application/octet-stream\r\n\r\n\x0d\x00\x0b\x00\r\n--uuid:d5f7+id=1--\r\n");
        let subs = parse_reply(ct, &body).unwrap();
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[0].token, 1);
        assert_eq!(subs[0].attr("LockType"), Some("SchemaLock"));
        assert!(subs[1].ok());
        assert_eq!(
            subs[1].attr("Etag"),
            Some("\"{6C64B004-4E86-48FC-AFA1-9E61702CC102},17\"")
        );
        assert_eq!(subs[1].binary.as_deref(), Some(&[0x0d, 0, 0x0b, 0][..]));
    }

    #[test]
    fn inline_base64_and_failures() {
        let xml = br#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body><ResponseCollection xmlns="http://schemas.microsoft.com/sharepoint/soap/"><Response ErrorCode="Success"><SubResponse SubRequestToken="2" ErrorCode="CellRequestFail" HResult="2147500037"><SubResponseData>AQID</SubResponseData></SubResponse></Response></ResponseCollection></s:Body></s:Envelope>"#;
        let subs = parse_reply("text/xml", xml).unwrap();
        assert!(!subs[0].ok());
        assert_eq!(subs[0].hresult, Some(2147500037));
        assert_eq!(subs[0].binary.as_deref(), Some(&[1, 2, 3][..]));
        assert!(parse_reply("text/xml", b"Error=Value=InvalidSerialization").is_err());
    }
}
