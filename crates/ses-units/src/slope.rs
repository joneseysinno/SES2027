//! Slopes kept as the ratio people draft them with (6:12), so a 6:12 roof
//! stays exactly 6:12 however often it is read and written.

use serde::{Deserialize, Serialize};

use crate::length::{Length, round_div};

/// Rise over run, reduced. `run` is always positive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Slope {
    pub rise: i64,
    pub run: i64,
}

impl Slope {
    /// `Slope::new(6, 12)`; the ratio is reduced, so it equals `new(1, 2)`.
    /// A zero run is not a slope.
    pub fn new(rise: i64, run: i64) -> Option<Self> {
        if run == 0 {
            return None;
        }
        let (rise, run) = if run < 0 { (-rise, -run) } else { (rise, run) };
        let g = gcd(rise.abs(), run).max(1);
        Some(Slope {
            rise: rise / g,
            run: run / g,
        })
    }

    /// Read `6:12`, `6/12` or `6 in 12`.
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim().to_ascii_lowercase();
        let (a, b) = t
            .split_once(':')
            .or_else(|| t.split_once('/'))
            .or_else(|| t.split_once(" in "))?;
        Slope::new(a.trim().parse().ok()?, b.trim().parse().ok()?)
    }

    /// Written over a run of `per` (12 for roofs): `6:12`. Exact when the
    /// reduced run divides `per`, otherwise the rise is rounded to 1/16.
    pub fn format_per(self, per: i64) -> String {
        if per.unsigned_abs().is_multiple_of(self.run as u64) {
            format!("{}:{per}", self.rise * (per / self.run))
        } else {
            let sixteenths = round_div(self.rise as i128 * per as i128 * 16, self.run as i128);
            format!("{}:{per}", sixteenths as f64 / 16.0)
        }
    }

    /// The angle from level, in radians.
    pub fn angle(self) -> f64 {
        (self.rise as f64).atan2(self.run as f64)
    }

    /// The rise over a horizontal `run`, rounded to a quantum.
    pub fn rise_over(self, run: Length) -> Length {
        Length::from_quanta(
            round_div(run.quanta() as i128 * self.rise as i128, self.run as i128) as i64,
        )
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_twelve_stays_six_twelve() {
        let s = Slope::parse("6:12").unwrap();
        assert_eq!(s, Slope::new(1, 2).unwrap());
        assert_eq!(s.format_per(12), "6:12");
        assert_eq!(s.rise_over(Length::feet(10)), Length::feet(5));
        assert!((s.angle().to_degrees() - 26.565).abs() < 1e-3);
        assert_eq!(Slope::parse("4 in 12").unwrap().format_per(12), "4:12");
        assert_eq!(Slope::new(1, 0), None);
    }
}
