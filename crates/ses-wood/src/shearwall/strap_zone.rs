//! How far a corner strap runs into the pier: the part of the wall beside
//! the opening that takes the strap's force into its sheathing.
//!
//! Take the part `s` ft wide beside the opening. The wall beyond it carries
//! what it would with no opening, v0 = V / L. The opening's share of the
//! shear, v0 T (T the length of opening this pier answers for, from how the piers share the
//! shear), goes through
//! the part. Statics on it leaves one answer for each `s`:
//!
//!   beside the opening   v1 = v0 (1 + T / s)
//!   above and below it   v2 = v1 − F / s
//!   strap to sheathing   F / s, one row of edge nails
//!
//! With `s` the whole pier these are APA T555's own shears, so this is the
//! Diekmann method on a shorter length, not another one. v1 and v2 already
//! hold the strap's force: it is not added to the pier's shear again.
//!
//! These are [`crate::around_opening`]'s, the statics a diaphragm's openings
//! use too, with p = ho / hb, q = T / s and v0 everywhere.
//!
//! So strap and blocking run on until the worst of the three is down to what
//! the sheathing may carry, or across the whole pier if it never is.

use serde::{Deserialize, Serialize};

use super::methods::{Geometry, Pier, Transfer};
use crate::around_opening;

/// One corner's strap and the part of the pier it hands its force to.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StrapZone {
    pub opening_index: usize,
    pub pier_index: usize,
    /// The pier is left of the opening.
    pub left: bool,
    /// The load that asks most: "wind" or "seismic".
    pub load: String,
    pub force_lb: f64,
    /// V / L, plf.
    pub base_plf: f64,
    /// What the sheathing may carry, plf.
    pub allow_plf: f64,
    /// The length of opening this pier answers for, ft. Below zero where the
    /// pier takes less than its own width's shear: the strap then works the
    /// other way.
    pub share_ft: f64,
    /// The opening's height, and the sheathing above and below it, ft.
    pub height_ft: f64,
    pub band_ft: f64,
    /// Length asked for by: the sheathing beside the opening, the sheathing
    /// above and below it, the nails into it, the part's own shape, and the
    /// strap's nails, ft.
    pub need_beside_ft: f64,
    pub need_corner_ft: f64,
    pub need_nails_ft: f64,
    pub need_shape_ft: f64,
    pub need_strap_ft: f64,
    /// The longest of them.
    pub need_ft: f64,
    pub governs: String,
    /// The length at which statics alone brings the shear down to
    /// `allow_plf`, ft: the longest of the first three.
    pub down_ft: f64,
    /// The strap's length past the corner, in.
    pub reach_in: f64,
    /// The flat blocking behind it: the same length, in.
    pub block_in: f64,
    /// Straps from both sides meet, so one runs across the pier.
    pub across: bool,
    /// Shears with the strap as long as it is, plf.
    pub beside_plf: f64,
    pub corner_plf: f64,
    pub nails_plf: f64,
    /// What the sheathing takes over the strap's length: this corner's force
    /// and share of the opening, or both corners' where one strap runs across
    /// (below zero where the other corner's works against this one and is more).
    pub taken_lb: f64,
    pub taken_ft: f64,
    /// The least sheathing that would do with strap and blocking across the
    /// whole pier, plf.
    pub full_plf: f64,
    /// Pull or push in the stud at the strap's end, lb.
    pub stud_lb: f64,
    /// The pier's width, ft.
    pub pier_ft: f64,
    pub ratio: f64,
}

/// What one load gives: its name, the shears under it, V / L, and what each
/// pier's sheathing may carry.
pub struct Load<'a> {
    pub name: &'static str,
    pub transfer: &'a Transfer,
    pub base_plf: f64,
    pub allow: Vec<f64>,
}

/// Up to whole inches, forgiving the last digits.
fn inches(ft: f64) -> f64 {
    (ft * 12.0 - 1e-6).ceil()
}

impl StrapZone {
    fn new(geom: &Geometry, piers: &[Pier], load: &Load, k: usize, left: bool, slim: Option<f64>) -> Self {
        let strap = &load.transfer.straps[k];
        let o = &geom.openings[strap.opening_index];
        let pier = if left { k } else { k + 1 };
        let (force, v0, allow) = (if left { strap.left_lb } else { strap.right_lb }, load.base_plf, load.allow[pier]);
        let share = if strap.force_lb > 0.0 { force / strap.force_lb * o.width_ft } else { 0.0 };
        let (tall, band) = (o.height_ft, geom.height_ft - o.height_ft);
        let over = |top: f64, bottom: f64| if top <= 0.0 { 0.0 } else if bottom > 0.0 { top / bottom } else { f64::INFINITY };
        Self {
            opening_index: strap.opening_index,
            pier_index: pier,
            left,
            load: load.name.into(),
            force_lb: force.abs(),
            base_plf: v0,
            allow_plf: allow,
            share_ft: share,
            height_ft: tall,
            band_ft: band,
            // Whichever of the two the strap's force adds to v0 is up against
            // va − v0; the other turns past zero first and has va + v0.
            need_beside_ft: over(v0 * share.abs(), if share > 0.0 { allow - v0 } else { allow + v0 }),
            need_corner_ft: over(v0 * share.abs() * tall / band, if share > 0.0 { allow + v0 } else { allow - v0 }),
            need_nails_ft: over(force.abs(), allow),
            need_shape_ft: slim.map_or(0.0, |r| tall / r),
            taken_lb: force.abs(),
            taken_ft: share,
            pier_ft: piers[pier].width_ft,
            ..Self::default()
        }
    }

    fn settle(&mut self) {
        let list = [
            (self.need_beside_ft, "sheathing beside the opening"),
            (self.need_corner_ft, "sheathing above and below"),
            (self.need_nails_ft, "nails into the sheathing"),
            (self.need_shape_ft, "shape of the sub-region"),
            (self.need_strap_ft, "strap's own nails"),
        ];
        let (need, by) = list.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
        (self.need_ft, self.governs) = (need, by.into());
        self.down_ft = self.need_beside_ft.max(self.need_corner_ft).max(self.need_nails_ft);
    }

    /// The shears beside the opening, above and below it, and along the
    /// nails, were strap and blocking to stop `s` ft past the corner, plf.
    pub fn shears(&self, s: f64) -> [f64; 3] {
        let v0 = self.base_plf;
        let (p, q) = (self.height_ft / self.band_ft, self.taken_ft / s);
        [around_opening::beside(v0, q), around_opening::corner(v0, v0, p, q), self.taken_lb.abs() / s]
    }

    /// The worst of them: what the sheathing must carry, plf.
    pub fn plf_at(&self, s: f64) -> f64 {
        self.shears(s).into_iter().fold(0.0, |m, v| m.max(v.abs()))
    }

    /// The force still in the strap `x` ft past the corner, lb. A strap across
    /// the pier ends with the next opening's force, the other way.
    pub fn left_in_strap(&self, x: f64) -> f64 {
        let s = self.reach_in / 12.0;
        if s <= 0.0 {
            return self.force_lb;
        }
        // What is taken over the strap's length falls to nothing; the rest,
        // the next opening's, is there from end to end.
        self.force_lb - self.taken_lb + around_opening::left_in_strap(self.taken_lb, s, x)
    }

    /// Whether the sheathing holds what comes in over the strap's length.
    pub fn is_down(&self) -> bool {
        self.reach_in > 0.0 && self.plf_at(self.reach_in / 12.0) <= self.allow_plf * (1.0 + 1e-9)
    }

    /// The shears with `s` ft of strap past the corner.
    fn at(&mut self, geom: &Geometry, s: f64) {
        let o = &geom.openings[self.opening_index];
        [self.beside_plf, self.corner_plf, self.nails_plf] = self.shears(s);
        let deeper = o.sill_ft.max(geom.height_ft - o.head_ft(geom.height_ft));
        self.stud_lb = (self.base_plf - self.corner_plf) * deeper;
    }
}

/// Every corner's sub-region, the worse load at each, with only what the
/// wall itself asks: the strap is not picked yet.
pub fn needs(geom: &Geometry, piers: &[Pier], loads: &[Load], slim: Option<f64>) -> Vec<StrapZone> {
    let mut out: Vec<StrapZone> = Vec::new();
    let count = loads.first().map_or(0, |l| l.transfer.straps.len());
    for k in 0..count {
        for left in [true, false] {
            let worst = loads
                .iter()
                .map(|l| {
                    let mut z = StrapZone::new(geom, piers, l, k, left, slim);
                    z.settle();
                    z
                })
                // The wall's own needs tell the loads apart; the shape does not.
                .max_by(|a, b| a.down_ft.total_cmp(&b.down_ft));
            out.extend(worst);
        }
    }
    out
}

/// The strap's length at every corner. `ends_in` is what its own nails take
/// each side of the corner; `most_in` the longest it can reach (a strap of
/// fixed length), and `typed_in` the engineer's own.
pub fn fit(zones: &mut [StrapZone], geom: &Geometry, ends_in: f64, most_in: Option<f64>, typed_in: Option<f64>) {
    for z in zones.iter_mut() {
        z.need_strap_ft = ends_in / 12.0;
        z.settle();
    }
    let sums: Vec<f64> = zones.iter().map(|z| zones.iter().filter(|x| x.pier_index == z.pier_index).map(|x| x.need_ft).sum()).collect();
    let both: Vec<f64> = zones.iter().map(|z| zones.iter().filter(|x| x.pier_index == z.pier_index).map(|x| x.force_lb * x.share_ft.signum()).sum()).collect();
    let tee: Vec<f64> = zones.iter().map(|z| zones.iter().filter(|x| x.pier_index == z.pier_index).map(|x| x.share_ft).sum()).collect();
    let paired: Vec<bool> = zones.iter().map(|z| zones.iter().filter(|x| x.pier_index == z.pier_index).count() > 1).collect();
    for (k, z) in zones.iter_mut().enumerate() {
        let b = z.pier_ft;
        let has = typed_in.into_iter().chain(most_in).fold(f64::INFINITY, f64::min);
        if paired[k] && sums[k] > b + 1e-9 {
            // The two parts would lie over each other. One strap across the
            // pier hands both forces to all of it.
            z.across = true;
            z.reach_in = if has.is_finite() { has.min(b * 12.0) } else { b * 12.0 };
            (z.taken_lb, z.taken_ft) = (both[k] * z.share_ft.signum(), tee[k]);
            [z.beside_plf, z.corner_plf, z.nails_plf] = z.shears(b);
            z.stud_lb = 0.0;
            let most = z.plf_at(b);
            let sheathing = if z.allow_plf > 0.0 { most / z.allow_plf } else { f64::INFINITY };
            let length = b * 12.0 / z.reach_in.max(1e-9);
            z.need_ft = b;
            z.governs = "both straps share the pier".into();
            z.ratio = sheathing.max(if length > 1.0 + 1e-6 { length } else { 0.0 }).max(z.need_shape_ft / b).max(z.need_strap_ft / b);
        } else {
            let reach = if has.is_finite() { has } else { inches(z.need_ft).min((b * 12.0).max(1.0)) };
            z.reach_in = reach.min(b * 12.0);
            z.at(geom, z.reach_in / 12.0);
            // The room is the pier; a typed or fixed length is less of it.
            let room = if has.is_finite() { z.reach_in / 12.0 } else { b };
            z.ratio = z.need_ft / room;
        }
        z.block_in = z.reach_in;
        z.full_plf = z.plf_at(b);
    }
}

#[cfg(test)]
mod tests {
    use super::super::methods::{Opening, force_transfer, force_transfer_by};
    use super::*;

    fn wall(length_ft: f64, height_ft: f64, openings: &[(f64, f64, f64, f64)]) -> Geometry {
        let openings = openings.iter().map(|o| Opening { x_ft: o.0, width_ft: o.1, sill_ft: o.2, height_ft: o.3 }).collect();
        Geometry { length_ft, height_ft, openings }
    }

    fn zones(g: &Geometry, v: f64, allow: f64) -> Vec<StrapZone> {
        let (piers, t) = (g.piers().unwrap(), force_transfer(g, v).unwrap());
        let load = Load { name: "wind", transfer: &t, base_plf: v / g.length_ft, allow: vec![allow; piers.len()] };
        needs(g, &piers, &[load], None)
    }

    /// 16 x 10 ft wall, a 4 x 4 ft window 4 ft from its left end, 2,700 lb:
    /// v0 = 168.75, T = 1.333 and 2.667 ft, F = 375 and 750 lb.
    fn window() -> Geometry {
        wall(16.0, 10.0, &[(4.0, 4.0, 3.0, 4.0)])
    }

    #[test]
    fn by_hand() {
        let mut z = zones(&window(), 2700.0, 300.0);
        fit(&mut z, &window(), 6.0, None, None);
        let r = &z[1];
        assert!((r.force_lb - 750.0).abs() < 1e-6 && (r.share_ft - 8.0 / 3.0).abs() < 1e-9);
        // 168.75 x 2.667 / (300 − 168.75) = 3.43 ft; 750 / 300 = 2.5 ft.
        assert!((r.need_beside_ft - 450.0 / 131.25).abs() < 1e-9 && (r.need_nails_ft - 2.5).abs() < 1e-9);
        assert!((r.need_corner_ft - 300.0 / 468.75).abs() < 1e-9);
        assert_eq!((r.reach_in, r.governs.as_str()), (42.0, "sheathing beside the opening"));
        assert!((r.beside_plf - (168.75 + 450.0 / 3.5)).abs() < 1e-9 && r.beside_plf <= 300.0);
        assert!((r.ratio - 450.0 / 131.25 / 8.0).abs() < 1e-9);
    }

    /// With the strap across the whole pier the shears are T555's own.
    #[test]
    fn the_whole_pier_gives_the_published_shears() {
        // APA T555 (2022): 3,750 lb on 19.5 x 8 ft, windows 6 and 2 ft wide
        // and 2.67 ft tall. V1 = 337, V3 = 244; corners 120 and 167 plf.
        let g = wall(19.5, 8.0, &[(4.0, 6.0, 4.0, 8.0 / 3.0), (14.0, 2.0, 4.0, 8.0 / 3.0)]);
        let t = force_transfer(&g, 3750.0).unwrap();
        let z = zones(&g, 3750.0, 380.0);
        for (at, pier, printed) in [(0, 0, (337.0, 120.0)), (3, 2, (244.0, 167.0))] {
            let mut one = z[at].clone();
            one.at(&g, one.pier_ft);
            assert!((one.beside_plf - t.pier_plf[pier]).abs() < 1e-9 && (one.corner_plf - t.corner_plf[pier]).abs() < 1e-9);
            assert!((one.beside_plf - printed.0).abs() < 1.0 && (one.corner_plf - printed.1).abs() < 1.0, "{one:?}");
        }
    }

    /// Statics on the part, at any length: every cut down it carries V h / L,
    /// and the strap's force is what the shears each side of it differ by.
    #[test]
    fn every_cut_balances() {
        let g = window();
        // By width, and with the narrow pier taking less than its own width's.
        let odd = force_transfer_by(&g, 2700.0, &[0.2, 0.8]).unwrap();
        let odd = needs(&g, &g.piers().unwrap(), &[Load { name: "wind", transfer: &odd, base_plf: 168.75, allow: vec![300.0; 2] }], None);
        assert!(odd[0].share_ft < 0.0 && odd[1].share_ft > 4.0);
        for z in &odd {
            assert!((z.plf_at(z.down_ft) - 300.0).abs() < 1e-9, "{z:?}");
        }
        for (s, z) in [1.0, 2.5, 6.0].into_iter().flat_map(|s| [(s, zones(&g, 2700.0, 300.0)), (s, odd.clone())]) {
            for mut z in z {
                z.at(&g, s);
                assert!((z.beside_plf * z.height_ft + z.corner_plf * z.band_ft - 2700.0 * 10.0 / 16.0).abs() < 1e-6);
                assert!(((z.beside_plf - z.corner_plf) * s - z.force_lb * z.share_ft.signum()).abs() < 1e-6);
                assert!(((z.beside_plf - z.corner_plf).abs() - z.nails_plf).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn a_pier_too_short_fails_and_two_straps_that_meet_run_across() {
        // The end pier: past 2700 lb its sheathing runs out at its full width.
        let mut z = zones(&window(), 3700.0, 300.0);
        fit(&mut z, &window(), 6.0, None, None);
        assert!(z[0].ratio > 1.0 && z[1].ratio > 1.0, "{z:?}");
        // A 3 ft pier between two windows.
        let g = wall(19.0, 9.0, &[(4.0, 4.0, 3.0, 4.0), (11.0, 4.0, 3.0, 4.0)]);
        let mut z = zones(&g, 4000.0, 380.0);
        fit(&mut z, &g, 6.0, None, None);
        assert!(z[1].across && z[2].across && !z[0].across && z[1].reach_in == 36.0);
        let t = force_transfer(&g, 4000.0).unwrap();
        assert!((z[1].beside_plf - t.pier_plf[1]).abs() < 1e-9 && (z[1].corner_plf - t.corner_plf[1]).abs() < 1e-9);
    }

    /// The rule the length comes from: one inch less and the sheathing is
    /// over, and the strap's force is all handed over at its end.
    #[test]
    fn strap_and_blocking_run_until_the_shear_is_down() {
        let mut z = zones(&window(), 2700.0, 300.0);
        fit(&mut z, &window(), 6.0, None, None);
        for z in &z {
            let s = z.reach_in / 12.0;
            assert!((z.plf_at(z.down_ft) - 300.0).abs() < 1e-9 && z.is_down() && z.plf_at(s - 1.0 / 12.0) > 300.0);
            assert_eq!(z.block_in, z.reach_in);
            assert!((z.left_in_strap(0.0) - z.force_lb).abs() < 1e-9 && z.left_in_strap(s).abs() < 1e-9);
            assert!((z.left_in_strap(s / 2.0) - z.force_lb / 2.0).abs() < 1e-9);
        }
        // Never down before the far edge: strap and blocking take the whole
        // pier, and the sheathing that would do is what is left there.
        let mut z = zones(&window(), 3700.0, 300.0);
        fit(&mut z, &window(), 6.0, None, None);
        assert!(!z[0].is_down() && z[0].reach_in == z[0].pier_ft * 12.0 && z[0].full_plf > 300.0);
        let mut again = zones(&window(), 3700.0, z[0].full_plf);
        fit(&mut again, &window(), 6.0, None, None);
        assert!((again[0].ratio - 1.0).abs() < 1e-9 && again[0].is_down());
        // The shape limit only when it is asked for.
        assert!(z.iter().all(|z| z.need_shape_ft == 0.0));
    }

    #[test]
    fn a_strap_shorter_than_the_part_fails_by_how_much() {
        let mut z = zones(&window(), 2700.0, 300.0);
        fit(&mut z, &window(), 12.0, Some(18.0), None);
        assert!((z[1].ratio - 450.0 / 131.25 / 1.5).abs() < 1e-9 && z[1].reach_in == 18.0);
    }
}
