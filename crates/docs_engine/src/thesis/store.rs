//! The thesis profile a document follows, kept in a custom XML part
//! (`customXml/itemN.xml`, root `kantorThesis` in [`NS`]) holding the
//! profile's JSON. Word keeps custom XML parts it doesn't know and shows
//! nothing of them; an empty root means "no profile".

use std::sync::Arc;

use crate::cite_edit::{CT_CUSTOM_XML_PROPS, PartSink, REL_CUSTOM_XML, REL_CUSTOM_XML_PROPS};
use crate::document::Document;
use crate::xml;

use super::Profile;

/// The part's namespace.
pub const NS: &str = "urn:kantor:thesis:1";
/// The part's datastore id (the same in every file).
const ITEM_ID: &str = "{6B1F6A52-3C1D-4E0B-9A7E-544845534953}";

/// The part's XML for `profile` (`None`: an empty root).
pub fn part_xml(profile: Option<&Profile>) -> String {
    match profile {
        Some(p) => format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<kantorThesis xmlns=\"{NS}\">{}</kantorThesis>",
            xml::escape(&serde_json::to_string(p).unwrap_or_default())
        ),
        None => format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<kantorThesis xmlns=\"{NS}\"/>"
        ),
    }
}

/// The profile in a part's XML (`None` for another part, or an empty one).
pub fn parse_part(text: &str) -> Option<Profile> {
    if !text.contains(NS) {
        return None;
    }
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let root = doc.root_element();
    if root.tag_name().namespace() != Some(NS) || root.tag_name().name() != "kantorThesis" {
        return None;
    }
    let json: String = root.children().filter_map(|c| c.text()).collect();
    if json.trim().is_empty() {
        return None;
    }
    Profile::from_json(json.trim()).ok()
}

/// The thesis part in a package: its name and profile.
fn find_part(pkg: &crate::docx::Package) -> Option<(String, Option<Profile>)> {
    let mut names: Vec<&String> = pkg
        .part_names()
        .filter(|n| n.starts_with("customXml/item") && n.ends_with(".xml") && !n.contains("Props"))
        .collect();
    names.sort();
    names.into_iter().find_map(|n| {
        let x = pkg.part_text(n)?;
        x.contains(NS).then(|| (n.clone(), parse_part(&x)))
    })
}

impl Document {
    /// The thesis format profile this document follows, if it has one.
    pub fn thesis_profile(&self) -> Option<Arc<Profile>> {
        match &self.thesis {
            Some(p) => p.clone(),
            None => self
                .package
                .as_ref()
                .and_then(find_part)
                .and_then(|(_, p)| p)
                .map(Arc::new),
        }
    }

    /// Keep `profile` in the document (saved with it). Not an undo step on
    /// its own: Apply Thesis Format groups it with the rest.
    pub fn set_thesis_profile(&mut self, profile: Option<Profile>) {
        if self.thesis_profile().as_deref() == profile.as_ref() {
            return;
        }
        self.thesis = Some(profile.map(Arc::new));
        self.mark_modified();
    }

    /// [`Self::set_thesis_profile`] as one undo step.
    pub fn set_thesis_profile_step(&mut self, profile: Option<Profile>, sel: crate::Selection) {
        let g = self.group_begin(sel);
        if self.thesis_profile().as_deref() == profile.as_ref() {
            return;
        }
        self.thesis = Some(profile.map(Arc::new));
        self.group_end(g, sel);
    }
}

/// On save: the profile part when the document's profile was set in Kantor.
pub(crate) fn write_part(doc: &Document, pkg: &crate::docx::Package, out: PartSink) {
    let Some(want) = &doc.thesis else {
        return;
    };
    let found = find_part(pkg);
    if found.as_ref().map(|(_, p)| p.as_ref()) == Some(want.as_deref()) {
        return;
    }
    let bytes = part_xml(want.as_deref()).into_bytes();
    if let Some((name, _)) = found {
        out.replace.insert(name, bytes);
        return;
    }
    if want.is_none() {
        return;
    }
    let taken = |name: &str| pkg.has_part(name) || out.add.iter().any(|(n, _)| n == name);
    let n = (1..)
        .find(|n| !taken(&format!("customXml/item{n}.xml")))
        .unwrap_or(1);
    let name = format!("customXml/item{n}.xml");
    let props = format!("customXml/itemProps{n}.xml");
    out.add.push((name.clone(), bytes));
    out.add.push((
        props.clone(),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\r\n<ds:datastoreItem ds:itemID=\"{ITEM_ID}\" xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\"><ds:schemaRefs><ds:schemaRef ds:uri=\"{NS}\"/></ds:schemaRefs></ds:datastoreItem>"
        )
        .into_bytes(),
    ));
    out.add.push((
        format!("customXml/_rels/item{n}.xml.rels"),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"{REL_CUSTOM_XML_PROPS}\" Target=\"itemProps{n}.xml\"/></Relationships>"
        )
        .into_bytes(),
    ));
    out.overrides.push_str(&format!(
        "<Override PartName=\"/{props}\" ContentType=\"{CT_CUSTOM_XML_PROPS}\"/>"
    ));
    let ct = pkg.part_text("[Content_Types].xml").unwrap_or_default();
    if !ct.contains("Extension=\"xml\"") && !out.overrides.contains(&format!("/{name}\"")) {
        out.overrides.push_str(&format!(
            "<Override PartName=\"/{name}\" ContentType=\"application/xml\"/>"
        ));
    }
    let id = crate::docx::fresh_rel_id(pkg, "rIdKantorThesis");
    out.doc_rels.push_str(&format!(
        "<Relationship Id=\"{id}\" Type=\"{REL_CUSTOM_XML}\" Target=\"{}\"/>",
        xml::escape(&crate::docx::relative_to(&pkg.document_part, &name))
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_round_trip() {
        let p = Profile::tesis();
        let x = part_xml(Some(&p));
        assert_eq!(parse_part(&x), Some(p));
        assert_eq!(parse_part(&part_xml(None)), None);
        assert_eq!(parse_part("<other/>"), None);
    }
}
