//! Version history end to end (ADR 0010): real files saved through the
//! Docs, Sheets and Slides engines with the app's save hook installed keep
//! their stamp across reopening and saving again, and `kantor history` reads
//! the store they make.

use std::io::{Cursor, Read as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use kantor_history::hook::{HistoryHook, Saved};
use kantor_history::retention::Policy;
use kantor_history::{Store, stamp};

/// One hook per test binary (the save hook is process-wide), with its store
/// in a directory that lives as long as the process, and the versions it
/// kept that no test has looked at yet (tests run in parallel).
fn hook() -> &'static (HistoryHook, Arc<Mutex<Vec<Saved>>>) {
    static HOOK: OnceLock<(HistoryHook, Arc<Mutex<Vec<Saved>>>)> = OnceLock::new();
    HOOK.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap().keep();
        let store = Store::new(dir.join("history"));
        let hook = HistoryHook::new(store, Policy::default());
        let seen: Arc<Mutex<Vec<Saved>>> = Arc::default();
        let sink = seen.clone();
        hook.on_saved(move |s| sink.lock().unwrap().push(s.clone()));
        hook.install();
        (hook, seen)
    })
}

/// Wait until the hook kept a version of `path`.
fn kept(path: &Path) -> Saved {
    let start = Instant::now();
    loop {
        {
            let mut seen = hook().1.lock().unwrap();
            if let Some(i) = seen.iter().position(|s| s.path == path) {
                return seen.remove(i);
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "no version kept for {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn corpus(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus")
        .join(rel)
}

fn work_copy(rel: &str, name: &str) -> PathBuf {
    let dir = tempfile::tempdir().unwrap().keep();
    let path = dir.join(name);
    std::fs::copy(corpus(rel), &path).unwrap();
    path
}

/// The history parts in a package: (custom XML items in our namespace,
/// whether docProps/custom.xml names the document).
fn history_parts(path: &Path) -> (usize, bool) {
    let bytes = std::fs::read(path).unwrap();
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let names: Vec<String> = z.file_names().map(|n| n.unwrap().into_owned()).collect();
    let mut items = 0;
    let mut props = false;
    for n in names {
        let mut s = String::new();
        if n.starts_with("customXml/item") && !n.contains("Props") && n.ends_with(".xml") {
            z.by_name(&n).unwrap().read_to_string(&mut s).unwrap();
            if s.contains(stamp::NAMESPACE) {
                items += 1;
            }
        } else if n == "docProps/custom.xml" {
            z.by_name(&n).unwrap().read_to_string(&mut s).unwrap();
            props = s.contains(stamp::PROP_DOCUMENT);
        }
    }
    (items, props)
}

/// Save → reopen → save → reopen → save through `open`/`save`, checking
/// the chain grows by one each time and stays one part.
fn check_engine(path: &Path, mut open_and_save: impl FnMut(&Path)) {
    hook();
    open_and_save(path);
    let first = kept(path);
    let s1 = stamp::read_file(path).expect("stamped");
    assert_eq!(s1.lineage, first.lineage);
    assert_eq!(history_parts(path), (1, true));

    open_and_save(path);
    kept(path);
    let s2 = stamp::read_file(path).expect("still stamped");
    assert_eq!(s2.lineage, s1.lineage, "same document");
    assert_eq!(s2.chain.len(), 2);
    assert_eq!(
        s2.head().unwrap().parent.as_deref(),
        Some(s1.head().unwrap().version.as_str())
    );
    assert_eq!(history_parts(path), (1, true), "one history part, not two");

    open_and_save(path);
    let third = kept(path);
    let s3 = stamp::read_file(path).unwrap();
    assert_eq!(s3.chain.len(), 3);

    let store = hook().0.store();
    let m = store.manifest(&s1.lineage).unwrap().unwrap();
    assert_eq!(m.versions.len(), 3);
    assert_eq!(
        store.read(&s1.lineage, &third.version.id).unwrap(),
        std::fs::read(path).unwrap(),
        "the newest version is the file byte for byte"
    );
}

#[test]
fn docs_saves_keep_their_stamp() {
    let path = work_copy("docx/report.docx", "Laporan.docx");
    check_engine(&path, |p| {
        let mut doc = docs_engine::Document::open(p).unwrap();
        doc.save().unwrap();
    });
}

#[test]
fn sheets_saves_keep_their_stamp() {
    let path = work_copy("xlsx/02_multi_sheet.xlsx", "Anggaran.xlsx");
    check_engine(&path, |p| {
        let mut wb = sheets_engine::Workbook::open(p).unwrap();
        wb.save().unwrap();
    });
}

#[test]
fn slides_saves_keep_their_stamp() {
    let path = work_copy("pptx/deck.pptx", "Paparan.pptx");
    check_engine(&path, |p| {
        let mut deck = slides_engine::Presentation::open(p).unwrap();
        deck.save().unwrap();
    });
}

#[test]
fn slides_saving_twice_from_one_open_continues_the_chain() {
    // Slides writes from the package it opened: the second save carries no
    // stamp of its own, and must continue the first one.
    let path = work_copy("pptx/deck.pptx", "Dua kali.pptx");
    hook();
    let mut deck = slides_engine::Presentation::open(&path).unwrap();
    deck.save().unwrap();
    kept(&path);
    let s1 = stamp::read_file(&path).unwrap();
    deck.save().unwrap();
    kept(&path);
    let s2 = stamp::read_file(&path).unwrap();
    assert_eq!(s2.lineage, s1.lineage);
    assert_eq!(s2.chain.len(), 2);
}

#[test]
fn stamped_files_open_again() {
    let path = work_copy("docx/report.docx", "Buka lagi.docx");
    hook();
    let mut doc = docs_engine::Document::open(&path).unwrap();
    let paragraphs = doc.len();
    doc.save().unwrap();
    kept(&path);
    assert_eq!(
        docs_engine::Document::open(&path).unwrap().len(),
        paragraphs
    );
}

fn cli(data: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_kantor"))
        .arg("history")
        .args(args)
        .env("KANTOR_DATA_DIR", data)
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .output()
        .expect("kantor runs");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[test]
fn command_line() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let file = dir.path().join("Surat.docx");
    std::fs::copy(corpus("docx/report.docx"), &file).unwrap();
    let file_s = file.to_str().unwrap();

    let (ok, text) = cli(&data, &["show", file_s]);
    assert!(ok, "{text}");
    assert!(text.contains("Not a document"), "{text}");

    // `save` writes a document ID into the file and keeps it.
    let (ok, text) = cli(&data, &["save", file_s, "--name", "Draf pertama"]);
    assert!(ok, "{text}");
    let stamp = stamp::read_file(&file).expect("save stamped the file");
    let (ok, text) = cli(&data, &["show", file_s]);
    assert!(ok && text.contains("The newest version"), "{text}");

    // A renamed copy, changed in another program: same history.
    let copy = dir.path().join("Surat (1) revisi.docx");
    let mut bytes = std::fs::read(&file).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        out.raw_copy_file(zip.by_index_raw(i).unwrap()).unwrap();
    }
    out.start_file("word/extra.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    bytes = out.finish().unwrap().into_inner();
    std::fs::write(&copy, &bytes).unwrap();
    let (ok, text) = cli(&data, &["show", copy.to_str().unwrap(), "--json"]);
    assert!(ok, "{text}");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["state"], "edited-elsewhere");
    assert_eq!(v["document"], stamp.lineage.as_str());

    let (ok, text) = cli(&data, &["save", copy.to_str().unwrap()]);
    assert!(ok, "{text}");
    let (ok, text) = cli(&data, &["list", file_s, "--json"]);
    assert!(ok, "{text}");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let versions = v["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0]["label"], "Draf pertama");
    assert_eq!(versions[1]["kind"], "imported");

    // The first version comes back byte for byte.
    let first = versions[0]["id"].as_str().unwrap();
    let restored = dir.path().join("restored.docx");
    let (ok, text) = cli(
        &data,
        &[
            "restore",
            file_s,
            &first[..6],
            "--to",
            restored.to_str().unwrap(),
        ],
    );
    assert!(ok, "{text}");
    assert_eq!(
        std::fs::read(&restored).unwrap(),
        std::fs::read(&file).unwrap()
    );

    let (ok, text) = cli(&data, &["docs"]);
    assert!(ok && text.contains("Surat"), "{text}");
    let (ok, text) = cli(&data, &["forget", file_s]);
    assert!(ok, "{text}");
    let (ok, _) = cli(&data, &["list", file_s]);
    assert!(!ok);
}

#[test]
fn diff_command() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        let mut doc = docs_engine::Document::new();
        doc.insert_text(docs_engine::Selection::default(), text, None);
        doc.save_as(&path).unwrap();
        path
    };
    let a = write("a.docx", "The budget is ten million rupiah.");
    let b = write("b.docx", "The budget is twelve million rupiah.");
    let c = write("c.docx", "The budget is ten million rupiah.");
    let out = dir.path().join("changes.docx");
    let run = |args: &[&std::ffi::OsStr]| {
        Command::new(env!("CARGO_BIN_EXE_kantor"))
            .arg("diff")
            .args(args)
            .env("KANTOR_DATA_DIR", dir.path().join("data"))
            .output()
            .expect("kantor runs")
    };
    let o = run(&[
        a.as_os_str(),
        b.as_os_str(),
        "--json".as_ref(),
        "--out".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(
        o.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["identical"], false);
    assert!(v["summary"].as_str().unwrap().contains("changed"), "{v}");
    // The comparison file opens; accepting everything gives the newer text.
    docs_engine::Document::open(&out).unwrap();

    let o = run(&[a.as_os_str(), c.as_os_str()]);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );

    let x = dir.path().join("x.xlsx");
    std::fs::write(&x, b"x").unwrap();
    let o = run(&[a.as_os_str(), x.as_os_str()]);
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn diff_command_sheets() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.xlsx");
    let b = dir.path().join("b.xlsx");
    std::fs::copy(corpus("xlsx/01_formulas.xlsx"), &a).unwrap();
    std::fs::copy(corpus("xlsx/02_multi_sheet.xlsx"), &b).unwrap();
    let out = dir.path().join("changes.xlsx");
    let o = Command::new(env!("CARGO_BIN_EXE_kantor"))
        .arg("diff")
        .args([
            a.as_os_str(),
            b.as_os_str(),
            "--out".as_ref(),
            out.as_os_str(),
        ])
        .output()
        .expect("kantor runs");
    assert_eq!(
        o.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let wb = sheets_engine::Workbook::open(&out).unwrap();
    assert!(wb.sheet_names().iter().any(|n| n.starts_with("Changes")));
}

#[test]
fn diff_command_slides() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.pptx");
    let b = dir.path().join("b.pptx");
    std::fs::copy(corpus("pptx/deck.pptx"), &a).unwrap();
    std::fs::copy(corpus("pptx/charts.pptx"), &b).unwrap();
    let out = dir.path().join("changes.pptx");
    let o = Command::new(env!("CARGO_BIN_EXE_kantor"))
        .arg("diff")
        .args([
            a.as_os_str(),
            b.as_os_str(),
            "--out".as_ref(),
            out.as_os_str(),
        ])
        .output()
        .expect("kantor runs");
    assert_eq!(
        o.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    slides_engine::Presentation::open(&out).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_kantor"))
        .arg("diff")
        .args([a.as_os_str(), a.as_os_str()])
        .output()
        .expect("kantor runs");
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stdout)
    );
}

#[test]
fn import_folder_command() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let pile = dir.path().join("Kiriman");
    std::fs::create_dir(&pile).unwrap();
    let put = |rel: &str, name: &str, days_ago: u64| {
        let path = pile.join(name);
        std::fs::copy(corpus(rel), &path).unwrap();
        let t = std::time::SystemTime::now() - Duration::from_secs(days_ago * 86_400);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(t)
            .unwrap();
        path
    };
    put("docx/report.docx", "Proposal.docx", 6);
    put("docx/report.docx", "Copy of Proposal - fix.docx", 1);
    put("xlsx/03_number_formats.xlsx", "Anggaran 2025.xlsx", 5);
    put("xlsx/02_multi_sheet.xlsx", "Anggaran 2026.xlsx", 4);
    put("xlsx/01_formulas.xlsx", "Anggaran 2026 FINAL (1).xlsx", 2);
    // Other versions: the same package with one more part (another
    // program's edit), so their bytes differ.
    for (name, extra, days) in [
        ("Proposal_v2.docx", "word/kantor-test-a.xml", 4),
        (
            "Proposal_FINAL_revisi (1).docx",
            "word/kantor-test-b.xml",
            3,
        ),
    ] {
        let path = put("docx/report.docx", name, days);
        let bytes = std::fs::read(&path).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..zip.len() {
            out.raw_copy_file(zip.by_index_raw(i).unwrap()).unwrap();
        }
        out.start_file(extra, zip::write::SimpleFileOptions::default())
            .unwrap();
        let bytes = out.finish().unwrap().into_inner();
        std::fs::write(&path, &bytes).unwrap();
        let t = std::time::SystemTime::now() - Duration::from_secs(days * 86_400);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }
    std::fs::write(pile.join("catatan.txt"), b"x").unwrap();
    let before: Vec<(PathBuf, Vec<u8>)> = std::fs::read_dir(&pile)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            let b = std::fs::read(&p).unwrap();
            (p, b)
        })
        .collect();
    let pile_s = pile.to_str().unwrap();

    // The plan: nothing written.
    let (ok, text) = cli(&data, &["import", pile_s, "--json"]);
    assert!(ok, "{text}");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let groups = v["plan"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 2, "{text}");
    let names = |g: &serde_json::Value| -> Vec<String> {
        g["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let docs_group = groups.iter().find(|g| g["app"] == "docs").unwrap();
    assert_eq!(
        names(docs_group),
        [
            "Proposal.docx",
            "Proposal_v2.docx",
            "Proposal_FINAL_revisi (1).docx",
            "Copy of Proposal - fix.docx",
        ]
    );
    assert_eq!(docs_group["files"][3]["status"]["status"], "same_as");
    let sheets_group = groups.iter().find(|g| g["app"] == "sheets").unwrap();
    assert_eq!(
        names(sheets_group),
        ["Anggaran 2026.xlsx", "Anggaran 2026 FINAL (1).xlsx"],
        "a different year is a different document"
    );
    let skipped: Vec<&str> = v["plan"]["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert!(skipped.contains(&"Anggaran 2025.xlsx"), "{skipped:?}");
    assert!(skipped.contains(&"catatan.txt"), "{skipped:?}");
    assert!(v["applied"].is_null());
    assert!(!data.join("history").join("docs").exists());

    let (ok, text) = cli(&data, &["import", pile_s]);
    assert!(ok && text.contains("--apply"), "{text}");

    // Apply.
    let (ok, text) = cli(&data, &["import", pile_s, "--apply"]);
    assert!(ok, "{text}");
    let newest = pile.join("Copy of Proposal - fix.docx");
    let (ok, text) = cli(&data, &["list", newest.to_str().unwrap(), "--json"]);
    assert!(ok, "{text}");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let versions = v["versions"].as_array().unwrap();
    let labels: Vec<&str> = versions
        .iter()
        .map(|x| x["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        labels,
        [
            "Proposal.docx",
            "Proposal_v2.docx",
            "Proposal_FINAL_revisi (1).docx",
        ]
    );
    assert!(versions.iter().all(|x| x["kind"] == "imported"));
    // The earliest version comes back byte for byte.
    let first = versions[0]["id"].as_str().unwrap();
    let restored = dir.path().join("restored.docx");
    let (ok, text) = cli(
        &data,
        &[
            "restore",
            newest.to_str().unwrap(),
            first,
            "--to",
            restored.to_str().unwrap(),
        ],
    );
    assert!(ok, "{text}");
    assert_eq!(
        std::fs::read(&restored).unwrap(),
        std::fs::read(pile.join("Proposal.docx")).unwrap()
    );

    // Running it again adds nothing; the user's files never changed.
    let (ok, text) = cli(&data, &["import", pile_s, "--apply", "--json"]);
    assert!(ok, "{text}");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(
        v["applied"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["added"] == 0),
        "{text}"
    );
    for (p, b) in before {
        assert_eq!(std::fs::read(&p).unwrap(), b, "{} changed", p.display());
    }
}
