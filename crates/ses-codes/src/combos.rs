//! ASCE 7 Chapter 2 load combinations of one edition, read from the code
//! library, for calculators that do not depend on `ses-criteria`.
//!
//! A calculator names the edition its project adopts (`asce-7-22` under
//! IBC 2024, `asce-7-16` under IBC 2021) and gets every row of the basic
//! table (2.3.1 or 2.4.1) and the seismic table (2.3.6 or 2.4.5) with its
//! factors. Nothing is typed into a calculator: when an edition changes a
//! factor (ASCE 7-22 made snow strength-level: 0.7S in ASD, 1.0S in
//! strength), every calculator follows. Rows still marked `?` in the
//! library carry `verify`.

use crate::catalog;

/// The ASCE 7 edition SES uses when a calculator has none (IBC 2024).
pub const DEFAULT_ASCE7: &str = "asce-7-22";

/// Strength (2.3) or allowable stress (2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Set {
    Strength,
    Asd,
}

/// One row: the factors on each load case.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Combo {
    /// Where it is: `ASCE 7-22 2.4.1 (4 S)`.
    pub cite: String,
    pub d: f64,
    pub l: f64,
    pub lr: f64,
    pub s: f64,
    pub r: f64,
    pub w: f64,
    /// Horizontal seismic effect.
    pub e: f64,
    /// Vertical seismic effect factor (times 0.2 SDS D).
    pub ev: f64,
    /// Factor on lateral earth pressure where it adds (1.6 strength, 1.0
    /// allowable stress); not part of the row's printed name.
    pub h: f64,
    /// A factor in this row is not yet checked against the printed code.
    pub verify: bool,
}

fn term(f: f64, sym: &str) -> Option<String> {
    if f == 0.0 {
        return None;
    }
    let mut n = format!("{:.3}", f.abs());
    while n.ends_with('0') {
        n.pop();
    }
    if n.ends_with('.') {
        n.pop();
    }
    let body = if n == "1" { sym.to_string() } else { format!("{n}{sym}") };
    Some(if f < 0.0 { format!("− {body}") } else { body })
}

impl Combo {
    /// `D + 0.75L + 0.525S`.
    pub fn name(&self) -> String {
        let parts: Vec<String> = [
            (self.d, "D"),
            (self.l, "L"),
            (self.lr, "Lr"),
            (self.s, "S"),
            (self.r, "R"),
            (self.w, "W"),
            (self.e, "E"),
        ]
        .iter()
        .filter_map(|(f, s)| term(*f, s))
        .collect();
        parts.join(" + ").replace("+ − ", "− ")
    }

    /// Only gravity loads (no wind, no seismic).
    pub fn gravity(&self) -> bool {
        self.w == 0.0 && self.e == 0.0
    }

    /// Wind or seismic act upward against dead load (D factor below 1).
    pub fn counteracting(&self) -> bool {
        self.d < 1.0 && (self.w != 0.0 || self.e != 0.0)
    }
}

/// The edition id (`ASCE 7-22`) of a key (`asce-7-22`).
pub fn edition_id(key: &str) -> Option<String> {
    catalog().edition_by_key(key).map(|e| e.id.clone())
}

/// Every combination of `set` in edition `key` (`asce-7-22`), basic table
/// first, then the seismic table.
pub fn combos(key: &str, set: Set) -> Result<Vec<Combo>, String> {
    let ed = catalog()
        .edition_by_key(key)
        .ok_or_else(|| format!("{key} is not an edition in the code library"))?;
    let (basic, seismic) = match set {
        Set::Strength => ("2.3.1", "2.3.6"),
        Set::Asd => ("2.4.1", "2.4.5"),
    };
    let mut out = Vec::new();
    for loc in [basic, seismic] {
        let p = ed.provision(loc).ok_or_else(|| format!("{} has no {loc}", ed.id))?;
        let t = p.lookups.first().ok_or_else(|| format!("{} {loc} has no table", ed.id))?;
        let col = |row: &crate::outline::Row, name: &str| {
            t.outputs.iter().position(|o| o == name).and_then(|i| row.values.get(i).copied().flatten()).unwrap_or(0.0)
        };
        for row in &t.rows {
            let keys = row.keys.iter().filter(|k| *k != "-").cloned().collect::<Vec<_>>().join(" ");
            out.push(Combo {
                cite: format!("{} {loc} ({keys})", ed.id),
                d: col(row, "fD"),
                l: col(row, "fL"),
                lr: col(row, "fLr"),
                s: col(row, "fS"),
                r: col(row, "fR"),
                w: col(row, "fW"),
                e: col(row, "fEh"),
                ev: col(row, "fEv"),
                h: match set {
                    Set::Strength => 1.6,
                    Set::Asd => 1.0,
                },
                verify: row.verify || p.verify,
            });
        }
    }
    Ok(out)
}

/// Service-level loads, each case's total (any one unit). Wind and seismic
/// carry their sign: a negative value acts against dead load.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Loads {
    pub d: f64,
    pub l: f64,
    pub lr: f64,
    pub s: f64,
    pub r: f64,
    pub w: f64,
    pub e: f64,
    /// Lateral earth pressure H. ASCE 7 adds it to every row where it
    /// adds to the effect, at 1.6 in strength (2.3.1 note on H) and 1.0 in
    /// allowable stress (2.4.1); SES carries earth only where it adds.
    pub h: f64,
}

impl Loads {
    /// The axial values of case loads.
    pub fn axial(c: &ses_check::CaseLoads) -> Self {
        use ses_check::LoadCase as C;
        Loads {
            d: c.axial(C::Dead),
            l: c.axial(C::Live),
            lr: c.axial(C::RoofLive),
            s: c.axial(C::Snow),
            r: c.axial(C::Rain),
            w: c.axial(C::Wind),
            e: c.axial(C::Seismic),
            h: c.axial(C::Earth),
        }
    }
}

impl Combo {
    /// This row applied to the loads (vertical seismic left out).
    pub fn apply(&self, g: &Loads) -> f64 {
        self.d * g.d + self.transient(g)
    }

    /// The row's factored loads other than D.
    pub fn transient(&self, g: &Loads) -> f64 {
        self.l * g.l + self.lr * g.lr + self.s * g.s + self.r * g.r + self.w * g.w + self.e * g.e + self.h * g.h
    }
}

/// The row of `set` in edition `key` (empty: the default edition) that
/// gives the largest factored total of `g`, gravity rows first so a tie
/// keeps the simpler one.
pub fn governing(key: &str, set: Set, g: &Loads) -> Result<Combo, String> {
    let key = if key.trim().is_empty() { DEFAULT_ASCE7 } else { key };
    let mut rows = combos(key, set)?;
    rows.sort_by_key(|c| !c.gravity());
    let mut best: Option<(f64, Combo)> = None;
    for c in rows {
        let v = c.apply(g);
        if best.as_ref().is_none_or(|(b, _)| v > *b + 1e-9) {
            best = Some((v, c));
        }
    }
    best.map(|b| b.1).ok_or_else(|| format!("{key} has no load combinations"))
}

/// The snow factors of an edition's strength rows, for calculators that
/// build ACI Table 5.3.1-shaped rows themselves (ACI 5.3.1 repeats the
/// ASCE 7-16 rows; ASCE 7-22 made snow strength-level).
#[derive(Debug, Clone, PartialEq)]
pub struct SnowFactors {
    /// `ASCE 7-22`.
    pub edition: String,
    /// Row 2 (with 1.6L): 0.5 in 7-16, 0.3 in 7-22.
    pub with_live: f64,
    /// Row 3 (snow primary): 1.6 in 7-16, 1.0 in 7-22.
    pub primary: f64,
    /// Row 4 (with 1.0W): 0.5 in 7-16, 0.3 in 7-22.
    pub with_wind: f64,
    /// Row 6 (with 1.0E): 0.2 in 7-16, 0.15 in 7-22.
    pub seismic: f64,
}

/// Strength-design snow factors of edition `key` (empty: the default).
pub fn snow_factors(key: &str) -> Result<SnowFactors, String> {
    let key = if key.trim().is_empty() { DEFAULT_ASCE7 } else { key };
    let rows = combos(key, Set::Strength)?;
    let edition = edition_id(key).unwrap_or_else(|| key.to_string());
    let find = |tail: &str| {
        rows.iter()
            .find(|c| c.cite.ends_with(tail))
            .map(|c| c.s)
            .ok_or_else(|| format!("{edition} has no strength row {tail}"))
    };
    Ok(SnowFactors {
        with_live: find("2.3.1 (2 S)")?,
        primary: find("2.3.1 (3 S+L)")?,
        with_wind: find("2.3.1 (4 S)")?,
        seismic: find("2.3.6 (6)")?,
        edition,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asce_7_22_snow_is_strength_level_and_7_16_is_not() {
        let a22 = combos("asce-7-22", Set::Asd).unwrap();
        let a16 = combos("asce-7-16", Set::Asd).unwrap();
        let s3 = |v: &[Combo]| v.iter().find(|c| c.cite.ends_with("2.4.1 (3 S)")).unwrap().s;
        assert_eq!((s3(&a22), s3(&a16)), (0.7, 1.0));
        let four = a22.iter().find(|c| c.cite.ends_with("2.4.1 (4 S)")).unwrap();
        assert_eq!(four.name(), "D + 0.75L + 0.525S");
        let lrfd = combos("asce-7-22", Set::Strength).unwrap();
        let s = lrfd.iter().find(|c| c.cite.ends_with("2.3.1 (3 S+L)")).unwrap();
        assert_eq!((s.d, s.l, s.s), (1.2, 1.0, 1.0));
        let up = a22.iter().find(|c| c.cite.ends_with("2.4.1 (7)")).unwrap();
        assert!(up.counteracting() && up.name() == "0.6D + 0.6W", "{}", up.name());
        assert!(combos("asce-9-99", Set::Asd).is_err());
    }

    #[test]
    fn governing_gravity_follows_the_edition() {
        let g = Loads { d: 10.0, s: 30.0, ..Default::default() };
        let c22 = governing("asce-7-22", Set::Strength, &g).unwrap();
        assert_eq!(c22.name(), "1.2D + L + S");
        let c16 = governing("asce-7-16", Set::Strength, &g).unwrap();
        assert_eq!(c16.name(), "1.2D + L + 1.6S");
        let dead = governing("asce-7-22", Set::Strength, &Loads { d: 10.0, ..Default::default() }).unwrap();
        assert_eq!(dead.name(), "1.4D");
    }

    #[test]
    fn snow_factors_by_edition() {
        let a = snow_factors("asce-7-22").unwrap();
        assert_eq!((a.with_live, a.primary, a.with_wind, a.seismic), (0.3, 1.0, 0.3, 0.15));
        let b = snow_factors("asce-7-16").unwrap();
        assert_eq!((b.with_live, b.primary, b.with_wind, b.seismic), (0.5, 1.6, 0.5, 0.2));
    }
}
