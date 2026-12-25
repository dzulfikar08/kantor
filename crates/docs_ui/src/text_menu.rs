//! Character formatting: font, size, colour, highlight, strikethrough,
//! Clear Formatting and Format Painter, and the popovers to pick them from
//! (opened by the ribbon and the command palette).
//!
//! Everything applies to the selected text, or to the text typed next when
//! there is only a caret; in a header, note or text box being edited too
//! (it is the view's document then, see [`crate::part`]).

use std::rc::Rc;
use std::time::{Duration, Instant};

use docs_engine::char_format::{HIGHLIGHTS, MAX_SIZE, MIN_SIZE, SIZES};
use docs_engine::model::word_at;
use docs_engine::{CharChange, CharLook, Position, Rgb, Selection};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::components::section_label;
use kantor_ui::fonts::{installed, matching};
use kantor_ui::i18n::{self, t_dyn, tk};
use kantor_ui::tokens::Elevation;
use kantor_ui::{metrics::*, tokens};

use crate::DocsView;

/// Key context of the popovers (inside the page's): keys their input has no
/// use for must not reach the page (Enter would split the paragraph).
pub(crate) const KEY_CONTEXT: &str = "DocsTextMenu";

actions!(docs_text_menu, [CloseMenu, Swallow]);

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

/// Office's standard colours, then black, greys and white.
const STANDARD: [u32; 15] = [
    0xC00000, 0xFF0000, 0xFFC000, 0xFFFF00, 0x92D050, 0x00B050, 0x00B0F0, 0x0070C0, 0x002060,
    0x7030A0, 0x000000, 0x595959, 0xA6A6A6, 0xD9D9D9, 0xFFFFFF,
];

/// Word's names of its highlight colours, as [`HIGHLIGHTS`].
const HIGHLIGHT_NAMES: [&str; 15] = [
    tk("Yellow"),
    tk("Bright Green"),
    tk("Turquoise"),
    tk("Pink"),
    tk("Blue"),
    tk("Red"),
    tk("Dark Blue"),
    tk("Teal"),
    tk("Green"),
    tk("Violet"),
    tk("Dark Red"),
    tk("Dark Yellow"),
    tk("Dark Gray"),
    tk("Light Gray"),
    tk("Black"),
];

const ROW_HEIGHT: Pixels = CONTROL_MD;

/// At most this many runs of a selection are read for [`DocsView::char_look`]
/// (it is asked on every frame).
const LOOK_RUNS: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextMenuKind {
    Font,
    Size,
    Color,
    Highlight,
}

pub(crate) struct TextMenu {
    at: Point<Pixels>,
    kind: TextMenuKind,
    /// The font filter, the size or the colour typed (the highlight colours
    /// have no box).
    input: Entity<InputState>,
    _sub: Subscription,
}

/// A [`CharLook`] and what it is of: the document (instance and revision)
/// and the selection.
pub(crate) type LookMemo = ((u64, u64, Selection), CharLook);

/// A colour typed as `#1A2B3C`, `1a2b3c` or `#ABC`.
fn parse_hex(s: &str) -> Option<Rgb> {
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

/// Points as half-points, when Word takes the size.
fn half_points(pt: f32) -> Option<u32> {
    let half = (pt * 2.0).round();
    (half >= MIN_SIZE as f32 && half <= MAX_SIZE as f32).then_some(half as u32)
}

/// A size typed in points, with a dot or a comma.
fn parse_size(s: &str) -> Option<f32> {
    let s = s.trim().trim_end_matches("pt").trim().replace(',', ".");
    let pt = s.parse::<f32>().ok()?;
    half_points(pt).map(|h| h as f32 / 2.0)
}

/// The document's own colour, not a UI colour.
fn paper_color(c: Rgb) -> Hsla {
    crate::layout_color(docs_pdf::build::rgba(c))
}

impl DocsView {
    // ── formatting ─────────────────────────────────────────────────────────

    /// How the selected text looks, or the text typed next at a caret.
    /// Cheap to ask on every frame: kept until the document or the
    /// selection changes, and of a very long selection only the start is
    /// read.
    pub fn char_look(&self) -> CharLook {
        if self.sel.is_empty() && self.typing_props.is_some() {
            return self.doc.char_look(self.sel, self.typing_props.as_ref(), 1);
        }
        let key = (self.doc.instance(), self.doc.revision(), self.sel);
        if let Some((k, look)) = &*self.look_memo.borrow()
            && *k == key
        {
            return look.clone();
        }
        let look = self.doc.char_look(self.sel, None, LOOK_RUNS);
        *self.look_memo.borrow_mut() = Some((key, look.clone()));
        look
    }

    fn change_chars(&mut self, change: CharChange, window: &mut Window, cx: &mut Context<Self>) {
        let sel = self.sel;
        if sel.is_empty() {
            // Applies to the next typed text, like Word.
            let mut props = self
                .typing_props
                .take()
                .unwrap_or_else(|| self.doc.run_props_at(sel.head));
            self.doc.change_typing(sel.head.para, &mut props, &change);
            self.typing_props = Some(props);
            cx.notify();
        } else if self.doc.change_chars(sel, &change) {
            self.edited(sel, window, cx);
        }
    }

    pub fn set_font_doc(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = name.trim();
        if !name.is_empty() {
            self.change_chars(CharChange::Font(name.to_owned()), window, cx);
        }
    }

    /// Set the font size in points (to the nearest half; 1 to 1638).
    pub fn set_size_doc(&mut self, pt: f32, window: &mut Window, cx: &mut Context<Self>) {
        match half_points(pt) {
            Some(size) => self.change_chars(CharChange::Size(size), window, cx),
            None => self.say(i18n::t("Type a size from 1 to 1638 points"), cx),
        }
    }

    /// The next larger or smaller size of Word's list, run by run.
    pub fn step_size_doc(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.change_chars(CharChange::SizeStep(up), window, cx);
    }

    /// `None`: automatic.
    pub fn set_text_color_doc(
        &mut self,
        color: Option<Rgb>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_chars(CharChange::Color(color), window, cx);
    }

    /// One of Word's 15 highlight colours (another becomes the nearest);
    /// `None` takes the highlight off.
    pub fn set_highlight_doc(
        &mut self,
        color: Option<Rgb>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change_chars(CharChange::Highlight(color), window, cx);
    }

    /// Strike the selected text through, or not when all of it is.
    pub fn toggle_strike_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let on = if self.sel.is_empty() {
            self.char_look().strike
        } else {
            self.doc.is_struck(self.sel)
        };
        self.change_chars(CharChange::Strike(!on), window, cx);
    }

    /// Back to the formatting of the text's styles (Word's Ctrl+Space).
    pub fn clear_formatting_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_chars(CharChange::Clear, window, cx);
    }

    /// Format Painter: pick up the formatting here for the next text
    /// selected with the mouse; again: never mind.
    pub fn format_painter_doc(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.brush.take().is_some() {
            self.status = SharedString::default();
            cx.notify();
            return;
        }
        self.brush = Some(self.doc.copy_format(self.sel, self.typing_props.as_ref()));
        self.say(
            i18n::t("Format Painter: select the text to format, or press Esc to cancel"),
            cx,
        );
    }

    /// Format Painter waits for the text to format.
    pub fn painter_on(&self) -> bool {
        self.brush.is_some()
    }

    /// The mouse selected text (or clicked a word) in the page: Format
    /// Painter's formatting goes to it, once.
    pub(crate) fn paint_brush(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(format) = self.brush.take() else {
            return;
        };
        let mut target = self.sel;
        if target.is_empty() {
            let Position { para, offset } = target.head;
            let w = word_at(&self.doc.paragraph(para).text, offset);
            target = Selection {
                anchor: Position::new(para, w.start),
                head: Position::new(para, w.end),
            };
        }
        if self.doc.paint_format(target, &format) {
            // (A click leaves the caret where it was put.)
            self.edited(self.sel, window, cx);
        } else {
            // Past the end of a line: no word there, still waiting.
            self.brush = Some(format);
        }
    }

    fn say(&mut self, text: &'static str, cx: &mut Context<Self>) {
        self.status = text.into();
        cx.notify();
    }

    // ── popovers ───────────────────────────────────────────────────────────

    pub(crate) fn close_text_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text_menu.take().is_some() {
            self.focus(window, cx);
            cx.notify();
        }
    }

    /// Open the font list with its top left at `at` (window coordinates),
    /// or at the page area's top left; close it when it's open.
    pub fn open_font_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_text_menu(TextMenuKind::Font, at, window, cx);
    }

    /// [`Self::open_font_menu_at`] for the size list.
    pub fn open_size_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_text_menu(TextMenuKind::Size, at, window, cx);
    }

    /// [`Self::open_font_menu_at`] for the text colours.
    pub fn open_text_color_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_text_menu(TextMenuKind::Color, at, window, cx);
    }

    /// [`Self::open_font_menu_at`] for the highlight colours.
    pub fn open_highlight_menu_at(
        &mut self,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_text_menu(TextMenuKind::Highlight, at, window, cx);
    }

    fn toggle_text_menu(
        &mut self,
        kind: TextMenuKind,
        at: Option<Point<Pixels>>,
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
        let at = at.unwrap_or_else(|| {
            let b = self.viewport.get();
            point(b.left() + SPACE_4, b.top() + SPACE_4)
        });
        let look = self.char_look();
        let (value, hint) = match kind {
            TextMenuKind::Font => (String::new(), i18n::t("Search fonts")),
            TextMenuKind::Size => (
                look.size_pt.map(|s| s.to_string()).unwrap_or_default(),
                i18n::t("Size in points"),
            ),
            TextMenuKind::Color | TextMenuKind::Highlight => (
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
        } else {
            // Escape closes it from the page.
            self.focus(window, cx);
        }
        self.text_menu = Some(TextMenu {
            at,
            kind,
            input,
            _sub: sub,
        });
        cx.notify();
    }

    /// Apply a popover's choice and close it.
    fn pick_text(&mut self, change: CharChange, window: &mut Window, cx: &mut Context<Self>) {
        self.close_text_menu(window, cx);
        self.change_chars(change, window, cx);
    }

    /// Enter in a popover's box.
    fn text_menu_enter(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.text_menu.as_ref().map(|m| m.kind) else {
            return;
        };
        let change = match kind {
            TextMenuKind::Font => matching(installed(cx), text)
                .into_iter()
                .next()
                .map(CharChange::Font),
            TextMenuKind::Size => parse_size(text).and_then(half_points).map(CharChange::Size),
            TextMenuKind::Color => parse_hex(text).map(|c| CharChange::Color(Some(c))),
            TextMenuKind::Highlight => None,
        };
        match change {
            Some(c) => self.pick_text(c, window, cx),
            None => {
                let why = match kind {
                    TextMenuKind::Font => i18n::t("No font matches"),
                    TextMenuKind::Size => i18n::t("Type a size from 1 to 1638 points"),
                    _ => i18n::t("Type a colour as #RRGGBB"),
                };
                self.say(why, cx);
            }
        }
    }

    pub(crate) fn render_text_menu(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let menu = self.text_menu.as_ref()?;
        let look = self.char_look();
        let t = tokens(cx);
        let view = cx.entity().downgrade();
        let check = |on: bool| {
            div()
                .flex_none()
                .size(ICON_MD)
                .when(on, |d| d.child(Icon::new(Lucide::Check).with_size(ICON_MD)))
        };
        let row = |id: SharedString, label: SharedString, on: bool, change: CharChange| {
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
                .child(check(on))
                .child(div().min_w_0().truncate().child(label))
                .on_click(move |_, window, cx| {
                    let change = change.clone();
                    let _ = v.update(cx, |this, cx| this.pick_text(change, window, cx));
                })
        };
        let swatch = |id: String, name: SharedString, rgb: Rgb, on: bool, change: CharChange| {
            let v = view.clone();
            div()
                .id(SharedString::from(id))
                .size(CONTROL_SM)
                .rounded(RADIUS_SM)
                .border_2()
                .border_color(if on { t.accent } else { t.border_strong })
                .cursor_pointer()
                .child(div().size_full().rounded(RADIUS_SM).bg(paper_color(rgb)))
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                .on_click(move |_, window, cx| {
                    let change = change.clone();
                    let _ = v.update(cx, |this, cx| this.pick_text(change, window, cx));
                })
        };
        let swatches = || h_flex().flex_wrap().gap(SPACE_2).px(SPACE_4);
        let input = || div().px(SPACE_4).child(Input::new(&menu.input).xsmall());

        let (width, body) = match menu.kind {
            TextMenuKind::Font => {
                let filter = menu.input.read(cx).value().to_string();
                let fonts = Rc::new(matching(installed(cx), &filter));
                let none = fonts.is_empty().then(|| {
                    div()
                        .px(SPACE_4)
                        .text_color(t.fg_muted)
                        .child(i18n::t("No font matches"))
                });
                let rows = fonts.len().min(10);
                let current = look.font.clone();
                let (v, hover) = (view.clone(), t.hover);
                let list = uniform_list("docs-fonts", fonts.len(), move |range, _, _| {
                    range
                        .map(|i| {
                            let name = SharedString::from(fonts[i].clone());
                            let (v, face) = (v.clone(), fonts[i].clone());
                            let on = current.as_deref() == Some(face.as_str());
                            h_flex()
                                .id(("docs-font", i))
                                .h(ROW_HEIGHT)
                                .w_full()
                                .px(SPACE_4)
                                .gap(SPACE_4)
                                .rounded(RADIUS_MD)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover))
                                .child(div().flex_none().size(ICON_MD).when(on, |d| {
                                    d.child(Icon::new(Lucide::Check).with_size(ICON_MD))
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_family(name.clone())
                                        .child(name),
                                )
                                .on_click(move |_, window, cx| {
                                    let change = CharChange::Font(face.clone());
                                    let _ =
                                        v.update(cx, |this, cx| this.pick_text(change, window, cx));
                                })
                        })
                        .collect::<Vec<_>>()
                })
                .w_full()
                .h(ROW_HEIGHT * rows as f32);
                let body = v_flex()
                    .gap(SPACE_2)
                    .child(input())
                    .children(none)
                    .child(list);
                (REM * 17., body)
            }
            TextMenuKind::Size => {
                let mut list = v_flex()
                    .id("docs-sizes")
                    .max_h(ROW_HEIGHT * 10.)
                    .overflow_y_scroll();
                for half in SIZES {
                    let pt = half as f32 / 2.0;
                    list = list.child(row(
                        SharedString::from(format!("docs-size-{half}")),
                        pt.to_string().into(),
                        look.size_pt == Some(pt),
                        CharChange::Size(half),
                    ));
                }
                (REM * 9., v_flex().gap(SPACE_2).child(input()).child(list))
            }
            TextMenuKind::Color => {
                let colors = STANDARD.map(|v| {
                    let rgb = Rgb([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
                    let hex = rgb.hex();
                    swatch(
                        format!("docs-text-color-{hex}"),
                        format!("#{hex}").into(),
                        rgb,
                        look.color == Some(rgb),
                        CharChange::Color(Some(rgb)),
                    )
                });
                let body = v_flex()
                    .gap(SPACE_3)
                    .child(
                        section_label(i18n::t("Standard colours"), cx)
                            .px(SPACE_4)
                            .pt(SPACE_2),
                    )
                    .child(swatches().children(colors))
                    .child(input())
                    .child(row(
                        "docs-text-color-auto".into(),
                        i18n::t("Automatic").into(),
                        false,
                        CharChange::Color(None),
                    ));
                (REM * 14., body)
            }
            TextMenuKind::Highlight => {
                let colors: Vec<_> = HIGHLIGHTS
                    .into_iter()
                    .zip(HIGHLIGHT_NAMES)
                    .map(|(rgb, name)| {
                        swatch(
                            format!("docs-highlight-{}", rgb.hex()),
                            t_dyn(name).into(),
                            rgb,
                            look.highlight == Some(rgb),
                            CharChange::Highlight(Some(rgb)),
                        )
                    })
                    .collect();
                // Five in a row, as in Word.
                let body = v_flex()
                    .gap(SPACE_3)
                    .child(
                        v_flex().gap(SPACE_2).pt(SPACE_2).children(
                            chunks_of_five(colors)
                                .into_iter()
                                .map(|five| swatches().children(five)),
                        ),
                    )
                    .child(row(
                        "docs-highlight-none".into(),
                        i18n::t("No highlight").into(),
                        false,
                        CharChange::Highlight(None),
                    ));
                (REM * 11., body)
            }
        };
        let panel = v_flex()
            .id("docs-text-menu")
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

fn chunks_of_five<T>(items: Vec<T>) -> Vec<Vec<T>> {
    let mut out: Vec<Vec<T>> = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        if i % 5 == 0 {
            out.push(Vec::with_capacity(5));
        }
        if let Some(row) = out.last_mut() {
            row.push(item);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn typed_sizes_and_colours() {
        assert_eq!(parse_size("18"), Some(18.0));
        assert_eq!(parse_size(" 10,5 pt"), Some(10.5));
        assert_eq!(parse_size("11.3"), Some(11.5), "to the nearest half");
        assert_eq!(parse_size("0.5"), None);
        assert_eq!(parse_size("1639"), None);
        assert_eq!(parse_size("big"), None);
        assert_eq!(parse_hex("#1a2B3c"), Some(Rgb([0x1A, 0x2B, 0x3C])));
        assert_eq!(parse_hex("f80"), Some(Rgb([0xFF, 0x88, 0])));
        assert_eq!(parse_hex("red"), None);
    }

    /// The shortcuts are the page's, and the popovers' boxes keep their keys.
    #[std::prelude::v1::test]
    fn keys() {
        let keymap = Keymap::new(crate::key_bindings());
        let first = |ctx: &[&str], key: &'static str| {
            let ks = Keystroke::parse(key).unwrap();
            let ctx: Vec<KeyContext> = ctx.iter().map(|c| KeyContext::parse(c).unwrap()).collect();
            let (b, _) = keymap.bindings_for_input(&[ks], &ctx);
            b.first().map(|b| b.action().name())
        };
        let page = [crate::KEY_CONTEXT];
        let menu = [crate::KEY_CONTEXT, KEY_CONTEXT];
        let p = kantor_ui::keys::primary;
        assert_eq!(
            first(&page, "ctrl-space"),
            Some(crate::ClearFormatting.name())
        );
        assert_eq!(first(&page, p("ctrl->")), Some(crate::LargerFont.name()));
        assert_eq!(
            first(&page, p("ctrl-shift-,")),
            Some(crate::SmallerFont.name())
        );
        assert_eq!(
            first(&page, p("ctrl-shift-c")),
            Some(crate::FormatPainter.name())
        );
        assert_eq!(first(&page, p("ctrl-c")), Some(crate::Copy.name()));
        assert_eq!(first(&menu, "enter"), Some(Swallow.name()));
        assert_eq!(first(&menu, "escape"), Some(CloseMenu.name()));
    }
}
