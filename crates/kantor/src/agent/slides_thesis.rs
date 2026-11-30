//! Defense slides from a thesis (sidang skripsi): the outline
//! `docs_engine::thesis::defense` reads from the document, made into a
//! deck for `slides_author` in a preset look, with a target number of
//! slides. Pictures and charts come from the thesis (charts made again as
//! real charts), equations as LaTeX, tables as clean tables; the slides
//! hold short bullets and the thesis's own paragraphs go to the speaker
//! notes. See `docs/decisions/0012-defense-slides.md`.

use std::sync::Arc;

use anyhow::{Result, bail};
use docs_engine::Document;
use docs_engine::thesis::defense::{
    self, ChapterKind, Defense, TableKind, Topic, Visual, VisualKind, bullet, sentences,
};
use docs_engine::thesis::{Profile, roman};
use serde_json::{Value, json};
use slides_engine::Presentation;

use super::slides_author::{self, Pictures};

/// The fewest and most slides a defense deck has.
pub const MIN_SLIDES: usize = 6;
pub const MAX_SLIDES: usize = 40;
/// The usual length: a 10 to 15 minute presentation.
pub const DEFAULT_SLIDES: usize = 15;

/// How the deck is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// `id` or `en`: the slides' own words (titles, labels). `None`: the
    /// thesis's language.
    pub lang: Option<String>,
    /// A slides preset: editorial, swiss, mono.
    pub look: String,
    pub slides: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            lang: None,
            look: "editorial".into(),
            slides: DEFAULT_SLIDES,
        }
    }
}

impl Options {
    /// Check the values.
    pub fn validate(&self) -> Result<()> {
        if let Some(l) = &self.lang
            && l != "id"
            && l != "en"
        {
            bail!("the language is id or en, not \"{l}\"");
        }
        if !super::slides_style::PRESETS.contains(&self.look.as_str()) {
            bail!(
                "the look is one of {}, not \"{}\"",
                super::slides_style::PRESETS.join(", "),
                self.look
            );
        }
        if !(MIN_SLIDES..=MAX_SLIDES).contains(&self.slides) {
            bail!(
                "a defense deck has {MIN_SLIDES} to {MAX_SLIDES} slides, not {}",
                self.slides
            );
        }
        Ok(())
    }
}

/// A deck made from a thesis: its JSON, the pictures it names, and the
/// outline it was made from.
pub struct Made {
    pub deck: Value,
    pub pictures: Pictures,
    pub outline: Defense,
}

/// The profile a thesis is read with: its own, else by the words of its
/// chapter headings.
pub fn profile_of(doc: &Document) -> Profile {
    if let Some(p) = doc.thesis_profile() {
        return (*p).clone();
    }
    let english = doc.paragraphs().iter().take(4000).any(|p| {
        let t = docs_engine::thesis::detect::line_text(p).to_uppercase();
        t.starts_with("CHAPTER ") && doc.heading_level(p) == Some(1)
    });
    if english {
        Profile::thesis_en()
    } else {
        Profile::skripsi()
    }
}

// ── words ──────────────────────────────────────────────────────────────────

/// The slides' words in one language.
#[derive(Clone, Copy)]
struct W {
    id: bool,
}

impl W {
    fn w(self, id: &'static str, en: &'static str) -> &'static str {
        if self.id { id } else { en }
    }
}

const SMALL_ID: &[&str] = &[
    "dan", "di", "ke", "dari", "yang", "pada", "terhadap", "untuk", "dengan", "dalam", "atau",
    "oleh", "sebagai", "melalui", "antara", "serta", "bagi", "tentang", "studi", "kasus",
];
const SMALL_EN: &[&str] = &[
    "a", "an", "and", "as", "at", "by", "for", "from", "in", "into", "of", "on", "or", "the", "to",
    "with", "via", "versus", "vs",
];

/// Short words typed in capitals that are words, not acronyms.
const COMMON_SHORT: &[&str] = &[
    "use", "era", "air", "age", "art", "way", "new", "old", "law", "tax", "oil", "gas", "job",
    "pay", "day", "man", "men", "key", "top", "low", "big", "all", "not", "its", "our", "how",
    "why", "who", "can", "is", "be", "are", "was", "ini", "itu", "dua", "apa", "tim", "ibu",
];

/// A heading typed in capitals in title case ("PENGARUH KUALITAS
/// PELAYANAN TERHADAP …" → "Pengaruh Kualitas Pelayanan terhadap …");
/// acronyms (with digits, short hyphenated parts, or three letters or
/// fewer that aren't common words) stay.
pub fn tidy_title(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().any(char::is_lowercase) {
        return s;
    }
    let core_of = |w: &str| -> String {
        w.to_lowercase()
            .chars()
            .filter(|c| c.is_alphabetic())
            .collect()
    };
    let small = |core: &str| SMALL_ID.contains(&core) || SMALL_EN.contains(&core);
    let acronym = |w: &str| {
        let core = core_of(w);
        let letters = core.chars().count();
        w.chars().any(|c| c.is_ascii_digit())
            || (letters <= 3
                && letters > 0
                && !small(&core)
                && !COMMON_SHORT.contains(&core.as_str()))
            || matches!(
                core.as_str(),
                "umkm" | "bumn" | "bumd" | "smes" | "covid" | "bpjs"
            )
    };
    let capital = |w: &str| -> String {
        let lower = w.to_lowercase();
        let mut c = lower.chars();
        match c.next() {
            Some(f) => f.to_uppercase().chain(c).collect(),
            None => String::new(),
        }
    };
    s.split(' ')
        .enumerate()
        .map(|(i, w)| {
            let core = core_of(w);
            if i > 0 && small(&core) {
                w.to_lowercase()
            } else if acronym(w) {
                w.to_owned()
            } else if w.contains('-') {
                // "PLS-SEM" stays, "E-WALLET" becomes "E-Wallet".
                w.split('-')
                    .map(|part| {
                        if acronym(part) || part.chars().count() <= 1 {
                            part.to_owned()
                        } else {
                            capital(part)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("-")
            } else {
                capital(w)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A slide title of at most `max` characters, cut at a word.
fn short_title(s: &str, max: usize) -> String {
    let s = tidy_title(s.trim().trim_end_matches('.'));
    if s.chars().count() <= max {
        return s;
    }
    let mut out = String::new();
    for w in s.split(' ') {
        if out.chars().count() + w.chars().count() + 1 > max {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out.trim_end_matches([',', ':', ';', '-', '–'])
        .trim_end_matches(" dan")
        .trim_end_matches(" and")
        .to_owned()
}

/// Short bullets from `texts`: no repeats, no empty ones.
fn bullets(texts: impl IntoIterator<Item = String>, max: usize, words: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in texts {
        let b = bullet(&t, words);
        if b.chars().filter(|c| c.is_alphanumeric()).count() >= 3 && !out.contains(&b) {
            out.push(b);
        }
        if out.len() >= max {
            break;
        }
    }
    out
}

/// The first sentence of each paragraph, then the second ones, until `max`.
fn lead_sentences(paras: &[String], max: usize) -> Vec<String> {
    let split: Vec<Vec<String>> = paras.iter().map(|p| sentences(p)).collect();
    let mut out = Vec::new();
    for round in 0..3 {
        for s in &split {
            if let Some(x) = s.get(round) {
                out.push(x.clone());
            }
        }
        if out.len() >= max {
            break;
        }
    }
    out
}

/// Speaker notes from whole paragraphs, at most about `max` characters.
fn notes(paras: &[String], max: usize) -> String {
    let mut out = String::new();
    for p in paras {
        if !out.is_empty() && out.len() + p.len() > max {
            break;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(p);
    }
    if out.len() > max {
        let mut cut = max;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push('…');
    }
    out
}

// ── slides ─────────────────────────────────────────────────────────────────

/// A slide that may go in the deck.
struct Cand {
    priority: f64,
    /// Where it goes (smaller first).
    order: f64,
    what: What,
    slide: Value,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum What {
    Fixed,
    Problem,
    Objectives,
    Conclusion,
    Suggestions,
    Section(u8),
    Other,
}

/// A chapter kind's place in the deck.
fn group(kind: ChapterKind) -> u8 {
    match kind {
        ChapterKind::Introduction => 1,
        ChapterKind::Review => 2,
        ChapterKind::Method => 3,
        ChapterKind::Results | ChapterKind::Other => 4,
        ChapterKind::Conclusion => 5,
    }
}

struct Maker<'a> {
    d: &'a Defense,
    doc: &'a Document,
    w: W,
    /// The slides are in the thesis's language.
    same_lang: bool,
    pictures: Pictures,
    cands: Vec<Cand>,
}

/// The content area in inches: x, y, w, h (the presets' default).
const AREA: [f64; 4] = [0.75, 2.2, 11.83, 4.45];

impl Maker<'_> {
    fn push(&mut self, priority: f64, order: f64, what: What, slide: Value) {
        self.cands.push(Cand {
            priority,
            order,
            what,
            slide,
        });
    }

    /// "Bab I · Pendahuluan" / "Chapter 1 · Introduction".
    fn eyebrow(&self, kind: ChapterKind) -> String {
        let w = self.w;
        let ch = self.d.chapter(kind);
        let standard = match kind {
            ChapterKind::Introduction => w.w("Pendahuluan", "Introduction"),
            ChapterKind::Review => w.w("Tinjauan Pustaka", "Literature review"),
            ChapterKind::Method => w.w("Metode Penelitian", "Method"),
            ChapterKind::Results | ChapterKind::Other => {
                w.w("Hasil dan Pembahasan", "Results and discussion")
            }
            ChapterKind::Conclusion => w.w("Penutup", "Conclusion"),
        };
        let name = match ch {
            Some(c) if self.same_lang && !c.title.is_empty() => tidy_title(&c.title),
            _ => standard.to_owned(),
        };
        match ch {
            Some(c) if w.id => format!("Bab {} · {name}", roman(c.number)),
            Some(c) => format!("Chapter {} · {name}", c.number),
            None => name,
        }
    }

    fn content(&self, kind: ChapterKind, title: &str, note: String) -> Value {
        json!({"eyebrow": self.eyebrow(kind), "title": title, "notes": note})
    }

    fn cover(&mut self) {
        let (d, w) = (self.d, self.w);
        let tp = &d.title_page;
        let degree = if tp.degree.is_empty() {
            w.w("Skripsi", "Thesis").to_owned()
        } else {
            tidy_title(&tp.degree)
        };
        let mut eyebrow = if w.id {
            format!("Sidang {degree}")
        } else {
            format!("{degree} defense")
        };
        if !tp.program.is_empty() {
            eyebrow.push_str(" · ");
            if w.id {
                eyebrow.push_str("Program Studi ");
            }
            eyebrow.push_str(&tidy_title(&tp.program));
        }
        let title = if tp.title.is_empty() {
            w.w("Judul Skripsi", "Thesis title").to_owned()
        } else {
            tidy_title(&tp.title)
        };
        let mut subtitle = tp.name.clone();
        if !tp.nim.is_empty() {
            if !subtitle.is_empty() {
                subtitle.push_str(" · ");
            }
            subtitle.push_str(&format!("{} {}", w.w("NIM", "Student no."), tp.nim));
        }
        let mut meta: Vec<String> = Vec::new();
        if !tp.supervisors.is_empty() {
            meta.push(format!(
                "{}: {}",
                w.w("Pembimbing", "Supervisors"),
                tp.supervisors.join("; ")
            ));
        }
        let mut place: Vec<String> = Vec::new();
        if !tp.university.is_empty() {
            place.push(tidy_title(&tp.university));
        }
        if !tp.year.is_empty() {
            place.push(tp.year.clone());
        }
        if !place.is_empty() {
            meta.push(place.join(", "));
        }
        let mut s = json!({"kind": "cover", "eyebrow": eyebrow, "title": title,
        "notes": if d.abstract_text.is_empty() {
            w.w("Salam pembuka, perkenalan diri, dan judul penelitian.", "Greeting, introduce yourself and the title.").to_owned()
        } else {
            d.abstract_text.clone()
        }});
        if !subtitle.is_empty() {
            s["subtitle"] = json!(subtitle);
        }
        if !meta.is_empty() {
            s["meta"] = json!(meta.join(" · "));
        }
        if !tp.year.is_empty() {
            s["mark"] = json!(tp.year);
            s["mark_label"] = json!(if tp.university.is_empty() {
                degree.clone()
            } else {
                tidy_title(&tp.university)
            });
        }
        self.push(100.0, 0.0, What::Fixed, s);
    }

    fn thanks(&mut self) {
        let (d, w) = (self.d, self.w);
        let mut s = json!({"kind": "section", "title": w.w("Terima Kasih", "Thank You"),
            "subtitle": w.w("Mohon kritik dan saran dari Bapak/Ibu penguji", "Questions and comments are welcome"),
            "notes": w.w("Tutup presentasi, persilakan penguji memberi pertanyaan.", "Close and invite the examiners' questions.")});
        if !d.title_page.name.is_empty() {
            s["eyebrow"] = json!(d.title_page.name);
        }
        self.push(100.0, 9000.0, What::Fixed, s);
    }

    /// Agenda: the parts the deck goes through.
    fn agenda(&mut self) {
        let w = self.w;
        let mut items: Vec<Value> = Vec::new();
        for (kind, id, en) in [
            (ChapterKind::Introduction, "Pendahuluan", "Introduction"),
            (ChapterKind::Review, "Tinjauan pustaka", "Literature review"),
            (ChapterKind::Method, "Metode penelitian", "Method"),
            (
                ChapterKind::Results,
                "Hasil dan pembahasan",
                "Results and discussion",
            ),
            (
                ChapterKind::Conclusion,
                "Kesimpulan dan saran",
                "Conclusion",
            ),
        ] {
            if self.d.chapter(kind).is_some() {
                items.push(json!({"title": w.w(id, en)}));
            }
        }
        if items.len() < 3 {
            return;
        }
        let s = json!({"eyebrow": w.w("Agenda", "Agenda"), "title": w.w("Alur Presentasi", "Outline"),
            "notes": w.w("Sampaikan alur presentasi secara singkat.", "Walk through the outline briefly."),
            "elements": [{"type": "numbered_list", "items": items, "columns": 1}]});
        self.push(20.0, 1.0, What::Other, s);
    }

    /// A dark section slide before a chapter's slides.
    fn section(&mut self, kind: ChapterKind) {
        let w = self.w;
        let Some(c) = self.d.chapter(kind) else {
            return;
        };
        let eyebrow = if w.id {
            format!("Bab {}", roman(c.number))
        } else {
            format!("Chapter {}", c.number)
        };
        let title = match kind {
            _ if self.same_lang && !c.title.is_empty() => tidy_title(&c.title),
            ChapterKind::Introduction => w.w("Pendahuluan", "Introduction").to_owned(),
            ChapterKind::Review => w.w("Tinjauan Pustaka", "Literature Review").to_owned(),
            ChapterKind::Method => w.w("Metode Penelitian", "Method").to_owned(),
            ChapterKind::Conclusion => w.w("Penutup", "Conclusion").to_owned(),
            _ => w
                .w("Hasil dan Pembahasan", "Results and Discussion")
                .to_owned(),
        };
        let g = group(kind);
        let s = json!({"kind": "section", "eyebrow": eyebrow, "title": title,
            "notes": tidy_title(&c.title)});
        self.push(10.0, g as f64 * 1000.0 - 0.5, What::Section(g), s);
    }

    fn intro(&mut self) {
        let (d, w) = (self.d, self.w);
        let k = ChapterKind::Introduction;
        // Background.
        let mut paras = d.text_of(Topic::Background);
        if paras.is_empty()
            && let Some(c) = d.chapter(k)
        {
            paras = c.intro.clone();
        }
        if !paras.is_empty() {
            let b = bullets(lead_sentences(&paras, 8), 5, 20);
            let mut s = self.content(k, w.w("Latar Belakang", "Background"), notes(&paras, 6000));
            s["bullets"] = json!(b);
            self.push(90.0, 1010.0, What::Other, s);
        }
        // Research questions and objectives.
        let q = bullets(d.research_questions.iter().cloned(), 6, 24);
        if !q.is_empty() {
            let items: Vec<Value> = q.iter().map(|t| json!({"text": t})).collect();
            let mut s = self.content(
                k,
                w.w("Rumusan Masalah", "Research Questions"),
                notes(&d.text_of(Topic::Problem), 4000),
            );
            s["elements"] = json!([{"type": "numbered_list", "items": items, "columns": if q.len() > 4 { 2 } else { 1 }}]);
            self.push(88.0, 1020.0, What::Problem, s);
        }
        let o = bullets(d.objectives.iter().cloned(), 6, 24);
        if !o.is_empty() {
            let items: Vec<Value> = o.iter().map(|t| json!({"text": t})).collect();
            let mut s = self.content(
                k,
                w.w("Tujuan Penelitian", "Research Objectives"),
                notes(&d.text_of(Topic::Objectives), 4000),
            );
            s["elements"] = json!([{"type": "numbered_list", "items": items, "columns": if o.len() > 4 { 2 } else { 1 }}]);
            self.push(80.0, 1030.0, What::Objectives, s);
        }
        let b = d.text_of(Topic::Benefits);
        if !b.is_empty() {
            let mut s = self.content(
                k,
                w.w("Manfaat Penelitian", "Significance of the Study"),
                notes(&b, 3000),
            );
            s["bullets"] = json!(bullets(lead_sentences(&b, 6), 4, 18));
            self.push(15.0, 1040.0, What::Other, s);
        }
    }

    /// Problem and objectives on one slide, when only one fits.
    fn merged(&self, a: What) -> Option<Value> {
        let (d, w) = (self.d, self.w);
        let (left, right, lt, rt, kind, title, both) = match a {
            What::Problem => (
                &d.research_questions,
                &d.objectives,
                w.w("Rumusan masalah", "Research questions"),
                w.w("Tujuan", "Objectives"),
                ChapterKind::Introduction,
                w.w("Rumusan Masalah dan Tujuan", "Questions and Objectives"),
                [Topic::Problem, Topic::Objectives],
            ),
            What::Conclusion => (
                &d.conclusions,
                &d.suggestions,
                w.w("Kesimpulan", "Conclusions"),
                w.w("Saran", "Recommendations"),
                ChapterKind::Conclusion,
                w.w("Kesimpulan dan Saran", "Conclusions and Recommendations"),
                [Topic::Conclusion, Topic::Suggestions],
            ),
            _ => return None,
        };
        let l = bullets(left.iter().cloned(), 4, 16);
        let r = bullets(right.iter().cloned(), 4, 16);
        if l.is_empty() || r.is_empty() {
            return None;
        }
        let mut all = d.text_of(both[0]);
        all.extend(d.text_of(both[1]));
        let mut s = self.content(kind, title, notes(&all, 6000));
        s["elements"] = json!([{"type": "comparison", "columns": [
            {"title": lt, "items": l},
            {"title": rt, "items": r, "highlight": true}
        ]}]);
        Some(s)
    }

    fn review(&mut self) {
        let (d, w) = (self.d, self.w);
        let k = ChapterKind::Review;
        // Theory: the theories' names, else lead sentences.
        let secs: Vec<&defense::Section> = d.sections(Topic::Theory).map(|(_, s)| s).collect();
        if !secs.is_empty() {
            let mut names: Vec<String> = secs
                .iter()
                .flat_map(|s| s.subsections.iter().cloned())
                .collect();
            if names.len() < 2 {
                names = lead_sentences(&d.text_of(Topic::Theory), 6);
            }
            let b = bullets(names, 6, 16);
            if !b.is_empty() {
                let mut s = self.content(
                    k,
                    w.w("Kajian Teori", "Theoretical Review"),
                    notes(&d.text_of(Topic::Theory), 6000),
                );
                s["bullets"] = json!(b);
                self.push(45.0, 2010.0, What::Other, s);
            }
        }
        let prior = d.text_of(Topic::PriorStudies);
        if !prior.is_empty() {
            let mut s = self.content(
                k,
                w.w("Penelitian Terdahulu", "Previous Studies"),
                notes(&prior, 5000),
            );
            s["bullets"] = json!(bullets(lead_sentences(&prior, 8), 5, 18));
            self.push(30.0, 2020.0, What::Other, s);
        }
        // The framework: its figure, else its text.
        let fig = d.visuals.iter().find(|v| {
            v.topic == Topic::Framework
                && matches!(
                    v.kind,
                    VisualKind::Picture { .. } | VisualKind::Chart { .. }
                )
        });
        let text = d.text_of(Topic::Framework);
        if let Some(v) = fig.cloned() {
            if let Some(s) =
                self.visual_slide(&v, Some(w.w("Kerangka Pemikiran", "Conceptual Framework")))
            {
                self.push(75.0, 2030.0, What::Other, s);
            }
        } else if !text.is_empty() {
            let mut s = self.content(
                k,
                w.w("Kerangka Pemikiran", "Conceptual Framework"),
                notes(&text, 5000),
            );
            s["bullets"] = json!(bullets(lead_sentences(&text, 6), 4, 20));
            if let Some(v) = d
                .visuals
                .iter()
                .find(|v| v.topic == Topic::Framework && !v.label.is_empty())
            {
                s["footer_note"] = json!(format!(
                    "{} {}: {}",
                    w.w("Lihat", "See"),
                    v.label,
                    tidy_title(&v.title)
                ));
            }
            self.push(55.0, 2030.0, What::Other, s);
        }
        // Hypotheses.
        if !d.hypotheses.is_empty() {
            let items: Vec<Value> = d
                .hypotheses
                .iter()
                .take(8)
                .map(|h| {
                    let (label, rest) = split_hypothesis(h);
                    json!({"title": label, "text": bullet(&rest, 22)})
                })
                .collect();
            let n = items.len();
            let mut s = self.content(
                k,
                w.w("Hipotesis Penelitian", "Hypotheses"),
                notes(&d.text_of(Topic::Hypotheses), 4000),
            );
            s["elements"] = json!([{"type": "cards", "numbered": false, "items": items,
                "columns": if n <= 3 { 1 } else { 2 }}]);
            self.push(78.0, 2040.0, What::Other, s);
        }
    }

    fn method(&mut self) {
        let (d, w) = (self.d, self.w);
        let k = ChapterKind::Method;
        if d.chapter(k).is_none() && d.method.is_empty() {
            return;
        }
        let mut stats: Vec<Value> = Vec::new();
        if let Some(n) = d.sample_size {
            stats.push(
                json!({"value": n.to_string(), "label": w.w("Responden / sampel", "Sample size")}),
            );
        }
        if let Some(t) = d.techniques.first() {
            stats.push(json!({"value": defense::technique_name(t, w.id), "label": w.w("Teknik analisis", "Analysis"), "highlight": true}));
        }
        if d.variables.len() >= 2 {
            stats.push(json!({"value": d.variables.len().to_string(), "label": w.w("Variabel", "Variables")}));
        }
        if !d.hypotheses.is_empty() {
            stats.push(json!({"value": d.hypotheses.len().to_string(), "label": w.w("Hipotesis", "Hypotheses")}));
        }
        let items: Vec<Value> = d
            .method
            .iter()
            .take(if stats.is_empty() { 6 } else { 4 })
            .map(|m| json!({"title": short_title(&m.label, 32), "text": bullet(&m.text, if stats.is_empty() { 18 } else { 12 })}))
            .collect();
        let all: Vec<String> = d
            .chapter(k)
            .map(|c| {
                c.sections
                    .iter()
                    .flat_map(|s| {
                        std::iter::once(format!("{} {}", s.number, s.title))
                            .chain(s.paragraphs.iter().take(2).cloned())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut s = self.content(
            k,
            w.w("Metode Penelitian", "Research Method"),
            notes(&all, 6000),
        );
        let mut els: Vec<Value> = Vec::new();
        let [x, y, wd, h] = AREA;
        if !stats.is_empty() {
            els.push(
                json!({"type": "stat_cards", "items": stats, "x": x, "y": y, "w": wd, "h": 1.35}),
            );
        }
        if !items.is_empty() {
            let n = items.len();
            let (iy, ih) = if stats.is_empty() {
                (y, h)
            } else {
                (y + 1.6, h - 1.6)
            };
            els.push(json!({"type": "cards", "numbered": false, "items": items, "x": x, "y": iy, "w": wd, "h": ih,
                "columns": if stats.is_empty() { if n > 4 { 3 } else { 2 } } else { n.min(4) }}));
        }
        if els.is_empty() {
            return;
        }
        s["elements"] = json!(els);
        self.push(86.0, 3010.0, What::Other, s);
        // The variables, on their own slide when there's room.
        if d.variables.len() >= 2 {
            let mut v = self.content(
                k,
                w.w("Variabel Penelitian", "Variables"),
                notes(&d.text_of(Topic::Variables), 4000),
            );
            v["bullets"] = json!(bullets(d.variables.iter().cloned(), 8, 12));
            self.push(32.0, 3020.0, What::Other, v);
        }
    }

    /// The thesis's paragraphs that mention a visual ("Tabel 4.3 menunjukkan").
    fn mentions(&self, v: &Visual) -> Vec<String> {
        let label = v.label.to_lowercase();
        let named: Vec<String> = if label.is_empty() {
            Vec::new()
        } else {
            self.d
                .chapters
                .iter()
                .flat_map(|c| {
                    c.sections
                        .iter()
                        .flat_map(|s| &s.paragraphs)
                        .chain(&c.intro)
                })
                .filter(|p| p.to_lowercase().contains(&label))
                .take(3)
                .cloned()
                .collect()
        };
        if !named.is_empty() {
            return named;
        }
        // No paragraph names it: the words of the section it sits in.
        self.d
            .chapters
            .iter()
            .filter(|c| c.number == v.chapter)
            .flat_map(|c| &c.sections)
            .rev()
            .find(|s| s.para < v.para)
            .map(|s| s.paragraphs.iter().take(3).cloned().collect())
            .unwrap_or_default()
    }

    /// A slide showing a table, picture, chart or equation.
    fn visual_slide(&mut self, v: &Visual, title: Option<&str>) -> Option<Value> {
        let w = self.w;
        let kind = self
            .d
            .chapters
            .iter()
            .find(|c| c.number == v.chapter)
            .map(|c| c.kind)
            .unwrap_or(ChapterKind::Results);
        let [x, y, wd, h] = AREA;
        let caption = if v.title.is_empty() {
            None
        } else {
            Some(tidy_title(&v.title))
        };
        let fallback = match &v.kind {
            VisualKind::Table { .. } => w.w("Tabel", "Table"),
            VisualKind::Equation { .. } => w.w("Persamaan", "Equation"),
            _ => w.w("Gambar", "Figure"),
        };
        let t = match (title, &caption) {
            (Some(t), _) => t.to_owned(),
            (None, Some(c)) => short_title(c, 52),
            (None, None) => fallback.to_owned(),
        };
        let mut note_paras = self.mentions(v);
        let mut s = self.content(kind, &t, String::new());
        let mut footer = match (&caption, v.label.is_empty()) {
            (Some(c), false) => Some(format!("{}. {c}", v.label)),
            (None, false) => Some(v.label.clone()),
            (Some(c), true) => Some(c.clone()),
            (None, true) => None,
        };
        let el = match &v.kind {
            VisualKind::Table { rows, .. } => {
                let (el, note) = table_element(rows, w);
                if let Some(n) = note {
                    footer = Some(match footer {
                        Some(f) => format!("{f} ({n})"),
                        None => n,
                    });
                }
                el
            }
            VisualKind::Picture { rel_id, .. } => {
                let bytes = self.doc.image_bytes(rel_id)?;
                let bytes: Arc<[u8]> = if slides_engine::image_ext(&bytes).is_some() {
                    bytes
                } else {
                    kantor_metafile::to_png(&bytes, 2400)?.into()
                };
                let name = format!("thesis:{rel_id}");
                self.pictures.insert(name.clone(), bytes);
                let mut p = json!({"type": "picture", "path": name, "x": x, "y": y, "w": wd, "h": h, "fit": "contain"});
                if let Some(c) = &caption {
                    p["alt"] = json!(c);
                }
                p
            }
            VisualKind::Chart { part } => {
                let xml = self.doc.current_part_xml(part)?;
                chart_element(&xml, caption.as_deref())?
            }
            VisualKind::Equation {
                latex,
                number,
                notes: lines,
            } => {
                if let Some(n) = number {
                    s["title"] = json!(format!("{} ({n})", w.w("Persamaan", "Equation")));
                }
                let mut els = vec![json!({"type": "text", "x": x, "y": y, "w": wd, "h": 1.6,
                    "text": format!("$${latex}$$"), "size": 28, "align": "center", "anchor": "middle"})];
                if !lines.is_empty() {
                    let b: Vec<Value> = lines.iter().take(7).map(|l| json!({"text": l})).collect();
                    els.push(json!({"type": "text", "style": "body", "bullet": true, "x": x + 1.5, "y": y + 1.9,
                        "w": wd - 3.0, "h": h - 1.9, "size": 14, "text": b}));
                    note_paras.extend(lines.iter().cloned());
                }
                s["elements"] = json!(els);
                s["notes"] = json!(notes(&note_paras, 4000));
                return Some(s);
            }
            VisualKind::Drawing => return None,
        };
        s["elements"] = json!([el]);
        if let Some(f) = footer {
            s["footer_note"] = json!(short_title(&f, 110));
        }
        let mut n = notes(&note_paras, 5000);
        if n.is_empty() {
            n = match (&v.label, &caption) {
                (l, Some(c)) if !l.is_empty() => format!("{l} {c}"),
                (_, Some(c)) => c.clone(),
                _ => t.clone(),
            };
        }
        s["notes"] = json!(n);
        Some(s)
    }

    fn results(&mut self) {
        let (d, w) = (self.d, self.w);
        let k = ChapterKind::Results;
        // Tables, figures, charts and equations of the chapters.
        let mut n = 0;
        let visuals: Vec<Visual> = d.visuals.clone();
        let results_kinds = [ChapterKind::Results, ChapterKind::Other];
        let mut shown_results = 0;
        let mut hyp_table = false;
        for v in &visuals {
            let ck = d
                .chapters
                .iter()
                .find(|c| c.number == v.chapter)
                .map(|c| c.kind)
                .unwrap_or(ChapterKind::Other);
            if v.topic == Topic::Framework || matches!(v.kind, VisualKind::Drawing) {
                continue;
            }
            let base = match (&v.kind, ck) {
                (
                    VisualKind::Table {
                        hypotheses: true, ..
                    },
                    _,
                ) if results_kinds.contains(&ck) => 84.0,
                (
                    VisualKind::Table {
                        kind: TableKind::Pls | TableKind::Stats,
                        ..
                    },
                    _,
                ) if results_kinds.contains(&ck) => 70.0,
                (VisualKind::Chart { .. }, _) if results_kinds.contains(&ck) => 68.0,
                (VisualKind::Picture { .. }, _) if results_kinds.contains(&ck) => 66.0,
                (VisualKind::Table { .. }, _) if results_kinds.contains(&ck) => 55.0,
                (VisualKind::Equation { .. }, _) if results_kinds.contains(&ck) => 50.0,
                (VisualKind::Equation { .. }, ChapterKind::Method) => 45.0,
                (_, ChapterKind::Method) => 25.0,
                _ => 18.0,
            };
            let mut p = base;
            if v.topic == Topic::Overview {
                p -= 20.0;
            }
            if v.label.is_empty() {
                p -= 15.0;
            }
            p -= n as f64 * 0.05;
            let order = group(ck) as f64 * 1000.0 + 100.0 + n as f64;
            if let Some(s) = self.visual_slide(v, None) {
                if results_kinds.contains(&ck) {
                    shown_results += 1;
                    hyp_table |= matches!(
                        v.kind,
                        VisualKind::Table {
                            hypotheses: true,
                            ..
                        }
                    );
                }
                self.push(p, order, What::Other, s);
                n += 1;
            }
        }
        // Hypothesis results in words.
        // One sentence beside the hypothesis-test table's own slide is an
        // almost empty slide with the same title: leave it to the notes.
        let found = bullets(d.findings.iter().cloned(), 6, 22);
        if !found.is_empty() && (found.len() > 1 || !hyp_table) {
            let mut s = self.content(
                k,
                w.w("Hasil Uji Hipotesis", "Hypothesis Testing"),
                notes(&d.findings, 4000),
            );
            s["bullets"] = json!(found);
            self.push(82.0, 4090.0, What::Other, s);
        }
        // Key results in words.
        let res = d.text_of(Topic::Results);
        if !res.is_empty() {
            let mut sents: Vec<String> = lead_sentences(&res, 30);
            let strong = |s: &String| {
                let l = s.to_lowercase();
                [
                    "signifikan",
                    "significant",
                    "berpengaruh",
                    "effect",
                    "%",
                    "meningkat",
                    "increase",
                ]
                .iter()
                .any(|w| l.contains(w))
            };
            sents.sort_by_key(|s| !strong(s));
            let mut s = self.content(k, w.w("Hasil Penelitian", "Key Results"), notes(&res, 6000));
            s["bullets"] = json!(bullets(sents, 5, 20));
            let p = if shown_results == 0 { 85.0 } else { 60.0 };
            self.push(p, 4010.0, What::Other, s);
        }
        let disc = d.text_of(Topic::Discussion);
        if !disc.is_empty() {
            let mut s = self.content(k, w.w("Pembahasan", "Discussion"), notes(&disc, 6000));
            s["bullets"] = json!(bullets(lead_sentences(&disc, 8), 5, 20));
            self.push(58.0, 4900.0, What::Other, s);
        }
    }

    fn closing(&mut self) {
        let (d, w) = (self.d, self.w);
        let k = ChapterKind::Conclusion;
        let c = bullets(d.conclusions.iter().cloned(), 6, 24);
        if !c.is_empty() {
            let items: Vec<Value> = c.iter().map(|t| json!({"text": t})).collect();
            let mut s = self.content(
                k,
                w.w("Kesimpulan", "Conclusions"),
                notes(&d.text_of(Topic::Conclusion), 5000),
            );
            s["elements"] = json!([{"type": "numbered_list", "items": items, "columns": if c.len() > 4 { 2 } else { 1 }}]);
            self.push(92.0, 5010.0, What::Conclusion, s);
        }
        let sg = bullets(d.suggestions.iter().cloned(), 5, 22);
        if !sg.is_empty() {
            let mut s = self.content(
                k,
                w.w("Saran", "Recommendations"),
                notes(&d.text_of(Topic::Suggestions), 5000),
            );
            s["bullets"] = json!(sg);
            self.push(70.0, 5020.0, What::Suggestions, s);
        }
    }
}

/// "H1: X berpengaruh …" → ("H1", "X berpengaruh …").
fn split_hypothesis(h: &str) -> (String, String) {
    let t = h.trim();
    if let Some((a, b)) = t.split_once(':')
        && a.split_whitespace().count() <= 2
    {
        return (a.trim().to_owned(), b.trim().to_owned());
    }
    match t.split_once(' ') {
        Some((a, b)) => (
            a.trim_end_matches(['.', ':', ')']).to_owned(),
            b.trim_start_matches([':', '.', '-', '–', ' ']).to_owned(),
        ),
        None => (t.to_owned(), String::new()),
    }
}

/// A clean table of at most 9 rows and 7 columns; the note says what was
/// left out.
fn table_element(rows: &[Vec<String>], w: W) -> (Value, Option<String>) {
    const ROWS: usize = 9;
    const COLS: usize = 7;
    let cols = rows.first().map_or(0, Vec::len).min(COLS);
    let cell = |s: &str| {
        let s = s.trim();
        if s.chars().count() > 40 {
            let cut: String = s.chars().take(38).collect();
            format!("{}…", cut.trim_end())
        } else {
            s.to_owned()
        }
    };
    let shown: Vec<Vec<String>> = rows
        .iter()
        .take(ROWS)
        .map(|r| r.iter().take(cols).map(|c| cell(c)).collect())
        .collect();
    // Column weights from the longest text in each.
    let weights: Vec<f64> = (0..cols)
        .map(|c| {
            let longest = shown
                .iter()
                .map(|r| r.get(c).map_or(0, |s| s.chars().count()))
                .max()
                .unwrap_or(1);
            (longest as f64).clamp(4.0, 30.0)
        })
        .collect();
    let size = if shown.len() <= 6 && cols <= 4 {
        16
    } else if shown.len() <= 9 && cols <= 6 {
        13
    } else {
        11
    };
    let mut note = Vec::new();
    if rows.len() > ROWS {
        note.push(format!(
            "{} {} {} {}",
            ROWS - 1,
            w.w("dari", "of"),
            rows.len() - 1,
            w.w("baris", "rows")
        ));
    }
    if rows.first().map_or(0, Vec::len) > COLS {
        note.push(format!(
            "{COLS} {} {} {}",
            w.w("dari", "of"),
            rows[0].len(),
            w.w("kolom", "columns")
        ));
    }
    let [x, y, wd, _] = AREA;
    let el = json!({"type": "table", "preset": "clean", "x": x, "y": y, "w": wd,
        "columns": weights, "rows": shown, "size": size});
    (el, (!note.is_empty()).then(|| note.join(", ")))
}

/// A real chart made from a chart part's data.
fn chart_element(xml: &str, title: Option<&str>) -> Option<Value> {
    let data = slides_engine::chart_edit::read_chart_data(xml)?;
    if data.series.is_empty() || data.categories.is_empty() {
        return None;
    }
    let kind = slides_engine::chart_edit::chart_kind(xml).unwrap_or_default();
    let base = if kind.contains("doughnut") {
        "doughnut"
    } else if kind.contains("pie") {
        "pie"
    } else if kind.contains("bar") {
        "bar"
    } else if kind.contains("line") {
        "line"
    } else if kind.contains("area") {
        "area"
    } else if kind.contains("scatter") {
        "scatter"
    } else {
        "column"
    };
    let one = matches!(base, "pie" | "doughnut");
    let series: Vec<Value> = data
        .series
        .iter()
        .take(if one { 1 } else { 8 })
        .map(|s| json!({"name": s.name, "values": s.values}))
        .collect();
    let [x, y, w, h] = AREA;
    let mut c = json!({"type": "chart", "chart": base, "x": x, "y": y, "w": w, "h": h,
        "categories": data.categories, "series": series});
    if kind.starts_with("100%") {
        c["stacked"] = json!("percent");
    } else if kind.contains("stacked") {
        c["stacked"] = json!(true);
    }
    if let Some(t) = title {
        c["name"] = json!(t);
    }
    Some(c)
}

/// The deck for `doc` (read with `profile`) as `opts` say.
pub fn make(doc: &Document, profile: &Profile, opts: &Options) -> Result<Made> {
    opts.validate()?;
    let d = defense::extract(doc, profile);
    if d.chapters.is_empty() {
        bail!(
            "no chapters found: a thesis has chapter headings such as \"BAB I PENDAHULUAN\" or \"CHAPTER 1 INTRODUCTION\""
        );
    }
    let lang = opts.lang.clone().unwrap_or_else(|| d.lang.clone());
    let w = W { id: lang == "id" };
    let mut m = Maker {
        d: &d,
        doc,
        w,
        same_lang: lang == d.lang,
        pictures: Pictures::new(),
        cands: Vec::new(),
    };
    m.cover();
    m.thanks();
    m.agenda();
    m.intro();
    m.review();
    m.method();
    m.results();
    m.closing();
    for k in [
        ChapterKind::Introduction,
        ChapterKind::Review,
        ChapterKind::Method,
        ChapterKind::Results,
        ChapterKind::Conclusion,
    ] {
        m.section(k);
    }
    let slides = choose(&mut m, opts.slides);
    let tp = &d.title_page;
    let mut deck = json!({"units": "in", "preset": opts.look, "slides": slides});
    let footer: Vec<String> = [tp.name.clone(), tidy_title(&tp.university)]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    if !footer.is_empty() {
        deck["footer"] = json!({"text": footer.join(" · ")});
    }
    let pictures = std::mem::take(&mut m.pictures);
    // Only the pictures the chosen slides show.
    let used: Vec<String> = pictures
        .keys()
        .filter(|k| deck.to_string().contains(&format!("\"{k}\"")))
        .cloned()
        .collect();
    let pictures: Pictures = pictures
        .into_iter()
        .filter(|(k, _)| used.contains(k))
        .collect();
    Ok(Made {
        deck,
        pictures,
        outline: d,
    })
}

/// The slides that fit in `target`, in order: the most important first,
/// problem and objectives (or conclusion and suggestions) on one slide
/// when only one of them fits, section slides only before slides of
/// their chapter.
fn choose(m: &mut Maker<'_>, target: usize) -> Vec<Value> {
    let cands = std::mem::take(&mut m.cands);
    let mut by_priority: Vec<usize> = (0..cands.len()).collect();
    by_priority.sort_by(|&a, &b| {
        cands[b]
            .priority
            .total_cmp(&cands[a].priority)
            .then(cands[a].order.total_cmp(&cands[b].order))
    });
    let mut chosen: Vec<usize> = by_priority.iter().take(target).copied().collect();
    // Section slides whose chapter has no other slide go; others take
    // their place.
    loop {
        let groups: Vec<u8> = chosen
            .iter()
            .filter(|&&i| !matches!(cands[i].what, What::Section(_)))
            .map(|&i| (cands[i].order / 1000.0).floor() as u8)
            .collect();
        let lonely: Vec<usize> = chosen
            .iter()
            .copied()
            .filter(|&i| matches!(cands[i].what, What::Section(g) if !groups.contains(&g)))
            .collect();
        if lonely.is_empty() {
            break;
        }
        chosen.retain(|i| !lonely.contains(i));
        let next = by_priority
            .iter()
            .copied()
            .find(|i| !chosen.contains(i) && !matches!(cands[*i].what, What::Section(_)));
        match next {
            Some(i) if chosen.len() < target => chosen.push(i),
            _ => break,
        }
    }
    chosen.sort_by(|&a, &b| cands[a].order.total_cmp(&cands[b].order));
    let has = |w: What| chosen.iter().any(|&i| cands[i].what == w);
    let mut out = Vec::new();
    for &i in &chosen {
        let c = &cands[i];
        let slide = match c.what {
            What::Problem if !has(What::Objectives) => {
                m.merged(What::Problem).unwrap_or_else(|| c.slide.clone())
            }
            What::Conclusion if !has(What::Suggestions) => m
                .merged(What::Conclusion)
                .unwrap_or_else(|| c.slide.clone()),
            _ => c.slide.clone(),
        };
        out.push(slide);
    }
    out
}

/// The `.pptx` of a defense deck.
pub fn build(doc: &Document, profile: &Profile, opts: &Options) -> Result<(Presentation, Made)> {
    let made = make(doc, profile, opts)?;
    let pres = slides_author::build_with(&made.deck, None, Some(Arc::new(made.pictures.clone())))?;
    Ok((pres, made))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn titles_in_title_case() {
        assert_eq!(
            tidy_title("PENGARUH KUALITAS PELAYANAN TERHADAP KEPUASAN PELANGGAN PT ABC"),
            "Pengaruh Kualitas Pelayanan terhadap Kepuasan Pelanggan PT ABC"
        );
        assert_eq!(tidy_title("Already Mixed case"), "Already Mixed case");
        assert_eq!(
            tidy_title("ANALISIS PLS-SEM PADA UMKM 2024"),
            "Analisis PLS-SEM pada UMKM 2024"
        );
        assert_eq!(
            tidy_title(
                "THE EFFECT OF DIGITAL SERVICE QUALITY, TRUST, AND EASE OF USE ON E-WALLET USER LOYALTY"
            ),
            "The Effect of Digital Service Quality, Trust, and Ease of Use on E-Wallet User Loyalty"
        );
        assert_eq!(
            tidy_title("STUDI PADA SMK DAN BPJS COVID-19"),
            "Studi pada SMK dan BPJS COVID-19"
        );
        assert_eq!(short_title("Satu dua tiga empat lima", 14), "Satu dua tiga");
        assert_eq!(
            split_hypothesis("H1: Kualitas berpengaruh"),
            ("H1".to_owned(), "Kualitas berpengaruh".to_owned())
        );
        assert!(Options::default().validate().is_ok());
        assert!(
            Options {
                slides: 3,
                ..Options::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            Options {
                look: "neon".into(),
                ..Options::default()
            }
            .validate()
            .is_err()
        );
    }

    /// A small skripsi with lists, a picture, a chart, an equation and a
    /// captioned table, built by `kantor docs build`.
    fn skripsi(dir: &std::path::Path) -> Document {
        let img = crate::cli::render_png::Image {
            width: 40,
            height: 30,
            rgb: [30u8, 90, 160].repeat(40 * 30),
        };
        std::fs::write(dir.join("frame.png"), img.png()).unwrap();
        let h1 = |t: &str| json!({"type": "heading", "level": 1, "text": t, "numbered": false});
        let h2 = |t: &str| json!({"type": "heading", "level": 2, "text": t, "numbered": false});
        let doc = json!({"preset": "skripsi", "blocks": [
            {"type": "paragraph", "style": "Title", "text": "PENGARUH KUALITAS PELAYANAN DAN HARGA TERHADAP KEPUASAN PELANGGAN"},
            "SKRIPSI", "Disusun oleh:", "Siti Rahmawati", "NIM 2101234567", "PROGRAM STUDI MANAJEMEN",
            "FAKULTAS EKONOMI DAN BISNIS", "UNIVERSITAS CONTOH", "MALANG", "2026",
            h1("LEMBAR PENGESAHAN"),
            "Pembimbing I: Dr. Budi Santoso, M.M.", "Pembimbing II: Dewi Lestari, S.E., M.Si.",
            h1("ABSTRAK"),
            "Penelitian ini menguji pengaruh kualitas pelayanan dan harga terhadap kepuasan pelanggan.",
            "Kata kunci: kualitas pelayanan, harga, kepuasan",
            h1("BAB I\nPENDAHULUAN"),
            h2("1.1 Latar Belakang"),
            "Persaingan bisnis ritel semakin ketat (Kotler & Keller, 2016). Pelanggan menuntut layanan yang cepat.",
            "Kepuasan pelanggan menentukan loyalitas dan pembelian ulang.",
            h2("1.2 Rumusan Masalah"),
            {"numbers": ["Apakah kualitas pelayanan berpengaruh terhadap kepuasan pelanggan?",
                         "Apakah harga berpengaruh terhadap kepuasan pelanggan?"]},
            h2("1.3 Tujuan Penelitian"),
            {"numbers": ["Menganalisis pengaruh kualitas pelayanan terhadap kepuasan pelanggan.",
                         "Menganalisis pengaruh harga terhadap kepuasan pelanggan."]},
            h1("BAB II\nTINJAUAN PUSTAKA"),
            h2("2.1 Landasan Teori"),
            {"type": "heading", "level": 3, "text": "2.1.1 Kualitas Pelayanan", "numbered": false},
            "Kualitas pelayanan adalah ukuran seberapa baik layanan memenuhi harapan.",
            {"type": "heading", "level": 3, "text": "2.1.2 Harga", "numbered": false},
            "Harga adalah jumlah uang yang dibayar pelanggan.",
            h2("2.2 Kerangka Pemikiran"),
            {"type": "picture", "path": "frame.png", "width": "8cm", "caption": "Kerangka Pemikiran"},
            h2("2.3 Hipotesis"),
            "H1: Kualitas pelayanan berpengaruh positif terhadap kepuasan pelanggan.",
            "H2: Harga berpengaruh positif terhadap kepuasan pelanggan.",
            h1("BAB III\nMETODE PENELITIAN"),
            h2("3.1 Jenis Penelitian"),
            "Penelitian ini adalah penelitian kuantitatif dengan pendekatan survei.",
            h2("3.2 Populasi dan Sampel"),
            "Sampel penelitian sebanyak 120 responden yang dipilih dengan purposive sampling.",
            h2("3.3 Teknik Analisis Data"),
            "Data dianalisis dengan regresi linear berganda.",
            {"type": "equation", "latex": "Y = a + b_1 X_1 + b_2 X_2 + e", "number": "3.1"},
            "dimana:", "Y = kepuasan pelanggan", "X1 = kualitas pelayanan", "X2 = harga",
            h1("BAB IV\nHASIL DAN PEMBAHASAN"),
            h2("4.1 Hasil Penelitian"),
            "Tabel 4.1 menunjukkan hasil uji hipotesis. Kualitas pelayanan berpengaruh signifikan terhadap kepuasan, sehingga H1 diterima.",
            {"type": "table", "caption": "Hasil Uji Hipotesis",
             "header": ["Hipotesis", "Koefisien", "Sig.", "Keputusan"],
             "rows": [["H1", "0,452", "0,000", "Diterima"], ["H2", "0,326", "0,002", "Diterima"]]},
            {"type": "chart", "chart": "column", "categories": ["Kualitas pelayanan", "Harga"],
             "series": [{"name": "Koefisien", "values": [0.452, 0.326]}], "caption": "Koefisien Regresi"},
            h2("4.2 Pembahasan"),
            "Hasil ini sejalan dengan penelitian terdahulu tentang ritel modern.",
            h1("BAB V\nKESIMPULAN DAN SARAN"),
            h2("5.1 Kesimpulan"),
            {"numbers": ["Kualitas pelayanan berpengaruh positif dan signifikan terhadap kepuasan pelanggan.",
                         "Harga berpengaruh positif dan signifikan terhadap kepuasan pelanggan."]},
            h2("5.2 Saran"),
            "Perusahaan sebaiknya melatih karyawan garis depan. Penelitian berikutnya dapat menambah variabel loyalitas.",
            h1("DAFTAR PUSTAKA"),
            "Kotler, P., & Keller, K. L. (2016). Marketing management. Pearson."
        ]});
        let built = super::super::docs_author::build(&doc, Some(dir)).unwrap();
        Document::from_template_bytes(built.bytes).unwrap()
    }

    fn titles(p: &Presentation) -> Vec<String> {
        let v = super::super::slides::list(p, 0);
        v["slides"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["title"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    #[std::prelude::v1::test]
    fn a_skripsi_becomes_a_defense_deck() {
        let dir = tempfile::tempdir().unwrap();
        let doc = skripsi(dir.path());
        let profile = profile_of(&doc);
        let (p, made) = build(&doc, &profile, &Options::default()).unwrap();
        let d = &made.outline;
        assert_eq!(d.lang, "id");
        assert_eq!(d.title_page.name, "Siti Rahmawati");
        assert_eq!(d.title_page.nim, "2101234567");
        assert_eq!(d.title_page.supervisors.len(), 2, "{:?}", d.title_page);
        assert_eq!(d.research_questions.len(), 2, "{d:#?}");
        assert_eq!(d.objectives.len(), 2);
        assert_eq!(d.hypotheses.len(), 2);
        assert_eq!(d.sample_size, Some(120));
        assert!(
            d.visuals
                .iter()
                .any(|v| matches!(v.kind, VisualKind::Picture { .. })
                    && v.topic == Topic::Framework
                    && v.label.starts_with("Gambar 2")),
            "{:#?}",
            d.visuals
        );
        assert!(d.visuals.iter().any(|v| matches!(&v.kind,
            VisualKind::Table { hypotheses: true, rows, .. } if rows.len() == 3)));
        assert!(
            d.visuals
                .iter()
                .any(|v| matches!(v.kind, VisualKind::Chart { .. }))
        );
        assert!(
            d.visuals.iter().any(|v| matches!(&v.kind,
            VisualKind::Equation { number: Some(n), notes, .. } if n == "3.1" && notes.len() == 3))
        );
        // Fifteen slides, cover first and thanks last, in thesis order.
        assert_eq!(p.len(), DEFAULT_SLIDES);
        let t = titles(&p);
        assert_eq!(
            t[0],
            "Pengaruh Kualitas Pelayanan dan Harga terhadap Kepuasan Pelanggan"
        );
        assert_eq!(t.last().unwrap(), "Terima Kasih");
        let at = |s: &str| {
            t.iter()
                .position(|x| x == s)
                .unwrap_or_else(|| panic!("{s}: {t:?}"))
        };
        assert!(at("Latar Belakang") < at("Rumusan Masalah"));
        assert!(at("Rumusan Masalah") < at("Metode Penelitian"));
        assert!(at("Metode Penelitian") < at("Kesimpulan"));
        assert!(at("Kerangka Pemikiran") < at("Hipotesis Penelitian"));
        // The thesis's picture, table and chart are on the slides; every
        // slide has notes.
        let list = super::super::slides::list(&p, 0);
        let kinds: Vec<String> = list["slides"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|s| s["shapes"].as_array().unwrap().iter())
            .map(|s| s["kind"].as_str().unwrap_or_default().to_owned())
            .collect();
        for k in ["picture", "table", "chart"] {
            assert!(kinds.iter().any(|x| x == k), "{k}: {kinds:?}");
        }
        for s in list["slides"].as_array().unwrap() {
            assert!(s["notes"].is_string(), "{s}");
        }
        // The .pptx opens again with the same slides.
        let again = Presentation::from_bytes(p.to_bytes().unwrap()).unwrap();
        assert_eq!(titles(&again), t);
        // The same thesis, the same file.
        let (p2, _) = build(&doc, &profile, &Options::default()).unwrap();
        assert_eq!(p2.to_bytes().unwrap(), p.to_bytes().unwrap());
    }

    #[std::prelude::v1::test]
    fn short_decks_merge_and_english_labels() {
        let dir = tempfile::tempdir().unwrap();
        let doc = skripsi(dir.path());
        let profile = profile_of(&doc);
        // Seven slides: cover, thanks, conclusions, background, research
        // questions, method, the hypothesis-test table. Objectives and
        // suggestions don't get slides of their own, so they share.
        let opts = Options {
            slides: 7,
            ..Options::default()
        };
        let (p, _) = build(&doc, &profile, &opts).unwrap();
        assert_eq!(p.len(), 7);
        let t = titles(&p);
        assert!(t.iter().any(|x| x == "Rumusan Masalah dan Tujuan"), "{t:?}");
        assert!(t.iter().any(|x| x == "Kesimpulan dan Saran"), "{t:?}");
        for look in ["swiss", "mono"] {
            let opts = Options {
                lang: Some("en".into()),
                look: look.into(),
                slides: 20,
            };
            let (p, _) = build(&doc, &profile, &opts).unwrap();
            let t = titles(&p);
            assert!(p.len() <= 20 && p.len() >= 15, "{t:?}");
            for want in [
                "Background",
                "Research Questions",
                "Research Method",
                "Conclusions",
                "Thank You",
            ] {
                assert!(t.iter().any(|x| x == want), "{want}: {t:?}");
            }
        }
    }

    /// Kantor's own New Thesis template, filled in, makes a deck too.
    #[std::prelude::v1::test]
    fn the_new_thesis_template_makes_a_deck() {
        for profile in Profile::builtin() {
            let details = super::super::docs_thesis::Details {
                title: "Pengaruh Kualitas Layanan terhadap Kepuasan Pelanggan".into(),
                name: "Siti Rahmawati".into(),
                nim: "2101234567".into(),
                program: "Manajemen".into(),
                faculty: "Ekonomi dan Bisnis".into(),
                university: "Universitas Contoh".into(),
                city: "Malang".into(),
                year: "2026".into(),
            };
            let bytes = super::super::docs_thesis::build(&profile, &details).unwrap();
            let doc = Document::from_template_bytes(bytes).unwrap();
            let (p, made) = build(&doc, &profile_of(&doc), &Options::default()).unwrap();
            assert_eq!(
                made.outline.title_page.name, "Siti Rahmawati",
                "{}",
                profile.id
            );
            assert_eq!(made.outline.chapters.len(), 5, "{}", profile.id);
            assert!(p.len() >= MIN_SLIDES, "{}: {:?}", profile.id, titles(&p));
        }
    }
}
