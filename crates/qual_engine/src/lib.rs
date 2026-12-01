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
//! - [`agree`]: merging a second coder's copy, Cohen's kappa,
//!   Krippendorff's alpha, segment-level agreement.
//! - [`filter`]: whose coding and which cases (attribute conditions)
//!   the tables, retrieval and report count.
//! - [`search`]: text search and coding every hit (auto-coding).
//! - [`suggest`]: code suggestions (Paparan AI) waiting to be accepted.
//! - [`time`]: timestamps of transcribed recordings, and the
//!   recording opened at a time.
//! - [`links`]: links between items (relations, see-also and memo links)
//!   and sets of transcripts and cases.
//! - [`map`]: concept maps, drawn as the app shows them and as SVG/PNG.
//! - [`qdpx`]: REFI-QDA (.qdpx) export and import.
//! - [`report`]: build JSON for the report (.docx) and workbook (.xlsx).

pub mod agree;
pub mod anchor;
pub mod filter;
pub mod import;
pub mod links;
pub mod map;
pub mod model;
pub mod qdpx;
pub mod query;
pub mod report;
pub mod search;
pub mod stopwords;
pub mod suggest;
pub mod time;

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

pub use filter::Filter;
pub use links::{Direction, Item, Link, Set};
pub use map::Map;
pub use model::{
    Case, Changed, Code, Coder, Id, Mark, Memo, MemoTarget, PALETTE, Project, Region, Segment,
    Source, SourceKind, Turn,
};
pub use query::{By, Matrix, Quote};
pub use report::{Lang, ReportOptions};
pub use search::Spread;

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
        // PDFs and pictures in it go to a folder beside it.
        let media = path.parent().map(|d| {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("project");
            d.join(format!("{stem} sources"))
        });
        return Ok(qdpx::import_with_media(&bytes, coder, media.as_deref())?.0);
    }
    Project::from_json(&bytes).with_context(|| format!("Can't open {}", path.display()))
}

/// Save a project: transcript paths beside or under the project's folder
/// are written relative to it, so the folder can be moved or shared.
pub fn save(p: &Project, path: &Path) -> Result<()> {
    let mut p = p.clone();
    if let Some(dir) = path.parent() {
        let rel = |f: &mut Option<String>| {
            if let Some(src) = f.as_deref() {
                let abs = Path::new(src);
                if abs.is_absolute()
                    && let Ok(rel) = abs.strip_prefix(dir)
                {
                    *f = Some(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        };
        for s in &mut p.sources {
            rel(&mut s.path);
            rel(&mut s.media);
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
            if self
                .source(id)
                .is_some_and(|s| s.kind == SourceKind::Picture)
            {
                continue;
            }
            let Ok(read) = import::read_source(&file) else {
                continue;
            };
            let same = self
                .source(id)
                .is_some_and(|s| s.fingerprint == model::fingerprint(&read.text));
            if same {
                // Formatting read again (projects from before it was kept).
                if let Some(s) = self.sources.iter_mut().find(|s| s.id == id)
                    && s.marks.is_empty()
                    && !read.marks.is_empty()
                {
                    s.marks = read.marks;
                }
                continue;
            }
            if let Ok(r) = self.update_source_read(id, read) {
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
