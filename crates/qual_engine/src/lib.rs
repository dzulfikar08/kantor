//! Kantor qualitative coding (no GPUI): a project of transcripts with
//! cases, a code tree, coded segments and memos (`.kqual`, JSON), what a
//! thematic analysis needs from it (retrieval, matrices, co-occurrence,
//! word frequencies, a Bab 4 report and workbook), two coders' agreement
//! and REFI-QDA exchange. See docs/decisions/0016-qualitative-coding.md.
//!
//! - [`model`]: the project and its edits (code, uncode, recode, merge,
//!   split, move codes; memos; cases and attributes).
//! - [`anchor`]: segments that stay on their words when a transcript
//!   file is edited and read again.
//! - [`import`]: transcripts from .docx/.odt/.rtf/.txt, FGD speakers as
//!   cases, open-ended questionnaire answers.
//! - [`query`]: retrieval and the tables.
//! - [`agree`]: merging a second coder's copy, Cohen's kappa.
//! - [`qdpx`]: REFI-QDA (.qdpx) export and import.
//! - [`report`]: build JSON for the report (.docx) and workbook (.xlsx).

pub mod agree;
pub mod anchor;
pub mod import;
pub mod model;
pub mod qdpx;
pub mod query;
pub mod report;
pub mod stopwords;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

pub use model::{
    Case, Changed, Code, Coder, Id, Memo, MemoTarget, PALETTE, Project, Segment, Source,
    SourceKind, Turn,
};
pub use query::{By, Matrix, Quote};
pub use report::{Lang, ReportOptions};

/// The project file's extension.
pub const EXTENSION: &str = "kqual";

/// Open a `.kqual` project, or import a `.qdpx` one (as `coder`).
pub fn load(path: &Path, coder: &str) -> Result<Project> {
    let bytes = std::fs::read(path).with_context(|| format!("Can't read {}", path.display()))?;
    let is_qdpx = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("qdpx") || e.eq_ignore_ascii_case("qde"));
    if is_qdpx {
        return Ok(qdpx::import(&bytes, coder)?.0);
    }
    Project::from_json(&bytes).with_context(|| format!("Can't open {}", path.display()))
}

/// Save a project: transcript paths beside or under the project's folder
/// are written relative to it, so the folder can be moved or shared.
pub fn save(p: &Project, path: &Path) -> Result<()> {
    let mut p = p.clone();
    if let Some(dir) = path.parent() {
        for s in &mut p.sources {
            if let Some(src) = &s.path {
                let abs = Path::new(src);
                if abs.is_absolute()
                    && let Ok(rel) = abs.strip_prefix(dir)
                {
                    s.path = Some(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    kantor_core::fsx::write_atomic(path, &p.to_json())
        .map_err(|e| kantor_core::fsx::save_error(path, &e))
}

/// Where a source's file is (its path resolved against the project's
/// folder).
pub fn source_file(project: &Path, source: &Source) -> Option<PathBuf> {
    let p = Path::new(source.path.as_deref()?);
    Some(if p.is_absolute() {
        p.to_owned()
    } else {
        project.parent().unwrap_or(Path::new(".")).join(p)
    })
}

/// A transcript whose file changed since it was imported.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Refreshed {
    pub source: Id,
    pub name: String,
    pub kept: usize,
    pub changed: usize,
    pub lost: usize,
}

impl Project {
    /// Read the transcripts' files again and take in the ones that were
    /// edited, moving segments with their words. Files that are gone or
    /// unreadable are left as they were.
    pub fn refresh_sources(&mut self, project: &Path) -> Vec<Refreshed> {
        let mut out = Vec::new();
        let list: Vec<(Id, String, Option<PathBuf>)> = self
            .sources
            .iter()
            .map(|s| (s.id, s.name.clone(), source_file(project, s)))
            .collect();
        for (id, name, file) in list {
            let Some(file) = file else { continue };
            if !file.exists() {
                continue;
            }
            let Ok((text, _)) = import::read_text(&file) else {
                continue;
            };
            let same = self
                .source(id)
                .is_some_and(|s| s.fingerprint == model::fingerprint(&text));
            if same {
                continue;
            }
            if let Ok(r) = self.update_source_text(id, text) {
                out.push(Refreshed {
                    source: id,
                    name,
                    kept: r.kept,
                    changed: r.changed,
                    lost: r.lost.len(),
                });
            }
        }
        out
    }
}
