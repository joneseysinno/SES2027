//! The talking grid's tape reading: where the cursor is, and where it sits
//! between the lines, printed only as finely as the zoom honestly allows.

use ses_units::{Format, Length, ladder::level_alpha, length::Between};

use crate::grid::PlanePoint;

/// One axis of a reading.
#[derive(Clone, Debug, PartialEq)]
pub struct AxisReading {
    pub value: Length,
    pub between: Between,
    /// "≈ 7'-3 5/8"".
    pub text: String,
    /// "5/8" past 7'-3", 2 3/8" short of 7'-6"", or "on 7'-3"".
    pub tape: String,
}

/// The chip beside the cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct Readout {
    pub u: AxisReading,
    pub v: AxisReading,
    /// The grid step the tape is read against.
    pub step: Length,
}

impl Readout {
    /// Read `at` against the visible `levels` at a zoom of `per_px`.
    /// `format` is the user's; its precision is coarsened to what the zoom
    /// can honestly show. Cursor values are marked approximate.
    pub fn at(at: PlanePoint, levels: [Length; 3], per_px: Length, format: Format) -> Readout {
        let system = format.system();
        let honest = format.with_precision(system.readout_precision(per_px, format.precision));
        // Read against the finest level that is clearly visible.
        let step = if level_alpha(levels[0], per_px) >= 0.5 {
            levels[0]
        } else {
            levels[1]
        };
        let line_fmt = Format::default_for(system).with_precision(format.precision);
        let axis = |value: Length| {
            let b = value.between(step);
            let tape = if b.past.is_zero() {
                format!("on {}", line_fmt.format(b.line))
            } else {
                format!(
                    "{} past {}, {} short of {}",
                    honest.format(b.past),
                    line_fmt.format(b.line),
                    honest.format(b.short),
                    line_fmt.format(b.next)
                )
            };
            AxisReading {
                value,
                between: b,
                text: honest.approx(value),
                tape,
            }
        };
        Readout {
            u: axis(at.u),
            v: axis(at.v),
            step,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use ses_units::{Precision, Style, System};

    #[test]
    fn reads_like_a_tape_at_an_honest_precision() {
        let at = PlanePoint {
            u: Length::ft_in(7, 3, 5, 8),
            v: Length::ft_in(2, 1, 1, 4),
            rel: DVec3::ZERO,
        };
        let fmt = Format::new(Style::FeetInches, Precision::Fraction(16));
        // 1 px = 1/32": the 3" level is well visible, 1/16" is honest.
        let per_px = Length::inch_fraction(1, 32);
        let levels = [Length::inches(3), Length::inches(6), Length::feet(1)];
        let r = Readout::at(at, levels, per_px, fmt);
        assert_eq!(r.u.text, "\u{2248} 7'-3 5/8\"");
        assert_eq!(r.u.tape, "5/8\" past 7'-3\", 2 3/8\" short of 7'-6\"");
        assert_eq!(r.v.tape, "1 1/4\" past 2'-0\", 1 3/4\" short of 2'-3\"");
        // Zoomed out to 1 px = 1/2": the readout drops to whole inches.
        let r = Readout::at(at, levels, Length::inch_fraction(1, 2), fmt);
        assert_eq!(r.u.text, "\u{2248} 7'-4\"");
        let _ = System::Imperial;
    }
}
