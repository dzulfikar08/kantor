//! What a Bab 4 needs, as build JSON for `kantor docs build` (the
//! thematic analysis report) and `kantor sheets build` (the codebook,
//! the matrices, the segments and the informants), in Indonesian or
//! English.

use serde_json::{Value, json};

use crate::model::{Id, Project};
use crate::query::{By, Matrix, Quote};

pub use kantor_stats::survey::Lang;

/// Settings of the report.
#[derive(Clone, Debug, PartialEq)]
pub struct ReportOptions {
    pub lang: Lang,
    /// Quotes shown per code.
    pub quotes: usize,
    /// Quotes longer than this many characters are cut with "…".
    pub max_quote: usize,
}

impl Default for ReportOptions {
    fn default() -> Self {
        Self {
            lang: Lang::Id,
            quotes: 3,
            max_quote: 600,
        }
    }
}

fn pick(lang: Lang, en: &'static str, id: &'static str) -> &'static str {
    lang.pick(en, id)
}

/// `(Informan 2, baris 14)` / `(Informant 2, line 14–16)`: who said it
/// (else the transcript) and where.
pub fn citation(q: &Quote, lang: Lang) -> String {
    let who = q.case_name.clone().unwrap_or_else(|| q.source_name.clone());
    let word = if q.line_end > q.line {
        pick(lang, "lines", "baris")
    } else {
        pick(lang, "line", "baris")
    };
    let lines = if q.line_end > q.line {
        format!("{}–{}", q.line, q.line_end)
    } else {
        q.line.to_string()
    };
    // A transcript of its own that isn't named after the case: say which.
    if q.case_name.is_some() && !same_name(&q.source_name, &who) {
        format!("({who}, {}, {word} {lines})", q.source_name)
    } else {
        format!("({who}, {word} {lines})")
    }
}

fn same_name(a: &str, b: &str) -> bool {
    crate::model::fold(a) == crate::model::fold(b)
}

/// A quote's text in typographic quotation marks, cut at a word when
/// long.
pub fn quoted(text: &str, max: usize) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_matches(|c| c == '"' || c == '“' || c == '”');
    let body = if t.chars().count() > max {
        let cut: String = t.chars().take(max).collect();
        let cut = match cut.rfind(' ') {
            Some(i) if i > max / 2 => cut[..i].to_owned(),
            _ => cut,
        };
        format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
    } else {
        t.to_owned()
    };
    format!("“{body}”")
}

/// The quotes to show for a code: different participants first, quotes
/// of a readable length (40–400 characters) before very short or very
/// long ones, then in transcript order.
pub fn illustrative(quotes: &[Quote], n: usize) -> Vec<&Quote> {
    let score = |q: &Quote| {
        let len = q.text.chars().count();
        if (40..=400).contains(&len) {
            0
        } else if len > 400 {
            1
        } else {
            2
        }
    };
    let mut order: Vec<&Quote> = quotes.iter().collect();
    order.sort_by_key(|q| score(q));
    let mut out: Vec<&Quote> = Vec::new();
    // Who said it: the case, else the transcript.
    let mut seen: Vec<(Option<Id>, Id)> = Vec::new();
    for &q in &order {
        if out.len() >= n {
            break;
        }
        let who = (q.case, if q.case.is_some() { 0 } else { q.source });
        if !seen.contains(&who) {
            seen.push(who);
            out.push(q);
        }
    }
    for &q in &order {
        if out.len() >= n {
            break;
        }
        if !out.iter().any(|x| x.segment == q.segment) {
            out.push(q);
        }
    }
    let pos = |q: &Quote| quotes.iter().position(|x| x.segment == q.segment);
    out.sort_by_key(|q| pos(q));
    out
}

fn matrix_rows(m: &Matrix) -> Vec<Value> {
    m.rows
        .iter()
        .enumerate()
        .map(|(r, name)| {
            let mut row = vec![json!(format!("{}{}", "    ".repeat(m.depth[r]), name))];
            row.extend(m.cells[r].iter().map(|n| json!(n)));
            Value::Array(row)
        })
        .collect()
}

/// The thematic analysis report (docs build JSON).
pub fn report_doc(p: &Project, o: &ReportOptions) -> Value {
    let lang = o.lang;
    let mut blocks: Vec<Value> = Vec::new();
    let tops = p.children(None);
    let codes = p.codes.len();
    let informants = if p.cases.is_empty() {
        p.sources.len()
    } else {
        p.cases.len()
    };
    blocks.push(json!({"h1": pick(lang, "Thematic analysis results", "Hasil Analisis Tematik"), "numbered": false}));
    blocks.push(json!(match lang {
        Lang::Id => format!(
            "Analisis dilakukan terhadap {} transkrip dari {} informan. Pengodean menghasilkan {} kode dengan {} segmen terkode, yang dikelompokkan ke dalam {} tema.",
            p.sources.len(),
            informants,
            codes,
            p.segments.len(),
            tops.len()
        ),
        Lang::En => format!(
            "The analysis covered {} transcripts from {} participants. Coding produced {} codes with {} coded segments, grouped into {} themes.",
            p.sources.len(),
            informants,
            codes,
            p.segments.len(),
            tops.len()
        ),
    }));
    // Informants.
    if !p.cases.is_empty() {
        let mut header = vec![json!(pick(lang, "Participant", "Informan"))];
        header.extend(p.attributes.iter().map(|a| json!(a)));
        header.push(json!(pick(lang, "Coded segments", "Segmen terkode")));
        let rows: Vec<Value> = p
            .cases
            .iter()
            .map(|c| {
                let mut row = vec![json!(c.name)];
                row.extend(
                    p.attributes
                        .iter()
                        .map(|a| json!(c.attrs.get(a).cloned().unwrap_or_default())),
                );
                row.push(json!(
                    p.segments
                        .iter()
                        .filter(|s| p.case_of(s) == Some(c.id))
                        .count()
                ));
                Value::Array(row)
            })
            .collect();
        blocks.push(json!({
            "type": "table",
            "caption": pick(lang, "Participants", "Karakteristik informan"),
            "header": header,
            "rows": rows,
        }));
    }
    // Themes overview.
    let mut rows = Vec::new();
    for (i, &t) in tops.iter().enumerate() {
        let n = p.code_counts(t);
        let subs: Vec<String> = p
            .children(Some(t))
            .iter()
            .filter_map(|&c| p.code(c).map(|c| c.name.clone()))
            .collect();
        rows.push(json!([
            format!("{}. {}", i + 1, p.code(t).map_or("", |c| c.name.as_str())),
            subs.join("; "),
            n.segments,
            n.cases,
        ]));
    }
    if !rows.is_empty() {
        blocks.push(json!({
            "type": "table",
            "caption": pick(lang, "Themes and their codes", "Tema dan kode penyusunnya"),
            "columns": [3, 5, 1.2, 1.2],
            "header": [
                pick(lang, "Theme", "Tema"),
                pick(lang, "Categories and codes", "Kategori dan kode"),
                pick(lang, "Segments", "Segmen"),
                pick(lang, "Participants", "Informan"),
            ],
            "rows": rows,
        }));
    }
    // Each theme.
    for (i, &t) in tops.iter().enumerate() {
        let Some(theme) = p.code(t) else { continue };
        blocks.push(json!({
            "h2": format!("{} {}: {}", pick(lang, "Theme", "Tema"), i + 1, theme.name),
            "numbered": false,
        }));
        if !theme.description.is_empty() {
            blocks.push(json!(theme.description));
        }
        let n = p.code_counts(t);
        blocks.push(json!(match lang {
            Lang::Id => format!(
                "Tema ini muncul dalam {} segmen dari {} informan ({} transkrip).",
                n.segments, n.cases, n.sources
            ),
            Lang::En => format!(
                "This theme appears in {} segments from {} participants ({} transcripts).",
                n.segments, n.cases, n.sources
            ),
        }));
        // Quotes coded on the theme itself.
        push_quotes(p, t, o, &mut blocks);
        for (c, depth) in p.tree() {
            if c == t || !p.is_ancestor(t, c) {
                continue;
            }
            let Some(code) = p.code(c) else { continue };
            let n = p.code_counts(c);
            let level = (depth + 2).min(4);
            blocks.push(json!({
                "type": "heading",
                "text": code.name,
                "level": level,
                "numbered": false,
            }));
            let mut line = String::new();
            if !code.description.is_empty() {
                line.push_str(&code.description);
                if !line.ends_with('.') {
                    line.push('.');
                }
                line.push(' ');
            }
            line.push_str(&match lang {
                Lang::Id => format!("({} segmen, {} informan.)", n.segments, n.cases),
                Lang::En => format!("({} segments, {} participants.)", n.segments, n.cases),
            });
            blocks.push(json!(line));
            push_quotes(p, c, o, &mut blocks);
        }
    }
    // Code × participant matrix.
    let m = p.code_matrix(By::Case, None);
    if !m.rows.is_empty() && !m.cols.is_empty() && m.cols.len() <= 8 {
        let mut header = vec![json!(pick(lang, "Code", "Kode"))];
        header.extend(m.cols.iter().map(|c| json!(c)));
        blocks.push(json!({
            "type": "table",
            "caption": pick(lang, "Segments per code and participant", "Jumlah segmen per kode dan informan"),
            "header": header,
            "rows": matrix_rows(&m),
        }));
    } else if !m.rows.is_empty() && !m.cols.is_empty() {
        blocks.push(json!(pick(
            lang,
            "The code × participant matrix has too many columns for a page; it is in the workbook export.",
            "Matriks kode × informan terlalu lebar untuk satu halaman; matriks lengkap ada di ekspor buku kerja."
        )));
    }
    json!({
        "preset": "report",
        "lang": match lang { Lang::Id => "id-ID", Lang::En => "en-US" },
        "markdown": false,
        "numbered_headings": false,
        "properties": {"title": format!("{} — {}", p.name, pick(lang, "thematic analysis", "analisis tematik"))},
        "blocks": blocks,
    })
}

fn push_quotes(p: &Project, code: Id, o: &ReportOptions, blocks: &mut Vec<Value>) {
    let quotes = p.retrieve(code, false);
    for q in illustrative(&quotes, o.quotes) {
        blocks.push(json!({
            "type": "quote",
            "text": quoted(&q.text, o.max_quote),
            "source": citation(q, o.lang),
        }));
    }
}

fn sheet_name(s: &str, used: &mut Vec<String>) -> String {
    let clean: String = s
        .chars()
        .map(|c| if "[]:*?/\\".contains(c) { '-' } else { c })
        .take(31)
        .collect();
    let mut name = clean.trim().to_owned();
    let mut k = 2;
    while used.iter().any(|u| u.eq_ignore_ascii_case(&name)) {
        let suffix = format!(" ({k})");
        name = format!(
            "{}{suffix}",
            clean
                .chars()
                .take(31 - suffix.len())
                .collect::<String>()
                .trim_end()
        );
        k += 1;
    }
    used.push(name.clone());
    name
}

fn col_letter(mut n: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s
}

fn header_format(cols: usize) -> Value {
    json!({
        "range": format!("A1:{}1", col_letter(cols.max(1) - 1)),
        "bold": true,
        "fill": "#1F4E79",
        "font_color": "#FFFFFF",
        "wrap": true,
        "valign": "top",
    })
}

fn matrix_sheet(name: String, corner: &str, m: &Matrix, totals: bool, lang: Lang) -> Value {
    let mut header = vec![json!(corner)];
    header.extend(m.cols.iter().map(|c| json!(c)));
    if totals {
        header.push(json!(pick(lang, "Total", "Total")));
    }
    let mut rows = vec![Value::Array(header)];
    for (r, row) in matrix_rows(m).into_iter().enumerate() {
        let mut row = row.as_array().cloned().unwrap_or_default();
        if totals {
            row.push(json!(m.row_total(r)));
        }
        rows.push(Value::Array(row));
    }
    let cols = m.cols.len() + 1 + usize::from(totals);
    json!({
        "name": name,
        "rows": rows,
        "formats": [header_format(cols)],
        "widths": {"A": 36, format!("B:{}", col_letter(cols.max(2) - 1)): 12},
        "freeze": "B2",
    })
}

/// The workbook: codebook, code × participant, code × transcript,
/// co-occurrence, segments, participants (sheets build JSON).
pub fn workbook(p: &Project, lang: Lang) -> Value {
    let mut used = Vec::new();
    let mut sheets = Vec::new();
    // Codebook.
    let mut rows = vec![json!([
        pick(lang, "Theme", "Tema"),
        pick(lang, "Code", "Kode"),
        pick(lang, "Level", "Tingkat"),
        pick(lang, "Description", "Deskripsi"),
        pick(lang, "Segments", "Segmen"),
        pick(lang, "Transcripts", "Transkrip"),
        pick(lang, "Participants", "Informan"),
        pick(lang, "Colour", "Warna"),
    ])];
    for (c, depth) in p.tree() {
        let Some(code) = p.code(c) else { continue };
        let n = p.code_counts(c);
        let path = p.path(c);
        rows.push(json!([
            path.first().copied().unwrap_or(""),
            format!("{}{}", "    ".repeat(depth), code.name),
            depth + 1,
            code.description,
            n.segments,
            n.sources,
            n.cases,
            code.color,
        ]));
    }
    sheets.push(json!({
        "name": sheet_name(pick(lang, "Codebook", "Buku Kode"), &mut used),
        "rows": rows,
        "formats": [header_format(8), {"range": "D:D", "wrap": true, "valign": "top"}],
        "widths": {"A": 24, "B": 32, "C": 8, "D": 60, "E:G": 12, "H": 10},
        "freeze": "A2",
    }));
    sheets.push(matrix_sheet(
        sheet_name(
            pick(lang, "Code x Participant", "Kode x Informan"),
            &mut used,
        ),
        pick(lang, "Code", "Kode"),
        &p.code_matrix(By::Case, None),
        true,
        lang,
    ));
    sheets.push(matrix_sheet(
        sheet_name(
            pick(lang, "Code x Transcript", "Kode x Transkrip"),
            &mut used,
        ),
        pick(lang, "Code", "Kode"),
        &p.code_matrix(By::Source, None),
        true,
        lang,
    ));
    sheets.push(matrix_sheet(
        sheet_name(pick(lang, "Co-occurrence", "Ko-okurensi"), &mut used),
        pick(lang, "Code", "Kode"),
        &p.cooccurrence(None),
        false,
        lang,
    ));
    // Segments.
    let mut rows = vec![json!([
        pick(lang, "Theme", "Tema"),
        pick(lang, "Code", "Kode"),
        pick(lang, "Transcript", "Transkrip"),
        pick(lang, "Participant", "Informan"),
        pick(lang, "Line", "Baris"),
        pick(lang, "Quote", "Kutipan"),
        pick(lang, "Coder", "Pengode"),
    ])];
    for (c, _) in p.tree() {
        for q in p.retrieve(c, false) {
            let lines = if q.line_end > q.line {
                format!("{}–{}", q.line, q.line_end)
            } else {
                q.line.to_string()
            };
            rows.push(json!([
                p.path(c).first().copied().unwrap_or(""),
                p.path(c).join(" / "),
                q.source_name,
                q.case_name.unwrap_or_default(),
                lines,
                q.text,
                q.coder,
            ]));
        }
    }
    sheets.push(json!({
        "name": sheet_name(pick(lang, "Segments", "Segmen"), &mut used),
        "rows": rows,
        "formats": [header_format(7), {"range": "F:F", "wrap": true, "valign": "top"}],
        "widths": {"A": 20, "B": 30, "C": 20, "D": 16, "E": 8, "F": 80, "G": 14},
        "freeze": "A2",
    }));
    // Participants.
    let mut header = vec![json!(pick(lang, "Participant", "Informan"))];
    header.extend(p.attributes.iter().map(|a| json!(a)));
    header.push(json!(pick(lang, "Segments", "Segmen")));
    let ncols = header.len();
    let mut rows = vec![Value::Array(header)];
    for c in &p.cases {
        let mut row = vec![json!(c.name)];
        row.extend(
            p.attributes
                .iter()
                .map(|a| json!(c.attrs.get(a).cloned().unwrap_or_default())),
        );
        row.push(json!(
            p.segments
                .iter()
                .filter(|s| p.case_of(s) == Some(c.id))
                .count()
        ));
        rows.push(Value::Array(row));
    }
    sheets.push(json!({
        "name": sheet_name(pick(lang, "Participants", "Informan"), &mut used),
        "rows": rows,
        "formats": [header_format(ncols)],
        "widths": {format!("A:{}", col_letter(ncols.max(1) - 1)): 16},
        "freeze": "B2",
    }));
    json!({ "sheets": sheets })
}

/// The codebook alone as a table for a document appendix.
pub fn codebook_rows(p: &Project) -> Vec<(usize, String, String, usize)> {
    p.tree()
        .into_iter()
        .filter_map(|(c, d)| {
            let code = p.code(c)?;
            Some((
                d,
                code.name.clone(),
                code.description.clone(),
                p.code_counts(c).segments,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceKind;

    #[test]
    fn citations_and_quotes() {
        let q = Quote {
            segment: 1,
            code: 1,
            code_name: "K".into(),
            source: 1,
            source_name: "Informan 2".into(),
            case: Some(5),
            case_name: Some("Informan 2".into()),
            line: 14,
            line_end: 14,
            coder: "A".into(),
            text: "x".into(),
        };
        assert_eq!(citation(&q, Lang::Id), "(Informan 2, baris 14)");
        let q2 = Quote {
            line_end: 16,
            source_name: "Wawancara Guru".into(),
            ..q.clone()
        };
        assert_eq!(
            citation(&q2, Lang::En),
            "(Informan 2, Wawancara Guru, lines 14–16)"
        );
        assert_eq!(quoted("  saya   capek ", 100), "“saya capek”");
        assert_eq!(quoted("satu dua tiga empat lima", 12), "“satu dua…”");
        assert_eq!(col_letter(0), "A");
        assert_eq!(col_letter(27), "AB");
        let mut used = vec![];
        assert_eq!(sheet_name("Kode x Informan", &mut used), "Kode x Informan");
        assert_eq!(
            sheet_name("kode x informan", &mut used),
            "kode x informan (2)"
        );
    }

    #[test]
    fn report_has_themes_quotes_and_tables() {
        let mut p = Project::new("Beban guru", "A");
        let s = p.add_source(
            "Informan 1",
            SourceKind::Text,
            "P: Bagaimana beban kerja Anda?\nI: Administrasi sekolah menyita hampir seluruh waktu saya setiap minggu.".into(),
        );
        let c = p.case_named("Informan 1");
        p.set_source_case(s, Some(c)).unwrap();
        let t = p.add_code("Tekanan kerja", None).unwrap();
        let k = p.add_code("Beban administrasi", Some(t)).unwrap();
        p.set_code_description(k, "Tugas administratif di luar mengajar")
            .unwrap();
        let text = p.source(s).unwrap().text.clone();
        let a = text.find("Administrasi").unwrap();
        p.apply_code(s, a..text.len(), k).unwrap();
        let doc = report_doc(&p, &ReportOptions::default());
        let s = doc.to_string();
        assert!(s.contains("Tema 1: Tekanan kerja"), "{s}");
        assert!(s.contains("(Informan 1, baris 2)"), "{s}");
        assert!(s.contains("“Administrasi sekolah"), "{s}");
        let book = workbook(&p, Lang::En);
        let names: Vec<&str> = book["sheets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "Codebook",
                "Code x Participant",
                "Code x Transcript",
                "Co-occurrence",
                "Segments",
                "Participants"
            ]
        );
    }
}
