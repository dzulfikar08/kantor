//! What an opened file is, compared with the history (ADR 0009 §4).

use anyhow::Result;

use crate::id;
use crate::stamp::{self, Stamp};
use crate::store::{Manifest, Store, Version};

/// What a file is to the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recognition {
    /// Not a document with a history here.
    Unknown,
    /// A version in the history, and the newest one.
    Current {
        manifest: Manifest,
        version: Version,
    },
    /// A version in the history, but a newer one exists.
    Older {
        manifest: Manifest,
        version: Version,
        newest: Version,
    },
    /// Saved by Kantor somewhere else (another computer, a colleague) from a
    /// version in the history (`base`; `None`: from one that isn't).
    NewerCopy {
        manifest: Manifest,
        base: Option<Version>,
        stamp: Stamp,
    },
    /// Changed by another program (Word, Excel…) after Kantor saved
    /// `since`: the stamp is the same but the bytes differ.
    EditedElsewhere {
        manifest: Manifest,
        since: Version,
        stamp: Stamp,
    },
}

impl Recognition {
    /// The history this file belongs to.
    pub fn manifest(&self) -> Option<&Manifest> {
        match self {
            Recognition::Unknown => None,
            Recognition::Current { manifest, .. }
            | Recognition::Older { manifest, .. }
            | Recognition::NewerCopy { manifest, .. }
            | Recognition::EditedElsewhere { manifest, .. } => Some(manifest),
        }
    }

    /// Whether the user should be told (a bar on the document).
    pub fn worth_telling(&self) -> bool {
        matches!(
            self,
            Recognition::Older { .. }
                | Recognition::NewerCopy { .. }
                | Recognition::EditedElsewhere { .. }
        )
    }
}

/// Recognise a file's bytes (as on disk; an encrypted file is recognised
/// only by its hash).
pub fn recognize(store: &Store, bytes: &[u8]) -> Result<Recognition> {
    let sha = id::sha256(bytes);
    let stamp = stamp::read(bytes);
    // The bytes themselves, in the file's own history first.
    let found = match &stamp {
        Some(s) => store.manifest(&s.lineage)?.and_then(|m| {
            m.versions
                .iter()
                .find(|v| v.sha256 == sha)
                .cloned()
                .map(|v| (m, v))
        }),
        None => None,
    };
    let found = match found {
        Some(f) => Some(f),
        None => store.find_sha(&sha)?,
    };
    if let Some((manifest, version)) = found {
        let newest = manifest
            .newest()
            .cloned()
            .unwrap_or_else(|| version.clone());
        return Ok(if newest.id == version.id || newest.time <= version.time {
            Recognition::Current { manifest, version }
        } else {
            Recognition::Older {
                manifest,
                version,
                newest,
            }
        });
    }
    let Some(stamp) = stamp else {
        return Ok(Recognition::Unknown);
    };
    let Some(manifest) = store.manifest(&stamp.lineage)? else {
        return Ok(Recognition::Unknown);
    };
    if let Some(head) = stamp.head()
        && let Some(since) = manifest.version(&head.version).cloned()
    {
        return Ok(Recognition::EditedElsewhere {
            manifest,
            since,
            stamp,
        });
    }
    let base = stamp
        .chain
        .iter()
        .rev()
        .find_map(|l| manifest.version(&l.version).cloned());
    Ok(Recognition::NewerCopy {
        manifest,
        base,
        stamp,
    })
}
