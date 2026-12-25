//! Sizes. Values follow Voltrus Tools' `vt-ui` metrics.

use gpui_kit::{Pixels, px};

// Type scale
pub const FONT_CAPTION: Pixels = px(10.5);
pub const FONT_SMALL: Pixels = px(11.5);
pub const FONT_BODY: Pixels = px(12.5);
pub const FONT_EMPHASIS: Pixels = px(13.);
pub const FONT_TITLE: Pixels = px(15.);
pub const FONT_DISPLAY: Pixels = px(22.);

/// Root rem size; GPUI Kit components scale from it (rem 14 = compact, desktop-like).
pub const REM: Pixels = px(14.);

// Spacing scale
pub const SPACE_1: Pixels = px(2.);
pub const SPACE_2: Pixels = px(4.);
pub const SPACE_3: Pixels = px(6.);
pub const SPACE_4: Pixels = px(8.);
pub const SPACE_5: Pixels = px(10.);
pub const SPACE_6: Pixels = px(12.);
pub const SPACE_7: Pixels = px(16.);
pub const SPACE_8: Pixels = px(20.);
pub const SPACE_9: Pixels = px(24.);
pub const SPACE_10: Pixels = px(32.);

// Radii
pub const RADIUS_SM: Pixels = px(4.);
pub const RADIUS_MD: Pixels = px(6.);
pub const RADIUS_LG: Pixels = px(8.);
pub const RADIUS_XL: Pixels = px(12.);

// Controls and icons
pub const CONTROL_SM: Pixels = px(22.);
pub const CONTROL_MD: Pixels = px(26.);
pub const CONTROL_LG: Pixels = px(32.);
pub const ICON_SM: Pixels = px(12.);
pub const ICON_MD: Pixels = px(14.);
pub const ICON_LG: Pixels = px(16.);

// Shell
pub const TITLE_BAR_HEIGHT: Pixels = px(38.);
pub const STATUS_BAR_HEIGHT: Pixels = px(26.);
pub const TAB_HEIGHT: Pixels = px(28.);
/// The active document tab: from here down to the toolbar it joins.
pub const TAB_ACTIVE_HEIGHT: Pixels = px(32.);
/// The ribbon: its row of tabs, and the groups of buttons under it.
pub const RIBBON_TABS_HEIGHT: Pixels = px(30.);
pub const RIBBON_BODY_HEIGHT: Pixels = px(92.);
/// The room in a group for buttons: three small ones, or one big one.
pub const RIBBON_CONTENT_HEIGHT: Pixels = px(68.);
/// Text only truncates inside a known width, so tab titles get a fixed one.
pub const TAB_TITLE_WIDTH: Pixels = px(150.);
pub const ROW_HEIGHT: Pixels = px(28.);
pub const PALETTE_WIDTH: Pixels = px(600.);
pub const PALETTE_TOP: Pixels = px(96.);
pub const PALETTE_ROW_HEIGHT: Pixels = px(36.);
/// Theme rows show a name and a swatch strip.
pub const PALETTE_THEME_ROW_HEIGHT: Pixels = px(50.);
pub const PALETTE_FOOTER_HEIGHT: Pixels = px(34.);
pub const PALETTE_MAX_ROWS: usize = 10;

// Find & Replace bar
pub const FIND_BAR_WIDTH: Pixels = px(400.);
/// Room for "999 of 999" next to the query.
pub const FIND_COUNT_WIDTH: Pixels = px(76.);

// Sheets grid
/// Width of a cell gridline.
pub const GRID_LINE: Pixels = px(1.);
/// Width of the active cell's outline (and of the in-cell editor's border).
pub const CELL_OUTLINE: Pixels = px(2.);
/// The fill handle, a square at the selection's bottom-right corner.
pub const FILL_HANDLE: Pixels = px(6.);
/// Width of the row-number gutter.
pub const ROW_GUTTER_WIDTH: Pixels = px(52.);

// Docs page view
/// Space around and between pages on the desk, in unzoomed page px.
pub const PAGE_GAP: f32 = 24.;
/// Width of the text caret on the page (screen px, not zoomed).
pub const CARET_WIDTH: Pixels = px(1.5);
/// Minimum / maximum page zoom and the step of Ctrl+= / Ctrl+-.
pub const ZOOM_MIN: f32 = 0.25;
pub const ZOOM_MAX: f32 = 4.0;
pub const ZOOM_STEP: f32 = 1.1;

// Slides view
/// Width of the slide thumbnail strip.
pub const SLIDE_STRIP_WIDTH: Pixels = px(176.);
/// Height of one thumbnail row (16:9 thumbnail plus number and padding).
pub const SLIDE_THUMB_ROW: Pixels = px(104.);
/// Space around the slide on the canvas, in screen px.
pub const SLIDE_MARGIN: f32 = 32.;
/// Size of a resize handle on a selected shape.
pub const SLIDE_HANDLE: Pixels = px(8.);
/// Width of the selection outline.
pub const SLIDE_OUTLINE: Pixels = px(1.5);
/// Arrow-key nudge in EMU (1 pt; 10 pt with Shift).
pub const SLIDE_NUDGE_EMU: i64 = 12_700;
