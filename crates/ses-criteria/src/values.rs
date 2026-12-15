//! The criteria as a list of typed values.
//!
//! The criteria document is what the screens edit. What calculators link to
//! is this list: one entry per number, each with a stable key and the
//! quantity concept it denotes. The analysis suite writes each entry as a
//! shared value node (`ses_codes::values`) on every save.

use crate::loads::{LoadType, load_lines};
use crate::frame::{Cite, Frame};
use crate::sheet::{SheetLine, evaluate_site_sheet_in, roof_snow_lines};
use crate::site::{DesignCriteria, LiveLoadOccupancy};

#[derive(Debug, Clone, PartialEq)]
pub struct CriteriaValue {
    /// Stable key (`material/fc`, `surface/roof/snow`).
    pub key: String,
    pub label: String,
    /// Quantity concept id in the code library.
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

fn v(key: impl Into<String>, label: impl Into<String>, concept: &str, value: f64, unit: &str, source: impl Into<String>) -> CriteriaValue {
    CriteriaValue {
        key: key.into(),
        label: label.into(),
        concept: concept.into(),
        value,
        unit: unit.into(),
        source: source.into(),
        cite: None,
        on: Vec::new(),
    }
}

fn from_line(l: &SheetLine) -> Option<CriteriaValue> {
    let concept = l.concept.clone()?;
    let value = l.value?;
    let label = if l.symbol.is_empty() { l.label.clone() } else { format!("{} {}", l.label, l.symbol) };
    Some(CriteriaValue {
        key: l.key.clone(),
        label,
        concept,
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
        out.extend(sheet.pods.iter().flat_map(|p| &p.lines).filter_map(from_line));
    }
    out.extend(roof_snow_lines(c, frame).iter().filter_map(from_line));
    out.extend(
        crate::wind_building::wind_building(c, frame)
            .pods
            .iter()
            .flat_map(|p| &p.lines)
            .filter_map(from_line),
    );
    out.extend(
        crate::wind_cc::wind_cc(c, frame)
            .pods
            .iter()
            .flat_map(|p| &p.lines)
            .filter_map(from_line),
    );
    out.extend(
        crate::seismic_building::seismic_building(c, frame)
            .pods
            .iter()
            .flat_map(|p| &p.lines)
            .filter_map(from_line),
    );
    out.extend(
        crate::roof_snow::roof_snow(c, frame)
            .pods
            .iter()
            .flat_map(|p| &p.lines)
            .filter_map(from_line),
    );
    out.extend(
        crate::building_criteria::building_criteria(c, frame)
            .pods
            .iter()
            .flat_map(|p| &p.lines)
            .filter_map(from_line),
    );
    out.extend(
        crate::geometry::geometry_lines(&c.building)
            .iter()
            .flat_map(|p| &p.lines)
            .filter_map(from_line),
    );
    for s in &c.surfaces {
        let key = |t: LoadType| format!("surface/{}/{}", s.id, t.id());
        let label = |t: LoadType| format!("{} · {} ({})", s.name, t.label(), t.symbol());
        out.push(v(key(LoadType::Dead), label(LoadType::Dead), LoadType::Dead.concept(), s.dead_psf, "psf", "entered"));
        if s.occupancy != LiveLoadOccupancy::NoLive {
            let src = if s.live_is_entered() { "entered" } else { "Table 4.3-1" };
            out.push(v(key(LoadType::Live), label(LoadType::Live), LoadType::Live.concept(), s.resolved_live_psf(&c.surfaces), "psf", src));
        }
        for line in load_lines(s, c) {
            if let Some(psf) = line.psf {
                out.push(v(key(line.load), label(line.load), line.load.concept(), psf, "psf", line.source));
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
}
