//! Formats copied from a block of cells, to give to other cells: Paste
//! Special ▸ Formats and the Format Painter.

use anyhow::{Result, anyhow, bail};
use ironcalc_base::types::Style;

use crate::format::check_style_range;
use crate::{CellRange, MAX_COLS, MAX_ROWS, Workbook};

/// The formats of a block of cells, as they were when copied.
#[derive(Clone)]
pub struct FormatClip {
    /// By rows; at least one cell.
    styles: Vec<Vec<Style>>,
}

impl FormatClip {
    /// Rows and columns copied.
    pub fn size(&self) -> (u32, u32) {
        let cols = self.styles.first().map_or(0, Vec::len);
        (self.styles.len() as u32, cols as u32)
    }

    /// The cells a paste over `target` formats: the target, or the whole
    /// block from its top left where the target is smaller.
    fn covers(&self, target: CellRange) -> CellRange {
        let (rows, cols) = self.size();
        CellRange {
            bottom: target.bottom.max(target.top + rows - 1),
            right: target.right.max(target.left + cols - 1),
            ..target
        }
    }
}

impl Workbook {
    pub(crate) fn format_clip(&self, sheet: u32, src: CellRange) -> Result<FormatClip> {
        let styles = (src.top..=src.bottom)
            .map(|r| {
                (src.left..=src.right)
                    .map(|c| {
                        self.model
                            .get_cell_style(sheet, r as i32 + 1, c as i32 + 1)
                            .map_err(|e| anyhow!("{e}"))
                    })
                    .collect()
            })
            .collect::<Result<_>>()?;
        Ok(FormatClip { styles })
    }

    pub(crate) fn paste_clip(
        &mut self,
        sheet: u32,
        dst: CellRange,
        clip: &FormatClip,
    ) -> Result<()> {
        let e = |e: String| anyhow!("{e}");
        self.model.set_selected_sheet(sheet).map_err(e)?;
        self.model
            .set_selected_cell(dst.top as i32 + 1, dst.left as i32 + 1)
            .map_err(e)?;
        self.model
            .set_selected_range(
                dst.top as i32 + 1,
                dst.left as i32 + 1,
                dst.bottom as i32 + 1,
                dst.right as i32 + 1,
            )
            .map_err(e)?;
        self.model.on_paste_styles(&clip.styles).map_err(e)?;
        self.history.edited();
        Ok(())
    }

    /// Copy the formats of `src`.
    pub fn copy_formats(&self, sheet: u32, src: CellRange) -> Result<FormatClip> {
        check_style_range(src)?;
        self.format_clip(sheet, src)
    }

    /// Give `target` copied formats, repeated to fill it, as one undo step.
    /// A target smaller than what was copied is only its top left corner,
    /// as with Excel's Format Painter. Returns the cells formatted.
    pub fn apply_formats(
        &mut self,
        sheet: u32,
        target: CellRange,
        clip: &FormatClip,
    ) -> Result<CellRange> {
        let covers = clip.covers(target);
        if covers.bottom >= MAX_ROWS || covers.right >= MAX_COLS {
            bail!("the formats don't fit there: they go past the sheet's last row or column");
        }
        check_style_range(covers)?;
        self.paste_clip(sheet, target, clip)?;
        Ok(covers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StyleChange;

    fn r(top: u32, left: u32, bottom: u32, right: u32) -> CellRange {
        CellRange::from_corners((top, left), (bottom, right))
    }

    #[test]
    fn painted_formats_repeat_and_undo_as_one_step() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_range_style(0, r(0, 0, 0, 0), StyleChange::Bold(true))
            .unwrap();
        wb.set_range_style(0, r(0, 1, 0, 1), StyleChange::Fill(Some(0xFF0000)))
            .unwrap();
        wb.set_input(0, 5, 0, "7").unwrap();
        let clip = wb.copy_formats(0, r(0, 0, 0, 1)).unwrap();
        // What was copied counts, not what the source is later.
        wb.set_range_style(0, r(0, 0, 0, 0), StyleChange::Bold(false))
            .unwrap();
        let done = wb.apply_formats(0, r(5, 0, 6, 3), &clip).unwrap();
        assert_eq!(done, r(5, 0, 6, 3));
        for row in 5..=6 {
            for col in 0..4 {
                let s = wb.cell_style(0, row, col);
                assert_eq!(s.bold, col % 2 == 0, "{row} {col}");
                assert_eq!(s.fill.is_some(), col % 2 == 1, "{row} {col}");
            }
        }
        assert_eq!(wb.input(0, 5, 0), "7", "values stay");
        assert!(wb.undo().unwrap());
        assert!(!wb.cell_style(0, 5, 0).bold);
        assert_eq!(wb.input(0, 5, 0), "7");
    }

    #[test]
    fn one_cell_takes_the_whole_block() {
        let mut wb = Workbook::new_empty().unwrap();
        wb.set_range_style(0, r(0, 0, 1, 1), StyleChange::Italic(true))
            .unwrap();
        let clip = wb.copy_formats(0, r(0, 0, 1, 1)).unwrap();
        assert_eq!(clip.size(), (2, 2));
        let done = wb.apply_formats(0, r(4, 4, 4, 4), &clip).unwrap();
        assert_eq!(done, r(4, 4, 5, 5));
        assert!(wb.cell_style(0, 5, 5).italic);
        let corner = r(MAX_ROWS - 1, 0, MAX_ROWS - 1, 0);
        assert!(wb.apply_formats(0, corner, &clip).is_err());
    }
}
