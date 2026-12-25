//! Slides' tabs, as PowerPoint's. Design, Transitions and Animations are
//! left out: Kantor keeps those but can't edit them yet.

use docs_engine::Toggle;
use gpui_kit::App;
use gpui_kit::assets::IconName as Lucide;
use kantor_ui::i18n::tk;
use slides_ui::SlidesView;

use super::*;

fn is(view: &DocView, cx: &App, f: impl FnOnce(&SlidesView) -> bool) -> bool {
    match view {
        DocView::Slides(v) => f(v.read(cx)),
        _ => false,
    }
}

fn align_is(view: &DocView, cx: &App, align: slides_engine::Align) -> bool {
    is(view, cx, |v| {
        v.text_look().and_then(|l| l.align) == Some(align)
    })
}

pub(super) fn tabs() -> Vec<TabDef> {
    vec![
        tab(
            tk("Home"),
            vec![
                clipboard(small(
                    Lucide::Paintbrush,
                    tk("Format Painter"),
                    "Format Painter (Slides)",
                )),
                group(
                    tk("Slides"),
                    Lucide::SquarePlus,
                    5,
                    vec![
                        big(Lucide::SquarePlus, tk("New Slide"), "New Slide"),
                        small(Lucide::CopyPlus, tk("Duplicate Slide"), "Duplicate Slide"),
                        small(Lucide::Trash, tk("Delete Slide"), "Delete Slide"),
                        btn(
                            Size::Small,
                            Lucide::ArrowUpDown,
                            tk("Move"),
                            Act::Menu(vec![
                                Entry::Cmd("Move Slide Up"),
                                Entry::Cmd("Move Slide Down"),
                            ]),
                        ),
                    ],
                ),
                font(),
                paragraph(),
                drawing(),
                editing(vec![]),
            ],
        ),
        tab(
            tk("Insert"),
            vec![
                group(
                    tk("Slides"),
                    Lucide::SquarePlus,
                    2,
                    vec![big(Lucide::SquarePlus, tk("New Slide"), "New Slide")],
                ),
                group(
                    tk("Images"),
                    Lucide::Image,
                    2,
                    vec![big(Lucide::Image, tk("Picture"), "Insert Picture…")],
                ),
                group(
                    tk("Illustrations"),
                    Lucide::Shapes,
                    2,
                    vec![
                        big(Lucide::Square, tk("Rectangle"), "Insert Rectangle"),
                        big(Lucide::Circle, tk("Ellipse"), "Insert Ellipse"),
                    ],
                ),
                group(
                    tk("Text"),
                    Lucide::Type,
                    2,
                    vec![big(Lucide::Type, tk("Text Box"), "Insert Text Box")],
                ),
                group(
                    tk("Symbols"),
                    Lucide::Sigma,
                    2,
                    vec![big(Lucide::Sigma, tk("Equation"), "Insert Equation")],
                ),
            ],
        ),
        tab(
            tk("Slide Show"),
            vec![group(
                tk("Start Slide Show"),
                Lucide::Play,
                2,
                vec![
                    big(Lucide::Play, tk("From Beginning"), "Present"),
                    big(
                        Lucide::StepForward,
                        tk("From This Slide"),
                        "Present From This Slide",
                    ),
                    big(
                        Lucide::Monitor,
                        tk("Presenter View"),
                        "Present in Presenter View",
                    ),
                ],
            )],
        ),
        tab(
            tk("Review"),
            vec![
                group(
                    tk("Proofing"),
                    Lucide::SpellCheck,
                    1,
                    vec![lit(
                        big(
                            Lucide::SpellCheck,
                            tk("Spelling"),
                            "Check Spelling as You Type",
                        ),
                        |_, cx| kantor_ui::spelling::enabled(cx),
                    )],
                ),
                versions(),
            ],
        ),
        tab(
            tk("View"),
            vec![
                show(vec![lit(
                    small(
                        Lucide::NotebookText,
                        tk("Speaker Notes"),
                        "Toggle Speaker Notes",
                    ),
                    |v, cx| is(v, cx, |s| s.notes_shown()),
                )]),
                window_group(),
            ],
        ),
        TabDef {
            name: tk("Shape Format"),
            contextual: true,
            groups: vec![
                group(
                    tk("Shape Styles"),
                    Lucide::PaintBucket,
                    3,
                    vec![
                        big(Lucide::PaintBucket, tk("Shape Fill…"), "Shape Fill…"),
                        big(Lucide::PenLine, tk("Shape Outline…"), "Shape Outline…"),
                    ],
                ),
                group(
                    tk("Arrange"),
                    Lucide::Group,
                    2,
                    vec![
                        big(Lucide::Group, tk("Group"), "Group"),
                        big(Lucide::Ungroup, tk("Ungroup"), "Ungroup"),
                        big(Lucide::Combine, tk("Regroup"), "Regroup"),
                        big(Lucide::CopyPlus, tk("Duplicate Shape"), "Duplicate Shape"),
                    ],
                ),
                group(
                    tk("Data"),
                    Lucide::Table2,
                    2,
                    vec![big(
                        Lucide::Table2,
                        tk("Edit Data"),
                        "Edit Table or Chart Data…",
                    )],
                ),
                group(
                    tk("SmartArt"),
                    Lucide::Network,
                    1,
                    vec![
                        btn(
                            Size::Big,
                            Lucide::SquarePlus,
                            tk("Add Shape"),
                            Act::Menu(vec![
                                Entry::Cmd("Add Shape After"),
                                Entry::Cmd("Add Shape Before"),
                                Entry::Cmd("Add Assistant"),
                            ]),
                        ),
                        big(Lucide::Shapes, tk("Convert to Shapes"), "Convert to Shapes"),
                    ],
                ),
            ],
        },
    ]
}

fn font() -> Group {
    rows(
        tk("Font"),
        Lucide::Baseline,
        9,
        vec![
            icon(Lucide::AArrowUp, "Larger Font"),
            icon(Lucide::AArrowDown, "Smaller Font"),
            icon(Lucide::RemoveFormatting, "Clear Formatting"),
        ],
        vec![
            lit(icon(Lucide::Bold, "Bold"), |v, cx| {
                is(v, cx, |s| s.is_on(Toggle::Bold))
            }),
            lit(icon(Lucide::Italic, "Italic"), |v, cx| {
                is(v, cx, |s| s.is_on(Toggle::Italic))
            }),
            lit(icon(Lucide::Underline, "Underline"), |v, cx| {
                is(v, cx, |s| s.is_on(Toggle::Underline))
            }),
            lit(icon(Lucide::Strikethrough, "Strikethrough"), |v, cx| {
                is(v, cx, |s| s.text_look().is_some_and(|l| l.strike))
            }),
        ],
    )
}

fn paragraph() -> Group {
    use slides_engine::Align;
    rows(
        tk("Paragraph"),
        Lucide::TextAlignStart,
        8,
        vec![
            lit(icon(Lucide::List, "Bulleted List"), |v, cx| {
                is(v, cx, |s| s.is_list(false))
            }),
            lit(icon(Lucide::ListOrdered, "Numbered List"), |v, cx| {
                is(v, cx, |s| s.is_list(true))
            }),
        ],
        vec![
            lit(icon(Lucide::TextAlignStart, "Align Left"), |v, cx| {
                align_is(v, cx, Align::Left)
            }),
            lit(icon(Lucide::TextAlignCenter, "Align Center"), |v, cx| {
                align_is(v, cx, Align::Center)
            }),
            lit(icon(Lucide::TextAlignEnd, "Align Right"), |v, cx| {
                align_is(v, cx, Align::Right)
            }),
            lit(icon(Lucide::TextAlignJustify, "Justify"), |v, cx| {
                align_is(v, cx, Align::Justify)
            }),
        ],
    )
}

fn drawing() -> Group {
    group(
        tk("Drawing"),
        Lucide::Shapes,
        4,
        vec![
            btn(
                Size::Big,
                Lucide::Shapes,
                tk("Shapes"),
                Act::Menu(vec![
                    Entry::Named(tk("Text Box"), "Insert Text Box"),
                    Entry::Named(tk("Rectangle"), "Insert Rectangle"),
                    Entry::Named(tk("Ellipse"), "Insert Ellipse"),
                ]),
            ),
            small(Lucide::PaintBucket, tk("Shape Fill…"), "Shape Fill…"),
            small(Lucide::PenLine, tk("Shape Outline…"), "Shape Outline…"),
            btn(
                Size::Small,
                Lucide::Group,
                tk("Group"),
                Act::Menu(vec![
                    Entry::Cmd("Group"),
                    Entry::Cmd("Ungroup"),
                    Entry::Cmd("Regroup"),
                ]),
            ),
        ],
    )
}
