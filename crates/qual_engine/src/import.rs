//! Bringing transcripts in: the text of Word, OpenDocument and plain text
//! files, FGD speakers as cases, and the open-ended answers of a
//! questionnaire export (one source per question, one case per
//! respondent).
//!
//! Files are only read: the project keeps a copy of the text.

use std::path::Path;

use anyhow::{Context as _, Result, bail};
use kantor_stats::Cell;
use kantor_stats::survey::{self, Kind, Lang};

use crate::model::{Id, Mark, Project, SourceKind, Turn, fold, line_ranges};

/// File extensions a transcript can have.
pub const EXTENSIONS: &[&str] = &[
    "docx", "doc", "rtf", "odt", "txt", "md", "pdf", "png", "jpg", "jpeg",
];

/// What reading a source file gives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadSource {
    pub text: String,
    pub kind: Option<SourceKind>,
    pub marks: Vec<Mark>,
    /// A PDF's page starts in `text`.
    pub pages: Vec<usize>,
    /// A PDF's page sizes (points) or a picture's size (pixels).
    pub sizes: Vec<[f32; 2]>,
}

/// The text of a transcript file and its kind.
pub fn read_text(path: &Path) -> Result<(String, SourceKind)> {
    let r = read_source(path)?;
    Ok((r.text, r.kind.unwrap_or(SourceKind::Text)))
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// A source file's text, formatting, pages and size.
pub fn read_source(path: &Path) -> Result<ReadSource> {
    let ext = ext_of(path);
    match ext.as_str() {
        "txt" | "md" | "text" => {
            let bytes =
                std::fs::read(path).with_context(|| format!("Can't read {}", path.display()))?;
            Ok(ReadSource {
                text: normalise(&decode(&bytes)),
                kind: Some(SourceKind::Text),
                ..ReadSource::default()
            })
        }
        "docx" | "doc" | "rtf" | "odt" | "dotx" | "ott" | "fodt" => {
            let doc = docs_engine::Document::open(path)?;
            let kind = if ext == "odt" || ext == "ott" || ext == "fodt" {
                SourceKind::Odt
            } else {
                SourceKind::Word
            };
            let (text, marks) = styled_text_of_document(&doc);
            Ok(ReadSource {
                text,
                kind: Some(kind),
                marks,
                ..ReadSource::default()
            })
        }
        "pdf" => {
            let bytes =
                std::fs::read(path).with_context(|| format!("Can't read {}", path.display()))?;
            read_pdf(bytes)
        }
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" => {
            let size = imagesize::size(path)
                .with_context(|| format!("{} isn't a picture Kantor reads", path.display()))?;
            Ok(ReadSource {
                kind: Some(SourceKind::Picture),
                sizes: vec![[size.width as f32, size.height as f32]],
                ..ReadSource::default()
            })
        }
        _ => bail!(
            "{} isn't a transcript Kantor reads (.docx, .odt, .rtf, .txt, .pdf, .png, .jpg)",
            path.display()
        ),
    }
}

/// A PDF's text, page after page (a page's lines are lines; pages are
/// joined by a line break), with each page's start and size.
pub fn read_pdf(bytes: Vec<u8>) -> Result<ReadSource> {
    let doc = pdf_engine::PdfDoc::open(std::sync::Arc::new(bytes), "").map_err(|e| match e {
        pdf_engine::OpenError::Password { .. } => {
            anyhow::anyhow!("this PDF is password-protected: save an unprotected copy first")
        }
        _ => anyhow::anyhow!("this PDF can't be read"),
    })?;
    let mut text = String::new();
    let mut pages = Vec::new();
    for i in 0..doc.page_count() {
        if i > 0 {
            text.push('\n');
        }
        pages.push(text.len());
        let page = doc.text(i).text;
        let lines: Vec<&str> = page.lines().map(str::trim_end).collect();
        let body = normalise(&lines.join("\n"));
        text.push_str(body.trim_start_matches('\n'));
    }
    let sizes = doc.page_sizes().into_iter().map(|(w, h)| [w, h]).collect();
    Ok(ReadSource {
        text,
        kind: Some(SourceKind::Pdf),
        pages,
        sizes,
        ..ReadSource::default()
    })
}

/// Plain text from bytes: UTF-8 (a byte-order mark dropped), UTF-16 with
/// a byte-order mark, else Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let utf16 = |le: bool, b: &[u8]| -> String {
        let units: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(true, rest);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(false, rest);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        // Old Windows text files: each byte is a Windows-1252 character
        // (Latin-1 for the letters Indonesian uses).
        Err(_) => bytes
            .iter()
            .map(|&b| match b {
                0x80 => '€',
                0x91 | 0x92 => '\'',
                0x93 | 0x94 => '"',
                0x96 => '–',
                0x97 => '—',
                0x85 => '…',
                _ => char::from(b),
            })
            .collect(),
    }
}

/// Line ends as `\n`, no trailing blank lines, no NUL or other control
/// characters but tabs.
pub fn normalise(text: &str) -> String {
    let t = text.replace("\r\n", "\n").replace('\r', "\n");
    let t: String = t
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect();
    t.trim_end().to_owned()
}

/// A document's text: one line per paragraph; a table row is one line
/// with its cells joined by tabs (two-column transcripts: speaker, then
/// what was said); line breaks inside a paragraph start a new line;
/// pictures and page breaks are left out.
pub fn text_of_document(doc: &docs_engine::Document) -> String {
    styled_text_of_document(doc).0
}

/// Formatting bits of a character: bold, italic, underline; and its
/// paragraph's heading level.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Look {
    bits: u8,
    heading: u8,
}

/// The heading level (1–6) of a paragraph style: Word's `Heading1` /
/// "heading 1", OpenDocument's "Heading 1", Indonesian "Judul 1"; a
/// "Title" is 1. Styles based on a heading are headings too.
fn heading_level(styles: &docs_engine::style::StyleSheet, id: Option<&str>) -> u8 {
    let mut at = id.map(str::to_owned);
    for _ in 0..8 {
        let Some(cur) = at else { return 0 };
        for name in [cur.clone(), styles.display_name(&cur)] {
            let n: String = name
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase();
            if n == "title" || n == "judul" {
                return 1;
            }
            for word in ["heading", "judul"] {
                if let Some(rest) = n.strip_prefix(word)
                    && let Ok(level) = rest.parse::<u8>()
                    && (1..=9).contains(&level)
                {
                    return level.min(6);
                }
            }
        }
        at = styles.get(&cur).and_then(|s| s.based_on.clone());
    }
    0
}

/// [`text_of_document`] with the bold, italic, underlined and heading
/// stretches of the text.
pub fn styled_text_of_document(doc: &docs_engine::Document) -> (String, Vec<Mark>) {
    type Line = Vec<(char, Look)>;
    let styles = &doc.styles;
    let mut lines: Vec<Line> = Vec::new();
    let mut last_row: Option<(u64, usize)> = None;
    let trim = |v: &mut Line| {
        while v.first().is_some_and(|c| c.0.is_whitespace()) {
            v.remove(0);
        }
        while v.last().is_some_and(|c| c.0.is_whitespace()) {
            v.pop();
        }
    };
    for p in doc.paragraphs() {
        let heading = heading_level(styles, p.props.style.as_deref());
        // Each run's look over its bytes.
        let mut looks: Vec<(usize, usize, u8)> = Vec::new();
        let mut at = 0;
        for run in &p.runs {
            let r = styles.resolve_run(p, &run.props);
            let bits = u8::from(r.bold) | (u8::from(r.italic) << 1) | (u8::from(r.underline) << 2);
            looks.push((at, at + run.len, bits));
            at += run.len;
        }
        let bits_at = |i: usize| -> u8 {
            looks
                .iter()
                .find(|(a, b, _)| *a <= i && i < *b)
                .map_or(0, |x| x.2)
        };
        let mut chars: Line = Vec::new();
        for (i, c) in p.text.char_indices() {
            let c = match c {
                docs_engine::LINE_BREAK => '\n',
                docs_engine::PAGE_BREAK
                | docs_engine::COLUMN_BREAK
                | docs_engine::object::OBJECT => continue,
                c if c.is_control() && c != '\t' && c != '\n' => continue,
                c => c,
            };
            chars.push((
                c,
                Look {
                    bits: bits_at(i),
                    heading,
                },
            ));
        }
        let row = p.cell.as_ref().map(|c| (cell_table_key(c), c.row as usize));
        let flat = |mut v: Line| -> Line {
            for x in &mut v {
                if x.0 == '\n' {
                    x.0 = ' ';
                }
            }
            v
        };
        match (row, last_row) {
            (Some(r), Some(l)) if r == l => {
                if let Some(line) = lines.last_mut() {
                    let mut cell = chars;
                    trim(&mut cell);
                    if !cell.is_empty() {
                        if !line.is_empty() {
                            line.push(('\t', Look::default()));
                        }
                        line.extend(flat(cell));
                    }
                }
            }
            (Some(_), _) => {
                let mut cell = chars;
                trim(&mut cell);
                lines.push(flat(cell));
            }
            (None, _) => lines.push(chars),
        }
        last_row = row;
    }
    // Joined, line ends normalised and the end trimmed as `normalise`.
    let mut all: Line = Vec::new();
    for (i, l) in lines.into_iter().enumerate() {
        if i > 0 {
            all.push(('\n', Look::default()));
        }
        all.extend(l.into_iter().filter(|x| x.0 != '\r'));
    }
    while all.last().is_some_and(|c| c.0.is_whitespace()) {
        all.pop();
    }
    let mut text = String::with_capacity(all.len());
    let mut marks: Vec<Mark> = Vec::new();
    for (c, look) in all {
        let start = text.len();
        text.push(c);
        if look == Look::default() || c == '\n' {
            continue;
        }
        let mark = Mark {
            start,
            end: text.len(),
            bold: look.bits & 1 != 0,
            italic: look.bits & 2 != 0,
            underline: look.bits & 4 != 0,
            heading: look.heading,
        };
        match marks.last_mut() {
            Some(m)
                if m.end == start
                    && (m.bold, m.italic, m.underline, m.heading)
                        == (mark.bold, mark.italic, mark.underline, mark.heading) =>
            {
                m.end = mark.end;
            }
            _ => marks.push(mark),
        }
    }
    (text, marks)
}

fn cell_table_key(c: &docs_engine::CellRef) -> u64 {
    u64::from(c.table)
}

/// Words that name the interviewer or moderator in a transcript.
const INTERVIEWER: &[&str] = &[
    "p",
    "peneliti",
    "pewawancara",
    "pw",
    "moderator",
    "mod",
    "fasilitator",
    "interviewer",
    "researcher",
    "r",
    "q",
    "t",
    "tanya",
];

/// A speaker label at the start of a line: `Informan 2: …`, `P:`,
/// `[I3]`, or a table row's first cell (`Peneliti\t…`). Returns the
/// label and where the speech starts.
pub fn speaker_of(line: &str) -> Option<(&str, usize)> {
    // A timestamp first (`[00:12:30] Informan 2: …`) isn't the label.
    let skip = crate::time::stamps(line)
        .first()
        .filter(|s| s.start == 0)
        .map_or(0, |s| {
            s.end + (line[s.end..].len() - line[s.end..].trim_start_matches(' ').len())
        });
    let (label, at) = speaker_after(&line[skip..])?;
    Some((label, skip + at))
}

fn speaker_after(line: &str) -> Option<(&str, usize)> {
    let head_end = line.find([':', '\t'])?;
    let head = line[..head_end].trim();
    let head = head
        .trim_start_matches(['[', '('])
        .trim_end_matches([']', ')'])
        .trim();
    if head.is_empty() || head.chars().count() > 30 || head.split_whitespace().count() > 4 {
        return None;
    }
    if head
        .chars()
        .any(|c| matches!(c, '.' | ',' | '?' | '!' | '"'))
    {
        return None;
    }
    let mut start = head_end + 1;
    while start < line.len() && line.as_bytes()[start] == b' ' {
        start += 1;
    }
    Some((head, start))
}

/// Whether a speaker label is the interviewer's.
pub fn is_interviewer(label: &str) -> bool {
    let f = fold(label);
    INTERVIEWER.contains(&f.as_str())
        || f.starts_with("peneliti")
        || f.starts_with("moderator")
        || f.starts_with("pewawancara")
        || f.starts_with("interviewer")
}

/// The speakers of a transcript if most of its lines start with one: a
/// list of (line start, label) for lines with a label. `None` when fewer
/// than two labels repeat (an essay, a field note).
pub fn speakers(text: &str) -> Option<Vec<(usize, String)>> {
    let mut out = Vec::new();
    let mut filled = 0;
    for r in line_ranges(text) {
        let line = &text[r.clone()];
        if line.trim().is_empty() {
            continue;
        }
        filled += 1;
        if let Some((label, _)) = speaker_of(line) {
            out.push((r.start, label.to_owned()));
        }
    }
    let mut names: Vec<String> = out.iter().map(|(_, l)| fold(l)).collect();
    names.sort();
    names.dedup();
    let repeats = names
        .iter()
        .filter(|n| out.iter().filter(|(_, l)| &fold(l) == *n).count() >= 2)
        .count();
    (filled > 0 && out.len() * 10 >= filled * 3 && repeats >= 1 && out.len() >= 2).then_some(out)
}

impl Project {
    /// Add a transcript file. `speakers_as_cases`: an FGD, each speaker
    /// label becomes a case (the interviewer's lines belong to none);
    /// otherwise the transcript is one case named after the file.
    pub fn import_file(&mut self, path: &Path, speakers_as_cases: bool) -> Result<Id> {
        let read = read_source(path)?;
        let kind = read.kind.unwrap_or(SourceKind::Text);
        // A scanned PDF (no text) comes in for its pages' areas to be
        // coded; text recognition isn't done (ADR 0021).
        let scanned = kind == SourceKind::Pdf && !read.sizes.is_empty();
        if kind != SourceKind::Picture && !scanned && read.text.trim().is_empty() {
            bail!("{} has no text", path.display());
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Transcript")
            .to_owned();
        let id = self.add_source(&name, kind, read.text);
        if let Some(s) = self.sources.iter_mut().find(|s| s.id == id) {
            s.path = Some(path.to_string_lossy().into_owned());
            s.marks = read.marks;
            s.pages = read.pages;
            s.sizes = read.sizes;
        }
        if speakers_as_cases && kind != SourceKind::Picture {
            self.speakers_to_cases(id);
        } else {
            let case = self.case_named(&name);
            self.set_source_case(id, Some(case))?;
        }
        Ok(id)
    }

    /// Make each speaker of a source a case (turns from each label to
    /// the next). Returns the number of speakers found.
    pub fn speakers_to_cases(&mut self, source: Id) -> usize {
        let Some(text) = self.source(source).map(|s| s.text.clone()) else {
            return 0;
        };
        let Some(found) = speakers(&text) else {
            return 0;
        };
        let mut turns = Vec::new();
        let mut names = Vec::new();
        for (start, label) in found {
            let case = if is_interviewer(&label) {
                None
            } else {
                if !names.contains(&fold(&label)) {
                    names.push(fold(&label));
                }
                Some(self.case_named(&label))
            };
            if turns.last().is_none_or(|t: &Turn| t.case != case) {
                turns.push(Turn { start, case });
            }
        }
        if let Some(s) = self.sources.iter_mut().find(|s| s.id == source) {
            s.turns = turns;
            s.case = None;
        }
        names.len()
    }

    /// Add a questionnaire's open-ended questions: one source per
    /// question (a line per respondent who answered), one case per
    /// respondent (its id column's value, else R1, R2… in Indonesian
    /// "Responden 1"), demographics as case attributes. Names and emails
    /// aren't kept. Returns the sources added.
    pub fn import_survey(&mut self, grid: &[Vec<Cell>], lang: Lang) -> Result<Vec<Id>> {
        let plan = survey::detect(grid, lang);
        let open: Vec<&survey::PlanColumn> = plan
            .columns
            .iter()
            .filter(|c| c.kind == Kind::Text)
            .collect();
        if open.is_empty() {
            bail!("no open-ended answers found (columns of free text)");
        }
        let rows = survey::case_rows(grid, plan.header_rows);
        let id_col = plan.columns.iter().find(|c| c.kind == Kind::Id);
        let attrs: Vec<&survey::PlanColumn> = plan
            .columns
            .iter()
            .filter(|c| matches!(c.kind, Kind::Demographic | Kind::Numeric))
            .collect();
        let cell = |r: usize, c: usize| -> String {
            grid.get(r)
                .and_then(|row| row.get(c))
                .map(survey::cell_text)
                .unwrap_or_default()
        };
        let mut cases = Vec::with_capacity(rows.len());
        for (n, &r) in rows.iter().enumerate() {
            let name = id_col
                .map(|c| cell(r, c.source))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| match lang {
                    Lang::Id => format!("Responden {}", n + 1),
                    Lang::En => format!("Respondent {}", n + 1),
                });
            let case = self.case_named(&name);
            for a in &attrs {
                let v = cell(r, a.source);
                if !v.is_empty() {
                    let key: String = if a.question.is_empty() {
                        &a.header
                    } else {
                        &a.question
                    }
                    .chars()
                    .take(40)
                    .collect();
                    self.set_attr(case, &key, &v)?;
                }
            }
            cases.push(case);
        }
        let mut added = Vec::new();
        for col in open {
            let mut text = String::new();
            let mut turns = Vec::new();
            for (k, &r) in rows.iter().enumerate() {
                let answer = cell(r, col.source);
                let answer = answer.split_whitespace().collect::<Vec<_>>().join(" ");
                if answer.is_empty() {
                    continue;
                }
                if !text.is_empty() {
                    text.push('\n');
                }
                turns.push(Turn {
                    start: text.len(),
                    case: Some(cases[k]),
                });
                text.push_str(&answer);
            }
            if text.is_empty() {
                continue;
            }
            let title: String = if col.question.is_empty() {
                col.header.clone()
            } else {
                col.question.clone()
            };
            let title: String = title.chars().take(80).collect();
            let id = self.add_source(&title, SourceKind::Survey, text);
            if let Some(s) = self.sources.iter_mut().find(|s| s.id == id) {
                s.turns = turns;
            }
            added.push(id);
        }
        if added.is_empty() {
            bail!("the open-ended questions have no answers");
        }
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PDF of `pages` blank pages (no text: as a scan without
    /// recognised text reads).
    pub(crate) fn blank_pdf(pages: usize) -> Vec<u8> {
        let mut objs: Vec<String> = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            format!(
                "<< /Type /Pages /Kids [{}] /Count {pages} >>",
                (0..pages)
                    .map(|i| format!("{} 0 R", 3 + i))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        ];
        for _ in 0..pages {
            objs.push("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] >>".into());
        }
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
        for off in offsets {
            out.extend(format!("{off:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objs.len() + 1
            )
            .bytes(),
        );
        out
    }

    #[test]
    fn scanned_pdfs_come_in_for_their_areas() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("Scan.pdf");
        std::fs::write(&f, blank_pdf(3)).unwrap();
        let mut p = Project::new("t", "Ani");
        let id = p.import_file(&f, false).unwrap();
        let s = p.source(id).unwrap();
        assert!(s.is_scanned());
        assert!(!s.has_text());
        assert_eq!(s.sizes.len(), 3);
        assert_eq!(s.pages_without_text(), [0, 1, 2]);
        let k = p.add_code("Bukti", None).unwrap();
        let r = crate::model::Region {
            page: 2,
            x: 0.1,
            y: 0.1,
            w: 0.3,
            h: 0.2,
        };
        p.apply_region(id, r, k).unwrap();
        // A text PDF has none without text.
        let t = dir.path().join("Teks.pdf");
        std::fs::write(&t, kantor_pdf::testing::sample_pdf(2)).unwrap();
        let tid = p.import_file(&t, false).unwrap();
        assert!(p.source(tid).unwrap().pages_without_text().is_empty());
        assert!(!p.source(tid).unwrap().is_scanned());
    }

    #[test]
    fn speakers_in_an_fgd() {
        let t = "Moderator: Selamat pagi semua.\nInforman 1: Pagi, Bu.\nInforman 2: Saya setuju.\nlanjutan tanpa label\nModerator: Baik.\nInforman 1: Ya.";
        let s = speakers(t).unwrap();
        assert_eq!(s.len(), 5);
        assert!(is_interviewer(&s[0].1));
        let mut p = Project::new("FGD", "A");
        let id = p.add_source("fgd", SourceKind::Text, t.into());
        assert_eq!(p.speakers_to_cases(id), 2);
        let src = p.source(id).unwrap();
        let at = t.find("Saya setuju").unwrap();
        assert_eq!(p.case(src.case_at(at).unwrap()).unwrap().name, "Informan 2");
        // The unlabelled line continues Informan 2's turn.
        let at = t.find("lanjutan").unwrap();
        assert_eq!(p.case(src.case_at(at).unwrap()).unwrap().name, "Informan 2");
        assert_eq!(src.case_at(t.find("Baik").unwrap()), None);
    }

    #[test]
    fn prose_has_no_speakers() {
        let t =
            "Catatan lapangan, 3 Maret.\nSuasana kantor ramai: banyak tamu.\nPetugas tampak lelah.";
        assert!(speakers(t).is_none());
        assert_eq!(speaker_of("Ibu Sari, guru: ya"), None);
        assert_eq!(speaker_of("[I3] Betul"), None);
        assert_eq!(speaker_of("I3: Betul").map(|x| x.0), Some("I3"));
        assert_eq!(speaker_of("[00:01:20] I: Ya"), Some(("I", 14)));
    }

    #[test]
    fn decoding_text_files() {
        assert_eq!(decode(b"\xEF\xBB\xBFhalo"), "halo");
        assert_eq!(decode(&[0xFF, 0xFE, b'h', 0, b'i', 0]), "hi");
        assert_eq!(decode(b"caf\xe9"), "café");
        assert_eq!(normalise("a\r\nb\rc\n\n\n"), "a\nb\nc");
    }

    #[test]
    fn open_answers_become_sources_and_cases() {
        let t = |s: &str| Cell::Text(s.into());
        let grid = vec![
            vec![
                t("Timestamp"),
                t("Jenis kelamin"),
                t("Apa kendala terbesar Anda selama kuliah daring?"),
            ],
            vec![
                t("2026/03/01 10:00"),
                t("Perempuan"),
                t("Sinyal internet di rumah sering hilang sehingga saya tertinggal materi."),
            ],
            vec![
                t("2026/03/01 10:05"),
                t("Laki-laki"),
                t("Sulit fokus karena banyak gangguan di rumah dan tugas menumpuk."),
            ],
            vec![t("2026/03/01 10:09"), t("Perempuan"), t("")],
            vec![
                t("2026/03/01 10:12"),
                t("Laki-laki"),
                t("Kuota mahal, dosen jarang memberi umpan balik atas tugas yang dikumpulkan."),
            ],
        ];
        let mut p = Project::new("Survei", "A");
        let added = p.import_survey(&grid, Lang::Id).unwrap();
        assert_eq!(added.len(), 1);
        let s = p.source(added[0]).unwrap();
        assert_eq!(s.text.lines().count(), 3);
        assert_eq!(p.cases.len(), 4);
        let at = s.text.find("Kuota").unwrap();
        let case = p.case(s.case_at(at).unwrap()).unwrap();
        assert_eq!(case.name, "Responden 4");
        assert_eq!(
            case.attrs.values().next().map(String::as_str),
            Some("Laki-laki")
        );
    }
}
