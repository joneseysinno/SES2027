//! Special boundary elements (ACI 318-19 18.10.6, confinement from 18.7.5).

use crate::rebar::Bar;

use super::checks::development_length;
use super::demand_ratio;
use super::own::Factors;
use super::section::SectionStrength;

/// One end of the wall, after the web thickness has been applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundaryEnd {
    pub length: f64,
    pub thickness: f64,
    pub count: u32,
    pub bar: Bar,
}

pub struct BoundaryInput<'a> {
    pub lw: f64,
    pub hw_over_lw: f64,
    pub hu: f64,
    pub fc: f64,
    pub fy: f64,
    pub fyt: f64,
    pub cover: f64,
    pub drift: Option<f64>,
    pub pu: f64,
    pub mu: f64,
    pub vu: f64,
    pub section: &'a SectionStrength,
    pub left: BoundaryEnd,
    pub right: BoundaryEnd,
    pub tie: Bar,
    pub tie_spacing: f64,
    pub legs_through: u32,
    pub legs_along: u32,
    pub hx: f64,
    pub confinement: f64,
    pub vertical_db: f64,
    pub horizontal_bar: Bar,
    pub horizontal_spacing: f64,
    pub lambda: f64,
    /// ℓw × tw, in². Used by Eq. 18.10.6.2b and the 18.10.6.5(b) hook trigger.
    pub acv: f64,
    pub factors: Factors,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoundaryMethod {
    /// 18.10.6.2. `delta` is δu/hw, not taken below 0.005. `c_limit` is
    /// ℓw / (600 · 1.5 δu/hw): a special element is required where c reaches it.
    Displacement { delta: f64, c_limit: f64 },
    /// 18.10.6.3. Stresses are psi on the gross section.
    Stress {
        sigma: f64,
        sigma_need: f64,
        sigma_stop: f64,
    },
}

/// What the edge of the wall needs, in the order 18.10.6 asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeNeed {
    /// 18.10.6.2 or 18.10.6.3 triggered: 18.10.6.4 detailing.
    Special,
    /// Not triggered, but ρ at an end exceeds 400/fy: 18.10.6.5(a) ties.
    Ordinary,
    /// Not triggered and ρ at both ends is at most 400/fy: no boundary ties.
    None,
}

/// 18.10.6.2(b): when the displacement check requires a special element,
/// either the width satisfies (ii) or the drift capacity satisfies (iii).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriftCapacity {
    /// √(0.025 c ℓw), in.
    pub width_req: f64,
    /// The thinner end, in.
    pub width: f64,
    /// δc/hw from Eq. 18.10.6.2b, not taken below 0.015.
    pub capacity: f64,
    /// 1.5 δu/hw.
    pub demand: f64,
    /// The smaller of the two ratios: either path satisfies the provision.
    pub ratio: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EndReport {
    pub c: f64,
    pub length_req: f64,
    pub length_prov: f64,
    pub length_ratio: f64,
    pub thickness: f64,
    pub thickness_req: f64,
    pub thickness_ratio: f64,
    pub rho: f64,
    pub ash_ratio: f64,
    pub spacing_ratio: f64,
    /// The tie spacing this end is held to, in. Zero when no ties are needed.
    pub spacing_max: f64,
    pub hx_ratio: f64,
    pub hx_max: f64,
    pub core_length: f64,
    pub confinement: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BoundaryReport {
    pub method: BoundaryMethod,
    pub required: bool,
    /// 18.10.6.5: special elements are not required, but ρ at an end exceeds 400/fy.
    pub ordinary: bool,
    pub need: EdgeNeed,
    /// The larger neutral axis depth of the two directions, in.
    pub c_max: f64,
    /// 400/fy.
    pub rho_limit: f64,
    /// 18.10.6.4: b ≥ 12 in where hw/ℓw ≥ 2 and c/ℓw ≥ 3/8.
    pub twelve_inch: bool,
    /// 18.10.6.2(b), present when the displacement check requires the element.
    pub drift_capacity: Option<DriftCapacity>,
    /// 18.10.6.5(b): Vu ≥ λ √f′c Acv, so horizontal bars at an edge without a
    /// special element need a standard hook on the edge bars, or U-stirrups.
    pub edge_hooks: bool,
    pub height_req: f64,
    pub height_ratio: f64,
    pub ends: [EndReport; 2],
    pub ld: f64,
    /// ℓd over the shorter confined core, when a special boundary element is required.
    pub development_ratio: f64,
    pub ratio: f64,
}

/// ℓw / (600 · 1.5 δu/hw), with δu/hw not below 0.005 (Eq. 18.10.6.2a).
pub fn displacement_c_limit(lw: f64, drift: f64, f: &Factors) -> f64 {
    let delta = drift.max(f.delta_min);
    lw / (f.c_over * f.drift_x * delta)
}

/// Eq. 18.10.6.2b: δc/hw, not taken below 0.015. `ve` is the shear at the
/// section; the sheet uses Vu.
pub fn drift_capacity(lw: f64, b: f64, c: f64, ve: f64, fc: f64, acv: f64) -> f64 {
    if b <= 0.0 || fc <= 0.0 || acv <= 0.0 {
        return 0.015;
    }
    let v = ve.abs() / (8.0 * fc.sqrt() * acv);
    ((4.0 - 1.0 / 50.0 - (lw / b) * (c / b) - v) / 100.0).max(0.015)
}

/// Least width of the compression zone that 18.10.6.2(b)(ii) accepts, in.
pub fn drift_width(c: f64, lw: f64) -> f64 {
    (0.025 * c.max(0.0) * lw.max(0.0)).sqrt()
}

/// Table 18.10.6.5(b): the most a boundary tie may be spaced at an edge that
/// does not need a special element. `near` is the region within max(ℓw,
/// Mu/4Vu) of the critical section. `db` is the smallest primary bar.
pub fn ordinary_tie_spacing(fy: f64, db: f64, near: bool) -> f64 {
    let (n_db, cap) = match (fy <= 60_000.0 + 1e-6, fy <= 80_000.0 + 1e-6, near) {
        (true, _, true) => (6.0, 6.0),
        (true, _, false) => (8.0, 8.0),
        (false, true, true) => (5.0, 6.0),
        (false, true, false) => (6.0, 6.0),
        (false, false, true) => (4.0, 6.0),
        (false, false, false) => (6.0, 6.0),
    };
    (n_db * db).min(cap)
}

pub fn boundary_report(i: BoundaryInput<'_>) -> BoundaryReport {
    let f = i.factors;
    let c_start = if i.section.from_start.equilibrated {
        i.section.from_start.c_nominal
    } else {
        0.0
    };
    let c_end = if i.section.from_end.equilibrated {
        i.section.from_end.c_nominal
    } else {
        0.0
    };
    let c_max = c_start.max(c_end);
    let displacement = i.hw_over_lw >= 2.0 - 1e-9 && i.drift.is_some();
    let (method, required) = if displacement {
        let delta = i.drift.unwrap_or(0.0).max(f.delta_min);
        let c_limit = displacement_c_limit(i.lw, delta, &f);
        let required = c_max + 1e-6 >= c_limit;
        (BoundaryMethod::Displacement { delta, c_limit }, required)
    } else {
        let (sigma, need, stop) = extreme_stress(i.pu, i.mu, i.fc, i.lw, i.section, f.sigma);
        let required = sigma > need + 1e-6;
        (
            BoundaryMethod::Stress {
                sigma,
                sigma_need: need,
                sigma_stop: stop,
            },
            required,
        )
    };

    let rho_limit = if let Some(r) = f.rho_edge {
        r
    } else if i.fy > 0.0 {
        400.0 / i.fy
    } else {
        f64::INFINITY
    };
    let rho_left = end_rho(&i.left);
    let rho_right = end_rho(&i.right);
    let ordinary = !required && (rho_left > rho_limit || rho_right > rho_limit);
    let need = if required {
        EdgeNeed::Special
    } else if ordinary {
        EdgeNeed::Ordinary
    } else {
        EdgeNeed::None
    };

    let twelve_inch = required && i.hw_over_lw >= 2.0 - 1e-9 && c_max >= 0.375 * i.lw - 1e-9;
    let mut b_min = if i.hu > 0.0 { i.hu / 16.0 } else { 0.0 };
    if twelve_inch {
        b_min = b_min.max(12.0);
    }
    let b_min = f.b.unwrap_or(b_min);
    let height_req = if let Some(h) = f.zone {
        h
    } else if i.vu > 1.0 {
        i.lw.max(i.mu / (4.0 * i.vu))
    } else {
        i.lw
    };
    let height_ratio = if required {
        demand_ratio(height_req, i.confinement)
    } else {
        0.0
    };

    let left = end_report(&i, &i.left, c_start, need, b_min, rho_left, rho_limit);
    let right = end_report(&i, &i.right, c_end, need, b_min, rho_right, rho_limit);

    let drift_capacity = match method {
        BoundaryMethod::Displacement { delta, .. } if required => {
            let width = left.thickness.min(right.thickness);
            let width_req = drift_width(c_max, i.lw);
            let capacity = drift_capacity(i.lw, width, c_max, i.vu, i.fc, i.acv);
            let demand = f.drift_x * delta;
            let ratio = demand_ratio(width_req, width).min(demand_ratio(demand, capacity));
            Some(DriftCapacity {
                width_req,
                width,
                capacity,
                demand,
                ratio,
            })
        }
        _ => None,
    };
    let root = i.fc.max(0.0).sqrt();
    let edge_hooks = !required && i.vu >= i.lambda * root * i.acv - 1e-6;

    let ld = f.ld.unwrap_or_else(|| development_length(i.fyt, i.lambda, i.fc, i.horizontal_bar, i.horizontal_spacing, i.cover));
    let core = if required {
        [left.core_length, right.core_length]
            .into_iter()
            .fold(f64::MAX, f64::min)
    } else {
        0.0
    };
    let development_ratio = if required {
        demand_ratio(ld, core)
    } else {
        0.0
    };

    let ratio = [
        height_ratio,
        left.length_ratio,
        right.length_ratio,
        left.thickness_ratio,
        right.thickness_ratio,
        left.ash_ratio,
        right.ash_ratio,
        left.spacing_ratio,
        right.spacing_ratio,
        left.hx_ratio,
        right.hx_ratio,
        drift_capacity.map(|d| d.ratio).unwrap_or(0.0),
    ]
    .into_iter()
    .fold(0.0_f64, f64::max);

    BoundaryReport {
        method,
        required,
        ordinary,
        need,
        c_max,
        rho_limit,
        twelve_inch,
        drift_capacity,
        edge_hooks,
        height_req,
        height_ratio,
        ends: [left, right],
        ld: if ld.is_finite() { ld } else { 1e99 },
        development_ratio,
        ratio,
    }
}

fn extreme_stress(
    pu: f64,
    mu: f64,
    fc: f64,
    lw: f64,
    section: &SectionStrength,
    need: f64,
) -> (f64, f64, f64) {
    let y = section.xg.max(lw - section.xg);
    let sigma = if section.ag > 0.0 && section.ig > 0.0 {
        pu / section.ag + mu.abs() * y / section.ig
    } else {
        0.0
    };
    (sigma, need * fc, 0.75 * need * fc)
}

fn end_rho(end: &BoundaryEnd) -> f64 {
    let area = end.length * end.thickness;
    if area <= 0.0 {
        0.0
    } else {
        end.count as f64 * end.bar.area() / area
    }
}

fn end_report(
    i: &BoundaryInput<'_>,
    end: &BoundaryEnd,
    c: f64,
    need: EdgeNeed,
    b_min: f64,
    rho: f64,
    rho_limit: f64,
) -> EndReport {
    let special = need == EdgeNeed::Special;
    // 18.10.6.5(a) ties run over the 18.10.6.4(a) length too.
    let this_ordinary = need == EdgeNeed::Ordinary && rho > rho_limit;
    let length_req = if special || this_ordinary {
        i.factors.be.unwrap_or((c - 0.1 * i.lw).max(c / 2.0).max(0.0))
    } else {
        0.0
    };
    // At an ordinary edge the length is how far the ties run, a detailing
    // extent reported on the sheet, not a check on the entered zone.
    let length_ratio = if special {
        demand_ratio(length_req, end.length)
    } else {
        0.0
    };
    let thickness_req = if special { b_min } else { 0.0 };
    let thickness_ratio = if special && b_min > 0.0 {
        demand_ratio(b_min, end.thickness)
    } else {
        0.0
    };
    let (ash_ratio, spacing_ratio, spacing_max, hx_ratio, hx_max, core) = if special {
        confinement(i, end)
    } else if this_ordinary {
        ordinary_ties(i, end)
    } else {
        (
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            (end.length - 2.0 * i.cover).max(0.0),
        )
    };
    EndReport {
        c,
        length_req,
        length_prov: end.length,
        length_ratio,
        thickness: end.thickness,
        thickness_req,
        thickness_ratio,
        rho,
        ash_ratio,
        spacing_ratio,
        spacing_max,
        hx_ratio,
        hx_max,
        core_length: core,
        confinement: special || this_ordinary,
    }
}

/// The smallest primary bar at this end, or the web bar when the end has none.
fn end_db(i: &BoundaryInput<'_>, end: &BoundaryEnd) -> f64 {
    if end.count > 0 {
        end.bar.dia()
    } else {
        i.vertical_db
    }
}

/// 18.10.6.5(a): hoops or crossties per 18.7.5.2(a)-(e), so hx ≤ 14 in,
/// spaced per Table 18.10.6.5(b). No Ash is required at an ordinary edge.
fn ordinary_ties(i: &BoundaryInput<'_>, end: &BoundaryEnd) -> (f64, f64, f64, f64, f64, f64) {
    let core = (end.length - 2.0 * i.cover).max(0.0);
    let s_max = i.factors.s_tie.unwrap_or_else(|| ordinary_tie_spacing(i.fy, end_db(i, end), true));
    let hx_max = i.factors.hx_max.unwrap_or(14.0);
    let no_ties = i.tie_spacing <= 0.0 || (i.legs_through == 0 && i.legs_along == 0);
    let spacing_ratio = if no_ties {
        super::finite(f64::INFINITY)
    } else {
        demand_ratio(i.tie_spacing, s_max)
    };
    let hx_ratio = demand_ratio(i.hx, hx_max);
    (0.0, spacing_ratio, s_max, hx_ratio, hx_max, core)
}

fn confinement(i: &BoundaryInput<'_>, end: &BoundaryEnd) -> (f64, f64, f64, f64, f64, f64) {
    let bc_l = end.length - 2.0 * i.cover;
    let bc_t = end.thickness - 2.0 * i.cover;
    if bc_l <= 0.0 || bc_t <= 0.0 || i.fyt <= 0.0 || i.tie_spacing <= 0.0 {
        return (
            super::finite(f64::INFINITY),
            super::finite(f64::INFINITY),
            0.0,
            super::finite(f64::INFINITY),
            0.0,
            0.0,
        );
    }
    let ag = end.length * end.thickness;
    let ach = bc_l * bc_t;
    let req = |bc: f64| ash_over_s(i.fc, i.fyt, ag, ach, bc, &i.factors);
    let ab = i.tie.area();
    let prov_t = i.legs_through.max(0) as f64 * ab / i.tie_spacing;
    let prov_l = i.legs_along.max(0) as f64 * ab / i.tie_spacing;
    let ash_ratio = demand_ratio(req(bc_t), prov_t).max(demand_ratio(req(bc_l), prov_l));
    // Web bars are placed between the two boundary zones, so the bars inside
    // this zone are the end bars. 6db uses that diameter.
    let db = end_db(i, end);
    let least = end.length.min(end.thickness);
    let s_max = i.factors.s_tie.unwrap_or((least / 3.0).min(6.0 * db).min(so(i.hx)));
    let spacing_ratio = demand_ratio(i.tie_spacing, s_max);
    let hx_max = i.factors.hx_max.unwrap_or(14.0_f64.min(2.0 * end.thickness / 3.0));
    let hx_ratio = demand_ratio(i.hx, hx_max);
    (ash_ratio, spacing_ratio, s_max, hx_ratio, hx_max, bc_l)
}

/// The greater of the two confinement expressions, Ash/s.
pub fn ash_over_s(fc: f64, fyt: f64, ag: f64, ach: f64, bc: f64, f: &Factors) -> f64 {
    if fyt <= 0.0 || ach <= 0.0 || bc <= 0.0 {
        return f64::INFINITY;
    }
    let ratio = (fc / fyt) * bc;
    let from_area = if ag > ach {
        f.ash_area * (ag / ach - 1.0) * ratio
    } else {
        0.0
    };
    from_area.max(f.ash_min * ratio)
}

/// so from 18.7.5.3, inches, held between 4 and 6.
pub fn so(hx: f64) -> f64 {
    (4.0 + (14.0 - hx) / 3.0).clamp(4.0, 6.0)
}
