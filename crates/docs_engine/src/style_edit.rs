//! Style definitions changed in Kantor (Apply Thesis Format).
//!
//! Kantor reads only part of a style (see `docx::parse_styles`), so a
//! style is never written back from the model. An edit names the property
//! elements it sets or removes; it changes the model at once and, on save,
//! the same elements in the original `styles.xml`: everything else in the
//! style (latent styles, `w:uiPriority`, `w:link`, properties Kantor doesn't
//! model) stays byte for byte. Edits are kept against the file as first
//! opened, so undoing them after a save writes the original back.

use std::sync::Arc;

use crate::document::Document;
use crate::model::{Fonts, Indent, element_name};
use crate::style::{Style, StyleKind, StyleSheet};
use crate::xml::{PPR_ORDER, RPR_ORDER, escape, ordered};

/// [`StyleEdit::id`] of the document defaults (`w:docDefaults`).
pub const DEFAULTS: &str = "#defaults";

/// Child order of `w:style` (CT_Style).
const STYLE_ORDER: &[&str] = &[
    "name",
    "aliases",
    "basedOn",
    "next",
    "link",
    "autoRedefine",
    "hidden",
    "uiPriority",
    "semiHidden",
    "unhideWhenUsed",
    "qFormat",
    "locked",
    "personal",
    "personalCompose",
    "personalReply",
    "rsid",
    "pPr",
    "rPr",
    "tblPr",
    "trPr",
    "tcPr",
    "tblStylePr",
];

/// A change to one style's definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleEdit {
    /// The style id, or [`DEFAULTS`].
    pub id: String,
    /// Its name, for a style the document doesn't have yet.
    pub name: String,
    pub kind: StyleKind,
    /// `w:basedOn` and `w:next` of a new style.
    pub based_on: Option<String>,
    pub next: Option<String>,
    /// Paragraph and run property elements to set (`<w:jc w:val="center"/>`):
    /// each replaces the element of its name.
    pub ppr: Vec<String>,
    pub rpr: Vec<String>,
    /// Property elements to take out (local names).
    pub remove: Vec<String>,
}

impl StyleEdit {
    pub fn paragraph(id: &str, name: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: StyleKind::Paragraph,
            based_on: Some("Normal".into()),
            next: None,
            ppr: Vec::new(),
            rpr: Vec::new(),
            remove: Vec::new(),
        }
    }

    pub fn defaults() -> Self {
        Self {
            id: DEFAULTS.into(),
            name: String::new(),
            kind: StyleKind::Paragraph,
            based_on: None,
            next: None,
            ppr: Vec::new(),
            rpr: Vec::new(),
            remove: Vec::new(),
        }
    }

    pub fn p(mut self, xml: impl Into<String>) -> Self {
        self.ppr.push(xml.into());
        self
    }

    pub fn r(mut self, xml: impl Into<String>) -> Self {
        self.rpr.push(xml.into());
        self
    }

    pub fn without(mut self, name: &str) -> Self {
        self.remove.push(name.to_owned());
        self
    }

    /// `later` on top of this edit of the same style.
    fn merge(&mut self, later: &StyleEdit) {
        let put = |list: &mut Vec<String>, xml: &String| match list
            .iter()
            .position(|x| element_name(x) == element_name(xml))
        {
            Some(i) => list[i] = xml.clone(),
            None => list.push(xml.clone()),
        };
        for x in &later.ppr {
            put(&mut self.ppr, x);
        }
        for x in &later.rpr {
            put(&mut self.rpr, x);
        }
        for n in &later.remove {
            self.ppr.retain(|x| element_name(x) != n);
            self.rpr.retain(|x| element_name(x) != n);
            if !self.remove.contains(n) {
                self.remove.push(n.clone());
            }
        }
        let set: Vec<&str> = later
            .ppr
            .iter()
            .chain(&later.rpr)
            .map(|x| element_name(x))
            .collect();
        self.remove.retain(|n| !set.contains(&n.as_str()));
    }
}

/// Clear what the model holds of property element `name`.
fn reset_para(p: &mut crate::model::ParaProps, name: &str) {
    match name {
        "jc" => p.align = None,
        "spacing" => {
            p.before = None;
            p.after = None;
            p.line = None;
        }
        "ind" => p.indent = Indent::default(),
        "numPr" => p.num = None,
        "pageBreakBefore" => p.page_break_before = None,
        "contextualSpacing" => p.contextual = None,
        _ => {}
    }
    p.extras.remove(name);
}

fn reset_run(p: &mut crate::model::RunProps, name: &str) {
    match name {
        "rFonts" => p.fonts = Fonts::default(),
        "sz" => p.size = None,
        "b" => p.bold = None,
        "i" => p.italic = None,
        "u" => p.underline = None,
        "color" => p.color = None,
        "rStyle" => p.style = None,
        _ => {}
    }
    p.extras.remove(name);
}

/// Apply `e` to the style sheet (the model).
pub(crate) fn apply_to_sheet(sheet: &mut StyleSheet, e: &StyleEdit) {
    let (para, run) = if e.id == DEFAULTS {
        (&mut sheet.default_para, &mut sheet.default_run)
    } else {
        let i = match sheet.styles.iter().position(|s| s.id == e.id) {
            Some(i) => i,
            None => {
                sheet.styles.push(Style {
                    id: e.id.clone(),
                    name: e.name.clone(),
                    kind: e.kind,
                    based_on: e.based_on.clone(),
                    next: e.next.clone(),
                    ..Style::default()
                });
                sheet.styles.len() - 1
            }
        };
        let st = &mut sheet.styles[i];
        (&mut st.para, &mut st.run)
    };
    for n in &e.remove {
        reset_para(para, n);
        reset_run(run, n);
    }
    for x in &e.ppr {
        let name = element_name(x);
        let at = para.extras.0.iter().position(|y| element_name(y) == name);
        reset_para(para, name);
        let kept = !matches!(crate::docx::para_prop(x, para), crate::docx::Prop::Modelled);
        put_extra(&mut para.extras, at, kept.then_some(x.as_str()));
    }
    for x in &e.rpr {
        let name = element_name(x);
        let at = run.extras.0.iter().position(|y| element_name(y) == name);
        reset_run(run, name);
        let kept = !matches!(crate::docx::run_prop(x, run), crate::docx::Prop::Modelled);
        put_extra(&mut run.extras, at, kept.then_some(x.as_str()));
    }
}

/// Put `xml` back where its element was (`at`), else at the end; `None`
/// leaves it out.
fn put_extra(extras: &mut crate::model::Extras, at: Option<usize>, xml: Option<&str>) {
    let Some(xml) = xml else { return };
    match at {
        Some(i) if i <= extras.0.len() => extras.0.insert(i, xml.into()),
        _ => extras.push(xml),
    }
}

impl Document {
    /// Change a style's definition (not an undo step of its own: callers
    /// group it, see `Document::group_begin`).
    pub(crate) fn edit_style(&mut self, e: StyleEdit) {
        apply_to_sheet(&mut self.styles, &e);
        for st in &mut self.stories {
            st.doc.styles = self.styles.clone();
        }
        let mut list = (*self.style_edits).clone();
        match list.iter_mut().find(|x| x.id == e.id) {
            Some(x) => x.merge(&e),
            None => list.push(e),
        }
        if *self.style_edits != list {
            self.style_edits = Arc::new(list);
        }
        self.styles_touched = true;
    }

    /// The id of the style named `name` (Word's English names, as in the
    /// file even when Word shows them translated), else `id`.
    pub fn style_id_named(&self, name: &str, id: &str) -> String {
        let want = name.to_ascii_lowercase();
        self.styles
            .styles
            .iter()
            .find(|s| s.name.to_ascii_lowercase() == want)
            .or_else(|| self.styles.get(id))
            .map_or_else(|| id.to_owned(), |s| s.id.clone())
    }

    /// The edits made to style definitions.
    pub fn style_edits(&self) -> &[StyleEdit] {
        &self.style_edits
    }
}

// ── styles.xml ────────────────────────────────────────────────────────────

/// Top-level elements of an XML fragment: byte ranges.
fn children(inner: &str) -> Vec<std::ops::Range<usize>> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(inner);
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    loop {
        let before = r.buffer_position() as usize;
        let ev = match r.read_event() {
            Ok(e) => e,
            Err(_) => break,
        };
        let after = r.buffer_position() as usize;
        match ev {
            Event::Start(_) => {
                if depth == 0 {
                    start = before;
                }
                depth += 1;
            }
            Event::Empty(_) => {
                if depth == 0 {
                    out.push(before..after);
                }
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    out.push(start..after);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    out
}

/// The element `<p:tag>…</p:tag>` (or empty) whose start is at `at`: its
/// end, and where its content starts and ends (`None` for an empty one).
fn element_end(xml: &str, at: usize) -> Option<(usize, Option<(usize, usize)>)> {
    let gt = at + xml[at..].find('>')?;
    if xml[..gt].ends_with('/') {
        return Some((gt + 1, None));
    }
    let name_end = xml[at + 1..]
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .map(|i| at + 1 + i)?;
    let name = &xml[at + 1..name_end];
    let close = format!("</{name}>");
    let end = gt + 1 + xml[gt + 1..].find(&close)?;
    Some((end + close.len(), Some((gt + 1, end))))
}

/// A property container (`pPr`/`rPr`) with `e`'s elements set.
fn merged(old_inner: &str, tag: &str, set: &[String], remove: &[String], order: &[&str]) -> String {
    let names: Vec<&str> = set.iter().map(|x| element_name(x)).collect();
    let mut els: Vec<String> = children(old_inner)
        .into_iter()
        .map(|r| old_inner[r].to_owned())
        .filter(|x| {
            let n = element_name(x);
            !names.contains(&n) && !remove.iter().any(|r| r == n)
        })
        .collect();
    els.extend(set.iter().cloned());
    if els.is_empty() {
        return String::new();
    }
    format!("<w:{tag}>{}</w:{tag}>", ordered(order, els))
}

/// The content of `w:style` (or of a `w:rPrDefault`/`w:pPrDefault`) with
/// its pPr and rPr changed by `e`.
fn style_inner(inner: &str, e: &StyleEdit, order: &[&str]) -> String {
    let mut els: Vec<String> = Vec::new();
    let (mut ppr, mut rpr) = (None, None);
    for r in children(inner) {
        let x = &inner[r];
        match element_name(x) {
            "pPr" => ppr = Some(x.to_owned()),
            "rPr" => rpr = Some(x.to_owned()),
            _ => els.push(x.to_owned()),
        }
    }
    let content = |x: &Option<String>| -> String {
        x.as_deref()
            .and_then(|x| element_end(x, 0).map(|(_, c)| c.map_or("", |(a, b)| &x[a..b])))
            .unwrap_or("")
            .to_owned()
    };
    let p_rm: Vec<String> = e
        .remove
        .iter()
        .filter(|n| PPR_ORDER.contains(&n.as_str()))
        .cloned()
        .collect();
    let r_rm: Vec<String> = e
        .remove
        .iter()
        .filter(|n| RPR_ORDER.contains(&n.as_str()))
        .cloned()
        .collect();
    if !e.ppr.is_empty() || !p_rm.is_empty() {
        ppr = Some(merged(&content(&ppr), "pPr", &e.ppr, &p_rm, PPR_ORDER));
    }
    if !e.rpr.is_empty() || !r_rm.is_empty() {
        rpr = Some(merged(&content(&rpr), "rPr", &e.rpr, &r_rm, RPR_ORDER));
    }
    els.extend(ppr.filter(|x| !x.is_empty()));
    els.extend(rpr.filter(|x| !x.is_empty()));
    ordered(order, els)
}

/// `styles.xml` with `edits` applied.
pub(crate) fn patch_styles(src: &str, edits: &[StyleEdit]) -> String {
    let mut out = src.to_owned();
    for e in edits {
        out = if e.id == DEFAULTS {
            patch_defaults(&out, e)
        } else {
            patch_style(&out, e)
        };
    }
    out
}

fn patch_defaults(src: &str, e: &StyleEdit) -> String {
    let only = |set: &[String], keep_p: bool| StyleEdit {
        ppr: if keep_p { set.to_vec() } else { Vec::new() },
        rpr: if keep_p { Vec::new() } else { set.to_vec() },
        ..e.clone()
    };
    let mut out = src.to_owned();
    for (wrapper, inner_tag, is_p) in [("rPrDefault", "rPr", false), ("pPrDefault", "pPr", true)] {
        let set = if is_p { &e.ppr } else { &e.rpr };
        if set.is_empty() {
            continue;
        }
        let edit = only(set, is_p);
        match out.find(&format!("<w:{wrapper}")) {
            Some(at) => {
                let Some((end, content)) = element_end(&out, at) else {
                    continue;
                };
                let inner = content.map_or("", |(a, b)| &out[a..b]);
                let new = style_inner(inner, &edit, &[inner_tag]);
                out = format!(
                    "{}<w:{wrapper}>{new}</w:{wrapper}>{}",
                    &out[..at],
                    &out[end..]
                );
            }
            None => {
                let new = style_inner("", &edit, &[inner_tag]);
                let el = format!("<w:{wrapper}>{new}</w:{wrapper}>");
                if let Some(at) = out.find("<w:docDefaults>") {
                    let at = at + "<w:docDefaults>".len();
                    // rPrDefault comes first.
                    let at = if is_p {
                        out[at..].find("</w:docDefaults>").map_or(at, |i| at + i)
                    } else {
                        at
                    };
                    out.insert_str(at, &el);
                } else if let Some(at) = out.find("<w:docDefaults/>") {
                    out.replace_range(
                        at..at + "<w:docDefaults/>".len(),
                        &format!("<w:docDefaults>{el}</w:docDefaults>"),
                    );
                } else if let Some(s) = out.find("<w:styles") {
                    if let Some(gt) = out[s..].find('>') {
                        out.insert_str(s + gt + 1, &format!("<w:docDefaults>{el}</w:docDefaults>"));
                    }
                }
            }
        }
    }
    out
}

/// Where the `w:style` with id `id` starts.
fn find_style(src: &str, id: &str) -> Option<usize> {
    let want = format!("w:styleId=\"{}\"", escape(id));
    let mut from = 0;
    while let Some(i) = src[from..].find("<w:style ") {
        let at = from + i;
        let gt = at + src[at..].find('>')?;
        if src[at..gt].contains(&want) {
            return Some(at);
        }
        from = gt;
    }
    None
}

fn patch_style(src: &str, e: &StyleEdit) -> String {
    match find_style(src, &e.id) {
        Some(at) => {
            let Some((end, content)) = element_end(src, at) else {
                return src.to_owned();
            };
            let gt = at + src[at..].find('>').unwrap_or(0);
            let start_tag = src[at..=gt].trim_end_matches("/>").trim_end_matches('>');
            let inner = content.map_or("", |(a, b)| &src[a..b]);
            let new = style_inner(inner, e, STYLE_ORDER);
            format!("{}{start_tag}>{new}</w:style>{}", &src[..at], &src[end..])
        }
        None => {
            let kind = match e.kind {
                StyleKind::Paragraph => "paragraph",
                StyleKind::Character => "character",
                StyleKind::Table => "table",
                StyleKind::Numbering => "numbering",
            };
            let mut head = vec![format!("<w:name w:val=\"{}\"/>", escape(&e.name))];
            if let Some(b) = &e.based_on {
                head.push(format!("<w:basedOn w:val=\"{}\"/>", escape(b)));
            }
            if let Some(n) = &e.next {
                head.push(format!("<w:next w:val=\"{}\"/>", escape(n)));
            }
            head.push("<w:qFormat/>".into());
            let inner = style_inner(&head.concat(), e, STYLE_ORDER);
            let el = format!(
                "<w:style w:type=\"{kind}\" w:styleId=\"{}\">{inner}</w:style>",
                escape(&e.id)
            );
            match src.rfind("</w:styles>") {
                Some(at) => format!("{}{el}{}", &src[..at], &src[at..]),
                None => src.to_owned(),
            }
        }
    }
}

/// On save: `styles.xml` as the original with the document's style edits.
pub(crate) fn write_styles(
    doc: &Document,
    pkg: &crate::docx::Package,
    replace: &mut std::collections::HashMap<String, Vec<u8>>,
) {
    if !doc.styles_touched {
        return;
    }
    let dir = pkg
        .document_part
        .rsplit_once('/')
        .map_or(String::new(), |(d, _)| format!("{d}/"));
    let name = format!("{dir}styles.xml");
    let Some(now) = pkg.part_text(&name) else {
        return;
    };
    let base = doc
        .styles_origin
        .as_ref()
        .and_then(|o| o.part_text(&name))
        .unwrap_or_else(|| now.clone());
    let want = patch_styles(&base, &doc.style_edits);
    if want != now {
        replace.insert(name, want.into_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"<?xml version="1.0"?><w:styles xmlns:w="w"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:asciiTheme="minorHAnsi"/><w:sz w:val="22"/><w:lang w:val="id-ID"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:uiPriority w:val="1"/><w:pPr><w:spacing w:after="160"/><w:keepLines/></w:pPr><w:rPr><w:caps/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Judul1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:link w:val="Judul1Char"/><w:rPr><w:color w:val="2F5496"/></w:rPr></w:style></w:styles>"#;

    #[test]
    fn patches_only_the_elements_edited() {
        let normal = StyleEdit::paragraph("Normal", "Normal")
            .p("<w:spacing w:after=\"0\" w:line=\"480\" w:lineRule=\"auto\"/>")
            .p("<w:jc w:val=\"both\"/>")
            .r("<w:rFonts w:ascii=\"Times New Roman\" w:hAnsi=\"Times New Roman\"/>");
        let h1 = StyleEdit::paragraph("Judul1", "heading 1")
            .r("<w:b/>")
            .without("color")
            .p("<w:jc w:val=\"center\"/>");
        let caption = StyleEdit::paragraph("Caption", "caption").r("<w:sz w:val=\"24\"/>");
        let defaults = StyleEdit::defaults()
            .r("<w:sz w:val=\"24\"/>")
            .p("<w:spacing w:after=\"0\"/>");
        let out = patch_styles(SRC, &[normal, h1, caption, defaults]);
        // Unmodelled children stay, in schema order.
        assert!(
            out.contains("<w:uiPriority w:val=\"1\"/><w:pPr><w:keepLines/><w:spacing w:after=\"0\" w:line=\"480\" w:lineRule=\"auto\"/><w:jc w:val=\"both\"/></w:pPr><w:rPr><w:rFonts w:ascii=\"Times New Roman\" w:hAnsi=\"Times New Roman\"/><w:caps/></w:rPr>"),
            "{out}"
        );
        assert!(out.contains("<w:link w:val=\"Judul1Char\"/><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:rPr><w:b/></w:rPr></w:style>"), "{out}");
        assert!(out.contains("<w:style w:type=\"paragraph\" w:styleId=\"Caption\"><w:name w:val=\"caption\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:rPr><w:sz w:val=\"24\"/></w:rPr></w:style></w:styles>"), "{out}");
        assert!(out.contains("<w:rPrDefault><w:rPr><w:rFonts w:asciiTheme=\"minorHAnsi\"/><w:sz w:val=\"24\"/><w:lang w:val=\"id-ID\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"0\"/></w:pPr></w:pPrDefault></w:docDefaults>"), "{out}");
        // Patching again changes nothing.
        let again = patch_styles(
            &out,
            &[StyleEdit::paragraph("Caption", "caption").r("<w:sz w:val=\"24\"/>")],
        );
        assert_eq!(again, out);
    }

    #[test]
    fn edits_reach_the_model_and_merge() {
        let mut sheet = StyleSheet::builtin();
        let e = StyleEdit::paragraph("Heading1", "heading 1")
            .p("<w:jc w:val=\"center\"/>")
            .p("<w:keepNext/>")
            .r("<w:sz w:val=\"28\"/>")
            .without("color");
        apply_to_sheet(&mut sheet, &e);
        let h = sheet.get("Heading1").unwrap();
        assert_eq!(h.para.align, Some(crate::model::Align::Center));
        assert_eq!(h.run.size, Some(28));
        assert_eq!(h.run.color, None);
        assert!(h.para.extras.iter().any(|x| x == "<w:keepNext/>"));
        let mut a = e.clone();
        a.merge(&StyleEdit::paragraph("Heading1", "heading 1").r("<w:sz w:val=\"24\"/>"));
        assert_eq!(a.rpr, ["<w:sz w:val=\"24\"/>"]);
        assert_eq!(a.ppr.len(), 2);
    }
}
