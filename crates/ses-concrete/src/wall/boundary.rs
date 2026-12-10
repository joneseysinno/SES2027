//! Special boundary elements (ACI 318-19 18.10.6, confinement from 18.7.5).

use crate::rebar::Bar;

use super::checks::development_length;
use super::demand_ratio;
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
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoundaryMethod {
    /// 18.10.6.2. `delta` is δu/hw, not taken below 0.005.
    Displacement { delta: f64, c_limit: f64 },
    /// 18.10.6.3. Stresses are psi on the gross section.
    Stress {
        sigma: f64,
        sigma_need: f64,
        sigma_stop: f64,
    },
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
    pub hx_ratio: f64,
    pub core_length: f64,
    pub confinement: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BoundaryReport {
    pub method: BoundaryMethod,
    pub required: bool,
    /// 18.10.6.5: special elements are not required, but ρ at an end exceeds 400/fy.
    pub ordinary: bool,
    pub height_req: f64,
    pub height_ratio: f64,
    pub ends: [EndReport; 2],
    pub ld: f64,
    /// ℓd over the shorter confined core, when a special boundary element is required.
    pub development_ratio: f64,
    pub ratio: f64,
}

pub fn boundary_report(i: BoundaryInput<'_>) -> BoundaryReport {
    let c_start = if i.section.from_start.equilibrated {
        i.section.from_start.c
    } else {
        0.0
    };
    let c_end = if i.section.from_end.equilibrated {
        i.section.from_end.c
    } else {
        0.0
    };
    let c_max = c_start.max(c_end);
    let (method, required) = if i.hw_over_lw >= 2.0 - 1e-9 && i.drift.is_some() {
        let delta = i.drift.unwrap_or(0.0).max(0.005);
        let c_limit = if delta > 0.0 {
            i.lw / (600.0 * delta)
        } else {
            f64::INFINITY
        };
        let required = c_max + 1e-6 >= c_limit;
        (BoundaryMethod::Displacement { delta, c_limit }, required)
    } else {
        let (sigma, need, stop) = extreme_stress(i.pu, i.mu, i.fc, i.lw, i.section);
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

    let rho_limit = if i.fy > 0.0 {
        400.0 / i.fy
    } else {
        f64::INFINITY
    };
    let rho_left = end_rho(&i.left);
    let rho_right = end_rho(&i.right);
    let ordinary = !required && (rho_left > rho_limit || rho_right > rho_limit);
    let confine_ends = required || ordinary;

    let b_min = if i.hu > 0.0 { i.hu / 16.0 } else { 0.0 };
    let height_req = if i.vu > 1.0 {
        i.lw.max(i.mu / (4.0 * i.vu))
    } else {
        i.lw
    };
    let height_ratio = if required {
        demand_ratio(height_req, i.confinement)
    } else {
        0.0
    };

    let left = end_report(
        &i,
        &i.left,
        c_start,
        required,
        confine_ends,
        b_min,
        rho_left,
        rho_limit,
    );
    let right = end_report(
        &i,
        &i.right,
        c_end,
        required,
        confine_ends,
        b_min,
        rho_right,
        rho_limit,
    );

    let ld = development_length(
        i.fyt,
        i.lambda,
        i.fc,
        i.horizontal_bar,
        i.horizontal_spacing,
        i.cover,
    );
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
    ]
    .into_iter()
    .fold(0.0_f64, f64::max);

    BoundaryReport {
        method,
        required,
        ordinary,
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
) -> (f64, f64, f64) {
    let y = section.xg.max(lw - section.xg);
    let sigma = if section.ag > 0.0 && section.ig > 0.0 {
        pu / section.ag + mu.abs() * y / section.ig
    } else {
        0.0
    };
    (sigma, 0.2 * fc, 0.15 * fc)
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
    special: bool,
    confine: bool,
    b_min: f64,
    rho: f64,
    rho_limit: f64,
) -> EndReport {
    let length_req = if special {
        (c - 0.1 * i.lw).max(c / 2.0).max(0.0)
    } else {
        0.0
    };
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
    let this_confine = if special {
        true
    } else {
        confine && rho > rho_limit
    };
    let (ash_ratio, spacing_ratio, hx_ratio, core) = if this_confine {
        confinement(i, end)
    } else {
        (0.0, 0.0, 0.0, (end.length - 2.0 * i.cover).max(0.0))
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
        hx_ratio,
        core_length: core,
        confinement: this_confine,
    }
}

fn confinement(i: &BoundaryInput<'_>, end: &BoundaryEnd) -> (f64, f64, f64, f64) {
    let bc_l = end.length - 2.0 * i.cover;
    let bc_t = end.thickness - 2.0 * i.cover;
    if bc_l <= 0.0 || bc_t <= 0.0 || i.fyt <= 0.0 || i.tie_spacing <= 0.0 {
        return (
            super::finite(f64::INFINITY),
            super::finite(f64::INFINITY),
            super::finite(f64::INFINITY),
            0.0,
        );
    }
    let ag = end.length * end.thickness;
    let ach = bc_l * bc_t;
    let req = |bc: f64| ash_over_s(i.fc, i.fyt, ag, ach, bc);
    let ab = i.tie.area();
    let prov_t = i.legs_through.max(0) as f64 * ab / i.tie_spacing;
    let prov_l = i.legs_along.max(0) as f64 * ab / i.tie_spacing;
    let ash_ratio = demand_ratio(req(bc_t), prov_t).max(demand_ratio(req(bc_l), prov_l));
    // Web bars are placed between the two boundary zones, so the bars inside
    // this zone are the end bars. 6db uses that diameter.
    let db = if end.count > 0 {
        end.bar.dia()
    } else {
        i.vertical_db
    };
    let least = end.length.min(end.thickness);
    let s_max = (least / 3.0).min(6.0 * db).min(so(i.hx));
    let spacing_ratio = demand_ratio(i.tie_spacing, s_max);
    let hx_max = 14.0_f64.min(2.0 * end.thickness / 3.0);
    let hx_ratio = demand_ratio(i.hx, hx_max);
    (ash_ratio, spacing_ratio, hx_ratio, bc_l)
}

/// The greater of the two confinement expressions, Ash/s.
pub fn ash_over_s(fc: f64, fyt: f64, ag: f64, ach: f64, bc: f64) -> f64 {
    if fyt <= 0.0 || ach <= 0.0 || bc <= 0.0 {
        return f64::INFINITY;
    }
    let ratio = (fc / fyt) * bc;
    let from_area = if ag > ach {
        0.3 * (ag / ach - 1.0) * ratio
    } else {
        0.0
    };
    from_area.max(0.09 * ratio)
}

/// so from 18.7.5.3, inches, held between 4 and 6.
pub fn so(hx: f64) -> f64 {
    (4.0 + (14.0 - hx) / 3.0).clamp(4.0, 6.0)
}
