//! The statistics output of Sheets' Analyze menu (the Output tab: the
//! analyses run, with the data they ran on) stored in the workbook.
//!
//! Like the PLS-SEM models ([`crate::pls_models`]) it lives in one custom
//! XML part (`customXml/itemN.xml`), which Excel keeps when it saves and
//! otherwise ignores. The output is one JSON text written by `sheets_ui`'s
//! statistics module, so the part needs no schema of its own:
//!
//! ```xml
//! <statsOutput xmlns="https://kantor.paparanai.id/2026/stats">{"runs": [...]}</statsOutput>
//! ```

use roxmltree::Document;

/// The namespace of the output part's root element.
pub const NAMESPACE: &str = "https://kantor.paparanai.id/2026/stats";

/// The output part's XML for the output's JSON text.
pub fn to_xml(json: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<statsOutput xmlns=\"{NAMESPACE}\">{}</statsOutput>",
        crate::scripts::escape(json, false)
    )
}

/// Whether `xml` is an output part.
pub fn is_stats_part(xml: &str) -> bool {
    Document::parse(xml).is_ok_and(|d| {
        let root = d.root_element();
        root.tag_name().name() == "statsOutput" && root.tag_name().namespace() == Some(NAMESPACE)
    })
}

/// The JSON text of an output part; `None` when `xml` isn't one.
pub fn from_xml(xml: &str) -> Option<String> {
    let doc = Document::parse(xml).ok()?;
    let root = doc.root_element();
    if root.tag_name().name() != "statsOutput" || root.tag_name().namespace() != Some(NAMESPACE) {
        return None;
    }
    Some(
        root.children()
            .filter(|c| c.is_text())
            .filter_map(|c| c.text())
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let json = r#"{"runs":[{"title":"A & <B> \"c\""}],
"columns":[]}"#;
        let xml = to_xml(json);
        assert!(is_stats_part(&xml));
        assert!(!crate::pls_models::is_pls_part(&xml));
        assert!(!crate::scripts::is_scripts_part(&xml));
        assert_eq!(from_xml(&xml).as_deref(), Some(json));
        assert!(from_xml("<statsOutput/>").is_none());
        assert!(from_xml(&crate::pls_models::to_xml(&[])).is_none());
    }
}
