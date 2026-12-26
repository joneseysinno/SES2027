//! What the office starts every new project with (ADR 0218).
//!
//! Values that depend on the address (snow, wind, seismic, soil bearing,
//! frost) are never here: one job's site must not slip into another. A
//! default is only a starting value. Every check still runs against the
//! code.

use serde::{Deserialize, Serialize};
use ses_wood::WoodStock;

use crate::DesignCriteria;
use crate::loads::MaterialCriteria;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfficeDefaults {
    pub concrete_fc_psi: f64,
    pub rebar_fy_psi: f64,
    pub wood: WoodStock,
}

/// What SES ships with, for an office that has set nothing.
impl Default for OfficeDefaults {
    fn default() -> Self {
        let m = MaterialCriteria::default();
        Self { concrete_fc_psi: m.concrete_fc_psi, rebar_fy_psi: m.rebar_fy_psi, wood: m.wood }
    }
}

impl OfficeDefaults {
    /// Put them in `c`. The soil bearing beside the materials is the
    /// site's, and stays.
    pub fn put(&self, c: &mut DesignCriteria) {
        c.materials.concrete_fc_psi = self.concrete_fc_psi;
        c.materials.rebar_fy_psi = self.rebar_fy_psi;
        c.materials.wood = self.wood.clone();
    }

    /// Whether `c` has all of them.
    pub fn are_in(&self, c: &DesignCriteria) -> bool {
        let mut with = c.clone();
        self.put(&mut with);
        with.materials == c.materials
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
        self.wood.problem()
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
    fn a_default_below_the_codes_least_is_refused() {
        assert!(OfficeDefaults { concrete_fc_psi: 2000.0, ..OfficeDefaults::default() }.problem().is_some());
        assert!(OfficeDefaults { rebar_fy_psi: 60.0, ..OfficeDefaults::default() }.problem().is_some());
    }
}
