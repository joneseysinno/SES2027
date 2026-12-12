//! CG2 + CG3: quantity concepts and edition symbols.
//!
//! A **quantity** is edition-independent and typed by its dimension (from
//! the calculator's units layer, `ses_calc::units`), never by its name
//! (D-CG4). A **symbol** is one edition's local name for a quantity and has
//! exactly one `denotes` link. "Same thing across codes" is derived: two
//! symbols that denote the same quantity.
//!
//! Every identifier here must be checked against a licensed copy before a
//! fixture is pinned (plan §8). Where the editions differ that is the point
//! of keeping symbols per edition: ASCE 7-22 dropped the snow importance
//! factor Is that ASCE 7-16 used (risk-targeted ground snow maps instead),
//! so `snow.is` has a 7-16 symbol and no 7-22 one.

use ses_calc::units::{Dim, dim_of};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edition {
    /// Stable id, also the scope tag (`ACI 318-19`).
    pub id: &'static str,
    /// Short paraphrased title.
    pub title: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quantity {
    /// Stable dotted id (`concrete.fc`). Stored data names it.
    pub id: &'static str,
    pub name: &'static str,
    /// The unit values of this quantity are usually written in. Its
    /// dimension is the quantity's type.
    pub unit: &'static str,
}

impl Quantity {
    pub fn dim(&self) -> Option<Dim> {
        dim_of(self.unit)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Symbol {
    pub edition: &'static str,
    /// As printed (`f′c`, `SDS`).
    pub text: &'static str,
    /// The quantity it denotes.
    pub denotes: &'static str,
    /// Where it is defined, paraphrased (no code text).
    pub note: &'static str,
}

pub struct Library {
    pub editions: &'static [Edition],
    pub quantities: &'static [Quantity],
    pub symbols: &'static [Symbol],
}

const fn ed(id: &'static str, title: &'static str) -> Edition {
    Edition { id, title }
}
const fn q(id: &'static str, name: &'static str, unit: &'static str) -> Quantity {
    Quantity { id, name, unit }
}
const fn s(edition: &'static str, text: &'static str, denotes: &'static str, note: &'static str) -> Symbol {
    Symbol { edition, text, denotes, note }
}

const ACI_14: &str = "ACI 318-14";
const ACI_19: &str = "ACI 318-19";
const AISC_22: &str = "AISC 360-22";
const ASCE_16: &str = "ASCE 7-16";
const ASCE_22: &str = "ASCE 7-22";
const IBC_21: &str = "IBC 2021";

/// The library SES seeds. Grows by appending; ids never change.
pub const LIBRARY: Library = Library {
    editions: &[
        ed(ACI_14, "Building code requirements for structural concrete, 2014"),
        ed(ACI_19, "Building code requirements for structural concrete, 2019"),
        ed(AISC_22, "Specification for structural steel buildings, 2022"),
        ed(ASCE_16, "Minimum design loads for buildings, 2016"),
        ed(ASCE_22, "Minimum design loads for buildings, 2022"),
        ed(IBC_21, "International Building Code, 2021"),
    ],
    quantities: &[
        q("concrete.fc", "Specified compressive strength of concrete", "psi"),
        q("rebar.fy", "Specified yield strength of reinforcement", "psi"),
        q("steel.fy", "Specified minimum yield stress of structural steel", "ksi"),
        q("soil.bearing_allowable", "Allowable soil bearing pressure", "psf"),
        q("wind.basic_speed", "Basic wind speed", "mph"),
        q("snow.ground", "Ground snow load", "psf"),
        q("snow.flat_roof", "Flat roof snow load", "psf"),
        q("snow.is", "Snow importance factor", ""),
        q("seismic.ss", "Mapped short-period spectral acceleration", "g"),
        q("seismic.s1", "Mapped 1-second spectral acceleration", "g"),
        q("seismic.sds", "Design short-period spectral acceleration", "g"),
        q("seismic.sd1", "Design 1-second spectral acceleration", "g"),
        q("seismic.ie", "Seismic importance factor", ""),
        q("seismic.cs", "Seismic response coefficient", ""),
        q("load.dead", "Dead load on a surface", "psf"),
        q("load.live", "Live load on a surface", "psf"),
        q("load.roof_live", "Roof live load", "psf"),
        q("load.snow", "Snow load on a surface", "psf"),
        q("load.ice", "Ice load on a surface", "psf"),
        q("load.rain", "Rain load on a surface", "psf"),
        q("load.wind", "Wind pressure on a surface", "psf"),
        q("load.seismic", "Seismic out-of-plane pressure on a surface", "psf"),
    ],
    symbols: &[
        s(ACI_14, "f′c", "concrete.fc", "notation, Ch. 2"),
        s(ACI_14, "fy", "rebar.fy", "notation, Ch. 2"),
        s(ACI_19, "f′c", "concrete.fc", "notation, Ch. 2"),
        s(ACI_19, "fy", "rebar.fy", "notation, Ch. 2"),
        s(AISC_22, "Fy", "steel.fy", "symbols list"),
        s(AISC_22, "f′c", "concrete.fc", "composite members, Ch. I"),
        s(ASCE_16, "V", "wind.basic_speed", "Ch. 26"),
        s(ASCE_16, "pg", "snow.ground", "Ch. 7"),
        s(ASCE_16, "pf", "snow.flat_roof", "Ch. 7"),
        s(ASCE_16, "Is", "snow.is", "Ch. 7, by risk category"),
        s(ASCE_16, "SS", "seismic.ss", "Ch. 11"),
        s(ASCE_16, "S1", "seismic.s1", "Ch. 11"),
        s(ASCE_16, "SDS", "seismic.sds", "Ch. 11"),
        s(ASCE_16, "SD1", "seismic.sd1", "Ch. 11"),
        s(ASCE_16, "Ie", "seismic.ie", "Ch. 11, by risk category"),
        s(ASCE_22, "V", "wind.basic_speed", "Ch. 26"),
        s(ASCE_22, "pg", "snow.ground", "Ch. 7, risk-targeted"),
        s(ASCE_22, "pf", "snow.flat_roof", "Ch. 7"),
        s(ASCE_22, "SS", "seismic.ss", "Ch. 11"),
        s(ASCE_22, "S1", "seismic.s1", "Ch. 11"),
        s(ASCE_22, "SDS", "seismic.sds", "Ch. 11"),
        s(ASCE_22, "SD1", "seismic.sd1", "Ch. 11"),
        s(ASCE_22, "Ie", "seismic.ie", "Ch. 11, by risk category"),
        s(ASCE_22, "D", "load.dead", "Ch. 2 load symbols"),
        s(ASCE_22, "L", "load.live", "Ch. 2 load symbols"),
        s(ASCE_22, "Lr", "load.roof_live", "Ch. 2 load symbols"),
        s(ASCE_22, "S", "load.snow", "Ch. 2 load symbols"),
        s(ASCE_22, "Di", "load.ice", "Ch. 2 load symbols"),
        s(ASCE_22, "R", "load.rain", "Ch. 2 load symbols"),
        s(ASCE_22, "W", "load.wind", "Ch. 2 load symbols"),
        s(ASCE_22, "E", "load.seismic", "Ch. 2 load symbols"),
        s(IBC_21, "allowable bearing", "soil.bearing_allowable", "presumptive values, Ch. 18"),
    ],
};

/// What [`Library::report`] found. Empty means the library is consistent.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub duplicate_quantities: Vec<&'static str>,
    /// `edition/text` defined twice.
    pub duplicate_symbols: Vec<String>,
    /// Symbols whose `denotes` names no quantity.
    pub unknown_quantity: Vec<String>,
    pub unknown_edition: Vec<String>,
    /// Quantities whose unit has no dimension in `ses_calc::units`.
    pub untyped: Vec<&'static str>,
}

impl Report {
    pub fn is_clean(&self) -> bool {
        *self == Report::default()
    }
}

impl Library {
    pub fn quantity(&self, id: &str) -> Option<&'static Quantity> {
        self.quantities.iter().find(|q| q.id == id)
    }

    pub fn edition(&self, id: &str) -> Option<&'static Edition> {
        self.editions.iter().find(|e| e.id == id)
    }

    /// The symbols denoting `quantity`, across editions.
    pub fn symbols_for(&self, quantity: &str) -> Vec<&'static Symbol> {
        self.symbols.iter().filter(|s| s.denotes == quantity).collect()
    }

    /// The symbol `quantity` has in `edition`, if it has one there.
    pub fn symbol_in(&self, edition: &str, quantity: &str) -> Option<&'static Symbol> {
        self.symbols
            .iter()
            .find(|s| s.edition == edition && s.denotes == quantity)
    }

    /// Consistency report (duplicate concepts, dangling `denotes`, untyped
    /// quantities). Reported, never repaired.
    pub fn report(&self) -> Report {
        let mut r = Report::default();
        let mut seen = std::collections::HashSet::new();
        for q in self.quantities {
            if !seen.insert(q.id) {
                r.duplicate_quantities.push(q.id);
            }
            if q.dim().is_none() {
                r.untyped.push(q.id);
            }
        }
        let mut seen = std::collections::HashSet::new();
        for s in self.symbols {
            let key = format!("{}/{}", s.edition, s.text);
            if !seen.insert(key.clone()) {
                r.duplicate_symbols.push(key.clone());
            }
            if self.quantity(s.denotes).is_none() {
                r.unknown_quantity.push(key.clone());
            }
            if self.edition(s.edition).is_none() {
                r.unknown_edition.push(key);
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seeded_library_is_consistent() {
        assert!(LIBRARY.report().is_clean(), "{:?}", LIBRARY.report());
    }

    #[test]
    fn aci_and_aisc_f_c_are_one_concept() {
        // CG3 cross-code join: same concept, found through `denotes`.
        let aci = LIBRARY.symbol_in(ACI_19, "concrete.fc").unwrap();
        let aisc = LIBRARY.symbol_in(AISC_22, "concrete.fc").unwrap();
        assert_eq!(aci.denotes, aisc.denotes);
        assert_eq!(LIBRARY.symbols_for("concrete.fc").len(), 3);
    }

    #[test]
    fn rebar_and_steel_yield_are_different_concepts_with_the_same_dimension() {
        let a = LIBRARY.quantity("rebar.fy").unwrap();
        let b = LIBRARY.quantity("steel.fy").unwrap();
        assert_ne!(a.id, b.id);
        assert_eq!(a.dim(), b.dim());
    }

    #[test]
    fn asce_7_22_has_no_snow_importance_factor() {
        assert!(LIBRARY.symbol_in(ASCE_16, "snow.is").is_some());
        assert!(LIBRARY.symbol_in(ASCE_22, "snow.is").is_none());
    }

    #[test]
    fn problems_are_reported_not_repaired() {
        static BAD: Library = Library {
            editions: &[Edition { id: "X 1", title: "x" }],
            quantities: &[
                Quantity { id: "a", name: "a", unit: "psi" },
                Quantity { id: "a", name: "a again", unit: "furlongs" },
            ],
            symbols: &[
                Symbol { edition: "X 1", text: "a", denotes: "a", note: "" },
                Symbol { edition: "X 1", text: "a", denotes: "nope", note: "" },
                Symbol { edition: "Y 2", text: "b", denotes: "a", note: "" },
            ],
        };
        let r = BAD.report();
        assert_eq!(r.duplicate_quantities, ["a"]);
        assert_eq!(r.untyped, ["a"]);
        assert_eq!(r.duplicate_symbols, ["X 1/a"]);
        assert_eq!(r.unknown_quantity, ["X 1/a"]);
        assert_eq!(r.unknown_edition, ["Y 2/b"]);
    }
}
