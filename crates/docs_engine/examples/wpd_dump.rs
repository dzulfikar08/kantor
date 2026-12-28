//! What WordPerfect files import as.
//!
//! `cargo run -p docs_engine --example wpd_dump -- FILE` prints the
//! paragraphs; `-- --out DIR FILE...` reads many files at once (each in its
//! own thread) and writes `NAME.txt` and `NAME.docx` for each, and one line
//! per file with the time it took and what was left out.
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn text(doc: &docs_engine::Document) -> String {
    let mut s = String::new();
    for p in doc.paragraphs() {
        let _ = writeln!(s, "{}", p.text);
    }
    for n in doc.notes().iter().filter(|n| !n.separator) {
        let _ = writeln!(s, "== {:?} {}", n.kind, n.id);
        for p in n.doc.paragraphs() {
            let _ = writeln!(s, "{}", p.text);
        }
    }
    for st in doc.stories() {
        let _ = writeln!(s, "== {:?}", st.kind);
        for p in st.doc.paragraphs() {
            let _ = writeln!(s, "{}", p.text);
        }
    }
    s
}

fn one(path: &Path, out: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let start = Instant::now();
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return format!("{name}\tunreadable: {e}"),
    };
    let import = match docs_engine::wpd::to_docx(&bytes) {
        Ok(i) => i,
        Err(e) => return format!("{name}\trefused\t{e:#}"),
    };
    let read = start.elapsed().as_millis();
    let _ = std::fs::write(out.join(format!("{name}.docx")), &import.docx);
    match docs_engine::Document::open(path) {
        Ok(doc) => {
            let _ = std::fs::write(out.join(format!("{name}.txt")), text(&doc));
            format!(
                "{name}\tok\t{read} ms\tparas {}\tleft out {:?}\tunsupported {:?}",
                doc.paragraphs().len(),
                import.notes,
                doc.unsupported_content()
            )
        }
        Err(e) => format!("{name}\tFAILED\t{e:#}"),
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--out") && args.len() > 2 {
        let out = PathBuf::from(&args[1]);
        std::fs::create_dir_all(&out)?;
        let next = std::sync::atomic::AtomicUsize::new(2);
        std::thread::scope(|s| {
            for _ in 0..6 {
                s.spawn(|| {
                    while let Some(a) =
                        args.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                    {
                        let path = Path::new(a);
                        let line = std::panic::catch_unwind(|| one(path, &out))
                            .unwrap_or_else(|_| format!("{a}\tPANIC"));
                        println!("{line}");
                    }
                });
            }
        });
        return Ok(());
    }
    let path = args.first().map(Path::new).unwrap_or(Path::new(""));
    let doc = docs_engine::Document::open(path)?;
    println!("{}", text(&doc));
    println!("{:?}", doc.page);
    Ok(())
}
