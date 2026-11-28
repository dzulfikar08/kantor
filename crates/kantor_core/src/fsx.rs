//! Writing documents where the App Sandbox may allow only the file itself.
//!
//! Kantor saves through a temporary file next to the document and a
//! rename, so a failed save never leaves half a file. Inside the sandbox
//! ([`crate::SANDBOXED`]) a file the user picked may be writable while its
//! folder isn't, so the temporary file can't be made: then the document is
//! overwritten in place instead ([`no_folder_access`], [`write_in_place`]).
//! Elsewhere nothing changes.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Whether `err` (creating a file next to the document) means the sandbox
/// allows only the document itself.
pub fn no_folder_access(err: &io::Error) -> bool {
    crate::SANDBOXED && err.kind() == io::ErrorKind::PermissionDenied
}

/// Overwrite (or create) `path` with `bytes` and flush it to disk.
pub fn write_in_place(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Write `bytes` to `path` through `<path>.kantor-tmp` and a rename (in
/// place when the sandbox allows only `path`, see the module docs).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".kantor-tmp");
    let tmp = PathBuf::from(tmp);
    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return if no_folder_access(&e) {
            write_in_place(path, bytes)
        } else {
            Err(e)
        };
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// What went wrong writing a file, without the temporary file's name: the
/// `tempfile` crate adds ` at path "/dir/.tmpXXXX"` to its errors, a name
/// the user never chose ("Permission denied (os error 13)").
pub fn reason(err: &io::Error) -> String {
    let text = err.to_string();
    match text.rfind(" at path \"") {
        Some(i) => text[..i].to_owned(),
        None => text,
    }
}

/// A failed save of `path` through a temporary file, told about `path`
/// (the file the user saves) rather than the temporary file.
pub fn save_error(path: &Path, err: &io::Error) -> anyhow::Error {
    anyhow::anyhow!("Can't write {}: {}", path.display(), reason(err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_save_names_the_document_not_the_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        // A folder that isn't there: making the temporary file fails.
        let missing = dir.path().join("gone");
        let err = tempfile::NamedTempFile::new_in(&missing).unwrap_err();
        assert!(err.to_string().contains(" at path "), "{err}");
        let doc = missing.join("Report.docx");
        let text = save_error(&doc, &err).to_string();
        assert!(text.contains("Report.docx"), "{text}");
        // The test's own folder is a `.tmpXXXX` too: look past the document.
        let after = text.split("Report.docx").nth(1).unwrap_or_default();
        assert!(!after.contains(" at path "), "{text}");
        assert_eq!(reason(&io::Error::other("disk full")), "disk full");
    }

    #[test]
    fn writes_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.json");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        write_in_place(&p, b"3").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"3");
    }

    #[test]
    fn falls_back_only_in_the_sandbox() {
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(no_folder_access(&denied), crate::SANDBOXED);
        assert!(!no_folder_access(&io::Error::from(io::ErrorKind::NotFound)));
    }
}
