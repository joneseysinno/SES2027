//! ASD capacity, aspect ratio, open-front limits, deflection, chord/collector.

use ses_check::{Check, Step, awc_confirm};

use super::statics::{ChordSplice, Geometry};
use super::tables::{TableEntry, species_factor};
use crate::lumber::{Grade, Species, tension_size_factor, values};
use crate::section::{Nominal, SawnSection};

/// ASD wind capacity vn/2.0 and seismic vn/2.8 (SDPWS 2021 §4.1.4).
pub fn asd_capacities(vn: f64, g: f64) -> (f64, f64, f64) {
    let factor = species_factor(g);
    let vn_adj = vn * factor;
    (vn_adj, vn_adj / 2.0, vn_adj / 2.8)
}

/// Permanent (earth) ASD capacity: `(vn/2.8)×(CD_permanent / CD_ten_minutes)`.
///
/// SDPWS nominal unit shear is on a 10-minute basis. The AWC / PWF basis for
/// soil loads is the *seismic* nominal value times 0.281 = (0.9/1.6)/2.0.
/// SDPWS 2015 tabulated vs and vw = 1.4 vs with ΩD = 2.0 for both; SDPWS 2021
/// tabulates one vn (= the old vw) and keeps seismic ASD unchanged by using
/// ΩD = 2.8, so the old vs = vn/1.4 and the soil allowable is
/// `(vn/1.4)×0.281 = (vn/2.8)×(0.9/1.6)`. (Up to method 1.1 this used vn/2.0,
/// which is 1.4 times the PWF basis.)
pub fn earth_allowable(vn_adj: f64, cd_permanent: f64, cd_ten_minutes: f64) -> f64 {
    if cd_ten_minutes <= 0.0 {
        return 0.0;
    }
    (vn_adj / 2.8) * (cd_permanent / cd_ten_minutes)
}

/// NDS Table 2.3.2 load-duration factors used by the diaphragm.
pub fn load_duration_factors() -> Result<(f64, f64), String> {
    const NDS: &str = "NDS 2024";
    let ed = ses_codes::catalog()
        .edition(NDS)
        .ok_or_else(|| format!("{NDS} is not in the code library"))?;
    let look = |keys: &[&str]| -> Result<f64, String> {
        ed.provision("Table 2.3.2")
            .and_then(|p| p.lookups.first())
            .and_then(|l| l.value(keys, "CD"))
            .ok_or_else(|| format!("{NDS} Table 2.3.2 has no CD for {}", keys.join(" ")))
    };
    Ok((look(&["permanent"])?, look(&["ten_minutes"])?))
}

pub fn aspect_limit(blocked: bool) -> f64 {
    if blocked {
        4.0
    } else {
        3.0
    }
}

/// Backspan aspect L/W per Table 4.2.2.
pub fn check_aspect(geom: &Geometry, blocked: bool) -> Step {
    let ratio = if geom.depth_ft > 0.0 {
        geom.span_ft / geom.depth_ft
    } else {
        f64::INFINITY
    };
    let limit = aspect_limit(blocked);
    let ok = ratio <= limit + 1e-9;
    Step {
        n: "2.1".into(),
        title: "Diaphragm aspect ratio".into(),
        refs: vec![awc_confirm(
            "SDPWS 2021 Table 4.2.2",
            "Maximum diaphragm aspect ratio",
        )],
        formula: "L/W ≤ 4 (blocked) or 3 (unblocked)".into(),
        subst: format!(
            "L = {:.2} ft; W = {:.2} ft; blocked = {}",
            geom.span_ft, geom.depth_ft, blocked
        ),
        result: format!("L/W = {ratio:.2} (limit {limit:.0})",),
        check: Some(Check {
            ok,
            text: format!("L/W = {ratio:.2} ≤ {limit:.0}"),
            ratio: Some(ratio / limit),
        }),
        note: String::new(),
    }
}

pub struct OpenFrontInput {
    pub seismic_present: bool,
    pub torsionally_irregular: bool,
    pub multi_story: bool,
    /// Optional drift inputs. When any are missing, drift is not evaluated.
    pub cd: Option<f64>,
    pub ie: Option<f64>,
    pub allowable_drift_in: Option<f64>,
    pub wall_deflection_in: Option<f64>,
    pub diaphragm_deflection_in: f64,
}

pub struct OpenFrontResult {
    pub applies: bool,
    pub steps: Vec<Step>,
    pub passes: bool,
    pub governing_ratio: f64,
}

pub fn check_open_front(geom: &Geometry, input: &OpenFrontInput) -> OpenFrontResult {
    let l_prime = geom.cantilever_left_ft.max(geom.cantilever_right_ft);
    let applies = l_prime > 0.0 && input.seismic_present;
    if !applies {
        return OpenFrontResult {
            applies: false,
            steps: vec![Step {
                n: "6.1".into(),
                title: "Open-front / cantilever".into(),
                refs: vec![awc_confirm(
                    "SDPWS 2021 4.2.6.1",
                    "Open-front structures",
                )],
                formula: "—".into(),
                subst: String::new(),
                result: "No seismic cantilever; open-front limits do not apply.".into(),
                check: None,
                note: String::new(),
            }],
            passes: true,
            governing_ratio: 0.0,
        };
    }

    let mut steps = Vec::new();
    let mut gov = 0.0_f64;
    let mut passes = true;

    // L' ≤ 35 ft
    let ok_len = l_prime <= 35.0 + 1e-9;
    let ratio_len = l_prime / 35.0;
    gov = gov.max(ratio_len);
    passes &= ok_len;
    steps.push(Step {
        n: "6.1".into(),
        title: "Cantilever length limit".into(),
        refs: vec![awc_confirm(
            "SDPWS 2021 4.2.6.1",
            "Open-front cantilever length L' ≤ 35 ft",
        )],
        formula: "L' ≤ 35 ft".into(),
        subst: format!("L' = {l_prime:.2} ft"),
        result: format!("{l_prime:.2} ft"),
        check: Some(Check {
            ok: ok_len,
            text: format!("L' = {l_prime:.2} ft ≤ 35 ft"),
            ratio: Some(ratio_len),
        }),
        note: String::new(),
    });

    // L'/W' ≤ 1.5 (WSP per 4.2.8.1), or tighter if torsionally irregular
    let limit_ar = if input.torsionally_irregular {
        if input.multi_story {
            0.67
        } else {
            1.0 // confirm against printed §4.2.5.2
        }
    } else {
        1.5
    };
    let ar = if geom.depth_ft > 0.0 {
        l_prime / geom.depth_ft
    } else {
        f64::INFINITY
    };
    let ok_ar = ar <= limit_ar + 1e-9;
    gov = gov.max(ar / limit_ar);
    passes &= ok_ar;
    steps.push(Step {
        n: "6.2".into(),
        title: "Cantilever aspect ratio L'/W'".into(),
        refs: vec![
            awc_confirm(
                "SDPWS 2021 4.2.6.1",
                "Open-front L'/W' for wood structural panel sheathing",
            ),
            awc_confirm(
                "SDPWS 2021 4.2.5.2",
                "Torsionally irregular open-front aspect ratio",
            ),
        ],
        formula: format!("L'/W' ≤ {limit_ar}"),
        subst: format!(
            "L' = {l_prime:.2} ft; W' = {:.2} ft; torsionally irregular = {}; multi-story = {}",
            geom.depth_ft, input.torsionally_irregular, input.multi_story
        ),
        result: format!("L'/W' = {ar:.3}"),
        check: Some(Check {
            ok: ok_ar,
            text: format!("L'/W' = {ar:.3} ≤ {limit_ar}"),
            ratio: Some(ar / limit_ar),
        }),
        note: "Seismic open-front analysis cannot be idealized as flexible (SDPWS 4.2.6.2). Sheathing is still checked with the beam analogy. The 0.67 multi-story torsionally irregular limit should be confirmed against the printed book.".into(),
    });

    // Optional drift
    match (
        input.cd,
        input.ie,
        input.allowable_drift_in,
        input.wall_deflection_in,
    ) {
        (Some(cd), Some(ie), Some(allow), Some(dw)) if ie > 0.0 => {
            let delta = (cd * dw + cd * input.diaphragm_deflection_in) / ie;
            let ok = delta <= allow + 1e-9;
            let ratio = if allow > 0.0 { delta / allow } else { f64::INFINITY };
            gov = gov.max(ratio);
            passes &= ok;
            steps.push(Step {
                n: "6.3".into(),
                title: "Open-front story drift".into(),
                refs: vec![awc_confirm(
                    "SDPWS 2021 4.2.6.1(3)",
                    "Story drift at open-front edge",
                )],
                formula: "Δ = (Cd δ_wall + Cd δ_diaph) / Ie".into(),
                subst: format!(
                    "Cd = {cd}; δ_wall = {dw:.4} in; δ_diaph = {:.4} in; Ie = {ie}",
                    input.diaphragm_deflection_in
                ),
                result: format!("{delta:.4} in (allow {allow:.4} in)"),
                check: Some(Check {
                    ok,
                    text: format!("Δ = {delta:.4} in ≤ {allow:.4} in"),
                    ratio: Some(ratio),
                }),
                note: String::new(),
            });
        }
        _ => {
            steps.push(Step {
                n: "6.3".into(),
                title: "Open-front story drift".into(),
                refs: vec![awc_confirm(
                    "SDPWS 2021 4.2.6.1(3)",
                    "Story drift at open-front edge",
                )],
                formula: "Δ = (Cd δ_wall + Cd δ_diaph) / Ie".into(),
                subst: String::new(),
                result: "Not evaluated — enter Cd, Ie, allowable drift, and wall deflection."
                    .into(),
                check: None,
                note: "Drift is required for seismic open-front acceptance but was not checked in this run.".into(),
            });
        }
    }

    OpenFrontResult {
        applies: true,
        steps,
        passes,
        governing_ratio: gov,
    }
}

/// Three-term simple-span deflection, SDPWS Eq. 4.2-1, inches.
pub fn deflection_simple(
    v_plf: f64,
    span_ft: f64,
    depth_ft: f64,
    e_psi: f64,
    area_in2: f64,
    ga_kip_in: f64,
    splices: &[ChordSplice],
) -> f64 {
    let bending = 5.0 * v_plf * span_ft.powi(3) / (8.0 * e_psi * area_in2 * depth_ft);
    let shear = 0.25 * v_plf * span_ft / (1000.0 * ga_kip_in);
    let mut splice = 0.0;
    for s in splices {
        splice += s.x_ft * s.delta_c_in;
    }
    splice /= 2.0 * depth_ft;
    bending + shear + splice
}

/// Cantilever uniform-load deflection, Eq. 4.2-2.
pub fn deflection_cantilever_uniform(
    v_plf: f64,
    l_prime_ft: f64,
    w_prime_ft: f64,
    e_psi: f64,
    area_in2: f64,
    ga_kip_in: f64,
    splices: &[ChordSplice],
) -> f64 {
    let bending = 3.0 * v_plf * l_prime_ft.powi(3) / (e_psi * area_in2 * w_prime_ft);
    let shear = 0.5 * v_plf * l_prime_ft / (1000.0 * ga_kip_in);
    let mut splice = 0.0;
    for s in splices {
        splice += s.x_ft * s.delta_c_in;
    }
    splice /= w_prime_ft;
    bending + shear + splice
}

/// Cantilever tip-load deflection, Eq. 4.2-3.
pub fn deflection_cantilever_point(
    v_plf: f64,
    l_prime_ft: f64,
    w_prime_ft: f64,
    e_psi: f64,
    area_in2: f64,
    ga_kip_in: f64,
    splices: &[ChordSplice],
) -> f64 {
    let bending = 8.0 * v_plf * l_prime_ft.powi(3) / (e_psi * area_in2 * w_prime_ft);
    let shear = v_plf * l_prime_ft / (1000.0 * ga_kip_in);
    let mut splice = 0.0;
    for s in splices {
        splice += s.x_ft * s.delta_c_in;
    }
    splice /= w_prime_ft;
    bending + shear + splice
}

pub struct ChordCheckInput {
    pub species: Species,
    pub grade: Grade,
    pub nominal: Nominal,
    /// Optional hole area deducted from gross, in².
    pub hole_area_in2: f64,
    pub force_lb: f64,
    /// Specific gravity override; None uses the species table.
    pub g_override: Option<f64>,
    /// NDS load duration factor for this combination.
    pub cd: f64,
}

pub struct ChordCheckResult {
    pub capacity_lb: f64,
    pub ratio: f64,
    pub passes: bool,
    pub step: Step,
    pub g: f64,
    pub ft_prime: f64,
    pub area_in2: f64,
}

pub fn check_chord_or_collector(kind: &str, n: &str, input: &ChordCheckInput) -> ChordCheckResult {
    let v = values(input.species, input.grade);
    let g = input.g_override.unwrap_or(v.g);
    let sec = SawnSection::from_nominal(input.nominal);
    let area = (sec.area - input.hole_area_in2).max(0.0);
    let cf = tension_size_factor(input.nominal);
    let cd = input.cd;
    let cm = 1.0;
    let ct = 1.0;
    let ft_prime = v.ft * cd * cm * ct * cf;
    let capacity = ft_prime * area;
    let ratio = if capacity > 0.0 {
        input.force_lb.abs() / capacity
    } else {
        f64::INFINITY
    };
    let ok = ratio <= 1.0;
    ChordCheckResult {
        capacity_lb: capacity,
        ratio,
        passes: ok,
        g,
        ft_prime,
        area_in2: area,
        step: Step {
            n: n.into(),
            title: format!("{kind} gross-section tension / compression"),
            refs: vec![
                awc_confirm("NDS 2024 3.8", "Tension members"),
                awc_confirm("NDS 2024 Table 4A", "Reference design values and size factor"),
                awc_confirm("NDS 2024 Table 2.3.2", "Load duration factor"),
            ],
            formula: "Ft' = Ft CD CM Ct CF; P' = Ft' A_net".into(),
            subst: format!(
                "Ft = {:.0} psi; CD = {cd}; CF = {cf:.2}; A = {area:.2} in²; force = {:.0} lb",
                v.ft,
                input.force_lb.abs()
            ),
            result: format!("P' = {capacity:.0} lb"),
            check: Some(Check {
                ok,
                text: format!("P / P' = {ratio:.2}"),
                ratio: Some(ratio),
            }),
            note: "Cp = 1 assumed (sheathing braces the chord). Connections and net section at bolts are not designed.".into(),
        },
    }
}

/// One sheathing demand vs allowable for a named ASD combination.
pub struct SheathingDemand {
    pub label: &'static str,
    pub step_n: &'static str,
    pub v_demand_plf: f64,
    pub v_allow_plf: f64,
    pub formula: &'static str,
    pub ref_title: &'static str,
}

pub fn sheathing_capacity_step(entry: &TableEntry, g: f64) -> (Step, f64) {
    let (vn_adj, _, _) = asd_capacities(entry.vn, g);
    let factor = species_factor(g);
    (
        Step {
            n: "3.1".into(),
            title: "Nominal unit shear capacity".into(),
            refs: vec![awc_confirm(
                entry.table,
                "Nominal unit shear capacity vn and apparent stiffness Ga",
            )],
            formula: "vn,adj = vn × (1 − (0.5 − G)) for G < 0.50".into(),
            subst: format!(
                "vn = {:.0} plf; G = {g:.2}; factor = {factor:.2}; Ga = {:.1} kip/in",
                entry.vn, entry.ga
            ),
            result: format!("vn,adj = {vn_adj:.0} plf"),
            check: None,
            note: String::new(),
        },
        vn_adj,
    )
}

pub fn sheathing_demand_step(d: &SheathingDemand) -> (Step, f64, bool) {
    let r = if d.v_allow_plf > 0.0 {
        d.v_demand_plf / d.v_allow_plf
    } else if d.v_demand_plf > 0.0 {
        f64::INFINITY
    } else {
        0.0
    };
    let ok = d.v_demand_plf <= 0.0 || r <= 1.0;
    (
        Step {
            n: d.step_n.into(),
            title: format!("{} unit shear (ASD)", d.label),
            refs: vec![awc_confirm("SDPWS 2021 4.1.4", d.ref_title)],
            formula: d.formula.into(),
            subst: format!(
                "v_demand = {:.1} plf; v_allow = {:.1} plf",
                d.v_demand_plf, d.v_allow_plf
            ),
            result: format!("D/C = {r:.2}"),
            check: Some(Check {
                ok,
                text: format!(
                    "{:.1} / {:.1} = {r:.2}",
                    d.v_demand_plf, d.v_allow_plf
                ),
                ratio: Some(r),
            }),
            note: String::new(),
        },
        r,
        ok,
    )
}

#[allow(dead_code)] // kept for callers that want the wind+seismic pair in one shot
pub fn sheathing_steps(
    entry: &TableEntry,
    g: f64,
    v_wind_plf: f64,
    v_seis_plf: f64,
) -> (Vec<Step>, f64, bool) {
    let (cap_step, vn_adj) = sheathing_capacity_step(entry, g);
    let (_, v_wind_allow, v_seis_allow) = asd_capacities(entry.vn, g);
    let _ = vn_adj;
    let mut steps = vec![cap_step];
    let (sw, r_w, ok_w) = sheathing_demand_step(&SheathingDemand {
        label: "Wind",
        step_n: "3.2",
        v_demand_plf: v_wind_plf,
        v_allow_plf: v_wind_allow,
        formula: "v_allow,wind = vn,adj / 2.0; demand from 0.6W",
        ref_title: "ASD reduction factor 2.0 for wind",
    });
    steps.push(sw);
    let (se, r_e, ok_e) = sheathing_demand_step(&SheathingDemand {
        label: "Seismic",
        step_n: "3.3",
        v_demand_plf: v_seis_plf,
        v_allow_plf: v_seis_allow,
        formula: "v_allow,seis = vn,adj / 2.8; demand from 0.7E",
        ref_title: "ASD reduction factor 2.8 for seismic",
    });
    steps.push(se);
    (steps, r_w.max(r_e), ok_w && ok_e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diaphragm::statics::Geometry;

    #[test]
    fn aspect_over_four_fails_blocked() {
        let geom = Geometry {
            depth_ft: 10.0,
            span_ft: 40.1,
            cantilever_left_ft: 0.0,
            cantilever_right_ft: 0.0,
        };
        let s = check_aspect(&geom, true);
        assert!(!s.check.unwrap().ok);
    }

    #[test]
    fn cantilever_36_ft_fails() {
        let geom = Geometry {
            depth_ft: 40.0,
            span_ft: 20.0,
            cantilever_left_ft: 0.0,
            cantilever_right_ft: 36.0,
        };
        let r = check_open_front(
            &geom,
            &OpenFrontInput {
                seismic_present: true,
                torsionally_irregular: false,
                multi_story: false,
                cd: None,
                ie: None,
                allowable_drift_in: None,
                wall_deflection_in: None,
                diaphragm_deflection_in: 0.0,
            },
        );
        assert!(!r.passes);
    }

    #[test]
    fn eq_4_2_1_hand_plugin() {
        // v=200, L=40, W=30, E=1.7e6, A=5.25 (2x6), Ga=25, no splices
        let d = deflection_simple(200.0, 40.0, 30.0, 1_700_000.0, 5.25, 25.0, &[]);
        let bending = 5.0 * 200.0 * 40.0_f64.powi(3) / (8.0 * 1_700_000.0 * 5.25 * 30.0);
        let shear = 0.25 * 200.0 * 40.0 / (1000.0 * 25.0);
        assert!((d - (bending + shear)).abs() < 1e-12);
    }

    #[test]
    fn eq_4_2_2_hand_plugin() {
        let d = deflection_cantilever_uniform(180.0, 12.0, 40.0, 1_700_000.0, 5.25, 25.0, &[]);
        let bending = 3.0 * 180.0 * 12.0_f64.powi(3) / (1_700_000.0 * 5.25 * 40.0);
        let shear = 0.5 * 180.0 * 12.0 / (1000.0 * 25.0);
        assert!((d - (bending + shear)).abs() < 1e-12);
    }
}
