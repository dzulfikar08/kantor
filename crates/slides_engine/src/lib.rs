//! Kantor Slides engine (no GPUI): the presentation model, editing
//! commands with undo/redo, `.pptx` open/save, and display resolution.
//!
//! - [`model`]: shapes, text bodies, units (EMU, hundredths of a point).
//! - [`Presentation`]: slides, layouts, masters; open/save and the
//!   round-trip rules (see the module docs of [`presentation`]).
//! - Editing ([`edit`]): move/resize/rotate, text, lists, fill/outline,
//!   shapes, slides, speaker notes; each undoable. [`clip`]: copy/paste of
//!   shapes within and between presentations.
//! - [`render`]: what to draw, with layout/master/theme inheritance;
//!   [`fill`]: gradients, picture fills and line formatting for display.
//! - [`geom`]: shape outlines (preset and custom DrawingML geometry).
//! - [`ppt`]: PowerPoint 97-2003 import (read as an equivalent `.pptx`);
//!   [`publisher`]: Microsoft Publisher import, the same way.

pub mod agent;
pub mod anim;
pub mod author;
pub mod chart_edit;
pub mod clip;
pub mod compare;
pub mod display_text;
pub mod edit;
pub mod equation;
pub mod fill;
pub mod find;
pub mod format_painter;
pub mod frame;
pub mod geom;
pub mod group;
mod history;
pub mod model;
pub mod odp;
pub mod omml;
pub mod ppt;
pub mod presentation;
pub mod publisher;
pub mod render;
mod sections;
mod shape;
pub mod sheet_shape;
pub mod smartart;
pub mod smartart_fit;
pub mod smartart_layout;
pub mod table_edit;
mod template;
pub mod text_format;
pub mod text_ops;
pub mod theme;
mod xml;

pub use chart_edit::{CATEGORY_LEVEL_SEP, ChartData, ChartSeries};
pub use clip::ShapeClip;
pub use docs_engine::{LINE_BREAK, Position, Rgb, Selection, Toggle};
pub use edit::{ShapeRef, image_ext, image_size, set_toggle};
pub use fill::{
    Arrow, ArrowKind, ArrowSize, BlipFill, Dash, Fill, GradPath, GradStop, Gradient, LineCap,
    LineJoin, LineStyle, PatternFill, PictureLook,
};
pub use find::TextMatch;
pub use format_painter::{ShapeFormat, TextFormat};
pub use frame::{Frame, FrameContent};
pub use group::{Inner, Placed};
pub use history::Focus;
pub use model::*;
pub use presentation::{Layout, Master, Presentation, Slide, package_problems};
pub use render::{Layer, RenderPara, RenderRun, RenderShape, RenderText};
pub use smartart_layout::{AddPlace, Family as SmartArtFamily, OrgLayout};
pub use table_edit::TableOp;
pub use text_format::{TextChange, TextLook};
