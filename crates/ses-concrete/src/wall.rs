//! In-plane special structural wall (ACI 318-19 Chapter 18.10).
//!
//! The section is strain compatibility with the Whitney block. Shear, web
//! reinforcement and special boundary elements are checked at one factored
//! section. Openings are cut into that diagram in `loads`: the section
//! check is then run again on each pier and lintel by the method.
//! Concentrated gravity loads are checked locally in `point`.

mod boundary;
mod checks;
mod loads;
mod minimum;
pub mod own;
mod point;
mod section;
mod shear;
mod stm;

pub use loads::{
    Cantilever, LintelForce, NetWall, OpeningForces, PierForce, RectOpening, check_openings,
    net_wall, opening_forces, opening_forces_with, solid_elevation,
};

pub use boundary::{
    BoundaryEnd, BoundaryMethod, BoundaryReport, DriftCapacity, EdgeNeed, EndReport, ash_over_s,
    boundary_report, displacement_c_limit, drift_capacity, drift_width, ordinary_tie_spacing, so,
};
pub use minimum::{
    MAX_WEB_SPACING_IN, MinimumWeb, SINGLE_CURTAIN_MAX_IN, WebLayer, default_curtains, minimum_cover,
    minimum_web,
};
pub use checks::{ReinforcementReport, development_length, reinforcement_report, rho_table_11_6};
pub use point::{
    Bearing, PHI_BEARING, PHI_WALL_AXIAL, WallAxial, bearing, effective_length, simplified_axial,
};
pub use own::Factors;
pub use section::{
    BarAt, BarState, ConcreteSlice, DirectionStrength, SectionStrength, bar_states, beta1, gross,
    interaction,
    section_at,
};
pub use shear::{ShearInput, ShearReport, alpha_c, shear_report};
pub use stm::{
    LintelStm, LintelStmInput, MIN_ANGLE_DEG, PHI_STM, SEISMIC_FCE, SEISMIC_TIE, lintel_stm,
};

use crate::rebar::Bar;

/// One factored combination at the critical section. Compression is positive.
#[derive(Debug, Clone, PartialEq)]
pub struct Demand {
    pub name: String,
    /// Factored axial force, lb. Compression positive.
    pub pu_lb: f64,
    /// Factored moment, lb-in, as a magnitude.
    pub mu_lb_in: f64,
    /// Factored shear, lb, as a magnitude.
    pub vu_lb: f64,
}

/// Vertical bars gathered at one end of the wall.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EndBars {
    /// Length of the boundary zone along the wall, in. Zero: bars still sit
    /// at the cover, but the zone has no length for a boundary element.
    pub length_in: f64,
    /// Thickness of the zone, in. Zero or not thicker than the web: the web
    /// thickness.
    pub thickness_in: f64,
    pub count: u32,
    pub bar: Bar,
}

/// Everything the in-plane check reads. Lengths are inches, stresses psi,
/// forces pounds.
#[derive(Debug, Clone, PartialEq)]
pub struct WallProblem {
    pub lw_in: f64,
    pub tw_in: f64,
    pub hw_in: f64,
    pub hu_in: f64,
    pub cover_in: f64,
    pub fc_psi: f64,
    pub fy_psi: f64,
    pub fyt_psi: f64,
    pub lambda: f64,
    pub curtains: u32,
    pub vertical_bar: Bar,
    pub vertical_spacing_in: f64,
    pub horizontal_bar: Bar,
    pub horizontal_spacing_in: f64,
    pub left: EndBars,
    pub right: EndBars,
    pub tie_bar: Bar,
    pub tie_spacing_in: f64,
    pub legs_through_thickness: u32,
    pub legs_along_length: u32,
    pub hx_in: f64,
    pub confinement_in: f64,
    /// δu/hw. Absent: the stress check is used even when hw/ℓw ≥ 2.
    pub drift: Option<f64>,
    pub factors: Factors,
    pub demands: Vec<Demand>,
}

/// One combination, fully checked.
#[derive(Debug, Clone, PartialEq)]
pub struct ComboReport {
    pub name: String,
    pub pu_lb: f64,
    pub mu_lb_in: f64,
    pub vu_lb: f64,
    pub section: SectionStrength,
    pub shear: ShearReport,
    pub reinforcement: ReinforcementReport,
    pub boundary: BoundaryReport,
    pub flexure_ratio: f64,
    pub axial_ratio: f64,
}

/// The wall, once, plus every combination.
#[derive(Debug, Clone, PartialEq)]
pub struct WallAnswer {
    pub hw_over_lw: f64,
    pub acv: f64,
    pub rho_l: f64,
    pub rho_t: f64,
    pub slices: Vec<ConcreteSlice>,
    pub bars: Vec<BarAt>,
    pub combos: Vec<ComboReport>,
}

/// Demand over capacity. A missing capacity with a real demand is unbounded.
pub fn demand_ratio(demand: f64, capacity: f64) -> f64 {
    let demand = demand.max(0.0);
    if capacity > 1e-9 {
        finite(demand / capacity)
    } else if demand > 1e-9 {
        finite(f64::INFINITY)
    } else {
        0.0
    }
}

pub fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else if v.is_nan() {
        0.0
    } else {
        1e99_f64.copysign(v)
    }
}

/// Run every check. The caller has already converted to inches, psi and pounds.
pub fn evaluate(p: &WallProblem) -> Result<WallAnswer, String> {
    if p.lw_in <= 0.0 || p.tw_in <= 0.0 || p.hw_in <= 0.0 {
        return Err("wall length, thickness and height must be greater than zero".into());
    }
    if p.fc_psi <= 0.0 || p.fy_psi <= 0.0 || p.fyt_psi <= 0.0 || p.lambda <= 0.0 {
        return Err("f'c, fy, fyt and lambda must be greater than zero".into());
    }
    if p.curtains < 1 {
        return Err("the wall needs at least one curtain of reinforcement".into());
    }
    if p.vertical_spacing_in <= 0.0 || p.horizontal_spacing_in <= 0.0 {
        return Err("bar spacing must be greater than zero".into());
    }
    let left_len = p.left.length_in.max(0.0);
    let right_len = p.right.length_in.max(0.0);
    if left_len + right_len > p.lw_in + 1e-6 {
        return Err("the two boundary zones are longer than the wall".into());
    }

    let (slices, bars) = layout(p);
    let (ag, _, _) = gross(&slices);
    if ag <= 0.0 {
        return Err("the wall has no concrete area".into());
    }
    let acv = p.lw_in * p.tw_in;
    let rho_l = distributed_rho(p.curtains, p.vertical_bar, p.vertical_spacing_in, p.tw_in);
    let rho_t = distributed_rho(
        p.curtains,
        p.horizontal_bar,
        p.horizontal_spacing_in,
        p.tw_in,
    );
    let hw_over_lw = p.hw_in / p.lw_in;
    let demands = if p.demands.is_empty() {
        vec![Demand {
            name: "—".into(),
            pu_lb: 0.0,
            mu_lb_in: 0.0,
            vu_lb: 0.0,
        }]
    } else {
        p.demands.clone()
    };

    let mut combos = Vec::with_capacity(demands.len());
    for d in &demands {
        let pu = d.pu_lb;
        let mu = d.mu_lb_in.abs();
        let vu = d.vu_lb.abs();
        let section = section_at(p.lw_in, p.fc_psi, &slices, &bars, pu, &p.factors);
        let mn = weaker_mn(&section);
        let shear = shear_report(shear::ShearInput {
            hw_over_lw,
            acv,
            lambda: p.lambda,
            fc: p.fc_psi,
            rho_t,
            fyt: p.fyt_psi,
            vu,
            mn,
            mu,
            factors: p.factors,
        });
        let reinforcement = reinforcement_report(checks::ReinfInput {
            vu,
            acv,
            lambda: p.lambda,
            fc: p.fc_psi,
            fy: p.fy_psi,
            curtains: p.curtains,
            rho_l,
            rho_t,
            vertical_bar: p.vertical_bar,
            horizontal_bar: p.horizontal_bar,
            vertical_spacing: p.vertical_spacing_in,
            horizontal_spacing: p.horizontal_spacing_in,
            hw_over_lw,
            factors: p.factors,
        });
        let boundary = boundary_report(boundary::BoundaryInput {
            lw: p.lw_in,
            hw_over_lw,
            hu: p.hu_in.max(0.0),
            fc: p.fc_psi,
            fy: p.fy_psi,
            fyt: p.fyt_psi,
            cover: p.cover_in.max(0.0),
            drift: p.drift,
            pu,
            mu,
            vu,
            section: &section,
            left: end_zone(&p.left, p.tw_in),
            right: end_zone(&p.right, p.tw_in),
            tie: p.tie_bar,
            tie_spacing: p.tie_spacing_in,
            legs_through: p.legs_through_thickness,
            legs_along: p.legs_along_length,
            hx: p.hx_in,
            confinement: p.confinement_in.max(0.0),
            vertical_db: p.vertical_bar.dia(),
            horizontal_bar: p.horizontal_bar,
            horizontal_spacing: p.horizontal_spacing_in,
            lambda: p.lambda,
            acv,
            factors: p.factors,
        });
        let phi_mn = weaker_phi_mn(&section);
        let flexure_ratio = if mu <= 1e-6 {
            0.0
        } else if !section.from_start.equilibrated && !section.from_end.equilibrated {
            finite(f64::INFINITY)
        } else {
            demand_ratio(mu, phi_mn)
        };
        let axial_ratio = axial_ratio(pu, &section);
        combos.push(ComboReport {
            name: d.name.clone(),
            pu_lb: pu,
            mu_lb_in: mu,
            vu_lb: vu,
            section,
            shear,
            reinforcement,
            boundary,
            flexure_ratio,
            axial_ratio,
        });
    }

    Ok(WallAnswer {
        hw_over_lw,
        acv,
        rho_l,
        rho_t,
        slices,
        bars,
        combos,
    })
}

fn axial_ratio(pu: f64, section: &SectionStrength) -> f64 {
    if pu > 0.0 {
        if !section.from_start.equilibrated && !section.from_end.equilibrated {
            return finite(f64::INFINITY);
        }
        demand_ratio(pu, section.phi_pn_max)
    } else if pu < 0.0 {
        demand_ratio(-pu, section.phi_pn_tension)
    } else {
        0.0
    }
}

fn weaker_mn(section: &SectionStrength) -> f64 {
    match (
        section.from_start.equilibrated,
        section.from_end.equilibrated,
    ) {
        (true, true) => section.from_start.mn_lb_in.min(section.from_end.mn_lb_in),
        (true, false) => section.from_start.mn_lb_in,
        (false, true) => section.from_end.mn_lb_in,
        (false, false) => 0.0,
    }
}

fn weaker_phi_mn(section: &SectionStrength) -> f64 {
    match (
        section.from_start.equilibrated,
        section.from_end.equilibrated,
    ) {
        (true, true) => section
            .from_start
            .phi_mn_lb_in
            .min(section.from_end.phi_mn_lb_in),
        (true, false) => section.from_start.phi_mn_lb_in,
        (false, true) => section.from_end.phi_mn_lb_in,
        (false, false) => 0.0,
    }
}

fn distributed_rho(curtains: u32, bar: Bar, spacing: f64, tw: f64) -> f64 {
    if spacing <= 0.0 || tw <= 0.0 {
        0.0
    } else {
        curtains as f64 * bar.area() / (tw * spacing)
    }
}

fn end_zone(end: &EndBars, tw: f64) -> BoundaryEnd {
    let thickness = if end.thickness_in > tw {
        end.thickness_in
    } else {
        tw
    };
    BoundaryEnd {
        length: end.length_in.max(0.0),
        thickness,
        count: end.count,
        bar: end.bar,
    }
}

fn layout(p: &WallProblem) -> (Vec<ConcreteSlice>, Vec<BarAt>) {
    let lw = p.lw_in;
    let tw = p.tw_in;
    let left_len = p.left.length_in.max(0.0).min(lw);
    let right_len = p.right.length_in.max(0.0).min(lw - left_len);
    let left_t = end_zone(&p.left, tw).thickness;
    let right_t = end_zone(&p.right, tw).thickness;
    let mut slices = Vec::new();
    if left_len > 1e-9 {
        slices.push(ConcreteSlice {
            x0: 0.0,
            x1: left_len,
            t: left_t,
        });
    }
    let mid1 = lw - right_len;
    if mid1 > left_len + 1e-9 {
        slices.push(ConcreteSlice {
            x0: left_len,
            x1: mid1,
            t: tw,
        });
    }
    if right_len > 1e-9 {
        slices.push(ConcreteSlice {
            x0: mid1,
            x1: lw,
            t: right_t,
        });
    }
    if slices.is_empty() {
        slices.push(ConcreteSlice {
            x0: 0.0,
            x1: lw,
            t: tw,
        });
    }

    let mut bars = Vec::new();
    push_end(
        &mut bars,
        true,
        &p.left,
        lw,
        p.cover_in,
        p.tie_bar.dia(),
        p.fy_psi,
    );
    push_end(
        &mut bars,
        false,
        &p.right,
        lw,
        p.cover_in,
        p.tie_bar.dia(),
        p.fy_psi,
    );
    let area = p.curtains as f64 * p.vertical_bar.area();
    let spacing = p.vertical_spacing_in;
    if area > 0.0 && spacing > 0.0 {
        let x0 = left_len;
        let x1 = lw - right_len;
        let span = x1 - x0;
        if span > 1e-6 {
            let mut count = (span / spacing).floor() as i32;
            if count < 1 {
                count = 1;
            }
            let used = (count - 1) as f64 * spacing;
            let start = x0 + (span - used) / 2.0;
            for i in 0..count {
                bars.push(BarAt {
                    x: start + i as f64 * spacing,
                    area,
                    fy: p.fy_psi,
                });
            }
        }
    }
    (slices, bars)
}

fn push_end(
    bars: &mut Vec<BarAt>,
    at_start: bool,
    end: &EndBars,
    lw: f64,
    cover: f64,
    tie_dia: f64,
    fy: f64,
) {
    if end.count == 0 {
        return;
    }
    let db = end.bar.dia();
    let inset = cover.max(0.0) + tie_dia + db / 2.0;
    let mut x = if at_start { inset } else { lw - inset };
    let length = end.length_in.max(0.0);
    if length > db {
        let (lo, hi) = if at_start {
            (db / 2.0, length - db / 2.0)
        } else {
            (lw - length + db / 2.0, lw - db / 2.0)
        };
        if hi > lo {
            x = x.clamp(lo, hi);
        }
    }
    x = x.clamp(db / 2.0, (lw - db / 2.0).max(db / 2.0));
    bars.push(BarAt {
        x,
        area: end.count as f64 * end.bar.area(),
        fy,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flexure::{RectSection, phi_mn_rect};

    fn close(got: f64, expect: f64, tol: f64) {
        let scale = expect.abs().max(1.0);
        assert!(
            (got - expect).abs() <= tol * scale,
            "{got} vs {expect} (tol {tol})"
        );
    }

    #[test]
    fn single_layer_matches_the_whitney_block() {
        let fc = 4000.0;
        let fy = 60_000.0;
        let as_ = 0.93;
        let d = 20.0;
        let lw = 22.0;
        let slices = vec![ConcreteSlice {
            x0: 0.0,
            x1: lw,
            t: 12.0,
        }];
        let bars = vec![BarAt {
            x: d,
            area: as_,
            fy,
        }];
        let s = section_at(lw, fc, &slices, &bars, 0.0, &Factors::default());
        let w = phi_mn_rect(RectSection {
            b: 12.0,
            d,
            as_,
            fc,
            fy,
            pu: 0.0,
        });
        assert!(s.from_start.equilibrated);
        close(s.from_start.mn_lb_in, w.mn * 12.0, 1e-3);
        close(s.from_start.phi, w.phi, 1e-3);
        let po = 0.85 * fc * (12.0 * lw - as_) + fy * as_;
        close(s.po, po, 1e-9);
    }

    #[test]
    fn pure_compression_above_po_does_not_equilibrate() {
        let slices = vec![ConcreteSlice {
            x0: 0.0,
            x1: 12.0,
            t: 12.0,
        }];
        let bars = vec![BarAt {
            x: 2.0,
            area: 1.0,
            fy: 60_000.0,
        }];
        let s = section_at(12.0, 4000.0, &slices, &bars, 1.0e9, &Factors::default());
        assert!(!s.from_start.equilibrated);
    }

    #[test]
    fn alpha_and_shear_follow_the_wall_equation() {
        assert_eq!(alpha_c(1.0), 3.0);
        assert_eq!(alpha_c(1.5), 3.0);
        assert_eq!(alpha_c(1.75), 2.5);
        assert_eq!(alpha_c(2.0), 2.0);
        let r = shear_report(shear::ShearInput {
            hw_over_lw: 2.0,
            acv: 1000.0,
            lambda: 1.0,
            fc: 4000.0,
            rho_t: 0.0025,
            fyt: 80_000.0,
            vu: 100_000.0,
            mn: 1.0e6,
            mu: 2.0e6,
            factors: Factors::default(),
        });
        // fy counted in Vn stops at 60 ksi.
        assert_eq!(r.fy_used, 60_000.0);
        let expect = 1000.0 * (2.0 * 4000.0_f64.sqrt() + 150.0);
        close(r.vn_formula, expect, 1e-9);
        close(r.vn_cap, 8.0 * 1000.0 * 4000.0_f64.sqrt(), 1e-9);
        // V at Mn is Vu * Mn/Mu = 50 kip, below Vn, so φ stays 0.75.
        assert_eq!(r.phi, 0.75);
        close(r.ratio, 100_000.0 / (0.75 * expect), 1e-6);
    }

    #[test]
    fn shear_phi_drops_when_flexure_is_not_reached() {
        let r = shear_report(shear::ShearInput {
            hw_over_lw: 2.0,
            acv: 100.0,
            lambda: 1.0,
            fc: 4000.0,
            rho_t: 0.0025,
            fyt: 60_000.0,
            vu: 20_000.0,
            mn: 5_000.0,
            mu: 1_000.0,
            factors: Factors::default(),
        });
        // V at Mn = 20_000 * 5 = 100_000 > Vn, so φ = 0.60.
        assert!(r.vn < r.v_at_mn);
        assert_eq!(r.phi, 0.60);
    }

    #[test]
    fn table_11_6_splits_directions() {
        assert_eq!(rho_table_11_6(Bar::N5, 60_000.0), (0.0012, 0.0020));
        assert_eq!(rho_table_11_6(Bar::N6, 60_000.0), (0.0015, 0.0025));
        assert_eq!(rho_table_11_6(Bar::N4, 40_000.0), (0.0015, 0.0025));
    }

    #[test]
    fn confinement_ash_matches_the_two_limits() {
        let a = ash_over_s(5000.0, 60_000.0, 288.0, 236.25, 10.5, &Factors::default());
        let first = 0.3 * (5000.0_f64 / 60_000.0) * (288.0 / 236.25 - 1.0) * 10.5;
        let second = 0.09 * (5000.0_f64 / 60_000.0) * 10.5;
        close(a, first.max(second), 1e-9);
        assert_eq!(so(14.0), 4.0);
        assert_eq!(so(8.0), 6.0);
        assert_eq!(so(2.0), 6.0);
    }

    #[test]
    fn symmetric_wall_has_the_same_strength_each_way() {
        let p = WallProblem {
            lw_in: 120.0,
            tw_in: 10.0,
            hw_in: 240.0,
            hu_in: 120.0,
            cover_in: 0.75,
            fc_psi: 5000.0,
            fy_psi: 60_000.0,
            fyt_psi: 60_000.0,
            lambda: 1.0,
            curtains: 2,
            vertical_bar: Bar::N5,
            vertical_spacing_in: 12.0,
            horizontal_bar: Bar::N5,
            horizontal_spacing_in: 12.0,
            left: EndBars {
                length_in: 16.0,
                thickness_in: 0.0,
                count: 4,
                bar: Bar::N8,
            },
            right: EndBars {
                length_in: 16.0,
                thickness_in: 0.0,
                count: 4,
                bar: Bar::N8,
            },
            tie_bar: Bar::N4,
            tie_spacing_in: 4.0,
            legs_through_thickness: 2,
            legs_along_length: 3,
            hx_in: 6.0,
            confinement_in: 120.0,
            drift: Some(0.01),
            factors: Factors::default(),
            demands: vec![Demand {
                name: "E".into(),
                pu_lb: 200_000.0,
                mu_lb_in: 4_000.0 * 12_000.0,
                vu_lb: 150_000.0,
            }],
        };
        let a = evaluate(&p).unwrap();
        let c = &a.combos[0];
        assert!(c.section.from_start.equilibrated);
        close(
            c.section.from_start.mn_lb_in,
            c.section.from_end.mn_lb_in,
            1e-6,
        );
        // The neutral axis sits where φPn = Pu (the interaction diagram).
        close(
            c.section.from_start.phi * c.section.from_start.pn,
            200_000.0,
            1e-4,
        );
        // The drawn interaction diagram passes through that point.
        let curve = interaction(p.fc_psi, &a.slices, &a.bars, &Factors::default());
        let m_at = curve
            .windows(2)
            .find(|w| (w[0].1 - 200_000.0) * (w[1].1 - 200_000.0) <= 0.0 && w[0].1 != w[1].1)
            .map(|w| w[0].0 + (w[1].0 - w[0].0) * (200_000.0 - w[0].1) / (w[1].1 - w[0].1))
            .unwrap();
        close(m_at, c.section.from_start.phi_mn_lb_in, 0.03);
        assert!(a.rho_l > 0.0025 && a.rho_t > 0.0025);
        assert!(c.flexure_ratio.is_finite() && c.shear.ratio.is_finite());
    }

    #[test]
    fn displacement_limit_carries_the_1_5_factor_and_the_floor() {
        // ℓw / (600 · 1.5 · 0.01) for a 20 ft wall.
        close(displacement_c_limit(240.0, 0.01, &Factors::default()), 240.0 / 9.0, 1e-12);
        // δu/hw below 0.005 is raised to 0.005.
        close(
            displacement_c_limit(240.0, 0.001, &Factors::default()),
            displacement_c_limit(240.0, 0.005, &Factors::default()),
            1e-12,
        );
        close(drift_width(24.0, 240.0), 12.0, 1e-12);
        // A deep c on a thin wall bottoms out at 0.015.
        assert_eq!(drift_capacity(240.0, 6.0, 30.0, 0.0, 4000.0, 1440.0), 0.015);
        let thick = drift_capacity(120.0, 24.0, 10.0, 0.0, 4000.0, 2880.0);
        close(thick, (4.0 - 0.02 - 5.0 * 10.0 / 24.0) / 100.0, 1e-12);
    }

    #[test]
    fn ordinary_tie_spacing_follows_table_18_10_6_5b() {
        let n5 = Bar::N5.dia();
        close(ordinary_tie_spacing(60_000.0, n5, true), 6.0 * n5, 1e-12);
        close(ordinary_tie_spacing(60_000.0, n5, false), 8.0 * n5, 1e-12);
        let n9 = Bar::N9.dia();
        assert_eq!(ordinary_tie_spacing(60_000.0, n9, true), 6.0);
        assert_eq!(ordinary_tie_spacing(60_000.0, n9, false), 8.0);
        close(ordinary_tie_spacing(80_000.0, n5, true), 5.0 * n5, 1e-12);
        close(ordinary_tie_spacing(100_000.0, n5, true), 4.0 * n5, 1e-12);
    }
}
