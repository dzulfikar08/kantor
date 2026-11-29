//! Version history for Kantor documents (ADR 0009, `docs/decisions`).
//!
//! * [`stamp`]: the lineage ID and short version chain Kantor writes into
//!   every `.docx` / `.xlsx` / `.pptx` it saves (custom document properties
//!   plus a custom XML part), so a copy that comes back by email or WhatsApp
//!   is recognised.
//! * [`store`]: the local history, `<data dir>/history`: each version kept
//!   byte for byte as its still-compressed zip entries, deduplicated by hash
//!   ([`zipsplit`]), thinned and capped ([`retention`]).
//! * [`recognize`]: what an opened file is, compared with the history
//!   (current, older, a newer copy, edited outside Kantor).
//! * [`import`]: turning a folder of copies (`FINAL`, `revisi (1)`…) into
//!   one history.
//! * [`hook`]: the [`kantor_core::save_hook`] the app installs.

pub mod hook;
pub mod id;
pub mod import;
pub mod recognize;
pub mod retention;
pub mod stamp;
pub mod store;
pub mod zipsplit;

pub use recognize::{Recognition, recognize};
pub use stamp::Stamp;
pub use store::{Kind, Manifest, NewVersion, Store, Version};

/// File extensions whose saves are stamped and kept (OOXML packages).
pub fn is_ooxml_path(path: &std::path::Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some(
            "docx"
                | "docm"
                | "dotx"
                | "dotm"
                | "xlsx"
                | "xlsm"
                | "xltx"
                | "xltm"
                | "pptx"
                | "pptm"
                | "potx"
                | "potm"
        )
    )
}

/// Template extensions (.dotx, .xltx, .potx and their macro forms).
pub fn is_template_path(path: &std::path::Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some("dotx" | "dotm" | "xltx" | "xltm" | "potx" | "potm")
    )
}

#[cfg(test)]
mod tests;
