//! Apply Thesis Format and the checker's fixes. Each call is one undo step
//! (see `Document::group_begin`): style definitions, page setup, headings,
//! captions, body text, sections with their page numbers, the profile kept
//! in the document, and every field updated.

use std::sync::Arc;

use crate::document::{Document, LINE_BREAK, PAGE_BREAK};
use crate::fields::{FieldContext, PageLookup};
use crate::model::{
    Fonts, LineRule, LineSpacing, OBJECT, Object, Paragraph, Position, RunProps, Selection,
};
use crate::object::FieldMark;
use crate::section::{HfKind, HfType, NumFormat, PageField, page_field, para_sect};
use crate::style_edit::StyleEdit;

use super::check::{self, Issue};
use super::detect::{self, Outline, PartKind, Role, line_text};
use super::{NumberAt, PT_PER_CM, PageNumbers, Profile};

/// What a finding's Fix does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fix {
    /// Paper size and margins of every section.
    Page,
    /// A paragraph's text in the profile's font and size.
    Fonts(usize),
    /// A body paragraph's spacing, first-line indent and alignment.
    Paragraph(usize),
    /// A heading in the right Heading style (and the heading styles as the
    /// profile says).
    Heading(usize),
    /// A caption numbered by fields, in the Caption style.
    Caption(usize),
    /// Two spaces made one.
    DoubleSpace(usize),
    /// A table of contents (or list of tables or figures) after its title.
    InsertContents(PartKind),
    /// Every field updated (tables of contents, lists, numbers).
    UpdateFields,
    /// Sections and page numbers as the profile says.
    PageNumbers,
    /// The table starting at this paragraph, or the picture in it, made as
    /// wide as the text area (columns keep their proportions).
    FitWidth(usize),
    /// A caption moved to the side of its table or figure the profile asks
    /// for.
    MoveCaption(usize),
    /// The bibliography's entries in alphabetical order (typed entries).
    SortBibliography,
    /// An appendix title's number as the profile numbers them.
    AppendixNumber(usize),
}

impl Fix {
    /// Fixes that change one paragraph.
    fn para(self) -> Option<usize> {
        match self {
            Self::Fonts(i)
            | Self::Paragraph(i)
            | Self::Heading(i)
            | Self::Caption(i)
            | Self::DoubleSpace(i)
            | Self::AppendixNumber(i) => Some(i),
            _ => None,
        }
    }
}

/// What Apply Thesis Format changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplySummary {
    /// Style definitions set.
    pub styles: usize,
    /// Sections whose paper or margins changed.
    pub pages: usize,
    /// Paragraphs made headings (or restyled as one).
    pub headings: usize,
    /// Captions numbered by fields or put in the Caption style.
    pub captions: usize,
    /// Paragraphs whose fonts, sizes, spacing or indents were reset.
    pub paragraphs: usize,
    /// Sections and page numbers made.
    pub page_numbers: bool,
    /// Tables of contents and lists added.
    pub contents: usize,
    /// Tables and pictures made narrower to fit the text area.
    pub fitted: usize,
    /// Captions moved above their tables or below their figures.
    pub moved: usize,
    /// Headers and footers whose own content was kept.
    pub kept: Vec<KeptHf>,
    /// Anything changed (one undo step).
    pub changed: bool,
}

/// A header or footer whose content Apply kept (only its page number was
/// added, moved or taken out).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptHf {
    pub footer: bool,
    /// Its text, shortened.
    pub text: String,
    /// Its page number is part of that text ("Halaman 3"): left as it is.
    pub number_in_text: bool,
    /// Kantor can't edit it: left as it is, page number too.
    pub locked: bool,
}

/// Twips from centimetres.
fn tw(cm: f32) -> i64 {
    (cm * 1440.0 / 2.54).round() as i64
}

/// Half-points from points.
fn hp(pt: f32) -> u32 {
    (pt * 2.0).round() as u32
}

fn line240(lines: f32) -> i32 {
    (lines * 240.0).round() as i32
}

impl Document {
    /// Format the document as `profile` says: one undo step.
    pub fn apply_thesis_format(
        &mut self,
        profile: &Profile,
        sel: Selection,
        cx: &FieldContext,
        lay_out: &mut dyn FnMut(&Document) -> Box<dyn PageLookup>,
    ) -> ApplySummary {
        let g = self.group_begin(sel);
        // The title and approval pages keep the space their lines had
        // before the Normal style changes (their lines go single).
        let front_space: Vec<(usize, u32, u32)> = {
            let o = detect::analyze(self, profile);
            (0..self.paragraphs.len())
                .filter(|&i| self.paragraphs[i].cell.is_none() && compact_front(&o, i))
                .map(|i| {
                    let rp = self.resolve_para(&self.paragraphs[i]);
                    let tw = |pt: f32| (pt * 20.0).round().max(0.0) as u32;
                    (i, tw(rp.space_before_pt), tw(rp.space_after_pt))
                })
                .collect()
        };
        let mut s = ApplySummary {
            styles: self.thesis_styles(profile),
            pages: self.thesis_pages(profile, sel),
            ..ApplySummary::default()
        };
        // Paragraphs, last first so indexes stay valid while chapter
        // numbers merge with their titles.
        let o = detect::analyze(self, profile);
        for i in (0..self.paragraphs.len()).rev() {
            match &o.roles[i] {
                r if r.heading_level().is_some() => {
                    if self.fix_heading(profile, &o, i) {
                        s.headings += 1;
                    }
                }
                Role::Caption(_) => {
                    if self.fix_caption(profile, &o, i) {
                        s.captions += 1;
                    }
                }
                _ => {
                    let a = self.fix_fonts(profile, &o, i);
                    let b = self.fix_paragraph(profile, &o, i);
                    let c = self.fix_compact(profile, &o, i);
                    if a || b || c {
                        s.paragraphs += 1;
                    }
                }
            }
        }
        // Indexes before the first heading and in the approval page are
        // the same still (headings merge and contents go in after them).
        for &(i, before, after) in &front_space {
            let Some(p) = self.paragraphs.get(i) else {
                continue;
            };
            let rp = self.resolve_para(p);
            let tw = |pt: f32| (pt * 20.0).round().max(0.0) as u32;
            let mut q = p.clone();
            if tw(rp.space_before_pt) != before {
                q.props.before = Some(before);
            }
            if tw(rp.space_after_pt) != after {
                q.props.after = Some(after);
            }
            if q != *p {
                self.paragraphs[i] = q;
            }
        }
        s.moved = self.move_captions(profile, None);
        let o = detect::analyze(self, profile);
        for i in 0..self.paragraphs.len() {
            if self.fix_figure(&o, i) {
                s.paragraphs += 1;
            }
        }
        s.fitted = self.fit_wide(profile, None);
        // Headings that start their page by themselves (Heading 1 with a
        // page break before): typed page breaks before them would leave
        // blank pages.
        if profile.headings.chapter_new_page {
            let o = detect::analyze(self, profile);
            for i in (1..self.paragraphs.len()).rev() {
                if o.roles[i].heading_level() == Some(1) {
                    self.drop_breaks_before(i);
                }
            }
        }
        for part in [PartKind::Contents, PartKind::Tables, PartKind::Figures] {
            if self.insert_contents(profile, part, false) {
                s.contents += 1;
            }
        }
        s.page_numbers = self.thesis_page_numbers(profile, false, &mut s.kept);
        self.set_thesis_profile(Some(profile.clone()));
        self.update_all_fields(cx, lay_out);
        let after = self.clamp_selection(sel);
        s.changed = self.group_end(g, after);
        s
    }

    /// Apply checker fixes (one, or all of a kind): one undo step. Returns
    /// how many changed something.
    pub fn fix_thesis(
        &mut self,
        profile: &Profile,
        fixes: &[Fix],
        sel: Selection,
        cx: &FieldContext,
        lay_out: &mut dyn FnMut(&Document) -> Box<dyn PageLookup>,
    ) -> usize {
        let g = self.group_begin(sel);
        let mut n = 0;
        let mut paras: Vec<Fix> = fixes
            .iter()
            .copied()
            .filter(|f| f.para().is_some())
            .collect();
        paras.sort_by_key(|f| std::cmp::Reverse(f.para()));
        paras.dedup();
        // The style definitions first: text set back to its style then
        // follows the profile.
        if paras.iter().any(|f| {
            matches!(
                f,
                Fix::Heading(_) | Fix::Caption(_) | Fix::Fonts(_) | Fix::Paragraph(_)
            )
        }) {
            self.thesis_styles(profile);
        }
        let o = detect::analyze(self, profile);
        for f in &paras {
            let done = match *f {
                Fix::Fonts(i) => self.fix_fonts(profile, &o, i),
                Fix::Paragraph(i) => self.fix_paragraph(profile, &o, i),
                Fix::Heading(i) => self.fix_heading(profile, &o, i),
                Fix::Caption(i) => self.fix_caption(profile, &o, i),
                Fix::DoubleSpace(i) => self.fix_double_space(i),
                Fix::AppendixNumber(i) => self.fix_appendix_number(profile, &o, i),
                _ => false,
            };
            n += usize::from(done);
        }
        let mut fields = paras
            .iter()
            .any(|f| matches!(f, Fix::Caption(_) | Fix::Heading(_)));
        // Captions moved last first (a move shifts only the paragraphs
        // between the caption and its table or figure).
        let mut moves: Vec<usize> = fixes
            .iter()
            .filter_map(|f| match f {
                Fix::MoveCaption(k) => Some(*k),
                _ => None,
            })
            .collect();
        moves.sort_unstable_by(|a, b| b.cmp(a));
        moves.dedup();
        for k in moves {
            let n_moved = self.move_captions(profile, Some(k));
            n += n_moved;
            fields |= n_moved > 0;
        }
        let mut kept = Vec::new();
        for f in fixes
            .iter()
            .filter(|f| f.para().is_none() && !matches!(f, Fix::MoveCaption(_)))
        {
            let done = match f {
                Fix::Page => self.thesis_pages(profile, sel) > 0,
                Fix::InsertContents(k) => {
                    fields = true;
                    self.insert_contents(profile, *k, true)
                }
                Fix::UpdateFields => {
                    fields = true;
                    true
                }
                Fix::PageNumbers => self.thesis_page_numbers(profile, true, &mut kept),
                Fix::FitWidth(i) => self.fit_wide(profile, Some(*i)) > 0,
                Fix::SortBibliography => self.sort_bibliography(profile),
                _ => false,
            };
            n += usize::from(done);
        }
        if fields {
            self.update_all_fields(cx, lay_out);
        }
        let after = self.clamp_selection(sel);
        self.group_end(g, after);
        n
    }

    /// Replace each placeholder (`[NIM]`) with its value in the body and
    /// its tables: one undo step. Returns how many places.
    pub fn fill_placeholders(&mut self, pairs: &[(String, String)], sel: Selection) -> usize {
        let g = self.group_begin(sel);
        let mut n = 0;
        for (ph, v) in pairs {
            if ph.is_empty() {
                continue;
            }
            let ranges: Vec<(usize, std::ops::Range<usize>)> = self
                .paragraphs
                .iter()
                .enumerate()
                .flat_map(|(i, p)| {
                    p.text
                        .match_indices(ph.as_str())
                        .map(move |(at, m)| (i, at..at + m.len()))
                })
                .collect();
            if ranges.is_empty() {
                continue;
            }
            n += ranges.len();
            self.replace_ranges(&ranges, v, sel);
        }
        let after = self.clamp_selection(sel);
        self.group_end(g, after);
        n
    }

    /// The fixes for every finding of `issues` that has one.
    pub fn thesis_fixes(issues: &[Issue]) -> Vec<Fix> {
        let mut v: Vec<Fix> = issues.iter().filter_map(|i| i.fix).collect();
        v.dedup();
        v
    }

    fn update_all_fields(
        &mut self,
        cx: &FieldContext,
        lay_out: &mut dyn FnMut(&Document) -> Box<dyn PageLookup>,
    ) {
        if self.fields().is_empty() {
            return;
        }
        let all = Selection {
            anchor: Position::default(),
            head: self.end(),
        };
        self.update_fields(all, cx, lay_out);
    }

    // ── styles and pages ──────────────────────────────────────────────────

    /// The style definitions the profile asks for; returns how many.
    fn thesis_styles(&mut self, profile: &Profile) -> usize {
        let t = &profile.text;
        let font = crate::xml::escape(&t.font);
        let fonts = format!(
            "<w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\" w:eastAsia=\"{font}\" w:cs=\"{font}\"/>"
        );
        let sz = hp(t.size_pt);
        let size = [
            format!("<w:sz w:val=\"{sz}\"/>"),
            format!("<w:szCs w:val=\"{sz}\"/>"),
        ];
        let line = line240(t.line_spacing);
        let black = "<w:color w:val=\"000000\"/>";
        let width = {
            let g = profile.geometry();
            g.width.saturating_sub(g.margin_left + g.margin_right)
        };
        let mut edits = vec![
            StyleEdit::defaults()
                .r(fonts.clone())
                .r(size[0].clone())
                .r(size[1].clone()),
        ];
        let normal = self.style_id_named("Normal", "Normal");
        let mut n = StyleEdit::paragraph(&normal, "Normal")
            .p(format!(
                "<w:spacing w:before=\"0\" w:after=\"{}\" w:line=\"{line}\" w:lineRule=\"auto\"/>",
                (t.space_after_pt * 20.0).round() as i64
            ))
            .p(format!("<w:ind w:firstLine=\"{}\"/>", tw(t.first_line_cm)))
            .r(fonts.clone())
            .r(size[0].clone())
            .r(size[1].clone());
        n.based_on = None;
        if t.justify {
            n = n.p("<w:jc w:val=\"both\"/>");
        }
        edits.push(n);
        let h = &profile.headings;
        let id1 = self.style_id_named("heading 1", "Heading1");
        let mut h1 = StyleEdit::paragraph(&id1, "heading 1")
            .p("<w:keepNext/>")
            .p("<w:keepLines/>")
            .p(format!(
                "<w:spacing w:before=\"0\" w:after=\"{}\" w:line=\"{line}\" w:lineRule=\"auto\"/>",
                (t.size_pt * 2.0 * 20.0).round() as i64
            ))
            .p("<w:ind w:left=\"0\" w:firstLine=\"0\"/>")
            .p("<w:jc w:val=\"center\"/>")
            .p("<w:outlineLvl w:val=\"0\"/>")
            .r(fonts.clone())
            .r("<w:b/>")
            .r("<w:bCs/>")
            .r("<w:i w:val=\"0\"/>")
            .r(black)
            .r(format!("<w:sz w:val=\"{}\"/>", hp(h.chapter_size_pt)))
            .r(format!("<w:szCs w:val=\"{}\"/>", hp(h.chapter_size_pt)));
        h1.next = Some(normal.clone());
        if h.chapter_new_page {
            h1 = h1.p("<w:pageBreakBefore/>");
        } else {
            h1 = h1.without("pageBreakBefore");
        }
        edits.push(h1);
        for level in 2..=4u8 {
            let id = self.style_id_named(&format!("heading {level}"), &format!("Heading{level}"));
            let mut e = StyleEdit::paragraph(&id, &format!("heading {level}"))
                .p("<w:keepNext/>")
                .p("<w:keepLines/>")
                .p(format!(
                    "<w:spacing w:before=\"{}\" w:after=\"0\" w:line=\"{line}\" w:lineRule=\"auto\"/>",
                    (t.size_pt * 20.0).round() as i64
                ))
                .p("<w:ind w:left=\"0\" w:firstLine=\"0\"/>")
                .p("<w:jc w:val=\"left\"/>")
                .p(format!("<w:outlineLvl w:val=\"{}\"/>", level - 1))
                .r(fonts.clone())
                .r("<w:i w:val=\"0\"/>")
                .r(black)
                .r(size[0].clone())
                .r(size[1].clone())
                .without("pageBreakBefore");
            e = if h.sub_bold {
                e.r("<w:b/>").r("<w:bCs/>")
            } else {
                e.r("<w:b w:val=\"0\"/>")
            };
            e.next = Some(normal.clone());
            edits.push(e);
        }
        let cap = self.style_id_named("caption", "Caption");
        let mut c = StyleEdit::paragraph(&cap, "caption")
            .p("<w:spacing w:before=\"120\" w:after=\"120\" w:line=\"240\" w:lineRule=\"auto\"/>")
            .p("<w:ind w:left=\"0\" w:firstLine=\"0\"/>")
            .p("<w:jc w:val=\"center\"/>")
            .r(fonts.clone())
            .r("<w:b w:val=\"0\"/>")
            .r("<w:i w:val=\"0\"/>")
            .r(black)
            .r(size[0].clone())
            .r(size[1].clone());
        c.next = Some(normal.clone());
        edits.push(c);
        for (k, (name, id)) in [
            ("toc 1", "TOC1"),
            ("toc 2", "TOC2"),
            ("toc 3", "TOC3"),
            ("toc 4", "TOC4"),
            ("table of figures", "TableofFigures"),
        ]
        .into_iter()
        .enumerate()
        {
            let sid = self.style_id_named(name, id);
            let left = if k < 4 { k as i64 * 440 } else { 0 };
            edits.push(
                StyleEdit::paragraph(&sid, name)
                    .p(format!(
                        "<w:tabs><w:tab w:val=\"right\" w:leader=\"dot\" w:pos=\"{width}\"/></w:tabs>"
                    ))
                    .p("<w:spacing w:before=\"0\" w:after=\"60\" w:line=\"360\" w:lineRule=\"auto\"/>")
                    .p(format!("<w:ind w:left=\"{left}\" w:firstLine=\"0\"/>"))
                    .p("<w:jc w:val=\"left\"/>")
                    .r(fonts.clone())
                    .r(size[0].clone())
                    .r(size[1].clone()),
            );
        }
        let b = &profile.bibliography;
        let bib = self.style_id_named("Bibliography", "Bibliography");
        edits.push(
            StyleEdit::paragraph(&bib, "Bibliography")
                .p(format!(
                    "<w:spacing w:before=\"0\" w:after=\"{}\" w:line=\"{}\" w:lineRule=\"auto\"/>",
                    (b.space_after_pt * 20.0).round() as i64,
                    line240(b.line_spacing)
                ))
                .p(format!(
                    "<w:ind w:left=\"{}\" w:hanging=\"{}\"/>",
                    tw(b.hanging_cm),
                    tw(b.hanging_cm)
                ))
                .p("<w:jc w:val=\"left\"/>")
                .r(fonts.clone())
                .r(size[0].clone())
                .r(size[1].clone()),
        );
        let count = edits.len();
        for e in edits {
            self.edit_style(e);
        }
        count
    }

    /// Paper and margins of every portrait section (and the header and
    /// footer distances); returns how many sections changed.
    fn thesis_pages(&mut self, profile: &Profile, sel: Selection) -> usize {
        let want = profile.geometry();
        let mut n = 0;
        let sections = self.sections();
        for (si, s) in sections.iter().enumerate() {
            let g = s.props.page;
            if g.width > g.height {
                // A landscape page: the turned paper size.
                let turned = crate::PageGeometry {
                    width: want.height,
                    height: want.width,
                    ..g
                };
                if turned != g {
                    self.set_section_page(s.paras.start, turned, sel);
                    n += 1;
                }
                continue;
            }
            if g != want {
                self.set_section_page(s.paras.start, want, sel);
                n += 1;
            }
            let (h, f) = (
                tw(profile.page.header_cm) as u32,
                tw(profile.page.footer_cm) as u32,
            );
            let now = &self.sections()[si].props;
            if now.header_dist != h || now.footer_dist != f {
                self.set_hf_distances(si, h, f, sel);
            }
        }
        n
    }

    // ── paragraphs ────────────────────────────────────────────────────────

    /// Put paragraph `i` (a heading) in its Heading style; chapter
    /// headings get their number and title in one paragraph.
    fn fix_heading(&mut self, profile: &Profile, o: &Outline, i: usize) -> bool {
        let Some(role) = o.roles.get(i) else {
            return false;
        };
        let Some(level) = role.heading_level() else {
            return false;
        };
        let style = self.style_id_named(&format!("heading {level}"), &format!("Heading{level}"));
        let h = &profile.headings;
        let upper = |s: &str| {
            if h.chapter_upper && s.to_uppercase().len() == s.len() {
                s.to_uppercase()
            } else {
                s.to_owned()
            }
        };
        let old = self.paragraphs[i].clone();
        let mut remove_next = false;
        let new_text = match role {
            Role::Chapter { number, .. } | Role::ChapterNumber { number } => {
                let title = match role {
                    Role::Chapter { title, .. } => title.clone(),
                    _ if o.roles.get(i + 1) == Some(&Role::ChapterTitle) => {
                        remove_next = true;
                        line_text(&self.paragraphs[i + 1])
                    }
                    _ => String::new(),
                };
                let head = format!("{} {}", h.chapter_word, profile.chapter_label(*number));
                let sep = if h.chapter_two_lines {
                    LINE_BREAK.to_string()
                } else {
                    " ".into()
                };
                Some(if title.is_empty() {
                    head
                } else {
                    format!("{head}{sep}{}", upper(&title))
                })
            }
            Role::Part(_) if line_text(&old) != upper(&line_text(&old)) => {
                Some(upper(&line_text(&old)))
            }
            _ => None,
        };
        let mut p = match new_text {
            Some(t) if t != old.text.replace(OBJECT, "") => rebuilt(&old, &style, &t),
            _ => old.clone(),
        };
        p.props.style = Some(style);
        clear_para_direct(&mut p);
        clear_run_direct(&mut p);
        // A page break typed at its start: the style starts the page.
        if p.text.starts_with(PAGE_BREAK) && profile.headings.chapter_new_page {
            p.delete(0..PAGE_BREAK.len_utf8());
        }
        if remove_next {
            // The title paragraph's section break (if any) stays.
            if let Some(sp) = para_sect(&self.paragraphs[i + 1]).map(str::to_owned) {
                p.props.extras.remove("sectPr");
                p.props.extras.push(&sp);
            }
            self.paragraphs.remove(i + 1);
        }
        if p == old && !remove_next {
            return false;
        }
        self.paragraphs[i] = p;
        true
    }

    /// Number caption `i` with fields and put it in the Caption style.
    fn fix_caption(&mut self, profile: &Profile, o: &Outline, i: usize) -> bool {
        let Some(Role::Caption(c)) = o.roles.get(i) else {
            return false;
        };
        let old = self.paragraphs[i].clone();
        let style = self.style_id_named("caption", "Caption");
        let caps = &profile.captions;
        let label = if c.table { &caps.table } else { &caps.figure };
        let mut p = if c.field && (!caps.per_chapter || o.chapter[i] == c.chapter) {
            old.clone()
        } else {
            let seq: String = label.chars().filter(|c| c.is_alphanumeric()).collect();
            let rp = RunProps::default();
            let mut q = rebuilt(&old, &style, "");
            let prefix = match (caps.per_chapter, o.chapter[i]) {
                (true, Some(ch)) => format!("{label} {ch}{}", caps.separator),
                _ => format!("{label} "),
            };
            q.push(&prefix, rp.clone());
            let instr = if caps.per_chapter {
                format!(" SEQ {seq} \\* ARABIC \\s 1 ")
            } else {
                format!(" SEQ {seq} \\* ARABIC ")
            };
            q.push_object(
                Object::Field(Arc::new(crate::fields::complex_begin(&instr, true))),
                rp.clone(),
                None,
            );
            q.push(&c.number.to_string(), rp.clone());
            q.push_object(Object::Field(Arc::new(FieldMark::end())), rp.clone(), None);
            if !c.title.is_empty() {
                q.push(&format!(" {}", c.title), rp);
            }
            q
        };
        p.props.style = Some(style);
        clear_para_direct(&mut p);
        clear_run_direct(&mut p);
        // Above its table or figure: kept on the page with it.
        if object_follows(&self.paragraphs, i) {
            p.props.extras.push("<w:keepNext/>");
        }
        if p == old {
            return false;
        }
        self.paragraphs[i] = p;
        true
    }

    /// Paragraphs that keep single spacing (or the profile's table
    /// spacing) when the body text is double spaced: table cells, the title
    /// page and the approval page (its signature blocks). Their first line
    /// isn't indented either. Returns whether it changed.
    fn fix_compact(&mut self, profile: &Profile, o: &Outline, i: usize) -> bool {
        let Some(p) = self.paragraphs.get(i) else {
            return false;
        };
        let lines = if p.cell.is_some() {
            profile.text.table_line_spacing
        } else if compact_front(o, i) {
            1.0
        } else {
            return false;
        };
        let rp = self.resolve_para(p);
        let mut q = p.clone();
        let line_ok = match rp.line {
            crate::style::ResolvedLine::Multiple(m) => (m - lines).abs() <= 0.05,
            // Exact or at-least spacing set on purpose stays.
            _ => true,
        };
        if !line_ok {
            q.props.line = Some(LineSpacing {
                line: line240(lines),
                rule: LineRule::Auto,
            });
        }
        if rp.first_line_pt > 0.5 && q.props.indent.first.is_none() {
            q.props.indent.first = Some(0);
        }
        if q == *p {
            return false;
        }
        self.paragraphs[i] = q;
        true
    }

    /// A picture's paragraph in a chapter: centred, single spaced (double
    /// spacing makes a picture's line taller), not indented, and kept with
    /// its caption when the caption is below it.
    fn fix_figure(&mut self, o: &Outline, i: usize) -> bool {
        let Some(p) = self.paragraphs.get(i) else {
            return false;
        };
        if p.cell.is_some() || o.chapter[i].is_none() || !detect::is_figure(p) {
            return false;
        }
        let rp = self.resolve_para(p);
        let mut q = p.clone();
        if !matches!(rp.line, crate::style::ResolvedLine::Multiple(m) if (m - 1.0).abs() <= 0.05) {
            q.props.line = Some(LineSpacing {
                line: 240,
                rule: LineRule::Auto,
            });
        }
        if rp.first_line_pt.abs() > 0.5 {
            q.props.indent.first = Some(0);
        }
        if rp.align != crate::model::Align::Center {
            q.props.align = Some(crate::model::Align::Center);
            q.props.extras.remove("jc");
        }
        let caption_below = matches!(
            next_filled(&self.paragraphs, o, i),
            Some(k) if matches!(&o.roles[k], Role::Caption(c) if !c.table)
        );
        let keeps = q
            .props
            .extras
            .iter()
            .any(|x| crate::model::element_name(x) == "keepNext");
        if caption_below && !keeps {
            q.props.extras.push("<w:keepNext/>");
        }
        if q == *p {
            return false;
        }
        self.paragraphs[i] = q;
        true
    }

    /// An appendix title's number as the profile numbers appendices
    /// ("LAMPIRAN 3" for the third).
    fn fix_appendix_number(&mut self, profile: &Profile, o: &Outline, i: usize) -> bool {
        let Some((_, have, want)) = check::appendix_numbers(self, profile, o)
            .into_iter()
            .find(|a| a.0 == i)
        else {
            return false;
        };
        let p = &self.paragraphs[i];
        // The number's place: the first word after the appendix word.
        let first_end = p
            .text
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(p.text.len(), |(k, _)| k);
        let Some(rel) = p.text[first_end..].find(have.as_str()) else {
            return false;
        };
        let from = first_end + rel;
        let props = p.props_at(from);
        let mut q = p.clone();
        q.delete(from..from + have.len());
        q.insert(from, &want, props);
        q.normalize();
        self.paragraphs[i] = q;
        true
    }

    /// Captions on the wrong side of their table or figure moved (the one
    /// at paragraph `only`, or all): above tables and below figures, or as
    /// the profile says. Returns how many moved.
    fn move_captions(&mut self, profile: &Profile, only: Option<usize>) -> usize {
        let mut n = 0;
        loop {
            let o = detect::analyze(self, profile);
            let wrong = check::misplaced_captions(self, profile, &o);
            let next = match only {
                Some(k) => wrong.into_iter().find(|m| m.caption == k),
                None => wrong.into_iter().last(),
            };
            let Some(m) = next else { break };
            let mut cap = self.paragraphs[m.caption].clone();
            // A section break it ends stays where it was.
            let sect = para_sect(&cap).map(str::to_owned);
            if let Some(x) = &sect {
                cap.props.extras.remove("sectPr");
                let mut keep = Paragraph::default();
                keep.props.extras.push(x);
                self.paragraphs[m.caption] = keep;
            } else {
                self.paragraphs.remove(m.caption);
            }
            let removed = sect.is_none();
            let mut to = m.to;
            if removed && to > m.caption {
                to -= 1;
            }
            let follows = to < self.paragraphs.len() && {
                let q = &self.paragraphs[to];
                q.cell.is_some() || detect::is_figure(q)
            };
            cap.props.extras.remove("keepNext");
            if follows {
                cap.props.extras.push("<w:keepNext/>");
            }
            self.paragraphs.insert(to, cap);
            n += 1;
            if only.is_some() || n > 500 {
                break;
            }
        }
        n
    }

    /// Tables and pictures wider than the text area made as wide as it
    /// (the table starting at paragraph `only`, or the pictures in it, or
    /// all of them): columns keep their proportions, pictures their aspect.
    /// Tables whose width is a percentage of the page follow it anyway.
    /// Returns how many changed.
    fn fit_wide(&mut self, profile: &Profile, only: Option<usize>) -> usize {
        let mut n = 0;
        for w in check::too_wide(self, profile) {
            if only.is_some_and(|k| k != w.para) {
                continue;
            }
            match w.table {
                Some(id) => {
                    let Some(t) = self.tables.get(&id) else {
                        continue;
                    };
                    let mut t = t.clone();
                    let avail = w.text_width.saturating_sub(t.indent.max(0) as u32);
                    let widths = t.column_widths(avail);
                    let total: u32 = widths.iter().sum();
                    if total == 0 {
                        continue;
                    }
                    let f = avail as f64 / total as f64;
                    let scale = |v: u32| ((v as f64 * f).floor() as u32).max(1);
                    t.grid = widths.iter().map(|&v| scale(v)).collect();
                    for row in &mut t.rows {
                        for c in &mut row.cells {
                            if let Some(cw) = c.width {
                                c.tc_pr = Some(
                                    crate::edit::with_tcw(c.tc_pr.as_deref(), scale(cw)).into(),
                                );
                                c.refresh();
                            }
                        }
                    }
                    if let Some(x) = t.tbl_pr.clone() {
                        let dxa = crate::xml::parse(&x)
                            .and_then(|e| e.child("tblW").map(|c| c.attr("type") == Some("dxa")))
                            .unwrap_or(false);
                        if dxa {
                            let new: u32 = t.grid.iter().sum();
                            t.tbl_pr = Some(
                                crate::table_props::set_tbl_pr_child(
                                    &x,
                                    "tblW",
                                    Some(format!("<w:tblW w:w=\"{new}\" w:type=\"dxa\"/>")),
                                )
                                .into(),
                            );
                        }
                    }
                    self.tables.insert(id, t);
                    n += 1;
                }
                None => {
                    let avail = w.text_width as i64 * 635;
                    let mut p = self.paragraphs[w.para].clone();
                    let mut changed = false;
                    for run in &mut p.runs {
                        let Some(Object::Image(img)) = &run.object else {
                            continue;
                        };
                        if img.cx <= avail || img.cx <= 0 {
                            continue;
                        }
                        let mut im = (**img).clone();
                        let cy = (img.cy as f64 * avail as f64 / img.cx as f64).round() as i64;
                        if let Some(x) = &im.xml {
                            let x = x
                                .replace(&format!("cx=\"{}\"", img.cx), &format!("cx=\"{avail}\""))
                                .replace(&format!("cy=\"{}\"", img.cy), &format!("cy=\"{cy}\""));
                            im.xml = Some(x.into());
                        }
                        im.cx = avail;
                        im.cy = cy;
                        run.object = Some(Object::Image(Arc::new(im)));
                        changed = true;
                    }
                    if changed {
                        self.paragraphs[w.para] = p;
                        n += 1;
                    }
                }
            }
        }
        n
    }

    /// The bibliography's typed entries in alphabetical order (each keeps
    /// its formatting; empty lines between them stay). Not for a
    /// bibliography field: Refresh Citations sorts that. Returns whether
    /// it changed.
    fn sort_bibliography(&mut self, profile: &Profile) -> bool {
        let o = detect::analyze(self, profile);
        let Some(slots) = check::unsorted_bibliography(self, profile, &o) else {
            return false;
        };
        let mut entries: Vec<Paragraph> =
            slots.iter().map(|&k| self.paragraphs[k].clone()).collect();
        entries.sort_by_key(|p| check::bib_sort_key(&line_text(p)));
        for (k, mut p) in slots.iter().copied().zip(entries) {
            // A section break stays with its place.
            p.props.extras.remove("sectPr");
            if let Some(x) = para_sect(&self.paragraphs[k]).map(str::to_owned) {
                p.props.extras.push(&x);
            }
            self.paragraphs[k] = p;
        }
        true
    }

    /// Fonts and sizes set by hand that the profile doesn't allow go back
    /// to the style's; returns whether it changed.
    fn fix_fonts(&mut self, profile: &Profile, o: &Outline, i: usize) -> bool {
        let Some(role) = o.roles.get(i) else {
            return false;
        };
        if matches!(role, Role::Contents | Role::Empty) {
            return false;
        }
        let sized = o.chapter[i].is_some() && self.paragraphs[i].cell.is_none();
        let old = self.paragraphs[i].clone();
        let mut p = old.clone();
        let allowed = |f: &str| {
            f.eq_ignore_ascii_case(&profile.text.font)
                || profile
                    .text
                    .other_fonts
                    .iter()
                    .any(|o| f.eq_ignore_ascii_case(o))
        };
        let size = profile.text.size_pt;
        #[allow(clippy::needless_range_loop)]
        for k in 0..p.runs.len() {
            if p.runs[k].object.is_some() {
                continue;
            }
            let r = self.resolve_run(&p, &p.runs[k].props);
            if !allowed(&r.font) {
                let run = &mut p.runs[k].props;
                run.fonts = Fonts::default();
                run.extras.remove("rFonts");
                if !allowed(&self.resolve_run(&p, &p.runs[k].props).font) {
                    p.runs[k].props.fonts = Fonts::family(&profile.text.font);
                }
            }
            let raised = p.runs[k]
                .props
                .extras
                .iter()
                .any(|x| crate::model::element_name(x) == "vertAlign");
            if sized && !raised {
                let r = self.resolve_run(&p, &p.runs[k].props);
                if (r.size_pt - size).abs() > 0.26 {
                    let run = &mut p.runs[k].props;
                    run.size = None;
                    run.extras.remove("szCs");
                    if (self.resolve_run(&p, &p.runs[k].props).size_pt - size).abs() > 0.26 {
                        p.runs[k].props.size = Some(hp(size));
                    }
                }
            }
        }
        p.normalize();
        if p == old {
            return false;
        }
        self.paragraphs[i] = p;
        true
    }

    /// A body paragraph's spacing, first-line indent and alignment as the
    /// profile says (from the style; set directly when its style differs).
    fn fix_paragraph(&mut self, profile: &Profile, o: &Outline, i: usize) -> bool {
        let Some(role) = o.roles.get(i) else {
            return false;
        };
        let old = self.paragraphs[i].clone();
        let mut p = old.clone();
        if *role == Role::Reference {
            p.props.style = Some(self.style_id_named("Bibliography", "Bibliography"));
            clear_para_direct(&mut p);
        } else if o.is_body(i) && p.cell.is_none() {
            let rp = self.resolve_para(&p);
            if rp.num.is_some()
                || rp.align == crate::model::Align::Center
                || detect::is_figure(&p)
                || p.word_count() < 6
            {
                return false;
            }
            let quote = rp.indent_left_pt >= 0.5 * PT_PER_CM;
            p.props.before = None;
            p.props.after = None;
            p.props.line = None;
            p.props.align = None;
            p.props.extras.remove("jc");
            if !quote {
                p.props.indent.first = None;
                p.props.indent.left = None;
            }
            if p.props
                .extras
                .iter()
                .any(|x| crate::model::element_name(x) == "spacing")
            {
                p.props.extras.remove("spacing");
            }
            if !quote
                && p.props
                    .extras
                    .iter()
                    .any(|x| crate::model::element_name(x) == "ind")
            {
                p.props.extras.remove("ind");
            }
            // The paragraph's style may still say otherwise.
            let rp = self.resolve_para(&p);
            let want = profile.text.line_spacing;
            if !matches!(rp.line, crate::style::ResolvedLine::Multiple(m) if (m - want).abs() <= 0.05)
            {
                p.props.line = Some(LineSpacing {
                    line: line240(want),
                    rule: LineRule::Auto,
                });
            }
            if !quote && (rp.first_line_pt / PT_PER_CM - profile.text.first_line_cm).abs() > 0.06 {
                p.props.indent.first = Some(tw(profile.text.first_line_cm) as i32);
            }
            if profile.text.justify && rp.align != crate::model::Align::Justify {
                p.props.align = Some(crate::model::Align::Justify);
            }
        } else {
            return false;
        }
        if p == old {
            return false;
        }
        self.paragraphs[i] = p;
        true
    }

    fn fix_double_space(&mut self, i: usize) -> bool {
        let Some(p) = self.paragraphs.get(i) else {
            return false;
        };
        let mut q = p.clone();
        let text = q.text.clone();
        let lead = text.len() - text.trim_start().len();
        let tail = text.trim_end().len();
        // Back to front so earlier offsets stay valid.
        let mut spans = Vec::new();
        let b = text.as_bytes();
        let mut k = lead;
        while k < tail {
            if b[k] == b' ' {
                let s = k;
                while k < tail && b[k] == b' ' {
                    k += 1;
                }
                if k - s > 1 {
                    spans.push(s + 1..k);
                }
            } else {
                k += 1;
            }
        }
        if spans.is_empty() {
            return false;
        }
        for r in spans.into_iter().rev() {
            q.delete(r);
        }
        self.paragraphs[i] = q;
        true
    }

    // ── contents ──────────────────────────────────────────────────────────

    /// A table of contents (or list) after the title of `part`, when the
    /// document has the title but no such field. `always`: also when there
    /// is nothing to list yet.
    fn insert_contents(&mut self, profile: &Profile, part: PartKind, always: bool) -> bool {
        let o = detect::analyze(self, profile);
        if o.body_start.is_none() {
            return false;
        }
        let Some(at) = o.roles.iter().position(|r| *r == Role::Part(part)) else {
            return false;
        };
        let kind = match part {
            PartKind::Contents => None,
            PartKind::Tables => Some(true),
            PartKind::Figures => Some(false),
            _ => return false,
        };
        let spans = crate::fields::spans(&self.paragraphs);
        if spans
            .iter()
            .any(|s| s.kind() == "TOC" && check::toc_kind(profile, &s.instr) == kind)
        {
            return false;
        }
        if let Some(table) = kind
            && !always
            && !o
                .roles
                .iter()
                .any(|r| matches!(r, Role::Caption(c) if c.table == table))
        {
            return false;
        }
        let instr = match kind {
            None => format!(" TOC \\o \"1-{}\" \\h \\z \\u ", profile.headings.levels),
            Some(t) => {
                let label = if t {
                    &profile.captions.table
                } else {
                    &profile.captions.figure
                };
                let seq: String = label.chars().filter(|c| c.is_alphanumeric()).collect();
                format!(" TOC \\h \\z \\c \"{seq}\" ")
            }
        };
        let rp = RunProps::default();
        let mut p = Paragraph::default();
        p.push_object(
            Object::Field(Arc::new(crate::fields::complex_begin(&instr, true))),
            rp.clone(),
            None,
        );
        p.push(" ", rp.clone());
        p.push_object(Object::Field(Arc::new(FieldMark::end())), rp, None);
        // After the title, before what follows it (an empty paragraph left
        // for it is used).
        // A contents typed by hand under the title goes: the field
        // replaces it.
        let next = at + 1;
        let mut typed = next;
        while typed < self.paragraphs.len()
            && o.roles.get(typed) == Some(&Role::Contents)
            && !o.contents.iter().any(|r| r.contains(&typed))
            && detect::typed_contents_line(&self.paragraphs[typed])
        {
            typed += 1;
        }
        if typed > next {
            self.paragraphs.drain(next..typed);
        }
        if self
            .paragraphs
            .get(next)
            .is_some_and(|q| q.cell.is_none() && q.text.is_empty() && para_sect(q).is_none())
        {
            let style = self.paragraphs[next].props.style.clone();
            p.props.style = style;
            self.paragraphs[next] = p;
        } else {
            self.paragraphs.insert(next, p);
        }
        true
    }

    /// Page breaks typed before paragraph `u` (a heading that starts its
    /// page by itself) go: a break-only paragraph before it, a break ending
    /// the paragraph before, one starting it. Returns its index after.
    fn drop_breaks_before(&mut self, u: usize) -> usize {
        let mut k = u;
        while k > 0 && break_only(&self.paragraphs[k - 1]) {
            self.paragraphs.remove(k - 1);
            k -= 1;
        }
        if k > 0 {
            let p = &mut self.paragraphs[k - 1];
            if p.cell.is_none() && para_sect(p).is_none() {
                let t = p.text.trim_end_matches([PAGE_BREAK, ' ']);
                if t.len() < p.text.len() && p.text[t.len()..].contains(PAGE_BREAK) {
                    let from = t.len();
                    let to = p.text.len();
                    p.delete(from..to);
                }
            }
        }
        if self.paragraphs[k].text.starts_with(PAGE_BREAK) {
            self.paragraphs[k].delete(0..PAGE_BREAK.len_utf8());
        }
        k
    }

    // ── sections and page numbers ─────────────────────────────────────────

    /// Sections and page numbers as the profile says: the front matter
    /// numbered i, ii, iii (no number on the title page), each chapter (and
    /// the bibliography and appendices) a section of its own whose first
    /// page has its number where the profile says, numbered 1, 2, 3 from
    /// the first chapter. Only when the check finds them wrong, unless
    /// `always`. Returns whether anything changed.
    fn thesis_page_numbers(
        &mut self,
        profile: &Profile,
        always: bool,
        kept: &mut Vec<KeptHf>,
    ) -> bool {
        let o = detect::analyze(self, profile);
        if o.body_start.is_none() {
            return false;
        }
        if !always {
            let mut issues = Vec::new();
            check::page_numbers_into(self, profile, &o, &mut issues);
            if issues.is_empty() {
                return false;
            }
        }
        // The headers and footers the pages show now: their content is kept
        // (only the page number is placed as the profile says).
        let old = {
            let secs = self.sections();
            let body = self.section_of(o.body_start.unwrap_or(0));
            let at = |si: usize, kind: HfKind, ty: HfType| {
                let ty = if ty == HfType::First && !secs[si].props.title_page {
                    HfType::Default
                } else {
                    ty
                };
                self.story_index_for(&secs, si, kind, ty)
            };
            let both =
                |si: usize, ty: HfType| [at(si, HfKind::Header, ty), at(si, HfKind::Footer, ty)];
            OldHf {
                front: both(0, HfType::Default),
                body: both(body, HfType::Default),
                body_first: both(body, HfType::First),
            }
        };
        let mut seen = std::collections::HashSet::new();
        // Page breaks before units: the sections start the pages.
        let units = o.units();
        for &u in units.iter().rev() {
            if u == 0 {
                continue;
            }
            let k = self.drop_breaks_before(u);
            // A table right before: an empty paragraph ends the section.
            if k > 0 && self.paragraphs[k - 1].cell.is_some() {
                self.paragraphs.insert(k, Paragraph::default());
            }
        }
        let o = detect::analyze(self, profile);
        let units = o.units();
        let Some(&first) = units.first() else {
            return false;
        };
        let bounds: Vec<usize> = units.iter().filter(|&&u| u > 0).map(|u| u - 1).collect();
        // Every section break: the old ones keep their place (a landscape
        // page), losing their own headers, footers and numbering; the
        // boundaries get one.
        let clean = |xml: &str| -> String {
            let mut x = xml.to_owned();
            for name in ["headerReference", "footerReference", "titlePg", "pgNumType"] {
                x = crate::page::set_sect_child(&x, name, |_| true, None);
            }
            x
        };
        let body_xml = self
            .body_sect
            .clone()
            .unwrap_or_else(|| crate::section::default_sect_pr(&self.page));
        for b in &bounds {
            if para_sect(&self.paragraphs[*b]).is_none() {
                let now = self.sections();
                let si = self.section_of(*b);
                let mut src = self.sect_xml(&now, si);
                // The last section's size and margins are the document's
                // page, not its sectPr's.
                if now[si].at == crate::section::SectAt::Body {
                    src = crate::page::update_sect_pr(&src, &self.page);
                }
                // Its own break: a next-page section break.
                let src = crate::page::set_sect_child(&src, "type", |_| true, None);
                self.paragraphs[*b].props.extras.push(&src);
            }
        }
        for p in &mut self.paragraphs {
            if let Some(x) = para_sect(p).map(str::to_owned) {
                p.props.extras.remove("sectPr");
                p.props.extras.push(&clean(&x));
            }
        }
        self.body_sect = Some(clean(&body_xml));
        // Now set each section's numbering, first page and references.
        let sections = self.sections();
        let rules = &profile.page_numbers;
        let front_last = if first == 0 {
            None
        } else {
            Some(self.section_of(first - 1))
        };
        let first_unit = self.section_of(first);
        let unit_sections: Vec<usize> = units.iter().map(|&u| self.section_of(u)).collect();
        let place = |at: NumberAt, top: bool| -> Option<NumberAt> {
            (at != NumberAt::None && at.is_top() == top).then_some(at)
        };
        for si in 0..sections.len() {
            let mut xml = self.sect_xml(&sections, si);
            let pfx = crate::page::sect_prefix(&xml).to_owned();
            let front = front_last.is_some_and(|f| si <= f);
            let mut refs: Vec<(HfKind, HfType, String)> = Vec::new();
            if front {
                let fmt = match rules.front {
                    PageNumbers::LowerRoman => Some(NumFormat::LowerRoman),
                    PageNumbers::UpperRoman => Some(NumFormat::UpperRoman),
                    PageNumbers::Arabic => None,
                };
                let mut attrs = String::new();
                if let Some(f) = fmt {
                    attrs.push_str(&format!(" {pfx}fmt=\"{}\"", f.as_str()));
                }
                if si == 0 {
                    attrs.push_str(&format!(" {pfx}start=\"1\""));
                    if !rules.cover_number {
                        xml = crate::page::set_sect_child(
                            &xml,
                            "titlePg",
                            |_| true,
                            Some(format!("<{pfx}titlePg/>")),
                        );
                    }
                    let h = self.number_story(
                        HfKind::Header,
                        old.front[0],
                        place(rules.front_at, true),
                        kept,
                        &mut seen,
                    );
                    let f = self.number_story(
                        HfKind::Footer,
                        old.front[1],
                        place(rules.front_at, false),
                        kept,
                        &mut seen,
                    );
                    refs.push((HfKind::Header, HfType::Default, h));
                    refs.push((HfKind::Footer, HfType::Default, f));
                }
                if !attrs.is_empty() {
                    xml = crate::page::set_sect_child(
                        &xml,
                        "pgNumType",
                        |_| true,
                        Some(format!("<{pfx}pgNumType{attrs}/>")),
                    );
                }
            } else if unit_sections.contains(&si) {
                xml = crate::page::set_sect_child(
                    &xml,
                    "titlePg",
                    |_| true,
                    Some(format!("<{pfx}titlePg/>")),
                );
                if si == first_unit {
                    xml = crate::page::set_sect_child(
                        &xml,
                        "pgNumType",
                        |_| true,
                        Some(format!("<{pfx}pgNumType {pfx}start=\"1\"/>")),
                    );
                    let hf = self.number_story(
                        HfKind::Header,
                        old.body_first[0],
                        place(rules.chapter_first_at, true),
                        kept,
                        &mut seen,
                    );
                    let ff = self.number_story(
                        HfKind::Footer,
                        old.body_first[1],
                        place(rules.chapter_first_at, false),
                        kept,
                        &mut seen,
                    );
                    let hd = self.number_story(
                        HfKind::Header,
                        old.body[0],
                        place(rules.body_at, true),
                        kept,
                        &mut seen,
                    );
                    let fd = self.number_story(
                        HfKind::Footer,
                        old.body[1],
                        place(rules.body_at, false),
                        kept,
                        &mut seen,
                    );
                    refs.push((HfKind::Header, HfType::Default, hd));
                    refs.push((HfKind::Header, HfType::First, hf));
                    refs.push((HfKind::Footer, HfType::Default, fd));
                    refs.push((HfKind::Footer, HfType::First, ff));
                }
            }
            for (kind, ty, id) in refs {
                xml = crate::section::insert_reference_el(self, &xml, kind, ty, &id);
            }
            self.set_sect_xml(&sections, si, xml);
        }
        true
    }
}

/// The first paragraph after `i` that isn't empty (over at most two empty
/// ones).
fn next_filled(paras: &[Paragraph], o: &Outline, i: usize) -> Option<usize> {
    let mut k = i;
    for _ in 0..3 {
        k += 1;
        let p = paras.get(k)?;
        if o.roles.get(k) != Some(&Role::Empty) || p.cell.is_some() || detect::is_figure(p) {
            return Some(k);
        }
    }
    None
}

/// Whether a table or a picture follows paragraph `i` (over at most two
/// empty paragraphs).
pub(crate) fn object_follows(paras: &[Paragraph], i: usize) -> bool {
    let mut k = i;
    for _ in 0..3 {
        k += 1;
        let Some(p) = paras.get(k) else {
            return false;
        };
        if p.cell.is_some() || detect::is_figure(p) {
            return true;
        }
        if !line_text(p).is_empty() || p.objects().next().is_some() {
            return false;
        }
    }
    false
}

/// Paragraph `i` is on the title page (before the first heading) or the
/// approval page, which keep single spacing.
fn compact_front(o: &Outline, i: usize) -> bool {
    let first = o.roles.iter().position(|r| r.heading_level().is_some());
    if first.is_some_and(|f| i < f) {
        return true;
    }
    let Some(a) = o
        .roles
        .iter()
        .position(|r| *r == Role::Part(PartKind::Approval))
    else {
        return false;
    };
    let end = (a + 1..o.roles.len())
        .find(|&k| o.roles[k].heading_level() == Some(1))
        .unwrap_or(o.roles.len());
    i > a && i < end && matches!(o.roles[i], Role::Body | Role::Empty)
}

/// The headers and footers (story indexes, header then footer) the front
/// matter, the chapters' pages and the chapters' first pages showed before
/// Apply.
struct OldHf {
    front: [Option<usize>; 2],
    body: [Option<usize>; 2],
    body_first: [Option<usize>; 2],
}

impl Document {
    /// A new header or footer for pages that showed story `old`: a copy of
    /// it with its page number where `at` says (added, moved, or taken out
    /// when the number goes on the other side of the page). Content other
    /// than the number is kept and reported in `kept` once per story; a
    /// number typed inside other text ("Halaman 3") stays where it is.
    /// Returns its relationship id.
    fn number_story(
        &mut self,
        kind: HfKind,
        old: Option<usize>,
        at: Option<NumberAt>,
        kept: &mut Vec<KeptHf>,
        seen: &mut std::collections::HashSet<usize>,
    ) -> String {
        let footer = kind == HfKind::Footer;
        let mut st = self.new_story(kind);
        let style = if footer { "Footer" } else { "Header" };
        let mut pp = crate::model::ParaProps::default();
        if self.styles.get(style).is_some() {
            pp.style = Some(style.to_owned());
        }
        let mut rp = RunProps::default();
        let mut paras: Vec<Paragraph> = Vec::new();
        let mut slot = None;
        let mut in_text = false;
        if let Some(k) = old {
            let src = &self.stories[k];
            if src.locked.is_some() {
                if seen.insert(k) {
                    let text: Vec<String> = src
                        .doc
                        .paragraphs
                        .iter()
                        .map(line_text)
                        .filter(|t| !t.is_empty())
                        .collect();
                    kept.push(KeptHf {
                        footer,
                        text: check::quote(&text.join(" / ")),
                        number_in_text: false,
                        locked: true,
                    });
                }
                return src.rel_id.clone();
            }
            let mut doc = src.doc.clone();
            doc.clear_history();
            st.root_tag = src.root_tag.clone();
            st.rels_from = Some(src.part.clone());
            for p in &doc.paragraphs {
                let page = p
                    .objects()
                    .any(|(_, o)| page_field(o) == Some(PageField::Page));
                if page && p.cell.is_none() && line_text(p).is_empty() {
                    // The number alone on its line: replaced by the
                    // profile's, in its place and formatting.
                    if slot.is_none() {
                        slot = Some(paras.len());
                        pp = p.props.clone();
                        pp.extras.remove("sectPr");
                        if let Some((_, run)) = p.run_ranges().find(|(_, r)| {
                            r.object.as_ref().and_then(page_field) == Some(PageField::Page)
                        }) {
                            rp = run.props.clone();
                        }
                    }
                    continue;
                }
                in_text |= page;
                paras.push(p.clone());
            }
            st.doc = doc;
        }
        let blank = |p: &Paragraph| {
            p.cell.is_none() && line_text(p).is_empty() && p.objects().next().is_none()
        };
        let text: Vec<String> = paras
            .iter()
            .map(line_text)
            .filter(|t| !t.is_empty())
            .collect();
        let has_content = paras.iter().any(|p| !blank(p));
        if !has_content {
            paras.clear();
            slot = None;
        }
        if let Some(a) = at.and_then(NumberAt::align)
            && !in_text
        {
            let line = crate::section::hf_line("{PAGE}", &rp, &pp, Some(a));
            let i = slot.unwrap_or(if footer { paras.len() } else { 0 });
            paras.insert(i.min(paras.len()), line);
        }
        if paras.is_empty() {
            paras.push(Paragraph {
                props: pp,
                ..Paragraph::default()
            });
        }
        st.doc.paragraphs = paras;
        if has_content
            && let Some(k) = old
            && seen.insert(k)
        {
            kept.push(KeptHf {
                footer,
                text: check::quote(&if text.is_empty() {
                    "…".to_owned()
                } else {
                    text.join(" / ")
                }),
                number_in_text: in_text,
                locked: false,
            });
        }
        let id = st.rel_id.clone();
        self.stories.push(st);
        id
    }
}

/// A paragraph that is only a page break (and spaces).
fn break_only(p: &Paragraph) -> bool {
    p.cell.is_none()
        && para_sect(p).is_none()
        && p.text.contains(PAGE_BREAK)
        && p.text.chars().all(|c| c == PAGE_BREAK || c.is_whitespace())
        && p.objects().next().is_none()
}

/// `p` with `text` in `style`, keeping its markers (bookmarks) at the start
/// and its section break.
fn rebuilt(p: &Paragraph, style: &str, text: &str) -> Paragraph {
    let mut q = Paragraph::default();
    q.props.style = Some(style.to_owned());
    if let Some(s) = para_sect(p) {
        q.props.extras.push(s);
    }
    for (_, o) in p.objects() {
        if o.is_marker() {
            q.push_object(o.clone(), RunProps::default(), None);
        }
    }
    q.push(text, RunProps::default());
    q
}

/// Direct paragraph formatting off (the style rules), keeping lists and
/// the section break.
fn clear_para_direct(p: &mut Paragraph) {
    let pp = &mut p.props;
    pp.align = None;
    pp.before = None;
    pp.after = None;
    pp.line = None;
    pp.indent = crate::model::Indent::default();
    pp.page_break_before = None;
    pp.contextual = None;
    for name in [
        "jc",
        "spacing",
        "ind",
        "pageBreakBefore",
        "keepNext",
        "keepLines",
        "outlineLvl",
    ] {
        pp.extras.remove(name);
    }
}

/// Direct run formatting off: fonts, sizes, bold, italic, colours (what
/// headings and captions take from their style).
fn clear_run_direct(p: &mut Paragraph) {
    for r in &mut p.runs {
        let rp = &mut r.props;
        rp.fonts = Fonts::default();
        rp.size = None;
        rp.bold = None;
        rp.italic = None;
        rp.color = None;
        rp.underline = None;
        for name in [
            "rFonts", "sz", "szCs", "b", "bCs", "i", "iCs", "color", "u", "caps",
        ] {
            rp.extras.remove(name);
        }
    }
    p.normalize();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn break_only_paragraphs() {
        assert!(break_only(&Paragraph::new("\u{c}")));
        assert!(break_only(&Paragraph::new(" \u{c} ")));
        assert!(!break_only(&Paragraph::new("text\u{c}")));
        assert!(!break_only(&Paragraph::new("")));
    }
}
