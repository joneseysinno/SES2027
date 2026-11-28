//! Diaphragm member placeholder. Hands each wall line unfactored shear by case.

use ses_check::{CaseLoads, DiaphragmDemand};

/// Build a diaphragm demand that carries unfactored shear to wall lines.
pub fn demand(span_ft: f64, depth_ft: f64, shear_plf: CaseLoads) -> DiaphragmDemand {
    DiaphragmDemand {
        span_ft,
        depth_ft,
        shear_plf,
    }
}
