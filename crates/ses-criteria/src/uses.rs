//! Which criteria values an input moves (ADR 0062).
//!
//! The criteria screens edit one record; calculators link to the values
//! worked out from it (`values::criteria_values_in`). To answer "where is
//! this input used?" the server asks, for one input: which of those values
//! change when the input changes? It does that by asking, not by keeping a
//! second list of who-reads-what that could drift from the formulas: the
//! input is nudged (a number by 10%, a choice to each other option) and
//! the values are worked out again in the code library's frame. Every
//! value whose number moved depends on the input. From each such value
//! outward, the answer is graph links (calc.link, calc.input, check.of).

use std::collections::BTreeSet;

use serde_json::Value;

use crate::site::DesignCriteria;
use crate::values::CriteriaValue;

/// How to nudge an input.
#[derive(Debug, Clone, PartialEq)]
pub enum Nudge {
    /// A number (or a blank number): 10% more, or a small number when 0
    /// or blank. A yes/no field is flipped.
    Number,
    /// A choice: each of these other option ids in turn (ids the record
    /// cannot read are skipped).
    Choice(Vec<String>),
}

/// More alternatives than this for one choice are not tried: a long table
/// of systems differs in the same few values.
const MAX_CHOICES: usize = 8;

/// Put `value` at the JSON pointer `pointer`, making objects on the way.
fn set_at(root: &mut Value, pointer: &str, value: Value) -> bool {
    let parts: Vec<String> = pointer
        .split('/')
        .skip(1)
        .map(|p| p.replace("~1", "/").replace("~0", "~"))
        .collect();
    let Some((last, path)) = parts.split_last() else {
        return false;
    };
    let mut at = root;
    for p in path {
        at = match at {
            Value::Object(map) => map.entry(p.clone()).or_insert_with(|| Value::Object(Default::default())),
            // A list on the way (`/roofs/1/pitch`, `/surfaces/0/dead_psf`).
            Value::Array(items) => match p.parse::<usize>().ok().and_then(|i| items.get_mut(i)) {
                Some(item) => item,
                None => return false,
            },
            _ => return false,
        };
    }
    match at {
        Value::Object(map) => {
            map.insert(last.clone(), value);
            true
        }
        Value::Array(items) => match last.parse::<usize>().ok().and_then(|i| items.get_mut(i)) {
            Some(slot) => {
                *slot = value;
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// The criteria with the input at `pointer` nudged, once per alternative.
/// Empty when the pointer does not name a field the record can take.
pub fn variants(c: &DesignCriteria, pointer: &str, nudge: &Nudge) -> Vec<DesignCriteria> {
    let Ok(base) = serde_json::to_value(c) else {
        return Vec::new();
    };
    let current = base.pointer(pointer).cloned();
    let tries: Vec<Value> = match nudge {
        // A yes/no field (a toggle, a two-way choice stored as a flag).
        Nudge::Number if current.as_ref().is_some_and(Value::is_boolean) => {
            vec![Value::Bool(!current.as_ref().and_then(Value::as_bool).unwrap_or(false))]
        }
        Nudge::Number => {
            let v = current.as_ref().and_then(Value::as_f64).unwrap_or(0.0);
            let next = if v.abs() < 1e-9 { 1.0 } else { v * 1.1 };
            vec![Value::from(next)]
        }
        Nudge::Choice(options) => options
            .iter()
            .filter(|o| current.as_ref().and_then(Value::as_str) != Some(o.as_str()))
            .take(MAX_CHOICES)
            .map(|o| Value::String(o.clone()))
            .collect(),
    };
    tries
        .into_iter()
        .filter_map(|t| {
            let mut v = base.clone();
            if !set_at(&mut v, pointer, t) {
                return None;
            }
            let out: DesignCriteria = serde_json::from_value(v).ok()?;
            (out != *c).then_some(out)
        })
        .collect()
}

/// Keys of the values that differ between two lists (a number that moved,
/// or a value that came or went).
pub fn moved(base: &[CriteriaValue], other: &[CriteriaValue]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for b in base {
        match other.iter().find(|o| o.key == b.key) {
            Some(o) if (o.value - b.value).abs() <= 1e-9 * b.value.abs().max(1.0) => {}
            _ => {
                out.insert(b.key.clone());
            }
        }
    }
    for o in other {
        if !base.iter().any(|b| b.key == o.key) {
            out.insert(o.key.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::criteria_values;

    fn moved_by(c: &DesignCriteria, pointer: &str, nudge: Nudge) -> BTreeSet<String> {
        let base = criteria_values(c);
        let mut out = BTreeSet::new();
        for v in variants(c, pointer, &nudge) {
            out.extend(moved(&base, &criteria_values(&v)));
        }
        out
    }

    #[test]
    fn ground_snow_moves_the_roof_snow_and_nothing_on_the_wind_side() {
        let mut c = DesignCriteria::default();
        c.use_residential_surfaces();
        c.snow.ground_snow_psf = 40.0;
        let keys = moved_by(&c, "/snow/ground_snow_psf", Nudge::Number);
        assert!(keys.contains("snow/pg"), "its own value: {keys:?}");
        assert!(keys.contains("snow/pf"), "flat roof snow is worked from pg: {keys:?}");
        assert!(keys.contains("surface/roof/snow"), "the roof surface carries it: {keys:?}");
        assert!(!keys.iter().any(|k| k.starts_with("wind/")), "{keys:?}");
        assert!(!keys.contains("material/fc"));
    }

    #[test]
    fn a_choice_is_tried_against_the_other_options() {
        let mut c = DesignCriteria::default();
        c.use_residential_surfaces();
        c.snow.ground_snow_psf = 40.0;
        let keys = moved_by(
            &c,
            "/site/risk_category",
            Nudge::Choice(vec!["I".into(), "II".into(), "III".into(), "IV".into()]),
        );
        assert!(keys.contains("seismic/ie") || keys.contains("snow/is"), "{keys:?}");
        assert!(!keys.contains("material/fc"));
    }

    #[test]
    fn a_roof_input_moves_that_roof_only() {
        let mut c = DesignCriteria::default();
        c.snow.ground_snow_psf = 40.0;
        c.roofs = vec![
            crate::roof_snow::SnowRoof::new("r1", "House"),
            crate::roof_snow::SnowRoof::new("r2", "Garage"),
        ];
        let keys = moved_by(&c, "/roofs/1/thermal", Nudge::Choice(vec!["unheated".into()]));
        assert!(keys.contains("roof/r2/ps"), "{keys:?}");
        assert!(!keys.contains("roof/r1/ps"), "{keys:?}");
        // A list item's own number (surfaces were never found before).
        let mut c2 = c.clone();
        c2.use_residential_surfaces();
        let i = c2.surfaces.iter().position(|s| s.id == "roof").unwrap();
        let keys = moved_by(&c2, &format!("/surfaces/{i}/dead_psf"), Nudge::Number);
        assert!(keys.iter().any(|k| k.starts_with("surface/roof/")), "{keys:?}");
        // A blank slope is tried as a typed one.
        let keys = moved_by(&c, "/roofs/0/pitch", Nudge::Number);
        assert!(keys.contains("roof/r1/theta"), "{keys:?}");
    }

    #[test]
    fn a_flag_is_flipped() {
        let c = DesignCriteria::default();
        let v = variants(&c, "/seismic_building/use_simplified", &Nudge::Number);
        assert_eq!(v.len(), 1);
        assert_ne!(v[0].seismic_building.use_simplified, c.seismic_building.use_simplified);
    }

    #[test]
    fn a_pointer_the_record_cannot_take_moves_nothing() {
        let c = DesignCriteria::default();
        assert!(variants(&c, "/no/such/field", &Nudge::Number).is_empty());
        assert!(variants(&c, "/site/risk_category", &Nudge::Choice(vec!["Z".into()])).is_empty());
    }

    #[test]
    fn a_blank_number_gets_a_value_and_a_missing_pick_is_made() {
        let c = DesignCriteria::default();
        let v = variants(&c, "/site/elevation_ft", &Nudge::Number);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].site.elevation_ft, Some(1.0));
        let v = variants(&c, "/building_criteria/picks/roof_diaphragm", &Nudge::Choice(vec!["rigid".into()]));
        assert_eq!(v[0].building_criteria.picks.get("roof_diaphragm").map(String::as_str), Some("rigid"));
    }
}
