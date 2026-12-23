//! Wood-frame shear wall design per SDPWS 2021 (NDS 2024 §1.1.1.4).

mod checks;
mod methods;
pub mod own;
mod tables;

pub use checks::{asd_face_allowables, check_end_post, check_sill_anchorage, deflection_eq_4_3_1};
pub use methods::{
    DesignMethod, Geometry, Opening, Pier, TransferStrap, TransferZone, aspect_limit,
    force_transfer_straps, perforated_adjustment, seismic_aspect_factor,
};
pub use tables::{
    EdgeSpacing, FaceCapacity, FiberboardSpacing, FiberboardThickness, GypsumEdgeSpacing,
    GypsumFastener, GypsumOrientation, GypsumThickness, LumberLayout, MaterialKind,
    PlasterFastener, PlasterSpacing, SheathingFace, combine_faces, lookup_face, perforated_co,
};

use serde::{Deserialize, Serialize};
use ses_calc::loads::TypedLoad;
use ses_check::{CalcError, Check, Step, awc_confirm};

use crate::diaphragm::{CommonNail, FramingFace, PanelGrade, PanelMaterial, PanelThickness};
use crate::lumber::{Grade, Species, values};
use crate::section::Nominal;

use checks::{EndPostInput, asd_face_allowables as face_asd};
use own::{Factors, OwnValues, Post};

use crate::diaphragm::own::{factor, short};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodShearwallInput {
    pub method: DesignMethod,
    pub length_ft: f64,
    pub height_ft: f64,
    #[serde(default)]
    pub openings: Vec<Opening>,

    /// Strength-level wind story shear, lb. Used when [`Self::loads`] is absent.
    #[serde(default)]
    pub wind_lb: f64,
    /// Strength-level seismic story shear, lb. Used when [`Self::loads`] is absent.
    #[serde(default)]
    pub seismic_lb: f64,
    /// Uniform dead load along the wall (plf) resisting overturning.
    /// Used when [`Self::loads`] is absent.
    #[serde(default)]
    pub dead_plf: f64,
    /// Named loads. `None` keeps `wind_lb`, `seismic_lb`, and `dead_plf`.
    /// `Some` replaces them, including an empty list (no story shear).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loads: Option<Vec<TypedLoad>>,

    pub side_a: SheathingFace,
    #[serde(default)]
    pub side_b: Option<SheathingFace>,

    pub framing_species: Species,
    #[serde(default)]
    pub framing_grade: Grade,
    #[serde(default)]
    pub g_override: Option<f64>,

    pub end_post_nominal: Nominal,
    #[serde(default = "one_ply")]
    pub end_post_plies: u32,
    #[serde(default)]
    pub end_post_hole_area_in2: f64,
    /// Unbraced length for Cp; defaults to wall height when None.
    #[serde(default)]
    pub end_post_unbraced_ft: Option<f64>,

    /// Anchorage slip Δa for Eq. 4.3-1, inches.
    #[serde(default)]
    pub delta_a_in: f64,
    #[serde(default)]
    pub bolt_allowable_lb: Option<f64>,
    #[serde(default)]
    pub bolt_spacing_in: Option<f64>,

    #[serde(default)]
    pub cd: Option<f64>,
    #[serde(default)]
    pub ie: Option<f64>,
    #[serde(default)]
    pub allowable_drift_in: Option<f64>,

    /// The engineer's own factors, table values and limits (ADR 0138).
    #[serde(default, skip_serializing_if = "own::is_blank")]
    pub own: OwnValues,
}

fn one_ply() -> u32 {
    1
}

impl Default for WoodShearwallInput {
    fn default() -> Self {
        Self {
            method: DesignMethod::Segmented,
            length_ft: 16.0,
            height_ft: 10.0,
            openings: Vec::new(),
            wind_lb: 5000.0,
            seismic_lb: 4000.0,
            dead_plf: 100.0,
            loads: None,
            side_a: SheathingFace::WoodStructuralPanel {
                grade: PanelGrade::RatedSheathing,
                material: PanelMaterial::Osb,
                thickness: PanelThickness::T7_16,
                nail: CommonNail::N8d,
                spacing: EdgeSpacing::S6,
                face: FramingFace::TwoInch,
                blocked: true,
                inside_face_holdown: false,
            },
            side_b: None,
            framing_species: Species::DougFirLarch,
            framing_grade: Grade::No2,
            g_override: None,
            end_post_nominal: Nominal::N4x4,
            end_post_plies: 1,
            end_post_hole_area_in2: 0.0,
            end_post_unbraced_ft: None,
            delta_a_in: 0.0,
            bolt_allowable_lb: None,
            bolt_spacing_in: None,
            cd: None,
            ie: None,
            allowable_drift_in: None,
            own: OwnValues::default(),
        }
    }
}

impl WoodShearwallInput {
    pub fn simple_example() -> Self {
        Self::default()
    }

    pub fn perforated_example() -> Self {
        Self {
            method: DesignMethod::Perforated,
            length_ft: 20.0,
            height_ft: 10.0,
            openings: vec![Opening {
                x_ft: 6.0,
                width_ft: 4.0,
                sill_ft: 3.0,
                height_ft: 4.0,
            }],
            wind_lb: 4000.0,
            seismic_lb: 3500.0,
            side_a: SheathingFace::WoodStructuralPanel {
                grade: PanelGrade::RatedSheathing,
                material: PanelMaterial::Osb,
                thickness: PanelThickness::T15_32,
                nail: CommonNail::N10d,
                spacing: EdgeSpacing::S6,
                face: FramingFace::TwoInch,
                blocked: true,
                inside_face_holdown: false,
            },
            ..Self::default()
        }
    }

    pub fn force_transfer_example() -> Self {
        Self {
            method: DesignMethod::ForceTransfer,
            length_ft: 16.0,
            height_ft: 10.0,
            openings: vec![Opening {
                x_ft: 4.0,
                width_ft: 4.0,
                sill_ft: 3.0,
                height_ft: 4.0,
            }],
            wind_lb: 4500.0,
            seismic_lb: 3000.0,
            side_a: SheathingFace::WoodStructuralPanel {
                grade: PanelGrade::StructuralI,
                material: PanelMaterial::Osb,
                thickness: PanelThickness::T15_32,
                nail: CommonNail::N8d,
                spacing: EdgeSpacing::S4,
                face: FramingFace::TwoInch,
                blocked: true,
                inside_face_holdown: false,
            },
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PierForces {
    pub index: usize,
    pub width_ft: f64,
    pub unit_shear_wind_plf: f64,
    pub unit_shear_seismic_plf: f64,
    pub tension_lb: f64,
    pub compression_lb: f64,
    pub aspect: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodShearwallResult {
    pub passes: bool,
    pub demand_capacity_ratio: f64,
    pub method: DesignMethod,
    pub vn_plf: f64,
    pub ga_kip_in: f64,
    pub v_wind_plf: f64,
    pub v_seismic_plf: f64,
    pub v_allow_wind_plf: f64,
    pub v_allow_seismic_plf: f64,
    pub co: Option<f64>,
    pub governing_tension_lb: f64,
    pub governing_compression_lb: f64,
    pub tension_ratio: f64,
    pub compression_ratio: f64,
    pub anchorage_ratio: Option<f64>,
    pub deflection_wind_in: f64,
    pub deflection_seismic_in: f64,
    pub drift_ratio: Option<f64>,
    pub piers: Vec<PierForces>,
    pub straps: Vec<TransferStrap>,
    pub steps: Vec<Step>,
    pub assumptions: Vec<String>,
}

/// Story shear and the dead line load the checks use.
///
/// Absent `loads` keeps the three legacy fields. A list, even an empty one,
/// is the whole story: wind and seismic in lb, dead in plf.
pub fn applied_story(input: &WoodShearwallInput) -> (f64, f64, f64) {
    let Some(loads) = &input.loads else {
        return (input.wind_lb, input.seismic_lb, input.dead_plf);
    };
    let mut wind = 0.0;
    let mut seismic = 0.0;
    let mut dead = 0.0;
    for load in loads {
        wind += load.in_unit("wind", "lb", input.length_ft);
        seismic += load.in_unit("seismic", "lb", input.length_ft);
        dead += load.in_unit("dead", "plf", input.length_ft);
    }
    (wind, seismic, dead)
}

/// One face's capacity with the engineer's own vn and Ga in it. Sheathing
/// the tables do not list works once both are typed.
fn face_of(face: &SheathingFace, vn: Option<f64>, ga: Option<f64>) -> Result<FaceCapacity, CalcError> {
    let row = match (lookup_face(face), vn, ga) {
        (Err(_), Some(vn), Some(ga)) => FaceCapacity {
            vn,
            ga,
            table: "SDPWS 2021 4.3.3",
            wind_only: false,
            material_kind: face.kind(),
            blocked: face.blocked(),
        },
        (row, ..) => row?,
    };
    Ok(FaceCapacity { vn: vn.unwrap_or(row.vn), ga: ga.unwrap_or(row.ga), ..row })
}

/// Both faces as one, and how they were combined.
fn combined(input: &WoodShearwallInput) -> Result<(FaceCapacity, String), CalcError> {
    let geom = Geometry { length_ft: input.length_ft, height_ft: input.height_ft, openings: input.openings.clone() };
    let piers = geom.piers()?;
    // Pier aspect for both-sides combination (use governing / narrowest pier).
    let max_aspect = piers
        .iter()
        .map(|p| input.height_ft / p.width_ft)
        .fold(0.0_f64, f64::max);

    let face_a = face_of(&input.side_a, input.own.vn_a, input.own.ga_a)?;
    let face_b = match &input.side_b {
        Some(b) => Some(face_of(b, input.own.vn_b, input.own.ga_b)?),
        None => None,
    };
    let (vn_raw, ga, combine_note) = combine_faces(&face_a, face_b.as_ref(), max_aspect);
    let combined_wind_only = match (&face_a, &face_b) {
        (a, None) => a.wind_only,
        (a, Some(b))
            if (a.vn - b.vn).abs() < 1e-6 && a.material_kind == b.material_kind =>
        {
            a.wind_only
        }
        (a, Some(b))
            if (a.material_kind.is_wsp()
                && matches!(b.material_kind, MaterialKind::Gypsum | MaterialKind::Plaster))
                || (b.material_kind.is_wsp()
                    && matches!(a.material_kind, MaterialKind::Gypsum | MaterialKind::Plaster)) =>
        {
            false
        }
        (a, Some(b)) if a.vn >= b.vn => a.wind_only,
        (_, Some(b)) => b.wind_only,
    };
    let combined = FaceCapacity {
        vn: vn_raw,
        ga,
        table: face_a.table,
        wind_only: combined_wind_only,
        material_kind: {
            // Prefer WSP when it participates in a summed WSP+finish wall.
            match (&face_a, &face_b) {
                (a, Some(b))
                    if a.material_kind.is_wsp()
                        || b.material_kind.is_wsp() =>
                {
                    MaterialKind::WoodStructuralPanel
                }
                (a, Some(b)) if a.vn >= b.vn => a.material_kind,
                (_, Some(b)) => b.material_kind,
                (a, None) => a.material_kind,
            }
        },
        blocked: face_a.blocked && face_b.as_ref().map(|b| b.blocked).unwrap_or(true),
    };
    Ok((combined, combine_note))
}

pub fn evaluate(typed: &WoodShearwallInput) -> Result<WoodShearwallResult, CalcError> {
    own::refuse(&typed.own).map_err(CalcError::Invalid)?;
    let input = &typed.live();
    let set = own::replaced(input);
    let (wind_lb, seismic_lb, dead_plf) = applied_story(input);
    let input = WoodShearwallInput {
        wind_lb,
        seismic_lb,
        dead_plf,
        loads: None,
        ..input.clone()
    };
    let input = &input;
    let geom = Geometry {
        length_ft: input.length_ft,
        height_ft: input.height_ft,
        openings: input.openings.clone(),
    };
    geom.validate()?;

    match input.method {
        DesignMethod::Segmented => geom.require_segmented_full_height()?,
        DesignMethod::Perforated | DesignMethod::ForceTransfer => {
            if !input.side_a.kind().is_wsp()
                || input
                    .side_b
                    .as_ref()
                    .map(|b| !b.kind().is_wsp())
                    .unwrap_or(false)
            {
                return Err(CalcError::Invalid(format!(
                    "{} design is limited to wood structural panel sheathing (SDPWS 4.3)",
                    input.method.label()
                )));
            }
            if !input.side_a.blocked()
                || input.side_b.as_ref().map(|b| !b.blocked()).unwrap_or(false)
            {
                return Err(CalcError::Invalid(format!(
                    "{} design requires blocked wood structural panels",
                    input.method.label()
                )));
            }
        }
    }

    let piers = geom.piers()?;
    let sum_b: f64 = piers.iter().map(|p| p.width_ft).sum();
    if sum_b <= 0.0 {
        return Err(CalcError::Invalid(
            "Sum of pier lengths must be positive".into(),
        ));
    }

    let v = values(input.framing_species, input.framing_grade);
    let g = input.g_override.unwrap_or(v.g);
    let f = Factors::of(&input.own, g);

    let (combined, combine_note) = combined(input)?;
    let (vn_raw, ga) = (combined.vn, combined.ga);
    let (vn_adj, v_allow_w_base, v_allow_e_base) = face_asd(&combined, &f);

    // ASD story shears.
    let v_wind_asd = f.f_w * input.wind_lb;
    let v_seis_asd = f.f_e * input.seismic_lb;

    let (co, percent_sheathing, max_ho_h) = match input.method {
        DesignMethod::Perforated => {
            let (c, p, m) = perforated_adjustment(&geom)?;
            (Some(input.own.co.unwrap_or(c)), p, m)
        }
        _ => (None, sum_b / input.length_ft, geom.max_opening_height_ratio()),
    };

    // Unit shear demand.
    let (v_wind_plf, v_seis_plf) = match input.method {
        DesignMethod::Perforated => {
            let c = co.unwrap_or(1.0);
            (v_wind_asd / (c * sum_b), v_seis_asd / (c * sum_b))
        }
        DesignMethod::Segmented | DesignMethod::ForceTransfer => {
            (v_wind_asd / sum_b, v_seis_asd / sum_b)
        }
    };

    let is_blocked_wsp = combined.material_kind.is_wsp() && combined.blocked;

    // Aspect limits.
    let aspect_lim = input.own.aspect.unwrap_or_else(|| own::aspect_of(combined.material_kind, combined.blocked));

    let mut steps = Vec::new();
    let mut gov = 0.0_f64;
    let mut passes = true;

    steps.push(Step {
        n: "1.1".into(),
        title: "Wall geometry and ASD story shear".into(),
        refs: vec![
            awc_confirm("NDS 2024 1.1.1.4", "Shear wall design per SDPWS"),
            awc_confirm("ASCE 7-22 2.4.1", "ASD combinations 0.6W and 0.7E"),
        ],
        formula: format!("V_ASD,wind = {} W; V_ASD,seis = {} E", short(f.f_w), short(f.f_e)),
        subst: format!(
            "Method = {}; L = {:.1} ft; h = {:.1} ft; W = {:.0} lb; E = {:.0} lb; Σb = {:.2} ft",
            input.method.label(),
            input.length_ft,
            input.height_ft,
            input.wind_lb,
            input.seismic_lb,
            sum_b
        ),
        result: format!(
            "V_wind = {:.0} lb; V_seis = {:.0} lb",
            v_wind_asd, v_seis_asd
        ),
        check: None,
        note: format!("{} piers. {}", piers.len(), combine_note),
    });

    if !set.is_empty() {
        let (title, formula, subst, result) = crate::own::own_step(&set, &input.own.why);
        steps.push(Step {
            n: "1.2".into(),
            title,
            refs: vec![awc_confirm("SDPWS 2021 4.1.4", "ASD reduction factors and nominal capacities")],
            formula,
            subst,
            result,
            check: None,
            note: String::new(),
        });
    }

    // Aspect checks
    for p in &piers {
        let aspect = input.height_ft / p.width_ft;
        let ok = aspect <= aspect_lim + 1e-9;
        let ratio = aspect / aspect_lim;
        passes &= ok;
        gov = gov.max(ratio);
        steps.push(Step {
            n: format!("2.{}", p.index + 1),
            title: format!("Pier {} aspect ratio", p.index + 1),
            refs: vec![awc_confirm(
                "SDPWS 2021 Table 4.3.4",
                "Maximum shear wall aspect ratio",
            )],
            formula: format!("h/b ≤ {aspect_lim}"),
            subst: format!(
                "h = {:.2} ft; b = {:.2} ft; material = {}",
                input.height_ft,
                p.width_ft,
                combined.material_kind.label()
            ),
            result: format!("h/b = {aspect:.2}"),
            check: Some(Check {
                ok,
                text: format!("h/b = {aspect:.2} ≤ {aspect_lim}"),
                ratio: Some(ratio),
            }),
            note: String::new(),
        });
    }

    // Sheathing capacity
    steps.push(Step {
        n: "3.1".into(),
        title: "Nominal unit shear capacity".into(),
        refs: vec![awc_confirm(
            combined.table,
            "Nominal unit shear capacity vn and apparent stiffness Ga",
        )],
        formula: match input.own.species {
            Some(k) => format!("vn,adj = vn × {}", short(k)),
            None => "vn,adj = vn × (1 − (0.5 − G)) for G < 0.50".into(),
        },
        subst: format!(
            "vn = {:.0} plf; G = {g:.2}; Ga = {:.1} kip/in; {}",
            vn_raw, ga, combine_note
        ),
        result: format!("vn,adj = {vn_adj:.0} plf"),
        check: None,
        note: String::new(),
    });

    if let Some(c) = co {
        steps.push(Step {
            n: "3.2".into(),
            title: "Perforated shear capacity adjustment Co".into(),
            refs: vec![awc_confirm(
                "SDPWS 2021 Table 4.3.5.6",
                "Shear capacity adjustment factor Co",
            )],
            formula: match input.own.co {
                Some(_) => "Co as set by the engineer".into(),
                None => "Co from percent full-height sheathing and max ho/h (step-up column, interpolate rows)".into(),
            },
            subst: format!(
                "Σb/L = {:.1}%; max ho/h = {:.2}; Co = {c:.3}",
                percent_sheathing * 100.0,
                max_ho_h
            ),
            result: format!("Co = {c:.3}"),
            check: None,
            note: "Sheathing capacity = Co · Σ(v_allow · b). Unit shear demand = V / (Co · Σb).".into(),
        });
    }

    // Per-pier seismic aspect factor; governing allowables use the most severe pier.
    let mut min_seis_factor = 1.0_f64;
    for p in &piers {
        let f = seismic_aspect_factor(input.height_ft, p.width_ft, is_blocked_wsp);
        min_seis_factor = min_seis_factor.min(f);
    }

    let min_seis_factor = input.own.slim_e.unwrap_or(min_seis_factor);
    let slim_w = input.own.slim_w.unwrap_or(1.0);
    let v_allow_w = v_allow_w_base * slim_w;
    let v_allow_e = v_allow_e_base * min_seis_factor;

    // Capacity check: for perforated, compare demand unit shear to allowables
    // (Co already in the demand). For segmented/FTAO, same unit shear on each pier
    // with seismic factor applied per pier via the min factor on capacity.
    let r_w = if v_allow_w > 0.0 {
        v_wind_plf / v_allow_w
    } else if v_wind_plf > 0.0 {
        f64::INFINITY
    } else {
        0.0
    };
    let r_e = if v_allow_e > 0.0 {
        v_seis_plf / v_allow_e
    } else if v_seis_plf > 0.0 {
        f64::INFINITY
    } else {
        0.0
    };
    let ok_w = v_wind_plf <= 0.0 || r_w <= 1.0;
    let ok_e = v_seis_plf <= 0.0 || r_e <= 1.0;
    passes &= ok_w && ok_e;
    gov = gov.max(r_w).max(r_e);

    steps.push(Step {
        n: "3.3".into(),
        title: "Wind unit shear (ASD)".into(),
        refs: vec![awc_confirm(
            "SDPWS 2021 4.1.4",
            "ASD reduction factor 2.0 for wind",
        )],
        formula: format!(
            "v_allow,wind = vn,adj / {}{}; demand from {}W",
            factor(f.omega_w),
            if slim_w == 1.0 { String::new() } else { format!(" × {}", short(slim_w)) },
            short(f.f_w)
        ),
        subst: format!("v_demand = {v_wind_plf:.1} plf; v_allow = {v_allow_w:.1} plf"),
        result: format!("D/C = {r_w:.2}"),
        check: Some(Check {
            ok: ok_w,
            text: format!("{v_wind_plf:.1} / {v_allow_w:.1} = {r_w:.2}"),
            ratio: Some(r_w),
        }),
        note: String::new(),
    });
    steps.push(Step {
        n: "3.4".into(),
        title: "Seismic unit shear (ASD)".into(),
        refs: vec![awc_confirm(
            "SDPWS 2021 4.1.4",
            "ASD reduction factor 2.8 for seismic",
        )],
        formula: match input.own.slim_e {
            Some(k) => format!("v_allow,seis = vn,adj / {} × {}", short(f.omega_e), short(k)),
            None => format!("v_allow,seis = vn,adj / {} × (2b/h when 2 < h/b ≤ 3.5, blocked WSP)", short(f.omega_e)),
        },
        subst: format!(
            "v_demand = {v_seis_plf:.1} plf; v_allow = {v_allow_e:.1} plf; governing {} = {min_seis_factor:.3}",
            if input.own.slim_e.is_some() { "factor" } else { "2b/h" }
        ),
        result: format!("D/C = {r_e:.2}"),
        check: Some(Check {
            ok: ok_e,
            text: format!("{v_seis_plf:.1} / {v_allow_e:.1} = {r_e:.2}"),
            ratio: Some(r_e),
        }),
        note: if combined.wind_only {
            "Tabulated row is wind-only; seismic capacity is zero.".into()
        } else {
            String::new()
        },
    });

    // Holdown / chord forces
    let dc = if f.f_dc == 1.0 { String::new() } else { format!("{} ", short(f.f_dc)) };
    let mut pier_forces = Vec::new();
    let mut gov_t = 0.0_f64;
    let mut gov_c = 0.0_f64;

    match input.method {
        DesignMethod::Perforated => {
            // Wall-end holdowns with couple arm L.
            let v_gov = v_wind_plf.max(v_seis_plf); // already includes Co in demand
            // Overturning from story shear: T = V·h/L − 0.6·wd·L/2
            let t_w = (v_wind_asd * input.height_ft / input.length_ft
                - f.f_d * input.dead_plf * input.length_ft / 2.0)
                .max(0.0);
            let t_e = (v_seis_asd * input.height_ft / input.length_ft
                - f.f_d * input.dead_plf * input.length_ft / 2.0)
                .max(0.0);
            let c_w = v_wind_asd * input.height_ft / input.length_ft
                + f.f_dc * input.dead_plf * input.length_ft / 2.0;
            let c_e = v_seis_asd * input.height_ft / input.length_ft
                + f.f_dc * input.dead_plf * input.length_ft / 2.0;
            gov_t = t_w.max(t_e);
            gov_c = c_w.max(c_e);
            for p in &piers {
                // Compression at each segment end still required.
                let c_seg = v_gov * input.height_ft + f.f_dc * input.dead_plf * p.width_ft / 2.0;
                gov_c = gov_c.max(c_seg);
                pier_forces.push(PierForces {
                    index: p.index,
                    width_ft: p.width_ft,
                    unit_shear_wind_plf: v_wind_plf,
                    unit_shear_seismic_plf: v_seis_plf,
                    tension_lb: 0.0, // only wall ends
                    compression_lb: c_seg,
                    aspect: input.height_ft / p.width_ft,
                });
            }
            steps.push(Step {
                n: "4.1".into(),
                title: "Perforated overturning (wall-end holdowns)".into(),
                refs: vec![awc_confirm(
                    "SDPWS 2021 4.3.6.1.3",
                    "Tension and compression chords of perforated shear walls",
                )],
                formula: format!("T = V·h/L − {} wd L/2; C = V·h/L + {dc}wd L/2 (ends); segment C = v·h + {dc}wd b/2", short(f.f_d)),
                subst: format!(
                    "T_wind = {t_w:.0} lb; T_seis = {t_e:.0} lb; C_wind = {c_w:.0} lb; C_seis = {c_e:.0} lb"
                ),
                result: format!("Governing T = {gov_t:.0} lb; C = {gov_c:.0} lb"),
                check: None,
                note: "Holdowns at the two wall ends only. Uniform uplift at full-height sheathing equals vmax.".into(),
            });
        }
        DesignMethod::Segmented | DesignMethod::ForceTransfer => {
            for p in &piers {
                let t_w = (v_wind_plf * input.height_ft
                    - f.f_d * input.dead_plf * p.width_ft / 2.0)
                    .max(0.0);
                let t_e = (v_seis_plf * input.height_ft
                    - f.f_d * input.dead_plf * p.width_ft / 2.0)
                    .max(0.0);
                let c_w = v_wind_plf * input.height_ft + f.f_dc * input.dead_plf * p.width_ft / 2.0;
                let c_e = v_seis_plf * input.height_ft + f.f_dc * input.dead_plf * p.width_ft / 2.0;
                let t = t_w.max(t_e);
                let c = c_w.max(c_e);
                gov_t = gov_t.max(t);
                gov_c = gov_c.max(c);
                pier_forces.push(PierForces {
                    index: p.index,
                    width_ft: p.width_ft,
                    unit_shear_wind_plf: v_wind_plf,
                    unit_shear_seismic_plf: v_seis_plf,
                    tension_lb: t,
                    compression_lb: c,
                    aspect: input.height_ft / p.width_ft,
                });
            }
            steps.push(Step {
                n: "4.1".into(),
                title: "Holdown tension and chord compression (each pier end)".into(),
                refs: vec![awc_confirm(
                    "SDPWS 2021 4.3.6.1.2",
                    "Tension and compression chords",
                )],
                formula: format!("T = v·h − {} wd b/2; C = v·h + {dc}wd b/2", short(f.f_d)),
                subst: format!(
                    "Governing pier T = {gov_t:.0} lb; C = {gov_c:.0} lb ({} piers)",
                    pier_forces.len()
                ),
                result: format!("T = {gov_t:.0} lb; C = {gov_c:.0} lb"),
                check: None,
                note: format!(
                    "{}D resists overturning with {}W or {}E. {} D adds to compression.",
                    short(f.f_d),
                    short(f.f_w),
                    short(f.f_e),
                    if f.f_dc == 1.0 { "Full".into() } else { short(f.f_dc) }
                ),
            });
        }
    }

    // Force-transfer straps + zone aspect
    let mut straps = Vec::new();
    if input.method == DesignMethod::ForceTransfer {
        let v_gov = v_wind_plf.max(v_seis_plf);
        let zone = input.own.zone_aspect.unwrap_or(own::ZONE_ASPECT);
        straps = force_transfer_straps(&geom, v_gov)?;
        for s in &straps {
            let aspect = s.zone_length_ft / s.zone_height_ft.max(1e-6);
            let ok = aspect <= zone + 1e-9;
            let ratio = aspect / zone;
            passes &= ok;
            gov = gov.max(ratio);
            steps.push(Step {
                n: format!("5.{}", s.opening_index + 1),
                title: format!(
                    "Force-transfer {} zone at opening {}",
                    s.zone.label(),
                    s.opening_index + 1
                ),
                refs: vec![awc_confirm(
                    "SDPWS 2021 4.3.5.2",
                    "Force transfer around openings",
                )],
                formula: format!("Fv = v · h_zone; Fh = v · opening width; zone L/h ≤ {zone}"),
                subst: format!(
                    "v = {v_gov:.1} plf; h_zone = {:.2} ft; L_zone = {:.2} ft",
                    s.zone_height_ft, s.zone_length_ft
                ),
                result: format!(
                    "Vertical {:.0} lb; horizontal {:.0} lb; L/h = {aspect:.2}",
                    s.vertical_lb, s.horizontal_lb
                ),
                check: Some(Check {
                    ok,
                    text: format!("zone L/h = {aspect:.2} ≤ {zone}"),
                    ratio: Some(ratio),
                }),
                note: "Strap and corner connections are not designed.".into(),
            });
        }
        if straps.is_empty() && !geom.openings.is_empty() {
            steps.push(Step {
                n: "5.1".into(),
                title: "Force-transfer openings".into(),
                refs: vec![awc_confirm(
                    "SDPWS 2021 4.3.5.2",
                    "Force transfer around openings",
                )],
                formula: String::new(),
                subst: String::new(),
                result: "Full-height openings only — treated as segmented gaps".into(),
                check: None,
                note: String::new(),
            });
        }
    }

    // End posts
    let basis = Post::of(input);
    let post = check_end_post(&EndPostInput {
        basis,
        given: &input.own,
        nominal: input.end_post_nominal,
        plies: input.end_post_plies,
        hole_area_in2: input.end_post_hole_area_in2,
        tension_lb: gov_t,
        compression_lb: gov_c,
    });
    passes &= post.tension_ok && post.compression_ok;
    gov = gov.max(post.tension_ratio).max(post.compression_ratio);
    steps.extend(post.steps);

    // Sill anchorage
    let mut anchorage_ratio = None;
    let sill_v = v_wind_plf.max(v_seis_plf);
    if let Some(step) =
        check_sill_anchorage(sill_v, input.bolt_allowable_lb, input.bolt_spacing_in)
    {
        if let Some(c) = &step.check {
            passes &= c.ok;
            if let Some(r) = c.ratio {
                gov = gov.max(r);
                anchorage_ratio = Some(r);
            }
        }
        steps.push(step);
    }

    // Deflection
    let e = basis.e;
    let area = post.area_in2.max(0.1);
    let defl_for = |v_plf: f64, b_ft: f64| {
        deflection_eq_4_3_1(
            v_plf,
            input.height_ft,
            b_ft,
            e,
            area,
            ga,
            input.delta_a_in,
        )
    };

    let (defl_w, defl_e) = match input.method {
        DesignMethod::Perforated => {
            // b = Σb; v already = V/(Co Σb). Seismic deflection at strength-level shear.
            let v_w = v_wind_plf;
            let v_e_str = input.seismic_lb / (co.unwrap_or(1.0) * sum_b);
            (defl_for(v_w, sum_b), defl_for(v_e_str, sum_b))
        }
        DesignMethod::Segmented | DesignMethod::ForceTransfer => {
            let mut dw = 0.0_f64;
            let mut de = 0.0_f64;
            for p in &piers {
                dw = dw.max(defl_for(v_wind_plf, p.width_ft));
                let v_e_str = input.seismic_lb / sum_b;
                de = de.max(defl_for(v_e_str, p.width_ft));
            }
            (dw, de)
        }
    };

    steps.push(Step {
        n: "7.1".into(),
        title: "Shear wall deflection (Eq. 4.3-1)".into(),
        refs: vec![awc_confirm(
            "SDPWS 2021 4.3.2 / Eq. 4.3-1",
            "Shear wall deflection",
        )],
        formula: "δ = 8vh³/(EAb) + vh/(1000 Ga) + h·Δa/b".into(),
        subst: format!(
            "E = {e:.0} psi; A = {area:.2} in²; Ga = {ga:.1}; Δa = {:.3} in",
            input.delta_a_in
        ),
        result: format!("δ_wind = {defl_w:.4} in; δ_seis = {defl_e:.4} in"),
        check: None,
        note: if input.delta_a_in == 0.0 {
            "Δa = 0: anchorage slip is ignored. Wind uses ASD shear; seismic uses strength-level shear.".into()
        } else {
            "Wind uses ASD shear; seismic uses strength-level shear.".into()
        },
    });

    let mut drift_ratio = None;
    if let (Some(cd), Some(ie), Some(limit)) =
        (input.cd, input.ie, input.allowable_drift_in)
    {
        if cd > 0.0 && ie > 0.0 && limit > 0.0 {
            let delta = cd * defl_e / ie;
            let ratio = delta / limit;
            let ok = ratio <= 1.0;
            passes &= ok;
            gov = gov.max(ratio);
            drift_ratio = Some(ratio);
            steps.push(Step {
                n: "7.2".into(),
                title: "Seismic story drift".into(),
                refs: vec![awc_confirm(
                    "ASCE 7-22 12.12.1",
                    "Allowable story drift",
                )],
                formula: "Δ = Cd · δ / Ie".into(),
                subst: format!("Cd = {cd}; Ie = {ie}; δ = {defl_e:.4} in; limit = {limit:.3} in"),
                result: format!("Δ = {delta:.4} in"),
                check: Some(Check {
                    ok,
                    text: format!("{delta:.4} / {limit:.3} = {ratio:.2}"),
                    ratio: Some(ratio),
                }),
                note: String::new(),
            });
        }
    }

    Ok(WoodShearwallResult {
        passes,
        demand_capacity_ratio: gov,
        method: input.method,
        vn_plf: vn_adj,
        ga_kip_in: ga,
        v_wind_plf,
        v_seismic_plf: v_seis_plf,
        v_allow_wind_plf: v_allow_w,
        v_allow_seismic_plf: v_allow_e,
        co,
        governing_tension_lb: gov_t,
        governing_compression_lb: gov_c,
        tension_ratio: post.tension_ratio,
        compression_ratio: post.compression_ratio,
        anchorage_ratio,
        deflection_wind_in: defl_w,
        deflection_seismic_in: defl_e,
        drift_ratio,
        piers: pier_forces,
        straps,
        steps,
        assumptions: [
            format!(
                "ASD sheathing checks use ASCE 7-22 §2.4 factors {}W and {}E with SDPWS §4.1.4 allowables vn/{} (wind) and vn/{} (seismic).",
                short(f.f_w),
                short(f.f_e),
                factor(f.omega_w),
                short(f.omega_e)
            ),
            "Table vn and Ga values are transcribed aids and carry confirm flags until checked against the printed SDPWS.".into(),
            "Perforated and force-transfer methods are limited to blocked wood structural panels.".into(),
            "Hold-down devices, sill bolts (beyond entered allowables), and FTAO straps are demands only — connections are not designed.".into(),
            "Design aid only. A licensed engineer must review before relying on these values.".into(),
        ]
        .into_iter()
        .chain((!set.is_empty()).then(|| crate::own::own_note(&set, &input.own.why)))
        .chain(crate::own::left_out_notes(&typed.left_out(), "this wall"))
        .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_example_runs() {
        let r = evaluate(&WoodShearwallInput::simple_example()).unwrap();
        assert!(r.vn_plf > 0.0);
        assert!(!r.steps.is_empty());
        // 16 ft solid wall, 0.6*5000=3000 lb → v = 3000/16 = 187.5 plf
        assert!((r.v_wind_plf - 187.5).abs() < 0.1);
        // 0.7*4000=2800 → 175 plf
        assert!((r.v_seismic_plf - 175.0).abs() < 0.1);
        // 7/16 8d@6 vn=670
        assert!((r.vn_plf - 670.0).abs() < 1.0);
    }

    #[test]
    fn aspect_over_3_5_fails() {
        let mut inp = WoodShearwallInput::simple_example();
        inp.length_ft = 2.0; // h/b = 5
        inp.height_ft = 10.0;
        inp.wind_lb = 100.0;
        inp.seismic_lb = 100.0;
        let r = evaluate(&inp).unwrap();
        assert!(!r.passes);
        assert!(r.demand_capacity_ratio > 1.0);
    }

    #[test]
    fn seismic_aspect_reduces_narrow_pier() {
        let mut inp = WoodShearwallInput::simple_example();
        inp.length_ft = 3.0;
        inp.height_ft = 9.0; // h/b = 3 → 2b/h = 2/3
        inp.wind_lb = 0.0;
        inp.seismic_lb = 1000.0;
        inp.side_a = SheathingFace::WoodStructuralPanel {
            grade: PanelGrade::RatedSheathing,
            material: PanelMaterial::Osb,
            thickness: PanelThickness::T7_16,
            nail: CommonNail::N8d,
            spacing: EdgeSpacing::S4,
            face: FramingFace::TwoInch,
            blocked: true,
            inside_face_holdown: false,
        };
        let r = evaluate(&inp).unwrap();
        // vn=980 → /2.8 = 350; × 2/3 ≈ 233.3
        assert!((r.v_allow_seismic_plf - 980.0 / 2.8 * (2.0 / 3.0)).abs() < 0.5);
        // Wind allowable is not reduced
        assert!((r.v_allow_wind_plf - 980.0 / 2.0).abs() < 0.5);
    }

    #[test]
    fn both_sides_doubles_vn() {
        let mut inp = WoodShearwallInput::simple_example();
        inp.side_b = Some(inp.side_a.clone());
        let r = evaluate(&inp).unwrap();
        assert!((r.vn_plf - 1340.0).abs() < 1.0);
        assert!((r.ga_kip_in - 30.0).abs() < 1e-9);
    }

    #[test]
    fn gypsum_rejected_for_perforated() {
        let mut inp = WoodShearwallInput::perforated_example();
        inp.side_a = SheathingFace::Gypsum {
            thickness: GypsumThickness::Half,
            fastener: GypsumFastener::Nail,
            edge_spacing: GypsumEdgeSpacing::S7,
            blocked: true,
            orientation: GypsumOrientation::Perpendicular,
        };
        assert!(evaluate(&inp).is_err());
    }

    #[test]
    fn fiberboard_seismic_fails_when_wind_only() {
        let mut inp = WoodShearwallInput::simple_example();
        inp.side_a = SheathingFace::Fiberboard {
            thickness: FiberboardThickness::Half,
            spacing: FiberboardSpacing::S4,
        };
        inp.wind_lb = 100.0;
        inp.seismic_lb = 500.0;
        let r = evaluate(&inp).unwrap();
        assert!(!r.passes);
        assert!(r.v_allow_seismic_plf == 0.0);
    }

    #[test]
    fn perforated_co_and_end_holdowns() {
        let r = evaluate(&WoodShearwallInput::perforated_example()).unwrap();
        assert!(r.co.is_some());
        let co = r.co.unwrap();
        // Σb = 20-4 = 16; percent = 80%; max ho/h = 0.4 → column h/2; Co ≈ 0.91
        assert!((co - 0.91).abs() < 0.02);
        // Tension only at wall ends — pier tension reported as 0 in perforated pier list
        assert!(r.piers.iter().all(|p| p.tension_lb == 0.0));
        assert!(r.governing_tension_lb > 0.0);
    }

    #[test]
    fn force_transfer_straps() {
        let r = evaluate(&WoodShearwallInput::force_transfer_example()).unwrap();
        assert!(!r.straps.is_empty());
        let header = r
            .straps
            .iter()
            .find(|s| s.zone == TransferZone::Header)
            .unwrap();
        assert!(header.vertical_lb > 0.0);
        assert!(header.horizontal_lb > 0.0);
    }

    #[test]
    fn spf_applies_0_92() {
        let mut inp = WoodShearwallInput::simple_example();
        inp.framing_species = Species::Spf;
        let r = evaluate(&inp).unwrap();
        assert!((r.vn_plf - 670.0 * 0.92).abs() < 1.0);
    }
}
