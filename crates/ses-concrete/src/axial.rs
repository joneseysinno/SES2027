//! Column axial strength (simplified φPn,max).

/// Maximum design axial strength for a tied or spiral column, lb.
/// φPn,max = 0.80φ[0.85f'c(Ag−Ast)+fy Ast] for ties (ACI 22.4.2.1).
pub fn phi_pn_max(ag: f64, ast: f64, fc: f64, fy: f64, spiral: bool) -> f64 {
    if ag <= 0.0 || fc <= 0.0 || fy <= 0.0 {
        return 0.0;
    }
    let phi = if spiral { 0.75 } else { 0.65 };
    let po = 0.85 * fc * (ag - ast) + fy * ast;
    let factor = if spiral { 0.85 } else { 0.80 };
    phi * factor * po
}
