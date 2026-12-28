//! Pictures this crate reads, as PNG beside them:
//! `cargo run -p kantor_metafile --example to_png -- FILE...`
fn main() {
    for f in std::env::args().skip(1) {
        let done = std::fs::read(&f)
            .ok()
            .and_then(|b| kantor_metafile::to_png(&b, 1200))
            .is_some_and(|png| std::fs::write(format!("{f}.png"), png).is_ok());
        println!("{f}\t{}", if done { "ok" } else { "not drawn" });
    }
}
