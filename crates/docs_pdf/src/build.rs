//! The model → layout bridge: resolved paragraphs (indents, list markers,
//! inline objects), table blocks and the width each paragraph is broken at.
//! The Docs view and PDF export both lay out from [`build`], so the page on
//! screen and the page in the PDF are the same layout.

use std::collections::HashMap;
use std::sync::Arc;

use docs_engine::{Align, Document, Level, NoteKind, Object, ResolvedLine, VMerge, font_stack};
use docs_layout::parley::LineHeight;
use docs_layout::{
    Block, InlineObject, Marker, Merge, ObjectKind, PT, PageSetup, Rgba, Rule, Span, TableBlock,
    TableCell, TableRow,
};

/// Twips to px at 96 dpi.
fn tw(t: impl Into<f64>) -> f32 {
    (t.into() / 15.0) as f32
}

/// A model colour as a layout colour.
pub fn rgba(c: docs_engine::Rgb) -> Rgba {
    let [r, g, b] = c.0;
    Rgba([r, g, b, 255])
}

/// Word-like markup colours, one per author.
const AUTHOR_COLORS: [[u8; 3]; 6] = [
    [0xC0, 0x00, 0x00],
    [0x1F, 0x5F, 0xBF],
    [0x7B, 0x2F, 0xA8],
    [0x2E, 0x7D, 0x32],
    [0xC5, 0x5A, 0x11],
    [0x00, 0x83, 0x8F],
];

/// The markup colour of a tracked change's author (stable per name).
pub fn author_color(author: &str) -> Rgba {
    let h = author
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    let [r, g, b] = AUTHOR_COLORS[h as usize % AUTHOR_COLORS.len()];
    Rgba([r, g, b, 255])
}

/// Page size and margins from the document's (last section's) properties.
pub fn page_setup(doc: &Document) -> PageSetup {
    geometry_setup(&doc.page)
}

/// Page size and margins in px.
pub fn geometry_setup(g: &docs_engine::PageGeometry) -> PageSetup {
    PageSetup {
        width: tw(g.width),
        height: tw(g.height),
        margin_top: tw(g.margin_top),
        margin_bottom: tw(g.margin_bottom),
        margin_left: tw(g.margin_left),
        margin_right: tw(g.margin_right),
    }
}

/// The numbers footnote and endnote marks show.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    /// By note: the label of its reference in the text.
    pub refs: HashMap<(NoteKind, String), String>,
    /// The number of the note being laid out (its own mark at its start).
    pub own: Option<String>,
    /// Leave floating objects out of the layout (headers, footers and
    /// notes: their floating objects are placed on the page separately).
    pub no_floats: bool,
    /// What `PAGE`, `NUMPAGES` and `SECTIONPAGES` fields show (headers and
    /// footers: the page they're on). `None`: the field's placeholder.
    pub pages: Option<[String; 3]>,
    /// Fields showing their codes (Alt+F9 / Shift+F9).
    pub codes: Option<Arc<docs_engine::CodeView>>,
    /// Merge fields showing a record's values (Preview Results), by
    /// field start mark.
    pub merge: Option<Arc<HashMap<usize, String>>>,
}

impl Marks {
    /// The numbers of a document's note references (restarts per page
    /// counted on: see [`crate::pages`]).
    pub fn of(doc: &Document) -> Self {
        Self {
            refs: doc
                .note_refs()
                .into_iter()
                .map(|r| ((r.kind, r.id), r.label))
                .collect(),
            own: None,
            no_floats: false,
            pages: None,
            codes: doc.field_codes().cloned(),
            merge: doc.merge_view().cloned(),
        }
    }

    /// The label of a note mark object, if it is one.
    fn label(&self, op: &docs_engine::Opaque) -> Option<String> {
        let name = docs_engine::model::element_name(&op.xml);
        if name == "footnoteRef" || name == "endnoteRef" {
            return Some(self.own.clone().unwrap_or_default());
        }
        let (kind, id, custom) = docs_engine::notes::reference_in(&op.xml)?;
        if custom {
            return Some(String::new());
        }
        Some(self.refs.get(&(kind, id)).cloned().unwrap_or_default())
    }
}

/// The layout paragraph for a model paragraph: every run resolved, broken
/// at `width` px (the column it sits in).
pub fn layout_paragraph(
    doc: &Document,
    p: &docs_engine::Paragraph,
    marker: Option<&str>,
    width: f32,
    marks: &Marks,
) -> docs_layout::Paragraph {
    let rp = doc.resolve_para(p);
    let first = doc.resolve_run(p, &p.runs[0].props);
    let mut lp = docs_layout::Paragraph::new(p.text.clone());
    lp.family = font_stack(&first.font);
    lp.size_pt = first.size_pt;
    lp.line_height = Some(match rp.line {
        ResolvedLine::Multiple(m) => LineHeight::MetricsRelative(m),
        ResolvedLine::Exact(pt) => LineHeight::Absolute(pt * PT),
        // Approximation: no "at least" in parley; take the larger of the
        // minimum and a single line.
        ResolvedLine::AtLeast(pt) => LineHeight::Absolute(pt.max(first.size_pt * 1.22) * PT),
    });
    lp.default_tab = tw(doc.default_tab());
    lp.decimal = doc.decimal_symbol();
    // Stops are measured from the column edge in Word; the layout's
    // positions are too.
    lp.tabs = doc
        .tab_stops(p)
        .into_iter()
        .map(|t| docs_layout::TabStop {
            pos: t.pos as f32 / 15.0,
            align: match t.kind {
                docs_engine::TabKind::Left => docs_layout::TabAlign::Left,
                docs_engine::TabKind::Center => docs_layout::TabAlign::Center,
                docs_engine::TabKind::Right => docs_layout::TabAlign::Right,
                docs_engine::TabKind::Decimal => docs_layout::TabAlign::Decimal,
                docs_engine::TabKind::Bar => docs_layout::TabAlign::Bar,
            },
            leader: match t.leader {
                docs_engine::TabLeader::None => docs_layout::Leader::None,
                docs_engine::TabLeader::Dot => docs_layout::Leader::Dot,
                docs_engine::TabLeader::Hyphen => docs_layout::Leader::Hyphen,
                docs_engine::TabLeader::Underscore => docs_layout::Leader::Underscore,
                docs_engine::TabLeader::Heavy => docs_layout::Leader::Heavy,
                docs_engine::TabLeader::MiddleDot => docs_layout::Leader::MiddleDot,
            },
        })
        .collect();
    lp.space_before_pt = rp.space_before_pt;
    lp.space_after_pt = rp.space_after_pt;
    lp.indent_left_pt = rp.indent_left_pt;
    lp.indent_right_pt = rp.indent_right_pt;
    lp.first_line_pt = rp.first_line_pt;
    lp.page_break_before = rp.page_break_before;
    lp.keep_next = keeps_with_next(doc, p);
    lp.align = match rp.align {
        Align::Left => docs_layout::Align::Start,
        Align::Center => docs_layout::Align::Center,
        Align::Right => docs_layout::Align::End,
        Align::Justify => docs_layout::Align::Justify,
    };
    // What the document says about East Asian characters, where there are
    // any (the marker's are in the first run's formatting).
    let wanted = p
        .text
        .chars()
        .chain(marker.unwrap_or_default().chars())
        .any(docs_layout::is_east_asian);
    let east_asian = |run: &docs_engine::Run| {
        if !wanted {
            return docs_layout::EastAsian::default();
        }
        let (font, lang) = doc.east_asian(p, &run.props);
        docs_layout::EastAsian { font, lang }
    };
    for (range, run) in p.run_ranges() {
        if range.is_empty() {
            continue;
        }
        let r = doc.resolve_run(p, &run.props);
        // Tracked changes: the author's colour, insertions underlined,
        // deletions struck through (as Word shows "All Markup").
        let deleted = run
            .rev
            .as_ref()
            .is_some_and(|rev| rev.kind == docs_engine::RevKind::Delete);
        if (r.strike || r.double_strike) && !deleted {
            lp.struck.push((range.clone(), r.double_strike));
        }
        if let Some(c) = r.highlight.or(r.shade).map(rgba) {
            match lp.shades.last_mut() {
                Some((last, was)) if *was == c && last.end == range.start => last.end = range.end,
                _ => lp.shades.push((range.clone(), c)),
            }
        }
        let (color, underline) = match &run.rev {
            Some(rev) => {
                if deleted {
                    lp.strikes.push(range.clone());
                }
                (
                    author_color(&rev.author),
                    r.underline || rev.kind == docs_engine::RevKind::Insert,
                )
            }
            None => (rgba(r.color), r.underline),
        };
        lp.spans.push(Span {
            range,
            bold: r.bold,
            italic: r.italic,
            underline,
            size_pt: Some(r.size_pt),
            color: Some(color),
            family: Some(font_stack(&r.font)),
            east_asian: east_asian(run),
        });
    }
    if let Some(text) = marker.filter(|m| !m.is_empty()) {
        // The level's own font only matters for symbol bullets, which the
        // engine already mapped to Unicode: use the text's font.
        let level_font = doc.list_level(p).and_then(|l| l.font.clone()).filter(|f| {
            let f = f.to_ascii_lowercase();
            !f.contains("symbol") && !f.contains("wingdings")
        });
        lp.marker = Some(Marker {
            text: text.to_owned(),
            style: Span {
                bold: first.bold,
                italic: false,
                underline: false,
                size_pt: Some(first.size_pt),
                color: Some(rgba(first.color)),
                family: Some(font_stack(level_font.as_deref().unwrap_or(&first.font))),
                east_asian: east_asian(&p.runs[0]),
                ..Span::new(0..0)
            },
        });
    }
    let text_width = (width - (rp.indent_left_pt + rp.indent_right_pt) * PT).max(16.0);
    let objects: Vec<(usize, &Object)> = p.objects().collect();
    for (k, &(index, obj)) in objects.iter().enumerate() {
        let hidden = || InlineObject {
            index,
            kind: ObjectKind::Hidden,
            width: 0.0,
            height: 0.0,
            label: String::new(),
        };
        let o = match obj {
            // Inline SmartArt: a box of its size in the line (as wide as
            // the text at most, as a picture), drawn as floats are.
            Object::Float(f) if f.inline => {
                let (mut w, mut h) = f.at.size_px();
                if w > text_width && w > 0.0 {
                    h *= text_width / w;
                    w = text_width;
                }
                InlineObject {
                    index,
                    kind: ObjectKind::Drawing,
                    width: w.max(8.0),
                    height: h.max(8.0),
                    label: String::new(),
                }
            }
            Object::Float(f) => {
                if !marks.no_floats {
                    let mut spec = float_spec(index, f);
                    spec.keep_on_page |=
                        spec.wrap != docs_layout::FloatWrap::None && doc.compat_mode() >= 15;
                    lp.floats.push(spec);
                }
                hidden()
            }
            // A field's start and end take no room; a field with no result
            // shows what Word does (`«Name»` for a mail merge field).
            Object::Field(f) => {
                let empty = objects.get(k + 1).is_some_and(|&(next, o)| {
                    next == index + docs_engine::OBJECT.len_utf8()
                        && o.field().is_some_and(|m| !m.is_begin())
                });
                match f
                    .instr()
                    .filter(|_| empty)
                    .and_then(docs_engine::fields::empty_result_label)
                {
                    Some(label) => InlineObject {
                        index,
                        kind: ObjectKind::Text,
                        width: 0.0,
                        height: 0.0,
                        label,
                    },
                    None => hidden(),
                }
            }
            Object::Image(img) => {
                let (mut w, mut h) = img.size_px();
                if w > text_width && w > 0.0 {
                    h *= text_width / w;
                    w = text_width;
                }
                let drawable = doc.image_bytes(&img.rel_id).is_some();
                InlineObject {
                    index,
                    kind: if drawable {
                        ObjectKind::Image
                    } else {
                        ObjectKind::Placeholder
                    },
                    width: w.max(8.0),
                    height: h.max(8.0),
                    label: if drawable {
                        String::new()
                    } else {
                        format!("Picture ({})", img.part.rsplit('.').next().unwrap_or("?"))
                    },
                }
            }
            // A page number: the number itself, as text.
            Object::Opaque(_)
                if let Some(pages) = &marks.pages
                    && let Some(f) = docs_engine::page_field(obj) =>
            {
                InlineObject {
                    index,
                    kind: ObjectKind::Text,
                    width: 0.0,
                    height: 0.0,
                    label: match f {
                        docs_engine::PageField::Page => pages[0].clone(),
                        docs_engine::PageField::NumPages => pages[1].clone(),
                        docs_engine::PageField::SectionPages => pages[2].clone(),
                    },
                }
            }
            Object::Opaque(op) => match op.level {
                Level::Marker | Level::Wrap => hidden(),
                Level::Block => InlineObject {
                    index,
                    kind: ObjectKind::Placeholder,
                    width: text_width,
                    height: 0.0,
                    label: op.label.clone(),
                },
                // A footnote or endnote number.
                Level::Run if let Some(label) = marks.label(op) => InlineObject {
                    index,
                    kind: if label.is_empty() {
                        ObjectKind::Hidden
                    } else {
                        ObjectKind::Mark
                    },
                    width: 0.0,
                    height: 0.0,
                    label,
                },
                // A comment's reference mark: the comment shows in the
                // margin instead.
                Level::Run if docs_engine::model::element_name(&op.xml) == "commentReference" => {
                    InlineObject {
                        index,
                        kind: ObjectKind::Hidden,
                        width: 0.0,
                        height: 0.0,
                        label: String::new(),
                    }
                }
                // An equation, laid out by docs_layout from its OMML.
                Level::Para
                    if matches!(
                        docs_engine::model::element_name(&op.xml),
                        "oMath" | "oMathPara"
                    ) =>
                {
                    lp.maths.push((index, Arc::from(op.xml.as_str())));
                    InlineObject {
                        index,
                        kind: ObjectKind::Math,
                        width: 0.0,
                        height: 0.0,
                        label: op.label.clone(),
                    }
                }
                // A citation content control (Mendeley Cite, Word): its
                // text, as the run shows it.
                Level::Para if let Some(text) = docs_engine::citations::control_text(op) => {
                    InlineObject {
                        index,
                        kind: ObjectKind::Text,
                        width: 0.0,
                        height: 0.0,
                        label: text,
                    }
                }
                Level::Run | Level::Para => InlineObject {
                    index,
                    kind: ObjectKind::Placeholder,
                    width: 0.0,
                    height: 0.0,
                    label: op.label.clone(),
                },
            },
        };
        lp.objects.push(o);
    }
    // Empty paragraphs take their height from the paragraph defaults above.
    lp.spans.retain(|s| !s.range.is_empty());
    lp
}

/// Merge fields showing a record's value (Preview Results) in place of
/// their results: the value at the start mark, the result hidden.
fn show_merge_values(
    paras: &[docs_engine::Paragraph],
    out: &mut [docs_layout::Paragraph],
    values: &HashMap<usize, String>,
    codes: Option<&docs_engine::CodeView>,
) {
    let spans = docs_engine::fields::spans(paras);
    for s in &spans {
        let Some(value) = values.get(&s.mark_id()) else {
            continue;
        };
        if codes.is_some_and(|c| c.shows(s.mark_id())) {
            continue;
        }
        // The value goes at the end mark: a box at a line's start would
        // sit before the caret position of the field's start, so the
        // field's range (Highlight Merge Fields) would miss it.
        let at = if out[s.end.para]
            .objects
            .iter()
            .any(|o| o.index == s.end.offset)
        {
            s.end
        } else {
            s.begin
        };
        if let Some(o) = out[at.para]
            .objects
            .iter_mut()
            .find(|o| o.index == at.offset)
        {
            o.kind = ObjectKind::Text;
            o.label = value.clone();
            o.width = 0.0;
            o.height = 0.0;
        }
        let (a, b) = s.result();
        for k in a.para..=b.para.min(out.len().saturating_sub(1)) {
            let from = if k == a.para { a.offset } else { 0 };
            let to = if k == b.para {
                b.offset
            } else {
                paras[k].text.len()
            };
            if from >= to {
                continue;
            }
            out[k].hidden.push(from..to);
            for o in &mut out[k].objects {
                if (from..to).contains(&o.index) {
                    o.kind = ObjectKind::Hidden;
                    o.label.clear();
                }
            }
        }
    }
}

/// Fields showing their codes: `{ PAGEREF _Toc1 \h }` at the start mark,
/// the result hidden (Word's Alt+F9 / Shift+F9).
fn show_codes(
    paras: &[docs_engine::Paragraph],
    out: &mut [docs_layout::Paragraph],
    view: &docs_engine::CodeView,
) {
    let code = |instr: &str| format!("{{ {} }}", instr.trim());
    let spans = docs_engine::fields::spans(paras);
    let shown: Vec<&docs_engine::FieldSpan> =
        spans.iter().filter(|s| view.shows(s.mark_id())).collect();
    for s in &shown {
        if let Some(o) = out[s.begin.para]
            .objects
            .iter_mut()
            .find(|o| o.index == s.begin.offset)
        {
            o.kind = ObjectKind::Text;
            o.label = code(&s.shown_code());
            o.width = 0.0;
            o.height = 0.0;
        }
    }
    for s in &shown {
        let (a, b) = s.result();
        for k in a.para..=b.para.min(out.len().saturating_sub(1)) {
            let from = if k == a.para { a.offset } else { 0 };
            let to = if k == b.para {
                b.offset
            } else {
                paras[k].text.len()
            };
            if from >= to {
                continue;
            }
            out[k].hidden.push(from..to);
            for o in &mut out[k].objects {
                if (from..to).contains(&o.index) {
                    o.kind = ObjectKind::Hidden;
                    o.label.clear();
                }
            }
        }
    }
    // Page numbers are one object each.
    if view.all {
        for (k, p) in paras.iter().enumerate() {
            for (index, obj) in p.objects() {
                let docs_engine::Object::Opaque(op) = obj else {
                    continue;
                };
                if docs_engine::page_field(obj).is_none() || out[k].is_hidden_at(index) {
                    continue;
                }
                let Some(instr) = docs_engine::section::field_instr(op) else {
                    continue;
                };
                if let Some(o) = out[k].objects.iter_mut().find(|o| o.index == index) {
                    o.kind = ObjectKind::Text;
                    o.label = code(&instr);
                    o.width = 0.0;
                    o.height = 0.0;
                }
            }
        }
    }
}

/// A floating object's placement in layout terms (EMU → px).
pub fn float_spec(index: usize, f: &docs_engine::Float) -> docs_layout::FloatSpec {
    let at = &f.at;
    use docs_engine::float::{FloatAlign, Place, RelH, RelV, WrapSide};
    use docs_layout::{FloatPos, FloatRefH, FloatRefV, FloatSide, FloatWrap};
    let emu = docs_engine::object::EMU_PER_PX;
    let pos = |p: Place| match p {
        Place::Align(FloatAlign::Start) => FloatPos::Start,
        Place::Align(FloatAlign::Center) => FloatPos::Center,
        Place::Align(FloatAlign::End) => FloatPos::End,
        Place::Align(FloatAlign::Inside) => FloatPos::Inside,
        Place::Align(FloatAlign::Outside) => FloatPos::Outside,
        Place::Offset(o) => FloatPos::Offset(o as f32 / emu),
        Place::Pct(p) => FloatPos::Pct(p as f32 / 100_000.0),
    };
    let h = match at.h.0 {
        RelH::Page => FloatRefH::Page,
        RelH::Margin => FloatRefH::Margin,
        RelH::Column => FloatRefH::Column,
        RelH::Character => FloatRefH::Character,
        RelH::LeftMargin => FloatRefH::LeftMargin,
        RelH::RightMargin => FloatRefH::RightMargin,
        RelH::InsideMargin => FloatRefH::InsideMargin,
        RelH::OutsideMargin => FloatRefH::OutsideMargin,
    };
    let v = match at.v.0 {
        RelV::Page => FloatRefV::Page,
        RelV::Margin => FloatRefV::Margin,
        RelV::Paragraph => FloatRefV::Paragraph,
        RelV::Line => FloatRefV::Line,
        RelV::TopMargin => FloatRefV::TopMargin,
        RelV::BottomMargin => FloatRefV::BottomMargin,
        RelV::InsideMargin => FloatRefV::InsideMargin,
        RelV::OutsideMargin => FloatRefV::OutsideMargin,
    };
    let (width, height) = at.size_px();
    // Text wraps around a turned object's turned bounds, as in Word.
    let deg = f.rotation();
    let extent = if deg.rem_euclid(180.0) != 0.0 {
        let (s, c) = deg.to_radians().sin_cos();
        let bw = width * c.abs() + height * s.abs();
        let bh = width * s.abs() + height * c.abs();
        let (dx, dy) = ((bw - width) / 2.0, (bh - height) / 2.0);
        [dx, dy, dx, dy]
    } else {
        [0.0; 4]
    };
    docs_layout::FloatSpec {
        extent,
        index,
        h: (h, pos(at.h.1)),
        v: (v, pos(at.v.1)),
        width,
        height,
        dist: at.dist.map(|d| d.max(0) as f32 / emu),
        // Tight and Through follow the wrap polygon when there is one.
        polygon: f
            .wrap_polygon()
            .map(|p| p.into_iter().map(|(x, y)| [x, y]).collect()),
        through: at.wrap == docs_engine::Wrap::Through,
        wrap: match at.wrap {
            docs_engine::Wrap::None => FloatWrap::None,
            docs_engine::Wrap::Square | docs_engine::Wrap::Tight | docs_engine::Wrap::Through => {
                FloatWrap::Square
            }
            docs_engine::Wrap::TopAndBottom => FloatWrap::TopAndBottom,
        },
        side: match at.side {
            WrapSide::Both => FloatSide::Both,
            WrapSide::Left => FloatSide::Left,
            WrapSide::Right => FloatSide::Right,
            WrapSide::Largest => FloatSide::Largest,
        },
        behind: at.behind,
        z: at.z,
        // Top-and-bottom objects always (Word, LibreOffice); square,
        // tight and through ones too in Word 2013+ mode
        // (compatibilityMode 15, set by `layout_paragraph`), as ONLYOFFICE
        // reproduces Word: sdkjs word/Editor/Paragraph/recalc/
        // align-recalc-state.js moves the paragraph to a new page when a
        // wrapping object that moves with the text (ParaDrawing
        // IsMoveWithTextVertically: from paragraph or line) reaches the
        // bottom margin, if compatibility mode >= Word15. LibreOffice 25.8
        // leaves those in the bottom margin instead.
        keep_on_page: at.wrap == docs_engine::Wrap::TopAndBottom,
    }
}

fn rule(b: Option<docs_engine::Border>) -> Option<Rule> {
    let b = b.filter(|b| b.on)?;
    Some(Rule {
        // Eighths of a point; at least a hairline.
        width: (b.size as f32 / 8.0 * PT).max(0.75),
        color: b.color.map(rgba).unwrap_or(Rgba::BLACK),
    })
}

/// Word's shading of tracked table cells and rows (Track Changes
/// options: inserted cells light blue, deleted cells pink), a little
/// translucent so a selection still shows through on screen.
pub fn tracked_fill(kind: docs_engine::RevKind) -> docs_layout::Rgba {
    match kind {
        docs_engine::RevKind::Delete => docs_layout::Rgba([0xFF, 0xB3, 0xD9, 0xA0]),
        _ => docs_layout::Rgba([0x99, 0xCC, 0xFF, 0xA0]),
    }
}

/// A table's left edge from the content area's left (px), as Word places
/// it: left-aligned tables at their indent, centred and right-aligned ones
/// between the margins (the indent doesn't apply then).
pub fn table_x(
    align: Option<docs_engine::TableAlign>,
    indent: i32,
    content: f32,
    width: f32,
) -> f32 {
    match align.unwrap_or_default() {
        docs_engine::TableAlign::Left => tw(indent),
        docs_engine::TableAlign::Center => (content - width) / 2.0,
        docs_engine::TableAlign::Right => content - width,
    }
}

/// Whether paragraph `p` keeps with the next one (`w:keepNext` on it or
/// on its style, or the style it's based on…).
pub fn keeps_with_next(doc: &Document, p: &docs_engine::Paragraph) -> bool {
    if p.cell.is_some() {
        return false;
    }
    para_keeps_next(doc, p)
}

/// Whether paragraph `p` (in a table too) has "keep with next", directly
/// or from its style.
fn para_keeps_next(doc: &Document, p: &docs_engine::Paragraph) -> bool {
    let found = |e: &docs_engine::model::Extras| -> Option<bool> {
        e.iter()
            .find(|x| docs_engine::model::element_name(x) == "keepNext")
            .map(|x| docs_engine::xml::parse(x).is_none_or(|el| el.on()))
    };
    if let Some(v) = found(&p.props.extras) {
        return v;
    }
    let mut id = p.props.style.clone();
    for _ in 0..16 {
        let Some(s) = id.as_deref().and_then(|i| doc.styles.get(i)) else {
            return false;
        };
        if let Some(v) = found(&s.para.extras) {
            return v;
        }
        id = s.based_on.clone();
    }
    false
}

/// A cell's own shading (`w:shd/@w:fill` in its `w:tcPr`), if it has one.
pub fn cell_shading(tc_pr: Option<&str>) -> Option<docs_layout::Rgba> {
    let el = docs_engine::xml::parse(tc_pr?)?;
    let shd = el.child("shd")?;
    let fill = shd.attr("fill")?;
    if fill.eq_ignore_ascii_case("auto") || shd.attr("val") == Some("nil") {
        return None;
    }
    let rgb = docs_engine::Rgb::parse(&fill.to_ascii_uppercase())?;
    Some(rgba(rgb))
}

/// Word's shading of cells merged with Track Changes on (light yellow).
pub const MERGED_FILL: docs_layout::Rgba = docs_layout::Rgba([0xFF, 0xFF, 0x99, 0xA0]);

/// The table block for table `id`, whose paragraphs are `range`.
fn table_block(
    doc: &Document,
    paras: &[docs_engine::Paragraph],
    id: u32,
    range: std::ops::Range<usize>,
    content_tw: u32,
) -> Option<TableBlock> {
    let t = doc.table(id)?;
    let style = doc.styles.table_style(t.style.as_deref());
    let mut tb = style.borders;
    tb.overlay(&t.borders);
    let m = t.cell_margins.or(style.cell_margins).unwrap_or_default();
    let columns: Vec<f32> = t.column_widths(content_tw).into_iter().map(tw).collect();
    let ncols = columns.len();
    let mut rows = Vec::with_capacity(t.rows.len());
    for (ri, row) in t.rows.iter().enumerate() {
        let mut cells = Vec::with_capacity(row.cells.len());
        for (ci, cell) in row.cells.iter().enumerate() {
            let want = docs_engine::CellRef {
                table: id,
                row: ri as u32,
                cell: ci as u32,
            };
            let start = range.clone().find(|&i| paras[i].cell == Some(want))?;
            let mut end = start;
            while end < range.end && paras[end].cell == Some(want) {
                end += 1;
            }
            let (col, last) = t.shown_cols(ri, ci);
            let span = last - col;
            // Covered by a horizontal merge on its left: not drawn.
            let covered = cell.hmerge == VMerge::Continue
                && ci > 0
                && row.cells[..ci]
                    .iter()
                    .rev()
                    .find(|c| c.hmerge != VMerge::Continue)
                    .is_some_and(|c| c.hmerge == VMerge::Restart);
            let continues_below = |r: usize| {
                t.rows.get(r + 1).is_some_and(|next| {
                    next.cells
                        .iter()
                        .enumerate()
                        .any(|(k, c)| t.grid_col(r + 1, k) == col && c.vmerge == VMerge::Continue)
                })
            };
            let edge = |own: Option<docs_engine::Border>,
                        outer: bool,
                        o: Option<docs_engine::Border>,
                        i: Option<docs_engine::Border>| {
                own.or(if outer { o } else { i })
            };
            let mut top = edge(cell.borders.top, ri == 0, tb.top, tb.inside_h);
            let mut bottom = edge(
                cell.borders.bottom,
                ri + 1 == t.rows.len(),
                tb.bottom,
                tb.inside_h,
            );
            let left = edge(cell.borders.left, col == 0, tb.left, tb.inside_v);
            let right = edge(
                cell.borders.right,
                col + span >= ncols,
                tb.right,
                tb.inside_v,
            );
            if cell.vmerge == VMerge::Continue {
                top = None;
            }
            if covered {
                cells.push(TableCell {
                    col,
                    span,
                    paras: start..end,
                    merge: Merge::Continue,
                    borders: [None; 4],
                    fill: None,
                });
                continue;
            }
            if cell.vmerge != VMerge::None && continues_below(ri) {
                bottom = None;
            }
            cells.push(TableCell {
                col,
                span,
                paras: start..end,
                merge: match cell.vmerge {
                    VMerge::None => Merge::None,
                    VMerge::Restart => Merge::Restart,
                    VMerge::Continue => Merge::Continue,
                },
                borders: [rule(top), rule(right), rule(bottom), rule(left)],
                fill: cell
                    .tracked()
                    .or(row.tracked())
                    .map(tracked_fill)
                    .or(cell.merge_tracked().then_some(MERGED_FILL))
                    .or_else(|| cell_shading(cell.tc_pr.as_deref())),
            });
        }
        let (min_height, exact) = row.height.map_or((0.0, false), |(h, e)| (tw(h), e));
        // Word keeps a row on the next row's page when every paragraph in
        // it keeps with next.
        let mut kept = cells
            .iter()
            .filter(|c| c.merge != Merge::Continue)
            .flat_map(|c| c.paras.clone())
            .peekable();
        let keep_next = kept.peek().is_some() && kept.all(|i| para_keeps_next(doc, &paras[i]));
        rows.push(TableRow {
            cells,
            min_height,
            exact,
            header: row.header,
            cant_split: row.cant_split,
            keep_next,
        });
    }
    let width: f32 = columns.iter().sum();
    Some(TableBlock {
        x: table_x(t.align.or(style.align), t.indent, tw(content_tw), width),
        columns,
        rows,
        padding: [tw(m.top), tw(m.right), tw(m.bottom), tw(m.left)],
    })
}

/// Everything layout needs: paragraphs, the width each is broken at, and
/// the block structure. Each paragraph is broken at its section's text
/// width.
pub fn build(doc: &Document) -> (Vec<docs_layout::Paragraph>, Vec<f32>, Vec<Block>) {
    build_marked(doc, &Marks::of(doc))
}

/// [`build`] with the note numbers `marks`.
pub fn build_marked(
    doc: &Document,
    marks: &Marks,
) -> (Vec<docs_layout::Paragraph>, Vec<f32>, Vec<Block>) {
    build_marked_upto(doc, marks, doc.len())
}

/// [`build_marked`] for the first `cut` paragraphs (the start of a long
/// document, shown while the rest is laid out); a table the cut falls in
/// is built whole.
pub fn build_marked_upto(
    doc: &Document,
    marks: &Marks,
    cut: usize,
) -> (Vec<docs_layout::Paragraph>, Vec<f32>, Vec<Block>) {
    let b = build_body(doc, marks, cut, None);
    (b.lps, b.widths, b.blocks)
}

/// What the body was built from before an edit, to build only what the
/// edit changed ([`build_body`]).
pub struct Prior {
    /// The layout paragraphs, their list markers and widths as built.
    pub lps: Vec<docs_layout::Paragraph>,
    pub markers: Vec<Option<String>>,
    pub widths: Vec<f32>,
    /// The edit: `removed` paragraphs from `start` on became `inserted`.
    pub start: usize,
    pub removed: usize,
    pub inserted: usize,
    /// Other paragraphs (new numbering) to build again (their footnote
    /// numbers changed, say).
    pub dirty: Vec<usize>,
    /// The paragraphs the edit replaced, when known.
    pub old: Option<Vec<docs_engine::Paragraph>>,
    /// The tables built, with the width (twips) each was built for.
    pub tables: Vec<(TableBlock, u32)>,
}

/// The body's layout paragraphs, widths and blocks, each paragraph's list
/// marker, and which paragraphs were built (not taken from a [`Prior`]).
pub struct Built {
    pub lps: Vec<docs_layout::Paragraph>,
    pub widths: Vec<f32>,
    pub blocks: Vec<Block>,
    /// The width (twips) each table in `blocks` was built for, in order.
    pub table_widths: Vec<u32>,
    pub markers: Vec<Option<String>>,
    pub fresh: Vec<bool>,
}

/// [`build_marked_upto`], building again only what changed since `prior`
/// (the marks must show no field codes or merge values then).
pub fn build_body(doc: &Document, marks: &Marks, cut: usize, prior: Option<Prior>) -> Built {
    let paras = doc.paragraphs();
    let mut cut = cut.min(paras.len());
    while cut > 0
        && cut < paras.len()
        && paras[cut].cell.is_some()
        && paras[cut].cell.map(|c| c.table) == paras[cut - 1].cell.map(|c| c.table)
    {
        cut += 1;
    }
    let sections = doc.sections();
    let widths: Vec<u32> = sections
        .iter()
        .map(|s| {
            let g = s.props.page;
            let text = g
                .width
                .saturating_sub(g.margin_left + g.margin_right)
                .max(1440);
            // Text in columns is laid out for the first column's width.
            s.props.columns.layout(text).first().map_or(text, |c| c.1)
        })
        .collect();
    let section_of = |i: usize| {
        sections
            .iter()
            .position(|s| i < s.paras.end)
            .unwrap_or(sections.len() - 1)
    };
    build_with_prior(doc, &paras[..cut], &|i| widths[section_of(i)], marks, prior)
}

/// [`build`] over `paras` (the document's paragraphs, or a header's with
/// page numbers filled in), `content_tw(i)` giving paragraph `i`'s text
/// width in twips.
pub fn build_with(
    doc: &Document,
    paras: &[docs_engine::Paragraph],
    content_tw: &dyn Fn(usize) -> u32,
    marks: &Marks,
) -> (Vec<docs_layout::Paragraph>, Vec<f32>, Vec<Block>) {
    let b = build_with_prior(doc, paras, content_tw, marks, None);
    (b.lps, b.widths, b.blocks)
}

fn build_with_prior(
    doc: &Document,
    paras: &[docs_engine::Paragraph],
    content_tw: &dyn Fn(usize) -> u32,
    marks: &Marks,
    prior: Option<Prior>,
) -> Built {
    // List numbers: as before when the edit neither removed nor made a
    // numbered paragraph (no list counts on), else counted again.
    let unnumbered =
        |ps: &[docs_engine::Paragraph]| ps.iter().all(|p| doc.styles.effective_num(p).is_none());
    let markers = match &prior {
        Some(p)
            if p.markers.len() + p.inserted == paras.len() + p.removed
                && p.start + p.inserted <= paras.len()
                && p.old
                    .as_deref()
                    .is_some_and(|old| old.len() == p.removed && unnumbered(old))
                && unnumbered(&paras[p.start..p.start + p.inserted]) =>
        {
            let mut m = p.markers.clone();
            m.splice(p.start..p.start + p.removed, (0..p.inserted).map(|_| None));
            m
        }
        _ => doc.list_markers(),
    };
    let mut widths: Vec<f32> = (0..paras.len()).map(|i| tw(content_tw(i))).collect();
    // Tables built before (by first paragraph, with the width they were
    // built for), for an edit outside them.
    let old_tables = prior.as_ref().map(|p| {
        let tables: HashMap<usize, (&TableBlock, u32)> = p
            .tables
            .iter()
            .filter_map(|(tb, w)| Some((first_para(tb)?, (tb, *w))))
            .collect();
        (tables, (p.start, p.removed, p.inserted))
    });
    let old_tables = old_tables.as_ref().map(|(t, s)| (t, *s));
    let mut blocks = Vec::new();
    let mut table_widths = Vec::new();
    let mut i = 0;
    // Tables met so far: a table's range starts at its first paragraph
    // (found going on from here, not by searching from the start).
    let mut seen = std::collections::HashSet::new();
    while i < paras.len() {
        let table = paras[i].cell.map(|c| c.table);
        let range_of = |id: u32| {
            if seen.contains(&id) {
                table_range(paras, id)
            } else {
                let len = paras[i..]
                    .iter()
                    .take_while(|p| p.cell.is_some_and(|c| c.table == id))
                    .count();
                i..i + len
            }
        };
        let found = table.map(|id| (id, range_of(id)));
        if let Some(id) = table {
            seen.insert(id);
        }
        match found {
            Some((id, range)) if range.start == i && !range.is_empty() => {
                // A table the edit didn't touch: as built before.
                let kept = old_tables.and_then(|(tables, (start, removed, inserted))| {
                    let (a, b) = (range.start, range.end);
                    let old_start = if b <= start {
                        a
                    } else if a >= start + inserted {
                        a - inserted + removed
                    } else {
                        return None;
                    };
                    let (tb, w) = tables.get(&old_start)?;
                    (*w == content_tw(i))
                        .then(|| shifted_table(tb, a as isize - old_start as isize))
                });
                let kept = kept.filter(|tb| {
                    tb.rows
                        .iter()
                        .flat_map(|r| &r.cells)
                        .map(|c| c.paras.end)
                        .max()
                        .is_some_and(|end| end == range.end)
                });
                match kept.or_else(|| table_block(doc, paras, id, range.clone(), content_tw(i))) {
                    Some(tb) => {
                        for row in &tb.rows {
                            for cell in &row.cells {
                                let w = tb.text_width(cell);
                                for k in cell.paras.clone() {
                                    widths[k] = w;
                                }
                            }
                        }
                        table_widths.push(content_tw(i));
                        blocks.push(Block::Table(tb));
                        i = range.end;
                    }
                    None => {
                        // Structure and paragraphs disagree: show the text.
                        blocks.extend(range.clone().map(Block::Para));
                        i = range.end;
                    }
                }
            }
            _ => {
                blocks.push(Block::Para(i));
                i += 1;
            }
        }
    }
    let n = paras.len();
    // After an edit: the paragraphs it didn't touch as they were built
    // (the same marker, width and neighbours' styles), the others again.
    let prior = prior.filter(|p| {
        marks.merge.is_none()
            && marks.codes.is_none()
            && p.lps.len() + p.inserted == n + p.removed
            && p.markers.len() == p.lps.len()
            && p.widths.len() == p.lps.len()
            && p.start + p.removed <= p.lps.len()
    });
    let (mut out, fresh) = match prior {
        Some(mut p) => {
            let (a, b) = (p.start, p.start + p.removed);
            let blank = || docs_layout::Paragraph::new(String::new());
            p.lps.splice(a..b, (0..p.inserted).map(|_| blank()));
            p.markers.splice(a..b, (0..p.inserted).map(|_| None));
            p.widths.splice(a..b, (0..p.inserted).map(|_| f32::NAN));
            let mut fresh = vec![false; n];
            let end = (a + p.inserted).min(n);
            for f in &mut fresh[a.saturating_sub(1)..(end + 1).min(n)] {
                *f = true;
            }
            for &k in &p.dirty {
                if let Some(f) = fresh.get_mut(k) {
                    *f = true;
                }
            }
            for k in 0..n {
                if p.markers[k] != markers[k] || p.widths[k].to_bits() != widths[k].to_bits() {
                    fresh[k] = true;
                }
            }
            (p.lps, fresh)
        }
        None => (Vec::new(), vec![true; n]),
    };
    let todo: Vec<usize> = (0..n).filter(|&k| fresh[k]).collect();
    // On several threads for a long document.
    // (With whether it has contextual spacing: resolving a paragraph's
    // style is most of the work.)
    let built: Vec<(docs_layout::Paragraph, bool)> = crate::par::map(todo.len(), &|j| {
        let k = todo[j];
        let marker = markers.get(k).and_then(|m| m.as_deref());
        (
            layout_paragraph(doc, &paras[k], marker, widths[k], marks),
            doc.resolve_para(&paras[k]).contextual,
        )
    });
    let mut contextual = vec![false; n];
    if out.is_empty() {
        out = Vec::with_capacity(n);
        for (lp, c) in built {
            contextual[out.len()] = c;
            out.push(lp);
        }
    } else {
        for (&k, (lp, c)) in todo.iter().zip(built) {
            out[k] = lp;
            contextual[k] = c;
        }
    }
    if let Some(values) = &marks.merge {
        show_merge_values(paras, &mut out, values, marks.codes.as_deref());
    }
    if let Some(view) = &marks.codes {
        show_codes(paras, &mut out, view);
    }
    // Contextual spacing: no space between paragraphs of the same style
    // (those just built: the others have theirs).
    for &k in &todo {
        if !contextual[k] {
            continue;
        }
        let same = |j: usize| {
            paras
                .get(j)
                .is_some_and(|q| q.props.style == paras[k].props.style && q.cell == paras[k].cell)
        };
        if k > 0 && same(k - 1) {
            out[k].space_before_pt = 0.0;
        }
        if same(k + 1) {
            out[k].space_after_pt = 0.0;
        }
    }
    Built {
        lps: out,
        widths,
        blocks,
        table_widths,
        markers,
        fresh,
    }
}

/// A table's first paragraph.
fn first_para(tb: &TableBlock) -> Option<usize> {
    tb.rows
        .iter()
        .flat_map(|r| &r.cells)
        .filter(|c| !c.paras.is_empty())
        .map(|c| c.paras.start)
        .min()
}

/// `tb` with its paragraphs `by` further on.
fn shifted_table(tb: &TableBlock, by: isize) -> TableBlock {
    let mut tb = tb.clone();
    for c in tb.rows.iter_mut().flat_map(|r| &mut r.cells) {
        let at = |k: usize| (k as isize + by).max(0) as usize;
        c.paras = at(c.paras.start)..at(c.paras.end);
    }
    tb
}

/// Paragraph index range of table `id` in `paras`.
fn table_range(paras: &[docs_engine::Paragraph], id: u32) -> std::ops::Range<usize> {
    let start = paras
        .iter()
        .position(|p| p.cell.is_some_and(|c| c.table == id));
    match start {
        Some(s) => {
            let len = paras[s..]
                .iter()
                .take_while(|p| p.cell.is_some_and(|c| c.table == id))
                .count();
            s..s + len
        }
        None => 0..0,
    }
}

#[cfg(test)]
mod shading_tests {
    #[test]
    fn cell_shading_reads_the_fill() {
        let f = super::cell_shading(Some(
            r#"<w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="EAF2F0"/></w:tcPr>"#,
        ));
        assert_eq!(f.map(|c| c.0), Some([0xEA, 0xF2, 0xF0, 0xFF]));
        assert!(
            super::cell_shading(Some(
                r#"<w:tcPr><w:shd w:val="clear" w:fill="auto"/></w:tcPr>"#
            ))
            .is_none()
        );
        assert!(super::cell_shading(None).is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use docs_engine::{ListKind, Position, Selection};

    #[std::prelude::v1::test]
    fn tables_and_lists_become_blocks_and_markers() {
        let mut doc = Document::new();
        let c = doc.insert_text(Selection::default(), "one\ntwo", None);
        doc.toggle_list(
            Selection {
                anchor: Position::new(0, 0),
                head: c.head,
            },
            ListKind::Numbered,
        );
        doc.insert_table(Selection::caret(Position::new(1, 3)), 2, 3);
        let (paras, widths, blocks) = build(&doc);
        assert_eq!(paras[0].marker.as_ref().unwrap().text, "1.");
        assert_eq!(paras[1].marker.as_ref().unwrap().text, "2.");
        assert!(paras[0].indent_left_pt > 0.0, "list indent");
        let tables: Vec<_> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::Table(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].rows.len(), 2);
        assert_eq!(tables[0].columns.len(), 3);
        assert!(
            tables[0].rows[0].cells[0]
                .borders
                .iter()
                .all(Option::is_some)
        );
        assert!(widths[2] < widths[0] / 2.0, "cells are narrower");
        assert_eq!(
            blocks.len(),
            2 + 1 + 1,
            "two paragraphs, the table, one after"
        );
    }
}
