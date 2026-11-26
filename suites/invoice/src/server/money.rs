//! Money rules. Everything stored is whole cents; everything computed goes
//! through `Decimal`, never a float.

use rust_decimal::RoundingStrategy;
use rust_decimal::prelude::*;
use ses_ports::{SesError, SesResult};

/// Largest single amount accepted (a typo guard, not a business limit).
pub const MAX_CENTS: i64 = 100_000_000_00; // $100,000,000.00

/// Dollars to whole cents; refuses fractions of a cent.
pub fn to_cents(amount: Decimal, what: &str) -> SesResult<i64> {
    // Check the size before multiplying: a hostile value must not overflow.
    if amount.abs() > Decimal::new(MAX_CENTS, 2) {
        return Err(SesError::Invalid(format!("{what} is too large.")));
    }
    if amount.scale() > 2 && amount != amount.round_dp(2) {
        return Err(SesError::Invalid(format!(
            "{what} can have at most two decimal places."
        )));
    }
    (amount * Decimal::ONE_HUNDRED)
        .round_dp(0)
        .to_i64()
        .ok_or_else(|| SesError::Invalid(format!("{what} is out of range.")))
}

pub fn from_cents(cents: i64) -> Decimal {
    Decimal::new(cents, 2)
}

/// Amount for `minutes` of work at `rate_cents` per hour, rounded half up to
/// the cent. Computed from exact minutes, never from rounded hours.
pub fn line_cents(minutes: u32, rate_cents: i64) -> i64 {
    let amount = Decimal::from(minutes) * Decimal::new(rate_cents, 2) / Decimal::from(60);
    (amount.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
        * Decimal::ONE_HUNDRED)
        .to_i64()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn cents_round_trip_and_reject_fractions() {
        assert_eq!(to_cents(dec!(125.50), "Rate").unwrap(), 12_550);
        assert_eq!(to_cents(dec!(125), "Rate").unwrap(), 12_500);
        assert_eq!(to_cents(dec!(0.10), "Rate").unwrap(), 10);
        assert_eq!(
            to_cents(dec!(10.500), "Rate").unwrap(),
            1_050,
            "trailing zeros are fine"
        );
        assert!(to_cents(dec!(10.005), "Rate").is_err());
        assert!(to_cents(Decimal::MAX, "Rate").is_err());
        assert!(to_cents(Decimal::MIN, "Rate").is_err());
        assert!(to_cents(dec!(100000001), "Rate").is_err());
        assert_eq!(to_cents(dec!(-5.25), "Rate").unwrap(), -525);
        assert_eq!(from_cents(12_550), dec!(125.50));
    }

    #[test]
    fn line_amounts_use_exact_minutes_and_round_half_up() {
        assert_eq!(line_cents(60, 12_500), 12_500);
        assert_eq!(line_cents(90, 12_500), 18_750);
        assert_eq!(line_cents(20, 10_000), 3_333, "20 min at $100/h is $33.33");
        assert_eq!(
            line_cents(1, 10_000),
            167,
            "1 min at $100/h is $1.666.. -> $1.67"
        );
        assert_eq!(line_cents(30, 5), 3, "$0.025 rounds half up to $0.03");
        assert_eq!(line_cents(0, 10_000), 0);
    }
}
