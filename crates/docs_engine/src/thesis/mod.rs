//! Thesis format profiles ("pedoman penulisan") and the checker and
//! formatter that follow them (see `docs/decisions/0011-thesis-format.md`).
//!
//! - [`Profile`]: a campus's rules (page, font, spacing, headings, page
//!   numbers, captions, bibliography) and the outline of its template. The
//!   generic ones ship built in ([`Profile::builtin`]); users edit, save and
//!   share theirs as JSON files ([`Profile::from_json`]). A document keeps
//!   the profile it follows in a custom XML part Word ignores ([`store`]).
//! - [`detect`]: what each paragraph is (a chapter heading such as "BAB I",
//!   a "1.1" subheading, a front matter title, a caption…), from its style
//!   or from its text when it isn't styled.
//! - [`check`]: the rules as findings with codes, arguments and an English
//!   message (the app translates the codes), and which ones Kantor can fix.
//! - [`apply`]: Apply Thesis Format and the fixes, each one undo step.

pub mod apply;
pub mod check;
pub mod defense;
pub mod detect;
pub mod store;

use serde::{Deserialize, Serialize};

pub use apply::{ApplySummary, Fix, KeptHf};
pub use check::{Category, Issue, Severity};
pub use detect::{Outline, Role};

/// Where a page number goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberAt {
    None,
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl NumberAt {
    pub const ALL: [NumberAt; 7] = [
        Self::None,
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopCenter | Self::TopRight)
    }

    pub fn align(self) -> Option<crate::model::Align> {
        use crate::model::Align;
        match self {
            Self::None => None,
            Self::TopLeft | Self::BottomLeft => Some(Align::Left),
            Self::TopCenter | Self::BottomCenter => Some(Align::Center),
            Self::TopRight | Self::BottomRight => Some(Align::Right),
        }
    }

    /// English words for messages ("bottom centre").
    pub fn words(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::TopLeft => "top left",
            Self::TopCenter => "top centre",
            Self::TopRight => "top right",
            Self::BottomLeft => "bottom left",
            Self::BottomCenter => "bottom centre",
            Self::BottomRight => "bottom right",
        }
    }
}

/// Numbers in chapter headings ("BAB IV" or "CHAPTER 4").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Numerals {
    Roman,
    Arabic,
}

/// Page number format of the front matter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageNumbers {
    LowerRoman,
    UpperRoman,
    Arabic,
}

/// How appendices are numbered ("Lampiran 1", "Appendix A").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppendixNumbers {
    Arabic,
    Letter,
}

impl AppendixNumbers {
    /// The `n`th appendix's number (`3`, `C`).
    pub fn label(self, n: u32) -> String {
        match self {
            Self::Arabic => n.to_string(),
            Self::Letter => {
                // A … Z, then AA, AB…
                let mut n = n.max(1);
                let mut s = Vec::new();
                while n > 0 {
                    n -= 1;
                    s.push(b'A' + (n % 26) as u8);
                    n /= 26;
                }
                s.reverse();
                String::from_utf8(s).unwrap_or_default()
            }
        }
    }
}

/// Captions above or below what they label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionAt {
    Above,
    Below,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageRules {
    /// `A4`, `F4`, `Letter`…: for messages; the size is in mm.
    pub paper: String,
    pub width_mm: f32,
    pub height_mm: f32,
    pub top_cm: f32,
    pub left_cm: f32,
    pub bottom_cm: f32,
    pub right_cm: f32,
    /// Header and footer distance from the page edge.
    pub header_cm: f32,
    pub footer_cm: f32,
}

impl Default for PageRules {
    fn default() -> Self {
        Self {
            paper: "A4".into(),
            width_mm: 210.0,
            height_mm: 297.0,
            top_cm: 4.0,
            left_cm: 4.0,
            bottom_cm: 3.0,
            right_cm: 3.0,
            header_cm: 2.0,
            footer_cm: 1.5,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextRules {
    pub font: String,
    pub size_pt: f32,
    /// Lines (2.0 double, 1.5).
    pub line_spacing: f32,
    /// First-line indent of body paragraphs.
    pub first_line_cm: f32,
    pub justify: bool,
    /// Space after body paragraphs.
    pub space_after_pt: f32,
    /// Fonts body text may also use (symbols, equations, code).
    pub other_fonts: Vec<String>,
    /// Text in tables: line spacing (single by most guides).
    pub table_line_spacing: f32,
}

impl Default for TextRules {
    fn default() -> Self {
        Self {
            font: "Times New Roman".into(),
            size_pt: 12.0,
            line_spacing: 2.0,
            first_line_cm: 1.25,
            justify: true,
            space_after_pt: 0.0,
            other_fonts: vec![
                "Symbol".into(),
                "Cambria Math".into(),
                "STIX Two Math".into(),
                "Wingdings".into(),
                "Courier New".into(),
            ],
            table_line_spacing: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeadingRules {
    /// The word chapter headings start with (`BAB`, `CHAPTER`).
    pub chapter_word: String,
    pub chapter_numerals: Numerals,
    /// Chapter titles: size, upper case, each chapter on a new page.
    pub chapter_size_pt: f32,
    pub chapter_upper: bool,
    pub chapter_new_page: bool,
    /// The chapter number and title on two lines ("BAB I" / "PENDAHULUAN").
    pub chapter_two_lines: bool,
    /// Subheadings (1.1, 1.1.1) in bold.
    pub sub_bold: bool,
    /// Heading levels in the table of contents (chapters are level 1).
    pub levels: u8,
}

impl Default for HeadingRules {
    fn default() -> Self {
        Self {
            chapter_word: "BAB".into(),
            chapter_numerals: Numerals::Roman,
            chapter_size_pt: 14.0,
            chapter_upper: true,
            chapter_new_page: true,
            chapter_two_lines: true,
            sub_bold: true,
            levels: 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NumberRules {
    pub front: PageNumbers,
    pub front_at: NumberAt,
    /// The first page of each chapter (and of the bibliography and
    /// appendices).
    pub chapter_first_at: NumberAt,
    /// Every other page from Bab I on.
    pub body_at: NumberAt,
    /// The title page (cover) shows its number.
    pub cover_number: bool,
}

impl Default for NumberRules {
    fn default() -> Self {
        Self {
            front: PageNumbers::LowerRoman,
            front_at: NumberAt::BottomCenter,
            chapter_first_at: NumberAt::BottomCenter,
            body_at: NumberAt::TopRight,
            cover_number: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionRules {
    pub table: String,
    pub figure: String,
    pub table_at: CaptionAt,
    pub figure_at: CaptionAt,
    /// Numbered per chapter (Tabel 4.1) rather than through the document.
    pub per_chapter: bool,
    /// Between the chapter and the number ("4.1": ".").
    pub separator: String,
}

impl Default for CaptionRules {
    fn default() -> Self {
        Self {
            table: "Tabel".into(),
            figure: "Gambar".into(),
            table_at: CaptionAt::Above,
            figure_at: CaptionAt::Below,
            per_chapter: true,
            separator: ".".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BibRules {
    /// Citation style (`apa`, `ieee`, a CSL style id).
    pub style: String,
    pub title: String,
    pub hanging_cm: f32,
    /// Within an entry (single by most guides).
    pub line_spacing: f32,
    /// Between entries (12 pt: a blank line; 0: none).
    pub space_after_pt: f32,
}

impl BibRules {
    /// Entries in alphabetical order (author-date styles: APA, Harvard,
    /// Chicago author-date, MLA), not in citation order (IEEE, Vancouver).
    pub fn alphabetical(&self) -> bool {
        let s = self.style.to_ascii_lowercase();
        !["ieee", "vancouver", "numeric", "nature", "acs", "ama"]
            .iter()
            .any(|n| s.contains(n))
    }
}

impl Default for BibRules {
    fn default() -> Self {
        Self {
            style: "apa".into(),
            title: "DAFTAR PUSTAKA".into(),
            hanging_cm: 1.25,
            line_spacing: 1.0,
            space_after_pt: 12.0,
        }
    }
}

/// A chapter of the template: its title and subsections.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChapterTemplate {
    pub title: String,
    pub sections: Vec<String>,
}

/// Titles of the parts of a thesis, for the template and for recognising
/// them in a document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Parts {
    pub approval: String,
    pub originality: String,
    pub preface: String,
    pub abstract_local: String,
    pub abstract_en: String,
    pub contents: String,
    pub tables: String,
    pub figures: String,
    pub appendices_list: String,
    pub appendix: String,
    /// "Lampiran 1, 2, 3" or "Appendix A, B, C".
    pub appendix_numbers: AppendixNumbers,
    pub chapters: Vec<ChapterTemplate>,
}

impl Default for Parts {
    fn default() -> Self {
        let ch = |t: &str, s: &[&str]| ChapterTemplate {
            title: t.into(),
            sections: s.iter().map(|x| (*x).to_owned()).collect(),
        };
        Self {
            approval: "LEMBAR PENGESAHAN".into(),
            originality: "PERNYATAAN KEASLIAN".into(),
            preface: "KATA PENGANTAR".into(),
            abstract_local: "ABSTRAK".into(),
            abstract_en: "ABSTRACT".into(),
            contents: "DAFTAR ISI".into(),
            tables: "DAFTAR TABEL".into(),
            figures: "DAFTAR GAMBAR".into(),
            appendices_list: "DAFTAR LAMPIRAN".into(),
            appendix: "LAMPIRAN".into(),
            appendix_numbers: AppendixNumbers::Arabic,
            chapters: vec![
                ch(
                    "PENDAHULUAN",
                    &[
                        "Latar Belakang",
                        "Rumusan Masalah",
                        "Tujuan Penelitian",
                        "Manfaat Penelitian",
                        "Batasan Masalah",
                        "Sistematika Penulisan",
                    ],
                ),
                ch(
                    "TINJAUAN PUSTAKA",
                    &[
                        "Penelitian Terdahulu",
                        "Landasan Teori",
                        "Kerangka Pemikiran",
                        "Hipotesis",
                    ],
                ),
                ch(
                    "METODE PENELITIAN",
                    &[
                        "Jenis Penelitian",
                        "Waktu dan Tempat Penelitian",
                        "Populasi dan Sampel",
                        "Teknik Pengumpulan Data",
                        "Definisi Operasional Variabel",
                        "Teknik Analisis Data",
                    ],
                ),
                ch(
                    "HASIL DAN PEMBAHASAN",
                    &[
                        "Gambaran Umum Objek Penelitian",
                        "Hasil Penelitian",
                        "Pembahasan",
                    ],
                ),
                ch("KESIMPULAN DAN SARAN", &["Kesimpulan", "Saran"]),
            ],
        }
    }
}

/// A thesis format: one campus's guide, or a generic one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Short id (`skripsi`, `tesis`, `thesis`, or the user's own).
    pub id: String,
    pub name: String,
    /// `id` (Indonesian) or `en`: the language of the template's words.
    pub lang: String,
    /// "Skripsi", "Tesis", "Thesis": the title page's word.
    pub degree: String,
    pub page: PageRules,
    pub text: TextRules,
    pub headings: HeadingRules,
    pub page_numbers: NumberRules,
    pub captions: CaptionRules,
    pub bibliography: BibRules,
    pub parts: Parts,
}

impl Default for Profile {
    fn default() -> Self {
        Self::skripsi()
    }
}

/// Points per centimetre.
pub const PT_PER_CM: f32 = 72.0 / 2.54;

impl Profile {
    /// "Skripsi (umum)": the rules most Indonesian S1 guides share.
    pub fn skripsi() -> Self {
        Self {
            id: "skripsi".into(),
            name: "Skripsi (umum)".into(),
            lang: "id".into(),
            degree: "SKRIPSI".into(),
            page: PageRules::default(),
            text: TextRules::default(),
            headings: HeadingRules::default(),
            page_numbers: NumberRules::default(),
            captions: CaptionRules::default(),
            bibliography: BibRules::default(),
            parts: Parts::default(),
        }
    }

    /// "Tesis (umum)": S2, 1.5 line spacing, the same layout.
    pub fn tesis() -> Self {
        let mut p = Self::skripsi();
        p.id = "tesis".into();
        p.name = "Tesis (umum)".into();
        p.degree = "TESIS".into();
        p.text.line_spacing = 1.5;
        p.parts.chapters[1].title = "TINJAUAN PUSTAKA DAN KERANGKA PEMIKIRAN".into();
        p
    }

    /// "Thesis (generic)": English, US-style margins and numbered chapters.
    pub fn thesis_en() -> Self {
        let ch = |t: &str, s: &[&str]| ChapterTemplate {
            title: t.into(),
            sections: s.iter().map(|x| (*x).to_owned()).collect(),
        };
        Self {
            id: "thesis".into(),
            name: "Thesis (generic)".into(),
            lang: "en".into(),
            degree: "THESIS".into(),
            page: PageRules {
                paper: "A4".into(),
                width_mm: 210.0,
                height_mm: 297.0,
                top_cm: 2.54,
                left_cm: 3.81,
                bottom_cm: 2.54,
                right_cm: 2.54,
                header_cm: 1.27,
                footer_cm: 1.27,
            },
            text: TextRules {
                first_line_cm: 1.27,
                ..TextRules::default()
            },
            headings: HeadingRules {
                chapter_word: "CHAPTER".into(),
                chapter_numerals: Numerals::Arabic,
                ..HeadingRules::default()
            },
            page_numbers: NumberRules {
                chapter_first_at: NumberAt::BottomCenter,
                body_at: NumberAt::BottomCenter,
                ..NumberRules::default()
            },
            captions: CaptionRules {
                table: "Table".into(),
                figure: "Figure".into(),
                ..CaptionRules::default()
            },
            bibliography: BibRules {
                title: "REFERENCES".into(),
                hanging_cm: 1.27,
                ..BibRules::default()
            },
            parts: Parts {
                approval: "APPROVAL PAGE".into(),
                originality: "STATEMENT OF ORIGINALITY".into(),
                preface: "ACKNOWLEDGEMENTS".into(),
                abstract_local: "ABSTRACT".into(),
                abstract_en: String::new(),
                contents: "TABLE OF CONTENTS".into(),
                tables: "LIST OF TABLES".into(),
                figures: "LIST OF FIGURES".into(),
                appendices_list: "LIST OF APPENDICES".into(),
                appendix: "APPENDIX".into(),
                appendix_numbers: AppendixNumbers::Letter,
                chapters: vec![
                    ch(
                        "INTRODUCTION",
                        &[
                            "Background",
                            "Problem Statement",
                            "Objectives",
                            "Significance of the Study",
                            "Scope and Limitations",
                            "Organisation of the Thesis",
                        ],
                    ),
                    ch(
                        "LITERATURE REVIEW",
                        &[
                            "Previous Studies",
                            "Theoretical Framework",
                            "Conceptual Framework",
                            "Hypotheses",
                        ],
                    ),
                    ch(
                        "METHODOLOGY",
                        &[
                            "Research Design",
                            "Population and Sample",
                            "Data Collection",
                            "Data Analysis",
                        ],
                    ),
                    ch("RESULTS AND DISCUSSION", &["Results", "Discussion"]),
                    ch("CONCLUSION", &["Conclusion", "Recommendations"]),
                ],
            },
        }
    }

    /// The profiles Kantor ships.
    pub fn builtin() -> Vec<Profile> {
        vec![Self::skripsi(), Self::tesis(), Self::thesis_en()]
    }

    /// A built-in profile by id (`skripsi`, `tesis`, `thesis`).
    pub fn by_id(id: &str) -> Option<Profile> {
        Self::builtin().into_iter().find(|p| p.id == id)
    }

    /// From a profile file's JSON (keys left out take the generic
    /// skripsi's values).
    pub fn from_json(text: &str) -> anyhow::Result<Profile> {
        let mut p: Profile = serde_json::from_str(text)?;
        p.sanitize();
        Ok(p)
    }

    /// As a profile file (pretty JSON).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Keep values in ranges layout can use.
    pub fn sanitize(&mut self) {
        let clamp = |v: &mut f32, lo: f32, hi: f32, d: f32| {
            if !v.is_finite() {
                *v = d;
            }
            *v = v.clamp(lo, hi);
        };
        let pg = &mut self.page;
        clamp(&mut pg.width_mm, 50.0, 1000.0, 210.0);
        clamp(&mut pg.height_mm, 50.0, 1000.0, 297.0);
        for m in [
            &mut pg.top_cm,
            &mut pg.left_cm,
            &mut pg.bottom_cm,
            &mut pg.right_cm,
        ] {
            clamp(m, 0.0, 10.0, 3.0);
        }
        clamp(&mut pg.header_cm, 0.0, 10.0, 1.25);
        clamp(&mut pg.footer_cm, 0.0, 10.0, 1.25);
        let t = &mut self.text;
        clamp(&mut t.size_pt, 6.0, 40.0, 12.0);
        clamp(&mut t.line_spacing, 1.0, 3.0, 2.0);
        clamp(&mut t.first_line_cm, 0.0, 5.0, 1.25);
        clamp(&mut t.space_after_pt, 0.0, 48.0, 0.0);
        clamp(&mut t.table_line_spacing, 1.0, 3.0, 1.0);
        if t.font.trim().is_empty() {
            t.font = "Times New Roman".into();
        }
        clamp(&mut self.headings.chapter_size_pt, 6.0, 40.0, 14.0);
        self.headings.levels = self.headings.levels.clamp(1, 4);
        let b = &mut self.bibliography;
        clamp(&mut b.hanging_cm, 0.0, 5.0, 1.25);
        clamp(&mut b.line_spacing, 1.0, 3.0, 1.0);
        clamp(&mut b.space_after_pt, 0.0, 48.0, 12.0);
        if self.id.trim().is_empty() {
            self.id = "custom".into();
        }
        if self.name.trim().is_empty() {
            self.name = self.id.clone();
        }
        if self.headings.chapter_word.trim().is_empty() {
            self.headings.chapter_word = "BAB".into();
        }
        if self.captions.table.trim().is_empty() {
            self.captions.table = "Tabel".into();
        }
        if self.captions.figure.trim().is_empty() {
            self.captions.figure = "Gambar".into();
        }
    }

    /// Indonesian words in the template and messages.
    pub fn indonesian(&self) -> bool {
        self.lang != "en"
    }

    /// The page size and margins as page geometry (twips).
    pub fn geometry(&self) -> crate::PageGeometry {
        let tw = |cm: f32| crate::page::cm_to_twips(cm as f64);
        let mm = |v: f32| crate::page::cm_to_twips(v as f64 / 10.0);
        crate::PageGeometry {
            width: mm(self.page.width_mm),
            height: mm(self.page.height_mm),
            margin_top: tw(self.page.top_cm),
            margin_bottom: tw(self.page.bottom_cm),
            margin_left: tw(self.page.left_cm),
            margin_right: tw(self.page.right_cm),
        }
    }

    /// The width of the text area in twips: across the page between the
    /// margins, or on a landscape page (margins `left` and `right` kept as
    /// the section has them) the turned paper's.
    pub fn text_width(&self, landscape: Option<(u32, u32)>) -> u32 {
        let g = self.geometry();
        match landscape {
            Some((l, r)) => g.height.saturating_sub(l + r),
            None => g.width.saturating_sub(g.margin_left + g.margin_right),
        }
    }

    /// A chapter's number as headings write it (`IV`, `4`).
    pub fn chapter_label(&self, n: u32) -> String {
        match self.headings.chapter_numerals {
            Numerals::Roman => roman(n),
            Numerals::Arabic => n.to_string(),
        }
    }
}

/// `n` in upper-case Roman numerals.
pub fn roman(mut n: u32) -> String {
    const T: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut s = String::new();
    for (v, r) in T {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// The value of Roman numerals (`None` for anything else).
pub fn from_roman(s: &str) -> Option<u32> {
    let s = s.to_ascii_uppercase();
    if s.is_empty() || !s.chars().all(|c| "IVXLCDM".contains(c)) {
        return None;
    }
    let v = |c: char| match c {
        'I' => 1,
        'V' => 5,
        'X' => 10,
        'L' => 50,
        'C' => 100,
        'D' => 500,
        _ => 1000,
    };
    let cs: Vec<u32> = s.chars().map(v).collect();
    let mut n = 0i64;
    for (i, &c) in cs.iter().enumerate() {
        if cs.get(i + 1).is_some_and(|&d| d > c) {
            n -= c as i64;
        } else {
            n += c as i64;
        }
    }
    let n = u32::try_from(n).ok()?;
    // Only canonical numerals ("IIII" isn't one).
    (n > 0 && roman(n) == s).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_round_trip_through_json() {
        for p in Profile::builtin() {
            let back = Profile::from_json(&p.to_json()).unwrap();
            assert_eq!(back, p);
        }
        // Keys left out take the defaults; values out of range are clamped.
        let p = Profile::from_json(
            r#"{"id": "ui", "name": "Universitas Indonesia", "text": {"line_spacing": 9, "font": "Arial"}}"#,
        )
        .unwrap();
        assert_eq!(p.text.line_spacing, 3.0);
        assert_eq!(p.text.font, "Arial");
        assert_eq!(p.text.size_pt, 12.0);
        assert_eq!(p.page.left_cm, 4.0);
        assert_eq!(p.captions.table, "Tabel");
        assert!(Profile::from_json("[1]").is_err());
    }

    #[test]
    fn roman_numerals() {
        assert_eq!(roman(4), "IV");
        assert_eq!(roman(14), "XIV");
        assert_eq!(from_roman("iv"), Some(4));
        assert_eq!(from_roman("XIV"), Some(14));
        assert_eq!(from_roman("IIII"), None);
        assert_eq!(from_roman("BAB"), None);
    }

    #[test]
    fn appendix_labels() {
        assert_eq!(AppendixNumbers::Arabic.label(3), "3");
        assert_eq!(AppendixNumbers::Letter.label(1), "A");
        assert_eq!(AppendixNumbers::Letter.label(27), "AA");
        assert!(Profile::skripsi().bibliography.alphabetical());
        let b = BibRules {
            style: "ieee".into(),
            ..BibRules::default()
        };
        assert!(!b.alphabetical());
    }

    #[test]
    fn geometry_is_in_twips() {
        let g = Profile::skripsi().geometry();
        assert_eq!(g.margin_left, 2268);
        assert_eq!(g.margin_bottom, 1701);
        assert!((g.width as i32 - 11906).abs() <= 1);
    }
}
