//! Minimum reinforcement and cover helpers.

/// Minimum shrinkage and temperature reinforcement ratio (ACI 24.4.3.2).
pub fn rho_min_temp(fy: f64) -> f64 {
    if fy >= 60_000.0 {
        0.0018
    } else {
        0.0020
    }
}

/// Clear cover for cast-in-place concrete not exposed to weather, in.
pub fn cover_interior() -> f64 {
    1.5
}
