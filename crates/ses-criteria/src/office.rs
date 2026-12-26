//! What the office starts every new project with (ADR 0218).
//!
//! Values that depend on the address (snow, wind, seismic, soil bearing,
//! frost) are never here: one job's site must not slip into another. A
//! default is only a starting value. Every check still runs against the
//! code.

use serde::{Deserialize, Serialize};
use ses_wood::{SheetStarts, WoodStock};

use crate::frame::Adoption;
use crate::DesignCriteria;
use crate::loads::MaterialCriteria;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfficeDefaults {
    pub concrete_fc_psi: f64,
    pub rebar_fy_psi: f64,
    pub wood: WoodStock,
    /// The code edition projects are designed under (ADR 0219).
    pub adoption: Adoption,
    /// What the sheets of a project start with (ADR 0219).
    pub sheets: SheetStarts,
}

/// What SES ships with, for an office that has set nothing.
impl Default for OfficeDefaults {
    fn default() -> Self {
        let m = MaterialCriteria::default();
        Self { concrete_fc_psi: m.concrete_fc_psi, rebar_fy_psi: m.rebar_fy_psi, wood: m.wood, adoption: Adoption::default(), sheets: SheetStarts::default() }
    }
}

impl OfficeDefaults {
    /// Put them in `c`. The soil bearing beside the materials is the
    /// site's, and stays.
    pub fn put(&self, c: &mut DesignCriteria) {
        c.materials.concrete_fc_psi = self.concrete_fc_psi;
        c.materials.rebar_fy_psi = self.rebar_fy_psi;
        c.materials.wood = self.wood.clone();
        c.sheet_starts = self.sheets.clone();
    }

    /// Start a project with them: [`Self::put`], and the code edition. A
    /// project under way changes its edition on Site criteria only, since
    /// that moves every load it has.
    pub fn start(&self, c: &mut DesignCriteria) {
        self.put(c);
        c.adoption = self.adoption;
    }

    /// Whether `c` has all that [`Self::put`] writes.
    pub fn are_in(&self, c: &DesignCriteria) -> bool {
        let mut with = c.clone();
        self.put(&mut with);
        with.materials == c.materials && with.sheet_starts == c.sheet_starts
    }

    /// What is wrong with them, in words for the engineer.
    pub fn problem(&self) -> Option<String> {
        // ACI 318-19 Table 19.2.1.1: 2,500 psi is the least for structural
        // concrete.
        if !(2500.0..=15_000.0).contains(&self.concrete_fc_psi) {
            return Some("Concrete f\u{2032}c is from 2,500 psi, the least ACI 318 Table 19.2.1.1 allows, to 15,000 psi.".into());
        }
        if !(40_000.0..=100_000.0).contains(&self.rebar_fy_psi) {
            return Some("Reinforcement fy is from 40,000 psi (Grade 40) to 100,000 psi (Grade 100).".into());
        }
        self.wood.problem().or_else(|| self.sheets.problem())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_office_that_set_nothing_changes_nothing() {
        let mut c = DesignCriteria::default();
        OfficeDefaults::default().put(&mut c);
        assert_eq!(c, DesignCriteria::default());
        assert_eq!(OfficeDefaults::default().problem(), None);
    }

    #[test]
    fn the_soil_stays_the_sites() {
        let mut c = DesignCriteria::default();
        c.materials.soil_bearing_psf = 3000.0;
        let o = OfficeDefaults { concrete_fc_psi: 3000.0, ..OfficeDefaults::default() };
        assert!(!o.are_in(&c));
        o.put(&mut c);
        assert!(o.are_in(&c));
        assert_eq!((c.materials.concrete_fc_psi, c.materials.soil_bearing_psf), (3000.0, 3000.0));
    }

    #[test]
    fn the_edition_is_the_projects_once_it_has_started() {
        let o = OfficeDefaults { adoption: Adoption::Ibc2021, ..OfficeDefaults::default() };
        let mut c = DesignCriteria::default();
        o.put(&mut c);
        assert_eq!(c.adoption, Adoption::Ibc2024);
        assert!(o.are_in(&c));
        o.start(&mut c);
        assert_eq!(c.adoption, Adoption::Ibc2021);
    }

    #[test]
    fn residential_surfaces_take_the_usual_dead_loads() {
        let sheets = SheetStarts { roof_dead_psf: Some(15.0), floor_dead_psf: Some(12.0), ..SheetStarts::default() };
        let mut c = DesignCriteria::default();
        OfficeDefaults { sheets, ..OfficeDefaults::default() }.put(&mut c);
        c.use_residential_surfaces();
        let dead: Vec<f64> = c.surfaces.iter().map(|s| s.dead_psf).collect();
        assert_eq!(dead, [15.0, 12.0, 12.0, 0.0, 0.0], "what the office left blank is still asked for");
    }

    #[test]
    fn a_default_below_the_codes_least_is_refused() {
        assert!(OfficeDefaults { concrete_fc_psi: 2000.0, ..OfficeDefaults::default() }.problem().is_some());
        assert!(OfficeDefaults { rebar_fy_psi: 60.0, ..OfficeDefaults::default() }.problem().is_some());
    }
}
