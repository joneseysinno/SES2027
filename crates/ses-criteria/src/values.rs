//! The criteria as a list of typed values.
//!
//! The criteria document is what the screens edit. What calculators link to
//! is this list: one entry per number, each with a stable key and the
//! quantity concept it denotes. The analysis suite writes each entry as a
//! shared value node (`ses_codes::values`) on every save.

use crate::loads::{LoadType, load_lines};
use crate::frame::{Cite, Frame};
use crate::sheet::{SheetLine, SheetPod, evaluate_site_sheet_in, roof_snow_lines};
use crate::site::{DesignCriteria, LiveLoadOccupancy};

#[derive(Debug, Clone, PartialEq)]
pub struct CriteriaValue {
    /// Stable key (`material/fc`, `surface/roof/snow`).
    pub key: String,
    pub label: String,
    /// The part of the criteria it is on ("Great room: main wind force
    /// resisting system"), so six wind shears can be told apart in a list.
    pub group: String,
    /// Quantity concept id in the code library. Empty for a number the
    /// library has no quantity for: sheets use it by name.
    pub concept: String,
    pub value: f64,
    pub unit: String,
    pub source: String,
    /// The provision the value comes from or is bounded by, in the
    /// project's adopted frame. The server draws a `value.cites` edge to it.
    pub cite: Option<Cite>,
    /// Building part ids the value acts on (`value.on`).
    pub on: Vec<String>,
}

fn v(key: impl Into<String>, group: &str, label: impl Into<String>, concept: &str, value: f64, unit: &str, source: impl Into<String>) -> CriteriaValue {
    CriteriaValue {
        key: key.into(),
        label: label.into(),
        group: group.into(),
        concept: concept.into(),
        value,
        unit: unit.into(),
        source: source.into(),
        cite: None,
        on: Vec::new(),
    }
}

/// Every number on a pod is a value of the project, whether or not the code
/// library has a quantity for it (aj, 2026-12-24: "site and building values
/// should be available to the whole project").
fn from_pod(p: &SheetPod) -> impl Iterator<Item = CriteriaValue> + '_ {
    p.lines.iter().filter_map(|l| from_line(&p.title, l))
}

fn from_line(group: &str, l: &SheetLine) -> Option<CriteriaValue> {
    let value = l.value?;
    let label = if l.symbol.is_empty() { l.label.clone() } else { format!("{} {}", l.label, l.symbol) };
    Some(CriteriaValue {
        key: l.key.clone(),
        label,
        group: group.to_string(),
        concept: l.concept.clone().unwrap_or_default(),
        value,
        unit: l.unit.clone(),
        source: match &l.cite {
            Some(c) if l.source == "entered" => format!("entered ({})", c.label()),
            Some(c) => format!("{} ({})", l.source, c.label()),
            None => l.source.clone(),
        },
        cite: l.cite.clone(),
        on: l.on.clone(),
    })
}

/// Every number in `c` a calculator may link to, in the project's adopted
/// frame over the shipped library.
pub fn criteria_values(c: &DesignCriteria) -> Vec<CriteriaValue> {
    criteria_values_in(c, &c.frame())
}

/// Every number in `c` a calculator may link to. Values that are not known
/// yet (no seismic lookup, an ice load nobody entered) are left out rather
/// than written as zero. Site and roof snow values are the sheet lines that
/// carry a quantity concept, so the sheet and the value nodes are one list.
pub fn criteria_values_in(c: &DesignCriteria, frame: &Frame) -> Vec<CriteriaValue> {
    let mut out = Vec::new();
    if let Ok(sheet) = evaluate_site_sheet_in(c, frame) {
        out.extend(sheet.pods.iter().flat_map(from_pod));
    }
    out.extend(roof_snow_lines(c, frame).iter().filter_map(|l| from_line("Roof snow", l)));
    out.extend(
        crate::wind_building::wind_building(c, frame)
            .pods
            .iter()
            .flat_map(from_pod),
    );
    out.extend(
        crate::wind_cc::wind_cc(c, frame)
            .pods
            .iter()
            .flat_map(from_pod),
    );
    out.extend(
        crate::seismic_building::seismic_building(c, frame)
            .pods
            .iter()
            .flat_map(from_pod),
    );
    out.extend(
        crate::roof_snow::roof_snow(c, frame)
            .pods
            .iter()
            .flat_map(from_pod),
    );
    out.extend(
        crate::building_criteria::building_criteria(c, frame)
            .pods
            .iter()
            .flat_map(from_pod),
    );
    out.extend(
        crate::geometry::geometry_lines(&c.building)
            .iter()
            .flat_map(from_pod),
    );
    // A number two sheets print is one value: the line that says what it is.
    let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut one: Vec<CriteriaValue> = Vec::with_capacity(out.len());
    for v in out {
        match at.get(&v.key) {
            Some(&i) if one[i].concept.is_empty() && !v.concept.is_empty() => one[i] = v,
            Some(_) => {}
            None => {
                at.insert(v.key.clone(), one.len());
                one.push(v);
            }
        }
    }
    let mut out = one;
    // The blocks' plan sizes: on the drawing, not on a sheet line.
    for b in &c.building.blocks {
        for (key, label, value, unit) in
            [("length", "Plan length, east-west", b.length, "ft"), ("width", "Plan width, north-south", b.width, "ft"), ("pitch", "Roof pitch, rise in 12", b.pitch, "")]
        {
            out.push(v(format!("block/{}/{key}", b.id), &b.name, label, "", value, unit, "building"));
        }
    }
    for s in &c.surfaces {
        let key = |t: LoadType| format!("surface/{}/{}", s.id, t.id());
        let label = |t: LoadType| format!("{} · {} ({})", s.name, t.label(), t.symbol());
        out.push(v(key(LoadType::Dead), &s.name, label(LoadType::Dead), LoadType::Dead.concept(), s.dead_psf, "psf", "entered"));
        if s.occupancy != LiveLoadOccupancy::NoLive {
            let src = if s.live_is_entered() { "entered" } else { "Table 4.3-1" };
            out.push(v(key(LoadType::Live), &s.name, label(LoadType::Live), LoadType::Live.concept(), s.resolved_live_psf(&c.surfaces), "psf", src));
        }
        for line in load_lines(s, c) {
            if let Some(psf) = line.psf {
                out.push(v(key(line.load), &s.name, label(line.load), line.load.concept(), psf, "psf", line.source));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_f_c_defaults_to_2500() {
        let mut c = DesignCriteria::default();
        c.use_residential_surfaces();
        let values = criteria_values(&c);
        let mut keys: Vec<_> = values.iter().map(|v| v.key.clone()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), values.len());
        let fc = values.iter().find(|v| v.key == "material/fc").unwrap();
        assert_eq!((fc.value, fc.unit.as_str(), fc.concept.as_str()), (2500.0, "psi", "concrete.fc"));
        assert!(values.iter().any(|v| v.key == "surface/roof/snow"));
        assert!(!values.iter().any(|v| v.key == "surface/wall/live"), "walls carry no live load");
        assert!(!values.iter().any(|v| v.key == "surface/roof/ice"), "unentered ice is left out");
    }

    #[test]
    fn every_site_and_building_number_is_a_value_with_its_heading() {
        let c = crate::examples::bailey();
        let values = criteria_values(&c);
        let get = |k: &str| values.iter().find(|v| v.key == k).unwrap_or_else(|| panic!("no {k}"));
        assert_eq!(get("block/garage/eave").unit, "ft");
        assert_eq!(get("block/garage/length").group, "Garage");
        assert!(get("wind_building/garage/v_ns").group.starts_with("Garage"), "{}", get("wind_building/garage/v_ns").group);
        assert_eq!(get("seismic/sds").concept, "seismic.sds");
        assert!(get("seismic_building/diaphragm/garage/fx").value > 0.0);
        let mut keys: Vec<_> = values.iter().map(|v| &v.key).collect();
        keys.sort();
        let n = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), n, "one value to a key");
        // Every one can be named in full.
        for v in &values {
            assert!(ses_calc::exprs::full_name(&v.key).is_some(), "{}", v.key);
        }
    }
}
