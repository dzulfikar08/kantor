//! The Format Painter: a text's or a shape's formatting, copied to be given
//! to other text or another shape.
//!
//! Copied formatting is what the source looks like, inherited values
//! included, so the target ends up looking the same whatever it inherits
//! itself. Colours and fonts that are the theme's stay theme references.
//!
//! A shape's fill and outline are copied as far as Kantor edits them: a
//! gradient comes over as its main colour, a picture fill leaves the target's
//! fill alone, and dashes, arrowheads and effects aren't copied. Bullets and
//! indents aren't either.

use anyhow::{Context as _, bail};
use docs_engine::{Rgb, Selection};

use crate::edit::{apply_fill, apply_line, palette_rgb};
use crate::fill::Fill;
use crate::group::ShapeRef;
use crate::history::{Focus, Kind};
use crate::model::*;
use crate::presentation::Presentation;
use crate::text_format::TextChange;
use crate::text_ops;

/// A text's formatting ([`Presentation::copy_text_format`]).
#[derive(Clone, Debug, PartialEq)]
pub struct TextFormat {
    run: RunProps,
    /// Alignment and line spacing, when whole paragraphs were copied.
    align: Option<Align>,
    line_spacing: Option<u32>,
}

impl TextFormat {
    fn changes(&self, paragraphs: bool) -> Vec<TextChange> {
        let mut out = vec![TextChange::Like(Box::new(self.run.clone()))];
        if paragraphs {
            out.extend(self.align.map(TextChange::Align));
            out.extend(self.line_spacing.map(TextChange::LineSpacing));
        }
        out
    }
}

/// A shape's fill, outline and text formatting
/// ([`Presentation::copy_shape_format`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeFormat {
    /// `None`: the source has no fill that can be copied (a line, a
    /// picture); the target keeps its own.
    fill: Option<Paint>,
    line: Paint,
    line_w: Option<Emu>,
    text: Option<TextFormat>,
}

/// Whether `sel` covers its paragraphs from start to end (so paragraph
/// formatting goes along, as when Office copies a paragraph mark).
fn whole_paragraphs(paras: &[TextPara], sel: Selection) -> bool {
    let (a, b) = sel.ordered();
    a != b && a.offset == 0 && paras.get(b.para).is_some_and(|p| b.offset >= p.text.len())
}

/// Lines and connectors have no inside to fill; a picture covers its fill.
fn has_fill(s: &Shape) -> bool {
    matches!(&s.kind, ShapeKind::Shape { geom, .. } if *geom != Geom::Line)
}

impl Presentation {
    /// `rgb` as the theme colour of `slide` that looks like it, if one
    /// does: text and accent colours first.
    pub(crate) fn theme_paint(&self, slide: usize, rgb: Rgb) -> Paint {
        let colors = self.theme_colors(slide);
        let same = |text: bool| {
            colors
                .iter()
                .find(|(slot, c)| *c == rgb && slot.starts_with("bg") != text)
        };
        match same(true).or_else(|| same(false)) {
            Some((slot, _)) => Paint::Scheme((*slot).to_owned()),
            None => Paint::Rgb(rgb),
        }
    }

    /// The formatting at the start of `sel` in shape or cell `r`; its
    /// alignment and line spacing too when `sel` is whole paragraphs.
    /// `typing`: formatting chosen at the caret.
    pub fn copy_text_format(
        &self,
        r: ShapeRef,
        sel: Selection,
        typing: Option<&RunProps>,
    ) -> Option<TextFormat> {
        let run = self.run_like(r, sel, typing)?;
        let whole = self
            .text_paras(r)
            .is_some_and(|paras| whole_paragraphs(paras, sel));
        let look = self
            .text_look(&[(r, Selection::caret(sel.ordered().0))], None)
            .filter(|_| whole);
        Some(TextFormat {
            run,
            align: look.as_ref().and_then(|l| l.align),
            line_spacing: look.and_then(|l| l.line_spacing),
        })
    }

    /// Give the selected text of `r` a copied formatting, as one undo step.
    /// Alignment and line spacing apply when `sel` is whole paragraphs.
    pub fn paste_text_format(
        &mut self,
        r: ShapeRef,
        sel: Selection,
        format: &TextFormat,
    ) -> anyhow::Result<()> {
        let whole = self
            .text_paras(r)
            .is_some_and(|paras| whole_paragraphs(paras, sel));
        self.format_text_with(&[(r, sel)], &format.changes(whole))
    }

    /// Shape `r`'s fill, outline and text formatting. `None` for objects
    /// whose look Kantor doesn't change (tables, charts, groups).
    pub fn copy_shape_format(&self, r: ShapeRef) -> Option<ShapeFormat> {
        let shape = self.shape(r)?;
        if !shape.paintable() {
            return None;
        }
        let theme = |c: Rgb| self.theme_paint(r.0, c);
        let fill = match (&shape.paint.fill, &shape.look.fill_as_read) {
            _ if !has_fill(shape) => None,
            (Some(p), _) => Some(p.clone()),
            (None, Some(Fill::Pattern(p))) => Some(Paint::Pattern {
                prst: p.prst.clone(),
                fg: Box::new(theme(p.fg.0)),
                bg: Box::new(theme(p.bg.0)),
            }),
            (None, Some(Fill::Picture(_))) => None,
            (None, _) => Some(shape.look.fill.map_or(Paint::None, theme)),
        };
        let line = match (&shape.paint.line, shape.look.line) {
            (Some(p), _) => p.clone(),
            (None, Some((c, _))) => theme(c),
            (None, None) => Paint::None,
        };
        let text = shape.text.as_ref().and_then(|body| {
            let all = Selection {
                anchor: docs_engine::Position::default(),
                head: text_ops::end(&body.paras),
            };
            let mut text = self.copy_text_format(r, all, None)?;
            // An empty text's alignment counts too.
            let look = self.text_look(&[(r, Selection::default())], None)?;
            text.align = look.align;
            text.line_spacing = look.line_spacing;
            Some(text)
        });
        Some(ShapeFormat {
            fill,
            line,
            line_w: shape.look.line.map(|l| l.1),
            text,
        })
    }

    /// Give shape `r` a copied fill, outline and text formatting, as one
    /// undo step.
    pub fn paste_shape_format(&mut self, r: ShapeRef, format: &ShapeFormat) -> anyhow::Result<()> {
        let shape = self.shape(r).context("no such shape")?;
        if !shape.paintable() {
            bail!("This object's fill and outline can't be changed yet");
        }
        let fill = format.fill.clone().filter(|_| has_fill(shape));
        // SmartArt's text is written from its data model: only the look of
        // its shapes is painted.
        let smartart = !r.is_top()
            && self
                .shape((r.0, r.1).into())
                .is_some_and(Shape::is_graphic_frame);
        let changes = match &format.text {
            Some(t) if !smartart => t.changes(true),
            _ => Vec::new(),
        };
        let palette = self.theme_colors(r.0);
        let focus = Focus::at(r);
        self.record(Kind::Other, None, focus.clone(), true, |p| {
            let rgb = |c: &Paint| palette_rgb(&palette, c);
            let s = p
                .slide_mut(r.0)?
                .shape_at_mut(r.1, r.2)
                .context("no such shape")?;
            if let Some(fill) = fill {
                apply_fill(s, fill, &rgb);
            }
            // No outline on either side: nothing to write.
            if format.line != Paint::None || s.look.line.is_some() {
                apply_line(s, Some(format.line.clone()), format.line_w, &rgb);
            }
            p.format_all_text(r, &changes)?;
            Ok(((), focus))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use docs_engine::{Position, Toggle};

    fn text_box(p: &mut Presentation, text: &str) -> ShapeRef {
        let i = p.add_text_box(0).unwrap();
        let r = ShapeRef::from((0, i));
        p.insert_text(r, Selection::default(), text, None).unwrap();
        r
    }

    fn sel(a: (usize, usize), b: (usize, usize)) -> Selection {
        Selection {
            anchor: Position::new(a.0, a.1),
            head: Position::new(b.0, b.1),
        }
    }

    #[test]
    fn text_formatting_is_painted_once_and_undone_together() {
        let mut p = Presentation::new();
        let a = text_box(&mut p, "plain styled");
        let styled = sel((0, 6), (0, 12));
        for c in [
            TextChange::Toggle(Toggle::Bold, true),
            TextChange::Strike(true),
            TextChange::Font("Arial".into()),
            TextChange::Size(3200),
            TextChange::Color(Paint::Scheme("accent2".into())),
        ] {
            p.format_text(&[(a, styled)], &c).unwrap();
        }
        let b = text_box(&mut p, "one two three");
        let before = p.text_look(&[(b, sel((0, 0), (0, 13)))], None).unwrap();
        let clip = p.copy_text_format(a, styled, None).unwrap();
        let two = sel((0, 4), (0, 7));
        p.paste_text_format(b, two, &clip).unwrap();

        let want = p.text_look(&[(a, styled)], None).unwrap();
        for p in [
            &p,
            &Presentation::from_bytes(p.to_bytes().unwrap()).unwrap(),
        ] {
            assert_eq!(p.text_look(&[(b, two)], None).unwrap(), want);
            let rest = p.text_look(&[(b, sel((0, 7), (0, 13)))], None).unwrap();
            assert_eq!(rest, before, "the text beside it stays");
        }
        // Still the theme's colour.
        let runs = &p.text_paras(b).unwrap()[0].runs;
        assert!(runs[1].props.extra.pre.contains("accent2"));

        p.undo();
        let back = p.text_look(&[(b, sel((0, 0), (0, 13)))], None).unwrap();
        assert_eq!(back, before);
    }

    #[test]
    fn plain_formatting_replaces_bold() {
        let mut p = Presentation::new();
        let a = text_box(&mut p, "plain");
        let b = text_box(&mut p, "bold");
        let all = sel((0, 0), (0, 4));
        for c in [
            TextChange::Toggle(Toggle::Bold, true),
            TextChange::Toggle(Toggle::Underline, true),
            TextChange::Size(6000),
        ] {
            p.format_text(&[(b, all)], &c).unwrap();
        }
        let clip = p.copy_text_format(a, sel((0, 1), (0, 1)), None).unwrap();
        p.paste_text_format(b, all, &clip).unwrap();
        assert_eq!(
            p.text_look(&[(b, all)], None),
            p.text_look(&[(a, sel((0, 0), (0, 5)))], None)
        );
    }

    #[test]
    fn alignment_goes_with_whole_paragraphs_only() {
        let mut p = Presentation::new();
        let a = text_box(&mut p, "title");
        let whole = sel((0, 0), (0, 5));
        p.format_text(&[(a, whole)], &TextChange::Align(Align::Right))
            .unwrap();
        let b = text_box(&mut p, "one two");
        let align = |p: &Presentation| {
            p.text_look(&[(b, Selection::default())], None)
                .unwrap()
                .align
        };
        let part = p.copy_text_format(a, sel((0, 0), (0, 2)), None).unwrap();
        p.paste_text_format(b, sel((0, 0), (0, 7)), &part).unwrap();
        assert_eq!(align(&p), Some(Align::Left));
        let clip = p.copy_text_format(a, whole, None).unwrap();
        p.paste_text_format(b, sel((0, 0), (0, 3)), &clip).unwrap();
        assert_eq!(align(&p), Some(Align::Left));
        p.paste_text_format(b, sel((0, 0), (0, 7)), &clip).unwrap();
        assert_eq!(align(&p), Some(Align::Right));
    }

    #[test]
    fn a_shape_takes_fill_outline_and_text_formatting() {
        let mut p = Presentation::new();
        let a = ShapeRef::from((0, p.add_geometry(0, Geom::Rect).unwrap()));
        p.insert_text(a, Selection::default(), "source", None)
            .unwrap();
        p.set_fill(a, Paint::Scheme("accent3".into())).unwrap();
        p.set_line(a, Some(Paint::Rgb(Rgb([1, 2, 3]))), Some(38_100))
            .unwrap();
        p.format_text(&[(a, sel((0, 0), (0, 6)))], &TextChange::Size(4000))
            .unwrap();
        let b = ShapeRef::from((0, p.add_geometry(0, Geom::Ellipse).unwrap()));
        p.insert_text(b, Selection::default(), "target", None)
            .unwrap();
        let before = p.shape(b).unwrap().clone();

        let clip = p.copy_shape_format(a).unwrap();
        p.paste_shape_format(b, &clip).unwrap();
        for p in [
            &p,
            &Presentation::from_bytes(p.to_bytes().unwrap()).unwrap(),
        ] {
            let (from, to) = (p.shape(a).unwrap(), p.shape(b).unwrap());
            assert_eq!(to.look.fill, from.look.fill);
            assert_eq!(to.look.line, Some((Rgb([1, 2, 3]), 38_100)));
            let t = sel((0, 0), (0, 6));
            assert_eq!(
                p.text_look(&[(b, t)], None).unwrap(),
                p.text_look(&[(a, t)], None).unwrap()
            );
            assert_eq!(to.text.as_ref().unwrap().paras[0].text, "target");
        }
        assert_eq!(
            p.shape(b).unwrap().paint.fill,
            Some(Paint::Scheme("accent3".into()))
        );
        p.undo();
        assert_eq!(*p.shape(b).unwrap(), before, "one undo step");
    }

    #[test]
    fn no_fill_and_no_outline_are_copied() {
        let mut p = Presentation::new();
        let a = text_box(&mut p, "box");
        let b = ShapeRef::from((0, p.add_geometry(0, Geom::Rect).unwrap()));
        let clip = p.copy_shape_format(a).unwrap();
        p.paste_shape_format(b, &clip).unwrap();
        let look = &p.shape(b).unwrap().look;
        assert_eq!((look.fill, look.line), (None, None));
    }
}
