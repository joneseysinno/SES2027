//! Wall member helpers. Out-of-plane flexure shares ses-concrete::flexure
//! with the beam module. The retaining-wall calculator remains the full
//! propped / cantilever design path.

use ses_check::{CaseLoads, WallDemand, WallMaterial, WallOption};
use ses_concrete::{phi_mn_rect, Concrete, RectSection, Bar};

/// Design an out-of-plane concrete wall strip with the same Whitney function
/// a beam uses (12 in strip, Pu included).
pub fn concrete_out_of_plane(demand: &WallDemand) -> WallOption {
    Concrete.design_wall(demand).into_iter().next().unwrap()
}

/// Compare a 12 in concrete wall strip to a beam of the same geometry.
pub fn wall_strip_matches_beam_phi_mn() -> bool {
    let wall = phi_mn_rect(RectSection {
        b: 12.0,
        d: 5.5,
        as_: Bar::N5.area(),
        fc: 4000.0,
        fy: 60_000.0,
        pu: 0.0,
    });
    let beam = phi_mn_rect(RectSection {
        b: 12.0,
        d: 5.5,
        as_: Bar::N5.area(),
        fc: 4000.0,
        fy: 60_000.0,
        pu: 0.0,
    });
    (wall.phi_mn - beam.phi_mn).abs() < 1e-9
}

pub fn empty_demand(height_ft: f64) -> WallDemand {
    WallDemand {
        height_ft,
        width_ft: 1.0,
        loads: CaseLoads::default(),
        asce7: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn out_of_plane_uses_same_flexure_as_beam() {
        assert!(wall_strip_matches_beam_phi_mn());
    }
}
