//! Shear around a rectangular opening in a sheathed field, by statics: a
//! stair or skylight in a diaphragm, a window in a force-transfer wall.
//!
//! Take the field with no opening, shear `v`. Cutting the opening out takes
//! `v` off its area. What puts the balance back, for an opening `a` long and
//! `b` wide (`b` along the shear `v` comes from):
//!
//!   beside the opening     v (1 + q)     q = T / s
//!   in line with it        v + p m       p = c a / d
//!   at its corners         v − p q m
//!
//! `m` is the mean of `v` over the opening. `T` is the part of `b` the strip
//! on one side answers for and `s` how deep into that strip the strap across
//! the opening's end runs. `c a` is the part of `a` one end answers for and
//! `d` how far the strap along the opening's edge runs past the corner. The
//! T of both sides add up to `b` and the c of both ends to 1, so every cut
//! through the opening carries what it did before. With c = 1/2 this is the
//! usual frame analysis: no moment in the strips at mid-opening.
//!
//! Each strap's force is the jump in shear along it times its length, so
//! past the corner it falls evenly to nothing at the strap's end.

/// Beside the opening.
pub fn beside(v: f64, q: f64) -> f64 {
    v * (1.0 + q)
}

/// In line with the opening, past its end.
pub fn in_line(v: f64, mean: f64, p: f64) -> f64 {
    v + p * mean
}

/// At the corner, where the two straps cross.
pub fn corner(v: f64, mean: f64, p: f64, q: f64) -> f64 {
    v - p * q * mean
}

/// Force at the corner in the strap across the opening's end, into a strip
/// that answers for `takes` ft of the opening's width. `v` is at that end.
pub fn across(v: f64, mean: f64, p: f64, takes: f64) -> f64 {
    takes * in_line(v, mean, p)
}

/// Force at the corner in the strap along the opening's edge, at an end that
/// answers for `takes` ft of the opening's length.
pub fn along(mean: f64, takes: f64, q: f64) -> f64 {
    mean * takes * (1.0 + q)
}

/// The force left in a strap `at` ft past the corner, either way it pulls.
pub fn left_in_strap(force: f64, reach: f64, at: f64) -> f64 {
    if reach > 0.0 { force * (1.0 - at / reach).max(0.0) } else { 0.0 }
}

/// The p and q, alike, that bring every shear down to `r` times the field's
/// own: beside and in line 1 + p, and p (1 + p) along either strap's nails.
/// Nothing when the field alone uses the sheathing up.
pub fn alike(r: f64) -> Option<f64> {
    (r > 1.0).then(|| (r - 1.0).min(((1.0 + 4.0 * r).sqrt() - 1.0) / 2.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16 x 10 ft wall with a 4 x 4 ft window 4 ft from its left end, at
    /// 2,700 lb: `StrapZone`'s own numbers, right of the window.
    #[test]
    fn a_force_transfer_wall_is_the_case_with_even_shear() {
        let (v0, share, tall, band) = (2700.0 / 16.0, 8.0 / 3.0, 4.0, 6.0);
        let p = tall / band;
        let f = across(v0, v0, p, share);
        assert!((f - 750.0).abs() < 1e-9);
        for s in [3.5, 8.0] {
            let q = share / s;
            assert!((beside(v0, q) - v0 * (1.0 + share / s)).abs() < 1e-9);
            assert!((corner(v0, v0, p, q) - v0 * (1.0 - share * tall / (band * s))).abs() < 1e-9);
            assert!((beside(v0, q) - corner(v0, v0, p, q) - f / s).abs() < 1e-9);
        }
    }

    /// Where stiffness gives a strip less than none of the opening, `takes`
    /// is below zero and the strap pulls the other way: less shear beside
    /// the opening, more at the corners, and every cut still balances.
    #[test]
    fn a_share_below_zero_works_the_other_way() {
        let (v0, tall, band, s) = (150.0, 4.0, 6.0, 5.0);
        for share in [2.0, -0.6] {
            let (p, q) = (tall / band, share / s);
            let (v1, v2, f) = (beside(v0, q), corner(v0, v0, p, q), across(v0, v0, p, share));
            assert_eq!((v1 > v0, v2 < v0, f > 0.0), (share > 0.0, share > 0.0, share > 0.0));
            assert!((v1 * tall + v2 * band - v0 * (tall + band)).abs() < 1e-9);
            assert!(((v1 - v2) * s - f).abs() < 1e-9);
            assert!((left_in_strap(f, s, s / 2.0) - f / 2.0).abs() < 1e-9);
        }
    }

    /// The Canadian Wood Council's worked floor (Design example of designing
    /// for openings in wood diaphragm): 20 m deep, a 3 x 10 m opening with
    /// 6 and 4 m strips beside it, 22.1 kN/m, V = 199, 166 and 133 kN at its
    /// ends and middle, the change spread over 6 m. The example loads the
    /// two edges, so its strips share a little apart from ours; the sums and
    /// means are the same statics.
    #[test]
    fn a_published_floor_opening() {
        let near = |a: f64, b: f64, by: f64| assert!((a / b - 1.0).abs() < by, "{a} against {b}");
        let (m, q, p) = (166.0 / 20.0, 10.0 / 10.0, 1.5 / 6.0);
        // Shear at mid-opening 16.0 and 17.4 kN/m.
        near(beside(m, q), (16.0 + 17.4) / 2.0, 0.01);
        // Added in line with the opening 2.28 and 1.86, at the corners
        // −2.07, −2.59, −1.80 and −1.97 kN/m.
        near(in_line(m, m, p) - m, (2.28 + 1.86) / 2.0, 0.01);
        near(m - corner(m, m, p, q), (2.07 + 2.59 + 1.80 + 1.97) / 4.0, 0.02);
        // Straps along the edges 26.1, 29.2, 22.0 and 23.0 kN.
        near(along(m, 1.5, q), (26.1 + 29.2 + 22.0 + 23.0) / 4.0, 0.01);
        // Framing across the ends 65.5 + 56.8 and 50.6 + 34.4 kN.
        near(across(199.0 / 20.0, m, p, 10.0), 65.5 + 56.8, 0.02);
        near(across(133.0 / 20.0, m, p, 10.0), 50.6 + 34.4, 0.03);
    }

    #[test]
    fn alike_meets_the_limit() {
        for r in [1.2, 2.0, 3.0, 8.0] {
            let p = alike(r).unwrap();
            let most = (1.0 + p).max(p * (1.0 + p));
            assert!((most - r).abs() < 1e-9, "{r}: {p}");
        }
        assert_eq!(alike(1.0), None);
    }

    #[test]
    fn the_force_falls_evenly() {
        for (at, left) in [(0.0, 900.0), (4.0, 300.0), (7.0, 0.0)] {
            assert!((left_in_strap(900.0, 6.0, at) - left).abs() < 1e-9);
        }
    }
}
