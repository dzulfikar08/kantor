//! Changes made to a vault's folder outside Kantor.
//!
//! The UI watches the folder (the `notify` crate) and, after a quiet
//! moment, hands the paths it heard about to [`read_touched`], which reads
//! what is on disk now under each one. [`Vault::apply_disk`] compares that
//! with the index and says what changed. Working from the disk's state
//! rather than from the events makes it the same on every platform (Linux
//! reports a rename as two paths, macOS as one or the other, Windows as
//! remove + create), and Kantor's own saves need no special case: the
//! index already holds the text a save wrote, so nothing differs.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::buffer::Buffer;
use crate::vault::{MAX_NOTE_BYTES, Vault, rel_path};

/// What is on disk under a path the watcher reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Touched {
    /// A note's file: its text and byte-order mark, or `None` when it's
    /// gone (or no longer readable as a note).
    Note {
        rel: String,
        now: Option<(String, bool)>,
    },
    /// A path that isn't there any more and isn't a note's name: maybe a
    /// folder, whose notes went with it.
    Gone { rel: String },
}

/// One change to the index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiskChange {
    Created {
        rel: String,
    },
    Changed {
        rel: String,
        text: String,
        bom: bool,
    },
    Deleted {
        rel: String,
    },
    /// Moved with its text unchanged.
    Renamed {
        from: String,
        to: String,
    },
}

/// Whether a vault ignores `rel`: a path inside a hidden or dependency
/// folder. (Kantor's own `*.kantor-tmp` save files aren't notes by their
/// extension, so they're left out anyway.)
pub fn ignored(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    parts[..parts.len().saturating_sub(1)]
        .iter()
        .any(|d| crate::vault::skipped_dir(d))
}

/// Read what is on disk now under each of `paths` (inside `root`): a
/// note's text, a new folder's notes, or that something went away.
pub fn read_touched(root: &Path, paths: &[PathBuf]) -> Vec<Touched> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |t: Touched, out: &mut Vec<Touched>| {
        let key = match &t {
            Touched::Note { rel, .. } | Touched::Gone { rel } => rel.clone(),
        };
        if seen.insert(key) {
            out.push(t);
        }
    };
    for p in paths {
        let Some(rel) = rel_path(root, p) else {
            continue;
        };
        if ignored(&rel) {
            continue;
        }
        match std::fs::metadata(p) {
            Ok(m) if m.is_dir() => {
                if rel
                    .rsplit('/')
                    .next()
                    .is_some_and(crate::vault::skipped_dir)
                {
                    continue;
                }
                for (rel, text, bom) in crate::vault::read_notes(root, p) {
                    push(
                        Touched::Note {
                            rel,
                            now: Some((text, bom)),
                        },
                        &mut out,
                    );
                }
            }
            Ok(m) => {
                if !crate::is_note_path(p) {
                    continue;
                }
                let now = (m.len() <= MAX_NOTE_BYTES)
                    .then(|| std::fs::read(p).ok())
                    .flatten()
                    .and_then(|b| Buffer::from_bytes(&b).ok())
                    .map(|b| (b.text().to_owned(), b.has_bom()));
                push(Touched::Note { rel, now }, &mut out);
            }
            Err(_) if crate::is_note_path(p) => push(Touched::Note { rel, now: None }, &mut out),
            Err(_) => push(Touched::Gone { rel }, &mut out),
        }
    }
    out
}

impl Vault {
    /// Bring the index up to what [`read_touched`] found; returns what
    /// changed (nothing for a file whose text the index already has, such
    /// as one Kantor just saved).
    pub fn apply_disk(&mut self, touched: Vec<Touched>) -> Vec<DiskChange> {
        let mut gone: Vec<(String, String)> = Vec::new();
        let mut made: Vec<(String, String, bool)> = Vec::new();
        let mut changed: Vec<DiskChange> = Vec::new();
        for t in touched {
            match t {
                Touched::Note {
                    rel,
                    now: Some((text, bom)),
                } => match self.find(&rel) {
                    Some(i) if self.notes[i].text == text && self.notes[i].bom == bom => {}
                    Some(_) => changed.push(DiskChange::Changed { rel, text, bom }),
                    None => made.push((rel, text, bom)),
                },
                Touched::Note { rel, now: None } => {
                    if let Some(i) = self.find(&rel) {
                        gone.push((rel, self.notes[i].text.clone()));
                    }
                }
                Touched::Gone { rel } => {
                    let prefix = format!("{rel}/");
                    for n in &self.notes {
                        if n.rel.starts_with(&prefix) {
                            gone.push((n.rel.clone(), n.text.clone()));
                        }
                    }
                }
            }
        }
        gone.sort();
        gone.dedup();
        let mut out = Vec::new();
        // A note that went away and one that appeared with the same text:
        // a rename (or a move to another folder).
        for (from, text) in gone {
            match made.iter().position(|(_, t, _)| *t == text) {
                Some(k) => {
                    let (to, _, _) = made.remove(k);
                    self.move_note(&from, &to);
                    out.push(DiskChange::Renamed { from, to });
                }
                None => {
                    self.remove(&from);
                    out.push(DiskChange::Deleted { rel: from });
                }
            }
        }
        for (rel, text, bom) in made {
            self.upsert(&rel, &text, bom);
            out.push(DiskChange::Created { rel });
        }
        for c in changed {
            if let DiskChange::Changed { rel, text, bom } = &c {
                self.upsert(rel, text, *bom);
            }
            out.push(c);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, text: &str) -> PathBuf {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    }

    #[test]
    fn own_saves_change_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let p = write(dir.path(), "a.md", "one");
        let mut v = Vault::scan(dir.path());
        // Kantor saves: the index takes the text first, then the file.
        v.upsert("a.md", "two", false);
        std::fs::write(&p, "two").unwrap();
        let t = read_touched(dir.path(), &[p.clone(), p]);
        assert_eq!(t.len(), 1);
        assert!(v.apply_disk(t).is_empty());
    }

    #[test]
    fn created_changed_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(dir.path(), "a.md", "one [[b]]");
        let b = write(dir.path(), "b.md", "bee");
        let mut v = Vault::scan(dir.path());
        std::fs::write(&a, "one #tag").unwrap();
        std::fs::remove_file(&b).unwrap();
        let c = write(dir.path(), "sub/c.md", "sea");
        let other = write(dir.path(), "notes.txt", "x");
        let tmp = write(dir.path(), "a.md.kantor-tmp", "x");
        let ch = v.apply_disk(read_touched(dir.path(), &[a, b, c, other, tmp]));
        assert_eq!(
            ch,
            [
                DiskChange::Deleted { rel: "b.md".into() },
                DiskChange::Created {
                    rel: "sub/c.md".into()
                },
                DiskChange::Changed {
                    rel: "a.md".into(),
                    text: "one #tag".into(),
                    bom: false
                },
            ]
        );
        let rels: Vec<&str> = v.notes.iter().map(|n| n.rel.as_str()).collect();
        assert_eq!(rels, ["a.md", "sub/c.md"]);
        assert_eq!(v.notes[0].tags[0].name, "tag");
    }

    #[test]
    fn renames_and_folder_moves() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(dir.path(), "a.md", "alpha");
        write(dir.path(), "old/x.md", "ex");
        write(dir.path(), "old/y.md", "why");
        let mut v = Vault::scan(dir.path());
        let a2 = dir.path().join("A2.md");
        std::fs::rename(&a, &a2).unwrap();
        std::fs::rename(dir.path().join("old"), dir.path().join("new")).unwrap();
        let ch = v.apply_disk(read_touched(
            dir.path(),
            &[a, a2, dir.path().join("old"), dir.path().join("new")],
        ));
        assert_eq!(
            ch,
            [
                DiskChange::Renamed {
                    from: "a.md".into(),
                    to: "A2.md".into()
                },
                DiskChange::Renamed {
                    from: "old/x.md".into(),
                    to: "new/x.md".into()
                },
                DiskChange::Renamed {
                    from: "old/y.md".into(),
                    to: "new/y.md".into()
                },
            ]
        );
        let rels: Vec<&str> = v.notes.iter().map(|n| n.rel.as_str()).collect();
        assert_eq!(rels, ["A2.md", "new/x.md", "new/y.md"]);
    }

    #[test]
    fn hidden_folders_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let p = write(dir.path(), ".obsidian/x.md", "x");
        let q = write(dir.path(), "node_modules/y.md", "y");
        assert!(read_touched(dir.path(), &[p, q]).is_empty());
        assert!(ignored(".git/a.md"));
        assert!(!ignored("a/b.md"));
    }
}
