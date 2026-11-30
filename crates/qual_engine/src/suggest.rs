//! Code suggestions: passages an assistant (Paparan AI, through the MCP
//! tool `qual_run` or the chat panel) proposes to code. They are kept in
//! the project apart from the coding and never code anything until the
//! user accepts them; rejecting drops them.

use std::ops::Range;

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};

use crate::model::{Id, Project, fold};

/// A suggested code for a passage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub id: Id,
    pub source: Id,
    pub start: usize,
    pub end: usize,
    /// The code's name, or its path `Theme/Code` (made on accepting when
    /// there is none).
    pub code: String,
    /// Why (one sentence, shown beside it).
    #[serde(default)]
    pub reason: String,
    /// Who suggested it ("Paparan AI").
    #[serde(default)]
    pub by: String,
}

impl Suggestion {
    pub fn range(&self) -> Range<usize> {
        self.start..self.end
    }
}

impl Project {
    /// Suggest coding `quote` (exact text of `source`, its first place
    /// not suggested with this code yet) as `code`. Returns the
    /// suggestion.
    pub fn suggest(
        &mut self,
        source: Id,
        quote: &str,
        code: &str,
        reason: &str,
        by: &str,
    ) -> Result<Id> {
        let src = self.source(source).context("no such transcript")?;
        let quote = quote.trim();
        if quote.is_empty() {
            bail!("quote the passage to code");
        }
        let code = code.trim().trim_matches('/').trim();
        if code.is_empty() {
            bail!("name the code to suggest");
        }
        let text = src.text.clone();
        let mut from = 0;
        let at = loop {
            let Some(i) = text[from..].find(quote).map(|i| i + from) else {
                bail!("\"{quote}\" isn't in {} (quote it exactly)", src.name);
            };
            let taken = self
                .suggestions
                .iter()
                .any(|g| g.source == source && g.start == i && fold(&g.code) == fold(code));
            if !taken {
                break i;
            }
            from = i + quote.len().max(1);
            from = crate::model::ceil_boundary(&text, from);
        };
        let id = self.alloc();
        self.suggestions.push(Suggestion {
            id,
            source,
            start: at,
            end: at + quote.len(),
            code: code.to_owned(),
            reason: reason.trim().to_owned(),
            by: by.trim().to_owned(),
        });
        Ok(id)
    }

    /// The code a suggestion names: by name or path, made (with its
    /// parents) when there is none.
    fn code_for(&mut self, name: &str) -> Result<Id> {
        if let Some(c) = self.find_code(name) {
            return Ok(c);
        }
        let mut parent = None;
        for part in name.split('/').map(str::trim).filter(|p| !p.is_empty()) {
            let found = self
                .codes
                .iter()
                .find(|c| c.parent == parent && fold(&c.name) == fold(part))
                .map(|c| c.id);
            parent = Some(match found {
                Some(c) => c,
                None => self.add_code(part, parent)?,
            });
        }
        parent.context("name the code")
    }

    /// Accept a suggestion: its passage is coded (as the current coder)
    /// and it goes. Returns the segment.
    pub fn accept_suggestion(&mut self, id: Id) -> Result<Id> {
        let g = self
            .suggestions
            .iter()
            .find(|g| g.id == id)
            .cloned()
            .with_context(|| format!("no suggestion {id}"))?;
        let code = self.code_for(&g.code)?;
        let seg = self.apply_code(g.source, g.range(), code)?;
        self.suggestions.retain(|x| x.id != id);
        Ok(seg)
    }

    pub fn reject_suggestion(&mut self, id: Id) -> Result<()> {
        if !self.suggestions.iter().any(|g| g.id == id) {
            bail!("no suggestion {id}");
        }
        self.suggestions.retain(|x| x.id != id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceKind;

    #[test]
    fn suggestions_code_only_when_accepted() {
        let mut p = Project::new("t", "Ani");
        let s = p.add_source(
            "I1",
            SourceKind::Text,
            "Sinyal putus lagi. Sinyal putus terus.".into(),
        );
        let a = p
            .suggest(
                s,
                "Sinyal putus",
                "Hambatan/Jaringan",
                "kendala teknis",
                "Paparan AI",
            )
            .unwrap();
        let b = p
            .suggest(s, "Sinyal putus", "Hambatan/Jaringan", "", "Paparan AI")
            .unwrap();
        assert_ne!(p.suggestions[0].start, p.suggestions[1].start);
        assert!(p.segments.is_empty() && p.codes.is_empty());
        assert!(p.suggest(s, "tidak ada", "X", "", "").is_err());
        let seg = p.accept_suggestion(a).unwrap();
        assert_eq!(
            p.path(p.segment(seg).unwrap().code),
            ["Hambatan", "Jaringan"]
        );
        p.reject_suggestion(b).unwrap();
        assert!(p.suggestions.is_empty());
        assert_eq!(p.segments.len(), 1);
        // Kept in the file.
        let q = Project::from_json(&p.to_json()).unwrap();
        assert_eq!(q.segments.len(), 1);
    }
}
