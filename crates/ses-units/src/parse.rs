//! Typing lengths in either system, whatever is displayed.
//!
//! Accepted: `3'-4 5/16"`, `3'4-5/16`, `3' 4 5/16"`, `40 5/16`, `40.3125`,
//! `1/2"`, `3.5'`, `3 ft 4 in`, `300mm`, `30 cm`, `1.25 m`, and sums such
//! as `2'-0" + 3/8"` or `10' - 1 1/2"`. A bare number takes the default
//! unit: inches in imperial, millimetres in metric.
//!
//! The dash: right after a foot mark, or between whole inches and a
//! fraction, `-` only separates (`3'-4`, `4-5/16`). To subtract, put spaces
//! round it (`10' - 2"`).

use thiserror::Error;

use crate::ladder::System;
use crate::length::{Length, Q_PER_FT, Q_PER_IN, Q_PER_M, Q_PER_MM, round_div};

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseError {
    #[error("nothing to read")]
    Empty,
    #[error("expected a number at position {0}")]
    ExpectedNumber(usize),
    #[error("a fraction cannot divide by zero")]
    ZeroDenominator,
    #[error("unexpected '{0}' at position {1}")]
    Unexpected(char, usize),
    #[error("that length is too large")]
    Overflow,
}

/// Read a length. `default` decides what a bare number means.
pub fn parse(text: &str, default: System) -> Result<Length, ParseError> {
    let chars: Vec<char> = text
        .chars()
        .filter(|c| !matches!(c, '\u{2009}' | '\u{202f}' | '_'))
        .map(|c| match c {
            '\u{2019}' | '\u{2032}' | '\u{2018}' => '\'',
            '\u{201d}' | '\u{2033}' | '\u{201c}' => '"',
            '\u{2212}' => '-',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    let mut p = Parser {
        s: &chars,
        i: 0,
        default,
    };
    p.ws();
    if p.done() {
        return Err(ParseError::Empty);
    }
    let negative = p.eat('-');
    let mut total = p.quantity()?;
    if negative {
        total = -total;
    }
    loop {
        p.ws();
        if p.done() {
            break;
        }
        let at = p.i;
        let op = p.s[at];
        if op != '+' && op != '-' {
            return Err(ParseError::Unexpected(op, at));
        }
        p.i += 1;
        p.ws();
        let q = p.quantity()?;
        total = if op == '+' {
            total.checked_add(q)
        } else {
            total.checked_sub(q)
        }
        .ok_or(ParseError::Overflow)?;
    }
    Ok(total)
}

/// An exact rational number.
#[derive(Clone, Copy)]
struct Ratio {
    num: i128,
    den: i128,
}

impl Ratio {
    fn add(self, o: Ratio) -> Ratio {
        Ratio {
            num: self.num * o.den + o.num * self.den,
            den: self.den * o.den,
        }
    }
    /// Quanta for this many `unit`s.
    fn quanta(self, unit: i64) -> Result<Length, ParseError> {
        let q = round_div(self.num * unit as i128, self.den);
        i64::try_from(q)
            .map(Length::from_quanta)
            .map_err(|_| ParseError::Overflow)
    }
}

enum Unit {
    Feet,
    Inches,
    Mm,
    Cm,
    M,
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
    default: System,
}

impl Parser<'_> {
    fn done(&self) -> bool {
        self.i >= self.s.len()
    }
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn peek_at(&self, k: usize) -> Option<char> {
        self.s.get(self.i + k).copied()
    }
    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }
    fn digit_at(&self, k: usize) -> bool {
        self.peek_at(k)
            .is_some_and(|c| c.is_ascii_digit() || c == '.')
    }

    /// Digits with an optional decimal point, as an exact ratio.
    fn number(&mut self) -> Result<Ratio, ParseError> {
        let start = self.i;
        let (mut num, mut den, mut seen_point, mut any) = (0i128, 1i128, false, false);
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                num = num
                    .checked_mul(10)
                    .and_then(|n| n.checked_add((c as u8 - b'0') as i128))
                    .ok_or(ParseError::Overflow)?;
                if seen_point {
                    den = den.checked_mul(10).ok_or(ParseError::Overflow)?;
                }
                any = true;
            } else if c == '.' && !seen_point {
                seen_point = true;
            } else {
                break;
            }
            self.i += 1;
        }
        if !any {
            return Err(ParseError::ExpectedNumber(start));
        }
        Ok(Ratio { num, den })
    }

    /// After a number: is a fraction coming (`/`, or ` 5/16`, or `-5/16`)?
    /// Returns how many separator characters precede the numerator.
    fn fraction_ahead(&self) -> Option<usize> {
        let mut k = 0;
        match self.peek() {
            Some('/') => return Some(0),
            Some('-') => k = 1,
            Some(c) if c.is_whitespace() => {
                while self.peek_at(k).is_some_and(char::is_whitespace) {
                    k += 1;
                }
            }
            _ => return None,
        }
        if !self.digit_at(k) {
            return None;
        }
        let mut j = k;
        while self.peek_at(j).is_some_and(|c| c.is_ascii_digit()) {
            j += 1;
        }
        (self.peek_at(j) == Some('/')).then_some(k)
    }

    /// `5`, `5/16`, `4 5/16`, `4-5/16`, `4.25`.
    fn amount(&mut self) -> Result<Ratio, ParseError> {
        let first = self.number()?;
        match self.fraction_ahead() {
            Some(0) if self.peek() == Some('/') => {
                self.i += 1;
                let den = self.number()?;
                frac(first, den)
            }
            Some(sep) => {
                self.i += sep;
                let num = self.number()?;
                if !self.eat('/') {
                    return Err(ParseError::Unexpected(self.peek().unwrap_or(' '), self.i));
                }
                let den = self.number()?;
                Ok(first.add(frac(num, den)?))
            }
            None => Ok(first),
        }
    }

    fn unit(&mut self) -> Option<Unit> {
        let save = self.i;
        self.ws();
        match self.peek() {
            Some('\'') => {
                self.i += 1;
                return Some(Unit::Feet);
            }
            Some('"') => {
                self.i += 1;
                return Some(Unit::Inches);
            }
            _ => {}
        }
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            self.i += 1;
        }
        let word: String = self.s[start..self.i].iter().collect();
        let unit = match word.as_str() {
            "ft" | "feet" | "foot" => Some(Unit::Feet),
            "in" | "inch" | "inches" => Some(Unit::Inches),
            "mm" => Some(Unit::Mm),
            "cm" => Some(Unit::Cm),
            "m" => Some(Unit::M),
            _ => None,
        };
        if unit.is_none() {
            self.i = save;
        }
        unit
    }

    fn quantity(&mut self) -> Result<Length, ParseError> {
        if !self.digit_at(0) {
            return Err(ParseError::ExpectedNumber(self.i));
        }
        let amount = self.amount()?;
        match self.unit() {
            Some(Unit::Feet) => {
                let feet = amount.quanta(Q_PER_FT)?;
                // A dash straight after the foot mark separates; spaces
                // round a dash mean subtraction, left to the caller.
                let save = self.i;
                let dashed = self.eat('-');
                self.ws();
                if self.digit_at(0) {
                    let inches = self.amount()?;
                    if let Some(u) = self.unit()
                        && !matches!(u, Unit::Inches)
                    {
                        return Err(ParseError::Unexpected(self.s[self.i - 1], self.i - 1));
                    }
                    Ok(feet + inches.quanta(Q_PER_IN)?)
                } else {
                    if dashed {
                        self.i = save;
                    }
                    Ok(feet)
                }
            }
            Some(Unit::Inches) => amount.quanta(Q_PER_IN),
            Some(Unit::Mm) => amount.quanta(Q_PER_MM),
            Some(Unit::Cm) => amount.quanta(10 * Q_PER_MM),
            Some(Unit::M) => amount.quanta(Q_PER_M),
            None => match self.default {
                System::Imperial => amount.quanta(Q_PER_IN),
                System::Metric => amount.quanta(Q_PER_MM),
            },
        }
    }
}

fn frac(num: Ratio, den: Ratio) -> Result<Ratio, ParseError> {
    if den.num == 0 {
        return Err(ParseError::ZeroDenominator);
    }
    Ok(Ratio {
        num: num.num * den.den,
        den: num.den * den.num,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{Format, Precision, Style};

    fn imp(s: &str) -> Length {
        parse(s, System::Imperial).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn architectural_forms_all_agree() {
        let want = Length::ft_in(3, 4, 5, 16);
        for s in [
            "3'-4 5/16\"",
            "3'4-5/16",
            "3' 4 5/16\"",
            "3'-4-5/16\"",
            "40 5/16",
            "40.3125",
            "40 5/16 in",
            "3 ft 4 5/16 in",
            "3\u{2019}-4 5/16\u{201d}",
        ] {
            assert_eq!(imp(s), want, "{s}");
        }
    }

    #[test]
    fn fractions_feet_and_signs() {
        assert_eq!(imp("1/2\""), Length::inch_fraction(1, 2));
        assert_eq!(imp("3.5'"), Length::ft_in(3, 6, 0, 1));
        assert_eq!(imp("3'"), Length::feet(3));
        assert_eq!(imp("-4 1/2"), -Length::ft_in(0, 4, 1, 2));
    }

    #[test]
    fn sums_and_differences() {
        assert_eq!(imp("2'-0\" + 3/8\""), Length::ft_in(2, 0, 3, 8));
        assert_eq!(imp("10' - 1 1/2\""), Length::ft_in(9, 10, 1, 2));
        assert_eq!(imp("1' + 300mm"), Length::feet(1) + Length::mm(300));
    }

    #[test]
    fn metric_and_defaults() {
        assert_eq!(parse("1250", System::Metric).unwrap(), Length::mm(1250));
        assert_eq!(
            parse("1\u{2009}250", System::Metric).unwrap(),
            Length::mm(1250)
        );
        assert_eq!(imp("300mm"), Length::mm(300));
        assert_eq!(imp("30 cm"), Length::mm(300));
        assert_eq!(imp("1.25 m"), Length::mm(1250));
        assert_eq!(parse("1 in", System::Metric).unwrap(), Length::inches(1));
    }

    #[test]
    fn errors() {
        assert_eq!(parse("", System::Imperial), Err(ParseError::Empty));
        assert_eq!(
            parse("1/0", System::Imperial),
            Err(ParseError::ZeroDenominator)
        );
        assert!(matches!(
            parse("3' 4 mm", System::Imperial),
            Err(ParseError::Unexpected(..))
        ));
        assert!(matches!(
            parse("abc", System::Imperial),
            Err(ParseError::ExpectedNumber(0))
        ));
    }

    #[test]
    fn printing_then_typing_round_trips() {
        let fi = Format::new(Style::FeetInches, Precision::Fraction(128));
        let mm = Format::new(Style::Millimetres, Precision::Places(1));
        for n in [-5000i64, -1, 0, 1, 7, 127, 1016, 50_000, 1_234_567] {
            let l = Length::inch_fraction(n, 128);
            assert_eq!(imp(&fi.format(l)), l, "{}", fi.format(l));
            let m = Length::from_quanta(n * 64); // whole tenths of a mm
            assert_eq!(
                parse(&mm.format(m), System::Metric).unwrap(),
                m,
                "{}",
                mm.format(m)
            );
        }
    }
}
