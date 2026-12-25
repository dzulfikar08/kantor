//! The Format Painter: the selection's formatting, given to the next cells
//! selected with the mouse (or, with Enter, to the cells selected with the
//! keys). It works once; Escape, typing or the button again puts it away.

use gpui_kit::*;
use kantor_ui::i18n::{self, tf};

use crate::grid_ops::{GridDrag, Span};
use crate::{Format, NumberFormat, SheetsView, toolbar};

impl SheetsView {
    /// Copy the formatting of the selected cells for the next ones
    /// selected; put the painter away when it is on already.
    pub fn format_painter_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stop_painting(cx)
            || self.chart_sheet_blocks(cx)
            || self.blocked(cx)
            || !self.end_edit(window, cx)
        {
            return;
        }
        // An unused column has only its default formatting to give.
        let range = self.op_range(cx).unwrap_or_else(|| {
            sheets_engine::CellRange::from_corners(self.selected, self.selected)
        });
        let copied = {
            let grid = self.table.read(cx).delegate();
            grid.book.copy_formats(grid.sheet, range)
        };
        self.status = match copied {
            Ok(clip) => {
                self.painting = Some(clip);
                i18n::t("Format Painter: select the cells to format (Escape to cancel)").into()
            }
            Err(err) => format!("{err:#}").into(),
        };
        self.focus_grid(window, cx);
        cx.notify();
    }

    /// Whether the Format Painter waits for cells.
    pub fn painter_on(&self) -> bool {
        self.painting.is_some()
    }

    /// Put the painter away; whether it was on.
    pub(crate) fn stop_painting(&mut self, cx: &mut Context<Self>) -> bool {
        let on = self.painting.take().is_some();
        if on {
            self.status = i18n::t("Ready").into();
            cx.notify();
        }
        on
    }

    /// The left button went up over the grid: a selection made with it gets
    /// the copied formatting, once the table has settled on it.
    pub(crate) fn painter_mouse_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selecting =
            self.dragging || matches!(self.grid_drag, Some(GridDrag::Columns | GridDrag::Rows));
        if self.painting.is_some() && selecting {
            cx.defer_in(window, |this, window, cx| this.paint_selection(window, cx));
        }
    }

    pub(crate) fn paint_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() || self.blocked(cx) {
            return;
        }
        let Some(range) = self.op_range(cx) else {
            return;
        };
        let Some(clip) = self.painting.take() else {
            return;
        };
        let result = self.table.update(cx, |table, cx| {
            let grid = table.delegate_mut();
            let res = grid.book.apply_formats(grid.sheet, range, &clip);
            // Select what was formatted (more than the cell clicked).
            if let Ok(done) = &res
                && *done != range
                && grid.span == Span::Cells
                && grid.anchor == (done.top, done.left)
            {
                grid.end = (done.bottom, done.right);
            }
            cx.notify();
            res
        });
        self.status = match result {
            Ok(done) => tf("Formatting applied to {}", &[&done.name()]).into(),
            Err(err) => format!("{err:#}").into(),
        };
        self.load_selected_into_formula(window, cx);
        self.update_title(window, cx);
        cx.notify();
    }

    /// Whether the active cell has `format` on, as the toolbar shows it.
    pub fn format_on(&self, format: Format, cx: &App) -> bool {
        let style = self.active_style(cx);
        let grid = self.table.read(cx).delegate();
        let (row, col) = self.selected;
        let active = toolbar::Active {
            style: &style,
            merged: grid.book.merge_at(grid.sheet, row, col).is_some(),
        };
        toolbar::is_on(format, &active)
    }

    /// The active cell's number format.
    pub fn active_number_format(&self, cx: &App) -> NumberFormat {
        self.active_style(cx).number_format()
    }
}
