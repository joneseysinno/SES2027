//! Dimensions and display units for inputs.
//!
//! Values are stored in the unit the method's [`crate::schema::Kind::Number`]
//! names; a screen may show them in another unit of the same dimension.
//! Conversion goes through SI.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dim {
    Length,
    Force,
    /// Force per length of wall (plf, kN/m).
    LineLoad,
    /// Stress or pressure (psf, psi, ksi, kPa, MPa).
    Pressure,
    /// Weight per volume, or equivalent fluid pressure (pcf, kN/m³).
    UnitWeight,
    Angle,
    /// Plain number: a factor, a coefficient, a count.
    Ratio,
    /// Velocity (mph, m/s): basic wind speed.
    Speed,
}

/// (unit, dimension, factor to SI base: m, kN, kN/m, kPa, kN/m³, deg, 1).
const UNITS: &[(&str, Dim, f64)] = &[
    ("ft", Dim::Length, 0.3048),
    ("in", Dim::Length, 0.0254),
    ("m", Dim::Length, 1.0),
    ("mm", Dim::Length, 0.001),
    ("kips", Dim::Force, 4.448_221_615_260_5),
    ("lb", Dim::Force, 0.004_448_221_615_260_5),
    ("kN", Dim::Force, 1.0),
    ("plf", Dim::LineLoad, 0.014_593_902_937_206_4),
    ("klf", Dim::LineLoad, 14.593_902_937_206_4),
    ("kN/m", Dim::LineLoad, 1.0),
    ("psf", Dim::Pressure, 0.047_880_258_980_335_8),
    ("ksf", Dim::Pressure, 47.880_258_980_335_8),
    ("psi", Dim::Pressure, 6.894_757_293_168_36),
    ("ksi", Dim::Pressure, 6_894.757_293_168_36),
    ("kPa", Dim::Pressure, 1.0),
    ("MPa", Dim::Pressure, 1_000.0),
    ("pcf", Dim::UnitWeight, 0.157_087_463_844_475),
    ("kN/m³", Dim::UnitWeight, 1.0),
    ("deg", Dim::Angle, 1.0),
    ("mph", Dim::Speed, 0.447_04),
    ("m/s", Dim::Speed, 1.0),
    ("", Dim::Ratio, 1.0),
    ("g", Dim::Ratio, 1.0),
];

fn find(unit: &str) -> Option<(Dim, f64)> {
    UNITS
        .iter()
        .find(|(u, ..)| *u == unit)
        .map(|(_, d, f)| (*d, *f))
}

/// The dimension of `unit`, if SES knows the unit.
pub fn dim_of(unit: &str) -> Option<Dim> {
    find(unit).map(|(d, _)| d)
}

/// `value` in `from`, expressed in `to`. `None` if either is unknown or the
/// dimensions differ.
pub fn convert(value: f64, from: &str, to: &str) -> Option<f64> {
    if from == to {
        return Some(value);
    }
    let (d1, f1) = find(from)?;
    let (d2, f2) = find(to)?;
    (d1 == d2).then(|| value * f1 / f2)
}

/// The metric unit a US unit is usually shown as (ft → m, in → mm, psf → kPa,
/// psi → MPa, pcf → kN/m³, plf → kN/m, kips → kN). Unknown units map to
/// themselves.
pub fn metric(unit: &str) -> &str {
    match unit {
        "ft" => "m",
        "in" => "mm",
        "kips" | "lb" => "kN",
        "plf" | "klf" => "kN/m",
        "psf" | "ksf" => "kPa",
        "psi" | "ksi" => "MPa",
        "pcf" => "kN/m³",
        "mph" => "m/s",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_within_a_dimension_only() {
        assert!((convert(1.0, "ft", "in").unwrap() - 12.0).abs() < 1e-12);
        assert!((convert(1000.0, "psi", "MPa").unwrap() - 6.894_757).abs() < 1e-6);
        assert!((convert(120.0, "pcf", "kN/m³").unwrap() - 18.850_5).abs() < 1e-3);
        assert!(convert(1.0, "ft", "psf").is_none());
        assert!(convert(1.0, "furlong", "ft").is_none());
    }

    #[test]
    fn round_trip_is_exact_enough() {
        for (u, ..) in UNITS {
            let m = metric(u);
            let back = convert(convert(3.7, u, m).unwrap(), m, u).unwrap();
            assert!((back - 3.7).abs() < 1e-9, "{u}");
        }
    }
}
