//! One-way and punching shear (ACI 318-19 §22.5).

/// φVc for a rectangular section without shear reinforcement, lb.
/// Uses Table 22.5.5.1(c): Vc = 2λ√f'c bw d with λ = 1.0.
/// When `shallow_foundation` is true, λ_s = 1.0 per 13.2.6.2.
pub fn phi_vc_one_way(bw: f64, d: f64, fc: f64, shallow_foundation: bool) -> f64 {
    if bw <= 0.0 || d <= 0.0 || fc <= 0.0 {
        return 0.0;
    }
    let lambda = 1.0;
    let lambda_s = if shallow_foundation {
        1.0
    } else {
        (2.0 / (1.0 + d / 10.0)).sqrt().min(1.0)
    };
    let vc = 2.0 * lambda * lambda_s * fc.sqrt() * bw * d;
    0.75 * vc
}

/// φVc for two-way punching on a square critical section, lb.
/// Simplified: boc = 4*(c + d), Vc = 4λ√f'c boc d.
pub fn phi_vc_punching(column_side: f64, d: f64, fc: f64) -> f64 {
    if column_side <= 0.0 || d <= 0.0 || fc <= 0.0 {
        return 0.0;
    }
    let boc = 4.0 * (column_side + d);
    let vc = 4.0 * fc.sqrt() * boc * d;
    0.75 * vc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_way_positive() {
        let v = phi_vc_one_way(12.0, 17.5, 4000.0, false);
        assert!(v > 10_000.0);
    }
}
