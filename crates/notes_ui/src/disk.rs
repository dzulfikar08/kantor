//! An open note whose file changed outside Kantor (another editor, a sync
//! client, `git pull`). The vault's watcher ([`crate::vault`]) tells the
//! note's views: a note with no unsaved edits takes the new text quietly;
//! one with unsaved edits shows a bar, "Changed on disk", with Reload and
//! Keep Mine.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{t, tf};
use kantor_ui::{metrics::*, tokens};

use crate::NotesView;

/// What happened to the note's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DiskNews {
    /// Its bytes now (not yet taken: there are unsaved edits).
    Changed(Vec<u8>),
    Deleted,
}

impl NotesView {
    /// The note's file now holds `bytes` (a change made outside Kantor).
    pub(crate) fn changed_on_disk(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if self.broken || bytes == self.editor.to_bytes() {
            if self.disk_news.take().is_some() {
                cx.notify();
            }
            return;
        }
        if self.editor.is_dirty() {
            self.disk_news = Some(DiskNews::Changed(bytes));
            cx.notify();
            return;
        }
        self.take_disk_bytes(&bytes, cx);
    }

    /// The note's file was deleted outside Kantor: the note stays open
    /// (Save writes it again), with a bar saying so.
    pub(crate) fn deleted_on_disk(&mut self, cx: &mut Context<Self>) {
        self.disk_news = Some(DiskNews::Deleted);
        cx.notify();
    }

    fn take_disk_bytes(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        match self.editor.reload(bytes) {
            Ok(()) => {
                self.disk_news = None;
                self.disk_guard = None;
                self.marked = None;
                self.completion = None;
                self.status =
                    tf("{} changed on disk and was reloaded", &[&self.doc_name(cx)]).into();
                self.refresh_find(cx);
                cx.emit(crate::NotesEvent::Reread);
                cx.notify();
            }
            Err(e) => {
                self.status = tf("Can't open this note: {}", &[&e]).into();
                cx.notify();
            }
        }
    }

    /// Reload: the file's text replaces the unsaved edits (Undo brings
    /// them back).
    pub(crate) fn disk_reload(&mut self, cx: &mut Context<Self>) {
        match self.disk_news.take() {
            Some(DiskNews::Changed(bytes)) => self.take_disk_bytes(&bytes, cx),
            _ => cx.notify(),
        }
    }

    /// Keep Mine: the bar goes; the next Save writes this version over the
    /// file.
    pub(crate) fn disk_keep_mine(&mut self, cx: &mut Context<Self>) {
        self.disk_news = None;
        self.disk_guard = None;
        cx.notify();
    }

    pub(crate) fn render_disk_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let news = self.disk_news.as_ref()?;
        let tok = tokens(cx);
        let (title, detail) = match news {
            DiskNews::Changed(_) => (
                t("Changed on disk"),
                t("Another app changed this note while it has unsaved edits here."),
            ),
            DiskNews::Deleted => (
                t("Deleted on disk"),
                t("Another app deleted or moved this note. Save writes it again."),
            ),
        };
        let changed = matches!(news, DiskNews::Changed(_));
        Some(
            h_flex()
                .id("notes-disk-bar")
                .flex_none()
                .h(CONTROL_LG + SPACE_2)
                .gap(SPACE_4)
                .px(SPACE_4)
                .bg(tok.warning.opacity(0.14))
                .border_b_1()
                .border_color(tok.border)
                .text_size(FONT_SMALL)
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tok.fg)
                        .child(title),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(tok.fg_muted)
                        .child(detail),
                )
                .when(changed, |bar| {
                    bar.child(
                        Button::new("notes-disk-reload")
                            .label(t("Reload"))
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.disk_reload(cx))),
                    )
                })
                .child(
                    Button::new("notes-disk-keep")
                        .label(t("Keep mine"))
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _, _, cx| this.disk_keep_mine(cx))),
                )
                .into_any_element(),
        )
    }
}
