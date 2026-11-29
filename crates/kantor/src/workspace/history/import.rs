//! Import Versions from Folder… (ADR 0010 §4): pick a folder of copies
//! (`Proposal.docx`, `Proposal_v2.docx`, `Proposal FINAL (1).docx`…), see
//! the documents Kantor finds in it, and add each one's files to its
//! version history (`kantor_history::import`). The files themselves are
//! only read. Afterwards the newest file of the imported document opens
//! with the Version History panel showing.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogDescription, DialogFooter};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_history::import::{self, App as DocApp, FileStatus, Plan};
use kantor_ui::i18n::{t, tf};
use kantor_ui::metrics::*;
use kantor_ui::tokens;

use super::super::Workspace;

impl Workspace {
    /// Palette: Import Versions from Folder… (asks for the folder).
    pub(in crate::workspace) fn import_versions_from_folder(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.history_store() else {
            self.notice(t("Version history is off.").into(), cx);
            return;
        };
        let dirs = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t("Import versions from").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(dirs))) = dirs.await else {
                return;
            };
            let Some(dir) = dirs.into_iter().next() else {
                return;
            };
            let read = dir.clone();
            let plan = cx
                .background_executor()
                .spawn(async move { import::plan(&store, &read, import::Options::default()) })
                .await;
            let _ = this.update_in(cx, |ws, window, cx| match plan {
                Ok(plan) if plan.groups.is_empty() => ws.notice(
                    t("No copies of the same document were found in this folder.").into(),
                    cx,
                ),
                Ok(plan) => ws.show_import_plan(Rc::new(plan), window, cx),
                Err(e) => ws.notice(format!("{e:#}"), cx),
            });
        })
        .detach();
    }

    fn show_import_plan(&mut self, plan: Rc<Plan>, window: &mut Window, cx: &mut Context<Self>) {
        let ws = cx.entity().downgrade();
        let folder = plan
            .dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| plan.dir.display().to_string());
        let detail = tf(
            "Kantor found these documents in “{}”. Importing keeps each file as a version of its document, oldest first. The files themselves stay as they are.",
            &[&folder],
        );
        let run = {
            let (ws, plan) = (ws.clone(), plan.clone());
            Rc::new(
                move |which: Option<usize>, window: &mut Window, cx: &mut App| {
                    window.close_dialog(cx);
                    let (ws, plan) = (ws.clone(), plan.clone());
                    window.defer(cx, move |window, cx| {
                        let _ = ws.update(cx, |ws, cx| ws.import_groups(plan, which, window, cx));
                    });
                },
            )
        };
        window.open_dialog(cx, move |dialog, _, cx| {
            let tk = tokens(cx);
            let rows = plan.groups.iter().enumerate().map(|(i, g)| {
                let app = match g.app {
                    DocApp::Docs => t("Docs"),
                    DocApp::Sheets => t("Sheets"),
                    DocApp::Slides => t("Slides"),
                };
                let new = g.new_files();
                let mut meta = tf("{} · {} files", &[&app, &g.files.len()]);
                if g.existing_versions > 0 {
                    meta.push_str(" · ");
                    meta.push_str(&tf(
                        "adds to its {} versions",
                        &[&g.existing_versions],
                    ));
                }
                let order = g
                    .files
                    .iter()
                    .filter(|f| !matches!(f.status, FileStatus::SameAs(_)))
                    .map(|f| f.name.as_str())
                    .collect::<Vec<_>>()
                    .join("  →  ");
                let one = {
                    let run = run.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| run(Some(i), window, cx)
                };
                h_flex()
                    .id(("import-group", i))
                    .w_full()
                    .gap(SPACE_4)
                    .py(SPACE_3)
                    .px(SPACE_4)
                    .rounded(RADIUS_MD)
                    .border_1()
                    .border_color(tk.border)
                    .bg(tk.surface)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(SPACE_1)
                            .child(
                                div()
                                    .text_size(FONT_BODY)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tk.fg)
                                    .truncate()
                                    .child(g.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(FONT_SMALL)
                                    .text_color(tk.fg_muted)
                                    .child(meta),
                            )
                            .child(
                                div()
                                    .text_size(FONT_SMALL)
                                    .text_color(tk.fg_dim)
                                    .child(order),
                            ),
                    )
                    .child(
                        Button::new(("import-group-one", i))
                            .label(t("Import"))
                            .small()
                            .outline()
                            .disabled(new == 0)
                            .on_click(one),
                    )
            });
            let all = {
                let run = run.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| run(None, window, cx)
            };
            let skipped = plan.skipped.len();
            let nothing_new = plan.groups.iter().all(|g| g.new_files() == 0);
            dialog
                .w(px(600.))
                .title(t("Import Versions from Folder"))
                .child(
                    v_flex()
                        .gap(SPACE_4)
                        .child(DialogDescription::new().child(detail.clone()))
                        .child(
                            v_flex()
                                .id("import-groups")
                                .gap(SPACE_2)
                                .max_h(px(360.))
                                .overflow_y_scroll()
                                .children(rows),
                        )
                        .when(skipped > 0, |d| {
                            d.child(
                                div()
                                    .text_size(FONT_SMALL)
                                    .text_color(tk.fg_muted)
                                    .child(if skipped == 1 {
                                        t("1 other file has no other versions here or isn't a .docx, .xlsx or .pptx file; it is left out.").to_string()
                                    } else {
                                        tf(
                                            "{} other files have no other versions here or aren't .docx, .xlsx or .pptx files; they are left out.",
                                            &[&skipped],
                                        )
                                    }),
                            )
                        }),
                )
                .footer(
                    DialogFooter::new()
                        .child(
                            Button::new("import-cancel")
                                .outline()
                                .label(t("Cancel"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("import-all")
                                .primary()
                                .label(t("Import All"))
                                .disabled(nothing_new)
                                .on_click(all),
                        ),
                )
        });
    }

    /// Import group `which` (all when `None`) in the background, then open
    /// the newest file of that group (the first one for all) with its
    /// versions showing.
    fn import_groups(
        &mut self,
        plan: Rc<Plan>,
        which: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(store) = self.history_store() else {
            return;
        };
        let plan: Plan = (*plan).clone();
        let task = cx.background_spawn(async move {
            let only = which.map(|i| vec![i]);
            import::apply(&store, &plan, only.as_deref())
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |ws, window, cx| {
                let applied = match result {
                    Ok(a) => a,
                    Err(e) => {
                        ws.notice(format!("{e:#}"), cx);
                        return;
                    }
                };
                let added: usize = applied.iter().map(|a| a.added).sum();
                ws.notice(
                    match applied.len() {
                        1 => tf(
                            "Added {} versions to the history of “{}”.",
                            &[&added, &applied[0].title],
                        ),
                        n => tf(
                            "Added {} versions to the histories of {} documents.",
                            &[&added, &n],
                        ),
                    },
                    cx,
                );
                let newest: Option<PathBuf> = applied.first().map(|a| a.newest.clone());
                if let Some(path) = newest {
                    ws.open_paths(None, vec![path], window, cx);
                    ws.ui.inspector_open = true;
                    ws.ui.inspector_history = true;
                    if let Some(pane) = ws.focused_pane_id() {
                        ws.history_check(pane, false, cx);
                    }
                    ws.persist(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
