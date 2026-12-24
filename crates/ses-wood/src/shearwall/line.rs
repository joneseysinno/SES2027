//! A line of several walls: segmented, perforated, force-transfer walls and
//! portal frames, of any length and height, side by side under one top. They
//! share the line's shear so that every one moves the same (SDPWS 4.3.5.5.1),
//! and each is then checked in full under its own part.

use serde::{Deserialize, Serialize};
use ses_check::{CalcError, Check, Step, awc_confirm};

use super::anchors::Holdown;
use super::evaluate::wall;
use super::movers::units;
use super::own::Factors;
use super::share::{Mover, share};
use super::{DesignMethod, Opening, WoodShearwallInput, WoodShearwallResult, applied_story};

/// Another wall of the line. Its sheathing, posts, kind of hold-down and
/// sill bolts are the sheet's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineWall {
    pub method: DesignMethod,
    pub length_ft: f64,
    pub height_ft: f64,
    /// Dead load on it, plf. `None`: the sheet's.
    #[serde(default)]
    pub dead_plf: Option<f64>,
}

/// An opening in one of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineOpening {
    /// 1 for the first of the other walls; the sheet's own is the main wall.
    #[serde(deserialize_with = "count")]
    pub wall: u32,
    pub x_ft: f64,
    pub width_ft: f64,
    pub sill_ft: f64,
    pub height_ft: f64,
}

/// A box on a screen gives 2.0 for 2.
fn count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let n = f64::deserialize(d)?;
    if n >= 0.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX) { Ok(n as u32) } else { Err(serde::de::Error::custom("a wall's number is a whole number")) }
}

/// One wall's part of the line.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WallOfLine {
    /// Strength level, lb.
    pub wind_lb: f64,
    pub seismic_lb: f64,
    /// 0 to 1.
    pub share_wind: f64,
    pub share_seismic: f64,
    /// Shear over the movement it goes with, lb/in: wind at ASD, seismic at
    /// strength.
    pub stiff_wind: f64,
    pub stiff_seismic: f64,
    pub move_wind_in: f64,
    pub move_seismic_in: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// The first is the sheet's own, the main wall.
    pub walls: Vec<WallOfLine>,
    /// The full check of each of the others.
    pub others: Vec<WoodShearwallResult>,
}

impl WoodShearwallInput {
    /// Every wall of the line as a sheet of its own, the first this one, all
    /// under no wind or seismic yet.
    fn walls_of_line(&self) -> Result<Vec<Self>, CalcError> {
        let count = self.line_walls.len();
        if let Some(o) = self.line_openings.iter().find(|o| o.wall < 1 || o.wall as usize > count) {
            return Err(CalcError::Invalid(format!("An opening is in wall {}, and the other walls of the line are 1 to {count}. Openings of the main wall go in its own list.", o.wall)));
        }
        let dead = applied_story(self).2;
        let mine = Self { loads: None, wind_lb: 0.0, seismic_lb: 0.0, dead_plf: dead, line_walls: Vec::new(), line_openings: Vec::new(), ..self.clone() };
        let others = self.line_walls.iter().enumerate().map(|(k, w)| Self {
            method: w.method,
            length_ft: w.length_ft,
            height_ft: w.height_ft,
            dead_plf: w.dead_plf.unwrap_or(dead),
            openings: self
                .line_openings
                .iter()
                .filter(|o| o.wall as usize == k + 1)
                .map(|o| Opening { x_ft: o.x_ft, width_ft: o.width_ft, sill_ft: o.sill_ft, height_ft: o.height_ft })
                .collect(),
            ..mine.clone()
        });
        Ok(std::iter::once(mine.clone()).chain(others).collect())
    }

    /// Wall `k` of the line (0 is the sheet's own) under its part of the
    /// shear, as a sheet of its own. With no line, the sheet itself.
    pub fn wall_of_line(&self, r: &WoodShearwallResult, k: usize) -> Self {
        let part = r.line.as_ref().and_then(|l| l.walls.get(k));
        match (part, self.walls_of_line()) {
            (Some(p), Ok(mut all)) if k < all.len() => Self { wind_lb: p.wind_lb, seismic_lb: p.seismic_lb, ..all.swap_remove(k) },
            _ => self.clone(),
        }
    }
}

/// Wall `k` of a line as it is printed: 0 is the sheet's own.
pub fn name(k: usize) -> String {
    if k == 0 { "Main wall".into() } else { format!("Wall {k}") }
}

pub fn evaluate(typed: &WoodShearwallInput) -> Result<WoodShearwallResult, CalcError> {
    if typed.line_walls.is_empty() {
        return wall(typed, None);
    }
    super::own::refuse(&typed.own).map_err(CalcError::Invalid)?;
    let mut walls = typed.walls_of_line()?;
    let named = |k: usize, e: CalcError| match e {
        CalcError::Invalid(text) => CalcError::Invalid(format!("{}: {text}", name(k))),
        e => e,
    };
    let (wind, seismic, _) = applied_story(typed);
    let live = typed.live();
    let g = live.g_override.unwrap_or(crate::lumber::values(live.framing_species, live.framing_grade).g);
    let f = Factors::of(&live.own, g, live.sds.unwrap_or(0.0));
    let asd = [f.f_w * wind, f.f_e * seismic];

    // The hold-down's stretch is part of a wall's stiffness and its pull part
    // of its share, so they are found together: pick, share, pick again. A
    // wall never goes back to a lighter one, so this ends.
    let mut held: Vec<Option<Holdown>> = vec![None; walls.len()];
    let (mut parts, mut results);
    loop {
        parts = line_parts(&walls, &held, asd).map_err(|(k, e)| named(k, e))?;
        for (w, p) in walls.iter_mut().zip(&parts) {
            (w.wind_lb, w.seismic_lb) = (wind * p.share_wind, seismic * p.share_seismic);
        }
        results = Vec::with_capacity(walls.len());
        let mut again = false;
        for (k, w) in walls.iter().enumerate() {
            let mut r = wall(w, None).map_err(|e| named(k, e))?;
            let strong = |d: &Holdown| d.allow_wind_lb.min(d.allow_seismic_lb);
            let next = r.holdown.as_ref().map(|h| h.device.clone());
            let heavier = match (&held[k], &next) {
                (_, None) => false,
                (None, Some(_)) => true,
                (Some(a), Some(b)) => strong(b) > strong(a) + 1e-9,
            };
            if heavier {
                held[k] = next;
                again = true;
            } else if held[k].as_ref().map(|d| &d.model) != next.as_ref().map(|d| &d.model) {
                r = wall(w, held[k].as_ref()).map_err(|e| named(k, e))?;
            }
            results.push(r);
        }
        if !again {
            break;
        }
    }
    for (p, w) in parts.iter_mut().zip(&walls) {
        (p.wind_lb, p.seismic_lb) = (w.wind_lb, w.seismic_lb);
        let k = |v: f64, by: f64| if by > 0.0 { v / by } else { 0.0 };
        (p.stiff_wind, p.stiff_seismic) = (k(f.f_w * p.wind_lb, p.move_wind_in), k(p.seismic_lb, p.move_seismic_in));
    }

    let mut others = results.split_off(1);
    let mut mine = results.remove(0);
    let at = mine.steps.iter().position(|s| s.n.starts_with("2.")).unwrap_or(mine.steps.len());
    mine.steps.insert(at, line_step(&walls, &parts, asd, &others));
    for (k, r) in others.iter_mut().enumerate() {
        // What holds for every wall is said once.
        r.assumptions.retain(|a| !mine.assumptions.contains(a));
        mine.assumptions.extend(std::mem::take(&mut r.assumptions).into_iter().map(|a| format!("{}: {a}", name(k + 1))));
        mine.passes &= r.passes;
        mine.demand_capacity_ratio = mine.demand_capacity_ratio.max(r.demand_capacity_ratio);
    }
    mine.assumptions.push("The walls of the line are tied together along the top, so that they move alike, and are all of the sheet's sheathing and nailing. The tie between them is the drag's, on the diaphragm sheet.".into());
    mine.line = Some(Line { walls: parts, others });
    Ok(mine)
}

/// Each wall's share with these hold-downs. An error names its wall.
fn line_parts(walls: &[WoodShearwallInput], held: &[Option<Holdown>], asd: [f64; 2]) -> Result<Vec<WallOfLine>, (usize, CalcError)> {
    // A segmented wall goes in pier by pier, so its piers share with the
    // rest of the line and not first among themselves.
    let mut whose = Vec::new();
    let mut by: [Vec<Mover>; 2] = [Vec::new(), Vec::new()];
    for (k, (w, d)) in walls.iter().zip(held).enumerate() {
        for u in units(&w.live(), d.as_ref()).map_err(|e| (k, e))? {
            whose.push(k);
            let [wind, seismic] = u.by;
            by[0].push(wind);
            by[1].push(seismic);
        }
    }
    let mut parts = vec![WallOfLine::default(); walls.len()];
    for (n, movers) in by.iter().enumerate() {
        let (v, moves) = share(movers, asd[n]);
        for (k, p) in parts.iter_mut().enumerate() {
            let mine: f64 = whose.iter().zip(&v).filter(|(w, _)| **w == k).map(|(_, v)| v).sum();
            let part = if asd[n] > 0.0 { mine / asd[n] } else { 0.0 };
            if n == 0 { (p.share_wind, p.move_wind_in) = (part, moves) } else { (p.share_seismic, p.move_seismic_in) = (part, moves) }
        }
    }
    Ok(parts)
}

fn line_step(walls: &[WoodShearwallInput], parts: &[WallOfLine], asd: [f64; 2], others: &[WoodShearwallResult]) -> Step {
    let each = |load: &str, v: f64, of: fn(&WallOfLine) -> f64| parts.iter().enumerate().map(|(k, p)| format!("V{k},{load} = {:.0} lb", v * of(p))).collect::<Vec<_>>().join("; ");
    let kinds = walls.iter().enumerate().map(|(k, w)| format!("{} (V{k}) is {}, {:.2} ft long and {:.2} ft high.", name(k), w.method.label().to_lowercase(), w.length_ft, w.height_ft)).collect::<Vec<_>>().join(" ");
    let worst = others.iter().map(|r| r.demand_capacity_ratio).fold(0.0, f64::max);
    Step {
        n: "1.3".into(),
        title: "Line shear shared among its walls".into(),
        refs: vec![awc_confirm("SDPWS 2021 4.3.5.5.1", "Shear distribution to shear walls in a line"), awc_confirm("SDPWS 2021 Eq. 4.3-1", "Shear wall deflection")],
        formula: "V = ΣVk; δ0 = δ1 = δk; kk = Vk / δ".into(),
        subst: format!("Vwind = {:.0} lb; Vseis = {:.0} lb; {}", asd[0], asd[1], walls.iter().enumerate().map(|(k, w)| format!("L{0} = {1:.2} ft; h{0} = {2:.2} ft", k, w.length_ft, w.height_ft)).collect::<Vec<_>>().join("; ")),
        result: format!("{}; {}; δwind = {:.4} in; δseis = {:.4} in", each("w", asd[0], |p| p.share_wind), each("e", asd[1], |p| p.share_seismic), parts[0].move_wind_in, parts[0].move_seismic_in),
        check: Some(Check { ok: others.iter().all(|r| r.passes), text: format!("the other walls, checked in full below: worst {worst:.2}"), ratio: Some(worst) }),
        note: format!("{kinds} Each moves by its own kind's deflection, with its own height and its hold-down's stretch, and the shares are found by trial until all move the same. V at ASD; seismic movement at strength. The steps after this one are the main wall under its own part."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn other(method: DesignMethod, length_ft: f64, height_ft: f64) -> LineWall {
        LineWall { method, length_ft, height_ft, dead_plf: None }
    }

    fn alone() -> WoodShearwallInput {
        WoodShearwallInput { length_ft: 6.0, height_ft: 9.0, sds: Some(0.5), ..WoodShearwallInput::default() }
    }

    fn alike(r: &WoodShearwallResult) {
        let line = r.line.as_ref().unwrap();
        let all: Vec<&WoodShearwallResult> = std::iter::once(r).chain(&line.others).collect();
        for (w, p) in all.iter().zip(&line.walls) {
            // Each wall's own check finds the movement it was shared by.
            assert!((w.deflection_wind_in - p.move_wind_in).abs() < 1e-5, "{} against {}", w.deflection_wind_in, p.move_wind_in);
            assert!((w.deflection_seismic_in - p.move_seismic_in).abs() < 1e-5, "{} against {}", w.deflection_seismic_in, p.move_seismic_in);
        }
        for of in [(|p| p.share_wind) as fn(&WallOfLine) -> f64, |p| p.share_seismic] {
            assert!((line.walls.iter().map(of).sum::<f64>() - 1.0).abs() < 1e-9);
        }
    }

    /// Two walls in a line are the piers of one segmented wall.
    #[test]
    fn plain_walls_share_as_piers_do() {
        // One hold-down serves every pier of one wall, so both name it.
        let named = || WoodShearwallInput { holdown_model: Some("STHD14".into()), ..alone() };
        let line = WoodShearwallInput { line_walls: vec![other(DesignMethod::Segmented, 10.0, 9.0)], ..named() };
        let one = WoodShearwallInput { length_ft: 20.0, openings: vec![Opening { x_ft: 6.0, width_ft: 4.0, sill_ft: 0.0, height_ft: 7.0 }], ..named() };
        let (a, b) = (evaluate(&line).unwrap(), evaluate(&one).unwrap());
        alike(&a);
        let walls = &a.line.as_ref().unwrap().walls;
        for (p, q) in walls.iter().zip(&b.piers) {
            assert!((p.share_wind - q.share_wind).abs() < 1e-6 && (p.share_seismic - q.share_seismic).abs() < 1e-6, "{p:?} {q:?}");
        }
        assert!(walls[1].share_wind > 10.0 / 16.0);
    }

    #[test]
    fn a_taller_wall_takes_less() {
        let i = WoodShearwallInput { line_walls: vec![other(DesignMethod::Segmented, 6.0, 11.0)], ..alone() };
        let r = evaluate(&i).unwrap();
        alike(&r);
        let w = &r.line.as_ref().unwrap().walls;
        assert!(w[1].share_wind < 0.47 && w[1].share_wind > 0.25, "{}", w[1].share_wind);
    }

    #[test]
    fn every_kind_moves_alike() {
        let window = |wall| LineOpening { wall, x_ft: 4.0, width_ft: 4.0, sill_ft: 3.0, height_ft: 4.0 };
        let i = WoodShearwallInput {
            wind_lb: 14_000.0,
            seismic_lb: 9_000.0,
            line_walls: vec![other(DesignMethod::Perforated, 16.0, 9.0), other(DesignMethod::ForceTransfer, 16.0, 10.0), other(DesignMethod::PortalFrame, 20.0, 9.0)],
            line_openings: vec![window(1), window(2), LineOpening { wall: 3, x_ft: 2.0, width_ft: 16.0, sill_ft: 0.0, height_ft: 8.0 }],
            ..alone()
        };
        let r = evaluate(&i).unwrap();
        alike(&r);
        let w = &r.line.as_ref().unwrap().walls;
        assert!(w.iter().all(|p| p.share_wind > 0.05 && p.stiff_seismic > 0.0), "{w:?}");
        for (k, o) in r.line.as_ref().unwrap().others.iter().enumerate() {
            let own = i.wall_of_line(&r, k + 1);
            assert_eq!((own.method, o.method), (i.line_walls[k].method, i.line_walls[k].method));
            assert_eq!(own.wind_lb, w[k + 1].wind_lb);
        }
    }

    #[test]
    fn one_wall_that_fails_fails_the_line_and_a_lost_opening_is_named() {
        let mut i = WoodShearwallInput { wind_lb: 500.0, seismic_lb: 500.0, line_walls: vec![other(DesignMethod::Segmented, 2.0, 9.0)], ..alone() };
        let r = evaluate(&i).unwrap();
        assert!(!r.passes && r.shear_ratio < 1.0);
        i.line_openings = vec![LineOpening { wall: 2, x_ft: 1.0, width_ft: 1.0, sill_ft: 0.0, height_ft: 7.0 }];
        assert!(evaluate(&i).unwrap_err().to_string().contains("wall 2"));
        i.line_openings.clear();
        i.line_walls[0].method = DesignMethod::PortalFrame;
        assert!(evaluate(&i).unwrap_err().to_string().contains("Wall 1"));
    }

    #[test]
    fn no_sds_does_not_pass() {
        let bare = WoodShearwallInput { length_ft: 16.0, wind_lb: 500.0, seismic_lb: 500.0, sds: None, ..alone() };
        let r = evaluate(&bare).unwrap();
        assert!(!r.passes && r.demand_capacity_ratio < 1.0 && r.assumptions[0].starts_with("SDS is missing"));
        let with = |sds, own| evaluate(&WoodShearwallInput { sds, own, ..bare.clone() }).unwrap();
        let own = super::super::own::OwnValues::default;
        assert!(with(Some(0.5), own()).passes);
        assert!(!with(None, super::super::own::OwnValues { f_de: Some(0.5), ..own() }).passes);
        assert!(with(None, super::super::own::OwnValues { f_de: Some(0.5), f_dce: Some(1.1), ..own() }).passes);
        assert!(evaluate(&WoodShearwallInput { seismic_lb: 0.0, ..bare }).unwrap().passes);
    }
}
