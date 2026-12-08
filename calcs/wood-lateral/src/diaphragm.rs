//! Wood structural panel diaphragm calculator (SDPWS 2021 / NDS 2024).

use serde_json::{Map, Value};
use ses_check::CalcError;

use ses_calc::{Governing, Inputs, Method, MethodVersion, Outcome};

pub const ID: &str = "wood_diaphragm";

pub use ses_check::{Check, CodeRef, Source, Step};
pub use ses_wood::diaphragm::{
    ChordSplice, CommonNail, FramingFace, LineLoad, LineLoadKind, LoadEntryMode, NailSpacing,
    NailingZoneMode, Opening, PanelCase, PanelGrade, PanelMaterial, PanelThickness, WallLine,
    WallSegment, WoodDiaphragmInput, WoodDiaphragmResult, evaluate as evaluate_wood_diaphragm,
};
pub use ses_wood::{Grade, Nominal, Species};

/// The diaphragm ratio the page header shows and QC reads.
pub fn governing(result: &WoodDiaphragmResult) -> Vec<Governing> {
    vec![Governing::new("Diaphragm", result.demand_capacity_ratio, result.passes)]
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
        "Wood structural panel diaphragm (SDPWS 2021 / NDS 2024), ASD wind, seismic, and earth."
    }

    fn version(&self) -> MethodVersion {
        MethodVersion::new(1, 1, 0)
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
        Ok(v)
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
        assert_eq!(parsed.line_loads.len(), 2);
        assert_eq!(parsed.line_loads[0].kind, LineLoadKind::Wind);
        assert!((parsed.line_loads[0].intensity - 120.0).abs() < 1e-9);
        assert_eq!(parsed.line_loads[1].kind, LineLoadKind::Seismic);
        assert!((parsed.line_loads[1].intensity - 80.0).abs() < 1e-9);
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
        assert_eq!(parsed.wall_lines[0].segments.len(), 1);
    }
}
