//! Filters on the coding, as NVivo's matrix coding query or a crosstab
//! of codes by case attributes asks: whose coding (coders) and which
//! cases (attribute conditions such as `gender = P`, `semester >= 8`).
//!
//! A filter keeps the segments of the chosen coders whose case meets
//! every condition, and the cases that meet them; everything else
//! (codes, transcripts, memos) stays. [`Project::filtered`] gives such a
//! copy, so every table, retrieval and the report work on it unchanged.

use std::ops::Range;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::model::{Case, Id, Project, fold};

/// How an attribute is compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// The value contains the text (any case).
    Contains,
}

impl Op {
    pub fn symbol(self) -> &'static str {
        match self {
            Op::Eq => "=",
            Op::Ne => "!=",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Gt => ">",
            Op::Ge => ">=",
            Op::Contains => "~",
        }
    }
}

/// `attribute op value`; `value` may list alternatives with `|`
/// (`gender = P|L`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Condition {
    pub attribute: String,
    pub op: Op,
    pub value: String,
}

/// A number as Indonesian or English writes it: `8`, `3,5`, `3.5`.
fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    t.parse::<f64>()
        .ok()
        .or_else(|| t.replace(',', ".").parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

impl Condition {
    /// Whether a case meets the condition. A case without the attribute
    /// meets only `!=`.
    pub fn matches(&self, case: &Case) -> bool {
        let value = case
            .attrs
            .iter()
            .find(|(k, _)| fold(k) == fold(&self.attribute))
            .map(|(_, v)| v.as_str());
        let Some(v) = value else {
            return self.op == Op::Ne;
        };
        let any = |f: &dyn Fn(&str) -> bool| self.value.split('|').any(|w| f(w.trim()));
        match self.op {
            Op::Eq => any(&|w| equal(v, w)),
            Op::Ne => !any(&|w| equal(v, w)),
            Op::Contains => any(&|w| fold(v).contains(&fold(w))),
            Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                let ord = match (number(v), number(&self.value)) {
                    (Some(a), Some(b)) => a.partial_cmp(&b),
                    // Not numbers: compared as text (dates written
                    // 2026-03-01 order right).
                    _ => Some(fold(v).cmp(&fold(&self.value))),
                };
                let Some(o) = ord else { return false };
                match self.op {
                    Op::Lt => o.is_lt(),
                    Op::Le => o.is_le(),
                    Op::Gt => o.is_gt(),
                    _ => o.is_ge(),
                }
            }
        }
    }

    /// `semester >= 8`.
    pub fn text(&self) -> String {
        format!("{} {} {}", self.attribute, self.op.symbol(), self.value)
    }
}

fn equal(a: &str, b: &str) -> bool {
    match (number(a), number(b)) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-9,
        _ => fold(a) == fold(b),
    }
}

/// Whose coding and which cases.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    /// Coders whose segments count; empty: everyone's.
    #[serde(default)]
    pub coders: Vec<Id>,
    /// Every condition must hold for a case.
    #[serde(default)]
    pub conditions: Vec<Condition>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.coders.is_empty() && self.conditions.is_empty()
    }

    /// Whether a case meets every condition.
    pub fn case_matches(&self, case: &Case) -> bool {
        self.conditions.iter().all(|c| c.matches(case))
    }

    /// Whether a case id (or none: the interviewer, a transcript without
    /// a case) passes: without conditions everything does.
    pub fn case_id_passes(&self, p: &Project, case: Option<Id>) -> bool {
        if self.conditions.is_empty() {
            return true;
        }
        case.and_then(|c| p.case(c))
            .is_some_and(|c| self.case_matches(c))
    }

    /// Parse `coder = Ani|Budi; gender = P; semester >= 8`: conditions
    /// separated by `;` (or new lines), `coder` (or `pengode`) naming
    /// coders, everything else a case attribute.
    pub fn parse(p: &Project, text: &str) -> Result<Filter> {
        let mut f = Filter::default();
        for part in text.split([';', '\n']) {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let c = parse_condition(part)?;
            let key = fold(&c.attribute);
            let is_coder = (key == "coder" || key == "pengode" || key == "coders")
                && !p.attributes.iter().any(|a| fold(a) == key);
            if is_coder {
                if c.op != Op::Eq {
                    bail!("coders are chosen with =, e.g. coder = Ani|Budi");
                }
                for name in c.value.split('|') {
                    let Some(id) = p
                        .coders
                        .iter()
                        .find(|x| fold(&x.name) == fold(name))
                        .map(|x| x.id)
                    else {
                        bail!(
                            "no coder \"{}\" (coders: {})",
                            name.trim(),
                            p.coders
                                .iter()
                                .map(|x| x.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                    };
                    if !f.coders.contains(&id) {
                        f.coders.push(id);
                    }
                }
                continue;
            }
            let attr = p.attributes.iter().find(|a| fold(a) == key).or_else(|| {
                // A long questionnaire attribute named by its start.
                p.attributes.iter().find(|a| fold(a).starts_with(&key))
            });
            let Some(attr) = attr else {
                bail!(
                    "no attribute \"{}\" (attributes: {})",
                    c.attribute,
                    p.attributes.join(", ")
                );
            };
            f.conditions.push(Condition {
                attribute: attr.clone(),
                ..c
            });
        }
        Ok(f)
    }

    /// The filter written back (`coder = Ani; gender = P`).
    pub fn text(&self, p: &Project) -> String {
        let mut parts = Vec::new();
        if !self.coders.is_empty() {
            let names: Vec<&str> = self.coders.iter().map(|&c| p.coder_name(c)).collect();
            parts.push(format!("coder = {}", names.join("|")));
        }
        parts.extend(self.conditions.iter().map(Condition::text));
        parts.join("; ")
    }
}

/// One `attribute op value`.
pub fn parse_condition(s: &str) -> Result<Condition> {
    // Two-character operators first.
    const OPS: [(&str, Op); 8] = [
        ("!=", Op::Ne),
        ("<>", Op::Ne),
        (">=", Op::Ge),
        ("<=", Op::Le),
        ("=", Op::Eq),
        ("<", Op::Lt),
        (">", Op::Gt),
        ("~", Op::Contains),
    ];
    let mut best: Option<(usize, &str, Op)> = None;
    for (sym, op) in OPS {
        if let Some(i) = s.find(sym)
            && best.is_none_or(|(j, b, _)| i < j || (i == j && sym.len() > b.len()))
        {
            best = Some((i, sym, op));
        }
    }
    let Some((i, sym, op)) = best else {
        bail!("\"{s}\": write a condition as attribute = value (or !=, <, <=, >, >=, ~)");
    };
    let attribute = s[..i].trim().to_owned();
    let value = s[i + sym.len()..]
        .trim()
        .trim_matches('"')
        .trim()
        .to_owned();
    if attribute.is_empty() || value.is_empty() {
        bail!("\"{s}\": write a condition as attribute = value");
    }
    Ok(Condition {
        attribute,
        op,
        value,
    })
}

impl Project {
    /// A copy holding only what `f` keeps: the chosen coders' segments of
    /// cases meeting the conditions (and their memos), and those cases.
    /// Transcripts, codes and the other memos stay.
    pub fn filtered(&self, f: &Filter) -> Project {
        let mut p = self.clone();
        if f.is_empty() {
            return p;
        }
        let keep: Vec<Id> = self
            .segments
            .iter()
            .filter(|s| f.coders.is_empty() || f.coders.contains(&s.coder))
            .filter(|s| f.case_id_passes(self, self.case_of(s)))
            .map(|s| s.id)
            .collect();
        p.segments.retain(|s| keep.contains(&s.id));
        p.memos.retain(|m| match m.target {
            crate::model::MemoTarget::Segment(s) => keep.contains(&s),
            _ => true,
        });
        if !f.conditions.is_empty() {
            p.cases.retain(|c| f.case_matches(c));
        }
        p
    }

    /// The parts of a source's text whose case passes `f` (the whole text
    /// without conditions).
    pub fn passing_text(&self, source: Id, f: &Filter) -> Vec<Range<usize>> {
        let Some(src) = self.source(source) else {
            return Vec::new();
        };
        let len = src.text.len();
        if f.conditions.is_empty() {
            return std::iter::once(0..len).collect();
        }
        // Turns: a case per stretch; else the source's case.
        let mut spans: Vec<(usize, Option<Id>)> = Vec::new();
        if src.turns.first().is_none_or(|t| t.start > 0) {
            spans.push((0, src.case));
        }
        spans.extend(src.turns.iter().map(|t| (t.start, t.case)));
        let mut out: Vec<Range<usize>> = Vec::new();
        for (i, &(start, case)) in spans.iter().enumerate() {
            let end = spans.get(i + 1).map_or(len, |s| s.0);
            if start < end && f.case_id_passes(self, case) {
                match out.last_mut() {
                    Some(last) if last.end == start => last.end = end,
                    _ => out.push(start..end),
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceKind;

    fn project() -> Project {
        let mut p = Project::new("t", "Ani");
        let text =
            "Moderator: Mulai.\nRara: Saya lelah.\nBimo: Saya senang.\nModerator: Terima kasih.";
        let s = p.add_source("FGD", SourceKind::Text, text.into());
        p.speakers_to_cases(s);
        let rara = p.find_case("Rara").unwrap();
        let bimo = p.find_case("Bimo").unwrap();
        p.set_attr(rara, "Gender", "P").unwrap();
        p.set_attr(rara, "Semester", "8").unwrap();
        p.set_attr(bimo, "Gender", "L").unwrap();
        p.set_attr(bimo, "Semester", "6").unwrap();
        let k = p.add_code("Perasaan", None).unwrap();
        let a = text.find("Saya lelah").unwrap();
        p.apply_code(s, a..a + 10, k).unwrap();
        let b = text.find("Saya senang").unwrap();
        p.apply_code(s, b..b + 11, k).unwrap();
        let budi = p.add_coder("Budi");
        p.apply_code_as(s, b..b + 4, k, budi).unwrap();
        p
    }

    #[test]
    fn conditions_parse_and_match() {
        let p = project();
        let f = Filter::parse(&p, "gender = p; semester >= 8").unwrap();
        assert_eq!(f.conditions.len(), 2);
        assert_eq!(f.conditions[0].attribute, "Gender");
        let rara = p.case(p.find_case("Rara").unwrap()).unwrap();
        let bimo = p.case(p.find_case("Bimo").unwrap()).unwrap();
        assert!(f.case_matches(rara));
        assert!(!f.case_matches(bimo));
        assert!(parse_condition("semester").is_err());
        assert_eq!(parse_condition("a != b").unwrap().op, Op::Ne);
        assert_eq!(parse_condition("a <= 3,5").unwrap().op, Op::Le);
        let c = parse_condition("Gender = P|L").unwrap();
        assert!(c.matches(bimo));
        assert!(Filter::parse(&p, "umur = 3").is_err());
        assert_eq!(f.text(&p), "Gender = p; Semester >= 8");
    }

    #[test]
    fn filtered_projects_count_only_what_passes() {
        let p = project();
        let f = Filter::parse(&p, "gender = P").unwrap();
        let q = p.filtered(&f);
        assert_eq!(q.segments.len(), 1);
        assert_eq!(q.cases.len(), 1);
        let m = q.code_matrix(crate::By::Case, None);
        assert_eq!(m.cols, ["Rara"]);
        let by_coder = Filter::parse(&p, "coder = budi").unwrap();
        assert_eq!(p.filtered(&by_coder).segments.len(), 1);
        // Only Rara's turn is her text.
        let s = p.sources[0].id;
        let spans = p.passing_text(s, &f);
        assert_eq!(spans.len(), 1);
        assert!(p.sources[0].text[spans[0].clone()].contains("lelah"));
        assert!(!p.sources[0].text[spans[0].clone()].contains("senang"));
    }
}
