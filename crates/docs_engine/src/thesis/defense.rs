//! What a defense deck (sidang skripsi, thesis defense) needs from a
//! thesis: the title page's details, the chapters and their sections by
//! topic (background, research questions, objectives, theory, framework,
//! hypotheses, method, results, discussion, conclusion, suggestions), the
//! research questions, objectives and hypotheses as items, the method's
//! facts, the tables, figures, charts and equations with their captions,
//! and the conclusions and suggestions. Deterministic: the same document
//! gives the same outline. See `docs/decisions/0012-defense-slides.md`.
//!
//! It builds on [`super::detect`]: chapters ("BAB I", "CHAPTER 1"),
//! numbered subheadings and captions are recognised the same way the
//! thesis checker recognises them, from styles or from the text.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use crate::document::Document;
use crate::float::FloatKind;
use crate::model::{OBJECT, Object, Paragraph};

use super::Profile;
use super::detect::{self, PartKind, Role, line_text};

/// The title page's details. Empty when not found (or a template
/// placeholder such as "[NIM]").
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TitlePage {
    pub title: String,
    /// "SKRIPSI", "TESIS", "THESIS"…
    pub degree: String,
    pub name: String,
    /// NIM, NPM or student number.
    pub nim: String,
    pub program: String,
    pub faculty: String,
    pub university: String,
    pub city: String,
    pub year: String,
    pub supervisors: Vec<String>,
}

/// What a chapter is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterKind {
    Introduction,
    Review,
    Method,
    Results,
    Conclusion,
    Other,
}

/// What a section is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Background,
    Problem,
    Objectives,
    Benefits,
    Scope,
    Outline,
    PriorStudies,
    Theory,
    Framework,
    Hypotheses,
    Design,
    Place,
    Population,
    Variables,
    DataCollection,
    Analysis,
    Overview,
    Results,
    Discussion,
    Conclusion,
    Suggestions,
    Other,
}

/// A numbered section ("1.1 Latar Belakang") and what's in it. Level 3
/// and deeper subsections are part of their level 2 section.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Section {
    /// "1.1" (empty for a section without a number).
    pub number: String,
    pub title: String,
    pub topic: Topic,
    /// The heading's paragraph.
    pub para: usize,
    /// Titles of its subsections ("Kualitas Pelayanan").
    pub subsections: Vec<String>,
    /// Its list items (numbered or bulleted, or typed "1." / "a."), whole.
    pub items: Vec<String>,
    /// Its body paragraphs, whole (citations kept).
    pub paragraphs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Chapter {
    pub number: u32,
    /// The title as written ("PENDAHULUAN").
    pub title: String,
    pub kind: ChapterKind,
    pub para: usize,
    /// Body text before its first section.
    pub intro: Vec<String>,
    pub sections: Vec<Section>,
}

/// Which analysis a table reports, when it reads as statistics output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TableKind {
    /// PLS-SEM (loadings, reliability, HTMT, path coefficients, R²).
    Pls,
    /// Other statistics (descriptives, regression, t tests, ANOVA…).
    Stats,
    Other,
}

/// What a visual is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VisualKind {
    /// A table's text, row by row (merged cells empty after the first).
    Table {
        rows: Vec<Vec<String>>,
        kind: TableKind,
        /// Reports a hypothesis test (its caption or header says so).
        hypotheses: bool,
    },
    /// A picture: the relationship id of its bytes ([`Document::image_bytes`]).
    Picture { rel_id: String, cx: i64, cy: i64 },
    /// A chart: its part ([`Document::part_xml`]).
    Chart { part: String },
    /// A drawing Kantor can't carry to a slide as it is (a group of shapes,
    /// SmartArt, a canvas): the slide points to it.
    Drawing,
    /// An equation as LaTeX; `notes` are the "where …" lines after it.
    Equation {
        latex: String,
        number: Option<String>,
        notes: Vec<String>,
    },
}

/// A table, figure, chart or equation of the chapters.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Visual {
    /// Its first paragraph.
    pub para: usize,
    pub chapter: u32,
    /// The topic of the section it is in.
    pub topic: Topic,
    /// "Tabel 4.1" (empty without a caption).
    pub label: String,
    /// The caption's words after the number.
    pub title: String,
    #[serde(flatten)]
    pub kind: VisualKind,
}

/// One fact of the method: the section's title and its first sentence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MethodItem {
    pub topic: Topic,
    pub label: String,
    pub text: String,
}

/// Everything a defense deck is made from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Defense {
    /// The thesis's language: `id` or `en`.
    pub lang: String,
    pub title_page: TitlePage,
    pub abstract_text: String,
    pub keywords: Vec<String>,
    pub chapters: Vec<Chapter>,
    pub research_questions: Vec<String>,
    pub objectives: Vec<String>,
    pub hypotheses: Vec<String>,
    pub method: Vec<MethodItem>,
    /// Analysis techniques named in the method ("PLS-SEM", "Uji t").
    pub techniques: Vec<String>,
    pub variables: Vec<String>,
    pub sample_size: Option<u32>,
    pub visuals: Vec<Visual>,
    /// Sentences of the results that say whether a hypothesis holds.
    pub findings: Vec<String>,
    pub conclusions: Vec<String>,
    pub suggestions: Vec<String>,
}

impl Defense {
    /// The sections about `topic`, in order.
    pub fn sections(&self, topic: Topic) -> impl Iterator<Item = (&Chapter, &Section)> {
        self.chapters
            .iter()
            .flat_map(|c| c.sections.iter().map(move |s| (c, s)))
            .filter(move |(_, s)| s.topic == topic)
    }

    /// The body paragraphs about `topic`, whole.
    pub fn text_of(&self, topic: Topic) -> Vec<String> {
        self.sections(topic)
            .flat_map(|(_, s)| s.paragraphs.iter().chain(&s.items).cloned())
            .collect()
    }

    /// The chapter of kind `kind`.
    pub fn chapter(&self, kind: ChapterKind) -> Option<&Chapter> {
        self.chapters.iter().find(|c| c.kind == kind)
    }
}

// ── words ──────────────────────────────────────────────────────────────────

fn has_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

/// A chapter's kind from its title, else from its number in a thesis of
/// five chapters.
fn chapter_kind(title: &str, number: u32, count: usize) -> ChapterKind {
    let t = title.to_lowercase();
    if has_any(&t, &["pendahuluan", "introduction"]) {
        ChapterKind::Introduction
    } else if has_any(
        &t,
        &["kesimpulan", "simpulan", "penutup", "conclusion", "closing"],
    ) {
        ChapterKind::Conclusion
    } else if has_any(
        &t,
        &[
            "tinjauan",
            "kajian",
            "landasan",
            "telaah",
            "literature",
            "theor",
            "review",
        ],
    ) {
        ChapterKind::Review
    } else if has_any(
        &t,
        &["metod", "method", "research design", "rancangan penelitian"],
    ) {
        ChapterKind::Method
    } else if has_any(
        &t,
        &[
            "hasil",
            "pembahasan",
            "result",
            "discussion",
            "analisis",
            "analysis",
            "findings",
        ],
    ) {
        ChapterKind::Results
    } else if count == 5 || count == 6 {
        match number {
            1 => ChapterKind::Introduction,
            2 => ChapterKind::Review,
            3 => ChapterKind::Method,
            n if n as usize == count => ChapterKind::Conclusion,
            _ => ChapterKind::Results,
        }
    } else {
        ChapterKind::Other
    }
}

/// A section's topic from its title, in its chapter.
fn topic_of(title: &str, chapter: ChapterKind) -> Topic {
    let t = title.to_lowercase();
    let t = t.as_str();
    // "Theoretical Background" is a theory section, wherever it sits.
    let raw = if has_any(t, &["theoretical background", "conceptual background"]) {
        Topic::Theory
    } else if has_any(t, &["latar belakang", "background"]) {
        Topic::Background
    } else if has_any(
        t,
        &[
            "rumusan masalah",
            "perumusan masalah",
            "rumusan penelitian",
            "pertanyaan penelitian",
            "problem statement",
            "statement of the problem",
            "research question",
            "research problem",
            "problem formulation",
        ],
    ) {
        Topic::Problem
    } else if has_any(t, &["tujuan", "objective", "aims", "purpose"]) {
        Topic::Objectives
    } else if has_any(
        t,
        &[
            "manfaat",
            "kegunaan",
            "significance",
            "benefit",
            "contribution",
        ],
    ) {
        Topic::Benefits
    } else if has_any(
        t,
        &[
            "batasan",
            "ruang lingkup",
            "pembatasan",
            "scope",
            "limitation",
            "delimitation",
        ],
    ) {
        Topic::Scope
    } else if has_any(
        t,
        &[
            "sistematika",
            "organisation of",
            "organization of",
            "outline of the",
            "thesis outline",
            "structure of the",
        ],
    ) {
        Topic::Outline
    } else if has_any(
        t,
        &[
            "penelitian terdahulu",
            "penelitian sebelumnya",
            "penelitian yang relevan",
            "penelitian relevan",
            "kajian penelitian",
            "previous stud",
            "previous research",
            "prior stud",
            "related work",
            "related stud",
            "empirical review",
        ],
    ) {
        Topic::PriorStudies
    } else if has_any(
        t,
        &[
            "kerangka pemikiran",
            "kerangka berpikir",
            "kerangka berfikir",
            "kerangka konseptual",
            "kerangka konsep",
            "kerangka penelitian",
            "model penelitian",
            "conceptual framework",
            "research framework",
            "research model",
            "conceptual model",
        ],
    ) {
        Topic::Framework
    } else if has_any(t, &["hipotesis", "hipotesa", "hypothes"]) {
        Topic::Hypotheses
    } else if has_any(
        t,
        &[
            "landasan teori",
            "kajian teori",
            "kajian pustaka",
            "tinjauan pustaka",
            "tinjauan teori",
            "deskripsi teori",
            "teori",
            "theor",
            "literature",
            "konsep",
            "concept",
        ],
    ) {
        Topic::Theory
    } else if has_any(
        t,
        &[
            "populasi",
            "sampel",
            "sampling",
            "population",
            "sample",
            "subjek penelitian",
            "informan",
            "participant",
            "respondent",
            "responden",
        ],
    ) && chapter != ChapterKind::Results
    {
        Topic::Population
    } else if has_any(
        t,
        &[
            "jenis penelitian",
            "desain penelitian",
            "rancangan penelitian",
            "pendekatan penelitian",
            "metode penelitian",
            "research design",
            "type of research",
            "research approach",
            "research method",
            "study design",
        ],
    ) {
        Topic::Design
    } else if has_any(
        t,
        &[
            "waktu dan tempat",
            "tempat dan waktu",
            "lokasi",
            "time and place",
            "research site",
            "setting",
            "location",
        ],
    ) {
        Topic::Place
    } else if has_any(
        t,
        &[
            "variabel",
            "definisi operasional",
            "operasional",
            "variable",
            "operational",
            "instrumen",
            "instrument",
            "pengukuran",
            "measurement",
        ],
    ) && chapter != ChapterKind::Results
    {
        Topic::Variables
    } else if has_any(
        t,
        &[
            "pengumpulan data",
            "sumber data",
            "jenis data",
            "jenis dan sumber",
            "data collection",
            "data source",
            "collecting data",
        ],
    ) {
        Topic::DataCollection
    } else if has_any(
        t,
        &[
            "gambaran umum",
            "profil",
            "deskripsi objek",
            "deskripsi lokasi",
            "karakteristik responden",
            "deskripsi responden",
            "identitas responden",
            "overview",
            "profile",
            "description of the",
        ],
    ) {
        Topic::Overview
    } else if has_any(t, &["pembahasan", "discussion"]) {
        Topic::Discussion
    } else if has_any(t, &["kesimpulan", "simpulan", "conclusion"]) {
        Topic::Conclusion
    } else if has_any(
        t,
        &[
            "saran",
            "rekomendasi",
            "implikasi",
            "recommendation",
            "suggestion",
            "implication",
            "future research",
            "future work",
        ],
    ) {
        Topic::Suggestions
    } else if has_any(
        t,
        &[
            "analisis",
            "analysis",
            "teknik",
            "technique",
            "uji ",
            "pengujian",
            "testing",
        ],
    ) {
        Topic::Analysis
    } else if has_any(t, &["hasil", "result", "findings", "temuan"]) {
        Topic::Results
    } else {
        Topic::Other
    };
    match (raw, chapter) {
        // "Pengujian Hipotesis", "Analisis Data" in the results chapter.
        (Topic::Hypotheses | Topic::Analysis | Topic::Other, ChapterKind::Results) => {
            Topic::Results
        }
        (Topic::Other, ChapterKind::Introduction) => Topic::Background,
        (Topic::Other, ChapterKind::Review) => Topic::Theory,
        (Topic::Other, ChapterKind::Method) => Topic::Design,
        (Topic::Other, ChapterKind::Conclusion) => Topic::Conclusion,
        (t, _) => t,
    }
}

// ── text ───────────────────────────────────────────────────────────────────

/// Abbreviations a full stop doesn't end a sentence after.
const ABBREVIATIONS: &[&str] = &[
    "dkk", "al", "dr", "prof", "no", "vol", "hlm", "hal", "dll", "dsb", "dst", "tsb", "yth", "ir",
    "drs", "dra", "st", "sdr", "jl", "e.g", "i.e", "etc", "vs", "fig", "eq", "pp", "ed", "eds",
    "tbk", "mr", "mrs", "ms", "kab", "kec", "prov",
];

/// `text` cut into sentences (". ", "? ", "! " before a capital or a digit;
/// not after abbreviations or initials).
pub fn sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if matches!(c, '.' | '?' | '!')
            && chars.get(i + 1).is_some_and(|n| n.is_whitespace())
            && chars[i + 1..]
                .iter()
                .find(|n| !n.is_whitespace())
                .is_some_and(|n| {
                    n.is_uppercase() || n.is_ascii_digit() || matches!(*n, '"' | '“' | '(')
                })
        {
            let word: String = chars[start..i]
                .iter()
                .rev()
                .take_while(|c| !c.is_whitespace() && **c != '(')
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let w = word.to_lowercase();
            let abbrev = c == '.'
                && (ABBREVIATIONS.contains(&w.as_str())
                    || (w.chars().count() == 1 && w.chars().all(char::is_alphabetic)));
            if !abbrev {
                let s: String = chars[start..=i].iter().collect();
                let s = s.trim();
                if !s.is_empty() {
                    out.push(s.to_owned());
                }
                start = i + 1;
            }
        }
        i += 1;
    }
    let s: String = chars[start.min(chars.len())..].iter().collect();
    let s = s.trim();
    if !s.is_empty() {
        out.push(s.to_owned());
    }
    out
}

/// Whether a bracketed group is a citation: "(Sugiyono, 2019)",
/// "(Kotler & Keller, 2016: 45)", "[3]", "[1, 4]", "(n.d.)".
fn is_citation(inner: &str, square: bool) -> bool {
    if square {
        return !inner.is_empty()
            && inner
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, ',' | '-' | '–' | ' '));
    }
    let year = inner
        .split(|c: char| !c.is_ascii_digit())
        .any(|w| w.len() == 4 && (w.starts_with("19") || w.starts_with("20")));
    let named = (year || inner.contains("n.d.")) && inner.chars().any(char::is_alphabetic);
    // "(2019)" after an author named in the sentence.
    let bare = year && inner.trim().len() == 4;
    named || bare
}

/// `text` without bracketed citations, spaces tidied.
pub fn strip_citations(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(k) = rest.find(['(', '[']) {
        let square = rest[k..].starts_with('[');
        let close = if square { ']' } else { ')' };
        match rest[k + 1..].find(close) {
            Some(e) if is_citation(&rest[k + 1..k + 1 + e], square) => {
                out.push_str(&rest[..k]);
                rest = &rest[k + 1 + e + 1..];
            }
            _ => {
                out.push_str(&rest[..=k]);
                rest = &rest[k + 1..];
            }
        }
    }
    out.push_str(rest);
    let joined = out.split_whitespace().collect::<Vec<_>>().join(" ");
    joined
        .replace(" .", ".")
        .replace(" ,", ",")
        .replace(" ;", ";")
        .replace(" :", ":")
}

/// Openings a slide doesn't need ("Berdasarkan latar belakang di atas, …").
const LEAD_INS: &[&str] = &[
    "oleh karena itu,",
    "oleh sebab itu,",
    "dengan demikian,",
    "selain itu,",
    "namun demikian,",
    "adapun",
    "therefore,",
    "thus,",
    "hence,",
    "in addition,",
    "moreover,",
    "furthermore,",
    "however,",
];

fn capitalise_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// A short bullet from a sentence or list item: citations and lead-ins out,
/// a leading "1." / "a)" / "-" out, at most `max_words` words (cut at a
/// comma or semicolon when one comes late enough, else with "…"), no full
/// stop at the end.
pub fn bullet(text: &str, max_words: usize) -> String {
    let mut t = strip_citations(text);
    // A typed list marker.
    let first = t.split_whitespace().next().unwrap_or("");
    let marker = {
        let f = first.trim_end_matches(['.', ')']);
        (first.len() <= 4
            && first != f
            && (f.chars().all(|c| c.is_ascii_digit())
                || (f.chars().count() == 1 && f.chars().all(|c| c.is_ascii_lowercase()))))
            || matches!(first, "-" | "•" | "–" | "*" | "·")
    };
    if marker {
        t = t[first.len()..].trim_start().to_owned();
    }
    let lower = t.to_lowercase();
    for lead in LEAD_INS {
        if lower.starts_with(lead) {
            t = t[lead.len()..].trim_start().to_owned();
            break;
        }
    }
    // "Berdasarkan latar belakang di atas, maka …" / "Based on the above, …".
    let lower = t.to_lowercase();
    if (lower.starts_with("berdasarkan") || lower.starts_with("based on"))
        && let Some(k) = t.find(',')
        && t[..k].split_whitespace().count() <= 12
    {
        t = t[k + 1..].trim_start().to_owned();
        let l = t.to_lowercase();
        for w in ["maka ", "then "] {
            if l.starts_with(w) {
                t = t[w.len()..].to_owned();
            }
        }
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    let mut out = if words.len() <= max_words {
        words.join(" ")
    } else {
        let head = words[..max_words].join(" ");
        let cut = head
            .rfind([',', ';', ':'])
            .filter(|&k| head[..k].split_whitespace().count() >= max_words / 2);
        match cut {
            Some(k) => head[..k].to_owned(),
            None => format!("{}…", head.trim_end_matches([',', ';', ':'])),
        }
    };
    if out.ends_with('.') && !out.ends_with("..") {
        out.pop();
    }
    capitalise_first(out.trim())
}

/// Text in square brackets only: a template placeholder ("[NIM]").
fn placeholder(s: &str) -> bool {
    let s = s.trim();
    s.starts_with('[') && s.ends_with(']')
}

fn clean(s: &str) -> String {
    if placeholder(s) {
        String::new()
    } else {
        s.trim()
            .trim_matches(|c: char| c == ':' || c.is_whitespace())
            .to_owned()
    }
}

// ── the title page ─────────────────────────────────────────────────────────

const DEGREES: &[&str] = &[
    "SKRIPSI",
    "TESIS",
    "DISERTASI",
    "TUGAS AKHIR",
    "THESIS",
    "UNDERGRADUATE THESIS",
    "MASTER THESIS",
    "MASTER'S THESIS",
    "MASTER’S THESIS",
    "DISSERTATION",
    "LAPORAN TUGAS AKHIR",
    "PROPOSAL SKRIPSI",
    "PROPOSAL TESIS",
];

const UNIVERSITY_WORDS: &[&str] = &[
    "UNIVERSITAS",
    "UNIVERSITY",
    "INSTITUT",
    "INSTITUTE",
    "POLITEKNIK",
    "POLYTECHNIC",
    "SEKOLAH TINGGI",
    "STIE",
    "STMIK",
    "STIKES",
    "UIN ",
    "IAIN ",
    "COLLEGE",
    "AKADEMI",
];

/// A value after a label: "NIM: 123" → "123".
fn after_label<'a>(line: &'a str, labels: &[&str]) -> Option<&'a str> {
    for l in labels {
        let Some(head) = line.get(..l.len()) else {
            continue;
        };
        if !head.eq_ignore_ascii_case(l) {
            continue;
        }
        let rest = &line[l.len()..];
        // "Program Studi" alone, or a word that only starts like a label.
        if !rest.starts_with([' ', ':', '.', '\t']) {
            continue;
        }
        let v = rest.trim_start_matches([' ', ':', '.', '\t']).trim();
        if !v.is_empty() {
            return Some(v);
        }
    }
    None
}

const SUPERVISOR_WORDS: &[&str] = &[
    "pembimbing",
    "supervisor",
    "advisor",
    "adviser",
    "promotor",
    "ketua komisi",
    "anggota komisi",
];

fn is_supervisor_label(s: &str) -> bool {
    let l = s.to_lowercase();
    has_any(&l, SUPERVISOR_WORDS) && s.split_whitespace().count() <= 6
}

/// A line that is an ID number line rather than a name.
fn id_line(s: &str) -> bool {
    let u = s.trim().to_uppercase();
    ["NIDN", "NIP", "NIK", "NIDK", "ID ", "NUPTK"]
        .iter()
        .any(|w| u.starts_with(w))
}

fn name_like(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty()
        && !placeholder(s)
        && !id_line(s)
        && !is_supervisor_label(s)
        && s.split_whitespace().count() <= 10
        && !s.ends_with(':')
        && s.chars().any(char::is_alphabetic)
        && !has_any(
            &s.to_lowercase(),
            &[
                "tanggal",
                "date",
                "mengetahui",
                "menyetujui",
                "disetujui",
                "approved",
            ],
        )
}

fn title_page(doc: &Document, o: &detect::Outline) -> TitlePage {
    let paras = doc.paragraphs();
    let end = o
        .roles
        .iter()
        .position(|r| matches!(r, Role::Part(_)) || r.is_chapter())
        .unwrap_or(paras.len().min(40));
    let front_end = o.body_start.unwrap_or(end).min(paras.len());
    let mut tp = TitlePage::default();
    // Lines of the title page: body paragraphs, a line break makes a line.
    let mut lines: Vec<(usize, String)> = Vec::new();
    for (i, p) in paras.iter().enumerate().take(end) {
        if p.cell.is_some() {
            continue;
        }
        for l in p.text.split(crate::document::LINE_BREAK) {
            let l = l.replace(OBJECT, "").replace('\t', " ");
            let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
            if !l.is_empty() {
                lines.push((i, l));
            }
        }
    }
    let style_name = |p: &Paragraph| {
        p.props
            .style
            .as_deref()
            .and_then(|s| doc.styles.get(s))
            .map(|s| s.name.to_ascii_lowercase())
            .unwrap_or_default()
    };
    // The title: a Title-styled paragraph, else the first long line.
    let styled_title = paras
        .iter()
        .take(end)
        .find(|p| style_name(p) == "title" && !line_text(p).is_empty())
        .map(line_text);
    let mut name_next = false;
    let mut title_lines: Vec<String> = Vec::new();
    let mut title_done = styled_title.is_some();
    for (k, (_, l)) in lines.iter().enumerate() {
        let upper = l.to_uppercase();
        let lower = l.to_lowercase();
        let bare = upper.trim_end_matches(['.', ':']).trim();
        if DEGREES.contains(&bare) {
            if tp.degree.is_empty() {
                tp.degree = upper.trim().to_owned();
            }
            title_done |= !title_lines.is_empty();
            continue;
        }
        if name_next {
            name_next = false;
            if name_like(l) && tp.name.is_empty() {
                tp.name = clean(l);
                continue;
            }
        }
        let by = lower.trim_end_matches(':').trim();
        if matches!(
            by,
            "disusun oleh"
                | "oleh"
                | "by"
                | "written by"
                | "submitted by"
                | "diajukan oleh"
                | "penyusun"
        ) {
            name_next = true;
            title_done |= !title_lines.is_empty();
            continue;
        }
        if let Some(v) = after_label(l, &["DISUSUN OLEH", "OLEH", "BY", "NAMA", "NAME"]) {
            if tp.name.is_empty() && name_like(v) {
                tp.name = clean(v);
            }
            title_done |= !title_lines.is_empty();
            continue;
        }
        if let Some(v) = after_label(
            l,
            &[
                "NIM",
                "NPM",
                "NRP",
                "NIRM",
                "STUDENT NUMBER",
                "STUDENT ID",
                "STUDENT NO",
                "REG. NO",
            ],
        ) {
            if tp.nim.is_empty() {
                tp.nim = clean(v.split_whitespace().next().unwrap_or(""));
            }
            // "Siti (2101234567)" style is handled below.
            continue;
        }
        if let Some(v) = after_label(
            l,
            &[
                "PROGRAM STUDI",
                "STUDY PROGRAM",
                "JURUSAN",
                "DEPARTMENT OF",
                "PRODI",
            ],
        ) {
            if tp.program.is_empty() {
                tp.program = clean(v);
            }
            title_done |= !title_lines.is_empty();
            continue;
        }
        if let Some(v) = after_label(l, &["FAKULTAS", "FACULTY OF"]) {
            if tp.faculty.is_empty() {
                tp.faculty = clean(v);
            }
            title_done |= !title_lines.is_empty();
            continue;
        }
        if UNIVERSITY_WORDS
            .iter()
            .any(|w| upper.starts_with(w) || upper.contains(&format!(" {w}")))
            && l.split_whitespace().count() <= 10
        {
            if tp.university.is_empty() {
                tp.university = clean(l);
            }
            title_done |= !title_lines.is_empty();
            continue;
        }
        // The year, alone or after the city ("MALANG 2026").
        let last = l.split_whitespace().last().unwrap_or("");
        if last.len() == 4
            && last.chars().all(|c| c.is_ascii_digit())
            && (last.starts_with("19") || last.starts_with("20"))
            && l.split_whitespace().count() <= 3
        {
            tp.year = last.to_owned();
            let city = l[..l.len() - 4].trim().trim_end_matches(',').trim();
            if !city.is_empty() {
                tp.city = clean(city);
            } else if tp.city.is_empty()
                && let Some((_, prev)) = k.checked_sub(1).and_then(|j| lines.get(j))
                && prev.split_whitespace().count() <= 3
                && !UNIVERSITY_WORDS
                    .iter()
                    .any(|w| prev.to_uppercase().contains(*w))
            {
                tp.city = clean(prev);
            }
            title_done = true;
            continue;
        }
        if !title_done && !placeholder(l) && l.split_whitespace().count() >= 2 {
            title_lines.push(l.clone());
        } else if !title_lines.is_empty() {
            title_done = true;
        }
    }
    tp.title = styled_title
        .filter(|t| !placeholder(t))
        .unwrap_or_else(|| title_lines.join(" "));
    // Supervisors: "Pembimbing I: Dr. …", or the name under the label in a
    // signature table or in the paragraphs after it.
    let mut sup: Vec<String> = Vec::new();
    let push = |s: &str, sup: &mut Vec<String>| {
        let s = clean(s);
        if name_like(&s) && !sup.contains(&s) && sup.len() < 4 {
            sup.push(s);
        }
    };
    let mut cells: BTreeMap<(u32, u32, u32), String> = BTreeMap::new();
    for p in paras.iter().take(front_end) {
        if let Some(c) = p.cell {
            let e = cells.entry((c.table, c.row, c.cell)).or_default();
            let t = line_text(p);
            if !t.is_empty() {
                if !e.is_empty() {
                    e.push(' ');
                }
                e.push_str(&t);
            }
        }
    }
    let mut taken: HashSet<(u32, u32, u32)> = HashSet::new();
    for (&(t, r, c), text) in &cells {
        if !is_supervisor_label(text) {
            continue;
        }
        if let Some(v) = text
            .split_once(':')
            .map(|(_, v)| v.trim())
            .filter(|v| !v.is_empty())
        {
            push(v, &mut sup);
            continue;
        }
        if let Some((key, v)) = cells
            .range((t, r + 1, 0)..(t + 1, 0, 0))
            .find(|e| e.0.2 == c && name_like(e.1))
            && taken.insert(*key)
        {
            push(v, &mut sup);
        }
    }
    let body: Vec<(usize, String)> = paras
        .iter()
        .enumerate()
        .take(front_end)
        .filter(|(_, p)| p.cell.is_none())
        .map(|(i, p)| (i, line_text(p)))
        .filter(|(_, t)| !t.is_empty())
        .collect();
    for (k, (_, t)) in body.iter().enumerate() {
        if !is_supervisor_label(t)
            && !(t.contains(':') && is_supervisor_label(t.split(':').next().unwrap_or("")))
        {
            continue;
        }
        if let Some((_, v)) = t.split_once(':')
            && !v.trim().is_empty()
        {
            push(v, &mut sup);
            continue;
        }
        if let Some(e) = body[k + 1..].iter().take(4).find(|e| name_like(&e.1)) {
            push(&e.1, &mut sup);
        }
    }
    tp.supervisors = sup;
    // "Oleh Siti Rahmawati (2101234567)" on an approval page.
    if tp.nim.is_empty() || tp.name.is_empty() {
        for (_, t) in &body {
            let Some(v) = after_label(t, &["OLEH", "BY"]) else {
                continue;
            };
            if let Some((name, rest)) = v.split_once('(') {
                let nim = rest.trim_end_matches(')').trim();
                if tp.name.is_empty() && name_like(name) {
                    tp.name = clean(name);
                }
                if tp.nim.is_empty() && nim.chars().filter(char::is_ascii_digit).count() >= 5 {
                    tp.nim = clean(nim);
                }
            }
        }
    }
    tp
}

// ── items ──────────────────────────────────────────────────────────────────

/// A typed list marker at the start: "1.", "1)", "a.", "(a)", "-", "•".
fn typed_item(t: &str) -> bool {
    let first = t.split_whitespace().next().unwrap_or("");
    let f = first.trim_start_matches('(').trim_end_matches(['.', ')']);
    (first.len() <= 5
        && first != f
        && (f.chars().all(|c| c.is_ascii_digit())
            || (f.chars().count() == 1 && f.chars().all(|c| c.is_ascii_lowercase()))))
        || matches!(first, "-" | "•" | "–" | "·" | "*")
}

/// A hypothesis line: "H1: …", "H₁ : …", "Ha1 …", "Hipotesis 1: …".
pub fn is_hypothesis(t: &str) -> bool {
    let t = t.trim_start_matches(['(', '-', '•', ' ']);
    let lower = t.to_lowercase();
    for word in ["hipotesis ", "hypothesis "] {
        if let Some(rest) = lower.strip_prefix(word) {
            let n = rest.split_whitespace().next().unwrap_or("");
            let n = n.trim_end_matches([':', '.']);
            return !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
        }
    }
    let Some(rest) = t.strip_prefix('H') else {
        return false;
    };
    let rest = rest.trim_start_matches(['a', 'A', 'o', '_']);
    let digits: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || ('₀'..='₉').contains(c))
        .collect();
    if digits.is_empty() {
        return false;
    }
    let after = rest[digits.len()..].trim_start();
    after.starts_with([':', '.', '=', '-', '–', ')'])
        || after.chars().next().is_some_and(char::is_alphabetic)
}

/// A sentence that says whether a hypothesis holds.
fn is_finding(s: &str) -> bool {
    let l = s.to_lowercase();
    has_any(
        &l,
        &[
            "diterima",
            "ditolak",
            "terbukti",
            "terdukung",
            "accepted",
            "rejected",
            "supported",
            "not supported",
        ],
    ) && (has_any(&l, &["hipotesis", "hypothes"]) || l.split_whitespace().any(is_hypothesis_token))
}

fn is_hypothesis_token(w: &str) -> bool {
    let w = w.trim_matches(|c: char| !c.is_alphanumeric());
    w.len() >= 2
        && w.len() <= 4
        && (w.starts_with('h') || w.starts_with('H'))
        && w[1..].chars().all(|c| c.is_ascii_digit())
}

/// A known analysis technique and how a slide names it.
const TECHNIQUES: &[(&[&str], &str)] = &[
    (
        &["pls-sem", "sem-pls", "partial least square", "smartpls"],
        "PLS-SEM",
    ),
    (&["cb-sem", " amos ", "lisrel"], "CB-SEM"),
    (
        &[
            "regresi linear berganda",
            "regresi linier berganda",
            "multiple linear regression",
            "multiple regression",
        ],
        "Multiple linear regression",
    ),
    (
        &[
            "regresi linear sederhana",
            "regresi linier sederhana",
            "simple linear regression",
        ],
        "Simple linear regression",
    ),
    (
        &["regresi logistik", "logistic regression"],
        "Logistic regression",
    ),
    (&["analisis jalur", "path analysis"], "Path analysis"),
    (
        &["regresi moderasi", "moderated regression", " mra "],
        "Moderated regression",
    ),
    (&["anova", "analysis of variance"], "ANOVA"),
    (
        &[
            "uji t ",
            "t-test",
            "t test",
            "independent sample",
            "paired sample",
        ],
        "t test",
    ),
    (&["chi-square", "chi square", "kai kuadrat"], "Chi-square"),
    (&["mann-whitney", "mann whitney"], "Mann–Whitney"),
    (&["wilcoxon"], "Wilcoxon"),
    (&["kruskal"], "Kruskal–Wallis"),
    (
        &["korelasi pearson", "pearson correlation", "product moment"],
        "Pearson correlation",
    ),
    (&["spearman"], "Spearman correlation"),
    (&["analisis faktor", "factor analysis"], "Factor analysis"),
    (
        &["analisis tematik", "thematic analysis"],
        "Thematic analysis",
    ),
    (
        &[
            "miles dan huberman",
            "miles and huberman",
            "miles & huberman",
        ],
        "Miles & Huberman",
    ),
    (
        &[
            "analisis deskriptif",
            "descriptive analysis",
            "statistik deskriptif",
            "descriptive statistics",
        ],
        "Descriptive statistics",
    ),
    (&["spss"], "SPSS"),
];

/// The technique's name in the slides' language.
pub fn technique_name(name: &str, indonesian: bool) -> &str {
    if !indonesian {
        return name;
    }
    match name {
        "Multiple linear regression" => "Regresi linear berganda",
        "Simple linear regression" => "Regresi linear sederhana",
        "Logistic regression" => "Regresi logistik",
        "Path analysis" => "Analisis jalur",
        "Moderated regression" => "Regresi moderasi",
        "t test" => "Uji t",
        "Pearson correlation" => "Korelasi Pearson",
        "Spearman correlation" => "Korelasi Spearman",
        "Factor analysis" => "Analisis faktor",
        "Thematic analysis" => "Analisis tematik",
        "Miles & Huberman" => "Miles & Huberman",
        "Descriptive statistics" => "Statistik deskriptif",
        other => other,
    }
}

/// "sebanyak 100 responden", "n = 120", "sample of 150 respondents".
fn sample_size(text: &str) -> Option<u32> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '=')
                .to_lowercase()
        })
        .collect();
    let num = |w: &str| -> Option<u32> {
        let d: String = w.chars().filter(|c| *c != '.' && *c != ',').collect();
        d.parse::<u32>().ok().filter(|n| (5..100_000).contains(n))
    };
    for (k, w) in words.iter().enumerate() {
        if let Some(v) = w.strip_prefix("n=")
            && let Some(n) = num(v)
        {
            return Some(n);
        }
        let Some(n) = num(w) else {
            continue;
        };
        let next = words.get(k + 1).map(String::as_str).unwrap_or("");
        let prev = k.checked_sub(1).map(|j| words[j].as_str()).unwrap_or("");
        let prev2 = k.checked_sub(2).map(|j| words[j].as_str()).unwrap_or("");
        // "sampel minimal adalah 105 responden": a bound, not the sample.
        let bound = words[k.saturating_sub(3)..k].iter().any(|w| {
            matches!(
                w.as_str(),
                "minimal" | "minimum" | "least" | "sekurang-kurangnya" | "maksimal" | "maximum"
            )
        });
        if bound {
            continue;
        }
        if matches!(
            next,
            "responden"
                | "respondents"
                | "respondent"
                | "sampel"
                | "samples"
                | "participants"
                | "partisipan"
                | "orang"
                | "siswa"
                | "mahasiswa"
                | "karyawan"
                | "pegawai"
                | "informan"
                | "subjects"
                | "students"
                | "employees"
        ) && (has_any(
            &text.to_lowercase(),
            &["sampel", "sample", "responden", "respondent"],
        )) {
            return Some(n);
        }
        if (prev == "=" && prev2 == "n") || prev == "n=" {
            return Some(n);
        }
    }
    None
}

// ── tables and visuals ─────────────────────────────────────────────────────

fn table_kind(caption: &str, rows: &[Vec<String>]) -> (TableKind, bool) {
    let mut head = caption.to_lowercase();
    for r in rows.iter().take(2) {
        for c in r {
            head.push(' ');
            head.push_str(&c.to_lowercase());
        }
    }
    let col0: String = rows
        .iter()
        .filter_map(|r| r.first())
        .map(|c| c.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let all = format!("{head} {col0}");
    let hyp = has_any(&head, &["hipotesis", "hypothes"]);
    let pls = has_any(
        &all,
        &[
            "outer loading",
            "loading factor",
            "faktor loading",
            "htmt",
            "fornell",
            "cross loading",
            "path coefficient",
            "koefisien jalur",
            "original sample",
            "t statistic",
            "composite reliability",
            "reliabilitas komposit",
            "average variance",
            "f-square",
            "f square",
            "f²",
            "q²",
            "q-square",
            "srmr",
            "bootstrapping",
            "inner model",
            "outer model",
            "pls-sem",
            "smartpls",
        ],
    );
    let stats = has_any(
        &all,
        &[
            "std. deviation",
            "std deviation",
            "standard deviation",
            "standar deviasi",
            "simpangan baku",
            "mean",
            "rata-rata",
            "sig.",
            "signifikansi",
            "coefficients",
            "koefisien",
            "anova",
            "regresi",
            "regression",
            "cronbach",
            "kolmogorov",
            "shapiro",
            "durbin",
            "vif",
            "tolerance",
            "unstandardized",
            "standardized",
            "statistik deskriptif",
            "descriptive statistics",
            "correlation",
            "korelasi",
            "r square",
            "r-square",
            "r²",
            "t hitung",
            "t-hitung",
            "f hitung",
            "p-value",
            "p value",
            "uji ",
        ],
    );
    let kind = if pls {
        TableKind::Pls
    } else if stats {
        TableKind::Stats
    } else {
        TableKind::Other
    };
    (kind, hyp)
}

/// A table's rows of text (merged cells empty after the first).
fn table_rows(paras: &[Paragraph], first: usize, id: u32) -> (Vec<Vec<String>>, usize) {
    let mut cells: BTreeMap<(u32, u32), String> = BTreeMap::new();
    let mut end = first;
    for (i, p) in paras.iter().enumerate().skip(first) {
        let Some(c) = p.cell else {
            break;
        };
        if c.table != id {
            // A nested table: its text joins the outer cell's? Left out.
            end = i;
            continue;
        }
        end = i;
        let e = cells.entry((c.row, c.cell)).or_default();
        let t = line_text(p);
        if !t.is_empty() {
            if !e.is_empty() {
                e.push(' ');
            }
            e.push_str(&t);
        }
    }
    let mut rows: Vec<Vec<String>> = Vec::new();
    for ((r, c), t) in cells {
        let r = r as usize;
        while rows.len() <= r {
            rows.push(Vec::new());
        }
        let row = &mut rows[r];
        while row.len() < c as usize {
            row.push(String::new());
        }
        row.push(t);
    }
    rows.retain(|r| r.iter().any(|c| !c.is_empty()));
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    for r in &mut rows {
        r.resize(width, String::new());
    }
    (rows, end)
}

/// The caption next to an object: before it (skipping empty paragraphs)
/// or after it.
fn caption_near(
    o: &detect::Outline,
    before: usize,
    after: usize,
    table: bool,
) -> Option<detect::Caption> {
    let find = |range: Box<dyn Iterator<Item = usize>>| {
        for k in range {
            match &o.roles[k] {
                Role::Empty => continue,
                Role::Caption(c) if c.table == table => return Some(c.clone()),
                _ => return None,
            }
        }
        None
    };
    let n = o.roles.len();
    let up: Box<dyn Iterator<Item = usize>> = Box::new((before.saturating_sub(3)..before).rev());
    let down: Box<dyn Iterator<Item = usize>> = Box::new(after + 1..(after + 4).min(n));
    if table {
        find(up).or_else(|| find(down))
    } else {
        find(down).or_else(|| find(up))
    }
}

/// Lines after a display equation that explain it ("dimana:", "Y = …").
fn equation_notes(paras: &[Paragraph], o: &detect::Outline, i: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut started = false;
    for (k, q) in paras.iter().enumerate().skip(i + 1).take(11) {
        if o.roles[k] == Role::Empty {
            continue;
        }
        if o.roles[k] != Role::Body || q.cell.is_some() {
            break;
        }
        let t = line_text(q);
        let l = t.to_lowercase();
        if !started {
            if l.starts_with("dimana")
                || l.starts_with("di mana")
                || l.starts_with("keterangan")
                || l.starts_with("where")
            {
                started = true;
                // "dimana: Y = kepuasan" on one line.
                if let Some((_, v)) = t.split_once(':')
                    && !v.trim().is_empty()
                {
                    out.push(v.trim().to_owned());
                }
                continue;
            }
            break;
        }
        if t.split_whitespace().count() > 18 || out.len() >= 8 {
            break;
        }
        out.push(t);
    }
    out
}

/// "(3.1)" at the end of an equation's paragraph.
fn equation_number(p: &Paragraph) -> Option<String> {
    let t = line_text(p);
    let t = t.trim_end();
    let inner = t.strip_suffix(')')?;
    let open = inner.rfind('(')?;
    let n = &inner[open + 1..];
    (!n.is_empty() && n.len() <= 8 && n.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .then(|| n.to_owned())
}

// ── the outline ────────────────────────────────────────────────────────────

/// The defense outline of `doc`, read with `profile` (its chapter word,
/// caption labels and part titles).
pub fn extract(doc: &Document, profile: &Profile) -> Defense {
    let o = detect::analyze(doc, profile);
    let paras = doc.paragraphs();
    let n = paras.len();
    let tp = title_page(doc, &o);
    // Chapters.
    let starts = o.chapters();
    let count = starts.len();
    let mut chapters: Vec<Chapter> = Vec::new();
    for &(i, number) in &starts {
        let title = match &o.roles[i] {
            Role::Chapter { title, .. } => title.clone(),
            _ => (i + 1..n)
                .find(|&k| o.roles[k] == Role::ChapterTitle)
                .map(|k| line_text(&paras[k]))
                .unwrap_or_default(),
        };
        chapters.push(Chapter {
            number,
            kind: chapter_kind(&title, number, count),
            title,
            para: i,
            intro: Vec::new(),
            sections: Vec::new(),
        });
    }
    // Sections and their text.
    let mut cur_ch: Option<usize> = None;
    let mut cur_sec: Option<usize> = None;
    for (i, p) in paras.iter().enumerate() {
        if o.chapter[i].is_none() {
            cur_ch = None;
            cur_sec = None;
            continue;
        }
        if o.roles[i].is_chapter() {
            cur_ch = chapters.iter().position(|c| c.para == i);
            cur_sec = None;
            continue;
        }
        let Some(ci) = cur_ch else {
            continue;
        };
        match &o.roles[i] {
            Role::Sub {
                level,
                numbers,
                title,
            } => {
                if *level <= 2 || cur_sec.is_none() {
                    let kind = chapters[ci].kind;
                    chapters[ci].sections.push(Section {
                        number: numbers
                            .iter()
                            .map(u32::to_string)
                            .collect::<Vec<_>>()
                            .join("."),
                        title: title.clone(),
                        topic: topic_of(title, kind),
                        para: i,
                        subsections: Vec::new(),
                        items: Vec::new(),
                        paragraphs: Vec::new(),
                    });
                    cur_sec = Some(chapters[ci].sections.len() - 1);
                } else if let Some(si) = cur_sec {
                    let kind = chapters[ci].kind;
                    let s = &mut chapters[ci].sections[si];
                    s.subsections.push(title.clone());
                    // "2.4.1 Hipotesis Penelitian" under a framework section.
                    let sub = topic_of(title, kind);
                    if sub == Topic::Hypotheses && s.topic != Topic::Hypotheses {
                        chapters[ci].sections.push(Section {
                            number: numbers
                                .iter()
                                .map(u32::to_string)
                                .collect::<Vec<_>>()
                                .join("."),
                            title: title.clone(),
                            topic: topic_of(title, kind),
                            para: i,
                            subsections: Vec::new(),
                            items: Vec::new(),
                            paragraphs: Vec::new(),
                        });
                        cur_sec = Some(chapters[ci].sections.len() - 1);
                    }
                }
            }
            Role::Body => {
                if p.cell.is_some() {
                    continue;
                }
                let t = line_text(p);
                // Empty, a picture, or a template's hint ("[Tuliskan …]").
                if t.is_empty() || detect::is_figure(p) || placeholder(&t) {
                    continue;
                }
                // Equations' own paragraphs carry no prose.
                if p.objects().any(|(_, o)| crate::equation::is_equation(o))
                    && t.split_whitespace().count() <= 3
                {
                    continue;
                }
                let item = doc.list_level(p).is_some() || typed_item(&t);
                match cur_sec {
                    Some(si) => {
                        let s = &mut chapters[ci].sections[si];
                        if item {
                            s.items.push(t);
                        } else {
                            s.paragraphs.push(t);
                        }
                    }
                    None => chapters[ci].intro.push(t),
                }
            }
            _ => {}
        }
    }
    // Visuals.
    let topic_at = |i: usize| -> (u32, Topic) {
        let mut best = (0, Topic::Other);
        for c in &chapters {
            if c.para <= i {
                best = (c.number, Topic::Other);
                for s in &c.sections {
                    if s.para <= i {
                        best.1 = s.topic;
                    }
                }
            }
        }
        best
    };
    let mut visuals: Vec<Visual> = Vec::new();
    let mut seen_tables: HashSet<u32> = HashSet::new();
    let mut i = 0;
    while i < n {
        let p = &paras[i];
        let in_body = o.chapter[i].is_some();
        if let Some(c) = p.cell {
            if seen_tables.insert(c.table) {
                let (rows, end) = table_rows(paras, i, c.table);
                if in_body && !rows.is_empty() {
                    let cap = caption_near(&o, i, end, true);
                    let (chapter, topic) = topic_at(i);
                    let (label, title) = cap.map(|c| caption_label(&c)).unwrap_or_default();
                    let (kind, hyp) = table_kind(&title, &rows);
                    visuals.push(Visual {
                        para: i,
                        chapter,
                        topic,
                        label,
                        title,
                        kind: VisualKind::Table {
                            rows,
                            kind,
                            hypotheses: hyp,
                        },
                    });
                }
                i = end.max(i) + 1;
                continue;
            }
            i += 1;
            continue;
        }
        if in_body {
            for (_, obj) in p.objects() {
                let kind = match obj {
                    Object::Image(img) => Some(VisualKind::Picture {
                        rel_id: img.rel_id.clone(),
                        cx: img.cx,
                        cy: img.cy,
                    }),
                    Object::Float(f) => match &f.kind {
                        FloatKind::Picture { rel_id, .. } => Some(VisualKind::Picture {
                            rel_id: rel_id.clone(),
                            cx: f.at.cx,
                            cy: f.at.cy,
                        }),
                        FloatKind::Chart { part, .. } if !part.is_empty() => {
                            Some(VisualKind::Chart { part: part.clone() })
                        }
                        FloatKind::Group { .. } | FloatKind::SmartArt { .. } => {
                            Some(VisualKind::Drawing)
                        }
                        _ => None,
                    },
                    Object::Opaque(op) if crate::equation::is_equation(obj) => {
                        let text_words = line_text(p).split_whitespace().count();
                        let display =
                            crate::model::element_name(&op.xml) == "oMathPara" || text_words <= 2;
                        match kantor_math::omml::parse(&op.xml) {
                            Ok(mut eq) if display || eq.display => {
                                // Word's "#(3.1)", else typed after a tab.
                                let number = eq.take_number().or_else(|| equation_number(p));
                                Some(VisualKind::Equation {
                                    latex: kantor_math::latex::write(&eq),
                                    number,
                                    notes: equation_notes(paras, &o, i),
                                })
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let Some(kind) = kind else {
                    continue;
                };
                let (chapter, topic) = topic_at(i);
                let is_eq = matches!(kind, VisualKind::Equation { .. });
                let cap = if is_eq {
                    None
                } else {
                    caption_near(&o, i, i, false)
                };
                let (label, title) = cap.map(|c| caption_label(&c)).unwrap_or_default();
                // Tiny pictures (icons, logos inside text) aren't figures.
                if let VisualKind::Picture { cx, cy, .. } = &kind
                    && *cx < 914_400 / 2
                    && *cy < 914_400 / 2
                    && label.is_empty()
                {
                    continue;
                }
                visuals.push(Visual {
                    para: i,
                    chapter,
                    topic,
                    label,
                    title,
                    kind,
                });
            }
        }
        i += 1;
    }
    // Research questions, objectives, hypotheses.
    let items_or_sentences = |topic: Topic, d: &[Chapter], want_q: bool| -> Vec<String> {
        let secs: Vec<&Section> = d
            .iter()
            .flat_map(|c| &c.sections)
            .filter(|s| s.topic == topic)
            .collect();
        let items: Vec<String> = secs.iter().flat_map(|s| s.items.clone()).collect();
        if !items.is_empty() {
            return items;
        }
        let sents: Vec<String> = secs
            .iter()
            .flat_map(|s| s.paragraphs.iter().flat_map(|p| sentences(p)))
            .collect();
        if want_q {
            let q: Vec<String> = sents.iter().filter(|s| s.ends_with('?')).cloned().collect();
            if !q.is_empty() {
                return q;
            }
        }
        sents.into_iter().take(4).collect()
    };
    let research_questions = items_or_sentences(Topic::Problem, &chapters, true);
    let objectives = items_or_sentences(Topic::Objectives, &chapters, false);
    let mut hypotheses: Vec<String> = Vec::new();
    for c in &chapters {
        for s in &c.sections {
            if s.topic != Topic::Hypotheses {
                continue;
            }
            for t in s.items.iter().chain(&s.paragraphs) {
                if is_hypothesis(t) && !hypotheses.contains(t) {
                    hypotheses.push(t.clone());
                }
            }
        }
    }
    if hypotheses.is_empty() {
        // Typed anywhere before the results ("H1: …" in a framework section).
        for c in chapters.iter().filter(|c| c.kind != ChapterKind::Results) {
            for s in &c.sections {
                for t in s.items.iter().chain(&s.paragraphs) {
                    if is_hypothesis(t)
                        && t.split_whitespace().count() >= 4
                        && !hypotheses.contains(t)
                    {
                        hypotheses.push(t.clone());
                    }
                }
            }
        }
    }
    // The method.
    let mut method: Vec<MethodItem> = Vec::new();
    let mut techniques: Vec<String> = Vec::new();
    let mut sample: Option<u32> = None;
    let mut method_text = String::new();
    for c in chapters.iter().filter(|c| c.kind == ChapterKind::Method) {
        for s in &c.sections {
            let all: Vec<&String> = s.paragraphs.iter().chain(&s.items).collect();
            for t in &all {
                method_text.push_str(t);
                method_text.push(' ');
                if sample.is_none() {
                    sample = sample_size(t);
                }
            }
            if matches!(
                s.topic,
                Topic::Design
                    | Topic::Place
                    | Topic::Population
                    | Topic::Variables
                    | Topic::DataCollection
                    | Topic::Analysis
            ) && let Some(first) = all.first()
            {
                let text = sentences(first).into_iter().next().unwrap_or_default();
                if !text.is_empty() {
                    method.push(MethodItem {
                        topic: s.topic,
                        label: s.title.clone(),
                        text,
                    });
                }
            }
        }
    }
    let lower = format!(" {} ", method_text.to_lowercase());
    let mut found: Vec<(usize, &str)> = TECHNIQUES
        .iter()
        .filter_map(|(keys, name)| {
            keys.iter()
                .filter_map(|k| lower.find(k))
                .min()
                .map(|at| (at, *name))
        })
        .collect();
    found.sort();
    for (_, name) in found {
        if !techniques.iter().any(|t| t == name) {
            techniques.push(name.to_owned());
        }
    }
    // Variables: the first column of a table in a variables section, else
    // its items.
    let mut variables: Vec<String> = Vec::new();
    if let Some(v) = visuals
        .iter()
        .find(|v| v.topic == Topic::Variables && matches!(v.kind, VisualKind::Table { .. }))
        && let VisualKind::Table { rows, .. } = &v.kind
    {
        let mut last = String::new();
        for r in rows.iter().skip(1) {
            let c = r.first().cloned().unwrap_or_default();
            if !c.is_empty()
                && c != last
                && c.split_whitespace().count() <= 8
                && !c.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
            {
                variables.push(c.clone());
                last = c;
            }
        }
    }
    if variables.is_empty() {
        for (_, s) in chapters
            .iter()
            .flat_map(|c| c.sections.iter().map(move |s| (c, s)))
            .filter(|(_, s)| s.topic == Topic::Variables)
        {
            variables.extend(s.subsections.iter().cloned());
        }
    }
    variables.truncate(8);
    // Findings, conclusions, suggestions.
    let mut findings: Vec<String> = Vec::new();
    for c in chapters.iter().filter(|c| c.kind == ChapterKind::Results) {
        for s in &c.sections {
            for t in s.paragraphs.iter().chain(&s.items) {
                for sen in sentences(t) {
                    if is_finding(&sen) && !findings.contains(&sen) && findings.len() < 8 {
                        findings.push(sen);
                    }
                }
            }
        }
    }
    let concl_or = |topic: Topic| -> Vec<String> {
        let secs: Vec<&Section> = chapters
            .iter()
            .flat_map(|c| &c.sections)
            .filter(|s| s.topic == topic)
            .collect();
        let items: Vec<String> = secs.iter().flat_map(|s| s.items.clone()).collect();
        if !items.is_empty() {
            return items;
        }
        secs.iter()
            .flat_map(|s| &s.paragraphs)
            .flat_map(|p| sentences(p))
            .take(6)
            .collect()
    };
    let mut conclusions = concl_or(Topic::Conclusion);
    if conclusions.is_empty()
        && let Some(c) = chapters.iter().find(|c| c.kind == ChapterKind::Conclusion)
    {
        conclusions = c
            .intro
            .iter()
            .filter_map(|p| sentences(p).into_iter().next())
            .take(6)
            .collect();
    }
    let suggestions = concl_or(Topic::Suggestions);
    // The abstract and keywords.
    let mut abstract_text = String::new();
    let mut keywords = Vec::new();
    if let Some(a) = o
        .roles
        .iter()
        .position(|r| *r == Role::Part(PartKind::Abstract))
    {
        for k in a + 1..n {
            if o.roles[k].heading_level().is_some() || o.styled[k].is_some() {
                break;
            }
            let t = line_text(&paras[k]);
            let l = t.to_lowercase();
            if let Some(v) = ["kata kunci", "keywords", "key words"]
                .iter()
                .find_map(|w| l.starts_with(w).then(|| &t[w.len()..]))
            {
                keywords = v
                    .trim_start_matches([':', ' ', '.'])
                    .split([',', ';'])
                    .map(|s| s.trim().trim_end_matches('.').to_owned())
                    .filter(|s| !s.is_empty() && !placeholder(s))
                    .collect();
                break;
            }
            if !t.is_empty() && !placeholder(&t) && abstract_text.is_empty() {
                abstract_text = t;
            }
        }
    }
    let lang = thesis_lang(doc, profile, &o);
    Defense {
        lang,
        title_page: tp,
        abstract_text,
        keywords,
        chapters,
        research_questions,
        objectives,
        hypotheses,
        method,
        techniques,
        variables,
        sample_size: sample,
        visuals,
        findings,
        conclusions,
        suggestions,
    }
}

/// "Tabel 4.1" and the caption's words.
fn caption_label(c: &detect::Caption) -> (String, String) {
    let num = match c.chapter {
        Some(ch) => format!("{ch}.{}", c.number),
        None => c.number.to_string(),
    };
    (format!("{} {num}", c.label), c.title.clone())
}

/// The thesis's language, `id` or `en`: its stored profile's, else from its
/// chapter headings ("BAB", "CHAPTER") and its words.
pub fn language(doc: &Document) -> String {
    let profile = doc
        .thesis_profile()
        .map(|p| (*p).clone())
        .unwrap_or_else(Profile::skripsi);
    let o = detect::analyze(doc, &profile);
    thesis_lang(doc, &profile, &o)
}

/// `id` or `en`: the profile stored in the document, else the chapter word,
/// else the words.
fn thesis_lang(doc: &Document, profile: &Profile, o: &detect::Outline) -> String {
    if doc.thesis_profile().is_some() {
        return if profile.indonesian() { "id" } else { "en" }.into();
    }
    let paras = doc.paragraphs();
    let mut bab = 0;
    let mut chapter = 0;
    for &(i, _) in &o.chapters() {
        let t = line_text(&paras[i]).to_uppercase();
        if t.starts_with("BAB") {
            bab += 1;
        } else if t.starts_with("CHAPTER") {
            chapter += 1;
        }
    }
    if bab != chapter {
        return if bab > chapter { "id" } else { "en" }.into();
    }
    let (mut id, mut en) = (0, 0);
    for p in paras.iter().take(400) {
        for w in line_text(p).split_whitespace() {
            match w.to_lowercase().as_str() {
                "yang" | "dan" | "dengan" | "untuk" | "pada" | "adalah" => id += 1,
                "the" | "and" | "with" | "for" | "of" | "is" => en += 1,
                _ => {}
            }
        }
    }
    if en > id { "en" } else { "id" }.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::RunProps;

    fn bold(t: &str) -> Paragraph {
        Paragraph::styled(
            t,
            RunProps {
                bold: Some(true),
                ..Default::default()
            },
        )
    }

    fn thesis() -> Document {
        fn p(t: &str) -> Paragraph {
            Paragraph::new(t)
        }
        Document::from_paragraphs(vec![
            p("PENGARUH KUALITAS PELAYANAN TERHADAP KEPUASAN PELANGGAN"),
            p("SKRIPSI"),
            p("Disusun oleh:"),
            p("Siti Rahmawati"),
            p("NIM 2101234567"),
            p("PROGRAM STUDI MANAJEMEN"),
            p("FAKULTAS EKONOMI DAN BISNIS"),
            p("UNIVERSITAS CONTOH"),
            p("MALANG"),
            p("2026"),
            p("LEMBAR PENGESAHAN"),
            p("Pembimbing I: Dr. Budi Santoso, M.M."),
            p("Pembimbing II,"),
            p("Dewi Lestari, S.E., M.Si."),
            p("NIDN 0012345678"),
            p("ABSTRAK"),
            p("Penelitian ini menguji pengaruh kualitas pelayanan terhadap kepuasan pelanggan."),
            p("Kata kunci: kualitas pelayanan, kepuasan, SEM"),
            p("BAB I"),
            p("PENDAHULUAN"),
            bold("1.1 Latar Belakang"),
            p(
                "Persaingan bisnis ritel semakin ketat (Kotler & Keller, 2016). Pelanggan menuntut layanan yang cepat dan ramah.",
            ),
            p("Kepuasan pelanggan menentukan loyalitas [3]."),
            bold("1.2 Rumusan Masalah"),
            p("Berdasarkan latar belakang di atas, rumusan masalah penelitian ini adalah:"),
            p("1. Apakah kualitas pelayanan berpengaruh terhadap kepuasan pelanggan?"),
            p("2. Apakah harga berpengaruh terhadap kepuasan pelanggan?"),
            bold("1.3 Tujuan Penelitian"),
            p("a. Untuk menganalisis pengaruh kualitas pelayanan terhadap kepuasan pelanggan."),
            p("b. Untuk menganalisis pengaruh harga terhadap kepuasan pelanggan."),
            p("BAB II TINJAUAN PUSTAKA"),
            bold("2.1 Landasan Teori"),
            bold("2.1.1 Kualitas Pelayanan"),
            p("Kualitas pelayanan adalah ukuran seberapa baik layanan."),
            bold("2.2 Kerangka Pemikiran"),
            p("Gambar 2.1 Kerangka Pemikiran"),
            bold("2.3 Hipotesis"),
            p("H1: Kualitas pelayanan berpengaruh positif terhadap kepuasan pelanggan."),
            p("H2: Harga berpengaruh positif terhadap kepuasan pelanggan."),
            p("BAB III METODE PENELITIAN"),
            bold("3.1 Jenis Penelitian"),
            p("Penelitian ini adalah penelitian kuantitatif dengan pendekatan survei."),
            bold("3.2 Populasi dan Sampel"),
            p("Sampel penelitian sebanyak 120 responden yang dipilih dengan purposive sampling."),
            bold("3.3 Teknik Analisis Data"),
            p(
                "Data dianalisis dengan PLS-SEM menggunakan SmartPLS 4, didahului analisis deskriptif.",
            ),
            p("BAB IV HASIL DAN PEMBAHASAN"),
            bold("4.1 Hasil Penelitian"),
            p(
                "Kualitas pelayanan berpengaruh signifikan terhadap kepuasan (β = 0,45; p < 0,001), sehingga H1 diterima.",
            ),
            bold("4.2 Pembahasan"),
            p("Hasil ini sejalan dengan penelitian terdahulu."),
            p("BAB V KESIMPULAN DAN SARAN"),
            bold("5.1 Kesimpulan"),
            p(
                "1. Kualitas pelayanan berpengaruh positif dan signifikan terhadap kepuasan pelanggan.",
            ),
            bold("5.2 Saran"),
            p(
                "Perusahaan sebaiknya melatih karyawan garis depan. Penelitian berikutnya dapat menambah variabel.",
            ),
            p("DAFTAR PUSTAKA"),
            p("Kotler, P., & Keller, K. L. (2016). Marketing management. Pearson."),
        ])
    }

    #[test]
    fn reads_an_unstyled_skripsi() {
        let d = extract(&thesis(), &Profile::skripsi());
        assert_eq!(d.lang, "id");
        let tp = &d.title_page;
        assert_eq!(
            tp.title,
            "PENGARUH KUALITAS PELAYANAN TERHADAP KEPUASAN PELANGGAN"
        );
        assert_eq!(tp.degree, "SKRIPSI");
        assert_eq!(tp.name, "Siti Rahmawati");
        assert_eq!(tp.nim, "2101234567");
        assert_eq!(tp.program, "MANAJEMEN");
        assert_eq!(tp.faculty, "EKONOMI DAN BISNIS");
        assert_eq!(tp.university, "UNIVERSITAS CONTOH");
        assert_eq!(tp.city, "MALANG");
        assert_eq!(tp.year, "2026");
        assert_eq!(
            tp.supervisors,
            ["Dr. Budi Santoso, M.M.", "Dewi Lestari, S.E., M.Si."]
        );
        assert!(d.abstract_text.starts_with("Penelitian ini"));
        assert_eq!(d.keywords, ["kualitas pelayanan", "kepuasan", "SEM"]);
        let kinds: Vec<ChapterKind> = d.chapters.iter().map(|c| c.kind).collect();
        assert_eq!(
            kinds,
            [
                ChapterKind::Introduction,
                ChapterKind::Review,
                ChapterKind::Method,
                ChapterKind::Results,
                ChapterKind::Conclusion
            ]
        );
        assert_eq!(d.research_questions.len(), 2);
        assert!(d.research_questions[0].ends_with('?'));
        assert_eq!(d.objectives.len(), 2);
        assert_eq!(d.hypotheses.len(), 2);
        assert!(d.hypotheses[0].starts_with("H1:"));
        assert_eq!(d.sample_size, Some(120));
        assert_eq!(d.techniques, ["PLS-SEM", "Descriptive statistics"]);
        let topics: Vec<Topic> = d.method.iter().map(|m| m.topic).collect();
        assert_eq!(topics, [Topic::Design, Topic::Population, Topic::Analysis]);
        assert_eq!(d.findings.len(), 1);
        assert_eq!(d.conclusions.len(), 1);
        assert_eq!(d.suggestions.len(), 2);
        let theory = d.sections(Topic::Theory).next().unwrap().1;
        assert_eq!(theory.subsections, ["Kualitas Pelayanan"]);
        assert!(d.sections(Topic::Framework).next().is_some());
        // The same document, the same outline.
        assert_eq!(d, extract(&thesis(), &Profile::skripsi()));
    }

    #[test]
    fn bullets_are_short_and_clean() {
        assert_eq!(
            bullet(
                "Persaingan bisnis ritel semakin ketat (Kotler & Keller, 2016).",
                20
            ),
            "Persaingan bisnis ritel semakin ketat"
        );
        assert_eq!(
            bullet("1. Apakah harga berpengaruh terhadap kepuasan?", 20),
            "Apakah harga berpengaruh terhadap kepuasan?"
        );
        assert_eq!(
            bullet(
                "Berdasarkan latar belakang di atas, maka penelitian ini penting.",
                20
            ),
            "Penelitian ini penting"
        );
        assert_eq!(
            bullet("Kepuasan menentukan loyalitas [3].", 20),
            "Kepuasan menentukan loyalitas"
        );
        let long = "satu dua tiga empat lima enam tujuh delapan sembilan sepuluh sebelas dua belas";
        assert_eq!(bullet(long, 6), "Satu dua tiga empat lima enam…");
        let comma = "satu dua tiga empat, lima enam tujuh delapan sembilan";
        assert_eq!(bullet(comma, 6), "Satu dua tiga empat");
        assert_eq!(
            sentences("Menurut Kotler dkk. (2016) pelayanan penting. Harga juga. Nilai 3.5 naik."),
            [
                "Menurut Kotler dkk. (2016) pelayanan penting.",
                "Harga juga.",
                "Nilai 3.5 naik."
            ]
        );
        assert!(is_hypothesis("H1: X berpengaruh terhadap Y"));
        assert!(is_hypothesis("H₂ : X berpengaruh"));
        assert!(is_hypothesis("Ha1: X berpengaruh"));
        assert!(!is_hypothesis("Hasil penelitian menunjukkan"));
        assert_eq!(sample_size("n = 85 mahasiswa"), Some(85));
        assert_eq!(
            sample_size(
                "Sampel minimal adalah 105 responden; penelitian ini menggunakan 210 responden."
            ),
            Some(210)
        );
    }

    #[test]
    fn english_chapters_and_topics() {
        assert_eq!(
            chapter_kind("INTRODUCTION", 1, 5),
            ChapterKind::Introduction
        );
        assert_eq!(chapter_kind("LITERATURE REVIEW", 2, 5), ChapterKind::Review);
        assert_eq!(chapter_kind("METHODOLOGY", 3, 5), ChapterKind::Method);
        assert_eq!(
            chapter_kind("RESULTS AND DISCUSSION", 4, 5),
            ChapterKind::Results
        );
        assert_eq!(chapter_kind("CONCLUSION", 5, 5), ChapterKind::Conclusion);
        assert_eq!(chapter_kind("GAMBARAN UMUM", 4, 5), ChapterKind::Results);
        assert_eq!(
            topic_of("Theoretical Background", ChapterKind::Review),
            Topic::Theory
        );
        assert_eq!(
            topic_of("Problem Statement", ChapterKind::Introduction),
            Topic::Problem
        );
        assert_eq!(
            topic_of("Pengujian Hipotesis", ChapterKind::Results),
            Topic::Results
        );
        assert_eq!(
            topic_of("Populasi dan Sampel", ChapterKind::Method),
            Topic::Population
        );
        assert_eq!(
            topic_of("Definisi Operasional Variabel", ChapterKind::Method),
            Topic::Variables
        );
        assert_eq!(
            topic_of("Karakteristik Responden", ChapterKind::Results),
            Topic::Overview
        );
        assert_eq!(
            topic_of("Saran", ChapterKind::Conclusion),
            Topic::Suggestions
        );
    }
}
