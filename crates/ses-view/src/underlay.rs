//! An underlay (ADR 0096): lines the host lays under the scene, faint and
//! never picked (a drawing set's plan on the level it was read for).

use glam::DVec3;

use crate::controls::Controls;
use crate::lvec::LVec3;
use crate::make::Seg;

/// Faint, so the drawn things read over it.
pub const UNDERLAY: [f32; 4] = [0.62, 0.68, 0.78, 0.45];

impl Controls {
    /// Lines `[ax, ay, az, bx, by, bz]`, inches in the scene's frame. An
    /// empty list takes the underlay away.
    pub fn set_underlay(&mut self, lines_in: &[[f64; 6]]) {
        let q = ses_units::length::Q_PER_IN as f64;
        let at = |x: f64, y: f64, z: f64| LVec3::from_q(DVec3::new(x, y, z) * q);
        self.underlay = lines_in
            .iter()
            .filter(|l| l.iter().all(|v| v.is_finite()))
            .map(|l| Seg {
                a: at(l[0], l[1], l[2]),
                b: at(l[3], l[4], l[5]),
                color: UNDERLAY,
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_in_inches_become_faint_segments() {
        let mut c = Controls::new((800.0, 600.0), ses_units::System::Imperial);
        c.set_underlay(&[
            [0.0, 0.0, 0.0, 12.0, 0.0, 0.0],
            [f64::NAN, 0.0, 0.0, 1.0, 1.0, 1.0],
        ]);
        assert_eq!(c.underlay.len(), 1);
        assert_eq!(c.underlay[0].b.x, ses_units::Length::feet(1));
        c.set_underlay(&[]);
        assert!(c.underlay.is_empty());
    }
}
