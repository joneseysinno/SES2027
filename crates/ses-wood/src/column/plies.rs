//! The nails or bolts that make 2x plies one column (NDS 15.3.3, 15.3.4).
//! Kf applies only when they are there, so the sheet gives the schedule.

use serde::{Deserialize, Serialize};

use super::{Fastening, fmt_in};

/// How the plies are joined, as the detail says it. Lengths in inches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Joined {
    /// "30d common nails", "1/2 in bolts".
    pub fastener: String,
    pub diameter: f64,
    /// Along a row, and from the end of the column to the first one.
    pub spacing: f64,
    pub end: f64,
    pub rows: u32,
    /// Between rows (0 for one row), and from the edge to the first row.
    pub row_gap: f64,
    pub edge: f64,
    pub text: String,
}

/// Common nails: pennyweight, length, diameter.
const COMMON: [(&str, f64, f64); 7] = [
    ("10d", 3.0, 0.148),
    ("16d", 3.5, 0.162),
    ("20d", 4.0, 0.192),
    ("30d", 4.5, 0.207),
    ("40d", 5.0, 0.225),
    ("50d", 5.5, 0.244),
    ("60d", 6.0, 0.263),
];

/// The bolt offered.
const BOLT: f64 = 0.5;

/// The fasteners for `n` plies `t` thick and `d` wide.
pub fn join(how: Fastening, n: f64, t: f64, d: f64) -> Result<Joined, String> {
    let quarter = |x: f64| (x * 4.0).round() / 4.0;
    let up = |x: f64| (x * 4.0 - 1e-9).ceil() / 4.0;
    let two = d > 3.0 * t;
    let (fastener, dia, end, least_gap) = match how {
        Fastening::Nailed => {
            // Through every ply, and at least 3/4 into the last.
            let need = t * (n - 1.0) + 0.75 * t;
            let (name, _, dia) = COMMON
                .into_iter()
                .find(|(_, l, _)| *l >= need - 1e-9)
                .ok_or_else(|| format!("No common nail reaches through {n} plies ({need:.2} in, NDS 15.3.3): join them with bolts."))?;
            (format!("{name} common nails"), dia, 16.5 * dia, 10.0 * dia)
        }
        Fastening::Bolted => (format!("{} in bolts", fmt_in(BOLT)), BOLT, 7.7 * BOLT, 1.5 * BOLT),
    };
    let row_gap = if two { up(least_gap.max(d / 4.0)) } else { 0.0 };
    // No farther apart than the code lets the rows be.
    let row_gap = row_gap.min(if how == Fastening::Nailed { 20.0 } else { 10.0 } * dia);
    let (spacing, end, edge, rows) = (6.0 * t, quarter(end), (d - row_gap) / 2.0, if two { 2 } else { 1 });
    let text = format!(
        "{fastener} at {} in o.c. most, first {} in from each end, {}",
        fmt_in(spacing),
        fmt_in(end),
        if two { format!("2 rows {} in apart", fmt_in(row_gap)) } else { "1 row, staggered".to_string() }
    ) + if how == Fastening::Nailed { ", driven from alternate sides" } else { ", with washers" };
    Ok(Joined { fastener, diameter: dia, spacing, end, rows, row_gap, edge, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pack the sheet offers meets each limit of 15.3.3 and 15.3.4.
    #[test]
    fn every_pack_meets_the_spacing_rules() {
        for d in [3.5, 5.5, 7.25] {
            for n in [2.0, 3.0, 4.0] {
                let j = join(Fastening::Nailed, n, 1.5, d).unwrap();
                let k = |x: f64| x / j.diameter;
                assert!((15.0..=18.0).contains(&k(j.end)), "{j:?}");
                assert!(k(j.spacing) >= 20.0 && j.spacing <= 9.0, "{j:?}");
                assert!((5.0..=20.0).contains(&k(j.edge)), "{j:?}");
                assert!(j.rows == 1 || (10.0..=20.0).contains(&k(j.row_gap)), "{j:?}");
                assert_eq!(j.rows == 2, d > 4.5);
            }
            for n in [2.0, 3.0, 4.0, 5.0] {
                let j = join(Fastening::Bolted, n, 1.5, d).unwrap();
                let k = |x: f64| x / j.diameter;
                assert!((7.0..=8.4).contains(&k(j.end)), "{j:?}");
                assert!(k(j.spacing) >= 4.0, "{j:?}");
                assert!((1.5..=10.0).contains(&k(j.edge)), "{j:?}");
                assert!(j.rows == 1 || (1.5..=10.0).contains(&k(j.row_gap)), "{j:?}");
            }
        }
        assert_eq!(join(Fastening::Nailed, 2.0, 1.5, 5.5).unwrap().fastener, "10d common nails");
        assert_eq!(join(Fastening::Nailed, 3.0, 1.5, 5.5).unwrap().fastener, "30d common nails");
        assert!(join(Fastening::Nailed, 5.0, 1.5, 5.5).is_err());
    }
}
