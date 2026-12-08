//! [`Length`]: an exact count of 1/640 mm.

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Rem, Sub, SubAssign};

use serde::{Deserialize, Serialize};

/// Quanta in one millimetre.
pub const Q_PER_MM: i64 = 640;
/// Quanta in one inch (25.4 mm exactly).
pub const Q_PER_IN: i64 = 16_256;
/// Quanta in one foot.
pub const Q_PER_FT: i64 = 12 * Q_PER_IN;
/// Quanta in one metre.
pub const Q_PER_M: i64 = 1000 * Q_PER_MM;

/// A signed length, stored as a whole number of quanta (1/640 mm each,
/// about 1.6 µm). The i64 range is about 14 billion km.
///
/// Arithmetic between lengths is exact. Anything that divides or uses
/// trigonometry goes through [`Length::from_mm_f64`] or
/// [`Length::from_in_f64`], the one place a value is rounded to a quantum.
#[derive(
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    minicbor::Encode,
    minicbor::Decode,
)]
#[serde(transparent)]
#[cbor(transparent)]
pub struct Length(#[n(0)] pub i64);

impl Length {
    pub const ZERO: Length = Length(0);
    /// One quantum, the finest length SES stores.
    pub const QUANTUM: Length = Length(1);

    pub const fn from_quanta(q: i64) -> Self {
        Length(q)
    }
    pub const fn quanta(self) -> i64 {
        self.0
    }

    /// Whole millimetres, exact.
    pub const fn mm(mm: i64) -> Self {
        Length(mm * Q_PER_MM)
    }
    /// Whole inches, exact.
    pub const fn inches(inches: i64) -> Self {
        Length(inches * Q_PER_IN)
    }
    /// Whole feet, exact.
    pub const fn feet(feet: i64) -> Self {
        Length(feet * Q_PER_FT)
    }
    /// Whole metres, exact.
    pub const fn metres(m: i64) -> Self {
        Length(m * Q_PER_M)
    }

    /// `num/den` inches, exact when the fraction divides 1/128 in (any
    /// drafting fraction), otherwise rounded to the nearest quantum.
    pub fn inch_fraction(num: i64, den: i64) -> Self {
        Length(round_div(num as i128 * Q_PER_IN as i128, den as i128) as i64)
    }

    /// Feet, inches and a fraction of an inch: `ft_in(3, 4, 5, 16)` is
    /// 3'-4 5/16". All parts share the sign of the whole.
    pub fn ft_in(feet: i64, inches: i64, num: i64, den: i64) -> Self {
        Length::feet(feet) + Length::inches(inches) + Length::inch_fraction(num, den)
    }

    /// Millimetres from a float, rounded to the nearest quantum.
    pub fn from_mm_f64(mm: f64) -> Self {
        Length((mm * Q_PER_MM as f64).round() as i64)
    }
    /// Inches from a float, rounded to the nearest quantum.
    pub fn from_in_f64(inches: f64) -> Self {
        Length((inches * Q_PER_IN as f64).round() as i64)
    }
    /// Feet from a float, rounded to the nearest quantum.
    pub fn from_ft_f64(feet: f64) -> Self {
        Length((feet * Q_PER_FT as f64).round() as i64)
    }

    pub fn to_mm_f64(self) -> f64 {
        self.0 as f64 / Q_PER_MM as f64
    }
    pub fn to_in_f64(self) -> f64 {
        self.0 as f64 / Q_PER_IN as f64
    }
    pub fn to_ft_f64(self) -> f64 {
        self.0 as f64 / Q_PER_FT as f64
    }
    pub fn to_m_f64(self) -> f64 {
        self.0 as f64 / Q_PER_M as f64
    }

    pub const fn abs(self) -> Self {
        Length(self.0.abs())
    }
    pub const fn signum(self) -> i64 {
        self.0.signum()
    }
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// Round to the nearest multiple of `step` (halves away from zero).
    /// A zero or negative step leaves the value as it is.
    pub fn round_to(self, step: Length) -> Self {
        if step.0 <= 0 {
            return self;
        }
        Length(round_div(self.0 as i128, step.0 as i128) as i64 * step.0)
    }

    /// The multiple of `step` at or below this length (towards minus
    /// infinity), so grid lines are found the same way on both sides of
    /// the grid's zero.
    pub fn floor_to(self, step: Length) -> Self {
        if step.0 <= 0 {
            return self;
        }
        Length(self.0.div_euclid(step.0) * step.0)
    }

    /// Where this length sits between grid lines `step` apart:
    /// the line at or below it, how far past that line, and how far short
    /// of the next. This is the tape reading: "5/8" past 7'-3", 2 3/8"
    /// short of 7'-6"".
    pub fn between(self, step: Length) -> Between {
        let line = self.floor_to(step);
        let past = self - line;
        Between {
            line,
            past,
            short: if past.is_zero() {
                Length::ZERO
            } else {
                step - past
            },
            next: line + step,
        }
    }

    pub fn checked_add(self, rhs: Length) -> Option<Length> {
        self.0.checked_add(rhs.0).map(Length)
    }
    pub fn checked_sub(self, rhs: Length) -> Option<Length> {
        self.0.checked_sub(rhs.0).map(Length)
    }
}

/// A cursor position read against a grid step. See [`Length::between`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Between {
    /// The grid line at or below the position.
    pub line: Length,
    /// Distance past that line (0 when on it).
    pub past: Length,
    /// Distance short of the next line (0 when on a line).
    pub short: Length,
    /// The next grid line.
    pub next: Length,
}

/// `n / d` rounded to nearest, halves away from zero. `d` must not be 0.
pub(crate) fn round_div(n: i128, d: i128) -> i128 {
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    if n >= 0 {
        (n + d / 2) / d
    } else {
        -((-n + d / 2) / d)
    }
}

impl fmt::Debug for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Length({}q = {:.4} mm)", self.0, self.to_mm_f64())
    }
}

impl Add for Length {
    type Output = Length;
    fn add(self, rhs: Length) -> Length {
        Length(self.0 + rhs.0)
    }
}
impl Sub for Length {
    type Output = Length;
    fn sub(self, rhs: Length) -> Length {
        Length(self.0 - rhs.0)
    }
}
impl AddAssign for Length {
    fn add_assign(&mut self, rhs: Length) {
        self.0 += rhs.0;
    }
}
impl SubAssign for Length {
    fn sub_assign(&mut self, rhs: Length) {
        self.0 -= rhs.0;
    }
}
impl Neg for Length {
    type Output = Length;
    fn neg(self) -> Length {
        Length(-self.0)
    }
}
impl Mul<i64> for Length {
    type Output = Length;
    fn mul(self, rhs: i64) -> Length {
        Length(self.0 * rhs)
    }
}
impl Mul<Length> for i64 {
    type Output = Length;
    fn mul(self, rhs: Length) -> Length {
        Length(self * rhs.0)
    }
}
/// How many whole `rhs` fit (truncating), e.g. how many 16" spaces in a run.
impl Div for Length {
    type Output = i64;
    fn div(self, rhs: Length) -> i64 {
        self.0 / rhs.0
    }
}
impl Rem for Length {
    type Output = Length;
    fn rem(self, rhs: Length) -> Length {
        Length(self.0 % rhs.0)
    }
}
impl Sum for Length {
    fn sum<I: Iterator<Item = Length>>(iter: I) -> Length {
        iter.fold(Length::ZERO, Add::add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_quantum_serves_both_systems() {
        assert_eq!(Length::mm(1).quanta(), 640);
        assert_eq!(Length::inches(1).quanta(), 16_256);
        assert_eq!(Length::inch_fraction(1, 128).quanta(), 127);
        // 1 in is exactly 25.4 mm.
        assert_eq!(Length::inches(10), Length::mm(254));
    }

    #[test]
    fn chained_sixteenths_stay_exact() {
        let sixteenth = Length::inch_fraction(1, 16);
        let total: Length = std::iter::repeat_n(sixteenth, 1000).sum();
        assert_eq!(total, Length::inch_fraction(125, 2)); // 62 1/2"
    }

    #[test]
    fn ft_in_builds_architectural_lengths() {
        let l = Length::ft_in(3, 4, 5, 16);
        assert_eq!(l, Length::inch_fraction(40 * 16 + 5, 16));
    }

    #[test]
    fn rounding_and_floor() {
        let step = Length::inch_fraction(1, 16);
        assert_eq!(Length::from_in_f64(0.06).round_to(step), step);
        assert_eq!(Length::from_in_f64(-0.06).round_to(step), -step);
        assert_eq!(
            (-Length::inches(1)).floor_to(Length::inches(3)),
            -Length::inches(3)
        );
    }

    #[test]
    fn between_reads_like_a_tape() {
        let pos = Length::ft_in(7, 3, 5, 8);
        let b = pos.between(Length::inches(3));
        assert_eq!(b.line, Length::ft_in(7, 3, 0, 1));
        assert_eq!(b.past, Length::inch_fraction(5, 8));
        assert_eq!(b.short, Length::inch_fraction(19, 8));
        assert_eq!(b.next, Length::ft_in(7, 6, 0, 1));
        // Negative side of the zero works the same way.
        let b = (-Length::inch_fraction(1, 2)).between(Length::inches(3));
        assert_eq!(b.line, -Length::inches(3));
        assert_eq!(b.past, Length::inch_fraction(5, 2));
    }

    #[test]
    fn serde_and_cbor_are_one_integer() {
        let l = Length::inches(2);
        assert_eq!(serde_json::to_string(&l).unwrap(), "32512");
        let bytes = minicbor::to_vec(l).unwrap();
        let back: Length = minicbor::decode(&bytes).unwrap();
        assert_eq!(back, l);
    }
}
