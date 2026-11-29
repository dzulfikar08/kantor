//! A hook around document saves, for the version history (ADR 0010).
//!
//! Docs, Sheets and Slides build the whole package in memory before writing
//! it. They call [`before_write`] with those bytes (before any encryption)
//! and [`after_write`] once the file is in place. The app installs a hook
//! ([`install`]) that stamps the document's lineage IDs into the package and
//! records the saved version; without one (tests, the command line) both
//! calls do nothing, so saves stay byte-identical.

use std::path::Path;
use std::sync::OnceLock;

/// What the app does around a save.
pub trait SaveHook: Send + Sync {
    /// The package about to be written to `path`, unencrypted; returns the
    /// bytes to write instead. Must not fail: on any problem it returns
    /// `bytes` unchanged.
    fn before_write(&self, path: &Path, bytes: Vec<u8>) -> Vec<u8>;
    /// `path` was written (possibly encrypted).
    fn after_write(&self, path: &Path);
}

static HOOK: OnceLock<Box<dyn SaveHook>> = OnceLock::new();

/// Install the process's hook (once; later calls are ignored).
pub fn install(hook: Box<dyn SaveHook>) {
    let _ = HOOK.set(hook);
}

/// Whether a hook is installed.
pub fn installed() -> bool {
    HOOK.get().is_some()
}

/// See [`SaveHook::before_write`]; `bytes` unchanged without a hook.
pub fn before_write(path: &Path, bytes: Vec<u8>) -> Vec<u8> {
    match HOOK.get() {
        Some(h) => h.before_write(path, bytes),
        None => bytes,
    }
}

/// See [`SaveHook::after_write`]; nothing without a hook.
pub fn after_write(path: &Path) {
    if let Some(h) = HOOK.get() {
        h.after_write(path);
    }
}

thread_local! {
    static DERIVED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with saves on this thread marked as derived files (mail merge
/// outputs, comparison files): new documents made from another one, not
/// versions of it. The hook gives each a history of its own and keeps no
/// version of it.
pub fn derived<T>(f: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            DERIVED.with(|d| d.set(self.0));
        }
    }
    let _reset = Reset(DERIVED.with(|d| d.replace(true)));
    f()
}

/// Whether saves on this thread are derived files (see [`derived`]).
pub fn is_derived() -> bool {
    DERIVED.with(|d| d.get())
}
