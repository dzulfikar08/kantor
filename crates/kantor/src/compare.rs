//! Comparing two versions of a document (ADR 0010 §5), for the app's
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
    compare_files_with(old, new, None)
}

/// [`compare_files`] for password-protected files: both are opened with
/// `password`, and the comparison file is protected with it too (no plain
/// copy of a protected document is left behind).
pub fn compare_files_with(old: &Path, new: &Path, password: Option<&str>) -> Result<Comparison> {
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
            let a = docs_engine::Document::open_with_password(old, password)
                .with_context(|| format!("opening {}", old.display()))?;
            let b = docs_engine::Document::open_with_password(new, password)
                .with_context(|| format!("opening {}", new.display()))?;
            let diff = docs_engine::compare::compare(&a, &b);
            let date = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
            let mut red = docs_engine::compare::redline(&a, &b, &diff, "Comparison", &date)?;
            red.set_password(password.map(str::to_owned));
            Ok(Comparison {
                kind,
                summary: diff.summary(),
                json: serde_json::to_value(&diff)?,
                identical: diff.is_empty(),
                file: ComparisonFile::Docs(Box::new(red)),
            })
        }
        Kind::Sheets => {
            let a = sheets_engine::Workbook::open_with_password(old, password)
                .with_context(|| format!("opening {}", old.display()))?;
            let b = sheets_engine::Workbook::open_with_password(new, password)
                .with_context(|| format!("opening {}", new.display()))?;
            let diff = sheets_engine::compare::compare(&a, &b);
            let mut book = sheets_engine::compare::comparison_workbook(&b, &diff)?;
            book.set_password(password.map(str::to_owned));
            Ok(Comparison {
                kind,
                summary: diff.summary(),
                json: serde_json::to_value(&diff)?,
                identical: diff.is_empty(),
                file: ComparisonFile::Sheets(Box::new(book)),
            })
        }
        Kind::Slides => {
            let a = slides_engine::Presentation::open_with_password(old, password)
                .with_context(|| format!("opening {}", old.display()))?;
            let b = slides_engine::Presentation::open_with_password(new, password)
                .with_context(|| format!("opening {}", new.display()))?;
            let diff = slides_engine::compare::compare(&a, &b);
            let mut deck = slides_engine::compare::comparison_deck(&a, &b, &diff)?;
            deck.set_password(password.map(str::to_owned));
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
    /// Write the comparison file to `out`: a file of its own, not a
    /// version of either document.
    pub fn write(self, out: &Path) -> Result<()> {
        kantor_core::save_hook::derived(|| match self.file {
            ComparisonFile::Docs(mut doc) => doc.save_as(out),
            ComparisonFile::Sheets(mut book) => book.save_as(out),
            ComparisonFile::Slides(mut deck) => deck.save_as(out),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corpus(rel: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/corpus")
            .join(rel)
    }

    /// Protected files open with the password, and the comparison file is
    /// protected too: no plain copy is left behind.
    #[test]
    fn protected_documents_compare_into_a_protected_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = docs_engine::Document::open(&corpus("docx/report.docx")).unwrap();
        let old = dir.path().join("old.docx");
        doc.set_password(Some("rahasia".into()));
        doc.save_as(&old).unwrap();
        let new = dir.path().join("new.docx");
        std::fs::copy(&old, &new).unwrap();
        assert!(kantor_crypt::file_protection(&old).is_some());

        assert!(compare_files(&old, &new).is_err(), "needs the password");
        let cmp = compare_files_with(&old, &new, Some("rahasia")).unwrap();
        assert!(cmp.identical, "{}", cmp.summary);
        let out = dir.path().join("changes.docx");
        cmp.write(&out).unwrap();
        assert!(kantor_crypt::file_protection(&out).is_some());
        assert!(docs_engine::Document::open_with_password(&out, Some("rahasia")).is_ok());
    }
}
