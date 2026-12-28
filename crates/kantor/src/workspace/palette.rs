//! The command palette (Ctrl+K): commands, the theme picker and the font picker
//! share one panel, like Voltrus Tools' palette modes.

use gpui_kit::component::input::{self, Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_core::fuzzy;
use kantor_theme::catalog::{self, Group, ThemeEntry, ThemeId};
use kantor_ui::components::kbd;
use kantor_ui::i18n::{self, fill, indonesian, t, t_dyn, tf, tk};
use kantor_ui::metrics::*;
use kantor_ui::ribbon::RibbonMode;
use kantor_ui::tokens;
use kantor_ui::tokens::Elevation;

use super::Workspace;
use super::doc::CommonFormat;
use crate::actions::*;
use crate::theme;
use sheets_ui::{
    AutoFn, BorderPreset, CalcMode, Format, GridCommand, NoteCommand, NumberFormat, TabCommand,
    VAlign,
};

/// A palette command.
pub(super) struct Command {
    pub(super) title: &'static str,
    pub(super) detail: &'static str,
    pub(super) keys: &'static str,
    pub(super) run: fn(&mut Workspace, &mut Window, &mut Context<Workspace>),
}

pub(super) const COMMANDS: &[Command] = &[
    Command {
        title: tk("New Spreadsheet"),
        detail: "Sheets",
        keys: "Ctrl N",
        run: |ws, window, cx| ws.new_spreadsheet(&NewSpreadsheet, window, cx),
    },
    Command {
        title: tk("New Document"),
        detail: "Docs",
        keys: "Ctrl Shift N",
        run: |ws, window, cx| ws.new_document(&NewDocument, window, cx),
    },
    Command {
        title: tk("New Thesis (Skripsi)…"),
        detail: tk(
            "Docs · template: title page, approval, preface, abstracts, contents, BAB I–V, bibliography, appendices",
        ),
        keys: "",
        run: |ws, window, cx| ws.new_thesis("skripsi", window, cx),
    },
    Command {
        title: tk("New Thesis (Tesis)…"),
        detail: tk("Docs · the master's thesis template, 1.5 line spacing"),
        keys: "",
        run: |ws, window, cx| ws.new_thesis("tesis", window, cx),
    },
    Command {
        title: tk("New Thesis (English)…"),
        detail: tk("Docs · an English thesis template: chapters 1–5, references"),
        keys: "",
        run: |ws, window, cx| ws.new_thesis("thesis", window, cx),
    },
    Command {
        title: tk("Open File…"),
        detail: ".xlsx, .docx, .pptx, .pdf, .md, .kqual, .csv, .ods, .odt, .odp, .xls, .ppt",
        keys: "Ctrl O",
        run: |ws, window, cx| ws.open_file(&OpenFile, window, cx),
    },
    Command {
        title: tk("Open from Cloud…"),
        detail: tk("OneDrive, Google Drive, Nextcloud, OpenCloud or any WebDAV drive"),
        keys: "",
        run: |ws, window, cx| ws.open_from_cloud(&OpenFromCloud, window, cx),
    },
    Command {
        title: tk("Sync Now"),
        detail: tk("Upload a cloud document saved offline, recheck a lock"),
        keys: "",
        run: |ws, window, cx| ws.sync_now(&SyncNow, window, cx),
    },
    Command {
        title: tk("Cloud Accounts…"),
        detail: tk("Add, test or remove a cloud account"),
        keys: "",
        run: |ws, window, cx| ws.open_cloud_accounts(&CloudAccounts, window, cx),
    },
    Command {
        title: tk("Copy MCP Setup for Claude Code"),
        detail: tk("AI agents can edit open documents (kantor mcp)"),
        keys: "",
        run: |ws, _, cx| ws.copy_mcp_setup(cx),
    },
    Command {
        title: tk("Save"),
        detail: tk("Current document"),
        keys: "Ctrl S",
        run: |ws, window, cx| {
            if !ws.refuse_if_read_only(cx) {
                ws.with_active(window, cx, |v, w, cx| v.save(w, cx))
            }
        },
    },
    Command {
        title: tk("Make Read-Only"),
        detail: tk("Refuse edits to this document until you allow them"),
        keys: "",
        run: |ws, _, cx| ws.make_read_only(cx),
    },
    Command {
        title: tk("Version History"),
        detail: tk("Earlier versions of this document: open, restore or name them"),
        keys: "",
        run: |ws, _, cx| ws.toggle_version_history(cx),
    },
    Command {
        title: tk("Save Version…"),
        detail: tk("Save now and keep this version under a name"),
        keys: "",
        run: |ws, window, cx| ws.save_version(window, cx),
    },
    Command {
        title: tk("Compare with File…"),
        detail: tk("Show what changed between another copy and this document"),
        keys: "",
        run: |ws, window, cx| ws.compare_with_file(window, cx),
    },
    Command {
        title: tk("Turn Version History On or Off"),
        detail: tk("Keep a version of each .docx, .xlsx and .pptx you save"),
        keys: "",
        run: |ws, _, cx| ws.toggle_history_enabled(cx),
    },
    Command {
        title: tk("Import Versions from Folder…"),
        detail: tk("Turn a folder of copies (FINAL, revisi, (1)…) into one version history"),
        keys: "",
        run: |ws, window, cx| ws.import_versions_from_folder(window, cx),
    },
    Command {
        title: tk("Allow Editing"),
        detail: tk("End read-only; a cloud file takes the lock (Edit now)"),
        keys: "",
        run: |ws, window, cx| ws.allow_editing(window, cx),
    },
    Command {
        title: tk("Save As…"),
        detail: tk("Current document"),
        keys: "Ctrl Shift S",
        run: |ws, window, cx| ws.with_active(window, cx, |v, w, cx| v.save_as(w, cx)),
    },
    Command {
        title: tk("Save to Cloud…"),
        detail: tk("Upload this document to OneDrive, Google Drive or a WebDAV drive"),
        keys: "",
        run: |ws, window, cx| ws.save_to_cloud(&SaveToCloud, window, cx),
    },
    Command {
        title: tk("Export as PDF…"),
        detail: tk("Docs pages as laid out · Slides, one page per slide · Sheets as Excel prints"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.export_pdf_doc(w, cx));
            ws.with_slides(window, cx, |v, w, cx| v.export_pdf_doc(w, cx));
            ws.with_sheets_any(window, cx, |v, w, cx| v.export_pdf_doc(w, cx));
        },
    },
    Command {
        title: tk("Print…"),
        detail: tk("Opens the pages as a PDF in the system viewer to print"),
        keys: "Ctrl P",
        run: |ws, window, cx| ws.print(&crate::actions::Print, window, cx),
    },
    Command {
        title: tk("Print Notes Pages…"),
        detail: tk("Slides: each slide above its speaker notes"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.print_layout_doc(slides_pdf::PrintLayout::Notes, w, cx)
            })
        },
    },
    Command {
        title: tk("Print Handouts…"),
        detail: tk("Slides: 3 slides per page with lines for notes (the Print menu has 1–9)"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.print_layout_doc(slides_pdf::PrintLayout::Handouts(3), w, cx)
            })
        },
    },
    Command {
        title: tk("Edit Table or Chart Data…"),
        detail: tk("Slides · the selected table's cells, rows and columns, or a chart's values"),
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.edit_object_doc(w, cx)),
    },
    Command {
        title: tk("Undo"),
        detail: tk("Last edit"),
        keys: "Ctrl Z",
        run: |ws, window, cx| ws.with_active(window, cx, |v, w, cx| v.undo(w, cx)),
    },
    Command {
        title: tk("Redo"),
        detail: tk("Last undone edit"),
        keys: "Ctrl Shift Z",
        run: |ws, window, cx| ws.with_active(window, cx, |v, w, cx| v.redo(w, cx)),
    },
    Command {
        title: tk("Copy"),
        detail: tk("Selection (cells as tab-separated text)"),
        keys: "Ctrl C",
        run: |ws, window, cx| ws.with_active(window, cx, |v, w, cx| v.copy(w, cx)),
    },
    Command {
        title: tk("Cut"),
        detail: tk("Copy and delete the selection"),
        keys: "Ctrl X",
        run: |ws, window, cx| ws.with_active(window, cx, |v, w, cx| v.cut(w, cx)),
    },
    Command {
        title: tk("Paste"),
        detail: tk("Plain text, at the caret or selected cell"),
        keys: "Ctrl V",
        run: |ws, window, cx| ws.with_active(window, cx, |v, w, cx| v.paste(w, cx)),
    },
    Command {
        title: tk("Find"),
        detail: tk("Text, cells or slides"),
        keys: "Ctrl F",
        run: |ws, window, cx| ws.with_active(window, cx, |v, w, cx| v.find(false, w, cx)),
    },
    Command {
        title: tk("Replace"),
        detail: tk("Find and replace"),
        keys: "Ctrl H",
        run: |ws, window, cx| ws.with_active(window, cx, |v, w, cx| v.find(true, w, cx)),
    },
    Command {
        title: tk("Bold"),
        detail: tk("Selection"),
        keys: "Ctrl B",
        run: |ws, window, cx| {
            ws.with_active(window, cx, |v, w, cx| v.format(CommonFormat::Bold, w, cx))
        },
    },
    Command {
        title: tk("Italic"),
        detail: tk("Selection"),
        keys: "Ctrl I",
        run: |ws, window, cx| {
            ws.with_active(window, cx, |v, w, cx| v.format(CommonFormat::Italic, w, cx))
        },
    },
    Command {
        title: tk("Underline"),
        detail: tk("Selection"),
        keys: "Ctrl U",
        run: |ws, window, cx| {
            ws.with_active(window, cx, |v, w, cx| {
                v.format(CommonFormat::Underline, w, cx)
            })
        },
    },
    Command {
        title: tk("Strikethrough"),
        detail: tk("Selected cells"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Strikethrough, w, cx)
            })
        },
    },
    Command {
        title: tk("Align Left"),
        detail: tk("Selection or paragraphs"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_active(window, cx, |v, w, cx| {
                v.format(CommonFormat::AlignLeft, w, cx)
            })
        },
    },
    Command {
        title: tk("Align Center"),
        detail: tk("Selection or paragraphs"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_active(window, cx, |v, w, cx| {
                v.format(CommonFormat::AlignCenter, w, cx)
            })
        },
    },
    Command {
        title: tk("Align Right"),
        detail: tk("Selection or paragraphs"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_active(window, cx, |v, w, cx| {
                v.format(CommonFormat::AlignRight, w, cx)
            })
        },
    },
    Command {
        title: tk("Format as General"),
        detail: tk("Number format"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Number(NumberFormat::General), w, cx)
            })
        },
    },
    Command {
        title: tk("Format as Number"),
        detail: tk("Number format · 1,234.50"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Number(NumberFormat::Number), w, cx)
            })
        },
    },
    Command {
        title: tk("Format as Percent"),
        detail: tk("Number format · 12.50%"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Number(NumberFormat::Percent), w, cx)
            })
        },
    },
    Command {
        title: tk("Format as Rupiah"),
        detail: tk("Number format · Rp1,250,000"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Number(NumberFormat::CurrencyIdr), w, cx)
            })
        },
    },
    Command {
        title: tk("Format as Dollars"),
        detail: tk("Number format · $1,234.50"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Number(NumberFormat::CurrencyUsd), w, cx)
            })
        },
    },
    Command {
        title: tk("Format as Date"),
        detail: tk("Number format · 2026-11-07"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Number(NumberFormat::Date), w, cx)
            })
        },
    },
    Command {
        title: tk("Fill: Light Yellow"),
        detail: tk("Sheets · cell background"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Fill(Some(0xFFF2CC)), w, cx)
            })
        },
    },
    Command {
        title: tk("Fill: Light Blue"),
        detail: tk("Sheets · cell background"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Fill(Some(0xDDEBF7)), w, cx)
            })
        },
    },
    Command {
        title: tk("Fill: Light Green"),
        detail: tk("Sheets · cell background"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Fill(Some(0xE2EFDA)), w, cx)
            })
        },
    },
    Command {
        title: tk("Fill: Light Grey"),
        detail: tk("Sheets · cell background"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Fill(Some(0xF2F2F2)), w, cx)
            })
        },
    },
    Command {
        title: tk("No Fill"),
        detail: tk("Sheets · cell background"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Fill(None), w, cx)
            })
        },
    },
    Command {
        title: tk("Text Colour: Red"),
        detail: "Sheets",
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::FontColor(Some(0xC00000)), w, cx)
            })
        },
    },
    Command {
        title: tk("Text Colour: Blue"),
        detail: "Sheets",
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::FontColor(Some(0x0070C0)), w, cx)
            })
        },
    },
    Command {
        title: tk("Text Colour: Green"),
        detail: "Sheets",
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::FontColor(Some(0x00B050)), w, cx)
            })
        },
    },
    Command {
        title: tk("Text Colour: Automatic"),
        detail: "Sheets",
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::FontColor(None), w, cx)
            })
        },
    },
    Command {
        title: tk("Increase Font Size"),
        detail: tk("Sheets · one point larger"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::FontSize(1), w, cx)
            })
        },
    },
    Command {
        title: tk("Decrease Font Size"),
        detail: tk("Sheets · one point smaller"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::FontSize(-1), w, cx)
            })
        },
    },
    Command {
        title: tk("Font (Sheets)…"),
        detail: tk("Sheets · the font of the selected cells"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.open_font_menu_at(None, w, cx))
        },
    },
    Command {
        title: tk("Font Size (Sheets)…"),
        detail: tk("Sheets · the font size of the selected cells, in points"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.open_font_size_menu_at(None, w, cx))
        },
    },
    Command {
        title: tk("AutoSum"),
        detail: tk("Sheets · add the numbers above or to the left, or total the selection"),
        keys: "Alt =",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.auto_sum_doc(AutoFn::Sum, w, cx))
        },
    },
    Command {
        title: tk("AutoSum: Average"),
        detail: tk("Sheets · average the numbers above or to the left, or of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.auto_sum_doc(AutoFn::Average, w, cx)
            })
        },
    },
    Command {
        title: tk("AutoSum: Count Numbers"),
        detail: tk("Sheets · count the numbers above or to the left, or in the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.auto_sum_doc(AutoFn::Count, w, cx))
        },
    },
    Command {
        title: tk("AutoSum: Max"),
        detail: tk("Sheets · the largest of the numbers above or to the left, or in the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.auto_sum_doc(AutoFn::Max, w, cx))
        },
    },
    Command {
        title: tk("AutoSum: Min"),
        detail: tk(
            "Sheets · the smallest of the numbers above or to the left, or in the selection",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.auto_sum_doc(AutoFn::Min, w, cx))
        },
    },
    Command {
        title: tk("Insert Function…"),
        detail: tk("Sheets · find a function and start a formula with it"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.insert_function_doc(w, cx)),
    },
    Command {
        title: tk("Format Painter (Sheets)"),
        detail: tk("Sheets · copy the selection's formatting to the next cells selected"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.format_painter_doc(w, cx)),
    },
    Command {
        title: tk("Format Painter (Slides)"),
        detail: tk("Slides · copy the text's or shape's formatting to the next one"),
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.format_painter_doc(w, cx)),
    },
    Command {
        title: tk("All Borders"),
        detail: tk("Sheets · every edge of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Borders(BorderPreset::All), w, cx)
            })
        },
    },
    Command {
        title: tk("Outside Borders"),
        detail: tk("Sheets · outline of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Borders(BorderPreset::Outline), w, cx)
            })
        },
    },
    Command {
        title: tk("No Borders"),
        detail: tk("Sheets · remove borders"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::Borders(BorderPreset::None), w, cx)
            })
        },
    },
    Command {
        title: tk("Wrap Text"),
        detail: tk("Sheets · toggle"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.format_doc(Format::Wrap, w, cx))
        },
    },
    Command {
        title: tk("Merge & Center / Unmerge"),
        detail: tk("Sheets · selected cells"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.format_doc(Format::Merge, w, cx))
        },
    },
    Command {
        title: tk("Align Top"),
        detail: tk("Sheets · vertical alignment"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::VAlign(VAlign::Top), w, cx)
            })
        },
    },
    Command {
        title: tk("Align Middle"),
        detail: tk("Sheets · vertical alignment"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::VAlign(VAlign::Center), w, cx)
            })
        },
    },
    Command {
        title: tk("Align Bottom"),
        detail: tk("Sheets · vertical alignment"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.format_doc(Format::VAlign(VAlign::Bottom), w, cx)
            })
        },
    },
    Command {
        title: tk("Sort A to Z"),
        detail: tk("Sheets · by the active cell's column (smallest to largest, oldest to newest)"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::SortAscending, w, cx)
            })
        },
    },
    Command {
        title: tk("Sort Z to A"),
        detail: tk("Sheets · by the active cell's column, descending"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::SortDescending, w, cx)
            })
        },
    },
    Command {
        title: tk("Custom Sort…"),
        detail: tk("Sheets · sort by several columns"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::CustomSort, w, cx)
            })
        },
    },
    Command {
        title: tk("Filter"),
        detail: tk("Sheets · filter buttons on or off for the data or table"),
        keys: "Ctrl Shift L",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::ToggleFilter, w, cx)
            })
        },
    },
    Command {
        title: tk("Clear Filters"),
        detail: tk("Sheets · show every row the sheet's filters hide"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::ClearFilters, w, cx)
            })
        },
    },
    Command {
        title: tk("Reapply Filters"),
        detail: tk("Sheets · filter again after edits"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::ReapplyFilters, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Row Above"),
        detail: tk("Sheets · rows of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::InsertRowsAbove, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Row Below"),
        detail: tk("Sheets · rows of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::InsertRowsBelow, w, cx)
            })
        },
    },
    Command {
        title: tk("Delete Rows"),
        detail: tk("Sheets · rows of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::DeleteRows, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Sheet"),
        detail: tk("Sheets · a new worksheet after the sheet shown"),
        keys: "Shift F11",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| {
                v.tab_command(TabCommand::Insert, w, cx)
            })
        },
    },
    Command {
        title: tk("Delete Sheet"),
        detail: tk("Sheets · the sheet shown"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| {
                v.tab_command(TabCommand::Delete, w, cx)
            })
        },
    },
    Command {
        title: tk("Rename Sheet"),
        detail: tk("Sheets · the sheet shown"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| {
                v.tab_command(TabCommand::Rename, w, cx)
            })
        },
    },
    Command {
        title: tk("Move or Copy Sheet…"),
        detail: tk("Sheets · the sheet shown"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| {
                v.tab_command(TabCommand::MoveOrCopy, w, cx)
            })
        },
    },
    Command {
        title: tk("Tab Color…"),
        detail: tk("Sheets · the sheet shown"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| {
                v.tab_command(TabCommand::TabColor, w, cx)
            })
        },
    },
    Command {
        title: tk("Hide Sheet"),
        detail: tk("Sheets · the sheet shown"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| {
                v.tab_command(TabCommand::Hide, w, cx)
            })
        },
    },
    Command {
        title: tk("Unhide Sheet…"),
        detail: tk("Sheets · hidden sheets"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| {
                v.tab_command(TabCommand::Unhide, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Column Left"),
        detail: tk("Sheets · columns of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::InsertColumnsLeft, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Column Right"),
        detail: tk("Sheets · columns of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::InsertColumnsRight, w, cx)
            })
        },
    },
    Command {
        title: tk("Delete Columns"),
        detail: tk("Sheets · columns of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::DeleteColumns, w, cx)
            })
        },
    },
    Command {
        title: tk("Autofit Column Width"),
        detail: tk("Sheets · fit the selected columns to their content"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::AutofitColumns, w, cx)
            })
        },
    },
    Command {
        title: tk("Row Height…"),
        detail: tk("Sheets · set the selected rows' height in points"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::RowHeight, w, cx)
            })
        },
    },
    Command {
        title: tk("Autofit Row Height"),
        detail: tk("Sheets · fit the selected rows to their content"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::AutofitRows, w, cx)
            })
        },
    },
    Command {
        title: tk("Standard Column Width"),
        detail: tk("Sheets · reset the selected columns"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::ResetColumnWidth, w, cx)
            })
        },
    },
    Command {
        title: tk("Freeze Top Row"),
        detail: tk("Sheets · keep row 1 in view"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::FreezeTopRow, w, cx)
            })
        },
    },
    Command {
        title: tk("Freeze First Column"),
        detail: tk("Sheets · keep column A in view"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::FreezeFirstColumn, w, cx)
            })
        },
    },
    Command {
        title: tk("Freeze Panes"),
        detail: tk("Sheets · rows above and columns left of the active cell"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::FreezePanes, w, cx)
            })
        },
    },
    Command {
        title: tk("Unfreeze Panes"),
        detail: "Sheets",
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::Unfreeze, w, cx)
            })
        },
    },
    Command {
        title: tk("Hide Rows"),
        detail: tk("Sheets · hide the selected rows"),
        keys: "Ctrl 9",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::HideRows, w, cx)
            })
        },
    },
    Command {
        title: tk("Unhide Rows"),
        detail: tk("Sheets · show hidden rows in the selection (not filtered ones)"),
        keys: "Ctrl Shift 9",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::UnhideRows, w, cx)
            })
        },
    },
    Command {
        title: tk("Hide Columns"),
        detail: tk("Sheets · hide the selected columns"),
        keys: "Ctrl 0",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::HideColumns, w, cx)
            })
        },
    },
    Command {
        title: tk("Unhide Columns"),
        detail: tk("Sheets · show hidden columns in the selection"),
        keys: "Ctrl Shift 0",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::UnhideColumns, w, cx)
            })
        },
    },
    Command {
        title: tk("Select All Cells"),
        detail: "Sheets",
        keys: "Ctrl A",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::SelectAll, w, cx)
            })
        },
    },
    Command {
        title: tk("Fill Down"),
        detail: tk("Sheets · copy the top row down the selection"),
        keys: "Ctrl D",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::FillDown, w, cx)
            })
        },
    },
    Command {
        title: tk("Fill Right"),
        detail: tk("Sheets · copy the left column across the selection"),
        keys: "Ctrl R",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.grid_command(GridCommand::FillRight, w, cx)
            })
        },
    },
    Command {
        title: tk("Calculate Now"),
        detail: tk("Sheets · recalculate every formula"),
        keys: "F9",
        run: |ws, window, cx| ws.with_sheets_any(window, cx, |v, w, cx| v.calculate_doc(w, cx)),
    },
    Command {
        title: tk("Automatic Calculation"),
        detail: tk("Sheets · recalculate after every edit"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| {
                v.set_calc_mode_doc(CalcMode::Automatic, w, cx)
            })
        },
    },
    Command {
        title: tk("Manual Calculation"),
        detail: tk("Sheets · recalculate only with F9 (for big workbooks)"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| {
                v.set_calc_mode_doc(CalcMode::Manual, w, cx)
            })
        },
    },
    Command {
        title: tk("New Conditional Formatting Rule…"),
        detail: tk(
            "Sheets · highlight cells, top/bottom, data bars, colour scales, icon sets or a formula",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.new_cf_rule_doc(w, cx)),
    },
    Command {
        title: tk("Manage Conditional Formatting Rules…"),
        detail: tk("Sheets · edit, delete and reorder the rules of the selection or the sheet"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.manage_cf_doc(w, cx)),
    },
    Command {
        title: tk("Clear Conditional Formatting from Selected Cells"),
        detail: tk("Sheets · remove the rules that touch the selection"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.clear_cf_doc(false, w, cx)),
    },
    Command {
        title: tk("Clear Conditional Formatting from Entire Sheet"),
        detail: tk("Sheets · remove every rule of the active sheet"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.clear_cf_doc(true, w, cx)),
    },
    Command {
        title: tk("Insert Chart"),
        detail: tk(
            "Sheets · a column chart of the selection or the data around the active cell (other types in the toolbar's chart menu)",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.insert_chart_doc(sheets_engine::ChartType::Column, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Line Chart"),
        detail: tk("Sheets · a line chart of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.insert_chart_doc(sheets_engine::ChartType::Line, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Pie Chart"),
        detail: tk("Sheets · a pie chart of the selection"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.insert_chart_doc(sheets_engine::ChartType::Pie, w, cx)
            })
        },
    },
    Command {
        title: tk("Chart Panel"),
        detail: tk(
            "Sheets · type, title, legend, axis titles, series colours, data labels, axis options and data of the selected chart",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets_any(window, cx, |v, w, cx| v.chart_options_doc(w, cx)),
    },
    Command {
        title: tk("Format Shape…"),
        detail: tk("Sheets · fill, outline and text alignment of the selected shape or text box"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.format_shape_doc(w, cx)),
    },
    Command {
        title: tk("Move Chart…"),
        detail: tk("Sheets · put the selected chart on a new chart sheet or on another sheet"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets_any(window, cx, |v, w, cx| v.move_chart_doc(w, cx)),
    },
    Command {
        title: tk("Insert Sparkline…"),
        detail: tk("Sheets · small charts in cells: line, column or win/loss"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.insert_sparkline_doc(w, cx)),
    },
    Command {
        title: tk("Edit Sparkline…"),
        detail: tk("Sheets · type, colour, points and scale of the selected sparkline"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.edit_sparkline_doc(w, cx)),
    },
    Command {
        title: tk("Clear Sparklines"),
        detail: tk("Sheets · the sparklines in the selected cells"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.clear_sparklines_doc(w, cx)),
    },
    Command {
        title: tk("Clear Sparkline Groups"),
        detail: tk("Sheets · the whole groups of the selected sparklines"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.clear_sparkline_groups_doc(w, cx))
        },
    },
    Command {
        title: tk("Insert Slicer…"),
        detail: tk(
            "Sheets · slicers that filter the PivotTable or table at the active cell, one per field picked",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.insert_slicer_doc(w, cx)),
    },
    Command {
        title: tk("Slicer Settings…"),
        detail: tk(
            "Sheets · caption, sorting, items with no data, style and columns of the selected slicer",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.slicer_settings_doc(w, cx)),
    },
    Command {
        title: tk("Insert Timeline…"),
        detail: tk(
            "Sheets · timelines that filter the PivotTable at the active cell by dates, one per date field picked",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.insert_timeline_doc(w, cx)),
    },
    Command {
        title: tk("Timeline Settings…"),
        detail: tk(
            "Sheets · caption, header, selection label, scroll bar, time level and style of the selected timeline",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.timeline_settings_doc(w, cx)),
    },
    Command {
        title: tk("Format as Table…"),
        detail: tk(
            "Sheets · make the selection or the data around the active cell a table with a style",
        ),
        keys: "Ctrl T",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.format_as_table_doc(w, cx)),
    },
    Command {
        title: tk("Table Design"),
        detail: tk(
            "Sheets · style, header and total rows, banding, totals and name of the table at the active cell",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.table_design_doc(w, cx)),
    },
    Command {
        title: tk("New Table Style…"),
        detail: tk(
            "Sheets · a table style of this workbook: format of each table element, stripe sizes, default style",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.new_table_style_doc(w, cx)),
    },
    Command {
        title: tk("Convert Table to Range"),
        detail: tk("Sheets · keep the cells, remove the table at the active cell"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.convert_table_doc(w, cx)),
    },
    Command {
        title: tk("Page Setup…"),
        detail: tk(
            "Sheets · paper, orientation, scaling, margins, header and footer, print area and titles",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.page_setup_doc(w, cx)),
    },
    Command {
        title: tk("Set Print Area"),
        detail: tk("Sheets · print only the selected cells of this sheet"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.set_print_area_doc(false, w, cx))
        },
    },
    Command {
        title: tk("Clear Print Area"),
        detail: tk("Sheets · print the whole used range of this sheet again"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.set_print_area_doc(true, w, cx))
        },
    },
    Command {
        title: tk("Insert Page Break"),
        detail: tk("Sheets · start a new printed page above and left of the active cell"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.page_break_doc(sheets_ui::PageBreakOp::Insert, w, cx)
            })
        },
    },
    Command {
        title: tk("Remove Page Break"),
        detail: tk("Sheets · remove the manual page break above or left of the active cell"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.page_break_doc(sheets_ui::PageBreakOp::Remove, w, cx)
            })
        },
    },
    Command {
        title: tk("Reset All Page Breaks"),
        detail: tk("Sheets · remove every manual page break of this sheet"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.page_break_doc(sheets_ui::PageBreakOp::Reset, w, cx)
            })
        },
    },
    Command {
        title: tk("Custom Lists…"),
        detail: tk(
            "Sheets · lists that sort orders and the fill handle follow (Low, Medium, High)",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.custom_lists_doc(None, w, cx))
        },
    },
    Command {
        title: tk("Macros…"),
        detail: tk("Sheets · the workbook's VBA modules and procedures, shown but not run"),
        keys: "Alt+F8",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.macros_doc(w, cx)),
    },
    Command {
        title: tk("Macro Editor"),
        detail: tk("Sheets · Visual Basic editor: write, paste and run VBA and JavaScript macros"),
        keys: "Alt+F11",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.open_macro_editor(None, w, cx))
        },
    },
    Command {
        title: tk("Page Break Preview"),
        detail: tk("Sheets · show where the pages break; drag the breaks and the print area"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.set_break_preview(true, w, cx))
        },
    },
    Command {
        title: tk("Normal View"),
        detail: tk("Sheets · leave Page Break Preview"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.set_break_preview(false, w, cx))
        },
    },
    Command {
        title: tk("Insert PivotTable…"),
        detail: tk("Sheets · summarise the table, selection or data around the active cell"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.insert_pivot_doc(w, cx)),
    },
    Command {
        title: tk("PLS-SEM…"),
        detail: tk(
            "Sheets · structural equation model (SmartPLS) on the selected survey data: path diagram, bootstrap, report",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.pls_new_doc(w, cx)),
    },
    Command {
        title: tk("CB-SEM (AMOS)…"),
        detail: tk(
            "Sheets · covariance-based SEM as AMOS or LISREL on the selected survey data: CFA, fit indices, modification indices, report",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.sem_new_doc(w, cx)),
    },
    Command {
        title: tk("Open PLS-SEM Model…"),
        detail: tk("Sheets · open a PLS-SEM model saved as .json beside this workbook's data"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.pls_open_model_doc(w, cx)),
    },
    Command {
        title: tk("Import Questionnaire…"),
        detail: tk(
            "Sheets · Google Forms or Microsoft Forms answers on this sheet to coded data with a codebook: constructs, Likert scales, reverse-coded items, duplicates",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.stats_survey_doc(w, cx)),
    },
    Command {
        title: tk("Import Questionnaire from File…"),
        detail: tk(
            "Sheets · a Google Forms or Microsoft Forms export (.csv, .xlsx) into this workbook as coded data with a codebook",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.stats_survey_file_doc(w, cx)),
    },
    Command {
        title: tk("Recode Likert Answers…"),
        detail: tk(
            "Sheets · questionnaire answers as text (Sangat Setuju, SS … STS) to numbers, with reverse-coded items",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.stats_recode_doc(w, cx)),
    },
    Command {
        title: tk("Compute Total Score…"),
        detail: tk(
            "Sheets · total score of each construct's items (X1 = X1_1 + X1_2 + …) as formulas",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.stats_score_doc(w, cx)),
    },
    Command {
        title: tk("Descriptives…"),
        detail: tk(
            "Sheets · N, minimum, maximum, mean, standard deviation, skewness and kurtosis of the selected data's columns",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Descriptives, w, cx)
            })
        },
    },
    Command {
        title: tk("Frequencies…"),
        detail: tk(
            "Sheets · frequency tables of respondents' answers and characteristics (gender, age, faculty)",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Frequencies, w, cx)
            })
        },
    },
    Command {
        title: tk("Normality Test…"),
        detail: tk("Sheets · Kolmogorov-Smirnov (Lilliefors) and Shapiro-Wilk tests of normality"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Normality, w, cx)
            })
        },
    },
    Command {
        title: tk("Validity Test…"),
        detail: tk(
            "Sheets · item validity: each item's r against the r table, as SPSS's item-total correlations",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Validity, w, cx)
            })
        },
    },
    Command {
        title: tk("Reliability Test…"),
        detail: tk(
            "Sheets · Cronbach's alpha and Item-Total Statistics of a questionnaire's items",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Reliability, w, cx)
            })
        },
    },
    Command {
        title: tk("Bivariate Correlation…"),
        detail: tk("Sheets · Pearson or Spearman correlations with their significance"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Correlation, w, cx)
            })
        },
    },
    Command {
        title: tk("Linear Regression…"),
        detail: tk(
            "Sheets · multiple linear regression: Model Summary, ANOVA (F test), Coefficients (t test) and assumption tests",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Regression, w, cx)
            })
        },
    },
    Command {
        title: tk("Classical Assumption Tests (Uji Asumsi Klasik)…"),
        detail: tk(
            "Sheets · residual normality, multicollinearity (VIF), heteroscedasticity (Glejser) and Durbin-Watson in one go",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::ClassicalAssumptions, w, cx)
            })
        },
    },
    Command {
        title: tk("One-Sample T Test…"),
        detail: tk("Sheets · compare a mean with a test value"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::OneSampleT, w, cx)
            })
        },
    },
    Command {
        title: tk("Independent-Samples T Test…"),
        detail: tk("Sheets · compare two groups' means, with Levene's test"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::IndependentT, w, cx)
            })
        },
    },
    Command {
        title: tk("Paired-Samples T Test…"),
        detail: tk("Sheets · compare two measurements of the same respondents (before and after)"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::PairedT, w, cx)
            })
        },
    },
    Command {
        title: tk("One-Way ANOVA…"),
        detail: tk("Sheets · compare the means of three or more groups, with Tukey HSD"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Anova, w, cx)
            })
        },
    },
    Command {
        title: tk("Mann-Whitney U Test…"),
        detail: tk("Sheets · rank test of two independent groups"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::MannWhitney, w, cx)
            })
        },
    },
    Command {
        title: tk("Wilcoxon Signed-Rank Test…"),
        detail: tk("Sheets · rank test of two related measurements"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Wilcoxon, w, cx)
            })
        },
    },
    Command {
        title: tk("Kruskal-Wallis Test…"),
        detail: tk("Sheets · rank test of three or more groups"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::KruskalWallis, w, cx)
            })
        },
    },
    Command {
        title: tk("Crosstabs (Chi-Square)…"),
        detail: tk("Sheets · crosstabulation of two categorical variables with chi-square tests"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Crosstab, w, cx)
            })
        },
    },
    Command {
        title: tk("Binary Logistic Regression…"),
        detail: tk(
            "Sheets · a yes/no outcome: omnibus test, Nagelkerke R², Hosmer-Lemeshow, classification table, Wald and Exp(B)",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Logistic, w, cx)
            })
        },
    },
    Command {
        title: tk("Factor Analysis…"),
        detail: tk(
            "Sheets · KMO and Bartlett, communalities, variance explained, scree plot, rotated loadings (varimax, promax, oblimin)",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Factor, w, cx)
            })
        },
    },
    Command {
        title: tk("Two-Way ANOVA…"),
        detail: tk(
            "Sheets · two factors' main effects and interaction (Type III), partial eta squared, Levene, Tukey, profile plot",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::FactorialAnova, w, cx)
            })
        },
    },
    Command {
        title: tk("Repeated Measures ANOVA…"),
        detail: tk(
            "Sheets · the same respondents measured three or more times: Mauchly, Greenhouse-Geisser, Bonferroni pairs",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::RepeatedAnova, w, cx)
            })
        },
    },
    Command {
        title: tk("Mediation (PROCESS Model 4)…"),
        detail: tk(
            "Sheets · X → M → Y: direct, indirect and total effects with bootstrap confidence intervals",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Mediation, w, cx)
            })
        },
    },
    Command {
        title: tk("Moderation (PROCESS Model 1)…"),
        detail: tk(
            "Sheets · W changes the effect of X on Y: interaction, effects at −1 SD, mean, +1 SD, Johnson-Neyman",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.stats_dialog_doc(sheets_ui::stats::log::Kind::Moderation, w, cx)
            })
        },
    },
    Command {
        title: tk("Show Output"),
        detail: tk("Sheets · the workbook's statistics output, as SPSS's Output Viewer"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.stats_output_doc(w, cx)),
    },
    Command {
        title: tk("PivotTable Fields"),
        detail: tk("Sheets · show or hide the field list of the PivotTable at the active cell"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.pivot_fields_doc(w, cx)),
    },
    Command {
        title: tk("PivotTable Styles…"),
        detail: tk("Sheets · pick a style and style options for the PivotTable at the active cell"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.pivot_styles_doc(w, cx)),
    },
    Command {
        title: tk("New PivotTable Style…"),
        detail: tk(
            "Sheets · make a PivotTable style of your own: a format for each part of the PivotTable",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.new_pivot_style_doc(w, cx)),
    },
    Command {
        title: tk("Insert Calculated Field…"),
        detail: tk("Sheets · add a field worked out from the PivotTable's other fields"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.pivot_calculated_field_doc(w, cx))
        },
    },
    Command {
        title: tk("Delete PivotTable"),
        detail: tk("Sheets · remove the PivotTable at the active cell"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.delete_pivot_doc(w, cx)),
    },
    Command {
        title: tk("Refresh PivotTable"),
        detail: tk("Sheets · recompute the PivotTable at the active cell from its data"),
        keys: "Alt F5",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.refresh_pivots_doc(false, w, cx))
        },
    },
    Command {
        title: tk("Refresh All PivotTables"),
        detail: tk("Sheets · recompute every PivotTable in the workbook"),
        keys: "Ctrl Alt F5",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| v.refresh_pivots_doc(true, w, cx))
        },
    },
    Command {
        title: tk("Pick From Validation List"),
        detail: tk("Sheets · open the active cell's data validation drop-down"),
        keys: "Alt Down",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.open_validation_list_doc(w, cx))
        },
    },
    Command {
        title: tk("Data Validation…"),
        detail: tk(
            "Sheets · allow only a list, numbers, dates, times, text length or a formula; input message and error alert",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.data_validation_doc(w, cx)),
    },
    Command {
        title: tk("Circle Invalid Data"),
        detail: tk("Sheets · ring cells whose values break their data validation"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.circle_invalid_doc(true, w, cx))
        },
    },
    Command {
        title: tk("Clear Validation Circles"),
        detail: tk("Sheets · data validation"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| v.circle_invalid_doc(false, w, cx))
        },
    },
    Command {
        title: tk("Toggle Sidebar"),
        detail: tk("Open documents, recent files"),
        keys: "Ctrl Shift E",
        run: |ws, window, cx| ws.toggle_sidebar(&ToggleSidebar, window, cx),
    },
    Command {
        title: tk("Toggle Inspector"),
        detail: tk("Cell and workbook details"),
        keys: "Ctrl Shift I",
        run: |ws, window, cx| ws.toggle_inspector(&ToggleInspector, window, cx),
    },
    Command {
        title: tk("Show the Ribbon"),
        detail: tk("Docs, Sheets and Slides: tabs over groups of labelled buttons"),
        keys: "",
        run: |ws, _, cx| ws.set_ribbon_mode(RibbonMode::Ribbon, cx),
    },
    Command {
        title: tk("Show Tabs Only"),
        detail: tk("The ribbon's tabs; a click on one shows its buttons (Ctrl+F1)"),
        keys: "",
        run: |ws, _, cx| ws.set_ribbon_mode(RibbonMode::Tabs, cx),
    },
    Command {
        title: tk("Use the Compact Toolbar"),
        detail: tk("One row of icons in each document instead of the ribbon"),
        keys: "",
        run: |ws, _, cx| ws.set_ribbon_mode(RibbonMode::Compact, cx),
    },
    Command {
        title: tk("Split Right"),
        detail: tk("New pane beside"),
        keys: "Ctrl \\",
        run: |ws, window, cx| ws.split_right(&SplitRight, window, cx),
    },
    Command {
        title: tk("Split Down"),
        detail: tk("New pane below"),
        keys: "Ctrl Alt \\",
        run: |ws, window, cx| ws.split_down(&SplitDown, window, cx),
    },
    Command {
        title: tk("Close Pane"),
        detail: tk("Or the tab, if it has one pane"),
        keys: "Ctrl W",
        run: |ws, window, cx| ws.close_pane(&ClosePane, window, cx),
    },
    Command {
        title: tk("Close Tab"),
        detail: tk("All its panes"),
        keys: "Ctrl Shift W",
        run: |ws, window, cx| ws.close_active_tab(&CloseTab, window, cx),
    },
    Command {
        title: super::moving::MOVE_TAB,
        detail: tk("The tab gets a window of its own"),
        keys: "",
        run: |ws, window, cx| ws.move_active_tab_out(window, cx),
    },
    Command {
        title: tk("Next Tab"),
        detail: "",
        keys: "Ctrl Tab",
        run: |ws, window, cx| ws.next_tab(&NextTab, window, cx),
    },
    Command {
        title: tk("Previous Tab"),
        detail: "",
        keys: "Ctrl Shift Tab",
        run: |ws, window, cx| ws.prev_tab(&PrevTab, window, cx),
    },
    Command {
        title: tk("Go Home"),
        detail: tk("Start screen"),
        keys: "Ctrl Shift H",
        run: |ws, window, cx| ws.go_home(&GoHome, window, cx),
    },
    Command {
        title: tk("Heading 1"),
        detail: tk("Docs · paragraph style"),
        keys: "Ctrl Alt 1",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_style_doc(Some("Heading1"), w, cx)
            })
        },
    },
    Command {
        title: tk("Heading 2"),
        detail: tk("Docs · paragraph style"),
        keys: "Ctrl Alt 2",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_style_doc(Some("Heading2"), w, cx)
            })
        },
    },
    Command {
        title: tk("Heading 3"),
        detail: tk("Docs · paragraph style"),
        keys: "Ctrl Alt 3",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_style_doc(Some("Heading3"), w, cx)
            })
        },
    },
    Command {
        title: tk("Normal Text"),
        detail: tk("Docs · paragraph style"),
        keys: "Ctrl Alt 0",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.set_style_doc(None, w, cx)),
    },
    Command {
        title: tk("Font (Docs)…"),
        detail: tk("Docs · the selected text, or the text typed next"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_font_menu_at(None, w, cx)),
    },
    Command {
        title: tk("Font Size (Docs)…"),
        detail: tk("Docs · the selected text, or the text typed next"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_size_menu_at(None, w, cx)),
    },
    Command {
        title: tk("Text Colour (Docs)…"),
        detail: tk("Docs · the selected text, or the text typed next"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.open_text_color_menu_at(None, w, cx)
            })
        },
    },
    Command {
        title: tk("Highlight…"),
        detail: tk("Docs · a colour behind the selected text"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.open_highlight_menu_at(None, w, cx))
        },
    },
    Command {
        title: tk("Strikethrough (Docs)"),
        detail: tk("Docs · the selected text, or the text typed next"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.toggle_strike_doc(w, cx)),
    },
    Command {
        title: tk("Larger Font (Docs)"),
        detail: tk("Docs · the selected text, or the text typed next"),
        keys: "Ctrl Shift >",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.step_size_doc(true, w, cx)),
    },
    Command {
        title: tk("Smaller Font (Docs)"),
        detail: tk("Docs · the selected text, or the text typed next"),
        keys: "Ctrl Shift <",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.step_size_doc(false, w, cx)),
    },
    Command {
        title: tk("Clear Formatting (Docs)"),
        detail: tk("Docs · back to the formatting of the text's style"),
        keys: if cfg!(target_os = "macos") {
            "⌃Space"
        } else {
            "Ctrl Space"
        },
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.clear_formatting_doc(w, cx)),
    },
    Command {
        title: tk("Format Painter (Docs)"),
        detail: tk("Docs · copy the formatting here to the text selected next"),
        keys: "Ctrl Shift C",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.format_painter_doc(w, cx)),
    },
    Command {
        title: tk("Justify"),
        detail: tk("Docs · paragraphs"),
        keys: "Ctrl J",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_align_doc(docs_engine::Align::Justify, w, cx)
            })
        },
    },
    Command {
        title: tk("Add Shape After"),
        detail: tk("Slides · the selected SmartArt shape"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.smartart_add_doc(slides_engine::AddPlace::After, w, cx)
            })
        },
    },
    Command {
        title: tk("Add Shape Before"),
        detail: tk("Slides · the selected SmartArt shape"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.smartart_add_doc(slides_engine::AddPlace::Before, w, cx)
            })
        },
    },
    Command {
        title: tk("Add Assistant"),
        detail: tk("Slides · the selected SmartArt shape"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.smartart_add_doc(slides_engine::AddPlace::Assistant, w, cx)
            })
        },
    },
    Command {
        title: tk("Bulleted List"),
        detail: tk("Docs · lists"),
        keys: "Ctrl Shift 8",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.toggle_list_doc(docs_engine::ListKind::Bullet, w, cx)
            })
        },
    },
    Command {
        title: tk("Numbered List"),
        detail: tk("Docs · lists"),
        keys: "Ctrl Shift 7",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.toggle_list_doc(docs_engine::ListKind::Numbered, w, cx)
            })
        },
    },
    Command {
        title: tk("Increase List Level"),
        detail: tk("Docs · lists"),
        keys: "Tab",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.list_level_doc(1, w, cx)),
    },
    Command {
        title: tk("Decrease List Level"),
        detail: tk("Docs · lists"),
        keys: "Shift Tab",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.list_level_doc(-1, w, cx)),
    },
    Command {
        title: tk("Insert Table"),
        detail: tk("Docs · 3 × 3 (toolbar grid for other sizes)"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.insert_table_doc(3, 3, w, cx)),
    },
    Command {
        title: tk("Insert Row Above"),
        detail: tk("Docs · table"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.table_edit_doc(docs_engine::TableEdit::RowAbove, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Row Below"),
        detail: tk("Docs · table"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.table_edit_doc(docs_engine::TableEdit::RowBelow, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Column Left"),
        detail: tk("Docs · table"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.table_edit_doc(docs_engine::TableEdit::ColumnLeft, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Column Right"),
        detail: tk("Docs · table"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.table_edit_doc(docs_engine::TableEdit::ColumnRight, w, cx)
            })
        },
    },
    Command {
        title: tk("Delete Row"),
        detail: tk("Docs · table"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.table_edit_doc(docs_engine::TableEdit::DeleteRow, w, cx)
            })
        },
    },
    Command {
        title: tk("Delete Column"),
        detail: tk("Docs · table"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.table_edit_doc(docs_engine::TableEdit::DeleteColumn, w, cx)
            })
        },
    },
    Command {
        title: tk("Delete Table"),
        detail: tk("Docs · table"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.table_edit_doc(docs_engine::TableEdit::DeleteTable, w, cx)
            })
        },
    },
    Command {
        title: tk("Merge Cells"),
        detail: tk("Docs · table"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.merge_cells_doc(w, cx)),
    },
    Command {
        title: tk("Split Cells…"),
        detail: tk("Docs · number of columns and rows"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.toggle_split_menu(w, cx)),
    },
    Command {
        title: tk("Table Properties…"),
        detail: tk("Docs · table alignment and indent"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.toggle_table_menu(w, cx)),
    },
    Command {
        title: tk("Insert Picture…"),
        detail: tk("Docs · PNG or JPEG"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.insert_image_doc(w, cx)),
    },
    Command {
        title: tk("Page Setup…"),
        detail: tk("Docs · paper size, orientation, margins"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.toggle_page_menu(None, w, cx)),
    },
    Command {
        title: tk("Tabs…"),
        detail: tk("Docs · tab stops: position, alignment, leader, default stops"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.toggle_tab_menu(None, w, cx)),
    },
    Command {
        title: tk("Header and Footer…"),
        detail: tk(
            "Docs · edit them on the page: different first page, odd and even pages, link to previous",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.open_hf_menu(docs_engine::HfKind::Header, None, w, cx)
            })
        },
    },
    Command {
        title: tk("Add Page Numbers"),
        detail: tk("Docs · \"Page 1 of 9\" centred in the footer"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.add_page_numbers_doc(w, cx)),
    },
    Command {
        title: tk("Format Page Numbers…"),
        detail: tk("Docs · i, ii, iii or A, B, C; chapter numbers; start at a number"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_page_numbers_doc(w, cx)),
    },
    Command {
        title: tk("Insert Page Number Field"),
        detail: tk("Docs · the page number at the caret"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.insert_page_number_doc(w, cx)),
    },
    Command {
        title: tk("Update Field"),
        detail: tk(
            "Docs · the fields in the selection, or the one at the caret: dates, cross-references, contents",
        ),
        keys: "F9",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.update_fields_doc(w, cx)),
    },
    Command {
        title: tk("Show Field Codes"),
        detail: tk(
            "Docs · every field's code instead of its result, or back (Shift+F9: the one at the caret)",
        ),
        keys: "Alt F9",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, _, cx| v.toggle_field_codes_doc(cx)),
    },
    Command {
        title: tk("Insert Field…"),
        detail: tk("Docs · date, page number, document properties, references to bookmarks"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_field_dialog_doc(w, cx)),
    },
    Command {
        title: tk("Insert Equation"),
        detail: tk("Docs · LaTeX or a/b, saved as a Word equation; double-click one to edit it"),
        keys: "Alt =",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_equation_doc(w, cx)),
    },
    Command {
        title: tk("Mailings (Mail Merge)"),
        detail: tk("Docs · letters, certificates and labels filled in from a workbook or CSV file"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.toggle_mailings_doc(w, cx)),
    },
    Command {
        title: tk("Select Recipients…"),
        detail: tk("Docs · mail merge: the workbook or CSV file with the recipients"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.select_recipients_doc(w, cx)),
    },
    Command {
        title: tk("Address Block…"),
        detail: tk("Docs · mail merge: each recipient's name and address, laid out by country"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.open_address_dialog_doc(0, w, cx))
        },
    },
    Command {
        title: tk("Greeting Line…"),
        detail: tk("Docs · mail merge: Dear Mr. Randall, from each recipient's name"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.open_address_dialog_doc(1, w, cx))
        },
    },
    Command {
        title: tk("Match Fields…"),
        detail: tk("Docs · mail merge: which columns are the name and address fields"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.open_address_dialog_doc(2, w, cx))
        },
    },
    Command {
        title: tk("Preview Results"),
        detail: tk(
            "Docs · mail merge: show a recipient's values in the merge fields, or the field names",
        ),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.toggle_merge_preview_doc(w, cx))
        },
    },
    Command {
        title: tk("Highlight Merge Fields"),
        detail: tk("Docs · mail merge: shade the merge fields"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.toggle_merge_highlight_doc(w, cx))
        },
    },
    Command {
        title: tk("Finish & Merge: Edit Individual Documents"),
        detail: tk("Docs · mail merge: every recipient in one new document, a section each"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.finish_merge_doc(docs_ui::MergeFinish::Edit, w, cx)
            })
        },
    },
    Command {
        title: tk("Finish & Merge: Save as PDF, One per Recipient…"),
        detail: tk("Docs · mail merge: a PDF for each recipient, named from a field"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.finish_merge_doc(docs_ui::MergeFinish::Pdf, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Bookmark…"),
        detail: tk("Docs · name the selection to go to it or refer to it"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.open_bookmark_dialog_doc(w, cx))
        },
    },
    Command {
        title: tk("Insert Cross-reference…"),
        detail: tk("Docs · to a heading, bookmark, footnote, endnote or caption"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_xref_dialog_doc(w, cx)),
    },
    Command {
        title: tk("Update Table of Contents"),
        detail: tk("Docs · rebuild it from the headings, with page numbers"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.update_table_doc(w, cx)),
    },
    Command {
        title: tk("Check Thesis Format"),
        detail: tk(
            "Docs · margins, fonts, spacing, headings, captions, citations, page numbers against the campus guide; Fix and Fix All",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.toggle_thesis_check_doc(w, cx)),
    },
    Command {
        title: tk("Apply Thesis Format"),
        detail: tk(
            "Docs · page setup, styles, BAB headings, captions, sections and page numbers as the guide says (one undo step)",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.apply_thesis_format_doc(w, cx)),
    },
    Command {
        title: tk("Thesis Format…"),
        detail: tk(
            "Docs · edit, save, import or export the thesis format (pedoman) this document follows",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_thesis_profile_doc(w, cx)),
    },
    Command {
        title: tk("Title Page Details…"),
        detail: tk(
            "Docs · fill the thesis title page: title, name, NIM, program, faculty, university, logo",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_thesis_details_doc(w, cx)),
    },
    Command {
        title: tk("Make Defense Slides…"),
        detail: tk(
            "Docs · a first draft of the sidang deck from this thesis, opened in Slides: questions, method, results, conclusion",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_defense_slides_doc(w, cx)),
    },
    Command {
        title: tk("Insert Citation…"),
        detail: tk("Docs · from Zotero, or from the sources imported into the document"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.open_citation_dialog_doc(w, cx))
        },
    },
    Command {
        title: tk("Insert Bibliography"),
        detail: tk("Docs · the list of every cited source, in the citation style"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.insert_bibliography_doc(w, cx)),
    },
    Command {
        title: tk("Refresh Citations"),
        detail: tk(
            "Docs · Zotero and Mendeley citations and the bibliography, in the document's style",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.refresh_citations_doc(w, cx)),
    },
    Command {
        title: tk("Citation Style…"),
        detail: tk("Docs · APA, IEEE, Harvard, Chicago, Vancouver, MLA; Indonesian or English"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.open_citation_style_doc(w, cx)),
    },
    Command {
        title: tk("Import Sources…"),
        detail: tk("Docs · a .bib, RIS or CSL-JSON file, to cite without Zotero"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.import_sources_doc(w, cx)),
    },
    Command {
        title: tk("Insert Section Break (Next Page)"),
        detail: tk("Docs · a new section with its own page setup, headers and footers"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.insert_section_break_doc(w, cx))
        },
    },
    Command {
        title: tk("Columns: One"),
        detail: tk("Docs · the caret's section (or the selected text) in one column"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.column_preset_doc(docs_engine::ColumnPreset::One, w, cx)
            })
        },
    },
    Command {
        title: tk("Columns: Two"),
        detail: tk("Docs · two columns of equal width"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.column_preset_doc(docs_engine::ColumnPreset::Two, w, cx)
            })
        },
    },
    Command {
        title: tk("Columns: Three"),
        detail: tk("Docs · three columns of equal width"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.column_preset_doc(docs_engine::ColumnPreset::Three, w, cx)
            })
        },
    },
    Command {
        title: tk("Columns: Left"),
        detail: tk("Docs · two columns, the left one narrower"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.column_preset_doc(docs_engine::ColumnPreset::Left, w, cx)
            })
        },
    },
    Command {
        title: tk("Columns: Right"),
        detail: tk("Docs · two columns, the right one narrower"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.column_preset_doc(docs_engine::ColumnPreset::Right, w, cx)
            })
        },
    },
    Command {
        title: tk("More Columns…"),
        detail: tk("Docs · number of columns, widths and spacing, line between, apply to"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.toggle_columns_menu(None, true, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Column Break"),
        detail: tk("Docs · the text after the caret starts the next column"),
        keys: "Ctrl Shift Enter",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.insert_column_break_doc(w, cx)),
    },
    Command {
        title: tk("Track Changes"),
        detail: tk("Docs · turn on or off: your typing and deletions are marked for review"),
        keys: "Ctrl Shift E",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| v.toggle_track_changes_doc(w, cx))
        },
    },
    Command {
        title: tk("Insert Footnote"),
        detail: tk("Docs · a numbered note at the bottom of the page"),
        keys: "Ctrl Alt F",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.insert_note_doc(docs_engine::NoteKind::Footnote, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Endnote"),
        detail: tk("Docs · a numbered note at the end of the document"),
        keys: "Ctrl Alt D",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.insert_note_doc(docs_engine::NoteKind::Endnote, w, cx)
            })
        },
    },
    Command {
        title: tk("Edit Footnote or Endnote"),
        detail: tk("Docs · the note whose number is at the caret"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.edit_note_doc(w, cx)),
    },
    Command {
        title: tk("Delete Footnote or Endnote"),
        detail: tk("Docs · the note being edited, or the one whose number is at the caret"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.delete_note_doc(w, cx)),
    },
    Command {
        title: tk("New Comment"),
        detail: tk("Docs · on the selection or the word at the caret"),
        keys: "Ctrl Alt M",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.new_comment_doc(w, cx)),
    },
    Command {
        title: tk("Show or Hide Comments"),
        detail: tk("Docs · the comment cards beside the pages"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, _, cx| v.toggle_comments_doc(cx)),
    },
    Command {
        title: tk("Accept Tracked Change"),
        detail: tk("Docs · the insertion or deletion at the caret, then the next one"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.accept_change_doc(w, cx)),
    },
    Command {
        title: tk("Reject Tracked Change"),
        detail: tk("Docs · the insertion or deletion at the caret, then the next one"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.reject_change_doc(w, cx)),
    },
    Command {
        title: tk("Accept All Tracked Changes"),
        detail: tk("Docs · insertions, deletions, paragraph marks and formatting"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.resolve_all_doc(true, w, cx)),
    },
    Command {
        title: tk("Reject All Tracked Changes"),
        detail: tk("Docs · back to the text before the changes"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.resolve_all_doc(false, w, cx)),
    },
    Command {
        title: tk("Next Tracked Change"),
        detail: tk("Docs · select the next insertion or deletion"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.next_change_doc(true, w, cx)),
    },
    Command {
        title: tk("Previous Tracked Change"),
        detail: tk("Docs · select the previous insertion or deletion"),
        keys: "",
        run: |ws, window, cx| ws.with_docs(window, cx, |v, w, cx| v.next_change_doc(false, w, cx)),
    },
    Command {
        title: tk("Paper Size: A4"),
        detail: tk("Docs · page size, 21 × 29.7 cm"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_paper_doc(docs_ui::PaperSize::A4, w, cx)
            })
        },
    },
    Command {
        title: tk("Paper Size: Letter"),
        detail: tk("Docs · page size, 21.59 × 27.94 cm"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_paper_doc(docs_ui::PaperSize::Letter, w, cx)
            })
        },
    },
    Command {
        title: tk("Paper Size: Legal"),
        detail: tk("Docs · page size, 21.59 × 35.56 cm"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_paper_doc(docs_ui::PaperSize::Legal, w, cx)
            })
        },
    },
    Command {
        title: tk("Paper Size: A5"),
        detail: tk("Docs · page size, 14.8 × 21 cm"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_paper_doc(docs_ui::PaperSize::A5, w, cx)
            })
        },
    },
    Command {
        title: tk("Paper Size: F4 / Folio"),
        detail: tk("Docs · page size, 21.5 × 33 cm"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_paper_doc(docs_ui::PaperSize::F4, w, cx)
            })
        },
    },
    Command {
        title: tk("Orientation: Portrait"),
        detail: tk("Docs · page setup"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_orientation_doc(docs_ui::Orientation::Portrait, w, cx)
            })
        },
    },
    Command {
        title: tk("Orientation: Landscape"),
        detail: tk("Docs · page setup"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_orientation_doc(docs_ui::Orientation::Landscape, w, cx)
            })
        },
    },
    Command {
        title: tk("Margins: Normal"),
        detail: tk("Docs · 2.54 cm all sides"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_margins_doc(docs_ui::MarginPreset::Normal, w, cx)
            })
        },
    },
    Command {
        title: tk("Margins: Narrow"),
        detail: tk("Docs · 1.27 cm all sides"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_margins_doc(docs_ui::MarginPreset::Narrow, w, cx)
            })
        },
    },
    Command {
        title: tk("Margins: Moderate"),
        detail: tk("Docs · 2.54 cm top/bottom, 1.91 cm sides"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_margins_doc(docs_ui::MarginPreset::Moderate, w, cx)
            })
        },
    },
    Command {
        title: tk("Margins: Wide"),
        detail: tk("Docs · 2.54 cm top/bottom, 5.08 cm sides"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, w, cx| {
                v.set_margins_doc(docs_ui::MarginPreset::Wide, w, cx)
            })
        },
    },
    Command {
        title: tk("Spelling…"),
        detail: tk(
            "Sheets · check the spelling of the text cells, from the active cell or in the selection",
        ),
        keys: "F7",
        run: |ws, window, cx| ws.with_sheets(window, cx, |v, w, cx| v.spelling_doc(w, cx)),
    },
    Command {
        title: tk("New Note / Edit Note"),
        detail: tk("Sheets · write a note on the active cell (Review > Notes)"),
        keys: "Shift+F2",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.note_command(NoteCommand::Edit, w, cx)
            })
        },
    },
    Command {
        title: tk("Delete Note"),
        detail: tk("Sheets · delete the notes of the selected cells"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.note_command(NoteCommand::Delete, w, cx)
            })
        },
    },
    Command {
        title: tk("Show/Hide Note"),
        detail: tk("Sheets · keep the active cell's note shown, or show it only on hover"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.note_command(NoteCommand::ShowHide, w, cx)
            })
        },
    },
    Command {
        title: tk("Show All Notes"),
        detail: tk("Sheets · show every note, or only on hover again"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.note_command(NoteCommand::ShowAll, w, cx)
            })
        },
    },
    Command {
        title: tk("Next Note"),
        detail: tk("Sheets · go to the next cell with a note"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.note_command(NoteCommand::Next, w, cx)
            })
        },
    },
    Command {
        title: tk("Previous Note"),
        detail: tk("Sheets · go to the previous cell with a note"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets(window, cx, |v, w, cx| {
                v.note_command(NoteCommand::Previous, w, cx)
            })
        },
    },
    Command {
        title: tk("Let Formulas Download from the Internet"),
        detail: tk("Sheets · IMAGE and WEBSERVICE (turn on or off)"),
        keys: "",
        run: |ws, _, cx| {
            let text = if sheets_ui::toggle_web_formulas(cx) {
                i18n::t("Formulas may download from the internet (IMAGE, WEBSERVICE)")
            } else {
                i18n::t(
                    "Formulas don't download from the internet: IMAGE and WEBSERVICE show #BLOCKED!",
                )
            };
            ws.notice(text.into(), cx);
        },
    },
    Command {
        title: tk("Check Spelling as You Type"),
        detail: tk("Docs, Slides · underline misspelled words in red"),
        keys: "",
        run: |_, _, cx| kantor_ui::spelling::toggle(cx),
    },
    Command {
        title: tk("Toggle Ruler"),
        detail: tk("Docs · show or hide the ruler"),
        keys: "",
        run: |_, _, cx| docs_ui::toggle_ruler(cx),
    },
    Command {
        title: tk("Zoom In"),
        detail: tk("Docs, Sheets, PDF · zoom in"),
        keys: "Ctrl =",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| v.zoom_step(true, None, cx));
            ws.with_notes(window, cx, |v, _, cx| {
                v.zoom_by(kantor_ui::metrics::ZOOM_STEP, cx)
            });
            ws.with_docs(window, cx, |v, _, cx| {
                v.zoom_by(kantor_ui::metrics::ZOOM_STEP, cx)
            });
            ws.with_sheets_any(window, cx, |v, w, cx| v.zoom_step_doc(true, w, cx));
        },
    },
    Command {
        title: tk("Zoom Out"),
        detail: tk("Docs, Sheets, PDF · zoom out"),
        keys: "Ctrl -",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| v.zoom_step(false, None, cx));
            ws.with_notes(window, cx, |v, _, cx| {
                v.zoom_by(1.0 / kantor_ui::metrics::ZOOM_STEP, cx)
            });
            ws.with_docs(window, cx, |v, _, cx| {
                v.zoom_by(1.0 / kantor_ui::metrics::ZOOM_STEP, cx)
            });
            ws.with_sheets_any(window, cx, |v, w, cx| v.zoom_step_doc(false, w, cx));
        },
    },
    Command {
        title: tk("Zoom to 100%"),
        detail: tk("Sheets · show the sheet at its actual size"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets_any(window, cx, |v, w, cx| v.set_zoom_doc(100, w, cx)),
    },
    Command {
        title: tk("Zoom to Selection"),
        detail: tk("Sheets · zoom so the selected cells fill the window"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_sheets_any(window, cx, |v, w, cx| v.zoom_to_selection_doc(w, cx))
        },
    },
    Command {
        title: tk("Zoom…"),
        detail: tk("Sheets · View ▸ Zoom: 200%, 100%, 75%, 50%, 25%, fit selection or custom"),
        keys: "",
        run: |ws, window, cx| ws.with_sheets_any(window, cx, |v, w, cx| v.zoom_dialog_doc(w, cx)),
    },
    Command {
        title: tk("Actual Size"),
        detail: tk("Docs · page zoom 100% · PDF: Ctrl+1"),
        keys: "Ctrl 0",
        run: |ws, window, cx| {
            ws.with_docs(window, cx, |v, _, cx| v.set_zoom(1.0, cx));
            ws.with_notes(window, cx, |v, _, cx| v.set_zoom(1.0, cx));
            ws.with_pdf(window, cx, |v, _, cx| {
                v.set_zoom(pdf_ui::Zoom::Percent(1.0), None, cx)
            });
        },
    },
    Command {
        title: tk("Fit Width"),
        detail: tk("PDF · the pages fill the window's width"),
        keys: "Ctrl 2",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| {
                v.set_zoom(pdf_ui::Zoom::FitWidth, None, cx)
            })
        },
    },
    Command {
        title: tk("Fit Page"),
        detail: tk("PDF · a whole page in the window"),
        keys: "Ctrl 0",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| {
                v.set_zoom(pdf_ui::Zoom::FitPage, None, cx)
            })
        },
    },
    Command {
        title: tk("Rotate View Clockwise"),
        detail: tk("PDF · turn the pages on screen (the file isn't changed)"),
        keys: "Ctrl ]",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, _, cx| v.rotate(true, cx)),
    },
    Command {
        title: tk("Rotate View Counterclockwise"),
        detail: tk("PDF · turn the pages on screen (the file isn't changed)"),
        keys: "Ctrl [",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, _, cx| v.rotate(false, cx)),
    },
    Command {
        title: tk("Page Thumbnails"),
        detail: tk("PDF · show or hide the page thumbnails"),
        keys: "F4",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| {
                v.toggle_panel(pdf_ui::Panel::Thumbnails, cx)
            })
        },
    },
    Command {
        title: tk("Bookmarks"),
        detail: tk("PDF · show or hide the document's bookmarks"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| {
                v.toggle_panel(pdf_ui::Panel::Bookmarks, cx)
            })
        },
    },
    Command {
        title: tk("Signatures"),
        detail: tk("PDF · show the digital signatures and whether they are valid"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| {
                v.toggle_panel(pdf_ui::Panel::Signatures, cx)
            })
        },
    },
    Command {
        title: tk("Let Signature Checks Use the Internet"),
        detail: tk(
            "PDF · fetch missing certificates and revocation status when you ask (turn on or off)",
        ),
        keys: "",
        run: |ws, _, cx| {
            let text = if pdf_ui::toggle_online_signature_checks(cx) {
                i18n::t("Signature checks may use the internet when you click Check Online")
            } else {
                i18n::t("Signature checks use only what the file contains")
            };
            ws.notice(text.into(), cx);
        },
    },
    Command {
        title: tk("Go to Page…"),
        detail: tk("PDF · type a page number"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.focus_page_box(w, cx)),
    },
    Command {
        title: tk("Comment"),
        detail: tk("PDF · highlight, notes, text boxes, drawing and stamps"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| v.set_mode(pdf_ui::Mode::Comment, cx))
        },
    },
    Command {
        title: tk("Fill & Sign"),
        detail: tk("PDF · fill in forms, add text, dates, marks, signatures and stamps"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| {
                v.set_mode(pdf_ui::Mode::FillSign, cx)
            })
        },
    },
    Command {
        title: tk("Add Image / Stamp…"),
        detail: tk("PDF · place a PNG or JPEG picture, such as a company stamp, on a page"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.add_image_stamp(None, w, cx)),
    },
    Command {
        title: tk("Add Signature…"),
        detail: tk("PDF · draw, type or pick a picture of your signature"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.add_signature(w, cx)),
    },
    Command {
        title: tk("Sign with Certificate…"),
        detail: tk(
            "PDF · digitally sign with your certificate (.p12/.pfx file, token or system store)",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.sign_with_certificate(w, cx)),
    },
    Command {
        title: tk("Add e-Meterai…"),
        detail: tk("PDF · stamp an e-meterai through your provider account (VIDA, Mekari Sign)"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.add_emeterai(w, cx)),
    },
    Command {
        title: tk("Sign with Provider…"),
        detail: tk(
            "PDF · certified electronic signature from your account at a licensed provider (PSrE)",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.sign_with_provider(w, cx)),
    },
    Command {
        title: tk("e-Sign Providers…"),
        detail: tk("PDF · set up e-meterai and certified-signature provider accounts"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.open_esign_providers(w, cx)),
    },
    Command {
        title: tk("Place on Pages…"),
        detail: tk("PDF · copy the selected stamp to every page or the pages you type"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.place_on_pages(w, cx)),
    },
    Command {
        title: tk("Comments"),
        detail: tk("PDF · show or hide the list of comments"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_pdf(window, cx, |v, _, cx| {
                v.toggle_panel(pdf_ui::Panel::Comments, cx)
            })
        },
    },
    Command {
        title: tk("Reset Form"),
        detail: tk("PDF · put every form field back to its default"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, _, cx| v.reset_form(cx)),
    },
    Command {
        title: tk("Organize Pages"),
        detail: tk("PDF · all pages as a grid: drag to reorder, rotate, delete, insert"),
        keys: "Ctrl Shift O",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.toggle_organize(w, cx)),
    },
    Command {
        title: tk("Rotate Pages Left"),
        detail: tk("PDF · turn the selected pages counterclockwise (saved in the file)"),
        keys: "Ctrl Shift [",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, _, cx| v.rotate_pages(false, cx)),
    },
    Command {
        title: tk("Rotate Pages Right"),
        detail: tk("PDF · turn the selected pages clockwise (saved in the file)"),
        keys: "Ctrl Shift ]",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, _, cx| v.rotate_pages(true, cx)),
    },
    Command {
        title: tk("Delete Pages"),
        detail: tk("PDF · delete the selected pages"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, _, cx| v.delete_pages(cx)),
    },
    Command {
        title: tk("Duplicate Pages"),
        detail: tk("PDF · copies of the selected pages after them"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, _, cx| v.duplicate_pages(cx)),
    },
    Command {
        title: tk("Extract Pages…"),
        detail: tk("PDF · save the selected pages as a new PDF"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.extract_pages(w, cx)),
    },
    Command {
        title: tk("Insert Pages from File…"),
        detail: tk("PDF · pages of other PDFs or pictures, after the selected page"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.insert_from_file(true, w, cx)),
    },
    Command {
        title: tk("Insert Blank Page"),
        detail: tk("PDF · a blank page after the selected page"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, _, cx| v.insert_blank_page(true, cx)),
    },
    Command {
        title: tk("Combine Files…"),
        detail: tk("PDF · PDFs and pictures in one new PDF"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.combine_files(w, cx)),
    },
    Command {
        title: tk("Split Document…"),
        detail: tk("PDF · into files of N pages, at bookmarks or by page ranges"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.split_doc(w, cx)),
    },
    Command {
        title: tk("Add Page Numbers…"),
        detail: tk("PDF · number the pages"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.add_page_numbers(w, cx)),
    },
    Command {
        title: tk("Watermark…"),
        detail: tk("PDF · text across the pages, such as DRAFT"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.add_watermark(w, cx)),
    },
    Command {
        title: tk("Reduce File Size…"),
        detail: tk("PDF · save a smaller copy"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.reduce_file_size(w, cx)),
    },
    Command {
        title: tk("Batch…"),
        detail: tk("PDF · stamp, sign, fill or number many PDFs at once"),
        keys: "",
        run: |ws, window, cx| ws.with_pdf(window, cx, |v, w, cx| v.open_batch(w, cx)),
    },
    Command {
        title: tk("New Presentation"),
        detail: "Slides",
        keys: "Ctrl Alt N",
        run: |ws, window, cx| ws.new_presentation(&NewPresentation, window, cx),
    },
    Command {
        title: tk("New Note"),
        detail: "Notes",
        keys: "",
        run: |ws, window, cx| ws.new_note(&NewNote, window, cx),
    },
    Command {
        title: tk("New Qualitative Project"),
        detail: tk("Qualitative · code interviews, FGDs and open questionnaire answers"),
        keys: "",
        run: |ws, window, cx| ws.new_qual_project(&NewQualProject, window, cx),
    },
    Command {
        title: tk("Import Transcripts…"),
        detail: tk(
            "Qualitative · .docx, .odt or .txt interviews into the project; the files stay as they are",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_qual(window, cx, |v, w, cx| v.import_files(false, w, cx)),
    },
    Command {
        title: tk("Import FGD Transcripts…"),
        detail: tk("Qualitative · each speaker label (Informan 2:) becomes a case"),
        keys: "",
        run: |ws, window, cx| ws.with_qual(window, cx, |v, w, cx| v.import_files(true, w, cx)),
    },
    Command {
        title: tk("Import Open Questionnaire Answers…"),
        detail: tk(
            "Qualitative · each open-ended question of a Google Forms export becomes a transcript, each respondent a case",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_qual(window, cx, |v, w, cx| v.import_survey(w, cx)),
    },
    Command {
        title: tk("Code Selection…"),
        detail: tk("Qualitative · apply a code to the selected text, or make a new one"),
        keys: "C",
        run: |ws, window, cx| {
            ws.with_qual(window, cx, |v, w, cx| {
                v.open_picker(qual_ui::PickMode::Apply, w, cx)
            })
        },
    },
    Command {
        title: tk("Search Transcripts…"),
        detail: tk(
            "Qualitative · find words in every transcript and code all hits, their sentences or paragraphs",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_qual(window, cx, |v, w, cx| v.open_search(w, cx)),
    },
    Command {
        title: tk("Filter Coding…"),
        detail: tk(
            "Qualitative · show some coders’ coding or cases with some attributes (gender = P; semester >= 8)",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_qual(window, cx, |v, w, cx| v.open_filter(w, cx)),
    },
    Command {
        title: tk("Suggest Codes with Paparan AI…"),
        detail: tk(
            "Qualitative · Paparan AI suggests codes for the transcript or the selection; you accept or reject each",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_qual(window, cx, |v, w, cx| v.suggest_codes(w, cx)),
    },
    Command {
        title: tk("Find Code…"),
        detail: tk("Qualitative · go to a code and its segments"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_qual(window, cx, |v, w, cx| {
                v.open_picker(qual_ui::PickMode::Find, w, cx)
            })
        },
    },
    Command {
        title: tk("Export Thematic Report (Indonesian)…"),
        detail: tk("Qualitative · themes, codes, descriptions and quotes for Chapter 4 as .docx"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_qual(window, cx, |v, w, cx| {
                v.export_report(qual_engine::Lang::Id, w, cx)
            })
        },
    },
    Command {
        title: tk("Export Thematic Report (English)…"),
        detail: tk("Qualitative · the same report in English"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_qual(window, cx, |v, w, cx| {
                v.export_report(qual_engine::Lang::En, w, cx)
            })
        },
    },
    Command {
        title: tk("Export Codebook and Matrices…"),
        detail: tk(
            "Qualitative · codebook, code by participant, co-occurrence and segments as .xlsx",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_qual(window, cx, |v, w, cx| v.export_workbook(w, cx)),
    },
    Command {
        title: tk("Export REFI-QDA Project…"),
        detail: tk("Qualitative · .qdpx for NVivo, ATLAS.ti and MAXQDA"),
        keys: "",
        run: |ws, window, cx| ws.with_qual(window, cx, |v, w, cx| v.export_qdpx(w, cx)),
    },
    Command {
        title: tk("Merge a Coder’s Copy…"),
        detail: tk(
            "Qualitative · a colleague’s coding of the same transcripts, for agreement (Cohen’s kappa)",
        ),
        keys: "",
        run: |ws, window, cx| ws.with_qual(window, cx, |v, w, cx| v.merge_copy(w, cx)),
    },
    Command {
        title: tk("Reading View"),
        detail: tk("Notes · the note formatted, not editable"),
        keys: "Ctrl E",
        run: |ws, window, cx| {
            ws.with_notes(window, cx, |v, _, cx| {
                let m = if v.mode() == notes_ui::Mode::Reading {
                    notes_ui::Mode::Live
                } else {
                    notes_ui::Mode::Reading
                };
                v.set_mode(m, cx)
            })
        },
    },
    Command {
        title: tk("Source Mode"),
        detail: tk("Notes · every line as typed"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_notes(window, cx, |v, _, cx| {
                let m = if v.mode() == notes_ui::Mode::Source {
                    notes_ui::Mode::Live
                } else {
                    notes_ui::Mode::Source
                };
                v.set_mode(m, cx)
            })
        },
    },
    Command {
        title: tk("Save as Word Document…"),
        detail: tk("Notes · a .docx made from the note"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_notes(window, cx, |v, _, cx| v.export(notes_ui::Export::Word, cx))
        },
    },
    Command {
        title: tk("Save Note as PDF…"),
        detail: tk("Notes · a PDF made from the note"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_notes(window, cx, |v, _, cx| v.export(notes_ui::Export::Pdf, cx))
        },
    },
    Command {
        title: tk("Make Slides from Note…"),
        detail: tk("Notes · a .pptx deck, one slide per heading"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_notes(window, cx, |v, _, cx| {
                v.export(notes_ui::Export::Slides, cx)
            })
        },
    },
    Command {
        title: tk("Open Folder as Vault…"),
        detail: tk("Notes · a folder of notes with links, backlinks and a graph"),
        keys: "",
        run: |ws, window, cx| ws.open_vault(window, cx),
    },
    Command {
        title: tk("Graph View"),
        detail: tk("Notes · every note of the vault and its links"),
        keys: "Ctrl G",
        run: |ws, window, cx| ws.with_notes(window, cx, |v, _, cx| v.toggle_graph(false, cx)),
    },
    Command {
        title: tk("Local Graph"),
        detail: tk("Notes · this note and the notes it links with"),
        keys: "",
        run: |ws, window, cx| ws.with_notes(window, cx, |v, _, cx| v.toggle_graph(true, cx)),
    },
    Command {
        title: tk("Search in Vault"),
        detail: tk("Notes · find text in every note of the vault"),
        keys: "Ctrl Shift F",
        run: |ws, window, cx| ws.with_notes(window, cx, |v, w, cx| v.open_search(w, cx)),
    },
    Command {
        title: tk("Vault Tags"),
        detail: tk("Notes · every #tag in the vault and how many notes have it"),
        keys: "",
        run: |ws, window, cx| ws.with_notes(window, cx, |v, _, cx| v.show_tags(cx)),
    },
    Command {
        title: tk("Backlinks"),
        detail: tk("Notes · the notes that link to this one"),
        keys: "",
        run: |ws, window, cx| ws.with_notes(window, cx, |v, _, cx| v.toggle_backlinks(cx)),
    },
    Command {
        title: tk("Rename Note…"),
        detail: tk("Notes · links to it are updated in every note"),
        keys: "",
        run: |ws, window, cx| ws.with_notes(window, cx, |v, w, cx| v.rename_note(w, cx)),
    },
    Command {
        title: tk("Undo Note Rename"),
        detail: tk("Notes · put back the last rename and its links"),
        keys: "",
        run: |ws, window, cx| ws.with_notes(window, cx, |v, _, cx| v.undo_rename(cx)),
    },
    Command {
        title: tk("New Slide"),
        detail: "Slides",
        keys: "Ctrl M",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.new_slide_doc(w, cx)),
    },
    Command {
        title: tk("Duplicate Slide"),
        detail: "Slides",
        keys: "Ctrl D",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.duplicate_slide_doc(w, cx)),
    },
    Command {
        title: tk("Delete Slide"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.delete_slide_doc(w, cx)),
    },
    Command {
        title: tk("Move Slide Up"),
        detail: "Slides",
        keys: "Ctrl Up",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.move_slide_doc(true, w, cx)),
    },
    Command {
        title: tk("Move Slide Down"),
        detail: "Slides",
        keys: "Ctrl Down",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.move_slide_doc(false, w, cx)),
    },
    Command {
        title: tk("Duplicate Shape"),
        detail: tk("Slides · the selected shape"),
        keys: "Ctrl D",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.duplicate_doc(w, cx)),
    },
    Command {
        title: tk("Group"),
        detail: tk("Slides · the selected shapes"),
        keys: "Ctrl G",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.group_doc(w, cx)),
    },
    Command {
        title: tk("Ungroup"),
        detail: tk("Slides · the selected group"),
        keys: "Ctrl Shift G",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.ungroup_doc(w, cx)),
    },
    Command {
        title: tk("Regroup"),
        detail: tk("Slides · the last ungrouped group"),
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.regroup_doc(w, cx)),
    },
    Command {
        title: tk("Convert to Shapes"),
        detail: tk("Slides · the selected SmartArt"),
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.convert_to_shapes_doc(w, cx)),
    },
    Command {
        title: tk("Bulleted List"),
        detail: tk("Slides · Tab / Shift Tab change the level"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| v.toggle_list_doc(false, w, cx))
        },
    },
    Command {
        title: tk("Numbered List"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.toggle_list_doc(true, w, cx)),
    },
    Command {
        title: tk("Font…"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.open_font_menu_doc(w, cx)),
    },
    Command {
        title: tk("Font Size…"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.open_size_menu_doc(w, cx)),
    },
    Command {
        title: tk("Text Colour…"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| v.open_text_color_menu_doc(w, cx))
        },
    },
    Command {
        title: tk("Larger Font"),
        detail: "Slides",
        keys: "Ctrl Shift >",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.format_text_doc(slides_engine::TextChange::SizeStep(true), w, cx)
            })
        },
    },
    Command {
        title: tk("Smaller Font"),
        detail: "Slides",
        keys: "Ctrl Shift <",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.format_text_doc(slides_engine::TextChange::SizeStep(false), w, cx)
            })
        },
    },
    Command {
        title: tk("Strikethrough"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.toggle_strike_doc(w, cx)),
    },
    Command {
        title: tk("Clear Formatting"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.format_text_doc(slides_engine::TextChange::Clear, w, cx)
            })
        },
    },
    Command {
        title: tk("Align Left"),
        detail: "Slides",
        keys: "Ctrl L",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.set_align_doc(slides_engine::Align::Left, w, cx)
            })
        },
    },
    Command {
        title: tk("Align Center"),
        detail: "Slides",
        keys: "Ctrl E",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.set_align_doc(slides_engine::Align::Center, w, cx)
            })
        },
    },
    Command {
        title: tk("Align Right"),
        detail: "Slides",
        keys: "Ctrl R",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.set_align_doc(slides_engine::Align::Right, w, cx)
            })
        },
    },
    Command {
        title: tk("Justify"),
        detail: "Slides",
        keys: "Ctrl J",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.set_align_doc(slides_engine::Align::Justify, w, cx)
            })
        },
    },
    Command {
        title: tk("Line Spacing…"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.open_spacing_menu_doc(w, cx)),
    },
    Command {
        title: tk("Shape Fill…"),
        detail: tk("Slides · theme, standard or any colour, no fill"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| v.open_paint_menu_doc(false, w, cx))
        },
    },
    Command {
        title: tk("Shape Outline…"),
        detail: tk("Slides · colour and width"),
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| v.open_paint_menu_doc(true, w, cx))
        },
    },
    Command {
        title: tk("Toggle Speaker Notes"),
        detail: tk("Slides · the notes pane under the slide"),
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.toggle_notes_doc(w, cx)),
    },
    Command {
        title: tk("Insert Text Box"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.insert_text_box_doc(w, cx)),
    },
    Command {
        title: tk("Insert Equation"),
        detail: tk("Slides · LaTeX or a/b in a new text box, saved as a PowerPoint equation"),
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.insert_equation_doc(w, cx)),
    },
    Command {
        title: tk("Insert Rectangle"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.insert_shape_doc(slides_engine::Geom::Rect, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Ellipse"),
        detail: "Slides",
        keys: "",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| {
                v.insert_shape_doc(slides_engine::Geom::Ellipse, w, cx)
            })
        },
    },
    Command {
        title: tk("Insert Picture…"),
        detail: tk("Slides · PNG or JPEG"),
        keys: "",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.insert_image_doc(w, cx)),
    },
    Command {
        title: tk("Present"),
        detail: tk("Slides · from the first slide"),
        keys: "F5",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.present_doc(true, w, cx)),
    },
    Command {
        title: tk("Present From This Slide"),
        detail: "Slides",
        keys: "Shift F5",
        run: |ws, window, cx| ws.with_slides(window, cx, |v, w, cx| v.present_doc(false, w, cx)),
    },
    Command {
        title: tk("Present in Presenter View"),
        detail: tk("Slides · notes, timer and next slide"),
        keys: "Alt F5",
        run: |ws, window, cx| {
            ws.with_slides(window, cx, |v, w, cx| v.present_presenter_view_doc(w, cx))
        },
    },
    Command {
        title: tk("Paparan AI Chat"),
        detail: tk("Make a deck, a document or a workbook with AI"),
        keys: "",
        run: |ws, window, cx| ws.toggle_chat(&ToggleChat, window, cx),
    },
    Command {
        title: tk("AI Settings"),
        detail: tk("Provider, API key, model · off by default"),
        keys: "",
        run: |ws, window, cx| ws.open_ai_settings(&kantor_ui::ai::OpenAiSettings, window, cx),
    },
    Command {
        title: tk("Ask AI for a Formula…"),
        detail: tk("Sheets · describe it in English or Indonesian"),
        keys: "",
        run: |ws, window, cx| ws.ask_for_formula(&kantor_ui::ai::AskForFormula, window, cx),
    },
    Command {
        title: tk("Explain This Formula"),
        detail: tk("Sheets · AI, active cell"),
        keys: "",
        run: |ws, window, cx| ws.explain_formula(&kantor_ui::ai::ExplainFormula, window, cx),
    },
    Command {
        title: tk("Rewrite / Translate Selection…"),
        detail: tk("Docs · AI: Indonesian ↔ English, formal, shorter, grammar"),
        keys: "",
        run: |ws, window, cx| ws.rewrite_selection(&kantor_ui::ai::RewriteSelection, window, cx),
    },
    Command {
        title: tk("Choose Theme…"),
        detail: tk("Light, dark, follow system, Omarchy, Ghostty"),
        keys: "",
        run: |ws, window, cx| ws.open_palette(PaletteMode::themes(cx), window, cx),
    },
    Command {
        title: tk("Theme: Light"),
        detail: tk("Appearance · Kantor Light"),
        keys: "",
        run: |ws, _, cx| ws.choose_theme(ThemeId::Light, cx),
    },
    Command {
        title: tk("Theme: Dark"),
        detail: tk("Appearance · Kantor Dark"),
        keys: "",
        run: |ws, _, cx| ws.choose_theme(ThemeId::Dark, cx),
    },
    Command {
        title: tk("Theme: Follow System"),
        detail: tk("Appearance · light or dark as your system is set"),
        keys: "",
        run: |ws, _, cx| ws.choose_theme(ThemeId::System, cx),
    },
    Command {
        title: tk("Choose UI Font…"),
        detail: "SF Pro, Inter, …",
        keys: "",
        run: |ws, window, cx| ws.open_palette(PaletteMode::fonts(cx), window, cx),
    },
    Command {
        title: tk("Turn Autosave On or Off"),
        detail: tk("Saves .xlsx/.docx/.pptx files with a name after you stop typing"),
        keys: "",
        run: |ws, _, cx| ws.toggle_autosave(cx),
    },
    Command {
        title: super::opening::OPEN_IN_TABS,
        detail: tk("A file opened from your file manager gets a tab here, or its own window"),
        keys: "",
        run: |ws, _, cx| ws.toggle_open_in_tabs(cx),
    },
    Command {
        title: tk("Recover Unsaved Work…"),
        detail: tk("Documents left unsaved when Kantor closed unexpectedly"),
        keys: "",
        run: |ws, window, cx| ws.reoffer_recovery(window, cx),
    },
    Command {
        title: tk("What's New"),
        detail: tk("What changed in each release of Kantor"),
        keys: "",
        run: |ws, window, cx| ws.open_whats_new(window, cx),
    },
    Command {
        title: tk("Check for Updates…"),
        detail: tk("Kantor {} · sends only its version and OS"),
        keys: "",
        run: |ws, _, cx| ws.check_for_updates(true, cx),
    },
    Command {
        title: tk("Restart to Update"),
        detail: tk("Install the downloaded update and reopen your documents"),
        keys: "",
        run: |ws, window, cx| ws.restart_to_update(window, cx),
    },
    Command {
        title: tk("Quit Kantor"),
        detail: "",
        keys: "Ctrl Q",
        run: |ws, window, cx| ws.request_quit(window, cx),
    },
];

/// A theme's name in the interface language.
pub(super) fn theme_label(id: &ThemeId) -> &str {
    match id {
        ThemeId::System => t("Follow System"),
        ThemeId::Light => t("Kantor Light"),
        ThemeId::Dark => t("Kantor Dark"),
        ThemeId::FollowOmarchy => t("Follow Omarchy"),
        ThemeId::Omarchy(n) | ThemeId::Ghostty(n) => n,
    }
}

impl Workspace {
    /// Commit a theme from a palette command (no picker).
    pub(super) fn choose_theme(&mut self, id: ThemeId, cx: &mut Context<Self>) {
        self.message = tf("Theme: {}", &[&theme_label(&id)]).into();
        theme::set_theme(id, cx);
        cx.notify();
    }
}

/// What the palette is listing.
pub(super) enum PaletteMode {
    Commands,
    Themes(Vec<ThemeEntry>),
    /// `None` = automatic font choice.
    Fonts(Vec<Option<String>>),
}

impl PaletteMode {
    pub(super) fn themes(cx: &App) -> Self {
        let mut all = catalog::all(theme::system_dark(cx));
        for e in &mut all {
            if e.group == Group::System {
                e.name = theme_label(&e.id).to_owned();
            }
        }
        Self::Themes(all)
    }

    pub(super) fn fonts(cx: &App) -> Self {
        let mut fonts = vec![None];
        fonts.extend(kantor_ui::fonts::installed(cx).iter().cloned().map(Some));
        Self::Fonts(fonts)
    }

    pub(super) fn len(&self) -> usize {
        match self {
            Self::Commands => COMMANDS.len(),
            Self::Themes(t) => t.len(),
            Self::Fonts(f) => f.len(),
        }
    }

    /// Indices of the items matching `query`, best first. A command matches
    /// by its English or its Indonesian title, whichever scores higher, so
    /// "simpan" and "save" both find Save in either interface language.
    pub(super) fn rank(&self, query: &str) -> Vec<usize> {
        let names: Vec<String> = match self {
            Self::Commands => return rank_commands(query),
            Self::Themes(t) => t.iter().map(|e| e.name.clone()).collect(),
            Self::Fonts(f) => f
                .iter()
                .map(|f| f.clone().unwrap_or_else(|| t("Automatic").to_owned()))
                .collect(),
        };
        fuzzy::rank(query, names.iter().map(String::as_str))
    }

    pub(super) fn placeholder(&self) -> &'static str {
        match self {
            Self::Commands => t("Type a command…"),
            Self::Themes(_) => t("Search themes…"),
            Self::Fonts(_) => t("Search fonts…"),
        }
    }

    pub(super) fn row_height(&self) -> Pixels {
        match self {
            Self::Themes(_) => PALETTE_THEME_ROW_HEIGHT,
            _ => PALETTE_ROW_HEIGHT,
        }
    }

    /// The footer's count, e.g. "12 commands".
    pub(super) fn count_label(&self, count: usize) -> String {
        match self {
            Self::Commands => tf("{} commands", &[&count]),
            Self::Themes(_) => tf("{} themes", &[&count]),
            Self::Fonts(_) => tf("{} fonts", &[&count]),
        }
    }
}

/// [`PaletteMode::rank`] for commands: each title scored in both languages.
fn rank_commands(query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    // A title that starts with the query beats one that has it later
    // ("simpan" → Simpan before Aktifkan atau Nonaktifkan Simpan Otomatis).
    let score = |title: &str| {
        let prefix = !q.is_empty() && title.to_lowercase().starts_with(&q);
        fuzzy::score(query, title).map(|s| s + if prefix { 10 } else { 0 })
    };
    let mut scored: Vec<(usize, i32)> = COMMANDS
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            !super::update::store_hides(c.title) && !super::opening::macos_hides(c.title)
        })
        .filter_map(|(i, c)| {
            let en = score(c.title);
            let id = indonesian(c.title).and_then(score);
            en.max(id).map(|s| (i, s))
        })
        .collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.into_iter().map(|(i, _)| i).collect()
}

/// A command's detail in the interface language (the update check's
/// detail carries the version).
fn command_detail(cmd: &Command) -> String {
    fill(t_dyn(cmd.detail), &[&env!("CARGO_PKG_VERSION")])
}

pub(super) struct Palette {
    mode: PaletteMode,
    input: Entity<InputState>,
    /// Indices into the mode's items, best match first.
    matches: Vec<usize>,
    selected: usize,
    scroll: UniformListScrollHandle,
    _subscription: Subscription,
}

impl Workspace {
    pub(super) fn toggle_palette(
        &mut self,
        _: &TogglePalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette.is_some() {
            self.close_palette(true, window, cx);
        } else {
            self.open_palette(PaletteMode::Commands, window, cx);
        }
    }

    pub(super) fn open_palette(
        &mut self,
        mode: PaletteMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placeholder = mode.placeholder();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subscription = cx.subscribe_in(&input, window, Self::on_palette_input);
        input.update(cx, |i, cx| i.focus(window, cx));
        let matches: Vec<usize> = (0..mode.len()).collect();
        // Start on the active theme/font so the picker opens where you are.
        let selected = match &mode {
            PaletteMode::Commands => 0,
            PaletteMode::Themes(t) => {
                let active = &theme::current(cx).theme;
                t.iter().position(|e| &e.id == active).unwrap_or(0)
            }
            PaletteMode::Fonts(f) => {
                let active = &theme::current(cx).ui_font;
                f.iter().position(|x| x == active).unwrap_or(0)
            }
        };
        let scroll = UniformListScrollHandle::new();
        scroll.scroll_to_item(selected, ScrollStrategy::Center);
        self.palette = Some(Palette {
            mode,
            input,
            matches,
            selected,
            scroll,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Redraw just the palette (typing, moving the highlight); the rest of
    /// the window keeps its last frame.
    pub(super) fn notify_palette(&self, cx: &mut Context<Self>) {
        if let Some(c) = &self.chrome {
            c.palette.update(cx, |_, cx| cx.notify());
        }
    }

    pub(super) fn on_palette_input(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let query = input.read(cx).value().to_string();
                if let Some(p) = self.palette.as_mut() {
                    p.matches = p.mode.rank(&query);
                    p.selected = 0;
                    p.scroll.scroll_to_item(0, ScrollStrategy::Top);
                }
                self.notify_palette(cx);
            }
            InputEvent::PressEnter { .. } => self.run_selected(window, cx),
            _ => {}
        }
    }

    /// Close the palette; `restore` undoes theme/font previews (Esc, click outside).
    pub(super) fn close_palette(
        &mut self,
        restore: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.palette.take() else {
            return;
        };
        if restore && !matches!(p.mode, PaletteMode::Commands) {
            theme::restore(cx);
        }
        // Return focus to whatever the palette covered.
        self.activate(self.active, window, cx);
    }

    pub(super) fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_none() && self.whats_new.open {
            self.close_whats_new(window, cx);
            return;
        }
        self.close_palette(true, window, cx);
    }

    pub(super) fn palette_escape(
        &mut self,
        _: &input::Escape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_palette(true, window, cx);
    }

    pub(super) fn palette_move(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(p) = self.palette.as_mut() else {
            return;
        };
        let n = p.matches.len() as isize;
        if n == 0 {
            return;
        }
        p.selected = (p.selected as isize + delta).rem_euclid(n) as usize;
        p.scroll.scroll_to_item(p.selected, ScrollStrategy::Center);
        self.preview_selected(cx);
        self.notify_palette(cx);
    }

    /// Live preview of the highlighted theme or font.
    pub(super) fn preview_selected(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.palette.as_ref() else {
            return;
        };
        let Some(&ix) = p.matches.get(p.selected) else {
            return;
        };
        match &p.mode {
            PaletteMode::Commands => {}
            PaletteMode::Themes(t) => {
                let palette = t[ix].palette.clone();
                theme::preview_palette(&palette, cx);
            }
            PaletteMode::Fonts(f) => {
                let font = f[ix].clone();
                theme::preview_font(font.as_deref(), cx);
            }
        }
    }

    pub(super) fn palette_up(&mut self, _: &PaletteUp, _: &mut Window, cx: &mut Context<Self>) {
        self.palette_move(-1, cx);
    }

    pub(super) fn palette_down(&mut self, _: &PaletteDown, _: &mut Window, cx: &mut Context<Self>) {
        self.palette_move(1, cx);
    }

    /// Run/apply item `ix` of the current mode.
    pub(super) fn palette_pick(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.palette.take() else {
            return;
        };
        match p.mode {
            PaletteMode::Commands => {
                self.activate(self.active, window, cx);
                if let Some(cmd) = COMMANDS.get(ix) {
                    (cmd.run)(self, window, cx);
                }
            }
            PaletteMode::Themes(t) => {
                if let Some(e) = t.into_iter().nth(ix) {
                    self.message = tf("Theme: {}", &[&e.name]).into();
                    theme::set_theme(e.id, cx);
                }
                self.activate(self.active, window, cx);
            }
            PaletteMode::Fonts(f) => {
                if let Some(font) = f.into_iter().nth(ix) {
                    let name = font.as_deref().unwrap_or(t("Automatic"));
                    self.message = tf("Font: {}", &[&name]).into();
                    theme::set_font(font, cx);
                }
                self.activate(self.active, window, cx);
            }
        }
    }

    pub(super) fn run_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ix = self
            .palette
            .as_ref()
            .and_then(|p| p.matches.get(p.selected).copied());
        match ix {
            Some(ix) => self.palette_pick(ix, window, cx),
            None => self.close_palette(true, window, cx),
        }
    }

    pub(super) fn render_palette_rows(
        &mut self,
        range: std::ops::Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let t = tokens(cx);
        let entity = cx.entity().downgrade();
        let (active_theme, active_font) = {
            let a = theme::current(cx);
            (a.theme.clone(), a.ui_font.clone())
        };
        let Some(p) = self.palette.as_ref() else {
            return Vec::new();
        };
        let row_h = p.mode.row_height();
        let automatic = match p.mode {
            PaletteMode::Fonts(_) => kantor_ui::fonts::automatic_ui_font(cx),
            _ => None,
        };
        let mut rows = Vec::new();
        for row in range {
            let Some(&ix) = p.matches.get(row) else {
                continue;
            };
            let selected = row == p.selected;
            let entity = entity.clone();
            let base = div()
                .id(("palette-row", ix))
                .w_full()
                .h(row_h)
                .px(SPACE_6)
                .flex()
                .items_center()
                .gap(SPACE_4)
                .rounded(RADIUS_MD)
                .cursor_pointer()
                .when_else(
                    selected,
                    |d| d.bg(t.selected),
                    |d| d.hover(|s| s.bg(t.hover)),
                )
                .on_click(move |_, window, cx| {
                    let _ = entity.update(cx, |ws, cx| ws.palette_pick(ix, window, cx));
                });
            let check = |on: bool| {
                div()
                    .w(px(14.))
                    .text_size(FONT_SMALL)
                    .text_color(t.accent)
                    .child(if on { "✓" } else { "" })
            };
            let row_el = match &p.mode {
                PaletteMode::Commands if bench_variant() == 2 => base.child(
                    div()
                        .text_size(FONT_BODY)
                        .text_color(t.fg)
                        .child(i18n::t(COMMANDS[ix].title)),
                ),
                PaletteMode::Commands => {
                    let cmd = &COMMANDS[ix];
                    base.child(
                        div()
                            .text_size(FONT_BODY)
                            .text_color(t.fg)
                            .child(i18n::t(cmd.title)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(FONT_SMALL)
                            .text_color(t.fg_dim)
                            .child(command_detail(cmd)),
                    )
                    .when(!cmd.keys.is_empty(), |d| d.child(kbd(cmd.keys, cx)))
                }
                PaletteMode::Themes(themes) => {
                    let e = &themes[ix];
                    let pal = &e.palette;
                    let swatch = h_flex()
                        .h(px(14.))
                        .w_full()
                        .rounded(px(3.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .w(CONTROL_MD)
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgb(pal.background))
                                .text_color(rgb(pal.foreground))
                                .text_size(FONT_CAPTION)
                                .font_weight(FontWeight::MEDIUM)
                                .child("Ab"),
                        )
                        .children(
                            e.swatch()
                                .into_iter()
                                .map(|c| div().flex_1().h_full().bg(rgb(c))),
                        );
                    base.child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(SPACE_2)
                            .child(
                                h_flex()
                                    .gap(SPACE_3)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(FONT_BODY)
                                            .text_color(t.fg)
                                            .child(e.name.clone()),
                                    )
                                    .child(
                                        div().text_size(FONT_CAPTION).text_color(t.fg_dim).child(
                                            match e.group {
                                                Group::System => i18n::t("System"),
                                                g => g.label(),
                                            },
                                        ),
                                    )
                                    .child(check(e.id == active_theme)),
                            )
                            .child(swatch),
                    )
                }
                PaletteMode::Fonts(fonts) => {
                    let font = &fonts[ix];
                    let (label, family) = match font {
                        Some(f) => (f.clone(), f.clone()),
                        None => (
                            {
                                let name = automatic.as_deref().unwrap_or(i18n::t("system"));
                                i18n::tf("Automatic ({})", &[&name])
                            },
                            automatic.clone().unwrap_or_default(),
                        ),
                    };
                    base.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(FONT_EMPHASIS)
                            .text_color(t.fg)
                            .when(!family.is_empty(), |d| d.font_family(family))
                            .child(label),
                    )
                    .child(check(font == &active_font))
                }
            };
            rows.push(row_el);
        }
        rows
    }

    pub(super) fn render_palette(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let t = tokens(cx);
        let entity = cx.entity().downgrade();
        let hints: Vec<Div> = [
            ("↑↓", i18n::t("navigate")),
            ("↵", i18n::t("choose")),
            ("Esc", i18n::t("close")),
        ]
        .into_iter()
        .map(|(keys, label)| h_flex().gap(SPACE_2).child(kbd(keys, cx)).child(label))
        .collect();
        let on_escape = cx.listener(Self::palette_escape);
        let rows_fn = cx.processor(|ws: &mut Self, range: std::ops::Range<usize>, _, cx| {
            ws.render_palette_rows(range, cx)
        });
        let palette = self.palette.as_ref()?;

        let count = palette.matches.len();
        let row_h = palette.mode.row_height();
        let visible = count.clamp(1, PALETTE_MAX_ROWS) as f32;
        let list = uniform_list("palette-list", count, rows_fn)
            .track_scroll(&palette.scroll)
            .w_full()
            .h(row_h * visible);

        let panel = v_flex()
            .id("palette")
            .key_context(PALETTE)
            .on_action(on_escape)
            .w(PALETTE_WIDTH)
            .mt(PALETTE_TOP)
            .rounded(RADIUS_XL)
            .bg(t.elevated)
            .border_1()
            .border_color(t.border_strong)
            .when(bench_variant() != 3, |d| {
                d.shadow(t.shadow(Elevation::Modal))
            })
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .p(SPACE_4)
                    .border_b_1()
                    .border_color(t.border)
                    .child(Input::new(&palette.input).appearance(false)),
            )
            .child(div().p(SPACE_3).when_else(
                count == 0,
                |d| {
                    d.child(
                        div()
                            .h(PALETTE_ROW_HEIGHT)
                            .px(SPACE_6)
                            .flex()
                            .items_center()
                            .text_size(FONT_SMALL)
                            .text_color(t.fg_dim)
                            .child(i18n::t("No matches")),
                    )
                },
                |d| d.child(list),
            ))
            .child(
                h_flex()
                    .h(PALETTE_FOOTER_HEIGHT)
                    .px(SPACE_6)
                    .gap(SPACE_6)
                    .bg(t.chrome)
                    .border_t_1()
                    .border_color(t.border)
                    .text_size(FONT_CAPTION)
                    .text_color(t.fg_muted)
                    .children(hints)
                    .child(div().flex_1().min_w_0().truncate().text_right().child(
                        match palette.mode {
                            PaletteMode::Commands => self.updates.about_line(),
                            _ => String::new(),
                        },
                    ))
                    .child(palette.mode.count_label(count)),
            );

        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .when(bench_variant() != 3, |d| d.bg(t.scrim))
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    let _ = entity.update(cx, |ws, cx| ws.close_palette(true, window, cx));
                })
                .child(panel),
        )
    }
}

/// What `KANTOR_BENCH_PALETTE` leaves out of the palette while timing it.
/// 0 = nothing, 2 = row details and shortcut keys, 3 = shadow and backdrop.
static BENCH_VARIANT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn bench_variant() -> u8 {
    BENCH_VARIANT.load(std::sync::atomic::Ordering::Relaxed)
}

impl Workspace {
    /// `KANTOR_BENCH_PALETTE=1`: once the document has loaded, open the
    /// palette and time how long changes take to reach the screen: typing,
    /// moving the highlight, typing with parts of the rows left out, and
    /// full redraws. Prints the averages, then quits.
    pub(super) fn bench_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use std::cell::Cell;
        use std::rc::Rc;
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};
        enum Step {
            Type(&'static str),
            Move,
            Refresh,
        }
        cx.spawn_in(window, async move |this, cx| {
            let executor = cx.background_executor().clone();
            let pause = |ms| executor.timer(Duration::from_millis(ms));
            for _ in 0..600 {
                pause(200).await;
                let ready = this
                    .update(cx, |ws, cx| match ws.focused_view() {
                        Some(super::doc::DocView::Sheets(v)) => !v.read(cx).is_busy(),
                        _ => true,
                    })
                    .unwrap_or(false);
                if ready {
                    break;
                }
            }
            pause(1500).await;
            let _ = this.update_in(cx, |ws, window, cx| {
                ws.open_palette(PaletteMode::Commands, window, cx)
            });
            pause(800).await;
            // Each query keeps the list full (10 rows).
            let typing = || {
                ["i", "in", "ins", "inse", "inser", "insert", "s", "se", "sel", "e"]
                    .map(Step::Type)
                    .into_iter()
                    .collect::<Vec<_>>()
            };
            let cases: Vec<(&str, u8, Vec<Step>)> = vec![
                ("typing", 0, typing()),
                ("moving highlight", 0, (0..10).map(|_| Step::Move).collect()),
                ("typing, names only", 2, typing()),
                ("typing, no shadow", 3, typing()),
                ("full redraw", 0, (0..5).map(|_| Step::Refresh).collect()),
            ];
            for (label, variant, steps) in cases {
                BENCH_VARIANT.store(variant, Ordering::Relaxed);
                let mut times = Vec::new();
                let mut rows = 0;
                for step in steps {
                    let start = Instant::now();
                    let frames = Rc::new(Cell::new(0u8));
                    let _ = this.update_in(cx, |ws, window, cx| {
                        match step {
                            Step::Type(q) => {
                                if let Some(p) = ws.palette.as_mut() {
                                    p.input.update(cx, |i, cx| i.set_value(q, window, cx));
                                    p.matches = p.mode.rank(q);
                                    p.selected = 0;
                                }
                                ws.notify_palette(cx);
                            }
                            Step::Move => ws.palette_move(1, cx),
                            Step::Refresh => window.refresh(),
                        }
                        rows = ws.palette.as_ref().map_or(0, |p| p.matches.len());
                        let f = frames.clone();
                        window.on_next_frame(move |window, _| {
                            f.set(1);
                            window.on_next_frame(move |_, _| f.set(2));
                        });
                    });
                    while frames.get() < 2 && start.elapsed() < Duration::from_secs(5) {
                        pause(1).await;
                    }
                    if frames.get() == 2 {
                        times.push(start.elapsed().as_secs_f64() * 1000.0);
                    }
                    pause(120).await;
                }
                times.sort_by(f64::total_cmp);
                match times.get(times.len() / 2) {
                    Some(median) => eprintln!(
                        "[bench] {label:<20} median {median:7.1} ms  (max {:7.1}, {} of them, {rows} matches)",
                        times.last().copied().unwrap_or_default(),
                        times.len(),
                    ),
                    None => eprintln!(
                        "[bench] {label:<20} no frames drawn (is the window visible?)"
                    ),
                }
            }
            let _ = this.update(cx, |_, cx| cx.quit());
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_title(query: &str) -> &'static str {
        let ix = rank_commands(query)[0];
        COMMANDS[ix].title
    }

    #[std::prelude::v1::test]
    fn search_finds_commands_in_both_languages() {
        assert_eq!(first_title("save"), "Save");
        assert_eq!(first_title("simpan"), "Save");
        assert_eq!(first_title("bekukan panel"), "Freeze Panes");
        assert_eq!(first_title("sisipkan bagan"), "Insert Chart");
        assert_eq!(first_title("buka dari cloud"), "Open from Cloud…");
    }

    /// Issue #1: light mode is one search away.
    #[std::prelude::v1::test]
    fn theme_commands_are_found() {
        let top = |q: &str| -> Vec<&'static str> {
            rank_commands(q)
                .into_iter()
                .take(3)
                .map(|ix| COMMANDS[ix].title)
                .collect()
        };
        assert!(
            top("theme light").contains(&"Theme: Light"),
            "{:?}",
            top("theme light")
        );
        assert!(
            top("tema terang").contains(&"Theme: Light"),
            "{:?}",
            top("tema terang")
        );
        assert!(
            top("theme dark").contains(&"Theme: Dark"),
            "{:?}",
            top("theme dark")
        );
        assert!(
            top("follow system").contains(&"Theme: Follow System"),
            "{:?}",
            top("follow system")
        );
    }

    #[std::prelude::v1::test]
    fn every_command_has_indonesian() {
        for c in COMMANDS {
            assert!(indonesian(c.title).is_some(), "title {:?}", c.title);
            // Details that read the same in both languages.
            let same = [
                "",
                "Sheets",
                "Docs",
                "Slides",
                "Notes",
                "Omarchy, Ghostty",
                "SF Pro, Inter, …",
                ".xlsx, .docx, .pptx, .pdf, .md, .kqual, .csv, .ods, .odt, .odp, .xls, .ppt",
            ];
            if !same.contains(&c.detail) {
                assert!(indonesian(c.detail).is_some(), "detail {:?}", c.detail);
            }
        }
    }
}
