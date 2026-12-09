//! Wood structural panel diaphragm calculator (SDPWS 2021 / NDS 2024).

use serde_json::{Map, Value};
use ses_check::CalcError;

use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

pub const ID: &str = "wood_diaphragm";

pub use ses_check::{Check, CodeRef, Source, Step};
pub use ses_wood::diaphragm::{
    ChordSplice, ComboRow, CommonNail, Distribution, EarthLoad, FramingFace, FreeBody,
    LineLoadKind, LineResult, NailSpacing, NailingZoneMode, Opening, PanelCase, PanelGrade,
    PanelMaterial, PanelThickness, PointLoad, SeismicLoad, WallLine, WallSegment, WindLoad,
    WoodDiaphragmInput, WoodDiaphragmResult, default_label, evaluate as evaluate_wood_diaphragm,
};

mod describe;
pub use describe::{schema, views};
pub use ses_wood::{Grade, Nominal, Species};

/// The diaphragm ratio the page header shows and QC reads.
pub fn governing(result: &WoodDiaphragmResult) -> Vec<Governing> {
    let mut out = vec![Governing::new("Diaphragm", result.demand_capacity_ratio, result.passes)];
    let parts: [(&str, fn(&str) -> bool); 4] = [
        ("Sheathing", |n| n.starts_with("3.")),
        ("Aspect", |n| n.starts_with("2.")),
        ("Chord", |n| n == "4.2"),
        ("Collector", |n| n == "4.3"),
    ];
    for (label, of) in parts {
        let worst = result
            .steps
            .iter()
            .filter(|s| of(&s.n))
            .filter_map(|s| s.check.as_ref())
            .filter_map(|c| c.ratio.map(|r| (r, c.ok)))
            .fold(None::<(f64, bool)>, |acc, (r, ok)| match acc {
                Some((a, aok)) if a >= r => Some((a, aok)),
                _ => Some((r, ok)),
            });
        if let Some((r, ok)) = worst {
            out.push(Governing::new(label, r, ok));
        }
    }
    out
}

pub struct WoodDiaphragm;

impl Method for WoodDiaphragm {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Wood diaphragm"
    }

    fn description(&self) -> &'static str {
        "Wood structural panel diaphragm (SDPWS 2021 / NDS 2024): wind, seismic and earth over any number of wall lines, flexible, rigid or both."
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::new(2, 0, 0)
    }

    fn blank(&self) -> Value {
        serde_json::to_value(WoodDiaphragmInput::default())
            .unwrap_or(Value::Object(Default::default()))
    }

    fn migrate(&self, from: MethodVersion, input: Value) -> Result<Value, CalcError> {
        let mut v = input;
        if from < MethodVersion::new(1, 1, 0) {
            v = migrate_v1_0_to_v1_1(v)?;
        }
        if from < MethodVersion::new(2, 0, 0) {
            v = migrate_v1_1_to_v2_0(v)?;
        }
        Ok(v)
    }

    fn schema(&self) -> Option<ses_calc::Schema> {
        Some(describe::schema())
    }

    fn sketch(&self, input: &Value) -> Option<ses_calc::Sketch> {
        let i: WoodDiaphragmInput = serde_json::from_value(input.clone()).ok()?;
        Some(describe::plan(&i))
    }

    fn views(&self, input: &Value) -> Vec<ses_calc::sketch::View> {
        serde_json::from_value::<WoodDiaphragmInput>(input.clone())
            .map(|i| describe::views(&i))
            .unwrap_or_default()
    }

    fn evaluate(&self, inputs: Inputs<'_>) -> Result<Outcome, CalcError> {
        let parsed: WoodDiaphragmInput = inputs.parse()?;
        let result = evaluate_wood_diaphragm(&parsed)?;
        let passes = result.passes;
        Ok(Outcome::of(&result)?.governing(governing(&result)).passes(passes))
    }
}

/// Map the 1.0.0 two-support wind/seismic fields onto length, wall lines, and typed line loads.
fn migrate_v1_0_to_v1_1(input: Value) -> Result<Value, CalcError> {
    let mut obj: Map<String, Value> = match input {
        Value::Object(m) => m,
        other => {
            return Err(CalcError::Invalid(format!(
                "wood_diaphragm migrate expected an object, got {other}"
            )));
        }
    };

    // Already on the new shape.
    if obj.contains_key("length_ft") && obj.contains_key("wall_lines") {
        obj.remove("span_ft");
        obj.remove("cantilever_left_ft");
        obj.remove("cantilever_right_ft");
        obj.remove("wind");
        obj.remove("seismic");
        obj.remove("tip_left_wind_lb");
        obj.remove("tip_right_wind_lb");
        obj.remove("tip_left_seismic_lb");
        obj.remove("tip_right_seismic_lb");
        obj.remove("walls_left");
        obj.remove("walls_right");
        return Ok(Value::Object(obj));
    }

    let f64_at = |m: &Map<String, Value>, k: &str, default: f64| -> f64 {
        m.get(k).and_then(Value::as_f64).unwrap_or(default)
    };

    let span = f64_at(&obj, "span_ft", 40.0);
    let cant_l = f64_at(&obj, "cantilever_left_ft", 0.0);
    let cant_r = f64_at(&obj, "cantilever_right_ft", 0.0);
    let length = cant_l + span + cant_r;
    let wind = f64_at(&obj, "wind", 0.0);
    let seismic = f64_at(&obj, "seismic", 0.0);
    let tip_lw = f64_at(&obj, "tip_left_wind_lb", 0.0);
    let tip_rw = f64_at(&obj, "tip_right_wind_lb", 0.0);
    let tip_le = f64_at(&obj, "tip_left_seismic_lb", 0.0);
    let tip_re = f64_at(&obj, "tip_right_seismic_lb", 0.0);

    let walls_left = obj.get("walls_left").cloned().unwrap_or(Value::Array(vec![]));
    let walls_right = obj
        .get("walls_right")
        .cloned()
        .unwrap_or(Value::Array(vec![]));

    let mut line_loads = Vec::new();
    if wind != 0.0 || tip_lw != 0.0 || tip_rw != 0.0 {
        line_loads.push(serde_json::json!({
            "kind": "wind",
            "intensity": wind,
            "tip_left_lb": tip_lw,
            "tip_right_lb": tip_rw,
        }));
    }
    if seismic != 0.0 || tip_le != 0.0 || tip_re != 0.0 {
        line_loads.push(serde_json::json!({
            "kind": "seismic",
            "intensity": seismic,
            "tip_left_lb": tip_le,
            "tip_right_lb": tip_re,
        }));
    }

    obj.insert("length_ft".into(), Value::from(length));
    obj.insert(
        "wall_lines".into(),
        serde_json::json!([
            { "x_ft": cant_l, "segments": walls_left },
            { "x_ft": cant_l + span, "segments": walls_right },
        ]),
    );
    obj.insert("line_loads".into(), Value::Array(line_loads));

    for k in [
        "span_ft",
        "cantilever_left_ft",
        "cantilever_right_ft",
        "wind",
        "seismic",
        "tip_left_wind_lb",
        "tip_right_wind_lb",
        "tip_left_seismic_lb",
        "tip_right_seismic_lb",
        "walls_left",
        "walls_right",
    ] {
        obj.remove(k);
    }

    Ok(Value::Object(obj))
}

/// 1.1 → 2.0: typed `line_loads` (plf or psf×depth, with tip loads) become
/// wind / seismic / earth rows (their plf kept as the row's extra plf) and
/// point loads at the ends; each wall line gets a label and its nested
/// segments move to `wall_segments`, linked to the line by that label.
/// Numbers change in 2.0 (earth allowable on the seismic basis, ASCE 7 H at
/// 0.6 where it resists), hence the major bump.
fn migrate_v1_1_to_v2_0(input: Value) -> Result<Value, CalcError> {
    let Value::Object(mut obj) = input else {
        return Err(CalcError::Invalid("wood_diaphragm migrate expected an object".into()));
    };
    let depth = obj.get("depth_ft").and_then(Value::as_f64).unwrap_or(30.0);
    let length = obj.get("length_ft").and_then(Value::as_f64).unwrap_or(40.0);
    let psf = obj.get("load_mode").and_then(Value::as_str) == Some("psf");
    let mut wind = Vec::new();
    let mut seismic = Vec::new();
    let mut earth = Vec::new();
    let mut points = Vec::new();
    if let Some(Value::Array(loads)) = obj.remove("line_loads") {
        for l in loads {
            let kind = l.get("kind").and_then(Value::as_str).unwrap_or("wind").to_string();
            let x = l.get("intensity").and_then(Value::as_f64).unwrap_or(0.0);
            let w = if psf { x * depth } else { x };
            match kind.as_str() {
                "seismic" => seismic.push(serde_json::json!({ "coef": 1.0, "dead_psf": 0.0, "wall_plf": w })),
                "earth" => earth.push(serde_json::json!({ "gamma_pcf": 0.0, "h_ft": 0.0, "span_ft": 0.0, "add_plf": w })),
                _ => wind.push(serde_json::json!({ "p_psf": 0.0, "h_ft": 0.0, "add_plf": w })),
            }
            for (key, at) in [("tip_left_lb", 0.0), ("tip_right_lb", length)] {
                let p = l.get(key).and_then(Value::as_f64).unwrap_or(0.0);
                if p != 0.0 {
                    points.push(serde_json::json!({ "kind": kind, "p_lb": p, "x_ft": at }));
                }
            }
        }
    }
    obj.remove("load_mode");
    let mut segments = Vec::new();
    if let Some(Value::Array(lines)) = obj.get_mut("wall_lines") {
        for (i, line) in lines.iter_mut().enumerate() {
            let Value::Object(m) = line else { continue };
            let label = default_label(i);
            m.entry("label").or_insert(Value::String(label.clone()));
            if let Some(Value::Array(segs)) = m.remove("segments") {
                for s in segs {
                    segments.push(serde_json::json!({
                        "line": label,
                        "y_ft": s.get("y_ft").and_then(Value::as_f64).unwrap_or(0.0),
                        "length_ft": s.get("length_ft").and_then(Value::as_f64).unwrap_or(0.0),
                    }));
                }
            }
        }
    }
    obj.insert("wall_segments".into(), Value::Array(segments));
    obj.insert("wind".into(), Value::Array(wind));
    obj.insert("seismic".into(), Value::Array(seismic));
    obj.insert("earth".into(), Value::Array(earth));
    obj.insert("point_loads".into(), Value::Array(points));
    obj.entry("distribution").or_insert(Value::String("flexible".into()));
    Ok(Value::Object(obj))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_evaluate_round_trips() {
        let calc = WoodDiaphragm;
        let input = serde_json::to_value(WoodDiaphragmInput::simple_example()).unwrap();
        let out = calc.run(&input, &[]).unwrap();
        assert!(!out.governing.is_empty());
        let result: WoodDiaphragmResult = serde_json::from_value(out.result).unwrap();
        assert!(result.vn_plf > 0.0);
    }

    #[test]
    fn migrate_v1_0_preserves_simple_span_loads() {
        let old = serde_json::json!({
            "depth_ft": 30.0,
            "span_ft": 40.0,
            "cantilever_left_ft": 0.0,
            "cantilever_right_ft": 0.0,
            "load_mode": "plf",
            "wind": 120.0,
            "seismic": 80.0,
            "tip_left_wind_lb": 0.0,
            "tip_right_wind_lb": 0.0,
            "tip_left_seismic_lb": 0.0,
            "tip_right_seismic_lb": 0.0,
            "walls_left": [],
            "walls_right": [],
            "blocked": true,
            "panel_grade": "rated_sheathing",
            "panel_material": "osb",
            "thickness": "t15_32",
            "nail": "n10d",
            "panel_case": "case1",
            "framing_face": "two_inch",
            "boundary_spacing": "s6",
            "zone_mode": "uniform",
            "framing_species": "DougFirLarch",
            "chord_nominal": "N2x6",
            "omega0": 1.0
        });
        let migrated = WoodDiaphragm
            .migrate(MethodVersion::new(1, 0, 0), old)
            .unwrap();
        let parsed: WoodDiaphragmInput = serde_json::from_value(migrated).unwrap();
        assert!((parsed.length_ft - 40.0).abs() < 1e-9);
        assert_eq!(parsed.wall_lines.len(), 2);
        assert!((parsed.wall_lines[0].x_ft - 0.0).abs() < 1e-9);
        assert!((parsed.wall_lines[1].x_ft - 40.0).abs() < 1e-9);
        assert_eq!(parsed.wind.len(), 1);
        assert!((parsed.wind[0].w_plf() - 120.0).abs() < 1e-9);
        assert_eq!(parsed.seismic.len(), 1);
        assert!((parsed.seismic[0].w_plf(30.0) - 80.0).abs() < 1e-9);
        let r = evaluate_wood_diaphragm(&parsed).unwrap();
        assert!((r.v_wind_plf - 48.0).abs() < 0.1);
    }

    #[test]
    fn migrate_open_front_cantilever() {
        let old = serde_json::json!({
            "depth_ft": 40.0,
            "span_ft": 20.0,
            "cantilever_left_ft": 0.0,
            "cantilever_right_ft": 12.0,
            "load_mode": "plf",
            "wind": 100.0,
            "seismic": 180.0,
            "walls_left": [{ "y_ft": 5.0, "length_ft": 30.0 }],
            "walls_right": [{ "y_ft": 5.0, "length_ft": 30.0 }],
            "blocked": true,
            "panel_grade": "rated_sheathing",
            "panel_material": "osb",
            "thickness": "t15_32",
            "nail": "n10d",
            "panel_case": "case1",
            "framing_face": "two_inch",
            "boundary_spacing": "s6",
            "zone_mode": "uniform",
            "framing_species": "DougFirLarch",
            "chord_nominal": "N2x6",
            "omega0": 1.0
        });
        let migrated = WoodDiaphragm
            .migrate(MethodVersion::new(1, 0, 0), old)
            .unwrap();
        let parsed: WoodDiaphragmInput = serde_json::from_value(migrated).unwrap();
        assert!((parsed.length_ft - 32.0).abs() < 1e-9);
        assert!((parsed.wall_lines[0].x_ft - 0.0).abs() < 1e-9);
        assert!((parsed.wall_lines[1].x_ft - 20.0).abs() < 1e-9);
        assert_eq!(parsed.wall_segments.len(), 2);
        assert_eq!(parsed.wall_segments[1].line, "B");
        assert!(evaluate_wood_diaphragm(&parsed).is_ok());
    }

    #[test]
    fn migrate_v1_1_moves_loads_tips_and_segments() {
        let old = serde_json::json!({
            "depth_ft": 20.0, "length_ft": 50.0, "load_mode": "psf",
            "line_loads": [
                { "kind": "earth", "intensity": 5.0, "tip_left_lb": 0.0, "tip_right_lb": 300.0 },
                { "kind": "wind", "intensity": 2.0 }
            ],
            "wall_lines": [
                { "x_ft": 0.0, "segments": [{ "y_ft": 0.0, "length_ft": 8.0 }] },
                { "x_ft": 25.0, "segments": [] },
                { "x_ft": 50.0, "segments": [{ "y_ft": 2.0, "length_ft": 6.0 }] }
            ],
            "blocked": true, "panel_grade": "rated_sheathing", "panel_material": "osb",
            "thickness": "t15_32", "nail": "n10d", "panel_case": "case1", "framing_face": "two_inch",
            "boundary_spacing": "s6", "zone_mode": "uniform", "framing_species": "DougFirLarch",
            "chord_nominal": "N2x6", "omega0": 1.0
        });
        let v = WoodDiaphragm.migrate(MethodVersion::new(1, 1, 0), old).unwrap();
        let i: WoodDiaphragmInput = serde_json::from_value(v).unwrap();
        assert!((i.earth[0].w_plf().unwrap() - 100.0).abs() < 1e-9);
        assert!((i.wind[0].w_plf() - 40.0).abs() < 1e-9);
        assert_eq!(i.point_loads.len(), 1);
        assert!((i.point_loads[0].x_ft - 50.0).abs() < 1e-9);
        assert_eq!(i.labels(), vec!["A", "B", "C"]);
        assert_eq!(i.wall_segments.len(), 2);
        assert_eq!(i.wall_segments[1].line, "C");
        assert!(evaluate_wood_diaphragm(&i).is_ok());
    }

    #[test]
    fn every_schema_path_is_in_the_input() {
        let s = schema();
        let v = serde_json::to_value(WoodDiaphragmInput::three_lines_earth_example()).unwrap();
        for spec in &s.inputs {
            let at = v.pointer(&spec.path);
            assert!(at.is_some(), "{} not in the input", spec.path);
            if let ses_calc::schema::Kind::Table { columns, blank } = &spec.kind {
                for c in columns {
                    assert!(blank.pointer(&c.path).is_some(), "{}{} not in the blank row", spec.path, c.path);
                }
                let mut rows = at.unwrap().as_array().cloned().unwrap_or_default();
                rows.push(blank.clone());
                let mut probe = v.clone();
                ses_calc::schema::set(&mut probe, &spec.path, Value::Array(rows));
                serde_json::from_value::<WoodDiaphragmInput>(probe)
                    .unwrap_or_else(|e| panic!("blank row of {} does not parse: {e}", spec.path));
            }
        }
        assert!(s.validate(&v).is_empty(), "{:?}", s.validate(&v));
    }

    #[test]
    fn every_example_draws_its_pictures() {
        for i in [
            WoodDiaphragmInput::simple_example(),
            WoodDiaphragmInput::open_front_example(),
            WoodDiaphragmInput::three_lines_earth_example(),
        ] {
            let v = views(&i);
            assert_eq!(v.len(), 3);
            assert!(!v[0].sketch.items.is_empty());
            assert!(!v[1].sketch.items.is_empty(), "{:?}", v[1].sketch.warnings);
        }
        let v = views(&WoodDiaphragmInput::three_lines_earth_example());
        assert!(v[2].sketch.items.len() > 5);
    }
}
