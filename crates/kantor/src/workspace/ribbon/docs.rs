//! Docs' tabs, as Word's, plus Thesis.

use docs_engine::{Align, ListKind, Toggle};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{App, Pixels, Point, SharedString, Window};
use kantor_ui::i18n::tk;

use super::*;

fn doc<R>(view: &DocView, cx: &App, f: impl FnOnce(&docs_ui::DocsView) -> R) -> Option<R> {
    match view {
        DocView::Docs(v) => Some(f(v.read(cx))),
        _ => None,
    }
}

fn is(view: &DocView, cx: &App, f: impl FnOnce(&docs_ui::DocsView) -> bool) -> bool {
    doc(view, cx, f).unwrap_or(false)
}

fn table_picker(view: &DocView, at: Point<Pixels>, _: &mut Window, cx: &mut App) {
    if let DocView::Docs(v) = view {
        v.update(cx, |v, cx| v.toggle_table_picker(at, cx));
    }
}

/// What the selected text looks like, as text (blank while it is mixed).
fn look(view: &DocView, cx: &App, f: fn(docs_ui::CharLook) -> Option<String>) -> SharedString {
    doc(view, cx, |d| f(d.char_look()))
        .flatten()
        .unwrap_or_default()
        .into()
}

fn font_menu(view: &DocView, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if let DocView::Docs(v) = view {
        v.update(cx, |v, cx| v.open_font_menu_at(Some(at), window, cx));
    }
}

fn size_menu(view: &DocView, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if let DocView::Docs(v) = view {
        v.update(cx, |v, cx| v.open_size_menu_at(Some(at), window, cx));
    }
}

fn color_menu(view: &DocView, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if let DocView::Docs(v) = view {
        v.update(cx, |v, cx| v.open_text_color_menu_at(Some(at), window, cx));
    }
}

fn highlight_menu(view: &DocView, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if let DocView::Docs(v) = view {
        v.update(cx, |v, cx| v.open_highlight_menu_at(Some(at), window, cx));
    }
}

pub(super) fn tabs(ai: bool) -> Vec<TabDef> {
    let mut review = vec![group(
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
    )];
    if ai {
        review.push(group(
            tk("Paparan AI"),
            Lucide::Sparkles,
            2,
            vec![big(
                Lucide::Sparkles,
                tk("Rewrite"),
                "Rewrite / Translate Selection…",
            )],
        ));
    }
    review.extend([
        group(
            tk("Comments"),
            Lucide::MessageSquarePlus,
            2,
            vec![
                big(Lucide::MessageSquarePlus, tk("New Comment"), "New Comment"),
                big(
                    Lucide::MessagesSquare,
                    tk("Show Comments"),
                    "Show or Hide Comments",
                ),
            ],
        ),
        group(
            tk("Tracking"),
            Lucide::FilePen,
            3,
            vec![lit(
                big(Lucide::FilePen, tk("Track Changes"), "Track Changes"),
                |v, cx| is(v, cx, |d| d.tracking_changes()),
            )],
        ),
        group(
            tk("Changes"),
            Lucide::Check,
            3,
            vec![
                btn(
                    Size::Big,
                    Lucide::Check,
                    tk("Accept"),
                    Act::Menu(vec![
                        Entry::Cmd("Accept Tracked Change"),
                        Entry::Cmd("Accept All Tracked Changes"),
                    ]),
                ),
                btn(
                    Size::Big,
                    Lucide::X,
                    tk("Reject"),
                    Act::Menu(vec![
                        Entry::Cmd("Reject Tracked Change"),
                        Entry::Cmd("Reject All Tracked Changes"),
                    ]),
                ),
                small(Lucide::ChevronUp, tk("Previous"), "Previous Tracked Change"),
                small(Lucide::ChevronDown, tk("Next"), "Next Tracked Change"),
            ],
        ),
        versions(),
    ]);
    vec![
        tab(
            tk("Home"),
            vec![
                clipboard(lit(
                    small(
                        Lucide::Paintbrush,
                        tk("Format Painter"),
                        "Format Painter (Docs)",
                    ),
                    |v, cx| is(v, cx, |d| d.painter_on()),
                )),
                font(),
                paragraph(),
                group(tk("Styles"), Lucide::Pilcrow, 4, vec![Item::Styles]),
                editing(vec![]),
            ],
        ),
        tab(
            tk("Insert"),
            vec![
                group(
                    tk("Tables"),
                    Lucide::Table,
                    3,
                    vec![btn(
                        Size::Big,
                        Lucide::Table,
                        tk("Table"),
                        Act::At(table_picker),
                    )],
                ),
                group(
                    tk("Illustrations"),
                    Lucide::Image,
                    3,
                    vec![big(Lucide::Image, tk("Picture"), "Insert Picture…")],
                ),
                group(
                    tk("Comments"),
                    Lucide::MessageSquarePlus,
                    1,
                    vec![big(
                        Lucide::MessageSquarePlus,
                        tk("New Comment"),
                        "New Comment",
                    )],
                ),
                group(
                    tk("Header & Footer"),
                    Lucide::PanelTop,
                    2,
                    vec![
                        big(
                            Lucide::PanelTop,
                            tk("Header and Footer"),
                            "Header and Footer…",
                        ),
                        btn(
                            Size::Big,
                            Lucide::Hash,
                            tk("Page Numbers"),
                            Act::Menu(vec![
                                Entry::Cmd("Add Page Numbers"),
                                Entry::Cmd("Format Page Numbers…"),
                                Entry::Cmd("Insert Page Number Field"),
                            ]),
                        ),
                    ],
                ),
                group(
                    tk("Links"),
                    Lucide::Link,
                    2,
                    vec![
                        small(Lucide::Bookmark, tk("Bookmark"), "Insert Bookmark…"),
                        small(
                            Lucide::Link,
                            tk("Cross-reference"),
                            "Insert Cross-reference…",
                        ),
                    ],
                ),
                group(
                    tk("Text"),
                    Lucide::Braces,
                    1,
                    vec![btn(
                        Size::Big,
                        Lucide::Braces,
                        tk("Field"),
                        Act::Menu(vec![
                            Entry::Cmd("Insert Field…"),
                            Entry::Cmd("Update Field"),
                            Entry::Cmd("Show Field Codes"),
                        ]),
                    )],
                ),
                group(
                    tk("Symbols"),
                    Lucide::Sigma,
                    2,
                    vec![big(Lucide::Sigma, tk("Equation"), "Insert Equation")],
                ),
            ],
        ),
        tab(tk("Layout"), layout()),
        tab(
            tk("References"),
            vec![
                group(
                    tk("Table of Contents"),
                    Lucide::RefreshCw,
                    2,
                    vec![big(
                        Lucide::RefreshCw,
                        tk("Update Contents"),
                        "Update Table of Contents",
                    )],
                ),
                group(
                    tk("Footnotes"),
                    Lucide::Superscript,
                    2,
                    vec![
                        big(
                            Lucide::Superscript,
                            tk("Insert Footnote"),
                            "Insert Footnote",
                        ),
                        small(
                            Lucide::ArrowDownToLine,
                            tk("Insert Endnote"),
                            "Insert Endnote",
                        ),
                        small(Lucide::Pencil, tk("Edit Note"), "Edit Footnote or Endnote"),
                        small(
                            Lucide::Trash,
                            tk("Delete Note"),
                            "Delete Footnote or Endnote",
                        ),
                    ],
                ),
                group(
                    tk("Citations"),
                    Lucide::Quote,
                    3,
                    vec![
                        big(Lucide::Quote, tk("Insert Citation…"), "Insert Citation…"),
                        big(
                            Lucide::Library,
                            tk("Insert Bibliography"),
                            "Insert Bibliography",
                        ),
                        small(Lucide::Palette, tk("Citation Style…"), "Citation Style…"),
                        small(
                            Lucide::FolderInput,
                            tk("Import Sources…"),
                            "Import Sources…",
                        ),
                        small(
                            Lucide::RefreshCw,
                            tk("Refresh Citations"),
                            "Refresh Citations",
                        ),
                    ],
                ),
            ],
        ),
        tab(tk("Thesis"), thesis()),
        tab(tk("Mailings"), mailings()),
        tab(tk("Review"), review),
        tab(
            tk("View"),
            vec![
                show(vec![lit(
                    small(Lucide::Ruler, tk("Ruler"), "Toggle Ruler"),
                    |_, cx| docs_ui::ruler_visible(cx),
                )]),
                group(
                    tk("Zoom"),
                    Lucide::ZoomIn,
                    2,
                    vec![
                        big(Lucide::ZoomIn, tk("Zoom In"), "Zoom In"),
                        big(Lucide::ZoomOut, tk("Zoom Out"), "Zoom Out"),
                        big(Lucide::Scan, tk("Actual Size"), "Actual Size"),
                    ],
                ),
                window_group(),
            ],
        ),
        TabDef {
            name: tk("Table"),
            contextual: true,
            groups: table(),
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
                id: "ribbon-docs-font",
                icon: Lucide::Type,
                label: tk("Font"),
                width: 118.,
                value: |v, cx| look(v, cx, |l| l.font),
                act: Act::At(font_menu),
            },
            Item::Combo {
                id: "ribbon-docs-size",
                icon: Lucide::ALargeSmall,
                label: tk("Font size"),
                width: 46.,
                value: |v, cx| look(v, cx, |l| l.size_pt.map(|s| format!("{s}"))),
                act: Act::At(size_menu),
            },
            icon(Lucide::AArrowUp, "Larger Font (Docs)"),
            icon(Lucide::AArrowDown, "Smaller Font (Docs)"),
            icon(Lucide::RemoveFormatting, "Clear Formatting (Docs)"),
        ],
        vec![
            lit(icon(Lucide::Bold, "Bold"), |v, cx| {
                is(v, cx, |d| d.is_on(Toggle::Bold))
            }),
            lit(icon(Lucide::Italic, "Italic"), |v, cx| {
                is(v, cx, |d| d.is_on(Toggle::Italic))
            }),
            lit(icon(Lucide::Underline, "Underline"), |v, cx| {
                is(v, cx, |d| d.is_on(Toggle::Underline))
            }),
            lit(
                icon(Lucide::Strikethrough, "Strikethrough (Docs)"),
                |v, cx| is(v, cx, |d| d.char_look().strike),
            ),
            Item::Sep,
            btn(
                Size::Icon,
                Lucide::Highlighter,
                tk("Highlight…"),
                Act::At(highlight_menu),
            ),
            btn(
                Size::Icon,
                Lucide::Baseline,
                tk("Text Colour…"),
                Act::At(color_menu),
            ),
        ],
    )
}

fn paragraph() -> Group {
    rows(
        tk("Paragraph"),
        Lucide::TextAlignStart,
        8,
        vec![
            lit(icon(Lucide::List, "Bulleted List"), |v, cx| {
                is(v, cx, |d| d.current_list() == Some(ListKind::Bullet))
            }),
            lit(icon(Lucide::ListOrdered, "Numbered List"), |v, cx| {
                is(v, cx, |d| d.current_list() == Some(ListKind::Numbered))
            }),
            Item::Sep,
            icon(Lucide::ListIndentDecrease, "Decrease List Level"),
            icon(Lucide::ListIndentIncrease, "Increase List Level"),
        ],
        vec![
            lit(icon(Lucide::TextAlignStart, "Align Left"), |v, cx| {
                is(v, cx, |d| d.current_align() == Align::Left)
            }),
            lit(icon(Lucide::TextAlignCenter, "Align Center"), |v, cx| {
                is(v, cx, |d| d.current_align() == Align::Center)
            }),
            lit(icon(Lucide::TextAlignEnd, "Align Right"), |v, cx| {
                is(v, cx, |d| d.current_align() == Align::Right)
            }),
            lit(icon(Lucide::TextAlignJustify, "Justify"), |v, cx| {
                is(v, cx, |d| d.current_align() == Align::Justify)
            }),
        ],
    )
}

fn layout() -> Vec<Group> {
    vec![
        group(
            tk("Page Setup"),
            Lucide::FileText,
            3,
            vec![
                btn(
                    Size::Big,
                    Lucide::SquareDashed,
                    tk("Margins"),
                    Act::Menu(vec![
                        Entry::Named(tk("Normal"), "Margins: Normal"),
                        Entry::Named(tk("Narrow"), "Margins: Narrow"),
                        Entry::Named(tk("Moderate"), "Margins: Moderate"),
                        Entry::Named(tk("Wide"), "Margins: Wide"),
                        Entry::Sep,
                        Entry::Named(tk("Custom Margins…"), "Page Setup…"),
                    ]),
                ),
                btn(
                    Size::Big,
                    Lucide::File,
                    tk("Orientation"),
                    Act::Menu(vec![
                        Entry::Named(tk("Portrait"), "Orientation: Portrait"),
                        Entry::Named(tk("Landscape"), "Orientation: Landscape"),
                    ]),
                ),
                btn(
                    Size::Big,
                    Lucide::Ruler,
                    tk("Paper Size"),
                    Act::Menu(vec![
                        Entry::Cmd("Paper Size: A4"),
                        Entry::Cmd("Paper Size: F4 / Folio"),
                        Entry::Cmd("Paper Size: Letter"),
                        Entry::Cmd("Paper Size: Legal"),
                        Entry::Cmd("Paper Size: A5"),
                    ]),
                ),
                btn(
                    Size::Big,
                    Lucide::Columns2,
                    tk("Columns"),
                    Act::Menu(vec![
                        Entry::Named(tk("One"), "Columns: One"),
                        Entry::Named(tk("Two"), "Columns: Two"),
                        Entry::Named(tk("Three"), "Columns: Three"),
                        Entry::Named(tk("Left"), "Columns: Left"),
                        Entry::Named(tk("Right"), "Columns: Right"),
                        Entry::Sep,
                        Entry::Cmd("More Columns…"),
                    ]),
                ),
                small(
                    Lucide::SeparatorHorizontal,
                    tk("Section Break"),
                    "Insert Section Break (Next Page)",
                ),
                small(
                    Lucide::SeparatorVertical,
                    tk("Column Break"),
                    "Insert Column Break",
                ),
                small(Lucide::Settings2, tk("Page Setup…"), "Page Setup…"),
            ],
        ),
        group(
            tk("Paragraph"),
            Lucide::MoveHorizontal,
            1,
            vec![big(Lucide::MoveHorizontal, tk("Tabs…"), "Tabs…")],
        ),
    ]
}

fn thesis() -> Vec<Group> {
    vec![
        group(
            tk("Create"),
            Lucide::GraduationCap,
            2,
            vec![btn(
                Size::Big,
                Lucide::GraduationCap,
                tk("New Thesis"),
                Act::Menu(vec![
                    Entry::Cmd("New Thesis (Skripsi)…"),
                    Entry::Cmd("New Thesis (Tesis)…"),
                    Entry::Cmd("New Thesis (English)…"),
                ]),
            )],
        ),
        group(
            tk("Format"),
            Lucide::ListChecks,
            3,
            vec![
                big(
                    Lucide::ListChecks,
                    tk("Check Format"),
                    "Check Thesis Format",
                ),
                big(
                    Lucide::WandSparkles,
                    tk("Apply Format"),
                    "Apply Thesis Format",
                ),
                small(Lucide::Settings2, tk("Thesis Format…"), "Thesis Format…"),
                small(
                    Lucide::FileText,
                    tk("Title Page Details…"),
                    "Title Page Details…",
                ),
            ],
        ),
        group(
            tk("Defense"),
            Lucide::Presentation,
            2,
            vec![big(
                Lucide::Presentation,
                tk("Defense Slides"),
                "Make Defense Slides…",
            )],
        ),
    ]
}

fn mailings() -> Vec<Group> {
    vec![
        group(
            tk("Start Mail Merge"),
            Lucide::Mail,
            3,
            vec![
                lit(
                    big(Lucide::Mail, tk("Mail Merge"), "Mailings (Mail Merge)"),
                    |v, cx| is(v, cx, |d| d.mailings_open()),
                ),
                big(
                    Lucide::Users,
                    tk("Select Recipients…"),
                    "Select Recipients…",
                ),
            ],
        ),
        group(
            tk("Write & Insert Fields"),
            Lucide::MapPin,
            2,
            vec![
                big(Lucide::MapPin, tk("Address Block…"), "Address Block…"),
                big(Lucide::Hand, tk("Greeting Line…"), "Greeting Line…"),
                small(
                    Lucide::Highlighter,
                    tk("Highlight Merge Fields"),
                    "Highlight Merge Fields",
                ),
                small(Lucide::Shuffle, tk("Match Fields…"), "Match Fields…"),
            ],
        ),
        group(
            tk("Preview"),
            Lucide::Eye,
            1,
            vec![big(Lucide::Eye, tk("Preview Results"), "Preview Results")],
        ),
        group(
            tk("Finish"),
            Lucide::CircleCheck,
            2,
            vec![btn(
                Size::Big,
                Lucide::CircleCheck,
                tk("Finish & Merge"),
                Act::Menu(vec![
                    Entry::Cmd("Finish & Merge: Edit Individual Documents"),
                    Entry::Cmd("Finish & Merge: Save as PDF, One per Recipient…"),
                ]),
            )],
        ),
    ]
}

fn table() -> Vec<Group> {
    vec![
        group(
            tk("Rows & Columns"),
            Lucide::Table,
            3,
            vec![
                big(
                    Lucide::ArrowUpToLine,
                    tk("Insert Row Above"),
                    "Insert Row Above",
                ),
                big(
                    Lucide::ArrowDownToLine,
                    tk("Insert Row Below"),
                    "Insert Row Below",
                ),
                big(
                    Lucide::ArrowLeftToLine,
                    tk("Insert Column Left"),
                    "Insert Column Left",
                ),
                big(
                    Lucide::ArrowRightToLine,
                    tk("Insert Column Right"),
                    "Insert Column Right",
                ),
                btn(
                    Size::Big,
                    Lucide::Trash,
                    tk("Delete"),
                    Act::Menu(vec![
                        Entry::Cmd("Delete Row"),
                        Entry::Cmd("Delete Column"),
                        Entry::Cmd("Delete Table"),
                    ]),
                ),
            ],
        ),
        group(
            tk("Merge"),
            Lucide::TableCellsMerge,
            2,
            vec![
                big(Lucide::TableCellsMerge, tk("Merge Cells"), "Merge Cells"),
                big(Lucide::TableCellsSplit, tk("Split Cells…"), "Split Cells…"),
            ],
        ),
        group(
            tk("Table"),
            Lucide::Settings2,
            2,
            vec![big(
                Lucide::Settings2,
                tk("Table Properties…"),
                "Table Properties…",
            )],
        ),
    ]
}
