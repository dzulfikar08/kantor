//! Insert Sparkline… and Edit Sparkline… (one dialog: type, colour, points
//! marked, axis, scale; the data and the cells too when inserting) and Clear
//! Sparklines, as Excel's Sparkline tab.

use gpui_kit::component::{
    checkbox::Checkbox,
    h_flex,
    input::{self, Input, InputEvent, InputState},
};
use gpui_kit::prelude::*;
use gpui_kit::*;
#[cfg(test)]
use kantor_ui::i18n::tk;
use kantor_ui::i18n::{t, t_dyn};
use kantor_ui::{metrics::*, tokens};
use sheets_engine::{CellRange, SparkKind, SparkOptions};

use crate::SheetsView;
use crate::dialog::{self, note, range_text, row};

/// The open dialog.
pub(crate) struct SparklineDialog {
    sheet: u32,
    options: SparkOptions,
    target: Target,
    error: Option<String>,
}

enum Target {
    New {
        data: Entity<InputState>,
        location: Entity<InputState>,
        _subs: Vec<Subscription>,
    },
    /// The group with a sparkline in this cell.
    Group { row: u32, col: u32 },
}

/// The engine's messages ([`sheets_engine::SPARKLINE_ERRORS`]), marked for
/// the catalog.
#[cfg(test)]
const ERRORS: [&str; 6] = [
    tk("The location must be one cell, or cells in one row or column"),
    tk("Too many cells for sparklines: select fewer"),
    tk("One sparkline needs its data in one row or one column"),
    tk("The location needs one cell for each row or each column of the data"),
    tk("The sheet of the data is not there"),
    tk("Select a cell with a sparkline"),
];

fn engine_error(e: &anyhow::Error) -> String {
    t_dyn(&format!("{e:#}")).to_owned()
}

/// `Sheet2!B2:E9` or `B2:E9` (on sheet `here`) as a sheet index and cells.
fn data_cells(text: &str, here: u32, names: &[String]) -> Option<(u32, CellRange)> {
    let text = text.trim().trim_start_matches('=');
    let sheet = match text.rsplit_once('!') {
        Some((name, _)) => {
            let name = name.trim();
            let name = name
                .strip_prefix('\'')
                .and_then(|n| n.strip_suffix('\''))
                .map_or(name.to_owned(), |n| n.replace("''", "'"));
            names
                .iter()
                .position(|n| n.to_lowercase() == name.to_lowercase())? as u32
        }
        None => here,
    };
    Some((sheet, dialog::parse_cells(text)?))
}

impl SheetsView {
    /// Insert Sparkline… for the selection: its cells are the data, or, when
    /// one cell is selected, where the sparkline goes.
    pub fn insert_sparkline_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() || self.blocked(cx) {
            return;
        }
        let grid = self.table.read(cx).delegate();
        let (sheet, sel) = (grid.sheet, grid.range());
        let (from, to) = if sel.is_single() {
            (String::new(), range_text(&sel))
        } else {
            (range_text(&sel), String::new())
        };
        let mk = |window: &mut Window, cx: &mut Context<Self>, value: String, ph: &str| {
            let e = cx.new(|cx| InputState::new(window, cx).placeholder(ph.to_owned()));
            e.update(cx, |i, cx| i.set_value(value, window, cx));
            e
        };
        let data = mk(window, cx, from, t("e.g. B2:E9"));
        let location = mk(window, cx, to, t("e.g. F2:F9"));
        let _subs = [&data, &location]
            .into_iter()
            .map(|e| {
                cx.subscribe_in(e, window, |this, _, ev: &InputEvent, w, cx| match ev {
                    InputEvent::Change => {
                        if let Some(d) = this.sparkline_dialog.as_mut() {
                            d.error = None;
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.apply_sparkline(w, cx),
                    _ => {}
                })
            })
            .collect();
        let empty = if sel.is_single() { &data } else { &location };
        empty.update(cx, |i, cx| i.focus(window, cx));
        self.sparkline_dialog = Some(SparklineDialog {
            sheet,
            options: SparkOptions::default(),
            target: Target::New {
                data,
                location,
                _subs,
            },
            error: None,
        });
        cx.notify();
    }

    /// Edit Sparkline… for the group of the active cell's sparkline.
    pub fn edit_sparkline_doc(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() || self.blocked(cx) {
            return;
        }
        let (row, col) = self.selected;
        let grid = self.table.read(cx).delegate();
        let sheet = grid.sheet;
        match grid.book.sparkline_options(sheet, row, col) {
            Some(options) => {
                self.sparkline_dialog = Some(SparklineDialog {
                    sheet,
                    options,
                    target: Target::Group { row, col },
                    error: None,
                });
            }
            None => self.status = t("Select a cell with a sparkline").into(),
        }
        cx.notify();
    }

    /// Clear Sparklines in the selected cells.
    pub fn clear_sparklines_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_sparklines_of(false, window, cx);
    }

    /// Clear Sparkline Groups: the whole groups of the selected cells.
    pub fn clear_sparkline_groups_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_sparklines_of(true, window, cx);
    }

    fn clear_sparklines_of(&mut self, groups: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() || self.blocked(cx) {
            return;
        }
        let cleared = self.table.update(cx, |table, cx| {
            let grid = table.delegate_mut();
            let (sheet, sel) = (grid.sheet, grid.range());
            let cleared = grid.book.clear_sparklines(sheet, &[sel], groups);
            table.refresh(cx);
            cleared
        });
        self.status = if cleared {
            t("Sparklines cleared").into()
        } else {
            t("Select a cell with a sparkline").into()
        };
        self.update_title(window, cx);
        cx.notify();
    }

    fn close_sparkline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sparkline_dialog.take().is_some() {
            self.focus_grid(window, cx);
            cx.notify();
        }
    }

    fn apply_sparkline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.sparkline_dialog.as_ref() else {
            return;
        };
        let (sheet, options) = (d.sheet, d.options);
        let res = match &d.target {
            Target::New { data, location, .. } => {
                let data = data.read(cx).value().to_string();
                let location = location.read(cx).value().to_string();
                self.table.update(cx, |table, cx| {
                    let grid = table.delegate_mut();
                    let names = grid.book.sheet_names();
                    let (from, data) = data_cells(&data, sheet, &names)
                        .ok_or_else(|| t("Data range: type the cells, such as B2:E9").to_owned())?;
                    let at = dialog::parse_cells(&location)
                        .ok_or_else(|| t("Location: type the cells, such as F2:F9").to_owned())?;
                    let r = grid.book.insert_sparklines(sheet, at, from, data, &options);
                    grid.resize();
                    table.refresh(cx);
                    r.map_err(|e| engine_error(&e))
                })
            }
            &Target::Group { row, col } => self.table.update(cx, |table, cx| {
                let book = &mut table.delegate_mut().book;
                let r = book.set_sparkline_options(sheet, row, col, &options);
                table.refresh(cx);
                r.map_err(|e| engine_error(&e))
            }),
        };
        match res {
            Ok(()) => {
                self.status = t("Sparklines set").into();
                self.close_sparkline(window, cx);
                self.update_title(window, cx);
            }
            Err(e) => {
                if let Some(d) = self.sparkline_dialog.as_mut() {
                    d.error = Some(e);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn render_sparkline_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.sparkline_dialog.as_ref()?;
        let o = d.options;
        let view = cx.entity().downgrade();
        let tk = tokens(cx);
        let kinds = dialog::choices(
            "sparkline-kind",
            &[
                (SparkKind::Line, t("Line")),
                (SparkKind::Column, t("Column")),
                (SparkKind::WinLoss, t("Win/Loss")),
            ],
            o.kind,
            &view,
            |this, kind| {
                if let Some(d) = this.sparkline_dialog.as_mut() {
                    d.options.kind = kind;
                }
            },
        );
        let mut colours = h_flex().gap(SPACE_1).flex_wrap();
        let swatches = crate::chart_ui::SERIES_SWATCHES
            .iter()
            .map(|&[r, g, b]| Some(u32::from_be_bytes([0, r, g, b])));
        for (k, c) in std::iter::once(None).chain(swatches).enumerate() {
            let v = view.clone();
            colours = colours.child(
                div()
                    .id(("sparkline-colour", k))
                    .size(px(16.))
                    .rounded(RADIUS_SM)
                    .border_2()
                    .border_color(if o.color == c { tk.accent } else { tk.border })
                    .bg(c.map_or(tk.surface, crate::look::hsla))
                    .when(c.is_none(), |d| {
                        d.child(
                            div()
                                .text_size(FONT_CAPTION)
                                .text_color(tk.fg_dim)
                                .flex()
                                .justify_center()
                                .child("A"),
                        )
                    })
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let _ = v.update(cx, |this, cx| {
                            if let Some(d) = this.sparkline_dialog.as_mut() {
                                d.options.color = c;
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        let check = |id: &'static str, label: &'static str, on: bool, set: Set| {
            let v = view.clone();
            Checkbox::new(id)
                .label(label)
                .checked(on)
                .on_click(move |on, _, cx| {
                    let on = *on;
                    let _ = v.update(cx, |this, cx| {
                        if let Some(d) = this.sparkline_dialog.as_mut() {
                            set(&mut d.options, on);
                        }
                        cx.notify();
                    });
                })
        };
        let points = h_flex()
            .gap(SPACE_4)
            .flex_wrap()
            .child(check("spark-high", t("High point"), o.high, |o, on| {
                o.high = on
            }))
            .child(check("spark-low", t("Low point"), o.low, |o, on| {
                o.low = on
            }))
            .child(check("spark-first", t("First point"), o.first, |o, on| {
                o.first = on
            }))
            .child(check("spark-last", t("Last point"), o.last, |o, on| {
                o.last = on
            }))
            .child(check(
                "spark-negative",
                t("Negative points"),
                o.negative,
                |o, on| o.negative = on,
            ))
            .when(o.kind == SparkKind::Line, |d| {
                d.child(check("spark-markers", t("Markers"), o.markers, |o, on| {
                    o.markers = on
                }))
            });
        let axis = h_flex()
            .gap(SPACE_4)
            .flex_wrap()
            .child(check("spark-axis", t("Show axis"), o.axis, |o, on| {
                o.axis = on
            }))
            .child(check(
                "spark-same",
                t("Same scale for all"),
                o.same_scale,
                |o, on| o.same_scale = on,
            ));
        let title = match d.target {
            Target::New { .. } => t("Insert Sparkline"),
            Target::Group { .. } => t("Edit Sparkline"),
        };
        let mut card = dialog::card("sparkline", title, px(460.), cx)
            .key_context("KantorSparkline")
            .on_action(cx.listener(|this, _: &input::Escape, w, cx| this.close_sparkline(w, cx)));
        if let Target::New { data, location, .. } = &d.target {
            card = card
                .child(row(t("Data range"), Input::new(data), cx))
                .child(row(t("Location range"), Input::new(location), cx));
        }
        let card = card
            .child(row(t("Type"), kinds, cx))
            .child(row(t("Colour"), colours, cx))
            .child(row(t("Show"), points, cx))
            .child(row(t("Axis"), axis, cx))
            .children(d.error.clone().map(|e| note(e, true, cx)))
            .child(dialog::buttons(
                "sparkline-buttons",
                t("OK"),
                true,
                &view,
                Self::apply_sparkline,
                Self::close_sparkline,
            ));
        Some(dialog::place(card, self, cx).into_any_element())
    }
}

type Set = fn(&mut SparkOptions, bool);

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn engine_errors_have_indonesian() {
        assert_eq!(ERRORS, sheets_engine::SPARKLINE_ERRORS);
        for e in ERRORS {
            assert!(kantor_ui::i18n::indonesian(e).is_some(), "{e:?}");
        }
    }

    #[std::prelude::v1::test]
    fn data_on_other_sheets() {
        let names = ["Data".to_owned(), "Tim's".to_owned()];
        let cells = CellRange::from_corners((1, 1), (8, 4));
        assert_eq!(data_cells("B2:E9", 1, &names), Some((1, cells)));
        assert_eq!(data_cells("=data!$B$2:$E$9", 1, &names), Some((0, cells)));
        assert_eq!(data_cells("'Tim''s'!B2:E9", 0, &names), Some((1, cells)));
        assert_eq!(data_cells("Nope!B2:E9", 0, &names), None);
        assert_eq!(data_cells("words", 0, &names), None);
    }
}
