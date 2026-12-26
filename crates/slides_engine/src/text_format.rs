//! Character and paragraph formatting of selected text: typeface, size,
//! colour, strikethrough, alignment, line spacing. A change applies to a
//! selection in one shape, to every cell of a table, or to the text of
//! several shapes, always as one undo step.

use anyhow::{Context as _, bail};
use docs_engine::{Rgb, Selection, Toggle};

use crate::edit::set_toggle;
use crate::group::ShapeRef;
use crate::history::{Focus, Kind};
use crate::model::*;
use crate::presentation::Presentation;
use crate::render::{resolve_with, struck};
use crate::shape::strip_elements;
use crate::sheet_shape::{clear_color, set_color, set_typeface};
use crate::table_edit::TableOp;
use crate::text_ops;
use crate::theme::ListStyle;

/// Smallest and largest size, in hundredths of a point (PowerPoint's).
pub const MIN_SIZE: u32 = 100;
pub const MAX_SIZE: u32 = 400_000;

/// The sizes "larger" and "smaller" step through (PowerPoint's list), in
/// hundredths of a point.
pub const SIZES: [u32; 24] = [
    800, 900, 1000, 1050, 1100, 1200, 1400, 1600, 1800, 2000, 2400, 2800, 3200, 3600, 4000, 4400,
    4800, 5400, 6000, 6600, 7200, 8000, 8800, 9600,
];

/// One formatting change.
#[derive(Clone, Debug, PartialEq)]
pub enum TextChange {
    Toggle(Toggle, bool),
    Strike(bool),
    /// A typeface, or a theme font reference (`+mj-lt`, `+mn-lt`).
    Font(String),
    /// Hundredths of a point.
    Size(u32),
    /// The next larger (`true`) or smaller size, run by run.
    SizeStep(bool),
    /// `Scheme` or `Rgb`; `None` takes the text's own colour off.
    Color(Paint),
    /// Back to the formatting the text inherits.
    Clear,
    Align(Align),
    /// 1/1000 % of a line (100 000 = single).
    LineSpacing(u32),
    /// Take over another run's character formatting (the Format Painter,
    /// see [`crate::format_painter`]); language and links stay the text's own.
    Like(Box<RunProps>),
}

impl TextChange {
    /// Changes whole paragraphs, not characters.
    pub fn is_paragraph(&self) -> bool {
        matches!(self, Self::Align(_) | Self::LineSpacing(_))
    }
}

/// How selected text looks, inheritance included. `None`: it differs
/// within the selection (or isn't known, for a table style's colours).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextLook {
    pub font: Option<String>,
    /// Hundredths of a point.
    pub size: Option<u32>,
    pub color: Option<Rgb>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub align: Option<Align>,
    /// 1/1000 % of a line; `None` also for exact spacing in points.
    pub line_spacing: Option<u32>,
}

/// The size after `size` going up or down [`SIZES`]; past its ends, steps
/// of 10 pt up and 1 pt down.
pub fn step_size(size: u32, up: bool) -> u32 {
    let next = if up {
        SIZES
            .iter()
            .copied()
            .find(|&s| s > size)
            .filter(|_| size >= SIZES[0])
            .unwrap_or(if size < SIZES[0] {
                size + 100
            } else {
                size + 1000
            })
    } else {
        let last = SIZES[SIZES.len() - 1];
        if size > last {
            size.saturating_sub(1000).max(last)
        } else {
            SIZES
                .iter()
                .rev()
                .copied()
                .find(|&s| s < size)
                .unwrap_or(size.saturating_sub(100))
        }
    };
    next.clamp(MIN_SIZE, MAX_SIZE)
}

/// What a change needs from the presentation, looked up before editing.
struct Plan {
    /// The size each paragraph's text inherits.
    sizes: Vec<u32>,
    /// A theme colour's look on this slide.
    shown_color: Option<Rgb>,
    /// A theme font reference's typeface.
    shown_font: Option<String>,
}

/// The attributes of `a:rPr` that Clear and [`TextChange::Like`] replace.
fn is_char_attr(name: &str) -> bool {
    matches!(
        name,
        "u" | "strike" | "baseline" | "cap" | "spc" | "kern" | "normalizeH"
    )
}

/// The children of `a:rPr` after its fill that are formatting: links, the
/// direction and extensions aren't.
const CHAR_ELEMENTS: [&str; 11] = [
    "latin",
    "ea",
    "cs",
    "sym",
    "highlight",
    "effectLst",
    "effectDag",
    "uLnTx",
    "uLn",
    "uFillTx",
    "uFill",
];

/// The rest of `a:rPr`'s children, which stay with their text.
const OWN_ELEMENTS: [&str; 4] = ["hlinkClick", "hlinkMouseOver", "rtl", "extLst"];

/// Take a run's own formatting off, but not its language and links.
fn clear_run(p: &mut RunProps) {
    let mut extra = std::mem::take(&mut p.extra);
    extra.attrs.retain(|(k, _)| !is_char_attr(k));
    extra.pre.clear();
    extra.post = strip_elements(&extra.post, &CHAR_ELEMENTS);
    *p = RunProps {
        extra,
        ..RunProps::default()
    };
}

/// Change a run's formatting; `inherited` is the size it has without its own.
fn change_run(p: &mut RunProps, change: &TextChange, inherited: u32, plan: &Plan) {
    match change {
        TextChange::Toggle(t, on) => set_toggle(p, *t, *on),
        TextChange::Strike(on) => {
            p.extra.attrs.retain(|(k, _)| k != "strike");
            let v = if *on { "sngStrike" } else { "noStrike" };
            p.extra.attrs.push(("strike".into(), v.into()));
        }
        TextChange::Font(face) => {
            set_typeface(p, Some(face));
            if face.starts_with('+') {
                p.shown_font = plan.shown_font.clone();
            }
        }
        TextChange::Size(s) => p.size = Some((*s).clamp(MIN_SIZE, MAX_SIZE)),
        TextChange::SizeStep(up) => p.size = Some(step_size(p.size.unwrap_or(inherited), *up)),
        TextChange::Color(Paint::Rgb(c)) => set_color(p, *c),
        TextChange::Color(Paint::Scheme(s)) => {
            clear_color(p);
            // After an outline (`a:ln`), as the schema orders them.
            p.extra.pre.push_str(&format!(
                "<a:solidFill><a:schemeClr val=\"{}\"/></a:solidFill>",
                crate::xml::esc_attr(s)
            ));
            p.shown_color = plan.shown_color;
        }
        TextChange::Color(_) => clear_color(p),
        TextChange::Clear => clear_run(p),
        TextChange::Like(like) => {
            clear_run(p);
            let own = std::mem::take(&mut p.extra);
            *p = (**like).clone();
            p.extra.attrs.retain(|(k, _)| is_char_attr(k));
            p.extra.attrs.extend(own.attrs);
            // Formatting comes before links and the direction in `a:rPr`.
            p.extra.post = strip_elements(&p.extra.post, &OWN_ELEMENTS) + &own.post;
        }
        TextChange::Align(_) | TextChange::LineSpacing(_) => {}
    }
}

/// Apply `changes` in order, each with its plan.
fn change_all(paras: &mut [TextPara], sel: Selection, changes: &[TextChange], plans: &[Plan]) {
    for (change, plan) in changes.iter().zip(plans) {
        change_paras(paras, sel, change, plan);
    }
}

fn change_paras(paras: &mut [TextPara], sel: Selection, change: &TextChange, plan: &Plan) {
    let (a, b) = sel.ordered();
    let last = b.para.min(paras.len().saturating_sub(1));
    for i in a.para..=last {
        match change {
            TextChange::Align(al) => paras[i].props.align = Some(*al),
            TextChange::LineSpacing(pct) => {
                let pp = &mut paras[i].props;
                pp.style.line_spacing = Some(Spacing::Pct(*pct as i32));
                // `a:lnSpc` comes first in `a:pPr`.
                pp.extra.pre = format!(
                    "<a:lnSpc><a:spcPct val=\"{pct}\"/></a:lnSpc>{}",
                    strip_elements(&pp.extra.pre, &["lnSpc"])
                );
            }
            _ => {
                let inherited = plan.sizes.get(i).copied().unwrap_or(1800);
                // One paragraph at a time: they inherit different sizes.
                let len = paras[i].text.len();
                let from = if i == a.para { a.offset } else { 0 };
                let to = if i == b.para { b.offset } else { len };
                let part = Selection {
                    anchor: docs_engine::Position::new(0, from.min(len)),
                    head: docs_engine::Position::new(0, to.min(len)),
                };
                text_ops::format(&mut paras[i..=i], part, &|p| {
                    change_run(p, change, inherited, plan)
                });
            }
        }
    }
}

/// Collects a value over the runs: the common one, or `None` once two differ.
#[derive(Default)]
enum Common<T> {
    #[default]
    Unseen,
    One(T),
    Mixed,
}

impl<T: PartialEq> Common<T> {
    fn add(&mut self, v: T) {
        match self {
            Self::Unseen => *self = Self::One(v),
            Self::One(x) if *x == v => {}
            _ => *self = Self::Mixed,
        }
    }

    fn get(self) -> Option<T> {
        match self {
            Self::One(v) => Some(v),
            _ => None,
        }
    }
}

impl Presentation {
    /// The list style shape or cell `r`'s text takes, before its own
    /// paragraph and run formatting (a table style's isn't in it).
    fn text_levels(&self, r: ShapeRef) -> Option<ListStyle> {
        let Some((row, col)) = r.cell_at() else {
            return Some(self.text_chain(r.0, self.shape(r)?).0);
        };
        let mut ls = self.master_of(r.0).other_style.clone();
        ls.overlay(&self.default_style);
        if let Some(b) = &self.table(r.0, r.1)?.cell(row, col)?.text {
            ls.overlay(&b.list);
        }
        Some(ls)
    }

    fn plans(&self, r: ShapeRef, changes: &[TextChange]) -> Option<Vec<Plan>> {
        changes.iter().map(|c| self.plan(r, c)).collect()
    }

    /// Apply `changes` to all of `r`'s text inside an edit already being
    /// recorded; a shape with no text (or text Kantor can't edit) stays.
    pub(crate) fn format_all_text(
        &mut self,
        r: ShapeRef,
        changes: &[TextChange],
    ) -> anyhow::Result<()> {
        let plans = self.plans(r, changes).context("no such shape")?;
        let body = self
            .slide_mut(r.0)?
            .shape_at_mut(r.1, r.2)
            .and_then(|s| s.text.as_mut());
        if let Some(body) = body.filter(|b| b.locked.is_none()) {
            let all = Selection {
                anchor: docs_engine::Position::default(),
                head: text_ops::end(&body.paras),
            };
            change_all(&mut body.paras, all, changes, &plans);
        }
        Ok(())
    }

    /// The character formatting text at `sel`'s start has, with what it
    /// inherits made its own, so other text can take it over
    /// ([`TextChange::Like`]). Colours and fonts of the theme stay theme
    /// references. `typing`: formatting chosen at the caret.
    pub(crate) fn run_like(
        &self,
        r: ShapeRef,
        sel: Selection,
        typing: Option<&RunProps>,
    ) -> Option<RunProps> {
        let ls = self.text_levels(r)?;
        let blank = [TextPara::new("")];
        let paras = self
            .text_paras(r)
            .filter(|p| !p.is_empty())
            .unwrap_or(&blank);
        let (a, b) = sel.ordered();
        let (a, b) = (text_ops::clamp(paras, a), text_ops::clamp(paras, b));
        let para = &paras[a.para];
        let mut p = match typing {
            Some(t) if a == b => t.clone(),
            // The selection's first character, not the one before it.
            _ => {
                let first = para
                    .run_ranges()
                    .find(|(range, _)| a != b && (range.contains(&a.offset)));
                first.map_or_else(|| para.props_at(a.offset), |(_, run)| run.props.clone())
            }
        };
        let level = &ls.0[para.props.level.min(8) as usize];
        let theme = &self.master_of(r.0).theme;
        let run = resolve_with(theme.minor_font.as_deref(), level, &p, 1.0);
        p.bold = Some(run.bold);
        p.italic = Some(run.italic);
        if !p.shown_underline {
            p.underline = Some(run.underline);
        }
        p.size = Some(p.size.or(level.size).unwrap_or(1800));
        if p.shown_font.is_none() {
            let face = self
                .theme_fonts(r.0)
                .into_iter()
                .rev()
                .find(|(_, name)| *name == run.font)
                .map_or_else(|| run.font.clone(), |(face, _)| face.to_owned());
            set_typeface(&mut p, Some(&face));
            p.shown_font = Some(run.font);
        }
        // A fill of its own is in `color` or `extra.pre`; a table cell's
        // inherited colour comes from its table style, which isn't known.
        let own = p.color.or(p.shown_color).is_some() || p.extra.pre.contains("Fill");
        if !own && r.cell_at().is_none() {
            let paint = TextChange::Color(self.theme_paint(r.0, run.color));
            let plan = self.plan(r, &paint)?;
            change_run(&mut p, &paint, 0, &plan);
        }
        Some(p)
    }

    fn plan(&self, r: ShapeRef, change: &TextChange) -> Option<Plan> {
        let ls = self.text_levels(r)?;
        Some(Plan {
            sizes: self
                .text_paras(r)
                .unwrap_or_default()
                .iter()
                .map(|p| ls.0[p.props.level.min(8) as usize].size.unwrap_or(1800))
                .collect(),
            shown_color: match change {
                TextChange::Color(c) => self.paint_rgb(r.0, c),
                _ => None,
            },
            shown_font: match change {
                TextChange::Font(f) => self.master_of(r.0).theme.font(f),
                _ => None,
            },
        })
    }

    /// The theme's heading and body fonts: the reference written into the
    /// file and the typeface it stands for on `slide`.
    pub fn theme_fonts(&self, slide: usize) -> Vec<(&'static str, String)> {
        if slide >= self.slides.len() {
            return Vec::new();
        }
        let theme = &self.master_of(slide).theme;
        ["+mj-lt", "+mn-lt"]
            .into_iter()
            .filter_map(|f| Some((f, theme.font(f)?)))
            .collect()
    }

    /// Change `props`, the formatting of text about to be typed in
    /// paragraph `para` of `r`.
    pub fn change_typing(
        &self,
        r: ShapeRef,
        para: usize,
        props: &mut RunProps,
        change: &TextChange,
    ) {
        if let Some(plan) = self.plan(r, change) {
            let inherited = plan.sizes.get(para).copied().unwrap_or(1800);
            change_run(props, change, inherited, &plan);
        }
    }

    /// Apply `change` to the selected text of every target, as one undo
    /// step. Targets are one selection, cells of one table, or slide shapes.
    pub fn format_text(
        &mut self,
        targets: &[(ShapeRef, Selection)],
        change: &TextChange,
    ) -> anyhow::Result<()> {
        self.format_text_with(targets, std::slice::from_ref(change))
    }

    /// [`Self::format_text`] with several changes, still one undo step.
    pub fn format_text_with(
        &mut self,
        targets: &[(ShapeRef, Selection)],
        changes: &[TextChange],
    ) -> anyhow::Result<()> {
        let plans: Vec<Vec<Plan>> = targets
            .iter()
            .map(|(r, _)| self.plans(*r, changes))
            .collect::<Option<_>>()
            .context("no such shape")?;
        match targets {
            [] => Ok(()),
            &[(r, sel)] => {
                self.edit_text(r, Kind::Other, sel, true, |paras| {
                    change_all(paras, sel, changes, &plans[0]);
                    sel
                })?;
                Ok(())
            }
            &[(first, _), ..] if first.cell_at().is_some() => {
                let mut ops = Vec::with_capacity(targets.len());
                for ((r, sel), plan) in targets.iter().zip(&plans) {
                    let (row, col) = r.cell_at().context("not a table cell")?;
                    if (r.0, r.1) != (first.0, first.1) {
                        bail!("cells of different tables");
                    }
                    let mut paras = self
                        .text_paras(*r)
                        .map_or_else(|| vec![TextPara::new("")], <[TextPara]>::to_vec);
                    change_all(&mut paras, *sel, changes, plan);
                    ops.push(TableOp::Paras { row, col, paras });
                }
                self.edit_table(first.0, first.1, &ops)
            }
            &[(first, _), ..] => {
                let focus = || Focus::slide(first.0);
                self.record(Kind::Other, None, focus(), true, |p| {
                    for ((r, sel), plan) in targets.iter().zip(&plans) {
                        let body = p
                            .slide_mut(r.0)?
                            .shape_at_mut(r.1, r.2)
                            .and_then(|s| s.text.as_mut())
                            .context("This shape has no text")?;
                        if let Some(why) = &body.locked {
                            bail!("This text can't be edited yet: it has {why}");
                        }
                        change_all(&mut body.paras, *sel, changes, plan);
                    }
                    Ok(((), focus()))
                })
            }
        }
    }

    /// How the targets' text looks. `typing`: formatting chosen for the
    /// next typed text, shown instead of the text at a caret.
    pub fn text_look(
        &self,
        targets: &[(ShapeRef, Selection)],
        typing: Option<&RunProps>,
    ) -> Option<TextLook> {
        let mut font = Common::default();
        let mut size = Common::default();
        let mut color = Common::default();
        let mut align = Common::default();
        let mut spacing = Common::default();
        // Bold, italic, underline, strikethrough: on when all the text is.
        let mut on = [true; 4];
        let mut any = false;
        for &(r, sel) in targets {
            let Some(ls) = self.text_levels(r) else {
                continue;
            };
            let cell = r.cell_at().is_some();
            let minor = self.master_of(r.0).theme.minor_font.as_deref();
            let blank = [TextPara::new("")];
            let paras = self
                .text_paras(r)
                .filter(|p| !p.is_empty())
                .unwrap_or(&blank);
            let (a, b) = sel.ordered();
            let (a, b) = (text_ops::clamp(paras, a), text_ops::clamp(paras, b));
            let all_blank = paras.iter().all(|p| p.text.is_empty());
            for (i, p) in paras.iter().enumerate().take(b.para + 1).skip(a.para) {
                let level = &ls.0[p.props.level.min(8) as usize];
                align.add(p.props.align.or(level.align).unwrap_or_default());
                spacing.add(
                    match p.props.style.line_spacing.or(level.para.line_spacing) {
                        Some(Spacing::Pct(v)) => Some(v.max(0) as u32),
                        Some(Spacing::Pts(_)) => None,
                        None => Some(100_000),
                    },
                );
                let mut see = |props: &RunProps| {
                    any = true;
                    let run = resolve_with(minor, level, props, 1.0);
                    let known = !cell || props.color.or(props.shown_color).is_some();
                    color.add(known.then_some(run.color));
                    font.add(run.font);
                    size.add(props.size.or(level.size).unwrap_or(1800));
                    for (o, v) in
                        on.iter_mut()
                            .zip([run.bold, run.italic, run.underline, struck(props)])
                    {
                        *o &= v;
                    }
                };
                if a == b {
                    match typing {
                        Some(t) => see(t),
                        None => see(&p.props_at(a.offset)),
                    }
                } else if p.text.is_empty() {
                    // An empty line between others has nothing to show.
                    if all_blank {
                        see(&p.runs[0].props);
                    }
                } else {
                    let from = if i == a.para { a.offset } else { 0 };
                    let to = if i == b.para { b.offset } else { p.text.len() };
                    for (range, run) in p.run_ranges() {
                        if range.end > from && range.start < to {
                            see(&run.props);
                        }
                    }
                }
            }
        }
        any.then(|| TextLook {
            font: font.get(),
            size: size.get(),
            color: color.get().flatten(),
            bold: on[0],
            italic: on[1],
            underline: on[2],
            strike: on[3],
            align: align.get(),
            line_spacing: spacing.get().flatten(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use docs_engine::Position;

    #[test]
    fn sizes_step_through_the_list() {
        assert_eq!(step_size(1800, true), 2000);
        assert_eq!(step_size(1800, false), 1600);
        assert_eq!(step_size(1900, true), 2000);
        assert_eq!(step_size(1900, false), 1800);
        assert_eq!(step_size(9600, true), 10_600);
        assert_eq!(step_size(10_000, false), 9600);
        assert_eq!(step_size(700, true), 800);
        assert_eq!(step_size(800, false), 700);
        assert_eq!(step_size(100, false), MIN_SIZE);
        assert_eq!(step_size(MAX_SIZE, true), MAX_SIZE);
    }

    fn all(p: &Presentation, r: ShapeRef) -> (ShapeRef, Selection) {
        let head = text_ops::end(p.text_paras(r).unwrap());
        (
            r,
            Selection {
                anchor: Position::default(),
                head,
            },
        )
    }

    fn deck(text: &str) -> (Presentation, ShapeRef) {
        let mut p = Presentation::new();
        let i = p.add_text_box(0).unwrap();
        let r = ShapeRef::from((0, i));
        p.insert_text(r, Selection::default(), text, None).unwrap();
        (p, r)
    }

    #[test]
    fn formats_a_selection_and_survives_saving() {
        let (mut p, r) = deck("one two\nthree");
        let word = Selection {
            anchor: Position::new(0, 4),
            head: Position::new(0, 7),
        };
        for c in [
            TextChange::Font("Arial".into()),
            TextChange::Size(2350),
            TextChange::Color(Paint::Rgb(Rgb([0x12, 0x34, 0x56]))),
            TextChange::Strike(true),
        ] {
            p.format_text(&[(r, word)], &c).unwrap();
        }
        p.format_text(&[all(&p, r)], &TextChange::Align(Align::Right))
            .unwrap();
        p.format_text(&[all(&p, r)], &TextChange::LineSpacing(150_000))
            .unwrap();
        for p in [
            &p,
            &Presentation::from_bytes(p.to_bytes().unwrap()).unwrap(),
        ] {
            let look = p.text_look(&[(r, word)], None).unwrap();
            assert_eq!(look.font.as_deref(), Some("Arial"));
            assert_eq!(look.size, Some(2350));
            assert_eq!(look.color, Some(Rgb([0x12, 0x34, 0x56])));
            assert!(look.strike && !look.bold);
            assert_eq!(look.align, Some(Align::Right));
            assert_eq!(look.line_spacing, Some(150_000));
            // The whole text is mixed, but its paragraphs are alike.
            let look = p.text_look(&[all(p, r)], None).unwrap();
            assert_eq!((look.font, look.size, look.color), (None, None, None));
            assert!(!look.strike);
            assert_eq!(look.align, Some(Align::Right));
        }
    }

    /// The East Asian font and language reach the renderer: the run's own
    /// `a:ea`, else the theme's; `lang`, or `altLang` next to a Latin one.
    #[test]
    fn east_asian_font_and_language_are_resolved() {
        let (mut p, r) = deck("中文");
        let run = |p: &Presentation| {
            let shape = &p.slides()[0].shapes[0];
            let props = p.text_paras(r).unwrap()[0].runs[0].props.clone();
            p.resolve_run(0, shape, 0, &props)
        };
        assert_eq!(run(&p).ea_font, None);
        p.format_text(&[all(&p, r)], &TextChange::Font("SimSun".into()))
            .unwrap();
        let mut props = p.text_paras(r).unwrap()[0].runs[0].props.clone();
        props.extra.post =
            "<a:latin typeface=\"Arial\"/><a:ea typeface=\"A &amp; B\" charset=\"-122\"/>".into();
        props.extra.attrs = vec![
            ("lang".into(), "en-US".into()),
            ("altLang".into(), "zh-CN".into()),
        ];
        let shape = &p.slides()[0].shapes[0];
        let got = p.resolve_run(0, shape, 0, &props);
        assert_eq!(got.ea_font.as_deref(), Some("A & B"));
        assert_eq!(got.lang.as_deref(), Some("zh-CN"));
        // A theme reference is the inherited font.
        props.extra.post = "<a:ea typeface=\"+mn-ea\"/>".into();
        assert_eq!(p.resolve_run(0, shape, 0, &props).ea_font, None);
    }

    #[test]
    fn theme_colours_and_fonts_stay_references() {
        let (mut p, r) = deck("text");
        let t = [all(&p, r)];
        p.format_text(&t, &TextChange::Color(Paint::Scheme("accent2".into())))
            .unwrap();
        p.format_text(&t, &TextChange::Font("+mj-lt".into()))
            .unwrap();
        let accent = p.paint_rgb(0, &Paint::Scheme("accent2".into()));
        assert!(accent.is_some());
        let major = p.theme_fonts(0)[0].1.clone();
        let again = Presentation::from_bytes(p.to_bytes().unwrap()).unwrap();
        for p in [&p, &again] {
            let look = p.text_look(&t, None).unwrap();
            assert_eq!(look.color, accent);
            assert_eq!(look.font.as_ref(), Some(&major));
            let run = &p.text_paras(r).unwrap()[0].runs[0].props;
            assert!(run.extra.pre.contains("schemeClr val=\"accent2\""));
            assert!(run.extra.post.contains("+mj-lt"));
        }
        // A plain colour replaces the theme's.
        p.format_text(&t, &TextChange::Color(Paint::Rgb(Rgb([1, 2, 3]))))
            .unwrap();
        let run = &p.text_paras(r).unwrap()[0].runs[0].props;
        assert!(!run.extra.pre.contains("solidFill"));
    }

    #[test]
    fn size_steps_keep_differences_and_undo_together() {
        let (mut p, a) = deck("small BIG");
        let big = Selection {
            anchor: Position::new(0, 6),
            head: Position::new(0, 9),
        };
        p.format_text(&[(a, big)], &TextChange::Size(4000)).unwrap();
        let i = p.add_text_box(0).unwrap();
        let b = ShapeRef::from((0, i));
        p.insert_text(b, Selection::default(), "other", None)
            .unwrap();
        let before = p.text_look(&[all(&p, b)], None).unwrap().size.unwrap();
        let both = [all(&p, a), all(&p, b)];
        p.format_text(&both, &TextChange::SizeStep(true)).unwrap();
        assert_eq!(p.text_look(&[(a, big)], None).unwrap().size, Some(4400));
        assert_eq!(
            p.text_look(&[all(&p, b)], None).unwrap().size,
            Some(step_size(before, true))
        );
        p.undo();
        assert_eq!(p.text_look(&[(a, big)], None).unwrap().size, Some(4000));
        assert_eq!(p.text_look(&[all(&p, b)], None).unwrap().size, Some(before));
    }

    #[test]
    fn clearing_goes_back_to_inherited() {
        let (mut p, r) = deck("text");
        let t = [all(&p, r)];
        let plain = p.text_look(&t, None).unwrap();
        for c in [
            TextChange::Toggle(Toggle::Bold, true),
            TextChange::Toggle(Toggle::Underline, true),
            TextChange::Strike(true),
            TextChange::Size(6000),
            TextChange::Font("Arial".into()),
            TextChange::Color(Paint::Scheme("accent1".into())),
        ] {
            p.format_text(&t, &c).unwrap();
        }
        assert_ne!(p.text_look(&t, None).unwrap(), plain);
        p.format_text(&t, &TextChange::Clear).unwrap();
        assert_eq!(p.text_look(&t, None).unwrap(), plain);
    }

    #[test]
    fn typing_formatting_is_shown_at_the_caret() {
        let (p, r) = deck("text");
        let caret = [(r, Selection::caret(Position::new(0, 4)))];
        let mut props = p.run_props_at(r, Position::new(0, 4));
        p.change_typing(r, 0, &mut props, &TextChange::Size(3600));
        assert_eq!(p.text_look(&caret, Some(&props)).unwrap().size, Some(3600));
        assert_ne!(p.text_look(&caret, None).unwrap().size, Some(3600));
    }

    /// A placeholder left empty keeps the size chosen for it when saved.
    #[test]
    fn an_empty_paragraph_keeps_its_formatting() {
        let (mut p, r) = deck("x");
        let t = all(&p, r);
        p.format_text(&[t], &TextChange::Size(4400)).unwrap();
        p.insert_text(r, t.1, "", None).unwrap();
        let mut p = Presentation::from_bytes(p.to_bytes().unwrap()).unwrap();
        let empty = [(r, Selection::default())];
        assert_eq!(p.text_look(&empty, None).unwrap().size, Some(4400));
        p.format_text(&empty, &TextChange::Size(2000)).unwrap();
        let p = Presentation::from_bytes(p.to_bytes().unwrap()).unwrap();
        assert_eq!(p.text_look(&empty, None).unwrap().size, Some(2000));
    }
}
