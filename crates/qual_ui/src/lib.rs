//! Kantor Qualitative: coding interview and FGD transcripts and open
//! questionnaire answers (an NVivo / ATLAS.ti / MAXQDA / Taguette
//! alternative for thesis students). The project (`.kqual`) holds a copy
//! of each transcript's text, the cases, the code tree, the coded
//! segments and the memos ([`qual_engine`]); the transcripts' own files
//! are only read.
//!
//! The view: transcripts and the code tree on the left, the transcript
//! with its coding stripes (or a table: segments, cases, matrices,
//! co-occurrence, words, agreement) in the middle, the selected code,
//! segment or case on the right. Select text, press C (or Enter) and pick
//! or type a code; 1–9 apply the last codes used.

mod detail;
mod files;
mod links_ui;
mod map_view;
mod media;
mod pages;
mod picker;
mod search;
mod tables;
mod text;
pub mod transcript;
mod view;

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::*;
use kantor_ui::i18n::{fill, tr};
use qual_engine::{By, Filter, Id, MemoTarget, Project, Region, Spread};

pub use files::SuggestionRow;
pub use picker::{PickMode, Picker};

/// Key context of the view.
pub const KEY_CONTEXT: &str = "Qualitative";
const PICKER_CONTEXT: &str = "QualPicker";

actions!(
    qualitative,
    [
        PickerUp,
        PickerDown,
        PickerClose,
        Undo,
        Redo,
        Copy,
        Save,
        SaveAs
    ]
);

/// What the app does for this view: write reports and workbooks, read a
/// questionnaire export (the `kantor` crate's builders and Sheets'
/// reader, set as a global at startup).
pub struct QualHooks {
    pub write_docx: fn(&serde_json::Value, &Path) -> anyhow::Result<()>,
    pub write_xlsx: fn(&serde_json::Value, &Path) -> anyhow::Result<()>,
    pub read_grid: fn(&Path) -> anyhow::Result<Vec<Vec<kantor_stats::Cell>>>,
}

impl Global for QualHooks {}

/// What the view asks of the workspace.
#[derive(Clone, Debug, PartialEq)]
pub enum QualEvent {
    /// Open a transcript's original file (in Docs).
    Open(PathBuf),
    /// Ask Paparan AI for code suggestions: the request and the project
    /// file, typed into the chat panel for the user to send.
    Suggest { prompt: String, files: Vec<PathBuf> },
    /// Suggestions were accepted or rejected (here or from the chat
    /// panel): the chat panel's review follows.
    Reviewed {
        accepted: Vec<Id>,
        rejected: Vec<Id>,
    },
}

impl EventEmitter<QualEvent> for QualView {}

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", PickerUp, Some("QualPicker > Input")),
        KeyBinding::new("down", PickerDown, Some("QualPicker > Input")),
        KeyBinding::new("escape", PickerClose, Some(PICKER_CONTEXT)),
    ]);
    // Text fields keep their own undo and copy.
    let plain = Some("Qualitative && !Input");
    let mut keys = Vec::new();
    keys.extend(kantor_ui::keys::primary_pair("ctrl-z", Undo, plain));
    keys.extend(kantor_ui::keys::primary_pair("ctrl-shift-z", Redo, plain));
    keys.extend(kantor_ui::keys::primary_pair("ctrl-y", Redo, plain));
    keys.extend(kantor_ui::keys::primary_pair("ctrl-c", Copy, plain));
    keys.extend(kantor_ui::keys::primary_pair(
        "ctrl-s",
        Save,
        Some(KEY_CONTEXT),
    ));
    keys.extend(kantor_ui::keys::primary_pair(
        "ctrl-shift-s",
        SaveAs,
        Some(KEY_CONTEXT),
    ));
    cx.bind_keys(keys);
}

/// The middle of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Transcript,
    Search,
    Segments,
    Cases,
    Matrix,
    Cooccurrence,
    Words,
    Agreement,
    Map,
}

impl Tab {
    pub fn label(self) -> &'static str {
        match self {
            Tab::Transcript => tr("Transcript", "Transkrip"),
            Tab::Search => tr("Search", "Cari"),
            Tab::Segments => tr("Segments", "Segmen"),
            Tab::Cases => tr("Cases", "Kasus"),
            Tab::Matrix => tr("Matrix", "Matriks"),
            Tab::Cooccurrence => tr("Co-occurrence", "Ko-okurensi"),
            Tab::Words => tr("Words", "Kata"),
            Tab::Agreement => tr("Agreement", "Kesepakatan"),
            Tab::Map => tr("Map", "Peta"),
        }
    }
}

/// An input in the right panel, with what it edits.
pub(crate) struct Field<T: 'static> {
    pub target: Id,
    pub input: Entity<T>,
    pub _sub: Subscription,
}

pub struct QualView {
    pub(crate) project: Project,
    pub(crate) path: Option<PathBuf>,
    untitled_name: Option<String>,
    /// Undo states: each edit gets a new state id; "saved" is one of them.
    state: u64,
    saved_state: u64,
    next_state: u64,
    undo: Vec<(Project, u64)>,
    redo: Vec<(Project, u64)>,
    pub(crate) status: SharedString,
    disk_guard: Option<kantor_ui::disk_guard::DiskGuard>,
    pub(crate) focus: FocusHandle,
    broken: bool,

    pub(crate) source: Option<Id>,
    pub(crate) selection: Option<Range<usize>>,
    pub(crate) anchor: Option<usize>,
    pub(crate) dragging: bool,
    pub(crate) code: Option<Id>,
    pub(crate) segment: Option<Id>,
    pub(crate) case: Option<Id>,
    pub(crate) tab: Tab,
    pub(crate) collapsed: HashSet<Id>,
    /// Codes applied last (most recent first): keys 1–9.
    pub(crate) recent: Vec<Id>,
    pub(crate) layout: Option<Rc<transcript::Layout>>,
    pub(crate) viewport: Rc<Cell<Bounds<Pixels>>>,
    pub(crate) scroll: Pixels,
    /// Scroll to this offset at the next layout.
    pub(crate) pending_reveal: Option<usize>,
    pub(crate) picker: Option<Picker>,
    /// Segments ticked in the Segments tab (to move to a new code).
    pub(crate) checked: HashSet<Id>,
    pub(crate) with_sub: bool,
    pub(crate) matrix_by: By,
    pub(crate) filter_case: Option<Id>,
    pub(crate) coders: (Option<Id>, Option<Id>),
    pub(crate) highlight: bool,
    pub(crate) left_scroll: ScrollHandle,
    pub(crate) middle_scroll: ScrollHandle,
    pub(crate) right_scroll: ScrollHandle,

    pub(crate) name_field: Option<Field<InputState>>,
    pub(crate) desc_field: Option<Field<TextareaState>>,
    pub(crate) memo_field: Option<Field<TextareaState>>,
    pub(crate) memo_target: Option<MemoTarget>,
    pub(crate) attr_fields: Vec<(String, Field<InputState>)>,
    pub(crate) new_attr: Option<Entity<InputState>>,
    /// The code (or source) being renamed in the left panel.
    pub(crate) renaming: Option<Field<InputState>>,

    /// Whose coding and which cases the transcript and tables show.
    pub(crate) filter: Filter,
    pub(crate) filter_open: bool,
    pub(crate) filter_input: Entity<InputState>,
    /// Text search: the words, whole words only, what coding all hits
    /// takes in, and the hits of the last search.
    pub(crate) search_input: Entity<InputState>,
    pub(crate) whole_word: bool,
    pub(crate) spread: Spread,
    pub(crate) hits: Vec<qual_engine::search::Hit>,
    pub(crate) searched: String,
    /// PDFs: show pages (to code areas) instead of the text.
    pub(crate) pages_mode: bool,
    pub(crate) page: usize,
    /// The area drawn on a page or picture (to code), and the drag's start.
    pub(crate) region_sel: Option<Region>,
    pub(crate) region_drag: Option<(f32, f32)>,
    pub(crate) page_viewport: Rc<Cell<Bounds<Pixels>>>,
    /// Rendered PDF pages and pictures: (source, page, width) → image.
    pub(crate) page_images: HashMap<(Id, usize, u32), Option<std::sync::Arc<RenderImage>>>,
    /// The set shown on the right, and its name field.
    pub(crate) set: Option<Id>,
    pub(crate) set_field: Option<Field<InputState>>,
    /// A link's note being written (the link's id is the field's target).
    pub(crate) link_note: Option<Field<InputState>>,
    /// The concept map open in the Map tab, and how it is viewed.
    pub(crate) map: Option<Id>,
    pub(crate) map_state: map_view::MapState,
    _subs: Vec<Subscription>,
}

impl QualView {
    /// A view of `path` (a `.kqual` or `.qdpx` file), or a new project.
    pub fn new(path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let coder = coder_name();
        let (project, status, broken, path) = match path {
            None => (
                Project::new(tr("Qualitative analysis", "Analisis kualitatif"), &coder),
                SharedString::default(),
                false,
                None,
            ),
            Some(p) => match qual_engine::load(&p, &coder) {
                Ok(mut project) => {
                    let is_kqual = p
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case(qual_engine::EXTENSION));
                    // Transcripts edited since: read again, segments kept on
                    // their words.
                    let refreshed = if is_kqual {
                        project.refresh_sources(&p)
                    } else {
                        Vec::new()
                    };
                    let status = refreshed_status(&refreshed);
                    // A REFI-QDA file opens as a new, unsaved project.
                    let path = is_kqual.then_some(p);
                    (project, status.into(), false, path)
                }
                Err(e) => (
                    Project::new("", &coder),
                    fill(
                        tr(
                            "Can't open this project: {}",
                            "Proyek ini tidak bisa dibuka: {}",
                        ),
                        &[&format!("{e:#}")],
                    )
                    .into(),
                    true,
                    None,
                ),
            },
        };
        let focus = cx.focus_handle();
        let filter_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "Cases: gender = P; semester >= 8",
                "Kasus: gender = P; semester >= 8",
            ))
        });
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(
                "Words or a phrase in every transcript",
                "Kata atau frasa di semua transkrip",
            ))
        });
        let subs = vec![
            cx.subscribe_in(
                &filter_input,
                window,
                |this, input, ev: &InputEvent, _, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        let text = input.read(cx).value().to_string();
                        this.set_filter_text(&text, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &search_input,
                window,
                |this, input, ev: &InputEvent, _, cx| {
                    if matches!(ev, InputEvent::PressEnter { .. }) {
                        let text = input.read(cx).value().to_string();
                        this.run_search(&text, cx);
                    }
                },
            ),
        ];
        let mut this = Self {
            source: project.sources.first().map(|s| s.id),
            project,
            path,
            untitled_name: None,
            state: 0,
            saved_state: 0,
            next_state: 1,
            undo: Vec::new(),
            redo: Vec::new(),
            status,
            disk_guard: None,
            focus,
            broken,
            selection: None,
            anchor: None,
            dragging: false,
            code: None,
            segment: None,
            case: None,
            tab: Tab::Transcript,
            collapsed: HashSet::new(),
            recent: Vec::new(),
            layout: None,
            viewport: Rc::new(Cell::new(Bounds::default())),
            scroll: px(0.),
            pending_reveal: None,
            picker: None,
            checked: HashSet::new(),
            with_sub: true,
            matrix_by: By::Case,
            filter_case: None,
            coders: (None, None),
            highlight: true,
            left_scroll: ScrollHandle::new(),
            middle_scroll: ScrollHandle::new(),
            right_scroll: ScrollHandle::new(),
            name_field: None,
            desc_field: None,
            memo_field: None,
            memo_target: None,
            attr_fields: Vec::new(),
            new_attr: None,
            renaming: None,
            filter: Filter::default(),
            filter_open: false,
            filter_input,
            search_input,
            whole_word: false,
            spread: Spread::Hit,
            hits: Vec::new(),
            searched: String::new(),
            pages_mode: false,
            page: 0,
            region_sel: None,
            region_drag: None,
            page_viewport: Rc::new(Cell::new(Bounds::default())),
            page_images: HashMap::new(),
            set: None,
            set_field: None,
            link_note: None,
            map: None,
            map_state: map_view::MapState::default(),
            _subs: subs,
        };
        this.map = this.project.maps.first().map(|m| m.id);
        // A REFI-QDA import is unsaved work.
        if this.path.is_none() && !this.project.sources.is_empty() {
            this.state = 1;
            this.next_state = 2;
        }
        this
    }

    /// A project restored from a recovery copy (unsaved).
    pub fn new_recovered(
        bytes: Vec<u8>,
        original: Option<PathBuf>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(None, window, cx);
        match Project::from_json(&bytes) {
            Ok(p) => {
                this.source = p.sources.first().map(|s| s.id);
                this.project = p;
            }
            Err(e) => this.status = format!("{e:#}").into(),
        }
        this.path = original;
        this.untitled_name = Some(name);
        this.state = 1;
        this.next_state = 2;
        this
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The project as the filter shows it (only the chosen coders' segments
    /// of the cases meeting its conditions).
    pub(crate) fn shown(&self) -> Cow<'_, Project> {
        if self.filter.is_empty() {
            Cow::Borrowed(&self.project)
        } else {
            Cow::Owned(self.project.filtered(&self.filter))
        }
    }

    /// Take the case conditions typed in the filter bar (coders stay).
    pub(crate) fn set_filter_text(&mut self, text: &str, cx: &mut Context<Self>) {
        match Filter::parse(&self.project, text) {
            Ok(f) => {
                let mut coders = self.filter.coders.clone();
                for c in f.coders {
                    if !coders.contains(&c) {
                        coders.push(c);
                    }
                }
                self.filter = Filter {
                    coders,
                    conditions: f.conditions,
                    sets: f.sets,
                };
                self.status = self.filter_status().into();
            }
            Err(e) => self.status = format!("{e:#}").into(),
        }
        self.layout = None;
        cx.notify();
    }

    /// Show or hide one coder's coding.
    pub(crate) fn toggle_coder(&mut self, coder: Id, cx: &mut Context<Self>) {
        if self.filter.coders.is_empty() {
            // Everyone's shown: hide this coder's.
            self.filter.coders = self
                .project
                .coders
                .iter()
                .map(|c| c.id)
                .filter(|&c| c != coder)
                .collect();
        } else if let Some(i) = self.filter.coders.iter().position(|&c| c == coder) {
            self.filter.coders.remove(i);
        } else {
            self.filter.coders.push(coder);
        }
        if self.filter.coders.len() == self.project.coders.len() {
            self.filter.coders.clear();
        }
        self.status = self.filter_status().into();
        cx.notify();
    }

    pub(crate) fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter = Filter::default();
        self.filter_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.status = tr("Showing everyone’s coding", "Menampilkan semua pengodean").into();
        cx.notify();
    }

    pub(crate) fn filter_status(&self) -> String {
        if self.filter.is_empty() {
            tr("Showing everyone’s coding", "Menampilkan semua pengodean").to_owned()
        } else {
            fill(
                tr("Filter: {}", "Filter: {}"),
                &[&self.filter.text(&self.project)],
            )
        }
    }

    // ── the document interface ────────────────────────────────────────────

    pub fn doc_name(&self, _: &App) -> String {
        match (&self.path, &self.untitled_name) {
            (Some(p), _) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            (None, Some(n)) => n.clone(),
            (None, None) => format!(
                "{}.{}",
                tr("Untitled", "Tanpa Judul"),
                qual_engine::EXTENSION
            ),
        }
    }

    pub fn set_untitled_name(&mut self, name: String, cx: &mut Context<Self>) {
        self.untitled_name = Some(name);
        cx.notify();
    }

    pub fn path(&self, _: &App) -> Option<PathBuf> {
        self.path.clone()
    }

    pub fn is_dirty(&self, _: &App) -> bool {
        self.state != self.saved_state
    }

    pub fn revision(&self, _: &App) -> Option<u64> {
        Some(self.state)
    }

    pub fn recovery_bytes(&self, _: &App) -> Vec<u8> {
        self.project.to_json()
    }

    pub fn can_autosave(&self, _: &App) -> bool {
        !self.broken
            && self
                .path
                .as_ref()
                .is_some_and(|p| !self.disk_guard.as_ref().is_some_and(|g| g.changed(p)))
    }

    pub fn set_disk_guard(&mut self, guard: Option<kantor_ui::disk_guard::DiskGuard>) {
        self.disk_guard = guard;
    }

    pub fn title(&self, cx: &App) -> String {
        let dirty = if self.is_dirty(cx) { "• " } else { "" };
        format!("{dirty}{} — Kantor", self.doc_name(cx))
    }

    pub fn status(&self) -> SharedString {
        self.status.clone()
    }

    /// `Informan 2 · line 14 · 3 codes here` for the status bar.
    pub fn location(&self) -> String {
        let Some(src) = self.source.and_then(|s| self.project.source(s)) else {
            return fill(
                tr("{} transcripts", "{} transkrip"),
                &[&self.project.sources.len()],
            );
        };
        if self.showing_pages() {
            return if src.sizes.len() > 1 {
                format!(
                    "{} · {}",
                    src.name,
                    fill(tr("Page {}", "Halaman {}"), &[&(self.page + 1)])
                )
            } else {
                src.name.clone()
            };
        }
        let at = self
            .selection
            .as_ref()
            .map_or(0, |r| r.start)
            .min(src.text.len());
        let mut s = format!(
            "{} · {}",
            src.name,
            fill(tr("Line {}", "Baris {}"), &[&src.line_of(at)])
        );
        if let Some(r) = &self.selection {
            let words = src.slice(r.clone()).split_whitespace().count();
            s.push_str(" · ");
            s.push_str(&fill(tr("{} words selected", "{} kata dipilih"), &[&words]));
        }
        s
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    pub fn editor_focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub fn undo_doc(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((p, state)) = self.undo.pop() {
            let now = std::mem::replace(&mut self.project, p);
            self.redo.push((now, self.state));
            self.state = state;
            self.after_history(cx);
        }
    }

    pub fn redo_doc(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((p, state)) = self.redo.pop() {
            let now = std::mem::replace(&mut self.project, p);
            self.undo.push((now, self.state));
            self.state = state;
            self.after_history(cx);
        }
    }

    fn after_history(&mut self, cx: &mut Context<Self>) {
        self.fix_selection();
        self.layout = None;
        cx.notify();
    }

    /// Copy the selected text, or the selected segment as a quote with
    /// its citation.
    pub fn copy_doc(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let text = if let (Some(r), Some(src)) = (
            self.selection.clone(),
            self.source.and_then(|s| self.project.source(s)),
        ) {
            src.slice(r).to_owned()
        } else if let Some(seg) = self.segment.and_then(|s| self.project.segment(s)) {
            let q = self.project.quote(seg);
            format!(
                "{} {}",
                qual_engine::report::quoted(&q.text, 2000),
                qual_engine::report::citation(&q, report_lang())
            )
        } else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    pub fn cut_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_doc(window, cx);
    }

    pub fn paste_doc(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    /// The Search tab with its field focused.
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = Tab::Search;
        self.search_input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// The filter bar with its field focused.
    pub fn open_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_open = true;
        self.filter_input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub fn open_find(&mut self, _: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_picker(PickMode::Find, window, cx);
    }

    // ── editing ────────────────────────────────────────────────────────────

    /// Run an edit as one undo step; an error leaves the project as it
    /// was and shows in the status bar.
    pub(crate) fn edit<T>(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Project) -> anyhow::Result<T>,
    ) -> Option<T> {
        let before = self.project.clone();
        match f(&mut self.project) {
            Ok(v) => {
                self.undo.push((before, self.state));
                if self.undo.len() > 200 {
                    self.undo.remove(0);
                }
                self.redo.clear();
                self.state = self.next_state;
                self.next_state += 1;
                self.fix_selection();
                cx.notify();
                Some(v)
            }
            Err(e) => {
                self.project = before;
                self.status = format!("{e:#}").into();
                cx.notify();
                None
            }
        }
    }

    /// Drop selections of things that are gone.
    fn fix_selection(&mut self) {
        let p = &self.project;
        if self.source.is_some_and(|s| p.source(s).is_none()) {
            self.source = p.sources.first().map(|s| s.id);
            self.selection = None;
            self.layout = None;
        }
        if self.code.is_some_and(|c| p.code(c).is_none()) {
            self.code = None;
        }
        if self.segment.is_some_and(|s| p.segment(s).is_none()) {
            self.segment = None;
        }
        if self.case.is_some_and(|c| p.case(c).is_none()) {
            self.case = None;
        }
        if self.set.is_some_and(|s| p.set(s).is_none()) {
            self.set = None;
        }
        if self.map.is_some_and(|m| p.map(m).is_none()) {
            self.map = p.maps.first().map(|m| m.id);
        }
        self.filter.sets.retain(|s| p.set(*s).is_some());
        self.recent.retain(|c| p.code(*c).is_some());
        self.collapsed.retain(|c| p.code(*c).is_some());
        let segs: HashSet<Id> = p.segments.iter().map(|s| s.id).collect();
        self.checked.retain(|s| segs.contains(s));
    }

    /// Apply `code` to the selection (a code applied moves to the front of
    /// the quick keys).
    pub(crate) fn apply_to_selection(&mut self, code: Id, cx: &mut Context<Self>) {
        if let (Some(src), Some(region)) = (
            self.source,
            self.region_sel.filter(|_| self.showing_pages()),
        ) {
            if let Some(seg) = self.edit(cx, |p| p.apply_region(src, region, code)) {
                self.recent.retain(|c| *c != code);
                self.recent.insert(0, code);
                self.recent.truncate(9);
                self.segment = Some(seg);
                self.code = Some(code);
                self.region_sel = None;
                let name = self
                    .project
                    .code(code)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                self.status = fill(tr("Coded with {}", "Diberi kode {}"), &[&name]).into();
            }
            return;
        }
        let (Some(src), Some(r)) = (self.source, self.selection.clone()) else {
            self.status = tr(
                "Select some text in the transcript first",
                "Pilih teks di transkrip lebih dulu",
            )
            .into();
            cx.notify();
            return;
        };
        let r = trim_range(&self.project, src, r);
        if let Some(seg) = self.edit(cx, |p| p.apply_code(src, r.clone(), code)) {
            self.recent.retain(|c| *c != code);
            self.recent.insert(0, code);
            self.recent.truncate(9);
            self.segment = Some(seg);
            self.code = Some(code);
            self.selection = None;
            let name = self
                .project
                .code(code)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            self.status = fill(tr("Coded with {}", "Diberi kode {}"), &[&name]).into();
        }
    }

    /// Make a code named `name` at the top level and apply it to the
    /// selection (one undo step).
    pub(crate) fn create_and_apply(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.region_sel.is_some() && self.showing_pages() {
            if let Some(code) = self.edit(cx, |p| p.add_code(name, None)) {
                self.apply_to_selection(code, cx);
            }
            return;
        }
        let sel = self
            .source
            .zip(self.selection.clone())
            .map(|(s, r)| (s, trim_range(&self.project, s, r)));
        let target = sel.clone();
        let Some(code) = self.edit(cx, move |p| {
            let c = p.add_code(name, None)?;
            if let Some((s, r)) = target {
                p.apply_code(s, r, c)?;
            }
            Ok(c)
        }) else {
            return;
        };
        self.code = Some(code);
        if sel.is_some() {
            self.recent.retain(|c| *c != code);
            self.recent.insert(0, code);
            self.recent.truncate(9);
            self.selection = None;
            self.status = fill(tr("Coded with {}", "Diberi kode {}"), &[&name]).into();
        }
    }

    /// Whether the middle shows pages or a picture (areas are coded).
    pub(crate) fn showing_pages(&self) -> bool {
        self.tab == Tab::Transcript
            && self
                .source
                .and_then(|s| self.project.source(s))
                .is_some_and(|s| {
                    s.kind == qual_engine::SourceKind::Picture
                        || (s.kind == qual_engine::SourceKind::Pdf
                            && (self.pages_mode || s.is_scanned()))
                })
    }

    /// Something to code is selected: text, or an area of a page.
    pub(crate) fn has_selection(&self) -> bool {
        if self.showing_pages() {
            self.region_sel.is_some()
        } else {
            self.selection.is_some()
        }
    }

    /// Uncode the selected segment (or the selection, for the selected
    /// code).
    pub(crate) fn uncode_selected(&mut self, cx: &mut Context<Self>) {
        if let (Some(src), Some(r), Some(code)) = (self.source, self.selection.clone(), self.code) {
            let coder = self.project.coder;
            self.edit(cx, |p| {
                let ch = p.uncode(src, r, code, Some(coder));
                if ch.removed + ch.trimmed == 0 {
                    anyhow::bail!(
                        "{}",
                        tr(
                            "Nothing coded with this code here",
                            "Tidak ada teks berkode ini di sini"
                        )
                    );
                }
                Ok(())
            });
            return;
        }
        if let Some(seg) = self.segment {
            self.edit(cx, |p| p.remove_segment(seg));
            self.segment = None;
        }
    }

    pub(crate) fn select_source(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.source != Some(id) {
            self.source = Some(id);
            self.selection = None;
            self.region_sel = None;
            self.page = 0;
            self.layout = None;
            self.scroll = px(0.);
            if self
                .segment
                .and_then(|s| self.project.segment(s))
                .is_some_and(|s| s.source != id)
            {
                self.segment = None;
            }
        }
        self.tab = Tab::Transcript;
        cx.notify();
    }

    /// Show a segment in its transcript.
    pub(crate) fn reveal_segment(&mut self, seg: Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.project.segment(seg).cloned() else {
            return;
        };
        self.select_source(s.source, cx);
        self.segment = Some(seg);
        self.code = Some(s.code);
        if let Some(r) = s.region {
            self.pages_mode = true;
            self.page = r.page;
        } else {
            self.pages_mode = false;
            self.pending_reveal = Some(s.start);
        }
        self.select_code_fields(window, cx);
        cx.notify();
    }

    pub(crate) fn add_memo(&mut self, target: MemoTarget, text: String, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            return;
        }
        self.edit(cx, |p| Ok(p.add_memo(target, "", &text)));
    }

    /// The code colours as GPUI colours.
    pub(crate) fn color_of(&self, code: Id) -> Hsla {
        self.project
            .code(code)
            .map_or(gpui_kit::black(), |c| hex_color(&c.color))
    }
}

/// `#RRGGBB` as a colour (black when malformed).
pub fn hex_color(s: &str) -> Hsla {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0);
    rgb(v).into()
}

/// The coder's name for new projects: the account's user name.
fn coder_name() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| {
            let mut c = s.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => s,
            }
        })
        .unwrap_or_else(|| tr("Coder 1", "Pengode 1").to_owned())
}

/// The report language: the interface's.
pub(crate) fn report_lang() -> qual_engine::Lang {
    match kantor_ui::i18n::lang() {
        kantor_ui::i18n::Lang::Id => qual_engine::Lang::Id,
        kantor_ui::i18n::Lang::En => qual_engine::Lang::En,
    }
}

/// The selection without spaces at its ends (a drag past a word's end
/// shouldn't code the space).
pub(crate) fn trim_range(p: &Project, source: Id, r: Range<usize>) -> Range<usize> {
    let Some(src) = p.source(source) else {
        return r;
    };
    let text = src.slice(r.clone());
    let lead = text.len() - text.trim_start().len();
    let trail = text.len() - text.trim_end().len();
    let start = r.start + lead;
    let end = (r.end - trail).max(start);
    if start < end { start..end } else { r }
}

fn refreshed_status(r: &[qual_engine::Refreshed]) -> String {
    if r.is_empty() {
        return String::new();
    }
    let lost: usize = r.iter().map(|x| x.lost).sum();
    let names: Vec<&str> = r.iter().map(|x| x.name.as_str()).collect();
    let mut s = fill(
        tr(
            "Read again (edited since): {}",
            "Dibaca ulang (diubah sejak terakhir): {}",
        ),
        &[&names.join(", ")],
    );
    if lost > 0 {
        s.push_str(" · ");
        s.push_str(&fill(
            tr(
                "{} segments removed with their text",
                "{} segmen terhapus bersama teksnya",
            ),
            &[&lost],
        ));
    }
    s
}
