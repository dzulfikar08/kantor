//! Text formatting: the row under the toolbar (font, size, colour, B / I /
//! U / S, alignment, lists, line spacing) and its popovers.
//!
//! It works on the text selected in a shape being edited, on the text
//! typed next when there is only a caret, and on all the text of the
//! selected shapes (every cell of a selected table) otherwise.

use std::rc::Rc;
use std::time::{Duration, Instant};

use docs_engine::Toggle;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::components::section_label;
use kantor_ui::fonts;
use kantor_ui::i18n::{self, tf, tk};
use kantor_ui::tokens::Elevation;
use kantor_ui::{metrics::*, tokens};
use slides_engine::text_format::{MAX_SIZE, MIN_SIZE, SIZES};
use slides_engine::{
    Align, Inner, Paint, Position, Rgb, Selection, ShapeRef, TextChange, TextLook, text_ops,
};

use crate::SlidesView;
use crate::draw::hsla;
use crate::toolbar::{separator, tool};

/// Key context of the popovers (inside the editor's): keys their input has
/// no use for must not reach the slide (Enter would replace the text).
pub(crate) const KEY_CONTEXT: &str = "SlidesTextMenu";

actions!(slides_text_menu, [CloseMenu, Swallow]);

pub(crate) fn key_bindings() -> Vec<KeyBinding> {
    let c = Some(KEY_CONTEXT);
    let mut keys = vec![KeyBinding::new("escape", CloseMenu, c)];
    keys.extend(
        [
            "enter",
            "shift-enter",
            "tab",
            "shift-tab",
            "backspace",
            "shift-backspace",
            "delete",
            "up",
            "down",
            "shift-up",
            "shift-down",
        ]
        .map(|k| KeyBinding::new(k, Swallow, c)),
    );
    keys
}

/// Line spacings offered, 1/1000 % of a line.
const SPACINGS: [(u32, &str); 6] = [
    (90_000, "0.9"),
    (100_000, "1.0"),
    (115_000, "1.15"),
    (150_000, "1.5"),
    (200_000, "2.0"),
    (300_000, "3.0"),
];

/// PowerPoint's standard colours, then black, greys and white.
const STANDARD: [u32; 15] = [
    0xC00000, 0xFF0000, 0xFFC000, 0xFFFF00, 0x92D050, 0x00B050, 0x00B0F0, 0x0070C0, 0x002060,
    0x7030A0, 0x000000, 0x595959, 0xA6A6A6, 0xD9D9D9, 0xFFFFFF,
];

const ROW_HEIGHT: Pixels = CONTROL_MD;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextMenuKind {
    Font,
    Size,
    Color,
    Spacing,
}

pub(crate) struct TextMenu {
    at: Point<Pixels>,
    kind: TextMenuKind,
    /// The font filter, the size or the colour typed.
    input: Entity<InputState>,
    _sub: Subscription,
}

/// What a colour popover does with the colour picked.
pub(crate) type PickPaint =
    Rc<dyn Fn(&mut SlidesView, Paint, &mut Window, &mut Context<SlidesView>)>;

/// A colour typed as `#1A2B3C`, `1a2b3c` or `#ABC`.
pub(crate) fn parse_hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    if !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if s.len() == 3 {
        let long: String = s.chars().flat_map(|c| [c, c]).collect();
        return Rgb::parse(&long);
    }
    Rgb::parse(s)
}

/// A size typed in points (with a dot or a comma) in hundredths of a point.
fn parse_size(s: &str) -> Option<u32> {
    let s = s.trim().trim_end_matches("pt").trim().replace(',', ".");
    let hundredths = (s.parse::<f64>().ok()? * 100.0).round();
    (hundredths >= f64::from(MIN_SIZE) && hundredths <= f64::from(MAX_SIZE))
        .then_some(hundredths as u32)
}

/// `1800` → `18`, `1050` → `10.5`.
fn size_label(size: u32) -> String {
    format!("{}", f64::from(size) / 100.0)
}

/// Theme colours, standard colours and a box for any other, as rows of a
/// popover. `id` keeps the swatches of different popovers apart.
pub(crate) fn color_choices(
    id: &'static str,
    theme: Vec<(&'static str, Rgb)>,
    current: Option<Rgb>,
    input: &Entity<InputState>,
    view: &WeakEntity<SlidesView>,
    pick: &PickPaint,
    cx: &App,
) -> Div {
    let t = tokens(cx);
    let swatch = |key: String, name: String, rgb: Rgb, paint: Paint| {
        let (v, pick) = (view.clone(), pick.clone());
        div()
            .id(SharedString::from(format!("{id}-{key}")))
            .size(CONTROL_SM)
            .rounded(RADIUS_SM)
            .border_2()
            .border_color(if current == Some(rgb) {
                t.accent
            } else {
                t.border_strong
            })
            .cursor_pointer()
            // The slide's own colour, not a UI colour.
            .child(div().size_full().rounded(RADIUS_SM).bg(hsla(rgb)))
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .on_click(move |_, window, cx| {
                let paint = paint.clone();
                let _ = v.update(cx, |this, cx| pick(this, paint, window, cx));
            })
    };
    let row = || h_flex().flex_wrap().gap(SPACE_2).px(SPACE_4);
    v_flex()
        .gap(SPACE_3)
        .child(
            section_label(i18n::t("Theme colours"), cx)
                .px(SPACE_4)
                .pt(SPACE_2),
        )
        .child(row().children(theme.into_iter().map(|(slot, rgb)| {
            swatch(
                slot.to_owned(),
                crate::paint_menu::slot_name(slot),
                rgb,
                Paint::Scheme(slot.into()),
            )
        })))
        .child(section_label(i18n::t("Standard colours"), cx).px(SPACE_4))
        .child(row().children(STANDARD.map(|v| {
            let rgb = Rgb([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
            let hex = rgb.hex();
            swatch(hex.clone(), format!("#{hex}"), rgb, Paint::Rgb(rgb))
        })))
        .child(v_flex().px(SPACE_4).child(Input::new(input).xsmall()))
}

impl SlidesView {
    /// The text formatting applies to: the selection (or caret) in the
    /// shape being edited, else all the text of the selected shapes.
    fn text_targets(&self) -> Vec<(ShapeRef, Selection)> {
        if let Some(e) = &self.editing {
            return vec![(e.at(self.current), e.sel)];
        }
        let whole = |r: ShapeRef| {
            let head = self
                .pres
                .text_paras(r)
                .map_or_else(Position::default, text_ops::end);
            let anchor = Position::default();
            (r, Selection { anchor, head })
        };
        let refs: Vec<ShapeRef> = if self.also.is_empty() {
            self.sel_ref().into_iter().collect()
        } else {
            self.selection()
                .into_iter()
                .map(|i| ShapeRef(self.current, i, Inner::TOP))
                .collect()
        };
        if let [r] = refs[..]
            && r.is_top()
            && let Some(table) = self.pres.table(r.0, r.1)
        {
            // Every cell of a selected table.
            let mut cells = Vec::new();
            for (i, row) in table.rows.iter().enumerate() {
                for (j, cell) in row.cells.iter().enumerate() {
                    if !cell.covered() {
                        cells.push(whole(ShapeRef(r.0, r.1, Inner::cell(i, j))));
                    }
                }
            }
            return cells;
        }
        refs.into_iter()
            .filter(|&r| {
                self.pres.shape(r).is_some_and(|s| s.text_editable())
                    && self.pres.smartart_text_editable(r)
            })
            .map(whole)
            .collect()
    }

    /// How the text formatting applies to looks (`None`: no text selected).
    pub fn text_look(&self) -> Option<TextLook> {
        let typing = self.editing.as_ref().and_then(|e| e.typing_props.as_ref());
        self.pres.text_look(&self.text_targets(), typing)
    }

    /// Apply a formatting change to the selected text.
    pub fn format_text_doc(
        &mut self,
        change: TextChange,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = &self.editing
            && e.sel.is_empty()
            && !change.is_paragraph()
        {
            // Only a caret: the text typed next.
            let r = e.at(self.current);
            let mut props = e
                .typing_props
                .clone()
                .unwrap_or_else(|| self.pres.run_props_at(r, e.sel.head));
            self.pres
                .change_typing(r, e.sel.head.para, &mut props, &change);
            if let Some(e) = &mut self.editing {
                e.typing_props = Some(props);
            }
            cx.notify();
            return;
        }
        let targets = self.text_targets();
        if targets.is_empty() {
            self.set_status(i18n::t("Select text or a shape with text to format it"), cx);
            return;
        }
        let res = self.pres.format_text(&targets, &change);
        if self.report(res, cx).is_some() {
            self.after_edit(window, cx);
        }
    }

    /// Strike the selected text through, or not when all of it is.
    pub fn toggle_strike_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on = !self.text_look().is_some_and(|l| l.strike);
        self.format_text_doc(TextChange::Strike(on), window, cx);
    }

    pub(crate) fn close_text_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text_menu.take().is_some() {
            self.focus(window, cx);
            cx.notify();
        }
    }

    fn toggle_text_menu(
        &mut self,
        kind: TextMenuKind,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was = self.text_menu.take().map(|m| m.kind);
        // The press that closed the popover was on its own button.
        let just_closed = self
            .text_menu_closed
            .take()
            .is_some_and(|(k, t)| k == kind && t.elapsed() < Duration::from_millis(250));
        if was == Some(kind) || just_closed {
            self.focus(window, cx);
            cx.notify();
            return;
        }
        let Some(look) = self.text_look() else {
            self.set_status(i18n::t("Select text or a shape with text to format it"), cx);
            return;
        };
        let (value, hint) = match kind {
            TextMenuKind::Font => (String::new(), i18n::t("Search fonts")),
            TextMenuKind::Size => (
                look.size.map(size_label).unwrap_or_default(),
                i18n::t("Size in points"),
            ),
            TextMenuKind::Color | TextMenuKind::Spacing => (
                look.color
                    .map(|c| format!("#{}", c.hex()))
                    .unwrap_or_default(),
                i18n::t("Other colour, such as #1A73E8"),
            ),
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
                    this.text_menu_enter(&text, window, cx);
                }
                _ => {}
            },
        );
        if matches!(kind, TextMenuKind::Font | TextMenuKind::Size) {
            input.update(cx, |i, cx| {
                i.focus(window, cx);
                i.select_all(window, cx);
            });
        }
        self.text_menu = Some(TextMenu {
            at,
            kind,
            input,
            _sub: sub,
        });
        cx.notify();
    }

    /// Open a formatting popover at the canvas's top left (palette).
    fn open_text_menu(&mut self, kind: TextMenuKind, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.text_menu_place();
        self.text_menu = None;
        self.text_menu_closed = None;
        self.toggle_text_menu(kind, at, window, cx);
    }

    /// The canvas's top left, for popovers opened without a place.
    fn text_menu_place(&self) -> Point<Pixels> {
        let b = self.viewport.get();
        point(b.left() + SPACE_4, b.top() + SPACE_4)
    }

    fn toggle_text_menu_at(
        &mut self,
        kind: TextMenuKind,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = at.unwrap_or_else(|| self.text_menu_place());
        self.toggle_text_menu(kind, at, window, cx);
    }

    /// Open the font popover with its top left at `at` (window coordinates;
    /// `None`: the canvas's top left); close it when it is open.
    pub fn open_font_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_text_menu_at(TextMenuKind::Font, at, window, cx);
    }

    /// [`Self::open_font_menu_at`] for the font size.
    pub fn open_size_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_text_menu_at(TextMenuKind::Size, at, window, cx);
    }

    /// [`Self::open_font_menu_at`] for the text colour.
    pub fn open_text_color_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_text_menu_at(TextMenuKind::Color, at, window, cx);
    }

    /// [`Self::open_font_menu_at`] for the line spacing.
    pub fn open_spacing_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_text_menu_at(TextMenuKind::Spacing, at, window, cx);
    }

    pub fn open_font_menu_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_text_menu(TextMenuKind::Font, window, cx);
    }

    pub fn open_size_menu_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_text_menu(TextMenuKind::Size, window, cx);
    }

    pub fn open_text_color_menu_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_text_menu(TextMenuKind::Color, window, cx);
    }

    pub fn open_spacing_menu_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_text_menu(TextMenuKind::Spacing, window, cx);
    }

    /// Apply a popover's choice and close it.
    fn pick_text(&mut self, change: TextChange, window: &mut Window, cx: &mut Context<Self>) {
        self.close_text_menu(window, cx);
        self.format_text_doc(change, window, cx);
    }

    /// Enter in a popover's box.
    fn text_menu_enter(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.text_menu.as_ref().map(|m| m.kind) else {
            return;
        };
        let change = match kind {
            TextMenuKind::Font => fonts::matching(text, cx)
                .into_iter()
                .next()
                .map(TextChange::Font),
            TextMenuKind::Size => parse_size(text).map(TextChange::Size),
            TextMenuKind::Color => parse_hex(text).map(|c| TextChange::Color(Paint::Rgb(c))),
            TextMenuKind::Spacing => None,
        };
        match change {
            Some(c) => self.pick_text(c, window, cx),
            None => {
                let why = match kind {
                    TextMenuKind::Font => i18n::t("No font matches"),
                    TextMenuKind::Size => i18n::t("Type a size from 1 to 4000 points"),
                    _ => i18n::t("Type a colour as #RRGGBB"),
                };
                self.set_status(why, cx);
            }
        }
    }

    pub(crate) fn render_text_menu(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let menu = self.text_menu.as_ref()?;
        let look = self.text_look()?;
        let t = tokens(cx);
        let view = cx.entity().downgrade();
        let row = |id: SharedString, label: SharedString, on: bool, change: TextChange| {
            let v = view.clone();
            h_flex()
                .id(id)
                .h(ROW_HEIGHT)
                .w_full()
                .flex_none()
                .px(SPACE_4)
                .gap(SPACE_4)
                .rounded(RADIUS_MD)
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .child(
                    div()
                        .flex_none()
                        .size(ICON_MD)
                        .when(on, |d| d.child(Icon::new(Lucide::Check).with_size(ICON_MD))),
                )
                .child(div().min_w_0().truncate().child(label))
                .on_click(move |_, window, cx| {
                    let change = change.clone();
                    let _ = v.update(cx, |this, cx| this.pick_text(change, window, cx));
                })
        };
        let input = || div().px(SPACE_4).child(Input::new(&menu.input).xsmall());

        let (width, body) = match menu.kind {
            TextMenuKind::Font => {
                let filter = menu.input.read(cx).value().to_string();
                let fonts = Rc::new(fonts::matching(&filter, cx));
                let mut body = v_flex().gap(SPACE_2).child(input());
                if filter.trim().is_empty() {
                    body = body.child(section_label(i18n::t("Theme fonts"), cx).px(SPACE_4));
                    for (k, (face, name)) in
                        self.pres.theme_fonts(self.current).into_iter().enumerate()
                    {
                        let label = if k == 0 {
                            tf("{} (headings)", &[&name])
                        } else {
                            tf("{} (body)", &[&name])
                        };
                        body = body.child(
                            row(
                                SharedString::from(format!("slides-font-{face}")),
                                label.into(),
                                false,
                                TextChange::Font(face.into()),
                            )
                            .font_family(SharedString::from(name)),
                        );
                    }
                    body = body.child(section_label(i18n::t("All fonts"), cx).px(SPACE_4));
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
                let current = look.font.clone();
                let (v, hover) = (view.clone(), t.hover);
                let list = uniform_list("slides-fonts", fonts.len(), move |range, _, _| {
                    range
                        .map(|i| {
                            let name = SharedString::from(fonts[i].clone());
                            let (v, face) = (v.clone(), fonts[i].clone());
                            h_flex()
                                .id(("slides-font", i))
                                .h(ROW_HEIGHT)
                                .w_full()
                                .px(SPACE_4)
                                .gap(SPACE_4)
                                .rounded(RADIUS_MD)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover))
                                .child(
                                    div()
                                        .flex_none()
                                        .size(ICON_MD)
                                        .when(current.as_deref() == Some(face.as_str()), |d| {
                                            d.child(Icon::new(Lucide::Check).with_size(ICON_MD))
                                        }),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(name.clone())
                                        .child(name),
                                )
                                .on_click(move |_, window, cx| {
                                    let change = TextChange::Font(face.clone());
                                    let _ =
                                        v.update(cx, |this, cx| this.pick_text(change, window, cx));
                                })
                        })
                        .collect::<Vec<_>>()
                })
                .w_full()
                .h(ROW_HEIGHT * rows as f32);
                (REM * 17., body.child(list))
            }
            TextMenuKind::Size => {
                let mut list = v_flex()
                    .id("slides-sizes")
                    .max_h(ROW_HEIGHT * 10.)
                    .overflow_y_scroll();
                for s in SIZES {
                    list = list.child(row(
                        SharedString::from(format!("slides-size-{s}")),
                        size_label(s).into(),
                        look.size == Some(s),
                        TextChange::Size(s),
                    ));
                }
                (REM * 9., v_flex().gap(SPACE_2).child(input()).child(list))
            }
            TextMenuKind::Color => {
                let pick: PickPaint = Rc::new(|this, paint, window, cx| {
                    this.pick_text(TextChange::Color(paint), window, cx)
                });
                let body = color_choices(
                    "slides-text-color",
                    self.pres.theme_colors(self.current),
                    look.color,
                    &menu.input,
                    &view,
                    &pick,
                    cx,
                )
                .child(row(
                    "slides-text-color-auto".into(),
                    i18n::t("Automatic").into(),
                    false,
                    TextChange::Color(Paint::None),
                ));
                (REM * 14., body)
            }
            TextMenuKind::Spacing => {
                let rows = SPACINGS.map(|(pct, label)| {
                    row(
                        SharedString::from(format!("slides-spacing-{pct}")),
                        label.into(),
                        look.line_spacing == Some(pct),
                        TextChange::LineSpacing(pct),
                    )
                });
                (REM * 9., v_flex().children(rows))
            }
        };
        let panel = v_flex()
            .id("slides-text-menu")
            .key_context(KEY_CONTEXT)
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
            .on_action(cx.listener(|this, _: &CloseMenu, window, cx| {
                this.close_text_menu(window, cx);
            }))
            .on_action(cx.listener(|_, _: &Swallow, _, _| {}))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if let Some(m) = &this.text_menu {
                    this.text_menu_closed = Some((m.kind, Instant::now()));
                }
                this.close_text_menu(window, cx);
            }))
            .child(body);
        Some(kantor_ui::overlay::popover(
            anchored()
                .position(menu.at)
                .snap_to_window_with_margin(SPACE_4)
                .child(panel),
        ))
    }
}

/// A button of the formatting row that opens a popover under itself.
fn menu_button(
    id: &'static str,
    tip: &'static str,
    kind: TextMenuKind,
    view: &SlidesView,
    content: impl IntoElement,
    cx: &mut Context<SlidesView>,
) -> Stateful<Div> {
    let t = tokens(cx);
    let open = view.text_menu.as_ref().is_some_and(|m| m.kind == kind);
    h_flex()
        .id(id)
        .flex_none()
        .h(CONTROL_SM)
        .px(SPACE_2)
        .gap(SPACE_2)
        .rounded(RADIUS_MD)
        .cursor_pointer()
        .text_size(FONT_SMALL)
        .text_color(if open { t.fg } else { t.fg_muted })
        .when(open, |d| d.bg(t.selected))
        // A field, so that it still reads as one while its value is blank.
        .when(
            matches!(kind, TextMenuKind::Font | TextMenuKind::Size),
            |d| d.border_1().border_color(t.control_border),
        )
        .hover(|s| s.bg(t.hover))
        .child(content)
        .child(Icon::new(Lucide::ChevronDown).with_size(ICON_SM))
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
        .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
            let p = ev.position();
            let at = point(p.x - SPACE_7, p.y + SPACE_7);
            this.toggle_text_menu(kind, at, window, cx);
        }))
}

/// The formatting row under the toolbar.
pub(crate) fn render_bar(view: &SlidesView, cx: &mut Context<SlidesView>) -> Div {
    let t = tokens(cx);
    let look = view.text_look();
    let look = look.as_ref();
    let align = look.and_then(|l| l.align);
    let label = |w: Pixels, text: Option<String>| {
        div()
            .w(w)
            .truncate()
            .text_color(t.fg)
            // Blank while the selection has several, as in PowerPoint.
            .child(SharedString::from(text.unwrap_or_default()))
    };
    let color_icon = v_flex()
        .items_center()
        .gap(px(1.))
        .child(Icon::new(Lucide::Baseline).with_size(ICON_MD))
        .child(
            div()
                .w(ICON_MD)
                .h(px(3.))
                .rounded(px(1.))
                .bg(look.and_then(|l| l.color).map_or(t.border_strong, hsla)),
        );
    h_flex()
        .flex_none()
        .flex_wrap()
        .min_h(CONTROL_LG)
        .px(SPACE_4)
        .py(SPACE_1)
        .gap(SPACE_1)
        .bg(t.chrome)
        .border_b_1()
        .border_color(t.border)
        .child(menu_button(
            "slides-font",
            i18n::t("Font"),
            TextMenuKind::Font,
            view,
            label(REM * 8., look.and_then(|l| l.font.clone())),
            cx,
        ))
        .child(menu_button(
            "slides-font-size",
            i18n::t("Font size"),
            TextMenuKind::Size,
            view,
            label(REM * 2., look.and_then(|l| l.size).map(size_label)),
            cx,
        ))
        .child(tool(
            "slides-larger",
            Lucide::AArrowUp,
            i18n::t("Larger font · Ctrl+Shift+>"),
            false,
            |v, w, cx| v.format_text_doc(TextChange::SizeStep(true), w, cx),
            cx,
        ))
        .child(tool(
            "slides-smaller",
            Lucide::AArrowDown,
            i18n::t("Smaller font · Ctrl+Shift+<"),
            false,
            |v, w, cx| v.format_text_doc(TextChange::SizeStep(false), w, cx),
            cx,
        ))
        .child(separator(cx))
        .child(tool(
            "slides-bold",
            Lucide::Bold,
            i18n::t("Bold · Ctrl+B"),
            look.is_some_and(|l| l.bold),
            |v, w, cx| v.toggle_doc(Toggle::Bold, w, cx),
            cx,
        ))
        .child(tool(
            "slides-italic",
            Lucide::Italic,
            i18n::t("Italic · Ctrl+I"),
            look.is_some_and(|l| l.italic),
            |v, w, cx| v.toggle_doc(Toggle::Italic, w, cx),
            cx,
        ))
        .child(tool(
            "slides-underline",
            Lucide::Underline,
            i18n::t("Underline · Ctrl+U"),
            look.is_some_and(|l| l.underline),
            |v, w, cx| v.toggle_doc(Toggle::Underline, w, cx),
            cx,
        ))
        .child(tool(
            "slides-strike",
            Lucide::Strikethrough,
            i18n::t("Strikethrough"),
            look.is_some_and(|l| l.strike),
            |v, w, cx| v.toggle_strike_doc(w, cx),
            cx,
        ))
        .child(menu_button(
            "slides-text-color",
            i18n::t("Text colour"),
            TextMenuKind::Color,
            view,
            color_icon,
            cx,
        ))
        .child(tool(
            "slides-clear-format",
            Lucide::RemoveFormatting,
            i18n::t("Clear formatting"),
            false,
            |v, w, cx| v.format_text_doc(TextChange::Clear, w, cx),
            cx,
        ))
        .child(separator(cx))
        .children(
            [
                (
                    "slides-left",
                    Lucide::TextAlignStart,
                    tk("Align left · Ctrl+L"),
                    Align::Left,
                ),
                (
                    "slides-center",
                    Lucide::TextAlignCenter,
                    tk("Center · Ctrl+E"),
                    Align::Center,
                ),
                (
                    "slides-right",
                    Lucide::TextAlignEnd,
                    tk("Align right · Ctrl+R"),
                    Align::Right,
                ),
                (
                    "slides-justify",
                    Lucide::TextAlignJustify,
                    tk("Justify · Ctrl+J"),
                    Align::Justify,
                ),
            ]
            .map(|(id, icon, tip, a)| {
                let run: crate::toolbar::Run = match a {
                    Align::Left => |v, w, cx| v.set_align_doc(Align::Left, w, cx),
                    Align::Center => |v, w, cx| v.set_align_doc(Align::Center, w, cx),
                    Align::Right => |v, w, cx| v.set_align_doc(Align::Right, w, cx),
                    Align::Justify => |v, w, cx| v.set_align_doc(Align::Justify, w, cx),
                };
                tool(id, icon, i18n::t(tip), align == Some(a), run, cx)
            }),
        )
        .child(menu_button(
            "slides-spacing",
            i18n::t("Line spacing"),
            TextMenuKind::Spacing,
            view,
            Icon::new(Lucide::UnfoldVertical).with_size(ICON_MD),
            cx,
        ))
        .child(separator(cx))
        .child(tool(
            "slides-bullets",
            Lucide::List,
            i18n::t("Bulleted list · Tab / Shift+Tab change the level"),
            view.is_list(false),
            |v, w, cx| v.toggle_list_doc(false, w, cx),
            cx,
        ))
        .child(tool(
            "slides-numbering",
            Lucide::ListOrdered,
            i18n::t("Numbered list"),
            view.is_list(true),
            |v, w, cx| v.toggle_list_doc(true, w, cx),
            cx,
        ))
}

impl SlidesView {
    pub fn set_align_doc(&mut self, align: Align, window: &mut Window, cx: &mut Context<Self>) {
        self.format_text_doc(TextChange::Align(align), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn typed_sizes_and_colours() {
        assert_eq!(parse_size("18"), Some(1800));
        assert_eq!(parse_size(" 10,5 pt"), Some(1050));
        assert_eq!(parse_size("0.5"), None);
        assert_eq!(parse_size("4001"), None);
        assert_eq!(parse_size("big"), None);
        assert_eq!(size_label(1050), "10.5");
        assert_eq!(size_label(1800), "18");
        assert_eq!(parse_hex("#1a2B3c"), Some(Rgb([0x1A, 0x2B, 0x3C])));
        assert_eq!(parse_hex("f80"), Some(Rgb([0xFF, 0x88, 0])));
        assert_eq!(parse_hex("+12345"), None);
        assert_eq!(parse_hex("red"), None);
    }
}
