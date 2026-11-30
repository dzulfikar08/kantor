//! The data steps before the analyses, written into the workbook as one
//! undo step each:
//!
//! - **Recode Likert…**: questionnaire answers as text ("Sangat Setuju",
//!   "SS" … "STS") to numbers on the scale found in them (or the one
//!   chosen), with reverse-coded items, as a new sheet (same column names)
//!   or new columns at the right;
//! - **Compute Total Score…**: one column per construct, the sum (or mean)
//!   of its items as a live formula, missing when an item is (as SPSS's
//!   `COMPUTE X1 = X1_1 + X1_2 …`). Constructs are proposed from the item
//!   names (`X1_1`, `X1_2` → `X1`).

use std::collections::BTreeSet;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{self, Input, InputState},
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_stats::{Cell, Context as StatsContext, Recode, RecodeReport, Scale, Table};
use kantor_ui::i18n::{t, t_dyn, tf, tk};
use kantor_ui::{metrics::*, tokens};

use super::data::Loaded;
use crate::SheetsView;
use crate::dialog as card;
use crate::pls::data::col_name;

/// The scales Recode offers, with their names (catalog keys).
pub const SCALES: [(Scale, &str); 4] = [
    (Scale::Agree5, tk("Agreement, 5 points (SS … STS)")),
    (Scale::Agree4, tk("Agreement, 4 points (SS, S, TS, STS)")),
    (Scale::Frequency5, tk("Frequency (Selalu … Tidak Pernah)")),
    (
        Scale::Satisfaction5,
        tk("Satisfaction (Sangat Puas … Tidak Puas)"),
    ),
];

/// One column as Recode lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct RecodeRow {
    pub name: String,
    /// Non-empty cells, and the text ones among them.
    pub filled: usize,
    pub texts: usize,
    /// Text answers the scale maps.
    pub mapped: usize,
    pub checked: bool,
    pub reverse: bool,
}

/// How a column's text answers fare on `scale`: `(mapped, any answer
/// mapped to the middle of the scale)`.
fn try_scale(table: &Table, col: &str, scale: Scale) -> (usize, bool) {
    let Some(c) = table.column(col) else {
        return (0, false);
    };
    let one = Table {
        columns: vec![c.clone()],
    };
    let spec = Recode {
        items: vec![c.name.clone()],
        scale,
        ..Recode::default()
    };
    match kantor_stats::recode(&StatsContext::new(), &one, &spec) {
        Ok((out, rep)) => {
            let mapped = rep.columns.first().map_or(0, |r| r.mapped);
            let middle = c
                .cells
                .iter()
                .zip(&out.columns[0].cells)
                .any(|(a, b)| matches!(a, Cell::Text(_)) && *b == Cell::Num(3.0));
            (mapped, middle)
        }
        Err(_) => (0, false),
    }
}

/// The columns of `table` for Recode and the scale their answers are on:
/// columns mostly holding answers the scale knows are checked.
pub fn detect(table: &Table) -> (Scale, Vec<RecodeRow>) {
    let mut best = (Scale::Agree5, 0usize);
    let mut middle5 = false;
    for (scale, _) in SCALES {
        let mut total = 0;
        for c in &table.columns {
            let (m, mid) = try_scale(table, &c.name, scale);
            total += m;
            if scale == Scale::Agree5 && mid {
                middle5 = true;
            }
        }
        // Agree5 and Agree4 map SS, S, TS and STS alike: without a middle
        // answer the questionnaire was the four-point one.
        let better =
            total > best.1 || (total == best.1 && total > 0 && scale == Scale::Agree4 && !middle5);
        if better {
            best = (scale, total);
        }
    }
    let scale = best.0;
    (scale, rows_for(table, scale, None))
}

/// The rows for `scale`, keeping the checks of `old` where given.
pub fn rows_for(table: &Table, scale: Scale, old: Option<&[RecodeRow]>) -> Vec<RecodeRow> {
    table
        .columns
        .iter()
        .map(|c| {
            let filled = c
                .cells
                .iter()
                .filter(|x| !matches!(x, Cell::Missing))
                .count();
            let texts = c
                .cells
                .iter()
                .filter(|x| matches!(x, Cell::Text(s) if s.trim().parse::<f64>().is_err()))
                .count();
            let (mapped, _) = try_scale(table, &c.name, scale);
            let likely = texts * 2 >= filled.max(1) && mapped * 10 >= texts * 8 && texts > 0;
            let kept = old.and_then(|o| o.iter().find(|r| r.name == c.name));
            RecodeRow {
                name: c.name.clone(),
                filled,
                texts,
                mapped,
                checked: kept.map_or(likely, |k| k.checked),
                reverse: kept.is_some_and(|k| k.reverse),
            }
        })
        .collect()
}

/// A scale answer as people write it: `SS`, `Sangat Setuju`, `Strongly
/// agree`.
fn answer_case(a: &str) -> String {
    const ENGLISH: [&str; 12] = [
        "agree",
        "disagree",
        "neutral",
        "neither",
        "undecided",
        "always",
        "often",
        "sometimes",
        "rarely",
        "never",
        "satisfied",
        "dissatisfied",
    ];
    if a.len() <= 3 {
        return a.to_uppercase();
    }
    let english = a.split(' ').any(|w| ENGLISH.contains(&w));
    a.split(' ')
        .enumerate()
        .map(|(i, w)| {
            let mut c = w.chars();
            match c.next() {
                Some(first) if i == 0 || !english => {
                    first.to_uppercase().chain(c).collect::<String>()
                }
                _ => w.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Recode the checked columns (and reverse the marked ones).
pub fn apply(
    table: &Table,
    scale: Scale,
    rows: &[RecodeRow],
) -> Result<(Table, RecodeReport), kantor_stats::Note> {
    let spec = Recode {
        items: rows
            .iter()
            .filter(|r| r.checked)
            .map(|r| r.name.clone())
            .collect(),
        scale,
        reverse: rows
            .iter()
            .filter(|r| r.reverse)
            .map(|r| r.name.clone())
            .collect(),
        ..Recode::default()
    };
    kantor_stats::recode(&StatsContext::new(), table, &spec).map_err(|e| e.0)
}

/// A cell of the recoded data as a workbook input.
pub fn input_of(cell: &Cell) -> Option<String> {
    match cell {
        Cell::Num(x) => Some(format!("{x}")),
        Cell::Text(s) if s.trim().is_empty() => None,
        Cell::Text(s) => Some(if s.starts_with('=') || s.trim().parse::<f64>().is_ok() {
            format!("'{s}")
        } else {
            s.clone()
        }),
        Cell::Missing => None,
    }
}

/// Constructs proposed from item names: `X1_1`, `X1_2` → `X1` (also
/// `X1.1`, `KP-1`); groups of two or more items whose name isn't a column
/// already.
pub fn detect_groups(names: &[String]) -> Vec<(String, Vec<String>)> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for n in names {
        let Some(at) = n.rfind(['_', '.', '-']) else {
            continue;
        };
        let (prefix, rest) = (&n[..at], &n[at + 1..]);
        if prefix.trim().is_empty() || rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit())
        {
            continue;
        }
        match groups.iter_mut().find(|(p, _)| p == prefix) {
            Some((_, items)) => items.push(n.clone()),
            None => groups.push((prefix.to_owned(), vec![n.clone()])),
        }
    }
    groups
        .retain(|(p, items)| items.len() >= 2 && !names.iter().any(|n| n.eq_ignore_ascii_case(p)));
    groups
}

/// The formula of a score in row `row` (0-based) over item columns
/// `cols`: missing (empty) when an item is.
pub fn score_formula(cols: &[u32], row: u32, mean: bool) -> String {
    let refs: Vec<String> = cols
        .iter()
        .map(|&c| format!("{}{}", col_name(c), row + 1))
        .collect();
    let list = refs.join(",");
    let f = if mean { "AVERAGE" } else { "SUM" };
    format!("=IF(COUNT({list})={},{f}({list}),\"\")", cols.len())
}

/// Where recoded columns go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecodeTarget {
    /// A new sheet with every column (the recoded ones as numbers).
    NewSheet,
    /// New columns at the right of the data (names with a suffix).
    NewColumns,
}

/// The open Recode Likert dialog.
pub(crate) struct RecodeDialog {
    pub(crate) data: Loaded,
    pub(crate) scale: Scale,
    pub(crate) rows: Vec<RecodeRow>,
    pub(crate) target: RecodeTarget,
    pub(crate) suffix: Entity<InputState>,
    pub(crate) error: Option<String>,
}

/// One score to compute.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreRow {
    pub name: String,
    pub items: Vec<String>,
    pub on: bool,
}

/// The open Compute Total Score dialog.
pub(crate) struct ScoreDialog {
    pub(crate) data: Loaded,
    pub(crate) scores: Vec<ScoreRow>,
    pub(crate) picked: BTreeSet<usize>,
    pub(crate) mean: bool,
    pub(crate) name: Entity<InputState>,
    pub(crate) error: Option<String>,
}

impl RecodeDialog {
    pub(crate) fn new(data: Loaded, window: &mut Window, cx: &mut Context<SheetsView>) -> Self {
        let (scale, rows) = detect(&data.table);
        let suffix = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value("_n", window, cx);
            s
        });
        Self {
            data,
            scale,
            rows,
            target: RecodeTarget::NewSheet,
            suffix,
            error: None,
        }
    }
}

impl ScoreDialog {
    /// The dialog on `data`, proposing a score per construct in `groups`.
    pub(crate) fn new(
        data: Loaded,
        groups: Vec<(String, Vec<String>)>,
        window: &mut Window,
        cx: &mut Context<SheetsView>,
    ) -> Self {
        let scores = groups
            .into_iter()
            .map(|(name, items)| ScoreRow {
                name,
                items,
                on: true,
            })
            .collect();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t("e.g. X1")));
        Self {
            data,
            scores,
            picked: BTreeSet::new(),
            mean: false,
            name,
            error: None,
        }
    }
}

impl SheetsView {
    pub(crate) fn render_recode_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.stats.recode.as_ref()?;
        let view = cx.entity().downgrade();
        let t_ = tokens(cx);
        let mut list = v_flex()
            .id("recode-columns")
            .h(px(250.))
            .overflow_y_scroll()
            .p(SPACE_1)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(t_.border)
            .bg(t_.bg);
        list = list.child(
            h_flex()
                .px(SPACE_2)
                .gap(SPACE_3)
                .text_size(FONT_CAPTION)
                .text_color(t_.fg_dim)
                .child(div().w(px(220.)).child(t("Column")))
                .child(div().w(px(150.)).child(t("Answers on the scale")))
                .child(div().child(t("Reverse-coded"))),
        );
        for (i, r) in d.rows.iter().enumerate() {
            let (v1, v2) = (view.clone(), view.clone());
            let status = if r.texts == 0 {
                t("numbers").to_owned()
            } else {
                tf("{} of {} text answers", &[&r.mapped, &r.texts])
            };
            let partial = r.texts > 0 && r.mapped < r.texts;
            list = list.child(
                h_flex()
                    .px(SPACE_2)
                    .py(px(1.))
                    .gap(SPACE_3)
                    .text_size(FONT_SMALL)
                    .child(
                        div().w(px(220.)).overflow_hidden().child(
                            Checkbox::new(("recode-use", i))
                                .label(r.name.clone())
                                .checked(r.checked)
                                .on_click(move |_, _, cx| {
                                    let _ = v1.update(cx, |this, cx| {
                                        if let Some(d) = this.stats.recode.as_mut() {
                                            d.rows[i].checked = !d.rows[i].checked;
                                            d.error = None;
                                        }
                                        cx.notify();
                                    });
                                }),
                        ),
                    )
                    .child(
                        div()
                            .w(px(150.))
                            .text_color(if partial && r.checked {
                                t_.warning
                            } else {
                                t_.fg_muted
                            })
                            .child(status),
                    )
                    .child(
                        Checkbox::new(("recode-reverse", i))
                            .checked(r.reverse)
                            .on_click(move |_, _, cx| {
                                let _ = v2.update(cx, |this, cx| {
                                    if let Some(d) = this.stats.recode.as_mut() {
                                        d.rows[i].reverse = !d.rows[i].reverse;
                                    }
                                    cx.notify();
                                });
                            }),
                    ),
            );
        }
        let mut scales = v_flex().gap(SPACE_1);
        for (k, (scale, label)) in SCALES.into_iter().enumerate() {
            let v = view.clone();
            scales = scales.child(
                Button::new(("recode-scale", k))
                    .small()
                    .label(t_dyn(label).to_owned())
                    .when_else(scale == d.scale, |b| b.primary(), |b| b.outline())
                    .on_click(move |_, _, cx| {
                        let _ = v.update(cx, |this, cx| {
                            if let Some(d) = this.stats.recode.as_mut() {
                                d.scale = scale;
                                d.rows = rows_for(&d.data.table, scale, Some(&d.rows));
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        let legend: Vec<String> = {
            let mut seen: Vec<(String, Vec<String>)> = Vec::new();
            for (value, answer) in kantor_stats::likert::scale_answers(d.scale) {
                match seen.iter_mut().find(|(v, _)| *v == value) {
                    Some((_, a)) => a.push(answer),
                    None => seen.push((value, vec![answer])),
                }
            }
            seen.into_iter()
                .map(|(v, a)| {
                    let a: Vec<String> = a.iter().map(|x| answer_case(x)).collect();
                    format!("{v} = {}", a.join(" / "))
                })
                .collect()
        };
        let all = |on: bool| {
            let v = view.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = v.update(cx, |this, cx| {
                    if let Some(d) = this.stats.recode.as_mut() {
                        for r in &mut d.rows {
                            r.checked = on && r.texts > 0;
                        }
                    }
                    cx.notify();
                });
            }
        };
        let card_el = card::card("recode-dialog", t("Recode Likert Answers"), px(760.), cx)
            .key_context("KantorRecodeDialog")
            .on_action(cx.listener(|this, _: &input::Escape, w, cx| this.close_prep_dialogs(w, cx)))
            .child(card::note(
                tf("Data: {} · {} cases. Text answers become numbers; answers not on the scale become empty cells.", &[&d.data.source(), &d.data.table.rows()]),
                false,
                cx,
            ))
            .child(
                h_flex()
                    .items_start()
                    .gap(SPACE_5)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(SPACE_2)
                            .child(list)
                            .child(
                                h_flex()
                                    .gap(SPACE_2)
                                    .child(
                                        Button::new("recode-all")
                                            .xsmall()
                                            .ghost()
                                            .label(t("Select all text columns"))
                                            .on_click(all(true)),
                                    )
                                    .child(
                                        Button::new("recode-none")
                                            .xsmall()
                                            .ghost()
                                            .label(t("Select none"))
                                            .on_click(all(false)),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .w(px(280.))
                            .flex_none()
                            .gap(SPACE_2)
                            .child(card::note(t("Scale:"), false, cx))
                            .child(scales)
                            .child(
                                v_flex()
                                    .pt(SPACE_2)
                                    .gap(px(1.))
                                    .text_size(FONT_CAPTION)
                                    .text_color(t_.fg_muted)
                                    .children(legend.into_iter().map(|l| div().child(l))),
                            ),
                    ),
            )
            .child(card::row(
                t("Write to"),
                h_flex()
                    .gap(SPACE_4)
                    .child(card::choices(
                        "recode-target",
                        &[
                            (RecodeTarget::NewSheet, t("A new sheet")),
                            (RecodeTarget::NewColumns, t("New columns at the right")),
                        ],
                        d.target,
                        &view,
                        |this, v| {
                            if let Some(d) = this.stats.recode.as_mut() {
                                d.target = v;
                            }
                        },
                    ))
                    .when(d.target == RecodeTarget::NewColumns, |row| {
                        row.child(
                            div()
                                .text_size(FONT_SMALL)
                                .text_color(t_.fg_muted)
                                .child(t("Name suffix")),
                        )
                        .child(div().w(px(70.)).child(Input::new(&d.suffix).small()))
                    }),
                cx,
            ))
            .children(d.error.clone().map(|e| card::note(e, true, cx)))
            .child(card::buttons(
                "recode-buttons",
                t("Recode"),
                d.rows.iter().any(|r| r.checked || r.reverse),
                &view,
                Self::recode_ok,
                Self::close_prep_dialogs,
            ));
        Some(card::place(card_el, self, cx).into_any_element())
    }

    pub(crate) fn render_score_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.stats.score.as_ref()?;
        let view = cx.entity().downgrade();
        let t_ = tokens(cx);
        let mut cols = v_flex()
            .id("score-columns")
            .h(px(240.))
            .overflow_y_scroll()
            .p(SPACE_1)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(t_.border)
            .bg(t_.bg);
        for (i, c) in d.data.table.columns.iter().enumerate() {
            let v = view.clone();
            cols = cols.child(
                div().px(SPACE_2).py(px(1.)).child(
                    Checkbox::new(("score-item", i))
                        .label(c.name.clone())
                        .checked(d.picked.contains(&i))
                        .on_click(move |_, _, cx| {
                            let _ = v.update(cx, |this, cx| {
                                if let Some(d) = this.stats.score.as_mut()
                                    && !d.picked.remove(&i)
                                {
                                    d.picked.insert(i);
                                }
                                cx.notify();
                            });
                        }),
                ),
            );
        }
        let mut scores = v_flex()
            .id("score-list")
            .h(px(184.))
            .overflow_y_scroll()
            .p(SPACE_1)
            .gap(px(2.))
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(t_.border)
            .bg(t_.bg);
        if d.scores.is_empty() {
            scores = scores.child(card::note(
                t("No scores yet: tick a construct's items on the left, type its name and press Add."),
                false,
                cx,
            ));
        }
        let op = if d.mean { " · " } else { " + " };
        for (k, s) in d.scores.iter().enumerate() {
            let (v1, v2) = (view.clone(), view.clone());
            scores = scores.child(
                h_flex()
                    .gap(SPACE_2)
                    .px(SPACE_2)
                    .text_size(FONT_SMALL)
                    .child(Checkbox::new(("score-on", k)).checked(s.on).on_click(
                        move |_, _, cx| {
                            let _ = v1.update(cx, |this, cx| {
                                if let Some(d) = this.stats.score.as_mut() {
                                    d.scores[k].on = !d.scores[k].on;
                                }
                                cx.notify();
                            });
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(format!("{} = {}", s.name, s.items.join(op))),
                    )
                    .child(
                        Button::new(("score-remove", k))
                            .xsmall()
                            .ghost()
                            .icon(Lucide::X)
                            .tooltip(t("Remove"))
                            .on_click(move |_, _, cx| {
                                let _ = v2.update(cx, |this, cx| {
                                    if let Some(d) = this.stats.score.as_mut()
                                        && k < d.scores.len()
                                    {
                                        d.scores.remove(k);
                                    }
                                    cx.notify();
                                });
                            }),
                    ),
            );
        }
        let add_view = view.clone();
        let card_el = card::card("score-dialog", t("Compute Total Score"), px(720.), cx)
            .key_context("KantorScoreDialog")
            .on_action(cx.listener(|this, _: &input::Escape, w, cx| this.close_prep_dialogs(w, cx)))
            .child(card::note(
                tf("Data: {}. Each score becomes a column at the right of the data, a formula that stays empty when an item is.", &[&d.data.source()]),
                false,
                cx,
            ))
            .child(
                h_flex()
                    .items_start()
                    .gap(SPACE_5)
                    .child(
                        v_flex()
                            .w(px(230.))
                            .flex_none()
                            .gap(SPACE_1)
                            .child(card::note(t("Items:"), false, cx))
                            .child(cols),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(SPACE_3)
                            .child(
                                h_flex()
                                    .gap(SPACE_2)
                                    .child(card::note(t("Score name"), false, cx))
                                    .child(div().w(px(140.)).child(Input::new(&d.name).small()))
                                    .child(
                                        Button::new("score-add")
                                            .small()
                                            .outline()
                                            .icon(Lucide::ArrowDown)
                                            .label(t("Add"))
                                            .on_click(move |_, w, cx| {
                                                let _ = add_view
                                                    .update(cx, |this, cx| this.score_add(w, cx));
                                            }),
                                    ),
                            )
                            .child(card::note(t("Scores to compute:"), false, cx))
                            .child(scores)
                            .child(card::row(
                                t("Score"),
                                card::choices(
                                    "score-method",
                                    &[(false, t("Sum of the items")), (true, t("Mean of the items"))],
                                    d.mean,
                                    &view,
                                    |this, v| {
                                        if let Some(d) = this.stats.score.as_mut() {
                                            d.mean = v;
                                        }
                                    },
                                ),
                                cx,
                            )),
                    ),
            )
            .children(d.error.clone().map(|e| card::note(e, true, cx)))
            .child(card::buttons(
                "score-buttons",
                t("Compute"),
                d.scores.iter().any(|s| s.on),
                &view,
                Self::score_ok,
                Self::close_prep_dialogs,
            ));
        Some(card::place(card_el, self, cx).into_any_element())
    }

    /// Add: the ticked items as a score with the name typed.
    fn score_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.stats.score.as_mut() else {
            return;
        };
        let name = d.name.read(cx).value().trim().to_owned();
        let items: Vec<String> = d
            .picked
            .iter()
            .filter_map(|&i| d.data.table.columns.get(i).map(|c| c.name.clone()))
            .collect();
        d.error = None;
        if name.is_empty() {
            d.error = Some(t("Type the score's name, such as X1").into());
        } else if items.len() < 2 {
            d.error = Some(t("Tick at least two items for the score").into());
        } else if d
            .data
            .table
            .columns
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(&name))
            || d.scores.iter().any(|s| s.name.eq_ignore_ascii_case(&name))
        {
            d.error = Some(tf("There is a column called {} already", &[&name]));
        } else {
            d.scores.push(ScoreRow {
                name,
                items,
                on: true,
            });
            d.picked.clear();
            let input = d.name.clone();
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn survey() -> Table {
        let answers = [
            "Sangat Setuju",
            "Setuju",
            "Netral",
            "Tidak Setuju",
            "STS",
            "SS",
        ];
        let rows: Vec<Vec<Cell>> = (0..12)
            .map(|i| {
                vec![
                    Cell::Text(answers[i % 6].into()),
                    Cell::Text(answers[(i + 2) % 6].into()),
                    Cell::Num((i % 5 + 1) as f64),
                    Cell::Text(if i % 2 == 0 { "Laki-laki" } else { "Perempuan" }.into()),
                ]
            })
            .collect();
        Table::from_rows(
            vec!["X1_1".into(), "X1_2".into(), "X1_3".into(), "gender".into()],
            rows,
        )
    }

    #[std::prelude::v1::test]
    fn finds_the_scale_and_the_likert_columns() {
        let t = survey();
        let (scale, rows) = detect(&t);
        assert_eq!(scale, Scale::Agree5);
        let checked: Vec<&str> = rows
            .iter()
            .filter(|r| r.checked)
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(checked, ["X1_1", "X1_2"]);
        assert_eq!(rows[0].mapped, 12);
        assert_eq!(rows[3].mapped, 0);
        let mut rows = rows;
        rows[1].reverse = true;
        let (out, rep) = apply(&t, scale, &rows).unwrap();
        assert_eq!(out.columns[0].cells[0], Cell::Num(5.0));
        // "Netral" (3) reversed stays 3; "Sangat Setuju" (5) becomes 1.
        assert_eq!(out.columns[1].cells[0], Cell::Num(3.0));
        assert_eq!(out.columns[1].cells[4], Cell::Num(1.0));
        assert_eq!(rep.columns.len(), 2);
        assert_eq!(
            input_of(&out.columns[3].cells[0]).as_deref(),
            Some("Laki-laki")
        );
        assert_eq!(input_of(&Cell::Text("12".into())).as_deref(), Some("'12"));

        // No middle answer: the four-point scale.
        let four = Table::from_rows(
            vec!["q".into()],
            ["SS", "S", "TS", "STS"]
                .iter()
                .map(|a| vec![Cell::Text((*a).into())])
                .collect(),
        );
        assert_eq!(detect(&four).0, Scale::Agree4);
        assert_eq!(answer_case("sangat setuju"), "Sangat Setuju");
        assert_eq!(answer_case("sts"), "STS");
        assert_eq!(answer_case("strongly agree"), "Strongly agree");
    }

    #[std::prelude::v1::test]
    fn groups_and_formulas() {
        let names: Vec<String> = [
            "X1_1", "X1_2", "X1_3", "X2.1", "X2.2", "Y_1", "gender", "Z_a", "Z_b", "Y",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let g = detect_groups(&names);
        // Y is a column already; Z_a / Z_b aren't numbered.
        assert_eq!(
            g,
            vec![
                (
                    "X1".to_owned(),
                    vec!["X1_1".to_owned(), "X1_2".to_owned(), "X1_3".to_owned()]
                ),
                ("X2".to_owned(), vec!["X2.1".to_owned(), "X2.2".to_owned()]),
            ]
        );
        assert_eq!(
            score_formula(&[1, 2, 27], 1, false),
            "=IF(COUNT(B2,C2,AB2)=3,SUM(B2,C2,AB2),\"\")"
        );
        assert_eq!(
            score_formula(&[0, 1], 9, true),
            "=IF(COUNT(A10,B10)=2,AVERAGE(A10,B10),\"\")"
        );
    }
}
