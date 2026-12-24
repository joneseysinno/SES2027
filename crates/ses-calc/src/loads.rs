//! One named load that carries several load types.
//!
//! A beam, a wall, or a footing used to ask for each type on its own line
//! (dead, then live, then wind). The sheet now asks for a load — a building
//! surface, a diaphragm wall line, or a label the engineer types — and the
//! types hang off that load. Magnitudes keep the unit they were entered in
//! (`psf` from a building surface, `lb` from a diaphragm line, or the sheet's
//! own unit). [`in_unit`] turns one into another with the load's tributary
//! width and the member span.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One magnitude on a [`TypedLoad`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseAmount {
    /// `dead`, `live`, `roof_live`, `snow`, `ice`, `rain`, `wind`, `seismic`, `earth`.
    pub load: String,
    #[serde(default)]
    pub value: f64,
    /// Where the row's load tapers: what `value` has become at the row's To
    /// end. `None`: it stays the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    /// Unit `value` is stored in. Empty means the sheet's unit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
}

impl CaseAmount {
    pub fn new(load: &str, value: f64, unit: &str) -> Self {
        Self {
            load: load.into(),
            value,
            to: None,
            unit: unit.into(),
        }
    }
}

/// Where a load's magnitudes came from.
pub fn source_entered() -> &'static str {
    "entered"
}
pub fn source_building() -> &'static str {
    "building"
}
pub fn source_diaphragm() -> &'static str {
    "diaphragm"
}

/// A named load: a label, where it came from, and a magnitude per type.
///
/// `source` is [`source_entered`], [`source_building`], or [`source_diaphragm`].
/// Empty is entered. A building load names `surface_id`. A diaphragm load
/// names `diaphragm_id` and the wall `line`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct TypedLoad {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// The row comes from the drawing (ADR 0164): it is written again each
    /// time the sheet reads the drawing. Rows an engineer adds are kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drawn: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub surface_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub diaphragm_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    /// Tributary width, ft. Pressure times this width is a line load.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width_ft: f64,
    /// What tapers from From to To: [`TAPER_WIDTH`], [`TAPER_LOAD`], or empty
    /// for a uniform load. Read it with [`taper_of`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub taper: String,
    /// The tributary width at To, ft, when the width tapers. `None`: the
    /// same as `width_ft`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_to_ft: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<CaseAmount>,
    /// Height above the base, when the sheet places a force on a wall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_ft: Option<f64>,
    /// `WallTop` or `Backfill` on a retaining wall.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub place: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_ft: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_ft: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_ft: Option<f64>,
}

/// Where a method takes the load rows the drawing works out.
pub const DRAWN_LOADS: &str = "/drawn_loads";

/// A drawn row that is gone, with a typed one after it.
const GONE: &str = "No longer drawn";

/// Put the drawing's rows in the list at `path`, in place of the ones it
/// gave before. Rows an engineer added stay where they are, because an
/// expression typed in one goes by its place (`/loads/2/dead`): a drawn row
/// that is gone is left blank when a typed one follows it.
pub fn put_drawn(input: &mut Value, path: &str, rows: Value) -> bool {
    let Value::Array(rows) = rows else { return false };
    let is_drawn = |r: &Value| r.get("drawn").and_then(Value::as_bool).unwrap_or(false);
    let mut out = input.pointer(path).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut new = rows.into_iter();
    for r in out.iter_mut().filter(|r| is_drawn(r)) {
        *r = new.next().unwrap_or_else(|| serde_json::json!({ "label": GONE, "drawn": true }));
    }
    out.extend(new);
    while out.last().is_some_and(|r| is_drawn(r) && r.get("label").and_then(Value::as_str) == Some(GONE)) {
        out.pop();
    }
    crate::schema::set(input, path, Value::Array(out))
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

impl TypedLoad {
    pub fn entered(label: &str) -> Self {
        Self {
            label: label.into(),
            source: source_entered().into(),
            ..Self::default()
        }
    }

    pub fn is_entered(&self) -> bool {
        self.source.is_empty() || self.source == source_entered()
    }

    pub fn amount(&self, load: &str) -> Option<&CaseAmount> {
        self.cases.iter().find(|c| c.load == load)
    }

    /// Set the magnitude of `load`. A type the row does not carry yet is
    /// added, unless it is zero.
    pub fn set_amount(&mut self, load: &str, value: f64, unit: &str) {
        if let Some(c) = self.cases.iter_mut().find(|c| c.load == load) {
            c.value = value;
            c.unit = unit.into();
        } else if value != 0.0 {
            self.cases.push(CaseAmount::new(load, value, unit));
        }
    }

    /// The magnitude of `load` in `unit`, using this load's width and `span_ft`.
    pub fn in_unit(&self, load: &str, unit: &str, span_ft: f64) -> f64 {
        let Some(c) = self.amount(load) else {
            return 0.0;
        };
        in_unit(c.value, &c.unit, unit, self.width_ft, span_ft)
    }

    /// The magnitude of `load` at the row's To end, in `unit`: the same as
    /// [`Self::in_unit`] unless the row tapers.
    pub fn in_unit_at_to(&self, load: &str, unit: &str, span_ft: f64) -> f64 {
        let Some(c) = self.amount(load) else {
            return 0.0;
        };
        let taper = taper_of(self);
        let value = c.to.filter(|_| taper == TAPER_LOAD).unwrap_or(c.value);
        in_unit(value, &c.unit, unit, self.width_at_to(), span_ft)
    }

    /// The tributary width at the row's To end, ft.
    pub fn width_at_to(&self) -> f64 {
        self.width_to_ft.filter(|_| taper_of(self) == TAPER_WIDTH).unwrap_or(self.width_ft)
    }

    /// Set what `load` has become at the To end. `None`: the same as at
    /// From. A type the row does not carry yet starts from zero.
    pub fn set_amount_to(&mut self, load: &str, to: Option<f64>, unit: &str) {
        if self.amount(load).is_none() && to.is_some() {
            self.cases.push(CaseAmount::new(load, 0.0, unit));
        }
        if let Some(c) = self.cases.iter_mut().find(|c| c.load == load) {
            c.to = to;
        }
    }
}

/// A magnitude column of a [`LoadList`]: the load type (`dead`), its short
/// label (`D`) and the unit it is typed in. No unit: the row's own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadColumn {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
}

/// What a row of a [`LoadList`] goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RowRule {
    /// Every row is the same; each column has its unit.
    #[default]
    Same,
    /// Each row is an area (psf), line (plf) or point load (lb), and uses
    /// only the columns that kind has ([`kind_of`]).
    Kind,
    /// Each row acts on the wall top (plf) or on the backfill (psf).
    Place,
}

/// A list of [`TypedLoad`]s in a method's input, described as data: where
/// it is, its magnitude columns and their units.
///
/// The screen draws its table from this and the expressions are worked with
/// it, on the page and on the server alike. A cell goes by the path
/// `/loads/2/dead`: list, row, column. The column is a load type, or
/// `width`, `x`, `from`, `to`, `height`. A row that tapers has a second
/// number, at its To end: `width_to`, `dead_to` ([`at_to`]). That is a name for the cell, not a
/// place in the JSON, where a row keeps its magnitudes as a list of cases
/// ([`LoadList::cell`] finds it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadList {
    pub path: String,
    pub label: String,
    pub columns: Vec<LoadColumn>,
    #[serde(default)]
    pub rows: RowRule,
    /// A row may taper from From to To ([`TypedLoad::taper`]). Only for a
    /// method that reads both ends.
    #[serde(default)]
    pub tapers: bool,
    /// `height` is how far the load runs, not how high it acts: a
    /// tributary area is width × length.
    #[serde(default)]
    pub runs: bool,
}

/// One number of a load row.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadCell {
    pub unit: String,
    /// The number stored now, in `unit`. `None`: blank, or kept in another
    /// unit.
    pub value: Option<f64>,
}

impl LoadList {
    /// `columns` are (load type, label), all typed in `unit`.
    pub fn new(path: &str, label: &str, unit: &str, columns: &[(&str, &str)]) -> Self {
        Self {
            path: path.into(),
            label: label.into(),
            columns: columns
                .iter()
                .map(|(id, label)| LoadColumn { id: (*id).into(), label: (*label).into(), unit: unit.into() })
                .collect(),
            rows: RowRule::Same,
            tapers: false,
            runs: false,
        }
    }

    /// Each row is an area, `height` its length.
    pub fn runs(mut self) -> Self {
        self.runs = true;
        self
    }

    /// The method reads loads that taper.
    pub fn tapers(mut self) -> Self {
        self.tapers = true;
        self
    }

    /// Rows take their unit, and which columns they use, from `rule`.
    pub fn rows(mut self, rule: RowRule) -> Self {
        self.rows = rule;
        self
    }

    /// The column `id` typed in its own unit.
    pub fn unit(mut self, id: &str, unit: &str) -> Self {
        if let Some(c) = self.columns.iter_mut().find(|c| c.id == id) {
            c.unit = unit.into();
        }
        self
    }

    /// The unit a magnitude of `load` is shown and typed in: the column's,
    /// else the row's own.
    pub fn magnitude_unit<'a>(&self, load: &TypedLoad, column: &'a LoadColumn) -> &'a str {
        if !column.unit.is_empty() {
            return &column.unit;
        }
        match self.rows {
            RowRule::Kind => kind_unit(kind_of(load)),
            RowRule::Place | RowRule::Same => place_unit(&load.place),
        }
    }

    /// Whether `load` has a number of its own in the column `col`. A linked
    /// row's magnitudes are its source's.
    pub fn uses(&self, load: &TypedLoad, col: &str) -> bool {
        let kind = (self.rows == RowRule::Kind).then(|| kind_of(load));
        match col {
            "width" => kind.is_none_or(|k| k == "area"),
            "width_to" => self.tapers && taper_of(load) == TAPER_WIDTH,
            "x" => kind.is_none_or(|k| k == "point"),
            "from" | "to" => kind.is_none_or(|k| k != "point"),
            "height" => true,
            id => {
                let tapered = self.tapers && taper_of(load) == TAPER_LOAD;
                let id = if tapered { id.strip_suffix(AT_TO).unwrap_or(id) } else { id };
                load.is_entered() && self.columns.iter().any(|c| c.id == id)
            }
        }
    }

    /// The number of `load` in the column `col`, or `None` when the row has
    /// none of its own there.
    pub fn cell(&self, load: &TypedLoad, col: &str) -> Option<LoadCell> {
        if !self.uses(load, col) {
            return None;
        }
        let ft = |value: Option<f64>| Some(LoadCell { unit: "ft".into(), value });
        match col {
            "width" => ft(Some(load.width_ft)),
            "width_to" => ft(load.width_to_ft),
            "x" => ft(load.x_ft),
            "from" => ft(load.from_ft),
            "to" => ft(load.to_ft),
            "height" => ft(load.height_ft),
            id if self.end_of(id).is_some() => {
                let column = self.end_of(id)?;
                let unit = self.magnitude_unit(load, column);
                let value = load.amount(&column.id).and_then(|c| c.to.filter(|_| c.unit.is_empty() || c.unit == unit));
                Some(LoadCell { unit: unit.into(), value })
            }
            id => {
                let unit = self.magnitude_unit(load, self.columns.iter().find(|c| c.id == id)?);
                let value = match load.amount(id) {
                    None => Some(0.0),
                    Some(c) => (c.unit.is_empty() || c.unit == unit).then_some(c.value),
                };
                Some(LoadCell { unit: unit.into(), value })
            }
        }
    }

    /// Write `value` (in the cell's unit) into the column `col` of `load`.
    /// Answers the field of the row's JSON that changed, with what it holds
    /// now.
    pub fn write(&self, load: &mut TypedLoad, col: &str, value: f64) -> Option<(&'static str, Value)> {
        let unit = self.cell(load, col)?.unit;
        let v = Value::from(value);
        Some(match col {
            "width" => {
                load.width_ft = value;
                ("width_ft", v)
            }
            "width_to" => {
                load.width_to_ft = Some(value);
                ("width_to_ft", v)
            }
            "x" => {
                load.x_ft = Some(value);
                ("x_ft", v)
            }
            "from" => {
                load.from_ft = Some(value);
                ("from_ft", v)
            }
            "to" => {
                load.to_ft = Some(value);
                ("to_ft", v)
            }
            "height" => {
                load.height_ft = Some(value);
                ("height_ft", v)
            }
            id => {
                match self.end_of(id) {
                    Some(c) => load.set_amount_to(&c.id, Some(value), &unit),
                    None => load.set_amount(id, value, &unit),
                }
                ("cases", serde_json::to_value(&load.cases).ok()?)
            }
        })
    }

    /// The magnitude column whose To end `col` is (`dead_to`).
    fn end_of(&self, col: &str) -> Option<&LoadColumn> {
        let id = col.strip_suffix(AT_TO)?;
        self.columns.iter().find(|c| c.id == id)
    }

    /// The header of the column `col`, for a message.
    pub fn column_label(&self, col: &str) -> String {
        match self.end_of(col) {
            Some(c) => format!("{} at To", c.label),
            None if col == "width_to" => "width at To".into(),
            None => self.columns.iter().find(|c| c.id == col).map_or(col, |c| c.label.as_str()).to_string(),
        }
    }
}

/// The tributary width runs from `width_ft` to `width_to_ft`: a hip, a wall
/// at an angle to the beam. The pressures stay.
pub const TAPER_WIDTH: &str = "width";
/// Each magnitude runs from its `value` to its `to`: drifted snow, a gable
/// wall, soil on a slope.
pub const TAPER_LOAD: &str = "load";

/// Ends the name of a column's second number, at the row's To end.
pub const AT_TO: &str = "_to";

/// The column of `col`'s value at the row's To end.
pub fn at_to(col: &str) -> String {
    format!("{col}{AT_TO}")
}

/// What tapers in `load`: [`TAPER_WIDTH`] (an area load only),
/// [`TAPER_LOAD`], or nothing. A point load has no length to taper over.
pub fn taper_of(load: &TypedLoad) -> &'static str {
    match (kind_of(load), load.taper.as_str()) {
        ("area", TAPER_WIDTH) => TAPER_WIDTH,
        ("area" | "line", TAPER_LOAD) => TAPER_LOAD,
        _ => "",
    }
}

/// What a row of a [`RowRule::Kind`] list is, `area`, `line` or `point`:
/// its own choice, else read from it.
pub fn kind_of(load: &TypedLoad) -> &'static str {
    if load.x_ft.is_some() {
        return "point";
    }
    match load.place.as_str() {
        "area" => "area",
        "line" => "line",
        _ if load.width_ft > 0.0 || load.cases.iter().any(|c| c.unit == "psf") => "area",
        _ => "line",
    }
}

pub fn kind_unit(kind: &str) -> &'static str {
    match kind {
        "area" => "psf",
        "point" => "lb",
        _ => "plf",
    }
}

pub fn place_unit(place: &str) -> &'static str {
    if place == "Backfill" { "psf" } else { "plf" }
}

/// Convert `value` from `from` into `to`.
///
/// `width_ft` is the tributary width. `span_ft` is the member length a force
/// is spread over (or the wall length a pressure acts along). An empty `from`
/// means the value is already in `to`.
pub fn in_unit(value: f64, from: &str, to: &str, width_ft: f64, span_ft: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let from = if from.is_empty() { to } else { from };
    if from == to {
        return value;
    }
    match (from, to) {
        ("psf", "plf") => value * width_ft,
        ("psf", "lb") => value * width_ft * span_ft,
        ("psf", "kips") => value * width_ft * span_ft / 1000.0,
        ("plf", "psf") => {
            if width_ft > 0.0 {
                value / width_ft
            } else {
                0.0
            }
        }
        ("plf", "lb") => value * span_ft,
        ("plf", "kips") => value * span_ft / 1000.0,
        ("lb", "kips") => value / 1000.0,
        ("kips", "lb") => value * 1000.0,
        ("lb", "plf") => {
            let len = if span_ft > 0.0 { span_ft } else { width_ft };
            if len > 0.0 { value / len } else { 0.0 }
        }
        ("kips", "plf") => in_unit(value * 1000.0, "lb", "plf", width_ft, span_ft),
        ("lb", "psf") => {
            let len = if span_ft > 0.0 { span_ft } else { width_ft };
            if len > 0.0 && width_ft > 0.0 {
                value / len / width_ft
            } else {
                0.0
            }
        }
        ("kips", "psf") => in_unit(value * 1000.0, "lb", "psf", width_ft, span_ft),
        _ => value,
    }
}

/// Strength-level forces, lb, at one wall line of a wood-diaphragm result.
#[derive(Debug, Clone, PartialEq)]
pub struct LineForces {
    pub wind_lb: f64,
    pub seismic_lb: f64,
    pub earth_lb: f64,
    pub note: String,
}

/// Read one wall line out of a diaphragm result, or out of a map of results
/// keyed by calc id (`docs` is either the result or `{ id: result }`).
pub fn line_forces(docs: &Value, diaphragm_id: &str, line: &str) -> Result<LineForces, String> {
    let doc = resolve_doc(docs, diaphragm_id)
        .ok_or_else(|| "No diaphragm run is linked.".to_string())?;
    let lines = doc
        .get("lines")
        .and_then(Value::as_array)
        .ok_or_else(|| "The linked diaphragm has no wall lines.".to_string())?;
    let label = line.trim();
    let (index, line_v) = lines
        .iter()
        .enumerate()
        .find(|(_, l)| l.get("label").and_then(Value::as_str) == Some(label))
        .ok_or_else(|| format!("Wall line \"{label}\" is not on the linked diaphragm."))?;
    let wind = line_v.get("wind_lb").and_then(Value::as_f64).unwrap_or(0.0);
    let seismic = line_v.get("seismic_lb").and_then(Value::as_f64).unwrap_or(0.0);
    let earth = earth_lb(doc, index);
    if wind == 0.0 && seismic == 0.0 && earth == 0.0 {
        let reaction = line_v
            .get("reaction_lb")
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .abs();
        let governing = line_v.get("governing").and_then(Value::as_str).unwrap_or("");
        if let Some((kind, factor)) = kind_factor(governing) {
            let strength = if factor > 0.0 { reaction / factor } else { 0.0 };
            let mut forces = LineForces {
                wind_lb: 0.0,
                seismic_lb: 0.0,
                earth_lb: 0.0,
                note: format!(
                    "Line {label}: ASD {reaction:.0} lb from \"{governing}\" / {factor} = {strength:.0} lb strength."
                ),
            };
            match kind {
                "wind" => forces.wind_lb = strength,
                "seismic" => forces.seismic_lb = strength,
                "earth" => forces.earth_lb = strength,
                _ => {}
            }
            return Ok(forces);
        }
    }
    Ok(LineForces {
        wind_lb: wind,
        seismic_lb: seismic,
        earth_lb: earth,
        note: format!(
            "Line {label}: strength wind {wind:.0} lb, seismic {seismic:.0} lb, earth {earth:.0} lb."
        ),
    })
}

/// Replace a diaphragm load's cases with the line's strength-level forces.
pub fn refresh_diaphragm(load: &mut TypedLoad, docs: &Value) {
    if load.source != source_diaphragm() {
        return;
    }
    let Ok(forces) = line_forces(docs, &load.diaphragm_id, &load.line) else {
        return;
    };
    if load.label.is_empty() {
        load.label = format!("Line {}", load.line.trim());
    }
    load.cases = vec![
        CaseAmount::new("wind", forces.wind_lb, "lb"),
        CaseAmount::new("seismic", forces.seismic_lb, "lb"),
        CaseAmount::new("earth", forces.earth_lb, "lb"),
    ];
}

fn resolve_doc<'a>(docs: &'a Value, id: &str) -> Option<&'a Value> {
    if docs.get("lines").is_some() {
        return Some(docs);
    }
    if !id.is_empty() {
        if let Some(v) = docs.get(id) {
            return Some(v);
        }
    }
    let obj = docs.as_object()?;
    if obj.len() == 1 {
        return obj.values().next();
    }
    None
}

fn earth_lb(doc: &Value, index: usize) -> f64 {
    doc.get("combos")
        .and_then(Value::as_array)
        .map(|combos| {
            combos
                .iter()
                .filter(|c| c.get("name").and_then(Value::as_str) == Some("1.0H"))
                .filter_map(|c| {
                    c.get("reactions_lb")
                        .and_then(Value::as_array)
                        .and_then(|a| a.get(index))
                        .and_then(Value::as_f64)
                })
                .fold(0.0_f64, |m, r| m.max(r.abs()))
        })
        .unwrap_or(0.0)
}

fn kind_factor(governing: &str) -> Option<(&'static str, f64)> {
    let g = governing.to_ascii_uppercase();
    if g.contains("0.7E") || g.contains("SEISMIC") {
        Some(("seismic", 0.7))
    } else if g.contains("0.6W") || g.contains("WIND") {
        Some(("wind", 0.6))
    } else if g.contains("1.0H") || g.contains("EARTH") {
        Some(("earth", 1.0))
    } else {
        None
    }
}

/// Calc ids named by diaphragm loads anywhere in an input object.
pub fn diaphragm_ids(input: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    if input.get("load_source").and_then(Value::as_str) == Some(source_diaphragm()) {
        push_id(&mut ids, input.get("diaphragm_id"));
    }
    walk_ids(input, &mut ids);
    ids
}

fn walk_ids(v: &Value, ids: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            if map.get("source").and_then(Value::as_str) == Some(source_diaphragm()) {
                push_id(ids, map.get("diaphragm_id"));
            }
            for child in map.values() {
                walk_ids(child, ids);
            }
        }
        Value::Array(items) => {
            for child in items {
                walk_ids(child, ids);
            }
        }
        _ => {}
    }
}

fn push_id(ids: &mut Vec<String>, v: Option<&Value>) {
    let Some(id) = v.and_then(Value::as_str) else {
        return;
    };
    if !id.is_empty() && !ids.iter().any(|e| e == id) {
        ids.push(id.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawn_rows_are_replaced_and_typed_rows_keep_their_place() {
        let row = |l: &str, drawn: bool| serde_json::json!({ "label": l, "drawn": drawn, "cases": [] });
        let labels = |v: &Value| v["loads"].as_array().unwrap().iter().map(|r| r["label"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let mut v = serde_json::json!({ "loads": [row("a", true), row("b", true), row("drift", false)] });
        assert!(put_drawn(&mut v, "/loads", serde_json::json!([row("c", true)])));
        assert_eq!(labels(&v), ["c", "No longer drawn", "drift"]);
        assert!(put_drawn(&mut v, "/loads", serde_json::json!([row("d", true), row("e", true), row("f", true)])));
        assert_eq!(labels(&v), ["d", "e", "drift", "f"]);
        assert!(put_drawn(&mut v, "/loads", serde_json::json!([])));
        assert_eq!(labels(&v), ["No longer drawn", "No longer drawn", "drift"]);
    }

    use serde_json::json;

    #[test]
    fn pressure_times_width_is_a_line_load_and_a_force_divides_by_span() {
        assert!((in_unit(20.0, "psf", "plf", 8.0, 0.0) - 160.0).abs() < 1e-9);
        assert!((in_unit(20.0, "psf", "kips", 10.0, 12.0) - 2.4).abs() < 1e-9);
        assert!((in_unit(2400.0, "lb", "kips", 0.0, 0.0) - 2.4).abs() < 1e-9);
        assert!((in_unit(2400.0, "lb", "plf", 0.0, 12.0) - 200.0).abs() < 1e-9);
        assert_eq!(in_unit(15.0, "", "plf", 0.0, 0.0), 15.0);
    }

    #[test]
    fn a_tapered_row_has_two_ends() {
        let list = LoadList::new("/loads", "Loads", "", &[("dead", "D"), ("snow", "S")]).rows(RowRule::Kind).tapers();
        let mut hip = TypedLoad { place: "area".into(), width_ft: 8.0, taper: TAPER_WIDTH.into(), ..TypedLoad::entered("Hip") };
        hip.set_amount("dead", 15.0, "psf");
        assert_eq!(hip.in_unit_at_to("dead", "plf", 0.0), 120.0, "blank: the same at both ends");
        assert!(list.uses(&hip, "width_to") && !list.uses(&hip, "dead_to"));
        list.write(&mut hip, "width_to", 0.0).unwrap();
        assert_eq!((hip.in_unit("dead", "plf", 0.0), hip.in_unit_at_to("dead", "plf", 0.0)), (120.0, 0.0));

        let mut drift = TypedLoad { width_ft: 0.0, ..hip.clone() };
        drift.place = "line".into();
        assert_eq!(taper_of(&drift), "", "a line load has no width to taper");
        drift.taper = TAPER_LOAD.into();
        drift.cases.clear();
        assert_eq!(list.cell(&drift, "snow_to"), Some(LoadCell { unit: "plf".into(), value: None }));
        assert_eq!(list.write(&mut drift, "snow_to", 90.0).unwrap().0, "cases");
        assert_eq!((drift.in_unit("snow", "plf", 0.0), drift.in_unit_at_to("snow", "plf", 0.0)), (0.0, 90.0));
        assert_eq!(list.column_label("snow_to"), "S at To");
        // A point load does not taper, nor does a row of a method that
        // reads one end only.
        drift.x_ft = Some(3.0);
        assert_eq!(taper_of(&drift), "");
        assert!(!LoadList { tapers: false, ..list }.uses(&hip, "width_to"));
    }

    #[test]
    fn a_line_without_stored_strength_uses_the_governing_reaction() {
        let doc = json!({
            "lines": [{ "label": "A", "reaction_lb": 7000.0, "governing": "0.7E (flexible)" }]
        });
        let f = line_forces(&doc, "", "A").unwrap();
        assert!((f.seismic_lb - 10_000.0).abs() < 1e-6, "{}", f.seismic_lb);
        assert!(f.wind_lb.abs() < 1e-9);
        assert!(f.note.contains("/ 0.7"));
    }

    #[test]
    fn strength_fields_and_earth_from_the_combination_are_kept() {
        let doc = json!({
            "lines": [{ "label": "B", "wind_lb": 2400.0, "seismic_lb": 1800.0, "reaction_lb": 900.0, "governing": "0.6W" }],
            "combos": [{ "name": "1.0H", "reactions_lb": [500.0] }, { "name": "0.6W", "reactions_lb": [1440.0] }]
        });
        let f = line_forces(&doc, "", "B").unwrap();
        assert!((f.wind_lb - 2400.0).abs() < 1e-9);
        assert!((f.seismic_lb - 1800.0).abs() < 1e-9);
        assert!((f.earth_lb - 500.0).abs() < 1e-9);
    }

    #[test]
    fn diaphragm_ids_come_from_the_legacy_field_and_from_each_load() {
        let v = json!({
            "load_source": "diaphragm",
            "diaphragm_id": "one",
            "loads": [
                { "source": "diaphragm", "diaphragm_id": "one" },
                { "source": "entered", "diaphragm_id": "" },
                { "source": "diaphragm", "diaphragm_id": "two" }
            ]
        });
        assert_eq!(diaphragm_ids(&v), vec!["one".to_string(), "two".to_string()]);
    }
}
