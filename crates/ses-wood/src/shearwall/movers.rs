//! How far a wall's top moves under a shear, whichever way it carries it:
//! as springs, so that walls of any kind, height and length can share a
//! line's shear by equal movement (SDPWS 4.3.5.5.1).
//!
//! - Segmented: every pier is a wall of its own, on Eq. 4.3-1.
//! - Perforated: one wall ΣLi long under vmax = V / (Co ΣLi) (SDPWS 4.3.4).
//! - Force transfer: every pier moves alike, each by the mean of its movement
//!   with the load each way (APA T555 has the mean of them all). A pier turns about its far end. Where that end stands on the
//!   sheathing below an opening the pier is only as tall as from that sill to
//!   the top of the wall; at a door or the wall's end it is the full height.
//! - Portal frame: APA TT-100's table load over its table deflection.

use serde::{Deserialize, Serialize};
use ses_check::CalcError;

use super::anchors::Holdown;
use super::evaluate::{Tip, co_of};
use super::methods::{Geometry, Pier};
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

/// The units of a wall with this hold-down at its ends: its piers, or the
/// wall whole where the code gives it one deflection. `input` is the live one.
pub(super) fn units(input: &WoodShearwallInput, device: Option<&Holdown>) -> Result<Vec<Unit>, CalcError> {
    springs(input, device, false)
}

/// The piers of a wall that share its shear among them, if any do. Those of a
/// perforated wall are taken as piers of a line, for want of a published
/// stiffness of their own: SDPWS gives such a wall as one length.
pub(super) fn piers_of(input: &WoodShearwallInput, device: Option<&Holdown>) -> Result<Vec<Unit>, CalcError> {
    if input.method == DesignMethod::PortalFrame { Ok(Vec::new()) } else { springs(input, device, true) }
}

fn springs(input: &WoodShearwallInput, device: Option<&Holdown>, split: bool) -> Result<Vec<Unit>, CalcError> {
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
            let headers = super::own::header_pulls(input, &f, &piers);
            let one = |(n, p): (usize, &Pier)| -> Result<Unit, CalcError> {
                let b = p.width_ft;
                let tip = Tip::new(b, h, post.b * plies, rod_in, input.own.end_off)?;
                // A header's pull uses up the dead load that keeps the
                // hold-down slack. What it stretches by itself, before any
                // shear, is not a movement the shear shares out.
                let held = |k: usize, to_post: f64, arm: f64| {
                    let own = down[k] * b * (b / 2.0 - to_post);
                    let left = own - super::own::worse_end(headers[n][k]) * arm;
                    if left < own { left.max(own.min(0.0)) } else { left }
                };
                let by = [0, 1].map(|k| Mover::one(spring(k, h, b, held(k, tip.to_post, tip.arm), tip.arm)));
                Ok(Unit { by, shapes: vec![shape(p, h)], up })
            };
            piers.iter().enumerate().map(one).collect::<Result<_, _>>()?
        }
        DesignMethod::Perforated if split => piers
            .iter()
            .map(|p| {
                let b = p.width_ft;
                Unit { by: [0, 1].map(|k| Mover::one(spring(k, h, b, down[k] * b * b / 2.0, b))), shapes: vec![shape(p, h)], up }
            })
            .collect(),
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
            let mut openings: Vec<_> = geom.openings.iter().collect();
            openings.sort_by(|a, b| a.x_ft.total_cmp(&b.x_ft));
            let last = piers.len() - 1;
            let one = |(k, p): (usize, &Pier)| {
                let shapes: Vec<Shape> = [("load to the right", (k < last).then(|| openings[k].sill_ft)), ("load to the left", (k > 0).then(|| openings[k - 1].sill_ft))]
                    .into_iter()
                    .map(|(way, sill)| Shape { what: format!("Pier {}, {way}", p.index + 1), ..shape(p, h - sill.unwrap_or(0.0)) })
                    .collect();
                let by = [0, 1].map(|n| Mover(shapes.iter().map(|s| (0.5, 1.0, spring(n, s.height, s.width, down[n] * s.width * s.width / 2.0, s.width))).collect()));
                Unit { by, shapes, up }
            };
            piers.iter().enumerate().map(one).collect()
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
        assert_eq!(u.len(), 3);
        let tall: Vec<f64> = u.iter().flat_map(|u| u.moved([1.0, 0.0])).filter(|m| m.load == "wind").map(|m| m.height_ft).collect();
        assert_eq!(tall, [7.0, 10.0, 7.0, 7.0, 10.0, 7.0]);
        // The three share the shear and move alike, the wide one the most.
        let (v, by) = super::super::share::share(&u.iter().map(|u| u.by[0].clone()).collect::<Vec<_>>(), 4000.0);
        assert!((v.iter().sum::<f64>() - 4000.0).abs() < 1e-6 && u.iter().zip(&v).all(|(u, v)| (u.by[0].moves(*v) - by).abs() < 1e-9));
        assert!(v[1] / 4.5 > v[2] / 3.5 && v[2] / 3.5 > v[0] / 2.0, "{v:?}");
        // With doors for windows every pier is the wall's height both ways.
        let mut doors = i.clone();
        doors.openings.iter_mut().for_each(|o| (o.sill_ft, o.height_ft) = (0.0, 8.0));
        assert!(units(&doors, None).unwrap().iter().flat_map(|u| u.moved([1.0, 0.0])).all(|m| m.height_ft == 10.0));
    }
}
