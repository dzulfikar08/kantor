//! The analysis dialogs, as SPSS's: the data's columns on the left, the
//! boxes the analysis needs on the right (Dependent, Independent(s),
//! Grouping Variable…), variables moved with the arrow buttons, a double
//! click or a drag, and the analysis' options below. The last choices are
//! kept per workbook (in the output part) so the dialog opens with them.
//!
//! [`DialogState`] is the dialog without GPUI (tested); the card itself is
//! drawn by the Sheets view.

use std::collections::BTreeMap;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{self, Input, InputState},
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_stats::correlation::{Method, Missing};
use kantor_stats::factor::{Extraction, Rotation};
use kantor_stats::reliability::Criterion;
use kantor_stats::{Analysis, Cell};
use kantor_ui::i18n::{t, t_dyn, tf, tk};
use kantor_ui::{metrics::*, tokens};

use super::data::{ColumnInfo, Loaded};
use super::log::{Kind, Memory, Show};
use crate::SheetsView;
use crate::dialog as card;

/// What a target box holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Variables,
    TestVariables,
    DependentList,
    Items,
    Dependent,
    Independents,
    Factor,
    Grouping,
    Row,
    Column,
    Pairs,
    /// Logistic regression's predictors.
    Covariates,
    FixedFactors,
    /// Repeated measures: one column per measurement, in order.
    WithinLevels,
    /// PROCESS: the focal predictor, mediators, moderator and outcome.
    X,
    Mediators,
    Moderator,
    Outcome,
    /// PROCESS's control variables.
    Controls,
}

impl Role {
    /// The box's name (a catalog key).
    pub fn label(self) -> &'static str {
        match self {
            Role::Variables => tk("Variables"),
            Role::TestVariables => tk("Test Variable(s)"),
            Role::DependentList => tk("Dependent List"),
            Role::Items => tk("Items"),
            Role::Dependent => tk("Dependent"),
            Role::Independents => tk("Independent(s)"),
            Role::Factor => tk("Factor"),
            Role::Grouping => tk("Grouping Variable"),
            Role::Row => tk("Row"),
            Role::Column => tk("Column"),
            Role::Pairs => tk("Paired Variables"),
            Role::Covariates => tk("Covariates"),
            Role::FixedFactors => tk("Fixed Factor(s)"),
            Role::WithinLevels => tk("Within-Subjects Variables (in order)"),
            Role::X => tk("X (Independent)"),
            Role::Mediators => tk("Mediator(s) M"),
            Role::Moderator => tk("Moderator W"),
            Role::Outcome => tk("Y (Outcome)"),
            Role::Controls => tk("Covariate(s)"),
        }
    }

    /// Holds one variable.
    pub fn single(self) -> bool {
        matches!(
            self,
            Role::Dependent
                | Role::Factor
                | Role::Grouping
                | Role::Row
                | Role::Column
                | Role::X
                | Role::Moderator
                | Role::Outcome
        )
    }
}

/// The boxes of an analysis' dialog.
pub fn roles(kind: Kind) -> &'static [Role] {
    match kind {
        Kind::Descriptives | Kind::Frequencies | Kind::Correlation => &[Role::Variables],
        Kind::Normality => &[Role::DependentList, Role::Factor],
        Kind::Validity | Kind::Reliability => &[Role::Items],
        Kind::Regression | Kind::ClassicalAssumptions => &[Role::Dependent, Role::Independents],
        Kind::OneSampleT => &[Role::TestVariables],
        Kind::IndependentT | Kind::MannWhitney | Kind::KruskalWallis => {
            &[Role::TestVariables, Role::Grouping]
        }
        Kind::Anova => &[Role::DependentList, Role::Factor],
        Kind::PairedT | Kind::Wilcoxon => &[Role::Pairs],
        Kind::Crosstab => &[Role::Row, Role::Column],
        Kind::Logistic => &[Role::Dependent, Role::Covariates],
        Kind::Factor => &[Role::Variables],
        Kind::FactorialAnova => &[Role::Dependent, Role::FixedFactors],
        Kind::RepeatedAnova => &[Role::WithinLevels],
        Kind::Mediation => &[Role::X, Role::Mediators, Role::Outcome, Role::Controls],
        Kind::Moderation => &[Role::X, Role::Moderator, Role::Outcome, Role::Controls],
    }
}

/// One target box.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub role: Role,
    pub items: Vec<String>,
    /// The item picked in the box.
    pub selected: Option<usize>,
}

/// A dialog without its window: what is where, and the options typed.
#[derive(Clone, Debug, PartialEq)]
pub struct DialogState {
    pub kind: Kind,
    pub columns: Vec<ColumnInfo>,
    /// Columns picked in the source list, in the order they were picked.
    pub picked: Vec<usize>,
    pub targets: Vec<Target>,
    pub pairs: Vec<[String; 2]>,
    pub pair_selected: Option<usize>,
    pub alpha: String,
    pub missing: String,
    pub test_value: String,
    pub group1: String,
    pub group2: String,
    pub corrected: bool,
    pub spearman: bool,
    pub listwise: bool,
    pub tukey: bool,
    pub show: Show,
    /// Logistic regression's classification cut value.
    pub cut: String,
    /// Factor analysis: principal axis factoring (else components), the
    /// rotation, a fixed number of factors (blank: eigenvalues over 1),
    /// loadings to blank out, sorted by size.
    pub paf: bool,
    pub rotation: Rotation,
    pub factors: String,
    pub suppress: String,
    pub sort: bool,
    /// Repeated measures: the factor's name.
    pub name: String,
    /// Mediation: bootstrap samples; moderation: mean-centre X and W.
    pub boot: String,
    pub center: bool,
    /// The data's constructs `(name, items)`, offered as one-click item
    /// lists in Validity and Reliability.
    pub constructs: Vec<(String, Vec<String>)>,
}

impl DialogState {
    /// A dialog for `kind` on these columns, with the workbook's last
    /// choices (variables no longer there are dropped).
    pub fn new(kind: Kind, columns: Vec<ColumnInfo>, memory: Option<&Memory>) -> Self {
        let mut s = Self {
            kind,
            columns,
            picked: Vec::new(),
            targets: roles(kind)
                .iter()
                .map(|&role| Target {
                    role,
                    items: Vec::new(),
                    selected: None,
                })
                .collect(),
            pairs: Vec::new(),
            pair_selected: None,
            alpha: "0.05".into(),
            missing: String::new(),
            test_value: "0".into(),
            group1: String::new(),
            group2: String::new(),
            corrected: false,
            spearman: false,
            listwise: false,
            tukey: true,
            show: Show::default(),
            cut: "0.5".into(),
            paf: false,
            rotation: Rotation::Varimax,
            factors: String::new(),
            suppress: "0.3".into(),
            sort: true,
            name: String::new(),
            boot: "5000".into(),
            center: false,
            constructs: Vec::new(),
        };
        if let Some(m) = memory {
            s.restore(m);
        }
        s
    }

    /// Whether the dialog takes a construct's items (Validity,
    /// Reliability).
    pub fn takes_constructs(&self) -> bool {
        matches!(self.kind, Kind::Validity | Kind::Reliability) && !self.constructs.is_empty()
    }

    /// Put construct `k`'s items in the items box (replacing what is there).
    pub fn use_construct(&mut self, k: usize) {
        if !self.takes_constructs() {
            return;
        }
        let Some((_, items)) = self.constructs.get(k).cloned() else {
            return;
        };
        if let Some(t) = self.targets.first_mut() {
            t.items.clear();
            t.selected = None;
        }
        self.put(0, &items);
    }

    /// The construct whose items fill the items box, if one does.
    pub fn construct_shown(&self) -> Option<usize> {
        let items = &self.targets.first()?.items;
        self.constructs.iter().position(|(_, c)| {
            c.len() == items.len() && c.iter().zip(items).all(|(a, b)| a.eq_ignore_ascii_case(b))
        })
    }

    fn has(&self, name: &str) -> bool {
        self.columns.iter().any(|c| c.name == name)
    }

    fn restore(&mut self, m: &Memory) {
        for (t, items) in self.targets.iter_mut().zip(&m.boxes) {
            let mut keep: Vec<String> = Vec::new();
            for i in items {
                if !keep.contains(i) {
                    keep.push(i.clone());
                }
            }
            t.items = keep;
        }
        let names: Vec<String> = self.columns.iter().map(|c| c.name.clone()).collect();
        for t in &mut self.targets {
            t.items.retain(|i| names.contains(i));
            if t.role.single() {
                t.items.truncate(1);
            }
        }
        self.pairs = m
            .pairs
            .iter()
            .filter(|[a, b]| self.has(a) && self.has(b))
            .cloned()
            .collect();
        let get = |k: &str| m.options.get(k).cloned();
        let flag = |k: &str, d: bool| get(k).map_or(d, |v| v == "1");
        if let Some(v) = get("alpha") {
            self.alpha = v;
        }
        if let Some(v) = get("missing") {
            self.missing = v;
        }
        if let Some(v) = get("test_value") {
            self.test_value = v;
        }
        if let Some(v) = get("group1") {
            self.group1 = v;
        }
        if let Some(v) = get("group2") {
            self.group2 = v;
        }
        self.corrected = flag("corrected", false);
        self.spearman = flag("spearman", false);
        self.listwise = flag("listwise", false);
        self.tukey = flag("tukey", true);
        for (k, field) in [
            ("cut", &mut self.cut),
            ("factors", &mut self.factors),
            ("suppress", &mut self.suppress),
            ("name", &mut self.name),
            ("boot", &mut self.boot),
        ] {
            if let Some(v) = m.options.get(k) {
                *field = v.clone();
            }
        }
        self.paf = flag("paf", false);
        self.sort = flag("sort", true);
        self.center = flag("center", false);
        self.rotation = match get("rotation").as_deref() {
            Some("none") => Rotation::None,
            Some("promax") => Rotation::Promax,
            Some("oblimin") => Rotation::Oblimin,
            _ => Rotation::Varimax,
        };
        self.show = Show {
            normality: flag("normality", true),
            vif: flag("vif", true),
            glejser: flag("glejser", true),
            durbin_watson: flag("durbin_watson", true),
        };
    }

    /// The choices to keep for next time.
    pub fn memory(&self) -> Memory {
        let b = |v: bool| if v { "1" } else { "0" }.to_owned();
        let mut options = BTreeMap::new();
        options.insert("alpha".to_owned(), self.alpha.clone());
        options.insert("missing".to_owned(), self.missing.clone());
        options.insert("test_value".to_owned(), self.test_value.clone());
        options.insert("group1".to_owned(), self.group1.clone());
        options.insert("group2".to_owned(), self.group2.clone());
        options.insert("corrected".to_owned(), b(self.corrected));
        options.insert("spearman".to_owned(), b(self.spearman));
        options.insert("listwise".to_owned(), b(self.listwise));
        options.insert("tukey".to_owned(), b(self.tukey));
        options.insert("normality".to_owned(), b(self.show.normality));
        options.insert("vif".to_owned(), b(self.show.vif));
        options.insert("glejser".to_owned(), b(self.show.glejser));
        options.insert("durbin_watson".to_owned(), b(self.show.durbin_watson));
        options.insert("cut".to_owned(), self.cut.clone());
        options.insert("factors".to_owned(), self.factors.clone());
        options.insert("suppress".to_owned(), self.suppress.clone());
        options.insert("name".to_owned(), self.name.clone());
        options.insert("boot".to_owned(), self.boot.clone());
        options.insert("paf".to_owned(), b(self.paf));
        options.insert("sort".to_owned(), b(self.sort));
        options.insert("center".to_owned(), b(self.center));
        options.insert(
            "rotation".to_owned(),
            match self.rotation {
                Rotation::None => "none",
                Rotation::Varimax => "varimax",
                Rotation::Promax => "promax",
                Rotation::Oblimin => "oblimin",
            }
            .to_owned(),
        );
        Memory {
            boxes: self.targets.iter().map(|t| t.items.clone()).collect(),
            pairs: self.pairs.clone(),
            options,
        }
    }

    /// The source list: columns not in a box yet (pairs reuse columns).
    pub fn available(&self) -> Vec<usize> {
        (0..self.columns.len())
            .filter(|&i| {
                let name = &self.columns[i].name;
                !self.targets.iter().any(|t| t.items.contains(name))
            })
            .collect()
    }

    /// Click on a column of the source list.
    pub fn toggle_pick(&mut self, col: usize) {
        if let Some(at) = self.picked.iter().position(|&c| c == col) {
            self.picked.remove(at);
        } else {
            self.picked.push(col);
        }
    }

    fn picked_names(&self) -> Vec<String> {
        self.picked
            .iter()
            .filter_map(|&c| self.columns.get(c).map(|c| c.name.clone()))
            .collect()
    }

    /// Put `names` into box `t` (a single box takes the first; a variable
    /// in another box moves).
    pub fn put(&mut self, t: usize, names: &[String]) {
        let Some(role) = self.targets.get(t).map(|x| x.role) else {
            return;
        };
        if role == Role::Pairs {
            for pair in names.chunks(2) {
                if let [a, b] = pair {
                    self.pairs.push([a.clone(), b.clone()]);
                }
            }
            return;
        }
        let names: Vec<String> = names.iter().filter(|n| self.has(n)).cloned().collect();
        if names.is_empty() {
            return;
        }
        for (k, other) in self.targets.iter_mut().enumerate() {
            if k != t {
                other.items.retain(|i| !names.contains(i));
                other.selected = None;
            }
        }
        let target = &mut self.targets[t];
        if role.single() {
            target.items = vec![names[0].clone()];
        } else {
            for n in names {
                if !target.items.contains(&n) {
                    target.items.push(n);
                }
            }
        }
        target.selected = None;
    }

    /// The arrow button of box `t`: the picked columns go in.
    pub fn move_into(&mut self, t: usize) {
        let names = self.picked_names();
        if self.targets.get(t).is_some_and(|x| x.role == Role::Pairs) && names.len() < 2 {
            return;
        }
        self.put(t, &names);
        self.picked.clear();
    }

    /// Take the picked item out of box `t` (back to the source list).
    pub fn remove_from(&mut self, t: usize) {
        if self.targets.get(t).is_some_and(|x| x.role == Role::Pairs) {
            if let Some(i) = self.pair_selected.take()
                && i < self.pairs.len()
            {
                self.pairs.remove(i);
            }
            return;
        }
        if let Some(target) = self.targets.get_mut(t)
            && let Some(i) = target.selected.take()
            && i < target.items.len()
        {
            target.items.remove(i);
        }
    }

    /// Take `name` out of every box.
    pub fn take_back(&mut self, name: &str) {
        for t in &mut self.targets {
            t.items.retain(|i| i != name);
            t.selected = None;
        }
    }

    /// A double click on a source column: into the first box that wants
    /// it (an empty single box, else the first list); for pairs, two
    /// double clicks make a pair.
    pub fn auto_move(&mut self, col: usize) {
        let Some(name) = self.columns.get(col).map(|c| c.name.clone()) else {
            return;
        };
        if self.targets.iter().any(|t| t.role == Role::Pairs) {
            if !self.picked.contains(&col) {
                self.picked.push(col);
            }
            if self.picked.len() >= 2 {
                let t = self
                    .targets
                    .iter()
                    .position(|t| t.role == Role::Pairs)
                    .unwrap_or(0);
                self.move_into(t);
            }
            return;
        }
        let first_list = self.targets.iter().position(|t| !t.role.single());
        let empty_single = self
            .targets
            .iter()
            .position(|t| t.role.single() && t.items.is_empty());
        // The regression's Dependent comes before its Independent(s); a
        // grouping or factor box comes after its list.
        let pick = match (empty_single, first_list) {
            (Some(s), Some(l)) if s < l => Some(s),
            (_, Some(l)) => Some(l),
            (Some(s), None) => Some(s),
            (None, None) => None,
        };
        if let Some(t) = pick {
            self.put(t, &[name]);
            self.picked.retain(|&c| c != col);
        }
    }

    /// The group values a two-group test would compare by default: the
    /// grouping column's first two values.
    pub fn default_groups(&self) -> Option<(String, String)> {
        let g = self.targets.iter().find(|t| t.role == Role::Grouping)?;
        let name = g.items.first()?;
        let col = self.columns.iter().find(|c| &c.name == name)?;
        match col.values.as_slice() {
            [a, b, ..] => Some((a.clone(), b.clone())),
            _ => None,
        }
    }

    /// Whether the dialog asks for two group values.
    pub fn wants_groups(&self) -> bool {
        matches!(self.kind, Kind::IndependentT | Kind::MannWhitney)
    }

    fn items(&self, role: Role) -> Vec<String> {
        self.targets
            .iter()
            .find(|t| t.role == role)
            .map(|t| t.items.clone())
            .unwrap_or_default()
    }

    fn one(&self, role: Role) -> Option<String> {
        self.items(role).into_iter().next()
    }

    /// The significance level typed (blank: 0.05).
    pub fn alpha_value(&self) -> Result<Option<f64>, &'static str> {
        if self.alpha.trim().is_empty() {
            return Ok(None);
        }
        match card::parse_number(&self.alpha) {
            Some(a) if a > 0.0 && a < 1.0 => Ok(Some(a)),
            _ => Err(tk(
                "The significance level is a number between 0 and 1, such as 0.05",
            )),
        }
    }

    /// The user-missing codes typed (`9, -99` or `9; -99`).
    pub fn missing_values(&self) -> Result<Vec<f64>, &'static str> {
        let text = self.missing.replace(';', " ");
        // "9, -99" with commas as separators; "9,5" alone is a decimal comma.
        let parts: Vec<&str> = if text.contains(", ") || text.matches(',').count() > 1 {
            text.split([',', ' ']).collect()
        } else {
            text.split(' ').collect()
        };
        parts
            .into_iter()
            .filter(|p| !p.trim().is_empty())
            .map(|p| {
                card::parse_number(p).ok_or(tk(
                    "Missing value codes are numbers separated by spaces or semicolons, such as 9; -99",
                ))
            })
            .collect()
    }

    /// The analysis with its significance level and missing value codes,
    /// or what is wrong (a catalog key).
    pub fn checked(&self) -> Result<(Analysis, Option<f64>, Vec<f64>), &'static str> {
        Ok((
            self.to_analysis()?,
            self.alpha_value()?,
            self.missing_values()?,
        ))
    }

    /// The analysis the dialog describes, or what is missing (a catalog
    /// key).
    pub fn to_analysis(&self) -> Result<Analysis, &'static str> {
        let need = |v: &Vec<String>, what: &'static str| -> Result<(), &'static str> {
            if v.is_empty() { Err(what) } else { Ok(()) }
        };
        let vars = |role: Role| self.items(role);
        Ok(match self.kind {
            Kind::Descriptives => {
                let v = vars(Role::Variables);
                need(&v, tk("Move at least one variable into Variables"))?;
                Analysis::Descriptives { variables: v }
            }
            Kind::Frequencies => {
                let v = vars(Role::Variables);
                need(&v, tk("Move at least one variable into Variables"))?;
                Analysis::Frequencies { variables: v }
            }
            Kind::Normality => {
                let v = vars(Role::DependentList);
                need(&v, tk("Move at least one variable into Dependent List"))?;
                Analysis::Normality {
                    variables: v,
                    by: self.one(Role::Factor),
                }
            }
            Kind::Validity => {
                let v = vars(Role::Items);
                if v.len() < 2 {
                    return Err(tk("Move at least two items into Items"));
                }
                Analysis::Validity {
                    items: v,
                    criterion: if self.corrected {
                        Criterion::Corrected
                    } else {
                        Criterion::Pearson
                    },
                }
            }
            Kind::Reliability => {
                let v = vars(Role::Items);
                if v.len() < 2 {
                    return Err(tk("Move at least two items into Items"));
                }
                Analysis::Reliability { items: v }
            }
            Kind::Correlation => {
                let v = vars(Role::Variables);
                if v.len() < 2 {
                    return Err(tk("Move at least two variables into Variables"));
                }
                Analysis::Correlation {
                    variables: v,
                    method: if self.spearman {
                        Method::Spearman
                    } else {
                        Method::Pearson
                    },
                    missing: if self.listwise {
                        Missing::Listwise
                    } else {
                        Missing::Pairwise
                    },
                }
            }
            Kind::Regression | Kind::ClassicalAssumptions => {
                let dependent = self
                    .one(Role::Dependent)
                    .ok_or(tk("Move the dependent variable (Y) into Dependent"))?;
                let independents = vars(Role::Independents);
                need(
                    &independents,
                    tk("Move at least one independent variable (X) into Independent(s)"),
                )?;
                let all = self.kind == Kind::ClassicalAssumptions;
                Analysis::Regression {
                    dependent,
                    independents,
                    residual_normality: all || self.show.normality,
                    glejser: all || self.show.glejser,
                    breusch_pagan: false,
                    residuals: false,
                }
            }
            Kind::OneSampleT => {
                let v = vars(Role::TestVariables);
                need(&v, tk("Move at least one variable into Test Variable(s)"))?;
                let test_value = card::parse_number(&self.test_value)
                    .ok_or(tk("Type the test value, such as 3"))?;
                Analysis::OneSampleT {
                    variables: v,
                    test_value,
                }
            }
            Kind::IndependentT | Kind::MannWhitney => {
                let v = vars(Role::TestVariables);
                need(&v, tk("Move at least one variable into Test Variable(s)"))?;
                let group = self
                    .one(Role::Grouping)
                    .ok_or(tk("Move the grouping variable into Grouping Variable"))?;
                let (a, b) = (self.group1.trim(), self.group2.trim());
                let groups = match (a.is_empty(), b.is_empty()) {
                    (true, true) => None,
                    (false, false) if a != b => {
                        Some(vec![Cell::Text(a.to_owned()), Cell::Text(b.to_owned())])
                    }
                    _ => return Err(tk("Type two different group values (Group 1 and Group 2)")),
                };
                if self.kind == Kind::IndependentT {
                    Analysis::IndependentT {
                        variables: v,
                        group,
                        groups,
                    }
                } else {
                    Analysis::MannWhitney {
                        variables: v,
                        group,
                        groups,
                    }
                }
            }
            Kind::Anova => {
                let v = vars(Role::DependentList);
                need(&v, tk("Move at least one variable into Dependent List"))?;
                let group = self
                    .one(Role::Factor)
                    .ok_or(tk("Move the grouping variable into Factor"))?;
                Analysis::Anova {
                    variables: v,
                    group,
                    tukey: self.tukey,
                }
            }
            Kind::KruskalWallis => {
                let v = vars(Role::TestVariables);
                need(&v, tk("Move at least one variable into Test Variable(s)"))?;
                let group = self
                    .one(Role::Grouping)
                    .ok_or(tk("Move the grouping variable into Grouping Variable"))?;
                Analysis::KruskalWallis {
                    variables: v,
                    group,
                }
            }
            Kind::PairedT | Kind::Wilcoxon => {
                if self.pairs.is_empty() {
                    return Err(tk(
                        "Pick two variables (before and after), then move them into Paired Variables",
                    ));
                }
                if self.kind == Kind::PairedT {
                    Analysis::PairedT {
                        pairs: self.pairs.clone(),
                    }
                } else {
                    Analysis::Wilcoxon {
                        pairs: self.pairs.clone(),
                    }
                }
            }
            Kind::Crosstab => {
                let row = self
                    .one(Role::Row)
                    .ok_or(tk("Move a variable into Row and one into Column"))?;
                let column = self
                    .one(Role::Column)
                    .ok_or(tk("Move a variable into Row and one into Column"))?;
                Analysis::Crosstab { row, column }
            }
            Kind::Logistic => {
                let dependent = self.one(Role::Dependent).ok_or(tk(
                    "Move the dependent variable (a yes/no outcome) into Dependent",
                ))?;
                let independents = vars(Role::Covariates);
                need(
                    &independents,
                    tk("Move at least one predictor into Covariates"),
                )?;
                let cut = match self.cut.trim() {
                    "" => None,
                    c => Some(
                        card::parse_number(c)
                            .filter(|c| *c > 0.0 && *c < 1.0)
                            .ok_or(tk("The cut value is a number between 0 and 1, such as 0.5"))?,
                    ),
                };
                Analysis::Logistic {
                    dependent,
                    independents,
                    cut,
                }
            }
            Kind::Factor => {
                let v = vars(Role::Variables);
                if v.len() < 3 {
                    return Err(tk("Move at least three variables into Variables"));
                }
                let factors = match self.factors.trim() {
                    "" => None,
                    n => Some(
                        n.parse::<usize>()
                            .ok()
                            .filter(|n| *n >= 1 && *n <= v.len())
                            .ok_or(tk(
                                "The number of factors is a whole number up to the number of variables (or blank: eigenvalues over 1)",
                            ))?,
                    ),
                };
                let suppress = match self.suppress.trim() {
                    "" => None,
                    x => Some(
                        card::parse_number(x)
                            .filter(|x| (0.0..1.0).contains(x))
                            .ok_or(tk(
                                "Hide loadings below a number between 0 and 1, such as 0.3",
                            ))?,
                    ),
                };
                Analysis::Factor {
                    variables: v,
                    extraction: if self.paf {
                        Extraction::Paf
                    } else {
                        Extraction::Pc
                    },
                    rotation: self.rotation,
                    factors,
                    iterations: None,
                    convergence: None,
                    kappa: None,
                    delta: None,
                    suppress,
                    sort: self.sort,
                }
            }
            Kind::FactorialAnova => {
                let dependent = self
                    .one(Role::Dependent)
                    .ok_or(tk("Move the dependent variable into Dependent"))?;
                let factors = vars(Role::FixedFactors);
                if !(2..=3).contains(&factors.len()) {
                    return Err(tk(
                        "Move two (or three) grouping variables into Fixed Factor(s)",
                    ));
                }
                Analysis::FactorialAnova {
                    dependent,
                    factors,
                    tukey: self.tukey,
                }
            }
            Kind::RepeatedAnova => {
                let levels = vars(Role::WithinLevels);
                if levels.len() < 2 {
                    return Err(tk(
                        "Move the measurements (two or more columns, in order) into Within-Subjects Variables",
                    ));
                }
                Analysis::RepeatedAnova {
                    levels,
                    factor: self.name.trim().to_owned(),
                }
            }
            Kind::Mediation | Kind::Moderation => {
                let x = self
                    .one(Role::X)
                    .ok_or(tk("Move the independent variable into X"))?;
                let y = self
                    .one(Role::Outcome)
                    .ok_or(tk("Move the outcome variable into Y"))?;
                let covariates = vars(Role::Controls);
                if self.kind == Kind::Mediation {
                    let mediators = vars(Role::Mediators);
                    need(
                        &mediators,
                        tk("Move at least one mediator into Mediator(s) M"),
                    )?;
                    let bootstrap = match self.boot.trim() {
                        "" => 5000,
                        b => b
                            .replace(['.', ','], "")
                            .parse::<usize>()
                            .ok()
                            .filter(|b| (100..=50_000).contains(b))
                            .ok_or(tk(
                                "Bootstrap samples are a whole number from 100 to 50000, such as 5000",
                            ))?,
                    };
                    Analysis::Mediation {
                        x,
                        mediators,
                        y,
                        covariates,
                        bootstrap,
                        seed: 20_261_201,
                    }
                } else {
                    let w = self
                        .one(Role::Moderator)
                        .ok_or(tk("Move the moderator into Moderator W"))?;
                    Analysis::Moderation {
                        x,
                        w,
                        y,
                        covariates,
                        center: self.center,
                    }
                }
            }
        })
    }
}

// ------------------------------------------------------------- the card

/// A variable dragged between the lists.
#[derive(Clone)]
pub(crate) struct VarDrag {
    names: Vec<String>,
}

struct VarChip {
    label: SharedString,
}

impl Render for VarChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        div()
            .px(SPACE_4)
            .py(SPACE_2)
            .rounded(RADIUS_SM)
            .bg(t.elevated)
            .border_1()
            .border_color(t.accent)
            .shadow_md()
            .text_size(FONT_SMALL)
            .text_color(t.fg)
            .child(self.label.clone())
    }
}

/// The open analysis dialog.
pub(crate) struct AnalysisDialog {
    pub(crate) state: DialogState,
    pub(crate) data: Loaded,
    alpha: Entity<InputState>,
    missing: Entity<InputState>,
    test_value: Entity<InputState>,
    group1: Entity<InputState>,
    group2: Entity<InputState>,
    cut: Entity<InputState>,
    factors: Entity<InputState>,
    suppress: Entity<InputState>,
    name: Entity<InputState>,
    boot: Entity<InputState>,
    pub(crate) error: Option<&'static str>,
}

impl AnalysisDialog {
    pub(crate) fn new(
        mut state: DialogState,
        data: Loaded,
        window: &mut Window,
        cx: &mut Context<SheetsView>,
    ) -> Self {
        let input = |value: &str,
                     placeholder: &'static str,
                     window: &mut Window,
                     cx: &mut Context<SheetsView>| {
            let value = value.to_owned();
            cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(placeholder);
                s.set_value(value, window, cx);
                s
            })
        };
        // The level as the workbook's locale writes it (0,05).
        if super::fmt::Fmt::ui().comma {
            for (field, dot, comma) in [
                (&mut state.alpha, "0.05", "0,05"),
                (&mut state.suppress, "0.3", "0,3"),
                (&mut state.cut, "0.5", "0,5"),
            ] {
                if *field == dot {
                    *field = comma.into();
                }
            }
        }
        let alpha = input(&state.alpha, "0.05", window, cx);
        let missing = input(&state.missing, t("e.g. 9; -99"), window, cx);
        let test_value = input(&state.test_value, "3", window, cx);
        let group1 = input(&state.group1, t("Group 1"), window, cx);
        let group2 = input(&state.group2, t("Group 2"), window, cx);
        let cut = input(&state.cut, "0.5", window, cx);
        let factors = input(&state.factors, t("eigenvalue > 1"), window, cx);
        let suppress = input(&state.suppress, "0.3", window, cx);
        let name = input(&state.name, t("e.g. time"), window, cx);
        let boot = input(&state.boot, "5000", window, cx);
        Self {
            state,
            data,
            alpha,
            missing,
            test_value,
            group1,
            group2,
            cut,
            factors,
            suppress,
            name,
            boot,
            error: None,
        }
    }

    /// Copy the typed options into the state.
    pub(crate) fn read_inputs(&mut self, cx: &App) {
        self.state.alpha = self.alpha.read(cx).value().to_string();
        self.state.missing = self.missing.read(cx).value().to_string();
        self.state.test_value = self.test_value.read(cx).value().to_string();
        self.state.group1 = self.group1.read(cx).value().to_string();
        self.state.group2 = self.group2.read(cx).value().to_string();
        self.state.cut = self.cut.read(cx).value().to_string();
        self.state.factors = self.factors.read(cx).value().to_string();
        self.state.suppress = self.suppress.read(cx).value().to_string();
        self.state.name = self.name.read(cx).value().to_string();
        self.state.boot = self.boot.read(cx).value().to_string();
    }

    /// Fill Group 1 and Group 2 from the grouping column when they're
    /// blank or not its values.
    pub(crate) fn fill_groups(&mut self, window: &mut Window, cx: &mut Context<SheetsView>) {
        if !self.state.wants_groups() {
            return;
        }
        self.read_inputs(cx);
        let Some((a, b)) = self.state.default_groups() else {
            return;
        };
        let g = self
            .state
            .targets
            .iter()
            .find(|t| t.role == Role::Grouping)
            .and_then(|t| t.items.first().cloned());
        let values: Vec<String> = g
            .and_then(|g| self.state.columns.iter().find(|c| c.name == g))
            .map(|c| c.values.clone())
            .unwrap_or_default();
        let known = |v: &str| values.iter().any(|x| x == v.trim());
        if known(&self.state.group1) && known(&self.state.group2) {
            return;
        }
        self.state.group1 = a.clone();
        self.state.group2 = b.clone();
        self.group1.update(cx, |s, cx| s.set_value(a, window, cx));
        self.group2.update(cx, |s, cx| s.set_value(b, window, cx));
    }

    /// Reset: empty boxes and default options.
    pub(crate) fn reset(&mut self, window: &mut Window, cx: &mut Context<SheetsView>) {
        let fresh = DialogState::new(self.state.kind, self.state.columns.clone(), None);
        for (input, value) in [
            (&self.alpha, fresh.alpha.clone()),
            (&self.missing, fresh.missing.clone()),
            (&self.test_value, fresh.test_value.clone()),
            (&self.group1, String::new()),
            (&self.group2, String::new()),
            (&self.cut, fresh.cut.clone()),
            (&self.factors, fresh.factors.clone()),
            (&self.suppress, fresh.suppress.clone()),
            (&self.name, fresh.name.clone()),
            (&self.boot, fresh.boot.clone()),
        ] {
            input.update(cx, |s, cx| s.set_value(value, window, cx));
        }
        self.state = fresh;
        self.error = None;
    }
}

type Edit = fn(&mut DialogState);

impl SheetsView {
    fn stats_dialog_edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut DialogState)) {
        if let Some(d) = self.stats.dialog.as_mut() {
            f(&mut d.state);
            d.error = None;
            cx.notify();
        }
    }

    /// After a box changed: fill the group values.
    fn stats_dialog_moved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.stats.dialog.as_mut() {
            d.fill_groups(window, cx);
        }
        cx.notify();
    }

    fn render_target(&self, k: usize, height: Pixels, cx: &mut Context<Self>) -> Div {
        let t_ = tokens(cx);
        let view = cx.entity().downgrade();
        let Some(d) = self.stats.dialog.as_ref() else {
            return div();
        };
        let target = &d.state.targets[k];
        let role = target.role;
        let single = role.single();
        let (to, back) = (view.clone(), view.clone());
        let arrows = v_flex()
            .gap(SPACE_2)
            .pt(SPACE_6)
            .child(
                Button::new(("stats-move-in", k))
                    .xsmall()
                    .outline()
                    .icon(Lucide::ArrowRight)
                    .tooltip(tf("Move into {}", &[&t_dyn(role.label())]))
                    .on_click(move |_, w, cx| {
                        let _ = to.update(cx, |this, cx| {
                            this.stats_dialog_edit(cx, |s| s.move_into(k));
                            this.stats_dialog_moved(w, cx);
                        });
                    }),
            )
            .child(
                Button::new(("stats-move-out", k))
                    .xsmall()
                    .outline()
                    .icon(Lucide::ArrowLeft)
                    .tooltip(t("Move back"))
                    .on_click(move |_, _, cx| {
                        let _ = back.update(cx, |this, cx| {
                            this.stats_dialog_edit(cx, |s| s.remove_from(k));
                        });
                    }),
            );
        let accent = t_.accent;
        let items: Vec<(usize, String, bool)> = if role == Role::Pairs {
            d.state
                .pairs
                .iter()
                .enumerate()
                .map(|(i, [a, b])| (i, format!("{a}  ↔  {b}"), d.state.pair_selected == Some(i)))
                .collect()
        } else {
            target
                .items
                .iter()
                .enumerate()
                .map(|(i, n)| (i, n.clone(), target.selected == Some(i)))
                .collect()
        };
        let mut list = v_flex()
            .id(("stats-target", k))
            .h(height)
            .overflow_y_scroll()
            .p(SPACE_1)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(t_.border)
            .bg(t_.bg)
            .drag_over::<VarDrag>(move |s, _, _, _| s.border_2().border_color(accent))
            .on_drop(cx.listener(move |this, drag: &VarDrag, w, cx| {
                let names = drag.names.clone();
                this.stats_dialog_edit(cx, |s| s.put(k, &names));
                this.stats_dialog_moved(w, cx);
            }));
        for (i, label, on) in items {
            let v = view.clone();
            let name = label.clone();
            let pair = role == Role::Pairs;
            list = list.child(
                div()
                    .id(("stats-target-item", k * 1000 + i))
                    .px(SPACE_2)
                    .py(px(2.))
                    .rounded(RADIUS_SM)
                    .text_size(FONT_SMALL)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .cursor_pointer()
                    .when(on, |d| d.bg(t_.selected))
                    .hover(|d| d.bg(t_.hover))
                    .child(label)
                    .when(!pair, |d| {
                        let chip = name.clone();
                        d.on_drag(
                            VarDrag {
                                names: vec![name.clone()],
                            },
                            move |_, _, _, cx| {
                                let label = SharedString::from(chip.clone());
                                cx.new(|_| VarChip { label })
                            },
                        )
                    })
                    .on_click(move |e, _, cx| {
                        let twice = e.click_count() >= 2;
                        let _ = v.update(cx, |this, cx| {
                            this.stats_dialog_edit(cx, |s| {
                                if pair {
                                    s.pair_selected = Some(i);
                                    if twice {
                                        s.remove_from(k);
                                    }
                                } else if twice {
                                    s.targets[k].selected = Some(i);
                                    s.remove_from(k);
                                } else {
                                    s.targets[k].selected = Some(i);
                                }
                            });
                        });
                    }),
            );
        }
        let label = if single {
            t_dyn(role.label()).to_owned()
        } else {
            format!("{}:", t_dyn(role.label()))
        };
        h_flex().items_start().gap(SPACE_3).child(arrows).child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(SPACE_1)
                .child(
                    div()
                        .text_size(FONT_SMALL)
                        .text_color(t_.fg_muted)
                        .child(label),
                )
                .child(list),
        )
    }

    fn render_stats_options(&self, cx: &mut Context<Self>) -> Div {
        let t_ = tokens(cx);
        let view = cx.entity().downgrade();
        let Some(d) = self.stats.dialog.as_ref() else {
            return div();
        };
        let s = &d.state;
        let check = |id: &'static str, label: &'static str, on: bool, f: Edit| {
            let v = view.clone();
            Checkbox::new(id)
                .label(t_dyn(label).to_owned())
                .checked(on)
                .on_click(move |_, _, cx| {
                    let _ = v.update(cx, |this, cx| this.stats_dialog_edit(cx, f));
                })
        };
        let mut col = v_flex().gap(SPACE_3);
        match s.kind {
            Kind::Validity => {
                col = col.child(card::row(
                    t("Item validity by"),
                    card::choices(
                        "stats-criterion",
                        &[
                            (false, t("Pearson r with the total")),
                            (true, t("Corrected item-total r")),
                        ],
                        s.corrected,
                        &view,
                        |this, v| {
                            if let Some(d) = this.stats.dialog.as_mut() {
                                d.state.corrected = v;
                            }
                        },
                    ),
                    cx,
                ));
            }
            Kind::Correlation => {
                col = col
                    .child(card::row(
                        t("Coefficient"),
                        card::choices(
                            "stats-method",
                            &[(false, "Pearson"), (true, "Spearman")],
                            s.spearman,
                            &view,
                            |this, v| {
                                if let Some(d) = this.stats.dialog.as_mut() {
                                    d.state.spearman = v;
                                }
                            },
                        ),
                        cx,
                    ))
                    .child(card::row(
                        t("Missing values"),
                        card::choices(
                            "stats-listwise",
                            &[
                                (false, t("Exclude cases pairwise")),
                                (true, t("Exclude cases listwise")),
                            ],
                            s.listwise,
                            &view,
                            |this, v| {
                                if let Some(d) = this.stats.dialog.as_mut() {
                                    d.state.listwise = v;
                                }
                            },
                        ),
                        cx,
                    ));
            }
            Kind::Regression => {
                col = col.child(card::row(
                    t("Assumption tests"),
                    h_flex()
                        .gap(SPACE_5)
                        .flex_wrap()
                        .child(check(
                            "stats-normality",
                            tk("Normality of residuals"),
                            s.show.normality,
                            |s| s.show.normality = !s.show.normality,
                        ))
                        .child(check(
                            "stats-vif",
                            tk("Multicollinearity (VIF)"),
                            s.show.vif,
                            |s| s.show.vif = !s.show.vif,
                        ))
                        .child(check(
                            "stats-glejser",
                            tk("Heteroscedasticity (Glejser)"),
                            s.show.glejser,
                            |s| s.show.glejser = !s.show.glejser,
                        ))
                        .child(check(
                            "stats-dw",
                            "Durbin-Watson",
                            s.show.durbin_watson,
                            |s| s.show.durbin_watson = !s.show.durbin_watson,
                        )),
                    cx,
                ));
            }
            Kind::ClassicalAssumptions => {
                col = col.child(card::note(
                    t("Runs the regression for its classical assumption tests: normality of residuals (Kolmogorov-Smirnov), multicollinearity (Tolerance and VIF), heteroscedasticity (Glejser) and autocorrelation (Durbin-Watson)."),
                    false,
                    cx,
                ));
            }
            Kind::OneSampleT => {
                col = col.child(card::row(
                    t("Test value"),
                    div().w(px(120.)).child(Input::new(&d.test_value).small()),
                    cx,
                ));
            }
            Kind::IndependentT | Kind::MannWhitney => {
                col = col.child(card::row(
                    t("Define groups"),
                    h_flex()
                        .gap(SPACE_3)
                        .child(div().w(px(150.)).child(Input::new(&d.group1).small()))
                        .child(div().w(px(150.)).child(Input::new(&d.group2).small())),
                    cx,
                ));
            }
            Kind::Anova | Kind::FactorialAnova => {
                col = col.child(check(
                    "stats-tukey",
                    tk("Post hoc: Tukey HSD"),
                    s.tukey,
                    |s| s.tukey = !s.tukey,
                ));
            }
            Kind::Logistic => {
                col = col.child(card::row(
                    t("Classification cutoff"),
                    div().w(px(90.)).child(Input::new(&d.cut).small()),
                    cx,
                ));
            }
            Kind::Factor => {
                col = col
                    .child(card::row(
                        t("Extraction"),
                        card::choices(
                            "stats-extraction",
                            &[
                                (false, t("Principal components")),
                                (true, t("Principal axis factoring")),
                            ],
                            s.paf,
                            &view,
                            |this, v| {
                                if let Some(d) = this.stats.dialog.as_mut() {
                                    d.state.paf = v;
                                }
                            },
                        ),
                        cx,
                    ))
                    .child(card::row(
                        t("Rotation"),
                        card::choices(
                            "stats-rotation",
                            &[
                                (Rotation::None, t("None")),
                                (Rotation::Varimax, "Varimax"),
                                (Rotation::Promax, "Promax"),
                                (Rotation::Oblimin, "Direct Oblimin"),
                            ],
                            s.rotation,
                            &view,
                            |this, v| {
                                if let Some(d) = this.stats.dialog.as_mut() {
                                    d.state.rotation = v;
                                }
                            },
                        ),
                        cx,
                    ))
                    .child(card::row(
                        t("Number of factors"),
                        h_flex()
                            .gap(SPACE_5)
                            .child(div().w(px(130.)).child(Input::new(&d.factors).small()))
                            .child(
                                div()
                                    .text_size(FONT_SMALL)
                                    .text_color(t_.fg_muted)
                                    .child(t("Hide loadings below")),
                            )
                            .child(div().w(px(70.)).child(Input::new(&d.suppress).small()))
                            .child(check("stats-sort", tk("Sorted by size"), s.sort, |s| {
                                s.sort = !s.sort
                            })),
                        cx,
                    ));
            }
            Kind::RepeatedAnova => {
                col = col.child(card::row(
                    t("Within-subjects factor name"),
                    div().w(px(160.)).child(Input::new(&d.name).small()),
                    cx,
                ));
            }
            Kind::Mediation => {
                col = col.child(card::row(
                    t("Bootstrap samples"),
                    div().w(px(110.)).child(Input::new(&d.boot).small()),
                    cx,
                ));
            }
            Kind::Moderation => {
                col = col.child(check(
                    "stats-center",
                    tk("Mean-centre X and W before the product"),
                    s.center,
                    |s| s.center = !s.center,
                ));
            }
            _ => {}
        }
        col.child(card::row(
            t("Significance level"),
            h_flex()
                .gap(SPACE_5)
                .child(div().w(px(90.)).child(Input::new(&d.alpha).small()))
                .child(
                    div()
                        .text_size(FONT_SMALL)
                        .text_color(t_.fg_muted)
                        .child(t("Missing value codes")),
                )
                .child(div().w(px(130.)).child(Input::new(&d.missing).small())),
            cx,
        ))
    }

    pub(crate) fn render_stats_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.stats.dialog.as_ref()?;
        let view = cx.entity().downgrade();
        let t_ = tokens(cx);
        let s = &d.state;
        // The source list.
        let mut list = v_flex()
            .id("stats-source")
            .h(px(268.))
            .overflow_y_scroll()
            .p(SPACE_1)
            .rounded(RADIUS_SM)
            .border_1()
            .border_color(t_.border)
            .bg(t_.bg)
            .drag_over::<VarDrag>({
                let accent = t_.accent;
                move |st, _, _, _| st.border_2().border_color(accent)
            })
            .on_drop(cx.listener(|this, drag: &VarDrag, _, cx| {
                let names = drag.names.clone();
                this.stats_dialog_edit(cx, |s| {
                    for n in &names {
                        s.take_back(n);
                    }
                });
            }));
        for i in s.available() {
            let c = &s.columns[i];
            let on = s.picked.contains(&i);
            let v = view.clone();
            let names: Vec<String> = if on {
                s.picked
                    .iter()
                    .filter_map(|&k| s.columns.get(k).map(|c| c.name.clone()))
                    .collect()
            } else {
                vec![c.name.clone()]
            };
            let chip = if names.len() > 1 {
                tf("{} variables", &[&names.len()])
            } else {
                c.name.clone()
            };
            list = list.child(
                h_flex()
                    .id(("stats-col", i))
                    .gap(SPACE_2)
                    .px(SPACE_2)
                    .py(px(2.))
                    .rounded(RADIUS_SM)
                    .text_size(FONT_SMALL)
                    .cursor_pointer()
                    .when(on, |d| d.bg(t_.selected))
                    .hover(|d| d.bg(t_.hover))
                    .child(
                        div()
                            .flex_none()
                            .w(px(26.))
                            .text_size(FONT_CAPTION)
                            .text_color(t_.fg_dim)
                            .child(if c.text { "abc" } else { "123" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(c.name.clone()),
                    )
                    .on_drag(VarDrag { names }, move |_, _, _, cx| {
                        let label = SharedString::from(chip.clone());
                        cx.new(|_| VarChip { label })
                    })
                    .on_click(move |e, w, cx| {
                        let twice = e.click_count() >= 2;
                        let _ = v.update(cx, |this, cx| {
                            if twice {
                                this.stats_dialog_edit(cx, |s| s.auto_move(i));
                                this.stats_dialog_moved(w, cx);
                            } else {
                                this.stats_dialog_edit(cx, |s| s.toggle_pick(i));
                            }
                        });
                    }),
            );
        }
        let singles = s.targets.iter().filter(|t| t.role.single()).count();
        let lists = s.targets.len() - singles;
        let list_h = match (lists, singles) {
            (0, _) => px(30.),
            (1, 0) => px(244.),
            (1, _) => px(176.),
            _ => px(100.),
        };
        let mut targets = v_flex().flex_1().min_w_0().gap(SPACE_3);
        for (k, target) in s.targets.iter().enumerate() {
            let h = if target.role.single() {
                px(30.)
            } else {
                list_h
            };
            targets = targets.child(self.render_target(k, h, cx));
        }
        let title = t_dyn(s.kind.label()).to_owned();
        let source = tf(
            "Data: {} · {} cases",
            &[&d.data.source(), &d.data.table.rows()],
        );
        let reset_view = view.clone();
        let card_el = card::card("stats-dialog", title, px(760.), cx)
            .key_context("KantorStatsDialog")
            .on_action(cx.listener(|this, _: &input::Escape, w, cx| this.close_stats_dialog(w, cx)))
            .child(card::note(source, false, cx))
            .children(s.takes_constructs().then(|| {
                let shown = s.construct_shown();
                let mut row =
                    h_flex()
                        .gap(SPACE_2)
                        .flex_wrap()
                        .child(card::note(t("Construct:"), false, cx));
                for (k, (name, items)) in s.constructs.iter().enumerate() {
                    let v = view.clone();
                    row = row.child(
                        Button::new(("stats-construct", k))
                            .xsmall()
                            .label(format!("{name} ({})", items.len()))
                            .when_else(shown == Some(k), |b| b.primary(), |b| b.outline())
                            .on_click(move |_, _, cx| {
                                let _ = v.update(cx, |this, cx| {
                                    this.stats_dialog_edit(cx, |s| s.use_construct(k));
                                });
                            }),
                    );
                }
                row
            }))
            .child(
                h_flex()
                    .items_start()
                    .gap(SPACE_5)
                    .child(
                        v_flex()
                            .w(px(250.))
                            .flex_none()
                            .gap(SPACE_1)
                            .child(card::note(t("Variables in the data:"), false, cx))
                            .child(list),
                    )
                    .child(targets),
            )
            .child(self.render_stats_options(cx))
            .children(d.error.map(|e| card::note(t_dyn(e).to_owned(), true, cx)))
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        Button::new("stats-dialog-reset")
                            .small()
                            .ghost()
                            .label(t("Reset"))
                            .on_click(move |_, w, cx| {
                                let _ = reset_view.update(cx, |this, cx| {
                                    if let Some(d) = this.stats.dialog.as_mut() {
                                        d.reset(w, cx);
                                    }
                                    cx.notify();
                                });
                            }),
                    )
                    .child(card::buttons(
                        "stats-dialog-buttons",
                        t("OK"),
                        true,
                        &view,
                        Self::stats_dialog_ok,
                        Self::close_stats_dialog,
                    )),
            );
        Some(card::place(card_el, self, cx).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::super::data::columns;
    use super::super::log::sample;
    use super::*;

    fn dialog(kind: Kind) -> DialogState {
        DialogState::new(kind, columns(&sample()), None)
    }

    fn idx(s: &DialogState, name: &str) -> usize {
        s.columns.iter().position(|c| c.name == name).unwrap()
    }

    #[std::prelude::v1::test]
    fn regression_from_moves() {
        let mut s = dialog(Kind::Regression);
        assert_eq!(
            s.to_analysis().unwrap_err(),
            "Move the dependent variable (Y) into Dependent"
        );
        // A double click fills Dependent first, then Independent(s).
        s.auto_move(idx(&s, "Y"));
        s.toggle_pick(idx(&s, "X1"));
        s.toggle_pick(idx(&s, "X2"));
        s.move_into(1);
        assert_eq!(s.available(), vec![idx(&s, "gender")]);
        s.show.glejser = false;
        let a = s.to_analysis().unwrap();
        assert_eq!(
            a,
            Analysis::Regression {
                dependent: "Y".into(),
                independents: vec!["X1".into(), "X2".into()],
                residual_normality: true,
                glejser: false,
                breusch_pagan: false,
                residuals: false,
            }
        );
        // Moving Y into Independent(s) takes it out of Dependent.
        s.put(1, &["Y".into()]);
        assert!(s.targets[0].items.is_empty());
        // Classical assumptions always run every test.
        let mut c = dialog(Kind::ClassicalAssumptions);
        c.show.glejser = false;
        c.put(0, &["Y".into()]);
        c.put(1, &["X1".into()]);
        assert!(matches!(
            c.to_analysis().unwrap(),
            Analysis::Regression { glejser: true, .. }
        ));
    }

    #[std::prelude::v1::test]
    fn round_two_dialogs() {
        // Mediation: a double click fills X, then the mediators.
        let mut m = dialog(Kind::Mediation);
        m.auto_move(idx(&m, "X1"));
        m.auto_move(idx(&m, "X2"));
        assert_eq!(
            m.to_analysis().unwrap_err(),
            "Move the outcome variable into Y"
        );
        m.put(2, &["Y".into()]);
        m.boot = "1.000".into();
        let a = m.to_analysis().unwrap();
        assert!(matches!(
            a,
            Analysis::Mediation { ref mediators, bootstrap: 1000, .. } if mediators == &["X2"]
        ));
        // Factor analysis keeps its options across dialogs.
        let mut f = dialog(Kind::Factor);
        f.put(0, &["X1".into(), "X2".into(), "Y".into()]);
        f.paf = true;
        f.rotation = Rotation::Oblimin;
        f.factors = "2".into();
        f.suppress = "0,4".into();
        let a = f.to_analysis().unwrap();
        assert!(matches!(
            a,
            Analysis::Factor {
                extraction: Extraction::Paf,
                rotation: Rotation::Oblimin,
                factors: Some(2),
                suppress: Some(x),
                ..
            } if (x - 0.4).abs() < 1e-12
        ));
        let again = DialogState::new(Kind::Factor, columns(&sample()), Some(&f.memory()));
        assert_eq!(again.rotation, Rotation::Oblimin);
        assert!(again.paf);
        f.factors = "9".into();
        assert!(f.to_analysis().is_err());
        // Two-way ANOVA needs two factors; logistic a cut between 0 and 1.
        let mut t = dialog(Kind::FactorialAnova);
        t.put(0, &["Y".into()]);
        t.put(1, &["gender".into()]);
        assert!(t.to_analysis().is_err());
        t.put(1, &["X1".into()]);
        assert!(t.to_analysis().is_ok());
        let mut l = dialog(Kind::Logistic);
        l.put(0, &["gender".into()]);
        l.put(1, &["X1".into()]);
        l.cut = "1.5".into();
        assert!(l.to_analysis().is_err());
        l.cut = "0.4".into();
        assert!(matches!(
            l.to_analysis().unwrap(),
            Analysis::Logistic { cut: Some(_), .. }
        ));
    }

    #[std::prelude::v1::test]
    fn two_group_tests_and_memory() {
        let mut s = dialog(Kind::IndependentT);
        s.put(0, &["Y".into()]);
        s.put(1, &["gender".into()]);
        assert_eq!(
            s.default_groups(),
            Some(("Laki-laki".into(), "Perempuan".into()))
        );
        s.group1 = "Laki-laki".into();
        s.group2 = "Laki-laki".into();
        assert!(s.to_analysis().is_err());
        s.group2 = "Perempuan".into();
        s.alpha = "0,01".into();
        s.missing = "9; -99".into();
        assert_eq!(s.alpha_value(), Ok(Some(0.01)));
        assert_eq!(s.missing_values(), Ok(vec![9.0, -99.0]));
        let a = s.to_analysis().unwrap();
        assert!(
            matches!(a, Analysis::IndependentT { ref groups, .. } if groups.as_ref().is_some_and(|g| g.len() == 2))
        );
        // The choices come back, without columns that are gone.
        let mem = s.memory();
        let mut fewer = columns(&sample());
        fewer.retain(|c| c.name != "gender");
        let again = DialogState::new(Kind::IndependentT, fewer, Some(&mem));
        assert_eq!(again.targets[0].items, ["Y"]);
        assert!(again.targets[1].items.is_empty());
        assert_eq!(again.alpha, "0,01");
        assert_eq!(again.group2, "Perempuan");
    }

    #[std::prelude::v1::test]
    fn pairs_and_other_dialogs() {
        let mut s = dialog(Kind::PairedT);
        s.auto_move(idx(&s, "X1"));
        assert!(s.pairs.is_empty());
        s.auto_move(idx(&s, "X2"));
        assert_eq!(s.pairs, vec![["X1".to_owned(), "X2".to_owned()]]);
        assert!(matches!(s.to_analysis().unwrap(), Analysis::PairedT { .. }));
        s.pair_selected = Some(0);
        s.remove_from(0);
        assert!(s.to_analysis().is_err());

        let mut c = dialog(Kind::Crosstab);
        c.auto_move(idx(&c, "gender"));
        c.auto_move(idx(&c, "X1"));
        assert_eq!(
            c.to_analysis().unwrap(),
            Analysis::Crosstab {
                row: "gender".into(),
                column: "X1".into()
            }
        );
        let mut v = dialog(Kind::Validity);
        v.put(0, &["X1".into()]);
        assert!(v.to_analysis().is_err());
        v.put(0, &["X2".into(), "Y".into()]);
        v.corrected = true;
        assert!(matches!(
            v.to_analysis().unwrap(),
            Analysis::Validity {
                criterion: Criterion::Corrected,
                ..
            }
        ));
        let mut o = dialog(Kind::OneSampleT);
        o.put(0, &["Y".into()]);
        o.test_value = "3,5".into();
        assert!(
            matches!(o.to_analysis().unwrap(), Analysis::OneSampleT { test_value, .. } if test_value == 3.5)
        );
        for k in Kind::ALL {
            let d = dialog(k);
            assert!(d.to_analysis().is_err(), "{k:?}");
            assert!(!roles(k).is_empty());
        }
        let mut m = dialog(Kind::Descriptives);
        m.missing = "abc".into();
        assert!(m.missing_values().is_err());
        m.missing = "9,5".into();
        assert_eq!(m.missing_values(), Ok(vec![9.5]));
        m.missing = "9, 99".into();
        assert_eq!(m.missing_values(), Ok(vec![9.0, 99.0]));
    }
}
