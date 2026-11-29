//! What's New: the release notes built into the app (`kantor_core::releases`,
//! from `releases/releases.json`), shown in Home's place: newest release
//! first, each grouped by app, breaking → new → fixed, in the UI language.
//!
//! Opened from the palette or by clicking the version in the status bar,
//! which has a dot while the newest release hasn't been opened. The first
//! launch after an update opens it once (not a fresh install's first run).

use gpui_kit::assets::IconName;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_core::releases::{self, NoteApp, NoteType, OnLaunch, Release};
use kantor_ui::components::{IconButtonExt as _, dot, icon_button};
use kantor_ui::i18n::{self, Lang, tr};
use kantor_ui::metrics::*;
use kantor_ui::{Tokens, tokens};

use super::Workspace;

/// Widest the notes column grows; long lines are hard to read.
const COLUMN_WIDTH: Pixels = px(760.);

#[derive(Default)]
pub(super) struct WhatsNew {
    /// The page is showing (in Home's place: no tab is active).
    pub open: bool,
    /// The tab to go back to when the page is closed.
    back_to: Option<usize>,
    /// The newest release hasn't been opened: a dot on the version label.
    pub unread: bool,
    scroll: ScrollHandle,
}

impl Workspace {
    /// At launch: record the newest release on a fresh install, open the
    /// page after an update (unless Kantor was started to open documents;
    /// then the next plain launch opens it). `had_state`: a saved session
    /// existed before this run, so Kantor isn't freshly installed.
    pub(super) fn init_whats_new(
        &mut self,
        had_state: bool,
        for_documents: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let latest = releases::latest();
        let seen = releases::load_seen();
        self.whats_new.unread = releases::is_unread(latest, seen.as_deref());
        match releases::on_launch(latest, seen.as_deref(), had_state) {
            OnLaunch::FirstRun => {
                if let Some(latest) = latest {
                    releases::save_seen(latest);
                }
                self.whats_new.unread = false;
            }
            OnLaunch::Updated if !for_documents => {
                cx.defer_in(window, |ws, window, cx| ws.open_whats_new(window, cx));
            }
            OnLaunch::Updated | OnLaunch::Current => {}
        }
    }

    pub(super) fn open_whats_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let back_to = if self.whats_new.open {
            self.whats_new.back_to
        } else {
            self.active
        };
        self.activate(None, window, cx);
        self.whats_new.open = true;
        self.whats_new.back_to = back_to;
        self.whats_new.scroll.set_offset(point(px(0.), px(0.)));
        if self.whats_new.unread {
            self.whats_new.unread = false;
            if let Some(latest) = releases::latest() {
                releases::save_seen(latest);
            }
        }
        cx.notify();
    }

    /// Back to the tab that was showing (or Home).
    pub(super) fn close_whats_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.whats_new.open {
            let back_to = self.whats_new.back_to.take();
            self.activate(back_to, window, cx);
        }
    }

    pub(super) fn render_whats_new(&mut self, cx: &mut Context<Self>) -> Div {
        let t = tokens(cx);
        let lang = i18n::lang();
        let entity = cx.entity().downgrade();
        let header =
            h_flex()
                .w_full()
                .gap(SPACE_5)
                .child(
                    div()
                        .flex_none()
                        .size(px(36.))
                        .rounded(RADIUS_LG)
                        .bg(t.accent_soft)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            gpui_kit::component::Icon::new(IconName::Megaphone)
                                .with_size(ICON_LG)
                                .text_color(t.accent),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(FONT_DISPLAY)
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.fg)
                                .child(tr("What's New", "Yang Baru")),
                        )
                        .child(div().text_size(FONT_BODY).text_color(t.fg_muted).child(
                            i18n::fill(
                                tr(
                                    "What changed in each release of Kantor. This is version {}.",
                                    "Perubahan di setiap rilis Kantor. Versi Anda: {}.",
                                ),
                                &[&env!("CARGO_PKG_VERSION")],
                            ),
                        )),
                )
                .child(
                    icon_button("whats-new-close", IconName::X, false, cx)
                        .tip(tr("Close", "Tutup"), Some("Escape"))
                        .on_click(move |_, window, cx| {
                            let _ = entity.update(cx, |ws, cx| ws.close_whats_new(window, cx));
                        }),
                );

        let all = releases::all();
        let cards: Vec<Div> = all
            .iter()
            .enumerate()
            .map(|(ix, release)| release_card(release, ix == 0, lang, &t))
            .collect();

        // The header stays put (its close button too); the releases scroll.
        let column = || v_flex().w_full().max_w(COLUMN_WIDTH).px(SPACE_9);
        v_flex()
            .size_full()
            .bg(t.bg)
            .child(
                h_flex()
                    .flex_none()
                    .w_full()
                    .justify_center()
                    .border_b_1()
                    .border_color(t.border)
                    .child(column().py(SPACE_8).child(header)),
            )
            .child(
                div()
                    .id("whats-new")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.whats_new.scroll)
                    .child(
                        h_flex().w_full().justify_center().child(
                            column()
                                .pt(SPACE_8)
                                .pb(SPACE_10)
                                .gap(SPACE_8)
                                .children(cards),
                        ),
                    ),
            )
    }
}

fn app_color(app: NoteApp, t: &Tokens) -> Hsla {
    match app {
        NoteApp::Kantor => t.fg_muted,
        NoteApp::Docs => t.docs,
        NoteApp::Sheets => t.sheets,
        NoteApp::Slides => t.slides,
        NoteApp::Pdf => t.danger,
        NoteApp::Notes => t.info,
        NoteApp::Paparan => t.warning,
    }
}

/// The type badge's text and colour.
fn type_badge(kind: NoteType, t: &Tokens) -> (&'static str, Hsla) {
    match kind {
        NoteType::Breaking => (tr("Breaking", "Perubahan Besar"), t.danger),
        NoteType::Feat => (tr("New", "Baru"), t.success),
        NoteType::Fix => (tr("Fixed", "Diperbaiki"), t.fg_muted),
    }
}

/// `2026-11-29` as "29 November 2026" / "29 November 2026" (Indonesian
/// month names differ for most months).
pub(super) fn long_date(date: &str, lang: Lang) -> String {
    const EN: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const ID: [&str; 12] = [
        "Januari",
        "Februari",
        "Maret",
        "April",
        "Mei",
        "Juni",
        "Juli",
        "Agustus",
        "September",
        "Oktober",
        "November",
        "Desember",
    ];
    let mut parts = date.splitn(3, '-');
    let (Some(y), Some(m), Some(d)) = (parts.next(), parts.next(), parts.next()) else {
        return date.to_owned();
    };
    let (Ok(m), Ok(d)) = (m.parse::<usize>(), d.parse::<u32>()) else {
        return date.to_owned();
    };
    let Some(month) = m.checked_sub(1).and_then(|i| {
        let names = if lang == Lang::Id { &ID } else { &EN };
        names.get(i)
    }) else {
        return date.to_owned();
    };
    format!("{d} {month} {y}")
}

fn release_card(release: &Release, newest: bool, lang: Lang, t: &Tokens) -> Div {
    let indonesian = lang == Lang::Id;
    let groups = releases::grouped(release);
    let head = h_flex()
        .w_full()
        .items_baseline()
        .gap(SPACE_4)
        .child(
            div()
                .text_size(FONT_TITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.fg)
                .child(format!("Kantor {}", release.version)),
        )
        .when(newest, |d| {
            d.child(
                div()
                    .px(SPACE_3)
                    .rounded(RADIUS_SM)
                    .bg(t.accent_soft)
                    .text_size(FONT_CAPTION)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.accent)
                    .child(tr("Latest", "Terbaru")),
            )
        })
        .child(div().flex_1())
        .child(
            div()
                .text_size(FONT_SMALL)
                .text_color(t.fg_muted)
                .child(long_date(&release.date, lang)),
        );

    let body = groups.into_iter().map(|group| {
        let notes = group.notes.into_iter().map(|note| {
            let (label, color) = type_badge(note.kind, t);
            h_flex()
                .w_full()
                .items_start()
                .gap(SPACE_5)
                .child(
                    h_flex().flex_none().w(px(108.)).child(
                        div()
                            .flex_none()
                            .px(SPACE_3)
                            .py(px(1.))
                            .rounded(RADIUS_SM)
                            .border_1()
                            .border_color(color.opacity(0.45))
                            .text_size(FONT_CAPTION)
                            .text_color(color)
                            .child(label),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(FONT_BODY)
                        .line_height(px(19.))
                        .text_color(t.fg)
                        .child(note.text(indonesian).to_owned()),
                )
        });
        v_flex()
            .w_full()
            .gap(SPACE_4)
            .pt(SPACE_6)
            .border_t_1()
            .border_color(t.border)
            .child(
                h_flex()
                    .gap(SPACE_3)
                    .child(dot(app_color(group.app, t)))
                    .child(
                        div()
                            .text_size(FONT_EMPHASIS)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg)
                            .child(group.app.label()),
                    ),
            )
            .children(notes)
    });

    v_flex()
        .w_full()
        .p(SPACE_8)
        .gap(SPACE_6)
        .rounded(RADIUS_XL)
        .bg(t.surface)
        .border_1()
        .border_color(if newest { t.border_strong } else { t.border })
        .child(head)
        .children(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn long_dates() {
        assert_eq!(long_date("2026-11-29", Lang::En), "29 November 2026");
        assert_eq!(long_date("2026-08-07", Lang::Id), "7 Agustus 2026");
        assert_eq!(long_date("2026-05-01", Lang::En), "1 May 2026");
        assert_eq!(long_date("nonsense", Lang::En), "nonsense");
        assert_eq!(long_date("2026-13-01", Lang::Id), "2026-13-01");
    }
}
