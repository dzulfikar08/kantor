//! Merge outputs are new documents, not versions of the template: their
//! saves run as derived files for the version history
//! ([`kantor_core::save_hook::derived`]). Its own test binary, as it
//! installs a process-wide save hook.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use kantor_merge::docs::DocsOut;
use kantor_merge::placeholders::{FilesOut, merge_sheets, merge_slides};
use kantor_merge::{Overwrite, Recipients};

/// Every save the hook saw: path and whether it was derived.
static SAVES: Mutex<Vec<(PathBuf, bool)>> = Mutex::new(Vec::new());

struct Recorder;

impl kantor_core::save_hook::SaveHook for Recorder {
    fn before_write(&self, path: &Path, bytes: Vec<u8>) -> Vec<u8> {
        SAVES
            .lock()
            .unwrap()
            .push((path.to_path_buf(), kantor_core::save_hook::is_derived()));
        bytes
    }
    fn after_write(&self, _: &Path) {}
}

fn saves_under(dir: &Path) -> Vec<(PathBuf, bool)> {
    SAVES
        .lock()
        .unwrap()
        .iter()
        .filter(|(p, _)| p.starts_with(dir))
        .cloned()
        .collect()
}

#[test]
fn merge_outputs_are_saved_as_derived_files() {
    kantor_core::save_hook::install(Box::new(Recorder));
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("people.csv");
    std::fs::write(&csv, "Name\nSiti\nBudi\n").unwrap();
    let rec = Recipients::open(&csv, None, None).unwrap();

    // Docs: one file per record and one for all.
    let doc_path = dir.path().join("letter.docx");
    docs_engine::Document::new().save_as(&doc_path).unwrap();
    let doc = docs_engine::Document::open(&doc_path).unwrap();
    let out = DocsOut {
        dir: Some(dir.path().join("docs")),
        docx: true,
        pdf: false,
        name: Some("{Name}".into()),
        single: Some(dir.path().join("all/all.docx")),
        overwrite: Overwrite::Refuse,
    };
    std::fs::create_dir_all(dir.path().join("all")).unwrap();
    kantor_merge::docs::merge(
        &doc,
        &rec.data,
        &[0, 1],
        &out,
        &mut |_: &docs_engine::Document, _: &Path| -> anyhow::Result<()> {
            anyhow::bail!("no PDFs here")
        },
    )
    .unwrap();
    let docs = saves_under(&dir.path().join("docs"));
    assert_eq!(docs.len(), 2, "{docs:?}");
    let all = saves_under(&dir.path().join("all"));
    assert_eq!(all.len(), 1, "{all:?}");

    // Sheets.
    let book_path = dir.path().join("invoice.xlsx");
    let mut book = sheets_engine::Workbook::new_empty().unwrap();
    book.set_input(0, 0, 0, "For {{Name}}").unwrap();
    book.save_as(&book_path).unwrap();
    let files = |sub: &str| FilesOut {
        dir: dir.path().join(sub),
        native: true,
        pdf: false,
        name: None,
        overwrite: Overwrite::Refuse,
    };
    merge_sheets(&book_path, &rec.data, &[0, 1], &files("sheets")).unwrap();
    let sheets = saves_under(&dir.path().join("sheets"));
    assert_eq!(sheets.len(), 2, "{sheets:?}");

    // Slides (written by the merge itself, through the hook).
    let deck = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/pptx/deck.pptx");
    merge_slides(&deck, &rec.data, &[0, 1], &files("slides"), &mut None).unwrap();
    let slides = saves_under(&dir.path().join("slides"));
    assert_eq!(slides.len(), 2, "{slides:?}");

    for (p, derived) in docs.iter().chain(&all).chain(&sheets).chain(&slides) {
        assert!(
            derived,
            "{} saved as a version of its template",
            p.display()
        );
    }
    // The templates' own saves aren't derived.
    let own = SAVES.lock().unwrap().clone();
    assert!(
        own.iter()
            .any(|(p, d)| (p == &doc_path || p == &book_path) && !d)
    );
    assert!(!kantor_core::save_hook::is_derived());
}
