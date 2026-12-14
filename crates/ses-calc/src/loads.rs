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
    /// Unit `value` is stored in. Empty means the sheet's unit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
}

impl CaseAmount {
    pub fn new(load: &str, value: f64, unit: &str) -> Self {
        Self {
            load: load.into(),
            value,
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub surface_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub diaphragm_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    /// Tributary width, ft. Pressure times this width is a line load.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub width_ft: f64,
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

    /// The magnitude of `load` in `unit`, using this load's width and `span_ft`.
    pub fn in_unit(&self, load: &str, unit: &str, span_ft: f64) -> f64 {
        let Some(c) = self.amount(load) else {
            return 0.0;
        };
        in_unit(c.value, &c.unit, unit, self.width_ft, span_ft)
    }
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
