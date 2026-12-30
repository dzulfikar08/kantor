//! Command-line tools that run without a window (`kantor convert …`,
//! `kantor pdf …`, `kantor slides …`, `kantor docs …`, `kantor pls …`, `kantor history …`, `kantor agent run`, `kantor sharepoint …`).

pub mod agent;
pub mod convert;
pub mod diff;
pub mod docs;
mod docs_bench;
pub mod history;
pub mod merge;
pub mod pdf;
pub mod pls;
pub mod qual;
pub mod render_png;
pub mod sem;
pub mod sharepoint;
pub mod sheets;
pub mod slides;
pub mod slides_check;
pub mod stats;
