//! Wood structural panel diaphragm design per SDPWS 2021 (NDS 2024 §1.1.1.4).

mod checks;
mod statics;
mod tables;

pub use checks::{
    asd_capacities, aspect_limit, check_aspect, check_chord_or_collector, check_open_front,
    deflection_cantilever_point, deflection_cantilever_uniform, deflection_simple,
};
pub use statics::{
    ChordSplice, Geometry, LoadCaseForce, Opening, StaticsResult, WallSegment, analyze,
    collector_force, net_depth, reactions, zone_a_length_simple,
};
pub use tables::{
    CommonNail, FramingFace, LookupKey, NailSpacing, PanelCase, PanelGrade, PanelMaterial,
    PanelThickness, TableEntry, lookup, species_factor,
};

use serde::{Deserialize, Serialize};
use ses_check::{CalcError, Check, Step, awc_confirm};

use crate::lumber::{Grade, Species, values};
use crate::section::{Nominal, SawnSection};

use checks::{ChordCheckInput, OpenFrontInput, sheathing_steps};
use tables::LookupKey as Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadEntryMode {
    /// Uniform load in plf along the span.
    Plf,
    /// Uniform pressure in psf over the plan (converted as w = psf × depth).
    Psf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NailingZoneMode {
    Uniform,
    TwoZone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodDiaphragmInput {
    pub depth_ft: f64,
    pub span_ft: f64,
    #[serde(default)]
    pub cantilever_left_ft: f64,
    #[serde(default)]
    pub cantilever_right_ft: f64,

    pub load_mode: LoadEntryMode,
    /// Strength-level wind (W), psf or plf per load_mode.
    #[serde(default)]
    pub wind: f64,
    /// Strength-level seismic (E), psf or plf per load_mode.
    #[serde(default)]
    pub seismic: f64,
    #[serde(default)]
    pub tip_left_wind_lb: f64,
    #[serde(default)]
    pub tip_right_wind_lb: f64,
    #[serde(default)]
    pub tip_left_seismic_lb: f64,
    #[serde(default)]
    pub tip_right_seismic_lb: f64,

    pub panel_grade: PanelGrade,
    pub panel_material: PanelMaterial,
    pub thickness: PanelThickness,
    pub nail: CommonNail,
    pub blocked: bool,
    pub panel_case: PanelCase,
    pub framing_face: FramingFace,
    pub boundary_spacing: NailSpacing,
    #[serde(default)]
    pub high_load: bool,

    pub zone_mode: NailingZoneMode,
    /// Zone B (lighter) spacing when two-zone. Ignored for uniform.
    #[serde(default)]
    pub zone_b_spacing: Option<NailSpacing>,
    /// User-entered Zone A length from each support, ft. Checked against required.
    #[serde(default)]
    pub zone_a_length_ft: f64,

    pub framing_species: Species,
    #[serde(default)]
    pub framing_grade: Grade,
    /// Override specific gravity; None uses the species table.
    #[serde(default)]
    pub g_override: Option<f64>,

    pub chord_nominal: Nominal,
    #[serde(default)]
    pub chord_hole_area_in2: f64,
    /// Chord modulus of elasticity override, psi. None uses species E.
    #[serde(default)]
    pub chord_e_psi: Option<f64>,

    #[serde(default)]
    pub openings: Vec<Opening>,
    #[serde(default)]
    pub walls_left: Vec<WallSegment>,
    #[serde(default)]
    pub walls_right: Vec<WallSegment>,
    #[serde(default)]
    pub chord_splices: Vec<ChordSplice>,

    /// Seismic collector overstrength Ω0 (default 1.0).
    #[serde(default = "one")]
    pub omega0: f64,

    #[serde(default)]
    pub torsionally_irregular: bool,
    #[serde(default)]
    pub multi_story: bool,
    #[serde(default)]
    pub cd: Option<f64>,
    #[serde(default)]
    pub ie: Option<f64>,
    #[serde(default)]
    pub allowable_drift_in: Option<f64>,
    #[serde(default)]
    pub wall_deflection_in: Option<f64>,
}

fn one() -> f64 {
    1.0
}

impl Default for WoodDiaphragmInput {
    fn default() -> Self {
        Self {
            depth_ft: 30.0,
            span_ft: 40.0,
            cantilever_left_ft: 0.0,
            cantilever_right_ft: 0.0,
            load_mode: LoadEntryMode::Plf,
            wind: 120.0,
            seismic: 80.0,
            tip_left_wind_lb: 0.0,
            tip_right_wind_lb: 0.0,
            tip_left_seismic_lb: 0.0,
            tip_right_seismic_lb: 0.0,
            panel_grade: PanelGrade::RatedSheathing,
            panel_material: PanelMaterial::Osb,
            thickness: PanelThickness::T15_32,
            nail: CommonNail::N10d,
            blocked: true,
            panel_case: PanelCase::Case1,
            framing_face: FramingFace::TwoInch,
            boundary_spacing: NailSpacing::S6,
            high_load: false,
            zone_mode: NailingZoneMode::Uniform,
            zone_b_spacing: None,
            zone_a_length_ft: 0.0,
            framing_species: Species::DougFirLarch,
            framing_grade: Grade::No2,
            g_override: None,
            chord_nominal: Nominal::N2x6,
            chord_hole_area_in2: 0.0,
            chord_e_psi: None,
            openings: Vec::new(),
            walls_left: Vec::new(),
            walls_right: Vec::new(),
            chord_splices: Vec::new(),
            omega0: 1.0,
            torsionally_irregular: false,
            multi_story: false,
            cd: None,
            ie: None,
            allowable_drift_in: None,
            wall_deflection_in: None,
        }
    }
}

impl WoodDiaphragmInput {
    /// Simple blocked roof: 40×30 ft, 15/32 OSB 10d@6, DF-L, Case 1.
    pub fn simple_example() -> Self {
        Self::default()
    }

    /// Open-front cantilever on the right.
    pub fn open_front_example() -> Self {
        Self {
            depth_ft: 40.0,
            span_ft: 20.0,
            cantilever_right_ft: 12.0,
            wind: 100.0,
            seismic: 180.0,
            blocked: true,
            boundary_spacing: NailSpacing::S6,
            walls_left: vec![WallSegment {
                y_ft: 5.0,
                length_ft: 30.0,
            }],
            walls_right: vec![WallSegment {
                y_ft: 5.0,
                length_ft: 30.0,
            }],
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodDiaphragmResult {
    pub passes: bool,
    pub demand_capacity_ratio: f64,
    pub vn_plf: f64,
    pub ga_kip_in: f64,
    pub v_wind_plf: f64,
    pub v_seismic_plf: f64,
    pub v_allow_wind_plf: f64,
    pub v_allow_seismic_plf: f64,
    pub chord_force_lb: f64,
    pub collector_left_lb: f64,
    pub collector_right_lb: f64,
    pub deflection_simple_in: f64,
    pub deflection_cantilever_in: f64,
    pub zone_a_required_ft: f64,
    pub steps: Vec<Step>,
    pub assumptions: Vec<String>,
}

fn to_plf(mode: LoadEntryMode, value: f64, depth_ft: f64) -> f64 {
    match mode {
        LoadEntryMode::Plf => value,
        LoadEntryMode::Psf => value * depth_ft,
    }
}

pub fn evaluate(input: &WoodDiaphragmInput) -> Result<WoodDiaphragmResult, CalcError> {
    let geom = Geometry {
        depth_ft: input.depth_ft,
        span_ft: input.span_ft,
        cantilever_left_ft: input.cantilever_left_ft,
        cantilever_right_ft: input.cantilever_right_ft,
    };
    geom.validate()?;

    let w_wind = to_plf(input.load_mode, input.wind, input.depth_ft);
    let w_seis = to_plf(input.load_mode, input.seismic, input.depth_ft);

    // ASD demands: 0.6W and 0.7E on the strength-level entered loads.
    let load_wind = LoadCaseForce {
        w_plf: 0.6 * w_wind,
        tip_left_lb: 0.6 * input.tip_left_wind_lb,
        tip_right_lb: 0.6 * input.tip_right_wind_lb,
    };
    let load_seis_asd = LoadCaseForce {
        w_plf: 0.7 * w_seis,
        tip_left_lb: 0.7 * input.tip_left_seismic_lb,
        tip_right_lb: 0.7 * input.tip_right_seismic_lb,
    };
    // Strength-level seismic for deflection.
    let load_seis_str = LoadCaseForce {
        w_plf: w_seis,
        tip_left_lb: input.tip_left_seismic_lb,
        tip_right_lb: input.tip_right_seismic_lb,
    };

    let st_wind = analyze(&geom, &load_wind, &input.openings)?;
    let st_seis = analyze(&geom, &load_seis_asd, &input.openings)?;
    let st_seis_str = analyze(&geom, &load_seis_str, &input.openings)?;

    let v = values(input.framing_species, input.framing_grade);
    let g = input.g_override.unwrap_or(v.g);

    let key = Key {
        grade: input.panel_grade,
        material: input.panel_material,
        thickness: input.thickness,
        nail: input.nail,
        blocked: input.blocked,
        case: input.panel_case,
        face: input.framing_face,
        spacing: input.boundary_spacing,
        high_load: input.high_load,
    };
    let entry = lookup(key)?;
    let (vn_adj, v_allow_w, v_allow_e) = asd_capacities(entry.vn, g);

    let mut steps = Vec::new();
    let mut gov = 0.0_f64;
    let mut passes = true;

    // Geometry
    steps.push(Step {
        n: "1.1".into(),
        title: "Diaphragm geometry and ASD loads".into(),
        refs: vec![
            awc_confirm(
                "NDS 2024 1.1.1.4",
                "Diaphragm design per SDPWS",
            ),
            awc_confirm("ASCE 7-22 2.4.1", "ASD combinations 0.6W and 0.7E"),
        ],
        formula: "w_ASD,wind = 0.6 W; w_ASD,seis = 0.7 E".into(),
        subst: format!(
            "W = {w_wind:.1} plf; E = {w_seis:.1} plf; L = {:.1} ft; W_depth = {:.1} ft; cantilevers = {:.1} / {:.1} ft",
            geom.span_ft, geom.depth_ft, geom.cantilever_left_ft, geom.cantilever_right_ft
        ),
        result: format!(
            "w_wind = {:.1} plf; w_seis = {:.1} plf",
            load_wind.w_plf, load_seis_asd.w_plf
        ),
        check: None,
        note: "One load direction per run. Swap span and depth for the orthogonal direction.".into(),
    });

    steps.push(Step {
        n: "1.2".into(),
        title: "Unit shear and chord force".into(),
        refs: vec![awc_confirm(
            "SDPWS 2021 4.2",
            "Sheathed wood-frame diaphragms — beam analogy",
        )],
        formula: "v = V / b_net; T = M / W".into(),
        subst: format!(
            "Wind: V_max → v = {:.1} plf, M = {:.0} lb-ft, T = {:.0} lb; Seismic ASD: v = {:.1} plf, T = {:.0} lb",
            st_wind.v_max_plf,
            st_wind.m_max_lbft,
            st_wind.chord_force_lb,
            st_seis.v_max_plf,
            st_seis.chord_force_lb
        ),
        result: format!(
            "Governing unit shear wind {:.1} plf / seismic {:.1} plf",
            st_wind.v_max_plf, st_seis.v_max_plf
        ),
        check: None,
        note: if st_wind.opening_drag_lb > 0.0 || st_seis.opening_drag_lb > 0.0 {
            format!(
                "Opening edge drag (max): wind {:.0} lb, seismic {:.0} lb.",
                st_wind.opening_drag_lb, st_seis.opening_drag_lb
            )
        } else {
            String::new()
        },
    });

    // Aspect
    let aspect = check_aspect(&geom, input.blocked);
    if let Some(c) = &aspect.check {
        passes &= c.ok;
        gov = gov.max(c.ratio.unwrap_or(0.0));
    }
    steps.push(aspect);

    // Sheathing
    let (sheath_steps, sheath_gov, sheath_ok) =
        sheathing_steps(&entry, g, st_wind.v_max_plf, st_seis.v_max_plf);
    steps.extend(sheath_steps);
    passes &= sheath_ok;
    gov = gov.max(sheath_gov);

    // Nailing zones
    let mut zone_a_req = 0.0;
    if input.zone_mode == NailingZoneMode::TwoZone {
        let space_b = input.zone_b_spacing.unwrap_or(NailSpacing::S6);
        let key_b = Key {
            spacing: space_b,
            ..key
        };
        let entry_b = lookup(key_b)?;
        let (_, allow_w_b, allow_e_b) = asd_capacities(entry_b.vn, g);
        // Required Zone A from governing demand vs Zone B allowables.
        let need_w = zone_a_length_simple(geom.span_ft, st_wind.v_max_plf, allow_w_b);
        let need_e = zone_a_length_simple(geom.span_ft, st_seis.v_max_plf, allow_e_b);
        zone_a_req = need_w.max(need_e);
        let ok = input.zone_a_length_ft + 1e-9 >= zone_a_req;
        let ratio = if input.zone_a_length_ft > 0.0 {
            zone_a_req / input.zone_a_length_ft
        } else if zone_a_req > 0.0 {
            f64::INFINITY
        } else {
            0.0
        };
        passes &= ok;
        gov = gov.max(if zone_a_req > 0.0 { ratio.min(10.0) } else { 0.0 });
        steps.push(Step {
            n: "3.4".into(),
            title: "Nailing Zone A length".into(),
            refs: vec![awc_confirm(
                "SDPWS 2021 4.2",
                "Boundary nailing zones",
            )],
            formula: "x_A = (L/2)(1 − v_B,allow / v_max) on a triangular shear diagram".into(),
            subst: format!(
                "Zone B spacing {}; v_allow,wind = {:.1}; v_allow,seis = {:.1}; required = {:.2} ft; provided = {:.2} ft",
                space_b.label(),
                allow_w_b,
                allow_e_b,
                zone_a_req,
                input.zone_a_length_ft
            ),
            result: format!("{zone_a_req:.2} ft required"),
            check: Some(Check {
                ok,
                text: format!(
                    "provided {:.2} ft ≥ required {:.2} ft",
                    input.zone_a_length_ft, zone_a_req
                ),
                ratio: Some(ratio),
            }),
            note: "Zone A uses the tighter boundary spacing of this run; Zone B uses the lighter schedule.".into(),
        });
    }

    // Collectors
    let coll_l_w = collector_force(geom.depth_ft, st_wind.reaction_left_lb, &input.walls_left)?;
    let coll_r_w = collector_force(geom.depth_ft, st_wind.reaction_right_lb, &input.walls_right)?;
    let coll_l_e = collector_force(geom.depth_ft, st_seis.reaction_left_lb, &input.walls_left)?;
    let coll_r_e = collector_force(geom.depth_ft, st_seis.reaction_right_lb, &input.walls_right)?;
    let omega = if input.omega0.is_finite() && input.omega0 > 0.0 {
        input.omega0
    } else {
        1.0
    };
    let collector_force_lb = coll_l_w
        .max(coll_r_w)
        .max(coll_l_e * omega)
        .max(coll_r_e * omega);
    let chord_force = st_wind
        .chord_force_lb
        .max(st_seis.chord_force_lb)
        .max(st_wind.opening_drag_lb)
        .max(st_seis.opening_drag_lb);

    steps.push(Step {
        n: "4.1".into(),
        title: "Collector forces".into(),
        refs: vec![awc_confirm(
            "ASCE 7-22 12.10.2.1",
            "Collector elements and connections",
        )],
        formula: "F(y) = (R/W)·y − Σ wall share; seismic × Ω0".into(),
        subst: format!(
            "Left wind {:.0} lb / seis {:.0} lb; right wind {:.0} lb / seis {:.0} lb; Ω0 = {omega}",
            coll_l_w, coll_l_e, coll_r_w, coll_r_e
        ),
        result: format!("Governing collector force {collector_force_lb:.0} lb"),
        check: None,
        note: "ASCE 7-22 §12.10.2.1 light-frame exception is noted but not applied automatically. Enter Ω0 = 1 when the exception applies.".into(),
    });

    let chord = check_chord_or_collector(
        "Chord",
        "4.2",
        &ChordCheckInput {
            species: input.framing_species,
            grade: input.framing_grade,
            nominal: input.chord_nominal,
            hole_area_in2: input.chord_hole_area_in2,
            force_lb: chord_force,
            g_override: input.g_override,
        },
    );
    passes &= chord.passes;
    gov = gov.max(chord.ratio);
    steps.push(chord.step);

    let collector = check_chord_or_collector(
        "Collector",
        "4.3",
        &ChordCheckInput {
            species: input.framing_species,
            grade: input.framing_grade,
            nominal: input.chord_nominal,
            hole_area_in2: input.chord_hole_area_in2,
            force_lb: collector_force_lb,
            g_override: input.g_override,
        },
    );
    passes &= collector.passes;
    gov = gov.max(collector.ratio);
    steps.push(collector.step);

    // Deflection
    let e = input.chord_e_psi.unwrap_or(v.e);
    let area = SawnSection::from_nominal(input.chord_nominal).area - input.chord_hole_area_in2;
    let area = area.max(0.1);
    // Wind deflection at ASD shear; seismic at strength-level unit shear.
    let v_defl_w = st_wind.v_left_plf.max(st_wind.v_right_plf);
    let v_defl_e = st_seis_str.v_left_plf.max(st_seis_str.v_right_plf);
    let defl_simple_w = deflection_simple(
        v_defl_w,
        geom.span_ft,
        geom.depth_ft,
        e,
        area,
        entry.ga,
        &input.chord_splices,
    );
    let defl_simple_e = deflection_simple(
        v_defl_e,
        geom.span_ft,
        geom.depth_ft,
        e,
        area,
        entry.ga,
        &input.chord_splices,
    );
    let defl_simple = defl_simple_w.max(defl_simple_e);

    let mut defl_cant = 0.0_f64;
    for &(l_prime, w_asd, w_str, tip_asd, tip_str) in &[
        (
            geom.cantilever_left_ft,
            load_wind.w_plf,
            load_seis_str.w_plf,
            load_wind.tip_left_lb,
            load_seis_str.tip_left_lb,
        ),
        (
            geom.cantilever_right_ft,
            load_wind.w_plf,
            load_seis_str.w_plf,
            load_wind.tip_right_lb,
            load_seis_str.tip_right_lb,
        ),
    ] {
        if l_prime <= 0.0 {
            continue;
        }
        // Eq. 4.2-2: v = w L' / W at the support from uniform load.
        let v_u_w = w_asd * l_prime / geom.depth_ft;
        let v_u_e = w_str * l_prime / geom.depth_ft;
        defl_cant = defl_cant
            .max(deflection_cantilever_uniform(
                v_u_w,
                l_prime,
                geom.depth_ft,
                e,
                area,
                entry.ga,
                &input.chord_splices,
            ))
            .max(deflection_cantilever_uniform(
                v_u_e,
                l_prime,
                geom.depth_ft,
                e,
                area,
                entry.ga,
                &input.chord_splices,
            ));
        // Eq. 4.2-3 tip load: v = P / W.
        for &p in &[tip_asd, tip_str] {
            if p.abs() > 0.0 {
                let v_tip = p.abs() / geom.depth_ft;
                defl_cant = defl_cant.max(deflection_cantilever_point(
                    v_tip,
                    l_prime,
                    geom.depth_ft,
                    e,
                    area,
                    entry.ga,
                    &input.chord_splices,
                ));
            }
        }
    }

    steps.push(Step {
        n: "5.1".into(),
        title: "Diaphragm deflection (three-term)".into(),
        refs: vec![awc_confirm(
            "SDPWS 2021 Table 4.2.3",
            "Diaphragm deflection equations",
        )],
        formula: "Δ = 5vL³/(8EAW) + 0.25vL/(1000Ga) + Σ(xΔc)/(2W)  [Eq. 4.2-1]".into(),
        subst: format!(
            "E = {e:.0} psi; A = {area:.2} in²; Ga = {:.1}; v_wind = {v_defl_w:.1}; v_seis (strength) = {v_defl_e:.1}",
            entry.ga
        ),
        result: format!(
            "Simple-span Δ = {defl_simple:.4} in; cantilever Δ = {defl_cant:.4} in"
        ),
        check: None,
        note: "Wind deflection uses ASD unit shear (0.6W). Seismic deflection uses strength-level E. No code drift limit is applied on the simple span unless open-front drift inputs are provided.".into(),
    });

    let open = check_open_front(
        &geom,
        &OpenFrontInput {
            seismic_present: w_seis > 0.0,
            torsionally_irregular: input.torsionally_irregular,
            multi_story: input.multi_story,
            cd: input.cd,
            ie: input.ie,
            allowable_drift_in: input.allowable_drift_in,
            wall_deflection_in: input.wall_deflection_in,
            diaphragm_deflection_in: defl_cant.max(defl_simple),
        },
    );
    steps.extend(open.steps);
    if open.applies {
        passes &= open.passes;
        gov = gov.max(open.governing_ratio);
    }

    Ok(WoodDiaphragmResult {
        passes,
        demand_capacity_ratio: gov,
        vn_plf: vn_adj,
        ga_kip_in: entry.ga,
        v_wind_plf: st_wind.v_max_plf,
        v_seismic_plf: st_seis.v_max_plf,
        v_allow_wind_plf: v_allow_w,
        v_allow_seismic_plf: v_allow_e,
        chord_force_lb: chord_force,
        collector_left_lb: coll_l_w.max(coll_l_e * omega),
        collector_right_lb: coll_r_w.max(coll_r_e * omega),
        deflection_simple_in: defl_simple,
        deflection_cantilever_in: defl_cant,
        zone_a_required_ft: zone_a_req,
        steps,
        assumptions: vec![
            "Flexible-diaphragm beam analogy between two wall lines, with optional cantilevers.".into(),
            "One load direction per run; swap span and depth for the orthogonal direction.".into(),
            "ASD sheathing checks use ASCE 7-22 §2.4 factors 0.6W and 0.7E with SDPWS §4.1.4 allowables vn/2.0 (wind) and vn/2.8 (seismic).".into(),
            "Table vn and Ga values are transcribed aids and carry confirm flags until checked against the printed SDPWS.".into(),
            "Connections, net section at bolts, torsion, multi-span layouts, CLT, and lumber sheathing are not designed.".into(),
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_example_runs() {
        let r = evaluate(&WoodDiaphragmInput::simple_example()).unwrap();
        assert!(r.vn_plf > 0.0);
        assert!(r.v_allow_seismic_plf > 0.0);
        assert!(!r.steps.is_empty());
        // 40×30 ft, 120 plf W / 80 plf E → ASD 0.6W=72, 0.7E=56
        // v = wL/(2W): wind 72*40/(60)=48 plf; seis 56*40/60≈37.3 plf
        assert!((r.v_wind_plf - 48.0).abs() < 0.1);
        assert!((r.v_seismic_plf - 56.0 * 40.0 / 60.0).abs() < 0.1);
        assert!((r.vn_plf - 810.0).abs() < 1.0); // DF-L G=0.50, no species cut
        assert!((r.v_allow_seismic_plf - 810.0 / 2.8).abs() < 0.1);
        assert!(r.passes);
    }

    #[test]
    fn open_front_example_runs() {
        let r = evaluate(&WoodDiaphragmInput::open_front_example()).unwrap();
        assert!(r.deflection_cantilever_in >= 0.0);
    }
}
