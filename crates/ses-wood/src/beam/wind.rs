//! Wind on the beam (ADR 0148): every ASD combination of ASCE 7 2.4.1 that
//! has wind in it, up or down. A roof over a porch is lifted, so the beam
//! can bend upward and pull on its supports; a load typed as wind is
//! positive down and negative up.
//!
//! The gravity combinations are the main check and place live and snow load
//! for the worst effect. Here every load is on the whole beam at once.

use serde::{Deserialize, Serialize};
use ses_calc::continuous::{Line, SpanLoads, stations};
use ses_calc::loads::TypedLoad;

use super::{Bearing, Factors, Geometry, MemberKind, Product, Section, WoodBeamInput, beam_stability, case_loads, factors, shear_face_ft};

/// One combination with wind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindCombo {
    pub name: String,
    /// Load factors on D, L, S, Lr and W.
    pub k: [f64; 5],
    pub cd: f64,
    /// The moment with the largest ratio, ft·lb, and where, ft.
    pub m: f64,
    pub x_m: f64,
    /// It bends the beam upward: the bottom edge is in compression.
    pub hogging: bool,
    pub cl: f64,
    pub fb_adj: f64,
    pub fb_actual: f64,
    pub bending_ratio: f64,
    pub v_design: f64,
    pub fv_adj: f64,
    pub fv_actual: f64,
    pub shear_ratio: f64,
    /// Reactions, lb, left to right; negative pulls up on the support.
    pub r: Vec<f64>,
}

/// The wind part of the check. Only on a beam with a wind load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindCheck {
    pub combos: Vec<WindCombo>,
    /// Reactions of the wind load alone, unfactored, lb.
    pub reactions: Vec<f64>,
    /// The most each support is pulled up, lb (0: it stays down), and under
    /// which combination.
    pub uplift: Vec<(f64, String)>,
    /// Unbraced length of the bottom edge used for upward bending, ft, and
    /// its slenderness RB.
    pub lu_ft: f64,
    pub rb: f64,
    /// The support where bearing is worst with wind: which one, the
    /// reaction, lb, the length needed and provided, in, and under which
    /// combination.
    pub bearing: WindBearing,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WindBearing {
    pub at: usize,
    pub reaction: f64,
    pub required_in: f64,
    pub provided_in: f64,
    pub combo: String,
}

impl WindBearing {
    pub fn ratio(&self) -> f64 {
        if self.required_in <= 0.0 {
            0.0
        } else if self.provided_in > 0.0 {
            self.required_in / self.provided_in
        } else {
            f64::INFINITY
        }
    }
}

impl WindCheck {
    fn worst(&self, key: fn(&WindCombo) -> f64) -> &WindCombo {
        self.combos.iter().max_by(|a, b| key(a).total_cmp(&key(b))).expect("a wind check has combinations")
    }

    pub fn bending(&self) -> &WindCombo {
        self.worst(|c| c.bending_ratio)
    }

    pub fn shear(&self) -> &WindCombo {
        self.worst(|c| c.shear_ratio)
    }

    /// Some support is pulled up.
    pub fn lifts(&self) -> bool {
        self.uplift.iter().any(|u| u.0 > 0.5)
    }
}

/// The wind on the beam as loads.
pub fn wind_loads(i: &WoodBeamInput, sec: &Section, line: &Line) -> Result<SpanLoads, String> {
    let only = |t: &TypedLoad| {
        let mut t = t.clone();
        t.cases.retain(|c| c.load == "wind");
        for c in &mut t.cases {
            c.load = "dead".into();
        }
        t
    };
    // Read by the same reader as every other load.
    let w = WoodBeamInput { loads: i.loads.iter().map(only).collect(), self_weight: false, ..i.clone() };
    let [wind, ..] = case_loads(&w, sec, line)?.0;
    Ok(wind)
}

/// Every combination with wind; `bearings` are the gravity check's, for
/// Fc⊥′ and the length provided. `None`: no wind load on the beam.
pub fn wind_check(i: &WoodBeamInput, sec: &Section, product: Option<&Product>, f: &Factors, g: &Geometry, bearings: &[Bearing]) -> Result<Option<WindCheck>, String> {
    let line = &g.line;
    let wind = wind_loads(i, sec, line)?;
    if wind.pieces.iter().all(|p| p.w == 0.0 && p.w1 == 0.0) && wind.points.iter().all(|p| p.p == 0.0) {
        return Ok(None);
    }
    let [d, l, s, lr] = case_loads(i, sec, line)?.0;
    let cases = [d, l, s, lr, wind];
    let has = |k: usize| cases[k].pieces.iter().any(|p| p.w != 0.0 || p.w1 != 0.0) || !cases[k].points.is_empty();
    let all = cases.each_ref().map(|c| c.solve(line));
    let near = if i.shear_at_d { cases.each_ref().map(|c| c.for_shear(line, shear_face_ft(g), sec.d / 12.0).solve(line)) } else { all.clone() };
    // A simple span has no bottom edge of its own in `f`: its whole length
    // is unbraced unless the engineer says otherwise.
    let bottom = match f.hogging {
        Some(h) => h,
        None => factors(i, sec, product, g.span_ft, g.span_ft)?.hogging.ok_or("no bottom edge")?,
    };
    let common = f.cm_fb * f.ct * f.cf * f.ci_fb * f.cr * f.other_fb.unwrap_or(1.0);
    let mut combos = Vec::new();
    let mut seen: Vec<[f64; 5]> = Vec::new();
    for c in crate::combos::asd(&i.asce7, true)? {
        let k = [c.k[0], c.k[1], c.k[2], c.k[3], c.k[4]];
        // Without wind it is a gravity combination; with earthquake it is
        // not this check's.
        if k[4] == 0.0 || c.k[5] != 0.0 {
            continue;
        }
        // A row whose live and snow load the beam does not have says less
        // than D + 0.6W, and one with the same loads left repeats another.
        let acts = |j: usize| if has(j) { k[j] } else { 0.0 };
        let left = [k[0], acts(1), acts(2), acts(3), k[4]];
        if ((1..4).any(|j| k[j] != 0.0) && left[1..4] == [0.0; 3]) || seen.contains(&left) {
            continue;
        }
        seen.push(left);
        let cd = crate::combos::cd(c.duration)?;
        let sum = |set: &[ses_calc::continuous::Solved; 5]| {
            let parts: ses_calc::continuous::Combo<'_> = set.iter().zip(k).collect();
            stations(line, &parts)
        };
        let (mut m, mut x_m, mut worst) = (0.0f64, 0.0, (-1.0f64, false, 1.0, 0.0, 0.0));
        for st in sum(&all) {
            let hogging = st.m < 0.0;
            let (fb, le, fbe, set) = if hogging { (bottom.fb, bottom.le_in, bottom.fbe, bottom.cl_set) } else { (f.fb, f.le_in, f.fbe, f.cl_set) };
            let star = fb * cd * common;
            let cl = set.unwrap_or_else(|| beam_stability(le, fbe, star));
            let adj = match i.member {
                MemberKind::Sawn | MemberKind::Timber => star * cl,
                _ => star * cl.min(f.cv),
            };
            let act = st.m.abs() * 12.0 / sec.s;
            let ratio = if adj > 0.0 { act / adj } else { f64::INFINITY };
            if ratio > worst.0 {
                (m, x_m) = (st.m.abs(), st.x);
                worst = (ratio, hogging, cl, adj, act);
            }
        }
        let v = sum(&near).iter().map(|s| s.v.abs()).fold(0.0, f64::max);
        let fv_adj = f.fv * cd * f.cm_fv * f.ct * f.ci_fb * f.other_fv.unwrap_or(1.0);
        let fv_actual = 1.5 * v / sec.area;
        combos.push(WindCombo {
            name: c.name,
            k,
            cd,
            m,
            x_m,
            hogging: worst.1,
            cl: worst.2,
            fb_adj: worst.3,
            fb_actual: worst.4,
            bending_ratio: worst.0,
            v_design: v,
            fv_adj,
            fv_actual,
            shear_ratio: if fv_adj > 0.0 { fv_actual / fv_adj } else { f64::INFINITY },
            r: (0..line.supports.len()).map(|s| (0..5).map(|j| k[j] * all[j].reactions[s]).sum()).collect(),
        });
    }
    if combos.is_empty() {
        return Err(format!("{} has no ASD combination with wind", i.asce7));
    }
    let uplift = (0..line.supports.len())
        .map(|s| {
            let c = combos.iter().min_by(|a, b| a.r[s].total_cmp(&b.r[s])).expect("not empty");
            if c.r[s] < 0.0 { (-c.r[s], c.name.clone()) } else { (0.0, String::new()) }
        })
        .collect();
    let mut bearing = WindBearing::default();
    for (at, b) in bearings.iter().enumerate() {
        let c = combos.iter().max_by(|a, b| a.r[at].total_cmp(&b.r[at])).expect("not empty");
        let here = WindBearing { at, reaction: c.r[at], required_in: c.r[at].max(0.0) / (b.fc_perp * sec.b), provided_in: b.provided_in, combo: c.name.clone() };
        if at == 0 || here.ratio() > bearing.ratio() {
            bearing = here;
        }
    }
    Ok(Some(WindCheck { combos, reactions: all[4].reactions.clone(), uplift, lu_ft: bottom.lu_ft, rb: bottom.rb, bearing }))
}

#[cfg(test)]
mod tests {
    use super::super::*;

    fn load(case: &str, plf: f64) -> TypedLoad {
        TypedLoad { cases: vec![CaseAmount { load: case.into(), value: plf, to: None, unit: "plf".into() }], ..Default::default() }
    }

    fn beam(loads: Vec<TypedLoad>) -> WoodBeamInput {
        let mut i = WoodBeamInput { loads, self_weight: false, shear_at_d: false, positions_to: PositionsTo::Center, ..Default::default() };
        i.supports.truncate(2);
        (i.supports[0].x_ft, i.supports[1].x_ft) = (0.0, 10.0);
        i
    }

    /// 0.6 × 50 − 0.6 × 200 = −90 plf on 10 ft: M = 90 × 100 / 8 and
    /// R = 90 × 5, both upward.
    #[test]
    fn a_lifted_beam_bends_upward_and_pulls_on_its_supports() {
        let r = check_beam(&beam(vec![load("dead", 50.0), load("wind", -200.0)])).unwrap();
        let w = r.wind.expect("a wind check");
        let c = w.combos.iter().find(|c| c.name == "0.6D + 0.6W").expect("the uplift row");
        assert!(c.hogging && (c.m - 1125.0).abs() < 0.5, "{c:?}");
        assert!((c.v_design - 450.0).abs() < 0.5 && c.cd == 1.6);
        assert!(c.cl < 1.0, "nothing braces the bottom edge");
        assert!(w.uplift.iter().all(|u| (u.0 - 450.0).abs() < 0.5 && u.1 == "0.6D + 0.6W"));
        assert!(w.reactions.iter().all(|x| (x + 1000.0).abs() < 0.5));
        assert!(r.notes.iter().any(|n| n.contains("Tie it down")));
        assert!(r.links.iter().all(|l| l.loads.iter().any(|c| c.case == LoadCase::Wind)));
    }

    /// Wind down with snow can be the worst of all: D + 0.45W + 0.525S.
    #[test]
    fn wind_down_adds_to_gravity() {
        let r = check_beam(&beam(vec![load("dead", 50.0), load("snow", 100.0), load("wind", 200.0)])).unwrap();
        let w = r.wind.expect("a wind check");
        let worst = w.bending();
        // D + 0.6W = 170; D + 0.45W + 0.525S = 192.5 plf.
        assert!(!worst.hogging && (worst.m - 192.5 * 12.5).abs() < 0.5, "{worst:?}");
        assert!(!w.lifts());
        assert_eq!(r.items.len(), 8);
    }

    #[test]
    fn no_wind_load_no_wind_check() {
        let r = check_beam(&beam(vec![load("dead", 50.0)])).unwrap();
        assert!(r.wind.is_none() && r.items.len() == 5 && r.reactions.len() == 4);
    }
}
