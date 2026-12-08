//! Printing lengths: 3'-4 5/16", 40 5/16", 3.36', 1 250, 1.250 m.
//!
//! All rounding is exact integer arithmetic on quanta, so the printed value
//! is always within half a precision step of the stored one.

use serde::{Deserialize, Serialize};

use crate::ladder::System;
use crate::length::{Length, Q_PER_FT, Q_PER_IN, Q_PER_M, Q_PER_MM, round_div};

/// How a length is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Style {
    /// 3'-4 5/16"; under a foot, inches only (4 1/2").
    FeetInches,
    /// 40 5/16".
    Inches,
    /// 3.36'.
    DecimalFeet,
    /// 1 250 (drawing convention: no unit).
    Millimetres,
    /// 1.250 m.
    Metres,
}

/// How finely a length is written. User defined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Precision {
    /// Fractions of an inch down to 1/n (n a power of two, at most 128).
    /// Ignored by the decimal and metric styles, which then use 0 places
    /// (3 for metres).
    Fraction(u32),
    /// Decimal places in the style's own unit (inches for the inch styles,
    /// feet, mm or m).
    Places(u8),
}

impl Precision {
    /// The coarser of two precisions of the same kind. Different kinds
    /// keep `self`.
    pub fn coarsest(self, other: Precision) -> Precision {
        match (self, other) {
            (Precision::Fraction(a), Precision::Fraction(b)) => Precision::Fraction(a.min(b)),
            (Precision::Places(a), Precision::Places(b)) => Precision::Places(a.min(b)),
            _ => self,
        }
    }

    /// The precision that prints a ladder step without losing it.
    pub fn for_step(system: System, step: Length) -> Precision {
        match system {
            System::Imperial => {
                let q = step.quanta().max(1);
                if q >= Q_PER_IN {
                    Precision::Fraction(1)
                } else {
                    // Ladder steps below 1" are 1/2^k inches, so this is exact.
                    Precision::Fraction((Q_PER_IN / q).clamp(1, 128) as u32)
                }
            }
            System::Metric => {
                let mut places = 0u8;
                let mut unit = Q_PER_MM;
                while step.quanta() < unit && places < 3 {
                    unit /= 10;
                    places += 1;
                }
                Precision::Places(places)
            }
        }
    }
}

/// A style and a precision together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Format {
    pub style: Style,
    pub precision: Precision,
}

impl Format {
    pub const fn new(style: Style, precision: Precision) -> Self {
        Format { style, precision }
    }

    /// The default for a unit system: feet-inches to 1/16", or whole mm.
    pub fn default_for(system: System) -> Self {
        match system {
            System::Imperial => Format::new(Style::FeetInches, Precision::Fraction(16)),
            System::Metric => Format::new(Style::Millimetres, Precision::Places(0)),
        }
    }

    pub fn system(self) -> System {
        match self.style {
            Style::FeetInches | Style::Inches | Style::DecimalFeet => System::Imperial,
            Style::Millimetres | Style::Metres => System::Metric,
        }
    }

    /// The same style at another precision (for zoom-honest readouts).
    pub fn with_precision(self, precision: Precision) -> Self {
        Format { precision, ..self }
    }

    /// Print a length.
    pub fn format(self, len: Length) -> String {
        let q = len.quanta() as i128;
        match (self.style, self.precision) {
            (Style::FeetInches, Precision::Fraction(d)) => fraction(q, d, true),
            (Style::Inches, Precision::Fraction(d)) => fraction(q, d, false),
            (Style::FeetInches, Precision::Places(p)) => decimal_inches(q, p, true),
            (Style::Inches, Precision::Places(p)) => decimal_inches(q, p, false),
            (Style::DecimalFeet, pr) => {
                let p = places_or(pr, 2);
                format!("{}'", decimal(q, Q_PER_FT, p, false))
            }
            (Style::Millimetres, pr) => decimal(q, Q_PER_MM, places_or(pr, 0), true),
            (Style::Metres, pr) => format!("{} m", decimal(q, Q_PER_M, places_or(pr, 3), false)),
        }
    }

    /// Print a value read from the cursor: marked approximate (≈).
    pub fn approx(self, len: Length) -> String {
        format!("\u{2248} {}", self.format(len))
    }
}

/// A length as text that reads back exactly (`parse(exact(l), _) == l`):
/// feet-inches when it is a whole number of 1/128", otherwise millimetres
/// with as many places as it takes (a quantum is 0.0015625 mm). For
/// storing typed or snapped sizes, never for display.
pub fn exact(len: Length) -> String {
    let q = len.quanta() as i128;
    if q % (Q_PER_IN as i128 / 128) == 0 {
        return fraction(q, 128, true);
    }
    // 1 quantum = 15625e-7 mm, so seven places are always enough.
    let m = q * 15_625;
    let sign = if m < 0 { "-" } else { "" };
    let m = m.abs();
    let (int, frac) = (m / 10_000_000, m % 10_000_000);
    let frac = format!("{frac:07}");
    format!("{sign}{int}.{} mm", frac.trim_end_matches('0'))
}

fn places_or(p: Precision, default: u8) -> u8 {
    match p {
        Precision::Places(p) => p,
        Precision::Fraction(_) => default,
    }
}

fn gcd(a: i128, b: i128) -> i128 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// Feet-inches or inches with a reduced fraction.
fn fraction(q: i128, den: u32, feet: bool) -> String {
    let d = den.clamp(1, 128) as i128;
    let n = round_div(q * d, Q_PER_IN as i128);
    let sign = if n < 0 { "-" } else { "" };
    let n = n.abs();
    let whole_in = n / d;
    let (mut num, mut dd) = (n % d, d);
    if num > 0 {
        let g = gcd(num, dd);
        num /= g;
        dd /= g;
    }
    // After feet, zero inches still print: 3'-0 1/2".
    let frac = |inch: i128, after_feet: bool| -> String {
        match (inch, num) {
            (i, 0) => format!("{i}"),
            (0, _) if !after_feet => format!("{num}/{dd}"),
            (i, _) => format!("{i} {num}/{dd}"),
        }
    };
    if feet && whole_in >= 12 {
        let (ft, inch) = (whole_in / 12, whole_in % 12);
        format!("{sign}{ft}'-{}\"", frac(inch, true))
    } else {
        format!("{sign}{}\"", frac(whole_in, false))
    }
}

fn decimal_inches(q: i128, p: u8, feet: bool) -> String {
    let scale = 10i128.pow(p as u32);
    let m = round_div(q * scale, Q_PER_IN as i128);
    let sign = if m < 0 { "-" } else { "" };
    let m = m.abs();
    let per_ft = 12 * scale;
    if feet && m >= per_ft {
        format!("{sign}{}'-{}\"", m / per_ft, digits(m % per_ft, p, false))
    } else {
        format!("{sign}{}\"", digits(m, p, false))
    }
}

/// `q` in units of `unit` quanta, rounded to `p` places.
fn decimal(q: i128, unit: i64, p: u8, group: bool) -> String {
    let scale = 10i128.pow(p as u32);
    let m = round_div(q * scale, unit as i128);
    let sign = if m < 0 { "-" } else { "" };
    format!("{sign}{}", digits(m.abs(), p, group))
}

/// A non-negative count of 10^-p units as text, optionally grouping
/// thousands with thin spaces (1 250).
fn digits(m: i128, p: u8, group: bool) -> String {
    let scale = 10i128.pow(p as u32);
    let int = (m / scale).to_string();
    let int = if group && int.len() > 3 {
        let mut out = String::new();
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i).is_multiple_of(3) {
                out.push('\u{2009}');
            }
            out.push(c);
        }
        out
    } else {
        int
    };
    if p == 0 {
        int
    } else {
        format!("{int}.{:0width$}", m % scale, width = p as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fi(d: u32) -> Format {
        Format::new(Style::FeetInches, Precision::Fraction(d))
    }

    #[test]
    fn exact_text_reads_back() {
        use crate::{System, parse};
        for q in [
            0i64, 127, 254, 16_256, 195_072 + 7 * 127, -3_048, 1, 641, 640_000, -12_345_678,
        ] {
            let l = Length::from_quanta(q);
            let t = exact(l);
            assert_eq!(parse(&t, System::Imperial).unwrap(), l, "{t}");
            assert_eq!(parse(&t, System::Metric).unwrap(), l, "{t}");
        }
        assert_eq!(exact(Length::ft_in(3, 4, 5, 16)), "3'-4 5/16\"");
        assert_eq!(exact(Length::from_quanta(641)), "1.0015625 mm");
    }

    #[test]
    fn feet_inches_with_fractions() {
        assert_eq!(fi(16).format(Length::ft_in(3, 4, 5, 16)), "3'-4 5/16\"");
        assert_eq!(fi(16).format(Length::feet(3)), "3'-0\"");
        assert_eq!(fi(16).format(Length::ft_in(3, 0, 1, 2)), "3'-0 1/2\"");
        // Under a foot: inches only (aj, 2026-12-08).
        assert_eq!(fi(16).format(Length::ft_in(0, 4, 1, 2)), "4 1/2\"");
        assert_eq!(fi(16).format(Length::inch_fraction(1, 2)), "1/2\"");
        assert_eq!(fi(16).format(Length::ZERO), "0\"");
        assert_eq!(fi(16).format(-Length::ft_in(2, 1, 1, 4)), "-2'-1 1/4\"");
    }

    #[test]
    fn fractions_reduce_and_round_to_precision() {
        assert_eq!(fi(16).format(Length::inch_fraction(8, 16)), "1/2\"");
        // 5/16" at 1/8" precision rounds half away from zero to 3/8".
        assert_eq!(fi(8).format(Length::inch_fraction(5, 16)), "3/8\"");
        // Rounding carries into the next foot.
        assert_eq!(fi(16).format(Length::from_in_f64(11.99)), "1'-0\"");
        // A float that is almost 1/16" still prints as 1/16".
        assert_eq!(fi(16).format(Length::from_in_f64(0.0624999)), "1/16\"");
    }

    #[test]
    fn other_imperial_styles() {
        let l = Length::ft_in(3, 4, 5, 16);
        assert_eq!(
            Format::new(Style::Inches, Precision::Fraction(16)).format(l),
            "40 5/16\""
        );
        assert_eq!(
            Format::new(Style::Inches, Precision::Places(4)).format(l),
            "40.3125\""
        );
        assert_eq!(
            Format::new(Style::FeetInches, Precision::Places(3)).format(l),
            "3'-4.313\""
        );
        assert_eq!(
            Format::new(Style::DecimalFeet, Precision::Places(2)).format(l),
            "3.36'"
        );
    }

    #[test]
    fn metric_styles() {
        let mm = Format::default_for(System::Metric);
        assert_eq!(mm.format(Length::mm(1250)), "1\u{2009}250");
        assert_eq!(mm.format(Length::mm(125)), "125");
        assert_eq!(mm.format(Length::ft_in(3, 4, 5, 16)), "1\u{2009}024");
        assert_eq!(
            Format::new(Style::Millimetres, Precision::Places(1)).format(Length::inches(1)),
            "25.4"
        );
        assert_eq!(
            Format::new(Style::Metres, Precision::Places(3)).format(Length::mm(1250)),
            "1.250 m"
        );
        assert_eq!(mm.format(-Length::mm(5)), "-5");
    }

    #[test]
    fn approximate_readouts_are_marked() {
        assert_eq!(fi(16).approx(Length::inch_fraction(5, 8)), "\u{2248} 5/8\"");
    }

    #[test]
    fn precision_for_ladder_steps() {
        assert_eq!(
            Precision::for_step(System::Imperial, Length::inch_fraction(1, 16)),
            Precision::Fraction(16)
        );
        assert_eq!(
            Precision::for_step(System::Imperial, Length::feet(5)),
            Precision::Fraction(1)
        );
        assert_eq!(
            Precision::for_step(System::Metric, Length::mm(5)),
            Precision::Places(0)
        );
        assert_eq!(
            Precision::for_step(System::Metric, Length::from_quanta(64)),
            Precision::Places(1)
        );
    }
}
