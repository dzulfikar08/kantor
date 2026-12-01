//! Links between items and sets of transcripts and cases.
//!
//! A **link** joins two items of the project (codes, segments, cases,
//! memos, transcripts) with a relation ("contradicts", "is cause of", or
//! NVivo's plain "see also") and a note: ATLAS.ti's code–code and
//! quotation–quotation relations, NVivo's see-also links and memo links
//! are all links. A memo is written *on* one item ([`MemoTarget`]) and
//! can be linked to any number of others.
//!
//! A **set** is a named group of transcripts and cases (NVivo's sets,
//! ATLAS.ti's document groups) used as a filter in every table
//! ([`crate::filter`]).
//!
//! [`MemoTarget`]: crate::model::MemoTarget

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::model::{Id, MemoTarget, Project, fold};
use crate::report::Lang;

/// Something a link, a set or a concept map refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum Item {
    Code(Id),
    Segment(Id),
    Case(Id),
    Memo(Id),
    Source(Id),
}

impl Item {
    pub fn id(self) -> Id {
        match self {
            Item::Code(i) | Item::Segment(i) | Item::Case(i) | Item::Memo(i) | Item::Source(i) => i,
        }
    }
}

/// Which way a link points (REFI-QDA's `direction`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// From `from` to `to` ("is cause of").
    #[default]
    OneWay,
    /// Both ways ("contradicts").
    Both,
    /// No direction ("is associated with").
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub id: Id,
    pub from: Item,
    pub to: Item,
    /// The relation as written ("see also", "contradicts"…).
    #[serde(default)]
    pub relation: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(default)]
    pub direction: Direction,
    #[serde(default)]
    pub coder: Id,
    #[serde(default)]
    pub created: String,
}

/// A named group of transcripts and cases.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub id: Id,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Transcripts and cases (other items are dropped).
    #[serde(default)]
    pub members: Vec<Item>,
}

/// The relations offered when linking (ATLAS.ti's defaults and NVivo's
/// see-also), English and Indonesian, with their usual direction.
pub const RELATIONS: [(&str, &str, Direction); 8] = [
    ("see also", "lihat juga", Direction::OneWay),
    ("is associated with", "berkaitan dengan", Direction::None),
    ("is cause of", "menyebabkan", Direction::OneWay),
    ("is part of", "bagian dari", Direction::OneWay),
    ("is a", "merupakan", Direction::OneWay),
    ("is property of", "sifat dari", Direction::OneWay),
    ("supports", "mendukung", Direction::OneWay),
    ("contradicts", "bertentangan dengan", Direction::Both),
];

/// The usual direction of a relation (one way for anything unknown).
pub fn direction_of(relation: &str) -> Direction {
    let r = fold(relation);
    RELATIONS
        .iter()
        .find(|(en, id, _)| fold(en) == r || fold(id) == r)
        .map_or(Direction::OneWay, |x| x.2)
}

/// A relation in `lang` (preset ones translated, others as written).
pub fn relation_label(relation: &str, lang: Lang) -> String {
    let r = fold(relation);
    if r.is_empty() {
        return lang.pick("see also", "lihat juga").to_owned();
    }
    RELATIONS
        .iter()
        .find(|(en, id, _)| fold(en) == r || fold(id) == r)
        .map_or_else(
            || relation.trim().to_owned(),
            |x| lang.pick(x.0, x.1).to_owned(),
        )
}

fn short(text: &str, max: usize) -> String {
    let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= max {
        return t;
    }
    let cut: String = t.chars().take(max).collect();
    let cut = match cut.rfind(' ') {
        Some(i) if i > max / 2 => cut[..i].to_owned(),
        _ => cut,
    };
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}

impl Project {
    pub fn link(&self, id: Id) -> Option<&Link> {
        self.links.iter().find(|l| l.id == id)
    }

    pub fn set(&self, id: Id) -> Option<&Set> {
        self.sets.iter().find(|s| s.id == id)
    }

    pub fn find_set(&self, name: &str) -> Option<Id> {
        let want = fold(name);
        self.sets
            .iter()
            .find(|s| fold(&s.name) == want)
            .map(|s| s.id)
    }

    /// Whether `item` is in the project.
    pub fn has_item(&self, item: Item) -> bool {
        match item {
            Item::Code(i) => self.code(i).is_some(),
            Item::Segment(i) => self.segment(i).is_some(),
            Item::Case(i) => self.case(i).is_some(),
            Item::Memo(i) => self.memo(i).is_some(),
            Item::Source(i) => self.source(i).is_some(),
        }
    }

    /// What an item is called: a code's path, a segment's quote with its
    /// citation, a case's or transcript's name, a memo's title (else its
    /// first words). `max`: characters of quotes and memo text.
    pub fn item_label(&self, item: Item, lang: Lang, max: usize) -> String {
        match item {
            Item::Code(i) => self.path(i).join(" / "),
            Item::Case(i) => self.case(i).map(|c| c.name.clone()).unwrap_or_default(),
            Item::Source(i) => self.source(i).map(|s| s.name.clone()).unwrap_or_default(),
            Item::Memo(i) => self.memo(i).map_or_else(String::new, |m| {
                if m.title.trim().is_empty() {
                    short(&m.text, max)
                } else {
                    m.title.clone()
                }
            }),
            Item::Segment(i) => self.segment(i).map_or_else(String::new, |s| {
                let q = self.quote(s);
                let body = if q.region.is_some() {
                    crate::report::region_label(&q, lang)
                } else {
                    format!("“{}”", short(&q.text, max))
                };
                format!("{body} {}", crate::report::citation(&q, lang))
            }),
        }
    }

    /// The kind of an item in `lang` ("Code", "Kasus"…).
    pub fn item_kind(item: Item, lang: Lang) -> &'static str {
        match item {
            Item::Code(_) => lang.pick("Code", "Kode"),
            Item::Segment(_) => lang.pick("Segment", "Segmen"),
            Item::Case(_) => lang.pick("Case", "Kasus"),
            Item::Memo(_) => lang.pick("Memo", "Memo"),
            Item::Source(_) => lang.pick("Transcript", "Transkrip"),
        }
    }

    /// An item named in text: `code:Theme/Code`, `segment:12`,
    /// `case:Informan 1`, `memo:5` (or its title), `transcript:Name`
    /// (`source:`); a bare name is a code, else a case, else a transcript.
    pub fn parse_item(&self, text: &str) -> Result<Item> {
        let text = text.trim();
        let (kind, name) = match text.split_once(':') {
            Some((k, n))
                if matches!(
                    fold(k).as_str(),
                    "code"
                        | "kode"
                        | "segment"
                        | "segmen"
                        | "case"
                        | "kasus"
                        | "memo"
                        | "transcript"
                        | "transkrip"
                        | "source"
                ) =>
            {
                (fold(k), n.trim())
            }
            _ => (String::new(), text),
        };
        let num = name.parse::<Id>().ok();
        let found = match kind.as_str() {
            "code" | "kode" => self.find_code(name).map(Item::Code),
            "segment" | "segmen" => num
                .filter(|&n| self.segment(n).is_some())
                .map(Item::Segment),
            "case" | "kasus" => self.find_case(name).map(Item::Case),
            "memo" => num
                .filter(|&n| self.memo(n).is_some())
                .or_else(|| {
                    self.memos
                        .iter()
                        .find(|m| !m.title.is_empty() && fold(&m.title) == fold(name))
                        .map(|m| m.id)
                })
                .map(Item::Memo),
            "transcript" | "transkrip" | "source" => self.find_source(name).map(Item::Source),
            _ => self
                .find_code(name)
                .map(Item::Code)
                .or_else(|| self.find_case(name).map(Item::Case))
                .or_else(|| self.find_source(name).map(Item::Source)),
        };
        match found {
            Some(i) => Ok(i),
            None => bail!(
                "no {} \"{name}\" (write code:Name, segment:ID, case:Name, memo:ID or transcript:Name)",
                if kind.is_empty() { "item" } else { &kind }
            ),
        }
    }

    // --- links ----------------------------------------------------------

    /// Link `from` to `to` with `relation` (empty: "see also") as the
    /// current coder. The same link twice is one (its note updated).
    pub fn add_link(&mut self, from: Item, to: Item, relation: &str, note: &str) -> Result<Id> {
        if from == to {
            bail!("an item can't be linked to itself");
        }
        for i in [from, to] {
            if !self.has_item(i) {
                bail!("no {:?} to link", i);
            }
        }
        let relation = relation.trim();
        if let Some(l) = self.links.iter_mut().find(|l| {
            fold(&l.relation) == fold(relation)
                && ((l.from == from && l.to == to)
                    || (l.direction != Direction::OneWay && l.from == to && l.to == from))
        }) {
            if !note.trim().is_empty() {
                l.note = note.trim().to_owned();
            }
            return Ok(l.id);
        }
        let id = self.alloc();
        self.links.push(Link {
            id,
            from,
            to,
            relation: relation.to_owned(),
            note: note.trim().to_owned(),
            direction: direction_of(relation),
            coder: self.coder,
            created: crate::model::now(),
        });
        Ok(id)
    }

    /// Change a link's relation, note and direction.
    pub fn set_link(
        &mut self,
        id: Id,
        relation: Option<&str>,
        note: Option<&str>,
        direction: Option<Direction>,
    ) -> Result<()> {
        let Some(l) = self.links.iter_mut().find(|l| l.id == id) else {
            bail!("no link {id}");
        };
        if let Some(r) = relation {
            l.relation = r.trim().to_owned();
            l.direction = direction.unwrap_or_else(|| direction_of(r));
        } else if let Some(d) = direction {
            l.direction = d;
        }
        if let Some(n) = note {
            l.note = n.trim().to_owned();
        }
        Ok(())
    }

    pub fn remove_link(&mut self, id: Id) -> Result<()> {
        if self.link(id).is_none() {
            bail!("no link {id}");
        }
        self.links.retain(|l| l.id != id);
        Ok(())
    }

    /// Links with `item` at either end, oldest first.
    pub fn links_of(&self, item: Item) -> Vec<&Link> {
        self.links
            .iter()
            .filter(|l| l.from == item || l.to == item)
            .collect()
    }

    /// Memos linked to `item` (by a link, either way) or written on it.
    pub fn memos_about(&self, item: Item) -> Vec<Id> {
        let on = match item {
            Item::Code(i) => Some(MemoTarget::Code(i)),
            Item::Segment(i) => Some(MemoTarget::Segment(i)),
            Item::Case(i) => Some(MemoTarget::Case(i)),
            Item::Source(i) => Some(MemoTarget::Source(i)),
            Item::Memo(_) => None,
        };
        let mut out: Vec<Id> = on
            .map(|t| self.memos_on(t).iter().map(|m| m.id).collect())
            .unwrap_or_default();
        for l in self.links_of(item) {
            let other = if l.from == item { l.to } else { l.from };
            if let Item::Memo(m) = other
                && !out.contains(&m)
            {
                out.push(m);
            }
        }
        out
    }

    // --- sets -----------------------------------------------------------

    pub fn add_set(&mut self, name: &str) -> Result<Id> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a set needs a name");
        }
        if self.find_set(name).is_some() {
            bail!("there is already a set named {name}");
        }
        let id = self.alloc();
        self.sets.push(Set {
            id,
            name: name.to_owned(),
            description: String::new(),
            members: Vec::new(),
        });
        Ok(id)
    }

    /// The set named `name`, made if there is none.
    pub fn set_named(&mut self, name: &str) -> Result<Id> {
        match self.find_set(name) {
            Some(id) => Ok(id),
            None => self.add_set(name),
        }
    }

    pub fn rename_set(&mut self, id: Id, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a set needs a name");
        }
        if self
            .sets
            .iter()
            .any(|s| s.id != id && fold(&s.name) == fold(name))
        {
            bail!("there is already a set named {name}");
        }
        match self.sets.iter_mut().find(|s| s.id == id) {
            Some(s) => s.name = name.to_owned(),
            None => bail!("no set {id}"),
        }
        Ok(())
    }

    pub fn remove_set(&mut self, id: Id) {
        self.sets.retain(|s| s.id != id);
    }

    /// Put transcripts and cases in a set (other items are refused).
    pub fn add_to_set(&mut self, id: Id, items: &[Item]) -> Result<usize> {
        for &i in items {
            if !matches!(i, Item::Source(_) | Item::Case(_)) {
                bail!("sets hold transcripts and cases");
            }
            if !self.has_item(i) {
                bail!("no {:?}", i);
            }
        }
        let Some(s) = self.sets.iter_mut().find(|s| s.id == id) else {
            bail!("no set {id}");
        };
        let mut n = 0;
        for &i in items {
            if !s.members.contains(&i) {
                s.members.push(i);
                n += 1;
            }
        }
        Ok(n)
    }

    pub fn remove_from_set(&mut self, id: Id, items: &[Item]) -> Result<()> {
        let Some(s) = self.sets.iter_mut().find(|s| s.id == id) else {
            bail!("no set {id}");
        };
        s.members.retain(|m| !items.contains(m));
        Ok(())
    }

    /// Whether text of `source` said by `case` belongs to set `id`: the
    /// transcript or the case is a member.
    pub fn in_set(&self, id: Id, source: Id, case: Option<Id>) -> bool {
        self.set(id).is_some_and(|s| {
            s.members.contains(&Item::Source(source))
                || case.is_some_and(|c| s.members.contains(&Item::Case(c)))
        })
    }

    /// Whether a case belongs to set `id`: it is a member, or it speaks
    /// in (or owns) a member transcript.
    pub fn case_in_set(&self, id: Id, case: Id) -> bool {
        let Some(s) = self.set(id) else { return false };
        if s.members.contains(&Item::Case(case)) {
            return true;
        }
        s.members.iter().any(|m| match *m {
            Item::Source(src) => self.source(src).is_some_and(|x| {
                x.case == Some(case) || x.turns.iter().any(|t| t.case == Some(case))
            }),
            _ => false,
        })
    }

    // --- references -----------------------------------------------------

    /// Point links, set members and map nodes at `from` to `to` instead
    /// (a merged code, joined segments).
    pub(crate) fn retarget(&mut self, from: Item, to: Item) {
        for l in &mut self.links {
            if l.from == from {
                l.from = to;
            }
            if l.to == from {
                l.to = to;
            }
        }
        self.links.retain(|l| l.from != l.to);
        for s in &mut self.sets {
            for m in &mut s.members {
                if *m == from {
                    *m = to;
                }
            }
            let mut seen = Vec::new();
            s.members.retain(|m| {
                let new = !seen.contains(m);
                seen.push(*m);
                new
            });
        }
        for map in &mut self.maps {
            if map.nodes.iter().any(|n| n.item == to) {
                map.nodes.retain(|n| n.item != from);
            } else {
                for n in &mut map.nodes {
                    if n.item == from {
                        n.item = to;
                    }
                }
            }
        }
    }

    /// Drop links, set members and map nodes whose items are gone.
    pub fn prune_refs(&mut self) {
        let links: Vec<bool> = self
            .links
            .iter()
            .map(|l| self.has_item(l.from) && self.has_item(l.to))
            .collect();
        let mut it = links.into_iter();
        self.links.retain(|_| it.next().unwrap_or(false));
        let sets: Vec<Vec<Item>> = self
            .sets
            .iter()
            .map(|s| {
                s.members
                    .iter()
                    .copied()
                    .filter(|&m| matches!(m, Item::Source(_) | Item::Case(_)) && self.has_item(m))
                    .collect()
            })
            .collect();
        for (s, m) in self.sets.iter_mut().zip(sets) {
            s.members = m;
        }
        let maps: Vec<Vec<bool>> = self
            .maps
            .iter()
            .map(|m| m.nodes.iter().map(|n| self.has_item(n.item)).collect())
            .collect();
        for (m, keep) in self.maps.iter_mut().zip(maps) {
            let mut it = keep.into_iter();
            m.nodes.retain(|_| it.next().unwrap_or(false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SourceKind;

    fn project() -> (Project, Id, Id, Id) {
        let mut p = Project::new("t", "Ani");
        let text = "Sinyal sering putus.\nTapi dosen membantu.\nTugas menumpuk.";
        let s = p.add_source("Rara", SourceKind::Text, text.into());
        let rara = p.case_named("Rara");
        p.set_source_case(s, Some(rara)).unwrap();
        let k = p.add_code("Hambatan", None).unwrap();
        let d = p.add_code("Dukungan", None).unwrap();
        let a = p.apply_code(s, 0..20, k).unwrap();
        let b = p.apply_code(s, 26..40, d).unwrap();
        (p, s, a, b)
    }

    #[test]
    fn links_join_items_and_follow_edits() {
        let (mut p, s, a, b) = project();
        let l = p
            .add_link(
                Item::Segment(a),
                Item::Segment(b),
                "contradicts",
                "dua sisi",
            )
            .unwrap();
        assert_eq!(p.link(l).unwrap().direction, Direction::Both);
        // The same link (either way for a two-way relation) is one.
        assert_eq!(
            p.add_link(Item::Segment(b), Item::Segment(a), "contradicts", "")
                .unwrap(),
            l
        );
        assert!(p.add_link(Item::Code(1), Item::Code(1), "", "").is_err());
        let k = p.find_code("Hambatan").unwrap();
        let memo = p.add_memo(MemoTarget::Project, "Ide", "Jaringan memicu stres");
        p.add_link(Item::Memo(memo), Item::Code(k), "", "").unwrap();
        assert_eq!(p.memos_about(Item::Code(k)), [memo]);
        assert_eq!(p.links_of(Item::Segment(a)).len(), 1);
        assert!(
            p.item_label(Item::Segment(a), Lang::Id, 40)
                .contains("(Rara, baris 1)")
        );
        assert_eq!(
            relation_label("CONTRADICTS", Lang::Id),
            "bertentangan dengan"
        );
        assert_eq!(relation_label("", Lang::En), "see also");
        // A newer segment joined into an older one: its links follow.
        let c = p.apply_code(s, 42..47, k).unwrap();
        p.add_link(Item::Segment(c), Item::Code(k), "is a", "")
            .unwrap();
        assert_eq!(p.apply_code(s, 0..47, k).unwrap(), a);
        assert!(
            p.links
                .iter()
                .any(|l| l.from == Item::Segment(a) && l.relation == "is a")
        );
        // Removing a segment drops its links.
        p.remove_segment(b).unwrap();
        assert!(p.links.iter().all(|l| l.to != Item::Segment(b)));
        // Merging codes moves their links.
        let d2 = p.add_code("Bantuan", None).unwrap();
        p.add_link(Item::Code(d2), Item::Code(k), "is part of", "")
            .unwrap();
        let j = p.add_code("Jaringan", None).unwrap();
        p.merge_codes(d2, j).unwrap();
        assert!(
            p.links
                .iter()
                .any(|l| l.from == Item::Code(j) && l.to == Item::Code(k))
        );
        assert_eq!(p.parse_item("code:Hambatan").unwrap(), Item::Code(k));
        assert_eq!(
            p.parse_item("Rara").unwrap(),
            Item::Case(p.find_case("Rara").unwrap())
        );
        assert_eq!(
            p.parse_item(&format!("memo:{memo}")).unwrap(),
            Item::Memo(memo)
        );
        assert_eq!(p.parse_item("memo:Ide").unwrap(), Item::Memo(memo));
        assert!(p.parse_item("segment:999").is_err());
        // Round trip through the file.
        let q = Project::from_json(&p.to_json()).unwrap();
        assert_eq!(q.links, p.links);
    }

    #[test]
    fn sets_hold_transcripts_and_cases() {
        let (mut p, s, _, _) = project();
        let set = p.add_set("Mahasiswa akhir").unwrap();
        assert!(p.add_set("mahasiswa  AKHIR").is_err());
        assert!(p.add_to_set(set, &[Item::Code(1)]).is_err());
        assert_eq!(p.add_to_set(set, &[Item::Source(s)]).unwrap(), 1);
        assert_eq!(p.add_to_set(set, &[Item::Source(s)]).unwrap(), 0);
        let rara = p.find_case("Rara").unwrap();
        assert!(p.in_set(set, s, None));
        assert!(p.case_in_set(set, rara));
        p.remove_source(s);
        assert!(p.set(set).unwrap().members.is_empty());
        p.rename_set(set, "Akhir").unwrap();
        assert_eq!(p.find_set("akhir"), Some(set));
    }
}
