//! Character formatting of selected text: typeface, size, colour,
//! highlight, strikethrough, back to the style's, and Format Painter.
//!
//! `w:strike`, `w:dstrike`, `w:highlight` and a run's `w:shd` stay verbatim
//! in [`RunProps::extras`] (so files keep them byte for byte); they are read
//! from there when formatting is resolved ([`Marks`], through styles too)
//! and written there by the commands here. An element is only written when
//! it says something the text's styles don't, so switching a formatting on
//! and off again leaves the text as it was (and Track Changes with nothing
//! to record).

use crate::document::{Document, Kind, Toggle};
use crate::model::{
    Extras, Fonts, ParaProps, Paragraph, Position, Rgb, Run, RunProps, Selection, element_name,
};
use crate::style::ResolvedRun;
use crate::xml::{self, El, RPR_ORDER};

/// The colours `w:highlight` can name.
const HIGHLIGHT_NAMES: [(&str, Rgb); 16] = [
    ("black", Rgb([0, 0, 0])),
    ("blue", Rgb([0, 0, 255])),
    ("cyan", Rgb([0, 255, 255])),
    ("green", Rgb([0, 255, 0])),
    ("magenta", Rgb([255, 0, 255])),
    ("red", Rgb([255, 0, 0])),
    ("yellow", Rgb([255, 255, 0])),
    ("white", Rgb([255, 255, 255])),
    ("darkBlue", Rgb([0, 0, 128])),
    ("darkCyan", Rgb([0, 128, 128])),
    ("darkGreen", Rgb([0, 128, 0])),
    ("darkMagenta", Rgb([128, 0, 128])),
    ("darkRed", Rgb([128, 0, 0])),
    ("darkYellow", Rgb([128, 128, 0])),
    ("darkGray", Rgb([128, 128, 128])),
    ("lightGray", Rgb([192, 192, 192])),
];

/// The highlight colours Word offers, in its order.
pub const HIGHLIGHTS: [Rgb; 15] = [
    Rgb([255, 255, 0]),
    Rgb([0, 255, 0]),
    Rgb([0, 255, 255]),
    Rgb([255, 0, 255]),
    Rgb([0, 0, 255]),
    Rgb([255, 0, 0]),
    Rgb([0, 0, 128]),
    Rgb([0, 128, 128]),
    Rgb([0, 128, 0]),
    Rgb([128, 0, 128]),
    Rgb([128, 0, 0]),
    Rgb([128, 128, 0]),
    Rgb([128, 128, 128]),
    Rgb([192, 192, 192]),
    Rgb([0, 0, 0]),
];

/// The name `w:highlight` has for the colour nearest to `rgb`.
pub fn highlight_name(rgb: Rgb) -> &'static str {
    let dist = |c: Rgb| {
        (0..3)
            .map(|i| (i32::from(c.0[i]) - i32::from(rgb.0[i])).pow(2))
            .sum::<i32>()
    };
    HIGHLIGHT_NAMES
        .iter()
        .min_by_key(|(_, c)| dist(*c))
        .map_or("yellow", |(n, _)| n)
}

/// Font sizes Word's size list offers, in half-points.
pub const SIZES: [u32; 16] = [
    16, 18, 20, 22, 24, 28, 32, 36, 40, 44, 48, 52, 56, 72, 96, 144,
];
/// Smallest and largest font size, in half-points (1 and 1638 pt).
pub const MIN_SIZE: u32 = 2;
pub const MAX_SIZE: u32 = 3276;

/// The size after `size` (half-points) as Word's Increase and Decrease Font
/// Size go: through [`SIZES`], by tens above 72 pt, by ones below 8 pt.
pub fn step_size(size: u32, up: bool) -> u32 {
    let (first, last) = (SIZES[0], SIZES[SIZES.len() - 1]);
    let next = if up {
        if size < first {
            (size + 2).min(first)
        } else {
            SIZES
                .into_iter()
                .find(|&s| s > size)
                .unwrap_or((size / 20 + 1) * 20)
        }
    } else if size > last {
        (size.saturating_sub(1) / 20 * 20).max(last)
    } else {
        SIZES
            .into_iter()
            .rev()
            .find(|&s| s < size)
            .unwrap_or(size.saturating_sub(2))
    };
    next.clamp(MIN_SIZE, MAX_SIZE)
}

/// Strikethrough, highlight and shading as one level (a style, a run) sets
/// them; `None` where it says nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Marks {
    pub strike: Option<bool>,
    pub double_strike: Option<bool>,
    pub highlight: Option<Option<Rgb>>,
    pub shade: Option<Option<Rgb>>,
}

impl Marks {
    /// What `p` sets replaces what's here.
    pub fn overlay(&mut self, p: &RunProps) {
        for x in p.extras.iter() {
            let name = element_name(x);
            if !matches!(name, "strike" | "dstrike" | "highlight" | "shd") {
                continue;
            }
            let Some(el) = xml::parse(x) else { continue };
            match name {
                "strike" => self.strike = Some(el.on()),
                "dstrike" => self.double_strike = Some(el.on()),
                "highlight" => {
                    self.highlight = Some(el.attr("val").and_then(|v| {
                        HIGHLIGHT_NAMES
                            .iter()
                            .find(|(n, _)| *n == v)
                            .map(|(_, c)| *c)
                    }))
                }
                _ => self.shade = Some(shade_of(&el)),
            }
        }
    }

    pub fn of(p: &RunProps) -> Self {
        let mut m = Self::default();
        m.overlay(p);
        m
    }

    pub fn struck(&self) -> bool {
        self.strike == Some(true) || self.double_strike == Some(true)
    }
}

/// The colour a run's `w:shd` fills with: its fill, mixed with the
/// pattern's colour for the percentages (`pct15`).
fn shade_of(el: &El) -> Option<Rgb> {
    let color = |a: &str| el.attr(a).and_then(Rgb::parse);
    let fill = color("fill");
    let pct = match el.attr("val").unwrap_or("clear") {
        "nil" => return None,
        "solid" => 100,
        v => v
            .strip_prefix("pct")
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(0)
            .min(100),
    };
    if pct == 0 {
        return fill;
    }
    let (bg, fg) = (
        fill.unwrap_or(Rgb([255; 3])).0,
        color("color").unwrap_or(Rgb([0; 3])).0,
    );
    Some(Rgb(std::array::from_fn(|i| {
        ((u32::from(bg[i]) * (100 - pct) + u32::from(fg[i]) * pct + 50) / 100) as u8
    })))
}

/// One change to the character formatting of text.
#[derive(Clone, Debug, PartialEq)]
pub enum CharChange {
    /// A typeface, for every script.
    Font(String),
    /// Half-points.
    Size(u32),
    /// The next larger (`true`) or smaller size, run by run.
    SizeStep(bool),
    /// `None`: automatic (black).
    Color(Option<Rgb>),
    /// One of [`HIGHLIGHTS`] (others become the nearest); `None`: none.
    Highlight(Option<Rgb>),
    Strike(bool),
    /// Back to what the styles say (direct formatting only: the character
    /// style, the language and tracked changes stay).
    Clear,
}

/// How text looks, styles included. `None`: it differs within the
/// selection (for the highlight also: there is none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharLook {
    pub font: Option<String>,
    pub size_pt: Option<f32>,
    pub color: Option<Rgb>,
    pub highlight: Option<Rgb>,
    /// All of it is struck through (once or twice).
    pub strike: bool,
}

/// Formatting picked up by Format Painter.
#[derive(Clone, Debug)]
pub struct PaintFormat {
    run: RunProps,
    look: ResolvedRun,
    /// The paragraph's too, when a whole one (or only a caret) was picked.
    para: Option<ParaProps>,
}

/// Run properties that aren't formatting: Clear Formatting and Format
/// Painter leave them as they are.
const KEPT: [&str; 11] = [
    "ins",
    "del",
    "moveFrom",
    "moveTo",
    "rPrChange",
    "lang",
    "noProof",
    "rtl",
    "cs",
    "oMath",
    "specVanish",
];

/// The same for paragraph properties: the mark's own, a section break, a
/// tracked change.
const KEPT_PARA: [&str; 3] = ["rPr", "sectPr", "pPrChange"];

/// Set the element `name` to `xml`, in the schema's order (so the same
/// formatting always compares equal).
fn put(extras: &mut Extras, name: &str, xml: &str) {
    let rank = |n: &str| {
        RPR_ORDER
            .iter()
            .position(|x| *x == n)
            .unwrap_or(RPR_ORDER.len())
    };
    extras.remove(name);
    let at = extras
        .iter()
        .position(|x| rank(element_name(x)) > rank(name))
        .unwrap_or(extras.0.len());
    extras.0.insert(at, xml.into());
}

/// Apply `change`: `inherited` is how the text looks without its direct
/// formatting, `now` how it looks with it.
fn apply(p: &mut RunProps, change: &CharChange, inherited: &ResolvedRun, now: &ResolvedRun) {
    match change {
        CharChange::Font(name) => {
            p.fonts = Fonts {
                hint: p.fonts.hint.take(),
                ..Fonts::family(name)
            };
            p.extras.remove("rFonts");
        }
        CharChange::Size(size) => {
            let size = (*size).clamp(MIN_SIZE, MAX_SIZE);
            p.size = Some(size);
            p.extras.remove("sz");
            // Arabic and Hebrew text has its own size in Word.
            put(
                &mut p.extras,
                "szCs",
                &format!("<w:szCs w:val=\"{size}\"/>"),
            );
        }
        CharChange::SizeStep(up) => {
            let size = step_size((now.size_pt * 2.0).round() as u32, *up);
            apply(p, &CharChange::Size(size), inherited, now);
        }
        CharChange::Color(Some(c)) => {
            p.color = Some(*c);
            p.extras.remove("color");
        }
        CharChange::Color(None) => {
            p.color = None;
            p.extras.remove("color");
            let black = Rgb([0, 0, 0]);
            if inherited.color != black {
                p.color = Some(black);
                put(&mut p.extras, "color", "<w:color w:val=\"auto\"/>");
            }
        }
        CharChange::Highlight(Some(c)) => {
            let xml = format!("<w:highlight w:val=\"{}\"/>", highlight_name(*c));
            put(&mut p.extras, "highlight", &xml);
        }
        CharChange::Highlight(None) => {
            p.extras.remove("highlight");
            if inherited.highlight.is_some() {
                put(&mut p.extras, "highlight", "<w:highlight w:val=\"none\"/>");
            }
        }
        CharChange::Strike(on) => {
            p.extras.remove("strike");
            p.extras.remove("dstrike");
            if inherited.double_strike {
                put(&mut p.extras, "dstrike", "<w:dstrike w:val=\"0\"/>");
            }
            if *on && !inherited.strike {
                put(&mut p.extras, "strike", "<w:strike/>");
            } else if !*on && inherited.strike {
                put(&mut p.extras, "strike", "<w:strike w:val=\"0\"/>");
            }
        }
        CharChange::Clear => {
            let mut extras = std::mem::take(&mut p.extras);
            extras.0.retain(|x| KEPT.contains(&element_name(x)));
            *p = RunProps {
                style: p.style.take(),
                extras,
                ..RunProps::default()
            };
        }
    }
}

/// The part of paragraph `i` between `start` and `end`.
fn part_of(p: &Paragraph, i: usize, start: Position, end: Position) -> std::ops::Range<usize> {
    let a = if i == start.para { start.offset } else { 0 };
    let b = if i == end.para {
        end.offset
    } else {
        p.text.len()
    };
    a..b.max(a)
}

impl Document {
    /// `change` on run properties of text in `p`.
    fn change_run(&self, p: &Paragraph, props: &mut RunProps, change: &CharChange) {
        let bare = RunProps {
            style: props.style.clone(),
            ..RunProps::default()
        };
        let (inherited, now) = (self.resolve_run(p, &bare), self.resolve_run(p, props));
        apply(props, change, &inherited, &now);
    }

    /// `change` on the formatting of the text typed next in paragraph
    /// `para` (only a caret, nothing selected).
    pub fn change_typing(&self, para: usize, props: &mut RunProps, change: &CharChange) {
        self.change_run(self.paragraph(para), props, change);
    }

    /// Change the character formatting of a non-empty selection (one undo
    /// step). `false` when nothing is selected.
    pub fn change_chars(&mut self, sel: Selection, change: &CharChange) -> bool {
        let sel = self.clamp_selection(sel);
        let (start, end) = sel.ordered();
        if start == end {
            return false;
        }
        let whole_end = end == self.end();
        let mut out = Vec::with_capacity(end.para - start.para + 1);
        for (i, old) in self.paragraphs[start.para..=end.para].iter().enumerate() {
            let i = i + start.para;
            let mut p = old.clone();
            let r = part_of(old, i, start, end);
            if !r.is_empty() {
                p.format_runs(r, &|run: &mut Run| {
                    // Pictures, note numbers and field marks have nothing
                    // to clear that isn't what they are.
                    if *change != CharChange::Clear || run.object.is_none() {
                        self.change_run(old, &mut run.props, change);
                    }
                });
            } else if old.text.is_empty() && !self.track && (i < end.para || whole_end) {
                // An empty line in the selection: its height, and what is
                // typed there. (Its mark's changes can't be tracked.)
                self.change_run(old, &mut p.runs[0].props, change);
            }
            out.push(p);
        }
        self.commit_format(sel, start.para, out);
        true
    }

    fn commit_format(&mut self, sel: Selection, first: usize, mut new: Vec<Paragraph>) {
        self.track_formats(first, &mut new);
        self.replace(first, new.len(), new, (sel, sel), Kind::Other, true);
    }

    /// Whether all the selected text (or text typed at the caret) is struck
    /// through.
    pub fn is_struck(&self, sel: Selection) -> bool {
        self.all_runs(sel, |r| r.strike || r.double_strike)
    }

    /// How the text of `sel` looks; `typing` is the pending formatting at a
    /// caret. At most `max_runs` runs are read (a selection of a long
    /// document is told from its start).
    pub fn char_look(
        &self,
        sel: Selection,
        typing: Option<&RunProps>,
        max_runs: usize,
    ) -> CharLook {
        let whole = |r: ResolvedRun| CharLook {
            strike: r.strike || r.double_strike,
            font: Some(r.font),
            size_pt: Some(r.size_pt),
            color: Some(r.color),
            highlight: r.highlight,
        };
        let sel = self.clamp_selection(sel);
        let (start, end) = sel.ordered();
        if start == end {
            return whole(match typing {
                Some(p) => self.resolve_run(self.paragraph(start.para), p),
                None => self.resolved_at(start),
            });
        }
        let mut look: Option<CharLook> = None;
        // Runs formatted like the one before need no resolving.
        let mut last: Option<(Option<&str>, Option<&str>, &RunProps)> = None;
        let mut seen = 0;
        'paras: for i in start.para..=end.para {
            let p = &self.paragraphs[i];
            let part = part_of(p, i, start, end);
            for (range, run) in p.run_ranges() {
                if range.end <= part.start || range.start >= part.end || run.object.is_some() {
                    continue;
                }
                seen += 1;
                if seen > max_runs {
                    break 'paras;
                }
                let key = (p.props.style.as_deref(), self.table_style_of(p), &run.props);
                if last == Some(key) {
                    continue;
                }
                last = Some(key);
                let now = whole(self.resolve_run(p, &run.props));
                let Some(l) = &mut look else {
                    look = Some(now);
                    continue;
                };
                if l.font != now.font {
                    l.font = None;
                }
                if l.size_pt != now.size_pt {
                    l.size_pt = None;
                }
                if l.color != now.color {
                    l.color = None;
                }
                if l.highlight != now.highlight {
                    l.highlight = None;
                }
                l.strike &= now.strike;
                if *l == CharLook::default() {
                    break 'paras;
                }
            }
        }
        // Only empty lines or objects.
        look.unwrap_or_else(|| whole(self.resolved_at(start)))
    }

    /// Pick up the formatting at the caret (`typing`: pending there) or the
    /// start of the selection, for [`Self::paint_format`]: the character
    /// formatting, and the paragraph's when a whole one or none is selected.
    pub fn copy_format(&self, sel: Selection, typing: Option<&RunProps>) -> PaintFormat {
        let sel = self.clamp_selection(sel);
        let (start, end) = sel.ordered();
        let p = self.paragraph(start.para);
        let mut run = match typing {
            Some(t) if start == end => t.clone(),
            _ if start == end => p.props_at(start.offset),
            _ => p
                .run_ranges()
                .find(|(r, run)| r.end > start.offset && run.object.is_none())
                .map_or_else(|| p.props_at(start.offset), |(_, run)| run.props.clone()),
        };
        run.extras.0.retain(|x| !KEPT.contains(&element_name(x)));
        let whole = start == end
            || (start.offset == 0 && (end.para > start.para || end.offset == p.text.len()));
        PaintFormat {
            look: self.resolve_run(p, &run),
            run,
            para: whole.then(|| {
                let mut props = p.props.clone();
                props
                    .extras
                    .0
                    .retain(|x| !KEPT_PARA.contains(&element_name(x)));
                props
            }),
        }
    }

    /// Give the selected text (or an empty paragraph with the caret) the
    /// formatting picked up. The paragraph formatting goes to paragraphs
    /// selected whole; elsewhere the text only gets the look. One undo
    /// step; `false` when there is nothing to format.
    pub fn paint_format(&mut self, sel: Selection, format: &PaintFormat) -> bool {
        let sel = self.clamp_selection(sel);
        let (start, end) = sel.ordered();
        if start == end && !self.paragraphs[start.para].text.is_empty() {
            return false;
        }
        let mut out = Vec::with_capacity(end.para - start.para + 1);
        for (i, old) in self.paragraphs[start.para..=end.para].iter().enumerate() {
            let i = i + start.para;
            let mut p = old.clone();
            let r = part_of(old, i, start, end);
            // The end of a selection at a line's start doesn't take it in.
            let empty_end = i == end.para && end.offset == 0 && i > start.para;
            if let Some(para) = &format.para
                && r == (0..old.text.len())
                && !empty_end
            {
                let mut props = para.clone();
                for x in old.props.extras.iter() {
                    if KEPT_PARA.contains(&element_name(x)) {
                        props.extras.push(x);
                    }
                }
                p.props = props;
            }
            // (Text resolves against its paragraph as it will be.)
            let now = Paragraph {
                props: p.props.clone(),
                cell: p.cell,
                ..Paragraph::default()
            };
            if !r.is_empty() {
                p.format_runs(r, &|run: &mut Run| {
                    if run.object.is_none() {
                        self.paint_run(&now, &mut run.props, format);
                    }
                });
            } else if old.text.is_empty() && !self.track && !empty_end {
                self.paint_run(&now, &mut p.runs[0].props, format);
            }
            out.push(p);
        }
        self.commit_format(sel, start.para, out);
        true
    }

    /// `props` of text in `p` as picked up: the same direct formatting, and
    /// what the source's styles gave it that the styles here don't.
    fn paint_run(&self, p: &Paragraph, props: &mut RunProps, format: &PaintFormat) {
        let mut q = format.run.clone();
        for x in props.extras.iter() {
            if KEPT.contains(&element_name(x)) {
                put(&mut q.extras, element_name(x), x);
            }
        }
        let want = &format.look;
        let got = self.resolve_run(p, &q);
        if got.font != want.font {
            self.change_run(p, &mut q, &CharChange::Font(want.font.clone()));
        }
        if got.size_pt != want.size_pt {
            let size = (want.size_pt * 2.0).round() as u32;
            self.change_run(p, &mut q, &CharChange::Size(size));
        }
        if got.color != want.color {
            q.color = Some(want.color);
            q.extras.remove("color");
        }
        for (toggle, got, want) in [
            (Toggle::Bold, got.bold, want.bold),
            (Toggle::Italic, got.italic, want.italic),
            (Toggle::Underline, got.underline, want.underline),
        ] {
            if got != want {
                toggle.set(&mut q, want);
            }
        }
        if (got.strike, got.double_strike) != (want.strike, want.double_strike) {
            let on = want.strike || want.double_strike;
            self.change_run(p, &mut q, &CharChange::Strike(on));
        }
        if got.highlight != want.highlight {
            self.change_run(p, &mut q, &CharChange::Highlight(want.highlight));
        }
        *props = q;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fmt_track::FormatItem;
    use crate::review::RevKind;

    const YELLOW: Rgb = Rgb([255, 255, 0]);
    const RED: Rgb = Rgb([192, 0, 0]);

    fn doc(paras: &[&str]) -> Document {
        Document::from_paragraphs(paras.iter().map(|t| Paragraph::new(*t)).collect())
    }

    fn sel(a: (usize, usize), b: (usize, usize)) -> Selection {
        Selection {
            anchor: Position::new(a.0, a.1),
            head: Position::new(b.0, b.1),
        }
    }

    fn look(d: &Document, s: Selection) -> CharLook {
        d.char_look(s, None, usize::MAX)
    }

    fn reopened(d: &mut Document) -> (Document, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.docx");
        d.save_as(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut body = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut body)
            .unwrap();
        (Document::open(&path).unwrap(), body)
    }

    #[test]
    fn sizes_step_as_in_word() {
        let up = |pt: f32| step_size((pt * 2.0) as u32, true) as f32 / 2.0;
        let down = |pt: f32| step_size((pt * 2.0) as u32, false) as f32 / 2.0;
        assert_eq!((up(11.0), up(12.0), up(28.0)), (12.0, 14.0, 36.0));
        assert_eq!((up(72.0), up(80.0), up(75.0)), (80.0, 90.0, 80.0));
        assert_eq!((up(5.0), up(7.5), up(1638.0)), (6.0, 8.0, 1638.0));
        assert_eq!((down(12.0), down(11.5), down(8.0)), (11.0, 11.0, 7.0));
        assert_eq!((down(90.0), down(80.0), down(75.0)), (80.0, 72.0, 72.0));
        assert_eq!(down(1.0), 1.0);
    }

    #[test]
    fn highlights_have_names() {
        for c in HIGHLIGHTS {
            let name = highlight_name(c);
            assert!(HIGHLIGHT_NAMES.contains(&(name, c)), "{name}");
        }
        assert_eq!(highlight_name(Rgb([250, 250, 20])), "yellow");
    }

    #[test]
    fn every_change_applies_saves_and_reads_back() {
        let mut d = doc(&["one two three"]);
        let s = sel((0, 4), (0, 7));
        for c in [
            CharChange::Font("Arial".into()),
            CharChange::Size(33),
            CharChange::Color(Some(RED)),
            CharChange::Highlight(Some(YELLOW)),
            CharChange::Strike(true),
        ] {
            assert!(d.change_chars(s, &c));
        }
        let want = CharLook {
            font: Some("Arial".into()),
            size_pt: Some(16.5),
            color: Some(RED),
            highlight: Some(YELLOW),
            strike: true,
        };
        assert_eq!(look(&d, s), want);
        assert_eq!(
            look(&d, sel((0, 0), (0, 3))).font.as_deref(),
            Some("Calibri")
        );
        let (back, body) = reopened(&mut d);
        assert_eq!(look(&back, s), want);
        for x in [
            "w:ascii=\"Arial\"",
            "<w:strike/>",
            "<w:sz w:val=\"33\"/><w:szCs w:val=\"33\"/><w:highlight w:val=\"yellow\"/>",
        ] {
            assert!(body.contains(x), "{x} in {body}");
        }
        // Each was one step.
        for _ in 0..5 {
            assert!(d.undo().is_some());
        }
        assert!(!d.can_undo());
        assert_eq!(d.paragraph(0).runs.len(), 1);
    }

    #[test]
    fn mixed_selections() {
        let mut d = doc(&["one two", "", "three"]);
        d.change_chars(sel((0, 0), (0, 3)), &CharChange::Font("Arial".into()));
        d.change_chars(sel((0, 0), (0, 3)), &CharChange::Strike(true));
        d.change_chars(sel((0, 0), (0, 3)), &CharChange::Highlight(Some(YELLOW)));
        let all = sel((0, 0), (2, 5));
        let l = look(&d, all);
        assert_eq!((l.font, l.highlight, l.strike), (None, None, false));
        assert_eq!(l.size_pt, Some(11.0));
        // Only the start is read of a long selection.
        assert!(d.char_look(all, None, 1).strike);
        assert!(!d.is_struck(all));
        // Sizes step run by run; the empty line between follows.
        d.change_chars(sel((0, 0), (0, 3)), &CharChange::Size(40));
        d.change_chars(all, &CharChange::SizeStep(true));
        let size = |p, o| d.resolved_at(Position::new(p, o)).size_pt;
        assert_eq!((size(0, 1), size(0, 5)), (22.0, 12.0));
        assert_eq!((size(1, 0), size(2, 2)), (12.0, 12.0));
    }

    #[test]
    fn verbatim_marks_in_files_are_read_and_replaced() {
        let mut d = doc(&["struck text"]);
        let s = sel((0, 0), (0, 11));
        d.format(s, |p| {
            p.extras.push("<w:dstrike/>");
            p.extras.push("<w:highlight w:val=\"darkCyan\"/>");
            p.extras
                .push("<w:shd w:val=\"pct50\" w:color=\"auto\" w:fill=\"FFFFFF\"/>");
        });
        let (mut d, _) = reopened(&mut d);
        let r = d.resolved_at(Position::new(0, 3));
        assert_eq!((r.strike, r.double_strike), (false, true));
        assert_eq!(r.highlight, Some(Rgb([0, 128, 128])));
        assert_eq!(r.shade, Some(Rgb([128, 128, 128])));
        assert!(look(&d, s).strike);
        d.change_chars(s, &CharChange::Strike(false));
        d.change_chars(s, &CharChange::Highlight(None));
        let l = look(&d, s);
        assert_eq!((l.strike, l.highlight), (false, None));
        d.change_chars(s, &CharChange::Clear);
        assert_eq!(d.paragraph(0).runs[0].props, RunProps::default());
    }

    #[test]
    fn styles_strike_and_highlight_and_can_be_overridden() {
        let mut d = doc(&["heading"]);
        let mut extras = Extras::default();
        extras.push("<w:strike/>");
        extras.push("<w:highlight w:val=\"yellow\"/>");
        let h = d.styles.styles.iter_mut().find(|s| s.id == "Heading1");
        h.unwrap().run.extras = extras;
        let s = sel((0, 0), (0, 7));
        d.set_style(s, Some("Heading1"));
        let l = look(&d, s);
        assert_eq!((l.strike, l.highlight), (true, Some(YELLOW)));
        d.change_chars(s, &CharChange::Strike(false));
        d.change_chars(s, &CharChange::Highlight(None));
        d.change_chars(s, &CharChange::Color(None));
        let l = look(&d, s);
        assert_eq!((l.strike, l.highlight), (false, None));
        assert_eq!(l.color, Some(Rgb([0, 0, 0])));
        // Clear goes back to the style; the paragraph keeps it.
        d.change_chars(s, &CharChange::Clear);
        let l = look(&d, s);
        assert_eq!((l.strike, l.highlight), (true, Some(YELLOW)));
        assert_eq!(l.size_pt, Some(16.0));
    }

    #[test]
    fn clear_keeps_the_character_style_and_language() {
        let mut d = doc(&["link"]);
        let s = sel((0, 0), (0, 4));
        d.format(s, |p| {
            p.style = Some("Hyperlink".into());
            p.bold = Some(true);
            p.extras.push("<w:lang w:val=\"id-ID\"/>");
            p.extras.push("<w:caps/>");
        });
        d.change_chars(s, &CharChange::Clear);
        let p = &d.paragraph(0).runs[0].props;
        assert_eq!(p.style.as_deref(), Some("Hyperlink"));
        assert_eq!(p.bold, None);
        let extras: Vec<&str> = p.extras.iter().collect();
        assert_eq!(extras, ["<w:lang w:val=\"id-ID\"/>"]);
    }

    #[test]
    fn changes_are_tracked_as_formatting() {
        let mut d = doc(&["one two"]);
        d.set_track_changes(true, Selection::default());
        let s = sel((0, 0), (0, 3));
        let kinds = |d: &Document| -> Vec<(RevKind, Vec<FormatItem>)> {
            d.changes()
                .into_iter()
                .map(|c| (c.kind, c.format))
                .collect()
        };
        d.change_chars(s, &CharChange::Strike(true));
        assert_eq!(
            kinds(&d),
            [(RevKind::Format, vec![FormatItem::Strike(true)])],
            "strikethrough is no deletion"
        );
        // Accepting all keeps the struck text.
        let mut acc = d.clone();
        acc.resolve_all(true, Selection::default());
        assert_eq!(acc.paragraph(0).text, "one two");
        assert!(acc.is_struck(s));
        let mut rej = d.clone();
        rej.resolve_all(false, Selection::default());
        assert!(!rej.is_struck(s));
        // Off again, and a size there and back: nothing to record.
        d.change_chars(s, &CharChange::Strike(false));
        d.change_chars(s, &CharChange::Size(40));
        assert_eq!(
            kinds(&d),
            [(RevKind::Format, vec![FormatItem::Size(Some(40))])]
        );
        d.change_chars(s, &CharChange::Size(22));
        assert!(kinds(&d).is_empty(), "{:?}", kinds(&d));
        d.change_chars(s, &CharChange::Highlight(Some(YELLOW)));
        assert_eq!(
            kinds(&d),
            [(RevKind::Format, vec![FormatItem::Highlight(true)])]
        );
    }

    #[test]
    fn typing_after_a_change_at_the_caret() {
        let mut d = doc(&["ab"]);
        let at = Position::new(0, 1);
        let mut props = d.run_props_at(at);
        d.change_typing(0, &mut props, &CharChange::Highlight(Some(YELLOW)));
        d.change_typing(0, &mut props, &CharChange::SizeStep(true));
        let l = d.char_look(Selection::caret(at), Some(&props), 10);
        assert_eq!((l.highlight, l.size_pt), (Some(YELLOW), Some(12.0)));
        d.insert_text(Selection::caret(at), "X", Some(props));
        assert_eq!(look(&d, sel((0, 1), (0, 2))).highlight, Some(YELLOW));
        assert_eq!(look(&d, sel((0, 0), (0, 1))).highlight, None);
    }

    #[test]
    fn painter_copies_a_paragraph_or_only_the_look() {
        let mut d = doc(&["Title", "plain words here", "last"]);
        let title = sel((0, 0), (0, 5));
        d.set_style(title, Some("Heading1"));
        d.set_align(title, crate::Align::Center);
        d.change_chars(title, &CharChange::Strike(true));
        let caret = d.copy_format(Selection::caret(Position::new(0, 2)), None);
        // A word: the look only.
        let word = sel((1, 6), (1, 11));
        assert!(d.paint_format(word, &caret));
        assert_eq!(d.paragraph(1).props, ParaProps::default());
        assert_eq!(look(&d, word), look(&d, title));
        assert_eq!(look(&d, sel((1, 0), (1, 5))).size_pt, Some(11.0));
        d.undo();
        assert_eq!(d.paragraph(1).runs.len(), 1, "one step");
        // A whole paragraph: its style and alignment too.
        assert!(d.paint_format(sel((1, 0), (1, 16)), &caret));
        assert_eq!(d.paragraph(1).props, d.paragraph(0).props);
        assert_eq!(d.paragraph(1).runs[0].props, d.paragraph(0).runs[0].props);
        // Picked from part of a paragraph: characters only.
        let part = d.copy_format(sel((0, 0), (0, 3)), None);
        assert!(d.paint_format(sel((2, 0), (2, 4)), &part));
        assert_eq!(d.paragraph(2).props, ParaProps::default());
        assert!(d.is_struck(sel((2, 0), (2, 4))));
        // Nothing selected in text: nothing to do.
        assert!(!d.paint_format(Selection::caret(Position::new(2, 1)), &part));
    }
}
