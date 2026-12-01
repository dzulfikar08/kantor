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
    /// Whose coding and which cases the report covers (everything when
    /// empty); said in the report's first paragraph.
    pub filter: crate::filter::Filter,
    /// Concept maps as pictures (name, PNG file), from [`map_pictures`].
    pub maps: Vec<(String, std::path::PathBuf)>,
}

impl Default for ReportOptions {
    fn default() -> Self {
        Self {
            lang: Lang::Id,
            quotes: 3,
            max_quote: 600,
            filter: crate::filter::Filter::default(),
            maps: Vec::new(),
        }
    }
}

/// Write the project's concept maps as PNGs into `dir` (for
/// [`ReportOptions::maps`]); maps without items are left out.
pub fn map_pictures(
    p: &Project,
    lang: Lang,
    dir: &std::path::Path,
) -> Vec<(String, std::path::PathBuf)> {
    let mut out = Vec::new();
    for (i, m) in p.maps.iter().enumerate() {
        if m.nodes.is_empty() {
            continue;
        }
        let Some(png) = crate::map::png(p, m.id, lang, 2400) else {
            continue;
        };
        let file = dir.join(format!("map-{}.png", i + 1));
        if std::fs::write(&file, png).is_ok() {
            out.push((m.name.clone(), file));
        }
    }
    out
}

/// Run `f` with the project's concept maps written as PNGs to a scratch
/// folder (removed afterwards).
pub fn with_map_pictures<T>(
    p: &Project,
    lang: Lang,
    f: impl FnOnce(Vec<(String, std::path::PathBuf)>) -> T,
) -> T {
    if p.maps.iter().all(|m| m.nodes.is_empty()) {
        return f(Vec::new());
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = std::env::temp_dir().join(format!("kantor-qual-maps-{}-{nanos}", std::process::id()));
    let pics = if std::fs::create_dir_all(&dir).is_ok() {
        map_pictures(p, lang, &dir)
    } else {
        Vec::new()
    };
    let out = f(pics);
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// Rows of the links table: from, relation, to, note (both ends kept by
/// the filter).
pub fn link_rows(p: &Project, lang: Lang) -> Vec<[String; 4]> {
    p.links
        .iter()
        .filter(|l| p.has_item(l.from) && p.has_item(l.to))
        .map(|l| {
            let label = |i| {
                format!(
                    "{}: {}",
                    Project::item_kind(i, lang),
                    p.item_label(i, lang, 160)
                )
            };
            [
                label(l.from),
                crate::links::relation_label(&l.relation, lang),
                label(l.to),
                l.note.clone(),
            ]
        })
        .collect()
}

fn pick(lang: Lang, en: &'static str, id: &'static str) -> &'static str {
    lang.pick(en, id)
}

/// `(Informan 2, baris 14)` / `(Informant 2, line 14–16)`: who said it
/// (else the transcript) and where.
pub fn citation(q: &Quote, lang: Lang) -> String {
    let who = q.case_name.clone().unwrap_or_else(|| q.source_name.clone());
    // Where: a PDF's page, a picture (its name), else the lines; then the
    // recording's time when the transcript has timestamps.
    let place = if let Some(page) = q.page {
        format!("{} {page}", pick(lang, "p.", "hlm."))
    } else if q.region.is_some() {
        String::new()
    } else {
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
        format!("{word} {lines}")
    };
    let mut parts = vec![who.clone()];
    // A transcript of its own that isn't named after the case: say which.
    if q.case_name.is_some() && !same_name(&q.source_name, &who) {
        parts.push(q.source_name.clone());
    }
    if !place.is_empty() {
        parts.push(place);
    }
    if let Some(t) = q.time {
        parts.push(crate::time::format(t));
    }
    format!("({})", parts.join(", "))
}

/// What a region quote shows in place of text.
pub fn region_label(q: &Quote, lang: Lang) -> String {
    match q.page {
        Some(p) => format!(
            "[{} {p}]",
            pick(lang, "Coded area of page", "Area berkode pada halaman")
        ),
        None => format!(
            "[{}: {}]",
            pick(
                lang,
                "Coded area of the picture",
                "Area berkode pada gambar"
            ),
            q.source_name
        ),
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
pub fn report_doc(project: &Project, o: &ReportOptions) -> Value {
    let lang = o.lang;
    let filtered = project.filtered(&o.filter);
    let p = &filtered;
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
    if !o.filter.is_empty() {
        blocks.push(json!(match lang {
            Lang::Id => format!(
                "Hasil berikut hanya mencakup pengodean dengan filter: {}.",
                o.filter.text(project)
            ),
            Lang::En => format!(
                "The results below cover only the coding that passes the filter: {}.",
                o.filter.text(project)
            ),
        }));
    }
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
    // Links between codes, segments, cases and memos.
    let links = link_rows(p, lang);
    if !links.is_empty() {
        blocks.push(json!({"h2": pick(lang, "Relations and links", "Relasi dan tautan"), "numbered": false}));
        blocks.push(json!(pick(
            lang,
            "Relations the analysis drew between codes, passages, participants and memos.",
            "Relasi yang ditarik dalam analisis antara kode, kutipan, informan, dan memo."
        )));
        blocks.push(json!({
            "type": "table",
            "caption": pick(lang, "Relations and links", "Relasi dan tautan"),
            "columns": [4, 2, 4, 3],
            "header": [
                pick(lang, "From", "Dari"),
                pick(lang, "Relation", "Relasi"),
                pick(lang, "To", "Ke"),
                pick(lang, "Note", "Catatan"),
            ],
            "rows": links,
        }));
    }
    // Concept maps.
    if !o.maps.is_empty() {
        blocks.push(json!({"h2": pick(lang, "Concept maps", "Peta konsep"), "numbered": false}));
        for (name, file) in &o.maps {
            blocks.push(json!({
                "type": "picture",
                "path": file.to_string_lossy(),
                "width": "100%",
                "alt": format!("{}: {name}", pick(lang, "Concept map", "Peta konsep")),
                "caption": name,
            }));
        }
    }
    // Intercoder agreement (two or more coders who coded).
    agreement_blocks(p, lang, &mut blocks);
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
        let text = if q.region.is_some() {
            region_label(q, o.lang)
        } else {
            quoted(&q.text, o.max_quote)
        };
        blocks.push(json!({
            "type": "quote",
            "text": text,
            "source": citation(q, o.lang),
        }));
    }
}

/// The two coders who coded most (in coder order), when two did.
pub fn coder_pair(p: &Project) -> Option<(Id, Id)> {
    let mut coded: Vec<(Id, usize)> = p
        .coders
        .iter()
        .map(|c| (c.id, p.segments.iter().filter(|s| s.coder == c.id).count()))
        .filter(|x| x.1 > 0)
        .collect();
    if coded.len() < 2 {
        return None;
    }
    coded.sort_by_key(|a| std::cmp::Reverse(a.1));
    let (a, b) = (coded[0].0, coded[1].0);
    let pos = |id: Id| p.coders.iter().position(|c| c.id == id);
    Some(if pos(a) <= pos(b) { (a, b) } else { (b, a) })
}

fn num(v: Option<f64>, lang: Lang) -> String {
    match v {
        None => "–".to_owned(),
        Some(x) => {
            let s = format!("{x:.2}");
            if lang == Lang::Id {
                s.replace('.', ",")
            } else {
                s
            }
        }
    }
}

fn agreement_blocks(p: &Project, lang: Lang, blocks: &mut Vec<Value>) {
    let Some((a, b)) = coder_pair(p) else { return };
    let rows = p.agreement(a, b);
    if rows.len() < 2 {
        return;
    }
    blocks.push(json!({"h2": pick(lang, "Intercoder agreement", "Kesepakatan antarpengode"), "numbered": false}));
    blocks.push(json!(match lang {
        Lang::Id => format!(
            "Kesepakatan pengodean {} dan {} dihitung per karakter pada transkrip yang dikode keduanya (persentase kesepakatan, kappa Cohen, alfa Krippendorff) dan per segmen (segmen dianggap sepakat bila kode yang sama menutupi sedikitnya 90% gabungan kedua segmen).",
            p.coder_name(a),
            p.coder_name(b)
        ),
        Lang::En => format!(
            "Agreement between {} and {} is counted over the characters of the transcripts both coded (percentage agreement, Cohen's kappa, Krippendorff's alpha) and per segment (a segment agrees when the other coder's segment of the same code covers at least 90% of their union).",
            p.coder_name(a),
            p.coder_name(b)
        ),
    }));
    let table: Vec<Value> = rows
        .iter()
        .map(|ag| {
            let name = if ag.code.is_none() {
                pick(lang, "All codes", "Semua kode").to_owned()
            } else {
                ag.name.clone()
            };
            let pct = |v: f64| num(Some(v * 100.0), lang) + "%";
            json!([
                name,
                pct(ag.agreement),
                num(ag.kappa, lang),
                num(ag.alpha, lang),
                ag.segment_agreement().map_or("–".to_owned(), pct),
            ])
        })
        .collect();
    blocks.push(json!({
        "type": "table",
        "caption": pick(lang, "Intercoder agreement per code", "Kesepakatan antarpengode per kode"),
        "columns": [4, 1.6, 1.3, 1.3, 1.6],
        "header": [
            pick(lang, "Code", "Kode"),
            pick(lang, "Agreement", "Kesepakatan"),
            "Kappa",
            "Alpha",
            pick(lang, "Segments", "Segmen"),
        ],
        "rows": table,
    }));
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
    workbook_where(p, lang, &crate::filter::Filter::default())
}

/// [`workbook`] of what `f` keeps (its sheets say so in cell A1's note
/// row at the end of the codebook).
pub fn workbook_where(project: &Project, lang: Lang, f: &crate::filter::Filter) -> Value {
    let filtered = project.filtered(f);
    let p = &filtered;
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
            let mut lines = if let Some(page) = q.page {
                format!("{} {page}", pick(lang, "p.", "hlm."))
            } else if q.line_end > q.line {
                format!("{}–{}", q.line, q.line_end)
            } else {
                q.line.to_string()
            };
            if let Some(t) = q.time {
                lines = format!("{lines} ({})", crate::time::format(t));
            }
            let text = if q.region.is_some() {
                region_label(&q, lang)
            } else {
                q.text.clone()
            };
            rows.push(json!([
                p.path(c).first().copied().unwrap_or(""),
                p.path(c).join(" / "),
                q.source_name,
                q.case_name.clone().unwrap_or_default(),
                lines,
                text,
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
    // Agreement.
    if let Some((a, b)) = coder_pair(p) {
        let mut rows = vec![json!([
            pick(lang, "Code", "Kode"),
            pick(lang, "Agreement %", "Kesepakatan %"),
            "Kappa",
            "Alpha",
            pick(lang, "Segment agreement %", "Kesepakatan segmen %"),
            pick(lang, "Both", "Keduanya"),
            format!("{} {}", pick(lang, "Only", "Hanya"), p.coder_name(a)),
            format!("{} {}", pick(lang, "Only", "Hanya"), p.coder_name(b)),
        ])];
        for ag in p.agreement(a, b) {
            let r =
                |v: Option<f64>| v.map_or(Value::Null, |x| json!((x * 10000.0).round() / 10000.0));
            rows.push(json!([
                if ag.code.is_none() {
                    pick(lang, "All codes", "Semua kode").to_owned()
                } else {
                    ag.name.clone()
                },
                r(Some(ag.agreement * 100.0)),
                r(ag.kappa),
                r(ag.alpha),
                r(ag.segment_agreement().map(|x| x * 100.0)),
                ag.both,
                ag.first_only,
                ag.second_only,
            ]));
        }
        sheets.push(json!({
            "name": sheet_name(pick(lang, "Agreement", "Kesepakatan"), &mut used),
            "rows": rows,
            "formats": [header_format(8)],
            "widths": {"A": 32, "B:H": 14},
            "freeze": "B2",
        }));
    }
    // Links.
    let links = link_rows(p, lang);
    if !links.is_empty() {
        let mut rows = vec![json!([
            pick(lang, "From", "Dari"),
            pick(lang, "Relation", "Relasi"),
            pick(lang, "To", "Ke"),
            pick(lang, "Note", "Catatan"),
        ])];
        rows.extend(links.into_iter().map(|r| json!(r)));
        sheets.push(json!({
            "name": sheet_name(pick(lang, "Links", "Tautan"), &mut used),
            "rows": rows,
            "formats": [header_format(4), {"range": "A:D", "wrap": true, "valign": "top"}],
            "widths": {"A": 50, "B": 20, "C": 50, "D": 40},
            "freeze": "A2",
        }));
    }
    // Sets.
    if !p.sets.is_empty() {
        let mut rows = vec![json!([
            pick(lang, "Set", "Himpunan"),
            pick(lang, "Member", "Anggota"),
            pick(lang, "Kind", "Jenis"),
        ])];
        for s in &p.sets {
            for &m in &s.members {
                rows.push(json!([
                    s.name,
                    p.item_label(m, lang, 80),
                    Project::item_kind(m, lang),
                ]));
            }
            if s.members.is_empty() {
                rows.push(json!([s.name, "", ""]));
            }
        }
        sheets.push(json!({
            "name": sheet_name(pick(lang, "Sets", "Himpunan"), &mut used),
            "rows": rows,
            "formats": [header_format(3)],
            "widths": {"A": 24, "B": 40, "C": 14},
            "freeze": "A2",
        }));
    }
    if !f.is_empty() {
        sheets.push(json!({
            "name": sheet_name(pick(lang, "Filter", "Filter"), &mut used),
            "rows": [[pick(lang, "Filter", "Filter")], [f.text(project)]],
            "formats": [header_format(1)],
            "widths": {"A": 80},
        }));
    }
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
            page: None,
            region: None,
            time: None,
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
        let q3 = Quote {
            page: Some(3),
            time: Some(750),
            ..q.clone()
        };
        assert_eq!(citation(&q3, Lang::Id), "(Informan 2, hlm. 3, 00:12:30)");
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
    fn links_sets_and_maps_in_the_report_and_workbook() {
        use crate::links::Item;
        let mut p = Project::new("t", "A");
        let s = p.add_source(
            "Rara",
            SourceKind::Text,
            "Sinyal sering putus.\nDosen membantu.".into(),
        );
        let c = p.case_named("Rara");
        p.set_source_case(s, Some(c)).unwrap();
        let k = p.add_code("Hambatan", None).unwrap();
        let d = p.add_code("Dukungan", None).unwrap();
        let a = p.apply_code(s, 0..20, k).unwrap();
        p.apply_code(s, 21..36, d).unwrap();
        p.add_link(
            Item::Segment(a),
            Item::Code(d),
            "contradicts",
            "dosen menolong",
        )
        .unwrap();
        let set = p.add_set("Mahasiswa").unwrap();
        p.add_to_set(set, &[Item::Case(c)]).unwrap();
        let map = p.add_map("Model").unwrap();
        p.map_add_related(map, Item::Code(k)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let pics = map_pictures(&p, Lang::Id, dir.path());
        assert_eq!(pics.len(), 1);
        assert!(std::fs::read(&pics[0].1).unwrap().starts_with(b"\x89PNG"));
        let doc = report_doc(
            &p,
            &ReportOptions {
                maps: pics,
                ..ReportOptions::default()
            },
        )
        .to_string();
        assert!(doc.contains("Relasi dan tautan"), "{doc}");
        assert!(
            doc.contains("bertentangan dengan") && doc.contains("dosen menolong"),
            "{doc}"
        );
        assert!(
            doc.contains("Peta konsep") && doc.contains("map-1.png"),
            "{doc}"
        );
        let book = workbook(&p, Lang::En).to_string();
        assert!(
            book.contains("\"Links\"") && book.contains("\"Sets\""),
            "{book}"
        );
        assert!(book.contains("Mahasiswa"));
        // A filter by set keeps only that set's coding.
        let f = crate::Filter::parse(&p, "set = Mahasiswa").unwrap();
        assert_eq!(p.filtered(&f).segments.len(), 2);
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

    #[test]
    fn report_has_agreement_and_filter() {
        let mut p = Project::new("Beban guru", "Ani");
        let text = "Administrasi sekolah menyita hampir seluruh waktu saya setiap minggu.";
        let s = p.add_source("Informan 1", SourceKind::Text, text.into());
        let c = p.case_named("Informan 1");
        p.set_attr(c, "Gender", "P").unwrap();
        p.set_source_case(s, Some(c)).unwrap();
        let k = p.add_code("Beban", None).unwrap();
        p.apply_code(s, 0..30, k).unwrap();
        let budi = p.add_coder("Budi");
        p.apply_code_as(s, 0..28, k, budi).unwrap();
        let f = crate::filter::Filter::parse(&p, "gender = P").unwrap();
        let o = ReportOptions {
            lang: Lang::En,
            filter: f.clone(),
            ..ReportOptions::default()
        };
        let doc = report_doc(&p, &o).to_string();
        assert!(doc.contains("Intercoder agreement"), "{doc}");
        assert!(doc.contains("Alpha"), "{doc}");
        assert!(doc.contains("Gender = P"), "{doc}");
        let book = workbook_where(&p, Lang::Id, &f);
        let names: Vec<&str> = book["sheets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert!(
            names.contains(&"Kesepakatan") && names.contains(&"Filter"),
            "{names:?}"
        );
    }
}
