//! Likert answers to numbers: questionnaire exports (Google Forms,
//! Microsoft Forms) hold "Sangat Setuju" or "SS" where the analyses need
//! 5. [`recode`] maps text answers on a known scale (or a custom map) to
//! numbers, reverse-codes negatively worded items, and reports answers
//! that aren't on the scale (they become missing values).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::data::{Cell, Context, Table, number_key};
use crate::messages::{Error, Note, codes};

/// Built-in answer scales.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    /// Sangat Setuju / Setuju / Netral (Ragu-ragu, Kurang Setuju) / Tidak
    /// Setuju / Sangat Tidak Setuju = 5…1; SS/S/N/RR/KS/TS/STS; English
    /// Strongly agree … Strongly disagree.
    #[default]
    Agree5,
    /// The four-point form without a middle answer: SS 4, S 3, TS 2, STS 1.
    Agree4,
    /// Selalu / Sering / Kadang-kadang / Jarang / Tidak Pernah = 5…1;
    /// Always / Often / Sometimes / Rarely / Never.
    Frequency5,
    /// Sangat Puas / Puas / Cukup Puas / Tidak Puas / Sangat Tidak Puas = 5…1;
    /// Very satisfied … Very dissatisfied.
    Satisfaction5,
    /// Only the `map` given.
    Custom,
}

/// A recode of questionnaire items, applied before the analyses.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Recode {
    /// The columns to recode (numbers already there are kept).
    pub items: Vec<String>,
    #[serde(default)]
    pub scale: Scale,
    /// Extra or overriding answers → numbers (matched ignoring case,
    /// spaces and hyphens).
    #[serde(default)]
    pub map: BTreeMap<String, f64>,
    /// Items to reverse-code: x → (min + max) − x. Need not be in `items`.
    #[serde(default)]
    pub reverse: Vec<String>,
    /// The scale's lowest and highest numbers, for reversing (default: from
    /// the scale or the map).
    #[serde(default)]
    pub range: Option<[f64; 2]>,
}

/// What a recode did to one column.
#[derive(Clone, Debug, Serialize)]
pub struct RecodeColumn {
    pub column: String,
    /// Text answers turned into numbers.
    pub mapped: usize,
    /// Text answers not on the scale (now missing), answer → count.
    pub unmapped: BTreeMap<String, usize>,
    pub reversed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct RecodeReport {
    pub columns: Vec<RecodeColumn>,
    pub notes: Vec<Note>,
}

/// Lower case, hyphens and underscores as spaces, single spaces, no
/// trailing full stop.
fn normalize(s: &str) -> String {
    let s = s
        .trim()
        .trim_end_matches('.')
        .to_lowercase()
        .replace(['-', '_'], " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn builtin(scale: Scale) -> &'static [(&'static str, f64)] {
    match scale {
        Scale::Agree5 => &[
            ("sangat setuju", 5.0),
            ("ss", 5.0),
            ("strongly agree", 5.0),
            ("setuju", 4.0),
            ("s", 4.0),
            ("agree", 4.0),
            ("netral", 3.0),
            ("n", 3.0),
            ("ragu ragu", 3.0),
            ("ragu", 3.0),
            ("rr", 3.0),
            ("kurang setuju", 3.0),
            ("ks", 3.0),
            ("cukup setuju", 3.0),
            ("cs", 3.0),
            ("neutral", 3.0),
            ("neither agree nor disagree", 3.0),
            ("undecided", 3.0),
            ("tidak setuju", 2.0),
            ("ts", 2.0),
            ("disagree", 2.0),
            ("sangat tidak setuju", 1.0),
            ("sts", 1.0),
            ("strongly disagree", 1.0),
        ],
        Scale::Agree4 => &[
            ("sangat setuju", 4.0),
            ("ss", 4.0),
            ("strongly agree", 4.0),
            ("setuju", 3.0),
            ("s", 3.0),
            ("agree", 3.0),
            ("tidak setuju", 2.0),
            ("ts", 2.0),
            ("disagree", 2.0),
            ("sangat tidak setuju", 1.0),
            ("sts", 1.0),
            ("strongly disagree", 1.0),
        ],
        Scale::Frequency5 => &[
            ("selalu", 5.0),
            ("sl", 5.0),
            ("always", 5.0),
            ("sering", 4.0),
            ("sr", 4.0),
            ("often", 4.0),
            ("kadang kadang", 3.0),
            ("kadang", 3.0),
            ("kd", 3.0),
            ("kk", 3.0),
            ("sometimes", 3.0),
            ("jarang", 2.0),
            ("jr", 2.0),
            ("rarely", 2.0),
            ("tidak pernah", 1.0),
            ("tp", 1.0),
            ("never", 1.0),
        ],
        Scale::Satisfaction5 => &[
            ("sangat puas", 5.0),
            ("sp", 5.0),
            ("very satisfied", 5.0),
            ("puas", 4.0),
            ("p", 4.0),
            ("satisfied", 4.0),
            ("cukup puas", 3.0),
            ("cp", 3.0),
            ("neutral", 3.0),
            ("tidak puas", 2.0),
            ("tp", 2.0),
            ("dissatisfied", 2.0),
            ("sangat tidak puas", 1.0),
            ("stp", 1.0),
            ("very dissatisfied", 1.0),
        ],
        Scale::Custom => &[],
    }
}

/// A leading number such as "5 - Sangat Setuju" or "4. Setuju".
fn leading_number(s: &str) -> Option<f64> {
    let digits: String = s
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let digits = digits.trim_end_matches('.');
    let rest = s.trim()[digits.len()..].trim_start();
    if digits.is_empty() || !rest.starts_with(['-', '.', ')', ':', '=', '(']) {
        return None;
    }
    digits.parse().ok()
}

/// Recode `table`'s items; returns the new table and what was done.
pub fn recode(ctx: &Context, table: &Table, spec: &Recode) -> Result<(Table, RecodeReport), Error> {
    let mut map: BTreeMap<String, f64> = builtin(spec.scale)
        .iter()
        .map(|(k, v)| ((*k).to_owned(), *v))
        .collect();
    for (k, v) in &spec.map {
        map.insert(normalize(k), *v);
    }
    let range = spec.range.or_else(|| {
        let lo = map.values().copied().fold(f64::INFINITY, f64::min);
        let hi = map.values().copied().fold(f64::NEG_INFINITY, f64::max);
        (lo.is_finite() && hi > lo).then_some([lo, hi])
    });
    let mut out = table.clone();
    let mut notes = Vec::new();
    let mut columns = Vec::new();
    let mut names: Vec<String> = spec.items.clone();
    for r in &spec.reverse {
        if !names
            .iter()
            .any(|n| n.trim().eq_ignore_ascii_case(r.trim()))
        {
            names.push(r.clone());
        }
    }
    for name in &names {
        let in_items = spec
            .items
            .iter()
            .any(|n| n.trim().eq_ignore_ascii_case(name.trim()));
        let reverse = spec
            .reverse
            .iter()
            .any(|n| n.trim().eq_ignore_ascii_case(name.trim()));
        let col = out
            .column_mut(name)
            .ok_or_else(|| Error::new(codes::UNKNOWN_COLUMN, &[name]))?;
        let mut report = RecodeColumn {
            column: col.name.clone(),
            mapped: 0,
            unmapped: BTreeMap::new(),
            reversed: reverse,
        };
        if reverse && range.is_none() {
            return Err(Error::new(codes::REVERSE_WITHOUT_RANGE, &[&col.name]));
        }
        for cell in &mut col.cells {
            let mut value = match cell {
                Cell::Num(x) => Some(*x),
                Cell::Text(s) if s.trim().is_empty() => None,
                Cell::Text(s) => {
                    if let Ok(x) = s.trim().parse::<f64>() {
                        Some(x)
                    } else if !in_items {
                        // Only reversed: text stays text (missing for analyses).
                        continue;
                    } else if let Some(x) = map
                        .get(&normalize(s))
                        .copied()
                        .or_else(|| leading_number(s))
                    {
                        report.mapped += 1;
                        Some(x)
                    } else {
                        *report.unmapped.entry(s.trim().to_owned()).or_default() += 1;
                        None
                    }
                }
                Cell::Missing => None,
            };
            if let (true, Some(x), Some([lo, hi])) = (reverse, value, range)
                && !ctx.missing_values.iter().any(|m| (m - x).abs() < 1e-12)
            {
                value = Some(lo + hi - x);
            }
            *cell = match value {
                Some(x) => Cell::Num(x),
                None => Cell::Missing,
            };
        }
        for (answer, count) in &report.unmapped {
            notes.push(Note::new(
                codes::UNMAPPED_ANSWER,
                &[&report.column, answer, &count.to_string()],
            ));
        }
        columns.push(report);
    }
    Ok((out, RecodeReport { columns, notes }))
}

/// The scale's answers in order from the highest number, as `5 = Sangat
/// Setuju` lines (for a front end to show what a scale means).
pub fn scale_answers(scale: Scale) -> Vec<(String, String)> {
    builtin(scale)
        .iter()
        .map(|(k, v)| (number_key(*v), (*k).to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indonesian_answers() {
        let t: Table = serde_json::from_str(
            r#"{"columns": [
                {"name": "X1", "values": ["Sangat Setuju", "setuju", "Ragu-ragu", "TS", "STS", "5 - Sangat Setuju", "entah", null, 3]},
                {"name": "X2", "values": ["SS", "S", "N", "TS", "STS", "SS", "S", "N", 2]}
            ]}"#,
        )
        .unwrap();
        let spec = Recode {
            items: vec!["X1".into(), "X2".into()],
            reverse: vec!["X2".into()],
            ..Recode::default()
        };
        let (out, rep) = recode(&Context::new(), &t, &spec).unwrap();
        let x1: Vec<Option<f64>> = out.columns[0].cells.iter().map(Cell::number).collect();
        assert_eq!(
            x1,
            vec![
                Some(5.0),
                Some(4.0),
                Some(3.0),
                Some(2.0),
                Some(1.0),
                Some(5.0),
                None,
                None,
                Some(3.0)
            ]
        );
        let x2: Vec<Option<f64>> = out.columns[1].cells.iter().map(Cell::number).collect();
        assert_eq!(x2[0], Some(1.0));
        assert_eq!(x2[8], Some(4.0));
        assert_eq!(rep.columns[0].unmapped.get("entah"), Some(&1));
        assert_eq!(rep.notes.len(), 1);
    }
}
