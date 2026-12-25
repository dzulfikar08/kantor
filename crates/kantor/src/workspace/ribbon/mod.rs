//! The ribbon: tabs over groups of labelled buttons for the focused
//! document, as in Word, Excel and PowerPoint.
//!
//! ```text
//! [File] Home  Insert  Layout  …                                    [⌄]  (30)
//! │ Paste  ✂ Cut     │ Calibri ▾ 11 ▾ │ …                              │
//! │        ⧉ Copy    │ B I U S  A▾    │                            (92)
//! │   Clipboard      │      Font      │
//! ```
//!
//! What it holds is data (`docs`, `sheets`, `slides`): almost every button
//! runs a command of the palette, named by its title, so both always do the
//! same. Groups that don't fit the window fold into one button with a menu,
//! the least used first. Compact shows each document's own toolbar instead
//! (`kantor_ui::ribbon`).

mod docs;
mod sheets;
mod slides;

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{
    Button, ButtonCustomVariant, ButtonRounded, ButtonVariants as _,
};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::components::{IconButtonExt as _, icon_button};
use kantor_ui::i18n::{t, t_dyn, tk};
use kantor_ui::metrics::*;
use kantor_ui::ribbon::RibbonMode;
use kantor_ui::tokens;
use kantor_ui::tokens::Elevation;

use super::doc::DocView;
use super::palette::{COMMANDS, Command};
use super::{AppKind, Workspace};

/// Whether a button shows as switched on.
type On = fn(&DocView, &App) -> bool;

/// What a button does.
#[derive(Clone)]
enum Act {
    /// Run the palette command with this title.
    Cmd(&'static str),
    /// Open the document's own popover with its top left at a point under
    /// the button.
    At(fn(&DocView, Point<Pixels>, &mut Window, &mut App)),
    /// Show a menu of commands.
    Menu(Vec<Entry>),
    /// Show a menu the document's app makes.
    AppMenu(fn(PopupMenu, &DocView, &mut Window, &mut Context<PopupMenu>) -> PopupMenu),
}

/// A line of a menu.
#[derive(Clone)]
enum Entry {
    Cmd(&'static str),
    /// A command under another name than its title's.
    Named(&'static str, &'static str),
    Sep,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    /// An icon over its label, as tall as the group.
    Big,
    /// An icon beside its label; three stack in a column.
    Small,
    /// Only an icon (its label is the tooltip).
    Icon,
}

#[derive(Clone)]
struct Btn {
    size: Size,
    icon: Lucide,
    /// Translated when shown.
    label: &'static str,
    act: Act,
    on: Option<On>,
}

#[derive(Clone)]
enum Item {
    Btn(Btn),
    /// A field showing a value, that opens a popover.
    Combo {
        id: &'static str,
        icon: Lucide,
        label: &'static str,
        width: f32,
        value: fn(&DocView, &App) -> SharedString,
        act: Act,
    },
    /// A control the document's app draws, as wide as an icon button.
    App {
        icon: Lucide,
        label: &'static str,
        draw: fn(&DocView, &mut App) -> AnyElement,
        /// The same in the menu of a folded group.
        act: Act,
    },
    /// Paragraph styles shown as they look.
    Styles,
    /// A thin line between icon buttons.
    Sep,
}

/// How a group's items are arranged.
enum Body {
    /// Left to right; small ones in columns of three.
    Flow(Vec<Item>),
    /// Two rows of icons and fields.
    Rows(Vec<Item>, Vec<Item>),
}

struct Group {
    name: &'static str,
    /// Its icon when folded into one button.
    icon: Lucide,
    /// Groups fold lowest first, from the right among equals.
    keep: u8,
    body: Body,
}

struct TabDef {
    name: &'static str,
    /// Shown only while something is selected (a table, a chart, a shape).
    contextual: bool,
    groups: Vec<Group>,
}

fn group(name: &'static str, icon: Lucide, keep: u8, items: Vec<Item>) -> Group {
    Group {
        name,
        icon,
        keep,
        body: Body::Flow(items),
    }
}

fn rows(name: &'static str, icon: Lucide, keep: u8, a: Vec<Item>, b: Vec<Item>) -> Group {
    Group {
        name,
        icon,
        keep,
        body: Body::Rows(a, b),
    }
}

fn tab(name: &'static str, groups: Vec<Group>) -> TabDef {
    TabDef {
        name,
        contextual: false,
        groups,
    }
}

fn btn(size: Size, icon: Lucide, label: &'static str, act: Act) -> Item {
    Item::Btn(Btn {
        size,
        icon,
        label,
        act,
        on: None,
    })
}

/// A big button running the command `title` under a shorter `label`.
fn big(icon: Lucide, label: &'static str, title: &'static str) -> Item {
    btn(Size::Big, icon, label, Act::Cmd(title))
}

fn small(icon: Lucide, label: &'static str, title: &'static str) -> Item {
    btn(Size::Small, icon, label, Act::Cmd(title))
}

fn icon(icon: Lucide, title: &'static str) -> Item {
    btn(Size::Icon, icon, title, Act::Cmd(title))
}

/// `item`, shown as switched on when `on` says so.
fn lit(item: Item, on: On) -> Item {
    match item {
        Item::Btn(b) => Item::Btn(Btn { on: Some(on), ..b }),
        other => other,
    }
}

// ── groups the apps share ──────────────────────────────────────────────────

fn clipboard(painter: Item) -> Group {
    group(
        tk("Clipboard"),
        Lucide::ClipboardPaste,
        3,
        vec![
            big(Lucide::ClipboardPaste, tk("Paste"), "Paste"),
            small(Lucide::Scissors, tk("Cut"), "Cut"),
            small(Lucide::Copy, tk("Copy"), "Copy"),
            painter,
        ],
    )
}

fn editing(mut more: Vec<Item>) -> Group {
    let mut items = vec![
        small(Lucide::Search, tk("Find"), "Find"),
        small(Lucide::Replace, tk("Replace"), "Replace"),
    ];
    items.append(&mut more);
    group(tk("Editing"), Lucide::Search, 2, items)
}

fn versions() -> Group {
    group(
        tk("Versions"),
        Lucide::RotateCcwClock,
        1,
        vec![
            big(
                Lucide::RotateCcwClock,
                tk("Version History"),
                "Version History",
            ),
            small(Lucide::Save, tk("Save Version…"), "Save Version…"),
            small(
                Lucide::GitCompare,
                tk("Compare with File…"),
                "Compare with File…",
            ),
            small(Lucide::Lock, tk("Make Read-Only"), "Make Read-Only"),
        ],
    )
}

fn window_group() -> Group {
    group(
        tk("Window"),
        Lucide::Columns2,
        1,
        vec![
            big(Lucide::Columns2, tk("Split Right"), "Split Right"),
            big(Lucide::Rows2, tk("Split Down"), "Split Down"),
        ],
    )
}

fn show(mut more: Vec<Item>) -> Group {
    let mut items = vec![
        small(Lucide::PanelLeft, tk("Sidebar"), "Toggle Sidebar"),
        small(Lucide::PanelRight, tk("Inspector"), "Toggle Inspector"),
    ];
    items.append(&mut more);
    group(tk("Show"), Lucide::PanelRight, 2, items)
}

/// The tabs for `view`, `None` for an app without a ribbon.
fn tabs_for(view: &DocView, cx: &App) -> Option<Vec<TabDef>> {
    let mut tabs = all_tabs(view.kind(), kantor_ui::ai::ai_enabled(cx))?;
    let selected = match view {
        DocView::Docs(v) => v.read(cx).in_table(),
        DocView::Sheets(v) => v.read(cx).chart_selected(cx),
        DocView::Slides(v) => v.read(cx).has_selection(),
        _ => false,
    };
    tabs.retain(|t| !t.contextual || selected);
    Some(tabs)
}

fn all_tabs(kind: AppKind, ai: bool) -> Option<Vec<TabDef>> {
    match kind {
        AppKind::Docs => Some(docs::tabs(ai)),
        AppKind::Sheets => Some(sheets::tabs(ai)),
        AppKind::Slides => Some(slides::tabs()),
        AppKind::Pdf | AppKind::Notes | AppKind::Qual => None,
    }
}

/// The palette command `title` for `kind`: several apps have a "Page
/// Setup…", told apart by the app their detail starts with.
fn command(title: &str, kind: AppKind) -> Option<&'static Command> {
    let hits = || COMMANDS.iter().filter(|c| c.title == title);
    // "Docs" or "Docs · …", but not "Docs, Slides · …", which is for both.
    let of = |c: &Command, k: AppKind| {
        c.detail
            .strip_prefix(k.name())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(" ·"))
    };
    hits().find(|c| of(c, kind)).or_else(|| {
        hits().find(|c| {
            ![AppKind::Docs, AppKind::Sheets, AppKind::Slides]
                .iter()
                .any(|&k| k != kind && of(c, k))
        })
    })
}

// ── state and commands ─────────────────────────────────────────────────────

/// What the ribbon shows.
#[derive(Default)]
pub(super) struct Ribbon {
    /// The tab chosen in each app (by name; `None`: its first).
    docs: Option<&'static str>,
    sheets: Option<&'static str>,
    slides: Option<&'static str>,
    /// With only the tabs shown: the groups are open over the document.
    peek: bool,
}

impl Ribbon {
    fn chosen(&mut self, kind: AppKind) -> &mut Option<&'static str> {
        match kind {
            AppKind::Sheets => &mut self.sheets,
            AppKind::Slides => &mut self.slides,
            _ => &mut self.docs,
        }
    }
}

impl Workspace {
    pub(super) fn init_ribbon(&mut self, had_state: bool, cx: &mut Context<Self>) {
        // Only someone who knew the old toolbar is told about the ribbon.
        if !had_state {
            self.ui.ribbon_notice_done = true;
        }
        kantor_ui::ribbon::set_mode(self.ui.ribbon, cx);
    }

    pub(super) fn set_ribbon_mode(&mut self, mode: RibbonMode, cx: &mut Context<Self>) {
        self.ui.ribbon = mode;
        self.ui.ribbon_notice_done = true;
        self.ribbon.peek = false;
        kantor_ui::ribbon::set_mode(mode, cx);
        self.persist(cx);
        cx.notify();
    }

    /// Ctrl+F1, as in Office: the groups, or only the tabs.
    pub(super) fn toggle_ribbon(
        &mut self,
        _: &crate::actions::ToggleRibbon,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = match self.ui.ribbon {
            RibbonMode::Ribbon => RibbonMode::Tabs,
            RibbonMode::Tabs | RibbonMode::Compact => RibbonMode::Ribbon,
        };
        self.set_ribbon_mode(mode, cx);
    }

    /// The height of the ribbon over the focused document, if it shows one.
    pub(super) fn ribbon_height(&self) -> Option<Pixels> {
        let kind = self.focused_view()?.kind();
        if !matches!(kind, AppKind::Docs | AppKind::Sheets | AppKind::Slides) {
            return None;
        }
        match self.ui.ribbon {
            RibbonMode::Ribbon => Some(RIBBON_TABS_HEIGHT + RIBBON_BODY_HEIGHT),
            RibbonMode::Tabs => Some(RIBBON_TABS_HEIGHT),
            RibbonMode::Compact => None,
        }
    }

    pub(super) fn ribbon_peeking(&self) -> bool {
        self.ribbon.peek && self.ui.ribbon == RibbonMode::Tabs
    }

    pub(super) fn close_ribbon_peek(&mut self, cx: &mut Context<Self>) {
        if self.ribbon.peek {
            self.ribbon.peek = false;
            cx.notify();
        }
    }

    /// Run the palette command `title` on the focused document.
    pub(super) fn run_command(
        &mut self,
        title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = self.focused_view().map_or(AppKind::Docs, |v| v.kind());
        match command(title, kind) {
            Some(cmd) => (cmd.run)(self, window, cx),
            None => log::error!("no command {title:?}"),
        }
    }

    /// Do `act` for a click on its button, whose bottom left is `at`.
    fn ribbon_act(
        &mut self,
        act: &Act,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_ribbon_peek(cx);
        let Some(view) = self.focused_view() else {
            return;
        };
        // From a box in the inspector or the chat, typing goes back to the
        // document. (Sheets' commands look after the cell being edited.)
        if !matches!(view, DocView::Sheets(_))
            && !view.editor_focus(cx).contains_focused(window, cx)
        {
            view.focus(window, cx);
        }
        match act {
            Act::Cmd(title) => self.run_command(title, window, cx),
            Act::At(open) => open(&view, at, window, cx),
            Act::Menu(_) | Act::AppMenu(_) => {}
        }
        cx.notify();
    }
}

/// Run a menu's `act` once the menu has closed and given the focus back.
fn act_later(
    ws: &WeakEntity<Workspace>,
    act: Act,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let ws = ws.clone();
    window.defer(cx, move |window, cx| {
        let _ = ws.update(cx, |ws, cx| ws.ribbon_act(&act, at, window, cx));
    });
}

// ── drawing ────────────────────────────────────────────────────────────────

const GAP: f32 = 2.;
const ICON_W: f32 = 24.;
const SEP_W: f32 = 9.;
const SMALL_H: f32 = 22.;
const STYLE_W: f32 = 66.;
const CARET_W: f32 = 10.;
/// Space either side of a group's buttons.
const GROUP_PAD: f32 = 6.;

/// Measures labels, to know which groups fit.
struct Measure<'a> {
    window: &'a Window,
    font: Font,
}

impl Measure<'_> {
    fn text(&self, s: &str) -> f32 {
        let run = TextRun {
            len: s.len(),
            font: self.font.clone(),
            color: gpui_kit::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = self.window.text_system().shape_line(
            SharedString::from(s.to_owned()),
            FONT_SMALL,
            &[run],
            None,
        );
        f32::from(line.width).ceil()
    }

    fn item(&self, item: &Item) -> f32 {
        match item {
            Item::Sep => SEP_W,
            Item::Styles => 4. * STYLE_W + 3. * GAP,
            Item::Combo { width, .. } => *width,
            Item::App { .. } => ICON_W,
            Item::Btn(b) => {
                let caret = if b.has_menu() { CARET_W } else { 0. };
                match b.size {
                    Size::Icon => ICON_W + caret,
                    Size::Small => 14. + 5. + self.text(shown(b.label)) + caret + 10.,
                    Size::Big => {
                        let (a, b2) = two_lines(shown(b.label));
                        let second = self.text(&b2) + caret;
                        (self.text(&a).max(second) + 12.).max(46.)
                    }
                }
            }
        }
    }

    fn row(&self, items: &[Item]) -> f32 {
        items.iter().map(|i| self.item(i)).sum::<f32>() + GAP * items.len().saturating_sub(1) as f32
    }

    /// A group's width, with the space around it and the line after it.
    fn group(&self, g: &Group) -> f32 {
        let body = match &g.body {
            Body::Rows(a, b) => self.row(a).max(self.row(b)),
            Body::Flow(items) => {
                let cols = columns(items);
                cols.iter()
                    .map(|c| c.iter().map(|i| self.item(i)).fold(0., f32::max))
                    .sum::<f32>()
                    + GAP * cols.len().saturating_sub(1) as f32
            }
        };
        body.max(self.text(t_dyn(g.name))) + 2. * GROUP_PAD + 1.
    }

    fn folded(&self, g: &Group) -> f32 {
        let (a, b) = two_lines(t_dyn(g.name));
        (self.text(&a).max(self.text(&b) + CARET_W) + 12.).max(46.) + 2. * GROUP_PAD + 1.
    }
}

/// A label as a button shows it: translated, without the `…` that says a
/// dialog follows.
fn shown(label: &'static str) -> &'static str {
    let s = t_dyn(label);
    s.strip_suffix('…').unwrap_or(s)
}

/// A big button's label on up to two lines, broken where they come out most
/// even.
fn two_lines(s: &str) -> (String, String) {
    let len = s.chars().count();
    if len <= 9 {
        return (s.to_owned(), String::new());
    }
    s.match_indices(' ')
        .map(|(i, _)| (&s[..i], &s[i + 1..]))
        .min_by_key(|(a, b)| a.chars().count().max(b.chars().count()))
        .map_or_else(
            || (s.to_owned(), String::new()),
            |(a, b)| (a.to_owned(), b.to_owned()),
        )
}

/// The columns of a flowing group: each big item alone, small ones by three.
fn columns(items: &[Item]) -> Vec<Vec<&Item>> {
    let mut out: Vec<Vec<&Item>> = Vec::new();
    let mut filling = false;
    for item in items {
        let is_small = matches!(item, Item::Btn(b) if b.size == Size::Small);
        match out.last_mut() {
            Some(col) if is_small && filling && col.len() < 3 => col.push(item),
            _ => out.push(vec![item]),
        }
        filling = is_small;
    }
    out
}

/// Which groups fold so that the rest fit in `width`, given each group's
/// width open and folded and how long it is kept.
fn folds(widths: &[(f32, f32, u8)], width: f32) -> Vec<bool> {
    let mut fold = vec![false; widths.len()];
    let mut total: f32 = widths.iter().map(|w| w.0).sum();
    let mut order: Vec<usize> = (0..widths.len()).collect();
    order.sort_by_key(|&i| (widths[i].2, std::cmp::Reverse(i)));
    for &i in &order {
        if total <= width {
            break;
        }
        // Folding a group that is one button already gains nothing.
        if widths[i].1 < widths[i].0 {
            total -= widths[i].0 - widths[i].1;
            fold[i] = true;
        }
    }
    // Folding a wide group last can leave room for a narrow one again.
    for &i in order.iter().rev() {
        let open = total + widths[i].0 - widths[i].1;
        if fold[i] && open <= width {
            total = open;
            fold[i] = false;
        }
    }
    fold
}

impl Btn {
    fn has_menu(&self) -> bool {
        matches!(self.act, Act::Menu(_) | Act::AppMenu(_))
    }
}

/// Notes where the button it is in was drawn.
fn note_bounds(at: &Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement + use<> {
    let at = at.clone();
    canvas(move |b, _, _| at.set(b), |_, _, _, _| {})
        .absolute()
        .size_full()
}

/// The commands behind a menu button or a folded group, as menu entries.
struct Menus {
    ws: WeakEntity<Workspace>,
    view: DocView,
    kind: AppKind,
    /// Where popovers opened from the menu go.
    at: Point<Pixels>,
}

impl Menus {
    fn entry(&self, label: String, keys: &'static str, act: Act) -> PopupMenuItem {
        let ws = self.ws.clone();
        let at = self.at;
        let item = if keys.is_empty() {
            PopupMenuItem::new(label)
        } else {
            let label = SharedString::from(label);
            PopupMenuItem::element(move |_, cx| {
                let tok = tokens(cx);
                h_flex()
                    .w_full()
                    .gap(SPACE_8)
                    .child(div().flex_1().child(label.clone()))
                    .child(
                        div()
                            .text_color(tok.fg_dim)
                            .child(kantor_ui::keys::label(keys)),
                    )
            })
        };
        item.on_click(move |_, window, cx| act_later(&ws, act.clone(), at, window, cx))
    }

    fn commands(&self, mut menu: PopupMenu, entries: &[Entry]) -> PopupMenu {
        for e in entries {
            let (label, title) = match e {
                Entry::Sep => {
                    menu = menu.separator();
                    continue;
                }
                Entry::Cmd(title) => (*title, *title),
                Entry::Named(label, title) => (*label, *title),
            };
            let keys = command(title, self.kind).map_or("", |c| c.keys);
            menu = menu.item(self.entry(t_dyn(label).to_owned(), keys, Act::Cmd(title)));
        }
        menu
    }

    /// The menu of `act`, for a button that has one.
    fn fill(
        &self,
        menu: PopupMenu,
        act: &Act,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        match act {
            Act::Menu(entries) => self.commands(menu, entries),
            Act::AppMenu(make) => make(menu, &self.view, window, cx),
            _ => menu,
        }
    }

    /// Every item of a folded group.
    fn items(
        self: &Rc<Self>,
        mut menu: PopupMenu,
        items: &[Item],
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
    ) -> PopupMenu {
        for item in items {
            let (icon, label, act, on) = match item {
                Item::Sep => {
                    menu = menu.separator();
                    continue;
                }
                Item::Styles => {
                    let entries: Vec<Entry> =
                        STYLES.iter().map(|s| Entry::Cmd(s.command)).collect();
                    menu = self.commands(menu, &entries);
                    continue;
                }
                Item::Btn(b) => (b.icon, b.label, &b.act, b.on),
                Item::Combo {
                    icon, label, act, ..
                }
                | Item::App {
                    icon, label, act, ..
                } => (*icon, *label, act, None),
            };
            let label = t_dyn(label).to_owned();
            if matches!(act, Act::Menu(_) | Act::AppMenu(_)) {
                let (this, act) = (self.clone(), act.clone());
                menu = menu.submenu_with_icon(
                    Some(Icon::new(icon)),
                    label,
                    window,
                    cx,
                    move |menu, window, cx| this.fill(menu, &act, window, cx),
                );
                continue;
            }
            let keys = match act {
                Act::Cmd(title) => command(title, self.kind).map_or("", |c| c.keys),
                _ => "",
            };
            let on = on.is_some_and(|on| on(&self.view, cx));
            menu = menu.item(self.entry(label, keys, act.clone()).icon(icon).checked(on));
        }
        menu
    }
}

/// A paragraph style of the gallery.
struct StyleCard {
    name: &'static str,
    command: &'static str,
    /// The style's id; `None` for normal text.
    id: Option<&'static str>,
    size: f32,
}

static STYLES: [StyleCard; 4] = [
    StyleCard {
        name: tk("Normal"),
        command: "Normal Text",
        id: None,
        size: 11.,
    },
    StyleCard {
        name: tk("Heading 1"),
        command: "Heading 1",
        id: Some("Heading1"),
        size: 15.,
    },
    StyleCard {
        name: tk("Heading 2"),
        command: "Heading 2",
        id: Some("Heading2"),
        size: 13.,
    },
    StyleCard {
        name: tk("Heading 3"),
        command: "Heading 3",
        id: Some("Heading3"),
        size: 12.,
    },
];

/// Draws the ribbon's controls for one document.
struct Draw {
    ws: WeakEntity<Workspace>,
    view: DocView,
    kind: AppKind,
}

impl Draw {
    fn menus(&self, at: Point<Pixels>) -> Rc<Menus> {
        Rc::new(Menus {
            ws: self.ws.clone(),
            view: self.view.clone(),
            kind: self.kind,
            at,
        })
    }

    /// `content` as a button doing `act`.
    fn button(
        &self,
        id: SharedString,
        content: Div,
        tip: (String, &'static str),
        act: &Act,
        on: bool,
        cx: &App,
    ) -> (Button, Rc<Cell<Bounds<Pixels>>>) {
        let tok = tokens(cx);
        let colors = ButtonCustomVariant::new(cx)
            .color(if on {
                tok.selected
            } else {
                Hsla::transparent_black()
            })
            .foreground(tok.fg)
            .hover(if on { tok.selected } else { tok.hover })
            .active(tok.selected);
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let mut b = Button::new(id)
            .custom(colors)
            .tab_stop(false)
            .rounded(ButtonRounded::Size(RADIUS_SM))
            .flex_none()
            .h_auto()
            .p_0()
            // The component pales a custom colour; "on" must be seen.
            .when(on, |b| b.bg(self.kind.color(&tok).opacity(0.22)))
            .child(content.relative().child(note_bounds(&bounds)))
            .tip(&tip.0, Some(tip.1));
        if !matches!(act, Act::Menu(_) | Act::AppMenu(_)) {
            let (ws, act, at) = (self.ws.clone(), act.clone(), bounds.clone());
            b = b.on_click(move |_, window, cx| {
                let b = at.get();
                let at = point(b.left(), b.bottom() + SPACE_1);
                let _ = ws.update(cx, |ws, cx| ws.ribbon_act(&act, at, window, cx));
            });
        }
        (b, bounds)
    }

    /// `button`, with the menu of `act` when it has one.
    fn finish(
        &self,
        (button, bounds): (Button, Rc<Cell<Bounds<Pixels>>>),
        act: &Act,
    ) -> AnyElement {
        if !matches!(act, Act::Menu(_) | Act::AppMenu(_)) {
            return button.into_any_element();
        }
        let (ws, view, kind, act) = (self.ws.clone(), self.view.clone(), self.kind, act.clone());
        button
            .dropdown_menu(move |menu, window, cx| {
                let b = bounds.get();
                Menus {
                    ws: ws.clone(),
                    view: view.clone(),
                    kind,
                    at: point(b.left(), b.bottom() + SPACE_1),
                }
                .fill(menu, &act, window, cx)
            })
            .into_any_element()
    }

    /// The tooltip of a button: its command's name and shortcut.
    fn tip(&self, label: &'static str, act: &Act) -> (String, &'static str) {
        match act {
            Act::Cmd(title) => (
                t_dyn(title).to_owned(),
                command(title, self.kind).map_or("", |c| c.keys),
            ),
            _ => (t_dyn(label).to_owned(), ""),
        }
    }

    fn big_content(&self, icon: Lucide, label: &str, caret: bool, cx: &App) -> Div {
        let tok = tokens(cx);
        let accent = self.kind.color(&tok);
        let (a, b) = two_lines(label);
        let caret = caret.then(|| Icon::new(Lucide::ChevronDown).with_size(px(9.)));
        v_flex()
            .h(RIBBON_CONTENT_HEIGHT)
            .min_w(px(46.))
            .px(px(6.))
            .pt(px(5.))
            .items_center()
            .child(
                Icon::new(icon)
                    .with_size(px(22.))
                    .text_color(accent)
                    .flex_none(),
            )
            .child(
                v_flex()
                    .mt(px(4.))
                    .items_center()
                    .text_size(FONT_SMALL)
                    .line_height(px(14.))
                    .whitespace_nowrap()
                    .child(SharedString::from(a))
                    .child(
                        h_flex()
                            .h(px(14.))
                            .gap(px(1.))
                            .child(SharedString::from(b))
                            .children(caret),
                    ),
            )
    }

    fn btn(&self, id: String, b: &Btn, cx: &App) -> AnyElement {
        let on = b.on.is_some_and(|on| on(&self.view, cx));
        let caret = || {
            b.has_menu()
                .then(|| Icon::new(Lucide::ChevronDown).with_size(px(9.)))
        };
        let content = match b.size {
            Size::Big => self.big_content(b.icon, shown(b.label), b.has_menu(), cx),
            Size::Small => h_flex()
                .h(px(SMALL_H))
                .px(px(5.))
                .gap(px(5.))
                .text_size(FONT_SMALL)
                .whitespace_nowrap()
                .child(Icon::new(b.icon).with_size(ICON_MD).flex_none())
                .child(shown(b.label))
                .children(caret()),
            Size::Icon => h_flex()
                .h(px(ICON_W))
                .min_w(px(ICON_W))
                .justify_center()
                .gap(px(1.))
                .child(Icon::new(b.icon).with_size(px(15.)).flex_none())
                .children(caret()),
        };
        let tip = self.tip(b.label, &b.act);
        let button = self.button(id.into(), content, tip, &b.act, on, cx);
        self.finish(button, &b.act)
    }

    fn item(&self, id: String, item: &Item, cx: &mut App) -> AnyElement {
        let tok = tokens(cx);
        match item {
            Item::Btn(b) => self.btn(id, b, cx),
            Item::Sep => div()
                .flex_none()
                .w(px(1.))
                .h(ICON_LG)
                .mx(px(4.))
                .bg(tok.border)
                .into_any_element(),
            Item::App { draw, .. } => div()
                .flex_none()
                .w(px(ICON_W))
                .child(draw(&self.view, cx))
                .into_any_element(),
            Item::Combo {
                id,
                label,
                width,
                value,
                act,
                ..
            } => {
                let content = h_flex()
                    .w(px(*width))
                    .h(px(ICON_W))
                    .pl(px(6.))
                    .pr(px(3.))
                    .gap(px(2.))
                    .rounded(RADIUS_SM)
                    .bg(tok.bg)
                    .border_1()
                    .border_color(tok.border_strong)
                    .text_size(FONT_SMALL)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(value(&self.view, cx)),
                    )
                    .child(Icon::new(Lucide::ChevronDown).with_size(px(10.)));
                let tip = self.tip(label, act);
                let button = self.button((*id).into(), content, tip, act, false, cx);
                self.finish(button, act)
            }
            Item::Styles => {
                let current = match &self.view {
                    DocView::Docs(v) => v.read(cx).current_style(),
                    _ => None,
                };
                h_flex()
                    .gap(px(GAP))
                    .children(STYLES.iter().map(|s| {
                        let on = current.as_deref() == s.id;
                        let content = v_flex()
                            .w(px(STYLE_W))
                            .h(px(60.))
                            .py(px(4.))
                            .items_center()
                            .justify_between()
                            .rounded(RADIUS_SM)
                            .border_1()
                            .border_color(if on { tok.accent } else { tok.border })
                            .bg(tok.bg)
                            .child(
                                div()
                                    .h(px(28.))
                                    .flex()
                                    .items_center()
                                    .text_size(px(s.size))
                                    .when(s.id.is_some(), |d| {
                                        d.text_color(self.kind.color(&tok))
                                            .font_weight(FontWeight::SEMIBOLD)
                                    })
                                    // A sample of the style, not a word.
                                    .child("AaBbCc"),
                            )
                            .child(
                                div()
                                    .text_size(FONT_CAPTION)
                                    .text_color(tok.fg_muted)
                                    .child(t(s.name)),
                            );
                        let act = Act::Cmd(s.command);
                        let tip = self.tip(s.name, &act);
                        self.button(
                            SharedString::from(format!("ribbon-style-{}", s.command)),
                            content,
                            tip,
                            &act,
                            false,
                            cx,
                        )
                        .0
                    }))
                    .into_any_element()
            }
        }
    }

    fn group(&self, tab: &str, g: &Group, folded: bool, cx: &mut App) -> Div {
        let tok = tokens(cx);
        let key = format!("ribbon-{tab}-{}", g.name);
        let frame = |content: Div| {
            v_flex()
                .flex_none()
                .h_full()
                .px(px(GROUP_PAD))
                .pt(px(4.))
                .border_r_1()
                .border_color(tok.border)
                .items_center()
                .child(content.h(RIBBON_CONTENT_HEIGHT))
        };
        if folded {
            let content = self.big_content(g.icon, t_dyn(g.name), true, cx);
            let none = Act::Menu(Vec::new());
            let tip = (t_dyn(g.name).to_owned(), "");
            let (button, bounds) = self.button(key.into(), content, tip, &none, false, cx);
            let items: Vec<Item> = match &g.body {
                Body::Flow(v) => v.clone(),
                Body::Rows(a, b) => a
                    .iter()
                    .chain(std::iter::once(&Item::Sep))
                    .chain(b)
                    .cloned()
                    .collect(),
            };
            let this = self.menus(Point::default());
            return frame(div().child(button.dropdown_menu(move |menu, window, cx| {
                let b = bounds.get();
                let menus = Rc::new(Menus {
                    ws: this.ws.clone(),
                    view: this.view.clone(),
                    kind: this.kind,
                    at: point(b.left(), b.bottom() + SPACE_1),
                });
                menus.items(menu, &items, window, cx)
            })));
        }
        let content = match &g.body {
            Body::Rows(a, b) => {
                let mut rows = v_flex().justify_center().gap(px(6.));
                for (r, items) in [a, b].into_iter().enumerate() {
                    let mut row = h_flex().h(px(ICON_W)).gap(px(GAP));
                    for (i, item) in items.iter().enumerate() {
                        row = row.child(self.item(format!("{key}-{r}-{i}"), item, cx));
                    }
                    rows = rows.child(row);
                }
                rows
            }
            Body::Flow(items) => {
                let mut flow = h_flex().gap(px(GAP));
                for (c, col) in columns(items).into_iter().enumerate() {
                    let mut column = v_flex().items_start().justify_center();
                    // A short column starts at the top, as in Office.
                    if col.len() < 3 && matches!(col[0], Item::Btn(b) if b.size == Size::Small) {
                        column = column.h_full().justify_start();
                    }
                    for (i, item) in col.into_iter().enumerate() {
                        column = column.child(self.item(format!("{key}-{c}-{i}"), item, cx));
                    }
                    flow = flow.child(column);
                }
                flow
            }
        };
        frame(content).child(
            div()
                .text_size(FONT_CAPTION)
                .text_color(tok.fg_dim)
                .whitespace_nowrap()
                .child(t_dyn(g.name).to_owned()),
        )
    }
}

impl Workspace {
    /// The tab row, and the groups of its tab.
    pub(super) fn render_ribbon(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((view, tabs)) = self
            .focused_view()
            .and_then(|v| tabs_for(&v, cx).map(|tabs| (v, tabs)))
        else {
            return div().into_any_element();
        };
        let kind = view.kind();
        // A selection's own tab goes with the selection.
        let chosen = *self.ribbon.chosen(kind);
        let current = tabs
            .iter()
            .position(|t| Some(t.name) == chosen)
            .unwrap_or(0);
        let open = self.ui.ribbon == RibbonMode::Ribbon;
        let peek = self.ribbon_peeking();
        let row = self.render_ribbon_tabs(kind, &tabs, (open || peek).then_some(current), cx);
        let mut root = v_flex()
            .relative()
            .size_full()
            .bg(tokens(cx).chrome)
            .child(row);
        if open || peek {
            let sidebar = if self.ui.sidebar_open {
                self.ui.sidebar_width
            } else {
                0.
            };
            let width = f32::from(window.viewport_size().width) - sidebar;
            let body = self.render_ribbon_body(view, &tabs[current], width, window, cx);
            root = root.child(if peek {
                // Over the document, which stays where it is.
                deferred(
                    div()
                        .absolute()
                        .top(RIBBON_TABS_HEIGHT)
                        .left_0()
                        .w(px(width))
                        .occlude()
                        .shadow(tokens(cx).shadow(Elevation::Popover))
                        .child(body),
                )
                .into_any_element()
            } else {
                body.into_any_element()
            });
        }
        root.into_any_element()
    }

    fn render_ribbon_tabs(
        &self,
        kind: AppKind,
        tabs: &[TabDef],
        current: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Div {
        let tok = tokens(cx);
        let color = kind.color(&tok);
        let ws = cx.entity().downgrade();
        let file = {
            // Black or white, whichever reads better on the app's colour.
            let colors = ButtonCustomVariant::new(cx)
                .color(color)
                .foreground(gpui_kit::black())
                .hover(color.opacity(0.85))
                .active(color.opacity(0.7));
            Button::new("ribbon-file")
                .custom(colors)
                .tab_stop(false)
                .small()
                .rounded(ButtonRounded::Size(RADIUS_SM))
                .bg(color)
                .mr(SPACE_2)
                .label(t("File"))
        };
        let file = self.render_file_menu(file, cx);
        let mut row = h_flex()
            .id("ribbon-tabs")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_x_scroll();
        for (i, tab) in tabs.iter().enumerate() {
            let on = current == Some(i);
            let (ws, name) = (ws.clone(), tab.name);
            row = row.child(
                div()
                    .id(SharedString::from(format!("ribbon-tab-{name}")))
                    .relative()
                    .flex_none()
                    .h_full()
                    .px(SPACE_5)
                    .flex()
                    .items_center()
                    .text_size(FONT_BODY)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_color(if on || tab.contextual {
                        tok.fg
                    } else {
                        tok.fg_muted
                    })
                    .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .hover(|s| s.bg(tok.hover).text_color(tok.fg))
                    .child(t_dyn(name).to_owned())
                    .when(on, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left(SPACE_5)
                                .right(SPACE_5)
                                .h(px(3.))
                                .rounded(px(2.))
                                .bg(color),
                        )
                    })
                    // The tab of what is selected has the app's colour on top.
                    .when(tab.contextual, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .left(SPACE_3)
                                .right(SPACE_3)
                                .h(px(2.))
                                .bg(color.opacity(0.6)),
                        )
                    })
                    .on_click(move |ev, _, cx| {
                        let twice = ev.click_count() == 2;
                        let _ = ws.update(cx, |ws, cx| ws.pick_ribbon_tab(kind, name, twice, cx));
                    }),
            );
        }
        h_flex()
            .flex_none()
            .h(RIBBON_TABS_HEIGHT)
            .w_full()
            .px(SPACE_4)
            .child(file)
            .child(row)
            .child(self.render_ribbon_options(cx))
    }

    /// A click on a tab: show it. With only the tabs shown, its groups open
    /// over the document, and a second click closes them; a double click
    /// switches between the two, as in Office.
    fn pick_ribbon_tab(
        &mut self,
        kind: AppKind,
        name: &'static str,
        twice: bool,
        cx: &mut Context<Self>,
    ) {
        if twice {
            let mode = if self.ui.ribbon == RibbonMode::Ribbon {
                RibbonMode::Tabs
            } else {
                RibbonMode::Ribbon
            };
            self.set_ribbon_mode(mode, cx);
        } else if self.ui.ribbon == RibbonMode::Tabs {
            let same = *self.ribbon.chosen(kind) == Some(name);
            self.ribbon.peek = !(self.ribbon.peek && same);
        }
        *self.ribbon.chosen(kind) = Some(name);
        cx.notify();
    }

    /// The menu at the end of the tabs: ribbon, only its tabs, or the
    /// compact toolbar.
    fn render_ribbon_options(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let ws = cx.entity().downgrade();
        let mode = self.ui.ribbon;
        icon_button("ribbon-options", Lucide::ChevronDown, false, cx)
            .tip(t("Ribbon display options"), Some("Ctrl F1"))
            .dropdown_menu(move |mut menu, _, _| {
                for (m, label) in [
                    (RibbonMode::Ribbon, tk("Show the Ribbon")),
                    (RibbonMode::Tabs, tk("Show Tabs Only")),
                    (RibbonMode::Compact, tk("Use the Compact Toolbar")),
                ] {
                    let ws = ws.clone();
                    menu = menu.item(PopupMenuItem::new(t(label)).checked(m == mode).on_click(
                        move |_, _, cx| {
                            let _ = ws.update(cx, |ws, cx| ws.set_ribbon_mode(m, cx));
                        },
                    ));
                }
                menu
            })
    }

    fn render_ribbon_body(
        &self,
        view: DocView,
        tab: &TabDef,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let tok = tokens(cx);
        let measure = Measure {
            window,
            font: gpui_kit::font(cx.theme().font_family.clone()),
        };
        let widths: Vec<_> = tab
            .groups
            .iter()
            .map(|g| (measure.group(g), measure.folded(g), g.keep))
            .collect();
        let fold = folds(&widths, width - 2. * f32::from(SPACE_2));
        let draw = Draw {
            ws: cx.entity().downgrade(),
            kind: view.kind(),
            view,
        };
        let mut row = h_flex()
            .id("ribbon-body")
            .flex_none()
            .w_full()
            .h(RIBBON_BODY_HEIGHT)
            .px(SPACE_2)
            .bg(tok.chrome)
            .border_b_1()
            .border_color(tok.border)
            .text_color(tok.fg)
            .overflow_x_scroll();
        for (g, folded) in tab.groups.iter().zip(fold) {
            row = row.child(draw.group(tab.name, g, folded, cx));
        }
        row
    }

    /// Once, for people who knew the toolbar the ribbon replaced.
    pub(super) fn render_ribbon_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.ui.ribbon_notice_done || self.ribbon_height().is_none() {
            return None;
        }
        let tok = tokens(cx);
        Some(
            h_flex()
                .flex_none()
                .w_full()
                .px(SPACE_6)
                .py(SPACE_2)
                .gap(SPACE_4)
                .bg(tok.accent_soft)
                .border_b_1()
                .border_color(tok.border)
                .text_size(FONT_SMALL)
                .child(div().flex_1().min_w_0().child(t(
                    "Kantor now has a ribbon, with every command in a tab and labelled. You can go back to the compact toolbar at any time with the arrow at the end of the tabs.",
                )))
                .child(
                    Button::new("ribbon-notice-compact")
                        .ghost()
                        .small()
                        .flex_none()
                        .label(t("Use the Compact Toolbar"))
                        .on_click(cx.listener(|ws, _, _, cx| {
                            ws.set_ribbon_mode(RibbonMode::Compact, cx)
                        })),
                )
                .child(
                    Button::new("ribbon-notice-keep")
                        .primary()
                        .small()
                        .flex_none()
                        .label(t("Keep the Ribbon"))
                        .on_click(cx.listener(|ws, _, _, cx| {
                            ws.ui.ribbon_notice_done = true;
                            ws.persist(cx);
                            cx.notify();
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kantor_ui::i18n::indonesian;

    fn acts(items: &[Item], out: &mut Vec<Act>, names: &mut Vec<&'static str>) {
        for item in items {
            match item {
                Item::Btn(b) => {
                    names.push(b.label);
                    out.push(b.act.clone());
                }
                Item::Combo { label, act, .. } | Item::App { label, act, .. } => {
                    names.push(label);
                    out.push(act.clone());
                }
                Item::Styles => out.extend(STYLES.iter().map(|s| Act::Cmd(s.command))),
                Item::Sep => {}
            }
        }
    }

    /// Every button names a command that exists and belongs to its app, and
    /// has a name in Indonesian.
    #[std::prelude::v1::test]
    fn buttons_run_commands_of_their_app() {
        for kind in [AppKind::Docs, AppKind::Sheets, AppKind::Slides] {
            for tab in all_tabs(kind, true).unwrap() {
                let (mut found, mut names) = (Vec::new(), vec![tab.name]);
                for g in &tab.groups {
                    names.push(g.name);
                    match &g.body {
                        Body::Flow(v) => acts(v, &mut found, &mut names),
                        Body::Rows(a, b) => {
                            acts(a, &mut found, &mut names);
                            acts(b, &mut found, &mut names);
                        }
                    }
                }
                for name in names {
                    assert!(indonesian(name).is_some(), "{name:?} has no Indonesian");
                }
                for act in found {
                    let titles: Vec<&str> = match act {
                        Act::Cmd(t) => vec![t],
                        Act::Menu(entries) => entries
                            .iter()
                            .filter_map(|e| match e {
                                Entry::Cmd(t) | Entry::Named(_, t) => Some(*t),
                                Entry::Sep => None,
                            })
                            .collect(),
                        _ => vec![],
                    };
                    for title in titles {
                        assert!(
                            command(title, kind).is_some(),
                            "{kind:?} ▸ {}: no command {title:?}",
                            tab.name
                        );
                    }
                }
            }
        }
    }

    #[std::prelude::v1::test]
    fn commands_with_the_same_title_go_to_their_app() {
        let detail = |k| command("Page Setup…", k).unwrap().detail;
        assert!(detail(AppKind::Sheets).starts_with("Sheets"));
        assert!(detail(AppKind::Docs).starts_with("Docs"));
        assert!(command("Page Setup…", AppKind::Slides).is_none());
        // Docs and Sheets share one Align Left; Slides has its own.
        assert_eq!(
            command("Align Left", AppKind::Slides).unwrap().detail,
            "Slides"
        );
        assert_eq!(
            command("Align Left", AppKind::Docs).unwrap().detail,
            "Selection or paragraphs"
        );
    }

    #[std::prelude::v1::test]
    fn groups_fold_least_used_first() {
        // (open, folded, keep)
        let w = [
            (200., 60., 3),
            (150., 60., 1),
            (150., 60., 1),
            (50., 60., 0),
        ];
        assert_eq!(folds(&w, 550.), [false; 4]);
        assert_eq!(folds(&w, 500.), [false, false, true, false]);
        assert_eq!(folds(&w, 400.), [false, true, true, false]);
        assert_eq!(folds(&w, 100.), [true, true, true, false]);
        // The narrow one opens again once the wide one had to fold.
        let w = [(100., 50., 1), (300., 50., 2)];
        assert_eq!(folds(&w, 200.), [false, true]);
    }

    #[std::prelude::v1::test]
    fn labels_break_evenly() {
        let two = |s| {
            let (a, b) = two_lines(s);
            format!("{a}|{b}")
        };
        assert_eq!(two("Paste"), "Paste|");
        assert_eq!(two("Version History"), "Version|History");
        assert_eq!(two("Add Page Numbers"), "Add Page|Numbers");
        assert_eq!(two("Uncategorised"), "Uncategorised|");
    }

    #[std::prelude::v1::test]
    fn small_buttons_stack_by_three() {
        let s = || small(Lucide::Copy, "Copy", "Copy");
        let b = || big(Lucide::Copy, "Copy", "Copy");
        let items = [b(), s(), s(), s(), s(), b(), s()];
        let lens: Vec<usize> = columns(&items).iter().map(Vec::len).collect();
        assert_eq!(lens, [1, 3, 1, 1, 1]);
    }
}
