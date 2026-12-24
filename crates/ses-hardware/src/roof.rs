//! Roof connectors: ties that hold a rafter or truss down on its plate,
//! girder truss tiedowns, and sloped rafter hangers. Allowable loads, lb.
//! The numbers and where each came from are in `data/README.md`.

use std::sync::OnceLock;

/// Uplift, along the plate (F1) and across it (F2), at the maker's 160
/// column: wind or earthquake, no further increase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub up: f64,
    pub f1: f64,
    pub f2: f64,
}

/// A tie from a rafter or a truss to the wall under it.
#[derive(Clone, Debug, PartialEq)]
pub struct Tie {
    pub model: String,
    /// Truss plies it is made for; 0 for a tie on one side of any member.
    pub plies: u32,
    pub member_fasteners: String,
    pub wall_fasteners: String,
    df: Held,
    spf: Held,
}

impl Tie {
    /// `dense`: Douglas fir-larch or southern pine, not SPF or hem-fir.
    pub fn held(&self, dense: bool) -> Held {
        if dense { self.df } else { self.spf }
    }
}

/// A sloped hanger for a sawn rafter, one ply.
#[derive(Clone, Debug, PartialEq)]
pub struct RafterHanger {
    pub model: String,
    /// "2x8".
    pub nominal: String,
    /// On a single 2x ledger; otherwise on a beam 3 in or thicker.
    pub on_ledger: bool,
    pub face_fasteners: String,
    pub rafter_fasteners: String,
    /// Uplift (160), then down at 100, 115 and 125.
    df: [f64; 4],
    spf: [f64; 4],
}

impl RafterHanger {
    pub fn up(&self, dense: bool) -> f64 {
        self.of(dense)[0]
    }

    /// Down at load duration `cd`: the column at or under it, and 0.9 of the
    /// first for dead load alone. Over 45 degrees 0.85 of it (p. 126).
    pub fn down(&self, dense: bool, cd: f64, over_45: bool) -> f64 {
        let t = self.of(dense);
        let v = if cd < 1.0 {
            t[1] * cd
        } else if cd < 1.15 {
            t[1]
        } else if cd < 1.25 {
            t[2]
        } else {
            t[3]
        };
        if over_45 { 0.85 * v } else { v }
    }

    fn of(&self, dense: bool) -> [f64; 4] {
        if dense { self.df } else { self.spf }
    }
}

fn rows(text: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    text.lines().skip(1).filter(|l| !l.trim().is_empty()).map(|l| l.split(',').map(str::trim).collect())
}

fn n(s: &str) -> f64 {
    s.parse().expect("connector tables hold plain numbers")
}

/// Ties for one rafter or truss, least uplift first.
pub fn ties() -> &'static [Tie] {
    static T: OnceLock<Vec<Tie>> = OnceLock::new();
    T.get_or_init(|| {
        rows(include_str!("../data/ties.csv"))
            .map(|r| Tie {
                model: r[0].into(),
                plies: 0,
                member_fasteners: r[1].into(),
                wall_fasteners: r[2].into(),
                df: Held { up: n(r[3]), f1: n(r[4]), f2: n(r[5]) },
                spf: Held { up: n(r[6]), f1: n(r[7]), f2: n(r[8]) },
            })
            .collect()
    })
}

/// Tiedowns for a girder truss, each for a number of plies.
pub fn girder_ties() -> &'static [Tie] {
    static T: OnceLock<Vec<Tie>> = OnceLock::new();
    T.get_or_init(|| {
        rows(include_str!("../data/girder_ties.csv"))
            .map(|r| Tie {
                model: r[0].into(),
                plies: r[1].parse().expect("plies"),
                member_fasteners: r[2].into(),
                wall_fasteners: r[3].into(),
                df: Held { up: n(r[4]), f1: n(r[5]), f2: n(r[6]) },
                spf: Held { up: n(r[7]), f1: n(r[8]), f2: n(r[9]) },
            })
            .collect()
    })
}

/// The rafter hanger for a sawn size, on a beam or on a single 2x ledger.
pub fn rafter_hanger(nominal: &str, on_ledger: bool) -> Option<&'static RafterHanger> {
    static T: OnceLock<Vec<RafterHanger>> = OnceLock::new();
    T.get_or_init(|| {
        rows(include_str!("../data/rafter_hangers.csv"))
            .map(|r| RafterHanger {
                model: r[0].into(),
                nominal: r[1].into(),
                on_ledger: r[2] == "ledger",
                face_fasteners: r[3].into(),
                rafter_fasteners: r[4].into(),
                df: [n(r[5]), n(r[6]), n(r[7]), n(r[8])],
                spf: [n(r[9]), n(r[10]), n(r[11]), n(r[12])],
            })
            .collect()
    })
    .iter()
    .find(|h| h.nominal == nominal && h.on_ledger == on_ledger)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_read_and_ties_go_from_least_to_most() {
        assert_eq!(ties().len(), 8);
        assert!(ties().windows(2).all(|w| w[0].df.up < w[1].df.up));
        assert!(ties().iter().chain(girder_ties()).all(|t| t.spf.up <= t.df.up));
        assert_eq!(ties().iter().find(|t| t.model == "H2.5A").unwrap().held(false), Held { up: 615.0, f1: 110.0, f2: 110.0 });
        assert_eq!(girder_ties().iter().find(|t| t.plies == 3).unwrap().model, "LGT3-SDS2.5");
    }

    #[test]
    fn a_hanger_takes_the_column_of_its_duration() {
        let h = rafter_hanger("2x8", false).unwrap();
        assert_eq!((h.down(true, 1.0, false), h.down(true, 1.15, false), h.down(true, 1.6, false)), (1315.0, 1340.0, 1340.0));
        assert!((h.down(true, 0.9, true) - 1315.0 * 0.9 * 0.85).abs() < 1e-9);
        assert!(rafter_hanger("2x4", false).is_none());
    }
}
