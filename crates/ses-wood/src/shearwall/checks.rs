//! End-post, anchorage, and deflection checks for wood shear walls.

use ses_check::{Check, Step, awc_confirm};

use crate::diaphragm::own::short;
use crate::section::{Nominal, SawnSection};

use super::own::{Factors, OwnValues, Post};
use super::tables::FaceCapacity;

/// ASD wind / seismic allowables after species factor; seismic zero when wind-only.
pub fn asd_face_allowables(face: &FaceCapacity, f: &Factors) -> (f64, f64, f64) {
    let vn_adj = face.vn * f.species;
    let v_wind = vn_adj / f.omega_w;
    let v_seis = if face.wind_only { 0.0 } else { vn_adj / f.omega_e };
    (vn_adj, v_wind, v_seis)
}

/// SDPWS Eq. 4.3-1, inches. `h_ft` and `b_ft` in feet; `v_plf` in plf;
/// `e_psi` and `area_in2` for the end post; `ga` in kip/in; `delta_a_in` anchorage slip.
pub fn deflection_eq_4_3_1(
    v_plf: f64,
    h_ft: f64,
    b_ft: f64,
    e_psi: f64,
    area_in2: f64,
    ga: f64,
    delta_a_in: f64,
) -> f64 {
    if b_ft <= 0.0 || e_psi <= 0.0 || area_in2 <= 0.0 {
        return f64::INFINITY;
    }
    let bending = 8.0 * v_plf * h_ft.powi(3) / (e_psi * area_in2 * b_ft);
    let shear = if ga > 0.0 {
        v_plf * h_ft / (1000.0 * ga)
    } else {
        0.0
    };
    let anchorage = h_ft * delta_a_in / b_ft;
    bending + shear + anchorage
}

pub struct EndPostInput<'a> {
    pub basis: Post,
    /// The engineer's own values, so a step names the factor it was given.
    pub given: &'a OwnValues,
    pub nominal: Nominal,
    pub plies: u32,
    pub hole_area_in2: f64,
    pub tension_lb: f64,
    pub compression_lb: f64,
}

pub struct EndPostResult {
    pub tension_capacity_lb: f64,
    pub compression_capacity_lb: f64,
    pub tension_ratio: f64,
    pub compression_ratio: f64,
    pub tension_ok: bool,
    pub compression_ok: bool,
    pub area_in2: f64,
    pub steps: Vec<Step>,
}

pub fn check_end_post(input: &EndPostInput<'_>) -> EndPostResult {
    let v = input.basis;
    let sec = SawnSection::from_nominal(input.nominal);
    let plies = input.plies.max(1) as f64;
    let area = (plies * sec.area - input.hole_area_in2).max(0.0);
    let (cd, cf) = (v.cd, v.cf_t);
    let ft_prime = v.ft * cd * v.cm_t * v.ct * cf;
    let t_cap = ft_prime * area;
    let t_ratio = if t_cap > 0.0 {
        input.tension_lb.abs() / t_cap
    } else {
        f64::INFINITY
    };
    let t_ok = t_ratio <= 1.0;

    // Compression: Cp on one ply's lesser dimension (plies not a composite section).
    let (le_d, cp) = (v.le_d, v.cp);
    let fc_prime = v.fc_star * cp;
    let o = input.given;
    // CM, Ct and CF at their usual 1.0 stay out of the line.
    let more = |list: &[(&str, bool, f64)]| -> String {
        list.iter().filter(|(_, set, _)| *set).map(|(name, _, x)| format!("{name} = {}; ", short(*x))).collect()
    };
    let more_t = more(&[("CM", o.cm_t.is_some(), v.cm_t), ("Ct", o.ct.is_some(), v.ct)]);
    let more_c = more(&[
        ("CD", o.cd.is_some(), v.cd),
        ("CM", o.cm_c.is_some(), v.cm_c),
        ("Ct", o.ct.is_some(), v.ct),
        ("CF", o.cf_c.is_some(), v.cf_c),
        ("c", o.c.is_some(), o.c.unwrap_or(super::own::SAWN_C)),
    ]);
    // Gross area of all plies for compression (no hole deduction for Cp check).
    let c_cap = fc_prime * plies * sec.area;
    let c_ratio = if c_cap > 0.0 {
        input.compression_lb.abs() / c_cap
    } else {
        f64::INFINITY
    };
    let c_ok = c_ratio <= 1.0;

    let mut steps = Vec::new();
    steps.push(Step {
        n: "6.1".into(),
        title: "End-post tension".into(),
        refs: vec![
            awc_confirm("NDS 2024 3.8", "Tension members"),
            awc_confirm("NDS 2024 Table 4A", "Reference design values and size factor"),
        ],
        formula: "Ft' = Ft CD CM Ct CF; T' = Ft' A_net".into(),
        subst: format!(
            "Ft = {:.0} psi; CD = {cd}; CF = {cf:.2}; {more_t}plies = {plies:.0}; A_net = {area:.2} in²; T = {:.0} lb",
            v.ft,
            input.tension_lb.abs()
        ),
        result: format!("T' = {t_cap:.0} lb"),
        check: Some(Check {
            ok: t_ok,
            text: format!("T / T' = {t_ratio:.2}"),
            ratio: Some(t_ratio),
        }),
        note: "Hold-down device and connection to the post are not designed.".into(),
    });
    steps.push(Step {
        n: "6.2".into(),
        title: "End-post compression".into(),
        refs: vec![awc_confirm("NDS 2024 3.7.1", "Column stability factor Cp")],
        formula: if o.cf_c.is_some() { "Fc' = Fc CD CM Ct CF Cp; C' = Fc' A_gross".into() } else { "Fc' = Fc CD CM Ct Cp; C' = Fc' A_gross".into() },
        subst: format!(
            "Fc = {:.0} psi; le/d = {le_d:.1}; Cp = {cp:.3}; {more_c}plies = {plies:.0}; C = {:.0} lb",
            v.fc,
            input.compression_lb.abs()
        ),
        result: format!("C' = {c_cap:.0} lb"),
        check: Some(Check {
            ok: c_ok,
            text: format!("C / C' = {c_ratio:.2}"),
            ratio: Some(c_ratio),
        }),
        note: "Cp uses one ply's lesser dimension; plies are not treated as a composite section.".into(),
    });

    EndPostResult {
        tension_capacity_lb: t_cap,
        compression_capacity_lb: c_cap,
        tension_ratio: t_ratio,
        compression_ratio: c_ratio,
        tension_ok: t_ok,
        compression_ok: c_ok,
        area_in2: area,
        steps,
    }
}

pub fn check_sill_anchorage(
    unit_shear_plf: f64,
    bolt_allowable_lb: Option<f64>,
    bolt_spacing_in: Option<f64>,
) -> Option<Step> {
    let (allow, spacing) = match (bolt_allowable_lb, bolt_spacing_in) {
        (Some(a), Some(s)) if a > 0.0 && s > 0.0 => (a, s),
        _ => return None,
    };
    let capacity_plf = allow * 12.0 / spacing;
    let ratio = if capacity_plf > 0.0 {
        unit_shear_plf / capacity_plf
    } else {
        f64::INFINITY
    };
    let ok = ratio <= 1.0;
    Some(Step {
        n: "6.3".into(),
        title: "Sill anchorage (entered bolt schedule)".into(),
        refs: vec![awc_confirm(
            "SDPWS 2021 4.3.6.4.1",
            "Anchorage for in-plane shear",
        )],
        formula: "v_allow = F_bolt × 12 / s".into(),
        subst: format!(
            "F_bolt = {allow:.0} lb; s = {spacing:.1} in; v = {unit_shear_plf:.1} plf; v_allow = {capacity_plf:.1} plf"
        ),
        result: format!("D/C = {ratio:.2}"),
        check: Some(Check {
            ok,
            text: format!("{unit_shear_plf:.1} / {capacity_plf:.1} = {ratio:.2}"),
            ratio: Some(ratio),
        }),
        note: "Dowel-yield equations are not run; the bolt allowable is a user entry.".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deflection_numeric_anchor() {
        // v=100 plf, h=10 ft, b=8 ft, E=1.6e6, A=5.25 (1-2x4), Ga=15, Δa=0
        // bending = 8*100*1000/(1.6e6*5.25*8) = 800000/67200000 = 0.01190
        // shear = 100*10/(1000*15) = 0.06667
        let d = deflection_eq_4_3_1(100.0, 10.0, 8.0, 1_600_000.0, 5.25, 15.0, 0.0);
        assert!((d - (0.01190476 + 0.06666667)).abs() < 1e-4);
    }

    #[test]
    fn wind_only_seismic_zero() {
        let face = FaceCapacity {
            vn: 340.0,
            ga: 6.0,
            table: "t",
            wind_only: true,
            material_kind: super::super::tables::MaterialKind::Fiberboard,
            blocked: true,
        };
        let (vn, vw, ve) = asd_face_allowables(&face, &Factors::of(&OwnValues::default(), 0.50));
        assert!((vn - 340.0).abs() < 1e-9);
        assert!((vw - 170.0).abs() < 1e-9);
        assert!(ve.abs() < 1e-12);
    }

    #[test]
    fn spf_species_cut() {
        let face = FaceCapacity {
            vn: 980.0,
            ga: 22.0,
            table: "t",
            wind_only: false,
            material_kind: super::super::tables::MaterialKind::WoodStructuralPanel,
            blocked: true,
        };
        let (vn, _, _) = asd_face_allowables(&face, &Factors::of(&OwnValues::default(), 0.42));
        assert!((vn - 980.0 * 0.92).abs() < 1e-9);
    }
}
