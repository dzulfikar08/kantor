//! Lays documents out and writes them as PDF, several at once:
//! `cargo run -p docs_pdf --example to_pdf -- OUT_DIR FILE...`
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&out)?;
    let files: Vec<String> = args.collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                let mut engine = docs_layout::Engine::new();
                while let Some(f) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let path = Path::new(f);
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let start = std::time::Instant::now();
                    let done = docs_engine::Document::open(path)
                        .and_then(|doc| docs_pdf::export(&doc, &mut engine))
                        .and_then(|pdf| Ok(std::fs::write(out.join(format!("{name}.pdf")), pdf)?));
                    println!("{name}\t{:?}\t{done:?}", start.elapsed());
                }
            });
        }
    });
    Ok(())
}
