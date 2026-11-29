//! Comparing two versions of a document (ADR 0009 §5), for the app's
//! Compare commands and `kantor diff`: the changes as text and JSON, and a
//! comparison file to open read-only (Docs: the newer document with the
//! differences as tracked changes; Sheets: the newer workbook with changed
//! cells coloured and a Changes sheet; Slides: the newer deck with a summary
//! slide, changed slides labelled and removed ones put back).

use std::path::Path;

use anyhow::{Context as _, Result, bail};

/// The app a file is compared with, by extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Docs,
    Sheets,
    Slides,
}

impl Kind {
    pub fn of(path: &Path) -> Option<Kind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "docx" | "docm" | "dotx" | "dotm" => Some(Kind::Docs),
            "xlsx" | "xlsm" | "xltx" | "xltm" => Some(Kind::Sheets),
            "pptx" | "pptm" | "potx" | "potm" => Some(Kind::Slides),
            _ => None,
        }
    }

    /// The comparison file's extension.
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Docs => "docx",
            Kind::Sheets => "xlsx",
            Kind::Slides => "pptx",
        }
    }
}

/// Two files compared.
pub struct Comparison {
    pub kind: Kind,
    /// One line, English ("3 paragraphs changed, 1 inserted").
    pub summary: String,
    /// The changes, for `--json` and the MCP tool.
    pub json: serde_json::Value,
    pub identical: bool,
    file: ComparisonFile,
}

enum ComparisonFile {
    Docs(Box<docs_engine::Document>),
    Sheets(Box<sheets_engine::Workbook>),
    Slides(Box<slides_engine::Presentation>),
}

/// Compare `old` with `new` (same kind of document).
pub fn compare_files(old: &Path, new: &Path) -> Result<Comparison> {
    let kind = Kind::of(new).with_context(|| {
        format!(
            "{}: only .docx, .xlsx and .pptx files can be compared",
            new.display()
        )
    })?;
    if Kind::of(old) != Some(kind) {
        bail!(
            "{} and {} aren't the same kind of document",
            old.display(),
            new.display()
        );
    }
    match kind {
        Kind::Docs => {
            let a = docs_engine::Document::open(old)
                .with_context(|| format!("opening {}", old.display()))?;
            let b = docs_engine::Document::open(new)
                .with_context(|| format!("opening {}", new.display()))?;
            let diff = docs_engine::compare::compare(&a, &b);
            let date = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
            let red = docs_engine::compare::redline(&a, &b, &diff, "Comparison", &date)?;
            Ok(Comparison {
                kind,
                summary: diff.summary(),
                json: serde_json::to_value(&diff)?,
                identical: diff.is_empty(),
                file: ComparisonFile::Docs(Box::new(red)),
            })
        }
        Kind::Sheets => {
            let a = sheets_engine::Workbook::open(old)
                .with_context(|| format!("opening {}", old.display()))?;
            let b = sheets_engine::Workbook::open(new)
                .with_context(|| format!("opening {}", new.display()))?;
            let diff = sheets_engine::compare::compare(&a, &b);
            let book = sheets_engine::compare::comparison_workbook(&b, &diff)?;
            Ok(Comparison {
                kind,
                summary: diff.summary(),
                json: serde_json::to_value(&diff)?,
                identical: diff.is_empty(),
                file: ComparisonFile::Sheets(Box::new(book)),
            })
        }
        Kind::Slides => {
            let a = slides_engine::Presentation::open(old)
                .with_context(|| format!("opening {}", old.display()))?;
            let b = slides_engine::Presentation::open(new)
                .with_context(|| format!("opening {}", new.display()))?;
            let diff = slides_engine::compare::compare(&a, &b);
            let deck = slides_engine::compare::comparison_deck(&a, &b, &diff)?;
            Ok(Comparison {
                kind,
                summary: diff.summary(),
                json: serde_json::to_value(&diff)?,
                identical: diff.is_empty(),
                file: ComparisonFile::Slides(Box::new(deck)),
            })
        }
    }
}

impl Comparison {
    /// Write the comparison file to `out`.
    pub fn write(self, out: &Path) -> Result<()> {
        match self.file {
            ComparisonFile::Docs(mut doc) => doc.save_as(out),
            ComparisonFile::Sheets(mut book) => book.save_as(out),
            ComparisonFile::Slides(mut deck) => deck.save_as(out),
        }
    }
}
