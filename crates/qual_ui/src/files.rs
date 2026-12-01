//! Files: saving the project, importing transcripts and questionnaire
//! answers, merging another coder's copy, and the exports (the Bab 4
//! report, the workbook, REFI-QDA).

use std::path::{Path, PathBuf};

use gpui_kit::*;
use kantor_ui::i18n::{fill, tr};
use qual_engine::Id;

use crate::{QualHooks, QualView, Tab};

/// A code suggestion as the chat panel lists it for review.
#[derive(Clone, Debug, PartialEq)]
pub struct SuggestionRow {
    pub id: Id,
    pub transcript: String,
    pub text: String,
    pub code: String,
    pub reason: String,
    /// The code's colour when the code exists.
    pub color: Option<String>,
}

impl QualView {
    fn dir(&self) -> PathBuf {
        self.path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(kantor_core::dirs::user_home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn write_to(&mut self, path: &Path) -> anyhow::Result<()> {
        qual_engine::save(&self.project, path)?;
        self.saved_state = self.state;
        Ok(())
    }

    fn after_save(
        &mut self,
        result: anyhow::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if result.is_ok() {
            self.disk_guard = None;
        }
        self.status = match result {
            Ok(()) => fill(tr("Saved {}", "{} disimpan"), &[&self.doc_name(cx)]).into(),
            Err(e) => fill(
                tr("Save failed: {}", "Gagal menyimpan: {}"),
                &[&format!("{e:#}")],
            )
            .into(),
        };
        let title = self.title(cx);
        window.set_window_title(&title);
        cx.notify();
    }

    pub fn save_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.broken {
            self.status = tr(
                "This project couldn't be read, so it isn't saved over",
                "Proyek ini tidak bisa dibaca, jadi tidak ditimpa",
            )
            .into();
            cx.notify();
            return;
        }
        let Some(target) = self.path.clone() else {
            self.save_as_task(window, cx).detach();
            return;
        };
        if self.disk_guard.as_ref().is_some_and(|g| g.changed(&target)) {
            let view = cx.entity().downgrade();
            kantor_ui::disk_guard::confirm_overwrite(
                &self.doc_name(cx),
                window,
                cx,
                move |choice, window, cx| {
                    let _ = view.update(cx, |this, cx| match choice {
                        kantor_ui::disk_guard::Overwrite::Replace => {
                            this.disk_guard = None;
                            this.save_doc(window, cx);
                        }
                        kantor_ui::disk_guard::Overwrite::SaveAs => {
                            this.save_as_task(window, cx).detach()
                        }
                    });
                },
            );
            return;
        }
        let result = self.write_to(&target);
        self.after_save(result, window, cx);
    }

    pub fn save_doc_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_as_task(window, cx).detach();
    }

    pub fn save_for_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        if self.path.is_none() {
            return self.save_as_task(window, cx);
        }
        self.save_doc(window, cx);
        Task::ready(!self.is_dirty(cx))
    }

    fn save_as_task(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let dir = self.dir();
        let mut name = self.doc_name(cx);
        if !name.ends_with(qual_engine::EXTENSION) {
            name = format!(
                "{}.{}",
                Path::new(&name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Project"),
                qual_engine::EXTENSION
            );
        }
        let path = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = path.await else {
                return false;
            };
            if path.extension().is_none_or(|e| e != qual_engine::EXTENSION) {
                path.set_extension(qual_engine::EXTENSION);
            }
            this.update_in(cx, |this, window, cx| {
                let result = this.write_to(&path);
                if result.is_ok() {
                    this.path = Some(path);
                    this.broken = false;
                }
                this.after_save(result, window, cx);
                !this.is_dirty(cx)
            })
            .unwrap_or(false)
        })
    }

    pub fn autosave(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<anyhow::Result<()>> {
        let Some(path) = self.path.clone() else {
            return Task::ready(Err(anyhow::anyhow!("not saved yet")));
        };
        let result = self.write_to(&path);
        let ok = result.is_ok();
        self.after_save(result, window, cx);
        Task::ready(if ok {
            Ok(())
        } else {
            Err(anyhow::anyhow!("{}", self.status))
        })
    }

    /// Ask for files, then run `f` with them on the view.
    fn pick_files(
        &mut self,
        prompt: &'static str,
        multiple: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple,
            prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| f(this, paths, window, cx));
        })
        .detach();
    }

    /// Ask where to write an export named `name`, then run `f` with the path.
    pub(crate) fn pick_target(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let dir = self.dir();
        let ext = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_owned();
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = rx.await else {
                return;
            };
            if path.extension().is_none() && !ext.is_empty() {
                path.set_extension(&ext);
            }
            let _ = this.update_in(cx, |this, window, cx| f(this, path, window, cx));
        })
        .detach();
    }

    pub fn import_files(&mut self, speakers: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_files(
            tr(
                "Import transcripts, PDFs and pictures",
                "Impor transkrip, PDF, dan gambar",
            ),
            true,
            window,
            cx,
            move |this, paths, _, cx| {
                let mut errors = Vec::new();
                let mut added: Vec<Id> = Vec::new();
                this.edit(cx, |p| {
                    for path in &paths {
                        match p.import_file(path, speakers) {
                            Ok(id) => added.push(id),
                            Err(e) => errors.push(format!("{e:#}")),
                        }
                    }
                    if added.is_empty() {
                        anyhow::bail!("{}", errors.join("; "));
                    }
                    Ok(())
                });
                if let Some(&first) = added.first() {
                    this.select_source(first, cx);
                    this.status = fill(
                        tr("Imported {} transcripts", "{} transkrip diimpor"),
                        &[&added.len()],
                    )
                    .into();
                    let scanned: Vec<String> = added
                        .iter()
                        .filter_map(|&s| this.project.source(s))
                        .filter(|s| s.is_scanned())
                        .map(|s| s.name.clone())
                        .collect();
                    if !scanned.is_empty() {
                        this.status = format!(
                            "{} · {}",
                            this.status,
                            fill(
                                tr(
                                    "Scanned, no text: {} (code areas of the pages)",
                                    "Hasil pindai, tanpa teks: {} (beri kode pada area halaman)",
                                ),
                                &[&scanned.join(", ")],
                            )
                        )
                        .into();
                    }
                    if !errors.is_empty() {
                        this.status = format!("{} · {}", this.status, errors.join("; ")).into();
                    }
                }
                cx.notify();
            },
        );
    }

    pub fn import_survey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(read) = cx.try_global::<QualHooks>().map(|h| h.read_grid) else {
            self.status = tr(
                "Questionnaires can't be read here",
                "Kuesioner tidak dapat dibaca di sini",
            )
            .into();
            cx.notify();
            return;
        };
        let lang = crate::report_lang();
        self.pick_files(
            tr("Import questionnaire answers", "Impor jawaban kuesioner"),
            false,
            window,
            cx,
            move |this, paths, _, cx| {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                let grid = match read(&path) {
                    Ok(g) => g,
                    Err(e) => {
                        this.status = format!("{e:#}").into();
                        cx.notify();
                        return;
                    }
                };
                if let Some(added) = this.edit(cx, |p| p.import_survey(&grid, lang)) {
                    if let Some(&first) = added.first() {
                        this.select_source(first, cx);
                    }
                    this.status = fill(
                        tr(
                            "{} open-ended questions imported, a case per respondent",
                            "{} pertanyaan terbuka diimpor, satu kasus per responden",
                        ),
                        &[&added.len()],
                    )
                    .into();
                }
                cx.notify();
            },
        );
    }

    /// Merge a colleague's copy (.kqual or .qdpx).
    pub fn merge_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_files(
            tr("Merge a coder’s copy", "Gabungkan salinan pengode"),
            false,
            window,
            cx,
            move |this, paths, _, cx| {
                let Some(path) = paths.into_iter().next() else {
                    return;
                };
                let coder = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Coder 2")
                    .to_owned();
                let other = match qual_engine::load(&path, &coder) {
                    Ok(o) => o,
                    Err(e) => {
                        this.status = format!("{e:#}").into();
                        cx.notify();
                        return;
                    }
                };
                // Both copies coded under one name: the other copy's coder is
                // named after its file.
                let mut out = this.edit(cx, |p| {
                    let mut probe = p.clone();
                    probe.merge_from(&other, None).map(|_| ())?;
                    p.merge_from(&other, None)
                });
                if out.is_none() {
                    out = this.edit(cx, |p| p.merge_from(&other, Some(&coder)));
                }
                if let Some(m) = out {
                    this.status = fill(
                        tr(
                            "Merged {}’s coding: {} segments, {} new codes, {} new transcripts",
                            "Pengodean {} digabung: {} segmen, {} kode baru, {} transkrip baru",
                        ),
                        &[
                            &m.coder,
                            &m.segments_added,
                            &m.codes_added,
                            &m.sources_added,
                        ],
                    )
                    .into();
                    if this.project.coders.len() > 1 {
                        this.tab = Tab::Agreement;
                    }
                }
                cx.notify();
            },
        );
    }

    /// Read a transcript's file again (it was edited).
    pub(crate) fn reread_source(&mut self, id: Id, file: &Path, cx: &mut Context<Self>) {
        let read = match qual_engine::import::read_source(file) {
            Ok(x) => x,
            Err(e) => {
                self.status = format!("{e:#}").into();
                cx.notify();
                return;
            }
        };
        self.page_images.clear();
        if let Some(r) = self.edit(cx, |p| p.update_source_read(id, read)) {
            self.layout = None;
            self.status = fill(
                tr(
                    "Read again: {} segments kept, {} adjusted, {} removed with their text",
                    "Dibaca ulang: {} segmen tetap, {} disesuaikan, {} terhapus bersama teksnya",
                ),
                &[&r.kept, &r.changed, &r.lost.len()],
            )
            .into();
        }
        cx.notify();
    }

    fn base_name(&self, cx: &App) -> String {
        Path::new(&self.doc_name(cx))
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Analisis")
            .to_owned()
    }

    pub fn export_report(
        &mut self,
        lang: qual_engine::Lang,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(write) = cx.try_global::<QualHooks>().map(|h| h.write_docx) else {
            self.status = tr(
                "Reports can't be written here",
                "Laporan tidak dapat ditulis di sini",
            )
            .into();
            cx.notify();
            return;
        };
        let suffix = match lang {
            qual_engine::Lang::Id => "laporan tematik",
            qual_engine::Lang::En => "thematic report",
        };
        let name = format!("{} - {suffix}.docx", self.base_name(cx));
        self.pick_target(name, window, cx, move |this, path, _, cx| {
            let written = qual_engine::report::with_map_pictures(&this.project, lang, |maps| {
                let doc = qual_engine::report::report_doc(
                    &this.project,
                    &qual_engine::ReportOptions {
                        lang,
                        filter: this.filter.clone(),
                        maps,
                        ..qual_engine::ReportOptions::default()
                    },
                );
                write(&doc, &path)
            });
            this.status = match written {
                Ok(()) => fill(
                    tr("Report written to {}", "Laporan ditulis ke {}"),
                    &[&path.display()],
                )
                .into(),
                Err(e) => format!("{e:#}").into(),
            };
            cx.notify();
        });
    }

    pub fn export_workbook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(write) = cx.try_global::<QualHooks>().map(|h| h.write_xlsx) else {
            self.status = tr(
                "Workbooks can't be written here",
                "Buku kerja tidak dapat ditulis di sini",
            )
            .into();
            cx.notify();
            return;
        };
        let lang = crate::report_lang();
        let name = format!(
            "{} - {}.xlsx",
            self.base_name(cx),
            tr("codebook and matrices", "buku kode dan matriks")
        );
        self.pick_target(name, window, cx, move |this, path, _, cx| {
            let book = qual_engine::report::workbook_where(&this.project, lang, &this.filter);
            this.status = match write(&book, &path) {
                Ok(()) => fill(
                    tr("Workbook written to {}", "Buku kerja ditulis ke {}"),
                    &[&path.display()],
                )
                .into(),
                Err(e) => format!("{e:#}").into(),
            };
            cx.notify();
        });
    }

    pub fn export_qdpx(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = format!("{}.qdpx", self.base_name(cx));
        self.pick_target(name, window, cx, move |this, path, _, cx| {
            let project = this.path.clone();
            let result = qual_engine::qdpx::export_from(&this.project, project.as_deref())
                .and_then(|b| {
                    kantor_core::fsx::write_atomic(&path, &b).map_err(anyhow::Error::from)
                });
            this.status = match result {
                Ok(()) => fill(
                    tr(
                        "REFI-QDA project written to {}",
                        "Proyek REFI-QDA ditulis ke {}",
                    ),
                    &[&path.display()],
                )
                .into(),
                Err(e) => format!("{e:#}").into(),
            };
            cx.notify();
        });
    }
}

impl QualView {
    /// Ask Paparan AI to suggest codes for the selection, else the shown
    /// transcript: the project is saved, then the request goes to the chat
    /// panel with it attached (sent by the user).
    pub fn suggest_codes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            self.status = tr(
                "Save the project first: Paparan AI works on its file",
                "Simpan proyek lebih dulu: Paparan AI bekerja pada berkasnya",
            )
            .into();
            cx.notify();
            return;
        };
        if self.is_dirty(cx) {
            self.save_doc(window, cx);
        }
        let file = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let src = self.source.and_then(|s| self.project.source(s));
        let Some(src) = src.filter(|s| s.has_text()) else {
            self.status = tr(
                "Choose a transcript with text first",
                "Pilih transkrip yang berisi teks lebih dulu",
            )
            .into();
            cx.notify();
            return;
        };
        let lines = self.selection.as_ref().map(|r| {
            let (a, b) = (src.line_of(r.start), src.line_of(r.end));
            if a == b {
                a.to_string()
            } else {
                format!("{a}-{b}")
            }
        });
        let prompt = match (crate::report_lang(), lines) {
            (qual_engine::Lang::Id, Some(l)) => format!(
                "Sarankan kode untuk baris {l} transkrip “{}” di {file} dengan alat qual (baca transkripnya, gunakan buku kode yang ada bila cocok, lalu action suggest). Jangan beri kode langsung: saya akan menerima atau menolak tiap saran.",
                src.name
            ),
            (qual_engine::Lang::Id, None) => format!(
                "Sarankan kode untuk transkrip “{}” di {file} dengan alat qual (baca transkripnya, gunakan buku kode yang ada bila cocok, lalu action suggest). Jangan beri kode langsung: saya akan menerima atau menolak tiap saran.",
                src.name
            ),
            (_, Some(l)) => format!(
                "Suggest codes for {} {l} of the transcript “{}” in {file} with the qual tool (read the transcript, use the existing codebook where it fits, then action suggest). Don’t code anything: I will accept or reject each suggestion.",
                if l.contains('-') { "lines" } else { "line" },
                src.name
            ),
            (_, None) => format!(
                "Suggest codes for the transcript “{}” in {file} with the qual tool (read the transcript, use the existing codebook where it fits, then action suggest). Don’t code anything: I will accept or reject each suggestion.",
                src.name
            ),
        };
        cx.emit(crate::QualEvent::Suggest {
            prompt,
            files: vec![path],
        });
    }

    /// Code suggestions from a Paparan AI job (`[{transcript, text, code,
    /// reason}]`), kept to be accepted or rejected (one undo step).
    /// Returns them as the chat panel lists them for review.
    pub fn take_suggestions(
        &mut self,
        list: &[serde_json::Value],
        cx: &mut Context<Self>,
    ) -> Vec<SuggestionRow> {
        let mut n = 0;
        let mut made = Vec::new();
        self.edit(cx, |p| {
            for g in list {
                let get = |k: &str| g.get(k).and_then(|v| v.as_str()).unwrap_or("");
                if let Some(src) = p.find_source(get("transcript"))
                    && let Ok(id) =
                        p.suggest(src, get("text"), get("code"), get("reason"), "Paparan AI")
                {
                    made.push(id);
                    n += 1;
                }
            }
            if n == 0 {
                anyhow::bail!(
                    "{}",
                    tr(
                        "Paparan AI’s suggestions don’t match this project’s transcripts",
                        "Saran Paparan AI tidak cocok dengan transkrip proyek ini",
                    )
                );
            }
            Ok(())
        });
        if n > 0 {
            self.status = fill(
                tr(
                    "{} code suggestions from Paparan AI: accept or reject them on the right",
                    "{} saran kode dari Paparan AI: terima atau tolak di panel kanan",
                ),
                &[&n],
            )
            .into();
        }
        cx.notify();
        self.suggestion_rows(&made)
    }

    /// Suggestions as the chat panel shows them.
    pub fn suggestion_rows(&self, ids: &[Id]) -> Vec<SuggestionRow> {
        ids.iter()
            .filter_map(|&id| {
                let g = self.project.suggestions.iter().find(|g| g.id == id)?;
                let src = self.project.source(g.source)?;
                Some(SuggestionRow {
                    id,
                    transcript: src.name.clone(),
                    text: src.slice(g.range()).to_owned(),
                    code: g.code.clone(),
                    reason: g.reason.clone(),
                    color: self
                        .project
                        .find_code(&g.code)
                        .and_then(|c| self.project.code(c))
                        .map(|c| c.color.clone()),
                })
            })
            .collect()
    }

    /// Accept or reject suggestions from the chat panel (as the project's
    /// own buttons do); ones already decided are left.
    pub fn review_suggestions(&mut self, ids: Vec<Id>, accept: bool, cx: &mut Context<Self>) {
        let ids: Vec<Id> = ids
            .into_iter()
            .filter(|id| self.project.suggestions.iter().any(|g| g.id == *id))
            .collect();
        if ids.is_empty() {
            return;
        }
        self.decide_suggestions(Some(ids), accept, cx);
        cx.notify();
    }

    /// Save for the assistant: to the project's own file, or to `path`.
    pub fn agent_save(
        &mut self,
        path: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<String> {
        if self.broken {
            anyhow::bail!("this project couldn't be read, so it isn't saved over");
        }
        let target = match path {
            Some(p) => p.to_path_buf(),
            None => self
                .path
                .clone()
                .ok_or_else(|| anyhow::anyhow!("the project has no file yet: give a path"))?,
        };
        self.write_to(&target)?;
        self.path = Some(target.clone());
        self.after_save(Ok(()), window, cx);
        Ok(format!("saved {}", target.display()))
    }

    /// What is selected, for the assistant.
    pub fn agent_selection(&self) -> serde_json::Value {
        let src = self.source.and_then(|s| self.project.source(s));
        let text = match (&self.selection, src) {
            (Some(r), Some(s)) => s.slice(r.clone()).to_owned(),
            _ => String::new(),
        };
        let segment = self.segment.and_then(|s| self.project.segment(s)).map(|s| {
            let q = self.project.quote(s);
            serde_json::json!({"code": q.code_name, "text": q.text, "line": q.line, "case": q.case_name})
        });
        serde_json::json!({
            "transcript": src.map(|s| s.name.clone()),
            "selected_text": text,
            "segment": segment,
            "code": self.code.and_then(|c| self.project.code(c)).map(|c| c.name.clone()),
        })
    }
}
