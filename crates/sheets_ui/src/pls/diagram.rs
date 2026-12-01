//! The path diagram as data (no GPUI, tested without a window): the model
//! (`kantor_pls::Model`, with its `layout`), the editing operations with
//! undo and redo, the auto-layout, and the geometry the canvas draws and
//! hit-tests (ellipses for constructs, boxes for indicators, arrows).
//!
//! Coordinates are diagram points, y down; the canvas adds its scroll
//! offset.

use std::collections::{BTreeMap, HashSet};

use kantor_pls::{
    Bootstrap, Construct, Covariance, Estimator, HigherOrder, InteractionMethod, Layout,
    Measurement, Model, Options, Path, SemOptions,
};

/// Where a construct's indicators are drawn (saved in the model's
/// `layout.sides` when the user chose it).
pub use kantor_pls::IndicatorSide as Side;

/// Half the width and height of a construct's ellipse.
pub const RX: f64 = 60.0;
pub const RY: f64 = 30.0;
/// An indicator's box.
pub const IND_W: f64 = 72.0;
pub const IND_H: f64 = 22.0;
/// Space between two indicator boxes.
pub const IND_GAP: f64 = 8.0;
/// From the ellipse's edge to the near side of its indicators.
pub const IND_DIST: f64 = 80.0;
/// Auto-layout's column and row steps.
const COL_STEP: f64 = 320.0;
/// Where new constructs go, column to column.
const FREE_STEP: f64 = 480.0;
const ROW_STEP: f64 = 240.0;
const FIRST_X: f64 = 280.0;
const FIRST_Y: f64 = 190.0;
/// Undo steps kept.
const MAX_UNDO: usize = 200;
/// From this many indicators on, the indicators left or right of a
/// construct are staggered in two columns so they don't make one tall
/// column (above and below, a row is wide but stays readable: two rows
/// would crowd the loadings where the links meet the ellipse).
pub const STAGGER_FROM: usize = 8;
/// Staggered: the step from one indicator to the next, the distance
/// between the two columns (room for the outer column's loadings between
/// them), and the extra room before the inner column for its loadings.
const STAGGER_STEP: f64 = 18.0;
const STAGGER_OUT: f64 = IND_W + 56.0;
const STAGGER_ROOM: f64 = 30.0;
/// CB-SEM: the radius of an error (e1…) or disturbance (d1…) circle, and
/// the gap between an error circle and its indicator's box.
pub const ER: f64 = 11.0;
const E_GAP: f64 = 16.0;

/// A rectangle (top-left corner, size).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn contains(&self, p: (f64, f64)) -> bool {
        p.0 >= self.x && p.0 <= self.x + self.w && p.1 >= self.y && p.1 <= self.y + self.h
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Whether the two rectangles come closer than `gap`.
    pub fn overlaps(&self, o: &Rect, gap: f64) -> bool {
        self.x < o.x + o.w + gap
            && o.x < self.x + self.w + gap
            && self.y < o.y + o.h + gap
            && o.y < self.y + self.h + gap
    }

    /// The smallest rectangle holding both.
    pub fn union(&self, o: &Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect {
            x,
            y,
            w: (self.x + self.w).max(o.x + o.w) - x,
            h: (self.y + self.h).max(o.y + o.h) - y,
        }
    }

    /// Where the line from the centre toward `toward` leaves the rectangle.
    pub fn edge_point(&self, toward: (f64, f64)) -> (f64, f64) {
        let (cx, cy) = self.center();
        let (dx, dy) = (toward.0 - cx, toward.1 - cy);
        let sx = if dx.abs() > 1e-9 {
            self.w / 2.0 / dx.abs()
        } else {
            f64::INFINITY
        };
        let sy = if dy.abs() > 1e-9 {
            self.h / 2.0 / dy.abs()
        } else {
            f64::INFINITY
        };
        let k = sx.min(sy);
        if !k.is_finite() {
            return (cx, cy);
        }
        (cx + dx * k, cy + dy * k)
    }
}

/// What is under a point of the canvas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    Construct(String),
    Indicator(String),
    Path(String, String),
    /// A CB-SEM two-headed arrow between two constructs or two
    /// indicators' errors.
    Covariance(String, String),
    /// A CB-SEM cross-loading: (construct, indicator) where the
    /// indicator's box belongs to another construct.
    CrossLoading(String, String),
}

/// A CB-SEM two-headed arrow as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct CovCurve {
    pub a: String,
    pub b: String,
    /// In the model's `covariances` (else implied: exogenous constructs
    /// covary).
    pub explicit: bool,
    /// The curve as a polyline, from `a`'s edge to `b`'s.
    pub points: Vec<(f64, f64)>,
}

impl CovCurve {
    pub fn joins(&self, x: &str, y: &str) -> bool {
        (self.a == x && self.b == y) || (self.a == y && self.b == x)
    }

    /// The middle of the curve (for its label).
    pub fn middle(&self) -> (f64, f64) {
        self.points[self.points.len() / 2]
    }
}

/// Why an edit was refused (the UI words them).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    EmptyName,
    NameTaken(String),
    NoConstruct(String),
    NoIndicators,
    SelfPath,
    PathExists,
    /// The path would close a cycle (PLS models are recursive).
    Cycle,
    /// A covariance needs two indicators or two constructs (exogenous
    /// with exogenous, endogenous with endogenous).
    BadCovariance,
    CovarianceExists,
}

/// The model being edited, with its undo history.
#[derive(Clone, Debug, PartialEq)]
pub struct Diagram {
    pub model: Model,
    undo: Vec<Model>,
    redo: Vec<Model>,
}

impl Diagram {
    /// An empty model named `name` on the data at `sheet`!`range`, with
    /// SmartPLS's settings (5000 subsamples kept for Bootstrap).
    pub fn new(name: &str, sheet: &str, range: &str) -> Self {
        let model = Model {
            options: Some(Options {
                bootstrap: Some(Bootstrap::default()),
                ..Default::default()
            }),
            layout: Some(Layout {
                name: Some(name.to_owned()),
                sheet: Some(sheet.to_owned()),
                range: Some(range.to_owned()),
                ..Default::default()
            }),
            ..Default::default()
        };
        Self::from_model(model)
    }

    pub fn from_model(mut model: Model) -> Self {
        model.layout.get_or_insert_with(Layout::default);
        model.options.get_or_insert_with(Options::default);
        let mut d = Self {
            model,
            undo: Vec::new(),
            redo: Vec::new(),
        };
        // Constructs without a place (a model written by hand) are laid
        // out; ones placed are kept.
        let missing = d
            .model
            .constructs
            .iter()
            .any(|c| !d.layout().positions.contains_key(&c.name));
        if missing {
            if d.layout().positions.is_empty() {
                d.layout_now();
            } else {
                let names: Vec<String> = d
                    .model
                    .constructs
                    .iter()
                    .map(|c| c.name.clone())
                    .filter(|n| !d.layout().positions.contains_key(n))
                    .collect();
                for n in names {
                    let at = d.free_spot();
                    d.layout_mut().positions.insert(n, [at.0, at.1]);
                }
            }
        }
        d
    }

    /// A model from pls-json text (a saved `.json`, or the workbook's part).
    pub fn from_json(text: &str) -> Result<Self, String> {
        let model: Model = serde_json::from_str(text).map_err(|e| e.to_string())?;
        Ok(Self::from_model(model))
    }

    /// The model as pls-json, with the layout (runs with `kantor pls`).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.model).unwrap_or_default()
    }

    pub fn layout(&self) -> &Layout {
        static EMPTY: std::sync::OnceLock<Layout> = std::sync::OnceLock::new();
        self.model
            .layout
            .as_ref()
            .unwrap_or_else(|| EMPTY.get_or_init(Layout::default))
    }

    fn layout_mut(&mut self) -> &mut Layout {
        self.model.layout.get_or_insert_with(Layout::default)
    }

    pub fn name(&self) -> &str {
        self.layout().name.as_deref().unwrap_or("PLS-SEM")
    }

    pub fn set_name(&mut self, name: &str) {
        self.layout_mut().name = Some(name.trim().to_owned());
    }

    /// The data's sheet and range, as saved.
    pub fn data_ref(&self) -> (Option<&str>, Option<&str>) {
        (
            self.layout().sheet.as_deref(),
            self.layout().range.as_deref(),
        )
    }

    pub fn set_data_ref(&mut self, sheet: &str, range: &str) {
        let l = self.layout_mut();
        l.sheet = Some(sheet.to_owned());
        l.range = Some(range.to_owned());
    }

    pub fn options(&self) -> Options {
        self.model.options.clone().unwrap_or_default()
    }

    /// Change the settings (not an undo step, as in SmartPLS's dialog).
    pub fn set_options(&mut self, o: Options) {
        self.model.options = Some(o);
    }

    pub fn one_tailed(&self) -> bool {
        self.layout().one_tailed
    }

    pub fn set_one_tailed(&mut self, on: bool) {
        self.layout_mut().one_tailed = on;
    }

    // ------------------------------------------------------------ undo

    /// Record the model before an edit (one undo step).
    pub fn checkpoint(&mut self) {
        self.undo.push(self.model.clone());
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Drop the last checkpoint (the edit it was for changed nothing).
    fn forget_checkpoint(&mut self) {
        self.undo.pop();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        let now = std::mem::replace(&mut self.model, prev);
        self.redo.push(now);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let now = std::mem::replace(&mut self.model, next);
        self.undo.push(now);
        true
    }

    // ------------------------------------------------------- queries

    pub fn construct(&self, name: &str) -> Option<&Construct> {
        self.model.constructs.iter().find(|c| c.name == name)
    }

    fn construct_mut(&mut self, name: &str) -> Option<&mut Construct> {
        self.model.constructs.iter_mut().find(|c| c.name == name)
    }

    /// The construct an indicator belongs to.
    pub fn construct_of(&self, indicator: &str) -> Option<&str> {
        let cross = |c: &str| {
            self.model.layout.as_ref().is_some_and(|l| {
                l.cross_loadings
                    .iter()
                    .any(|[a, b]| a == c && b == indicator)
            })
        };
        let mut with = self
            .model
            .constructs
            .iter()
            .filter(|c| c.indicators.iter().any(|i| i == indicator));
        // Without the editor's mark (a model written by hand, `kantor sem`
        // or the AI), the box goes to the construct whose other
        // indicators share its name's stem (SA4 with SA1–SA3), else the
        // first.
        let stem = |s: &str| s.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned();
        let kin = |c: &kantor_pls::Construct| {
            let own = stem(indicator);
            if own.is_empty() {
                return 0;
            }
            c.indicators
                .iter()
                .filter(|i| *i != indicator && stem(i) == own)
                .count()
        };
        let marked = self
            .model
            .layout
            .as_ref()
            .is_some_and(|l| l.cross_loadings.iter().any(|[_, b]| b == indicator));
        if !marked {
            let best = with.clone().max_by_key(|c| {
                // The first construct wins ties.
                (
                    kin(c),
                    std::cmp::Reverse(self.model.constructs.iter().position(|x| x.name == c.name)),
                )
            });
            if let Some(b) = best.filter(|b| kin(b) > 0) {
                return Some(b.name.as_str());
            }
        }
        let first = with.clone().find(|c| !cross(&c.name));
        first.or_else(|| with.next()).map(|c| c.name.as_str())
    }

    fn forget_cross(&mut self, construct: &str, indicator: &str) {
        if let Some(l) = self.model.layout.as_mut() {
            l.cross_loadings
                .retain(|[a, b]| !(a == construct && b == indicator));
        }
    }

    pub fn has_path(&self, from: &str, to: &str) -> bool {
        self.model
            .paths
            .iter()
            .any(|p| p.from == from && p.to == to)
    }

    /// Whether `to` can be reached from `from` along paths.
    pub fn reaches(&self, from: &str, to: &str) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![from.to_owned()];
        while let Some(n) = stack.pop() {
            if n == to {
                return true;
            }
            if !seen.insert(n.clone()) {
                continue;
            }
            for p in &self.model.paths {
                if p.from == n {
                    stack.push(p.to.clone());
                }
            }
        }
        false
    }

    /// The centre of a construct's ellipse.
    pub fn position(&self, name: &str) -> (f64, f64) {
        match self.layout().positions.get(name) {
            Some(p) => (p[0], p[1]),
            None => (FIRST_X, FIRST_Y),
        }
    }

    /// Where a construct's indicators go: the side the user chose, else
    /// [`Diagram::auto_side`].
    pub fn side(&self, name: &str) -> Side {
        self.layout()
            .sides
            .get(name)
            .copied()
            .unwrap_or_else(|| self.auto_side(name))
    }

    /// Whether the user chose the side of `name`'s indicators.
    pub fn side_chosen(&self, name: &str) -> Option<Side> {
        self.layout().sides.get(name).copied()
    }

    /// The side chosen from the paths: left of a construct nothing points
    /// to, right of one that points nowhere, above one in between.
    pub fn auto_side(&self, name: &str) -> Side {
        let into = self.model.paths.iter().any(|p| p.to == name);
        let out = self.model.paths.iter().any(|p| p.from == name);
        match (into, out) {
            (false, _) => Side::Left,
            (true, false) => Side::Right,
            (true, true) => Side::Top,
        }
    }

    /// Whether an indicator's box was moved by hand.
    pub fn indicator_moved(&self, indicator: &str) -> bool {
        self.layout().indicators.contains_key(indicator)
    }

    /// Whether `c`'s indicators are laid out in two staggered columns.
    /// A construct's own indicators: those whose box it draws (a
    /// cross-loaded indicator's box is its first construct's).
    pub fn own_indicators<'a>(&self, c: &'a Construct) -> Vec<&'a String> {
        c.indicators
            .iter()
            .filter(|i| self.construct_of(i) == Some(c.name.as_str()))
            .collect()
    }

    /// CB-SEM cross-loadings: (construct, indicator, the indicator's box).
    pub fn cross_loadings(&self) -> Vec<(String, String, Rect)> {
        let mut out = Vec::new();
        for c in &self.model.constructs {
            for i in &c.indicators {
                let Some(owner) = self.construct_of(i).filter(|o| *o != c.name) else {
                    continue;
                };
                let rect = self
                    .construct(owner)
                    .and_then(|oc| self.indicator_boxes(oc).into_iter().find(|(n, _)| n == i));
                if let Some((_, r)) = rect {
                    out.push((c.name.clone(), i.clone(), r));
                }
            }
        }
        out
    }

    /// A cross-loading's arrow: from the construct's ellipse to the box.
    pub fn cross_line(&self, construct: &str, rect: &Rect) -> ((f64, f64), (f64, f64)) {
        let center = self.position(construct);
        let anchor = rect.edge_point(center);
        (ellipse_point(center, anchor), anchor)
    }

    /// Let `construct` load on `indicator` too (an indicator of another
    /// construct).
    pub fn add_cross_loading(&mut self, construct: &str, indicator: &str) -> bool {
        let owner = self.construct_of(indicator).map(str::to_owned);
        match (owner, self.construct(construct)) {
            (Some(o), Some(c))
                if o != construct && !c.indicators.iter().any(|i| i == indicator) => {}
            _ => return false,
        }
        self.checkpoint();
        if let Some(c) = self.construct_mut(construct) {
            c.indicators.push(indicator.to_owned());
        }
        self.layout_mut()
            .cross_loadings
            .push([construct.to_owned(), indicator.to_owned()]);
        true
    }

    pub fn remove_cross_loading(&mut self, construct: &str, indicator: &str) -> bool {
        if self.construct_of(indicator) == Some(construct)
            || !self
                .construct(construct)
                .is_some_and(|c| c.indicators.iter().any(|i| i == indicator))
        {
            return false;
        }
        self.checkpoint();
        if let Some(c) = self.construct_mut(construct) {
            c.indicators.retain(|i| i != indicator);
        }
        self.forget_cross(construct, indicator);
        self.model
            .labels
            .remove(&format!("{construct} -> {indicator}"));
        true
    }

    /// The constructs `indicator` could also load on.
    pub fn cross_candidates(&self, indicator: &str) -> Vec<String> {
        let owner = self.construct_of(indicator);
        self.model
            .constructs
            .iter()
            .filter(|c| {
                Some(c.name.as_str()) != owner
                    && c.interaction.is_none()
                    && !c.is_higher_order()
                    && !c.indicators.iter().any(|i| i == indicator)
            })
            .map(|c| c.name.clone())
            .collect()
    }

    /// The key of a selection's CB-SEM label (docs/pls-json.md `labels`):
    /// `F -> x1` (a loading), `A -> B` (a path), `A <-> B` (a
    /// covariance), `F` (a construct's variance or disturbance).
    pub fn label_key(&self, hit: &Hit) -> Option<String> {
        Some(match hit {
            Hit::Construct(n) => n.clone(),
            Hit::Indicator(i) => format!("{} -> {i}", self.construct_of(i)?),
            Hit::Path(a, b) => format!("{a} -> {b}"),
            Hit::Covariance(a, b) => format!("{a} <-> {b}"),
            Hit::CrossLoading(c, i) => format!("{c} -> {i}"),
        })
    }

    /// The label of a selection ("" when none).
    pub fn label(&self, hit: &Hit) -> String {
        let Some(key) = self.label_key(hit) else {
            return String::new();
        };
        let mut found = self.model.labels.get(&key).cloned();
        if found.is_none()
            && let Hit::Covariance(a, b) = hit
        {
            found = self.model.labels.get(&format!("{b} <-> {a}")).cloned();
        }
        found.unwrap_or_default()
    }

    /// Set (or, empty, clear) a selection's label.
    pub fn set_label(&mut self, hit: &Hit, label: &str) -> bool {
        let Some(key) = self.label_key(hit) else {
            return false;
        };
        let label = label.trim();
        if self.label(hit) == label {
            return false;
        }
        self.checkpoint();
        if let Hit::Covariance(a, b) = hit {
            self.model.labels.remove(&format!("{b} <-> {a}"));
        }
        if label.is_empty() {
            self.model.labels.remove(&key);
        } else {
            self.model.labels.insert(key, label.to_owned());
        }
        true
    }

    /// The names a label key mentions.
    fn label_names(key: &str) -> Vec<String> {
        let mut k = key.to_owned();
        for op in ["<->", "->", "=~", "~~", "~"] {
            k = k.replace(op, "\u{1}");
        }
        k.split('\u{1}')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && s != "1")
            .collect()
    }

    /// Drop labels that name a construct or indicator no longer in the
    /// model.
    fn prune_labels(&mut self) {
        let known = |n: &str| self.construct(n).is_some() || self.construct_of(n).is_some();
        let gone: Vec<String> = self
            .model
            .labels
            .keys()
            .filter(|k| !Self::label_names(k).iter().all(|n| known(n)))
            .cloned()
            .collect();
        for k in gone {
            self.model.labels.remove(&k);
        }
    }

    /// Labels follow a renamed construct.
    fn rename_in_labels(&mut self, old: &str, new: &str) {
        let keys: Vec<String> = self.model.labels.keys().cloned().collect();
        for k in keys {
            if !Self::label_names(&k).iter().any(|n| n == old) {
                continue;
            }
            let mut out = String::new();
            let mut rest = k.as_str();
            // Replace whole names between the operators.
            while !rest.is_empty() {
                let next = ["<->", "->", "=~", "~~", "~"]
                    .iter()
                    .filter_map(|op| rest.find(op).map(|at| (at, *op)))
                    .min_by_key(|(at, _)| *at);
                let (part, op, tail) = match next {
                    Some((at, op)) => (&rest[..at], op, &rest[at + op.len()..]),
                    None => (rest, "", ""),
                };
                if part.trim() == old {
                    out.push_str(&part.replace(part.trim(), new));
                } else {
                    out.push_str(part);
                }
                out.push_str(op);
                rest = tail;
            }
            if let Some(v) = self.model.labels.remove(&k) {
                self.model.labels.insert(out, v);
            }
        }
    }

    /// The model's labels as diagram chips (before Calculate).
    pub fn label_chips(&self) -> super::sem_labels::SemDiagramLabels {
        let mut out = super::sem_labels::SemDiagramLabels {
            plain: true,
            ..Default::default()
        };
        for (key, label) in &self.model.labels {
            let split = |op: &str| {
                key.split_once(op)
                    .map(|(a, b)| (a.trim().to_owned(), b.trim().to_owned()))
            };
            if let Some((a, b)) = split("<->").or_else(|| split("~~")) {
                out.covariances.push(((a, b), label.clone()));
            } else if let Some((a, b)) = split("->").or_else(|| split("=~")) {
                if self.construct(&b).is_some() {
                    out.paths.insert((a, b), (label.clone(), false));
                } else {
                    out.loadings.insert((a, b), (label.clone(), false));
                }
            } else if !key.contains('~') {
                out.variances.insert(key.trim().to_owned(), label.clone());
            }
        }
        out
    }

    fn staggered(&self, c: &Construct) -> bool {
        // CB-SEM draws an error circle beside each box: one column.
        !self.is_sem()
            && c.indicators.len() >= STAGGER_FROM
            && matches!(self.side(&c.name), Side::Left | Side::Right)
    }

    /// A construct's indicators and their boxes, in order: on its side, in
    /// one column (row), or two staggered ones from [`STAGGER_FROM`]
    /// indicators on; boxes the user moved where they were put.
    pub fn indicator_boxes(&self, c: &Construct) -> Vec<(String, Rect)> {
        let (cx, cy) = self.position(&c.name);
        let own = self.own_indicators(c);
        let n = own.len() as f64;
        let side = self.side(&c.name);
        let staggered = self.staggered(c);
        let moved = &self.layout().indicators;
        own.into_iter()
            .enumerate()
            .map(|(i, name)| {
                if let Some(off) = moved.get(name) {
                    let rect = Rect {
                        x: cx + off[0] - IND_W / 2.0,
                        y: cy + off[1] - IND_H / 2.0,
                        w: IND_W,
                        h: IND_H,
                    };
                    return (name.clone(), rect);
                }
                let outer = staggered && !i.is_multiple_of(2);
                let i = i as f64;
                let (x, y) = match side {
                    Side::Left | Side::Right => {
                        let (step, total) = if staggered {
                            (STAGGER_STEP, (n - 1.0) * STAGGER_STEP + IND_H)
                        } else {
                            (IND_H + IND_GAP, n * IND_H + (n - 1.0).max(0.0) * IND_GAP)
                        };
                        let y = cy - total / 2.0 + i * step;
                        let out = match (staggered, outer) {
                            (false, _) => 0.0,
                            (true, false) => STAGGER_ROOM,
                            (true, true) => STAGGER_ROOM + STAGGER_OUT,
                        };
                        let x = if side == Side::Left {
                            cx - RX - IND_DIST - IND_W - out
                        } else {
                            cx + RX + IND_DIST + out
                        };
                        (x, y)
                    }
                    Side::Top | Side::Bottom => {
                        let (step, total) =
                            (IND_W + IND_GAP, n * IND_W + (n - 1.0).max(0.0) * IND_GAP);
                        let x = cx - total / 2.0 + i * step;
                        let y = if side == Side::Top {
                            cy - RY - IND_DIST * 0.75 - IND_H
                        } else {
                            cy + RY + IND_DIST * 0.75
                        };
                        (x, y)
                    }
                };
                let rect = Rect {
                    x,
                    y,
                    w: IND_W,
                    h: IND_H,
                };
                (name.clone(), rect)
            })
            .collect()
    }

    /// The line between an indicator's box and its construct's ellipse:
    /// `(box end, ellipse end)`.
    pub fn indicator_link(&self, c: &Construct, rect: &Rect) -> ((f64, f64), (f64, f64)) {
        let center = self.position(&c.name);
        let anchor = rect.edge_point(center);
        (anchor, ellipse_point(center, anchor))
    }

    /// Where an indicator's loading goes on its link: the middle, or, in
    /// staggered columns, just off its box: the inner column's between the
    /// ellipse and that column, the outer column's between the two columns
    /// (near the ellipse the links are too close together for numbers).
    pub fn loading_point(&self, c: &Construct, index: usize, rect: &Rect) -> (f64, f64) {
        let (a, b) = self.indicator_link(c, rect);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let moved = self
            .own_indicators(c)
            .get(index)
            .is_some_and(|n| self.indicator_moved(n));
        let t = if !self.staggered(c) || moved || len < 60.0 {
            0.5
        } else if index.is_multiple_of(2) {
            24.0 / len
        } else {
            28.0 / len
        };
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    }

    /// A path's arrow, from edge to edge of the two ellipses.
    pub fn path_line(&self, from: &str, to: &str) -> ((f64, f64), (f64, f64)) {
        let a = self.position(from);
        let b = self.position(to);
        (ellipse_point(a, b), ellipse_point(b, a))
    }

    /// What is at `p` (constructs over indicators over paths).
    pub fn hit(&self, p: (f64, f64)) -> Option<Hit> {
        for c in self.model.constructs.iter().rev() {
            let (cx, cy) = self.position(&c.name);
            let (dx, dy) = ((p.0 - cx) / RX, (p.1 - cy) / RY);
            if dx * dx + dy * dy <= 1.0 {
                return Some(Hit::Construct(c.name.clone()));
            }
        }
        let sem = self.is_sem();
        for c in &self.model.constructs {
            for (name, rect) in self.indicator_boxes(c) {
                let on_circle = sem && {
                    let e = self.error_circle(c, &name, &rect);
                    (p.0 - e.0).hypot(p.1 - e.1) <= ER + 2.0
                };
                if rect.contains(p) || on_circle {
                    return Some(Hit::Indicator(name));
                }
            }
        }
        if sem {
            let mut best: Option<(f64, CovCurve)> = None;
            for cv in self.covariance_curves() {
                let d = cv
                    .points
                    .windows(2)
                    .map(|w| segment_distance(p, w[0], w[1]))
                    .fold(f64::INFINITY, f64::min);
                if d <= 6.0 && best.as_ref().is_none_or(|(bd, _)| d < *bd) {
                    best = Some((d, cv));
                }
            }
            if let Some((_, cv)) = best {
                return Some(Hit::Covariance(cv.a, cv.b));
            }
            for (c, i, rect) in self.cross_loadings() {
                let (a, b) = self.cross_line(&c, &rect);
                if segment_distance(p, a, b) <= 6.0 {
                    return Some(Hit::CrossLoading(c, i));
                }
            }
        }
        let mut best: Option<(f64, &Path)> = None;
        for path in &self.model.paths {
            let (a, b) = self.path_line(&path.from, &path.to);
            let d = segment_distance(p, a, b);
            if d <= 6.0 && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, path));
            }
        }
        best.map(|(_, path)| Hit::Path(path.from.clone(), path.to.clone()))
    }

    /// The diagram's extent (for the canvas's scroll area).
    pub fn extent(&self) -> (f64, f64) {
        let mut w: f64 = 0.0;
        let mut h: f64 = 0.0;
        for c in &self.model.constructs {
            let (x, y) = self.position(&c.name);
            w = w.max(x + RX);
            h = h.max(y + RY);
            for (_, r) in self.indicator_boxes(c) {
                w = w.max(r.x + r.w);
                h = h.max(r.y + r.h);
            }
        }
        (w + 80.0, h + 80.0)
    }

    /// The rectangle holding every construct and indicator (`None` for an
    /// empty model).
    pub fn bounds(&self) -> Option<Rect> {
        let mut out: Option<Rect> = None;
        let mut add = |r: Rect| {
            out = Some(match out {
                Some(o) => o.union(&r),
                None => r,
            });
        };
        for c in &self.model.constructs {
            let (x, y) = self.position(&c.name);
            add(Rect {
                x: x - RX,
                y: y - RY,
                w: 2.0 * RX,
                h: 2.0 * RY,
            });
            for (name, r) in self.indicator_boxes(c) {
                if self.is_sem() {
                    let e = self.error_circle(c, &name, &r);
                    add(Rect {
                        x: e.0 - ER,
                        y: e.1 - ER,
                        w: 2.0 * ER,
                        h: 2.0 * ER,
                    });
                }
                add(r);
            }
        }
        if self.is_sem() {
            for c in &self.model.constructs {
                if let Some(d) = self.disturbance_circle(&c.name) {
                    add(Rect {
                        x: d.0 - ER,
                        y: d.1 - ER,
                        w: 2.0 * ER,
                        h: 2.0 * ER,
                    });
                }
            }
            for cv in self.covariance_curves() {
                for &(x, y) in &cv.points {
                    add(Rect {
                        x,
                        y,
                        w: 0.0,
                        h: 0.0,
                    });
                }
            }
        }
        out
    }

    /// A place for a new construct, away from the others.
    pub fn free_spot(&self) -> (f64, f64) {
        let taken: Vec<(f64, f64)> = self
            .model
            .constructs
            .iter()
            .filter(|c| self.layout().positions.contains_key(&c.name))
            .map(|c| self.position(&c.name))
            .collect();
        // Wider than auto-layout's columns: before there are paths, every
        // construct has its indicators on the left (two columns of them from
        // 8 on), and they must not reach the construct before.
        for row in 0..50 {
            for col in 0..4 {
                let at = (
                    FIRST_X + col as f64 * FREE_STEP,
                    FIRST_Y + row as f64 * ROW_STEP,
                );
                if taken.iter().all(|t| {
                    (t.0 - at.0).abs() > FREE_STEP / 2.0 || (t.1 - at.1).abs() > ROW_STEP / 2.0
                }) {
                    return at;
                }
            }
        }
        (FIRST_X, FIRST_Y)
    }

    /// A name for a construct of `indicators`: their common prefix without
    /// trailing digits and separators (`CUSA1`, `CUSA2` → `CUSA`), else
    /// "Construct N"; unique.
    pub fn suggest_name(&self, indicators: &[String]) -> String {
        let mut prefix = indicators.first().cloned().unwrap_or_default();
        for i in indicators.iter().skip(1) {
            let n = prefix
                .chars()
                .zip(i.chars())
                .take_while(|(a, b)| a == b)
                .count();
            prefix = prefix.chars().take(n).collect();
        }
        if indicators.len() == 1 {
            prefix = indicators[0].clone();
        }
        let base = prefix
            .trim_end_matches(|c: char| {
                c.is_ascii_digit() || c == '_' || c == '.' || c == ' ' || c == '-'
            })
            .to_owned();
        let taken = |n: &str| {
            self.model
                .constructs
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case(n))
        };
        if !base.is_empty() && !taken(&base) {
            return base;
        }
        let stem = if base.is_empty() {
            "Construct".to_owned()
        } else {
            base
        };
        (1..)
            .map(|k| format!("{stem} {k}"))
            .find(|n| !taken(n))
            .unwrap_or(stem)
    }

    // --------------------------------------------------------- edits

    /// A new reflective construct of `indicators` (taken from the
    /// constructs they were in) at `at` (or a free spot). Returns its name.
    pub fn create_construct(
        &mut self,
        indicators: &[String],
        at: Option<(f64, f64)>,
    ) -> Result<String, EditError> {
        if indicators.is_empty() {
            return Err(EditError::NoIndicators);
        }
        self.checkpoint();
        let name = self.suggest_name(indicators);
        let at = at.unwrap_or_else(|| self.free_spot());
        self.take_indicators(indicators);
        self.model.constructs.push(Construct {
            name: name.clone(),
            indicators: indicators.to_vec(),
            ..Default::default()
        });
        self.layout_mut()
            .positions
            .insert(name.clone(), [at.0, at.1]);
        Ok(name)
    }

    fn take_indicators(&mut self, indicators: &[String]) {
        for c in &mut self.model.constructs {
            c.indicators.retain(|i| !indicators.contains(i));
        }
        // A box placed beside its old construct means nothing at the new
        // one.
        let l = self.layout_mut();
        for i in indicators {
            l.indicators.remove(i);
        }
        l.cross_loadings.retain(|[_, b]| !indicators.contains(b));
    }

    /// Move `indicators` to construct `name` (from wherever they were).
    pub fn add_indicators(&mut self, name: &str, indicators: &[String]) -> Result<(), EditError> {
        if self.construct(name).is_none() {
            return Err(EditError::NoConstruct(name.to_owned()));
        }
        if indicators.is_empty() {
            return Err(EditError::NoIndicators);
        }
        self.checkpoint();
        self.take_indicators(indicators);
        if let Some(c) = self.construct_mut(name) {
            c.indicators.extend(indicators.iter().cloned());
        }
        Ok(())
    }

    /// Take an indicator out of its construct.
    pub fn remove_indicator(&mut self, indicator: &str) -> bool {
        if self.construct_of(indicator).is_none() {
            return false;
        }
        self.checkpoint();
        self.take_indicators(&[indicator.to_owned()]);
        self.model
            .covariances
            .retain(|c| c.a != indicator && c.b != indicator);
        self.prune_labels();
        true
    }

    /// Rename a construct (its paths and place follow).
    pub fn rename(&mut self, old: &str, new: &str) -> Result<(), EditError> {
        let new = new.trim();
        if new.is_empty() {
            return Err(EditError::EmptyName);
        }
        if self.construct(old).is_none() {
            return Err(EditError::NoConstruct(old.to_owned()));
        }
        if new == old {
            return Ok(());
        }
        if self
            .model
            .constructs
            .iter()
            .any(|c| c.name != old && c.name.eq_ignore_ascii_case(new))
        {
            return Err(EditError::NameTaken(new.to_owned()));
        }
        self.checkpoint();
        if let Some(c) = self.construct_mut(old) {
            c.name = new.to_owned();
        }
        for p in &mut self.model.paths {
            if p.from == old {
                p.from = new.to_owned();
            }
            if p.to == old {
                p.to = new.to_owned();
            }
        }
        // Interaction terms and higher-order constructs name it too.
        for c in &mut self.model.constructs {
            if let Some(it) = &mut c.interaction {
                for part in &mut it.of {
                    if part == old {
                        *part = new.to_owned();
                    }
                }
            }
            for d in &mut c.dimensions {
                if d == old {
                    *d = new.to_owned();
                }
            }
        }
        for cov in &mut self.model.covariances {
            for end in [&mut cov.a, &mut cov.b] {
                if end == old {
                    *end = new.to_owned();
                }
            }
        }
        self.rename_in_labels(old, new);
        let l = self.layout_mut();
        if let Some(at) = l.positions.remove(old) {
            l.positions.insert(new.to_owned(), at);
        }
        if let Some(side) = l.sides.remove(old) {
            l.sides.insert(new.to_owned(), side);
        }
        for pair in &mut l.cross_loadings {
            if pair[0] == old {
                pair[0] = new.to_owned();
            }
        }
        Ok(())
    }

    /// Reflective (Mode A) or formative (a composite, Mode B).
    pub fn set_measurement(&mut self, name: &str, m: Measurement) -> bool {
        match self.construct(name) {
            Some(c) if c.measurement != m || c.weights.is_some() => {}
            _ => return false,
        }
        self.checkpoint();
        if let Some(c) = self.construct_mut(name) {
            c.measurement = m;
            c.weights = None;
        }
        true
    }

    /// Delete a construct and its paths (its indicators go back to the
    /// list).
    pub fn delete_construct(&mut self, name: &str) -> bool {
        if self.construct(name).is_none() {
            return false;
        }
        self.checkpoint();
        let indicators = self
            .construct(name)
            .map(|c| c.indicators.clone())
            .unwrap_or_default();
        // Interaction terms made from it go with it.
        let mut gone: Vec<String> = vec![name.to_owned()];
        gone.extend(
            self.model
                .constructs
                .iter()
                .filter(|c| {
                    c.interaction
                        .as_ref()
                        .is_some_and(|it| it.of.iter().any(|p| p == name))
                })
                .map(|c| c.name.clone()),
        );
        self.model.constructs.retain(|c| !gone.contains(&c.name));
        self.model
            .paths
            .retain(|p| !gone.contains(&p.from) && !gone.contains(&p.to));
        for c in &mut self.model.constructs {
            c.dimensions.retain(|d| d != name);
        }
        self.model.covariances.retain(|cov| {
            ![&cov.a, &cov.b]
                .iter()
                .any(|e| gone.contains(e) || indicators.contains(e))
        });
        let l = self.layout_mut();
        for g in &gone {
            l.positions.remove(g);
            l.sides.remove(g);
        }
        l.cross_loadings
            .retain(|[a, b]| !gone.contains(a) && !indicators.contains(b));
        for i in &indicators {
            l.indicators.remove(i);
        }
        self.prune_labels();
        true
    }

    /// A free construct name from `stem` ("HOC", "HOC 2", …).
    fn fresh_name(&self, stem: &str) -> String {
        let taken = |n: &str| {
            self.model
                .constructs
                .iter()
                .any(|c| c.name.eq_ignore_ascii_case(n))
        };
        if !taken(stem) {
            return stem.to_owned();
        }
        (2..)
            .map(|k| format!("{stem} {k}"))
            .find(|n| !taken(n))
            .unwrap_or_else(|| stem.to_owned())
    }

    /// Moderate the path `predictor` → `target` by `moderator`: a new
    /// interaction term (two-stage, as SmartPLS 4) with a path to `target`,
    /// and the moderator's own path to `target` when missing. Returns the
    /// term's name.
    pub fn add_interaction(
        &mut self,
        predictor: &str,
        target: &str,
        moderator: &str,
    ) -> Result<String, EditError> {
        for n in [predictor, target, moderator] {
            if self.construct(n).is_none() {
                return Err(EditError::NoConstruct(n.to_owned()));
            }
        }
        if moderator == predictor || moderator == target {
            return Err(EditError::SelfPath);
        }
        if !self.has_path(moderator, target) && self.reaches(target, moderator) {
            return Err(EditError::Cycle);
        }
        self.checkpoint();
        let name = self.fresh_name(&format!("{predictor} × {moderator}"));
        let (a, b) = (self.position(predictor), self.position(target));
        let at = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0 + 2.5 * RY + 40.0);
        self.model.constructs.push(Construct::interaction(
            &name,
            predictor,
            moderator,
            InteractionMethod::TwoStage,
        ));
        self.model.paths.push(Path::new(&name, target));
        if !self.has_path(moderator, target) {
            self.model.paths.push(Path::new(moderator, target));
        }
        self.layout_mut()
            .positions
            .insert(name.clone(), [at.0, at.1]);
        Ok(name)
    }

    /// A quadratic effect of `predictor` on `target` (SmartPLS 4's
    /// "quadratic effect"): the interaction term predictor × predictor,
    /// two-stage. Returns its name.
    pub fn add_quadratic(&mut self, predictor: &str, target: &str) -> Result<String, EditError> {
        for n in [predictor, target] {
            if self.construct(n).is_none() {
                return Err(EditError::NoConstruct(n.to_owned()));
            }
        }
        if predictor == target {
            return Err(EditError::SelfPath);
        }
        self.checkpoint();
        let name = self.fresh_name(&format!("{predictor}²"));
        let (a, b) = (self.position(predictor), self.position(target));
        let at = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0 + 2.5 * RY + 40.0);
        self.model.constructs.push(Construct::interaction(
            &name,
            predictor,
            predictor,
            InteractionMethod::TwoStage,
        ));
        self.model.paths.push(Path::new(&name, target));
        if !self.has_path(predictor, target) {
            self.model.paths.push(Path::new(predictor, target));
        }
        self.layout_mut()
            .positions
            .insert(name.clone(), [at.0, at.1]);
        Ok(name)
    }

    /// Two-stage or product-indicator interaction term.
    pub fn set_interaction_method(&mut self, name: &str, how: InteractionMethod) -> bool {
        match self.construct(name).and_then(|c| c.interaction.as_ref()) {
            Some(it) if it.method != how => {}
            _ => return false,
        }
        self.checkpoint();
        if let Some(it) = self
            .construct_mut(name)
            .and_then(|c| c.interaction.as_mut())
        {
            it.method = how;
        }
        true
    }

    /// A new higher-order construct (no dimensions yet; two-stage) at `at`
    /// or a free spot. Returns its name.
    pub fn create_higher_order(&mut self, at: Option<(f64, f64)>) -> String {
        self.checkpoint();
        let name = self.fresh_name("HOC");
        let at = at.unwrap_or_else(|| self.free_spot());
        self.model
            .constructs
            .push(Construct::higher_order(&name, &[], HigherOrder::TwoStage));
        self.layout_mut()
            .positions
            .insert(name.clone(), [at.0, at.1]);
        name
    }

    /// Whether `name` is a higher-order construct.
    pub fn is_higher_order(&self, name: &str) -> bool {
        self.construct(name).is_some_and(Construct::is_higher_order)
    }

    /// Constructs that can be dimensions of `hoc`: measured by indicators,
    /// not interaction terms, not another higher-order construct's.
    pub fn dimension_candidates(&self, hoc: &str) -> Vec<String> {
        self.model
            .constructs
            .iter()
            .filter(|c| {
                c.name != hoc
                    && !c.indicators.is_empty()
                    && c.interaction.is_none()
                    && !c.is_higher_order()
                    && !self
                        .model
                        .constructs
                        .iter()
                        .any(|o| o.name != hoc && o.dimensions.contains(&c.name))
            })
            .map(|c| c.name.clone())
            .collect()
    }

    /// Add `dim` to the dimensions of `hoc`, or take it out.
    pub fn toggle_dimension(&mut self, hoc: &str, dim: &str) -> bool {
        if !self.is_higher_order(hoc) || self.construct(dim).is_none() {
            return false;
        }
        self.checkpoint();
        if let Some(c) = self.construct_mut(hoc) {
            if let Some(i) = c.dimensions.iter().position(|d| d == dim) {
                c.dimensions.remove(i);
            } else {
                c.dimensions.push(dim.to_owned());
            }
            if c.higher_order.is_none() {
                c.higher_order = Some(HigherOrder::TwoStage);
            }
        }
        // A path between them is implied by the higher-order construct.
        self.model
            .paths
            .retain(|p| !((p.from == hoc && p.to == dim) || (p.from == dim && p.to == hoc)));
        true
    }

    /// How the higher-order construct is estimated.
    pub fn set_higher_order(&mut self, name: &str, how: HigherOrder) -> bool {
        match self.construct(name) {
            Some(c) if c.is_higher_order() && c.higher_order != Some(how) => {}
            _ => return false,
        }
        self.checkpoint();
        if let Some(c) = self.construct_mut(name) {
            c.higher_order = Some(how);
        }
        true
    }

    /// The links between higher-order constructs and their dimensions:
    /// `(from, to)`, pointing as the model implies (a reflective
    /// higher-order construct to its dimensions, the dimensions to a
    /// formative one).
    pub fn dimension_links(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for c in &self.model.constructs {
            for d in &c.dimensions {
                if self.construct(d).is_none() {
                    continue;
                }
                if c.measurement == Measurement::Composite {
                    out.push((d.clone(), c.name.clone()));
                } else {
                    out.push((c.name.clone(), d.clone()));
                }
            }
        }
        out
    }

    pub fn add_path(&mut self, from: &str, to: &str) -> Result<(), EditError> {
        for n in [from, to] {
            if self.construct(n).is_none() {
                return Err(EditError::NoConstruct(n.to_owned()));
            }
        }
        if from == to {
            return Err(EditError::SelfPath);
        }
        if self.has_path(from, to) {
            return Err(EditError::PathExists);
        }
        if self.reaches(to, from) {
            return Err(EditError::Cycle);
        }
        self.checkpoint();
        self.model.paths.push(Path::new(from, to));
        Ok(())
    }

    pub fn remove_path(&mut self, from: &str, to: &str) -> bool {
        if !self.has_path(from, to) {
            return false;
        }
        self.checkpoint();
        self.model.paths.retain(|p| !(p.from == from && p.to == to));
        self.model.labels.remove(&format!("{from} -> {to}"));
        true
    }

    /// Put a construct's centre at `at` (no undo step: a drag records one
    /// when it starts).
    pub fn move_construct(&mut self, name: &str, at: (f64, f64)) {
        if self.construct(name).is_some() {
            self.layout_mut()
                .positions
                .insert(name.to_owned(), [at.0, at.1]);
        }
    }

    /// Put an indicator's box centre at `at` (kept relative to its
    /// construct, so it follows the construct; no undo step, like
    /// [`Diagram::move_construct`]).
    pub fn move_indicator(&mut self, indicator: &str, at: (f64, f64)) {
        let Some(c) = self.construct_of(indicator).map(str::to_owned) else {
            return;
        };
        let (cx, cy) = self.position(&c);
        self.layout_mut()
            .indicators
            .insert(indicator.to_owned(), [at.0 - cx, at.1 - cy]);
    }

    /// Draw `name`'s indicators on `side` (`None`: chosen from the paths),
    /// laid out again (one undo step). Returns whether anything changed.
    pub fn set_side(&mut self, name: &str, side: Option<Side>) -> bool {
        let Some(c) = self.construct(name) else {
            return false;
        };
        let inds = c.indicators.clone();
        let any_moved = inds.iter().any(|i| self.indicator_moved(i));
        if self.side_chosen(name) == side && !any_moved {
            return false;
        }
        self.checkpoint();
        let l = self.layout_mut();
        match side {
            Some(s) => {
                l.sides.insert(name.to_owned(), s);
            }
            None => {
                l.sides.remove(name);
            }
        }
        for i in &inds {
            l.indicators.remove(i);
        }
        true
    }

    /// Put the boxes of `name`'s indicators the user moved back on its side
    /// (one undo step). Returns whether any moved.
    pub fn reset_indicators(&mut self, name: &str) -> bool {
        let Some(c) = self.construct(name) else {
            return false;
        };
        let inds = c.indicators.clone();
        if !inds.iter().any(|i| self.indicator_moved(i)) {
            return false;
        }
        self.checkpoint();
        let l = self.layout_mut();
        for i in &inds {
            l.indicators.remove(i);
        }
        true
    }

    /// Lay the constructs out left to right by path depth (one undo
    /// step). Returns whether anything moved.
    pub fn auto_layout(&mut self) -> bool {
        self.checkpoint();
        let before = self.layout().positions.clone();
        self.layout_now();
        if self.layout().positions == before {
            self.forget_checkpoint();
            return false;
        }
        true
    }

    fn layout_now(&mut self) {
        let depth = self.depths();
        let max_depth = depth.values().copied().max().unwrap_or(0);
        let mut columns: Vec<Vec<String>> = vec![Vec::new(); max_depth + 1];
        for c in &self.model.constructs {
            columns[depth[&c.name]].push(c.name.clone());
        }
        let rows = columns.iter().map(Vec::len).max().unwrap_or(0);
        let mut positions = BTreeMap::new();
        for (d, col) in columns.iter().enumerate() {
            let offset = (rows - col.len()) as f64 * ROW_STEP / 2.0;
            for (i, name) in col.iter().enumerate() {
                positions.insert(
                    name.clone(),
                    [
                        FIRST_X + d as f64 * COL_STEP,
                        FIRST_Y + offset + i as f64 * ROW_STEP,
                    ],
                );
            }
        }
        // A path that skips a column (X → Y beside X → M → Y) would run
        // through the constructs it passes: lift that column above the line,
        // as mediators are usually drawn.
        for (d, col) in columns.iter().enumerate() {
            let x = FIRST_X + d as f64 * COL_STEP;
            let crossed = self.model.paths.iter().any(|p| {
                let (Some(&df), Some(&dt)) = (depth.get(&p.from), depth.get(&p.to)) else {
                    return false;
                };
                if !(df < d && d < dt) {
                    return false;
                }
                let (a, b) = (positions[&p.from], positions[&p.to]);
                let t = (x - a[0]) / (b[0] - a[0]);
                let y = a[1] + (b[1] - a[1]) * t;
                col.iter().any(|n| (positions[n][1] - y).abs() < RY + 20.0)
            });
            if crossed {
                for n in col {
                    if let Some(p) = positions.get_mut(n) {
                        p[1] -= ROW_STEP * 0.75;
                    }
                }
            }
        }
        self.layout_mut().positions = positions;
    }

    /// Each construct's depth: 0 when nothing points to it, else one more
    /// than its deepest predecessor's (the model is recursive; a cycle
    /// stops at the number of constructs).
    pub fn depths(&self) -> BTreeMap<String, usize> {
        let mut depth: BTreeMap<String, usize> = self
            .model
            .constructs
            .iter()
            .map(|c| (c.name.clone(), 0))
            .collect();
        let k = self.model.constructs.len();
        for _ in 0..k {
            let mut changed = false;
            let dims = self.model.constructs.iter().flat_map(|c| {
                c.dimensions
                    .iter()
                    .map(move |d| (d.clone(), c.name.clone()))
            });
            let edges: Vec<(String, String)> = self
                .model
                .paths
                .iter()
                .map(|p| (p.from.clone(), p.to.clone()))
                .chain(dims)
                .collect();
            for (from, to) in &edges {
                let (Some(&f), Some(&t)) = (depth.get(from), depth.get(to)) else {
                    continue;
                };
                if t <= f && f < k {
                    depth.insert(to.clone(), f + 1);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        depth
    }
}

/// CB-SEM (docs/decisions/0015-cb-sem.md): the estimator, its settings,
/// the two-headed arrows and the error and disturbance circles AMOS
/// draws.
impl Diagram {
    pub fn estimator(&self) -> Estimator {
        self.model.estimator
    }

    pub fn is_sem(&self) -> bool {
        self.model.estimator == Estimator::CbSem
    }

    /// Switch between PLS-SEM and CB-SEM (an undo step).
    pub fn set_estimator(&mut self, e: Estimator) -> bool {
        if self.model.estimator == e {
            return false;
        }
        self.checkpoint();
        self.model.estimator = e;
        if e == Estimator::CbSem && self.model.sem.is_none() {
            self.model.sem = Some(SemOptions {
                bootstrap: Some(Default::default()),
                ..Default::default()
            });
        }
        true
    }

    pub fn sem_options(&self) -> SemOptions {
        self.model.sem.clone().unwrap_or_default()
    }

    /// Change the CB-SEM settings (not an undo step).
    pub fn set_sem_options(&mut self, o: SemOptions) {
        self.model.sem = Some(o);
    }

    /// Whether a construct has a path pointing at it.
    /// A path points at it, or (CB-SEM) it is a dimension of a
    /// second-order construct.
    pub fn is_endogenous(&self, name: &str) -> bool {
        self.model.paths.iter().any(|p| p.to == name)
            || (self.is_sem()
                && self
                    .model
                    .constructs
                    .iter()
                    .any(|c| c.dimensions.iter().any(|d| d == name)))
    }

    pub fn has_covariance(&self, a: &str, b: &str) -> bool {
        self.model.covariances.iter().any(|c| c.joins(a, b))
    }

    /// A two-headed arrow between two indicators (a correlated error) or
    /// two constructs (exogenous with exogenous, endogenous with
    /// endogenous: their disturbances).
    pub fn add_covariance(&mut self, a: &str, b: &str) -> Result<(), EditError> {
        if a == b {
            return Err(EditError::BadCovariance);
        }
        let constructs = self.construct(a).is_some() && self.construct(b).is_some();
        let indicators = self.construct_of(a).is_some() && self.construct_of(b).is_some();
        if !(indicators || (constructs && self.is_endogenous(a) == self.is_endogenous(b))) {
            return Err(EditError::BadCovariance);
        }
        let implied =
            constructs && !self.is_endogenous(a) && self.sem_options().exogenous_covariances;
        if self.has_covariance(a, b) || implied {
            return Err(EditError::CovarianceExists);
        }
        self.checkpoint();
        self.model.covariances.push(Covariance::new(a, b));
        Ok(())
    }

    pub fn remove_covariance(&mut self, a: &str, b: &str) -> bool {
        if !self.has_covariance(a, b) {
            return false;
        }
        self.checkpoint();
        self.model.covariances.retain(|c| !c.joins(a, b));
        self.model.labels.remove(&format!("{a} <-> {b}"));
        self.model.labels.remove(&format!("{b} <-> {a}"));
        true
    }

    /// e1, e2, … for the indicators in the model's order (as the
    /// estimate names them).
    pub fn error_labels(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for c in &self.model.constructs {
            for i in &c.indicators {
                let n = out.len() + 1;
                out.entry(i.clone()).or_insert_with(|| format!("e{n}"));
            }
        }
        out
    }

    /// d1, d2, … for the endogenous constructs' disturbances.
    pub fn disturbance_labels(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for c in &self.model.constructs {
            if self.is_endogenous(&c.name) {
                let n = out.len() + 1;
                out.insert(c.name.clone(), format!("d{n}"));
            }
        }
        out
    }

    /// The side of its construct an indicator's box is on.
    fn box_side(&self, c: &Construct, name: &str, rect: &Rect) -> Side {
        if !self.indicator_moved(name) {
            return self.side(&c.name);
        }
        let (cx, cy) = self.position(&c.name);
        let (bx, by) = rect.center();
        let (dx, dy) = (bx - cx, (by - cy) * RX / RY);
        if dx.abs() >= dy.abs() {
            if dx < 0.0 { Side::Left } else { Side::Right }
        } else if dy < 0.0 {
            Side::Top
        } else {
            Side::Bottom
        }
    }

    /// The centre of an indicator's error circle: beyond its box, away
    /// from the construct.
    pub fn error_circle(&self, c: &Construct, name: &str, rect: &Rect) -> (f64, f64) {
        let (cx, cy) = rect.center();
        match self.box_side(c, name, rect) {
            Side::Left => (rect.x - E_GAP - ER, cy),
            Side::Right => (rect.x + rect.w + E_GAP + ER, cy),
            Side::Top => (cx, rect.y - E_GAP - ER),
            Side::Bottom => (cx, rect.y + rect.h + E_GAP + ER),
        }
    }

    /// The centre of an endogenous construct's disturbance circle (above
    /// it, or below when its indicators are above).
    pub fn disturbance_circle(&self, name: &str) -> Option<(f64, f64)> {
        let c = self.construct(name)?;
        if !self.is_endogenous(name)
            || c.interaction.is_some()
            || (c.is_higher_order() && !self.is_sem())
        {
            return None;
        }
        let (x, y) = self.position(name);
        let dy = RY + 2.0 * ER + 6.0;
        Some(if self.side(name) == Side::Top {
            (x + RX * 0.55, y + dy)
        } else {
            (x + RX * 0.55, y - dy)
        })
    }

    /// Where a covariance's end sits: `(centre, ellipse)`; a construct's
    /// ellipse (exogenous) or disturbance circle (endogenous), or an
    /// indicator's error circle.
    fn cov_end(&self, name: &str) -> Option<((f64, f64), bool)> {
        if self.construct(name).is_some() {
            return Some(match self.disturbance_circle(name) {
                Some(d) => (d, false),
                None => (self.position(name), true),
            });
        }
        let owner = self.construct_of(name)?;
        let c = self.construct(owner)?;
        let rect = self
            .indicator_boxes(c)
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, r)| r)?;
        Some((self.error_circle(c, name, &rect), false))
    }

    /// The direction a covariance between `a` and `b` should bulge
    /// toward: away from their indicators (constructs) or from their
    /// construct (errors of one construct); `None`: away from the
    /// diagram's middle.
    fn bulge_toward(&self, a: &str, b: &str) -> Option<(f64, f64)> {
        let dir = |s: Side| match s {
            Side::Left => (-1.0, 0.0),
            Side::Right => (1.0, 0.0),
            Side::Top => (0.0, -1.0),
            Side::Bottom => (0.0, 1.0),
        };
        match (self.construct(a), self.construct(b)) {
            (Some(_), Some(_)) => {
                if self.is_endogenous(a) {
                    return Some((0.0, -1.0));
                }
                let (sa, sb) = (self.side(a), self.side(b));
                (sa == sb).then(|| {
                    let d = dir(sa);
                    (-d.0, -d.1)
                })
            }
            _ => {
                let (oa, ob) = (self.construct_of(a)?, self.construct_of(b)?);
                if oa != ob {
                    return None;
                }
                let c = self.construct(oa)?;
                let rect = self
                    .indicator_boxes(c)
                    .into_iter()
                    .find(|(n, _)| n == a)
                    .map(|(_, r)| r)?;
                Some(dir(self.box_side(c, a, &rect)))
            }
        }
    }

    /// The two-headed arrows: exogenous constructs' (when they covary
    /// freely) and the model's `covariances`.
    pub fn covariance_curves(&self) -> Vec<CovCurve> {
        if !self.is_sem() {
            return Vec::new();
        }
        let mut pairs: Vec<(String, String, bool)> = Vec::new();
        if self.sem_options().exogenous_covariances {
            let exo: Vec<&str> = self
                .model
                .constructs
                .iter()
                .filter(|c| !self.is_endogenous(&c.name) && c.interaction.is_none())
                .map(|c| c.name.as_str())
                .collect();
            for (i, a) in exo.iter().enumerate() {
                for b in &exo[i + 1..] {
                    pairs.push(((*a).to_owned(), (*b).to_owned(), false));
                }
            }
        }
        for c in &self.model.covariances {
            if !pairs.iter().any(|(a, b, _)| c.joins(a, b)) {
                pairs.push((c.a.clone(), c.b.clone(), true));
            }
        }
        let n = self.model.constructs.len().max(1) as f64;
        let middle = self.model.constructs.iter().fold((0.0, 0.0), |m, c| {
            let p = self.position(&c.name);
            (m.0 + p.0 / n, m.1 + p.1 / n)
        });
        let mut out = Vec::new();
        for (a, b, explicit) in pairs {
            let (Some((pa, ea)), Some((pb, eb))) = (self.cov_end(&a), self.cov_end(&b)) else {
                continue;
            };
            let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
            let len = dx.hypot(dy).max(1.0);
            let normal = (-dy / len, dx / len);
            let mid = ((pa.0 + pb.0) / 2.0, (pa.1 + pb.1) / 2.0);
            let want = self
                .bulge_toward(&a, &b)
                .unwrap_or((mid.0 - middle.0, mid.1 - middle.1));
            let sign = if normal.0 * want.0 + normal.1 * want.1 >= 0.0 {
                1.0
            } else {
                -1.0
            };
            let bulge = (0.22 * len).clamp(24.0, 140.0) * sign;
            let ctrl = (mid.0 + normal.0 * bulge, mid.1 + normal.1 * bulge);
            let edge = |center: (f64, f64), ellipse: bool| {
                if ellipse {
                    ellipse_point(center, ctrl)
                } else {
                    let (ux, uy) = (ctrl.0 - center.0, ctrl.1 - center.1);
                    let l = ux.hypot(uy).max(1e-9);
                    (center.0 + ux / l * ER, center.1 + uy / l * ER)
                }
            };
            let (s, e) = (edge(pa, ea), edge(pb, eb));
            let points = (0..=24)
                .map(|k| {
                    let t = f64::from(k) / 24.0;
                    let u = 1.0 - t;
                    (
                        u * u * s.0 + 2.0 * u * t * ctrl.0 + t * t * e.0,
                        u * u * s.1 + 2.0 * u * t * ctrl.1 + t * t * e.1,
                    )
                })
                .collect();
            out.push(CovCurve {
                a,
                b,
                explicit,
                points,
            });
        }
        out
    }
}

/// The point where the line from `center` toward `toward` leaves the
/// ellipse (radii [`RX`], [`RY`]).
pub fn ellipse_point(center: (f64, f64), toward: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (toward.0 - center.0, toward.1 - center.1);
    let len = ((dx / RX).powi(2) + (dy / RY).powi(2)).sqrt();
    if len <= 1e-9 {
        return (center.0 + RX, center.1);
    }
    (center.0 + dx / len, center.1 + dy / len)
}

/// The distance from `p` to the segment `a`–`b`.
pub fn segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len2 = vx * vx + vy * vy;
    let t = if len2 <= 1e-12 {
        0.0
    } else {
        (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0)
    };
    let (qx, qy) = (a.0 + t * vx, a.1 + t * vy);
    ((p.0 - qx).powi(2) + (p.1 - qy).powi(2)).sqrt()
}

/// The two back corners of an arrowhead at `tip` pointing away from
/// `from`, `len` long.
pub fn arrow_head(from: (f64, f64), tip: (f64, f64), len: f64) -> [(f64, f64); 2] {
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let d = (dx * dx + dy * dy).sqrt().max(1e-9);
    let (ux, uy) = (dx / d, dy / d);
    let (bx, by) = (tip.0 - ux * len, tip.1 - uy * len);
    let w = len * 0.45;
    [(bx - uy * w, by + ux * w), (bx + uy * w, by - ux * w)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_owned()).collect()
    }

    #[std::prelude::v1::test]
    fn cb_sem_covariances_and_circles() {
        let mut d = Diagram::new("Model 1", "Data", "A1:H101");
        d.create_construct(&s(&["A1", "A2", "A3"]), None).unwrap();
        d.create_construct(&s(&["B1", "B2", "B3"]), None).unwrap();
        d.create_construct(&s(&["C1", "C2", "C3"]), None).unwrap();
        d.add_path("A", "C").unwrap();
        d.add_path("B", "C").unwrap();
        assert!(d.covariance_curves().is_empty(), "PLS draws none");
        assert!(d.set_estimator(Estimator::CbSem));
        assert!(d.is_sem());
        // Exogenous A and B covary on their own.
        let curves = d.covariance_curves();
        assert_eq!(curves.len(), 1);
        assert!(curves[0].joins("B", "A") && !curves[0].explicit);
        assert_eq!(d.add_covariance("A", "B"), Err(EditError::CovarianceExists));
        assert_eq!(d.add_covariance("A", "C"), Err(EditError::BadCovariance));
        d.add_covariance("A1", "A2").unwrap();
        assert_eq!(d.covariance_curves().len(), 2);
        assert_eq!(d.error_labels()["A2"], "e2");
        assert_eq!(d.error_labels()["C1"], "e7");
        assert_eq!(d.disturbance_labels()["C"], "d1");
        assert!(d.disturbance_circle("C").is_some());
        assert!(d.disturbance_circle("A").is_none());
        // The curve can be hit, and an error circle selects its indicator.
        let cv = d
            .covariance_curves()
            .into_iter()
            .find(|c| c.explicit)
            .unwrap();
        assert_eq!(
            d.hit(cv.middle()),
            Some(Hit::Covariance("A1".into(), "A2".into()))
        );
        let a = d.construct("A").unwrap().clone();
        let (name, rect) = d.indicator_boxes(&a).remove(0);
        assert_eq!(
            d.hit(d.error_circle(&a, &name, &rect)),
            Some(Hit::Indicator(name))
        );
        // Renames and deletions carry the covariances along.
        d.rename("A", "Alpha").unwrap();
        assert!(d.covariance_curves().iter().any(|c| c.joins("Alpha", "B")));
        assert!(d.remove_indicator("A1"));
        assert!(!d.has_covariance("A1", "A2"));
        d.add_covariance("B1", "B2").unwrap();
        assert!(d.delete_construct("B"));
        assert!(d.model.covariances.is_empty());
        // The JSON round-trips with the CB-SEM fields.
        let back = Diagram::from_json(&d.to_json()).unwrap();
        assert_eq!(back.model.estimator, Estimator::CbSem);
        assert!(d.bounds().is_some());
    }

    fn three() -> Diagram {
        let mut d = Diagram::new("Model 1", "Data", "A1:H101");
        d.create_construct(&s(&["IMAG1", "IMAG2"]), None).unwrap();
        d.create_construct(&s(&["CUSA1", "CUSA2", "CUSA3"]), None)
            .unwrap();
        d.create_construct(&s(&["CUSL1", "CUSL2"]), None).unwrap();
        d
    }

    #[std::prelude::v1::test]
    fn constructs_are_named_from_their_indicators() {
        let d = three();
        let names: Vec<&str> = d.model.constructs.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["IMAG", "CUSA", "CUSL"]);
        assert_eq!(d.suggest_name(&s(&["IMAG3"])), "IMAG 1");
        assert_eq!(d.suggest_name(&s(&["a", "b"])), "Construct 1");
        assert_eq!(d.suggest_name(&s(&["q_1", "q_2"])), "q");
        // Placed apart.
        let a = d.position("IMAG");
        let b = d.position("CUSA");
        assert!((a.0 - b.0).abs() > 100.0 || (a.1 - b.1).abs() > 100.0);
    }

    #[std::prelude::v1::test]
    fn indicators_move_between_constructs() {
        let mut d = three();
        d.add_indicators("IMAG", &s(&["CUSA3"])).unwrap();
        assert_eq!(
            d.construct("CUSA").unwrap().indicators,
            s(&["CUSA1", "CUSA2"])
        );
        assert_eq!(d.construct_of("CUSA3"), Some("IMAG"));
        assert!(d.remove_indicator("CUSA3"));
        assert_eq!(d.construct_of("CUSA3"), None);
        assert!(!d.remove_indicator("CUSA3"));
        assert_eq!(
            d.add_indicators("NOPE", &s(&["x"])),
            Err(EditError::NoConstruct("NOPE".into()))
        );
        assert_eq!(d.create_construct(&[], None), Err(EditError::NoIndicators));
    }

    #[std::prelude::v1::test]
    fn paths_refuse_loops_and_follow_renames() {
        let mut d = three();
        d.add_path("IMAG", "CUSA").unwrap();
        d.add_path("CUSA", "CUSL").unwrap();
        assert_eq!(d.add_path("CUSL", "IMAG"), Err(EditError::Cycle));
        assert_eq!(d.add_path("IMAG", "IMAG"), Err(EditError::SelfPath));
        assert_eq!(d.add_path("IMAG", "CUSA"), Err(EditError::PathExists));
        d.add_path("IMAG", "CUSL").unwrap();
        assert_eq!(
            d.rename("CUSA", "imag"),
            Err(EditError::NameTaken("imag".into()))
        );
        assert_eq!(d.rename("CUSA", "  "), Err(EditError::EmptyName));
        let at = d.position("CUSA");
        d.rename("CUSA", "Satisfaction").unwrap();
        assert!(d.has_path("IMAG", "Satisfaction"));
        assert!(d.has_path("Satisfaction", "CUSL"));
        assert_eq!(d.position("Satisfaction"), at);
        assert!(d.remove_path("IMAG", "CUSL"));
        assert!(!d.remove_path("IMAG", "CUSL"));
        assert!(d.delete_construct("Satisfaction"));
        assert!(d.model.paths.is_empty());
        assert!(!d.layout().positions.contains_key("Satisfaction"));
    }

    #[std::prelude::v1::test]
    fn undo_and_redo_every_edit() {
        let mut d = three();
        let start = d.model.clone();
        d.add_path("IMAG", "CUSA").unwrap();
        assert!(d.set_measurement("IMAG", Measurement::Composite));
        assert!(!d.set_measurement("IMAG", Measurement::Composite));
        d.rename("CUSL", "LOY").unwrap();
        assert!(d.undo());
        assert!(d.construct("CUSL").is_some());
        assert!(d.undo());
        assert_eq!(
            d.construct("IMAG").unwrap().measurement,
            Measurement::Reflective
        );
        assert!(d.undo());
        assert_eq!(d.model, start);
        assert!(d.redo() && d.redo() && d.redo());
        assert!(d.construct("LOY").is_some());
        assert!(!d.redo());
        // A new edit drops the redo steps.
        d.undo();
        d.delete_construct("IMAG");
        assert!(!d.can_redo());
    }

    #[std::prelude::v1::test]
    fn auto_layout_goes_left_to_right_by_depth() {
        let mut d = three();
        d.create_construct(&s(&["QUAL1", "QUAL2"]), None).unwrap();
        d.add_path("IMAG", "CUSA").unwrap();
        d.add_path("QUAL", "CUSA").unwrap();
        d.add_path("CUSA", "CUSL").unwrap();
        d.add_path("IMAG", "CUSL").unwrap();
        // Scatter, then lay out.
        d.move_construct("CUSL", (5.0, 5.0));
        assert!(d.auto_layout());
        let x = |n: &str| d.position(n).0;
        let y = |n: &str| d.position(n).1;
        assert_eq!(x("IMAG"), x("QUAL"));
        assert!(x("IMAG") < x("CUSA") && x("CUSA") < x("CUSL"));
        assert_ne!(y("IMAG"), y("QUAL"));
        // CUSA is centred against its column's neighbours.
        assert_eq!(y("CUSA"), (y("IMAG") + y("QUAL")) / 2.0);
        // Laying out again changes nothing (and isn't an undo step).
        let steps = d.undo.len();
        assert!(!d.auto_layout());
        assert_eq!(d.undo.len(), steps);
        assert!(d.undo());
        assert_eq!(d.position("CUSL"), (5.0, 5.0));
        // A mediator is lifted off the direct path it would sit on.
        let mut m = three();
        m.add_path("IMAG", "CUSA").unwrap();
        m.add_path("CUSA", "CUSL").unwrap();
        m.add_path("IMAG", "CUSL").unwrap();
        m.auto_layout();
        assert_eq!(m.position("IMAG").1, m.position("CUSL").1);
        assert!(m.position("CUSA").1 < m.position("IMAG").1 - 2.0 * RY);
        // Indicators: left of sources, above middles, right of ends.
        assert_eq!(d.side("IMAG"), Side::Left);
        assert_eq!(d.side("CUSA"), Side::Top);
        assert_eq!(d.side("CUSL"), Side::Right);
    }

    #[std::prelude::v1::test]
    fn geometry_and_hits() {
        let mut d = three();
        d.add_path("IMAG", "CUSA").unwrap();
        d.move_construct("IMAG", (300.0, 200.0));
        d.move_construct("CUSA", (700.0, 200.0));
        let ((x1, y1), (x2, y2)) = d.path_line("IMAG", "CUSA");
        assert_eq!((x1, y1), (300.0 + RX, 200.0));
        assert_eq!((x2, y2), (700.0 - RX, 200.0));
        assert_eq!(d.hit((300.0, 200.0)), Some(Hit::Construct("IMAG".into())));
        assert_eq!(
            d.hit((500.0, 203.0)),
            Some(Hit::Path("IMAG".into(), "CUSA".into()))
        );
        assert_eq!(d.hit((500.0, 260.0)), None);
        let c = d.construct("IMAG").unwrap().clone();
        let boxes = d.indicator_boxes(&c);
        assert_eq!(boxes.len(), 2);
        // Left of IMAG, stacked and centred on it.
        assert!(boxes[0].1.x + IND_W < 300.0 - RX);
        assert_eq!((boxes[0].1.y + boxes[1].1.y + IND_H) / 2.0, 200.0);
        assert_eq!(
            d.hit(boxes[1].1.center()),
            Some(Hit::Indicator("IMAG2".into()))
        );
        let (a, b) = d.indicator_link(&c, &boxes[0].1);
        assert!((a.0 - (boxes[0].1.x + IND_W)).abs() < 1e-9);
        assert!(((b.0 - 300.0) / RX).powi(2) + ((b.1 - 200.0) / RY).powi(2) - 1.0 < 1e-9);
        let [l, r] = arrow_head((0.0, 0.0), (10.0, 0.0), 10.0);
        assert_eq!(l.0, 0.0);
        assert_eq!(r.0, 0.0);
        assert!(l.1 > 0.0 && r.1 < 0.0);
        let (w, h) = d.extent();
        assert!(w > 700.0 + RX && h > 200.0);
    }

    #[std::prelude::v1::test]
    fn many_indicators_are_staggered_without_overlaps() {
        let mut d = Diagram::new("M", "Data", "A1:Z100");
        let names: Vec<String> = (1..=10).map(|i| format!("Q{i}")).collect();
        d.create_construct(&names, Some((400.0, 300.0))).unwrap();
        let c = d.construct("Q").unwrap().clone();
        for side in [Side::Left, Side::Right, Side::Top, Side::Bottom] {
            d.set_side("Q", Some(side));
            let boxes = d.indicator_boxes(&c);
            for (i, (_, a)) in boxes.iter().enumerate() {
                for (_, b) in &boxes[i + 1..] {
                    assert!(!a.overlaps(b, 4.0), "{side:?}: {a:?} {b:?}");
                }
                // Clear of the ellipse's box.
                let e = Rect {
                    x: 400.0 - RX,
                    y: 300.0 - RY,
                    w: 2.0 * RX,
                    h: 2.0 * RY,
                };
                assert!(!a.overlaps(&e, 10.0), "{side:?}: {a:?}");
            }
            let all = boxes
                .iter()
                .map(|(_, r)| *r)
                .reduce(|a, b| a.union(&b))
                .unwrap();
            match side {
                // Half of one column of ten (10 × 22 + 9 × 8 = 292), and the
                // two columns' loadings apart.
                Side::Left | Side::Right => {
                    assert!(all.h < 200.0, "{all:?}");
                    let p0 = d.loading_point(&c, 0, &boxes[0].1);
                    let p1 = d.loading_point(&c, 1, &boxes[1].1);
                    assert!((p0.0 - p1.0).abs() > 45.0, "{side:?} {p0:?} {p1:?}");
                }
                // One row above or below.
                Side::Top | Side::Bottom => {
                    assert!(all.h < IND_H + 1.0, "{all:?}");
                }
            }
        }
        // Seven stay in one column.
        let mut d = three();
        d.create_construct(&s(&["a1", "a2", "a3", "a4", "a5", "a6", "a7"]), None)
            .unwrap();
        let c = d.construct("a").unwrap().clone();
        let xs: HashSet<i64> = d
            .indicator_boxes(&c)
            .iter()
            .map(|(_, r)| r.x as i64)
            .collect();
        assert_eq!(xs.len(), 1);
    }

    #[std::prelude::v1::test]
    fn indicators_move_and_change_sides() {
        let mut d = three();
        d.add_path("IMAG", "CUSA").unwrap();
        d.move_construct("IMAG", (300.0, 200.0));
        assert_eq!(d.side("IMAG"), Side::Left);
        assert!(d.set_side("IMAG", Some(Side::Bottom)));
        assert!(!d.set_side("IMAG", Some(Side::Bottom)));
        let c = d.construct("IMAG").unwrap().clone();
        let boxes = d.indicator_boxes(&c);
        assert!(boxes.iter().all(|(_, r)| r.y > 200.0 + RY));
        // A moved box keeps its place against its construct.
        d.checkpoint();
        d.move_indicator("IMAG1", (100.0, 100.0));
        assert!(d.indicator_moved("IMAG1"));
        let r = d.indicator_boxes(&c)[0].1;
        assert_eq!(r.center(), (100.0, 100.0));
        d.move_construct("IMAG", (350.0, 260.0));
        let r = d.indicator_boxes(&c)[0].1;
        assert_eq!(r.center(), (150.0, 160.0));
        // Its link leaves the box on the side facing the construct.
        let (a, _) = d.indicator_link(&c, &r);
        assert!((a.1 - (r.y + r.h)).abs() < 1e-9);
        // Renames keep the side; resets and new sides drop moved boxes.
        d.rename("IMAG", "Image").unwrap();
        assert_eq!(d.side_chosen("Image"), Some(Side::Bottom));
        assert!(d.reset_indicators("Image"));
        assert!(!d.indicator_moved("IMAG1"));
        assert!(!d.reset_indicators("Image"));
        d.move_indicator("IMAG2", (0.0, 0.0));
        assert!(d.set_side("Image", None));
        assert!(!d.indicator_moved("IMAG2"));
        assert_eq!(d.side("Image"), Side::Left);
        // Moving an indicator to another construct forgets its place.
        d.move_indicator("IMAG2", (0.0, 0.0));
        d.add_indicators("CUSA", &s(&["IMAG2"])).unwrap();
        assert!(!d.indicator_moved("IMAG2"));
        // Undo brings the side back.
        d.set_side("CUSA", Some(Side::Right));
        assert!(d.undo());
        assert_eq!(d.side_chosen("CUSA"), None);
        let b = d.bounds().unwrap();
        let (w, h) = d.extent();
        assert!(b.x + b.w <= w && b.y + b.h <= h);
        assert_eq!(Diagram::new("x", "s", "A1").bounds(), None);
    }

    #[std::prelude::v1::test]
    fn interactions_and_higher_order_constructs() {
        let mut d = three();
        let names: Vec<String> = d.model.constructs.iter().map(|c| c.name.clone()).collect();
        let (x, m, y) = (&names[0], &names[1], &names[2]);
        let it = d.add_interaction(x, y, m).unwrap();
        assert!(d.has_path(&it, y) && d.has_path(m, y));
        assert!(d.set_interaction_method(&it, InteractionMethod::ProductIndicator));
        d.rename(m, "Mod").unwrap();
        let c = d.construct(&it).unwrap();
        assert_eq!(c.interaction.as_ref().unwrap().of[1], "Mod");
        // Deleting a part deletes the term.
        d.delete_construct("Mod");
        assert!(d.construct(&it).is_none());
        assert!(!d.model.paths.iter().any(|p| p.from == it));
        let h = d.create_higher_order(None);
        assert!(d.is_higher_order(&h));
        assert_eq!(d.dimension_candidates(&h).len(), 2);
        assert!(d.toggle_dimension(&h, x));
        assert!(d.toggle_dimension(&h, y));
        assert_eq!(d.dimension_links().len(), 2);
        assert!(d.set_higher_order(&h, HigherOrder::RepeatedIndicators));
        assert!(d.undo());
        assert_eq!(
            d.construct(&h).unwrap().higher_order,
            Some(HigherOrder::TwoStage)
        );
        assert!(d.toggle_dimension(&h, y));
        assert_eq!(d.construct(&h).unwrap().dimensions, vec![x.clone()]);
    }

    #[std::prelude::v1::test]
    fn quadratic_effects() {
        let mut d = three();
        let names: Vec<String> = d.model.constructs.iter().map(|c| c.name.clone()).collect();
        let (x, y) = (&names[0], &names[2]);
        let q = d.add_quadratic(x, y).unwrap();
        assert_eq!(q, format!("{x}²"));
        let it = d.construct(&q).unwrap().interaction.clone().unwrap();
        assert_eq!(it.of, [x.clone(), x.clone()]);
        assert!(d.has_path(&q, y) && d.has_path(x, y));
        d.rename(x, "Xr").unwrap();
        assert_eq!(
            d.construct(&q).unwrap().interaction.as_ref().unwrap().of,
            ["Xr".to_owned(), "Xr".to_owned()]
        );
        assert!(d.add_quadratic(y, y).is_err());
    }

    #[std::prelude::v1::test]
    fn cross_loadings_and_labels() {
        let mut d = three();
        d.set_estimator(Estimator::CbSem);
        // No implied two-headed arrows over the line.
        d.set_sem_options(SemOptions {
            exogenous_covariances: false,
            ..Default::default()
        });
        let owner = d.construct_of("CUSA1").unwrap().to_owned();
        let other = d
            .model
            .constructs
            .iter()
            .find(|c| c.name != owner)
            .unwrap()
            .name
            .clone();
        assert!(d.cross_candidates("CUSA1").contains(&other));
        assert!(d.add_cross_loading(&other, "CUSA1"));
        assert!(!d.add_cross_loading(&other, "CUSA1"), "only once");
        // The box is drawn once, by its first construct.
        let boxes: usize = d
            .model
            .constructs
            .iter()
            .map(|c| {
                d.indicator_boxes(c)
                    .iter()
                    .filter(|(n, _)| n == "CUSA1")
                    .count()
            })
            .sum();
        assert_eq!(boxes, 1);
        let cross = d.cross_loadings();
        assert_eq!(cross.len(), 1);
        let (a, b) = d.cross_line(&cross[0].0, &cross[0].2);
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        assert_eq!(
            d.hit(mid),
            Some(Hit::CrossLoading(other.clone(), "CUSA1".to_owned()))
        );
        // Labels: set, shown, follow a rename, go with the cross-loading.
        let hit = Hit::CrossLoading(other.clone(), "CUSA1".to_owned());
        assert!(d.set_label(&hit, "a"));
        assert_eq!(d.label(&hit), "a");
        assert_eq!(
            d.label_chips()
                .loadings
                .get(&(other.clone(), "CUSA1".to_owned())),
            Some(&("a".to_owned(), false))
        );
        d.rename(&other, "Renamed").unwrap();
        assert_eq!(
            d.model.labels.get("Renamed -> CUSA1").map(String::as_str),
            Some("a")
        );
        assert!(d.remove_cross_loading("Renamed", "CUSA1"));
        assert!(d.model.labels.is_empty());
        assert!(d.undo());
        assert_eq!(d.model.labels.len(), 1);
    }

    #[std::prelude::v1::test]
    fn unmarked_cross_loading_box_goes_to_its_namesakes() {
        // A model from `kantor sem` or the AI: S3 listed under Q first.
        let d = Diagram::from_json(
            r#"{"estimator": "cb_sem", "constructs": [
                {"name": "Q", "indicators": ["Q1", "Q2", "Q3", "S3"]},
                {"name": "S", "indicators": ["S1", "S2", "S3"]}]}"#,
        )
        .unwrap();
        assert_eq!(d.construct_of("S3"), Some("S"));
        assert_eq!(d.construct_of("Q1"), Some("Q"));
        let cross = d.cross_loadings();
        assert_eq!(cross.len(), 1);
        assert_eq!((cross[0].0.as_str(), cross[0].1.as_str()), ("Q", "S3"));
    }

    #[std::prelude::v1::test]
    fn json_round_trip_keeps_the_layout() {
        let mut d = three();
        d.add_path("IMAG", "CUSA").unwrap();
        d.set_measurement("CUSL", Measurement::Composite);
        d.set_one_tailed(true);
        d.move_construct("IMAG", (111.0, 222.0));
        d.set_side("CUSA", Some(Side::Bottom));
        d.move_indicator("CUSL1", (500.0, 90.0));
        let text = d.to_json();
        let back = Diagram::from_json(&text).unwrap();
        assert_eq!(back.model, d.model);
        assert_eq!(back.position("IMAG"), (111.0, 222.0));
        assert_eq!(back.side_chosen("CUSA"), Some(Side::Bottom));
        assert!(back.indicator_moved("CUSL1"));
        assert!(text.contains("\"sides\"") && text.contains("\"bottom\""));
        assert!(back.one_tailed());
        assert_eq!(back.data_ref(), (Some("Data"), Some("A1:H101")));
        assert_eq!(back.name(), "Model 1");
        assert_eq!(back.options().bootstrap.unwrap().samples, 5000);
        // A model written by hand (no layout) is laid out on opening.
        let bare = r#"{"constructs":[{"name":"X","indicators":["x1"]},{"name":"Y","indicators":["y1"]}],"paths":[["X","Y"]]}"#;
        let d = Diagram::from_json(bare).unwrap();
        assert!(d.position("X").0 < d.position("Y").0);
        assert!(Diagram::from_json("{\"constructs\": 3}").is_err());
    }
}
