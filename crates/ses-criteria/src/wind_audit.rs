//! What the wind sheets give the settled result views (ADR 0148, 0155):
//! the codes in use, the limits their procedures rest on, the loads other
//! sheets take, and a second look at the main numbers by another route.
//!
//! The second looks start from the printed lines and the building's
//! outline, not from the sheet's own sums: velocity pressure from the
//! weight of air, shear by adding up strips of each face, uplift by adding
//! the two sides of the roof, C&C coefficients read as a straight line on
//! the figure's log scale.

use ses_calc::work::{CheckRow, SecondLook, StepTable};

use crate::frame::Frame;
use crate::geometry::{Axis, Block, RoofForm};
use crate::sheet::{SheetLine, SheetPod};
use crate::site::DesignCriteria;
use crate::wind_inputs::{Collects, Place};
use crate::wind_building::{F, WindBuildingSheet, edge_width, least_dimension, setup};
use crate::wind_cc::WindCcSheet;

fn line<'a>(pods: &'a [SheetPod], key: &str) -> Option<&'a SheetLine> {
    pods.iter().flat_map(|p| &p.lines).find(|l| l.key == key)
}

fn value(pods: &[SheetPod], key: &str) -> Option<f64> {
    line(pods, key).and_then(|l| l.value)
}

fn look(what: String, by: &str, sheet: f64, again: f64, unit: &str, within: f64) -> SecondLook {
    SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within }
}

/// The codes a wind sheet is worked to.
pub(crate) fn basis(frame: &Frame, chapters: &str) -> Vec<String> {
    let edition = frame.edition_id(F);
    let ibc = match edition.as_str() {
        "ASCE 7-22" => Some("IBC 2024".to_string()),
        "ASCE 7-16" => Some("IBC 2021".to_string()),
        _ => None,
    };
    ibc.into_iter().chain([format!("{edition} {chapters}"), "Strength-level wind: 1.0W, or 0.6W in ASD".into()]).collect()
}

/// `demand` against `limit`, for the block where it is closest.
fn limit(frame: &Frame, label: &str, sym: &str, cap: &str, unit: &str, loc: &str, rows: impl Iterator<Item = (f64, f64, String)>) -> Option<CheckRow> {
    rows.filter(|r| r.1 > 0.0).max_by(|a, b| (a.0 / a.1).total_cmp(&(b.0 / b.1))).map(|(d, c, at)| CheckRow {
        label: label.into(),
        demand_sym: sym.into(),
        demand: d,
        capacity_sym: cap.into(),
        capacity: c,
        unit: unit.into(),
        ratio: d / c,
        at,
        code: frame.cite(F, loc).map(|c| c.label()).unwrap_or_default(),
    })
}

/// Tallest building the low-rise procedures cover, ft (26.2, Ch. 30 Part 1).
const LOW_RISE_FT: f64 = 60.0;
/// Steepest roof the low-rise C&C figures cover, degrees (Fig. 30.3-2).
const STEEPEST_DEG: f64 = 45.0;

/// The limits of the envelope procedure for the blocks that use it, and the
/// least shear of the directional one, which has no height limit.
pub(crate) fn building_checks(c: &DesignCriteria, s: &WindBuildingSheet, frame: &Frame) -> Vec<CheckRow> {
    let low: Vec<(&Block, f64)> = s.blocks.iter().filter(|w| w.envelope).filter_map(|w| c.building.blocks.iter().find(|b| b.id == w.id && !b.porch).map(|b| (b, w.h))).collect();
    let floor = s.blocks.iter().filter(|w| !w.envelope).filter_map(|w| c.building.blocks.iter().find(|b| b.id == w.id && !b.porch).map(|b| (b, w)));
    let floor = floor.flat_map(|(b, w)| [(w.least[0], w.shear_ns, "north-south"), (w.least[1], w.shear_ew, "east-west")].map(|(least, v, dir)| (least, v, format!("{}, {dir}", b.name))));
    [
        limit(frame, "Directional: least shear of the code", "Vmin", "V", "kips", "27.1.5", floor),
        limit(frame, "Low-rise: mean roof height", "h", "limit", "ft", "26.2", low.iter().map(|(b, h)| (*h, LOW_RISE_FT, b.name.clone()))),
        limit(frame, "Low-rise: height against least width", "h", "Lmin", "ft", "26.2", low.iter().map(|(b, h)| (*h, least_dimension(c, b).0, b.name.clone()))),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The limits of the low-rise C&C figures.
pub(crate) fn cc_checks(c: &DesignCriteria, s: &WindCcSheet, frame: &Frame) -> Vec<CheckRow> {
    let h = c.building.blocks.iter().filter_map(|b| Some((value(&s.pods, &format!("wind_cc/{}/h", b.id))?, LOW_RISE_FT, b.name.clone())));
    let steep = c.building.blocks.iter().filter(|b| b.slope_deg() > 0.0).map(|b| (b.slope_deg(), STEEPEST_DEG, b.name.clone()));
    [limit(frame, "C&C figures: mean roof height", "h", "limit", "ft", "26.2", h), limit(frame, "C&C figures: roof slope", "θ", "limit", "°", "Fig. 30.3-2D", steep)].into_iter().flatten().collect()
}

/// Velocity pressure from the weight of air: ½ρV², with standard air at
/// 0.0765 lb/ft³ (C26.10.1). The code's 0.00256 is that number, rounded.
fn stagnation_psf(v_mph: f64) -> f64 {
    let fps = v_mph * 5280.0 / 3600.0;
    0.5 * (0.0765 / 32.174) * fps * fps
}

fn velocity(c: &DesignCriteria, frame: &Frame, pods: &[SheetPod], sheet: &str) -> Vec<SecondLook> {
    let Ok((cx, _)) = setup(c, frame) else { return vec![] };
    let (ke, kzt, alpha, zg) = (cx.ke, cx.kzt, cx.alpha, cx.zg);
    // 7-16 has the directionality factor inside qz; 7-22 moved it out.
    let kd = if frame.edition_id(F) != "ASCE 7-16" { 1.0 } else if sheet == "wind_cc" { cx.kd_cc } else { cx.kd };
    // The wind profile climbs as z^(2/α) above 15 ft: carried from 33 ft,
    // where the speed is measured, to h.
    let Some(k33) = frame.eval(F, "Kz", &[("z", 33.0), ("zg", zg), ("alpha", alpha)]).ok() else { return vec![] };
    c.building
        .blocks
        .iter()
        .filter_map(|b| {
            let h = value(pods, &format!("{sheet}/{}/h", b.id))?;
            let qh = value(pods, &format!("{sheet}/{}/qh", b.id))?;
            let kh = k33.value * (h.max(15.0) / 33.0).powf(2.0 / alpha);
            Some(look(format!("{}: velocity pressure qh", b.name), "½ρV² of standard air, profile carried from 33 ft", qh, stagnation_psf(c.wind_site.wind_speed_mph) * kh * kzt * ke * kd, "psf", 0.005))
        })
        .collect()
}

/// Area of a closed outline (shoelace).
fn area(p: &[[f64; 2]]) -> f64 {
    let n = p.len();
    ((0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() / 2.0).abs()
}

/// What the wind sees of `b`: the upright outline, and the sloped roof's.
fn seen(b: &Block, wind: Axis) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let w = if wind == Axis::Y { b.length } else { b.width };
    let (e, r) = (b.eave_ft, b.ridge_ft());
    let top = e;
    let across = b.ridge != wind;
    let wall = match (b.roof, across) {
        (RoofForm::Gable, false) => vec![[0.0, 0.0], [w, 0.0], [w, top], [w / 2.0, top + r - e], [0.0, top]],
        (RoofForm::Mono, false) => vec![[0.0, 0.0], [w, 0.0], [w, top + r - e], [0.0, top]],
        (RoofForm::Mono, true) => vec![[0.0, 0.0], [w, 0.0], [w, top + r - e], [0.0, top + r - e]],
        _ => vec![[0.0, 0.0], [w, 0.0], [w, top], [0.0, top]],
    };
    let roof = match (b.roof, across) {
        (RoofForm::Gable, true) => vec![[0.0, e], [w, e], [w, r], [0.0, r]],
        (RoofForm::Hip, true) => {
            let i = b.run_ft().min(w / 2.0);
            vec![[0.0, e], [w, e], [w - i, r], [i, r]]
        }
        (RoofForm::Hip, false) => vec![[0.0, e], [w, e], [w / 2.0, r]],
        _ => vec![],
    };
    (wall, roof)
}

/// The MWFRS numbers again.
pub(crate) fn building_second(c: &DesignCriteria, s: &WindBuildingSheet, frame: &Frame) -> Vec<SecondLook> {
    let mut out = velocity(c, frame, &s.pods, "wind_building");
    let min = |o: &str| frame.eval_at_output(F, "27.1.5", o, &[]).map(|p| p.value);
    let (min_w, min_r) = (min("pminw").unwrap_or(16.0), min("pminr").unwrap_or(8.0));
    for w in &s.blocks {
        let Some(b) = c.building.blocks.iter().find(|b| b.id == w.id && !b.porch) else { continue };
        let k = |f: &str| format!("wind_building/{}/{f}", b.id);
        let a = edge_width(c, frame, least_dimension(c, b).0, w.h);
        let mut worst = 0.0f64;
        for (dir, name, wind, sheet) in [("ns", "north-south", Axis::Y, w.shear_ns), ("ew", "east-west", Axis::X, w.shear_ew)] {
            let p = |z: &str| value(&s.pods, &k(&format!("{dir}/{z}")));
            let p_line = |f: &str| value(&s.pods, &k(f));
            for z in ["rw", "rwn", "rl", "z2", "z3", "z2E", "z3E", "r0", "r1", "r2", "r3"] {
                worst = worst.min(p(z).unwrap_or(0.0));
            }
            let (wall, roof) = seen(b, wind);
            let (wall, roof) = (area(&wall), area(&roof));
            let width = if wind == Axis::Y { b.length } else { b.width };
            let end = (2.0 * a / width).min(1.0);
            // Strip by strip: each face's own pressure on its own area.
            let strips = |ww: &str, lw: &str, area: f64| {
                let one = |z: &str| p(z).zip(p(&format!("{z}E"))).map(|(m, e)| m * area * (1.0 - end) + e * area * end);
                Some(one(ww)? - one(lw)?)
            };
            let sum = if w.envelope {
                if p("z5").is_some() { strips("z5", "z6", wall) } else { strips("z1", "z4", wall).zip(strips("z2", "z3", roof)).map(|(w, r)| w + r.max(0.0)) }
            } else {
                p("ww").zip(p("lw")).map(|(ww, lw)| ww * wall - lw * wall)
            };
            if let Some(sum) = sum {
                let hp = b.parapet_ft.max(0.0);
                let par = p_line(&format!("par_{dir}")).unwrap_or(0.0) * hp * width;
                let slopes = p("rw").zip(p("rl")).map_or(0.0, |(w, l)| ((w - l) * roof).max(0.0));
                let again = (sum + par + slopes).max(min_w * (wall + hp * width) + min_r * roof) / 1000.0;
                out.push(look(format!("{}: shear V, wind {name}", b.name), "each face's pressure on its own strips, added up", sheet, again, "kips", 0.005));
            }
        }
        // The roof from its two sides: suction on top, the room below.
        if let (Some(pi), Some(up)) = (value(&s.pods, &k("pi")), value(&s.pods, &k(if w.envelope { "upE" } else { "up" }))) {
            out.push(look(format!("{}: largest net roof uplift", b.name), "worst printed roof suction plus internal pressure", up, pi - worst, "psf", 0.005));
        }
    }
    out
}

/// The C&C numbers again: each coefficient as a straight line between the
/// two ends of its curve on the figure's log scale.
pub(crate) fn cc_second(c: &DesignCriteria, s: &WindCcSheet, frame: &Frame) -> Vec<SecondLook> {
    let mut out = velocity(c, frame, &s.pods, "wind_cc");
    let kd = value(&s.pods, "wind_cc/kd_cc").unwrap_or(0.85);
    // 7-16 has Kd in qh already.
    let kd = if frame.edition_id(F) == "ASCE 7-16" { 1.0 } else { kd };
    let Ok((site, _)) = setup(c, frame) else { return out };
    let least = frame.eval(F, "pmincc", &[]).map_or(16.0, |m| m.value);
    // Straight on a log scale between the curve's two flat ends.
    let on_log = |(a1, g1): (f64, f64), (a2, g2): (f64, f64), ae: f64| {
        let t = ((ae / a1).ln() / (a2 / a1).ln()).clamp(0.0, 1.0);
        g1 * (1.0 - t) + g2 * t
    };
    for b in c.building.blocks.iter().filter(|b| !b.porch) {
        let k = |f: &str| format!("wind_cc/{}/{f}", b.id);
        let Some(qh) = value(&s.pods, &k("qh")) else { continue };
        let gcpi = site.on_block(c, b).gcpi;
        // The figure's 10% off a wall under a flat roof, where it is taken.
        let cut = if crate::wind_cc::takes_reduction(c, b) { 0.9 } else { 1.0 };
        let press = |g: f64| {
            let p = qh * kd * (g.abs() + gcpi);
            p.max(least).copysign(g)
        };
        for (group, zone, sym, what) in [("wall_framing", "4p", "GCp4p", "studs, inward"), ("wall_framing", "5n", "GCp5n", "studs at corners"), ("wall_cladding", "5n", "GCp5n", "wall sheathing at corners")] {
            let (Some(p), Some(ae)) = (value(&s.pods, &k(&format!("{group}/{zone}"))), value(&s.pods, &k(&format!("{group}/ae")))) else { continue };
            // The wall curves of Fig. 30.3-1 run from 10 to 500 ft².
            let at = |ae: f64| frame.eval(F, sym, &[("Ae", ae)]).ok().map(|x| (ae, x.value));
            if let (Some(lo), Some(hi)) = (at(10.0), at(500.0)) {
                out.push(look(format!("{}: {what}", b.name), "straight line on the figure's log scale", p, press(cut * on_log(lo, hi, ae)), "psf", 0.005));
            }
        }
        for (group, what) in [("roof_framing", "roof framing"), ("roof_cladding", "roof sheathing")] {
            for zone in ["1", "2", "3"] {
                let Some(l) = line(&s.pods, &k(&format!("{group}/{zone}"))) else { continue };
                let (Some(p), Some(ae), Some(loc)) = (l.value, value(&s.pods, &k(&format!("{group}/ae"))), l.cite.as_ref().map(|c| c.loc.clone())) else { continue };
                // Hips between two figures and low slopes have no one curve.
                if b.roof == RoofForm::Hip && b.slope_deg() > 27.0 {
                    continue;
                }
                let Some((_, t)) = frame.table(F, &loc) else { continue };
                let v = |o: &str| t.value(&[&format!("z{zone}")], o);
                let (Some(a1), Some(g1), Some(a2), Some(g2)) = (v("gA1"), v("gG1"), v("gA2"), v("gG2")) else { continue };
                out.push(look(format!("{}: {what}, zone {zone}", b.name), "straight line on the figure's log scale", p, press(on_log((a1, g1), (a2, g2), ae)), "psf", 0.005));
            }
        }
        // Doors and windows on this block's walls, from their own sizes.
        for w in &c.wind_building.components {
            let key = |f: &str| format!("wind_cc/component/{}/{f}", w.id);
            let sym = match w.place {
                Place::Wall4 => "GCp4n",
                Place::Wall5 => "GCp5n",
                _ => continue,
            };
            let Some(l) = line(&s.pods, &key("out")) else { continue };
            if l.on.first() != Some(&b.id) || w.gcp_out.is_some() || w.collects != Collects::Unit {
                continue;
            }
            let ae = w.area_ft2.filter(|a| *a > 0.0).unwrap_or(w.width_ft * w.height_ft);
            let at = |ae: f64| frame.eval(F, sym, &[("Ae", ae)]).ok().map(|x| (ae, x.value));
            if let (Some(p), Some(lo), Some(hi)) = (l.value, at(10.0), at(500.0)) {
                out.push(look(format!("{}: outward", w.title()), "straight line on the figure's log scale", p, press(cut * on_log(lo, hi, ae)), "psf", 0.005));
            }
        }
    }
    out
}

/// The C&C pressures each member sheet takes, a row a block.
pub(crate) fn cc_passes_on(c: &DesignCriteria, s: &WindCcSheet) -> Option<StepTable> {
    let cell = |id: &str, k: &str| value(&s.pods, &format!("wind_cc/{id}/{k}")).map(|v| format!("{v:.1}"));
    let rows: Vec<Vec<String>> = c
        .building
        .blocks
        .iter()
        .filter(|b| value(&s.pods, &format!("wind_cc/{}/qh", b.id)).is_some())
        .map(|b| {
            let mut row = vec![b.name.clone()];
            // A porch roof's numbers are net and up, so they go with the overhangs.
            let keys = if b.porch { ["", "", "", "", "", "roof_framing/1", "roof_framing/3"] } else { ["wall_framing/4p", "wall_framing/5n", "roof_framing/1", "roof_framing/2", "roof_framing/3", "overhang_framing/1", "overhang_framing/3"] };
            row.extend(keys.map(|k| cell(&b.id, k).unwrap_or_else(|| "—".into())));
            row
        })
        .collect();
    (!rows.is_empty()).then(|| StepTable {
        steps: Vec::new(),
        title: "Framing pressures by block, W at strength level, psf".into(),
        head: ["Block", "Studs in", "Studs out, corner", "Roof 1", "Roof 2", "Roof 3", "Overhang or porch 1, up", "Overhang or porch 3, up"].map(String::from).to_vec(),
        rows,
    })
}
