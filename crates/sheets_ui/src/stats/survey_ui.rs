//! The Import Questionnaire dialog: every column of the answers with the
//! kind, variable name, construct and scale detected, a panel to correct
//! the selected rows (select several items, type their construct, press
//! Enter), the respondents flagged, and Import, which adds the coded data,
//! the codebook and the checks as new sheets (the answers stay as they
//! are) in one undo step.

use gpui_kit::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{self, Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_stats::number_key;
use kantor_stats::survey::{self, Kind};
use kantor_ui::i18n::{t, tf};
use kantor_ui::{metrics::*, tokens};
use sheets_engine::{CellRange, StyleChange};

use super::survey::{
    Source, SurveyInfo, SurveyState, check_grid, free_name, read_file, read_grid, sheet_inputs,
    ui_lang, width_px,
};
use crate::SheetsView;
use crate::dialog as card;
use crate::pls::data::col_name;

/// The open dialog.
pub(crate) struct SurveyDialog {
    pub(crate) state: SurveyState,
    construct: Entity<InputState>,
    name: Entity<InputState>,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl SurveyDialog {
    fn new(state: SurveyState, window: &mut Window, cx: &mut Context<SheetsView>) -> Self {
        let construct = cx.new(|cx| InputState::new(window, cx).placeholder(t("e.g. X1")));
        let name = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe_in(&construct, window, |this, _, ev: &InputEvent, w, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.survey_apply_construct(w, cx);
                }
            }),
            cx.subscribe_in(&name, window, |this, _, ev: &InputEvent, w, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.survey_rename(w, cx);
                }
            }),
        ];
        let mut d = Self {
            state,
            construct,
            name,
            error: None,
            _subs: subs,
        };
        d.sync_inputs(window, cx);
        d
    }

    /// Show the selection's name and construct in the fields.
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut App) {
        let sel = self.state.selection();
        let name = match sel[..] {
            [i] => self.state.plan.columns[i].name.clone(),
            _ => String::new(),
        };
        let mut constructs: Vec<String> = self
            .state
            .selected_items()
            .iter()
            .filter_map(|&i| self.state.plan.columns[i].construct.clone())
            .collect();
        constructs.dedup();
        let construct = match constructs[..] {
            [ref c] => c.clone(),
            _ => String::new(),
        };
        self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        self.construct
            .update(cx, |s, cx| s.set_value(construct, window, cx));
    }
}

/// A kind's colour in the list.
fn kind_color(kind: Kind, t_: &kantor_ui::Tokens) -> Hsla {
    match kind {
        Kind::Likert => t_.accent,
        Kind::Email | Kind::Name | Kind::Skip => t_.fg_dim,
        _ => t_.fg_muted,
    }
}

impl SheetsView {
    /// Analyze ▸ Import Questionnaire…: the answers on this sheet (a
    /// Forms export opened in Kantor), else a file to choose.
    pub fn stats_survey_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.stats_ready(window, cx) {
            return;
        }
        let sheet = self.grid_sheet(cx);
        let (grid, name) = {
            let book = &self.table.read(cx).delegate().book;
            let name = book
                .sheet_names()
                .get(sheet as usize)
                .cloned()
                .unwrap_or_default();
            (read_grid(book, sheet), name)
        };
        if self.on_chart_sheet(cx) || check_grid(&grid).is_err() {
            self.stats_survey_file_doc(window, cx);
            return;
        }
        let state = SurveyState::new(grid, Source::Sheet { index: sheet, name }, ui_lang());
        self.stats.survey = Some(SurveyDialog::new(state, window, cx));
        cx.notify();
    }

    /// Import Questionnaire from File…: a Google Forms or Microsoft Forms
    /// export (.csv, .xlsx…) into this workbook.
    pub fn stats_survey_file_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked(cx) {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Import questionnaire answers (.csv, .xlsx)").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.stats_survey_open_file(&path, window, cx)
            });
        })
        .detach();
    }

    /// Open the dialog on the answers in `path`.
    pub fn stats_survey_open_file(
        &mut self,
        path: &std::path::Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match read_file(path) {
            Ok(grid) => {
                if !self.stats_ready(window, cx) {
                    return;
                }
                let source = Source::File {
                    path: path.to_path_buf(),
                };
                let state = SurveyState::new(grid, source, ui_lang());
                self.stats.survey = Some(SurveyDialog::new(state, window, cx));
                cx.notify();
            }
            Err(e) => self.stats_say(
                tf("Can't read the answers: {}", &[&format!("{e:#}")]),
                true,
                cx,
            ),
        }
    }

    fn survey_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut SurveyState),
    ) {
        if let Some(d) = self.stats.survey.as_mut() {
            f(&mut d.state);
            d.error = None;
            d.sync_inputs(window, cx);
        }
        cx.notify();
    }

    fn survey_apply_construct(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.stats.survey.as_ref() else {
            return;
        };
        let name = d.construct.read(cx).value().trim().to_owned();
        if d.state.selected_items().is_empty() {
            if let Some(d) = self.stats.survey.as_mut() {
                d.error = Some(t("Select the Likert items of the construct first").into());
            }
            cx.notify();
            return;
        }
        self.survey_edit(window, cx, |s| s.set_construct(&name));
    }

    fn survey_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.stats.survey.as_mut() else {
            return;
        };
        let name = d.name.read(cx).value().trim().to_owned();
        match d.state.rename(&name) {
            Ok(()) => self.survey_edit(window, cx, |_| {}),
            Err(e) => {
                d.error = Some(kantor_ui::i18n::t_dyn(e).to_owned());
                cx.notify();
            }
        }
    }

    pub(crate) fn render_survey_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.stats.survey.as_ref()?;
        let s = &d.state;
        let plan = &s.plan;
        let lang = plan.lang;
        let view = cx.entity().downgrade();
        let t_ = tokens(cx);
        // The columns.
        let head = h_flex()
            .px(SPACE_3)
            .gap(SPACE_3)
            .text_size(FONT_CAPTION)
            .text_color(t_.fg_dim)
            .child(div().w(px(24.)).child(t("Col")))
            .child(div().w(px(84.)).child(t("Type")))
            .child(div().w(px(92.)).child(t("Variable")))
            .child(div().w(px(60.)).child(t("Construct")))
            .child(div().w(px(54.)).child(t("Scale")))
            .child(div().w(px(14.)))
            .child(div().flex_1().child(t("Question")));
        let mut list = v_flex()
            .id("survey-columns")
            .h(px(318.))
            .overflow_y_scroll()
            .py(SPACE_1)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(t_.border)
            .bg(t_.bg);
        for i in s.shown() {
            let c = &plan.columns[i];
            let on = s.selected.contains(&i);
            let v = view.clone();
            let dim = !c.kind.written();
            let scale = match (&c.scale, c.kind) {
                (Some(sc), Kind::Likert) => {
                    format!("{}–{}", number_key(sc.min), number_key(sc.max))
                }
                (_, Kind::MultiSelect) => tf("{} options", &[&c.options.len()]),
                (_, Kind::Demographic) => tf("{} values", &[&c.options.len()]),
                _ => String::new(),
            };
            let (mark, mark_color) = if c.reverse {
                ("↺", t_.accent)
            } else if c.info.reverse_hint.is_some() || !c.info.off_scale.is_empty() {
                ("!", t_.warning)
            } else {
                ("", t_.fg_dim)
            };
            list = list.child(
                h_flex()
                    .id(("survey-row", i))
                    .px(SPACE_3)
                    .py(px(2.))
                    .gap(SPACE_3)
                    .text_size(FONT_SMALL)
                    .cursor_pointer()
                    .when(on, |r| r.bg(t_.selected))
                    .when(!on, |r| r.hover(|r| r.bg(t_.hover)))
                    .child(
                        div()
                            .w(px(24.))
                            .text_color(t_.fg_dim)
                            .child(col_name(c.source as u32)),
                    )
                    .child(
                        div()
                            .w(px(84.))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_color(kind_color(c.kind, &t_))
                            .child(c.kind.label(lang)),
                    )
                    .child(
                        div()
                            .w(px(92.))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .font_weight(FontWeight::MEDIUM)
                            .when(dim, |d| d.text_color(t_.fg_dim))
                            .child(if dim {
                                "—".to_owned()
                            } else {
                                c.name.clone()
                            }),
                    )
                    .child(
                        div()
                            .w(px(60.))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(c.construct.clone().unwrap_or_default()),
                    )
                    .child(
                        div()
                            .w(px(54.))
                            .whitespace_nowrap()
                            .text_color(t_.fg_muted)
                            .child(scale),
                    )
                    .child(
                        div()
                            .w(px(14.))
                            .text_color(mark_color)
                            .font_weight(FontWeight::BOLD)
                            .child(mark),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .when(dim, |d| d.text_color(t_.fg_dim))
                            .child(match &c.section {
                                Some(sec) if c.kind == Kind::Likert => {
                                    format!("{sec} ▸ {}", c.question)
                                }
                                _ => c.question.clone(),
                            }),
                    )
                    .on_click(move |e, w, cx| {
                        let m = e.modifiers();
                        let (ctrl, shift) = (m.control || m.platform, m.shift);
                        let _ = v.update(cx, |this, cx| {
                            this.survey_edit(w, cx, |s| s.click(i, ctrl, shift));
                        });
                    }),
            );
        }
        let summary = tf(
            "{} · {} responses · {} questions · constructs: {}",
            &[
                &s.source.label(),
                &plan.cases,
                &plan
                    .columns
                    .iter()
                    .filter(|c| c.kind == Kind::Likert)
                    .count(),
                &plan.constructs.len(),
            ],
        );
        let left = v_flex()
            .flex_1()
            .min_w_0()
            .gap(SPACE_2)
            .child(head)
            .child(list)
            .child(
                h_flex()
                    .gap(SPACE_4)
                    .child({
                        let v = view.clone();
                        Checkbox::new("survey-items-only")
                            .label(t("Questions only"))
                            .checked(s.items_only)
                            .on_click(move |_, w, cx| {
                                let _ = v.update(cx, |this, cx| {
                                    this.survey_edit(w, cx, |s| s.items_only = !s.items_only);
                                });
                            })
                    })
                    .child(card::note(
                        t("Click a row; Shift+click or Ctrl+click to select several."),
                        false,
                        cx,
                    )),
            );
        let card_el = card::card("survey-dialog", t("Import Questionnaire"), px(1000.), cx)
            .max_h(px(760.))
            .key_context("KantorSurveyDialog")
            .on_action(cx.listener(|this, _: &input::Escape, w, cx| this.close_prep_dialogs(w, cx)))
            .child(card::note(summary, false, cx))
            .child(
                h_flex()
                    .items_start()
                    .gap(SPACE_6)
                    .child(left)
                    .child(self.render_survey_panel(d, cx)),
            )
            .child(self.render_survey_checks(d, cx))
            .children(d.error.clone().map(|e| card::note(e, true, cx)))
            .child(
                h_flex()
                    .justify_between()
                    .child({
                        let v = view.clone();
                        Button::new("survey-file")
                            .small()
                            .ghost()
                            .label(t("Use Another File…"))
                            .on_click(move |_, w, cx| {
                                let _ = v.update(cx, |this, cx| this.stats_survey_file_doc(w, cx));
                            })
                    })
                    .child(card::buttons(
                        "survey-buttons",
                        t("Import"),
                        plan.cases > 0,
                        &view,
                        Self::survey_ok,
                        Self::close_prep_dialogs,
                    )),
            );
        Some(card::place(card_el, self, cx).into_any_element())
    }

    /// The panel at the right: what the selection is and the edits.
    fn render_survey_panel(&self, d: &SurveyDialog, cx: &mut Context<Self>) -> Stateful<Div> {
        let s = &d.state;
        let lang = s.plan.lang;
        let view = cx.entity().downgrade();
        let t_ = tokens(cx);
        let sel = s.selection();
        let items = s.selected_items();
        let label = |text: &'static str| {
            div()
                .pt(SPACE_2)
                .text_size(FONT_CAPTION)
                .text_color(t_.fg_dim)
                .child(text)
        };
        let mut panel = v_flex().gap(SPACE_2);
        match sel[..] {
            [i] => {
                let c = &s.plan.columns[i];
                panel = panel
                    .child(
                        div()
                            .text_size(FONT_SMALL)
                            .font_weight(FontWeight::MEDIUM)
                            .max_h(px(64.))
                            .overflow_hidden()
                            .child(c.header.clone()),
                    )
                    .child(card::note(
                        tf(
                            "Column {} · {} answered, {} blank",
                            &[&col_name(c.source as u32), &c.info.filled, &c.info.blank],
                        ),
                        false,
                        cx,
                    ));
                if !c.info.samples.is_empty() {
                    panel = panel.child(
                        div()
                            .text_size(FONT_CAPTION)
                            .text_color(t_.fg_muted)
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(tf("e.g. {}", &[&c.info.samples.join(" · ")])),
                    );
                }
            }
            _ => {
                panel = panel.child(
                    div()
                        .text_size(FONT_SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .child(tf("{} columns selected", &[&sel.len()])),
                );
            }
        }
        // Type.
        let current: Option<Kind> = {
            let kinds: Vec<Kind> = sel.iter().map(|&i| s.plan.columns[i].kind).collect();
            kinds
                .first()
                .copied()
                .filter(|k| kinds.iter().all(|x| x == k))
        };
        let mut kinds = h_flex().gap(SPACE_1).flex_wrap();
        for (k, kind) in Kind::ALL.into_iter().enumerate() {
            let v = view.clone();
            kinds = kinds.child(
                Button::new(("survey-kind", k))
                    .xsmall()
                    .label(kind.label(lang))
                    .when_else(Some(kind) == current, |b| b.primary(), |b| b.outline())
                    .on_click(move |_, w, cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.survey_edit(w, cx, |s| s.set_kind(kind));
                        });
                    }),
            );
        }
        panel = panel.child(label(t("Type"))).child(kinds);
        if !items.is_empty() {
            let v = view.clone();
            panel = panel
                .child(label(t("Construct")))
                .child(
                    h_flex()
                        .gap(SPACE_2)
                        .child(div().w(px(120.)).child(Input::new(&d.construct).small()))
                        .child(
                            Button::new("survey-construct")
                                .small()
                                .outline()
                                .label(t("Apply"))
                                .on_click(move |_, w, cx| {
                                    let _ =
                                        v.update(cx, |this, cx| this.survey_apply_construct(w, cx));
                                }),
                        ),
                )
                .child(card::note(
                    t("Items are numbered in column order: X2.1, X2.2…"),
                    false,
                    cx,
                ));
        }
        if let [i] = sel[..]
            && s.plan.columns[i].kind.written()
        {
            let v = view.clone();
            panel = panel.child(label(t("Variable name"))).child(
                h_flex()
                    .gap(SPACE_2)
                    .child(div().w(px(120.)).child(Input::new(&d.name).small()))
                    .child(
                        Button::new("survey-rename")
                            .small()
                            .outline()
                            .label(t("Rename"))
                            .on_click(move |_, w, cx| {
                                let _ = v.update(cx, |this, cx| this.survey_rename(w, cx));
                            }),
                    ),
            );
        }
        if !items.is_empty() {
            // Reverse coding.
            let all = items.iter().all(|&i| s.plan.columns[i].reverse);
            let v = view.clone();
            panel = panel.child(
                Checkbox::new("survey-reverse")
                    .label(t("Reverse-coded (5 becomes 1)"))
                    .checked(all)
                    .on_click(move |_, w, cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.survey_edit(w, cx, |s| s.set_reverse(!all));
                        });
                    }),
            );
            if let [i] = items[..] {
                let c = &s.plan.columns[i];
                if let Some(h) = &c.info.reverse_hint {
                    let mut why: Vec<String> = Vec::new();
                    if let Some(w) = &h.word {
                        why.push(tf("worded negatively (\"{}\")", &[w]));
                    }
                    if let Some(r) = h.r {
                        why.push(tf(
                            "correlates negatively with the rest of its construct (r = {})",
                            &[&survey::fmt_r(r)],
                        ));
                    }
                    let text = if c.reverse {
                        tf("Reverse-coded: {}", &[&why.join("; ")])
                    } else {
                        tf(
                            "Check: {}. Tick Reverse-coded if the item is negative.",
                            &[&why.join("; ")],
                        )
                    };
                    panel = panel.child(
                        div()
                            .text_size(FONT_SMALL)
                            .text_color(if c.reverse { t_.fg_muted } else { t_.warning })
                            .child(text),
                    );
                }
                if !c.info.off_scale.is_empty() {
                    let list: Vec<String> = c
                        .info
                        .off_scale
                        .iter()
                        .map(|(a, n)| format!("\"{a}\" ({n})"))
                        .collect();
                    panel = panel.child(
                        div()
                            .text_size(FONT_SMALL)
                            .text_color(t_.warning)
                            .child(tf("Not on the scale, left blank: {}", &[&list.join(", ")])),
                    );
                }
            }
            // Scale.
            let first = &s.plan.columns[items[0]];
            if let Some(sc) = &first.scale {
                let mut row = h_flex().gap(SPACE_1).flex_wrap().child(
                    div()
                        .pr(SPACE_2)
                        .text_size(FONT_SMALL)
                        .text_color(t_.fg_muted)
                        .child(sc.family.label(lang)),
                );
                for (k, choice) in s.scale_choices().into_iter().enumerate() {
                    let v = view.clone();
                    let same = choice == *sc;
                    let text = if choice.family == survey::Family::Numbers {
                        format!("{}–{}", number_key(choice.min), number_key(choice.max))
                    } else {
                        tf("{} pts", &[&choice.points()])
                    };
                    row = row.child(
                        Button::new(("survey-scale", k))
                            .xsmall()
                            .label(text)
                            .when_else(same, |b| b.primary(), |b| b.outline())
                            .on_click(move |_, w, cx| {
                                let choice = choice.clone();
                                let _ = v.update(cx, |this, cx| {
                                    this.survey_edit(w, cx, |s| s.set_scale(choice));
                                });
                            }),
                    );
                }
                panel = panel.child(label(t("Scale"))).child(row);
                if items.len() == 1 {
                    let labels: Vec<String> = first
                        .info
                        .value_labels
                        .iter()
                        .map(|l| format!("{} = {}", number_key(l.value), l.label))
                        .collect();
                    panel = panel.child(
                        div()
                            .text_size(FONT_CAPTION)
                            .text_color(t_.fg_muted)
                            .child(labels.join(" · ")),
                    );
                }
            }
        }
        if let [i] = sel[..] {
            let c = &s.plan.columns[i];
            if matches!(c.kind, Kind::MultiSelect | Kind::Demographic) && !c.info.counts.is_empty()
            {
                let lines: Vec<String> = c
                    .info
                    .counts
                    .iter()
                    .take(8)
                    .map(|(o, n)| format!("{o} ({n})"))
                    .collect();
                panel = panel
                    .child(label(if c.kind == Kind::MultiSelect {
                        t("Options (one 0/1 column each)")
                    } else {
                        t("Values")
                    }))
                    .child(
                        div()
                            .text_size(FONT_CAPTION)
                            .text_color(t_.fg_muted)
                            .child(lines.join(" · ")),
                    );
            }
        }
        // A fixed height, so the dialog doesn't grow with what is selected.
        v_flex()
            .id("survey-panel")
            .w(px(312.))
            .h(px(372.))
            .flex_none()
            .overflow_y_scroll()
            .child(panel)
    }

    /// The notices and the respondents flagged.
    fn render_survey_checks(&self, d: &SurveyDialog, cx: &mut Context<Self>) -> Div {
        let plan = &d.state.plan;
        let lang = plan.lang;
        let t_ = tokens(cx);
        let mut flagged: Vec<usize> = plan.flags.iter().map(|f| f.case).collect();
        flagged.dedup();
        let mut list = v_flex()
            .id("survey-checks")
            .h(px(92.))
            .overflow_y_scroll()
            .px(SPACE_3)
            .py(SPACE_1)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(t_.border)
            .bg(t_.bg)
            .text_size(FONT_SMALL);
        for (k, n) in plan.notices.iter().enumerate() {
            list = list.child(
                div()
                    .id(("survey-notice", k))
                    .text_color(t_.warning)
                    .child(n.text(lang)),
            );
        }
        for f in &plan.flags {
            list = list.child(
                h_flex()
                    .gap(SPACE_3)
                    .child(
                        div()
                            .w(px(58.))
                            .flex_none()
                            .text_color(t_.fg_muted)
                            .child(tf("Row {}", &[&f.row])),
                    )
                    .child(
                        div()
                            .w(px(170.))
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .child(f.check.label(lang)),
                    )
                    .child(div().flex_1().min_w_0().child(f.text(lang))),
            );
        }
        if plan.notices.is_empty() && plan.flags.is_empty() {
            list = list.child(
                div()
                    .text_color(t_.fg_muted)
                    .child(t("No duplicates, straight-lining or blank items found.")),
            );
        }
        v_flex()
            .gap(SPACE_1)
            .child(card::note(
                tf(
                    "Checks: {} respondents flagged. Nothing is deleted; the Checks sheet lists them.",
                    &[&flagged.len()],
                ),
                false,
                cx,
            ))
            .child(list)
    }

    /// Import: the coded data, the codebook and the checks as new sheets.
    pub(crate) fn survey_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.stats.survey.as_mut() else {
            return;
        };
        let imp = match survey::import(&d.state.grid, &d.state.plan) {
            Ok(i) => i,
            Err(e) => {
                d.error = Some(super::render::message(&e.0, &super::fmt::Fmt::ui()));
                cx.notify();
                return;
            }
        };
        let lang = imp.lang;
        let raw = match &d.state.source {
            Source::File { .. } => Some(d.state.grid.clone()),
            Source::Sheet { .. } => None,
        };
        let out = survey::sheets(&imp);
        // Names not taken in the workbook (nor by each other).
        let (answers, names) = {
            let book = &self.table.read(cx).delegate().book;
            let mut taken: Vec<String> = Vec::new();
            let mut pick = |base: &str| {
                let n = free_name(base, |n| {
                    book.sheet_name_taken(n, None).is_ok()
                        && !taken.iter().any(|t| t.eq_ignore_ascii_case(n))
                });
                taken.push(n.clone());
                n
            };
            let answers = raw.as_ref().map(|_| pick(lang.pick("Answers", "Jawaban")));
            let names: Vec<String> = out.iter().map(|s| pick(&s.name)).collect();
            (answers, names)
        };
        let data_name = names.first().cloned().unwrap_or_default();
        let done = tf(
            "Imported {} responses: coded data, codebook and checks added as new sheets",
            &[&imp.data.rows()],
        );
        self.stats.survey = None;
        self.stats.shown = false;
        let res = self.tab_edit(done.clone(), window, cx, |b| {
            b.batch(|b| {
                let bold = |b: &mut sheets_engine::Workbook, s: u32, r: u32, cols: u32| {
                    let range = CellRange {
                        top: r,
                        left: 0,
                        bottom: r,
                        right: cols.max(1) - 1,
                    };
                    b.set_range_style(s, range, StyleChange::Bold(true))
                };
                if let (Some(grid), Some(name)) = (&raw, &answers) {
                    let at = b.tabs().len();
                    let s = b.insert_sheet(at)?;
                    b.rename_sheet(s, name)?;
                    b.set_inputs(s, &sheet_inputs(grid))?;
                    let cols = grid.iter().map(Vec::len).max().unwrap_or(1) as u32;
                    bold(b, s, 0, cols)?;
                    b.set_frozen(s, 1, 0)?;
                }
                for (sheet, name) in out.iter().zip(&names) {
                    let at = b.tabs().len();
                    let s = b.insert_sheet(at)?;
                    b.rename_sheet(s, name)?;
                    b.set_inputs(s, &sheet_inputs(&sheet.rows))?;
                    let cols = sheet.rows.iter().map(Vec::len).max().unwrap_or(1) as u32;
                    for &r in &sheet.header_rows {
                        bold(b, s, r as u32, cols)?;
                    }
                    for (c, w) in sheet.widths.iter().enumerate() {
                        b.set_column_width(s, c as u32, c as u32, width_px(*w))?;
                    }
                    let last = sheet.rows.len().saturating_sub(1) as u32;
                    match sheet.role {
                        survey::Role::Data => {
                            b.set_frozen(s, 1, 1)?;
                        }
                        survey::Role::Codebook => {
                            let all = CellRange {
                                top: 0,
                                left: 0,
                                bottom: last,
                                right: cols.max(1) - 1,
                            };
                            b.set_range_style(
                                s,
                                all,
                                StyleChange::VAlign(sheets_engine::VAlign::Top),
                            )?;
                            for c in [1, 5, 8] {
                                let range = CellRange {
                                    top: 0,
                                    left: c,
                                    bottom: last,
                                    right: c,
                                };
                                b.set_range_style(s, range, StyleChange::Wrap(true))?;
                            }
                        }
                        survey::Role::Checks => {
                            b.set_frozen(s, 1, 0)?;
                        }
                    }
                }
                Ok(())
            })
        });
        if res.is_ok() {
            let cols = imp.data.columns.len() as u32;
            let range = format!("A1:{}{}", col_name(cols.max(1) - 1), imp.data.rows() + 1);
            let log = self
                .stats
                .log
                .get_or_insert_with(super::log::OutputLog::default);
            log.survey = Some(SurveyInfo::of(&imp, &data_name));
            log.source = Some((data_name.clone(), range));
            self.stats_store(window, cx);
            let at = {
                let book = &self.table.read(cx).delegate().book;
                book.sheet_names().iter().position(|n| *n == data_name)
            };
            if let Some(at) = at {
                self.show_sheet(at as u32, cx);
            }
            self.select_cell(0, 0, cx);
            self.load_selected_into_formula(window, cx);
            self.focus_grid(window, cx);
            self.stats_say(done, false, cx);
        }
    }
}
