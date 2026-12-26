//! What a new sheet starts with in its project (ADR 0219): deflection
//! limits, spacings, dead loads and the usual hold-down. They are written
//! once, on a sheet that begins blank. From then on they are the sheet's
//! own: unlike the wood ([`crate::stock`]), nothing here follows.

use serde::{Deserialize, Serialize};

use crate::beam::WoodBeamInput;
use crate::floor_joist::FloorJoistInput;
use crate::roof::RoofInput;
use crate::shearwall::{HoldownKind, WoodShearwallInput};
use crate::stud::StudInput;

/// On-centre spacings a new sheet can start with, inches.
pub const SPACINGS: [f64; 4] = [12.0, 16.0, 19.2, 24.0];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SheetStarts {
    /// Beams, headers and floor joists, the n of L/n under live load.
    pub floor_live_limit: f64,
    /// The same under dead and live load.
    pub floor_total_limit: f64,
    /// Rafters, under live or snow load.
    pub roof_live_limit: f64,
    pub roof_total_limit: f64,
    /// Studs of exterior walls, under wind.
    pub wall_limit: f64,
    pub stud_spacing_in: f64,
    pub joist_spacing_in: f64,
    /// Trusses and rafters.
    pub roof_spacing_in: f64,
    /// Usual dead loads. `None`: the office has not said, and what needs
    /// one asks for it or starts from the sheet's own example.
    pub roof_dead_psf: Option<f64>,
    pub floor_dead_psf: Option<f64>,
    pub deck_dead_psf: Option<f64>,
    pub wall_dead_psf: Option<f64>,
    pub holdown: HoldownKind,
}

/// What each sheet opened with before an office could say.
impl Default for SheetStarts {
    fn default() -> Self {
        Self {
            floor_live_limit: 360.0,
            floor_total_limit: 240.0,
            roof_live_limit: 240.0,
            roof_total_limit: 180.0,
            wall_limit: 240.0,
            stud_spacing_in: 16.0,
            joist_spacing_in: 16.0,
            roof_spacing_in: 24.0,
            roof_dead_psf: None,
            floor_dead_psf: None,
            deck_dead_psf: None,
            wall_dead_psf: None,
            holdown: HoldownKind::default(),
        }
    }
}

impl SheetStarts {
    pub fn beam(&self, i: &WoodBeamInput) -> WoodBeamInput {
        WoodBeamInput { live_limit: self.floor_live_limit, total_limit: self.floor_total_limit, ..i.clone() }
    }

    pub fn joist(&self, i: &FloorJoistInput) -> FloorJoistInput {
        let mut beam = self.beam(&i.beam);
        beam.spacing_in = Some(self.joist_spacing_in);
        FloorJoistInput { beam, dead_psf: self.floor_dead_psf.unwrap_or(i.dead_psf), ..i.clone() }
    }

    pub fn roof(&self, i: &RoofInput) -> RoofInput {
        RoofInput {
            live_limit: self.roof_live_limit,
            total_limit: self.roof_total_limit,
            spacing_in: self.roof_spacing_in,
            stud_spacing_in: self.stud_spacing_in,
            dead_psf: self.roof_dead_psf.unwrap_or(i.dead_psf),
            ..i.clone()
        }
    }

    pub fn stud(&self, i: &StudInput) -> StudInput {
        StudInput { defl_limit: self.wall_limit, spacing_in: self.stud_spacing_in, wall_psf: self.wall_dead_psf.unwrap_or(i.wall_psf), ..i.clone() }
    }

    pub fn shearwall(&self, i: &WoodShearwallInput) -> WoodShearwallInput {
        WoodShearwallInput { holdown_kind: self.holdown, ..i.clone() }
    }

    /// Themselves, or what SES ships with while something is wrong with
    /// them: nothing looser than the code reaches a sheet.
    pub fn in_force(&self) -> Self {
        if self.problem().is_none() { self.clone() } else { Self::default() }
    }

    /// What is wrong with them, in words for the engineer. The limits are
    /// held to the loosest row of IBC Table 1604.3 for what they are used
    /// on, so a default can never sit below the code.
    pub fn problem(&self) -> Option<String> {
        // Table 1604.3: floor members L/360 live, L/240 D + L; roof members
        // with no ceiling L/180 and L/120; exterior walls with flexible
        // finishes L/120.
        let least = [
            ("Floor and beam live load deflection", self.floor_live_limit, 360.0),
            ("Floor and beam total load deflection", self.floor_total_limit, 240.0),
            ("Rafter live or snow load deflection", self.roof_live_limit, 180.0),
            ("Rafter total load deflection", self.roof_total_limit, 120.0),
            ("Exterior wall deflection", self.wall_limit, 120.0),
        ];
        for (what, n, least) in least {
            if !(least..=2000.0).contains(&n) {
                return Some(format!("{what} must be limited to L/{least:.0} or less (type {least:.0} or more). That is the most IBC Table 1604.3 allows."));
            }
        }
        for (what, s) in [("Stud", self.stud_spacing_in), ("Joist", self.joist_spacing_in), ("Truss and rafter", self.roof_spacing_in)] {
            if !SPACINGS.contains(&s) {
                return Some(format!("{what} spacing is 12, 16, 19.2 or 24 in. Type any other on the sheet."));
            }
        }
        for (what, d) in [("Roof", self.roof_dead_psf), ("Floor", self.floor_dead_psf), ("Deck", self.deck_dead_psf), ("Exterior wall", self.wall_dead_psf)] {
            if d.is_some_and(|d| !(d > 0.0 && d <= 200.0)) {
                return Some(format!("{what} dead load is more than 0 and at most 200 psf. Leave it blank to type it on each project."));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_office_that_set_nothing_starts_sheets_as_they_were() {
        let s = SheetStarts::default();
        assert_eq!(s.problem(), None);
        assert_eq!(s.beam(&Default::default()), WoodBeamInput::default());
        assert_eq!(s.joist(&Default::default()), FloorJoistInput::default());
        assert_eq!(s.roof(&Default::default()), RoofInput::default());
        assert_eq!(s.stud(&Default::default()), StudInput::default());
        assert_eq!(s.shearwall(&Default::default()), WoodShearwallInput::default());
    }

    #[test]
    fn each_value_reaches_its_sheets() {
        let s = SheetStarts {
            floor_live_limit: 480.0,
            wall_limit: 360.0,
            stud_spacing_in: 24.0,
            joist_spacing_in: 19.2,
            roof_dead_psf: Some(17.0),
            floor_dead_psf: Some(14.0),
            wall_dead_psf: Some(10.0),
            holdown: HoldownKind::Screwed,
            ..SheetStarts::default()
        };
        assert_eq!(s.problem(), None);
        let j = s.joist(&Default::default());
        assert_eq!((j.beam.live_limit, j.beam.spacing_in, j.dead_psf), (480.0, Some(19.2), 14.0));
        let r = s.roof(&Default::default());
        assert_eq!((r.dead_psf, r.stud_spacing_in, r.live_limit), (17.0, 24.0, 240.0));
        let w = s.stud(&Default::default());
        assert_eq!((w.defl_limit, w.spacing_in, w.wall_psf), (360.0, 24.0, 10.0));
        assert_eq!(s.shearwall(&Default::default()).holdown_kind, HoldownKind::Screwed);
    }

    #[test]
    fn nothing_looser_than_the_code_is_taken() {
        let ok = SheetStarts::default;
        assert!(SheetStarts { floor_live_limit: 240.0, ..ok() }.problem().unwrap().contains("1604.3"));
        assert!(SheetStarts { floor_total_limit: 180.0, ..ok() }.problem().is_some());
        assert!(SheetStarts { roof_live_limit: 120.0, ..ok() }.problem().is_some());
        assert!(SheetStarts { wall_limit: 90.0, ..ok() }.problem().is_some());
        assert!(SheetStarts { wall_limit: f64::NAN, ..ok() }.problem().is_some());
        assert!(SheetStarts { stud_spacing_in: 32.0, ..ok() }.problem().is_some());
        assert!(SheetStarts { roof_dead_psf: Some(0.0), ..ok() }.problem().is_some(), "a zero is not a dead load");
    }
}
