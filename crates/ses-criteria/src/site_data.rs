//! Site values proposed from the site's coordinates.
//!
//! One click on the site sheet fetches what public services know about the
//! location (ADR 0014): the geocoder's latitude and longitude, the USGS
//! ground elevation, and bare-earth terrain grids around the site from which
//! [`crate::topo`] finds hills and escarpments for Kzt. Nothing fetched is
//! written into the criteria by itself. Each number is a **proposal** with
//! its source; the engineer accepts it (the criteria take the number) or
//! types something else. While the criteria value still equals the proposal
//! the sheet says where it came from, and the value node keeps a
//! `value.from` edge to the evidence. Change the number and both go away:
//! it is then the engineer's own value.

use serde::{Deserialize, Serialize};

use crate::frame::Frame;
use crate::sheet::SiteCriteriaSheet;
use crate::site::DesignCriteria;
use crate::topo::{Terrain, TerrainGrid, TopoResult, kzt_from_terrain, profile_view};
use ses_calc::sketch::View;

pub const LATITUDE: &str = "site/latitude";
pub const LONGITUDE: &str = "site/longitude";
pub const ELEVATION: &str = "site/elevation";
pub const KZT: &str = "wind/kzt";
pub const SNOW_PG: &str = "snow/pg";

/// One number a service returned for the site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    /// The criteria value it proposes (`site/elevation`).
    pub key: String,
    pub value: f64,
    pub unit: String,
    /// Who measured it (`USGS 3DEP (EPQS), 1 m`).
    pub service: String,
    /// The exact request, so anyone can repeat it.
    pub url: String,
}

/// What one fill fetched, as stored on the graph.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Survey {
    pub lat: f64,
    pub lon: f64,
    pub matched_address: String,
    pub fetched_at_ms: i64,
    pub observations: Vec<Observation>,
    /// Finest first.
    pub grids: Vec<TerrainGrid>,
    /// Services that failed, in words.
    pub problems: Vec<String>,
}

/// A proposed criteria value and whether the criteria use it now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteProposal {
    pub key: String,
    pub label: String,
    pub value: f64,
    pub unit: String,
    /// `USGS 3DEP (EPQS), 1 m`.
    pub source: String,
    /// What the criteria hold now.
    pub current: Option<f64>,
    /// The criteria hold exactly this proposal.
    pub accepted: bool,
    /// Shown for reference; the adopted code takes the value from
    /// elsewhere, so it cannot be accepted.
    #[serde(default)]
    pub reference_only: bool,
    /// What the engineer should know before accepting (code basis,
    /// warnings), in words.
    #[serde(default)]
    pub notes: Vec<String>,
}

/// What the site sheet shows about the last fill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteDataSheet {
    pub lat: f64,
    pub lon: f64,
    pub matched_address: String,
    pub fetched_at_ms: i64,
    pub proposals: Vec<SiteProposal>,
    pub topo: Option<TopoResult>,
    /// One profile per wind direction.
    pub views: Vec<View>,
    pub problems: Vec<String>,
}

/// Height K3 is evaluated at: the tallest mean roof height of the building
/// sheet's blocks, or 0 (K3 = 1, the largest Kzt) before a building exists.
pub fn kzt_height(c: &DesignCriteria) -> f64 {
    c.building.blocks.iter().map(|b| b.mean_roof_ft()).fold(0.0, f64::max)
}

/// The value a key holds in the criteria.
pub fn current(c: &DesignCriteria, key: &str) -> Option<f64> {
    match key {
        LATITUDE => c.site.latitude,
        LONGITUDE => c.site.longitude,
        ELEVATION => c.site.elevation_ft,
        KZT => Some(c.wind_site.kzt),
        SNOW_PG => Some(c.snow.ground_snow_psf),
        _ => None,
    }
}

/// Put `value` into the criteria under `key`. False for an unknown key.
pub fn accept(c: &mut DesignCriteria, key: &str, value: f64) -> bool {
    match key {
        LATITUDE => c.site.latitude = Some(value),
        LONGITUDE => c.site.longitude = Some(value),
        ELEVATION => c.site.elevation_ft = Some(value),
        KZT => c.wind_site.kzt = value,
        SNOW_PG => c.snow.ground_snow_psf = value,
        _ => return false,
    }
    true
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

/// Kzt for the survey's terrain with the criteria's exposure and building.
pub fn topo(c: &DesignCriteria, s: &Survey, frame: &Frame) -> Option<TopoResult> {
    if s.grids.is_empty() {
        return None;
    }
    let t = Terrain { lat: s.lat, lon: s.lon, grids: s.grids.clone() };
    Some(kzt_from_terrain(&t, c.wind_site.wind_exposure, kzt_height(c), frame))
}

/// Proposals from a survey, rounded the way they are entered (elevation to
/// the foot, Kzt up to the next 0.01, coordinates to 6 places).
pub fn proposals(c: &DesignCriteria, s: &Survey, topo: Option<&TopoResult>) -> Vec<SiteProposal> {
    let mut out = Vec::new();
    let mut push = |key: &str, label: &str, value: f64, unit: &str, source: String| {
        let cur = current(c, key);
        out.push(SiteProposal {
            key: key.into(),
            label: label.into(),
            value,
            unit: unit.into(),
            source,
            current: cur,
            accepted: cur.is_some_and(|v| same(v, value)),
            reference_only: false,
            notes: Vec::new(),
        });
    };
    let round6 = |v: f64| (v * 1e6).round() / 1e6;
    if !s.matched_address.is_empty() || s.lat != 0.0 || s.lon != 0.0 {
        let src = if s.matched_address.is_empty() { "entered".to_string() } else { "Census geocoder".to_string() };
        push(LATITUDE, "Latitude", round6(s.lat), "°", src.clone());
        push(LONGITUDE, "Longitude", round6(s.lon), "°", src);
    }
    for o in &s.observations {
        if o.key == ELEVATION {
            push(ELEVATION, "Ground elevation", o.value.round(), "ft", o.service.clone());
        }
    }
    if let Some(t) = topo {
        let kzt = (t.kzt * 100.0 - 1e-9).ceil() / 100.0;
        let src = match t.governing {
            Some(d) => format!("USGS 3DEP terrain, wind from {} (Fig. 26.8-1)", d.id()),
            None => "USGS 3DEP terrain: no qualifying hill or escarpment".into(),
        };
        push(KZT, "Topographic factor Kzt", kzt.max(1.0), "", src);
    }
    if let Some(mut p) = crate::utah_snow::proposal(c, s) {
        p.current = current(c, SNOW_PG);
        p.accepted = p.current.is_some_and(|v| same(v, p.value));
        out.push(p);
    }
    out
}

/// The sheet the screen shows for a survey.
pub fn site_data_sheet(c: &DesignCriteria, s: &Survey, frame: &Frame) -> SiteDataSheet {
    let topo = topo(c, s, frame);
    let proposals = proposals(c, s, topo.as_ref());
    let views = topo
        .as_ref()
        .map(|t| t.directions.iter().filter_map(profile_view).collect())
        .unwrap_or_default();
    SiteDataSheet {
        lat: s.lat,
        lon: s.lon,
        matched_address: s.matched_address.clone(),
        fetched_at_ms: s.fetched_at_ms,
        proposals,
        topo,
        views,
        problems: s.problems.clone(),
    }
}

/// Name the source on every sheet line whose value is an accepted
/// proposal (`entered` becomes `USGS 3DEP (EPQS), 1 m`).
pub fn mark_sources(sheet: &mut SiteCriteriaSheet, proposals: &[SiteProposal]) {
    for line in sheet.pods.iter_mut().flat_map(|p| p.lines.iter_mut()) {
        if let Some(p) = proposals.iter().find(|p| p.key == line.key && p.accepted && !p.reference_only) {
            line.source = p.source.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepting_marks_the_sheet_and_editing_unmarks_it() {
        let mut c = DesignCriteria::default();
        let s = Survey {
            lat: 40.76,
            lon: -111.89,
            matched_address: "1 Main St".into(),
            observations: vec![Observation {
                key: ELEVATION.into(),
                value: 4260.94,
                unit: "ft".into(),
                service: "USGS 3DEP (EPQS), 1 m".into(),
                url: "https://epqs.nationalmap.gov/v1/json?x=-111.89&y=40.76".into(),
            }],
            ..Default::default()
        };
        let p = proposals(&c, &s, None);
        let elev = p.iter().find(|p| p.key == ELEVATION).unwrap();
        assert_eq!(elev.value, 4261.0);
        assert!(!elev.accepted);
        for q in &p {
            assert!(accept(&mut c, &q.key, q.value));
        }
        let p = proposals(&c, &s, None);
        assert!(p.iter().all(|q| q.accepted));
        let mut sheet = crate::sheet::evaluate_site_sheet(&c).unwrap();
        mark_sources(&mut sheet, &p);
        assert_eq!(sheet.line(ELEVATION).unwrap().source, "USGS 3DEP (EPQS), 1 m");
        c.site.elevation_ft = Some(4300.0);
        let p = proposals(&c, &s, None);
        let mut sheet = crate::sheet::evaluate_site_sheet(&c).unwrap();
        mark_sources(&mut sheet, &p);
        assert_eq!(sheet.line(ELEVATION).unwrap().source, "entered");
    }
}
