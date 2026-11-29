//! What each paragraph of a thesis is: chapter headings ("BAB I",
//! "CHAPTER 1"), "1.1" subheadings, front and back matter titles,
//! captions, contents entries and bibliography entries. A paragraph styled
//! as a heading counts as one; an unstyled one is recognised from its
//! text (and boldness, for subheadings), so a document typed without
//! styles can still be checked and formatted.

use std::ops::Range;

use crate::document::{Document, LINE_BREAK, PAGE_BREAK};
use crate::model::{OBJECT, Object, Paragraph};

use super::{Profile, from_roman};

/// A front or back matter part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartKind {
    Approval,
    Originality,
    Preface,
    Abstract,
    Contents,
    Tables,
    Figures,
    AppendixList,
    Bibliography,
    Appendix,
}

impl PartKind {
    /// Back matter (after the last chapter).
    pub fn is_back(self) -> bool {
        matches!(self, Self::Bibliography | Self::Appendix)
    }
}

/// A caption ("Tabel 4.1 Karakteristik Responden").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caption {
    pub table: bool,
    /// The chapter part of the number ("4" of 4.1), if it has one.
    pub chapter: Option<u32>,
    pub number: u32,
    /// Numbered by a SEQ field (Insert Caption), not typed.
    pub field: bool,
    /// The label as written ("Tabel").
    pub label: String,
    /// The text after the number.
    pub title: String,
}

/// What a paragraph is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Role {
    Body,
    Empty,
    /// A chapter heading with its title ("BAB I PENDAHULUAN", on one line
    /// or two lines of one paragraph).
    Chapter {
        number: u32,
        title: String,
    },
    /// "BAB I" alone: the next paragraph is its title.
    ChapterNumber {
        number: u32,
    },
    /// The title after a [`Role::ChapterNumber`].
    ChapterTitle,
    Part(PartKind),
    /// "1.1 Latar Belakang" (level 2), "1.1.1 …" (level 3).
    Sub {
        level: u8,
        numbers: Vec<u32>,
        title: String,
    },
    Caption(Caption),
    /// An entry of a table of contents or list of tables or figures.
    Contents,
    /// An entry of the bibliography.
    Reference,
}

impl Role {
    /// The heading level this paragraph should have (1 for chapters and
    /// part titles).
    pub fn heading_level(&self) -> Option<u8> {
        match self {
            Self::Chapter { .. } | Self::ChapterNumber { .. } | Self::Part(_) => Some(1),
            Self::Sub { level, .. } => Some(*level),
            _ => None,
        }
    }

    pub fn is_chapter(&self) -> bool {
        matches!(self, Self::Chapter { .. } | Self::ChapterNumber { .. })
    }
}

/// A document's paragraphs classified.
#[derive(Clone, Debug, Default)]
pub struct Outline {
    pub roles: Vec<Role>,
    /// The heading level each paragraph's style gives it.
    pub styled: Vec<Option<u8>>,
    /// The chapter each paragraph is in (`None`: front or back matter).
    pub chapter: Vec<Option<u32>>,
    /// The first chapter heading.
    pub body_start: Option<usize>,
    /// The first back matter title after the chapters.
    pub back_start: Option<usize>,
    /// The bibliography: its title and the entries after it.
    pub bibliography: Option<Range<usize>>,
    /// Paragraphs of tables of contents and lists (TOC fields).
    pub contents: Vec<Range<usize>>,
}

impl Outline {
    /// Body text of the chapters: paragraphs between the first chapter and
    /// the back matter that are ordinary text.
    pub fn is_body(&self, i: usize) -> bool {
        self.chapter.get(i).is_some_and(Option::is_some) && self.roles[i] == Role::Body
    }

    /// Chapter headings: (paragraph, number).
    pub fn chapters(&self) -> Vec<(usize, u32)> {
        self.roles
            .iter()
            .enumerate()
            .filter_map(|(i, r)| match r {
                Role::Chapter { number, .. } | Role::ChapterNumber { number } => Some((i, *number)),
                _ => None,
            })
            .collect()
    }

    /// Paragraphs that start a chapter-like unit: chapters, and the
    /// bibliography and appendices after them.
    pub fn units(&self) -> Vec<usize> {
        let Some(start) = self.body_start else {
            return Vec::new();
        };
        self.roles
            .iter()
            .enumerate()
            .filter(|(i, r)| {
                *i >= start
                    && (r.is_chapter()
                        || matches!(r, Role::Part(k) if k.is_back())
                            && self.styled[*i].is_none_or(|l| l == 1))
            })
            .map(|(i, _)| i)
            .collect()
    }
}

/// A paragraph's text as one line: line breaks and tabs as spaces, objects
/// left out, spaces collapsed.
pub fn line_text(p: &Paragraph) -> String {
    let t: String = p
        .text
        .chars()
        .filter(|&c| c != OBJECT)
        .map(|c| {
            if c == LINE_BREAK || c == '\t' || c == PAGE_BREAK || c == '\u{a0}' {
                ' '
            } else {
                c
            }
        })
        .collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A table of contents line typed by hand: "BAB I PENDAHULUAN ...... 1",
/// "KATA PENGANTAR\tii" (dot leaders or a tab, then a page number).
pub fn typed_contents_line(p: &Paragraph) -> bool {
    let t: String = p.text.chars().filter(|&c| c != OBJECT).collect();
    let t = t.trim_end();
    let Some((head, last)) = t.rsplit_once([' ', '\t', '.', '…']) else {
        return false;
    };
    let number = !last.is_empty()
        && (last.chars().all(|c| c.is_ascii_digit()) || last.chars().all(|c| "ivxlc".contains(c)));
    let leader = head.contains("...") || head.contains('…') || t.contains('\t');
    number && leader && p.cell.is_none()
}

/// Every visible character bold (resolved), and at least one.
pub(crate) fn all_bold(doc: &Document, p: &Paragraph) -> bool {
    let mut any = false;
    for (r, run) in p.run_ranges() {
        if run.object.is_some() || p.text[r.clone()].trim().is_empty() {
            continue;
        }
        if !doc.resolve_run(p, &run.props).bold {
            return false;
        }
        any = true;
    }
    any
}

/// A chapter number token: `IV`, `4`, `4.`, `IV:`.
fn chapter_number(tok: &str) -> Option<u32> {
    let t = tok.trim_end_matches(['.', ':', ',']);
    if let Ok(n) = t.parse::<u32>() {
        return (1..100).contains(&n).then_some(n);
    }
    from_roman(t).filter(|n| *n < 100)
}

/// `1.1`, `1.1.1.` → the numbers (two to four of them).
fn sub_numbers(tok: &str) -> Option<Vec<u32>> {
    let t = tok.trim_end_matches('.');
    let parts: Vec<&str> = t.split('.').collect();
    if !(2..=4).contains(&parts.len()) {
        return None;
    }
    parts
        .iter()
        .map(|x| {
            if x.is_empty() || x.len() > 2 || !x.chars().all(|c| c.is_ascii_digit()) {
                None
            } else {
                x.parse::<u32>().ok()
            }
        })
        .collect()
}

/// A caption number: `4.1`, `4-1`, `12` (chapter, number).
fn caption_number(tok: &str) -> Option<(Option<u32>, u32)> {
    let t = tok.trim_end_matches(['.', ':']);
    if let Some((a, b)) = t.split_once(['.', '-']) {
        let a = a.parse::<u32>().ok()?;
        let b = b.parse::<u32>().ok()?;
        return Some((Some(a), b));
    }
    t.parse::<u32>().ok().map(|n| (None, n))
}

fn heading_words(t: &str) -> bool {
    let words = t.split_whitespace().count();
    words <= 15 && !t.ends_with('.') && !t.ends_with(',')
}

/// The part a title names, if it is one (upper-cased text).
fn part_kind(profile: &Profile, upper: &str) -> Option<PartKind> {
    let pp = &profile.parts;
    let up = |s: &str| s.trim().to_uppercase();
    let lists: [(PartKind, Vec<String>); 10] = [
        (
            PartKind::Approval,
            vec![
                up(&pp.approval),
                "LEMBAR PENGESAHAN".into(),
                "HALAMAN PENGESAHAN".into(),
                "LEMBAR PERSETUJUAN".into(),
                "HALAMAN PERSETUJUAN".into(),
                "APPROVAL PAGE".into(),
                "APPROVAL SHEET".into(),
            ],
        ),
        (
            PartKind::Originality,
            vec![
                up(&pp.originality),
                "PERNYATAAN KEASLIAN".into(),
                "PERNYATAAN KEASLIAN SKRIPSI".into(),
                "PERNYATAAN KEASLIAN TESIS".into(),
                "HALAMAN PERNYATAAN".into(),
                "LEMBAR PERNYATAAN".into(),
                "SURAT PERNYATAAN".into(),
                "STATEMENT OF ORIGINALITY".into(),
                "DECLARATION".into(),
            ],
        ),
        (
            PartKind::Preface,
            vec![
                up(&pp.preface),
                "KATA PENGANTAR".into(),
                "PRAKATA".into(),
                "UCAPAN TERIMA KASIH".into(),
                "ACKNOWLEDGEMENTS".into(),
                "ACKNOWLEDGMENTS".into(),
                "PREFACE".into(),
            ],
        ),
        (
            PartKind::Abstract,
            vec![
                up(&pp.abstract_local),
                up(&pp.abstract_en),
                "ABSTRAK".into(),
                "ABSTRACT".into(),
                "INTISARI".into(),
                "RINGKASAN".into(),
            ],
        ),
        (
            PartKind::Contents,
            vec![
                up(&pp.contents),
                "DAFTAR ISI".into(),
                "TABLE OF CONTENTS".into(),
                "CONTENTS".into(),
            ],
        ),
        (
            PartKind::Tables,
            vec![
                up(&pp.tables),
                "DAFTAR TABEL".into(),
                "LIST OF TABLES".into(),
            ],
        ),
        (
            PartKind::Figures,
            vec![
                up(&pp.figures),
                "DAFTAR GAMBAR".into(),
                "LIST OF FIGURES".into(),
            ],
        ),
        (
            PartKind::AppendixList,
            vec![
                up(&pp.appendices_list),
                "DAFTAR LAMPIRAN".into(),
                "LIST OF APPENDICES".into(),
            ],
        ),
        (
            PartKind::Bibliography,
            vec![
                up(&profile.bibliography.title),
                "DAFTAR PUSTAKA".into(),
                "DAFTAR REFERENSI".into(),
                "REFERENSI".into(),
                "REFERENCES".into(),
                "BIBLIOGRAPHY".into(),
                "BIBLIOGRAFI".into(),
            ],
        ),
        (
            PartKind::Appendix,
            vec![
                up(&pp.appendix),
                "LAMPIRAN".into(),
                "LAMPIRAN-LAMPIRAN".into(),
                "APPENDIX".into(),
                "APPENDICES".into(),
            ],
        ),
    ];
    for (k, names) in &lists {
        if names.iter().any(|n| !n.is_empty() && n == upper) {
            return Some(*k);
        }
    }
    // "LAMPIRAN 1", "Lampiran A. Kuesioner Penelitian".
    let first = upper.split_whitespace().next().unwrap_or("");
    let appendix_words = [up(&pp.appendix), "LAMPIRAN".into(), "APPENDIX".into()];
    if appendix_words.iter().any(|w| !w.is_empty() && w == first)
        && upper.split_whitespace().count() <= 10
        && !upper.ends_with('.')
    {
        let second = upper.split_whitespace().nth(1).unwrap_or("");
        let s = second.trim_end_matches(['.', ':']);
        if s.parse::<u32>().is_ok() || (s.len() == 1 && s.chars().all(|c| c.is_ascii_uppercase())) {
            return Some(PartKind::Appendix);
        }
    }
    None
}

/// Caption labels recognised besides the profile's.
const TABLE_LABELS: &[&str] = &["tabel", "table"];
const FIGURE_LABELS: &[&str] = &["gambar", "figure", "grafik", "diagram", "bagan", "chart"];

/// The caption a paragraph's text starts with, if it reads as one.
fn caption_of(profile: &Profile, t: &str) -> Option<Caption> {
    let mut words = t.splitn(3, ' ');
    let label = words.next()?;
    let num = words.next()?;
    let rest = words.next().unwrap_or("");
    let l = label.to_lowercase();
    let table = if l == profile.captions.table.to_lowercase() || TABLE_LABELS.contains(&l.as_str())
    {
        true
    } else if l == profile.captions.figure.to_lowercase() || FIGURE_LABELS.contains(&l.as_str()) {
        false
    } else {
        return None;
    };
    let (chapter, number) = caption_number(num)?;
    let title = rest
        .trim_start_matches(['.', ':', '-', '–', '—', ' '])
        .trim()
        .to_owned();
    Some(Caption {
        table,
        chapter,
        number,
        field: false,
        label: label.to_owned(),
        title,
    })
}

/// Whether paragraph `i` holds a picture, chart or drawing (inline or
/// floating) and no text.
pub fn is_figure(p: &Paragraph) -> bool {
    let has = p.objects().any(|(_, o)| match o {
        Object::Image(_) => true,
        Object::Float(f) => !matches!(f.kind, crate::float::FloatKind::Shape),
        _ => false,
    });
    has && line_text(p).chars().count() <= 2
}

/// Classify `doc`'s paragraphs by `profile`.
pub fn analyze(doc: &Document, profile: &Profile) -> Outline {
    let paras = doc.paragraphs();
    let n = paras.len();
    let mut out = Outline {
        roles: vec![Role::Body; n],
        styled: paras.iter().map(|p| doc.heading_level(p)).collect(),
        chapter: vec![None; n],
        ..Outline::default()
    };
    // Tables of contents and lists.
    let spans = crate::fields::spans(paras);
    for s in &spans {
        if s.kind() == "TOC" {
            out.contents.push(s.begin.para..s.end.para + 1);
        }
    }
    let seq_paras: std::collections::HashSet<usize> = spans
        .iter()
        .filter(|s| s.kind() == "SEQ")
        .map(|s| s.begin.para)
        .collect();
    let in_contents = |i: usize, out: &Outline| out.contents.iter().any(|r| r.contains(&i));
    let chapter_word = profile.headings.chapter_word.to_uppercase();
    let mut cur: Option<u32> = None;
    let mut back = false;
    let mut want_title = false;
    for (i, p) in paras.iter().enumerate() {
        let t = line_text(p);
        let styled = out.styled[i];
        let style_name = p
            .props
            .style
            .as_deref()
            .and_then(|s| doc.styles.get(s))
            .map(|s| s.name.to_ascii_lowercase())
            .unwrap_or_default();
        if p.cell.is_some() {
            out.chapter[i] = cur;
            continue;
        }
        if t.is_empty() {
            out.roles[i] = Role::Empty;
            out.chapter[i] = cur;
            continue;
        }
        if in_contents(i, &out)
            || style_name.starts_with("toc ")
            || style_name == "table of figures"
            || typed_contents_line(p)
        {
            out.roles[i] = Role::Contents;
            out.chapter[i] = cur;
            continue;
        }
        let upper = t.to_uppercase();
        let first = upper.split_whitespace().next().unwrap_or("");
        let role = if want_title && heading_words(&t) && styled.is_none_or(|l| l == 1) {
            want_title = false;
            Some(Role::ChapterTitle)
        } else if (first == chapter_word || first == "BAB" || first == "CHAPTER")
            && t.len() < 200
            && (styled == Some(1)
                || t.split_whitespace()
                    .next()
                    .is_some_and(|w| w == w.to_uppercase())
                || all_bold(doc, p))
        {
            let mut w = t.split_whitespace().skip(1);
            match w.next().and_then(chapter_number) {
                Some(number) => {
                    let title: String = w.collect::<Vec<_>>().join(" ");
                    let title = title
                        .trim_start_matches(['-', '–', '—', ':', '.', ' '])
                        .to_owned();
                    if title.is_empty() {
                        want_title = true;
                        Some(Role::ChapterNumber { number })
                    } else if heading_words(&title) {
                        Some(Role::Chapter { number, title })
                    } else {
                        None
                    }
                }
                None => None,
            }
        } else {
            None
        };
        let role = role.or_else(|| {
            let kind = part_kind(profile, &upper)?;
            // "Lampiran 1 …" before the chapters is an entry of the list of
            // appendices, not an appendix.
            if kind == PartKind::Appendix && out.body_start.is_none() && styled.is_none() {
                return None;
            }
            (styled.is_none_or(|l| l == 1) && t.len() < 120).then_some(Role::Part(kind))
        });
        let role = role.or_else(|| {
            let mut w = t.splitn(2, ' ');
            let numbers = sub_numbers(w.next()?)?;
            let title = w.next()?.trim().to_owned();
            if title.is_empty() || !heading_words(&title) {
                return None;
            }
            let level = numbers.len() as u8;
            let fits = styled.is_some_and(|l| l >= 2)
                || all_bold(doc, p)
                || (cur.is_some_and(|c| numbers[0] == c) && title.split_whitespace().count() <= 8);
            fits.then_some(Role::Sub {
                level,
                numbers,
                title,
            })
        });
        let role = role.or_else(|| {
            let mut c = caption_of(profile, &t)?;
            c.field = seq_paras.contains(&i);
            let near_object = |k: Option<usize>| {
                k.and_then(|k| paras.get(k))
                    .is_some_and(|q| q.cell.is_some() || is_figure(q))
            };
            let looks = style_name == "caption"
                || c.field
                || (t.split_whitespace().count() <= 25 && !t.ends_with('.'))
                || ((near_object(i.checked_sub(1)) || near_object(Some(i + 1)))
                    && t.split_whitespace().count() <= 40);
            looks.then_some(Role::Caption(c))
        });
        let role = match role {
            Some(r) => r,
            None if styled == Some(1) && !want_title => {
                // A Heading 1 that isn't a chapter or a known part: a part
                // of its own (back matter after the chapters).
                Role::Part(if cur.is_some() || back {
                    PartKind::Appendix
                } else {
                    PartKind::Preface
                })
            }
            None => Role::Body,
        };
        match &role {
            Role::Chapter { number, .. } | Role::ChapterNumber { number } => {
                cur = Some(*number);
                back = false;
                if out.body_start.is_none() {
                    out.body_start = Some(i);
                }
            }
            Role::Part(k) if k.is_back() && out.body_start.is_some() => {
                cur = None;
                back = true;
                if out.back_start.is_none() {
                    out.back_start = Some(i);
                }
            }
            _ => {}
        }
        if !matches!(role, Role::ChapterNumber { .. }) && !matches!(role, Role::Empty) {
            want_title = want_title && matches!(role, Role::ChapterTitle);
        }
        out.chapter[i] = if role.is_chapter() || role == Role::ChapterTitle {
            cur
        } else {
            match &role {
                Role::Part(_) => None,
                _ => cur,
            }
        };
        out.roles[i] = role;
    }
    // The bibliography's entries.
    if let Some(b) = out
        .roles
        .iter()
        .position(|r| *r == Role::Part(PartKind::Bibliography))
    {
        let end = (b + 1..n)
            .find(|&k| out.roles[k].heading_level() == Some(1) || out.styled[k] == Some(1))
            .unwrap_or(n);
        for r in &mut out.roles[b + 1..end] {
            if *r == Role::Body {
                *r = Role::Reference;
            }
        }
        out.bibliography = Some(b..end);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold(t: &str) -> Paragraph {
        Paragraph::styled(
            t,
            crate::model::RunProps {
                bold: Some(true),
                ..Default::default()
            },
        )
    }

    #[test]
    fn recognises_unstyled_headings_and_captions() {
        let doc = Document::from_paragraphs(vec![
            Paragraph::new("KATA PENGANTAR"),
            Paragraph::new("Puji syukur."),
            Paragraph::new("BAB I"),
            Paragraph::new("PENDAHULUAN"),
            bold("1.1 Latar Belakang"),
            Paragraph::new("Bab 2 menjelaskan teori yang dipakai dalam penelitian ini."),
            Paragraph::new("1.2 Rumusan Masalah"),
            Paragraph::new("Tabel 1.1 Data Responden"),
            Paragraph::new(
                "Tabel 1.1 menunjukkan bahwa sebagian besar responden adalah perempuan.",
            ),
            Paragraph::new("BAB II TINJAUAN PUSTAKA"),
            Paragraph::new("2.1.1 Teori Kepuasan"),
            Paragraph::new("DAFTAR PUSTAKA"),
            Paragraph::new("Sugiyono. (2019). Metode Penelitian. Bandung: Alfabeta."),
            Paragraph::new("LAMPIRAN 1"),
            Paragraph::new("BAB I PENDAHULUAN ........ 1"),
        ]);
        let o = analyze(&doc, &Profile::skripsi());
        assert_eq!(o.roles[0], Role::Part(PartKind::Preface));
        assert_eq!(o.roles[2], Role::ChapterNumber { number: 1 });
        assert_eq!(o.roles[3], Role::ChapterTitle);
        assert!(matches!(&o.roles[4], Role::Sub { level: 2, numbers, .. } if numbers == &[1, 1]));
        assert_eq!(o.roles[5], Role::Body);
        // Not bold, but numbered in its chapter.
        assert!(matches!(&o.roles[6], Role::Sub { level: 2, .. }));
        assert!(
            matches!(&o.roles[7], Role::Caption(c) if c.table && c.chapter == Some(1) && c.number == 1 && !c.field)
        );
        assert_eq!(o.roles[8], Role::Body);
        assert!(
            matches!(&o.roles[9], Role::Chapter { number: 2, title } if title == "TINJAUAN PUSTAKA")
        );
        assert!(matches!(&o.roles[10], Role::Sub { level: 3, .. }));
        assert_eq!(o.roles[11], Role::Part(PartKind::Bibliography));
        assert_eq!(o.roles[12], Role::Reference);
        assert_eq!(o.roles[13], Role::Part(PartKind::Appendix));
        assert_eq!(o.body_start, Some(2));
        assert_eq!(o.back_start, Some(11));
        assert_eq!(o.chapter[1], None);
        assert_eq!(o.chapter[5], Some(1));
        assert_eq!(o.chapter[10], Some(2));
        assert_eq!(o.chapter[12], None);
        assert!(o.is_body(5) && !o.is_body(1) && !o.is_body(12));
        assert_eq!(o.units(), [2, 9, 11, 13]);
        // A typed contents line isn't a chapter.
        assert_eq!(o.roles[14], Role::Contents);
        assert!(typed_contents_line(&Paragraph::new("KATA PENGANTAR\tii")));
        assert!(!typed_contents_line(&Paragraph::new(
            "Hasil uji pada tahun 2019"
        )));
    }
}
