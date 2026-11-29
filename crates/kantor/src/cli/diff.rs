//! `kantor diff OLD NEW`: what changed between two versions of a document.

use std::ffi::OsString;
use std::path::PathBuf;

const USAGE: &str = "\
kantor diff: what changed between two versions of a document

USAGE:
  kantor diff OLD NEW [--json] [--out FILE]

  OLD, NEW     two .docx, two .xlsx or two .pptx files
  --json       print the changes as JSON
  --out FILE   also write a comparison file (Docs: NEW with the differences
               as tracked changes; Sheets: NEW with changed cells coloured
               and a Changes sheet; Slides: NEW with a summary slide and
               changed, added and removed slides labelled)

Exit status: 0 no differences, 1 differences, 2 trouble (like diff(1)).";

pub fn main(args: &[OsString]) -> i32 {
    let mut json = false;
    let mut out: Option<PathBuf> = None;
    let mut files: Vec<PathBuf> = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return 0;
            }
            Some("--json") => json = true,
            Some("--out") => match it.next() {
                Some(f) => out = Some(f.into()),
                None => {
                    eprintln!("kantor diff: --out needs a file\n\n{USAGE}");
                    return 2;
                }
            },
            Some(s) if s.starts_with("--") => {
                eprintln!("kantor diff: unknown option {s}\n\n{USAGE}");
                return 2;
            }
            _ => files.push(a.into()),
        }
    }
    let [old, new] = files.as_slice() else {
        eprintln!("kantor diff: give two files\n\n{USAGE}");
        return 2;
    };
    let cmp = match crate::compare::compare_files(old, new) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("kantor diff: {e:#}");
            return 2;
        }
    };
    let identical = cmp.identical;
    if json {
        match serde_json::to_string_pretty(&serde_json::json!({
            "identical": identical,
            "summary": cmp.summary,
            "changes": cmp.json,
        })) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                eprintln!("kantor diff: {e}");
                return 2;
            }
        }
    } else {
        println!("{}", cmp.summary);
    }
    if let Some(out) = out
        && let Err(e) = cmp.write(&out)
    {
        eprintln!("kantor diff: writing {}: {e:#}", out.display());
        return 2;
    }
    if identical { 0 } else { 1 }
}
