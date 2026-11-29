//! Splitting cases by a grouping variable (numbers or text).

use crate::data::{Cell, Context, Table, sort_keys};
use crate::messages::{Error, codes};

/// A grouping: the variable's name, the group keys in order with their
/// labels, and each row's group index.
pub(crate) struct Groups {
    pub name: String,
    pub keys: Vec<String>,
    pub labels: Vec<String>,
    pub of_row: Vec<Option<usize>>,
}

impl Groups {
    /// The groups of `group`: those listed in `wanted` (in that order), or
    /// every value found, sorted as SPSS sorts them.
    pub fn read(
        ctx: &Context,
        table: &Table,
        group: &str,
        wanted: Option<&[Cell]>,
    ) -> Result<Self, Error> {
        let (name, row_keys) = ctx.categories(table, group)?;
        let keys: Vec<String> = match wanted {
            Some(w) if !w.is_empty() => {
                let mut keys = Vec::new();
                for c in w {
                    let k = c.key().ok_or_else(|| {
                        Error::new(codes::INVALID_SPEC, &["a group value is empty"])
                    })?;
                    if !row_keys.iter().any(|r| r.as_deref() == Some(k.as_str())) {
                        return Err(Error::new(codes::GROUP_NOT_FOUND, &[&name, &k]));
                    }
                    keys.push(k);
                }
                keys
            }
            _ => {
                let mut k: Vec<String> = row_keys.iter().flatten().cloned().collect();
                sort_keys(&mut k);
                k.dedup();
                k
            }
        };
        let of_row = row_keys
            .iter()
            .map(|r| r.as_ref().and_then(|r| keys.iter().position(|k| k == r)))
            .collect();
        let labels = keys.iter().map(|k| ctx.label(&name, k)).collect();
        Ok(Self {
            name,
            keys,
            labels,
            of_row,
        })
    }

    /// Exactly two groups, or a `two_groups` error.
    pub fn need_two(&self) -> Result<(), Error> {
        if self.keys.len() == 2 {
            Ok(())
        } else {
            Err(Error::new(
                codes::TWO_GROUPS,
                &[&self.name, &self.keys.len().to_string()],
            ))
        }
    }

    /// The valid values of `x` per group.
    pub fn split(&self, x: &[f64]) -> Vec<Vec<f64>> {
        let mut out = vec![Vec::new(); self.keys.len()];
        for (i, v) in x.iter().enumerate() {
            if let Some(Some(g)) = self.of_row.get(i)
                && v.is_finite()
            {
                out[*g].push(*v);
            }
        }
        out
    }
}
