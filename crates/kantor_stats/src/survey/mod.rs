//! Questionnaire import: a Google Forms or Microsoft Forms export (or a
//! paper survey typed into a sheet) to analysis-ready data.
//!
//! The input is the answers sheet as a grid of cells, header row(s)
//! first: each column header is the full question, answers are words
//! ("Sangat Setuju", "SS", "Strongly agree", "Selalu"…), numbers, or
//! checkbox answers joined with ", ".
//!
//! - [`detect`] proposes a [`Plan`]: each column's [`Kind`] (timestamp,
//!   email, name, id, demographic category, Likert item with its
//!   [`ScaleSpec`], number, open text, checkboxes, left out), a short
//!   variable name, the construct of each item (from codes in front of the
//!   questions such as `X1.1`, Google Forms grid titles, or a row of
//!   section headings above the questions), reverse-coding hints (never
//!   applied by themselves), and [`Flag`]s on respondents: duplicate
//!   submissions, the same answer to every item (straight-lining), very
//!   fast completion (when the export has start and end times) and blank
//!   items. Nothing is deleted.
//! - A front end lets the person correct the plan ([`set_construct`],
//!   [`set_kind`], …) and calls [`refresh`] after each change.
//! - [`import`] codes the data (items as numbers, reverse-coded where
//!   confirmed, checkboxes as 0/1 columns) and makes the codebook;
//!   [`sheets`] lays both out (and the flags) as sheets of cells.
//!
//! docs/decisions/0013-questionnaire-import.md explains the choices.

mod checks;
pub mod names;
pub mod scales;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use self::scales::Family;
use crate::data::{Cell, Column, Table, number_key};
use crate::messages::{Error, codes};

/// The language of the names and texts made (codebook headings, sheet
/// names, flags).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    #[default]
    En,
    Id,
}

impl Lang {
    pub fn pick(self, en: &'static str, id: &'static str) -> &'static str {
        match self {
            Lang::En => en,
            Lang::Id => id,
        }
    }
}

/// What a column holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// When the form was sent (or started, or finished). Kept as text.
    Timestamp,
    /// The respondent's email: used to find duplicates, not written.
    Email,
    /// The respondent's name: used to find duplicates, not written.
    Name,
    /// A respondent number or student id: kept as it is.
    Id,
    /// A category (gender, age band, semester…): kept as its text.
    Demographic,
    /// A rating item, coded on its scale.
    Likert,
    /// A number (age in years, income…).
    Numeric,
    /// Open text: kept as it is.
    Text,
    /// Checkboxes: one 0/1 column per option.
    MultiSelect,
    /// Not written.
    Skip,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Likert,
        Kind::Demographic,
        Kind::Numeric,
        Kind::MultiSelect,
        Kind::Text,
        Kind::Id,
        Kind::Timestamp,
        Kind::Email,
        Kind::Name,
        Kind::Skip,
    ];

    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Kind::Timestamp => lang.pick("Timestamp", "Waktu"),
            Kind::Email => lang.pick("Email", "Email"),
            Kind::Name => lang.pick("Name", "Nama"),
            Kind::Id => lang.pick("ID", "ID"),
            Kind::Demographic => lang.pick("Category", "Kategori"),
            Kind::Likert => lang.pick("Likert item", "Item Likert"),
            Kind::Numeric => lang.pick("Number", "Angka"),
            Kind::Text => lang.pick("Open text", "Teks bebas"),
            Kind::MultiSelect => lang.pick("Checkboxes", "Kotak centang"),
            Kind::Skip => lang.pick("Left out", "Tidak dipakai"),
        }
    }

    /// Whether the column goes into the coded data.
    pub fn written(self) -> bool {
        !matches!(self, Kind::Email | Kind::Name | Kind::Skip)
    }
}

/// The scale of a Likert item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScaleSpec {
    pub family: Family,
    /// The family's rungs on this scale, lowest first (word families; see
    /// [`scales`]); empty for numbers.
    #[serde(default)]
    pub rungs: Vec<u8>,
    /// The lowest and highest codes.
    pub min: f64,
    pub max: f64,
}

/// One answer coded.
#[derive(Clone, Debug, PartialEq)]
pub enum Coded {
    Blank,
    Value(f64),
    /// Not on the scale: the answer as written.
    Off(String),
}

impl ScaleSpec {
    /// A word scale with these rungs, coded 1…k.
    pub fn words(family: Family, rungs: Vec<u8>) -> Self {
        let max = rungs.len().max(1) as f64;
        Self {
            family,
            rungs,
            min: 1.0,
            max,
        }
    }

    pub fn numbers(min: f64, max: f64) -> Self {
        Self {
            family: Family::Numbers,
            rungs: Vec::new(),
            min,
            max,
        }
    }

    /// The number of points.
    pub fn points(&self) -> usize {
        (self.max - self.min).round().max(0.0) as usize + 1
    }

    fn in_range(&self, x: f64) -> bool {
        x.fract() == 0.0 && x >= self.min && x <= self.max
    }

    /// The code of an answer (before any reversing).
    pub fn code(&self, cell: &Cell) -> Coded {
        let text = match cell {
            Cell::Missing => return Coded::Blank,
            Cell::Num(x) if !x.is_finite() => return Coded::Blank,
            Cell::Num(x) => {
                return if self.in_range(*x) {
                    Coded::Value(*x)
                } else {
                    Coded::Off(number_key(*x))
                };
            }
            Cell::Text(s) => s.trim(),
        };
        if text.is_empty() {
            return Coded::Blank;
        }
        if let Ok(x) = text.replace(',', ".").parse::<f64>() {
            return if self.in_range(x) {
                Coded::Value(x)
            } else {
                Coded::Off(text.to_owned())
            };
        }
        if self.family != Family::Numbers
            && let Some(r) = scales::rank(self.family, text)
            && let Some(at) = self.rungs.iter().position(|x| *x == r)
        {
            return Coded::Value(self.min + at as f64);
        }
        match scales::split_number(text).0 {
            Some(x) if self.in_range(x) => Coded::Value(x),
            _ => Coded::Off(text.to_owned()),
        }
    }

    /// "Agreement, 5 points (1–5)".
    pub fn describe(&self, lang: Lang) -> String {
        let points = match lang {
            Lang::En => "points",
            Lang::Id => "poin",
        };
        format!(
            "{}, {} {points} ({}–{})",
            self.family.label(lang),
            self.points(),
            number_key(self.min),
            number_key(self.max)
        )
    }
}

/// A code and its label.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ValueLabel {
    pub value: f64,
    pub label: String,
}

/// Why an item may be reverse-coded.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReverseHint {
    /// A negative word in the statement ("tidak", "not").
    pub word: Option<String>,
    /// Its corrected item–total correlation within its construct, when
    /// negative.
    pub r: Option<f64>,
}

/// What [`refresh`] found in a column.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ColumnInfo {
    /// Cases answering, and leaving it blank.
    pub filled: usize,
    pub blank: usize,
    /// Up to three different answers, as written.
    pub samples: Vec<String>,
    /// Answers not on the scale (Likert items), with their counts.
    pub off_scale: Vec<(String, usize)>,
    pub reverse_hint: Option<ReverseHint>,
    /// Codes and labels (Likert items, checkboxes).
    pub value_labels: Vec<ValueLabel>,
    /// Categories or options and how many chose each.
    pub counts: Vec<(String, usize)>,
}

/// One column of the answers and what to make of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanColumn {
    /// The column in the answers (0-based).
    pub source: usize,
    /// The header as written.
    pub header: String,
    /// The section heading or grid title above the question, if any.
    #[serde(default)]
    pub section: Option<String>,
    /// The question without its code or grid title.
    pub question: String,
    pub kind: Kind,
    /// The variable name (for checkboxes, the prefix of the 0/1 columns).
    pub name: String,
    /// The construct (variable) a Likert item measures: `X1`, `Y`, `KP`.
    #[serde(default)]
    pub construct: Option<String>,
    #[serde(default)]
    pub scale: Option<ScaleSpec>,
    /// Reverse-code the item: x → min + max − x (only when the person
    /// confirmed it).
    #[serde(default)]
    pub reverse: bool,
    /// Checkbox options, or a category's values in order.
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default, skip_deserializing)]
    pub info: ColumnInfo,
}

/// A construct: its short name, its label (a grid title or section) and
/// its items' variable names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Construct {
    pub name: String,
    #[serde(default)]
    pub label: Option<String>,
    pub items: Vec<String>,
}

/// What a flag says about a respondent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    /// The same person (email or name) sent the same answers again.
    /// [earlier row]
    Duplicate,
    /// The same email or name answered twice, differently. [earlier row]
    SameRespondent,
    /// Every answer identical (and no identifying column): possibly sent
    /// twice. [earlier row]
    IdenticalAnswers,
    /// The same answer to every Likert item. [answer, items]
    StraightLining,
    /// Finished much faster than the others. [duration, median]
    Speeder,
    /// Likert items left blank. [blank, items]
    Incomplete,
}

impl Check {
    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Check::Duplicate => lang.pick("Duplicate", "Duplikat"),
            Check::SameRespondent => lang.pick("Answered twice", "Mengisi dua kali"),
            Check::IdenticalAnswers => lang.pick("Identical answers", "Jawaban identik"),
            Check::StraightLining => lang.pick("Same answer to all items", "Jawaban sama semua"),
            Check::Speeder => lang.pick("Very fast", "Terlalu cepat"),
            Check::Incomplete => lang.pick("Blank items", "Item kosong"),
        }
    }
}

/// A respondent to look at (nothing is deleted).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flag {
    pub check: Check,
    /// The case (0-based, in the coded data).
    pub case: usize,
    /// Its row in the answers sheet (1-based).
    pub row: usize,
    pub args: Vec<String>,
}

impl Flag {
    /// What the flag says, in `lang`.
    pub fn text(&self, lang: Lang) -> String {
        let a = |i: usize| self.args.get(i).map(String::as_str).unwrap_or("?");
        match (self.check, lang) {
            (Check::Duplicate, Lang::En) => {
                format!("same respondent and same answers as row {}", a(0))
            }
            (Check::Duplicate, Lang::Id) => {
                format!("responden dan jawaban sama dengan baris {}", a(0))
            }
            (Check::SameRespondent, Lang::En) => {
                format!("same {} as row {}, different answers", a(1), a(0))
            }
            (Check::SameRespondent, Lang::Id) => {
                format!("{} sama dengan baris {}, jawaban berbeda", a(1), a(0))
            }
            (Check::IdenticalAnswers, Lang::En) => {
                format!("every answer identical to row {}", a(0))
            }
            (Check::IdenticalAnswers, Lang::Id) => {
                format!("semua jawaban identik dengan baris {}", a(0))
            }
            (Check::StraightLining, Lang::En) => {
                format!("answered {} to all {} items", a(0), a(1))
            }
            (Check::StraightLining, Lang::Id) => {
                format!("menjawab {} pada semua {} item", a(0), a(1))
            }
            (Check::Speeder, Lang::En) => format!(
                "finished in {} (median {}): less than a third of the usual time",
                a(0),
                a(1)
            ),
            (Check::Speeder, Lang::Id) => format!(
                "selesai dalam {} (median {}): kurang dari sepertiga waktu biasanya",
                a(0),
                a(1)
            ),
            (Check::Incomplete, Lang::En) => format!("{} of {} items blank", a(0), a(1)),
            (Check::Incomplete, Lang::Id) => format!("{} dari {} item kosong", a(0), a(1)),
        }
    }
}

/// A note on the whole import.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    pub code: String,
    pub args: Vec<String>,
}

/// Notice codes. Arguments are listed after each.
pub mod notices {
    /// Only a submission time: very fast respondents can't be found. []
    pub const NO_DURATION: &str = "no_duration";
    /// Two columns would get the same name. [name]
    pub const DUPLICATE_NAME: &str = "duplicate_name";
    /// Likert items without a construct. [count]
    pub const UNGROUPED: &str = "ungrouped";
    /// Answers not on an item's scale (made blank). [variable, answers]
    pub const OFF_SCALE: &str = "off_scale";
    /// The first row held section headings, the second the questions. []
    pub const SECTION_ROW: &str = "section_row";
    /// A construct has a single item. [construct]
    pub const ONE_ITEM: &str = "one_item";
}

impl Notice {
    fn new(code: &str, args: &[&str]) -> Self {
        Self {
            code: code.to_owned(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
        }
    }

    pub fn text(&self, lang: Lang) -> String {
        let a = |i: usize| self.args.get(i).map(String::as_str).unwrap_or("?");
        match (self.code.as_str(), lang) {
            (notices::NO_DURATION, Lang::En) => "The export has only the time each response was sent, not when it was started, so very fast respondents can't be found.".to_owned(),
            (notices::NO_DURATION, Lang::Id) => "Ekspor hanya berisi waktu kirim, bukan waktu mulai mengisi, sehingga responden yang terlalu cepat tidak dapat dideteksi.".to_owned(),
            (notices::DUPLICATE_NAME, Lang::En) => format!("Two columns are named {}: rename one.", a(0)),
            (notices::DUPLICATE_NAME, Lang::Id) => format!("Dua kolom bernama {}: ganti salah satunya.", a(0)),
            (notices::UNGROUPED, Lang::En) => format!("{} Likert items have no construct yet: select them and type the construct.", a(0)),
            (notices::UNGROUPED, Lang::Id) => format!("{} item Likert belum punya konstruk: pilih item-itemnya lalu ketik konstruknya.", a(0)),
            (notices::OFF_SCALE, Lang::En) => format!("{}: answers not on the scale are left blank: {}", a(0), a(1)),
            (notices::OFF_SCALE, Lang::Id) => format!("{}: jawaban di luar skala dikosongkan: {}", a(0), a(1)),
            (notices::SECTION_ROW, Lang::En) => "The first row holds section headings: they became the constructs.".to_owned(),
            (notices::SECTION_ROW, Lang::Id) => "Baris pertama berisi judul bagian: dijadikan konstruk.".to_owned(),
            (notices::ONE_ITEM, Lang::En) => format!("Construct {} has a single item: validity and reliability need two or more.", a(0)),
            (notices::ONE_ITEM, Lang::Id) => format!("Konstruk {} hanya punya satu item: uji validitas dan reliabilitas butuh dua atau lebih.", a(0)),
            (code, _) => code.to_owned(),
        }
    }
}

/// The detected (and corrected) import.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    #[serde(default)]
    pub lang: Lang,
    /// Header rows above the answers: 1, or 2 when a row of section
    /// headings is above the questions.
    #[serde(default = "one")]
    pub header_rows: usize,
    pub columns: Vec<PlanColumn>,
    /// Responses (non-empty rows below the header).
    #[serde(default, skip_deserializing)]
    pub cases: usize,
    #[serde(default, skip_deserializing)]
    pub constructs: Vec<Construct>,
    #[serde(default, skip_deserializing)]
    pub flags: Vec<Flag>,
    #[serde(default, skip_deserializing)]
    pub notices: Vec<Notice>,
}

fn one() -> usize {
    1
}

/// The text of a cell (numbers as written by [`number_key`]).
pub fn cell_text(c: &Cell) -> String {
    match c {
        Cell::Num(x) if x.is_finite() => number_key(*x),
        Cell::Text(s) => s.trim().to_owned(),
        _ => String::new(),
    }
}

fn blank(c: &Cell) -> bool {
    cell_text(c).is_empty()
}

fn at(grid: &[Vec<Cell>], r: usize, c: usize) -> &Cell {
    grid.get(r)
        .and_then(|row| row.get(c))
        .unwrap_or(&Cell::Missing)
}

fn width(grid: &[Vec<Cell>]) -> usize {
    grid.iter().map(Vec::len).max().unwrap_or(0)
}

/// The rows (grid indexes) holding responses: below the header, not
/// entirely blank.
pub fn case_rows(grid: &[Vec<Cell>], header_rows: usize) -> Vec<usize> {
    (header_rows.min(grid.len())..grid.len())
        .filter(|&r| grid[r].iter().any(|c| !blank(c)))
        .collect()
}

fn small_int(x: f64) -> bool {
    x.fract() == 0.0 && (0.0..=10.0).contains(&x)
}

/// A number as typed: `21`, `3,5`, `21 tahun`.
pub fn number_of(c: &Cell) -> Option<f64> {
    if let Some(x) = c.number() {
        return Some(x);
    }
    let text = cell_text(c);
    let first = text.split_whitespace().next()?;
    let first = if first.matches(',').count() == 1 && !first.contains('.') {
        first.replace(',', ".")
    } else {
        first.to_owned()
    };
    first.parse::<f64>().ok().filter(|x| x.is_finite())
}

/// The best word family of answers and how many it reads.
fn best_family(texts: &[String]) -> Option<(Family, usize)> {
    let mut best: Option<(Family, usize)> = None;
    for f in Family::WORDS {
        let n = texts
            .iter()
            .filter(|t| scales::rank(f, t).is_some())
            .count();
        if n > 0 && best.is_none_or(|(_, b)| n > b) {
            best = Some((f, n));
        }
    }
    best
}

/// Whether the first row holds section headings over the questions in the
/// second (paper surveys typed into a sheet).
fn has_section_row(grid: &[Vec<Cell>]) -> bool {
    if grid.len() < 4 {
        return false;
    }
    let w = width(grid);
    let rated: Vec<usize> = (0..w)
        .filter(|&c| {
            let texts: Vec<String> = (2..grid.len())
                .map(|r| cell_text(at(grid, r, c)))
                .filter(|t| !t.is_empty())
                .collect();
            if texts.len() < 2 {
                return false;
            }
            let words = best_family(&texts).map_or(0, |(_, n)| n);
            let ints = texts
                .iter()
                .filter(|t| t.parse::<f64>().is_ok_and(small_int))
                .count();
            (words + ints) * 10 >= texts.len() * 8
        })
        .collect();
    if rated.len() < 2 {
        return false;
    }
    let questions = rated.iter().all(|&c| {
        let t = cell_text(at(grid, 1, c));
        !t.is_empty()
            && t.parse::<f64>().is_err()
            && Family::WORDS.iter().all(|f| scales::rank(*f, &t).is_none())
    });
    let gaps = rated.iter().any(|&c| blank(at(grid, 0, c)));
    let named = rated.iter().any(|&c| !blank(at(grid, 0, c)));
    questions && gaps && named
}

/// Options of a checkbox question (answers joined with ", " or ";"),
/// or `None` when the column isn't one.
fn checkbox_options(texts: &[String]) -> Option<Vec<String>> {
    let sep = if texts.iter().any(|t| t.contains(';')) {
        ";"
    } else {
        ", "
    };
    let mut order: Vec<String> = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut multi = 0;
    for t in texts {
        let parts: Vec<&str> = t
            .split(sep)
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if parts.len() >= 2 {
            multi += 1;
        }
        for p in parts {
            let n = counts.entry(p.to_owned()).or_default();
            if *n == 0 {
                order.push(p.to_owned());
            }
            *n += 1;
        }
    }
    if multi == 0 || multi * 10 < texts.len() {
        return None;
    }
    let total: usize = counts.values().sum();
    let recurring: usize = counts.values().filter(|n| **n >= 2).sum();
    if recurring * 10 < total * 7 {
        return None;
    }
    let options: Vec<String> = order.into_iter().filter(|o| counts[o] >= 2).collect();
    let long = options.iter().map(|o| o.chars().count()).sum::<usize>() > options.len() * 60;
    (options.len() >= 2 && options.len() <= 25 && !long).then_some(options)
}

/// A checkbox answer's pieces: split at commas and semicolons, trimmed.
fn pieces(text: &str) -> Vec<&str> {
    text.split([',', ';'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect()
}

/// Where `option`'s pieces run in `parts` (an option may hold a comma).
fn find_run(parts: &[&str], option: &str) -> Option<usize> {
    let o = pieces(option);
    if o.is_empty() || o.len() > parts.len() {
        return None;
    }
    (0..=parts.len() - o.len()).find(|&i| parts[i..i + o.len()] == o[..])
}

/// Whether `answer` (checkboxes joined with ", " or ";") includes `option`.
pub fn chose(answer: &str, option: &str) -> bool {
    answer.trim() == option.trim() || find_run(&pieces(answer), option).is_some()
}

/// What's left of a checkbox answer after its known options: an "Other"
/// answer typed in.
fn other_part(answer: &str, options: &[String]) -> String {
    if options.iter().any(|o| answer.trim() == o.trim()) {
        return String::new();
    }
    let mut parts = pieces(answer);
    // Longest first, so an option inside another isn't cut out of it.
    let mut opts: Vec<&String> = options.iter().collect();
    opts.sort_by_key(|o| std::cmp::Reverse(pieces(o).len()));
    for o in opts {
        while let Some(i) = find_run(&parts, o) {
            parts.drain(i..i + pieces(o).len());
        }
    }
    parts.join(", ")
}

/// Category values in their natural order: by the first number in them
/// (age bands, semesters) when every value has one, else alphabetically.
fn sort_categories(values: &mut [String]) {
    let key = |s: &str| -> Option<f64> {
        let digits: String = s
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let x: f64 = digits.trim_end_matches('.').parse().ok()?;
        let t = s.trim_start();
        let bump = if t.starts_with('<') || t.to_lowercase().starts_with("kurang") {
            -0.5
        } else if t.starts_with('>') || t.to_lowercase().starts_with("lebih") {
            0.5
        } else {
            0.0
        };
        Some(x + bump)
    };
    if values.iter().all(|v| key(v).is_some()) {
        values.sort_by(|a, b| key(a).unwrap_or(0.0).total_cmp(&key(b).unwrap_or(0.0)));
    } else {
        values.sort_by_key(|v| v.to_lowercase());
    }
}

/// The kind of a column from its header and answers, and its word family
/// for Likert items.
fn classify(header: &str, cells: &[&Cell]) -> (Kind, Option<Family>) {
    use names::MetaHeader as M;
    let filled: Vec<&Cell> = cells.iter().copied().filter(|c| !blank(c)).collect();
    if filled.is_empty() {
        return (Kind::Skip, None);
    }
    match names::meta_header(header) {
        Some(M::Timestamp | M::Start | M::End) => return (Kind::Timestamp, None),
        Some(M::Email) => return (Kind::Email, None),
        Some(M::Name) => return (Kind::Name, None),
        Some(M::Id) => return (Kind::Id, None),
        None => {}
    }
    let n = filled.len();
    let texts: Vec<String> = filled.iter().map(|c| cell_text(c)).collect();
    let emails = texts
        .iter()
        .filter(|t| t.contains('@') && t.contains('.') && !t.contains(' '))
        .count();
    if emails * 10 >= n * 8 {
        return (Kind::Email, None);
    }
    let numbers: Vec<f64> = filled.iter().filter_map(|c| c.number()).collect();
    let all_numbers = numbers.len() == n;
    let distinct = |v: &[String]| {
        let mut d: Vec<String> = v.iter().map(|t| t.to_lowercase()).collect();
        d.sort();
        d.dedup();
        d.len()
    };
    let ints = numbers.iter().filter(|x| small_int(**x)).count();
    if let Some((f, words)) = best_family(&texts)
        && words * 2 >= n
        && (words + ints) * 10 >= n * 9
    {
        return (Kind::Likert, Some(f));
    }
    if names::demographic_header(header) {
        if !all_numbers || distinct(&texts) <= 6 {
            return (Kind::Demographic, None);
        }
        return (Kind::Numeric, None);
    }

    if all_numbers {
        let max = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if ints == n
            && distinct(&texts) <= 11
            && max >= 2.0
            && !names::amount_header(header)
            && (max <= 7.0 || names::item_code(header).is_some() || max == 10.0)
        {
            return (Kind::Likert, Some(Family::Numbers));
        }
        return (Kind::Numeric, None);
    }
    // "5 - Sangat setuju" with words the ladders don't know.
    let led = texts
        .iter()
        .filter(|t| scales::split_number(t).0.is_some_and(small_int))
        .count();
    if led > 0 && led + ints == n {
        return (Kind::Likert, Some(Family::Numbers));
    }
    if checkbox_options(&texts).is_some() {
        return (Kind::MultiSelect, None);
    }
    let d = distinct(&texts);
    if d <= 12 && d * 2 <= n {
        return (Kind::Demographic, None);
    }
    let numeric = filled.iter().filter(|c| number_of(c).is_some()).count();
    if numeric * 10 >= n * 9 {
        return (Kind::Numeric, None);
    }
    (Kind::Text, None)
}

/// Propose a plan for the answers in `grid` (header row(s) first).
pub fn detect(grid: &[Vec<Cell>], lang: Lang) -> Plan {
    let header_rows = if has_section_row(grid) { 2 } else { 1 };
    let rows = case_rows(grid, header_rows);
    let w = width(grid);
    let mut columns = Vec::with_capacity(w);
    let mut section: Option<String> = None;
    let mut families: Vec<Option<Family>> = Vec::with_capacity(w);
    for c in 0..w {
        let (header, sec) = if header_rows == 2 {
            let top = cell_text(at(grid, 0, c));
            let q = cell_text(at(grid, 1, c));
            if q.is_empty() {
                section = None;
                (top, None)
            } else {
                if !top.is_empty() {
                    section = Some(top);
                }
                (q, section.clone())
            }
        } else {
            (cell_text(at(grid, 0, c)), None)
        };
        let cells: Vec<&Cell> = rows.iter().map(|&r| at(grid, r, c)).collect();
        let (kind, family) = if header.is_empty() && cells.iter().all(|c| blank(c)) {
            (Kind::Skip, None)
        } else {
            classify(&header, &cells)
        };
        families.push(family);
        let (sec, question) = match names::grid_row(&header) {
            Some((title, row)) if sec.is_none() => (Some(title), row),
            _ => (sec, header.clone()),
        };
        let options = match kind {
            Kind::MultiSelect => {
                let texts: Vec<String> = cells
                    .iter()
                    .map(|c| cell_text(c))
                    .filter(|t| !t.is_empty())
                    .collect();
                checkbox_options(&texts).unwrap_or_default()
            }
            Kind::Demographic => categories(&cells),
            _ => Vec::new(),
        };
        columns.push(PlanColumn {
            source: c,
            header: header.clone(),
            section: sec,
            question,
            kind,
            name: String::new(),
            construct: None,
            scale: None,
            reverse: false,
            options,
            info: ColumnInfo::default(),
        });
    }
    // One scale per family: the smallest form holding every answer seen.
    let mut seen: BTreeMap<Family, Vec<u8>> = BTreeMap::new();
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for (col, fam) in columns.iter().zip(&families) {
        let Some(f) = *fam else { continue };
        for &r in &rows {
            let cell = at(grid, r, col.source);
            if f == Family::Numbers {
                let x = cell
                    .number()
                    .or_else(|| scales::split_number(&cell_text(cell)).0);
                if let Some(x) = x.filter(|x| small_int(*x)) {
                    lo = lo.min(x);
                    hi = hi.max(x);
                }
            } else if let Some(k) = scales::rank(f, &cell_text(cell)) {
                seen.entry(f).or_default().push(k);
            }
        }
    }
    let numbers = (lo.is_finite() && hi > lo).then(|| {
        let min = if lo <= 0.0 { 0.0 } else { 1.0 };
        ScaleSpec::numbers(min, hi.max(min + 1.0))
    });
    for (col, fam) in columns.iter_mut().zip(&families) {
        col.scale = match fam {
            Some(Family::Numbers) => numbers.clone(),
            Some(f) => seen.get_mut(f).map(|v| {
                v.sort_unstable();
                v.dedup();
                ScaleSpec::words(*f, scales::form_for(*f, v))
            }),
            None => None,
        };
        if col.kind == Kind::Likert && col.scale.is_none() {
            col.kind = Kind::Numeric;
        }
    }
    let mut plan = Plan {
        lang,
        header_rows,
        columns,
        cases: rows.len(),
        constructs: Vec::new(),
        flags: Vec::new(),
        notices: Vec::new(),
    };
    name_columns(&mut plan);
    refresh(grid, &mut plan);
    plan
}

/// A category column's values in order.
fn categories(cells: &[&Cell]) -> Vec<String> {
    let mut values: Vec<String> = Vec::new();
    for c in cells {
        let t = cell_text(c);
        if !t.is_empty() && !values.iter().any(|v| v.eq_ignore_ascii_case(&t)) {
            values.push(t);
        }
    }
    sort_categories(&mut values);
    values
}

/// Variable names and constructs: from item codes in the questions
/// (`X1.1`), else from grid titles or section headings (initials: `KP.1`),
/// else the items are numbered (`Q1`, `P1` in Indonesian) for the person
/// to group.
fn name_columns(plan: &mut Plan) {
    let likert: Vec<usize> = (0..plan.columns.len())
        .filter(|&i| plan.columns[i].kind == Kind::Likert)
        .collect();
    let codes: Vec<(usize, (String, u32, String))> = likert
        .iter()
        .filter_map(|&i| names::item_code(&plan.columns[i].header).map(|c| (i, c)))
        .collect();
    let numbering = !codes.is_empty()
        && codes
            .iter()
            .all(|(_, (c, _, _))| names::numbering_only(c) && *c == codes[0].1.0);
    let use_codes = !codes.is_empty() && codes.len() * 2 >= likert.len() && !numbering;
    if use_codes {
        for (i, (construct, item, question)) in &codes {
            let col = &mut plan.columns[*i];
            col.construct = Some(construct.clone());
            col.name = format!("{construct}.{item}");
            if !question.is_empty() {
                col.question = question.clone();
            }
        }
    } else {
        // Sections (grid titles, a heading row) become constructs.
        let mut short: Vec<(String, String)> = Vec::new();
        for &i in &likert {
            let Some(sec) = plan.columns[i].section.clone() else {
                continue;
            };
            let name = match short.iter().find(|(s, _)| *s == sec) {
                Some((_, n)) => n.clone(),
                None => {
                    let base = names::initials(&sec);
                    let mut n = base.clone();
                    let mut k = 2;
                    while short.iter().any(|(_, m)| m.eq_ignore_ascii_case(&n)) {
                        n = format!("{base}{k}");
                        k += 1;
                    }
                    short.push((sec.clone(), n.clone()));
                    n
                }
            };
            plan.columns[i].construct = Some(name);
        }
        let groups: Vec<String> = short.into_iter().map(|(_, n)| n).collect();
        for g in &groups {
            renumber(plan, g);
        }
    }
    // Items left ungrouped are named after their column (Q9: the ninth).
    let prefix = plan.lang.pick("Q", "P");
    for &i in &likert {
        let col = &mut plan.columns[i];
        if col.name.is_empty() {
            let plain = format!("{prefix}{}", col.source + 1);
            col.name = if numbering {
                names::item_code(&col.header)
                    .map(|(c, n, _)| format!("{c}{n}"))
                    .unwrap_or(plain)
            } else {
                plain
            };
            if numbering
                && let Some((_, _, q)) = names::item_code(&col.header)
                && !q.is_empty()
            {
                col.question = q;
            }
        }
    }
    for col in &mut plan.columns {
        if col.name.is_empty() {
            col.name = names::slug(&col.question);
            // Its 0/1 columns add `_1`, `_2`…: keep the prefix short.
            if col.kind == Kind::MultiSelect {
                col.name = col.name.split('_').take(2).collect::<Vec<_>>().join("_");
            }
        }
    }
    unique_names(plan);
}

/// Make names unique (ignoring case): `usia`, `usia_2`.
fn unique_names(plan: &mut Plan) {
    let mut taken: Vec<String> = Vec::new();
    for col in &mut plan.columns {
        let base = col.name.clone();
        let mut name = base.clone();
        let mut k = 2;
        while taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
            name = format!("{base}_{k}");
            k += 1;
        }
        taken.push(name.clone());
        col.name = name;
    }
}

/// Name construct `c`'s items `c.1`, `c.2`, … in column order.
fn renumber(plan: &mut Plan, c: &str) {
    let mut k = 0;
    for col in &mut plan.columns {
        if col.kind == Kind::Likert && col.construct.as_deref() == Some(c) {
            k += 1;
            col.name = format!("{c}.{k}");
        }
    }
}

/// Put the columns at `idx` (indexes into `plan.columns`) in construct
/// `construct` (none when empty) and number its items again; items moved
/// out of another construct leave it numbered again too.
pub fn set_construct(plan: &mut Plan, idx: &[usize], construct: &str) {
    let c = construct.trim().replace(' ', "_");
    let mut touched: Vec<String> = Vec::new();
    for &i in idx {
        let Some(col) = plan.columns.get_mut(i) else {
            continue;
        };
        if col.kind != Kind::Likert {
            continue;
        }
        if let Some(old) = col.construct.take()
            && !touched.contains(&old)
        {
            touched.push(old);
        }
        col.construct = (!c.is_empty()).then(|| c.clone());
    }
    if !c.is_empty() {
        touched.push(c.clone());
    }
    for t in &touched {
        renumber(plan, t);
    }
    // Items left without a construct get plain numbers.
    let prefix = plan.lang.pick("Q", "P");
    for &i in idx {
        if let Some(col) = plan.columns.get_mut(i)
            && col.kind == Kind::Likert
            && col.construct.is_none()
        {
            col.name = format!("{prefix}{}", col.source + 1);
        }
    }
    unique_names(plan);
}

/// Change the kind of the columns at `idx`. A column becoming a Likert
/// item gets the scale its answers fit (or the plan's most common one).
pub fn set_kind(grid: &[Vec<Cell>], plan: &mut Plan, idx: &[usize], kind: Kind) {
    let rows = case_rows(grid, plan.header_rows);
    for &i in idx {
        let Some(col) = plan.columns.get(i) else {
            continue;
        };
        let source = col.source;
        let cells: Vec<&Cell> = rows.iter().map(|&r| at(grid, r, source)).collect();
        let scale = if kind == Kind::Likert && col.scale.is_none() {
            Some(scale_for(&cells, plan))
        } else {
            col.scale.clone()
        };
        let options = match kind {
            Kind::MultiSelect => {
                let texts: Vec<String> = cells
                    .iter()
                    .map(|c| cell_text(c))
                    .filter(|t| !t.is_empty())
                    .collect();
                checkbox_options(&texts).unwrap_or_else(|| categories(&cells))
            }
            Kind::Demographic => categories(&cells),
            _ => Vec::new(),
        };
        let col = &mut plan.columns[i];
        if kind != Kind::Likert {
            col.construct = None;
            col.reverse = false;
            if col.kind == Kind::Likert {
                col.name = names::slug(&col.question);
            }
        } else if col.kind != Kind::Likert {
            let prefix = plan.lang.pick("Q", "P");
            col.name = format!("{prefix}{}", col.source + 1);
        }
        col.kind = kind;
        col.scale = scale;
        col.options = options;
    }
    unique_names(plan);
}

/// The scale a column's answers fit: the word family they use (on the
/// plan's form for it, if any), else numbers.
fn scale_for(cells: &[&Cell], plan: &Plan) -> ScaleSpec {
    let texts: Vec<String> = cells
        .iter()
        .map(|c| cell_text(c))
        .filter(|t| !t.is_empty())
        .collect();
    if let Some((f, _)) = best_family(&texts) {
        if let Some(s) = plan
            .columns
            .iter()
            .filter_map(|c| c.scale.as_ref())
            .find(|s| s.family == f)
        {
            return s.clone();
        }
        let mut seen: Vec<u8> = texts.iter().filter_map(|t| scales::rank(f, t)).collect();
        seen.sort_unstable();
        seen.dedup();
        return ScaleSpec::words(f, scales::form_for(f, &seen));
    }
    if let Some(s) = plan
        .columns
        .iter()
        .filter_map(|c| c.scale.as_ref())
        .find(|s| s.family == Family::Numbers)
    {
        return s.clone();
    }
    let hi = cells
        .iter()
        .filter_map(|c| number_of(c))
        .fold(5.0_f64, f64::max)
        .min(10.0);
    ScaleSpec::numbers(1.0, hi)
}

/// The constructs of the plan's Likert items, in order of first item.
pub fn constructs(plan: &Plan) -> Vec<Construct> {
    let mut out: Vec<Construct> = Vec::new();
    for col in &plan.columns {
        if col.kind != Kind::Likert {
            continue;
        }
        let Some(c) = &col.construct else { continue };
        match out.iter_mut().find(|x| x.name == *c) {
            Some(x) => x.items.push(col.name.clone()),
            None => out.push(Construct {
                name: c.clone(),
                label: col.section.clone(),
                items: vec![col.name.clone()],
            }),
        }
    }
    out
}

/// A Likert column's plan index, codes per case (reversed where
/// marked) and raw codes.
type ItemValues = (usize, Vec<Option<f64>>, Vec<Option<f64>>);

/// The coded values of the Likert columns: `(plan index, codes per case
/// (reversed where marked), raw codes)`.
fn coded_items(grid: &[Vec<Cell>], plan: &Plan, rows: &[usize]) -> Vec<ItemValues> {
    plan.columns
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == Kind::Likert)
        .filter_map(|(i, c)| {
            let s = c.scale.as_ref()?;
            let raw: Vec<Option<f64>> = rows
                .iter()
                .map(|&r| match s.code(at(grid, r, c.source)) {
                    Coded::Value(x) => Some(x),
                    _ => None,
                })
                .collect();
            let coded = raw
                .iter()
                .map(|x| x.map(|x| if c.reverse { s.min + s.max - x } else { x }))
                .collect();
            Some((i, coded, raw))
        })
        .collect()
}

/// Recompute what the plan shows after a change: each column's answers,
/// value labels and off-scale answers, the constructs, reverse-coding
/// hints, the flags and the notices.
pub fn refresh(grid: &[Vec<Cell>], plan: &mut Plan) {
    let rows = case_rows(grid, plan.header_rows);
    plan.cases = rows.len();
    let lang = plan.lang;
    for col in &mut plan.columns {
        col.info = column_info(grid, &rows, col, lang);
    }
    plan.constructs = constructs(plan);
    let items = coded_items(grid, plan, &rows);
    // Reverse-coding hints: wording, and a negative corrected item–total
    // correlation within the construct.
    for c in plan.constructs.clone() {
        let members: Vec<&ItemValues> = items
            .iter()
            .filter(|(i, _, _)| plan.columns[*i].construct.as_deref() == Some(c.name.as_str()))
            .collect();
        if members.len() < 3 {
            continue;
        }
        for (k, (i, values, _)) in members.iter().enumerate() {
            let rest: Vec<Option<f64>> = (0..rows.len())
                .map(|r| {
                    let mut sum = 0.0;
                    for (j, (_, v, _)) in members.iter().enumerate() {
                        if j != k {
                            sum += v[r]?;
                        }
                    }
                    Some(sum)
                })
                .collect();
            if let Some(r) = checks::pearson(values, &rest)
                && r < 0.0
            {
                let hint = plan.columns[*i]
                    .info
                    .reverse_hint
                    .get_or_insert_with(ReverseHint::default);
                hint.r = Some(r);
            }
        }
    }
    plan.flags = checks::flags(grid, plan, &rows, &items);
    let mut notices = Vec::new();
    if plan.header_rows == 2 {
        notices.push(Notice::new(notices::SECTION_ROW, &[]));
    }
    let times: Vec<names::MetaHeader> = plan
        .columns
        .iter()
        .filter(|c| c.kind == Kind::Timestamp)
        .filter_map(|c| names::meta_header(&c.header))
        .collect();
    if times.contains(&names::MetaHeader::Timestamp)
        && !(times.contains(&names::MetaHeader::Start) && times.contains(&names::MetaHeader::End))
    {
        notices.push(Notice::new(notices::NO_DURATION, &[]));
    }
    let mut seen: Vec<String> = Vec::new();
    for col in plan.columns.iter().filter(|c| c.kind.written()) {
        let vars: Vec<String> = match col.kind {
            Kind::MultiSelect => dummy_names(col),
            _ => vec![col.name.clone()],
        };
        for n in vars {
            if seen.iter().any(|s| s.eq_ignore_ascii_case(&n)) {
                notices.push(Notice::new(notices::DUPLICATE_NAME, &[&n]));
            } else {
                seen.push(n);
            }
        }
    }
    let ungrouped = plan
        .columns
        .iter()
        .filter(|c| c.kind == Kind::Likert && c.construct.is_none())
        .count();
    if ungrouped > 0 {
        notices.push(Notice::new(notices::UNGROUPED, &[&ungrouped.to_string()]));
    }
    for c in &plan.constructs {
        if c.items.len() == 1 {
            notices.push(Notice::new(notices::ONE_ITEM, &[&c.name]));
        }
    }
    for col in &plan.columns {
        if col.kind == Kind::Likert && !col.info.off_scale.is_empty() {
            let list: Vec<String> = col
                .info
                .off_scale
                .iter()
                .map(|(a, n)| format!("\"{a}\" ({n})"))
                .collect();
            notices.push(Notice::new(
                notices::OFF_SCALE,
                &[&col.name, &list.join(", ")],
            ));
        }
    }
    plan.notices = notices;
}

fn column_info(grid: &[Vec<Cell>], rows: &[usize], col: &PlanColumn, lang: Lang) -> ColumnInfo {
    let mut info = ColumnInfo::default();
    let mut off: Vec<(String, usize)> = Vec::new();
    // Each code's spellings and how often (for the value labels).
    let mut spelled: BTreeMap<String, Vec<(String, usize)>> = BTreeMap::new();
    for &r in rows {
        let cell = at(grid, r, col.source);
        let text = cell_text(cell);
        if text.is_empty() {
            info.blank += 1;
            continue;
        }
        info.filled += 1;
        if info.samples.len() < 3 && !info.samples.contains(&text) {
            info.samples.push(text.clone());
        }
        if col.kind == Kind::Likert
            && let Some(s) = &col.scale
        {
            match s.code(cell) {
                Coded::Value(x) => {
                    // The words written for it ("Sangat Setuju", "SS").
                    let words = match scales::split_number(&text) {
                        (Some(_), rest) => rest.to_owned(),
                        (None, _) => text.clone(),
                    };
                    if words.parse::<f64>().is_err() {
                        let v = spelled.entry(number_key(x)).or_default();
                        match v.iter_mut().find(|(w, _)| *w == words) {
                            Some((_, n)) => *n += 1,
                            None => v.push((words, 1)),
                        }
                    }
                }
                Coded::Off(a) => match off.iter_mut().find(|(w, _)| *w == a) {
                    Some((_, n)) => *n += 1,
                    None => off.push((a, 1)),
                },
                Coded::Blank => {}
            }
        }
    }
    info.off_scale = off;
    match col.kind {
        Kind::Likert => {
            if let Some(s) = &col.scale {
                for k in 0..s.points() {
                    let value = s.min + k as f64;
                    let written = spelled.get(&number_key(value)).and_then(|v| {
                        v.iter()
                            .max_by_key(|(w, n)| (*n, w.len()))
                            .map(|(w, _)| w.clone())
                    });
                    let label = match written {
                        // Abbreviations read better spelled out.
                        Some(w) if w.chars().count() > 3 => Some(w),
                        _ if s.family != Family::Numbers => {
                            s.rungs.get(k).map(|r| scales::word(s.family, *r, lang))
                        }
                        Some(w) => Some(w),
                        None => None,
                    };
                    if let Some(label) = label {
                        info.value_labels.push(ValueLabel { value, label });
                    }
                }
            }
            if let Some(w) = names::negative_word(&col.question) {
                info.reverse_hint = Some(ReverseHint {
                    word: Some(w.to_owned()),
                    r: None,
                });
            }
        }
        Kind::MultiSelect => {
            for o in &col.options {
                let n = rows
                    .iter()
                    .filter(|&&r| chose(&cell_text(at(grid, r, col.source)), o))
                    .count();
                info.counts.push((o.clone(), n));
            }
            let other = rows
                .iter()
                .filter(|&&r| {
                    !other_part(&cell_text(at(grid, r, col.source)), &col.options).is_empty()
                })
                .count();
            if other > 0 {
                info.counts
                    .push((lang.pick("Other", "Lainnya").to_owned(), other));
            }
            info.value_labels = vec![
                ValueLabel {
                    value: 0.0,
                    label: lang.pick("not chosen", "tidak dipilih").to_owned(),
                },
                ValueLabel {
                    value: 1.0,
                    label: lang.pick("chosen", "dipilih").to_owned(),
                },
            ];
        }
        Kind::Demographic => {
            for o in &col.options {
                let n = rows
                    .iter()
                    .filter(|&&r| cell_text(at(grid, r, col.source)).eq_ignore_ascii_case(o))
                    .count();
                info.counts.push((o.clone(), n));
            }
        }
        _ => {}
    }
    info
}

/// The 0/1 columns of a checkbox question: `name_1`, `name_2`, … and
/// `name_other` when answers were typed in.
fn dummy_names(col: &PlanColumn) -> Vec<String> {
    let mut out: Vec<String> = (1..=col.options.len())
        .map(|k| format!("{}_{k}", col.name))
        .collect();
    if col.info.counts.len() > col.options.len() {
        out.push(format!("{}_other", col.name));
    }
    out
}

/// One codebook line.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CodebookRow {
    pub name: String,
    pub question: String,
    pub construct: Option<String>,
    pub kind: Kind,
    pub scale: Option<String>,
    /// `1 = Sangat Tidak Setuju; …; 5 = Sangat Setuju`, or categories with
    /// their counts.
    pub values: String,
    pub reversed: bool,
    pub blank: usize,
    pub note: String,
}

/// The coded data and its codebook.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Imported {
    pub lang: Lang,
    /// The coded data: `No` (the response number), then the written
    /// columns.
    pub data: Table,
    pub codebook: Vec<CodebookRow>,
    pub constructs: Vec<Construct>,
    pub flags: Vec<Flag>,
    pub notices: Vec<Notice>,
    /// Value labels of the coded columns (for the analyses' tables).
    pub value_labels: BTreeMap<String, BTreeMap<String, String>>,
}

/// Code the answers as `plan` says. Fails when two written columns share
/// a name or a Likert item has no scale.
pub fn import(grid: &[Vec<Cell>], plan: &Plan) -> Result<Imported, Error> {
    let mut plan = plan.clone();
    refresh(grid, &mut plan);
    if let Some(n) = plan
        .notices
        .iter()
        .find(|n| n.code == notices::DUPLICATE_NAME)
    {
        return Err(Error::new(codes::INVALID_SPEC, &[&n.text(Lang::En)]));
    }
    let lang = plan.lang;
    let rows = case_rows(grid, plan.header_rows);
    let no = lang.pick("No", "No").to_owned();
    let mut columns = vec![Column {
        name: no,
        cells: (1..=rows.len()).map(|k| Cell::Num(k as f64)).collect(),
    }];
    let mut codebook = Vec::new();
    let mut labels: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for col in &plan.columns {
        if !col.kind.written() {
            continue;
        }
        let cells: Vec<&Cell> = rows.iter().map(|&r| at(grid, r, col.source)).collect();
        let mut row = CodebookRow {
            name: col.name.clone(),
            question: col.question.clone(),
            construct: col.construct.clone(),
            kind: col.kind,
            scale: None,
            values: String::new(),
            reversed: false,
            blank: col.info.blank,
            note: String::new(),
        };
        match col.kind {
            Kind::Likert => {
                let s = col.scale.as_ref().ok_or_else(|| {
                    Error::new(
                        codes::INVALID_SPEC,
                        &[&format!("{} is a Likert item without a scale", col.name)],
                    )
                })?;
                let out: Vec<Cell> = cells
                    .iter()
                    .map(|c| match s.code(c) {
                        Coded::Value(x) => {
                            Cell::Num(if col.reverse { s.min + s.max - x } else { x })
                        }
                        _ => Cell::Missing,
                    })
                    .collect();
                columns.push(Column {
                    name: col.name.clone(),
                    cells: out,
                });
                row.scale = Some(s.describe(lang));
                row.reversed = col.reverse;
                // Labels describe the answers, so a reversed item's codes
                // carry the opposite words.
                let mut map = BTreeMap::new();
                for v in &col.info.value_labels {
                    let code = if col.reverse {
                        s.min + s.max - v.value
                    } else {
                        v.value
                    };
                    map.insert(number_key(code), v.label.clone());
                }
                let mut pairs: Vec<(f64, String)> = map
                    .iter()
                    .filter_map(|(k, v)| Some((k.parse::<f64>().ok()?, v.clone())))
                    .collect();
                pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
                row.values = pairs
                    .iter()
                    .map(|(k, v)| format!("{} = {v}", number_key(*k)))
                    .collect::<Vec<_>>()
                    .join("; ");
                if !map.is_empty() {
                    labels.insert(col.name.clone(), map);
                }
                if !col.info.off_scale.is_empty() {
                    let list: Vec<String> = col
                        .info
                        .off_scale
                        .iter()
                        .map(|(a, n)| format!("\"{a}\" ({n})"))
                        .collect();
                    row.note = format!(
                        "{}: {}",
                        lang.pick("Not on the scale, left blank", "Di luar skala, dikosongkan"),
                        list.join(", ")
                    );
                }
                if col.reverse {
                    row.note =
                        join_note(&row.note, lang.pick("Reverse-coded", "Dibalik (reverse)"));
                }
            }
            Kind::MultiSelect => {
                let vars = dummy_names(col);
                let mut opts: Vec<Option<&String>> = col.options.iter().map(Some).collect();
                if vars.len() > col.options.len() {
                    opts.push(None);
                }
                for (name, opt) in vars.iter().zip(opts) {
                    let out: Vec<Cell> = cells
                        .iter()
                        .map(|c| {
                            let t = cell_text(c);
                            if t.is_empty() {
                                return Cell::Missing;
                            }
                            let yes = match opt {
                                Some(o) => chose(&t, o),
                                None => !other_part(&t, &col.options).is_empty(),
                            };
                            Cell::Num(if yes { 1.0 } else { 0.0 })
                        })
                        .collect();
                    let option = opt
                        .cloned()
                        .unwrap_or_else(|| lang.pick("Other", "Lainnya").to_owned());
                    let chosen = out.iter().filter(|c| **c == Cell::Num(1.0)).count();
                    columns.push(Column {
                        name: name.clone(),
                        cells: out,
                    });
                    labels.insert(
                        name.clone(),
                        col.info
                            .value_labels
                            .iter()
                            .map(|v| (number_key(v.value), v.label.clone()))
                            .collect(),
                    );
                    codebook.push(CodebookRow {
                        name: name.clone(),
                        question: format!("{} ▸ {option}", col.question),
                        construct: None,
                        kind: Kind::MultiSelect,
                        scale: None,
                        values: format!(
                            "0 = {}; 1 = {} ({chosen})",
                            lang.pick("not chosen", "tidak dipilih"),
                            lang.pick("chosen", "dipilih")
                        ),
                        reversed: false,
                        blank: col.info.blank,
                        note: String::new(),
                    });
                }
                continue;
            }
            Kind::Numeric => {
                let out: Vec<Cell> = cells
                    .iter()
                    .map(|c| number_of(c).map_or(Cell::Missing, Cell::Num))
                    .collect();
                let text = cells
                    .iter()
                    .filter(|c| !blank(c) && number_of(c).is_none())
                    .count();
                if text > 0 {
                    row.note = format!(
                        "{} {text}",
                        lang.pick("Not a number, left blank:", "Bukan angka, dikosongkan:")
                    );
                }
                columns.push(Column {
                    name: col.name.clone(),
                    cells: out,
                });
            }
            Kind::Demographic => {
                // The category as written, the first spelling of each.
                let out: Vec<Cell> = cells
                    .iter()
                    .map(|c| {
                        let t = cell_text(c);
                        if t.is_empty() {
                            return Cell::Missing;
                        }
                        match col.options.iter().find(|o| o.eq_ignore_ascii_case(&t)) {
                            Some(o) => Cell::Text(o.clone()),
                            None => c.number().map_or(Cell::Text(t), Cell::Num),
                        }
                    })
                    .collect();
                columns.push(Column {
                    name: col.name.clone(),
                    cells: out,
                });
                row.values = col
                    .info
                    .counts
                    .iter()
                    .map(|(o, n)| format!("{o} ({n})"))
                    .collect::<Vec<_>>()
                    .join("; ");
            }
            Kind::Timestamp | Kind::Text | Kind::Id => {
                let out: Vec<Cell> = cells
                    .iter()
                    .map(|c| match c {
                        Cell::Num(x) if col.kind == Kind::Id => Cell::Num(*x),
                        _ => {
                            let t = cell_text(c);
                            if t.is_empty() {
                                Cell::Missing
                            } else {
                                Cell::Text(t)
                            }
                        }
                    })
                    .collect();
                columns.push(Column {
                    name: col.name.clone(),
                    cells: out,
                });
            }
            Kind::Email | Kind::Name | Kind::Skip => continue,
        }
        if let Some(h) = &col.info.reverse_hint
            && !col.reverse
        {
            let hint = match (&h.word, h.r) {
                (_, Some(r)) => format!(
                    "{} (r = {})",
                    lang.pick(
                        "Check: may be reverse-coded",
                        "Periksa: mungkin perlu dibalik (reverse)"
                    ),
                    fmt_r(r)
                ),
                (Some(w), None) => format!(
                    "{} (\"{w}\")",
                    lang.pick("Check: worded negatively", "Periksa: kalimat negatif")
                ),
                (None, None) => String::new(),
            };
            row.note = join_note(&row.note, &hint);
        }
        codebook.push(row);
    }
    Ok(Imported {
        lang,
        data: Table { columns },
        codebook,
        constructs: plan.constructs.clone(),
        flags: plan.flags.clone(),
        notices: plan.notices.clone(),
        value_labels: labels,
    })
}

fn join_note(a: &str, b: &str) -> String {
    match (a.is_empty(), b.is_empty()) {
        (true, _) => b.to_owned(),
        (_, true) => a.to_owned(),
        _ => format!("{a}. {b}"),
    }
}

/// `-0.42` → `-.420` (as SPSS prints correlations).
pub fn fmt_r(r: f64) -> String {
    let s = format!("{r:.3}");
    s.replacen("0.", ".", 1)
}

/// Which sheet [`sheets`] made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Data,
    Codebook,
    Checks,
}

/// A sheet to write: its proposed name, its rows of cells (row 0 the
/// header), the rows that start a table (bold), and column widths in
/// characters.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutSheet {
    pub role: Role,
    pub name: String,
    pub rows: Vec<Vec<Cell>>,
    pub header_rows: Vec<usize>,
    pub widths: Vec<f64>,
}

fn text(s: impl Into<String>) -> Cell {
    let s = s.into();
    if s.is_empty() {
        Cell::Missing
    } else {
        Cell::Text(s)
    }
}

/// The import as sheets: the coded data, the codebook (variables, then the
/// constructs) and, when any respondent was flagged, the checks.
pub fn sheets(imp: &Imported) -> Vec<OutSheet> {
    let lang = imp.lang;
    let mut out = Vec::new();
    // Data.
    let n = imp.data.rows();
    let mut rows = vec![
        imp.data
            .columns
            .iter()
            .map(|c| text(c.name.clone()))
            .collect::<Vec<_>>(),
    ];
    for i in 0..n {
        rows.push(
            imp.data
                .columns
                .iter()
                .map(|c| Table::cell(c, i).clone())
                .collect(),
        );
    }
    let widths = imp
        .data
        .columns
        .iter()
        .map(|c| {
            let longest = (0..n.min(200))
                .map(|i| cell_text(Table::cell(c, i)).chars().count())
                .max()
                .unwrap_or(0)
                .max(c.name.chars().count());
            (longest as f64 + 2.0).clamp(6.0, 28.0)
        })
        .collect();
    out.push(OutSheet {
        role: Role::Data,
        name: lang.pick("Data", "Data").to_owned(),
        rows,
        header_rows: vec![0],
        widths,
    });
    // Codebook.
    let head = match lang {
        Lang::En => [
            "Variable",
            "Question",
            "Construct",
            "Type",
            "Scale",
            "Values",
            "Reversed",
            "Blank",
            "Notes",
        ],
        Lang::Id => [
            "Variabel",
            "Pertanyaan",
            "Konstruk",
            "Jenis",
            "Skala",
            "Nilai",
            "Dibalik",
            "Kosong",
            "Catatan",
        ],
    };
    let mut rows: Vec<Vec<Cell>> = vec![head.iter().map(|h| text(*h)).collect()];
    for r in &imp.codebook {
        rows.push(vec![
            text(r.name.clone()),
            text(r.question.clone()),
            text(r.construct.clone().unwrap_or_default()),
            text(r.kind.label(lang)),
            text(r.scale.clone().unwrap_or_default()),
            text(r.values.clone()),
            text(if r.reversed {
                lang.pick("Yes", "Ya")
            } else {
                ""
            }),
            Cell::Num(r.blank as f64),
            text(r.note.clone()),
        ]);
    }
    let mut header_rows = vec![0];
    if !imp.constructs.is_empty() {
        rows.push(Vec::new());
        header_rows.push(rows.len());
        rows.push(
            match lang {
                Lang::En => ["Construct", "Label", "Items", "Number of items"],
                Lang::Id => ["Konstruk", "Label", "Item", "Jumlah item"],
            }
            .iter()
            .map(|h| text(*h))
            .collect(),
        );
        for c in &imp.constructs {
            rows.push(vec![
                text(c.name.clone()),
                text(c.label.clone().unwrap_or_default()),
                text(c.items.join(", ")),
                Cell::Num(c.items.len() as f64),
            ]);
        }
    }
    if !imp.notices.is_empty() {
        rows.push(Vec::new());
        header_rows.push(rows.len());
        rows.push(vec![text(lang.pick("Notes", "Catatan"))]);
        for n in &imp.notices {
            rows.push(vec![text(n.text(lang))]);
        }
    }
    out.push(OutSheet {
        role: Role::Codebook,
        name: lang.pick("Codebook", "Buku Kode").to_owned(),
        rows,
        header_rows,
        widths: vec![14.0, 46.0, 10.0, 13.0, 24.0, 58.0, 9.0, 8.0, 40.0],
    });
    // Checks.
    if !imp.flags.is_empty() {
        let head = match lang {
            Lang::En => ["Row", "No", "Check", "Detail"],
            Lang::Id => ["Baris", "No", "Pemeriksaan", "Keterangan"],
        };
        let mut rows: Vec<Vec<Cell>> = vec![head.iter().map(|h| text(*h)).collect()];
        for f in &imp.flags {
            rows.push(vec![
                Cell::Num(f.row as f64),
                Cell::Num((f.case + 1) as f64),
                text(f.check.label(lang)),
                text(f.text(lang)),
            ]);
        }
        out.push(OutSheet {
            role: Role::Checks,
            name: lang.pick("Checks", "Pemeriksaan").to_owned(),
            rows,
            header_rows: vec![0],
            widths: vec![8.0, 7.0, 24.0, 70.0],
        });
    }
    out
}

#[cfg(test)]
mod tests;
