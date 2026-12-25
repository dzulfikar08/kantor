//! The Format Painter: the formatting of the edited text or of the selected
//! shape, given to the next text selected or the next shape clicked. It
//! works once; Escape or the button again puts it away.
//!
//! With text copied, the pointer selects text in any shape (also one that
//! isn't being edited); a click without a drag takes the word under it.

use gpui_kit::*;
use kantor_ui::i18n;
use slides_engine::{Inner, Position, Selection, ShapeFormat, ShapeRef, TextFormat};

use crate::{Drag, SlidesView};

/// What the painter holds.
pub(crate) enum Painting {
    Text(Box<TextFormat>),
    Shape(Box<ShapeFormat>),
}

/// The selection to paint when the mouse went up with `sel` selected in a
/// paragraph `text` of it: the word under a caret, if there is one.
fn word_or_selection(sel: Selection, text: &str) -> Option<Selection> {
    if !sel.is_empty() {
        return Some(sel);
    }
    let at = sel.head;
    // At a word's end the caret is before the space after it.
    let mut word = docs_engine::model::word_at(text, at.offset);
    if text.get(word.clone()).is_none_or(|w| w.trim().is_empty()) {
        let before = text.get(..at.offset)?.chars().next_back()?;
        word = docs_engine::model::word_at(text, at.offset - before.len_utf8());
    }
    let filled = text.get(word.clone()).is_some_and(|w| !w.trim().is_empty());
    filled.then(|| Selection {
        anchor: Position::new(at.para, word.start),
        head: Position::new(at.para, word.end),
    })
}

impl SlidesView {
    /// Copy the formatting of the edited text (at the start of the
    /// selection, or at the caret) or of the selected shape, for the next
    /// text or shape; put the painter away when it is on already.
    pub fn format_painter_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stop_painting(cx) {
            return;
        }
        let painting = match &self.editing {
            Some(e) => self
                .pres
                .copy_text_format(e.at(self.current), e.sel, e.typing_props.as_ref())
                .map(|f| Painting::Text(Box::new(f))),
            None => self
                .sel_ref()
                .filter(|_| self.also.is_empty())
                .and_then(|r| self.pres.copy_shape_format(r))
                .map(|f| Painting::Shape(Box::new(f))),
        };
        let status = match &painting {
            Some(Painting::Text(_)) => {
                i18n::t("Format Painter: select the text to format (Escape to cancel)")
            }
            Some(Painting::Shape(_)) => {
                i18n::t("Format Painter: click the shape to format (Escape to cancel)")
            }
            None => i18n::t("Select text or one shape to copy its formatting"),
        };
        self.painting = painting;
        self.focus(window, cx);
        self.set_status(status, cx);
    }

    /// Whether the Format Painter waits for its target.
    pub fn painter_on(&self) -> bool {
        self.painting.is_some()
    }

    /// Put the painter away; whether it was on.
    pub(crate) fn stop_painting(&mut self, cx: &mut Context<Self>) -> bool {
        let on = self.painting.take().is_some();
        if on {
            self.set_status("", cx);
        }
        on
    }

    /// The painter's cursor over the canvas, while it is on.
    pub(crate) fn painting_cursor(&self) -> Option<CursorStyle> {
        self.painting.as_ref().map(|p| match p {
            Painting::Text(_) => CursorStyle::IBeam,
            Painting::Shape(_) => CursorStyle::Crosshair,
        })
    }

    /// The innermost shape (or table cell) at screen point `p`.
    fn innermost_at(&self, p: Point<Pixels>) -> Option<ShapeRef> {
        let i = self.shape_at(p)?;
        let mut r = ShapeRef::from((self.current, i));
        if let Some((row, col)) = self.cell_at(i, p) {
            return Some(r.cell(row, col));
        }
        let (x, y) = self.view().to_emu(p);
        while let Some(inner) = self.pres.inner_at(r, x, y) {
            r = inner;
        }
        Some(r)
    }

    /// A left press with the painter on. `true`: it was the painter's.
    pub(crate) fn painter_press(
        &mut self,
        p: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = match &self.painting {
            Some(Painting::Text(_)) => true,
            Some(Painting::Shape(_)) => false,
            None => return false,
        };
        let Some(r) = self.innermost_at(p) else {
            return false;
        };
        if text {
            // In the text being edited the press selects as always.
            if self
                .editing
                .as_ref()
                .is_some_and(|e| e.at(self.current) == r)
            {
                return false;
            }
            let pos = self.text_hit(r, p);
            if pos.is_none() || !self.begin_editing(r, pos, cx) {
                return false;
            }
            self.drag = Some(Drag::Text);
            return true;
        }
        let Some(Painting::Shape(format)) = self.painting.take() else {
            return false;
        };
        let r = if r.cell_at().is_some() {
            ShapeRef(r.0, r.1, Inner::TOP)
        } else {
            r
        };
        self.select_at(Some(r), cx);
        let res = self.pres.paste_shape_format(r, &format);
        if self.report(res, cx).is_some() {
            self.after_edit(window, cx);
            self.set_status(i18n::t("Formatting applied"), cx);
        } else {
            // A table or chart: it still waits for a shape.
            self.painting = Some(Painting::Shape(format));
        }
        true
    }

    /// The left button went up in the edited text: give the selected text
    /// (or the word clicked) the copied formatting.
    pub(crate) fn painter_release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Painting::Text(_)) = &self.painting else {
            return;
        };
        let Some((r, sel)) = self.editing.as_ref().and_then(|e| {
            let r = e.at(self.current);
            let text = &self.pres.text_paras(r)?.get(e.sel.head.para)?.text;
            Some((r, word_or_selection(e.sel, text)?))
        }) else {
            return;
        };
        let Some(Painting::Text(format)) = self.painting.take() else {
            return;
        };
        if let Some(e) = &mut self.editing {
            e.sel = sel;
            e.typing_props = None;
        }
        let res = self.pres.paste_text_format(r, sel, &format);
        if self.report(res, cx).is_some() {
            self.after_edit(window, cx);
            self.set_status(i18n::t("Formatting applied"), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn a_click_takes_the_word_under_it() {
        let caret = |o| Selection::caret(Position::new(2, o));
        let range = |s: Option<Selection>| s.map(|s| (s.anchor.offset, s.head.offset));
        let text = "one two  three";
        assert_eq!(range(word_or_selection(caret(5), text)), Some((4, 7)));
        assert_eq!(range(word_or_selection(caret(0), text)), Some((0, 3)));
        assert_eq!(range(word_or_selection(caret(7), text)), Some((4, 7)));
        assert_eq!(range(word_or_selection(caret(14), text)), Some((9, 14)));
        assert_eq!(range(word_or_selection(caret(8), text)), None);
        assert_eq!(range(word_or_selection(caret(0), "")), None);
        // What is selected already is painted as it is.
        let sel = Selection {
            anchor: Position::new(0, 1),
            head: Position::new(1, 2),
        };
        assert_eq!(word_or_selection(sel, text), Some(sel));
    }
}
