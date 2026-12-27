//! Publisher import: files that aren't Publisher's fail cleanly, and so do
//! damaged ones. The damage test needs real files, which aren't in the
//! repository: point `KANTOR_PUB_SAMPLES` at a folder of `.pub` files.

use std::io::{Cursor, Read as _};
use std::path::Path;

use slides_engine::Presentation;
use slides_engine::publisher::{convert, convert_streams, is_publisher, is_publisher_path};

#[test]
fn only_publisher_files_are_taken() {
    assert!(is_publisher_path(Path::new("Flyer.PUB")));
    assert!(!is_publisher_path(Path::new("id_rsa.pub.txt")));
    // An SSH key is a .pub too.
    let e = convert(b"ssh-ed25519 AAAAC3Nz user@host").err().unwrap();
    assert!(e.to_string().contains("not a Publisher document"));
    let ppt = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/ppt");
    for f in std::fs::read_dir(ppt).unwrap().flatten() {
        if f.path().extension().is_some_and(|e| e == "ppt") {
            assert!(!is_publisher(&std::fs::read(f.path()).unwrap()));
        }
    }
    assert!(convert_streams(&[], &[], &[], &[]).is_err());
    assert!(convert_streams(&[0xFF; 64], &[0xFF; 64], &[0xFF; 64], &[0xFF; 64]).is_err());
}

/// Every sample opens or says why not, whole or damaged; never a panic.
#[test]
fn damaged_files_fail_cleanly() {
    let Some(dir) = std::env::var_os("KANTOR_PUB_SAMPLES") else {
        return;
    };
    let mut files = 0;
    for f in std::fs::read_dir(dir).unwrap().flatten() {
        let path = f.path();
        if !is_publisher_path(&path) || f.metadata().unwrap().len() > 2_000_000 {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let mut cf = cfb::CompoundFile::open(Cursor::new(&bytes)).unwrap();
        let mut read = |n: &str| {
            let mut v = Vec::new();
            if let Ok(mut s) = cf.open_stream(n) {
                s.read_to_end(&mut v).unwrap();
            }
            v
        };
        let whole = [
            read("Contents"),
            read("Quill/QuillSub/CONTENTS"),
            read("Escher/EscherStm"),
            read("Escher/EscherDelayStm"),
        ];
        if whole[2].is_empty() {
            continue;
        }
        files += 1;
        let p = Presentation::open(&path).unwrap();
        assert!(!p.is_empty(), "{}", path.display());
        // A simple generator: the same damage every run.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n.max(1) as u64) as usize
        };
        for round in 0..60 {
            let mut s = whole.clone();
            let which = round % 3;
            let len = s[which].len();
            if len == 0 {
                continue;
            }
            if round % 5 == 0 {
                s[which].truncate(next(len));
            } else {
                for _ in 0..1 + next(30) {
                    let i = next(len);
                    s[which][i] = [0, 1, 0x7F, 0x80, 0xFF][next(5)];
                }
            }
            if let Ok(i) = convert_streams(&s[0], &s[1], &s[2], &s[3]) {
                Presentation::from_bytes(i.pptx).unwrap();
            }
        }
    }
    assert!(files > 0);
}
