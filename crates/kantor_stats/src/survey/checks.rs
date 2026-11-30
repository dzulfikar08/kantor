//! Respondents worth a look: duplicate submissions, the same answer to
//! every item, very fast completion and blank items. Flagged, never
//! deleted: the person decides.

use std::collections::HashMap;

use super::names::{self, MetaHeader};
use super::{Cell, Check, Flag, Kind, Plan, at, cell_text};
use crate::data::number_key;

/// Pearson's r over the cases where both are present (at least 10).
pub(super) fn pearson(x: &[Option<f64>], y: &[Option<f64>]) -> Option<f64> {
    let pairs: Vec<(f64, f64)> = x
        .iter()
        .zip(y)
        .filter_map(|(a, b)| Some(((*a)?, (*b)?)))
        .collect();
    if pairs.len() < 10 {
        return None;
    }
    let n = pairs.len() as f64;
    let mx = pairs.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pairs.iter().map(|p| p.1).sum::<f64>() / n;
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for (a, b) in &pairs {
        sxx += (a - mx) * (a - mx);
        syy += (b - my) * (b - my);
        sxy += (a - mx) * (b - my);
    }
    (sxx > 0.0 && syy > 0.0).then(|| sxy / (sxx * syy).sqrt())
}

/// `75` → `1:15`, `3725` → `1:02:05`.
pub fn duration(seconds: f64) -> String {
    let s = seconds.round().max(0.0) as u64;
    let (h, m, s) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn identity(c: &Cell) -> String {
    cell_text(c)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

type Items = [(usize, Vec<Option<f64>>, Vec<Option<f64>>)];

/// Every flag, by case.
pub(super) fn flags(grid: &[Vec<Cell>], plan: &Plan, rows: &[usize], items: &Items) -> Vec<Flag> {
    let lang = plan.lang;
    let mut out: Vec<Flag> = Vec::new();
    let flag = |check: Check, k: usize, args: Vec<String>| Flag {
        check,
        case: k,
        row: rows[k] + 1,
        args,
    };
    // Duplicates: the same email (else name) with the same answers.
    let ident = plan
        .columns
        .iter()
        .find(|c| c.kind == Kind::Email)
        .or_else(|| plan.columns.iter().find(|c| c.kind == Kind::Name));
    let answer_cols: Vec<usize> = plan
        .columns
        .iter()
        .filter(|c| {
            !matches!(
                c.kind,
                Kind::Timestamp | Kind::Email | Kind::Name | Kind::Id | Kind::Skip
            )
        })
        .map(|c| c.source)
        .collect();
    let sig = |r: usize| {
        answer_cols
            .iter()
            .map(|&c| identity(at(grid, r, c)))
            .collect::<Vec<_>>()
            .join("\u{1f}")
    };
    let mut first_ident: HashMap<String, usize> = HashMap::new();
    let mut first_sig: HashMap<String, usize> = HashMap::new();
    for (k, &r) in rows.iter().enumerate() {
        let s = sig(r);
        if s.replace('\u{1f}', "").is_empty() {
            continue;
        }
        match ident {
            Some(col) => {
                let id = identity(at(grid, r, col.source));
                if id.is_empty() {
                    continue;
                }
                match first_ident.get(&id) {
                    Some(&j) => {
                        let what = match col.kind {
                            Kind::Email => "email",
                            _ => lang.pick("name", "nama"),
                        };
                        if sig(rows[j]) == s {
                            out.push(flag(Check::Duplicate, k, vec![(rows[j] + 1).to_string()]));
                        } else {
                            out.push(flag(
                                Check::SameRespondent,
                                k,
                                vec![(rows[j] + 1).to_string(), what.to_owned()],
                            ));
                        }
                    }
                    None => {
                        first_ident.insert(id, k);
                    }
                }
            }
            None if answer_cols.len() >= 8 => match first_sig.get(&s) {
                Some(&j) => out.push(flag(
                    Check::IdenticalAnswers,
                    k,
                    vec![(rows[j] + 1).to_string()],
                )),
                None => {
                    first_sig.insert(s, k);
                }
            },
            None => {}
        }
    }
    // Straight-lining and blank items.
    let m = items.len();
    for k in 0..rows.len() {
        let raw: Vec<Option<f64>> = items.iter().map(|(_, _, raw)| raw[k]).collect();
        let answered: Vec<f64> = raw.iter().flatten().copied().collect();
        if m >= 5 && answered.len() == m && answered.iter().all(|x| *x == answered[0]) {
            let (i, _, _) = &items[0];
            let label = plan.columns[*i]
                .info
                .value_labels
                .iter()
                .find(|v| v.value == answered[0])
                .map(|v| format!("{} ({})", number_key(answered[0]), v.label))
                .unwrap_or_else(|| number_key(answered[0]));
            out.push(flag(Check::StraightLining, k, vec![label, m.to_string()]));
        }
        let blanks = items
            .iter()
            .filter(|(i, _, _)| cell_text(at(grid, rows[k], plan.columns[*i].source)).is_empty())
            .count();
        if m > 0 && blanks > 0 {
            out.push(flag(
                Check::Incomplete,
                k,
                vec![blanks.to_string(), m.to_string()],
            ));
        }
    }
    // Speeders: start and end times both in the export.
    let find = |which: MetaHeader| {
        plan.columns
            .iter()
            .find(|c| c.kind == Kind::Timestamp && names::meta_header(&c.header) == Some(which))
    };
    if let (Some(start), Some(end)) = (find(MetaHeader::Start), find(MetaHeader::End)) {
        let secs = |r: usize, c: usize| {
            let cell = at(grid, r, c);
            let serial = match cell {
                Cell::Num(x) => Some(*x),
                _ => None,
            };
            names::seconds(&cell_text(cell), serial)
        };
        let times: Vec<Option<f64>> = rows
            .iter()
            .map(|&r| {
                let d = secs(r, end.source)? - secs(r, start.source)?;
                (d >= 0.0).then_some(d)
            })
            .collect();
        let mut valid: Vec<f64> = times.iter().flatten().copied().collect();
        if valid.len() >= 5 {
            valid.sort_by(f64::total_cmp);
            let mid = valid.len() / 2;
            let median = if valid.len().is_multiple_of(2) {
                (valid[mid - 1] + valid[mid]) / 2.0
            } else {
                valid[mid]
            };
            for (k, t) in times.iter().enumerate() {
                if let Some(t) = t
                    && *t < median / 3.0
                {
                    out.push(flag(
                        Check::Speeder,
                        k,
                        vec![duration(*t), duration(median)],
                    ));
                }
            }
        }
    }
    out.sort_by_key(|f| (f.case, f.check as u8));
    out
}
