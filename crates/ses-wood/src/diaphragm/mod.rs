//! Wood structural panel diaphragm design per SDPWS 2021 (NDS 2024 §1.1.1.4).

mod checks;
mod statics;
mod tables;

pub use checks::{
    asd_capacities, aspect_limit, check_aspect, check_chord_or_collector, check_open_front,
    deflection_cantilever_point, deflection_cantilever_uniform, deflection_simple, earth_allowable,
    load_duration_factors,
};
pub use statics::{
    ChordSplice, Geometry, LoadCaseForce, MultiBayResult, Opening, StaticsResult, WallLine,
    WallSegment, analyze, analyze_multi_bay, bay_geometries, collector_force, net_depth, reactions,
    zone_a_length_simple,
};
pub use tables::{
    CommonNail, FramingFace, LookupKey, NailSpacing, PanelCase, PanelGrade, PanelMaterial,
    PanelThickness, TableEntry, lookup, species_factor,
};

use serde::{Deserialize, Serialize};
use ses_check::{CalcError, Check, Step, awc_confirm};

use crate::lumber::{Grade, Species, values};
use crate::section::{Nominal, SawnSection};

use checks::{ChordCheckInput, OpenFrontInput, SheathingDemand, sheathing_capacity_step, sheathing_demand_step};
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

/// Kind of lateral line load on the diaphragm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineLoadKind {
    Wind,
    Seismic,
    Earth,
}

impl LineLoadKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wind => "Wind",
            Self::Seismic => "Seismic",
            Self::Earth => "Earth",
        }
    }
}

/// One uniform line load (and optional tip concentrations) with a load type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineLoad {
    pub kind: LineLoadKind,
    /// Strength-level intensity, psf or plf per the sheet's load_mode.
    pub intensity: f64,
    #[serde(default)]
    pub tip_left_lb: f64,
    #[serde(default)]
    pub tip_right_lb: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodDiaphragmInput {
    pub depth_ft: f64,
    /// Overall length along the load direction, ft.
    pub length_ft: f64,

    pub load_mode: LoadEntryMode,
    #[serde(default)]
    pub line_loads: Vec<LineLoad>,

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
    pub wall_lines: Vec<WallLine>,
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
            length_ft: 40.0,
            load_mode: LoadEntryMode::Plf,
            line_loads: vec![
                LineLoad {
                    kind: LineLoadKind::Wind,
                    intensity: 120.0,
                    tip_left_lb: 0.0,
                    tip_right_lb: 0.0,
                },
                LineLoad {
                    kind: LineLoadKind::Seismic,
                    intensity: 80.0,
                    tip_left_lb: 0.0,
                    tip_right_lb: 0.0,
                },
            ],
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
            wall_lines: vec![
                WallLine {
                    x_ft: 0.0,
                    segments: Vec::new(),
                },
                WallLine {
                    x_ft: 40.0,
                    segments: Vec::new(),
                },
            ],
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
            length_ft: 32.0,
            line_loads: vec![
                LineLoad {
                    kind: LineLoadKind::Wind,
                    intensity: 100.0,
                    tip_left_lb: 0.0,
                    tip_right_lb: 0.0,
                },
                LineLoad {
                    kind: LineLoadKind::Seismic,
                    intensity: 180.0,
                    tip_left_lb: 0.0,
                    tip_right_lb: 0.0,
                },
            ],
            blocked: true,
            boundary_spacing: NailSpacing::S6,
            wall_lines: vec![
                WallLine {
                    x_ft: 0.0,
                    segments: vec![WallSegment {
                        y_ft: 5.0,
                        length_ft: 30.0,
                    }],
                },
                WallLine {
                    x_ft: 20.0,
                    segments: vec![WallSegment {
                        y_ft: 5.0,
                        length_ft: 30.0,
                    }],
                },
            ],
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
    #[serde(default)]
    pub v_earth_plf: f64,
    pub v_allow_wind_plf: f64,
    pub v_allow_seismic_plf: f64,
    #[serde(default)]
    pub v_allow_earth_plf: f64,
    /// Name of the ASD combination that governed the reported D/C.
    #[serde(default)]
    pub governing_combination: String,
    pub chord_force_lb: f64,
    /// Collector force at each wall line (same order as input wall_lines), lb.
    #[serde(default)]
    pub collector_forces_lb: Vec<f64>,
    /// First wall-line collector (convenience for older summaries).
    pub collector_left_lb: f64,
    /// Last wall-line collector (convenience for older summaries).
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

fn sum_kind(input: &WoodDiaphragmInput, kind: LineLoadKind) -> LoadCaseForce {
    let mut w = 0.0;
    let mut tip_l = 0.0;
    let mut tip_r = 0.0;
    for l in &input.line_loads {
        if l.kind == kind {
            w += to_plf(input.load_mode, l.intensity, input.depth_ft);
            tip_l += l.tip_left_lb;
            tip_r += l.tip_right_lb;
        }
    }
    LoadCaseForce {
        w_plf: w,
        tip_left_lb: tip_l,
        tip_right_lb: tip_r,
    }
}

fn scale_load(load: &LoadCaseForce, factor: f64) -> LoadCaseForce {
    LoadCaseForce {
        w_plf: factor * load.w_plf,
        tip_left_lb: factor * load.tip_left_lb,
        tip_right_lb: factor * load.tip_right_lb,
    }
}

fn add_loads(a: &LoadCaseForce, b: &LoadCaseForce) -> LoadCaseForce {
    LoadCaseForce {
        w_plf: a.w_plf + b.w_plf,
        tip_left_lb: a.tip_left_lb + b.tip_left_lb,
        tip_right_lb: a.tip_right_lb + b.tip_right_lb,
    }
}

fn load_nonzero(load: &LoadCaseForce) -> bool {
    load.w_plf.abs() > 1e-12 || load.tip_left_lb.abs() > 1e-12 || load.tip_right_lb.abs() > 1e-12
}

#[derive(Clone, Copy)]
enum AllowKind {
    Wind,
    Seismic,
    Earth,
}

struct ComboSpec {
    name: &'static str,
    /// Factor on strength-level wind.
    f_w: f64,
    /// Factor on strength-level seismic.
    f_e: f64,
    /// Factor on earth (service H).
    f_h: f64,
    allow: AllowKind,
    /// Chord / collector CD for this combination (shortest duration).
    cd: f64,
    /// Apply Ω0 to the seismic share of collector force.
    omega_on_seis: bool,
}

pub fn evaluate(input: &WoodDiaphragmInput) -> Result<WoodDiaphragmResult, CalcError> {
    if input.wall_lines.len() < 2 {
        return Err(CalcError::Invalid(
            "At least two wall lines are required".into(),
        ));
    }

    let wind_str = sum_kind(input, LineLoadKind::Wind);
    let seis_str = sum_kind(input, LineLoadKind::Seismic);
    let earth_str = sum_kind(input, LineLoadKind::Earth);

    let (cd_perm, cd_short) = load_duration_factors().map_err(CalcError::Invalid)?;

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
    let v_allow_h = earth_allowable(vn_adj, cd_perm, cd_short);

    let combos = [
        ComboSpec {
            name: "0.6W",
            f_w: 0.6,
            f_e: 0.0,
            f_h: 0.0,
            allow: AllowKind::Wind,
            cd: cd_short,
            omega_on_seis: false,
        },
        ComboSpec {
            name: "0.7E",
            f_w: 0.0,
            f_e: 0.7,
            f_h: 0.0,
            allow: AllowKind::Seismic,
            cd: cd_short,
            omega_on_seis: true,
        },
        ComboSpec {
            name: "1.0H",
            f_w: 0.0,
            f_e: 0.0,
            f_h: 1.0,
            allow: AllowKind::Earth,
            cd: cd_perm,
            omega_on_seis: false,
        },
        ComboSpec {
            name: "0.6W + 1.0H",
            f_w: 0.6,
            f_e: 0.0,
            f_h: 1.0,
            allow: AllowKind::Wind,
            cd: cd_short,
            omega_on_seis: false,
        },
        ComboSpec {
            name: "0.7E + 1.0H",
            f_w: 0.0,
            f_e: 0.7,
            f_h: 1.0,
            allow: AllowKind::Seismic,
            cd: cd_short,
            omega_on_seis: true,
        },
    ];

    let omega = if input.omega0.is_finite() && input.omega0 > 0.0 {
        input.omega0
    } else {
        1.0
    };

    let mut steps = Vec::new();
    let mut gov = 0.0_f64;
    let mut passes = true;

    // Pre-compute pure-case statics for reporting and deflection.
    let st_wind = if load_nonzero(&wind_str) {
        Some(analyze_multi_bay(
            input.length_ft,
            input.depth_ft,
            &input.wall_lines,
            &scale_load(&wind_str, 0.6),
            &input.openings,
        )?)
    } else {
        None
    };
    let st_seis = if load_nonzero(&seis_str) {
        Some(analyze_multi_bay(
            input.length_ft,
            input.depth_ft,
            &input.wall_lines,
            &scale_load(&seis_str, 0.7),
            &input.openings,
        )?)
    } else {
        None
    };
    let st_earth = if load_nonzero(&earth_str) {
        Some(analyze_multi_bay(
            input.length_ft,
            input.depth_ft,
            &input.wall_lines,
            &earth_str,
            &input.openings,
        )?)
    } else {
        None
    };
    let st_seis_str = if load_nonzero(&seis_str) {
        Some(analyze_multi_bay(
            input.length_ft,
            input.depth_ft,
            &input.wall_lines,
            &seis_str,
            &input.openings,
        )?)
    } else {
        None
    };

    let v_wind_plf = st_wind.as_ref().map(|s| s.v_max_plf).unwrap_or(0.0);
    let v_seis_plf = st_seis.as_ref().map(|s| s.v_max_plf).unwrap_or(0.0);
    let v_earth_plf = st_earth.as_ref().map(|s| s.v_max_plf).unwrap_or(0.0);

    let wall_xs: Vec<f64> = {
        let mut xs: Vec<_> = input.wall_lines.iter().map(|w| w.x_ft).collect();
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        xs
    };
    let cant_l = wall_xs.first().copied().unwrap_or(0.0).max(0.0);
    let cant_r = (input.length_ft - wall_xs.last().copied().unwrap_or(input.length_ft)).max(0.0);

    steps.push(Step {
        n: "1.1".into(),
        title: "Diaphragm geometry and ASD loads".into(),
        refs: vec![
            awc_confirm("NDS 2024 1.1.1.4", "Diaphragm design per SDPWS"),
            awc_confirm(
                "ASCE 7-22 2.4.1",
                "ASD combinations including wind and earth pressure H",
            ),
            awc_confirm("ASCE 7-22 2.4.5", "ASD combinations with seismic load effects"),
            awc_confirm("NDS 2024 Table 2.3.2", "Load duration factor"),
        ],
        formula: "w_ASD = 0.6W, 0.7E, 1.0H and combinations; CD from Table 2.3.2".into(),
        subst: format!(
            "W = {:.1} plf; E = {:.1} plf; H = {:.1} plf; L = {:.1} ft; W_depth = {:.1} ft; wall lines at {}; CD_perm = {cd_perm}; CD_short = {cd_short}",
            wind_str.w_plf,
            seis_str.w_plf,
            earth_str.w_plf,
            input.length_ft,
            input.depth_ft,
            wall_xs
                .iter()
                .map(|x| format!("{x:.1}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        result: format!(
            "ASD w_wind = {:.1}; w_seis = {:.1}; w_earth = {:.1} plf",
            0.6 * wind_str.w_plf,
            0.7 * seis_str.w_plf,
            earth_str.w_plf
        ),
        check: None,
        note: "One load direction per run. Swap length and depth for the orthogonal direction. Earth uses permanent CD = 0.9; wind and seismic use CD = 1.6.".into(),
    });

    steps.push(Step {
        n: "1.2".into(),
        title: "Unit shear and chord force".into(),
        refs: vec![awc_confirm(
            "SDPWS 2021 4.2",
            "Sheathed wood-frame diaphragms — beam analogy",
        )],
        formula: "v = V / b_net; T = M / W; each bay is a simple span between wall lines".into(),
        subst: format!(
            "Wind ASD v = {v_wind_plf:.1} plf; Seismic ASD v = {v_seis_plf:.1} plf; Earth v = {v_earth_plf:.1} plf"
        ),
        result: format!(
            "Unit shear wind {v_wind_plf:.1} / seismic {v_seis_plf:.1} / earth {v_earth_plf:.1} plf"
        ),
        check: None,
        note: String::new(),
    });

    // Aspect ratio on each bay.
    let bays = bay_geometries(input.length_ft, input.depth_ft, &input.wall_lines)?;
    for (i, bay) in bays.iter().enumerate() {
        let mut aspect = check_aspect(&bay.geom, input.blocked);
        aspect.n = format!("2.{}", i + 1);
        aspect.title = format!(
            "Diaphragm aspect ratio — bay {} ({:.1} to {:.1} ft)",
            i + 1,
            bay.global_left_ft + bay.geom.left_support_x(),
            bay.global_left_ft + bay.geom.right_support_x()
        );
        if let Some(c) = &aspect.check {
            passes &= c.ok;
            gov = gov.max(c.ratio.unwrap_or(0.0));
        }
        steps.push(aspect);
    }

    // Sheathing capacity + per-case demands (pure cases for the summary table).
    let (cap_step, _) = sheathing_capacity_step(&entry, g);
    steps.push(cap_step);

    let mut step_i = 2_u32;
    if load_nonzero(&wind_str) {
        let (s, r, ok) = sheathing_demand_step(&SheathingDemand {
            label: "Wind",
            step_n: "3.2",
            v_demand_plf: v_wind_plf,
            v_allow_plf: v_allow_w,
            formula: "v_allow,wind = vn,adj / 2.0; demand from 0.6W",
            ref_title: "ASD reduction factor 2.0 for wind",
        });
        steps.push(s);
        passes &= ok;
        gov = gov.max(r);
        step_i = 3;
    }
    if load_nonzero(&seis_str) {
        let (s, r, ok) = sheathing_demand_step(&SheathingDemand {
            label: "Seismic",
            step_n: "3.3",
            v_demand_plf: v_seis_plf,
            v_allow_plf: v_allow_e,
            formula: "v_allow,seis = vn,adj / 2.8; demand from 0.7E",
            ref_title: "ASD reduction factor 2.8 for seismic",
        });
        steps.push(s);
        passes &= ok;
        gov = gov.max(r);
        step_i = 4;
    }
    if load_nonzero(&earth_str) {
        let (s, r, ok) = sheathing_demand_step(&SheathingDemand {
            label: "Earth",
            step_n: "3.4",
            v_demand_plf: v_earth_plf,
            v_allow_plf: v_allow_h,
            formula: "v_allow,earth = (vn,adj / 2.0) × (CD_perm / CD_short); demand from 1.0H",
            ref_title: "ASD reduction for permanent earth pressure",
        });
        steps.push(s);
        passes &= ok;
        gov = gov.max(r);
        step_i = 5;
    }
    let _ = step_i;

    // Evaluate every applicable combination for governing D/C (sheathing, chord, collector).
    let mut governing_combination = String::from("—");
    let mut gov_combo_ratio = 0.0_f64;
    let mut chord_force = 0.0_f64;
    let mut collector_forces = vec![0.0; input.wall_lines.len()];
    let mut zone_a_req = 0.0_f64;

    for combo in &combos {
        let need_w = combo.f_w != 0.0;
        let need_e = combo.f_e != 0.0;
        let need_h = combo.f_h != 0.0;
        if need_w && !load_nonzero(&wind_str) {
            continue;
        }
        if need_e && !load_nonzero(&seis_str) {
            continue;
        }
        if need_h && !load_nonzero(&earth_str) {
            continue;
        }
        // Skip empty.
        if !need_w && !need_e && !need_h {
            continue;
        }

        let mut load = LoadCaseForce {
            w_plf: 0.0,
            tip_left_lb: 0.0,
            tip_right_lb: 0.0,
        };
        if need_w {
            load = add_loads(&load, &scale_load(&wind_str, combo.f_w));
        }
        if need_e {
            load = add_loads(&load, &scale_load(&seis_str, combo.f_e));
        }
        if need_h {
            load = add_loads(&load, &scale_load(&earth_str, combo.f_h));
        }
        if !load_nonzero(&load) {
            continue;
        }

        let st = analyze_multi_bay(
            input.length_ft,
            input.depth_ft,
            &input.wall_lines,
            &load,
            &input.openings,
        )?;

        let v_allow = match combo.allow {
            AllowKind::Wind => v_allow_w,
            AllowKind::Seismic => v_allow_e,
            AllowKind::Earth => v_allow_h,
        };
        let sheath_r = if v_allow > 0.0 {
            st.v_max_plf / v_allow
        } else if st.v_max_plf > 0.0 {
            f64::INFINITY
        } else {
            0.0
        };
        passes &= st.v_max_plf <= 0.0 || sheath_r <= 1.0;
        gov = gov.max(sheath_r);
        if sheath_r >= gov_combo_ratio {
            gov_combo_ratio = sheath_r;
            governing_combination = combo.name.to_string();
        }

        // Zone A from this combination's demand vs Zone B allowable of same kind.
        if input.zone_mode == NailingZoneMode::TwoZone {
            let space_b = input.zone_b_spacing.unwrap_or(NailSpacing::S6);
            let key_b = Key {
                spacing: space_b,
                ..key
            };
            let entry_b = lookup(key_b)?;
            let (vn_b, allow_w_b, allow_e_b) = asd_capacities(entry_b.vn, g);
            let allow_h_b = earth_allowable(vn_b, cd_perm, cd_short);
            let allow_b = match combo.allow {
                AllowKind::Wind => allow_w_b,
                AllowKind::Seismic => allow_e_b,
                AllowKind::Earth => allow_h_b,
            };
            for (bay, _) in &st.bays {
                let need = zone_a_length_simple(bay.geom.span_ft, st.v_max_plf, allow_b);
                zone_a_req = zone_a_req.max(need);
            }
        }

        let force_chord = st.chord_force_lb.max(st.opening_drag_lb);
        chord_force = chord_force.max(force_chord);
        let chord = check_chord_or_collector(
            "Chord",
            "4.2",
            &ChordCheckInput {
                species: input.framing_species,
                grade: input.framing_grade,
                nominal: input.chord_nominal,
                hole_area_in2: input.chord_hole_area_in2,
                force_lb: force_chord,
                g_override: input.g_override,
                cd: combo.cd,
            },
        );
        // Only keep the governing chord step later; still accumulate pass/fail.
        passes &= chord.passes;
        gov = gov.max(chord.ratio);
        if chord.ratio >= gov_combo_ratio {
            gov_combo_ratio = chord.ratio;
            governing_combination = combo.name.to_string();
        }

        // Collectors: seismic share scaled by Ω0 when the combo includes E.
        for (i, line) in input.wall_lines.iter().enumerate() {
            let mut r_line = st.reactions_lb[i];
            if combo.omega_on_seis && omega != 1.0 {
                // Split reaction into seismic vs non-seismic by re-analyzing parts.
                let mut load_seis_only = LoadCaseForce {
                    w_plf: 0.0,
                    tip_left_lb: 0.0,
                    tip_right_lb: 0.0,
                };
                if need_e {
                    load_seis_only = scale_load(&seis_str, combo.f_e);
                }
                if load_nonzero(&load_seis_only) {
                    let st_s = analyze_multi_bay(
                        input.length_ft,
                        input.depth_ft,
                        &input.wall_lines,
                        &load_seis_only,
                        &input.openings,
                    )?;
                    let r_s = st_s.reactions_lb[i];
                    let r_other = r_line - r_s;
                    r_line = r_other + r_s * omega;
                }
            }
            let f = collector_force(input.depth_ft, r_line, &line.segments)?;
            collector_forces[i] = f64::max(collector_forces[i], f);
            let coll = check_chord_or_collector(
                "Collector",
                "4.3",
                &ChordCheckInput {
                    species: input.framing_species,
                    grade: input.framing_grade,
                    nominal: input.chord_nominal,
                    hole_area_in2: input.chord_hole_area_in2,
                    force_lb: f,
                    g_override: input.g_override,
                    cd: combo.cd,
                },
            );
            passes &= coll.passes;
            gov = gov.max(coll.ratio);
            if coll.ratio >= gov_combo_ratio {
                gov_combo_ratio = coll.ratio;
                governing_combination = combo.name.to_string();
            }
        }
    }

    if input.zone_mode == NailingZoneMode::TwoZone {
        let ok = input.zone_a_length_ft + 1e-9 >= zone_a_req;
        let ratio = if input.zone_a_length_ft > 0.0 {
            zone_a_req / input.zone_a_length_ft
        } else if zone_a_req > 0.0 {
            f64::INFINITY
        } else {
            0.0
        };
        passes &= ok;
        gov = gov.max(if zone_a_req > 0.0 {
            ratio.min(10.0)
        } else {
            0.0
        });
        steps.push(Step {
            n: "3.5".into(),
            title: "Nailing Zone A length".into(),
            refs: vec![awc_confirm("SDPWS 2021 4.2", "Boundary nailing zones")],
            formula: "x_A = (L/2)(1 − v_B,allow / v_max) on a triangular shear diagram".into(),
            subst: format!(
                "required = {:.2} ft; provided = {:.2} ft",
                zone_a_req, input.zone_a_length_ft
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
            note: "Zone A uses the tighter boundary spacing of this run; Zone B uses the lighter schedule. Required length is the max over bays and applicable ASD combinations.".into(),
        });
    }

    let collector_force_lb = collector_forces.iter().cloned().fold(0.0_f64, f64::max);
    steps.push(Step {
        n: "4.1".into(),
        title: "Collector forces".into(),
        refs: vec![awc_confirm(
            "ASCE 7-22 12.10.2.1",
            "Collector elements and connections",
        )],
        formula: "F(y) = (R/W)·y − Σ wall share; seismic share × Ω0".into(),
        subst: format!(
            "Wall-line collectors (lb): {}; Ω0 = {omega}; governing combo {}",
            collector_forces
                .iter()
                .map(|f| format!("{f:.0}"))
                .collect::<Vec<_>>()
                .join(", "),
            governing_combination
        ),
        result: format!("Governing collector force {collector_force_lb:.0} lb"),
        check: None,
        note: "ASCE 7-22 §12.10.2.1 light-frame exception is noted but not applied automatically. Enter Ω0 = 1 when the exception applies.".into(),
    });

    // Report chord / collector checks at the governing force with the shortest CD that
    // can apply (ten-minute unless only earth is present).
    let report_cd = if load_nonzero(&wind_str) || load_nonzero(&seis_str) {
        cd_short
    } else {
        cd_perm
    };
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
            cd: report_cd,
        },
    );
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
            cd: report_cd,
        },
    );
    steps.push(collector.step);

    // Deflection
    let e = input.chord_e_psi.unwrap_or(v.e);
    let area = SawnSection::from_nominal(input.chord_nominal).area - input.chord_hole_area_in2;
    let area = area.max(0.1);

    let mut defl_simple = 0.0_f64;
    let mut v_defl_w = 0.0_f64;
    let mut v_defl_e = 0.0_f64;
    if let Some(st) = &st_wind {
        for (bay, bay_st) in &st.bays {
            let v = bay_st.v_left_plf.max(bay_st.v_right_plf);
            v_defl_w = v_defl_w.max(v);
            defl_simple = defl_simple.max(deflection_simple(
                v,
                bay.geom.span_ft,
                bay.geom.depth_ft,
                e,
                area,
                entry.ga,
                &input.chord_splices,
            ));
        }
    }
    if let Some(st) = &st_seis_str {
        for (bay, bay_st) in &st.bays {
            let v = bay_st.v_left_plf.max(bay_st.v_right_plf);
            v_defl_e = v_defl_e.max(v);
            defl_simple = defl_simple.max(deflection_simple(
                v,
                bay.geom.span_ft,
                bay.geom.depth_ft,
                e,
                area,
                entry.ga,
                &input.chord_splices,
            ));
        }
    }

    let mut defl_cant = 0.0_f64;
    for &(l_prime, w_asd, w_str, tip_asd, tip_str) in &[
        (
            cant_l,
            0.6 * wind_str.w_plf,
            seis_str.w_plf,
            0.6 * wind_str.tip_left_lb,
            seis_str.tip_left_lb,
        ),
        (
            cant_r,
            0.6 * wind_str.w_plf,
            seis_str.w_plf,
            0.6 * wind_str.tip_right_lb,
            seis_str.tip_right_lb,
        ),
    ] {
        if l_prime <= 0.0 {
            continue;
        }
        let v_u_w = w_asd * l_prime / input.depth_ft;
        let v_u_e = w_str * l_prime / input.depth_ft;
        defl_cant = defl_cant
            .max(deflection_cantilever_uniform(
                v_u_w,
                l_prime,
                input.depth_ft,
                e,
                area,
                entry.ga,
                &input.chord_splices,
            ))
            .max(deflection_cantilever_uniform(
                v_u_e,
                l_prime,
                input.depth_ft,
                e,
                area,
                entry.ga,
                &input.chord_splices,
            ));
        for &p in &[tip_asd, tip_str] {
            if p.abs() > 0.0 {
                let v_tip = p.abs() / input.depth_ft;
                defl_cant = defl_cant.max(deflection_cantilever_point(
                    v_tip,
                    l_prime,
                    input.depth_ft,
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
        result: format!("Simple-span Δ = {defl_simple:.4} in; cantilever Δ = {defl_cant:.4} in"),
        check: None,
        note: "Wind deflection uses ASD unit shear (0.6W). Seismic deflection uses strength-level E. No code drift limit is applied on the simple span unless open-front drift inputs are provided.".into(),
    });

    // Open-front uses a synthetic Geometry with the end cantilevers.
    let open_geom = Geometry {
        depth_ft: input.depth_ft,
        span_ft: (wall_xs.last().copied().unwrap_or(0.0) - wall_xs.first().copied().unwrap_or(0.0))
            .max(1e-9),
        cantilever_left_ft: cant_l,
        cantilever_right_ft: cant_r,
    };
    let open = check_open_front(
        &open_geom,
        &OpenFrontInput {
            seismic_present: load_nonzero(&seis_str),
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

    let collector_left = collector_forces.first().copied().unwrap_or(0.0);
    let collector_right = collector_forces.last().copied().unwrap_or(0.0);

    Ok(WoodDiaphragmResult {
        passes,
        demand_capacity_ratio: gov,
        vn_plf: vn_adj,
        ga_kip_in: entry.ga,
        v_wind_plf,
        v_seismic_plf: v_seis_plf,
        v_earth_plf,
        v_allow_wind_plf: v_allow_w,
        v_allow_seismic_plf: v_allow_e,
        v_allow_earth_plf: v_allow_h,
        governing_combination,
        chord_force_lb: chord_force,
        collector_forces_lb: collector_forces,
        collector_left_lb: collector_left,
        collector_right_lb: collector_right,
        deflection_simple_in: defl_simple,
        deflection_cantilever_in: defl_cant,
        zone_a_required_ft: zone_a_req,
        steps,
        assumptions: vec![
            "Flexible-diaphragm beam analogy: each bay between wall lines is a simple span; end overhangs are cantilevers.".into(),
            "One load direction per run; swap length and depth for the orthogonal direction.".into(),
            "ASD combinations: 0.6W, 0.7E, 1.0H, 0.6W+1.0H, 0.7E+1.0H (ASCE 7-22 §2.4). Sheathing allowables vn/2.0 (wind), vn/2.8 (seismic), (vn/2.0)×(0.9/1.6) (earth).".into(),
            "Earth pressure uses permanent load duration CD = 0.9 (NDS Table 2.3.2); wind and seismic use CD = 1.6. The shortest duration in a combination governs lumber checks.".into(),
            "Table vn and Ga values are transcribed aids and carry confirm flags until checked against the printed SDPWS.".into(),
            "Connections, net section at bolts, torsion, CLT, and lumber sheathing are not designed.".into(),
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
        assert!((r.v_allow_earth_plf - 810.0 / 2.0 * 0.9 / 1.6).abs() < 0.1);
        assert!(r.passes);
    }

    #[test]
    fn open_front_example_runs() {
        let r = evaluate(&WoodDiaphragmInput::open_front_example()).unwrap();
        assert!(r.deflection_cantilever_in >= 0.0);
    }

    #[test]
    fn earth_alone_uses_permanent_allowable() {
        let mut inp = WoodDiaphragmInput::simple_example();
        inp.line_loads = vec![LineLoad {
            kind: LineLoadKind::Earth,
            intensity: 100.0,
            tip_left_lb: 0.0,
            tip_right_lb: 0.0,
        }];
        let r = evaluate(&inp).unwrap();
        // v = 100*40/(2*30) = 66.667 plf
        assert!((r.v_earth_plf - 100.0 * 40.0 / 60.0).abs() < 0.1);
        assert!((r.v_wind_plf).abs() < 1e-9);
        assert!(r.governing_combination.contains('H'));
        let allow = 810.0 / 2.0 * 0.9 / 1.6;
        assert!(r.v_earth_plf / allow < 1.0);
    }

    #[test]
    fn three_wall_lines_reduce_shear() {
        let mut inp = WoodDiaphragmInput::simple_example();
        inp.length_ft = 60.0;
        inp.wall_lines = vec![
            WallLine {
                x_ft: 0.0,
                segments: vec![],
            },
            WallLine {
                x_ft: 30.0,
                segments: vec![],
            },
            WallLine {
                x_ft: 60.0,
                segments: vec![],
            },
        ];
        inp.line_loads = vec![LineLoad {
            kind: LineLoadKind::Wind,
            intensity: 100.0,
            tip_left_lb: 0.0,
            tip_right_lb: 0.0,
        }];
        let r = evaluate(&inp).unwrap();
        // Each bay 30 ft: v = 0.6*100*30/(2*30) = 30 plf
        assert!((r.v_wind_plf - 30.0).abs() < 0.1);
        assert_eq!(r.collector_forces_lb.len(), 3);
    }
}
