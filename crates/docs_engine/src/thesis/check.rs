//! Check a document against a thesis profile. Each finding has a code,
//! arguments and an English message; the app shows the code's wording in
//! its language (`docs_ui::thesis`), the CLI and MCP the English.

use std::collections::{BTreeMap, HashSet};

use crate::document::{Document, PAGE_BREAK};
use crate::model::{Align, Paragraph};
use crate::section::{HfKind, HfType, PageField, page_field, para_sect};
use crate::style::ResolvedLine;

use super::detect::{self, Caption, Outline, PartKind, Role, all_bold, is_figure, line_text};
use super::{Fix, NumberAt, PT_PER_CM, PageNumbers, Profile};

/// Groups of findings, in the order the panel lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    General,
    Page,
    Text,
    Headings,
    Captions,
    Contents,
    Citations,
    PageNumbers,
    Typing,
}

impl Category {
    pub const ALL: [Category; 9] = [
        Self::General,
        Self::Page,
        Self::Text,
        Self::Headings,
        Self::Captions,
        Self::Contents,
        Self::Citations,
        Self::PageNumbers,
        Self::Typing,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Page => "page",
            Self::Text => "text",
            Self::Headings => "headings",
            Self::Captions => "captions",
            Self::Contents => "contents",
            Self::Citations => "citations",
            Self::PageNumbers => "page_numbers",
            Self::Typing => "typing",
        }
    }

    /// English name (the app translates it).
    pub fn title(self) -> &'static str {
        match self {
            Self::General => "Profile",
            Self::Page => "Page setup",
            Self::Text => "Font and paragraphs",
            Self::Headings => "Headings",
            Self::Captions => "Tables and figures",
            Self::Contents => "Contents and lists",
            Self::Citations => "Citations",
            Self::PageNumbers => "Page numbers",
            Self::Typing => "Typing",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }
}

/// Every finding: code, category, severity, English wording (`{}` filled
/// with the finding's arguments in order).
pub const CODES: &[(&str, Category, Severity, &str)] = &[
    (
        "no_profile",
        Category::General,
        Severity::Info,
        "No thesis profile is saved in this document yet: checked against {}",
    ),
    (
        "page_size",
        Category::Page,
        Severity::Error,
        "Section {}: the paper is {} cm; the guide asks for {}",
    ),
    (
        "margins",
        Category::Page,
        Severity::Error,
        "Section {}: margins are {} cm; the guide asks for {} cm",
    ),
    (
        "font",
        Category::Text,
        Severity::Warning,
        "Text in {} instead of {}",
    ),
    (
        "font_size",
        Category::Text,
        Severity::Warning,
        "Text in {} pt instead of {} pt",
    ),
    (
        "line_spacing",
        Category::Text,
        Severity::Warning,
        "Line spacing {} instead of {}",
    ),
    (
        "first_line",
        Category::Text,
        Severity::Info,
        "First-line indent {} cm instead of {} cm",
    ),
    (
        "alignment",
        Category::Text,
        Severity::Info,
        "Body text that isn't justified",
    ),
    (
        "heading_unstyled",
        Category::Headings,
        Severity::Warning,
        "“{}” is typed as a heading but isn't one: use Heading {}",
    ),
    (
        "heading_level",
        Category::Headings,
        Severity::Warning,
        "“{}” is Heading {} but should be Heading {}",
    ),
    (
        "chapter_new_page",
        Category::Headings,
        Severity::Warning,
        "“{}” doesn't start on a new page",
    ),
    (
        "chapter_format",
        Category::Headings,
        Severity::Warning,
        "“{}” isn't centred, bold and in capitals",
    ),
    (
        "heading_number",
        Category::Headings,
        Severity::Warning,
        "“{}”: the number should be {}",
    ),
    (
        "empty_heading",
        Category::Headings,
        Severity::Warning,
        "An empty heading",
    ),
    (
        "caption_missing_table",
        Category::Captions,
        Severity::Warning,
        "A table without a caption",
    ),
    (
        "caption_missing_figure",
        Category::Captions,
        Severity::Warning,
        "A figure without a caption",
    ),
    (
        "caption_table_below",
        Category::Captions,
        Severity::Warning,
        "“{}” is below its table; table captions go above",
    ),
    (
        "caption_figure_above",
        Category::Captions,
        Severity::Warning,
        "“{}” is above its figure; figure captions go below",
    ),
    (
        "caption_typed",
        Category::Captions,
        Severity::Warning,
        "“{}” is numbered by hand: the numbers won't follow when tables or figures move",
    ),
    (
        "caption_number",
        Category::Captions,
        Severity::Error,
        "{} should be numbered {}",
    ),
    (
        "caption_style",
        Category::Captions,
        Severity::Info,
        "“{}” isn't in the Caption style",
    ),
    (
        "not_referenced",
        Category::Captions,
        Severity::Info,
        "{} isn't mentioned in the text",
    ),
    (
        "toc_missing",
        Category::Contents,
        Severity::Warning,
        "No table of contents field",
    ),
    (
        "list_tables_missing",
        Category::Contents,
        Severity::Warning,
        "No list of tables field",
    ),
    (
        "list_figures_missing",
        Category::Contents,
        Severity::Warning,
        "No list of figures field",
    ),
    (
        "toc_stale",
        Category::Contents,
        Severity::Warning,
        "The table of contents doesn't match the headings: update it",
    ),
    (
        "list_stale",
        Category::Contents,
        Severity::Warning,
        "A list of tables or figures doesn't match the captions: update it",
    ),
    (
        "bibliography_missing",
        Category::Citations,
        Severity::Error,
        "Sources are cited but there is no bibliography ({})",
    ),
    (
        "cite_no_entry",
        Category::Citations,
        Severity::Warning,
        "“{}” has no entry in the bibliography",
    ),
    (
        "entry_not_cited",
        Category::Citations,
        Severity::Warning,
        "“{}” is never cited in the text",
    ),
    (
        "numbers_missing",
        Category::PageNumbers,
        Severity::Warning,
        "The pages have no page numbers",
    ),
    (
        "numbers_front",
        Category::PageNumbers,
        Severity::Warning,
        "The front matter should be numbered {}",
    ),
    (
        "numbers_restart",
        Category::PageNumbers,
        Severity::Warning,
        "Page numbers should start again at 1 (1, 2, 3) on the first chapter",
    ),
    (
        "numbers_chapter_first",
        Category::PageNumbers,
        Severity::Warning,
        "The first page of a chapter should have its number at the {}",
    ),
    (
        "numbers_body",
        Category::PageNumbers,
        Severity::Warning,
        "Pages after a chapter's first should have their number at the {}",
    ),
    (
        "double_space",
        Category::Typing,
        Severity::Info,
        "Two spaces in a row",
    ),
    (
        "decimal_mixed",
        Category::Typing,
        Severity::Info,
        "Decimals are written with a comma {} times and with a point {} times (for example {})",
    ),
    (
        "placeholder",
        Category::Typing,
        Severity::Error,
        "Template text left: {}",
    ),
];

/// A finding.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub code: &'static str,
    pub category: Category,
    pub severity: Severity,
    /// The paragraph it is about.
    pub para: Option<usize>,
    pub args: Vec<String>,
    /// English.
    pub message: String,
    /// What Fix does, when Kantor can fix it.
    pub fix: Option<Fix>,
}

/// Fill a template's `{}` in order.
pub fn fill(template: &str, args: &[String]) -> String {
    let mut out = String::new();
    let mut it = args.iter();
    let mut rest = template;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        if let Some(a) = it.next() {
            out.push_str(a);
        }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

impl Issue {
    fn new(code: &'static str, para: Option<usize>, args: Vec<String>, fix: Option<Fix>) -> Self {
        let (_, category, severity, template) = CODES
            .iter()
            .find(|c| c.0 == code)
            .copied()
            .unwrap_or(("", Category::General, Severity::Info, ""));
        debug_assert!(!template.is_empty(), "{code} isn't in CODES");
        Self {
            code,
            category,
            severity,
            para,
            message: fill(template, &args),
            args,
            fix,
        }
    }
}

/// Findings per category.
pub fn counts(issues: &[Issue]) -> BTreeMap<Category, usize> {
    let mut m = BTreeMap::new();
    for i in issues {
        *m.entry(i.category).or_insert(0) += 1;
    }
    m
}

/// A short quote of a paragraph for messages.
pub(crate) fn quote(t: &str) -> String {
    let s: String = t.chars().take(48).collect();
    if t.chars().count() > 48 {
        format!("{}…", s.trim_end())
    } else {
        s
    }
}

fn num(v: f32) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_owned()
}

/// Check `doc` against `profile`.
pub fn check(doc: &Document, profile: &Profile) -> Vec<Issue> {
    let o = detect::analyze(doc, profile);
    let mut out = Vec::new();
    if doc.thesis_profile().is_none() {
        out.push(Issue::new(
            "no_profile",
            None,
            vec![profile.name.clone()],
            None,
        ));
    }
    page_setup(doc, profile, &mut out);
    text(doc, profile, &o, &mut out);
    headings(doc, profile, &o, &mut out);
    captions(doc, profile, &o, &mut out);
    contents(doc, profile, &o, &mut out);
    citations(doc, profile, &o, &mut out);
    page_numbers_into(doc, profile, &o, &mut out);
    typing(doc, profile, &o, &mut out);
    out.sort_by_key(|i| (i.category, i.para.unwrap_or(0)));
    out
}

// ── page setup ─────────────────────────────────────────────────────────────

fn page_setup(doc: &Document, profile: &Profile, out: &mut Vec<Issue>) {
    let want = profile.geometry();
    let cm = |tw: u32| crate::page::twips_to_cm(tw) as f32;
    // A millimetre of slack (units round differently in other programs).
    let near = |a: u32, b: u32| (a as i64 - b as i64).abs() <= 57;
    for (si, s) in doc.sections().iter().enumerate() {
        let g = s.props.page;
        // Landscape pages (a wide table) are fine turned.
        let (w, h) = if g.width > g.height {
            (g.height, g.width)
        } else {
            (g.width, g.height)
        };
        if !near(w, want.width) || !near(h, want.height) {
            out.push(Issue::new(
                "page_size",
                Some(s.paras.start),
                vec![
                    (si + 1).to_string(),
                    format!("{} × {}", num(cm(w)), num(cm(h))),
                    profile.page.paper.clone(),
                ],
                Some(Fix::Page),
            ));
        }
        if g.width > g.height {
            continue;
        }
        let m = [g.margin_top, g.margin_left, g.margin_bottom, g.margin_right];
        let wm = [
            want.margin_top,
            want.margin_left,
            want.margin_bottom,
            want.margin_right,
        ];
        if m.iter().zip(&wm).any(|(a, b)| !near(*a, *b)) {
            let show = |v: [u32; 4]| {
                format!(
                    "{} / {} / {} / {}",
                    num(cm(v[0])),
                    num(cm(v[1])),
                    num(cm(v[2])),
                    num(cm(v[3]))
                )
            };
            out.push(Issue::new(
                "margins",
                Some(s.paras.start),
                vec![(si + 1).to_string(), show(m), show(wm)],
                Some(Fix::Page),
            ));
        }
    }
}

// ── font and paragraphs ────────────────────────────────────────────────────

fn font_ok(profile: &Profile, font: &str) -> bool {
    let f = font.trim();
    f.eq_ignore_ascii_case(profile.text.font.trim())
        || profile
            .text
            .other_fonts
            .iter()
            .any(|o| f.eq_ignore_ascii_case(o.trim()))
}

/// Runs of visible text: (range, run index).
fn text_runs(p: &Paragraph) -> impl Iterator<Item = (std::ops::Range<usize>, &crate::model::Run)> {
    p.run_ranges()
        .filter(|(r, run)| run.object.is_none() && !p.text[r.clone()].trim().is_empty())
}

/// Superscript or subscript (footnote marks, units).
fn raised(run: &crate::model::Run) -> bool {
    run.props
        .extras
        .iter()
        .any(|x| crate::model::element_name(x) == "vertAlign")
}

fn text(doc: &Document, profile: &Profile, o: &Outline, out: &mut Vec<Issue>) {
    let paras = doc.paragraphs();
    let size = profile.text.size_pt;
    for (i, p) in paras.iter().enumerate() {
        let role = &o.roles[i];
        if matches!(role, Role::Contents | Role::Empty) {
            continue;
        }
        // Fonts everywhere (tables too); sizes in body text and headings.
        let mut bad_font: Option<String> = None;
        let mut bad_size: Option<f32> = None;
        let sized = o.chapter[i].is_some()
            && p.cell.is_none()
            && !matches!(
                role,
                Role::Chapter { .. } | Role::ChapterNumber { .. } | Role::ChapterTitle
            );
        for (_, run) in text_runs(p) {
            let r = doc.resolve_run(p, &run.props);
            if bad_font.is_none() && !font_ok(profile, &r.font) {
                bad_font = Some(r.font.clone());
            }
            if sized && bad_size.is_none() && !raised(run) && (r.size_pt - size).abs() > 0.26 {
                bad_size = Some(r.size_pt);
            }
        }
        if let Some(f) = bad_font {
            out.push(Issue::new(
                "font",
                Some(i),
                vec![f, profile.text.font.clone()],
                Some(Fix::Fonts(i)),
            ));
        }
        if let Some(s) = bad_size {
            out.push(Issue::new(
                "font_size",
                Some(i),
                vec![num(s), num(size)],
                Some(Fix::Fonts(i)),
            ));
        }
        if !o.is_body(i) || p.cell.is_some() {
            continue;
        }
        let rp = doc.resolve_para(p);
        // Lists, centred lines (pictures, equations) and short lines keep
        // their own layout.
        if rp.num.is_some() || rp.align == Align::Center || p.word_count() < 6 || is_figure(p) {
            continue;
        }
        let want = profile.text.line_spacing;
        let have = match rp.line {
            ResolvedLine::Multiple(m) => Some(m),
            _ => None,
        };
        if have.is_none_or(|m| (m - want).abs() > 0.05) {
            let shown = match rp.line {
                ResolvedLine::Multiple(m) => num(m),
                ResolvedLine::AtLeast(pt) | ResolvedLine::Exact(pt) => format!("{} pt", num(pt)),
            };
            out.push(Issue::new(
                "line_spacing",
                Some(i),
                vec![shown, num(want)],
                Some(Fix::Paragraph(i)),
            ));
        }
        // Block quotes are indented on the left: their first line is theirs.
        if rp.indent_left_pt < 0.5 * PT_PER_CM {
            let want = profile.text.first_line_cm;
            let have = rp.first_line_pt / PT_PER_CM;
            if (have - want).abs() > 0.06 {
                out.push(Issue::new(
                    "first_line",
                    Some(i),
                    vec![num(have), num(want)],
                    Some(Fix::Paragraph(i)),
                ));
            }
        }
        if profile.text.justify && rp.align != Align::Justify {
            out.push(Issue::new(
                "alignment",
                Some(i),
                Vec::new(),
                Some(Fix::Paragraph(i)),
            ));
        }
    }
}

// ── headings ──────────────────────────────────────────────────────────────

/// Whether paragraph `i` starts a page: a page break before it (its own or
/// its style's), a page break ending the paragraph before, or a section
/// break before it.
pub(crate) fn starts_page(doc: &Document, i: usize) -> bool {
    let paras = doc.paragraphs();
    if i == 0 {
        return true;
    }
    let p = &paras[i];
    if p.text.starts_with(PAGE_BREAK) || doc.resolve_para(p).page_break_before {
        return true;
    }
    // The paragraph before, skipping empty ones.
    for k in (0..i).rev() {
        let q = &paras[k];
        if para_sect(q).is_some() {
            return true;
        }
        let t = q.text.trim_end_matches([' ', '\t']);
        if t.ends_with(PAGE_BREAK) {
            return true;
        }
        if !line_text(q).is_empty() || q.cell.is_some() || q.objects().next().is_some() {
            return false;
        }
    }
    true
}

fn headings(doc: &Document, profile: &Profile, o: &Outline, out: &mut Vec<Issue>) {
    let paras = doc.paragraphs();
    let mut level2 = 0;
    let mut level3 = 0;
    let mut level4 = 0;
    let mut chapter = 0;
    for (i, p) in paras.iter().enumerate() {
        let role = &o.roles[i];
        let styled = o.styled[i];
        let t = line_text(p);
        if styled.is_some() && t.is_empty() && p.cell.is_none() && p.objects().next().is_none() {
            out.push(Issue::new("empty_heading", Some(i), Vec::new(), None));
            continue;
        }
        let Some(want) = role.heading_level() else {
            continue;
        };
        match styled {
            None => out.push(Issue::new(
                "heading_unstyled",
                Some(i),
                vec![quote(&t), want.to_string()],
                Some(Fix::Heading(i)),
            )),
            Some(l) if l != want => out.push(Issue::new(
                "heading_level",
                Some(i),
                vec![quote(&t), l.to_string(), want.to_string()],
                Some(Fix::Heading(i)),
            )),
            _ => {}
        }
        if role.is_chapter() {
            if let Role::Chapter { number, .. } | Role::ChapterNumber { number } = role {
                chapter = *number;
            }
            level2 = 0;
            level3 = 0;
            level4 = 0;
            if profile.headings.chapter_new_page && !starts_page(doc, i) {
                out.push(Issue::new(
                    "chapter_new_page",
                    Some(i),
                    vec![quote(&t)],
                    Some(Fix::Heading(i)),
                ));
            }
            if styled == Some(1) {
                let rp = doc.resolve_para(p);
                let upper_ok =
                    !profile.headings.chapter_upper || t.chars().all(|c| !c.is_lowercase());
                let title_ok = match role {
                    Role::ChapterNumber { .. } => paras.get(i + 1).is_none_or(|q| {
                        !profile.headings.chapter_upper
                            || line_text(q).chars().all(|c| !c.is_lowercase())
                    }),
                    _ => true,
                };
                if rp.align != Align::Center || !all_bold(doc, p) || !upper_ok || !title_ok {
                    out.push(Issue::new(
                        "chapter_format",
                        Some(i),
                        vec![quote(&t)],
                        Some(Fix::Heading(i)),
                    ));
                }
            }
        }
        if let Role::Sub { numbers, title, .. } = role {
            let expect: Vec<u32> = match numbers.len() {
                2 => vec![chapter, level2 + 1],
                3 => vec![chapter, level2.max(1), level3 + 1],
                _ => vec![chapter, level2.max(1), level3.max(1), level4 + 1],
            };
            match numbers.len() {
                2 => {
                    level2 = numbers[1];
                    level3 = 0;
                    level4 = 0;
                }
                3 => {
                    level3 = numbers[2];
                    level4 = 0;
                }
                _ => level4 = numbers[3],
            }
            if chapter > 0 && *numbers != expect {
                let show = |v: &[u32]| v.iter().map(u32::to_string).collect::<Vec<_>>().join(".");
                out.push(Issue::new(
                    "heading_number",
                    Some(i),
                    vec![quote(&format!("{} {title}", show(numbers))), show(&expect)],
                    None,
                ));
            }
        }
    }
}

// ── captions ──────────────────────────────────────────────────────────────

/// Tables in the chapters: (first paragraph, last paragraph).
fn tables(o: &Outline, paras: &[Paragraph]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < paras.len() {
        if paras[i].cell.is_some() {
            let start = i;
            while i + 1 < paras.len() && paras[i + 1].cell.is_some() {
                i += 1;
            }
            if o.chapter[start].is_some() {
                out.push((start, i));
            }
        }
        i += 1;
    }
    out
}

/// The caption paragraph next to `from` in direction `step` (over at most
/// two empty paragraphs).
fn caption_near(o: &Outline, from: usize, back: bool) -> Option<(usize, &Caption)> {
    let mut k = from;
    for _ in 0..3 {
        k = if back { k.checked_sub(1)? } else { k + 1 };
        match o.roles.get(k)? {
            Role::Caption(c) => return Some((k, c)),
            Role::Empty => continue,
            _ => return None,
        }
    }
    None
}

/// The number a caption shows ("4.1").
pub(crate) fn caption_label_number(c: &Caption, sep: &str) -> String {
    match c.chapter {
        Some(ch) => format!("{ch}{sep}{}", c.number),
        None => c.number.to_string(),
    }
}

fn captions(doc: &Document, profile: &Profile, o: &Outline, out: &mut Vec<Issue>) {
    let paras = doc.paragraphs();
    for (start, end) in tables(o, paras) {
        if caption_near(o, start, true).is_some_and(|(_, c)| c.table) {
            continue;
        }
        match caption_near(o, end, false) {
            Some((k, c)) if c.table => out.push(Issue::new(
                "caption_table_below",
                Some(k),
                vec![quote(&line_text(&paras[k]))],
                None,
            )),
            _ => out.push(Issue::new(
                "caption_missing_table",
                Some(start),
                Vec::new(),
                None,
            )),
        }
    }
    for (i, p) in paras.iter().enumerate() {
        if p.cell.is_some() || o.chapter[i].is_none() || !is_figure(p) {
            continue;
        }
        if caption_near(o, i, false).is_some_and(|(_, c)| !c.table) {
            continue;
        }
        match caption_near(o, i, true) {
            Some((k, c)) if !c.table => out.push(Issue::new(
                "caption_figure_above",
                Some(k),
                vec![quote(&line_text(&paras[k]))],
                None,
            )),
            _ => out.push(Issue::new(
                "caption_missing_figure",
                Some(i),
                Vec::new(),
                None,
            )),
        }
    }
    // Numbers, fields and style.
    let sep = &profile.captions.separator;
    let mut counts = [0u32; 2];
    let mut chapter = None;
    let body_text: Vec<(usize, String)> = paras
        .iter()
        .enumerate()
        .filter(|(i, p)| {
            matches!(o.roles[*i], Role::Body | Role::Sub { .. })
                && (o.chapter[*i].is_some() || p.cell.is_some())
        })
        .map(|(i, p)| (i, line_text(p).to_lowercase()))
        .collect();
    for (i, role) in o.roles.iter().enumerate() {
        let Role::Caption(c) = role else { continue };
        let Some(ch) = o.chapter[i] else { continue };
        if chapter != Some(ch) {
            chapter = Some(ch);
            if profile.captions.per_chapter {
                counts = [0, 0];
            }
        }
        let k = usize::from(!c.table);
        counts[k] += 1;
        let want = if profile.captions.per_chapter {
            format!("{ch}{sep}{}", counts[k])
        } else {
            counts[k].to_string()
        };
        let have = caption_label_number(c, sep);
        let t = line_text(&paras[i]);
        if have != want {
            out.push(Issue::new(
                "caption_number",
                Some(i),
                vec![format!("{} {have}", c.label), want],
                Some(Fix::Caption(i)),
            ));
        } else if !c.field {
            out.push(Issue::new(
                "caption_typed",
                Some(i),
                vec![quote(&t)],
                Some(Fix::Caption(i)),
            ));
        }
        let style = paras[i]
            .props
            .style
            .as_deref()
            .and_then(|s| doc.styles.get(s))
            .map(|s| s.name.to_ascii_lowercase());
        if style.as_deref() != Some("caption") {
            out.push(Issue::new(
                "caption_style",
                Some(i),
                vec![quote(&t)],
                Some(Fix::Caption(i)),
            ));
        }
        // Mentioned somewhere: "Tabel 4.1", "tabel 4.1".
        let key = format!("{} {have}", c.label.to_lowercase());
        let mentioned = body_text.iter().any(|(k, text)| {
            *k != i
                && text.match_indices(&key).any(|(at, m)| {
                    !text[at + m.len()..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_digit())
                })
        });
        if !mentioned {
            out.push(Issue::new(
                "not_referenced",
                Some(i),
                vec![format!("{} {have}", c.label)],
                None,
            ));
        }
    }
}

// ── contents ──────────────────────────────────────────────────────────────

/// A TOC field's kind: `None` for a table of contents, `Some(true)` a list
/// of tables, `Some(false)` of figures.
pub(crate) fn toc_kind(profile: &Profile, instr: &str) -> Option<bool> {
    let i = crate::fields::Instr::parse(instr);
    let label = i.arg("c").or_else(|| i.arg("a"))?.to_lowercase();
    Some(
        label == profile.captions.table.to_lowercase()
            || ["tabel", "table"].contains(&label.as_str()),
    )
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A contents entry's text without its page number.
fn entry_text(p: &Paragraph) -> String {
    let t: String = p
        .text
        .chars()
        .filter(|&c| c != crate::model::OBJECT)
        .collect();
    let t = match t.rfind('\t') {
        Some(at) => t[..at].to_owned(),
        None => t,
    };
    norm(&t.replace(['\t', crate::document::LINE_BREAK], " "))
}

fn contents(doc: &Document, profile: &Profile, o: &Outline, out: &mut Vec<Issue>) {
    if o.body_start.is_none() {
        return;
    }
    let paras = doc.paragraphs();
    let spans = crate::fields::spans(paras);
    let tocs: Vec<_> = spans.iter().filter(|s| s.kind() == "TOC").collect();
    let part_at = |k: PartKind| o.roles.iter().position(|r| *r == Role::Part(k));
    let has_caps = |table: bool| {
        o.roles
            .iter()
            .any(|r| matches!(r, Role::Caption(c) if c.table == table))
    };
    let mut stale_list = false;
    for (kind, code, part) in [
        (None, "toc_missing", PartKind::Contents),
        (Some(true), "list_tables_missing", PartKind::Tables),
        (Some(false), "list_figures_missing", PartKind::Figures),
    ] {
        let found: Vec<_> = tocs
            .iter()
            .filter(|s| toc_kind(profile, &s.instr) == kind)
            .collect();
        if found.is_empty() {
            if kind.is_none_or(has_caps) {
                let fix = part_at(part).map(|_| Fix::InsertContents(part));
                out.push(Issue::new(code, part_at(part), Vec::new(), fix));
            }
            continue;
        }
        for s in found {
            let have: Vec<String> = (s.begin.para..=s.end.para)
                .map(|k| entry_text(&paras[k]))
                .filter(|t| !t.is_empty())
                .collect();
            let want: Vec<String> = match kind {
                None => {
                    let levels = crate::fields::Instr::parse(&s.instr)
                        .arg("o")
                        .and_then(|r| r.split('-').nth(1)?.trim().parse::<u8>().ok())
                        .unwrap_or(profile.headings.levels);
                    paras
                        .iter()
                        .enumerate()
                        .filter(|(k, p)| {
                            p.cell.is_none()
                                && !(s.begin.para..=s.end.para).contains(k)
                                && o.styled[*k].is_some_and(|l| l <= levels)
                        })
                        .map(|(_, p)| norm(&line_text(p)))
                        .filter(|t| !t.is_empty())
                        .collect()
                }
                Some(table) => o
                    .roles
                    .iter()
                    .enumerate()
                    .filter(|(k, r)| {
                        matches!(r, Role::Caption(c) if c.table == table && c.field)
                            && !(s.begin.para..=s.end.para).contains(k)
                    })
                    .map(|(k, _)| norm(&line_text(&paras[k])))
                    .collect(),
            };
            // Compare words only (numbering tabs, page numbers aside).
            let words = |v: &[String]| -> Vec<String> {
                v.iter()
                    .map(|s| {
                        s.chars()
                            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
                            .collect::<String>()
                    })
                    .map(|s| norm(&s))
                    .collect()
            };
            // An empty list shows a "no entries" line.
            if !want.is_empty() && words(&have) != words(&want) {
                match kind {
                    None => out.push(Issue::new(
                        "toc_stale",
                        Some(s.begin.para),
                        Vec::new(),
                        Some(Fix::UpdateFields),
                    )),
                    Some(_) if !stale_list => {
                        stale_list = true;
                        out.push(Issue::new(
                            "list_stale",
                            Some(s.begin.para),
                            Vec::new(),
                            Some(Fix::UpdateFields),
                        ));
                    }
                    _ => {}
                }
            }
        }
    }
}

// ── citations ─────────────────────────────────────────────────────────────

/// ASCII lower case without accents' marks dropped (names compare as
/// typed).
fn name_key(s: &str) -> String {
    s.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// A year in a citation: `2019`, `2019a`, `n.d.` isn't one.
fn year_of(s: &str) -> Option<String> {
    let b = s.as_bytes();
    (0..b.len().saturating_sub(3)).find_map(|i| {
        if !s.is_char_boundary(i) || !s.is_char_boundary(i + 4) {
            return None;
        }
        let w = &s[i..i + 4];
        let before = i.checked_sub(1).map(|k| b[k]);
        let after = b.get(i + 4).copied();
        (w.chars().all(|c| c.is_ascii_digit())
            && (w.starts_with("19") || w.starts_with("20"))
            && !before.is_some_and(|c| c.is_ascii_digit())
            && !after.is_some_and(|c| c.is_ascii_digit()))
        .then(|| w.to_owned())
    })
}

const NAME_JOINERS: &[&str] = &[
    "dan", "and", "&", "dkk", "dkk.", "et", "al", "al.", "et al.",
];

/// Author-year citations in a paragraph's text: (surname, year, as
/// written).
pub(crate) fn citations_in(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut offset = 0;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')').map(|c| open + c) else {
            break;
        };
        let inner = &rest[open + 1..close];
        let before = &text[..offset + open];
        for piece in inner.split(';') {
            let Some(year) = year_of(piece) else { continue };
            let at = piece.find(&year).unwrap_or(0);
            let names = piece[..at].trim();
            let surname = if names.chars().any(char::is_alphabetic) {
                // "(Sugiyono, 2019)", "(Hair et al., 2017)".
                names
                    .split(|c: char| c.is_whitespace() || c == ',')
                    .find(|w| !w.is_empty())
                    .map(name_key)
            } else {
                // "Sugiyono (2019)", "Hair et al. (2017)", "Hair dan Ringle (2017)".
                let words: Vec<&str> = before.split_whitespace().collect();
                let mut k = words.len();
                let mut name = None;
                while k > 0 {
                    k -= 1;
                    let w = words[k];
                    let lw = w.to_lowercase();
                    if NAME_JOINERS.contains(&lw.as_str()) {
                        continue;
                    }
                    // The word before a joiner is another author: the first
                    // author is the one before "dan"/"and".
                    if k >= 2 && ["dan", "and", "&"].contains(&words[k - 1].to_lowercase().as_str())
                    {
                        name = Some(name_key(words[k - 2]));
                        break;
                    }
                    name = Some(name_key(w));
                    break;
                }
                name.filter(|n| n.chars().next().is_some_and(char::is_alphabetic))
                    .filter(|_| {
                        words.last().is_some_and(|w| {
                            w.chars().next().is_some_and(char::is_uppercase)
                                || NAME_JOINERS.contains(&w.to_lowercase().as_str())
                        })
                    })
            };
            if let Some(s) = surname
                .filter(|s| !s.is_empty() && s.chars().next().is_some_and(char::is_alphabetic))
            {
                let shown = if names.chars().any(char::is_alphabetic) {
                    format!("{}, {year}", names.trim_end_matches([',', ' ']))
                } else {
                    format!("{s} ({year})")
                };
                out.push((s, year, shown));
            }
        }
        offset += close + 1;
        rest = &text[offset..];
    }
    out
}

/// A bibliography entry's first author's surname and year.
pub(crate) fn entry_key(text: &str) -> Option<(String, String)> {
    let first = text
        .split(|c: char| c == ',' || c == '.' || c == '(' || c.is_whitespace())
        .find(|w| !w.is_empty())?;
    Some((name_key(first), year_of(text)?))
}

fn citations(doc: &Document, profile: &Profile, o: &Outline, out: &mut Vec<Issue>) {
    let paras = doc.paragraphs();
    let mut cited: Vec<(usize, String, String, String)> = Vec::new();
    for (i, p) in paras.iter().enumerate() {
        if !o.is_body(i) {
            continue;
        }
        for (s, y, shown) in citations_in(&line_text(p)) {
            cited.push((i, s, y, shown));
        }
    }
    let field_cites = !doc.citations().is_empty();
    let Some(bib) = o.bibliography.clone() else {
        if !cited.is_empty() || field_cites {
            out.push(Issue::new(
                "bibliography_missing",
                None,
                vec![profile.bibliography.title.clone()],
                None,
            ));
        }
        return;
    };
    let entries: Vec<(usize, String, String)> = bib
        .clone()
        .filter(|&k| o.roles[k] == Role::Reference)
        .filter_map(|k| entry_key(&line_text(&paras[k])).map(|(s, y)| (k, s, y)))
        .collect();
    let has = |s: &str, y: &str| entries.iter().any(|e| e.1 == s && e.2 == y);
    let mut seen = HashSet::new();
    for (i, s, y, shown) in &cited {
        if !has(s, y) && seen.insert((s.clone(), y.clone())) {
            out.push(Issue::new(
                "cite_no_entry",
                Some(*i),
                vec![shown.clone()],
                None,
            ));
        }
    }
    if cited.is_empty() {
        return;
    }
    for (k, s, y) in &entries {
        if !cited.iter().any(|c| &c.1 == s && &c.2 == y) {
            out.push(Issue::new(
                "entry_not_cited",
                Some(*k),
                vec![quote(&line_text(&paras[*k]))],
                None,
            ));
        }
    }
}

// ── page numbers ──────────────────────────────────────────────────────────

/// Where section `si` shows the page number on its `ty` pages.
pub(crate) fn number_at(
    doc: &Document,
    sections: &[crate::section::Section],
    si: usize,
    ty: HfType,
) -> NumberAt {
    let ty = if ty == HfType::First && !sections[si].props.title_page {
        HfType::Default
    } else {
        ty
    };
    for kind in [HfKind::Header, HfKind::Footer] {
        let Some(k) = doc.story_index_for(sections, si, kind, ty) else {
            continue;
        };
        let story = &doc.stories()[k];
        for p in story.doc.paragraphs() {
            let Some((at, _)) = p
                .objects()
                .find(|(_, o)| page_field(o) == Some(PageField::Page))
            else {
                continue;
            };
            let tabs = p.text[..at].matches('\t').count();
            let align = match tabs {
                0 => story.doc.resolve_para(p).align,
                1 => Align::Center,
                _ => Align::Right,
            };
            let top = kind == HfKind::Header;
            return match (top, align) {
                (true, Align::Center) => NumberAt::TopCenter,
                (true, Align::Right) => NumberAt::TopRight,
                (true, _) => NumberAt::TopLeft,
                (false, Align::Center) => NumberAt::BottomCenter,
                (false, Align::Right) => NumberAt::BottomRight,
                (false, _) => NumberAt::BottomLeft,
            };
        }
    }
    NumberAt::None
}

pub(crate) fn page_numbers_into(
    doc: &Document,
    profile: &Profile,
    o: &Outline,
    out: &mut Vec<Issue>,
) {
    let Some(start) = o.body_start else { return };
    let rules = &profile.page_numbers;
    let sections = doc.sections();
    let body = doc.section_of(start);
    let any = (0..sections.len()).any(|si| {
        number_at(doc, &sections, si, HfType::Default) != NumberAt::None
            || number_at(doc, &sections, si, HfType::First) != NumberAt::None
    });
    if !any {
        out.push(Issue::new(
            "numbers_missing",
            Some(start),
            Vec::new(),
            Some(Fix::PageNumbers),
        ));
        return;
    }
    let front_fmt = match rules.front {
        PageNumbers::LowerRoman => crate::section::NumFormat::LowerRoman,
        PageNumbers::UpperRoman => crate::section::NumFormat::UpperRoman,
        PageNumbers::Arabic => crate::section::NumFormat::Decimal,
    };
    let front_words = match rules.front {
        PageNumbers::LowerRoman => "i, ii, iii",
        PageNumbers::UpperRoman => "I, II, III",
        PageNumbers::Arabic => "1, 2, 3",
    };
    let front_ok = body > 0
        && sections[..body]
            .iter()
            .all(|s| s.props.num_format == front_fmt);
    let has_front = start > 0
        && doc.paragraphs()[..start]
            .iter()
            .any(|p| !line_text(p).is_empty());
    if has_front && !front_ok {
        out.push(Issue::new(
            "numbers_front",
            Some(0),
            vec![front_words.to_owned()],
            Some(Fix::PageNumbers),
        ));
    }
    let b = &sections[body].props;
    if body == 0 || b.page_start != Some(1) || b.num_format != crate::section::NumFormat::Decimal {
        out.push(Issue::new(
            "numbers_restart",
            Some(start),
            Vec::new(),
            Some(Fix::PageNumbers),
        ));
    }
    // Each chapter's first page, and the pages after it.
    let mut first_bad = None;
    let mut body_bad = None;
    for u in o.units() {
        let si = doc.section_of(u);
        let starts = sections[si].paras.start <= u
            && doc.paragraphs()[sections[si].paras.start..u]
                .iter()
                .all(|p| line_text(p).is_empty());
        let first = if starts {
            number_at(doc, &sections, si, HfType::First)
        } else {
            NumberAt::None
        };
        if first != rules.chapter_first_at && first_bad.is_none() {
            first_bad = Some(u);
        }
        if number_at(doc, &sections, si, HfType::Default) != rules.body_at && body_bad.is_none() {
            body_bad = Some(u);
        }
    }
    if let Some(u) = first_bad {
        out.push(Issue::new(
            "numbers_chapter_first",
            Some(u),
            vec![rules.chapter_first_at.words().to_owned()],
            Some(Fix::PageNumbers),
        ));
    }
    if let Some(u) = body_bad {
        out.push(Issue::new(
            "numbers_body",
            Some(u),
            vec![rules.body_at.words().to_owned()],
            Some(Fix::PageNumbers),
        ));
    }
}

// ── typing ────────────────────────────────────────────────────────────────

/// Two spaces between words.
pub(crate) fn has_double_space(text: &str) -> bool {
    let t = text.trim();
    t.contains("  ")
}

/// Decimal numbers: (with a comma, with a point, first example).
fn decimals(text: &str) -> (usize, usize, Option<String>) {
    let chars: Vec<char> = text.chars().collect();
    let (mut comma, mut point, mut example) = (0, 0, None);
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit()
            || (i > 0
                && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '.' || chars[i - 1] == ','))
        {
            i += 1;
            continue;
        }
        let s = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == ',') {
            i += 1;
        }
        let tok: String = chars[s..i].iter().collect();
        let tok = tok.trim_end_matches(['.', ',']);
        // Words before it: a caption, section or chapter number isn't a decimal.
        let before: String = chars[..s].iter().collect::<String>().to_lowercase();
        let label = [
            "tabel ", "table ", "gambar ", "figure ", "bab ", "sub ", "subbab ", "pasal ", "ayat ",
            "versi ", "version ",
        ]
        .iter()
        .any(|w| before.trim_end_matches(['(', ' ']).ends_with(w.trim_end()));
        let seps = tok.matches(['.', ',']).count();
        if label || seps != 1 {
            continue;
        }
        let (sep, frac) = match tok.find(['.', ',']) {
            Some(at) => (&tok[at..at + 1], &tok[at + 1..]),
            None => continue,
        };
        // 1.000 / 1,000: thousands, not decimals.
        if frac.len() == 3 {
            continue;
        }
        if sep == "," {
            comma += 1;
        } else {
            point += 1;
        }
        example.get_or_insert_with(|| tok.to_owned());
    }
    (comma, point, example)
}

/// `[JUDUL SKRIPSI]`, `[Nama Mahasiswa]`: template placeholders.
pub(crate) fn placeholder_in(text: &str) -> Option<String> {
    let open = text.find('[')?;
    let close = open + text[open..].find(']')?;
    let inner = &text[open + 1..close];
    let ok = !inner.is_empty()
        && inner.chars().count() <= 60
        && inner.chars().next().is_some_and(char::is_uppercase)
        && !inner.chars().any(|c| c.is_ascii_digit());
    ok.then(|| text[open..=close].to_owned())
}

fn typing(doc: &Document, _profile: &Profile, o: &Outline, out: &mut Vec<Issue>) {
    let paras = doc.paragraphs();
    let (mut comma, mut point) = (0, 0);
    let (mut ex_comma, mut ex_point) = (None, None);
    for (i, p) in paras.iter().enumerate() {
        if matches!(o.roles[i], Role::Contents | Role::Empty) {
            continue;
        }
        let t: String = p
            .text
            .chars()
            .filter(|&c| c != crate::model::OBJECT)
            .collect();
        if has_double_space(&t) && p.cell.is_none() {
            out.push(Issue::new(
                "double_space",
                Some(i),
                Vec::new(),
                Some(Fix::DoubleSpace(i)),
            ));
        }
        if let Some(ph) = placeholder_in(&t) {
            out.push(Issue::new("placeholder", Some(i), vec![ph], None));
        }
        // Body text and tables (headings' and captions' numbers aren't
        // decimals).
        if o.chapter[i].is_some() && (o.is_body(i) || p.cell.is_some()) {
            let (c, pt, ex) = decimals(&line_text(p));
            comma += c;
            point += pt;
            if c > 0 && ex_comma.is_none() {
                ex_comma = ex.clone().map(|e| (i, e));
            }
            if pt > 0 && ex_point.is_none() {
                ex_point = ex.map(|e| (i, e));
            }
        }
    }
    if comma > 0 && point > 0 {
        // Point at the less used one.
        let (para, ex) = if comma >= point {
            ex_point.unwrap_or_default()
        } else {
            ex_comma.unwrap_or_default()
        };
        out.push(Issue::new(
            "decimal_mixed",
            Some(para),
            vec![comma.to_string(), point.to_string(), ex],
            None,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_a_message() {
        let mut seen = HashSet::new();
        for (code, _, _, t) in CODES {
            assert!(seen.insert(*code), "{code} twice");
            assert!(!t.is_empty());
        }
    }

    #[test]
    fn reads_author_year_citations() {
        let c = citations_in(
            "Menurut Sugiyono (2019), sampel adalah bagian dari populasi (Hair et al., 2017; Ghozali, 2018a, hlm. 12). Hair dan Ringle (2020) setuju.",
        );
        let keys: Vec<(&str, &str)> = c.iter().map(|x| (x.0.as_str(), x.1.as_str())).collect();
        assert_eq!(
            keys,
            [
                ("sugiyono", "2019"),
                ("hair", "2017"),
                ("ghozali", "2018"),
                ("hair", "2020")
            ]
        );
        // Not citations: years in brackets without a name before them.
        assert!(citations_in("pada tahun ini (2019) jumlahnya naik").is_empty());
        assert_eq!(
            entry_key("Sugiyono. (2019). Metode Penelitian. Bandung: Alfabeta."),
            Some(("sugiyono".into(), "2019".into()))
        );
        assert_eq!(
            entry_key("Hair, J. F., Hult, G. T. M. (2017). A Primer."),
            Some(("hair".into(), "2017".into()))
        );
    }

    #[test]
    fn decimals_and_placeholders() {
        assert_eq!(
            decimals("nilai 3,45 dan 2.5 serta 1.000 orang"),
            (1, 1, Some("3,45".into()))
        );
        assert_eq!(
            decimals("Tabel 4.1 dan Bab 2.3").0 + decimals("Tabel 4.1 dan Bab 2.3").1,
            0
        );
        assert_eq!(
            placeholder_in("Oleh: [Nama Mahasiswa]"),
            Some("[Nama Mahasiswa]".into())
        );
        assert_eq!(placeholder_in("seperti [1] dan [2]"), None);
    }
}
