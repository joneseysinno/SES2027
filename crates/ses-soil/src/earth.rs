//! Rankine earth-pressure coefficients.

fn rad(deg: f64) -> f64 {
    deg.to_radians()
}

/// Rankine active earth-pressure coefficient Ka.
pub fn active_ka(phi_deg: f64) -> f64 {
    let s = rad(phi_deg).sin();
    (1.0 - s) / (1.0 + s)
}

/// At-rest coefficient Ko ≈ 1 − sin φ.
pub fn at_rest_ko(phi_deg: f64) -> f64 {
    1.0 - rad(phi_deg).sin()
}

/// Rankine passive earth-pressure coefficient Kp.
pub fn passive_kp(phi_deg: f64) -> f64 {
    let s = rad(phi_deg).sin();
    (1.0 + s) / (1.0 - s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ka_at_thirty() {
        let ka = active_ka(30.0);
        assert!((ka - 1.0 / 3.0).abs() < 1e-9);
    }
}
