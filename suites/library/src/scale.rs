//! Drawing scales as they are written, and lengths read by them.

use ses_units::{Format, Length, Precision, Style};

use crate::markup::{ScaleView, scale_at};

/// Inches of paper to a foot, as written on drawings.
pub const TO_A_FOOT: [(&str, f64); 13] = [
    ("1/16\"", 0.0625), ("3/32\"", 0.09375), ("1/8\"", 0.125), ("3/16\"", 0.1875), ("1/4\"", 0.25), ("3/8\"", 0.375), ("1/2\"", 0.5),
    ("3/4\"", 0.75), ("1\"", 1.0), ("1 1/2\"", 1.5), ("3\"", 3.0), ("6\"", 6.0), ("Full size: 12\"", 12.0),
];
/// Feet to an inch of paper, on site plans.
pub const TO_AN_INCH: [f64; 7] = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 100.0];

pub fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs())
}

/// A scale found from a drawn line, off by no more than the pointer is, is
/// the usual scale next to it.
pub fn usual(found: f64) -> f64 {
    let all = TO_A_FOOT.iter().map(|(_, i)| 1.0 / i).chain(TO_AN_INCH);
    all.min_by(|a, b| (a / found - 1.0).abs().total_cmp(&(b / found - 1.0).abs())).filter(|s| (s / found - 1.0).abs() < 0.01).unwrap_or(found)
}

pub fn label(ft_per_in: f64) -> String {
    if let Some((says, _)) = TO_A_FOOT.iter().find(|(_, i)| same(1.0 / i, ft_per_in)) {
        return format!("{says} = 1'-0\"");
    }
    let ft = format!("{ft_per_in:.3}");
    format!("1\" = {}'", ft.trim_end_matches('0').trim_end_matches('.'))
}

/// The length between a dimension's ends, by the scale at its middle.
pub fn length(views: &[ScaleView], points: &[[f64; 2]]) -> String {
    let [a, b] = points else { return String::new() };
    let Some(ft_per_in) = scale_at(views, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]) else {
        return "No scale here".into();
    };
    // No finer than the pointer can place an end: about 1/100 in of paper.
    let finest = match ft_per_in {
        s if s >= 2.0 => 1,
        s if s >= 0.6 => 4,
        _ => 8,
    };
    let feet = paper_in(a, b) * ft_per_in;
    Format::new(Style::FeetInches, Precision::Fraction(finest)).format(Length::from_ft_f64(feet))
}

pub fn paper_in(a: &[f64; 2], b: &[f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]) / 72.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_read_as_they_are_written() {
        assert_eq!(label(4.0), "1/4\" = 1'-0\"");
        assert_eq!(label(1.0 / 0.09375), "3/32\" = 1'-0\"");
        assert_eq!(label(20.0), "1\" = 20'");
        assert_eq!(label(4.05), "1\" = 4.05'");
        // A line drawn a hair short, and a sheet printed at an odd size.
        assert_eq!((usual(4.02), usual(4.2)), (4.0, 4.2));
    }
}
