//! The menus and colour buttons Sheets shares with the app's ribbon: the
//! same ones as its own toolbar (see `toolbar`), for the focused workbook.

use gpui_kit::component::menu::PopupMenu;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::toolbar::{self, Paint};
use crate::{SheetsView, look::hsla};

/// A menu of the toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Borders,
    NumberFormat,
    ConditionalFormatting,
    Shapes,
}

/// Fill `menu` with `which`'s entries for `view`.
pub fn menu(
    which: Menu,
    menu: PopupMenu,
    view: &Entity<SheetsView>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let weak = view.downgrade();
    match which {
        Menu::Borders => toolbar::border_items(menu, &weak),
        Menu::NumberFormat => {
            let current = view.read(cx).active_style(cx).number_format();
            toolbar::number_items(menu, current, &weak)
        }
        Menu::ConditionalFormatting => crate::cf_ui::cf_menu(menu, &weak, window, cx),
        Menu::Shapes => crate::shape_ui::shape_menu(menu, &weak),
    }
}

/// The active cell's number format, as its menu names it.
pub fn number_format_label(view: &Entity<SheetsView>, cx: &App) -> SharedString {
    toolbar::number_label(view.read(cx).active_style(cx).number_format())
}

/// The fill colour button and its swatches.
pub fn fill_button(view: &Entity<SheetsView>, cx: &mut App) -> AnyElement {
    view.update(cx, |v, cx| {
        let fill = v.active_style(cx).fill.map(hsla);
        toolbar::color_button(Paint::Fill, fill, cx).into_any_element()
    })
}

/// The text colour button and its swatches.
pub fn text_color_button(view: &Entity<SheetsView>, cx: &mut App) -> AnyElement {
    view.update(cx, |v, cx| {
        let color = v.active_style(cx).font_color.map(hsla);
        toolbar::color_button(Paint::Text, color, cx).into_any_element()
    })
}

impl SheetsView {
    /// A chart on the sheet is selected.
    pub fn chart_selected(&self, cx: &App) -> bool {
        self.drawings.borrow().selected.is_some_and(|key| {
            self.table
                .read(cx)
                .delegate()
                .book
                .chart_info(key)
                .is_some()
        })
    }

    /// Page Break Preview is shown.
    pub fn shows_page_breaks(&self, cx: &App) -> bool {
        self.in_break_preview(cx)
    }
}
