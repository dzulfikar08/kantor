//! AutoSum and the Insert Function dialog: both start a formula in the
//! active cell's editor.
//!
//! The dialog is a card over the grid ([`crate::dialog`]), so what is typed
//! in its search box never reaches the cells. Opened while a formula is
//! being edited, it puts the edit aside and goes on with it, the function
//! inserted at the caret.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{self, tf};
use kantor_ui::{metrics::*, tokens};
use sheets_engine::{AutoFn, CellRange};

use crate::function_help::{self, Category, functions};
use crate::{SheetsView, dialog};

/// Key context of the dialog, around its search box.
const CONTEXT: &str = "SheetsInsertFunction";
const ROW: Pixels = CONTROL_SM;
const VISIBLE_ROWS: usize = 10;

actions!(
    sheets_insert_function,
    [NextFunction, PrevFunction, NextPage, PrevPage]
);
actions!(sheets, [AutoSum]);

pub(crate) fn bind_keys(cx: &mut App) {
    let search = format!("{CONTEXT} > Input");
    let c = Some(search.as_str());
    cx.bind_keys([
        KeyBinding::new("down", NextFunction, c),
        KeyBinding::new("up", PrevFunction, c),
        KeyBinding::new("pagedown", NextPage, c),
        KeyBinding::new("pageup", PrevPage, c),
        KeyBinding::new("alt-=", AutoSum, Some(crate::GRID_CONTEXT)),
    ]);
}

/// The open dialog.
pub(crate) struct FunctionDialog {
    search: Entity<InputState>,
    typed: String,
    category: Option<Category>,
    /// Indices into [`functions`], best match first.
    shown: Rc<Vec<usize>>,
    /// The chosen row of `shown`.
    selected: usize,
    scroll: UniformListScrollHandle,
    /// The formula that was being edited, and its selection.
    resume: Option<(String, Range<usize>)>,
    _sub: Subscription,
}

impl FunctionDialog {
    fn chosen(&self) -> Option<&'static function_help::FunctionHelp> {
        self.shown.get(self.selected).map(|&i| &functions()[i])
    }

    /// List what matches the category and the text typed.
    fn refilter(&mut self) {
        let hits =
            function_help::matching(functions(), self.category, &self.typed, |s| i18n::t_dyn(s));
        self.shown = Rc::new(hits);
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }
}

/// The formula with a call of `name` in it, and the caret inside its
/// brackets: a new formula, or `resume`d one with its selection replaced.
fn insert_call(resume: Option<(String, Range<usize>)>, name: &str) -> (String, usize) {
    let (mut text, at) = resume.unwrap_or_else(|| ("=".to_owned(), 1..1));
    // The `=` stays, wherever the caret was.
    let start = at.start.clamp(1, text.len());
    let end = at.end.clamp(start, text.len());
    text.replace_range(start..end, &format!("{name}()"));
    (text, start + name.len() + 1)
}

impl SheetsView {
    /// Finish an edit in progress before a command that works on cells.
    /// `false`: it can't be (its value waits for an answer).
    pub(crate) fn end_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.editing.is_some() {
            self.commit_edit(Some((0, 0)), window, cx);
        }
        self.editing.is_none() && self.alert.is_none()
    }

    /// AutoSum (and Average, Count Numbers, Max, Min): in one cell, a
    /// formula over the numbers above or to the left, its range selected so
    /// that Enter takes it and a click or an arrow points elsewhere; for a
    /// selection, its totals, written at once.
    pub fn auto_sum_doc(&mut self, f: AutoFn, window: &mut Window, cx: &mut Context<Self>) {
        if self.chart_sheet_blocks(cx) || self.blocked(cx) || !self.end_edit(window, cx) {
            return;
        }
        let (sheet, sel, guess) = {
            let grid = self.table.read(cx).delegate();
            let guess = grid.book.auto_sum_guess(grid.sheet, self.selected);
            (grid.sheet, grid.selection(), guess)
        };
        if sel.range == sel.active {
            self.offer_formula(f.name(), guess, window, cx);
            return;
        }
        let result = self.table.update(cx, |table, cx| {
            let grid = table.delegate_mut();
            let cells = grid.book.auto_sum_cells(sheet, sel.range, f).ok()?;
            let res = grid.book.set_inputs(sheet, &cells);
            grid.resize();
            table.refresh(cx);
            cx.notify();
            Some(res.map(|()| cells))
        });
        self.status = match result {
            None => i18n::t("AutoSum found no numbers in or next to the selection").into(),
            Some(Err(e)) => format!("{e:#}").into(),
            Some(Ok(cells)) => {
                let at = cells
                    .iter()
                    .map(|c| (c.0, c.1))
                    .fold(None::<CellRange>, |r, c| {
                        let one = CellRange::from_corners(c, c);
                        Some(r.map_or(one, |r| CellRange {
                            top: r.top.min(one.top),
                            left: r.left.min(one.left),
                            bottom: r.bottom.max(one.bottom),
                            right: r.right.max(one.right),
                        }))
                    });
                tf(
                    "Totals written to {}",
                    &[&at.map(|r| r.name()).unwrap_or_default()],
                )
                .into()
            }
        };
        self.load_selected_into_formula(window, cx);
        self.update_title(window, cx);
        cx.notify();
    }

    /// Start editing the active cell with `=NAME(range)`, `range` selected
    /// as if it had just been pointed at (nothing to offer: the caret in the
    /// brackets).
    fn offer_formula(
        &mut self,
        name: &str,
        range: Option<CellRange>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (_, at) = insert_call(None, name);
        let cells = range.map(|r| r.name()).unwrap_or_default();
        self.start_edit(Some(format!("={name}({cells})")), window, cx);
        if self.editing.is_none() {
            return;
        }
        let span = at..at + cells.len();
        self.cell_input
            .update(cx, |i, cx| i.set_selected_range(span.clone(), cx));
        if let Some(range) = range {
            self.offer_reference(range, span, cx);
        }
    }

    /// The Insert Function dialog.
    pub fn insert_function_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.function_dialog.is_some() || self.chart_sheet_blocks(cx) || self.blocked(cx) {
            return;
        }
        // A formula being edited goes on after the dialog.
        let mut resume = None;
        if self.editing.is_some() {
            let input = self.active_input(window, cx);
            let state = input.read(cx);
            let text = state.value().to_string();
            if text.starts_with('=') {
                resume = Some((text, state.selected_range()));
                self.put_edit_aside(window, cx);
            } else if !self.end_edit(window, cx) {
                return;
            }
        }
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(i18n::t("Search for a function")));
        search.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe_in(
            &search,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.function_typed(cx),
                InputEvent::PressEnter { .. } => this.accept_function(window, cx),
                _ => {}
            },
        );
        self.function_dialog = Some(FunctionDialog {
            search,
            typed: String::new(),
            category: None,
            shown: Rc::new((0..functions().len()).collect()),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            resume,
            _sub: sub,
        });
        cx.notify();
    }

    /// Stop editing without storing anything, back on the edited cell's
    /// sheet.
    fn put_edit_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sheet = self.edit_sheet;
        self.set_editing(None, cx);
        if self.grid_sheet(cx) != sheet {
            self.show_sheet(sheet, cx);
            self.select_cell(self.selected.0, self.selected.1, cx);
        }
        self.load_selected_into_formula(window, cx);
    }

    fn function_typed(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.function_dialog {
            d.typed = d.search.read(cx).value().to_string();
            d.refilter();
            cx.notify();
        }
    }

    fn move_function(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.function_dialog {
            let last = d.shown.len().saturating_sub(1);
            d.selected = d.selected.saturating_add_signed(by).min(last);
            d.scroll.scroll_to_item(d.selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    /// Edit the active cell with `text`, `sel` of it selected.
    fn edit_with(
        &mut self,
        text: String,
        sel: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_edit(Some(text), window, cx);
        self.cell_input
            .update(cx, |i, cx| i.set_selected_range(sel, cx));
    }

    fn accept_function(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self
            .function_dialog
            .as_ref()
            .and_then(|d| d.chosen())
            .map(|f| f.name)
        else {
            return;
        };
        let resume = self.function_dialog.take().and_then(|d| d.resume);
        let (text, caret) = insert_call(resume, name);
        self.edit_with(text, caret..caret, window, cx);
    }

    fn close_function_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.function_dialog.take() else {
            return;
        };
        match d.resume {
            Some((text, sel)) => self.edit_with(text, sel, window, cx),
            None => self.focus_grid(window, cx),
        }
        cx.notify();
    }

    pub(crate) fn render_function_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.function_dialog.as_ref()?;
        let t = tokens(cx);
        let view = cx.entity().downgrade();
        let categories: Vec<(Option<Category>, &'static str)> =
            std::iter::once((None, i18n::t("All")))
                .chain(Category::ALL.map(|c| (Some(c), c.label())))
                .collect();
        let choices = dialog::choices(
            "function-category",
            &categories,
            d.category,
            &view,
            |this, c| {
                if let Some(d) = &mut this.function_dialog {
                    d.category = c;
                    d.refilter();
                }
            },
        );

        let (shown, selected, v) = (d.shown.clone(), d.selected, view.clone());
        let (hover, on, dim) = (t.hover, t.selected, t.fg_muted);
        let list = uniform_list("function-list", shown.len(), move |range, _, _| {
            range
                .map(|row| {
                    let f = &functions()[shown[row]];
                    let v = v.clone();
                    h_flex()
                        .id(("function", row))
                        .h(ROW)
                        .w_full()
                        .px(SPACE_4)
                        .gap(SPACE_4)
                        .rounded(RADIUS_SM)
                        .cursor_pointer()
                        .hover(|s| s.bg(hover))
                        .when(row == selected, |d| d.bg(on))
                        .child(div().flex_none().w(px(130.)).truncate().child(f.name))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(FONT_SMALL)
                                .text_color(dim)
                                .child(i18n::t_dyn(f.about)),
                        )
                        .on_click(move |e, window, cx| {
                            let twice = e.click_count() >= 2;
                            let _ = v.update(cx, |this, cx| {
                                if let Some(d) = &mut this.function_dialog {
                                    d.selected = row;
                                }
                                if twice {
                                    this.accept_function(window, cx);
                                }
                                cx.notify();
                            });
                        })
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&d.scroll)
        .w_full()
        .h(ROW * VISIBLE_ROWS as f32);

        let about = match d.chosen() {
            Some(f) => v_flex()
                .gap(SPACE_2)
                .child(div().font_weight(FontWeight::MEDIUM).child(f.syntax()))
                .child(dialog::note(i18n::t_dyn(f.about), false, cx)),
            None => v_flex().child(dialog::note(i18n::t("No function matches"), false, cx)),
        };
        let card = dialog::card("insert-function", i18n::t("Insert Function"), px(560.), cx)
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &Escape, w, cx| this.close_function_dialog(w, cx)))
            .on_action(cx.listener(|this, _: &NextFunction, _, cx| this.move_function(1, cx)))
            .on_action(cx.listener(|this, _: &PrevFunction, _, cx| this.move_function(-1, cx)))
            .on_action(cx.listener(|this, _: &NextPage, _, cx| {
                this.move_function(VISIBLE_ROWS as isize, cx)
            }))
            .on_action(cx.listener(|this, _: &PrevPage, _, cx| {
                this.move_function(-(VISIBLE_ROWS as isize), cx)
            }))
            .child(Input::new(&d.search).small())
            .child(choices)
            .child(list)
            // As tall for every function, so the buttons stay put.
            .child(about.min_h(CONTROL_LG))
            .child(dialog::buttons(
                "insert-function-buttons",
                i18n::t("OK"),
                d.chosen().is_some(),
                &view,
                Self::accept_function,
                Self::close_function_dialog,
            ));
        Some(dialog::place(card, self, cx).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn a_call_goes_at_the_caret() {
        let call = |resume: Option<(&str, Range<usize>)>, name| {
            let (text, caret) = insert_call(resume.map(|(t, r)| (t.to_owned(), r)), name);
            format!("{}|{}", &text[..caret], &text[caret..])
        };
        assert_eq!(call(None, "SUM"), "=SUM(|)");
        assert_eq!(call(Some(("=1+", 3..3)), "MAX"), "=1+MAX(|)");
        assert_eq!(call(Some(("=IF(A1,B1)", 4..6)), "ABS"), "=IF(ABS(|),B1)");
        assert_eq!(call(Some(("=", 0..1)), "PI"), "=PI(|)");
    }
}
