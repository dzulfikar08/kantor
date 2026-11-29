//! Theses (skripsi, tesis): the `skripsi`/`tesis`/`thesis` presets of
//! `kantor docs build`, the New Thesis template (build JSON made from a
//! format profile and the title page's details), and the thesis check's
//! report (`kantor docs check --thesis`, MCP `docs_check`). The rules
//! themselves are `docs_engine::thesis`.

use anyhow::Result;
use docs_engine::thesis::{self, NumberAt, Profile};
use serde_json::{Map, Value, json};

/// The title page's details. Empty ones show a placeholder ("[NIM]").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Details {
    pub title: String,
    pub name: String,
    pub nim: String,
    pub program: String,
    pub faculty: String,
    pub university: String,
    pub city: String,
    pub year: String,
}

fn cm(v: f32) -> String {
    let s = format!("{v:.2}");
    format!("{}cm", s.trim_end_matches('0').trim_end_matches('.'))
}

/// The look a profile gives `kantor docs build` (over the base preset).
pub fn look(p: &Profile) -> Value {
    let t = &p.text;
    let ls = t.line_spacing;
    let align = if t.justify { "justify" } else { "left" };
    let size = t.size_pt;
    let font = &t.font;
    let pg = &p.page;
    let chapter = if p.captions.per_chapter {
        p.headings.chapter_word.clone()
    } else {
        String::new()
    };
    let head_tail = |at: NumberAt| -> (Value, Value) {
        let spec = |a: NumberAt| match a {
            NumberAt::TopLeft | NumberAt::BottomLeft => json!({"left": "{page}"}),
            NumberAt::TopCenter | NumberAt::BottomCenter => json!({"center": "{page}"}),
            _ => json!({"right": "{page}"}),
        };
        match at {
            NumberAt::None => (Value::Null, Value::Null),
            a if a.is_top() => (spec(a), Value::Null),
            a => (Value::Null, spec(a)),
        }
    };
    let (front_h, front_f) = head_tail(p.page_numbers.front_at);
    json!({
        "fonts": {"heading": font, "body": font, "mono": "Courier New"},
        "numbered_headings": false,
        "first_page_header": false,
        "page": {
            "size": {"w": format!("{}mm", pg.width_mm), "h": format!("{}mm", pg.height_mm)},
            "orientation": "portrait",
            "margins": {"top": cm(pg.top_cm), "bottom": cm(pg.bottom_cm), "left": cm(pg.left_cm), "right": cm(pg.right_cm)},
            "header": cm(pg.header_cm), "footer": cm(pg.footer_cm)
        },
        "styles": {
            "Normal": {"font": "body", "size": size, "color": "ink", "space_before": 0, "space_after": t.space_after_pt,
                       "line_spacing": ls, "first_line": cm(t.first_line_cm), "align": align},
            "Title": {"font": "heading", "size": p.headings.chapter_size_pt, "bold": true, "color": "ink", "align": "center",
                      "first_line": 0, "line_spacing": 1.15, "space_before": 0, "space_after": 18},
            "Subtitle": {"font": "body", "size": size, "color": "ink", "align": "center", "first_line": 0, "line_spacing": 1.15, "space_after": 6},
            "Heading 1": {"font": "heading", "size": p.headings.chapter_size_pt, "bold": true, "italic": false, "color": "ink",
                          "align": "center", "first_line": 0, "indent": 0, "space_before": 0, "space_after": size * 2.0,
                          "line_spacing": ls, "page_break_before": p.headings.chapter_new_page, "keep_with_next": true},
            "Heading 2": {"font": "heading", "size": size, "bold": p.headings.sub_bold, "italic": false, "color": "ink", "align": "left",
                          "first_line": 0, "indent": 0, "space_before": size, "space_after": 0, "line_spacing": ls},
            "Heading 3": {"font": "heading", "size": size, "bold": p.headings.sub_bold, "italic": false, "color": "ink", "align": "left",
                          "first_line": 0, "indent": 0, "space_before": size, "space_after": 0, "line_spacing": ls},
            "Heading 4": {"font": "heading", "size": size, "bold": p.headings.sub_bold, "italic": false, "color": "ink", "align": "left",
                          "first_line": 0, "indent": 0, "space_before": size, "space_after": 0, "line_spacing": ls},
            "Caption": {"font": "body", "size": size, "color": "ink", "bold": false, "italic": false, "align": "center",
                        "first_line": 0, "space_before": 6, "space_after": 6, "line_spacing": 1.0},
            "Figure": {"align": "center", "first_line": 0, "line_spacing": 1.0},
            "Table Text": {"size": size, "first_line": 0, "line_spacing": t.table_line_spacing, "align": "left"},
            "Table Header": {"size": size, "bold": true, "first_line": 0, "line_spacing": t.table_line_spacing},
            "TOC Heading": {"font": "heading", "size": p.headings.chapter_size_pt, "bold": true, "color": "ink", "align": "center", "first_line": 0},
            "TOC 1": {"bold": false, "first_line": 0, "space_before": 0, "space_after": 3, "line_spacing": 1.5},
            "TOC 2": {"first_line": 0, "indent": "0.8cm", "space_after": 3, "line_spacing": 1.5},
            "TOC 3": {"first_line": 0, "indent": "1.6cm", "size": size, "color": "ink", "space_after": 3, "line_spacing": 1.5},
            "Table of Figures": {"first_line": 0, "space_after": 3, "line_spacing": 1.5},
            "Header": {"size": size, "color": "ink", "first_line": 0, "line_spacing": 1.0},
            "Footer": {"size": size, "color": "ink", "first_line": 0, "line_spacing": 1.0},
            "Footnote Text": {"size": 10, "first_line": 0, "line_spacing": 1.0},
            "Quote": {"italic": false, "color": "ink", "size": size, "indent": "1cm", "indent_right": "1cm", "first_line": 0, "line_spacing": 1.0},
            "List Bullet": {"first_line": 0},
            "List Number": {"first_line": 0},
            "No Spacing": {"first_line": 0, "line_spacing": 1.0}
        },
        "table": {"look": "grid", "header_fill": null, "rule": "ink", "edge": "ink", "banded": null},
        "labels": {
            "figure": p.captions.figure, "table": p.captions.table,
            "contents": p.parts.contents, "figures": p.parts.figures, "tables": p.parts.tables,
            "bibliography": p.bibliography.title,
            "chapter": chapter
        },
        "cover_style": {"kind": "none"},
        "header": front_h,
        "footer": front_f
    })
}

/// Two example sources the template cites.
fn sources() -> Value {
    json!([
        {"id": "sugiyono2019", "type": "book", "title": "Metode penelitian kuantitatif, kualitatif, dan R&D",
         "author": [{"family": "Sugiyono"}], "issued": {"date-parts": [[2019]]},
         "publisher": "Alfabeta", "publisher-place": "Bandung"},
        {"id": "creswell2018", "type": "book", "title": "Research design: Qualitative, quantitative, and mixed methods approaches",
         "edition": "5", "author": [{"family": "Creswell", "given": "John W."}, {"family": "Creswell", "given": "J. David"}],
         "issued": {"date-parts": [[2018]]}, "publisher": "SAGE Publications", "publisher-place": "Thousand Oaks, CA"}
    ])
}

/// The template's build JSON.
pub fn template(p: &Profile, d: &Details) -> Value {
    let id = p.indonesian();
    let w = |ind: &'static str, en: &'static str| if id { ind } else { en };
    let or = |v: &str, ph: &str| {
        if v.trim().is_empty() {
            format!("[{ph}]")
        } else {
            v.trim().to_owned()
        }
    };
    let degree = p.degree.to_uppercase();
    let title = or(
        &d.title,
        &format!("{} {degree}", w("JUDUL", "TITLE OF THE")),
    );
    let name = or(&d.name, w("Nama Mahasiswa", "Student Name"));
    let nim = or(&d.nim, w("NIM", "Student Number"));
    let program = or(&d.program, w("Program Studi", "Study Program"));
    let faculty = or(&d.faculty, w("Fakultas", "Faculty"));
    let university = or(&d.university, w("Universitas", "University"));
    let city = or(&d.city, w("Kota", "City"));
    let year = or(&d.year, w("Tahun", "Year"));
    let center = |text: &str, bold: bool, before: f32| {
        json!({"type": "paragraph", "text": text, "align": "center", "first_line": 0,
               "line_spacing": 1.15, "bold": bold, "space_before": before, "space_after": 0})
    };
    let h1 = |text: &str| json!({"type": "heading", "level": 1, "text": text, "numbered": false});
    let h2 = |text: String| json!({"type": "heading", "level": 2, "text": text, "numbered": false});
    let hint = |text: &str| json!({"type": "paragraph", "text": format!("[{text}]")});
    let mut blocks: Vec<Value> = Vec::new();
    // Front matter: i, ii, iii; no number on the title page.
    let rules = &p.page_numbers;
    let spec = |a: NumberAt| match a {
        NumberAt::None => Value::Null,
        NumberAt::TopLeft | NumberAt::BottomLeft => json!({"left": "{page}"}),
        NumberAt::TopCenter | NumberAt::BottomCenter => json!({"center": "{page}"}),
        _ => json!({"right": "{page}"}),
    };
    let top = |a: NumberAt| if a.is_top() { spec(a) } else { Value::Null };
    let bottom = |a: NumberAt| {
        if a.is_top() || a == NumberAt::None {
            Value::Null
        } else {
            spec(a)
        }
    };
    let fmt = match rules.front {
        thesis::PageNumbers::LowerRoman => "lowerRoman",
        thesis::PageNumbers::UpperRoman => "upperRoman",
        thesis::PageNumbers::Arabic => "decimal",
    };
    blocks.push(
        json!({"type": "section", "page_numbers": {"start": 1, "format": fmt},
        "header": top(rules.front_at), "footer": bottom(rules.front_at),
        "first_page_header": rules.cover_number}),
    );
    // The title page.
    blocks.push(json!({"type": "paragraph", "style": "Title", "text": title, "space_before": 24}));
    blocks.push(center(&degree, true, 18.0));
    blocks.push(center(
        w(
            "Diajukan untuk memenuhi sebagian persyaratan memperoleh gelar Sarjana",
            "Submitted in partial fulfilment of the requirements for the degree",
        ),
        false,
        6.0,
    ));
    blocks.push(center(
        w("[LOGO UNIVERSITAS]", "[UNIVERSITY LOGO]"),
        false,
        48.0,
    ));
    blocks.push(center(w("Disusun oleh:", "By:"), false, 48.0));
    blocks.push(center(&name, true, 6.0));
    blocks.push(center(
        &format!("{} {nim}", w("NIM", "Student number")),
        false,
        0.0,
    ));
    for (k, line) in [
        format!(
            "{} {}",
            w("PROGRAM STUDI", "STUDY PROGRAM"),
            program.to_uppercase()
        ),
        format!("{} {}", w("FAKULTAS", "FACULTY OF"), faculty.to_uppercase()),
        university.to_uppercase(),
        city.to_uppercase(),
        year.clone(),
    ]
    .iter()
    .enumerate()
    {
        blocks.push(center(line, true, if k == 0 { 60.0 } else { 0.0 }));
    }
    let pp = &p.parts;
    // Approval page.
    blocks.push(h1(&pp.approval));
    blocks.push(center(&title, true, 0.0));
    blocks.push(center(
        &format!("{} {name} ({nim})", w("Oleh", "By")),
        false,
        12.0,
    ));
    blocks.push(center(
        w(
            "Telah diperiksa dan disetujui untuk diujikan pada tanggal [tanggal]",
            "Examined and approved on [date]",
        ),
        false,
        24.0,
    ));
    blocks.push(json!({"type": "table", "look": "plain", "columns": 2, "repeat_header": false,
        "rows": [[w("Pembimbing I,", "First supervisor,"), w("Pembimbing II,", "Second supervisor,")],
                 ["\n\n\n", "\n\n\n"],
                 [w("[Nama Pembimbing I]", "[First supervisor's name]"), w("[Nama Pembimbing II]", "[Second supervisor's name]")],
                 [w("NIDN [nomor]", "ID [number]"), w("NIDN [nomor]", "ID [number]")]],
        "align": ["center", "center"]}));
    // Statement of originality.
    blocks.push(h1(&pp.originality));
    let statement = if id {
        format!(
            "Saya yang bertanda tangan di bawah ini, {name}, NIM {nim}, menyatakan dengan sesungguhnya bahwa {} yang berjudul “{title}” adalah hasil karya saya sendiri dan bukan plagiat. Semua sumber yang dikutip telah saya nyatakan dengan benar.",
            p.degree.to_lowercase()
        )
    } else {
        format!(
            "I, {name} ({nim}), declare that the thesis entitled “{title}” is my own work and that every source quoted has been acknowledged."
        )
    };
    blocks.push(json!({"type": "paragraph", "text": statement}));
    blocks.push(
        json!({"type": "paragraph", "text": format!("{city}, {} {year}\n\n\n\n{name}", w("[tanggal]", "[date]")),
        "align": "right", "first_line": 0, "line_spacing": 1.15, "space_before": 24}),
    );
    // Preface and abstracts.
    blocks.push(h1(&pp.preface));
    blocks.push(hint(w(
        "Tuliskan kata pengantar: puji syukur, tujuan penulisan, dan ucapan terima kasih",
        "Write the acknowledgements here",
    )));
    blocks.push(h1(&pp.abstract_local));
    blocks.push(hint(w(
        "Tuliskan abstrak dalam satu paragraf (150 sampai 250 kata): latar belakang, tujuan, metode, hasil, dan kesimpulan",
        "Write the abstract in one paragraph (150 to 250 words): background, aims, method, results and conclusion",
    )));
    blocks.push(json!({"type": "paragraph", "text": w("**Kata kunci:** [kata kunci 1], [kata kunci 2], [kata kunci 3]", "**Keywords:** [keyword 1], [keyword 2], [keyword 3]"), "first_line": 0}));
    if !pp.abstract_en.trim().is_empty() && pp.abstract_en != pp.abstract_local {
        blocks.push(h1(&pp.abstract_en));
        blocks.push(hint("Write the abstract in English"));
        blocks.push(json!({"type": "paragraph", "text": "**Keywords:** [keyword 1], [keyword 2], [keyword 3]", "first_line": 0}));
    }
    // Contents and lists.
    blocks.push(h1(&pp.contents));
    blocks.push(json!({"type": "toc", "title": false, "levels": p.headings.levels.min(4)}));
    blocks.push(h1(&pp.tables));
    blocks.push(json!({"type": "list_of_tables", "title": false}));
    blocks.push(h1(&pp.figures));
    blocks.push(json!({"type": "list_of_figures", "title": false}));
    blocks.push(h1(&pp.appendices_list));
    blocks.push(json!({"type": "paragraph", "text": format!("{} 1\t{}", capitalised(&pp.appendix), w("Kuesioner Penelitian", "Questionnaire")), "first_line": 0}));
    // The chapters: each a section; the first restarts at 1.
    let h = &p.headings;
    for (k, ch) in pp.chapters.iter().enumerate() {
        let n = k as u32 + 1;
        let mut sect = json!({"type": "section"});
        if k == 0 {
            sect = json!({"type": "section", "page_numbers": {"start": 1, "format": "decimal"},
                "header": top(rules.body_at), "footer": bottom(rules.body_at),
                "first_page_header": false,
                "first_header": top(rules.chapter_first_at), "first_footer": bottom(rules.chapter_first_at)});
        }
        blocks.push(sect);
        let sep = if h.chapter_two_lines { "\n" } else { " " };
        blocks.push(h1(&format!(
            "{} {}{sep}{}",
            h.chapter_word,
            p.chapter_label(n),
            ch.title.to_uppercase()
        )));
        for (j, s) in ch.sections.iter().enumerate() {
            blocks.push(h2(format!("{n}.{} {s}", j + 1)));
            match (k, j) {
                (0, 0) => blocks.push(json!({"type": "paragraph", "text": format!(
                    "[{}] {}",
                    w("Uraikan latar belakang masalah penelitian di sini", "Describe the background of the study here"),
                    w(
                        "Penelitian kuantitatif berlandaskan filsafat positivisme {cite:sugiyono2019@8}, sedangkan rancangan penelitian dipilih sesuai dengan pertanyaan penelitian {cite:creswell2018}.",
                        "Quantitative research rests on positivism {cite:sugiyono2019@8}, and the research design follows from the research questions {cite:creswell2018}.",
                    )
                )})),
                (3, 1) => {
                    blocks.push(json!({"type": "paragraph", "text": format!(
                        "{} {} 4.1 {}",
                        w("Karakteristik responden ditunjukkan pada", "The respondents are described in"),
                        p.captions.table,
                        w("berikut.", "below.")
                    )}));
                    blocks.push(json!({"type": "table", "caption": w("Karakteristik Responden", "Respondents"),
                        "header": [w("Karakteristik", "Characteristic"), w("Jumlah", "Count"), w("Persentase", "Percent")],
                        "rows": [[w("Laki-laki", "Male"), "[n]", "[%]"], [w("Perempuan", "Female"), "[n]", "[%]"]],
                        "columns": [3, 1, 1]}));
                }
                _ => blocks.push(hint(w("Tuliskan isi subbab ini", "Write this section"))),
            }
        }
    }
    // Back matter.
    blocks.push(json!({"type": "section"}));
    blocks.push(h1(&p.bibliography.title));
    blocks.push(json!({"type": "bibliography", "title": false}));
    blocks.push(json!({"type": "section"}));
    blocks.push(h1(&pp.appendix));
    blocks.push(h2(format!(
        "{} 1 {}",
        capitalised(&pp.appendix),
        w("Kuesioner Penelitian", "Questionnaire")
    )));
    blocks.push(hint(w(
        "Lampirkan kuesioner di sini",
        "Attach the questionnaire here",
    )));
    let mut doc = Map::new();
    let preset = if Profile::by_id(&p.id).is_some() {
        p.id.as_str()
    } else {
        "skripsi"
    };
    doc.insert("preset".into(), json!(preset));
    doc.insert("lang".into(), json!(if id { "id-ID" } else { "en-US" }));
    if let Value::Object(look) = look(p) {
        for (k, v) in look {
            doc.insert(k, v);
        }
    }
    doc.insert(
        "properties".into(),
        json!({"title": title, "author": name, "subject": p.name}),
    );
    doc.insert(
        "citations".into(),
        json!({"sources": sources(), "style": p.bibliography.style, "locale": if id { "id-ID" } else { "en-US" }}),
    );
    doc.insert("blocks".into(), Value::Array(blocks));
    Value::Object(doc)
}

fn capitalised(s: &str) -> String {
    let lower = s.to_lowercase();
    let mut c = lower.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The New Thesis template as a `.docx`, with the profile kept in it.
pub fn build(p: &Profile, d: &Details) -> Result<Vec<u8>> {
    let built = super::docs_author::build(&template(p, d), None)?;
    let mut doc = docs_engine::Document::from_template_bytes(built.bytes)?;
    doc.set_thesis_profile(Some(p.clone()));
    doc.to_docx_bytes()
}

/// A profile by id (`skripsi`, `tesis`, `thesis`) or from a profile file
/// (`.json`); `None`: the document's own, else `skripsi`.
pub fn profile_for(doc: &docs_engine::Document, arg: Option<&str>) -> Result<Profile> {
    match arg {
        Some(a) => match Profile::by_id(a) {
            Some(p) => Ok(p),
            None => {
                let text = std::fs::read_to_string(a)
                    .map_err(|e| anyhow::anyhow!("{a} is not a built-in profile (skripsi, tesis, thesis) or a profile file: {e}"))?;
                Profile::from_json(&text)
            }
        },
        None => Ok(doc
            .thesis_profile()
            .map(|p| (*p).clone())
            .unwrap_or_else(Profile::skripsi)),
    }
}

/// The thesis check as JSON: the profile, counts per category, findings.
pub fn report(doc: &docs_engine::Document, p: &Profile) -> Value {
    let issues = thesis::check::check(doc, p);
    let counts: Map<String, Value> = thesis::check::counts(&issues)
        .into_iter()
        .map(|(c, n)| (c.key().to_owned(), json!(n)))
        .collect();
    let findings: Vec<Value> = issues
        .iter()
        .map(|i| {
            json!({
                "check": i.code, "category": i.category.key(), "severity": i.severity.name(),
                "paragraph": i.para, "message": i.message, "args": i.args, "fixable": i.fix.is_some(),
            })
        })
        .collect();
    let n = |s: thesis::Severity| issues.iter().filter(|i| i.severity == s).count();
    json!({
        "profile": {"id": p.id, "name": p.name},
        "errors": n(thesis::Severity::Error),
        "warnings": n(thesis::Severity::Warning),
        "info": n(thesis::Severity::Info),
        "counts": counts,
        "findings": findings,
    })
}

/// The thesis check for people.
pub fn report_text(file: &str, v: &Value) -> String {
    let mut out = format!(
        "{file}: thesis format \"{}\": {} errors, {} warnings, {} info\n",
        v["profile"]["name"].as_str().unwrap_or_default(),
        v["errors"],
        v["warnings"],
        v["info"]
    );
    for f in v["findings"].as_array().into_iter().flatten() {
        let at = match f["paragraph"].as_u64() {
            Some(p) => format!("¶{p}: "),
            None => String::new(),
        };
        out.push_str(&format!(
            "  {:<8}{:<24}{at}{}\n",
            f["severity"].as_str().unwrap_or_default(),
            f["check"].as_str().unwrap_or_default(),
            f["message"].as_str().unwrap_or_default()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The template builds, follows its own profile and keeps it.
    #[std::prelude::v1::test]
    fn template_builds_and_passes_its_own_check() {
        for p in Profile::builtin() {
            let d = Details {
                title: "Pengaruh Kualitas Layanan terhadap Kepuasan Pelanggan".into(),
                name: "Siti Rahmawati".into(),
                nim: "2101234567".into(),
                program: "Manajemen".into(),
                faculty: "Ekonomi dan Bisnis".into(),
                university: "Universitas Contoh".into(),
                city: "Malang".into(),
                year: "2026".into(),
            };
            let bytes = build(&p, &d).unwrap();
            let doc = docs_engine::Document::from_template_bytes(bytes).unwrap();
            assert_eq!(doc.thesis_profile().as_deref(), Some(&p));
            let issues = thesis::check::check(&doc, &p);
            let bad: Vec<_> = issues
                .iter()
                .filter(|i| {
                    !matches!(
                        i.code,
                        // The template's own hints and empty lists.
                        "placeholder" | "not_referenced" | "list_figures_missing"
                    ) && i.severity != thesis::Severity::Info
                })
                .collect();
            assert!(bad.is_empty(), "{}: {bad:#?}", p.id);
            // Chapters are headings; the table caption is numbered per chapter.
            let o = thesis::detect::analyze(&doc, &p);
            assert_eq!(o.chapters().len(), 5, "{}", p.id);
            assert!(o.roles.iter().any(|r| matches!(r,
                thesis::Role::Caption(c) if c.chapter == Some(4) && c.number == 1 && c.field)));
        }
    }

    #[std::prelude::v1::test]
    fn presets_build() {
        for name in ["skripsi", "tesis", "thesis"] {
            let doc = json!({"preset": name, "blocks": [{"h1": "BAB I\nPENDAHULUAN"}, "Teks."]});
            super::super::docs_author::build(&doc, None).unwrap();
        }
    }
}
