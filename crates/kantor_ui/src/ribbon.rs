//! Whether Docs, Sheets and Slides show their own toolbars, or the app shell
//! shows a ribbon for the focused document instead (see `workspace::ribbon`
//! in the app).

use gpui_kit::{App, Global};

pub use kantor_core::session::RibbonMode;

struct Shown(RibbonMode);
impl Global for Shown {}

/// Tell the document views what the shell shows.
pub fn set_mode(mode: RibbonMode, cx: &mut App) {
    cx.set_global(Shown(mode));
    cx.refresh_windows();
}

/// The document shows its own toolbar: the compact layout, or a view that
/// isn't in the app shell.
pub fn own_toolbar(cx: &App) -> bool {
    cx.try_global::<Shown>()
        .is_none_or(|s| s.0 == RibbonMode::Compact)
}
