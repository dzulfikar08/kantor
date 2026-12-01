//! Recordings: a transcript names the audio or video it was made from,
//! and its timestamps open it at their time in a player that can start
//! there (VLC, mpv, IINA), else in the system's player. Kantor doesn't
//! play recordings itself (ADR 0021).

use std::path::PathBuf;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use kantor_ui::i18n::{fill, tr};
use qual_engine::{Id, Quote};

use crate::QualView;

impl QualView {
    /// Where a transcript's recording is, when it is there.
    pub(crate) fn media_path(&self, source: Id) -> Option<PathBuf> {
        let src = self.project.source(source)?;
        let file = match &self.path {
            Some(p) => qual_engine::time::media_file(p, src)?,
            None => PathBuf::from(src.media.as_deref()?),
        };
        file.exists().then_some(file)
    }

    /// Open a transcript's recording at `seconds`.
    pub(crate) fn play_at(&mut self, source: Id, seconds: u32, cx: &mut Context<Self>) {
        let Some(file) = self.media_path(source) else {
            self.status = tr(
                "The recording isn’t where it was: link it again from the transcript’s menu",
                "Rekaman tidak ada di tempatnya: tautkan lagi dari menu transkrip",
            )
            .into();
            cx.notify();
            return;
        };
        let at = qual_engine::time::format(seconds);
        for p in qual_engine::time::player_commands(&file, seconds) {
            if std::process::Command::new(&p.program)
                .args(&p.args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .is_ok()
            {
                self.status = fill(
                    tr("Playing from {} in {}", "Diputar dari {} di {}"),
                    &[&at, &p.name],
                )
                .into();
                cx.notify();
                return;
            }
        }
        // No player that starts at a time: the system's, from the start.
        cx.open_with_system(&file);
        self.status = fill(
            tr(
                "Opened the recording from its start: go to {} (VLC or mpv opens it there)",
                "Rekaman dibuka dari awal: lompat ke {} (VLC atau mpv membukanya di sana)",
            ),
            &[&at],
        )
        .into();
        cx.notify();
    }

    /// Play from a quote's time, when its transcript has a recording.
    pub(crate) fn play_button(&self, q: &Quote, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = q.time?;
        self.project.source(q.source)?.media.as_ref()?;
        let source = q.source;
        Some(
            Button::new("qual-play")
                .icon(Lucide::Play)
                .label(fill(
                    tr("Play from {}", "Putar dari {}"),
                    &[&qual_engine::time::format(t)],
                ))
                .xsmall()
                .ghost()
                .on_click(cx.listener(move |this, _, _, cx| this.play_at(source, t, cx)))
                .into_any_element(),
        )
    }

    /// Name the recording a transcript was made from.
    pub(crate) fn link_recording(
        &mut self,
        source: Id,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Link a recording", "Tautkan rekaman").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this
                    .edit(cx, |p| p.set_media(source, Some(&path)))
                    .is_some()
                {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    this.status = fill(
                        tr(
                            "{} linked: click a timestamp to play from there",
                            "{} ditautkan: klik penanda waktu untuk memutar dari sana",
                        ),
                        &[&name],
                    )
                    .into();
                }
                cx.notify();
            });
        })
        .detach();
    }
}
