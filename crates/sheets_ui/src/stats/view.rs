//! The Output tab: SPSS's Output Viewer in the sheet tab bar. An outline
//! of the runs on the left; the runs in order on a page on the right, each
//! with its SPSS-style tables, flagged values and interpretation lines.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{
    Disableable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{t, tf};
use kantor_ui::{metrics::*, tokens};

use super::render::{Flag, OutTable, Rendered};
use super::report::clean_title;
use crate::SheetsView;

/// Roughly how wide `s` is at the tables' font size.
fn text_w(s: &str) -> f32 {
    s.chars().count() as f32 * 7.2
}

/// Column widths for `table`: label columns as wide as their text, value
/// columns as their values or their head's longest word (heads wrap).
fn widths(table: &OutTable) -> Vec<f32> {
    let n = table.cols();
    let mut w = vec![0f32; n];
    for row in &table.rows {
        for (j, c) in row.iter().enumerate().take(n) {
            w[j] = w[j].max(text_w(&c.text));
        }
    }
    let leaf = table.header_grid();
    for (j, wj) in w.iter_mut().enumerate() {
        let head = leaf
            .last()
            .and_then(|r| r.get(j))
            .cloned()
            .unwrap_or_default();
        let word = head.split_whitespace().map(text_w).fold(0f32, f32::max);
        if j < table.stub {
            *wj = wj.max(word).clamp(40.0, 320.0) + 20.0;
        } else {
            *wj = wj
                .max(word)
                .max(text_w(&head).min(104.0))
                .clamp(36.0, 170.0)
                + 20.0;
        }
    }
    // A head over several columns (or over one, above the last row) wider
    // than its columns widens them; it may wrap onto two lines.
    let last = table.header.len().saturating_sub(1);
    for row in &table.header[..last] {
        let mut j = 0;
        for head in row {
            let span = head.span.max(1);
            if !head.text.is_empty() && j + span <= n {
                let have: f32 = w[j..j + span].iter().sum();
                let word = head
                    .text
                    .split_whitespace()
                    .map(text_w)
                    .fold(0f32, f32::max);
                let need = word.max(text_w(&head.text) / 2.0).min(320.0) + 18.0;
                if need > have {
                    let extra = (need - have) / span as f32;
                    for x in &mut w[j..j + span] {
                        *x += extra;
                    }
                }
            }
            j += span;
        }
    }
    w
}

impl SheetsView {
    /// The Output tab in the sheet tab bar (when there is output).
    pub(crate) fn render_stats_tab(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let runs = self.stats.log.as_ref().map_or(0, |l| l.runs.len());
        if runs == 0 && !self.stats.shown {
            return None;
        }
        let t_ = tokens(cx);
        let selected = self.stats.shown;
        let view = cx.entity().downgrade();
        let menu_view = view.clone();
        Some(
            div()
                .id("stats-output-tab")
                .h(CONTROL_SM)
                .px(SPACE_5)
                .flex()
                .items_center()
                .gap(SPACE_2)
                .rounded(RADIUS_SM)
                .text_size(FONT_SMALL)
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .when_else(
                    selected,
                    |d| {
                        d.bg(t_.bg)
                            .border_1()
                            .border_color(t_.border_strong)
                            .text_color(t_.fg)
                    },
                    |d| d.text_color(t_.fg_muted).hover(|s| s.bg(t_.hover)),
                )
                .child(gpui_kit::component::Icon::new(Lucide::ScrollText).xsmall())
                .child(t("Output"))
                .on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| this.stats_output_doc(window, cx));
                })
                .context_menu(move |menu, _, _| {
                    let v = menu_view.clone();
                    menu.item(PopupMenuItem::new(t("Clear Output")).on_click(
                        move |_, window, cx| {
                            let _ = v.update(cx, |this, cx| this.stats_clear(window, cx));
                        },
                    ))
                })
                .into_any_element(),
        )
    }

    fn render_out_table(
        &self,
        run: usize,
        k: usize,
        table: &OutTable,
        cx: &mut Context<Self>,
    ) -> Div {
        let t_ = tokens(cx);
        let ink = t_.fg;
        let muted = t_.fg_muted;
        let rule = t_.border_strong;
        let w = widths(table);
        let total: f32 = w.iter().sum();
        let n = w.len();
        let mut grid = v_flex()
            .w(px(total))
            .border_t_1()
            .border_b_1()
            .border_color(rule);
        for (r, row) in table.header.iter().enumerate() {
            let last = r + 1 == table.header.len();
            let mut line = h_flex().items_end();
            let mut j = 0;
            for head in row {
                let span = head.span.max(1);
                let width: f32 = w[j.min(n)..(j + span).min(n)].iter().sum();
                let leaf = span == 1;
                line = line.child(
                    div()
                        .w(px(width))
                        .px(SPACE_3)
                        .py(px(3.))
                        .text_size(FONT_SMALL)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink)
                        .when(!leaf || j >= table.stub, |d| d.text_center())
                        .when(!leaf && !head.text.is_empty(), |d| {
                            d.border_b_1().border_color(rule)
                        })
                        .child(head.text.clone()),
                );
                j += span;
            }
            grid = grid.child(line.when(last, |d| d.border_b_1().border_color(rule)));
        }
        for (i, row) in table.rows.iter().enumerate() {
            let mut line = h_flex().when(i % 2 == 1, |d| d.bg(ink.opacity(0.035)));
            for (j, &wj) in w.iter().enumerate() {
                let cell = row.get(j);
                let text = cell.map(|c| c.text.clone()).unwrap_or_default();
                let flag = cell.map_or(Flag::None, |c| c.flag);
                let stub = j < table.stub;
                line = line.child(
                    div()
                        .w(px(wj))
                        .px(SPACE_3)
                        .py(px(2.))
                        .whitespace_nowrap()
                        .text_size(FONT_SMALL)
                        .text_color(ink)
                        .when(stub, |d| d.font_weight(FontWeight::MEDIUM))
                        .when(!stub, |d| d.text_right())
                        .when(flag == Flag::Bad, |d| {
                            d.text_color(t_.danger)
                                .font_weight(FontWeight::SEMIBOLD)
                                .bg(t_.danger.opacity(0.10))
                        })
                        .when(flag == Flag::Good, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(text),
                );
            }
            grid = grid.child(line);
        }
        let view = cx.entity().downgrade();
        let (copy, insert) = (view.clone(), view);
        let title = table.title.clone();
        v_flex()
            .gap(SPACE_2)
            .child(
                h_flex()
                    .w(px(total.max(320.)))
                    .gap(SPACE_2)
                    .child(
                        div()
                            .flex_1()
                            .text_size(FONT_BODY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ink)
                            .child(title),
                    )
                    .child(
                        Button::new(("stats-copy-table", run * 100 + k))
                            .xsmall()
                            .ghost()
                            .icon(Lucide::Copy)
                            .tooltip(t("Copy table"))
                            .on_click(move |_, _, cx| {
                                let _ =
                                    copy.update(cx, |this, cx| this.stats_copy_table(run, k, cx));
                            }),
                    )
                    .child(
                        Button::new(("stats-insert-table", run * 100 + k))
                            .xsmall()
                            .ghost()
                            .icon(Lucide::Table)
                            .tooltip(t("Insert as new sheet"))
                            .on_click(move |_, w, cx| {
                                let _ = insert.update(cx, |this, cx| {
                                    this.stats_insert(Some(run), Some(k), w, cx)
                                });
                            }),
                    ),
            )
            .child(
                div()
                    .id(("stats-table-scroll", run * 100 + k))
                    .w_full()
                    .overflow_x_scroll()
                    .child(grid),
            )
            .children(table.footnotes.iter().map(|f| {
                div()
                    .text_size(FONT_CAPTION)
                    .text_color(muted)
                    .child(f.clone())
            }))
    }

    fn render_run(&self, i: usize, r: &Rendered, cx: &mut Context<Self>) -> AnyElement {
        let t_ = tokens(cx);
        let ink = t_.fg;
        let muted = t_.fg_muted;
        let log = self.stats.log.as_ref();
        let source = log
            .and_then(|l| l.runs.get(i))
            .map(|run| run.source.clone())
            .unwrap_or_default();
        let view = cx.entity().downgrade();
        let del = view.clone();
        let mut col = v_flex()
            .id(("stats-run", i))
            .w_full()
            .gap(SPACE_6)
            .pb(SPACE_9)
            .child(
                h_flex()
                    .gap(SPACE_4)
                    .pb(SPACE_2)
                    .border_b_1()
                    .border_color(ink.opacity(0.15))
                    .child(
                        div()
                            .text_size(FONT_TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ink)
                            .child(r.title.clone()),
                    )
                    .when(!source.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(FONT_SMALL)
                                .text_color(muted)
                                .child(tf("Data: {}", &[&source])),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new(("stats-run-delete", i))
                            .xsmall()
                            .ghost()
                            .icon(Lucide::Trash)
                            .tooltip(t("Delete this output"))
                            .on_click(move |_, w, cx| {
                                let _ = del.update(cx, |this, cx| this.stats_delete_run(i, w, cx));
                            }),
                    ),
            );
        if let Some(e) = &r.error {
            col = col.child(
                div()
                    .text_size(FONT_BODY)
                    .text_color(t_.danger)
                    .child(e.clone()),
            );
        }
        for (k, table) in r.tables.iter().enumerate() {
            col = col.child(self.render_out_table(i, k, table, cx));
        }
        if !r.findings.is_empty() {
            let mut list = v_flex()
                .gap(SPACE_2)
                .p(SPACE_5)
                .rounded(RADIUS_MD)
                .bg(ink.opacity(0.04))
                .child(
                    div()
                        .text_size(FONT_SMALL)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink)
                        .child(t("Interpretation")),
                );
            for f in &r.findings {
                let (mark, color) = match f.ok {
                    Some(true) => ("✓", t_.success),
                    Some(false) => ("✗", t_.danger),
                    None => ("•", muted),
                };
                list = list.child(
                    h_flex()
                        .items_start()
                        .gap(SPACE_3)
                        .text_size(FONT_SMALL)
                        .child(
                            div()
                                .flex_none()
                                .w(px(12.))
                                .text_color(color)
                                .font_weight(FontWeight::BOLD)
                                .child(mark),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(ink)
                                .child(f.text.clone()),
                        ),
                );
            }
            col = col.child(list);
        }
        for n in &r.notes {
            col = col.child(
                div()
                    .text_size(FONT_SMALL)
                    .text_color(t_.warning)
                    .child(tf("Note: {}", &[n])),
            );
        }
        col.into_any_element()
    }

    /// The Output tab's page, shown in place of the grid.
    pub(crate) fn render_stats_output(&self, cx: &mut Context<Self>) -> AnyElement {
        let t_ = tokens(cx);
        let view = cx.entity().downgrade();
        let rendered = &self.stats.rendered;
        let empty = rendered.is_empty();
        // The toolbar.
        let (ex, explain, insert, clear) = (view.clone(), view.clone(), view.clone(), view.clone());
        let bar = h_flex()
            .flex_none()
            .h(CONTROL_LG + SPACE_3)
            .px(SPACE_4)
            .gap(SPACE_3)
            .bg(t_.chrome)
            .border_b_1()
            .border_color(t_.border)
            .child(
                div()
                    .text_size(FONT_EMPHASIS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("Output")),
            )
            .child(super::analyze_button("stats-output-analyze", &view, cx))
            .child(
                Button::new("stats-export")
                    .xsmall()
                    .ghost()
                    .icon(Lucide::FileDown)
                    .label(t("Export"))
                    .dropdown_caret(true)
                    .disabled(empty)
                    .dropdown_menu(move |menu, _, _| {
                        let (a, b, c) = (ex.clone(), ex.clone(), ex.clone());
                        menu.item(
                            PopupMenuItem::new(t("Report in Indonesian (.docx)…")).on_click(
                                move |_, w, cx| {
                                    let _ = a.update(cx, |v, cx| v.stats_export(Some(true), w, cx));
                                },
                            ),
                        )
                        .item(
                            PopupMenuItem::new(t("Report in English (.docx)…")).on_click(
                                move |_, w, cx| {
                                    let _ =
                                        b.update(cx, |v, cx| v.stats_export(Some(false), w, cx));
                                },
                            ),
                        )
                        .item(
                            PopupMenuItem::new(t("All tables as a workbook (.xlsx)…")).on_click(
                                move |_, w, cx| {
                                    let _ = c.update(cx, |v, cx| v.stats_export(None, w, cx));
                                },
                            ),
                        )
                    }),
            )
            .child(
                Button::new("stats-insert-all")
                    .xsmall()
                    .ghost()
                    .icon(Lucide::Table)
                    .label(t("Insert as new sheet"))
                    .disabled(empty)
                    .on_click(move |_, w, cx| {
                        let _ = insert.update(cx, |this, cx| this.stats_insert(None, None, w, cx));
                    }),
            )
            .child(
                Button::new("stats-explain")
                    .xsmall()
                    .ghost()
                    .icon(Lucide::Sparkles)
                    .label(t("Explain results"))
                    .disabled(empty)
                    .on_click(move |_, _, cx| {
                        let _ = explain.update(cx, |this, cx| this.stats_explain(cx));
                    }),
            )
            .child(div().flex_1())
            .children(self.stats.status.clone().map(|(text, error)| {
                div()
                    .text_size(FONT_SMALL)
                    .text_color(if error { t_.danger } else { t_.fg_muted })
                    .truncate()
                    .child(text)
            }))
            .child(
                Button::new("stats-clear")
                    .xsmall()
                    .ghost()
                    .icon(Lucide::Trash)
                    .tooltip(t("Clear Output"))
                    .disabled(empty)
                    .on_click(move |_, w, cx| {
                        let _ = clear.update(cx, |this, cx| this.stats_clear(w, cx));
                    }),
            );
        // The outline.
        let mut outline = v_flex()
            .id("stats-outline")
            .flex_none()
            .w(px(230.))
            .h_full()
            .overflow_y_scroll()
            .p(SPACE_3)
            .gap(SPACE_1)
            .bg(t_.chrome)
            .border_r_1()
            .border_color(t_.border)
            .child(
                div()
                    .px(SPACE_2)
                    .pb(SPACE_2)
                    .text_size(FONT_CAPTION)
                    .text_color(t_.fg_dim)
                    .child(t("Output contents")),
            );
        for (i, r) in rendered.iter().enumerate() {
            let on = self.stats.selected == Some(i);
            let v = view.clone();
            let menu_v = view.clone();
            outline = outline.child(
                v_flex()
                    .id(("stats-outline-run", i))
                    .px(SPACE_2)
                    .py(SPACE_1)
                    .rounded(RADIUS_SM)
                    .cursor_pointer()
                    .when(on, |d| d.bg(t_.selected))
                    .hover(|d| d.bg(t_.hover))
                    .child(
                        h_flex()
                            .gap(SPACE_2)
                            .text_size(FONT_SMALL)
                            .font_weight(FontWeight::MEDIUM)
                            .child(
                                gpui_kit::component::Icon::new(if r.error.is_some() {
                                    Lucide::CircleAlert
                                } else {
                                    Lucide::ChartNoAxesCombined
                                })
                                .xsmall(),
                            )
                            .child(div().min_w_0().truncate().child(format!(
                                "{}. {}",
                                i + 1,
                                r.title
                            ))),
                    )
                    .children(r.tables.iter().map(|tb| {
                        div()
                            .pl(SPACE_7)
                            .text_size(FONT_CAPTION)
                            .text_color(t_.fg_muted)
                            .truncate()
                            .child(clean_title(&tb.title))
                    }))
                    .on_click(move |_, _, cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.stats.selected = Some(i);
                            this.stats.scroll.scroll_to_top_of_item(i);
                            cx.notify();
                        });
                    })
                    .context_menu(move |menu, _, _| {
                        let v = menu_v.clone();
                        menu.item(PopupMenuItem::new(t("Delete this output")).on_click(
                            move |_, w, cx| {
                                let _ = v.update(cx, |this, cx| this.stats_delete_run(i, w, cx));
                            },
                        ))
                    }),
            );
        }
        // The page.
        let mut page = v_flex()
            .id("stats-page")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.stats.scroll)
            .bg(t_.bg)
            .p(SPACE_8);
        if empty {
            page = page.child(
                v_flex()
                    .p(SPACE_9)
                    .gap(SPACE_4)
                    .rounded(RADIUS_MD)
                    .bg(t_.surface)
                    .text_color(t_.fg)
                    .child(
                        div()
                            .text_size(FONT_TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("No output yet")),
                    )
                    .child(div().text_size(FONT_BODY).child(t(
                        "Choose an analysis from Analyze: its tables appear here, in the order you run them, and are saved with the workbook.",
                    ))),
            );
        }
        for (i, r) in rendered.iter().enumerate() {
            page = page.child(
                div()
                    .w_full()
                    .px(SPACE_9)
                    .pt(SPACE_8)
                    .bg(t_.surface)
                    .when(i == 0, |d| d.rounded_t(RADIUS_MD))
                    .when(i + 1 == rendered.len(), |d| d.rounded_b(RADIUS_MD))
                    .child(self.render_run(i, r, cx)),
            );
        }
        v_flex()
            .size_full()
            .when_some(self.stats.focus.clone(), |d, h| d.track_focus(&h))
            .child(bar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .items_start()
                    .child(outline)
                    .child(page),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::super::fmt::Fmt;
    use super::super::log::{Kind, OutputLog, Show, sample};
    use super::super::render::render;
    use super::*;
    use kantor_ui::i18n::Lang;

    #[std::prelude::v1::test]
    fn columns_fit_their_text() {
        let mut log = OutputLog::default();
        log.add(
            Kind::Regression,
            kantor_stats::Analysis::Regression {
                dependent: "Y".into(),
                independents: vec!["X1".into(), "X2".into()],
                residual_normality: true,
                glejser: true,
                breusch_pagan: false,
                residuals: false,
            },
            None,
            vec![],
            Show::default(),
            "",
            &sample(),
            0,
        );
        let r = render(&log.runs[0], &log.compute(0), &Fmt::new(Lang::En, false));
        for t in &r.tables {
            let w = widths(t);
            assert_eq!(w.len(), t.cols());
            for row in &t.rows {
                for (j, c) in row.iter().enumerate() {
                    // Longer labels wrap.
                    assert!(
                        w[j] >= text_w(&c.text).min(320.0),
                        "{}: {:?}",
                        t.title,
                        c.text
                    );
                }
            }
        }
    }
}
