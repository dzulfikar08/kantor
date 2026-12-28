//! Sheets' tabs, as Excel's, plus Statistics (SPSS, SmartPLS and AMOS).

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Window, div};
use kantor_ui::i18n::tk;
use sheets_ui::ribbon::{self as app, Menu};
use sheets_ui::{Format, HAlign, SheetsView, VAlign};

use super::*;

fn is(view: &DocView, cx: &App, f: impl FnOnce(&SheetsView) -> bool) -> bool {
    match view {
        DocView::Sheets(v) => f(v.read(cx)),
        _ => false,
    }
}

/// The active cell's font and size in points, as text.
fn look(view: &DocView, cx: &App, f: fn((String, f32)) -> String) -> SharedString {
    match view {
        DocView::Sheets(v) => v.read(cx).font_look(cx).map(f).unwrap_or_default().into(),
        _ => SharedString::default(),
    }
}

/// One of Sheets' own menus.
fn menu(
    which: Menu,
    menu: PopupMenu,
    view: &DocView,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    match view {
        DocView::Sheets(v) => app::menu(which, menu, v, window, cx),
        _ => menu,
    }
}

fn draw(
    view: &DocView,
    cx: &mut App,
    f: fn(&Entity<SheetsView>, &mut App) -> AnyElement,
) -> AnyElement {
    match view {
        DocView::Sheets(v) => f(v, cx),
        _ => div().into_any_element(),
    }
}

/// A big button with a menu of commands.
fn menu_btn(size: Size, icon: Lucide, label: &'static str, titles: &[&'static str]) -> Item {
    let entries = titles
        .iter()
        .map(|&t| {
            if t.is_empty() {
                Entry::Sep
            } else {
                Entry::Cmd(t)
            }
        })
        .collect();
    btn(size, icon, label, Act::Menu(entries))
}

pub(super) fn tabs(ai: bool) -> Vec<TabDef> {
    vec![
        tab(
            tk("Home"),
            vec![
                clipboard(lit(
                    small(
                        Lucide::Paintbrush,
                        tk("Format Painter"),
                        "Format Painter (Sheets)",
                    ),
                    |v, cx| is(v, cx, |s| s.painter_on()),
                )),
                font(),
                alignment(),
                number(),
                group(
                    tk("Styles"),
                    Lucide::Highlighter,
                    5,
                    vec![
                        btn(
                            Size::Big,
                            Lucide::Highlighter,
                            tk("Conditional Formatting"),
                            Act::AppMenu(|m, v, w, cx| {
                                menu(Menu::ConditionalFormatting, m, v, w, cx)
                            }),
                        ),
                        big(Lucide::Table2, tk("Format as Table…"), "Format as Table…"),
                    ],
                ),
                cells(),
                editing(vec![btn(
                    Size::Small,
                    Lucide::ArrowDownAZ,
                    tk("Sort & Filter"),
                    Act::Menu(vec![
                        Entry::Cmd("Sort A to Z"),
                        Entry::Cmd("Sort Z to A"),
                        Entry::Cmd("Custom Sort…"),
                        Entry::Sep,
                        Entry::Cmd("Filter"),
                        Entry::Cmd("Clear Filters"),
                        Entry::Cmd("Reapply Filters"),
                    ]),
                )]),
            ],
        ),
        tab(tk("Insert"), insert()),
        tab(
            tk("Page Layout"),
            vec![group(
                tk("Page Setup"),
                Lucide::Settings2,
                2,
                vec![
                    big(Lucide::Settings2, tk("Page Setup…"), "Page Setup…"),
                    menu_btn(
                        Size::Big,
                        Lucide::Printer,
                        tk("Print Area"),
                        &["Set Print Area", "Clear Print Area"],
                    ),
                    menu_btn(
                        Size::Big,
                        Lucide::SeparatorHorizontal,
                        tk("Breaks"),
                        &[
                            "Insert Page Break",
                            "Remove Page Break",
                            "Reset All Page Breaks",
                        ],
                    ),
                ],
            )],
        ),
        tab(tk("Formulas"), formulas(ai)),
        tab(tk("Data"), data()),
        tab(tk("Statistics"), statistics()),
        tab(
            tk("Review"),
            vec![
                group(
                    tk("Proofing"),
                    Lucide::SpellCheck,
                    2,
                    vec![big(Lucide::SpellCheck, tk("Spelling…"), "Spelling…")],
                ),
                group(
                    tk("Notes"),
                    Lucide::StickyNote,
                    3,
                    vec![
                        big(Lucide::StickyNote, tk("New Note"), "New Note / Edit Note"),
                        big(Lucide::Trash, tk("Delete Note"), "Delete Note"),
                        small(Lucide::ChevronUp, tk("Previous Note"), "Previous Note"),
                        small(Lucide::ChevronDown, tk("Next Note"), "Next Note"),
                        small(Lucide::Eye, tk("Show All Notes"), "Show All Notes"),
                    ],
                ),
                versions(),
            ],
        ),
        tab(tk("View"), view()),
        TabDef {
            name: tk("Chart"),
            contextual: true,
            groups: vec![group(
                tk("Chart"),
                Lucide::ChartColumn,
                2,
                vec![
                    big(Lucide::ChartColumn, tk("Chart Panel"), "Chart Panel"),
                    big(Lucide::Move, tk("Move Chart…"), "Move Chart…"),
                ],
            )],
        },
    ]
}

fn font() -> Group {
    rows(
        tk("Font"),
        Lucide::Baseline,
        9,
        vec![
            Item::Combo {
                id: "ribbon-sheets-font",
                icon: Lucide::Type,
                label: tk("Font"),
                width: 112.,
                value: |v, cx| look(v, cx, |(font, _)| font),
                act: Act::At(|v, at, w, cx| {
                    if let DocView::Sheets(v) = v {
                        v.update(cx, |v, cx| v.open_font_menu_at(Some(at), w, cx));
                    }
                }),
            },
            Item::Combo {
                id: "ribbon-sheets-size",
                icon: Lucide::ALargeSmall,
                label: tk("Font size"),
                width: 46.,
                value: |v, cx| look(v, cx, |(_, pt)| format!("{pt}")),
                act: Act::At(|v, at, w, cx| {
                    if let DocView::Sheets(v) = v {
                        v.update(cx, |v, cx| v.open_font_size_menu_at(Some(at), w, cx));
                    }
                }),
            },
            icon(Lucide::AArrowUp, "Increase Font Size"),
            icon(Lucide::AArrowDown, "Decrease Font Size"),
        ],
        vec![
            lit(icon(Lucide::Bold, "Bold"), |v, cx| {
                is(v, cx, |s| s.format_on(Format::Bold, cx))
            }),
            lit(icon(Lucide::Italic, "Italic"), |v, cx| {
                is(v, cx, |s| s.format_on(Format::Italic, cx))
            }),
            lit(icon(Lucide::Underline, "Underline"), |v, cx| {
                is(v, cx, |s| s.format_on(Format::Underline, cx))
            }),
            lit(icon(Lucide::Strikethrough, "Strikethrough"), |v, cx| {
                is(v, cx, |s| s.format_on(Format::Strikethrough, cx))
            }),
            Item::Sep,
            btn(
                Size::Icon,
                Lucide::Grid2x2,
                tk("Borders"),
                Act::AppMenu(|m, v, w, cx| menu(Menu::Borders, m, v, w, cx)),
            ),
            Item::App {
                icon: Lucide::PaintBucket,
                label: tk("Fill Colour"),
                draw: |v, cx| draw(v, cx, app::fill_button),
                act: Act::Menu(vec![
                    Entry::Cmd("No Fill"),
                    Entry::Cmd("Fill: Light Yellow"),
                    Entry::Cmd("Fill: Light Blue"),
                    Entry::Cmd("Fill: Light Green"),
                    Entry::Cmd("Fill: Light Grey"),
                ]),
            },
            Item::App {
                icon: Lucide::Baseline,
                label: tk("Text Colour"),
                draw: |v, cx| draw(v, cx, app::text_color_button),
                act: Act::Menu(vec![
                    Entry::Cmd("Text Colour: Automatic"),
                    Entry::Cmd("Text Colour: Red"),
                    Entry::Cmd("Text Colour: Blue"),
                    Entry::Cmd("Text Colour: Green"),
                ]),
            },
        ],
    )
}

fn alignment() -> Group {
    rows(
        tk("Alignment"),
        Lucide::TextAlignStart,
        8,
        vec![
            lit(
                icon(Lucide::AlignVerticalJustifyStart, "Align Top"),
                |v, cx| is(v, cx, |s| s.format_on(Format::VAlign(VAlign::Top), cx)),
            ),
            lit(
                icon(Lucide::AlignVerticalJustifyCenter, "Align Middle"),
                |v, cx| is(v, cx, |s| s.format_on(Format::VAlign(VAlign::Center), cx)),
            ),
            lit(
                icon(Lucide::AlignVerticalJustifyEnd, "Align Bottom"),
                |v, cx| is(v, cx, |s| s.format_on(Format::VAlign(VAlign::Bottom), cx)),
            ),
            Item::Sep,
            lit(icon(Lucide::TextWrap, "Wrap Text"), |v, cx| {
                is(v, cx, |s| s.format_on(Format::Wrap, cx))
            }),
        ],
        vec![
            lit(icon(Lucide::TextAlignStart, "Align Left"), |v, cx| {
                is(v, cx, |s| s.format_on(Format::Align(HAlign::Left), cx))
            }),
            lit(icon(Lucide::TextAlignCenter, "Align Center"), |v, cx| {
                is(v, cx, |s| s.format_on(Format::Align(HAlign::Center), cx))
            }),
            lit(icon(Lucide::TextAlignEnd, "Align Right"), |v, cx| {
                is(v, cx, |s| s.format_on(Format::Align(HAlign::Right), cx))
            }),
            Item::Sep,
            lit(
                icon(Lucide::TableCellsMerge, "Merge & Center / Unmerge"),
                |v, cx| is(v, cx, |s| s.format_on(Format::Merge, cx)),
            ),
        ],
    )
}

fn number() -> Group {
    rows(
        tk("Number"),
        Lucide::Percent,
        7,
        vec![Item::Combo {
            id: "ribbon-number-format",
            icon: Lucide::Hash,
            label: tk("Number format"),
            width: 112.,
            value: |v, cx| match v {
                DocView::Sheets(v) => app::number_format_label(v, cx),
                _ => SharedString::default(),
            },
            act: Act::AppMenu(|m, v, w, cx| menu(Menu::NumberFormat, m, v, w, cx)),
        }],
        vec![
            icon(Lucide::Banknote, "Format as Rupiah"),
            icon(Lucide::DollarSign, "Format as Dollars"),
            icon(Lucide::Percent, "Format as Percent"),
            icon(Lucide::CalendarDays, "Format as Date"),
        ],
    )
}

fn cells() -> Group {
    group(
        tk("Cells"),
        Lucide::Table,
        4,
        vec![
            menu_btn(
                Size::Small,
                Lucide::BetweenHorizontalEnd,
                tk("Insert"),
                &[
                    "Insert Row Above",
                    "Insert Row Below",
                    "Insert Column Left",
                    "Insert Column Right",
                    "",
                    "Insert Sheet",
                ],
            ),
            menu_btn(
                Size::Small,
                Lucide::Trash,
                tk("Delete"),
                &["Delete Rows", "Delete Columns", "", "Delete Sheet"],
            ),
            menu_btn(
                Size::Small,
                Lucide::Settings2,
                tk("Format"),
                &[
                    "Row Height…",
                    "Autofit Row Height",
                    "Autofit Column Width",
                    "Standard Column Width",
                    "",
                    "Hide Rows",
                    "Unhide Rows",
                    "Hide Columns",
                    "Unhide Columns",
                    "",
                    "Rename Sheet",
                    "Move or Copy Sheet…",
                    "Tab Color…",
                    "Hide Sheet",
                    "Unhide Sheet…",
                ],
            ),
        ],
    )
}

fn insert() -> Vec<Group> {
    vec![
        group(
            tk("Tables"),
            Lucide::Table2,
            3,
            vec![
                menu_btn(
                    Size::Big,
                    Lucide::TableProperties,
                    tk("PivotTable"),
                    &[
                        "Insert PivotTable…",
                        "PivotTable Fields",
                        "PivotTable Styles…",
                        "Insert Calculated Field…",
                        "",
                        "Refresh PivotTable",
                        "Refresh All PivotTables",
                        "",
                        "Delete PivotTable",
                    ],
                ),
                menu_btn(
                    Size::Big,
                    Lucide::Table2,
                    tk("Table"),
                    &[
                        "Format as Table…",
                        "Table Design",
                        "New Table Style…",
                        "Convert Table to Range",
                    ],
                ),
            ],
        ),
        group(
            tk("Charts"),
            Lucide::ChartColumn,
            3,
            vec![
                big(Lucide::ChartColumn, tk("Column Chart"), "Insert Chart"),
                big(Lucide::ChartLine, tk("Line Chart"), "Insert Line Chart"),
                big(Lucide::ChartPie, tk("Pie Chart"), "Insert Pie Chart"),
            ],
        ),
        group(
            tk("Sparklines"),
            Lucide::ChartSpline,
            2,
            vec![
                big(Lucide::ChartSpline, tk("Sparkline"), "Insert Sparkline…"),
                menu_btn(
                    Size::Small,
                    Lucide::ChartSpline,
                    tk("Edit"),
                    &[
                        "Edit Sparkline…",
                        "Clear Sparklines",
                        "Clear Sparkline Groups",
                    ],
                ),
            ],
        ),
        group(
            tk("Illustrations"),
            Lucide::Shapes,
            2,
            vec![btn(
                Size::Big,
                Lucide::Shapes,
                tk("Shapes"),
                Act::AppMenu(|m, v, w, cx| menu(Menu::Shapes, m, v, w, cx)),
            )],
        ),
        group(
            tk("Filters"),
            Lucide::ListFilter,
            2,
            vec![
                big(Lucide::ListFilter, tk("Slicer"), "Insert Slicer…"),
                big(Lucide::CalendarRange, tk("Timeline"), "Insert Timeline…"),
            ],
        ),
        group(
            tk("Notes"),
            Lucide::StickyNote,
            1,
            vec![big(
                Lucide::StickyNote,
                tk("New Note"),
                "New Note / Edit Note",
            )],
        ),
    ]
}

fn formulas(ai: bool) -> Vec<Group> {
    let mut groups = vec![group(
        tk("Functions"),
        Lucide::Sigma,
        3,
        vec![
            big(Lucide::Sigma, tk("AutoSum"), "AutoSum"),
            big(
                Lucide::SquareFunction,
                tk("Insert Function…"),
                "Insert Function…",
            ),
            menu_btn(
                Size::Small,
                Lucide::Sigma,
                tk("Other Totals"),
                &[
                    "AutoSum: Average",
                    "AutoSum: Count Numbers",
                    "AutoSum: Max",
                    "AutoSum: Min",
                ],
            ),
        ],
    )];
    if ai {
        groups.push(group(
            tk("Paparan AI"),
            Lucide::Sparkles,
            2,
            vec![
                big(
                    Lucide::Sparkles,
                    tk("Ask AI for a Formula…"),
                    "Ask AI for a Formula…",
                ),
                big(
                    Lucide::MessageCircleQuestionMark,
                    tk("Explain This Formula"),
                    "Explain This Formula",
                ),
            ],
        ));
    }
    groups.push(group(
        tk("Calculation"),
        Lucide::Calculator,
        2,
        vec![
            big(Lucide::Calculator, tk("Calculate Now"), "Calculate Now"),
            menu_btn(
                Size::Big,
                Lucide::Settings2,
                tk("Calculation Options"),
                &["Automatic Calculation", "Manual Calculation"],
            ),
        ],
    ));
    groups
}

fn data() -> Vec<Group> {
    vec![
        group(
            tk("Sort & Filter"),
            Lucide::Funnel,
            3,
            vec![
                big(Lucide::ArrowDownAZ, tk("Sort A to Z"), "Sort A to Z"),
                big(Lucide::ArrowUpAZ, tk("Sort Z to A"), "Sort Z to A"),
                big(Lucide::Funnel, tk("Filter"), "Filter"),
                small(Lucide::ArrowUpDown, tk("Custom Sort…"), "Custom Sort…"),
                small(Lucide::FunnelX, tk("Clear Filters"), "Clear Filters"),
                small(Lucide::RefreshCw, tk("Reapply Filters"), "Reapply Filters"),
            ],
        ),
        group(
            tk("Data Tools"),
            Lucide::ListChecks,
            2,
            vec![menu_btn(
                Size::Big,
                Lucide::ListChecks,
                tk("Data Validation"),
                &[
                    "Data Validation…",
                    "Circle Invalid Data",
                    "Clear Validation Circles",
                    "",
                    "Pick From Validation List",
                ],
            )],
        ),
        group(
            tk("PivotTables"),
            Lucide::RefreshCw,
            2,
            vec![menu_btn(
                Size::Big,
                Lucide::RefreshCw,
                tk("Refresh"),
                &["Refresh All PivotTables", "Refresh PivotTable"],
            )],
        ),
        group(
            tk("Survey"),
            Lucide::ClipboardList,
            2,
            vec![
                menu_btn(
                    Size::Big,
                    Lucide::ClipboardList,
                    tk("Import Questionnaire"),
                    &["Import Questionnaire…", "Import Questionnaire from File…"],
                ),
                small(
                    Lucide::ArrowLeftRight,
                    tk("Recode Likert Answers…"),
                    "Recode Likert Answers…",
                ),
                small(
                    Lucide::Plus,
                    tk("Compute Total Score…"),
                    "Compute Total Score…",
                ),
            ],
        ),
    ]
}

fn statistics() -> Vec<Group> {
    vec![
        group(
            tk("Explore"),
            Lucide::ChartNoAxesCombined,
            2,
            vec![
                small(
                    Lucide::ChartNoAxesCombined,
                    tk("Descriptives…"),
                    "Descriptives…",
                ),
                small(Lucide::Hash, tk("Frequencies…"), "Frequencies…"),
                small(
                    Lucide::ChartSpline,
                    tk("Normality Test…"),
                    "Normality Test…",
                ),
            ],
        ),
        group(
            tk("Instrument"),
            Lucide::BadgeCheck,
            4,
            vec![
                big(Lucide::BadgeCheck, tk("Validity Test…"), "Validity Test…"),
                big(
                    Lucide::ShieldCheck,
                    tk("Reliability Test…"),
                    "Reliability Test…",
                ),
            ],
        ),
        group(
            tk("Relationships"),
            Lucide::TrendingUp,
            3,
            vec![
                big(
                    Lucide::ChartScatter,
                    tk("Correlation"),
                    "Bivariate Correlation…",
                ),
                menu_btn(
                    Size::Big,
                    Lucide::TrendingUp,
                    tk("Regression"),
                    &["Linear Regression…", "Binary Logistic Regression…"],
                ),
                small(
                    Lucide::ListChecks,
                    tk("Classical Assumptions"),
                    "Classical Assumption Tests (Uji Asumsi Klasik)…",
                ),
                small(Lucide::Grid3x3, tk("Crosstabs"), "Crosstabs (Chi-Square)…"),
                menu_btn(
                    Size::Small,
                    Lucide::GitFork,
                    tk("Mediation & Moderation"),
                    &[
                        "Mediation (PROCESS Model 4)…",
                        "Moderation (PROCESS Model 1)…",
                    ],
                ),
            ],
        ),
        group(
            tk("Compare Groups"),
            Lucide::Scale,
            2,
            vec![
                menu_btn(
                    Size::Big,
                    Lucide::Scale,
                    tk("T Tests"),
                    &[
                        "One-Sample T Test…",
                        "Independent-Samples T Test…",
                        "Paired-Samples T Test…",
                    ],
                ),
                menu_btn(
                    Size::Big,
                    Lucide::Layers,
                    tk("ANOVA"),
                    &[
                        "One-Way ANOVA…",
                        "Two-Way ANOVA…",
                        "Repeated Measures ANOVA…",
                    ],
                ),
                menu_btn(
                    Size::Big,
                    Lucide::ListOrdered,
                    tk("Nonparametric Tests"),
                    &[
                        "Mann-Whitney U Test…",
                        "Wilcoxon Signed-Rank Test…",
                        "Kruskal-Wallis Test…",
                    ],
                ),
            ],
        ),
        group(
            tk("Models"),
            Lucide::Workflow,
            4,
            vec![
                menu_btn(
                    Size::Big,
                    Lucide::Workflow,
                    tk("PLS-SEM"),
                    &["PLS-SEM…", "Open PLS-SEM Model…"],
                ),
                big(Lucide::Network, tk("CB-SEM"), "CB-SEM (AMOS)…"),
                big(Lucide::Combine, tk("Factor Analysis…"), "Factor Analysis…"),
            ],
        ),
        group(
            tk("Results"),
            Lucide::FileChartColumn,
            3,
            vec![big(
                Lucide::FileChartColumn,
                tk("Show Output"),
                "Show Output",
            )],
        ),
    ]
}

fn view() -> Vec<Group> {
    vec![
        group(
            tk("Workbook Views"),
            Lucide::Grid3x3,
            2,
            vec![
                lit(
                    big(Lucide::Grid3x3, tk("Normal"), "Normal View"),
                    |v, cx| is(v, cx, |s| !s.shows_page_breaks(cx)),
                ),
                lit(
                    big(
                        Lucide::SeparatorHorizontal,
                        tk("Page Break Preview"),
                        "Page Break Preview",
                    ),
                    |v, cx| is(v, cx, |s| s.shows_page_breaks(cx)),
                ),
            ],
        ),
        show(vec![]),
        group(
            tk("Zoom"),
            Lucide::ZoomIn,
            2,
            vec![
                big(Lucide::ZoomIn, tk("Zoom…"), "Zoom…"),
                big(Lucide::Scan, tk("Zoom to 100%"), "Zoom to 100%"),
                big(
                    Lucide::Maximize,
                    tk("Zoom to Selection"),
                    "Zoom to Selection",
                ),
            ],
        ),
        group(
            tk("Panes"),
            Lucide::Snowflake,
            3,
            vec![menu_btn(
                Size::Big,
                Lucide::Snowflake,
                tk("Freeze Panes"),
                &[
                    "Freeze Panes",
                    "Freeze Top Row",
                    "Freeze First Column",
                    "",
                    "Unfreeze Panes",
                ],
            )],
        ),
        window_group(),
        group(
            tk("Macros"),
            Lucide::Play,
            2,
            vec![
                big(Lucide::Play, tk("Macros…"), "Macros…"),
                big(Lucide::Code, tk("Macro Editor"), "Macro Editor"),
            ],
        ),
    ]
}
