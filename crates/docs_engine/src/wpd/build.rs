//! WordPerfect's running codes → the document tree of [`crate::rtf`].
//!
//! A WordPerfect document is one stream of text and codes that change
//! things from there on. [`Builder`] keeps the current state and cuts the
//! stream into paragraphs, tables and sections. Positions are WordPerfect
//! units (1200 to the inch) from the edges of the paper until a section is
//! complete: only then are the margins Word needs known.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::rtf::parse::{
    Block, Brdr, CFmt, CellDef, Font, Frame, FrameBody, HfType, Inline, PFmt, Para, Parsed, Row,
    RowDef, SectFmt, TabStop,
};

/// WordPerfect units per inch.
pub const INCH: i32 = 1200;
/// Paragraphs and table cells one file may make (far above real files; a
/// damaged one can't fill the memory).
const MAX_PARAS: usize = 1_000_000;
const MAX_CELLS: usize = 300_000;
/// Sub-documents (notes, headers, boxes) inside each other.
const MAX_DEPTH: usize = 4;

/// WordPerfect units → twips.
pub fn tw(wpu: i32) -> i32 {
    (f64::from(wpu) * 1.2).round() as i32
}

/// WordPerfect units → EMU.
pub fn emu(wpu: i32) -> i64 {
    i64::from(wpu) * 762
}

pub mod attr {
    pub const EXTRA_LARGE: u32 = 1;
    pub const VERY_LARGE: u32 = 1 << 1;
    pub const LARGE: u32 = 1 << 2;
    pub const SMALL: u32 = 1 << 3;
    pub const FINE: u32 = 1 << 4;
    pub const SUPER: u32 = 1 << 5;
    pub const SUB: u32 = 1 << 6;
    pub const ITALIC: u32 = 1 << 8;
    pub const REDLINE: u32 = 1 << 10;
    pub const DOUBLE_UNDERLINE: u32 = 1 << 11;
    pub const BOLD: u32 = 1 << 12;
    pub const STRIKE: u32 = 1 << 13;
    pub const UNDERLINE: u32 = 1 << 14;
    pub const SMALL_CAPS: u32 = 1 << 15;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabKind {
    Left,
    Center,
    Right,
    Decimal,
    /// Centred between the margins, whatever the tab stops are.
    CenterMargins,
    /// Against the right margin.
    FlushRight,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    /// From the paper's left edge, or from the left margin
    /// ([`Layout::tabs_relative`]).
    pub pos: i32,
    pub kind: TabKind,
    pub leader: Option<&'static str>,
}

/// How characters look.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub attrs: u32,
    /// Attributes of the table cell or column.
    pub cell_attrs: u32,
    pub font: i32,
    /// The font itself is bold or italic ("Times Roman Bold").
    pub font_bold: bool,
    pub font_italic: bool,
    /// Points.
    pub size: f64,
    pub color: Option<[u8; 3]>,
    pub highlight: Option<[u8; 3]>,
}

/// How paragraphs are laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Word `w:jc` value; `None` for left.
    pub align: Option<&'static str>,
    /// Margins from the paper's edges.
    pub left: i32,
    pub right: i32,
    /// WordPerfect 6 paragraph margin adjustments.
    pub adjust_left: i32,
    pub adjust_right: i32,
    pub first_line: i32,
    pub spacing: f64,
    /// Space after a paragraph: lines of the font beyond 1, and units.
    pub after_lines: f64,
    pub after: i32,
    pub tabs: Vec<Stop>,
    pub tabs_relative: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            align: None,
            left: INCH,
            right: INCH,
            adjust_left: 0,
            adjust_right: 0,
            first_line: 0,
            spacing: 1.0,
            after_lines: 1.0,
            after: 0,
            tabs: Vec::new(),
            tabs_relative: false,
        }
    }
}

/// Which pages a header or footer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occurs {
    All,
    Odd,
    Even,
}

/// What a page looks like (paper, headers, columns).
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub width: i32,
    pub height: i32,
    pub landscape: bool,
    pub top: i32,
    pub bottom: i32,
    /// Header A, header B, footer A, footer B.
    pub hf: [Option<(Occurs, Vec<Block>)>; 4],
    /// WordPerfect's page number position (0 none, 1–4 and 9 top, 5–8 and
    /// 10 bottom).
    pub number_pos: u8,
    pub number_fmt: Option<&'static str>,
    /// Left out on this page only: bit 0 the page number, bits 2–5 the
    /// headers and footers in [`Self::hf`]'s order.
    pub suppress: u8,
    pub number_start: Option<i32>,
    pub columns: i32,
    pub column_gap: i32,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            width: 10200,
            height: 13200,
            landscape: false,
            top: INCH,
            bottom: INCH,
            hf: [None, None, None, None],
            number_pos: 0,
            number_fmt: None,
            suppress: 0,
            number_start: None,
            columns: 1,
            column_gap: 600,
        }
    }
}

impl Page {
    /// Set the paper size (ignored when it makes no sense).
    pub fn paper(&mut self, width: i32, height: i32, landscape: bool) {
        let ok = INCH..=48 * INCH;
        if ok.contains(&width) && ok.contains(&height) {
            // Some versions give the sheet, others the turned page.
            let turn = landscape && width < height;
            (self.width, self.height) = if turn {
                (height, width)
            } else {
                (width, height)
            };
            self.landscape = landscape;
        }
    }
}

/// A table cell as the codes give it.
#[derive(Clone, Copy, Debug)]
pub struct CellSpec {
    pub col_span: usize,
    pub row_span: usize,
    /// Lines switched off: left 1, right 2, top 4, bottom 8.
    pub no_border: u8,
    pub fill: Option<[u8; 3]>,
    pub valign: Option<&'static str>,
    pub attrs: Option<u32>,
    /// WordPerfect justification code.
    pub just: Option<u8>,
}

impl Default for CellSpec {
    fn default() -> Self {
        Self {
            col_span: 1,
            row_span: 1,
            no_border: 0,
            fill: None,
            valign: None,
            attrs: None,
            just: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Column {
    pub width: i32,
    pub attrs: u32,
    pub just: u8,
}

struct Table {
    /// Column edges from the paper's left edge.
    edges: Vec<i32>,
    cols: Vec<Column>,
    rows: Vec<Row>,
    /// The row being filled: definition, cells, next free column.
    row: Option<(RowDef, Vec<Vec<Para>>, usize)>,
    /// Per column: rows still covered by a cell from above, its span and
    /// definition.
    covered: Vec<Option<(usize, usize, CellDef)>>,
    /// Paragraphs of the open cell and its left edge.
    cell: Option<(Vec<Para>, i32)>,
    /// Lines switched off, per row and column edge.
    outer: Layout,
    outer_attrs: u32,
}

/// The paragraph being filled.
struct Open {
    inl: Vec<Inline>,
    lay: Layout,
    /// Left edge of the text and of the first line, from the paper's edge.
    left: i32,
    start: i32,
    right: i32,
    /// Where the last tab went.
    x: i32,
    align: Option<&'static str>,
    stops: Vec<Stop>,
    /// A tab without a known position: all the layout's stops are needed.
    all_stops: bool,
    page_break: bool,
}

/// One stream of text: the body, or a header, note or box.
struct Flow {
    blocks: Vec<Block>,
    open: Option<Open>,
    look: Look,
    lay: Layout,
    table: Option<Table>,
    body: bool,
    /// The next text starts a new paragraph.
    split: bool,
    pending_page: bool,
    pending_column: bool,
}

/// The section being filled.
struct Section {
    page: Page,
    brk: &'static str,
    /// Its first block.
    first: usize,
    min_left: i32,
    min_right: i32,
}

pub struct Builder {
    f: Flow,
    stack: Vec<Flow>,
    /// The page as the codes read so far describe it.
    page: Page,
    page_dirty: bool,
    sec: Section,
    /// The side margins of the page's first section.
    margins: Option<(i32, i32)>,
    facing: bool,
    fonts: BTreeMap<i32, Font>,
    font_ids: HashMap<String, i32>,
    colors: Vec<Option<[u8; 3]>>,
    pub notes: BTreeSet<&'static str>,
    paras: usize,
    cells: usize,
    default_look: Look,
}

fn just_code(code: u8) -> Option<&'static str> {
    match code {
        1 => Some("both"),
        2 => Some("center"),
        3 => Some("right"),
        4 => Some("distribute"),
        _ => None,
    }
}

impl Builder {
    pub fn new(font: &str, size: f64) -> Self {
        let mut fonts = BTreeMap::new();
        fonts.insert(
            0,
            Font {
                name: font.to_owned(),
                charset: 0,
            },
        );
        let look = Look {
            attrs: 0,
            cell_attrs: 0,
            font: 0,
            font_bold: false,
            font_italic: false,
            size,
            color: None,
            highlight: None,
        };
        Self {
            f: Flow::new(look.clone(), Layout::default(), true),
            stack: Vec::new(),
            page: Page::default(),
            page_dirty: false,
            sec: Section {
                page: Page::default(),
                brk: "nextPage",
                first: 0,
                min_left: i32::MAX,
                min_right: i32::MAX,
            },
            margins: None,
            facing: false,
            fonts,
            font_ids: HashMap::from([(font.to_owned(), 0)]),
            colors: vec![None],
            notes: BTreeSet::new(),
            paras: 0,
            cells: 0,
            default_look: look,
        }
    }

    /// Too much came out of the file: the rest is left out.
    pub fn full(&self) -> bool {
        self.paras >= MAX_PARAS || self.cells >= MAX_CELLS
    }

    // ── state changes ────────────────────────────────────────────────────

    pub fn look(&mut self) -> &mut Look {
        &mut self.f.look
    }

    pub fn attr(&mut self, bit: u8, on: bool) {
        if bit < 16 {
            if on {
                self.f.look.attrs |= 1 << bit;
            } else {
                self.f.look.attrs &= !(1 << bit);
            }
        }
    }

    pub fn font(&mut self, name: &str, bold: bool, italic: bool) {
        let next = self.fonts.len() as i32;
        let id = *self.font_ids.entry(name.to_owned()).or_insert(next);
        if id == next {
            self.fonts.insert(
                id,
                Font {
                    name: name.to_owned(),
                    charset: 0,
                },
            );
        }
        let look = &mut self.f.look;
        (look.font, look.font_bold, look.font_italic) = (id, bold, italic);
    }

    /// Change the paragraph layout. A paragraph that only has codes so far
    /// follows; one with text keeps its look, and with `split` the text
    /// after the code starts a new one (as WordPerfect does).
    pub fn set_layout(&mut self, split: bool, change: impl FnOnce(&mut Layout)) {
        let old = self.f.lay.clone();
        change(&mut self.f.lay);
        if self.f.lay == old {
            return;
        }
        if let Some(o) = &mut self.f.open {
            if o.inl.is_empty() {
                let untouched =
                    o.left == old.left + old.adjust_left && o.start == o.left + old.first_line;
                o.lay = self.f.lay.clone();
                if untouched {
                    o.left = o.lay.left + o.lay.adjust_left;
                    o.start = o.left + o.lay.first_line;
                    o.x = o.start;
                    o.right = o.lay.right + o.lay.adjust_right;
                }
            } else if split {
                self.f.split = true;
            }
        }
    }

    pub fn justify(&mut self, code: u8) {
        self.set_layout(true, |l| l.align = just_code(code));
    }

    /// Nothing is on the page yet (as far as the codes say).
    fn at_page_top(&self) -> bool {
        self.f.body
            && self.f.table.is_none()
            && self.f.open.as_ref().is_none_or(|o| o.inl.is_empty())
            && (self.f.blocks.len() == self.sec.first || self.f.pending_page)
    }

    pub fn set_page(&mut self, change: impl FnOnce(&mut Page)) {
        // Page codes in headers, notes and boxes mean nothing here.
        if !self.f.body {
            return;
        }
        change(&mut self.page);
        self.page_dirty = true;
    }

    /// Leave headers, footers or the page number out on this page.
    pub fn suppress(&mut self, bits: u8) {
        // Further down the page there is no telling which page it is on.
        if self.at_page_top() {
            self.set_page(|p| p.suppress |= bits & 0b11_1101);
        }
    }

    pub fn columns(&self) -> i32 {
        self.page.columns
    }

    pub fn text_width(&self) -> i32 {
        (self.page.width - self.f.lay.left - self.f.lay.right).max(INCH / 4)
    }

    // ── text ─────────────────────────────────────────────────────────────

    fn color_id(&mut self, rgb: [u8; 3]) -> i32 {
        if let Some(i) = self.colors.iter().position(|c| *c == Some(rgb)) {
            return i as i32;
        }
        // Real files use a handful of colours.
        if self.colors.len() >= 4096 {
            return 0;
        }
        self.colors.push(Some(rgb));
        self.colors.len() as i32 - 1
    }

    fn char_format(&mut self) -> CFmt {
        let l = self.f.look.clone();
        let a = l.attrs | l.cell_attrs;
        let scale = if a & attr::EXTRA_LARGE != 0 {
            2.0
        } else if a & attr::VERY_LARGE != 0 {
            1.5
        } else if a & attr::LARGE != 0 {
            1.2
        } else if a & attr::SMALL != 0 {
            0.8
        } else if a & attr::FINE != 0 {
            0.6
        } else {
            1.0
        };
        let color = if a & attr::REDLINE != 0 {
            self.color_id([0xFF, 0x33, 0x33])
        } else {
            match l.color {
                Some([0, 0, 0]) | None => 0,
                Some(rgb) => self.color_id(rgb),
            }
        };
        let bg = l.highlight.map_or(0, |rgb| self.color_id(rgb));
        CFmt {
            bold: a & attr::BOLD != 0 || l.font_bold,
            italic: a & attr::ITALIC != 0 || l.font_italic,
            ul: if a & attr::DOUBLE_UNDERLINE != 0 {
                Some("double")
            } else if a & attr::UNDERLINE != 0 {
                Some("single")
            } else {
                None
            },
            strike: a & attr::STRIKE != 0,
            scaps: a & attr::SMALL_CAPS != 0,
            size: ((l.size * scale * 2.0).round() as i32).clamp(2, 800),
            font: Some(l.font),
            color,
            bg,
            valign: if a & attr::SUPER != 0 {
                1
            } else if a & attr::SUB != 0 {
                -1
            } else {
                0
            },
            ..CFmt::default()
        }
    }

    /// The open paragraph, started when there is none.
    fn open(&mut self) -> &mut Open {
        if self.f.split {
            self.f.split = false;
            if self.f.open.as_ref().is_some_and(|o| !o.inl.is_empty()) {
                self.end_paragraph();
            }
        }
        if self.f.open.is_none() {
            self.sync_section();
            let f = &mut self.f;
            let lay = f.lay.clone();
            let left = lay.left + lay.adjust_left;
            let start = left + lay.first_line;
            let page_break = std::mem::take(&mut f.pending_page);
            let mut inl = Vec::new();
            if std::mem::take(&mut f.pending_column) {
                inl.push(Inline::ColumnBreak);
            }
            f.open = Some(Open {
                inl,
                left,
                start,
                right: lay.right + lay.adjust_right,
                x: start,
                align: None,
                stops: Vec::new(),
                all_stops: false,
                page_break,
                lay,
            });
        }
        self.f.open.as_mut().expect("opened above")
    }

    /// Whether text goes somewhere: in a table only into its cells.
    fn cell_ready(&mut self, blank: bool) -> bool {
        if self.f.table.as_ref().is_some_and(|t| t.cell.is_none()) {
            if blank {
                return false;
            }
            self.cell(CellSpec::default());
        }
        true
    }

    pub fn text(&mut self, ch: char) {
        if !self.cell_ready(ch.is_whitespace()) {
            return;
        }
        let c = self.char_format();
        let o = self.open();
        if let Some(Inline::Text(t, last)) = o.inl.last_mut()
            && *last == c
        {
            t.push(ch);
        } else {
            o.inl.push(Inline::Text(ch.into(), c));
        }
    }

    pub fn str(&mut self, s: &str) {
        for ch in s.chars() {
            self.text(ch);
        }
    }

    pub fn push(&mut self, make: impl FnOnce(CFmt) -> Inline) {
        if self.cell_ready(false) {
            let c = self.char_format();
            self.open().inl.push(make(c));
        }
    }

    /// A page number (`PAGE`) or page count (`NUMPAGES`) that stays live.
    pub fn field(&mut self, instr: &'static str) {
        self.push(|c| Inline::Field {
            instr: instr.to_owned(),
            shown: "1".to_owned(),
            c,
        });
    }

    /// A tab position as given by the file, if it can be right here.
    fn known(&self, pos: Option<i32>) -> Option<i32> {
        let mut pos = pos.filter(|p| (1..0xFFFE).contains(p))?;
        if let Some(t) = &self.f.table {
            let (_, left) = t.cell.as_ref()?;
            pos -= left;
            return (pos > 0 && pos < self.page.width).then_some(pos);
        }
        if self.page.columns > 1 && self.f.body {
            let width = self.text_width();
            let step = (width + self.page.column_gap) / self.page.columns.max(1);
            if step > 0 {
                pos = self.f.lay.left + (pos - self.f.lay.left).rem_euclid(step);
            }
        }
        (pos < self.page.width.max(INCH)).then_some(pos)
    }

    /// The next tab stop right of `x` (every half inch without a ruler).
    fn next_stop(o: &Open, x: i32) -> i32 {
        let base = if o.lay.tabs_relative { o.lay.left } else { 0 };
        o.lay
            .tabs
            .iter()
            .map(|t| t.pos + base)
            .filter(|p| *p > x)
            .min()
            .unwrap_or_else(|| {
                let from = x - o.lay.left;
                o.lay.left + (from.div_euclid(600) + 1) * 600
            })
    }

    /// The page's text edges here: left, and right from the left edge.
    fn text_edges(&self) -> (i32, i32) {
        match &self.f.table {
            Some(t) => {
                let left = t.cell.as_ref().map_or(0, |(_, l)| *l);
                let right = t.edges.iter().find(|e| **e > left).copied();
                (0, right.unwrap_or(left + INCH) - left)
            }
            None => (self.f.lay.left, self.page.width - self.f.lay.right),
        }
    }

    pub fn tab(&mut self, kind: TabKind, pos: Option<i32>, leader: Option<&'static str>) {
        if !self.cell_ready(false) {
            return;
        }
        let pos = self.known(pos);
        let (left, right) = self.text_edges();
        let c = self.char_format();
        let o = self.open();
        let special = match kind {
            TabKind::CenterMargins => Some(("center", (left + right) / 2, TabKind::Center)),
            TabKind::FlushRight => Some(("right", right, TabKind::Right)),
            _ => None,
        };
        if let Some((align, at, stop)) = special {
            if o.inl.is_empty() && o.align.is_none() && leader.is_none() {
                // The whole line is centred or against the margin.
                o.align = Some(align);
                return;
            }
            if let Some(was) = o.align.take() {
                // It wasn't: "centred" is followed by "flush right".
                let (at, stop) = if was == "center" {
                    ((left + right) / 2, TabKind::Center)
                } else {
                    (right, TabKind::Right)
                };
                o.inl.insert(0, Inline::Tab(c.clone()));
                o.stops.push(Stop {
                    pos: at,
                    kind: stop,
                    leader: None,
                });
            }
            o.inl.push(Inline::Tab(c));
            o.stops.push(Stop {
                pos: at,
                kind: stop,
                leader,
            });
            o.x = at;
            return;
        }
        o.inl.push(Inline::Tab(c));
        match pos {
            Some(pos) => {
                o.stops.push(Stop { pos, kind, leader });
                o.x = pos;
            }
            None => {
                o.all_stops = true;
                o.x = Self::next_stop(o, o.x);
            }
        }
    }

    /// `Indent` (F4): the paragraph's text moves to the next tab stop; with
    /// `both` its right side moves in as much.
    pub fn indent(&mut self, both: bool, pos: Option<i32>) {
        if !self.cell_ready(false) {
            return;
        }
        let pos = self.known(pos);
        let limit = self.page.width - INCH / 2;
        let c = self.char_format();
        let o = self.open();
        let at = pos
            .filter(|p| *p > o.left.min(o.start))
            .unwrap_or_else(|| Self::next_stop(o, o.x));
        if at >= limit - o.right {
            o.inl.push(Inline::Tab(c));
            o.all_stops = true;
            return;
        }
        let by = at - o.left;
        if o.inl.is_empty() && o.align.is_none() {
            o.start = at + (o.start - o.left).min(0);
        } else {
            // "1.", Indent, text: a hanging indent.
            o.inl.push(Inline::Tab(c));
        }
        if both {
            o.right += by.max(0);
        }
        o.left = at;
        o.x = at;
    }

    /// Back tab: the first line starts one stop further left.
    pub fn back_tab(&mut self, pos: Option<i32>) {
        if !self.cell_ready(false) {
            return;
        }
        let pos = self.known(pos);
        let o = self.open();
        if o.inl.is_empty() {
            o.start = pos.filter(|p| *p < o.start).unwrap_or(o.start - 600).max(0);
            o.x = o.start;
        }
    }

    pub fn line_break(&mut self) {
        self.push(Inline::Break);
    }

    // ── paragraphs ───────────────────────────────────────────────────────

    /// A hard return.
    pub fn end_line(&mut self) {
        if !self.cell_ready(true) {
            return;
        }
        // A pending split and a hard return are one line end.
        self.f.split = false;
        self.open();
        self.end_paragraph();
    }

    /// Finish the open paragraph, if there is one.
    fn end_paragraph(&mut self) {
        if self.f.open.is_none() {
            return;
        }
        let mark = self.char_format();
        let Some(o) = self.f.open.take() else { return };
        self.paras += 1;
        let in_cell = self.f.table.is_some();
        if self.f.body && !in_cell && !o.inl.is_empty() {
            self.sec.min_left = self.sec.min_left.min(o.lay.left);
            self.sec.min_right = self.sec.min_right.min(o.lay.right);
        }
        let align = o.align.or(o.lay.align);
        // A centred line is centred between the margins, not the indents.
        let start = if o.align.is_some() { o.left } else { o.start };
        let base = if o.lay.tabs_relative { o.lay.left } else { 0 };
        let mut stops: Vec<Stop> = o.stops;
        if o.all_stops {
            stops.extend(o.lay.tabs.iter().map(|t| Stop {
                pos: t.pos + base,
                ..*t
            }));
            // Word has no half-inch stops before the last one set.
            if o.lay.tabs.is_empty()
                && let Some(last) = stops.iter().map(|s| s.pos).max()
            {
                let every = (1..)
                    .map(|k| o.lay.left + 600 * k)
                    .take_while(|p| *p < last);
                let more: Vec<Stop> = every
                    .take(64)
                    .map(|pos| Stop {
                        pos,
                        kind: TabKind::Left,
                        leader: None,
                    })
                    .collect();
                stops.extend(more);
            }
        }
        stops.sort_by_key(|s| s.pos);
        stops.dedup_by_key(|s| s.pos);
        // The hanging indent is a tab stop itself.
        stops.retain(|s| !(s.pos == o.left && s.kind == TabKind::Left && start < o.left));
        let after = tw(o.lay.after)
            + ((o.lay.after_lines - 1.0).clamp(0.0, 20.0) * f64::from(mark.size) * 10.0) as i32;
        let p = PFmt {
            align,
            li: tw(o.left),
            ri: tw(o.right),
            fi: tw(start - o.left),
            sa: after.clamp(0, 31_680),
            sl: if (o.lay.spacing - 1.0).abs() < 0.005 {
                0
            } else {
                ((o.lay.spacing * 240.0).round() as i32).clamp(24, 31_680)
            },
            slmult: true,
            pagebb: o.page_break,
            tabs: stops
                .iter()
                .map(|s| TabStop {
                    pos: tw(s.pos),
                    kind: match s.kind {
                        TabKind::Center | TabKind::CenterMargins => "center",
                        TabKind::Right | TabKind::FlushRight => "right",
                        TabKind::Decimal => "decimal",
                        TabKind::Left => "left",
                    },
                    leader: s.leader,
                })
                .collect(),
            ..PFmt::default()
        };
        let para = Para {
            p,
            inl: o.inl,
            sect: None,
            mark: Some(Box::new(mark)),
        };
        match &mut self.f.table {
            Some(t) => {
                if let Some((paras, _)) = &mut t.cell {
                    paras.push(para);
                }
            }
            None => self.f.blocks.push(Block::Para(para)),
        }
    }

    /// A hard page break.
    pub fn page_break(&mut self) {
        if !self.f.body || self.f.table.is_some() {
            return;
        }
        self.f.split = false;
        if self.f.open.as_ref().is_some_and(|o| !o.inl.is_empty()) || self.f.pending_page {
            // Two breaks in a row leave an empty page.
            self.open();
            self.end_paragraph();
        }
        self.f.open = None;
        self.f.pending_page = true;
    }

    pub fn column_break(&mut self) {
        if self.page.columns <= 1 {
            self.page_break();
        } else if self.f.table.is_none() {
            self.f.split = false;
            self.end_paragraph();
            self.f.pending_column = true;
        }
    }

    // ── tables ───────────────────────────────────────────────────────────

    /// `position`: 0 left margin, 1 right margin, 2 centred, 3 full width,
    /// 4 at `offset` from the paper's edge.
    pub fn start_table(&mut self, position: u8, offset: i32, mut cols: Vec<Column>) {
        self.end_table();
        if self.f.open.as_ref().is_some_and(|o| !o.inl.is_empty()) {
            self.end_paragraph();
        }
        self.f.open = None;
        self.f.split = false;
        self.sync_section();
        cols.truncate(64);
        cols.retain(|c| c.width > 0);
        if cols.is_empty() {
            return;
        }
        if std::mem::take(&mut self.f.pending_page) {
            self.f.blocks.push(Block::Para(Para {
                inl: vec![Inline::PageBreak],
                ..Para::default()
            }));
        }
        let lay = &self.f.lay;
        let total: i32 = cols.iter().map(|c| c.width).sum();
        let room = (self.page.width - lay.left - lay.right).max(INCH / 2);
        let left = match position & 7 {
            1 => self.page.width - lay.right - total,
            2 => lay.left + (room - total) / 2,
            3 => {
                for c in &mut cols {
                    c.width =
                        (i64::from(c.width) * i64::from(room) / i64::from(total)).max(1) as i32;
                }
                lay.left
            }
            4 if offset > 0 && offset < self.page.width => offset,
            _ => lay.left,
        };
        if self.f.body {
            self.sec.min_left = self.sec.min_left.min(lay.left);
            self.sec.min_right = self.sec.min_right.min(lay.right);
        }
        let mut edges = vec![left];
        for c in &cols {
            edges.push(edges.last().copied().unwrap_or(left) + c.width);
        }
        self.f.table = Some(Table {
            covered: vec![None; cols.len()],
            edges,
            cols,
            rows: Vec::new(),
            row: None,
            cell: None,
            outer: self.f.lay.clone(),
            outer_attrs: self.f.look.cell_attrs,
        });
    }

    fn close_cell(&mut self) {
        if self.f.table.as_ref().is_some_and(|t| t.cell.is_some()) {
            self.f.split = false;
            self.end_paragraph();
        }
        if let Some(t) = &mut self.f.table
            && let Some((mut paras, _)) = t.cell.take()
            && let Some((_, cells, _)) = &mut t.row
        {
            if paras.is_empty() {
                paras.push(Para::default());
            }
            cells.push(paras);
        }
    }

    /// Cells covered from above, from the row's next free column on.
    fn fill_covered(t: &mut Table) {
        let Some((def, cells, col)) = &mut t.row else {
            return;
        };
        while let Some(slot) = t.covered.get_mut(*col)
            && let Some((left, span, cell)) = slot
        {
            let mut cell = cell.clone();
            cell.vmerge = 2;
            let span = *span;
            *left -= 1;
            if *left == 0 {
                *slot = None;
            }
            def.cells.push(cell);
            cells.push(vec![Para::default()]);
            *col += span.max(1);
        }
    }

    fn close_row(&mut self) {
        self.close_cell();
        let Some(t) = &mut self.f.table else { return };
        Self::fill_covered(t);
        while let Some((def, cells, col)) = &mut t.row
            && *col < t.cols.len()
        {
            def.cells.push(CellDef {
                right: t.edges[*col + 1],
                ..CellDef::default()
            });
            cells.push(vec![Para::default()]);
            *col += 1;
            self.cells += 1;
            Self::fill_covered(t);
        }
        if let Some((def, cells, _)) = t.row.take() {
            t.rows.push(Row { def, cells });
        }
    }

    pub fn row(&mut self, height: i32, at_least: bool, header: bool) {
        self.close_row();
        if self.full() {
            return;
        }
        let Some(t) = &mut self.f.table else { return };
        let height = tw(height);
        t.row = Some((
            RowDef {
                left: t.edges[0],
                gaph: 100,
                height: if at_least { height } else { -height },
                header,
                ..RowDef::default()
            },
            Vec::new(),
            0,
        ));
    }

    pub fn cell(&mut self, spec: CellSpec) {
        if self.f.table.as_ref().is_some_and(|t| t.row.is_none()) {
            self.row(0, true, false);
        }
        self.close_cell();
        let fill = spec
            .fill
            .filter(|c| *c != [255; 3])
            .map_or(0, |c| self.color_id(c));
        if self.full() {
            return;
        }
        let Some(t) = &mut self.f.table else { return };
        Self::fill_covered(t);
        let Some((def, cells, col)) = &mut t.row else {
            return;
        };
        if *col >= t.cols.len() {
            // More cells than columns: the text goes on in the last one.
            if let Some(last) = cells.pop() {
                t.cell = Some((last, t.edges[t.cols.len() - 1]));
            }
            return;
        }
        self.cells += 1;
        let span = spec.col_span.clamp(1, t.cols.len() - *col);
        let line = |off: u8| {
            (spec.no_border & off == 0).then_some(Brdr {
                kind: "single",
                width: 10,
                color: 0,
            })
        };
        let cell = CellDef {
            right: t.edges[*col + span],
            hmerge: 0,
            vmerge: u8::from(spec.row_span > 1),
            // Top, left, bottom, right.
            borders: [line(4), line(1), line(8), line(2)],
            shade: fill,
            valign: spec.valign,
        };
        if spec.row_span > 1 {
            t.covered[*col] = Some((spec.row_span - 1, span, cell.clone()));
        }
        def.cells.push(cell);
        let column = t.cols[*col];
        t.cell = Some((Vec::new(), t.edges[*col]));
        *col += span;
        // A cell has its own margins; its column gives the rest.
        self.f.lay = Layout {
            align: just_code(spec.just.unwrap_or(column.just)),
            left: 0,
            right: 0,
            adjust_left: 0,
            adjust_right: 0,
            first_line: 0,
            tabs: Vec::new(),
            ..t.outer.clone()
        };
        self.f.look.cell_attrs = spec.attrs.unwrap_or(column.attrs);
    }

    pub fn end_table(&mut self) {
        self.close_row();
        self.f.split = false;
        let Some(mut t) = self.f.table.take() else {
            return;
        };
        self.f.lay = t.outer;
        self.f.look.cell_attrs = t.outer_attrs;
        if t.rows.is_empty() {
            return;
        }
        share_borders(&mut t.rows);
        self.f.blocks.push(Block::Table(t.rows));
    }

    // ── headers, notes, boxes ────────────────────────────────────────────

    /// Start a header, footer, note or box; `false` when they are too deep
    /// inside each other. End it with [`Self::end_sub`].
    pub fn start_sub(&mut self, boxed: bool) -> bool {
        if self.stack.len() >= MAX_DEPTH {
            return false;
        }
        let mut lay = Layout::default();
        if boxed {
            (lay.left, lay.right) = (0, 0);
        }
        let new = Flow::new(self.default_look.clone(), lay, false);
        self.stack.push(std::mem::replace(&mut self.f, new));
        true
    }

    pub fn end_sub(&mut self) -> Vec<Block> {
        self.finish_flow();
        match self.stack.pop() {
            Some(outer) => std::mem::replace(&mut self.f, outer).blocks,
            None => Vec::new(),
        }
    }

    fn finish_flow(&mut self) {
        self.end_table();
        self.f.split = false;
        if self.f.open.as_ref().is_some_and(|o| !o.inl.is_empty()) {
            self.end_paragraph();
        }
        self.f.open = None;
    }

    // ── sections ─────────────────────────────────────────────────────────

    /// Bring the section up to date with the page codes before new content.
    fn sync_section(&mut self) {
        if !self.f.body || self.f.table.is_some() || !std::mem::take(&mut self.page_dirty) {
            return;
        }
        let now = Page {
            suppress: 0,
            number_start: None,
            ..self.sec.page.clone()
        };
        let same = self.page == now;
        if self.f.blocks.len() == self.sec.first {
            self.sec.page = self.page.clone();
        } else if !same {
            // The break that ended the last column has done its work.
            self.f.pending_column = false;
            let brk = if std::mem::take(&mut self.f.pending_page) {
                "nextPage"
            } else {
                // The new headers start on the next page, as in WordPerfect.
                "continuous"
            };
            self.close_section();
            self.sec = Section {
                page: self.page.clone(),
                brk,
                first: self.f.blocks.len(),
                min_left: i32::MAX,
                min_right: i32::MAX,
            };
        }
        self.page.suppress = 0;
        self.page.number_start = None;
    }

    /// End the section after the last block.
    fn close_section(&mut self) {
        let sect = self.section_format();
        if !matches!(self.f.blocks.last(), Some(Block::Para(_))) {
            self.f.blocks.push(Block::Para(Para::default()));
        }
        if let Some(Block::Para(p)) = self.f.blocks.last_mut() {
            p.sect = Some(Box::new(sect));
        }
    }

    /// The section's margins and headers; its blocks are moved from the
    /// paper's edge to those margins.
    fn section_format(&mut self) -> SectFmt {
        let page = self.sec.page.clone();
        let margin = |m: i32| if m == i32::MAX { INCH } else { m };
        let mut left = margin(self.sec.min_left).clamp(0, page.width);
        let mut right = margin(self.sec.min_right).clamp(0, page.width);
        if left + right > page.width - INCH / 2 {
            (left, right) = (INCH.min(page.width / 4), INCH.min(page.width / 4));
        }
        // A section that goes on down the page has the page's margins: what
        // differs is in the paragraphs' indents. Columns need their own.
        let goes_on = self.sec.brk == "continuous" && self.margins.is_some();
        if goes_on && page.columns <= 1 {
            (left, right) = self.margins.unwrap_or((left, right));
        }
        if !goes_on {
            self.margins = Some((left, right));
        }
        let by = (tw(left), tw(right));
        shift(&mut self.f.blocks[self.sec.first..], by);
        let first = page.suppress != 0;
        let mut hf = Vec::new();
        for footer in [false, true] {
            for kind in [HfType::Default, HfType::Even, HfType::First] {
                if kind == HfType::First && !first {
                    continue;
                }
                let hide = if kind == HfType::First {
                    page.suppress
                } else {
                    0
                };
                let mut blocks = Vec::new();
                for slot in 0..2 {
                    let k = slot + 2 * usize::from(footer);
                    if hide >> (k + 2) & 1 == 1 {
                        continue;
                    }
                    if let Some((occurs, b)) = &page.hf[k] {
                        let here = match occurs {
                            Occurs::All => true,
                            Occurs::Odd => kind != HfType::Even,
                            Occurs::Even => kind == HfType::Even,
                        };
                        self.facing |= *occurs != Occurs::All;
                        if here {
                            blocks.extend(b.iter().cloned());
                        }
                    }
                }
                if hide & 1 == 0
                    && let Some(n) = self.page_number(&page, footer, kind)
                {
                    if footer {
                        blocks.push(n);
                    } else {
                        blocks.insert(0, n);
                    }
                }
                shift(&mut blocks, by);
                // WordPerfect leaves a line between a header and the text.
                if let Some(Block::Para(p)) = if footer {
                    blocks.first_mut()
                } else {
                    blocks.last_mut()
                } {
                    if footer {
                        p.p.sb = p.p.sb.max(240);
                    } else {
                        p.p.sa = p.p.sa.max(240);
                    }
                }
                hf.push((footer, kind, blocks));
            }
        }
        let has = |footer| {
            hf.iter()
                .any(|(f, _, b): &(bool, HfType, Vec<Block>)| *f == footer && !b.is_empty())
        };
        // Headers print inside WordPerfect's margins.
        let header_y = if has(false) { tw(page.top) } else { 720 };
        let footer_y = if has(true) { tw(page.bottom) } else { 720 };
        SectFmt {
            pgw: tw(page.width),
            pgh: tw(page.height),
            margins: [by.0, by.1, tw(page.top), tw(page.bottom)],
            landscape: page.landscape,
            header_y,
            footer_y,
            gutter: 0,
            titlepg: first,
            brk: self.sec.brk,
            pgn_start: page.number_start,
            pgn_fmt: page.number_fmt,
            cols: page.columns,
            cols_space: tw(page.column_gap),
            line_between: false,
            hf,
        }
    }

    /// The paragraph with the page number WordPerfect prints by itself.
    fn page_number(&mut self, page: &Page, footer: bool, kind: HfType) -> Option<Block> {
        let bottom = matches!(page.number_pos, 5..=8 | 10);
        if page.number_pos == 0 || page.number_pos > 10 || bottom != footer {
            return None;
        }
        let even = kind == HfType::Even;
        let align = match page.number_pos {
            1 | 5 => None,
            2 | 6 => Some("center"),
            3 | 7 => Some("right"),
            n => {
                self.facing = true;
                // Outside edge (4, 8), or inside (9, 10).
                (even == (n > 8)).then_some("right")
            }
        };
        let c = CFmt {
            font: Some(self.default_look.font),
            size: (self.default_look.size * 2.0).round() as i32,
            ..CFmt::default()
        };
        let base = |m: i32| tw(if m == i32::MAX { INCH } else { m });
        Some(Block::Para(Para {
            p: PFmt {
                align,
                li: base(self.sec.min_left),
                ri: base(self.sec.min_right),
                ..PFmt::default()
            },
            inl: vec![Inline::Field {
                instr: "PAGE".into(),
                shown: "1".into(),
                c,
            }],
            ..Para::default()
        }))
    }

    pub fn finish(mut self) -> Parsed {
        while !self.stack.is_empty() {
            self.end_sub();
        }
        self.finish_flow();
        if self.full() {
            self.notes
                .insert("the document is too long: its last part was left out");
        }
        // Page codes with nothing after them change no page.
        let mut sect = self.section_format();
        let mut blocks = std::mem::take(&mut self.f.blocks);
        if blocks.is_empty() {
            blocks.push(Block::Para(Para::default()));
        }
        let mut sections: Vec<&mut SectFmt> = blocks
            .iter_mut()
            .filter_map(|b| match b {
                Block::Para(p) => p.sect.as_deref_mut(),
                Block::Table(_) => None,
            })
            .collect();
        sections.push(&mut sect);
        // Without its own header a section takes the one before it, so once
        // there is one, the others get an empty one.
        for footer in [false, true] {
            let any = sections
                .iter()
                .any(|s| s.hf.iter().any(|(f, _, b)| *f == footer && !b.is_empty()));
            for s in &mut sections {
                s.hf.retain_mut(|(f, kind, b)| {
                    if *f != footer {
                        return true;
                    }
                    if !any || (*kind == HfType::Even && !self.facing) {
                        return false;
                    }
                    if b.is_empty() {
                        b.push(Block::Para(Para::default()));
                    }
                    true
                });
            }
        }
        let plain = CFmt {
            font: Some(self.default_look.font),
            size: (self.default_look.size * 2.0).round() as i32,
            ..CFmt::default()
        };
        Parsed {
            blocks,
            sect,
            fonts: self.fonts,
            colors: self.colors,
            styles: Vec::new(),
            lists: BTreeMap::new(),
            overrides: BTreeMap::new(),
            plain,
            pard: PFmt::default(),
            deftab: 720,
            facing: self.facing,
            notes: self.notes,
        }
    }

    /// The font new sub-documents and page numbers start with.
    pub fn set_default_look(&mut self) {
        self.default_look = self.f.look.clone();
    }
}

impl Flow {
    fn new(look: Look, lay: Layout, body: bool) -> Self {
        Self {
            blocks: Vec::new(),
            open: None,
            look,
            lay,
            table: None,
            body,
            split: false,
            pending_page: false,
            pending_column: false,
        }
    }
}

/// Move paragraphs and tables from the paper's edge to the margins
/// (twips), and drop tab stops Word has there anyway.
fn shift(blocks: &mut [Block], by: (i32, i32)) {
    for b in blocks {
        match b {
            Block::Para(p) => {
                p.p.li -= by.0;
                p.p.ri -= by.1;
                for t in &mut p.p.tabs {
                    t.pos -= by.0;
                }
                tidy(p, by);
            }
            Block::Table(rows) => {
                for r in rows {
                    r.def.left -= by.0;
                    for c in &mut r.def.cells {
                        c.right -= by.0;
                    }
                    for p in r.cells.iter_mut().flatten() {
                        tidy(p, by);
                    }
                }
            }
        }
    }
}

fn tidy(p: &mut Para, by: (i32, i32)) {
    // Stops in Word only count right of the margin.
    p.p.tabs.retain(|t| t.pos > 0 || t.kind != "left");
    if p.p
        .tabs
        .iter()
        .all(|t| t.kind == "left" && t.leader.is_none() && t.pos % 720 == 0)
    {
        p.p.tabs.clear();
    }
    for i in &mut p.inl {
        match i {
            Inline::Note { blocks, .. } => shift(blocks, by),
            Inline::Frame(f) => {
                if let Frame {
                    body: FrameBody::Text(blocks),
                    ..
                } = &mut **f
                {
                    shift(blocks, (0, 0));
                }
            }
            _ => {}
        }
    }
}

/// A line switched off on one side of two neighbours is off on both. Edges
/// and table positions become twips here.
fn share_borders(rows: &mut [Row]) {
    const TOP: usize = 0;
    const LEFT: usize = 1;
    const BOTTOM: usize = 2;
    const RIGHT: usize = 3;
    for r in rows.iter_mut() {
        for k in 1..r.def.cells.len() {
            if r.def.cells[k - 1].borders[RIGHT].is_none() || r.def.cells[k].borders[LEFT].is_none()
            {
                r.def.cells[k - 1].borders[RIGHT] = None;
                r.def.cells[k].borders[LEFT] = None;
            }
        }
    }
    for i in 1..rows.len() {
        let (a, b) = rows.split_at_mut(i);
        let (above, below) = (&mut a[i - 1].def, &mut b[0].def);
        // Which cells share an edge, by their extents.
        let extents = |d: &RowDef| {
            let mut left = d.left;
            d.cells
                .iter()
                .map(|c| {
                    let e = (left, c.right);
                    left = c.right;
                    e
                })
                .collect::<Vec<_>>()
        };
        let (ea, eb) = (extents(above), extents(below));
        for (x, (al, ar)) in ea.iter().enumerate() {
            for (y, (bl, br)) in eb.iter().enumerate() {
                if al.max(bl) >= ar.min(br) {
                    continue;
                }
                let inner = below.cells[y].vmerge == 2;
                if inner
                    || above.cells[x].borders[BOTTOM].is_none()
                    || below.cells[y].borders[TOP].is_none()
                {
                    above.cells[x].borders[BOTTOM] = None;
                    below.cells[y].borders[TOP] = None;
                }
            }
        }
    }
    for r in rows {
        // The writer moves tables right by the cell padding.
        let pad = r.def.gaph;
        r.def.left = tw(r.def.left) - pad;
        for c in &mut r.def.cells {
            c.right = tw(c.right) - pad;
        }
    }
}
