//! ASD load combinations for wood members, read from the code library in
//! the project's ASCE 7 edition (`ses_codes::combos`), each with the NDS
//! load duration of the shortest load in it (Table 2.3.2 keys).
//!
//! Wood calculators never type a combination in: ASCE 7-22 writes snow as
//! 0.7S and 0.525S (strength-level snow) where ASCE 7-16 wrote 1.0S and
//! 0.75S, and a member follows its project's edition.

use ses_codes::combos::{Combo, Set, combos};

pub use ses_codes::combos::DEFAULT_ASCE7;

/// One ASD combination as wood checks it.
#[derive(Debug, Clone, PartialEq)]
pub struct WoodCombo {
    pub name: String,
    pub cite: String,
    /// Factors on D, L, S, Lr, W, E.
    pub k: [f64; 6],
    /// Factor on the vertical seismic effect 0.2 SDS D (ASCE 7 12.4.2.2).
    /// Its sign goes with the row; a sheet that knows SDS adds it to D.
    pub ev: f64,
    /// NDS Table 2.3.2 key of the shortest load.
    pub duration: &'static str,
    pub verify: bool,
}

fn duration(c: &Combo) -> &'static str {
    if c.w != 0.0 || c.e != 0.0 {
        "ten_minutes"
    } else if c.lr != 0.0 {
        "seven_days"
    } else if c.s != 0.0 {
        "two_months"
    } else if c.l != 0.0 {
        "ten_years"
    } else {
        "permanent"
    }
}

/// Every ASD combination of `asce7` (`asce-7-22`) that uses only D, L, S,
/// Lr, W and E (rain rows are left out: SES has no rain case), wind and
/// seismic ones only when `lateral`. Vertical seismic is not folded in.
pub fn asd(asce7: &str, lateral: bool) -> Result<Vec<WoodCombo>, String> {
    let key = if asce7.trim().is_empty() { DEFAULT_ASCE7 } else { asce7 };
    Ok(combos(key, Set::Asd)?
        .into_iter()
        .filter(|c| c.r == 0.0 && (lateral || c.gravity()))
        .map(|c| WoodCombo {
            name: Combo { ev: 0.0, ..c.clone() }.name(),
            cite: c.cite.clone(),
            k: [c.d, c.l, c.s, c.lr, c.w, c.e],
            ev: c.ev,
            duration: duration(&c),
            verify: c.verify,
        })
        .collect())
}

/// NDS 2024 Table 2.3.2 load duration factor CD for a duration key.
pub fn cd(duration: &str) -> Result<f64, String> {
    let ed = ses_codes::catalog()
        .edition_by_key(crate::joist::NDS_KEY)
        .ok_or_else(|| "NDS 2024 is not in the code library".to_string())?;
    ed.provision("Table 2.3.2")
        .and_then(|p| p.lookups.first())
        .and_then(|l| l.value(&[duration], "CD"))
        .ok_or_else(|| format!("NDS 2024 Table 2.3.2 has no CD for {duration}"))
}

/// The row that governs a stress check whose demand is the factored sum of
/// `loads` (D, L, S, Lr, W, E), against capacity times CD: the largest
/// sum / CD. Returns the row, its factored sum and its CD.
pub fn governing(asce7: &str, loads: [f64; 6]) -> Result<(WoodCombo, f64, f64), String> {
    let mut best: Option<(f64, WoodCombo, f64, f64)> = None;
    for c in asd(asce7, true)? {
        let sum: f64 = (0..6).map(|j| c.k[j] * loads[j]).sum();
        let cd = cd(c.duration)?;
        let key = sum / cd;
        if best.as_ref().is_none_or(|b| key > b.0 + 1e-9) {
            best = Some((key, c, sum, cd));
        }
    }
    best.map(|b| (b.1, b.2, b.3)).ok_or_else(|| "no ASD combinations".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gravity_rows_follow_the_edition() {
        let g22 = asd("asce-7-22", false).unwrap();
        let names: Vec<&str> = g22.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["D", "D + L", "D + Lr", "D + 0.7S", "D + 0.75L + 0.75Lr", "D + 0.75L + 0.525S"]);
        assert_eq!(g22[3].duration, "two_months");
        let g16 = asd("asce-7-16", false).unwrap();
        assert!(g16.iter().any(|c| c.name == "D + 0.75L + 0.75S"));
        let all = asd("", true).unwrap();
        assert!(all.iter().any(|c| c.name == "0.6D + 0.6W" && c.duration == "ten_minutes"));
    }
}
