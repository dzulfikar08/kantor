//! Sparklines made, changed and cleared in Kantor (Insert Sparkline…, Edit
//! Sparkline…, Clear Sparklines). An edit puts the sheet's whole list of
//! groups in the history state ([`crate::edits::Edits::sparklines`]); a save
//! writes it as the worksheet's `x14:sparklineGroups` extension.

use std::sync::Arc;

use anyhow::{Result, bail};
use ironcalc_base::types::Color;

use crate::cond_format::parse_sqref;
use crate::format::Rgb;
use crate::preserve::{esc_attr, esc_text};
use crate::sparkline::{
    AXIS, AxisEnd, EXTENSION, Edited, EmptyCells, FIRST, Group, GroupLook, HIGH, LAST, LOW,
    MARKERS, NEGATIVE, SERIES, SparkKind,
};
use crate::{CellRange, Workbook, cell_name, quote_sheet_name};

/// The errors below, for the interface's translations.
pub const SPARKLINE_ERRORS: [&str; 6] = [
    "The location must be one cell, or cells in one row or column",
    "Too many cells for sparklines: select fewer",
    "One sparkline needs its data in one row or one column",
    "The location needs one cell for each row or each column of the data",
    "The sheet of the data is not there",
    "Select a cell with a sparkline",
];

/// What the Sparkline dialog changes, for a whole group.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SparkOptions {
    pub kind: SparkKind,
    /// The line or columns; `None` keeps the group's own (Excel's accent
    /// colour for a new one).
    pub color: Option<Rgb>,
    pub high: bool,
    pub low: bool,
    pub first: bool,
    pub last: bool,
    pub negative: bool,
    /// Every point of a line.
    pub markers: bool,
    /// The horizontal axis, where values cross zero.
    pub axis: bool,
    /// One vertical scale for the whole group.
    pub same_scale: bool,
}

/// The tints Excel gives a new group's accent colours.
const DARK: f64 = -0.499_984_740_745_262;
const LIGHT: f64 = 0.399_975_585_192_419_2;

/// Sparklines made at once at most (a whole column would be a million).
const MAX_CELLS: u32 = 10_000;

fn new_look() -> GroupLook {
    let mut look = GroupLook {
        weight: 0.75,
        ..GroupLook::default()
    };
    for (slot, color) in [
        (SERIES, Color::Theme(4, DARK)),
        (NEGATIVE, Color::Theme(5, 0.0)),
        (AXIS, Color::Rgb("#000000".into())),
        (MARKERS, Color::Theme(4, DARK)),
        (FIRST, Color::Theme(4, LIGHT)),
        (LAST, Color::Theme(4, LIGHT)),
        (HIGH, Color::Theme(4, 0.0)),
        (LOW, Color::Theme(4, 0.0)),
    ] {
        look.colors[slot] = Some(color);
    }
    look
}

fn apply(look: &mut GroupLook, o: &SparkOptions) {
    look.kind = o.kind;
    look.high = o.high;
    look.low = o.low;
    look.first = o.first;
    look.last = o.last;
    look.negative = o.negative;
    look.markers = o.markers;
    look.axis = o.axis;
    for end in [&mut look.min, &mut look.max] {
        match (*end, o.same_scale) {
            (AxisEnd::Individual, true) => *end = AxisEnd::Group,
            (AxisEnd::Group, false) => *end = AxisEnd::Individual,
            // An end typed in Excel stays.
            _ => {}
        }
    }
    if let Some(c) = o.color {
        look.colors[SERIES] = Some(Color::Rgb(format!("#{c:06X}")));
    }
    // Points a file gave no colour would be marked with nothing.
    for (slot, color) in new_look().colors.into_iter().enumerate() {
        if look.colors[slot].is_none() {
            look.colors[slot] = color;
        }
    }
}

/// The cell a sparkline is in.
fn cell_of(sqref: &str) -> Option<(u32, u32)> {
    parse_sqref(sqref).first().map(|r| (r.top, r.left))
}

/// The data of each cell of `at`, one row or column of `data` each.
fn split(data: CellRange, at: CellRange) -> Result<Vec<((u32, u32), CellRange)>> {
    let rows = data.bottom - data.top + 1;
    let cols = data.right - data.left + 1;
    let (down, across) = (at.bottom - at.top + 1, at.right - at.left + 1);
    if down > 1 && across > 1 {
        bail!("The location must be one cell, or cells in one row or column");
    }
    let n = down * across;
    if n > MAX_CELLS {
        bail!("Too many cells for sparklines: select fewer");
    }
    let cells = (0..n).map(|i| {
        if down > 1 {
            (at.top + i, at.left)
        } else {
            (at.top, at.left + i)
        }
    });
    if n == 1 {
        if rows > 1 && cols > 1 {
            bail!("One sparkline needs its data in one row or one column");
        }
        return Ok(vec![((at.top, at.left), data)]);
    }
    if rows == n {
        Ok(cells
            .zip(data.top..)
            .map(|(cell, r)| {
                (
                    cell,
                    CellRange::from_corners((r, data.left), (r, data.right)),
                )
            })
            .collect())
    } else if cols == n {
        Ok(cells
            .zip(data.left..)
            .map(|(cell, c)| {
                (
                    cell,
                    CellRange::from_corners((data.top, c), (data.bottom, c)),
                )
            })
            .collect())
    } else {
        bail!("The location needs one cell for each row or each column of the data")
    }
}

fn range_ref(sheet: &str, r: CellRange) -> String {
    let a = cell_name(r.top, r.left);
    let sheet = quote_sheet_name(sheet);
    if r.is_single() {
        format!("{sheet}!{a}")
    } else {
        format!("{sheet}!{a}:{}", cell_name(r.bottom, r.right))
    }
}

impl Workbook {
    /// Insert Sparkline: `data` (cells of sheet `data_sheet`) drawn in `at`
    /// (cells of `sheet`), one sparkline for each row or column of the data,
    /// as one group. Sparklines already in those cells go. One undo step.
    pub fn insert_sparklines(
        &mut self,
        sheet: u32,
        at: CellRange,
        data_sheet: u32,
        data: CellRange,
        options: &SparkOptions,
    ) -> Result<()> {
        let names = self.sheet_names();
        let Some(source) = names.get(data_sheet as usize) else {
            bail!("The sheet of the data is not there");
        };
        let items = split(data, at)?
            .into_iter()
            .map(|((r, c), d)| (cell_name(r, c), range_ref(source, d)))
            .collect();
        let mut look = new_look();
        apply(&mut look, options);
        let mut groups = self.groups_without(sheet, &[at], false);
        groups.push(Group {
            look,
            dates: None,
            items,
        });
        self.put_sparklines(sheet, groups);
        Ok(())
    }

    /// The settings of the group whose sparkline is in a cell.
    pub fn sparkline_options(&self, sheet: u32, row: u32, col: u32) -> Option<SparkOptions> {
        let groups = self.sparkline_groups(self.sheet_id(sheet));
        let g = groups.iter().find(|g| has_cell(g, row, col))?;
        let l = &g.look;
        Some(SparkOptions {
            kind: l.kind,
            color: None,
            high: l.high,
            low: l.low,
            first: l.first,
            last: l.last,
            negative: l.negative,
            markers: l.markers,
            axis: l.axis,
            same_scale: l.min == AxisEnd::Group || l.max == AxisEnd::Group,
        })
    }

    /// Change the group whose sparkline is in a cell. One undo step.
    pub fn set_sparkline_options(
        &mut self,
        sheet: u32,
        row: u32,
        col: u32,
        options: &SparkOptions,
    ) -> Result<()> {
        let mut groups = self.sparkline_groups(self.sheet_id(sheet));
        let Some(g) = groups.iter_mut().find(|g| has_cell(g, row, col)) else {
            bail!("Select a cell with a sparkline");
        };
        apply(&mut g.look, options);
        self.put_sparklines(sheet, groups);
        Ok(())
    }

    /// Clear the sparklines in `ranges`, with the rest of their groups when
    /// `whole_groups`. One undo step; `false` (and none) if there are none.
    pub fn clear_sparklines(
        &mut self,
        sheet: u32,
        ranges: &[CellRange],
        whole_groups: bool,
    ) -> bool {
        let count = |g: &[Group]| g.iter().map(|g| g.items.len()).sum::<usize>();
        let before = count(&self.sparkline_groups(self.sheet_id(sheet)));
        let left = self.groups_without(sheet, ranges, whole_groups);
        if count(&left) == before {
            return false;
        }
        self.put_sparklines(sheet, left);
        true
    }

    fn groups_without(&self, sheet: u32, ranges: &[CellRange], whole: bool) -> Vec<Group> {
        let hit =
            |at: &str| cell_of(at).is_some_and(|(r, c)| ranges.iter().any(|x| x.contains(r, c)));
        let mut groups = self.sparkline_groups(self.sheet_id(sheet));
        if whole {
            groups.retain(|g| !g.items.iter().any(|(at, _)| hit(at)));
        } else {
            for g in &mut groups {
                g.items.retain(|(at, _)| !hit(at));
            }
            groups.retain(|g| !g.items.is_empty());
        }
        groups
    }

    fn put_sparklines(&mut self, sheet: u32, groups: Vec<Group>) {
        let id = self.sheet_id(sheet);
        let names = Arc::new(self.sheet_ids_by_name());
        self.own_edit(|e, layout| {
            e.sparklines.insert(
                id,
                Edited {
                    groups: Arc::new(groups),
                    layout: layout.clone(),
                    names,
                },
            );
        });
    }

    /// Patches a save writes for sparklines edited in Kantor.
    pub(crate) fn sparkline_patches(&self, out: &mut crate::preserve::Patches) {
        let mut ids: Vec<u32> = self.edits().sparklines.keys().copied().collect();
        ids.extend(self.touched.sparklines.iter().copied());
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            if self.sheet_index_of(id).is_none() {
                continue;
            }
            let patch = out.sheets.entry(id).or_default();
            patch.remove_exts.push(EXTENSION);
            let groups = self.sparkline_groups(id);
            if !groups.is_empty() {
                patch.add_exts.push(extension(&groups));
            }
        }
    }
}

fn has_cell(g: &Group, row: u32, col: u32) -> bool {
    g.items
        .iter()
        .any(|(at, _)| cell_of(at) == Some((row, col)))
}

/// The `<ext>` of a sheet's groups, as Excel writes it.
fn extension(groups: &[Group]) -> String {
    let mut x = format!(
        "<ext uri=\"{EXTENSION}\" \
         xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\">\
         <x14:sparklineGroups \
         xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\">"
    );
    for g in groups {
        group_xml(g, &mut x);
    }
    x.push_str("</x14:sparklineGroups></ext>");
    x
}

fn group_xml(g: &Group, x: &mut String) {
    let l = &g.look;
    x.push_str("<x14:sparklineGroup");
    let mut attr = |k: &str, v: &str| x.push_str(&format!(" {k}=\"{}\"", esc_attr(v)));
    for (end, kind, manual) in [
        (l.max, "maxAxisType", "manualMax"),
        (l.min, "minAxisType", "manualMin"),
    ] {
        match end {
            AxisEnd::Individual => {}
            AxisEnd::Group => attr(kind, "group"),
            AxisEnd::Custom(v) => {
                attr(manual, &v.to_string());
                attr(kind, "custom");
            }
        }
    }
    if (l.weight - 0.75).abs() > f32::EPSILON {
        attr("lineWeight", &l.weight.to_string());
    }
    match l.kind {
        SparkKind::Line => {}
        SparkKind::Column => attr("type", "column"),
        SparkKind::WinLoss => attr("type", "stacked"),
    }
    if g.dates.is_some() {
        attr("dateAxis", "1");
    }
    // Excel's default is zero when the attribute is left out.
    attr(
        "displayEmptyCellsAs",
        match l.empty {
            EmptyCells::Gap => "gap",
            EmptyCells::Zero => "zero",
            EmptyCells::Span => "span",
        },
    );
    for (on, k) in [
        (l.markers, "markers"),
        (l.high, "high"),
        (l.low, "low"),
        (l.first, "first"),
        (l.last, "last"),
        (l.negative, "negative"),
        (l.axis, "displayXAxis"),
        (l.hidden, "displayHidden"),
        (l.right_to_left, "rightToLeft"),
    ] {
        if on {
            attr(k, "1");
        }
    }
    x.push('>');
    for (slot, name) in [
        (SERIES, "colorSeries"),
        (NEGATIVE, "colorNegative"),
        (AXIS, "colorAxis"),
        (MARKERS, "colorMarkers"),
        (FIRST, "colorFirst"),
        (LAST, "colorLast"),
        (HIGH, "colorHigh"),
        (LOW, "colorLow"),
    ] {
        match &l.colors[slot] {
            Some(Color::Rgb(c)) => x.push_str(&format!(
                "<x14:{name} rgb=\"FF{}\"/>",
                esc_attr(c.trim_start_matches('#'))
            )),
            Some(Color::Theme(t, tint)) if *tint == 0.0 => {
                x.push_str(&format!("<x14:{name} theme=\"{t}\"/>"));
            }
            Some(Color::Theme(t, tint)) => {
                x.push_str(&format!("<x14:{name} theme=\"{t}\" tint=\"{tint}\"/>"));
            }
            Some(Color::None) | None => {}
        }
    }
    if let Some(d) = &g.dates {
        x.push_str(&format!("<xm:f>{}</xm:f>", esc_text(d)));
    }
    x.push_str("<x14:sparklines>");
    for (at, f) in &g.items {
        x.push_str(&format!(
            "<x14:sparkline><xm:f>{}</xm:f><xm:sqref>{}</xm:sqref></x14:sparkline>",
            esc_text(f),
            esc_text(at)
        ));
    }
    x.push_str("</x14:sparklines></x14:sparklineGroup>");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(a: (u32, u32), b: (u32, u32)) -> CellRange {
        CellRange::from_corners(a, b)
    }

    #[test]
    fn data_is_shared_out() {
        // Three rows of data beside three cells.
        let s = split(r((1, 1), (3, 4)), r((1, 5), (3, 5))).unwrap();
        assert_eq!(s[2], ((3, 5), r((3, 1), (3, 4))));
        // Its four columns under four cells.
        let s = split(r((1, 1), (3, 4)), r((4, 1), (4, 4))).unwrap();
        assert_eq!(s[3], ((4, 4), r((1, 4), (3, 4))));
        // A row in one cell.
        assert_eq!(
            split(r((1, 1), (1, 4)), r((1, 5), (1, 5))).unwrap().len(),
            1
        );
        assert!(split(r((1, 1), (3, 4)), r((1, 5), (1, 5))).is_err());
        assert!(split(r((1, 1), (3, 4)), r((1, 5), (2, 5))).is_err());
        assert!(split(r((1, 1), (3, 4)), r((1, 5), (3, 6))).is_err());
    }
}
