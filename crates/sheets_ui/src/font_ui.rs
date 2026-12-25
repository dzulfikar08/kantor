//! The font and font size popovers (for the ribbon and the palette): a font
//! list with a search box, and Excel's sizes with a box for any other.
//! Slides' popovers (`slides_ui::text_menu`) work the same way.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::components::section_label;
use kantor_ui::i18n::{self, tf, tk};
use kantor_ui::tokens::Elevation;
use kantor_ui::{metrics::*, tokens};
use sheets_engine::StyleChange;
use sheets_engine::format::MAX_FONT_SIZE;

use crate::SheetsView;

/// Excel's font sizes, in points.
const SIZES: [i32; 16] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];

const ROW: Pixels = CONTROL_MD;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Font,
    Size,
}

struct FontMenu {
    at: Point<Pixels>,
    kind: Kind,
    /// The font filter, or the size typed.
    input: Entity<InputState>,
    _sub: Subscription,
}

/// The popover, and the one a press outside just closed.
#[derive(Default)]
pub(crate) struct FontMenus {
    open: Option<FontMenu>,
    closed: Option<(Kind, Instant)>,
}

/// The size (whole points, as cells keep them) for `pt`; `None` outside
/// Excel's 1 to 409.
fn whole_size(pt: f32) -> Option<i32> {
    let size = pt.round();
    (size >= 1.0 && size <= MAX_FONT_SIZE as f32).then_some(size as i32)
}

/// A size typed in points, with a dot or a comma.
fn parse_size(text: &str) -> Option<f32> {
    let text = text.trim().trim_end_matches("pt").trim().replace(',', ".");
    text.parse::<f32>()
        .ok()
        .filter(|v| whole_size(*v).is_some())
}

impl SheetsView {
    /// Whether the pane shows cells, not a chart sheet, a model or the
    /// statistics output.
    fn cells_shown(&self) -> bool {
        self.busy.is_none()
            && self.chart_tab.is_none()
            && self.pls.shown.is_none()
            && !self.stats.shown
    }

    /// The active cell's font and its size in points. `None` when no cells
    /// are shown.
    pub fn font_look(&self, cx: &App) -> Option<(String, f32)> {
        if !self.cells_shown() {
            return None;
        }
        let style = self.active_style(cx);
        let name = match &style.font_name {
            Some(name) => name.to_string(),
            None => self.table.read(cx).delegate().book.default_font_name(),
        };
        Some((name, style.font_size as f32))
    }

    /// Give the selected cells the font `name`, as one undo step.
    pub fn set_font_doc(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.style_doc(StyleChange::FontName(name.into()), tk("Font"), window, cx);
    }

    /// Give the selected cells a font size, as one undo step; their rows
    /// grow with it. Cells keep whole points: `10.5` becomes 11.
    pub fn set_font_size_doc(&mut self, pt: f32, window: &mut Window, cx: &mut Context<Self>) {
        match whole_size(pt) {
            Some(s) => self.style_doc(StyleChange::FontSize(s), tk("Font size"), window, cx),
            None => {
                self.status = tf("Type a size from 1 to {} points", &[&MAX_FONT_SIZE]).into();
                cx.notify();
            }
        }
    }

    fn style_doc(
        &mut self,
        change: StyleChange,
        what: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.chart_sheet_blocks(cx) || self.blocked(cx) || !self.end_edit(window, cx) {
            return;
        }
        let Some(range) = self.op_range(cx) else {
            return;
        };
        let result = self.table.update(cx, |table, cx| {
            let grid = table.delegate_mut();
            cx.notify();
            grid.book.set_range_style(grid.sheet, range, change)
        });
        self.status = match result {
            Ok(()) => format!("{}: {}", i18n::t_dyn(what), range.name()).into(),
            Err(err) => format!("{err:#}").into(),
        };
        self.update_title(window, cx);
        cx.notify();
    }

    /// Open the font popover with its top left at `at` (window coordinates;
    /// `None`: the grid's top left); close it when it is open.
    pub fn open_font_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_font_menu(Kind::Font, at, window, cx);
    }

    /// [`Self::open_font_menu_at`] for the font size.
    pub fn open_font_size_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_font_menu(Kind::Size, at, window, cx);
    }

    fn close_font_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.font_menu.open.take().is_some() {
            self.focus_grid(window, cx);
            cx.notify();
        }
    }

    fn toggle_font_menu(
        &mut self,
        kind: Kind,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was = self.font_menu.open.take().map(|m| m.kind);
        // The press that closed the popover was on its own button.
        let just_closed = self
            .font_menu
            .closed
            .take()
            .is_some_and(|(k, t)| k == kind && t.elapsed() < Duration::from_millis(250));
        if was == Some(kind) || just_closed {
            self.focus_grid(window, cx);
            cx.notify();
            return;
        }
        if self.chart_sheet_blocks(cx) || self.blocked(cx) || !self.end_edit(window, cx) {
            return;
        }
        let Some((_, size)) = self.font_look(cx) else {
            return;
        };
        let at = at.unwrap_or_else(|| {
            let rows = &self.table.read(cx).vertical_scroll_handle;
            let body = rows.0.borrow().base_handle.bounds();
            body.origin + point(SPACE_4, SPACE_4)
        });
        let (value, hint) = match kind {
            Kind::Font => (String::new(), i18n::t("Search fonts")),
            Kind::Size => (size.to_string(), i18n::t("Size in points")),
        };
        let input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder(hint);
            s.set_value(value, window, cx);
            s
        });
        let sub = cx.subscribe_in(
            &input,
            window,
            |this, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => {
                    let text = input.read(cx).value().to_string();
                    this.font_menu_enter(&text, window, cx);
                }
                _ => {}
            },
        );
        input.update(cx, |i, cx| {
            i.focus(window, cx);
            i.select_all(window, cx);
        });
        self.font_menu.open = Some(FontMenu {
            at,
            kind,
            input,
            _sub: sub,
        });
        cx.notify();
    }

    /// Enter in the popover's box.
    fn font_menu_enter(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.font_menu.open.as_ref().map(|m| m.kind) else {
            return;
        };
        match kind {
            Kind::Font => match kantor_ui::fonts::matching(text, cx).into_iter().next() {
                Some(name) => {
                    self.close_font_menu(window, cx);
                    self.set_font_doc(&name, window, cx);
                }
                None => {
                    self.status = i18n::t("No font matches").into();
                    cx.notify();
                }
            },
            Kind::Size => match parse_size(text) {
                Some(pt) => {
                    self.close_font_menu(window, cx);
                    self.set_font_size_doc(pt, window, cx);
                }
                None => {
                    self.status = tf("Type a size from 1 to {} points", &[&MAX_FONT_SIZE]).into();
                    cx.notify();
                }
            },
        }
    }

    pub(crate) fn render_font_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.font_menu.open.as_ref()?;
        let (font, size) = self.font_look(cx)?;
        let t = tokens(cx);
        let view = cx.entity().downgrade();
        let input = div().px(SPACE_4).child(Input::new(&menu.input).xsmall());
        let (width, body) = match menu.kind {
            Kind::Font => {
                let filter = menu.input.read(cx).value().to_string();
                let fonts = Rc::new(kantor_ui::fonts::matching(&filter, cx));
                let mut body = v_flex().gap(SPACE_2).child(input);
                if filter.trim().is_empty() {
                    let own = self.table.read(cx).delegate().book.default_font_name();
                    if !own.is_empty() {
                        let label = tf("{} (workbook default)", &[&own]);
                        body = body
                            .child(font_row(
                                "sheets-font-default",
                                label,
                                false,
                                &own,
                                &view,
                                t.hover,
                            ))
                            .child(section_label(i18n::t("All fonts"), cx).px(SPACE_4));
                    }
                }
                if fonts.is_empty() {
                    body = body.child(
                        div()
                            .px(SPACE_4)
                            .text_color(t.fg_muted)
                            .child(i18n::t("No font matches")),
                    );
                }
                let rows = fonts.len().min(10);
                let (v, hover) = (view.clone(), t.hover);
                let list = uniform_list("sheets-fonts", fonts.len(), move |range, _, _| {
                    range
                        .map(|i| {
                            let name = &fonts[i];
                            font_row(
                                ("sheets-font", i),
                                name.clone(),
                                name.eq_ignore_ascii_case(&font),
                                name,
                                &v,
                                hover,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .w_full()
                .h(ROW * rows as f32);
                (REM * 17., body.child(list))
            }
            Kind::Size => {
                let mut list = v_flex()
                    .id("sheets-font-sizes")
                    .max_h(ROW * 10.)
                    .overflow_y_scroll();
                for s in SIZES {
                    let v = view.clone();
                    list = list.child(
                        menu_row(("sheets-font-size", s as usize), s as f32 == size, t.hover)
                            .child(s.to_string())
                            .on_click(move |_, window, cx| {
                                let _ = v.update(cx, |this, cx| {
                                    this.close_font_menu(window, cx);
                                    this.set_font_size_doc(s as f32, window, cx);
                                });
                            }),
                    );
                }
                (REM * 9., v_flex().gap(SPACE_2).child(input).child(list))
            }
        };
        let panel = v_flex()
            .id("sheets-font-menu")
            .occlude()
            .w(width)
            .p(SPACE_4)
            .bg(t.elevated)
            .border_1()
            .border_color(t.border)
            .rounded(RADIUS_LG)
            .shadow(t.shadow(Elevation::Popover))
            .text_size(FONT_SMALL)
            .text_color(t.fg)
            .on_action(cx.listener(|this, _: &Escape, w, cx| this.close_font_menu(w, cx)))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if let Some(m) = &this.font_menu.open {
                    this.font_menu.closed = Some((m.kind, Instant::now()));
                }
                this.close_font_menu(window, cx);
            }))
            .child(body);
        let layer = anchored()
            .position(menu.at)
            .snap_to_window_with_margin(SPACE_4)
            .child(panel);
        Some(kantor_ui::overlay::popover(layer).into_any_element())
    }
}

/// A row of the popovers, with a check mark when `on`.
fn menu_row(id: impl Into<ElementId>, on: bool, hover: Hsla) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(ROW)
        .w_full()
        .flex_none()
        .px(SPACE_4)
        .gap(SPACE_4)
        .rounded(RADIUS_MD)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(
            div()
                .flex_none()
                .size(ICON_MD)
                .when(on, |d| d.child(Icon::new(Lucide::Check).with_size(ICON_MD))),
        )
}

/// A row that sets the font `name`, drawn in it.
fn font_row(
    id: impl Into<ElementId>,
    label: String,
    on: bool,
    name: &str,
    view: &WeakEntity<SheetsView>,
    hover: Hsla,
) -> Stateful<Div> {
    let (view, name) = (view.clone(), SharedString::from(name.to_owned()));
    menu_row(id, on, hover)
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(name.clone())
                .child(label),
        )
        .on_click(move |_, window, cx| {
            let _ = view.update(cx, |this, cx| {
                this.close_font_menu(window, cx);
                this.set_font_doc(&name, window, cx);
            });
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn sizes_are_whole_points() {
        assert_eq!(parse_size("18"), Some(18.0));
        assert_eq!(parse_size(" 10,5 pt "), Some(10.5));
        assert_eq!(parse_size("0"), None);
        assert_eq!(parse_size("410"), None);
        assert_eq!(parse_size("big"), None);
        assert_eq!(parse_size("NaN"), None);
        assert_eq!(whole_size(10.5), Some(11));
        assert_eq!(whole_size(409.0), Some(409));
        assert_eq!(whole_size(0.4), None);
    }
}
