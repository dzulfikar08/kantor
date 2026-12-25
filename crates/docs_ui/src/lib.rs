//! Kantor Docs UI: a paged `.docx` editor view.
//!
//! The model is [`docs_engine::Document`]; layout is [`docs_layout`] (parley,
//! no GPUI); this crate paints the laid-out glyphs with
//! `Window::paint_glyph` through the [`font_bridge`] and handles input
//! (ADR 0001). Pages sit on a "desk" with a gap and shadow, scroll
//! vertically (and horizontally when zoomed wider than the pane), and only
//! the visible pages are painted.
//!
//! Layouts are cached per paragraph, keyed by a hash of everything that
//! affects shaping, so an edit reshapes only the paragraphs it touched and
//! then re-paginates (~50 µs per paragraph edit in the spike's numbers).
//! Changing the pane size doesn't re-lay out at all: pages have a fixed
//! width and are just re-centred.
//!
//! Text input, including IME composition (fcitx5), goes through GPUI's
//! [`EntityInputHandler`] (see [`input`]); everything else is an action in
//! the [`KEY_CONTEXT`] key context.

extern crate gpui_kit as gpui;

mod agent;
mod ai;
mod cite_menu;
mod code_inline;
mod columns_menu;
mod equation;
mod field_menu;
mod fields;
mod find;
mod floats;
pub mod font_bridge;
mod hf_menu;
mod input;
mod mailings;
mod mailings_address;
mod note_menu;
mod page_menu;
mod part;
mod perf;
mod pictures;
mod review;
mod ruler;
mod spell;
mod tab_menu;
mod table_menu;
mod text_menu;
mod thesis;
mod toolbar;
pub mod turned_text;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use docs_engine::{
    Align, Document, ListKind, OBJECT, Object, Position, RunProps, Selection, TableEdit, Toggle,
};
use docs_layout::{Engine, ObjectKind, PageSetup, PagedDocument, PlacedObject, RunSource};
use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{self, t, tf, tk};
use kantor_ui::tokens::Elevation;
use kantor_ui::{Tokens, metrics::*, tokens};

pub use docs_engine::{MarginPreset, Orientation, PageGeometry, PaperSize};
pub use equation::{EquationDialog, EquationEvent};
pub use font_bridge::FontBridge;
pub use mailings::{DocsEvent, Finish as MergeFinish};
pub use ruler::{ruler_visible, set_ruler_visible, toggle_ruler};
pub use thesis::DefenseRequest;

pub use docs_engine::CharLook;
pub use docs_engine::Toggle as DocsToggle;

/// Key context of the document view.
pub const KEY_CONTEXT: &str = "DocsEditor";

/// Key context of the Docs popovers and bars with text boxes.
pub(crate) const POPOVER_CONTEXT: &str = "DocsPopover";

actions!(
    docs,
    [
        MoveLeft,
        MoveRight,
        MoveUp,
        MoveDown,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        MoveWordLeft,
        MoveWordRight,
        SelectWordLeft,
        SelectWordRight,
        MoveLineStart,
        MoveLineEnd,
        SelectLineStart,
        SelectLineEnd,
        MoveDocStart,
        MoveDocEnd,
        SelectDocStart,
        SelectDocEnd,
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
        SelectAll,
        Collapse,
        Backspace,
        Delete,
        DeleteWordBack,
        DeleteWordForward,
        Newline,
        LineBreak,
        Tab,
        BackTab,
        ToggleBullets,
        ToggleNumbered,
        IndentList,
        OutdentList,
        InsertTable,
        InsertImage,
        InsertRowAbove,
        InsertRowBelow,
        InsertColumnLeft,
        InsertColumnRight,
        DeleteRow,
        DeleteColumn,
        DeleteTable,
        Copy,
        Cut,
        Paste,
        ToggleBold,
        ToggleItalic,
        ToggleUnderline,
        LargerFont,
        SmallerFont,
        ClearFormatting,
        FormatPainter,
        StyleNormal,
        StyleHeading1,
        StyleHeading2,
        StyleHeading3,
        AlignLeft,
        AlignCenter,
        AlignRight,
        AlignJustify,
        Undo,
        Redo,
        Save,
        SaveAs,
        ExportPdf,
        NewComment,
        ToggleTrackChanges,
        InsertFootnote,
        InsertEndnote,
        UpdateFields,
        UpdateTable,
        ToggleFieldCodes,
        ToggleFieldCode,
        InsertFieldChars,
        InsertColumnBreak,
        InsertEquation,
        PopoverKey,
        ZoomIn,
        ZoomOut,
        ZoomReset,
    ]
);

/// Register Docs key bindings. Both Ctrl and Super work (Mac-style Cmd = Super).
pub fn init(cx: &mut App) {
    ruler::init(cx);
    kantor_ui::spelling::init(cx);
    kantor_ui::find_bar::bind_app_keys(KEY_CONTEXT, cx);
    cx.bind_keys(key_bindings());
}

/// The Docs view's key bindings.
fn key_bindings() -> Vec<KeyBinding> {
    let c = Some(KEY_CONTEXT);
    let mut keys = vec![
        KeyBinding::new("left", MoveLeft, c),
        KeyBinding::new("right", MoveRight, c),
        KeyBinding::new("up", MoveUp, c),
        KeyBinding::new("down", MoveDown, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new(kantor_ui::keys::primary("ctrl-left"), MoveWordLeft, c),
        KeyBinding::new(kantor_ui::keys::primary("ctrl-right"), MoveWordRight, c),
        KeyBinding::new(
            kantor_ui::keys::primary("ctrl-shift-left"),
            SelectWordLeft,
            c,
        ),
        KeyBinding::new(
            kantor_ui::keys::primary("ctrl-shift-right"),
            SelectWordRight,
            c,
        ),
        KeyBinding::new("home", MoveLineStart, c),
        KeyBinding::new("end", MoveLineEnd, c),
        KeyBinding::new("shift-home", SelectLineStart, c),
        KeyBinding::new("shift-end", SelectLineEnd, c),
        KeyBinding::new(kantor_ui::keys::primary("ctrl-home"), MoveDocStart, c),
        KeyBinding::new(kantor_ui::keys::primary("ctrl-end"), MoveDocEnd, c),
        KeyBinding::new(
            kantor_ui::keys::primary("ctrl-shift-home"),
            SelectDocStart,
            c,
        ),
        KeyBinding::new(kantor_ui::keys::primary("ctrl-shift-end"), SelectDocEnd, c),
        KeyBinding::new("pageup", PageUp, c),
        KeyBinding::new("pagedown", PageDown, c),
        KeyBinding::new("shift-pageup", SelectPageUp, c),
        KeyBinding::new("shift-pagedown", SelectPageDown, c),
        KeyBinding::new("escape", Collapse, c),
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new(
            kantor_ui::keys::primary("ctrl-backspace"),
            DeleteWordBack,
            c,
        ),
        KeyBinding::new(
            kantor_ui::keys::primary("ctrl-delete"),
            DeleteWordForward,
            c,
        ),
        KeyBinding::new("enter", Newline, c),
        KeyBinding::new("shift-enter", LineBreak, c),
        KeyBinding::new("tab", Tab, c),
        KeyBinding::new("shift-tab", BackTab, c),
        // (Ctrl on macOS too, as in Word: Cmd+Space is Spotlight's.)
        KeyBinding::new("ctrl-space", ClearFormatting, c),
        KeyBinding::new("f9", UpdateFields, c),
        // Keys a popover's text box doesn't use stay out of the page (an
        // Enter there would also split the paragraph).
        KeyBinding::new("enter", PopoverKey, Some(POPOVER_CONTEXT)),
        KeyBinding::new("tab", PopoverKey, Some(POPOVER_CONTEXT)),
        KeyBinding::new("shift-tab", PopoverKey, Some(POPOVER_CONTEXT)),
        KeyBinding::new("alt-f9", ToggleFieldCodes, c),
        KeyBinding::new("shift-f9", ToggleFieldCode, c),
        // Word's Insert ▸ Equation.
        KeyBinding::new("alt-=", InsertEquation, c),
        KeyBinding::new(kantor_ui::keys::primary("ctrl-f9"), InsertFieldChars, c),
        KeyBinding::new(
            kantor_ui::keys::primary("ctrl-shift-enter"),
            InsertColumnBreak,
            c,
        ),
    ];
    // Shortcuts with the primary modifier: Ctrl, and Super as Mac-style Cmd.
    macro_rules! primary {
        ($($key:literal => $action:expr),* $(,)?) => {
            $(keys.extend(kantor_ui::keys::primary_pair(concat!("ctrl-", $key), $action, c));)*
        };
    }
    primary!(
        "a" => SelectAll,
        "c" => Copy,
        "x" => Cut,
        "v" => Paste,
        "b" => ToggleBold,
        "i" => ToggleItalic,
        "u" => ToggleUnderline,
        // Both spellings of the shifted keys.
        "shift-." => LargerFont,
        "shift->" => LargerFont,
        ">" => LargerFont,
        "shift-," => SmallerFont,
        "shift-<" => SmallerFont,
        "<" => SmallerFont,
        "shift-c" => FormatPainter,
        "alt-0" => StyleNormal,
        "alt-1" => StyleHeading1,
        "alt-2" => StyleHeading2,
        "alt-3" => StyleHeading3,
        "l" => AlignLeft,
        "e" => AlignCenter,
        "r" => AlignRight,
        "j" => AlignJustify,
        "z" => Undo,
        "shift-z" => Redo,
        "y" => Redo,
        "s" => Save,
        "alt-m" => NewComment,
        "shift-e" => ToggleTrackChanges,
        "alt-f" => InsertFootnote,
        "alt-d" => InsertEndnote,
        "shift-s" => SaveAs,
        "=" => ZoomIn,
        "+" => ZoomIn,
        "shift-=" => ZoomIn,
        "-" => ZoomOut,
        "0" => ZoomReset,
        // Word's list shortcuts are Ctrl+Shift+L-ish per locale; Kantor uses
        // Ctrl+Shift+7 / 8 (Google Docs). Both spellings of the shifted key.
        "shift-7" => ToggleNumbered,
        "&" => ToggleNumbered,
        "shift-8" => ToggleBullets,
        "*" => ToggleBullets,
    );
    keys.extend(text_menu::key_bindings());
    keys
}

/// The parley engine and the font bridge, shared by every Docs view.
/// Created the first time a Docs view opens, so Sheets-only sessions don't
/// pay for the system font scan (ADR 0001, consequences).
struct Shared {
    engine: Rc<RefCell<Engine>>,
    bridge: Rc<RefCell<FontBridge>>,
}

impl Global for Shared {}

fn shared(cx: &mut App) -> (Rc<RefCell<Engine>>, Rc<RefCell<FontBridge>>) {
    if !cx.has_global::<Shared>() {
        cx.set_global(Shared {
            engine: Rc::new(RefCell::new(Engine::new())),
            bridge: Rc::new(RefCell::new(FontBridge::default())),
        });
    }
    let s = cx.global::<Shared>();
    (s.engine.clone(), s.bridge.clone())
}

/// The parley engine and font bridge shared by every Docs view, for other
/// views that lay out text the same way (Slides text boxes).
pub fn shared_text(cx: &mut App) -> (Rc<RefCell<Engine>>, Rc<RefCell<FontBridge>>) {
    shared(cx)
}

/// Document facts, for the inspector.
pub struct DocInfo {
    pub name: String,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub pages: usize,
    pub words: usize,
    pub chars: usize,
    pub paragraphs: usize,
    /// Style of the paragraph at the caret (display name).
    pub style: String,
    /// Font and size at the caret, e.g. `Calibri 11 pt`.
    pub font: String,
    pub unsupported: Vec<String>,
    /// Content kept on save but only shown as placeholders.
    pub preserved: Vec<String>,
}

/// The laid-out document plus the source text of each paragraph (font
/// bridge samples), each page's header and footer, and where pages sit.
struct Laid {
    paged: PagedDocument,
    texts: Arc<Vec<String>>,
    furniture: Vec<Vec<docs_pdf::Placed>>,
    /// Per page: its floating objects (back to front).
    floats: Vec<Vec<docs_pdf::FloatItem>>,
    /// Layout paragraphs when some text is struck through or highlighted
    /// (else empty).
    strikes: Arc<Vec<docs_layout::Paragraph>>,
    boxes: Rc<PageBoxes>,
    /// Where the header, footer or note being edited is drawn (`None`:
    /// the body is edited). See [`part`].
    part: Option<Vec<part::Piece>>,
}

impl Laid {
    fn empty() -> Self {
        Self {
            paged: PagedDocument::paginate(&[], Vec::new(), PageSetup::a4()),
            texts: Arc::default(),
            furniture: Vec::new(),
            floats: Vec::new(),
            strikes: Arc::default(),
            boxes: Rc::default(),
            part: None,
        }
    }
}

/// Page sizes and their stacking: page `i`'s top is `tops[i]` in document
/// space (unzoomed page px); pages are centred on the widest one.
#[derive(Debug, Default)]
struct PageBoxes {
    tops: Vec<f32>,
    sizes: Vec<(f32, f32)>,
    max_w: f32,
}

impl PageBoxes {
    fn new(sizes: Vec<(f32, f32)>) -> Self {
        let mut tops = Vec::with_capacity(sizes.len());
        let mut y = PAGE_GAP;
        for &(_, h) in &sizes {
            tops.push(y);
            y += h + PAGE_GAP;
        }
        let max_w = sizes.iter().map(|s| s.0).fold(0.0, f32::max);
        Self { tops, sizes, max_w }
    }

    #[cfg(test)]
    fn of(paged: &PagedDocument) -> Self {
        Self::with_estimate(paged, None)
    }

    /// [`Self::of`], with room for `estimate` pages in all (pages not laid
    /// out yet: the last one's size) while a long document is laid out.
    fn with_estimate(paged: &PagedDocument, estimate: Option<usize>) -> Self {
        let mut sizes: Vec<(f32, f32)> = (0..paged.pages.len())
            .map(|i| {
                let s = paged.page_setup(i);
                (s.width, s.height)
            })
            .collect();
        if let (Some(n), Some(&last)) = (estimate, sizes.last()) {
            sizes.resize(n.max(sizes.len()), last);
        }
        Self::new(sizes)
    }
}

/// Where pages sit in the view. Document space is unzoomed page px.
#[derive(Clone, Debug)]
struct Geometry {
    origin: Point<Pixels>,
    size: Size<Pixels>,
    zoom: f32,
    scroll: Point<f32>,
    boxes: Rc<PageBoxes>,
    /// Width kept free right of the pages for comment cards (document px).
    markup: f32,
}

impl Geometry {
    fn view_w(&self) -> f32 {
        f32::from(self.size.width) / self.zoom
    }

    fn view_h(&self) -> f32 {
        f32::from(self.size.height) / self.zoom
    }

    fn page_size(&self, page: usize) -> (f32, f32) {
        self.boxes
            .sizes
            .get(page)
            .copied()
            .unwrap_or((self.boxes.max_w, 0.0))
    }

    /// Left edge of a page in document space (pages centred when they
    /// fit, else on the widest page).
    fn page_x(&self, page: usize) -> f32 {
        let w = self.page_size(page).0;
        if self.view_w() >= self.content_w() {
            (self.view_w() - self.markup - w) / 2.0
        } else {
            PAGE_GAP + (self.boxes.max_w - w) / 2.0
        }
    }

    fn page_top(&self, page: usize) -> f32 {
        match self.boxes.tops.get(page) {
            Some(t) => *t,
            None => self.content_h(),
        }
    }

    fn content_w(&self) -> f32 {
        self.boxes.max_w + 2.0 * PAGE_GAP + self.markup
    }

    fn content_h(&self) -> f32 {
        match (self.boxes.tops.last(), self.boxes.sizes.last()) {
            (Some(t), Some(s)) => t + s.1 + PAGE_GAP,
            _ => PAGE_GAP,
        }
    }

    fn page_to_screen(&self, page: usize, x: f32, y: f32) -> Point<Pixels> {
        point(
            self.origin.x + px((self.page_x(page) + x - self.scroll.x) * self.zoom),
            self.origin.y + px((self.page_top(page) + y - self.scroll.y) * self.zoom),
        )
    }

    /// The page at document y (points in a gap go to the nearest page).
    fn page_at(&self, y: f32) -> usize {
        let tops = &self.boxes.tops;
        if tops.is_empty() {
            return 0;
        }
        // The first page whose bottom (plus half the gap) is below y.
        let i = tops.partition_point(|&t| t - PAGE_GAP / 2.0 <= y);
        i.saturating_sub(1).min(tops.len() - 1)
    }

    /// A window point to `(page, x, y)` in page coordinates.
    fn screen_to_page(&self, p: Point<Pixels>, pages: usize) -> (usize, f32, f32) {
        let doc_x = f32::from(p.x - self.origin.x) / self.zoom + self.scroll.x;
        let y = f32::from(p.y - self.origin.y) / self.zoom + self.scroll.y;
        let page = self.page_at(y).min(pages.saturating_sub(1));
        let x = doc_x - self.page_x(page);
        let py = (y - self.page_top(page)).clamp(0.0, self.page_size(page).1);
        (page, x, py)
    }

    /// Pages that intersect the view.
    fn visible_pages(&self, pages: usize) -> Range<usize> {
        let n = pages.min(self.boxes.tops.len());
        if n == 0 {
            return 0..0;
        }
        let first = self.page_at(self.scroll.y);
        let last = self.page_at(self.scroll.y + self.view_h()) + 1;
        first.min(n)..last.min(n)
    }
}

/// A Docs document view.
pub struct DocsView {
    doc: Document,
    /// A restored recovery copy's original: Save asks before overwriting it
    /// if it changed on disk.
    disk_guard: Option<kantor_ui::disk_guard::DiskGuard>,
    /// Name shown while the document has no file (`Untitled 2.docx`), given
    /// by the shell so new documents are numbered across the session.
    untitled_name: Option<String>,
    sel: Selection,
    /// Remembered x (page coordinates) for repeated Up/Down.
    goal_x: Option<f32>,
    /// Formatting for the next typed text after Ctrl+B etc. with no selection.
    typing_props: Option<RunProps>,
    /// IME composition: byte range in the caret's paragraph.
    marked: Option<Range<usize>>,
    laid: Rc<Laid>,
    cache: docs_pdf::LayoutCache,
    /// Decoded-on-demand pictures by relationship id.
    images: HashMap<String, Arc<gpui_kit::Image>>,
    /// The body's PNG and JPEG pictures, decoded in the background at the
    /// size they're shown (see [`pictures`]).
    pictures: pictures::Pictures,
    /// Turned floating pictures, by [`floats::picture_key`].
    turned_images: HashMap<String, Arc<RenderImage>>,
    /// Turned text boxes' text (see [`floats::TurnedCache`]).
    turned_texts: floats::TurnedCache,
    /// The insert-table grid: where it opened (window coordinates) and the
    /// size under the pointer.
    table_picker: Option<(Point<Pixels>, (usize, usize))>,
    /// The Page popover, and when it was last closed by a click outside
    /// (so that click on the toolbar control doesn't reopen it).
    page_menu: Option<page_menu::PageMenu>,
    page_menu_closed: Option<std::time::Instant>,
    /// The Columns popover, and when it was last closed by a click outside.
    columns_menu: Option<columns_menu::ColumnsMenu>,
    columns_menu_closed: Option<std::time::Instant>,
    /// The Header & Footer bar's fields (while one is edited).
    hf_menu: Option<hf_menu::HfMenu>,
    /// A comment being written or edited in its card.
    comment_edit: Option<review::CommentEdit>,
    /// The markup column with comment cards.
    comments_visible: bool,
    /// A margin, indent or tab stop being dragged on the ruler.
    ruler_drag: Option<ruler::Drag>,
    /// The kind of tab stop a click on the ruler sets (the selector at
    /// the ruler's left).
    ruler_tab: docs_engine::TabKind,
    /// The Tabs popover.
    tab_menu: Option<tab_menu::TabMenu>,
    /// The Table Properties / Split Cells popover.
    table_menu: Option<table_menu::TableMenu>,
    split_menu: Option<table_menu::SplitMenu>,
    /// The font, size, text colour or highlight popover, and which was last
    /// closed by a click outside, when.
    text_menu: Option<text_menu::TextMenu>,
    text_menu_closed: Option<(text_menu::TextMenuKind, std::time::Instant)>,
    /// Format Painter: what the next selection gets.
    brush: Option<docs_engine::PaintFormat>,
    /// The last [`DocsView::char_look`] and what it was of.
    look_memo: RefCell<Option<text_menu::LookMemo>>,
    /// The caret in a field's code shown in the text.
    code_inline: Option<code_inline::InlineCode>,
    engine: Rc<RefCell<Engine>>,
    bridge: Rc<RefCell<FontBridge>>,
    zoom: f32,
    /// Scroll offset in document space.
    scroll: Point<f32>,
    /// Canvas bounds from the last paint.
    viewport: Rc<Cell<Bounds<Pixels>>>,
    /// Scroll the caret into view on the next paint (set by keyboard edits;
    /// needs the viewport size, known after layout).
    reveal_caret: Rc<Cell<bool>>,
    dragging: bool,
    /// The equation under the mouse, `(paragraph, byte index)`: its frame
    /// shows (as in Word, equations have no frame otherwise).
    math_hover: Option<(usize, usize)>,
    focus: FocusHandle,
    status: SharedString,
    /// Find & Replace: the bar, its matches and the current one.
    find: Entity<kantor_ui::find_bar::FindBar>,
    found: find::Found,
    found_current: Option<usize>,
    /// A search going on in the background (long documents), and where to
    /// go once it's done.
    find_task: Option<Task<()>>,
    find_go: Option<(Position, bool)>,
    _find_sub: Subscription,
    /// Spell checking as you type.
    spell: spell::SpellState,
    /// The selected floating object, one being dragged, a text box being
    /// edited, and the colours shapes resolve against.
    float_sel: Option<floats::FloatSel>,
    float_drag: Option<floats::FloatDrag>,
    text_box_edit: Option<floats::TextBoxEdit>,
    painter: Rc<docs_pdf::floats::Painter>,
    /// A header, footer or note being edited on the page.
    part: Option<part::PartSession>,
    /// The field code, Insert Field, Bookmark or Cross-reference popover.
    field_menu: Option<field_menu::FieldMenu>,
    /// The Insert Citation or Citation Style popover.
    cite_menu: Option<cite_menu::CiteMenu>,
    /// The Insert Equation popover.
    equation: Option<equation::DocsEquation>,
    /// The Check Thesis Format panel, and the thesis format dialogs.
    thesis_panel: Option<thesis::Panel>,
    thesis_dialog: Option<thesis::Dialog>,
    /// The Mailings bar (mail merge), when shown.
    mailings: Option<mailings::Mailings>,
    /// `KANTOR_PERF` timings (see [`perf`]).
    perf: Option<Rc<perf::Perf>>,
    /// The body's tracked changes and comment anchors (see
    /// [`review::ReviewMemo`]).
    review_memo: RefCell<review::ReviewMemo>,
    /// A long document's layout being made in the background (see
    /// [`DocsView::first_layout`]); meanwhile only its start is laid out.
    bg_layout: Option<Task<()>>,
    /// A save being written in the background (see [`DocsView::save_with`]).
    saving: Option<Task<()>>,
    /// The document (instance, revision) `laid`'s paragraph texts are of.
    texts_at: Option<(u64, u64)>,
    /// While the background layout runs: how many paragraphs the first
    /// pages are laid out from (more when scrolled further).
    prefix_paras: usize,
    /// The main document's words and characters (see [`DocsView::counts`]).
    counts: Cell<Option<Counts>>,
}

/// A document's words and characters, and the revision, instance and
/// length they were counted at.
type Counts = ((u64, u64, usize), usize, usize);

/// Documents with at least this many paragraphs are laid out in the
/// background on opening, their first pages shown at once.
const BACKGROUND_PARAS: usize = 2500;
/// About how many paragraphs those first pages are laid out from.
const PREFIX_PARAS: usize = 400;

impl DocsView {
    pub fn new(path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let perf = perf::Perf::new();
        // A protected file's password, checked by the workspace before this
        // tab opened (kantor_ui::office_password).
        let open = |p: &std::path::Path| {
            Document::open_with_password(p, kantor_ui::office_password::take(p).as_deref())
        };
        let (doc, status) = match path.as_deref().map(open) {
            Some(Ok(doc)) => {
                let s = opened_status(&doc);
                (doc, s)
            }
            Some(Err(err)) => {
                log::error!("{err:#}");
                (Document::new(), format!("{err:#}"))
            }
            None => (Document::new(), String::new()),
        };
        if let Some(p) = &perf {
            p.opened("read");
        }
        Self::with_document(doc, status, perf, window, cx)
    }

    /// A pane showing a document restored from a recovery copy (see
    /// `kantor_core::recovery`), unsaved.
    pub fn new_recovered(doc: Document, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let status = tf("Restored unsaved changes to {}", &[&doc.title()]);
        Self::with_document(doc, status, perf::Perf::new(), window, cx)
    }

    fn with_document(
        mut doc: Document,
        status: String,
        perf: Option<Rc<perf::Perf>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        doc.set_author(&kantor_core::settings::Settings::load().author_name());
        let (engine, bridge) = shared(cx);
        let focus = cx.focus_handle();
        let painter = Rc::new(docs_pdf::floats::Painter::new(&doc));
        let (find, find_sub) = find::new_bar(window, cx);
        let mut this = Self {
            doc,
            disk_guard: None,
            untitled_name: None,
            sel: Selection::default(),
            goal_x: None,
            typing_props: None,
            marked: None,
            laid: Rc::new(Laid::empty()),
            cache: docs_pdf::LayoutCache::default(),
            images: HashMap::new(),
            pictures: pictures::Pictures::default(),
            turned_images: HashMap::new(),
            turned_texts: HashMap::new(),
            table_picker: None,
            page_menu: None,
            page_menu_closed: None,
            columns_menu: None,
            columns_menu_closed: None,
            hf_menu: None,
            comment_edit: None,
            comments_visible: true,
            ruler_drag: None,
            ruler_tab: docs_engine::TabKind::Left,
            tab_menu: None,
            table_menu: None,
            split_menu: None,
            text_menu: None,
            text_menu_closed: None,
            brush: None,
            look_memo: RefCell::default(),
            code_inline: None,
            engine,
            bridge,
            zoom: 1.0,
            scroll: point(0., 0.),
            viewport: Rc::default(),
            reveal_caret: Rc::default(),
            dragging: false,
            math_hover: None,
            focus,
            status: status.into(),
            find,
            found: Rc::default(),
            found_current: None,
            find_task: None,
            find_go: None,
            _find_sub: find_sub,
            spell: spell::SpellState::default(),
            float_sel: None,
            float_drag: None,
            text_box_edit: None,
            painter,
            part: None,
            field_menu: None,
            cite_menu: None,
            equation: None,
            thesis_panel: None,
            thesis_dialog: None,
            mailings: None,
            perf,
            review_memo: RefCell::default(),
            bg_layout: None,
            saving: None,
            texts_at: None,
            prefix_paras: PREFIX_PARAS,
            counts: Cell::default(),
        };
        this.first_layout(cx);
        this.refresh_spelling(cx);
        this
    }

    // ── layout ─────────────────────────────────────────────────────────────

    /// The first layout of a document just opened. A long one shows its
    /// first pages at once ([`docs_pdf::LayoutCache::relayout_prefix`])
    /// and is laid out whole in the background, its paragraphs shaped on
    /// several threads; the page count is final when that's done
    /// ([`Self::install_background`]).
    fn first_layout(&mut self, cx: &mut Context<Self>) {
        if self.doc.len() < BACKGROUND_PARAS
            || std::env::var_os("KANTOR_DOCS_SYNC_LAYOUT").is_some()
        {
            self.relayout();
            if let Some(p) = &self.perf {
                p.opened("layout");
                p.pages_final(self.laid.paged.pages.len());
            }
            return;
        }
        let doc = self.doc.clone();
        let fonts = {
            let mut engine = self.engine.borrow_mut();
            engine.fonts.source_cache.make_shared();
            engine.fonts.clone()
        };
        let task = cx.background_spawn(async move {
            let _t = docs_layout::perf::span("docs background layout");
            docs_pdf::cache::lay_out_parallel(&doc, &fonts)
        });
        self.bg_layout = Some(cx.spawn(async move |this, cx| {
            let bg = task.await;
            let _ = this.update(cx, |this, cx| this.install_background(bg, cx));
        }));
        // Meanwhile: the first pages.
        self.relayout();
        if let Some(p) = &self.perf {
            p.opened("layout (first pages)");
        }
    }

    /// While the background layout runs: when the view shows pages past
    /// those laid out, lay the start of the document out further (to
    /// about half of it; further on the whole layout is moments away, the
    /// pages show their outline meanwhile).
    fn lay_out_pages_shown(&mut self) {
        if self.bg_layout.is_none() || self.part.is_some() {
            return;
        }
        let g = self.geometry();
        let laid = self.laid.paged.pages.len();
        let shown = g.visible_pages(g.boxes.tops.len());
        if shown.end <= laid || laid == 0 {
            return;
        }
        let n = self.doc.len();
        let est = g.boxes.tops.len().max(1);
        let want = ((shown.end + 2) * n).div_ceil(est) + PREFIX_PARAS / 2;
        if want > n / 2 || want <= self.prefix_paras {
            return;
        }
        let _t = docs_layout::perf::span("docs lay out further");
        self.prefix_paras = want;
        self.relayout();
    }

    /// The background layout is done: show all of it (or, after edits
    /// made meanwhile, lay out again with its paragraph layouts).
    fn install_background(&mut self, bg: docs_pdf::cache::Background, cx: &mut Context<Self>) {
        self.bg_layout = None;
        let laid = if self.part.is_none() {
            self.cache.install(&self.doc, bg)
        } else {
            let _ = self.cache.install(&self.doc, bg);
            None
        };
        match laid {
            Some(laid) => {
                let texts = self
                    .doc
                    .paragraphs()
                    .iter()
                    .map(|p| p.text.clone())
                    .collect();
                self.texts_at = Some((self.doc.instance(), self.doc.revision()));
                self.set_laid(laid, texts);
            }
            None => self.relayout(),
        }
        if let Some(p) = &self.perf {
            p.pages_final(self.laid.paged.pages.len());
        }
        // The first pages' layout and the background's copy are gone.
        kantor_mem::release_free_memory_soon(std::time::Duration::from_secs(2));
        self.clamp_scroll();
        cx.notify();
    }

    /// Lay out the document again, reusing cached paragraph layouts.
    fn relayout(&mut self) {
        let _t = docs_layout::perf::span("docs relayout");
        let mut engine = self.engine.borrow_mut();
        // A part being edited goes back into the main document while it
        // is laid out.
        let (laid, texts) = match &mut self.part {
            Some(s) => {
                let mut pass = self.cache.pass(&mut engine);
                s.main.swap_part(&s.edit, &mut self.doc);
                let mut laid = pass.lay_out(&s.main);
                // A "Resize shape to fit text" box that grew (or shrank) as
                // it is typed in: the text around it wraps around its new
                // size now, not only when the box is left.
                if let part::PartTarget::TextBox(b) = s.target
                    && b.which.is_none()
                    && let Some((_, it)) = part::box_item(&laid.floats, b, s.page)
                {
                    let cy = (it.rect[3] * docs_engine::object::EMU_PER_PX).round() as i64;
                    if s.main.fit_text_box_live(b, cy) {
                        laid = pass.lay_out(&s.main);
                    }
                }
                s.main.swap_part(&s.edit, &mut self.doc);
                pass.finish();
                let texts = s.main.paragraphs().iter().map(|p| p.text.clone()).collect();
                (laid, texts)
            }
            None => {
                // The last layout goes back to the cache: a one-paragraph
                // edit updates it instead of laying everything out again.
                let old = std::mem::replace(&mut self.laid, Rc::new(Laid::empty()));
                let (prev, mut texts) = match Rc::try_unwrap(old) {
                    Ok(l) => (
                        Some(docs_pdf::Layout {
                            paged: l.paged,
                            furniture: l.furniture,
                            floats: l.floats,
                            strikes: l.strikes,
                        }),
                        // (A copy when a search in the background has it.)
                        Arc::try_unwrap(l.texts).unwrap_or_else(|t| t.as_ref().clone()),
                    ),
                    Err(_) => (None, Vec::new()),
                };
                let laid = if self.bg_layout.is_some() {
                    // The whole document is being laid out in the
                    // background: its start (to past the caret and the
                    // pages scrolled to) for now.
                    let limit = PREFIX_PARAS
                        .max(self.sel.head.para + PREFIX_PARAS / 2)
                        .max(self.prefix_paras);
                    self.cache.relayout_prefix(&self.doc, &mut engine, limit)
                } else {
                    self.cache.relayout(&self.doc, &mut engine, prev)
                };
                // The texts were of the document as last laid out: one edit
                // since changes only the paragraphs it made.
                let doc = &self.doc;
                let edit = doc.last_splice().filter(|sp| {
                    self.texts_at == Some((doc.instance(), sp.revision.wrapping_sub(1)))
                        && texts.len() + sp.inserted == doc.len() + sp.removed
                        && sp.start + sp.removed <= texts.len()
                });
                match (self.cache.outcome, edit) {
                    (docs_pdf::cache::Outcome::Quick { para }, _) if texts.len() == doc.len() => {
                        texts[para] = doc.paragraph(para).text.clone();
                    }
                    (_, Some(sp)) => {
                        let new = doc.paragraphs()[sp.start..sp.start + sp.inserted]
                            .iter()
                            .map(|p| p.text.clone());
                        texts.splice(sp.start..sp.start + sp.removed, new);
                    }
                    _ => {
                        let _t = docs_layout::perf::span("docs relayout texts");
                        texts = self
                            .doc
                            .paragraphs()
                            .iter()
                            .map(|p| p.text.clone())
                            .collect();
                    }
                }
                self.texts_at = Some((self.doc.instance(), self.doc.revision()));
                (laid, texts)
            }
        };
        if self.part.is_some() {
            self.texts_at = None;
        }
        drop(engine);
        self.set_laid(laid, texts);
    }

    /// Show `laid` (`texts`: the paragraphs' text, for painting).
    fn set_laid(&mut self, laid: docs_pdf::Layout, texts: Vec<String>) {
        // While the rest is laid out: the pages it should have.
        let estimate = self.bg_layout.as_ref().and(self.cache.estimate);
        let boxes = Rc::new(PageBoxes::with_estimate(&laid.paged, estimate));
        let part = self.part_pieces(&laid.furniture, &laid.floats);
        self.laid = Rc::new(Laid {
            paged: laid.paged,
            texts: Arc::new(texts),
            furniture: laid.furniture,
            floats: laid.floats,
            strikes: laid.strikes,
            boxes,
            part,
        });
    }

    fn geometry(&self) -> Geometry {
        let b = self.viewport.get();
        Geometry {
            origin: b.origin,
            size: b.size,
            zoom: self.zoom,
            scroll: self.scroll,
            boxes: self.laid.boxes.clone(),
            markup: if self.markup_visible() {
                review::MARKUP_W / self.zoom
            } else {
                0.0
            },
        }
    }

    fn clamp_scroll(&mut self) {
        let g = self.geometry();
        let max_y = (g.content_h() - g.view_h()).max(0.0);
        let max_x = (g.content_w() - g.view_w()).max(0.0);
        self.scroll.y = self.scroll.y.clamp(0.0, max_y);
        self.scroll.x = self.scroll.x.clamp(0.0, max_x);
    }

    /// Scroll so the caret is visible (with a little margin).
    fn scroll_to_caret(&mut self) {
        let g = self.geometry();
        if g.size.height <= px(0.) {
            return;
        }
        let Some(c) = self.laid.caret(self.sel.head.para, self.sel.head.offset) else {
            return;
        };
        let top = g.page_top(c.page) + c.top - PAGE_GAP;
        let bottom = g.page_top(c.page) + c.top + c.height + PAGE_GAP;
        if top < self.scroll.y {
            self.scroll.y = top;
        } else if bottom > self.scroll.y + g.view_h() {
            self.scroll.y = bottom - g.view_h();
        }
        let x = g.page_x(c.page) + c.x;
        if x < self.scroll.x + PAGE_GAP {
            self.scroll.x = x - PAGE_GAP;
        } else if x > self.scroll.x + g.view_w() - PAGE_GAP {
            self.scroll.x = x - g.view_w() + PAGE_GAP;
        }
        self.clamp_scroll();
    }

    // ── state changes ──────────────────────────────────────────────────────

    /// After an edit: new selection, re-layout, reveal the caret.
    fn edited(&mut self, sel: Selection, window: &mut Window, cx: &mut Context<Self>) {
        let was_dirty_title = self.title(cx);
        self.sel = self.doc.clamp_selection(sel);
        self.goal_x = None;
        if self.mailings.as_ref().is_some_and(|m| m.preview) {
            self.refresh_merge_view();
        }
        self.relayout();
        let t = docs_layout::perf::span("docs find after edit");
        self.refresh_find(cx);
        drop(t);
        let t = docs_layout::perf::span("docs spelling after edit");
        self.refresh_spelling(cx);
        drop(t);
        self.spell.typing = true;
        self.reveal_caret.set(true);
        self.status = SharedString::default();
        if self.title(cx) != was_dirty_title {
            let _t = docs_layout::perf::span("docs title after edit");
            self.update_title(window, cx);
        }
        cx.notify();
    }

    /// Move the caret (or the selection head when extending).
    fn move_to(&mut self, pos: Position, extend: bool, cx: &mut Context<Self>) {
        self.float_sel = None;
        let pos = self.doc.clamp(pos);
        if extend {
            self.sel.head = pos;
        } else {
            self.sel = Selection::caret(pos);
        }
        self.typing_props = None;
        self.marked = None;
        self.spell.typing = false;
        self.reveal_caret.set(true);
        cx.notify();
    }

    fn horizontal(&mut self, forward: bool, word: bool, extend: bool, cx: &mut Context<Self>) {
        self.goal_x = None;
        if !extend && !word && self.code_move(forward, cx) {
            return;
        }
        self.code_inline = None;
        if !extend && !self.sel.is_empty() && !word {
            let (start, end) = self.sel.ordered();
            self.move_to(if forward { end } else { start }, false, cx);
            return;
        }
        let head = self.sel.head;
        let pos = match (forward, word) {
            (true, false) => self.doc.next_position(head),
            (false, false) => self.doc.prev_position(head),
            (true, true) => self.doc.next_word_position(head),
            (false, true) => self.doc.prev_word_position(head),
        };
        if !extend && !word && self.sel.is_empty() && self.code_enter(head, pos, forward, cx) {
            return;
        }
        self.move_to(pos, extend, cx);
    }

    fn vertical(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) {
        let head = self.sel.head;
        let laid = &self.laid;
        let x = match self.goal_x {
            Some(x) => x,
            None => match laid.caret(head.para, head.offset) {
                Some(c) => c.x,
                None => return,
            },
        };
        let pos = match laid.vertical(head.para, head.offset, x, down) {
            Some((para, offset)) => Position::new(para, offset),
            None if down => self.doc.end(),
            None => Position::default(),
        };
        self.move_to(pos, extend, cx);
        self.goal_x = Some(x);
    }

    fn line_edge(&mut self, end: bool, extend: bool, cx: &mut Context<Self>) {
        self.goal_x = None;
        if !extend && self.code_edge(end, cx) {
            return;
        }
        let head = self.sel.head;
        let Some((range, soft)) = self.laid.line_range(head.para, head.offset) else {
            return;
        };
        let text = &self.doc.paragraph(head.para).text;
        let offset = if !end {
            range.start
        } else {
            let mut e = range.end.min(text.len());
            // A wrapped line ends after the space it broke at; a line ended
            // by a line break ends before it.
            if soft {
                e = text[..e].trim_end_matches(' ').len().max(range.start);
                // Wrapped inside a word: the end is where the next line
                // starts (and draws the caret); stop before the last char.
                if e == range.end
                    && let Some((i, _)) = text[range.start..e].char_indices().next_back()
                {
                    e = range.start + i;
                }
            } else if text[..e].ends_with(docs_engine::LINE_BREAK) {
                e -= docs_engine::LINE_BREAK.len_utf8();
            }
            e
        };
        self.move_to(Position::new(head.para, offset), extend, cx);
    }

    fn page_move(&mut self, down: bool, extend: bool, cx: &mut Context<Self>) {
        if self.laid.editing_part() {
            let pos = if down {
                self.doc.end()
            } else {
                Position::default()
            };
            self.move_to(pos, extend, cx);
            return;
        }
        let g = self.geometry();
        let head = self.sel.head;
        let paged = &self.laid.paged;
        let Some(c) = paged.caret(head.para, head.offset) else {
            return;
        };
        let dy = g.view_h() * 0.9 * if down { 1.0 } else { -1.0 };
        let y = g.page_top(c.page) + c.top + c.height / 2.0 + dy;
        let screen = point(g.origin.x, g.origin.y + px((y - g.scroll.y) * g.zoom));
        let (page, _, py) = g.screen_to_page(screen, paged.pages.len());
        if let Some((para, offset)) = paged.hit_test(page, c.x, py) {
            self.scroll.y += dy;
            self.clamp_scroll();
            self.move_to(Position::new(para, offset), extend, cx);
        }
    }

    // ── editing ────────────────────────────────────────────────────────────

    fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.float_sel = None;
        let props = self.typing_props.take();
        let sel = self.doc.insert_text(self.sel, text, props);
        self.marked = None;
        self.edited(sel, window, cx);
    }

    fn toggle(&mut self, toggle: Toggle, window: &mut Window, cx: &mut Context<Self>) {
        if self.sel.is_empty() {
            // Applies to the next typed text, like Word.
            let mut props = self
                .typing_props
                .take()
                .unwrap_or_else(|| self.doc.run_props_at(self.sel.head));
            let on = !self.is_on(toggle);
            toggle.set(&mut props, on);
            self.typing_props = Some(props);
            cx.notify();
            return;
        }
        let sel = self.sel;
        self.doc.toggle(sel, toggle);
        self.edited(sel, window, cx);
    }

    /// Whether `toggle` is on at the caret / for the whole selection
    /// (including a pending typing format).
    pub fn is_on(&self, toggle: Toggle) -> bool {
        if self.sel.is_empty()
            && let Some(props) = &self.typing_props
        {
            let p = self.doc.paragraph(self.sel.head.para);
            let r = self.doc.resolve_run(p, props);
            return match toggle {
                Toggle::Bold => r.bold,
                Toggle::Italic => r.italic,
                Toggle::Underline => r.underline,
            };
        }
        self.doc.is_on(self.sel, toggle)
    }

    /// Style id of the paragraph at the caret (`None` = default).
    pub fn current_style(&self) -> Option<String> {
        self.doc
            .paragraph(self.sel.head.para)
            .props
            .style
            .clone()
            .filter(|s| s != "Normal")
    }

    pub fn current_align(&self) -> Align {
        let p = self.doc.paragraph(self.sel.head.para);
        self.doc.resolve_para(p).align
    }

    /// The list kind of the paragraph at the caret.
    pub fn current_list(&self) -> Option<ListKind> {
        self.doc.list_kind(self.sel.head.para)
    }

    /// Whether the caret is in a table.
    /// The page showing the caret.
    pub(crate) fn caret_page(&self) -> usize {
        self.laid
            .caret(self.sel.head.para, self.sel.head.offset)
            .map_or(0, |c| c.page)
    }

    pub fn in_table(&self) -> bool {
        self.doc.cell_at(self.sel.head).is_some()
    }

    /// Bulleted or numbered list on/off for the selected paragraphs.
    pub fn toggle_list_doc(&mut self, kind: ListKind, window: &mut Window, cx: &mut Context<Self>) {
        let sel = self.sel;
        self.doc.toggle_list(sel, kind);
        self.edited(sel, window, cx);
    }

    /// Indent (`+1`) or outdent (`-1`) the selected list items.
    pub fn list_level_doc(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let sel = self.sel;
        if self.doc.change_list_level(sel, delta) {
            self.edited(sel, window, cx);
        }
    }

    /// Insert a `rows` × `cols` table at the caret.
    pub fn insert_table_doc(
        &mut self,
        rows: usize,
        cols: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.table_picker = None;
        match self.doc.insert_table(self.sel, rows, cols) {
            Some(sel) => self.edited(sel, window, cx),
            None => {
                self.status = t("Tables inside tables aren't supported yet").into();
                cx.notify();
            }
        }
    }

    /// Change the structure of the table at the caret.
    pub fn table_edit_doc(&mut self, edit: TableEdit, window: &mut Window, cx: &mut Context<Self>) {
        match self.doc.edit_table_tracked(self.sel, edit) {
            Ok((sel, untracked)) => {
                self.edited(sel, window, cx);
                if untracked {
                    self.status = t(table_menu::NOT_TRACKED).into();
                    cx.notify();
                }
            }
            Err(msg) => {
                const KNOWN: &str = tk("The caret isn't in a table");
                self.status = if msg == KNOWN {
                    t(KNOWN).into()
                } else {
                    msg.into()
                };
                cx.notify();
            }
        }
    }

    /// Ask for a PNG or JPEG and insert it at the caret.
    pub fn insert_image_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Insert picture (PNG or JPEG)").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.insert_image_file(&path, window, cx)
            });
        })
        .detach();
    }

    /// Insert the PNG or JPEG at `path` at the caret (Insert Picture, or a
    /// picture file dropped on the window).
    pub fn insert_image_file(
        &mut self,
        path: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let result = std::fs::read(path)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| self.doc.insert_image(self.sel, bytes, &name));
        match result {
            Ok(sel) => self.edited(sel, window, cx),
            Err(err) => {
                self.status = tf("Can't insert {}: {}", &[&name, &format!("{err:#}")]).into();
                cx.notify();
            }
        }
    }

    /// Tab: list level, next table cell, or a tab character.
    fn tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let sel = self.sel;
        let head = sel.head;
        let at_item_start = self.doc.list_kind(head.para).is_some()
            && (!sel.is_empty() || {
                let p = self.doc.paragraph(head.para);
                p.text[..head.offset].chars().all(|c| c == OBJECT)
            });
        if at_item_start {
            self.list_level_doc(if back { -1 } else { 1 }, window, cx);
        } else if self.in_table() {
            if let Some(s) = self.doc.next_cell(sel, !back) {
                self.edited(s, window, cx);
            }
        } else if !back {
            self.insert("\t", window, cx);
        }
    }

    pub fn toggle_doc(&mut self, toggle: Toggle, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle(toggle, window, cx);
    }

    /// Apply a paragraph style (`None` = Normal) to the selected paragraphs.
    pub fn set_style_doc(
        &mut self,
        style: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sel = self.sel;
        let style = style.filter(|s| *s != "Normal" || self.doc.styles.get("Normal").is_none());
        self.doc.set_style(sel, style);
        self.edited(sel, window, cx);
    }

    pub fn set_align_doc(&mut self, align: Align, window: &mut Window, cx: &mut Context<Self>) {
        let sel = self.sel;
        self.doc.set_align(sel, align);
        self.edited(sel, window, cx);
    }

    pub fn undo_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.doc.undo() {
            Some(sel) => self.edited(sel, window, cx),
            None => {
                self.status = t("Nothing to undo").into();
                cx.notify();
            }
        }
    }

    pub fn redo_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.doc.redo() {
            Some(sel) => self.edited(sel, window, cx),
            None => {
                self.status = t("Nothing to redo").into();
                cx.notify();
            }
        }
    }

    fn selected_text(&self) -> Option<String> {
        let (start, end) = self.sel.ordered();
        (start != end).then(|| self.doc.text_in(start, end))
    }

    pub fn copy_doc(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    pub fn cut_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            let sel = self.doc.delete_selection(self.sel);
            self.edited(sel, window, cx);
        }
    }

    /// Paste plain text (new lines start new paragraphs).
    pub fn paste_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
            self.insert(&text, window, cx);
        }
    }

    pub fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.set_zoom(self.zoom * factor, cx);
    }

    pub fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        // Keep the middle of the view where it is.
        let g = self.geometry();
        let mid = self.scroll.y + g.view_h() / 2.0;
        self.zoom = zoom;
        let g = self.geometry();
        self.scroll.y = mid - g.view_h() / 2.0;
        self.clamp_scroll();
        cx.notify();
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    // ── shell API (tabs, status bar, inspector, close prompt) ──────────────

    pub fn doc_name(&self, _: &App) -> String {
        self.name()
    }

    /// Set the name shown while the document has no file.
    pub fn set_untitled_name(&mut self, name: String, cx: &mut Context<Self>) {
        self.untitled_name = Some(name);
        cx.notify();
    }

    /// The file name, or the shell-given name while there is no file.
    fn name(&self) -> String {
        let doc = self.main_doc();
        match &self.untitled_name {
            Some(name) if doc.source_path().is_none() => name.clone(),
            _ => doc.title(),
        }
    }

    /// The file this document shows (an imported `.rtf` or `.doc` too,
    /// though Save never writes there).
    pub fn path(&self, _: &App) -> Option<PathBuf> {
        self.main_doc().source_path().map(|p| p.to_path_buf())
    }

    pub fn is_dirty(&self, _: &App) -> bool {
        self.dirty()
    }

    /// Unsaved changes (a header, footer or note being edited included).
    fn dirty(&self) -> bool {
        match &self.part {
            Some(s) => s.main.is_dirty() || s.main.part_changed(&s.edit, &self.doc),
            None => self.doc.is_dirty(),
        }
    }

    /// The document was opened with a password (and saves protected): it
    /// gets no recovery copies, which would be unprotected.
    pub fn has_password(&self, _: &App) -> bool {
        self.part
            .as_ref()
            .map_or(&self.doc, |s| &s.main)
            .password()
            .is_some()
    }

    /// The password the document was opened with (Save protects with it).
    pub fn password(&self, _: &App) -> Option<String> {
        self.part
            .as_ref()
            .map_or(&self.doc, |s| &s.main)
            .password()
            .map(str::to_owned)
    }

    /// Changes with every edit, undo and redo.
    pub fn revision(&self, _: &App) -> Option<u64> {
        Some(match &self.part {
            Some(s) => s.main.revision().wrapping_add(self.doc.revision()),
            None => self.doc.revision(),
        })
    }

    /// The document as Save would write it (for a recovery copy), what the
    /// original has that Kantor can't keep.
    pub fn recovery_bytes(&self, _: &App) -> (anyhow::Result<Vec<u8>>, Vec<String>) {
        let doc = self.whole_doc();
        (doc.to_docx_bytes(), doc.unsupported_content().to_vec())
    }

    /// [`Self::recovery_bytes`] made later, away from the UI thread: a
    /// copy of the document now, written as `.docx` by the closure (a long
    /// document takes a second or more to write).
    #[allow(clippy::type_complexity)]
    pub fn recovery_build(
        &self,
        _: &App,
    ) -> (
        Box<dyn FnOnce() -> anyhow::Result<Vec<u8>> + Send>,
        Vec<String>,
    ) {
        let t = docs_layout::perf::span("docs recovery copy of the document");
        let doc = self.whole_doc().into_owned();
        drop(t);
        let unsupported = doc.unsupported_content().to_vec();
        (
            Box::new(move || {
                let bytes = doc.to_docx_bytes();
                drop(doc);
                // The copy was big: give its memory back.
                kantor_mem::release_free_memory_soon(std::time::Duration::from_secs(1));
                bytes
            }),
            unsupported,
        )
    }

    /// Whether autosave may save it: it has a file it can be saved to
    /// as is, unchanged on disk by others.
    pub fn can_autosave(&self, _: &App) -> bool {
        let doc = self.main_doc();
        !doc.needs_save_as()
            && !doc
                .path()
                .is_some_and(|p| self.disk_guard.as_ref().is_some_and(|g| g.changed(p)))
    }

    /// Ask before Save overwrites `guard`'s file if it changed on disk.
    pub fn set_disk_guard(&mut self, guard: Option<kantor_ui::disk_guard::DiskGuard>) {
        self.disk_guard = guard;
    }

    pub fn title(&self, _: &App) -> String {
        let dirty = if self.dirty() { "• " } else { "" };
        format!("{dirty}{} — Kantor Docs", self.name())
    }

    fn update_title(&self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.title(cx);
        window.set_window_title(&title);
    }

    /// Give keyboard focus to the page.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    /// The page editor's focus (typed text there edits the document).
    pub fn editor_focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Status line for the app's status bar.
    pub fn status(&self) -> SharedString {
        self.status.clone()
    }

    /// Caret location for the status bar, e.g. `Page 2 of 5 · 1,234 words`.
    pub fn location(&self) -> String {
        let page = self
            .laid
            .caret(self.sel.head.para, self.sel.head.offset)
            .map_or(1, |c| c.page + 1);
        let total = self.counts();
        let (start, end) = self.sel.ordered();
        let selected = (start != end).then(|| self.doc.stats_in(start, end));
        let counts = count_text(total, selected);
        // While the background layout runs only the pages laid out so far
        // are counted (the estimate the page list makes room for can be
        // well off: it isn't shown).
        let counting = self.bg_layout.is_some() && self.part.is_none();
        location_text(page, self.laid.paged.pages.len(), counting, &counts)
    }

    /// Words and characters of the main document (kept until it changes:
    /// the inspector asks on every frame).
    fn counts(&self) -> (usize, usize) {
        let main = self.main_doc();
        let key = (main.revision(), main.instance(), main.len());
        let last = self.counts.get();
        if let Some((k, w, c)) = last
            && k == key
        {
            return (w, c);
        }
        // One edit since: count what it replaced and what it made.
        let one = main
            .last_splice()
            .filter(|sp| sp.old.len() == sp.removed && sp.start + sp.inserted <= main.len());
        let counted = match (last, one) {
            (Some((k, w, c)), Some(sp)) if k.0 + 1 == key.0 && k.1 == key.1 => {
                let new = &main.paragraphs()[sp.start..sp.start + sp.inserted];
                let sum = |ps: &[docs_engine::Paragraph]| {
                    ps.iter()
                        .fold((0, 0), |(w, c), p| (w + p.word_count(), c + p.char_count()))
                };
                let (ow, oc) = sum(&sp.old);
                let (nw, nc) = sum(new);
                ((w + nw).saturating_sub(ow), (c + nc).saturating_sub(oc))
            }
            _ => (main.word_count(), main.char_count()),
        };
        self.counts.set(Some((key, counted.0, counted.1)));
        counted
    }

    pub fn info(&self) -> DocInfo {
        let (words, chars) = self.counts();
        let main = self.main_doc();
        let p = self.doc.paragraph(self.sel.head.para);
        let style = p
            .props
            .style
            .as_deref()
            .map(|s| self.doc.styles.display_name(s))
            .unwrap_or_else(|| "Normal".to_owned());
        let r = self.doc.resolved_at(self.sel.head);
        DocInfo {
            name: self.name(),
            path: main.source_path().map(|p| p.to_path_buf()),
            dirty: self.dirty(),
            pages: self.laid.boxes.tops.len().max(self.laid.paged.pages.len()),
            words,
            chars,
            paragraphs: main.len(),
            style,
            font: format!("{} {} pt", r.font, r.size_pt),
            unsupported: main.unsupported_content().to_vec(),
            preserved: main.preserved_content().to_vec(),
        }
    }

    // ── saving ─────────────────────────────────────────────────────────────

    pub fn save_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_with(false, window, cx);
    }

    pub fn save_doc_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as(&SaveAs, window, cx);
    }

    /// Ctrl+S: a long document is written in the background.
    fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &self.perf {
            p.input("action Save");
        }
        self.save_with(true, window, cx);
    }

    /// Save; `background`: a long document is written away from the UI
    /// thread (the document is copied, edits go on meanwhile).
    fn save_with(&mut self, background: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.main_doc().needs_save_as() {
            self.save_as_task(window, cx).detach();
            return;
        }
        if let Some(target) = self.main_doc().path().map(|p| p.to_path_buf())
            && self.disk_guard.as_ref().is_some_and(|g| g.changed(&target))
        {
            let view = cx.entity().downgrade();
            kantor_ui::disk_guard::confirm_overwrite(
                &self.name(),
                window,
                cx,
                move |choice, window, cx| {
                    let _ = view.update(cx, |this, cx| match choice {
                        kantor_ui::disk_guard::Overwrite::Replace => {
                            this.disk_guard = None;
                            this.save_with(background, window, cx);
                        }
                        kantor_ui::disk_guard::Overwrite::SaveAs => {
                            this.save_as(&SaveAs, window, cx)
                        }
                    });
                },
            );
            return;
        }
        if self.saving.is_some() {
            // One save at a time: this one waits for it, then saves (sync).
            return self.after_background_save(window, cx);
        }
        if background && self.part.is_none() && self.doc.len() >= BACKGROUND_PARAS {
            let job = {
                let _t = docs_layout::perf::span("docs save (copy)");
                self.doc.begin_save()
            };
            match job {
                Ok(job) => {
                    self.status = t("Saving…").into();
                    let task = cx.background_spawn(async move {
                        let _t = docs_layout::perf::span("docs save (background)");
                        job.run()
                    });
                    self.saving = Some(cx.spawn_in(window, async move |this, cx| {
                        let done = task.await;
                        let _ = this.update_in(cx, |this, window, cx| {
                            this.saving = None;
                            let result = this.doc.finish_save(done);
                            this.after_save(result, window, cx);
                            // The document's copy written is gone.
                            kantor_mem::release_free_memory_soon(std::time::Duration::from_secs(1));
                        });
                    }));
                    cx.notify();
                }
                Err(e) => self.after_save(Err(e), window, cx),
            }
            return;
        }
        let t = docs_layout::perf::span("docs save");
        let result = self.save_whole(window, cx, |doc| doc.save());
        drop(t);
        self.after_save(result, window, cx);
    }

    /// Save asked while a background save is going: wait for it, then save
    /// on the UI thread (what changed since).
    fn after_background_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(running) = self.saving.take() else {
            return;
        };
        self.saving = Some(cx.spawn_in(window, async move |this, cx| {
            running.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = None;
                if this.dirty() {
                    this.save_with(false, window, cx);
                }
            });
        }));
    }

    /// Run a save on the whole document: a header, footer or note being
    /// edited is committed (one undo step) and goes on being edited.
    pub(crate) fn save_whole(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Document) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        self.commit_part(window, cx);
        let swapped = self.whole_in();
        let result = f(&mut self.doc);
        if swapped {
            self.whole_out();
        }
        result
    }

    fn save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as_task(window, cx).detach();
    }

    /// Save before the document closes. Resolves to `true` once saved;
    /// `false` if Save As was cancelled or saving failed.
    pub fn save_for_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        self.leave_part(window, cx);
        if self.doc.needs_save_as() {
            return self.save_as_task(window, cx);
        }
        // A background save going on: after it, save what changed since.
        if let Some(running) = self.saving.take() {
            return cx.spawn_in(window, async move |this, cx| {
                running.await;
                this.update_in(cx, |this, window, cx| {
                    this.save_with(false, window, cx);
                    !this.doc.is_dirty()
                })
                .unwrap_or(false)
            });
        }
        self.save_with(false, window, cx);
        Task::ready(!self.doc.is_dirty())
    }

    /// Ask for a path and save there; resolves to whether the document is saved.
    fn save_as_task(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        self.leave_part(window, cx);
        if self.doc.has_unsupported_content() {
            let msg = t(
                "{} has content Kantor can't keep ({}), so it's saved as a new file; the original stays as it is",
            );
            self.status = i18n::fill(
                msg,
                &[
                    &self.doc.title(),
                    &kantor_ui::content_strings::content_list(self.doc.unsupported_content()),
                ],
            )
            .into();
            cx.notify();
        }
        let dir = self
            .doc
            .source_path()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .or_else(kantor_core::dirs::user_home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let name = if self.doc.source_path().is_none() {
            self.name()
        } else {
            self.doc.suggested_file_name()
        };
        let path = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = path.await else {
                return false;
            };
            // Kantor writes .docx only (an .rtf, .doc or .odt name would get
            // .docx contents).
            if path.extension().is_none() || docs_engine::is_import_path(&path) {
                path.set_extension("docx");
            }
            this.update_in(cx, |this, window, cx| {
                let result = this.save_whole(window, cx, |doc| doc.save_as(&path));
                this.after_save(result, window, cx);
                !this.dirty()
            })
            .unwrap_or(false)
        })
    }

    pub fn export_pdf_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.export_pdf(&ExportPdf, window, cx);
    }

    /// Ask where, then write the document as it is laid out on screen to a
    /// PDF. Collecting the pages is quick and stays here; encoding (font
    /// subsetting, pictures) and writing run in the background.
    fn export_pdf(&mut self, _: &ExportPdf, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self
            .main_doc()
            .source_path()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .or_else(kantor_core::dirs::user_home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let name = std::path::Path::new(&self.name())
            .with_extension("pdf")
            .to_string_lossy()
            .into_owned();
        let path = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = path.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("pdf");
            }
            let _ = this.update(cx, |this, cx| this.write_pdf(path, false, cx));
        })
        .detach();
    }

    /// Print: write the pages to a temporary PDF and open it in the
    /// system's PDF viewer, which prints it (Ctrl+P, toolbar, palette).
    pub fn print_doc(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let stem = std::path::Path::new(&self.name())
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        match kantor_core::dirs::print_pdf_path(&stem) {
            Ok(path) => self.write_pdf(path, true, cx),
            Err(e) => {
                self.status = tf("Print failed: {}", &[&e]).into();
                cx.notify();
            }
        }
    }

    /// Write the laid-out pages to `path` in the background; `open` hands
    /// the file to the system's PDF viewer afterwards (Print).
    fn write_pdf(&mut self, path: PathBuf, open: bool, cx: &mut Context<Self>) {
        let swapped = self.whole_in();
        // Printed with field results, whatever shows on screen (Word).
        let scene = if self.doc.field_codes().is_some() {
            let mut doc = self.doc.clone();
            doc.set_field_codes(None);
            let laid = docs_pdf::lay_out(&doc, &mut self.engine.borrow_mut());
            docs_pdf::scene(&doc, &laid)
        } else {
            docs_pdf::scene_of(
                &self.doc,
                &self.laid.paged,
                &self.laid.furniture,
                &self.laid.floats,
                &self.laid.strikes,
            )
        };
        if swapped {
            self.whole_out();
        }
        let pages = scene.pages.len().max(1);
        self.status = if open {
            tf("Preparing to print {}…", &[&display_name(&path)])
        } else {
            tf("Exporting {}…", &[&display_name(&path)])
        }
        .into();
        cx.notify();
        let file = path.clone();
        let task = cx.background_spawn(async move {
            let bytes = docs_pdf::write(&scene)?;
            docs_pdf::write_file(&file, &bytes)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let name = display_name(&path);
                this.status = match (result, open) {
                    (Ok(()), false) if pages == 1 => tf("Exported {} (1 page)", &[&name]).into(),
                    (Ok(()), false) => tf("Exported {} ({} pages)", &[&name, &pages]).into(),
                    (Ok(()), true) => {
                        cx.open_with_system(&path);
                        if pages == 1 {
                            t("Opened 1 page in the PDF viewer to print").into()
                        } else {
                            tf("Opened {} pages in the PDF viewer to print", &[&pages]).into()
                        }
                    }
                    (Err(err), false) => {
                        tf("Export to PDF failed: {}", &[&format!("{err:#}")]).into()
                    }
                    (Err(err), true) => tf("Print failed: {}", &[&format!("{err:#}")]).into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn after_save(
        &mut self,
        result: anyhow::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if result.is_ok() {
            self.disk_guard = None;
        }
        self.status = match result {
            Ok(()) => tf("Saved {}", &[&self.main_doc().title()]).into(),
            Err(err) => tf("Save failed: {}", &[&format!("{err:#}")]).into(),
        };
        self.update_title(window, cx);
        cx.notify();
    }

    // ── mouse ──────────────────────────────────────────────────────────────

    fn hit(&self, p: Point<Pixels>) -> Option<Position> {
        let g = self.geometry();
        let (page, x, y) = g.screen_to_page(p, self.laid.paged.pages.len());
        let (para, offset) = self.laid.hit_test(page, x, y)?;
        Some(self.doc.clamp(Position::new(para, offset)))
    }

    /// Header or footer area (above the text's top margin, below its
    /// bottom one) under a window point.
    fn margin_at(&self, p: Point<Pixels>) -> Option<docs_engine::HfKind> {
        let g = self.geometry();
        let paged = &self.laid.paged;
        let (page, x, y) = g.screen_to_page(p, paged.pages.len());
        let s = paged.page_setup(page);
        if x < 0.0 || x > s.width {
            return None;
        }
        if y < s.margin_top {
            Some(docs_engine::HfKind::Header)
        } else if y > s.height - s.margin_bottom {
            Some(docs_engine::HfKind::Footer)
        } else {
            None
        }
    }

    /// The object box under a window point.
    fn object_at(&self, p: Point<Pixels>) -> Option<PlacedObject> {
        let g = self.geometry();
        let (page, x, y) = g.screen_to_page(p, self.laid.paged.pages.len());
        self.laid.objects(page).into_iter().find(|o| {
            let [ox, oy, w, h] = o.rect;
            x >= ox && x <= ox + w && y >= oy && y <= oy + h
        })
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.table_picker = None;
        self.spell.typing = false;
        // Objects in the header or footer being edited are selected first
        // (they may reach into the body).
        if self.editing_hf() && self.float_mouse_down(ev, window, cx) {
            return;
        }
        let inside = match self.part_mouse_down(ev, window, cx) {
            Some(true) => return,
            Some(false) => true,
            None => false,
        };
        if !inside {
            if self.float_mouse_down(ev, window, cx) {
                return;
            }
            // A click in a footnote or endnote edits it there.
            if let Some(((kind, id), at)) = self.note_area_at(ev.position) {
                self.edit_note_in_place(kind, &id, Some(at), window, cx);
                self.dragging = ev.click_count <= 1;
                return;
            }
            // A double click on a note's number in the text goes to the note.
            if ev.click_count == 2
                && let Some((kind, id)) = self.note_ref_at(ev.position)
            {
                self.edit_note_in_place(kind, &id, None, window, cx);
                return;
            }
            // A double click in a page's top or bottom margin edits its
            // header or footer there (as in Word).
            if ev.click_count == 2
                && let Some(kind) = self.margin_at(ev.position)
            {
                let g = self.geometry();
                let (page, x, y) = g.screen_to_page(ev.position, self.laid.paged.pages.len());
                self.edit_hf_on_page(page, kind, Some((x, y)), window, cx);
                return;
            }
        }
        // A click on a picture or placeholder selects it as one character.
        if !ev.modifiers.shift
            && let Some(o) = self.object_at(ev.position)
        {
            self.sel = Selection {
                anchor: Position::new(o.para, o.index),
                head: Position::new(o.para, o.index + OBJECT.len_utf8()),
            };
            self.goal_x = None;
            self.typing_props = None;
            self.marked = None;
            self.dragging = false;
            // A double-click on an equation opens it in the editor.
            if ev.click_count == 2 && o.kind == ObjectKind::Math {
                self.open_equation_doc(window, cx);
                return;
            }
            // A picture dragged from here moves in the text (Word's drag
            // and drop of an object in line).
            if ev.click_count == 1 && matches!(o.kind, ObjectKind::Image | ObjectKind::Drawing) {
                let g = self.geometry();
                let (page, _, _) = g.screen_to_page(ev.position, self.laid.paged.pages.len());
                let from = floats::FloatSel {
                    para: o.para,
                    index: o.index,
                };
                self.start_inline_drag(page, from, o.rect, ev.position);
            }
            cx.notify();
            return;
        }
        let Some(pos) = self.hit(ev.position) else {
            return;
        };
        // A click on a field's code puts the caret in it.
        if !ev.modifiers.shift && self.code_click(ev.position, cx) {
            return;
        }
        self.code_inline = None;
        // Ctrl+click follows a hyperlink (Word's default).
        if ev.click_count == 1
            && ev.modifiers.secondary(cx)
            && !ev.modifiers.shift
            && self.follow_link(pos, window, cx)
        {
            self.dragging = false;
            return;
        }
        self.goal_x = None;
        self.typing_props = None;
        self.marked = None;
        let text = &self.doc.paragraph(pos.para).text;
        match ev.click_count {
            2 => {
                let w = docs_engine::model::word_at(text, pos.offset);
                self.sel = Selection {
                    anchor: Position::new(pos.para, w.start),
                    head: Position::new(pos.para, w.end),
                };
            }
            n if n >= 3 => {
                self.sel = Selection {
                    anchor: Position::new(pos.para, 0),
                    head: Position::new(pos.para, text.len()),
                };
            }
            _ if ev.modifiers.shift => self.sel.head = pos,
            _ => self.sel = Selection::caret(pos),
        }
        self.dragging = ev.click_count <= 1;
        cx.notify();
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.float_mouse_move(ev, cx) {
            return;
        }
        let hover = self
            .object_at(ev.position)
            .filter(|o| o.kind == ObjectKind::Math)
            .map(|o| (o.para, o.index));
        if hover != self.math_hover {
            self.math_hover = hover;
            cx.notify();
        }
        if !self.dragging {
            return;
        }
        if ev.pressed_button != Some(MouseButton::Left) {
            self.dragging = false;
            return;
        }
        if let Some(pos) = self.hit(ev.position)
            && pos != self.sel.head
        {
            self.sel.head = pos;
            self.reveal_caret.set(true);
            cx.notify();
        }
    }

    fn on_scroll(&mut self, ev: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &self.perf {
            p.input("wheel");
        }
        let delta = ev.delta.pixel_delta(window.line_height());
        if ev.modifiers.control || ev.modifiers.platform {
            let dy = f32::from(delta.y);
            if dy != 0.0 {
                self.zoom_by(if dy > 0.0 { ZOOM_STEP } else { 1.0 / ZOOM_STEP }, cx);
            }
            return;
        }
        let (mut dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        if ev.modifiers.shift && dx == 0.0 {
            dx = dy;
            self.scroll.x -= dx / self.zoom;
        } else {
            self.scroll.x -= dx / self.zoom;
            self.scroll.y -= dy / self.zoom;
        }
        self.clamp_scroll();
        cx.notify();
    }

    /// Decode (through GPUI's asset cache) the pictures on visible pages.
    fn visible_images(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> HashMap<(usize, usize), floats::InlinePic> {
        let mut out = HashMap::new();
        let laid = self.laid.clone();
        let paged = &laid.paged;
        let g = self.geometry();
        let visible = g.visible_pages(paged.pages.len());
        // Two pages either side decoded ahead (not drawn).
        let ahead = visible.start.saturating_sub(2)..(visible.end + 2).min(paged.pages.len());
        for page in ahead {
            let shown = visible.contains(&page);
            for o in paged.objects(page) {
                if o.kind != ObjectKind::Image {
                    continue;
                }
                let Some(Object::Image(img)) = self.doc.paragraph(o.para).object_at(o.index) else {
                    continue;
                };
                let img = img.clone();
                let side = o.whole[2].max(o.whole[3]);
                if let Some(data) = self.screen_picture_of(&img.rel_id, side, cx) {
                    if shown {
                        let full = self.picture_full_size(&img.rel_id);
                        let pic = floats::inline_pic(
                            &self.painter,
                            &mut self.turned_images,
                            &img.rel_id,
                            &img,
                            o.whole,
                            data,
                            full,
                            window,
                        );
                        out.insert((o.para, o.index), pic);
                    }
                    continue;
                }
                if self.picture_decoding(&img.rel_id) || !shown {
                    continue;
                }
                let image = match self.images.get(&img.rel_id) {
                    Some(i) => i.clone(),
                    None => {
                        let Some(bytes) = self.doc.image_bytes(&img.rel_id) else {
                            continue;
                        };
                        let Some((format, bytes)) = screen_picture(bytes, cx) else {
                            continue;
                        };
                        let i = Arc::new(gpui_kit::Image::from_bytes(format, bytes));
                        self.images.insert(img.rel_id.clone(), i.clone());
                        i
                    }
                };
                if let Some(data) = image.use_render_image(window, cx) {
                    let pic = floats::inline_pic(
                        &self.painter,
                        &mut self.turned_images,
                        &img.rel_id,
                        &img,
                        o.whole,
                        data,
                        None,
                        window,
                    );
                    out.insert((o.para, o.index), pic);
                }
            }
        }
        out
    }

    /// Decoded pictures in the visible pages' headers and footers, by
    /// (story, paragraph, byte index).
    fn visible_hf_images(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> HashMap<(usize, usize, usize), floats::InlinePic> {
        let mut out = HashMap::new();
        let laid = self.laid.clone();
        let g = self.geometry();
        for page in g.visible_pages(laid.paged.pages.len()) {
            // Headers, footers and notes, and floating objects' text boxes.
            let stories: Vec<&Arc<docs_pdf::StoryLayout>> = laid
                .furniture
                .get(page)
                .into_iter()
                .flatten()
                .map(|p| &p.layout)
                .chain(laid.floats.get(page).into_iter().flatten().flat_map(|it| {
                    it.text
                        .iter()
                        .map(|t| &t.0)
                        .chain(it.boxes.iter().map(|b| &b.layout))
                }))
                .collect();
            for l in stories {
                for o in l.paged.objects(0) {
                    if o.kind != ObjectKind::Image {
                        continue;
                    }
                    let Some(Object::Image(img)) =
                        l.paras.get(o.para).and_then(|p| p.object_at(o.index))
                    else {
                        continue;
                    };
                    let img = img.clone();
                    let key = format!("hf{}:{}", l.key(), img.rel_id);
                    let side = o.whole[2].max(o.whole[3]);
                    let bytes = l.doc(&self.doc).image_bytes(&img.rel_id);
                    if let Some(data) = self.screen_picture_from(&key, side, bytes.clone(), cx) {
                        let full = self.picture_full_size(&key);
                        let pic = floats::inline_pic(
                            &self.painter,
                            &mut self.turned_images,
                            &key,
                            &img,
                            o.whole,
                            data,
                            full,
                            window,
                        );
                        out.insert((l.key(), o.para, o.index), pic);
                        continue;
                    }
                    if self.picture_decoding(&key) {
                        continue;
                    }
                    let image = match self.images.get(&key) {
                        Some(i) => i.clone(),
                        None => {
                            let Some(bytes) = bytes else {
                                continue;
                            };
                            let Some((format, bytes)) = screen_picture(bytes, cx) else {
                                continue;
                            };
                            let i = Arc::new(gpui_kit::Image::from_bytes(format, bytes));
                            self.images.insert(key.clone(), i.clone());
                            i
                        }
                    };
                    if let Some(data) = image.use_render_image(window, cx) {
                        let pic = floats::inline_pic(
                            &self.painter,
                            &mut self.turned_images,
                            &key,
                            &img,
                            o.whole,
                            data,
                            None,
                            window,
                        );
                        out.insert((l.key(), o.para, o.index), pic);
                    }
                }
            }
        }
        out
    }

    fn render_table_picker(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        const N: usize = 8;
        let (at, (hr, hc)) = self.table_picker?;
        let t = tokens(cx);
        let view = cx.entity().downgrade();
        let mut grid = v_flex().gap(SPACE_1);
        for r in 1..=N {
            let mut row = gpui_kit::component::h_flex().gap(SPACE_1);
            for c in 1..=N {
                let on = r <= hr && c <= hc;
                let v = view.clone();
                let v2 = view.clone();
                row = row.child(
                    div()
                        .id(("docs-table-cell", r * 16 + c))
                        .size(SPACE_7)
                        .rounded(RADIUS_SM)
                        .border_1()
                        .border_color(if on { t.accent } else { t.border })
                        .bg(if on { t.accent_soft } else { t.surface })
                        .on_hover(move |hovered, _, cx| {
                            if *hovered {
                                let _ = v.update(cx, |this, cx| {
                                    if let Some(p) = &mut this.table_picker {
                                        p.1 = (r, c);
                                    }
                                    cx.notify();
                                });
                            }
                        })
                        .on_click(move |_, window, cx| {
                            let _ = v2.update(cx, |this, cx| {
                                this.insert_table_doc(r, c, window, cx);
                                this.focus(window, cx);
                            });
                        }),
                );
            }
            grid = grid.child(row);
        }
        let label = if hr > 0 && hc > 0 {
            tf("{} × {} table", &[&hr, &hc])
        } else {
            i18n::t("Insert table").to_owned()
        };
        Some(kantor_ui::overlay::popover(
            anchored().position(at).child(
                v_flex()
                    .id("docs-table-picker")
                    .occlude()
                    .gap(SPACE_3)
                    .p(SPACE_4)
                    .bg(t.elevated)
                    .border_1()
                    .border_color(t.border)
                    .rounded(RADIUS_LG)
                    .shadow(t.shadow(Elevation::Popover))
                    .text_size(FONT_SMALL)
                    .text_color(t.fg_muted)
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.table_picker = None;
                        cx.notify();
                    }))
                    .child(grid)
                    .child(label),
            ),
        ))
    }

    /// Open (or close) the insert-table grid at a window position.
    pub fn toggle_table_picker(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.table_picker = match self.table_picker {
            Some(_) => None,
            None => Some((at, (0, 0))),
        };
        cx.notify();
    }

    fn render_banner(&self, t: &Tokens) -> Option<Div> {
        let what = self.main_doc().unsupported_content();
        if what.is_empty() {
            return None;
        }
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(SPACE_4)
                .px(SPACE_6)
                .py(SPACE_3)
                .bg(t.chrome)
                .border_b_1()
                .border_color(t.border)
                .text_size(FONT_SMALL)
                .text_color(t.fg_muted)
                .child(kantor_ui::components::dot(t.warning))
                .child(div().flex_1().min_w_0().child({
                    let msg = i18n::t("This file has content Kantor can't show or keep yet: {}. Save writes a new copy; the original is never overwritten.");
                    i18n::fill(msg, &[&kantor_ui::content_strings::content_list(what)])
                })),
        )
    }
}

/// A picture's bytes as GPUI draws them: PNG and JPEG as they are; WMF,
/// EMF, PICT and BMP rendered to PNG in the background (`None` until
/// then, so a placeholder shows, and for pictures Kantor can't draw).
pub(crate) fn screen_picture(bytes: Arc<[u8]>, cx: &App) -> Option<(ImageFormat, Vec<u8>)> {
    use kantor_ui::metafile::{MetafilePng, metafile_png};
    match docs_engine::ImageFormat::sniff(&bytes) {
        docs_engine::ImageFormat::Jpeg => Some((ImageFormat::Jpeg, bytes.to_vec())),
        docs_engine::ImageFormat::Png => Some((ImageFormat::Png, bytes.to_vec())),
        docs_engine::ImageFormat::Other => match metafile_png(&bytes, 2048, cx) {
            MetafilePng::Ready(png) => png.map(|p| (ImageFormat::Png, p.as_ref().clone())),
            MetafilePng::Loading => None,
        },
    }
}

fn opened_status(doc: &Document) -> String {
    if doc.is_imported() {
        let mut s = tf(
            "Opened {} (imported; Save creates a .docx copy)",
            &[&doc.title()],
        );
        for note in doc.import_notes() {
            s.push_str("; ");
            s.push_str(&kantor_ui::content_strings::content_item(note));
        }
        s
    } else if doc.has_unsupported_content() {
        let msg = tk("Opened {} (has unsupported content; Save creates a copy)");
        tf(msg, &[&doc.title()])
    } else if !doc.preserved_content().is_empty() {
        let msg = tk("Opened {} ({} shown as placeholders, kept as they are when saving)");
        tf(
            msg,
            &[
                &doc.title(),
                &kantor_ui::content_strings::content_list(doc.preserved_content()),
            ],
        )
    } else {
        tf("Opened {}", &[&doc.title()])
    }
}

/// The status bar's `Page 2 of 5 · …`; while the pages are still being
/// counted, the pages counted so far and "counting…".
fn location_text(page: usize, pages: usize, counting: bool, counts: &str) -> String {
    let pages = pages.max(page);
    if counting {
        tf("Page {} of {}, counting… · {}", &[&page, &pages, &counts])
    } else {
        tf("Page {} of {} · {}", &[&page, &pages, &counts])
    }
}

/// `1,234 words · 6,789 characters`, or for a selection
/// `12 of 1,234 words · 60 characters`.
fn count_text(total: (usize, usize), selected: Option<(usize, usize)>) -> String {
    let words = |n: usize| match n {
        1 => t("1 word").to_owned(),
        n => tf("{} words", &[&group_thousands(n)]),
    };
    let characters = |n: usize| match n {
        1 => t("1 character").to_owned(),
        n => tf("{} characters", &[&group_thousands(n)]),
    };
    match selected {
        Some((w, chars)) => format!(
            "{} · {}",
            tf("{} of {}", &[&group_thousands(w), &words(total.0)]),
            characters(chars)
        ),
        None => format!("{} · {}", words(total.0), characters(total.1)),
    }
}

fn group_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn layout_color(c: docs_layout::Rgba) -> Hsla {
    let [r, g, b, a] = c.0;
    gpui_kit::Rgba {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a: a as f32 / 255.,
    }
    .into()
}

macro_rules! listeners {
    ($el:expr, $cx:expr, [$($action:ident => |$this:ident, $window:ident, $c:ident| $body:expr),* $(,)?]) => {
        $el$(.on_action($cx.listener(|$this: &mut DocsView, _: &$action, $window: &mut Window, $c: &mut Context<DocsView>| {
            // KANTOR_PERF: the action's time to the frame showing it.
            if let Some(p) = &$this.perf {
                p.input(concat!("action ", stringify!($action)));
            }
            $body;
        })))*
    };
}

/// What the canvas needs to paint one frame.
struct Frame {
    laid: Rc<Laid>,
    /// Decoded pictures on the visible pages, by `(paragraph, byte index)`.
    images: HashMap<(usize, usize), floats::InlinePic>,
    hf_images: HashMap<(usize, usize, usize), floats::InlinePic>,
    /// Floating objects on the visible pages, their pictures, the selected
    /// one's box and a drag going on.
    floats: Vec<floats::FloatPaint>,
    float_images: HashMap<(usize, String), Arc<RenderImage>>,
    float_sel: Option<(usize, [f32; 4])>,
    float_drag: Option<floats::FloatDrag>,
    sel: Selection,
    /// The caret in a field's code, when it's there.
    code_caret: Option<docs_layout::CaretRect>,
    marked: Option<Range<usize>>,
    /// A header or footer is being edited (the body dims).
    editing_hf: Option<docs_engine::HfKind>,
    /// The text box being edited: page and box (outlined, as in Word).
    editing_box: Option<(usize, [f32; 4])>,
    zoom: f32,
    scroll: Point<f32>,
    focused: bool,
    /// A ruler drag's guide line (page x).
    guide: Option<f32>,
    /// Find matches to highlight and the current one.
    found: find::Found,
    found_current: Option<usize>,
    /// Merge fields to shade (Highlight Merge Fields).
    merge_marks: Vec<(Position, Position)>,
    /// Markup column width (screen px; 0 without comments), comment
    /// ranges to highlight (and whether each is the active one) and the
    /// cards' anchor → card lines (window coordinates).
    markup: f32,
    comment_ranges: Vec<(Position, Position, bool)>,
    /// Comment card connectors, from the view's origin.
    card_lines: Vec<(Point<Pixels>, Point<Pixels>, bool)>,
    /// Change bars: lines with tracked changes, `(page, top, height)` in
    /// page coordinates (drawn in the left margin, as Word does).
    change_bars: Vec<(usize, f32, f32)>,
    /// Misspelled words on the visible pages: `(paragraph, byte range)`.
    misspelled: Vec<(usize, Range<usize>)>,
    /// Misspelled words of the header, footer or note being edited:
    /// `(page, rect)` in page coordinates.
    part_misspelled: Vec<(usize, [f32; 4])>,
    /// The equation under the mouse (its frame shows).
    math_hover: Option<(usize, usize)>,
    t: Tokens,
    bridge: Rc<RefCell<FontBridge>>,
    focus: FocusHandle,
    view: Entity<DocsView>,
}

fn display_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Paint glyph runs of `paged` (laid out at `offset` on the page) with
/// their underlines; `alpha` fades them (headers and footers).
#[allow(clippy::too_many_arguments)]
fn paint_runs<'a>(
    window: &mut Window,
    g: &Geometry,
    page: usize,
    paged: &'a PagedDocument,
    runs: &'a [docs_layout::GlyphRun],
    text_of: &dyn Fn(usize) -> &'a str,
    (dx, dy): (f32, f32),
    alpha: f32,
    (bridge, ts, t): (&mut FontBridge, &Rc<WindowTextSystem>, &Tokens),
) {
    let z = g.zoom;
    for run in runs {
        let sample = paged
            .run_text(run, text_of(run.para))
            .get(run.text_range.clone())
            .unwrap_or_default();
        let Some(font_id) = bridge.font_id(&run.font, &run.variations, sample, ts) else {
            continue;
        };
        let color: Hsla = match run.source {
            // Placeholder labels are Kantor's, not the document's.
            RunSource::Label(_) => t.paper_ink.opacity(0.6),
            _ => layout_color(run.color),
        };
        let color = color.opacity(color.a * alpha);
        let size = px(run.font_size * z);
        for glyph in &run.glyphs {
            let origin = g.page_to_screen(page, glyph.x + dx, glyph.y + dy);
            let _ = window.paint_glyph(origin, font_id, GlyphId(glyph.id), size, color);
        }
        if let Some((offset, thick)) = run.underline {
            let y = run.baseline + offset + dy;
            let a = g.page_to_screen(page, run.origin_x + dx, y);
            let b = g.page_to_screen(
                page,
                run.origin_x + dx + run.advance,
                y + thick.max(1.0 / z),
            );
            window.paint_quad(fill(Bounds::from_corners(a, b), color));
        }
    }
}

/// Red wavy underlines under the misspelled words on `page`, just below
/// the baseline of the line they're on.
fn paint_misspelled(
    window: &mut Window,
    g: &Geometry,
    page: usize,
    paged: &PagedDocument,
    runs: &[docs_layout::GlyphRun],
    words: &[(usize, Range<usize>)],
    cx: &App,
) {
    for (para, r) in words {
        for (p, [x, y, w, h]) in paged.selection_rects((*para, r.start), (*para, r.end)) {
            if p != page || w <= 0.0 {
                continue;
            }
            // The baseline of a run of this paragraph on this line.
            let base = runs
                .iter()
                .filter(|run| run.para == *para && matches!(run.source, RunSource::Text))
                .find(|run| run.baseline >= y && run.baseline <= y + h)
                .map(|run| run.baseline + (run.font_size * 0.12).max(1.5));
            let top = base.unwrap_or(y + h - 3.0);
            let origin = g.page_to_screen(page, x, top);
            kantor_ui::spelling::paint_squiggle(window, origin, px(w * g.zoom), g.zoom, cx);
        }
    }
}

/// The part of `a` in `b` (`[x, y, w, h]`).
fn overlap(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let (x0, y0) = (a[0].max(b[0]), a[1].max(b[1]));
    let (x1, y1) = (
        (a[0] + a[2]).min(b[0] + b[2]),
        (a[1] + a[3]).min(b[1] + b[3]),
    );
    (x1 > x0 && y1 > y0).then_some([x0, y0, x1 - x0, y1 - y0])
}

fn paint_frame(f: &Frame, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let paged = &f.laid.paged;
    let g = Geometry {
        origin: bounds.origin,
        size: bounds.size,
        zoom: f.zoom,
        scroll: f.scroll,
        boxes: f.laid.boxes.clone(),
        markup: f.markup / f.zoom,
    };
    window.paint_quad(fill(bounds, f.t.desk));
    let (start, end) = f.sel.ordered();
    let laid = &f.laid;
    // Only what the visible pages show (a long document can have a
    // selection, find matches or comments all through it).
    let visible = g.visible_pages(paged.pages.len());
    let shown = if laid.editing_part() {
        Some((0, usize::MAX))
    } else {
        paged.paras_on(visible.clone())
    };
    let selection = if start != end {
        laid.selection_rects_on(
            (start.para, start.offset),
            (end.para, end.offset),
            visible.clone(),
        )
    } else {
        Vec::new()
    };
    // Editing a header or footer dims the body, as in Word.
    let editing_hf = f.editing_hf;
    let body_ink = if editing_hf.is_some() { 0.45 } else { 1.0 };
    // Find matches: all of them light, the current one stronger.
    let found: Vec<(usize, [f32; 4], bool)> = f
        .found
        .iter()
        .enumerate()
        .filter(|(_, (p, _))| shown.is_some_and(|(lo, hi)| *p >= lo && *p <= hi))
        .flat_map(|(i, (p, r))| {
            laid.selection_rects((*p, r.start), (*p, r.end))
                .into_iter()
                .map(move |(page, rect)| (page, rect, Some(i) == f.found_current))
        })
        .filter(|(page, _, _)| visible.contains(page))
        .collect();
    let marked = f.marked.as_ref().map(|m| {
        let p = f.sel.head.para;
        laid.selection_rects((p, m.start), (p, m.end))
    });
    let shadow = f.t.shadow(Elevation::Popover);
    let ts = window.text_system().clone();
    let z = f.zoom;
    let rect = |page: usize, r: [f32; 4]| {
        Bounds::from_corners(
            g.page_to_screen(page, r[0], r[1]),
            g.page_to_screen(page, r[0] + r[2], r[1] + r[3]),
        )
    };
    // Colours behind text, on whole device pixels: no seams between lines.
    let scale = window.scale_factor();
    let shade = |window: &mut Window, page: usize, r: [f32; 4], color: Hsla| {
        let b = rect(page, r);
        let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
        let snapped = Bounds::from_corners(
            point(snap(b.left()), snap(b.top())),
            point(snap(b.right()), snap(b.bottom())),
        );
        window.paint_quad(fill(snapped, color));
    };
    // The same in a header, note or text box: drawn after the selection and
    // the find matches, which show again on top while it's edited.
    let shade_story = |window: &mut Window,
                       page: usize,
                       l: &docs_pdf::StoryLayout,
                       (x, y): (f32, f32),
                       ink: f32| {
        let edited = laid
            .part
            .iter()
            .flatten()
            .any(|p| std::ptr::eq(&*p.layout, l));
        for s in l.shade_rects() {
            let [sx, sy, w, h] = s.rect;
            let r = [sx + x, sy + y, w, h];
            shade(window, page, r, layout_color(s.color).opacity(ink));
            if !edited {
                continue;
            }
            let tints = found
                .iter()
                .map(|(p, r, current)| {
                    let c = if *current {
                        f.t.find_match_current
                    } else {
                        f.t.find_match
                    };
                    (*p, *r, c)
                })
                .chain(selection.iter().map(|(p, r)| (*p, *r, f.t.paper_selection)));
            for (_, tint, color) in tints.filter(|t| t.0 == page) {
                if let Some(both) = overlap(r, tint) {
                    window.paint_quad(fill(rect(page, both), color));
                }
            }
        }
    };
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        // Pages not laid out yet (a long document just opened): paper
        // with the outline of text, until they are.
        for page in g.visible_pages(g.boxes.tops.len()) {
            if page < paged.pages.len() {
                continue;
            }
            let (page_w, page_h) = g.page_size(page);
            let pb = rect(page, [0., 0., page_w, page_h]);
            window.paint_drop_shadows(pb, Corners::default(), &shadow);
            window.paint_quad(fill(pb, f.t.paper));
            let (left, top, width) = (page_w * 0.12, page_h * 0.1, page_w * 0.76);
            let mut y = top;
            let mut k = 0usize;
            while y < page_h * 0.88 {
                let w = if k % 7 == 6 { width * 0.55 } else { width };
                window.paint_quad(fill(
                    rect(page, [left, y, w, 6.0]),
                    f.t.paper_ink.opacity(0.06),
                ));
                y += 18.0;
                k += 1;
            }
        }
        for page in g.visible_pages(paged.pages.len()) {
            let (page_w, page_h) = g.page_size(page);
            let pb = rect(page, [0., 0., page_w, page_h]);
            window.paint_drop_shadows(pb, Corners::default(), &shadow);
            window.paint_quad(fill(pb, f.t.paper));
            let mut text_box =
                |window: &mut Window, l: &docs_pdf::StoryLayout, (x, y): (f32, f32)| {
                    let mut bridge = f.bridge.borrow_mut();
                    let first = l.paged.pages.first().map_or(&[][..], |p| &p.rules[..]);
                    let draw = |window: &mut Window, rules: Vec<docs_layout::RuleRect>| {
                        for rule in rules {
                            let mut r = rule.rect;
                            r[0] += x;
                            r[1] += y;
                            r[2] = r[2].max(1.0 / z);
                            r[3] = r[3].max(1.0 / z);
                            window.paint_quad(fill(rect(page, r), layout_color(rule.color)));
                        }
                    };
                    draw(window, first.to_vec());
                    shade_story(window, page, l, (x, y), 1.0);
                    draw(window, l.paged.tab_rules(0));
                    draw(window, l.strike_rules());
                    let runs = l.paged.glyph_runs(0);
                    paint_runs(
                        window,
                        &g,
                        page,
                        &l.paged,
                        &runs,
                        &|i| l.text(i),
                        (x, y),
                        1.0,
                        (&mut bridge, &ts, &f.t),
                    );
                };
            floats::paint_floats(f, &g, page, true, window, &mut text_box);
            // Cell shading and table borders (document content: the file's
            // colours), then highlighted text; the selection and other
            // marks show over them.
            for rule in &paged.pages[page].rules {
                let mut r = rule.rect;
                // At least one device pixel at any zoom.
                r[2] = r[2].max(1.0 / z);
                r[3] = r[3].max(1.0 / z);
                window.paint_quad(fill(rect(page, r), layout_color(rule.color)));
            }
            for s in paged.shade_rects(page, &f.laid.strikes) {
                shade(
                    window,
                    page,
                    s.rect,
                    layout_color(s.color).opacity(body_ink),
                );
            }
            // Merge fields: Word's grey shading.
            for (a, b) in &f.merge_marks {
                let rects = paged.selection_rects_on(
                    (a.para, a.offset),
                    (b.para, b.offset),
                    page..page + 1,
                );
                for (p, r) in rects {
                    if p == page {
                        window.paint_quad(fill(rect(page, r), hsla(0.0, 0.0, 0.5, 0.25)));
                    }
                }
            }
            for (_, r, current) in found.iter().filter(|(p, _, _)| *p == page) {
                let color = if *current {
                    f.t.find_match_current
                } else {
                    f.t.find_match
                };
                window.paint_quad(fill(rect(page, *r), color));
            }
            // Commented text: a soft highlight, stronger for the active one.
            for (a, b, active) in &f.comment_ranges {
                for (p, r) in
                    paged.selection_rects_on((a.para, a.offset), (b.para, b.offset), page..page + 1)
                {
                    if p == page {
                        let c = hsla(0.13, 0.95, 0.55, if *active { 0.45 } else { 0.25 });
                        window.paint_quad(fill(rect(page, r), c));
                    }
                }
            }
            for (_, r) in selection.iter().filter(|(p, _)| *p == page) {
                window.paint_quad(fill(rect(page, *r), f.t.paper_selection));
            }
            // Tab leaders (dot leaders in a table of contents) and bar tabs.
            for rule in paged.tab_rules(page) {
                let mut r = rule.rect;
                r[2] = r[2].max(1.0 / z);
                r[3] = r[3].max(1.0 / z);
                window.paint_quad(fill(rect(page, r), layout_color(rule.color)));
            }
            // Change bars beside lines with tracked changes.
            for &(_, y, h) in f.change_bars.iter().filter(|b| b.0 == page) {
                let s = paged.page_setup(page);
                let x = (s.margin_left - 12.0).max(2.0);
                let r = [x, y, (1.0f32).max(1.0 / z), h];
                window.paint_quad(fill(rect(page, r), f.t.paper_ink.opacity(0.55)));
            }
            // Struck-through text; tracked deletions in the author's colour.
            if !f.laid.strikes.is_empty() {
                for rule in paged.strike_rules(page, &f.laid.strikes) {
                    let mut r = rule.rect;
                    r[3] = r[3].max(1.0 / z);
                    window.paint_quad(fill(rect(page, r), layout_color(rule.color)));
                }
            }
            // Pictures and placeholders.
            for o in paged.objects(page) {
                // Inline SmartArt is drawn with the floating objects;
                // equations are glyph runs and rules.
                if matches!(o.kind, ObjectKind::Drawing | ObjectKind::Math) {
                    continue;
                }
                let b = rect(page, o.rect);
                let picture = (o.kind == ObjectKind::Image)
                    .then(|| f.images.get(&(o.para, o.index)))
                    .flatten();
                match picture {
                    Some(pic) => {
                        // Cut at an exact line's top (`whole` is taller).
                        floats::paint_inline(window, &g, page, pic, o.rect, o.whole, (0.0, 0.0));
                    }
                    None => {
                        window.paint_quad(fill(b, f.t.paper_selection.opacity(0.35)));
                        window.paint_quad(outline(
                            b,
                            f.t.paper_ink.opacity(0.35),
                            BorderStyle::Dashed,
                        ));
                    }
                }
                if body_ink < 1.0 {
                    window.paint_quad(fill(b, f.t.paper.opacity(1.0 - body_ink)));
                }
            }
            // The selected picture of the text being edited.
            for o in laid.objects(page) {
                let selected = start != end
                    && (start.para, start.offset) <= (o.para, o.index)
                    && (end.para, end.offset) >= (o.para, o.index + OBJECT.len_utf8());
                // An equation's frame shows only while the mouse is over
                // it or the caret is at it (Word's equation frame).
                if !selected
                    && o.kind == ObjectKind::Math
                    && (f.math_hover == Some((o.para, o.index))
                        || (start == end
                            && start.para == o.para
                            && (start.offset == o.index
                                || start.offset == o.index + OBJECT.len_utf8())))
                {
                    // A little room around the ink: limits and scripts
                    // reach the box's edges.
                    let [x, y, w, h] = o.rect;
                    let pad = 2.0;
                    let b = rect(page, [x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad]);
                    window.paint_quad(fill(b, f.t.paper_selection.opacity(0.25)));
                    window.paint_quad(outline(b, f.t.paper_ink.opacity(0.25), BorderStyle::Solid));
                    continue;
                }
                if selected {
                    let b = rect(page, o.rect);
                    window.paint_quad(fill(b, f.t.paper_selection.opacity(0.6)));
                    window.paint_quad(outline(b, f.t.accent, BorderStyle::Solid));
                }
            }
            // The header or footer area's edge while editing it.
            if let Some(kind) = editing_hf {
                let s = paged.page_setup(page);
                let y = match kind {
                    docs_engine::HfKind::Header => s.margin_top,
                    docs_engine::HfKind::Footer => s.height - s.margin_bottom,
                };
                let dash: f32 = 4.0;
                let mut x = 0.0;
                while x < page_w {
                    let r = [x, y, dash.min(page_w - x), 1.0 / z];
                    window.paint_quad(fill(rect(page, r), f.t.accent.opacity(0.7)));
                    x += dash * 2.0;
                }
            }
            let mut bridge = f.bridge.borrow_mut();
            // Headers and footers, a little faded as in Word (the body is
            // what's being edited); the PDF prints them in their colours.
            for placed in f.laid.furniture.get(page).into_iter().flatten() {
                let l = &placed.layout;
                // Notes are part of the text: full ink; a header or footer
                // being edited too, and the body dims instead.
                let ink = if placed.note.is_some() {
                    body_ink
                } else if editing_hf.is_some() {
                    if laid.is_part(placed) { 1.0 } else { 0.85 }
                } else {
                    0.7
                };
                let first = l.paged.pages.first().map_or(&[][..], |p| &p.rules[..]);
                let draw = |window: &mut Window, rules: Vec<docs_layout::RuleRect>| {
                    for rule in rules {
                        let mut r = rule.rect;
                        r[0] += placed.x;
                        r[1] += placed.y;
                        r[2] = r[2].max(1.0 / z);
                        r[3] = r[3].max(1.0 / z);
                        let color = layout_color(rule.color).opacity(ink);
                        window.paint_quad(fill(rect(page, r), color));
                    }
                };
                draw(window, first.to_vec());
                shade_story(window, page, l, (placed.x, placed.y), ink);
                for o in l.paged.objects(0) {
                    if let Some(pic) = f.hf_images.get(&(l.key(), o.para, o.index)) {
                        let at = |[x, y, w, h]: [f32; 4]| [x + placed.x, y + placed.y, w, h];
                        let off = (placed.x, placed.y);
                        floats::paint_inline(window, &g, page, pic, at(o.rect), at(o.whole), off);
                    }
                }
                draw(window, l.paged.tab_rules(0));
                draw(window, l.strike_rules());
                let runs = l.paged.glyph_runs(0);
                paint_runs(
                    window,
                    &g,
                    page,
                    &l.paged,
                    &runs,
                    &|i| l.text(i),
                    (placed.x, placed.y),
                    ink,
                    (&mut bridge, &ts, &f.t),
                );
            }
            let runs = paged.glyph_runs(page);
            paint_runs(
                window,
                &g,
                page,
                paged,
                &runs,
                &|i| f.laid.texts.get(i).map_or("", String::as_str),
                (0.0, 0.0),
                body_ink,
                (&mut bridge, &ts, &f.t),
            );
            drop(bridge);
            floats::paint_floats(f, &g, page, false, window, &mut text_box);
            floats::paint_float_selection(f, &g, page, window);
            // Where an object in line being dragged would drop: a dashed
            // caret.
            if let Some(pos) = f.float_drag.filter(|d| d.moved).and_then(|d| d.drop)
                && let Some(c) = laid.caret(pos.para, pos.offset)
                && c.page == page
            {
                let dash = 3.0 / z;
                let w = 2.0 / z;
                let mut d = 0.0;
                while d < c.height {
                    let h = dash.min(c.height - d);
                    window.paint_quad(fill(
                        rect(page, [c.x - w / 2.0, c.top + d, w, h]),
                        f.t.paper_ink,
                    ));
                    d += dash * 2.0;
                }
            }
            // The edge of the text box being edited.
            if let Some((pg, [bx, by, bw, bh])) = f.editing_box
                && pg == page
            {
                // Just outside the shape's own outline.
                let out = 3.0 / z;
                let (bx, by, bw, bh) = (bx - out, by - out, bw + 2.0 * out, bh + 2.0 * out);
                let dash = 4.0 / z;
                let t = 1.0 / z;
                let color = f.t.accent.opacity(0.8);
                let mut d = 0.0;
                while d < bw {
                    let w = dash.min(bw - d);
                    window.paint_quad(fill(rect(page, [bx + d, by, w, t]), color));
                    window.paint_quad(fill(rect(page, [bx + d, by + bh - t, w, t]), color));
                    d += dash * 2.0;
                }
                let mut d = 0.0;
                while d < bh {
                    let h = dash.min(bh - d);
                    window.paint_quad(fill(rect(page, [bx, by + d, t, h]), color));
                    window.paint_quad(fill(rect(page, [bx + bw - t, by + d, t, h]), color));
                    d += dash * 2.0;
                }
            }
            paint_misspelled(window, &g, page, paged, &runs, &f.misspelled, cx);
            for (_, [x, y, w, h]) in f.part_misspelled.iter().filter(|m| m.0 == page) {
                let origin = g.page_to_screen(page, *x, y + h - 3.0);
                kantor_ui::spelling::paint_squiggle(window, origin, px(w * g.zoom), g.zoom, cx);
            }
            if let Some(x) = f.guide {
                let line = [x - 0.5 / z, 0., 1. / z, page_h];
                window.paint_quad(fill(rect(page, line), f.t.accent));
            }
            // IME composition: underline the marked text.
            for (_, r) in marked.iter().flatten().filter(|(p, _)| *p == page) {
                let ink = f.t.paper_ink;
                window.paint_quad(fill(rect(page, [r[0], r[1] + r[3] - 1.5, r[2], 1.5]), ink));
            }
        }
        // Lines from commented text to its card.
        for &(a, b, active) in &f.card_lines {
            let (a, b) = (a + bounds.origin, b + bounds.origin);
            let color = if active {
                f.t.accent
            } else {
                f.t.border_strong
            };
            let mid_x = b.x - px(8.);
            let w = px(1.);
            window.paint_quad(fill(
                Bounds::from_corners(point(a.x, a.y), point(mid_x, a.y + w)),
                color,
            ));
            let (y0, y1) = if a.y <= b.y { (a.y, b.y) } else { (b.y, a.y) };
            window.paint_quad(fill(
                Bounds::from_corners(point(mid_x, y0), point(mid_x + w, y1 + w)),
                color,
            ));
            window.paint_quad(fill(
                Bounds::from_corners(point(mid_x, b.y), point(b.x, b.y + w)),
                color,
            ));
        }
        if f.focused
            && start == end
            && let Some(c) = f
                .code_caret
                .or_else(|| laid.caret(f.sel.head.para, f.sel.head.offset))
        {
            let top = g.page_to_screen(c.page, c.x, c.top);
            let caret = Bounds::new(top, size(CARET_WIDTH, px(c.height * z)));
            window.paint_quad(fill(caret, f.t.paper_ink));
        }
    });
    window.handle_input(
        &f.focus,
        ElementInputHandler::new(bounds, f.view.clone()),
        cx,
    );
}

/// Whether the page area's new `bounds` (painted) need the view rendered
/// again. Render runs before the canvas learns its size, so what render
/// places from the viewport (the ruler, the caret scroll, clamping, menus)
/// used the old one. A cached view re-renders when its pane changes size
/// and is then reused while nothing changes: without this, a page area
/// that resized after its first paint (a tab opened by Save to Cloud, a
/// view reloaded from the conflict dialog) kept its ruler off by half the
/// change until the next edit.
fn viewport_needs_render(old: Bounds<Pixels>, new: Bounds<Pixels>) -> bool {
    old.size != new.size
}

impl Render for DocsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _render = docs_layout::perf::span("docs render");
        let start = docs_layout::perf::span("docs render: start");
        self.lay_out_pages_shown();
        self.perf_bench_step(window);
        let t = tokens(cx);
        if self.reveal_caret.get() && self.viewport.get().size.height > px(0.) {
            self.reveal_caret.set(false);
            self.scroll_to_caret();
        }
        drop(start);
        // Pictures, floating objects and comments come from the whole
        // document (a part being edited put back for a moment).
        let swapped = self.whole_in();
        let images = {
            let _s = docs_layout::perf::span("docs render: pictures");
            let images = self.visible_images(window, cx);
            // Floating pictures just off screen decoded ahead too.
            let pages = self.laid.paged.pages.len();
            let visible = self.geometry().visible_pages(pages);
            let ahead = (visible.start.saturating_sub(2)..visible.start)
                .chain(visible.end..(visible.end + 2).min(pages));
            self.prefetch_float_pictures(ahead, cx);
            self.trim_pictures(window, cx);
            self.report_pictures();
            images
        };
        let floats_span = docs_layout::perf::span("docs render: floats");
        let mut turned = std::mem::take(&mut self.turned_texts);
        let float_paint = floats::float_paint(
            &self.doc,
            &self.laid,
            &self.painter,
            self.geometry().visible_pages(self.laid.paged.pages.len()),
            &mut turned,
        );
        self.turned_texts = turned;
        for img in turned_text::take_evicted() {
            window.drop_image(img).ok();
        }
        let float_images = self.visible_float_images(&float_paint, window, cx);
        drop(floats_span);
        let button_span = docs_layout::perf::span("docs render: layout button");
        let float_sel = self.float_sel_rect();
        let layout_button = self.render_layout_button(cx);
        drop(button_span);
        let hf_images = {
            let _s = docs_layout::perf::span("docs render: header pictures");
            self.visible_hf_images(window, cx)
        };
        let review_span = docs_layout::perf::span("docs render: review");
        let cards = self.comment_cards();
        let (sa, sb) = self.body_sel().ordered();
        let comment_ranges = if self.markup_visible() {
            // On the visible pages.
            let shown = self
                .laid
                .paged
                .paras_on(self.geometry().visible_pages(self.laid.paged.pages.len()));
            self.doc_comment_anchors()
                .iter()
                .filter(|(_, a)| {
                    self.part.is_some()
                        || shown.is_some_and(|(lo, hi)| a.end.para >= lo && a.start.para <= hi)
                })
                .map(|(_, a)| (a.start, a.end, a.start <= sb && a.end >= sa))
                .collect()
        } else {
            Vec::new()
        };
        // Relative to the view (as the cards are placed): the viewport
        // known here can be a frame old (the Header & Footer bar just
        // closed moves it), the one painted is current.
        let origin = self.viewport.get().origin;
        let card_lines = cards
            .iter()
            .map(|c| {
                (
                    c.anchor - origin,
                    point(c.at.x, c.at.y + px(14.)) - origin,
                    c.active,
                )
            })
            .collect();
        let card_elements = self.render_cards(&cards, cx);
        let change_bars = self.change_bars();
        drop(review_span);
        if swapped {
            self.whole_out();
        }
        let _rest = docs_layout::perf::span("docs render: rest");
        if kantor_ui::spelling::enabled(cx) != self.spell.is_on()
            || (self.spell.is_on() && self.spell.flags.len() != self.doc.len())
        {
            self.refresh_spelling(cx);
        }
        // In a header, footer or note being edited: where its flagged
        // words are drawn on the pages.
        let part_misspelled: Vec<(usize, [f32; 4])> = if self.spell.is_on() && self.part.is_some() {
            self.spell_ranges_in(0..self.doc.len())
                .into_iter()
                .flat_map(|(p, r)| self.laid.selection_rects((p, r.start), (p, r.end)))
                .collect()
        } else {
            Vec::new()
        };
        let misspelled = if self.spell.is_on() && self.part.is_none() {
            let paged = &self.laid.paged;
            let visible = self.geometry().visible_pages(paged.pages.len());
            let mut paras = paged.pages[visible]
                .iter()
                .flat_map(|p| p.lines.iter().map(|l| l.para));
            let first = paras.next();
            let (lo, hi) = paras.fold((first.unwrap_or(0), first.unwrap_or(0)), |(lo, hi), p| {
                (lo.min(p), hi.max(p))
            });
            if first.is_some() {
                self.spell_ranges_in(lo..hi + 1)
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        let frame = Frame {
            laid: self.laid.clone(),
            images,
            hf_images,
            floats: float_paint,
            float_images,
            float_sel,
            float_drag: self.float_drag,
            sel: self.sel,
            code_caret: self.code_caret(),
            marked: self.marked.clone(),
            editing_hf: match self.part_target() {
                Some(part::PartTarget::Hf { kind, .. }) => Some(*kind),
                _ => None,
            },
            editing_box: match (self.part_target(), &self.part) {
                (Some(part::PartTarget::TextBox(b)), Some(s)) => {
                    part::box_item(&self.laid.floats, *b, s.page).map(|(pg, it)| (pg, it.rect))
                }
                _ => None,
            },
            zoom: self.zoom,
            scroll: self.scroll,
            focused: self.focus.is_focused(window),
            guide: self.ruler_drag.filter(|d| !d.off).map(|d| d.x),
            found: self.found.clone(),
            found_current: self.found_current,
            merge_marks: self.merge_highlights(),
            markup: if self.markup_visible() {
                review::MARKUP_W
            } else {
                0.0
            },
            comment_ranges,
            card_lines,
            change_bars,
            misspelled,
            part_misspelled,
            math_hover: self.math_hover,
            t,
            bridge: self.bridge.clone(),
            focus: self.focus.clone(),
            view: cx.entity(),
        };
        let viewport = self.viewport.clone();
        let entity = cx.entity().downgrade();
        let perf = self.perf.clone();
        let page = canvas(
            move |bounds, _, cx| {
                let old = viewport.replace(bounds);
                if viewport_needs_render(old, bounds) {
                    // Deferred: a notify made while the frame is drawing
                    // marks the view dirty but asks for no new frame (GPUI
                    // only schedules one outside the draw), so the ruler kept
                    // the old page origin until something else redrew.
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            move |bounds, _, window, cx| {
                let t = docs_layout::perf::span("docs paint");
                paint_frame(&frame, bounds, window, cx);
                drop(t);
                if let Some(p) = &perf {
                    p.painted(frame.laid.paged.pages.len());
                }
            },
        )
        .size_full();

        let area = div()
            .id("docs-page")
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .cursor(if self.brush.is_some() {
                CursorStyle::Crosshair
            } else {
                CursorStyle::IBeam
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, window, cx| {
                    let dragged = std::mem::take(&mut this.dragging);
                    this.float_mouse_up(window, cx);
                    if dragged {
                        this.paint_brush(window, cx);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, window, cx| {
                    if this.dragging && this.brush.is_some() {
                        this.dragging = false;
                        this.paint_brush(window, cx);
                    }
                }),
            )
            .on_scroll(cx.listener(Self::on_scroll))
            .child(page)
            .children(layout_button)
            .children(card_elements)
            .when(self.find.read(cx).is_open(), |el| {
                // (Its Enter goes to the next match, not into the page.)
                el.child(
                    div()
                        .key_context(POPOVER_CONTEXT)
                        .absolute()
                        .size_full()
                        .child(self.find.clone()),
                )
            })
            .context_menu({
                let view = cx.entity().downgrade();
                move |menu, _, cx| spell::context_menu(menu, &view, cx)
            });

        let root = v_flex()
            .key_context(KEY_CONTEXT)
            .when_some(self.perf.clone(), |el, p| {
                el.capture_key_down(move |ev: &KeyDownEvent, _, _| {
                    let k = &ev.keystroke;
                    let m = k.modifiers;
                    p.input(format!(
                        "key {}{}{}",
                        if m.control { "ctrl-" } else { "" },
                        if m.shift { "shift-" } else { "" },
                        k.key
                    ))
                })
            })
            .track_focus(&self.focus)
            .size_full()
            .bg(t.bg)
            .text_color(t.fg)
            .text_size(FONT_BODY);
        let root = listeners!(root, cx, [
            MoveLeft => |this, _w, cx| this.horizontal(false, false, false, cx),
            MoveRight => |this, _w, cx| this.horizontal(true, false, false, cx),
            SelectLeft => |this, _w, cx| this.horizontal(false, false, true, cx),
            SelectRight => |this, _w, cx| this.horizontal(true, false, true, cx),
            MoveWordLeft => |this, _w, cx| this.horizontal(false, true, false, cx),
            MoveWordRight => |this, _w, cx| this.horizontal(true, true, false, cx),
            SelectWordLeft => |this, _w, cx| this.horizontal(false, true, true, cx),
            SelectWordRight => |this, _w, cx| this.horizontal(true, true, true, cx),
            MoveUp => |this, _w, cx| this.vertical(false, false, cx),
            MoveDown => |this, _w, cx| this.vertical(true, false, cx),
            SelectUp => |this, _w, cx| this.vertical(false, true, cx),
            SelectDown => |this, _w, cx| this.vertical(true, true, cx),
            MoveLineStart => |this, _w, cx| this.line_edge(false, false, cx),
            MoveLineEnd => |this, _w, cx| this.line_edge(true, false, cx),
            SelectLineStart => |this, _w, cx| this.line_edge(false, true, cx),
            SelectLineEnd => |this, _w, cx| this.line_edge(true, true, cx),
            MoveDocStart => |this, _w, cx| this.move_to(Position::default(), false, cx),
            MoveDocEnd => |this, _w, cx| { let e = this.doc.end(); this.move_to(e, false, cx) },
            SelectDocStart => |this, _w, cx| this.move_to(Position::default(), true, cx),
            SelectDocEnd => |this, _w, cx| { let e = this.doc.end(); this.move_to(e, true, cx) },
            PageUp => |this, _w, cx| this.page_move(false, false, cx),
            PageDown => |this, _w, cx| this.page_move(true, false, cx),
            SelectPageUp => |this, _w, cx| this.page_move(false, true, cx),
            SelectPageDown => |this, _w, cx| this.page_move(true, true, cx),
            SelectAll => |this, _w, cx| {
                this.sel = Selection { anchor: Position::default(), head: this.doc.end() };
                cx.notify()
            },
            Collapse => |this, w, cx| {
                if this.text_menu.is_some() {
                    this.close_text_menu(w, cx);
                    return;
                }
                if this.brush.take().is_some() {
                    this.status = SharedString::default();
                    cx.notify();
                    return;
                }
                // Address Block / Greeting Line / Match Fields: Cancel.
                if let Some(m) = &mut this.mailings
                    && let Some(d) = m.dialog.take()
                {
                    if let mailings_address::AddrDialog::Match { back, .. } = d {
                        m.dialog = back.map(|b| *b);
                    }
                    cx.notify();
                    return;
                }
                if let Some(m) = &mut this.mailings
                    && m.list_open
                {
                    m.list_open = false;
                    cx.notify();
                    return;
                }
                if this.field_menu.take().is_some() {
                    this.focus(w, cx);
                    cx.notify();
                    return;
                }
                if this.cite_menu.take().is_some() {
                    this.focus(w, cx);
                    cx.notify();
                    return;
                }
                if this.thesis_dialog.take().is_some() {
                    this.focus(w, cx);
                    cx.notify();
                    return;
                }
                if this.part.is_some() {
                    match this.part_target() {
                        Some(part::PartTarget::Note { .. }) => this.leave_note_to_reference(w, cx),
                        _ => { this.leave_part(w, cx); }
                    }
                    return;
                }
                this.table_picker = None;
                this.page_menu = None;
                this.columns_menu = None;
                this.tab_menu = None;
                this.table_menu = None;
                this.split_menu = None;
                this.ruler_drag = None;
                this.text_box_edit = None;
                let h = this.sel.head;
                this.move_to(h, false, cx)
            },
            Backspace => |this, w, cx| {
                if this.code_delete(false, w, cx) { return; }
                if this.delete_selected_float(w, cx) { return; }
                let s = this.doc.backspace(this.sel);
                this.edited(s, w, cx)
            },
            Delete => |this, w, cx| {
                if this.code_delete(true, w, cx) { return; }
                if this.delete_selected_float(w, cx) { return; }
                let s = this.doc.delete_forward(this.sel);
                this.edited(s, w, cx)
            },
            DeleteWordBack => |this, w, cx| {
                if this.sel.is_empty() { this.sel.head = this.doc.prev_word_position(this.sel.head); }
                let s = this.doc.delete_selection(this.sel);
                this.edited(s, w, cx)
            },
            DeleteWordForward => |this, w, cx| {
                if this.sel.is_empty() { this.sel.head = this.doc.next_word_position(this.sel.head); }
                let s = this.doc.delete_selection(this.sel);
                this.edited(s, w, cx)
            },
            Newline => |this, w, cx| {
                let props = this.typing_props.take();
                let s = this.doc.newline(this.sel, props);
                this.marked = None;
                this.edited(s, w, cx)
            },
            LineBreak => |this, w, cx| this.insert(&docs_engine::LINE_BREAK.to_string(), w, cx),
            Tab => |this, w, cx| this.tab(false, w, cx),
            BackTab => |this, w, cx| this.tab(true, w, cx),
            ToggleBullets => |this, w, cx| this.toggle_list_doc(ListKind::Bullet, w, cx),
            ToggleNumbered => |this, w, cx| this.toggle_list_doc(ListKind::Numbered, w, cx),
            IndentList => |this, w, cx| this.list_level_doc(1, w, cx),
            OutdentList => |this, w, cx| this.list_level_doc(-1, w, cx),
            InsertTable => |this, w, cx| this.insert_table_doc(3, 3, w, cx),
            InsertImage => |this, w, cx| this.insert_image_doc(w, cx),
            InsertRowAbove => |this, w, cx| this.table_edit_doc(TableEdit::RowAbove, w, cx),
            InsertRowBelow => |this, w, cx| this.table_edit_doc(TableEdit::RowBelow, w, cx),
            InsertColumnLeft => |this, w, cx| this.table_edit_doc(TableEdit::ColumnLeft, w, cx),
            InsertColumnRight => |this, w, cx| this.table_edit_doc(TableEdit::ColumnRight, w, cx),
            DeleteRow => |this, w, cx| this.table_edit_doc(TableEdit::DeleteRow, w, cx),
            DeleteColumn => |this, w, cx| this.table_edit_doc(TableEdit::DeleteColumn, w, cx),
            DeleteTable => |this, w, cx| this.table_edit_doc(TableEdit::DeleteTable, w, cx),
            Copy => |this, w, cx| this.copy_doc(w, cx),
            Cut => |this, w, cx| this.cut_doc(w, cx),
            Paste => |this, w, cx| this.paste_doc(w, cx),
            ToggleBold => |this, w, cx| this.toggle(Toggle::Bold, w, cx),
            ToggleItalic => |this, w, cx| this.toggle(Toggle::Italic, w, cx),
            ToggleUnderline => |this, w, cx| this.toggle(Toggle::Underline, w, cx),
            LargerFont => |this, w, cx| this.step_size_doc(true, w, cx),
            SmallerFont => |this, w, cx| this.step_size_doc(false, w, cx),
            ClearFormatting => |this, w, cx| this.clear_formatting_doc(w, cx),
            FormatPainter => |this, w, cx| this.format_painter_doc(w, cx),
            StyleNormal => |this, w, cx| this.set_style_doc(None, w, cx),
            StyleHeading1 => |this, w, cx| this.set_style_doc(Some("Heading1"), w, cx),
            StyleHeading2 => |this, w, cx| this.set_style_doc(Some("Heading2"), w, cx),
            StyleHeading3 => |this, w, cx| this.set_style_doc(Some("Heading3"), w, cx),
            AlignLeft => |this, w, cx| this.set_align_doc(Align::Left, w, cx),
            AlignCenter => |this, w, cx| this.set_align_doc(Align::Center, w, cx),
            AlignRight => |this, w, cx| this.set_align_doc(Align::Right, w, cx),
            AlignJustify => |this, w, cx| this.set_align_doc(Align::Justify, w, cx),
            Undo => |this, w, cx| this.undo_doc(w, cx),
            NewComment => |this, w, cx| this.new_comment_doc(w, cx),
            ToggleTrackChanges => |this, w, cx| this.toggle_track_changes_doc(w, cx),
            InsertFootnote => |this, w, cx| this.insert_note_doc(docs_engine::NoteKind::Footnote, w, cx),
            InsertEndnote => |this, w, cx| this.insert_note_doc(docs_engine::NoteKind::Endnote, w, cx),
            UpdateFields => |this, w, cx| { this.code_to_field(); this.update_fields_doc(w, cx) },
            UpdateTable => |this, w, cx| this.update_table_doc(w, cx),
            ToggleFieldCodes => |this, _w, cx| this.toggle_field_codes_doc(cx),
            ToggleFieldCode => |this, _w, cx| this.toggle_field_code_doc(cx),
            InsertFieldChars => |this, w, cx| this.new_field_code_doc(w, cx),
            InsertColumnBreak => |this, w, cx| this.insert_column_break_doc(w, cx),
            InsertEquation => |this, w, cx| this.open_equation_doc(w, cx),
            Redo => |this, w, cx| this.redo_doc(w, cx),
            ZoomIn => |this, _w, cx| this.zoom_by(ZOOM_STEP, cx),
            ZoomOut => |this, _w, cx| this.zoom_by(1.0 / ZOOM_STEP, cx),
            ZoomReset => |this, _w, cx| this.set_zoom(1.0, cx),
        ]);
        use kantor_ui::find_bar as fb;
        root.on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::save_as))
            .on_action(cx.listener(Self::export_pdf))
            .on_action(cx.listener(|this, _: &fb::OpenFind, w, cx| this.open_find(false, w, cx)))
            .on_action(cx.listener(|this, _: &fb::OpenReplace, w, cx| this.open_find(true, w, cx)))
            .on_action(cx.listener(|this, _: &fb::FindNext, w, cx| this.find_next_doc(true, w, cx)))
            .on_action(
                cx.listener(|this, _: &fb::FindPrev, w, cx| this.find_next_doc(false, w, cx)),
            )
            .children(kantor_ui::ribbon::own_toolbar(cx).then(|| toolbar::render(self, cx)))
            .children(self.render_banner(&t))
            .children(self.render_hf_menu(cx))
            .children(self.render_mailings_bar(cx))
            .children(self.render_ruler(cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .child(area.h_full().min_w_0())
                    .children(self.render_thesis_panel(cx)),
            )
            .children(self.render_table_picker(cx))
            .children(self.render_page_menu(cx))
            .children(self.render_columns_menu(cx))
            .children(self.render_tab_menu(cx))
            .children(self.render_table_menu(cx))
            .children(self.render_split_menu(cx))
            .children(self.render_text_menu(cx))
            .children(self.render_text_box_menu(cx))
            .children(self.render_field_menu(cx))
            .children(self.render_cite_menu(cx))
            .children(self.render_thesis_dialog(cx))
            .children(self.render_equation())
            .children(self.render_recipients(cx))
            .children(self.render_address_dialog(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use docs_engine::Paragraph;
    use docs_pdf::build as blocks;

    fn laid(doc: &Document) -> (Vec<docs_layout::Paragraph>, PagedDocument) {
        let mut engine = Engine::new();
        let (paras, _, _) = blocks::build(doc);
        let paged = docs_pdf::lay_out(doc, &mut engine).paged;
        (paras, paged)
    }

    /// While the rest of a long document is laid out, the status bar shows
    /// the pages counted so far and that it's still counting (the estimate
    /// the page list makes room for isn't shown).
    #[std::prelude::v1::test]
    fn status_bar_says_when_pages_are_still_counted() {
        assert_eq!(
            location_text(3, 12, true, "9 words"),
            "Page 3 of 12, counting… · 9 words"
        );
        assert_eq!(
            location_text(3, 1087, false, "9 words"),
            "Page 3 of 1087 · 9 words"
        );
        // The caret's page is never past the count.
        assert_eq!(
            location_text(14, 12, true, "9 words"),
            "Page 14 of 14, counting… · 9 words"
        );
    }

    /// Enter and Tab in a popover's or the Header & Footer bar's text box
    /// stay there: they used to split the paragraph at the caret too.
    #[std::prelude::v1::test]
    fn popover_keys_stay_out_of_the_page() {
        let keymap = Keymap::new(key_bindings());
        let in_popover = [
            KeyContext::parse(KEY_CONTEXT).unwrap(),
            KeyContext::parse(POPOVER_CONTEXT).unwrap(),
        ];
        let first = |ctx: &[KeyContext], key: &'static str| {
            let ks = Keystroke::parse(key).unwrap();
            let (b, _) = keymap.bindings_for_input(&[ks], ctx);
            b.first().map(|b| b.action().name())
        };
        assert_eq!(first(&in_popover, "enter"), Some(PopoverKey.name()));
        assert_eq!(first(&in_popover, "tab"), Some(PopoverKey.name()));
        // Esc still closes it (the page's Collapse).
        assert_eq!(first(&in_popover, "escape"), Some(Collapse.name()));
        let on_page = [KeyContext::parse(KEY_CONTEXT).unwrap()];
        assert_eq!(first(&on_page, "enter"), Some(Newline.name()));
        assert_eq!(first(&on_page, "alt-f9"), Some(ToggleFieldCodes.name()));
        assert_eq!(first(&on_page, "shift-f9"), Some(ToggleFieldCode.name()));
    }

    #[std::prelude::v1::test]
    fn new_document_lays_out_one_a4_page_with_a_caret() {
        let doc = Document::new();
        let (paras, paged) = laid(&doc);
        assert_eq!(paged.pages.len(), 1);
        assert!((paged.setup.width - 793.7).abs() < 0.1, "A4 from twips");
        assert_eq!(paras[0].size_pt, 11.0);
        let c = paged.caret(0, 0).expect("caret in an empty document");
        assert!(c.height > 10.0 && c.height < 25.0, "{c:?}");
    }

    #[std::prelude::v1::test]
    fn runs_resolve_to_spans_and_keys_track_content() {
        let mut doc = Document::from_paragraphs(vec![
            Paragraph::new("Judul").with_style("Heading1"),
            Paragraph::new("satu\tdua"),
        ]);
        let end = doc.end();
        doc.insert_text(
            Selection::caret(end),
            " tebal",
            Some(RunProps {
                bold: Some(true),
                ..RunProps::default()
            }),
        );
        let (paras, paged) = laid(&doc);
        assert_eq!(paras[0].spans[0].size_pt, Some(16.0));
        assert_eq!(
            paras[1].text, "satu\tdua tebal",
            "tabs are the layout's job"
        );
        assert!(paras[1].spans.iter().any(|s| s.bold));
        assert!(!paged.glyph_runs(0).is_empty());
        let w = paged.setup.content_width();
        use docs_pdf::cache::layout_key;
        assert_eq!(layout_key(&paras[1], w), layout_key(&paras[1].clone(), w));
        assert_ne!(layout_key(&paras[0], w), layout_key(&paras[1], w));
        assert_ne!(layout_key(&paras[1], w), layout_key(&paras[1], w + 1.0));
    }

    #[std::prelude::v1::test]
    fn pictures_tables_and_lists_reach_the_page() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(200u32.to_be_bytes());
        png.extend(100u32.to_be_bytes());
        png.extend([8, 6, 0, 0, 0]);
        let mut doc = Document::new();
        let c = doc.insert_text(Selection::default(), "Lihat ", None);
        doc.insert_image(c, png, "grafik.png").unwrap();
        doc.toggle_list(Selection::caret(Position::new(0, 0)), ListKind::Bullet);
        doc.insert_table(Selection::caret(doc.end()), 2, 2);
        let (_, paged) = laid(&doc);
        let objects = paged.objects(0);
        assert_eq!(objects.len(), 1);
        assert_eq!(objects[0].kind, ObjectKind::Image);
        assert!((objects[0].rect[2] - 200.0).abs() < 0.5, "{:?}", objects[0]);
        assert!(!paged.pages[0].rules.is_empty(), "table borders");
        assert!(
            paged
                .glyph_runs(0)
                .iter()
                .any(|r| r.source == RunSource::Marker),
            "bullet drawn"
        );
    }

    #[std::prelude::v1::test]
    fn counts_read_like_a_status_bar() {
        assert_eq!(
            count_text((1234, 6789), None),
            "1,234 words · 6,789 characters"
        );
        assert_eq!(count_text((1, 1), None), "1 word · 1 character");
        assert_eq!(
            count_text((1234, 6789), Some((12, 60))),
            "12 of 1,234 words · 60 characters"
        );
    }

    #[std::prelude::v1::test]
    fn geometry_round_trips_and_culls_pages() {
        let g = Geometry {
            origin: point(px(100.), px(50.)),
            size: size(px(1000.), px(800.)),
            zoom: 1.5,
            scroll: point(0., 1500.),
            boxes: Rc::new(PageBoxes::new(vec![(793.7, 1122.5); 10])),
            markup: 0.0,
        };
        let p = g.page_to_screen(1, 120.0, 300.0);
        let (page, x, y) = g.screen_to_page(p, 10);
        assert_eq!(page, 1);
        assert!((x - 120.0).abs() < 0.01 && (y - 300.0).abs() < 0.01);
        let vis = g.visible_pages(10);
        assert!(vis.contains(&1) && !vis.contains(&5), "{vis:?}");
    }

    #[std::prelude::v1::test]
    fn a_resized_page_area_renders_the_ruler_again() {
        // The page area first painted 1400 px wide, then 930 px (a panel
        // beside it): the ruler (placed at render) needs the new width.
        let at = |w: f32| Geometry {
            origin: point(px(0.), px(80.)),
            size: size(px(w), px(800.)),
            zoom: 1.0,
            scroll: point(0., 0.),
            boxes: Rc::new(PageBoxes::new(vec![(793.7, 1122.5)])),
            markup: 0.0,
        };
        let (wide, narrow) = (at(1400.), at(930.));
        // A ruler from the old size is off by half the change.
        assert!((wide.page_x(0) - narrow.page_x(0) - 235.0).abs() < 0.01);
        let b = |g: &Geometry| Bounds::new(g.origin, g.size);
        assert!(viewport_needs_render(b(&wide), b(&narrow)));
        // First paint.
        assert!(viewport_needs_render(Bounds::default(), b(&wide)));
        // Moved only (the Header & Footer bar closing): the ruler's page
        // x doesn't depend on the origin, nothing to redo.
        let mut moved = b(&wide);
        moved.origin.y = px(40.);
        assert!(!viewport_needs_render(b(&wide), moved));
        assert!(!viewport_needs_render(b(&wide), b(&wide)));
    }

    #[std::prelude::v1::test]
    fn geometry_with_a_landscape_page() {
        let g = Geometry {
            origin: point(px(0.), px(0.)),
            size: size(px(2000.), px(800.)),
            zoom: 1.0,
            scroll: point(0., 0.),
            boxes: Rc::new(PageBoxes::new(vec![
                (793.7, 1122.5),
                (1122.5, 793.7),
                (793.7, 1122.5),
            ])),
            markup: 0.0,
        };
        // Pages are centred: the landscape one starts further left.
        assert!(g.page_x(1) < g.page_x(0));
        let p = g.page_to_screen(2, 10.0, 20.0);
        assert_eq!(g.screen_to_page(p, 3).0, 2);
        let below = g.page_to_screen(1, 10.0, 700.0);
        let (page, _, y) = g.screen_to_page(below, 3);
        assert_eq!(page, 1);
        assert!((y - 700.0).abs() < 0.01);
        assert!((g.content_h() - (PAGE_GAP * 4.0 + 1122.5 * 2.0 + 793.7)).abs() < 0.01);
    }
}
