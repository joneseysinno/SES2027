//! How far a wall's top moves under a shear, whichever way it carries it:
//! as springs, so that walls of any kind, height and length can share a
//! line's shear by equal movement (SDPWS 4.3.5.5.1).
//!
//! - Segmented: every pier is a wall of its own, on Eq. 4.3-1.
//! - Perforated: one wall ΣLi long under vmax = V / (Co ΣLi) (SDPWS 4.3.4).
//! - Force transfer: the mean of every pier's movement with the load each way
//!   (APA T555). A pier turns about its far end. Where that end stands on the
//!   sheathing below an opening the pier is only as tall as from that sill to
//!   the top of the wall; at a door or the wall's end it is the full height.
//! - Portal frame: APA TT-100's table load over its table deflection.

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

use super::anchors::Holdown;
use super::evaluate::{Tip, co_of};
use super::methods::{Geometry, Pier, force_transfer};
use super::own::{Factors, Post};
use super::share::{Mover, Spring};
use super::{DesignMethod, WoodShearwallInput, applied_story, combined, portal};
use crate::lumber::values;
use crate::section::SawnSection;

/// One line of a wall's deflection: a pier, or a perforated wall whole.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Moved {
    pub what: String,
    /// "wind" at ASD, or "seismic" at strength.
    pub load: String,
    pub v_plf: f64,
    pub height_ft: f64,
    pub width_ft: f64,
    /// The hold-down's stretch, in.
    pub slip_in: f64,
    pub moves_in: f64,
}

/// One thing that moves by itself: its springs under wind and under seismic,
/// both taking ASD shear, and the wall each spring stands for.
pub(super) struct Unit {
    pub by: [Mover; 2],
    shapes: Vec<Shape>,
    /// Strength over ASD, for the seismic movement.
    up: f64,
}

#[derive(Clone)]
struct Shape {
    what: String,
    height: f64,
    width: f64,
}

impl Unit {
    /// Every line of the deflection under `asd` shear.
    pub fn moved(&self, asd: [f64; 2]) -> Vec<Moved> {
        let mut out = Vec::new();
        for (k, load) in ["wind", "seismic"].into_iter().enumerate() {
            for (s, (_, part, spring)) in self.shapes.iter().zip(&self.by[k].0) {
                let v = asd[k] * part;
                out.push(Moved {
                    what: s.what.clone(),
                    load: load.into(),
                    v_plf: v / s.width * if k == 1 { self.up } else { 1.0 },
                    height_ft: s.height,
                    width_ft: s.width,
                    slip_in: if v > 0.0 { (spring.turn * spring.pull(v) + spring.fixed) * s.width / s.height } else { 0.0 },
                    moves_in: spring.moves(v),
                });
            }
        }
        out
    }
}

/// The units of a wall with this hold-down at its ends: its piers where they
/// stand alone, or the wall whole. `input` is the live one.
pub(super) fn units(input: &WoodShearwallInput, device: Option<&Holdown>) -> Result<Vec<Unit>, CalcError> {
    let geom = Geometry { length_ft: input.length_ft, height_ft: input.height_ft, openings: input.openings.clone() };
    let piers = geom.piers()?;
    let g = input.g_override.unwrap_or(values(input.framing_species, input.framing_grade).g);
    let f = Factors::of(&input.own, g, input.sds.unwrap_or(0.0));
    let up = if f.f_e > 0.0 { 1.0 / f.f_e } else { 1.0 };
    let h = input.height_ft;
    let (face, _, _) = combined(input)?;
    let post = SawnSection::from_nominal(input.end_post_nominal);
    let plies = input.end_post_plies.max(1) as f64;
    let ea = Post::of(input).e * (post.area * plies - input.end_post_hole_area_in2).max(0.1);
    let dead = applied_story(input).2;
    let down = [f.f_d * dead - f.f_w * input.uplift_plf, f.f_de * dead];
    let allow = [device.map(|d| d.allow_wind_lb), device.map(|d| d.allow_seismic_lb)];

    // Eq. 4.3-1 for a pier `b` wide and `h` tall, held down by `held` lb·ft
    // on `arm`.
    let spring = |k: usize, h: f64, b: f64, held: f64, arm: f64| {
        let give = 8.0 * h.powi(3) / (ea * b * b) + if face.ga > 0.0 { h / (1000.0 * face.ga * b) } else { 0.0 };
        let turn = match (input.delta_a_in, device, allow[k]) {
            (None, Some(d), Some(a)) if a > 0.0 => h / b * d.stretch_in / a,
            _ => 0.0,
        };
        let k = if k == 1 { up } else { 1.0 };
        Spring { give: give * k, turn: turn * k, fixed: input.delta_a_in.map_or(0.0, |d| h * d / b), height: h, held, arm }
    };
    let shape = |p: &Pier, height: f64| Shape { what: format!("Pier {}", p.index + 1), height, width: p.width_ft };

    Ok(match input.method {
        DesignMethod::Segmented => {
            let rod_in = device.map_or(post.b * plies / 2.0, |d| d.from_end_in);
            let one = |p: &Pier| -> Result<Unit, CalcError> {
                let b = p.width_ft;
                let tip = Tip::new(b, h, post.b * plies, rod_in, input.own.end_off)?;
                let by = [0, 1].map(|k| Mover::one(spring(k, h, b, down[k] * b * (b / 2.0 - tip.to_post), tip.arm)));
                Ok(Unit { by, shapes: vec![shape(p, h)], up })
            };
            piers.iter().map(one).collect::<Result<_, _>>()?
        }
        DesignMethod::Perforated => {
            let c = co_of(input, &geom, &piers, &face)?;
            let sum: f64 = piers.iter().map(|p| p.width_ft).sum();
            // The hold-down is at the wall's ends; the narrower end pier has
            // the less dead load on it.
            let edge = [piers.first(), piers.last()].into_iter().flatten().map(|p| p.width_ft).fold(f64::INFINITY, f64::min);
            let part = sum / (c.co * c.sum_ft);
            let by = [0, 1].map(|k| Mover(vec![(1.0, part, spring(k, h, sum, down[k] * edge / 2.0 * sum, sum))]));
            vec![Unit { by, shapes: vec![Shape { what: "Wall".into(), height: h, width: sum }], up }]
        }
        DesignMethod::ForceTransfer => {
            // One pound at the top.
            let t = force_transfer(&geom, 1.0)?;
            let mut openings: Vec<_> = geom.openings.iter().collect();
            openings.sort_by(|a, b| a.x_ft.total_cmp(&b.x_ft));
            let last = piers.len() - 1;
            let mut shapes = Vec::new();
            for (k, p) in piers.iter().enumerate() {
                for (way, sill) in [("load to the right", (k < last).then(|| openings[k].sill_ft)), ("load to the left", (k > 0).then(|| openings[k - 1].sill_ft))] {
                    let mut s = shape(p, h - sill.unwrap_or(0.0));
                    s.what = format!("{}, {way}", s.what);
                    shapes.push((k, s));
                }
            }
            let mean = 1.0 / shapes.len() as f64;
            let by = [0, 1].map(|n| {
                Mover(shapes.iter().map(|(k, s)| (mean, t.pier_plf[*k] * s.width, spring(n, s.height, s.width, down[n] * s.width * s.width / 2.0, s.width))).collect())
            });
            vec![Unit { by, shapes: shapes.into_iter().map(|(_, s)| s).collect(), up }]
        }
        DesignMethod::PortalFrame => {
            let k: f64 = portal::stiffness(input, &piers, f.species).iter().sum();
            if k <= 0.0 {
                return Err(CalcError::Invalid("A portal frame outside APA TT-100's table has no stiffness to share by.".into()));
            }
            let rigid = |up: f64| Mover::one(Spring { give: up / k, turn: 0.0, fixed: 0.0, height: 0.0, held: 0.0, arm: 1.0 });
            vec![Unit { by: [rigid(1.0), rigid(up)], shapes: Vec::new(), up }]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::Opening;
    use super::*;

    /// The wall of APA's worked example: 20 x 10 ft, piers of 2, 4.5 and
    /// 3.5 ft, sills at 3 ft. A pier at the wall's end is 10 ft tall with the
    /// load towards that end and 7 ft with it the other way; the middle one is
    /// 7 ft both ways.
    #[test]
    fn a_force_transfer_pier_is_as_tall_as_what_its_far_end_stands_on() {
        let o = |x_ft, width_ft| Opening { x_ft, width_ft, sill_ft: 3.0, height_ft: 5.0 };
        let i = WoodShearwallInput { length_ft: 20.0, openings: vec![o(2.0, 4.0), o(10.5, 6.0)], delta_a_in: Some(0.0), dead_plf: 0.0, ..WoodShearwallInput::force_transfer_example() };
        let u = units(&i, None).unwrap();
        assert_eq!(u.len(), 1);
        let m = u[0].moved([4000.0, 0.0]);
        let of: Vec<(f64, f64)> = m.iter().take(6).map(|m| (m.v_plf.round(), m.height_ft)).collect();
        // The example prints 323, 473 and 350 plf.
        assert_eq!(of, [(323.0, 7.0), (323.0, 10.0), (473.0, 7.0), (473.0, 7.0), (350.0, 10.0), (350.0, 7.0)]);
        let mean = m.iter().take(6).map(|m| m.moves_in).sum::<f64>() / 6.0;
        assert!((u[0].by[0].moves(4000.0) - mean).abs() < 1e-12);
        // With doors for windows every pier is the wall's height both ways.
        let mut doors = i.clone();
        doors.openings.iter_mut().for_each(|o| (o.sill_ft, o.height_ft) = (0.0, 8.0));
        assert!(units(&doors, None).unwrap()[0].moved([1.0, 0.0]).iter().all(|m| m.height_ft == 10.0));
    }
}
