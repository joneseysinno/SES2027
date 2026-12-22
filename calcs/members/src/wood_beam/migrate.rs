//! Saved wood beam sheets before 5.0.0 → 5.0.0 (ADR 0080).
//!
//! Old sheets entered a centre-to-centre span, one bearing length for both
//! ends, what the ends bear on, and loads in four places (floor, roof and
//! wall fields or the strips that replaced them, partial line loads, point
//! loads). 5.0.0 enters the clear opening, each end, and one load list.
//! The step keeps every number the old sheet checked:
//!
//! * opening = span − bearing (half the bearing at each end), so the design
//!   span, centre to centre of the bearing provided, is the old span;
//! * jack studs when the old bearing was whole studs (3 in = 2 studs),
//!   else a wood plate of the old length and the same species, so the
//!   bearing provided and the softer Fc⊥ are the old ones;
//! * "steel, concrete or a harder post" bears on concrete/masonry/steel
//!   of the old length (beam Fc⊥ only, as before);
//! * the floor, roof and wall fields become rows only when the sheet had no
//!   strips (with strips they were not used);
//! * partial and point loads become rows with from–to or x, in plf or lb,
//!   their typed cases kept as they were;
//! * the section is kept (`kept`), so it does not move to Suggested.

use serde_json::{Map, Value, json};
use ses_calc::exprs::Exprs;

fn num(v: &Value, key: &str, or: f64) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(or)
}

fn cases(pairs: &[(&str, f64)], unit: &str) -> Vec<Value> {
    pairs
        .iter()
        .filter(|(_, v)| *v != 0.0)
        .map(|(id, v)| json!({ "load": id, "value": v, "unit": unit }))
        .collect()
}

/// A row of the new list from an old partial or point load: its own typed
/// cases when it had them, else its four numbers in `unit`.
fn row_of(old: &Value, unit: &str) -> Map<String, Value> {
    let mut row = Map::new();
    for key in ["label", "source", "surface_id", "diaphragm_id", "line"] {
        if let Some(s) = old.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
            row.insert(key.into(), json!(s));
        }
    }
    let width = num(old, "width_ft", 0.0);
    if width != 0.0 {
        row.insert("width_ft".into(), json!(width));
    }
    let typed = old.get("cases").and_then(Value::as_array).filter(|c| !c.is_empty()).cloned();
    let list = typed.unwrap_or_else(|| {
        cases(
            &[("dead", num(old, "dead", 0.0)), ("live", num(old, "live", 0.0)), ("snow", num(old, "snow", 0.0)), ("roof_live", num(old, "roof_live", 0.0))],
            unit,
        )
    });
    row.insert("cases".into(), Value::Array(list));
    row
}

fn species_of(support: &str) -> Option<&'static str> {
    match support {
        "spf_studs" => Some("Spf"),
        "hem_fir_studs" => Some("HemFir"),
        "df_studs" => Some("DougFirLarch"),
        _ => None,
    }
}

pub fn to_v5(mut v: Value) -> Value {
    let Some(obj) = v.as_object_mut() else { return v };
    let old = Value::Object(obj.clone());
    let span = num(&old, "span_ft", 6.5);
    let bearing = num(&old, "bearing_in", 3.0);
    let support = old.get("support").and_then(Value::as_str).unwrap_or("beam").to_string();

    let end = match species_of(&support) {
        Some(species) => {
            let n = bearing / 1.5;
            if n >= 1.0 && (n - n.round()).abs() < 1e-9 {
                json!({ "on": "jack_studs", "studs": n.round(), "species": species, "length_in": bearing })
            } else {
                json!({ "on": "plate", "studs": 0.0, "species": species, "length_in": bearing })
            }
        }
        None => json!({ "on": "hard", "studs": 0.0, "species": "Spf", "length_in": bearing }),
    };

    let mut loads: Vec<Value> = Vec::new();
    match old.get("strips") {
        Some(Value::Array(strips)) => loads.extend(strips.iter().cloned()),
        _ => {
            let floor = num(&old, "floor_trib_ft", 0.0);
            let floor_cases = cases(&[("dead", num(&old, "floor_dead_psf", 0.0)), ("live", num(&old, "floor_live_psf", 0.0))], "psf");
            if floor != 0.0 && !floor_cases.is_empty() {
                loads.push(json!({ "label": "Floor", "source": "entered", "width_ft": floor, "cases": floor_cases }));
            }
            let roof = num(&old, "roof_trib_ft", 0.0);
            let roof_cases = cases(
                &[("dead", num(&old, "roof_dead_psf", 0.0)), ("snow", num(&old, "roof_snow_psf", 0.0)), ("roof_live", num(&old, "roof_live_psf", 0.0))],
                "psf",
            );
            if roof != 0.0 && !roof_cases.is_empty() {
                loads.push(json!({ "label": "Roof", "source": "entered", "width_ft": roof, "cases": roof_cases }));
            }
            let wall = num(&old, "wall_plf", 0.0);
            if wall != 0.0 {
                loads.push(json!({ "label": "Wall", "source": "entered", "cases": cases(&[("dead", wall)], "plf") }));
            }
        }
    }
    for ll in old.get("line_loads").and_then(Value::as_array).into_iter().flatten() {
        let mut row = row_of(ll, "plf");
        row.insert("from_ft".into(), json!(num(ll, "from_ft", 0.0)));
        row.insert("to_ft".into(), json!(num(ll, "to_ft", 0.0)));
        loads.push(Value::Object(row));
    }
    for p in old.get("point_loads").and_then(Value::as_array).into_iter().flatten() {
        let mut row = row_of(p, "lb");
        row.insert("x_ft".into(), json!(num(p, "x_ft", 0.0)));
        loads.push(Value::Object(row));
    }

    for key in [
        "span_ft", "bearing_in", "support", "floor_trib_ft", "floor_dead_psf", "floor_live_psf", "roof_trib_ft", "roof_dead_psf",
        "roof_snow_psf", "roof_live_psf", "wall_plf", "strips", "line_loads", "point_loads",
    ] {
        obj.remove(key);
    }
    obj.insert("opening_ft".into(), json!(span - bearing / 12.0));
    obj.insert("left".into(), end.clone());
    obj.insert("right".into(), end);
    obj.insert("same_ends".into(), json!(true));
    obj.insert("span_rule".into(), json!("center_of_bearing"));
    obj.insert("loads".into(), Value::Array(loads));
    obj.insert("kept".into(), json!(true));
    v
}

/// 5.x → 6.0.0 (ADR 0127): the opening and the two ends become the first
/// two rows of the support table. Positions run to the near faces, so the
/// second support's position is the opening and every number stays.
pub fn to_v6(mut v: Value) -> Value {
    let Some(obj) = v.as_object_mut() else { return v };
    let Some(opening) = obj.remove("opening_ft") else { return v };
    let left = obj.remove("left").unwrap_or_else(|| json!({}));
    let right = obj.remove("right").unwrap_or_else(|| json!({}));
    let same = obj.remove("same_ends").and_then(|b| b.as_bool()).unwrap_or(true);
    let row = |end: Value, x: Value| {
        let mut end = if end.is_object() { end } else { json!({}) };
        end["x_ft"] = x;
        end
    };
    let b = if same { left.clone() } else { right };
    obj.insert("supports".into(), json!([row(left, json!(0.0)), row(b, opening)]));
    obj.insert("positions_to".into(), json!("near_face"));
    v
}

/// The expressions of a 5.x sheet at the paths [`to_v6`] moves inputs to.
/// Ones for a right end that copied the left are dropped: the left's apply.
pub fn exprs_to_v6(input: &Value, exprs: Exprs) -> Exprs {
    let same = input.get("same_ends").and_then(Value::as_bool).unwrap_or(true);
    let mut out = Exprs::new();
    for (path, src) in exprs {
        if path == "/opening_ft" {
            out.insert("/supports/1/x_ft".into(), src);
        } else if let Some(f) = path.strip_prefix("/left/") {
            if same {
                out.insert(format!("/supports/1/{f}"), src.clone());
            }
            out.insert(format!("/supports/0/{f}"), src);
        } else if let Some(f) = path.strip_prefix("/right/") {
            if !same {
                out.insert(format!("/supports/1/{f}"), src);
            }
        } else {
            out.insert(path, src);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood_beam::{WoodBeamInput, check_beam};

    #[test]
    fn a_v5_sheet_keeps_its_ends_and_expressions() {
        let old = json!({
            "opening_ft": 8.5, "same_ends": false,
            "left": { "on": "jack_studs", "studs": 2.0, "species": "Spf", "length_in": 3.5 },
            "right": { "on": "hanger", "studs": 0.0, "species": "Spf", "length_in": 3.0 },
        });
        let exprs: Exprs = [("/opening_ft", "8' 6\""), ("/right/length_in", "2*1.5"), ("/loads/0/x", "opening/2")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        let e = exprs_to_v6(&old, exprs);
        assert_eq!(e["/supports/1/x_ft"], "8' 6\"");
        assert_eq!(e["/supports/1/length_in"], "2*1.5");
        assert_eq!(e["/loads/0/x"], "opening/2");
        let v = to_v6(old);
        assert_eq!(v["supports"][0]["studs"], 2.0);
        assert_eq!(v["supports"][1]["on"], "hanger");
        assert_eq!(v["supports"][1]["x_ft"], 8.5);
        assert!(v.get("opening_ft").is_none() && v.get("left").is_none());
        // Already moved: left alone.
        assert_eq!(to_v6(v.clone()), v);
        // `opening` still names it.
        let s = crate::wood_beam::schema();
        let n = ses_calc::exprs::names(&s, &v);
        assert_eq!(n.iter().find(|n| n.name == "opening").and_then(|n| n.value), Some(8.5));
    }

    /// The 4.0.0 input of the `lvl_girder_with_post` golden.
    fn old_girder() -> Value {
        json!({
            "asce7": "asce-7-22", "bearing_in": 4.5, "depth_in": 16.0,
            "floor_dead_psf": 15.0, "floor_live_psf": 40.0, "floor_trib_ft": 14.0,
            "glulam": "24F-V4", "grade": "No2", "grading": "visual", "incised": false, "line_loads": [],
            "live_limit": 360.0, "max_width_in": 0.0, "member": "scl", "msr": "2100f-1.8E", "nominal": "N2x12",
            "plies": 3.0, "ply_width_in": 1.75,
            "point_loads": [{ "dead": 1200.0, "label": "P1", "live": 1600.0, "roof_live": 0.0, "snow": 2000.0, "x_ft": 8.0 }],
            "repetitive": false, "roof_dead_psf": 15.0, "roof_live_psf": 20.0, "roof_snow_psf": 30.0, "roof_trib_ft": 0.0,
            "scl": "lvl-2.0e-2600", "self_weight": true, "span_ft": 16.0, "species": "DougFirLarch", "support": "df_studs",
            "timber": "6x12", "total_basis": "creep", "total_limit": 240.0, "unbraced_ft": 8.0, "wall_plf": 0.0,
            "wet": false, "width_in": 3.5
        })
    }

    #[test]
    fn an_old_girder_checks_to_the_same_numbers() {
        let i: WoodBeamInput = serde_json::from_value(to_v6(to_v5(old_girder()))).unwrap();
        assert_eq!(i.supports[0].on, crate::wood_beam::BearsOn::JackStuds);
        assert_eq!(i.supports[0].studs, 3.0);
        assert!(i.kept);
        assert_eq!(i.loads.len(), 2, "{:?}", i.loads);
        let r = check_beam(&i).unwrap();
        assert!((r.geometry.span_ft - 16.0).abs() < 1e-12);
        // The 4.0.0 golden's numbers.
        assert_eq!(r.bearing.reaction.round(), 7756.0);
        assert!((r.bearing.required_in - 2.3637333333333332).abs() < 1e-9);
        assert_eq!(r.bearing.jacks, 2);
    }

    #[test]
    fn odd_bearing_becomes_a_plate_and_strips_win_over_fields() {
        let old = json!({
            "span_ft": 10.0, "bearing_in": 4.0, "support": "spf_studs",
            "floor_trib_ft": 7.0, "floor_dead_psf": 15.0, "floor_live_psf": 40.0,
            "strips": [{ "label": "Deck", "width_ft": 3.0, "cases": [{ "load": "live", "value": 60.0, "unit": "psf" }] }],
            "line_loads": [{ "from_ft": 1.0, "to_ft": 4.0, "dead": 50.0 }],
        });
        let v = to_v5(old);
        assert_eq!(v["left"]["on"], "plate");
        assert_eq!(v["left"]["length_in"], 4.0);
        assert!((v["opening_ft"].as_f64().unwrap() - (10.0 - 4.0 / 12.0)).abs() < 1e-12);
        let loads = v["loads"].as_array().unwrap();
        assert_eq!(loads.len(), 2);
        assert_eq!(loads[0]["label"], "Deck");
        assert_eq!(loads[1]["from_ft"], 1.0);
        assert_eq!(loads[1]["cases"][0]["unit"], "plf");
        assert!(v.get("floor_trib_ft").is_none());
    }
}
