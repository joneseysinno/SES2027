//! The criteria as a list of typed values.
//!
//! The criteria document is what the screens edit. What calculators link to
//! is this list: one entry per number, each with a stable key and the
//! quantity concept it denotes. The analysis suite writes each entry as a
//! shared value node (`ses_codes::values`) on every save.

use crate::loads::{LoadType, load_lines};
use crate::site::{DesignCriteria, LiveLoadOccupancy};

#[derive(Debug, Clone, PartialEq)]
pub struct CriteriaValue {
    /// Stable key (`material/fc`, `surface/roof/snow`).
    pub key: String,
    pub label: String,
    /// Quantity concept id in the code library.
    pub concept: &'static str,
    pub value: f64,
    pub unit: &'static str,
    pub source: String,
}

fn v(key: impl Into<String>, label: impl Into<String>, concept: &'static str, value: f64, unit: &'static str, source: impl Into<String>) -> CriteriaValue {
    CriteriaValue {
        key: key.into(),
        label: label.into(),
        concept,
        value,
        unit,
        source: source.into(),
    }
}

/// Every number in `c` a calculator may link to. Values that are not known
/// yet (no seismic lookup, an ice load nobody entered) are left out rather
/// than written as zero.
pub fn criteria_values(c: &DesignCriteria) -> Vec<CriteriaValue> {
    let m = &c.materials;
    let mut out = vec![
        v("material/fc", "Concrete f′c", "concrete.fc", m.concrete_fc_psi, "psi", "office default 2500 psi unless changed"),
        v("material/fy", "Reinforcement fy", "rebar.fy", m.rebar_fy_psi, "psi", "Grade 60 unless changed"),
        v("material/q_allow", "Allowable soil bearing", "soil.bearing_allowable", m.soil_bearing_psf, "psf", "IBC Table 1806.2 presumptive unless changed"),
        v("seismic/ie", "Seismic importance Ie", "seismic.ie", c.site.risk_category.seismic_importance(), "", format!("Risk Category {}", c.site.risk_category.id())),
    ];
    if c.wind_site.wind_speed_mph > 0.0 {
        out.push(v("wind/v", "Basic wind speed V", "wind.basic_speed", c.wind_site.wind_speed_mph, "mph", "entered"));
    }
    out.push(v("snow/pg", "Ground snow pg", "snow.ground", c.snow.ground_snow_psf, "psf", "entered"));
    out.push(v("snow/pf", "Flat roof snow pf", "snow.flat_roof", c.snow.flat_roof_psf(), "psf", if c.snow.flat_roof_snow_psf.is_some() { "entered" } else { "ASCE 7-22 §7.3" }));
    if let Some(s) = &c.seismic {
        let src = "USGS ASCE 7-22 lookup";
        out.push(v("seismic/ss", "SS", "seismic.ss", s.ss, "g", src));
        out.push(v("seismic/s1", "S1", "seismic.s1", s.s1, "g", src));
        out.push(v("seismic/sds", "SDS", "seismic.sds", s.sds, "g", src));
        out.push(v("seismic/sd1", "SD1", "seismic.sd1", s.sd1, "g", src));
    }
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
        assert_eq!((fc.value, fc.unit, fc.concept), (2500.0, "psi", "concrete.fc"));
        assert!(values.iter().any(|v| v.key == "surface/roof/snow"));
        assert!(!values.iter().any(|v| v.key == "surface/wall/live"), "walls carry no live load");
        assert!(!values.iter().any(|v| v.key == "surface/roof/ice"), "unentered ice is left out");
    }
}
