//! Wood-frame shear wall design per SDPWS 2021 (NDS 2024 §1.1.1.4).

pub mod anchors;
mod checks;
mod evaluate;
mod methods;
mod line;
mod movers;
pub mod own;
pub mod portal;
pub mod share;
mod strap_zone;
mod tables;

pub use anchors::{Holdown, HoldownKind, StrapPlace};
pub use checks::{check_end_post, deflection_eq_4_3_1};
pub use line::{Line, LineOpening, LineWall, WallOfLine, evaluate, name as wall_name};
pub use movers::Moved;
pub use methods::{
    DesignMethod, Geometry, Opening, Pier, Transfer, TransferStrap, force_transfer, force_transfer_by, perforated_adjustment,
    pier_factors, strength_factor,
};
pub use strap_zone::StrapZone;
pub use tables::{
    EdgeSpacing, FaceCapacity, FiberboardSpacing, FiberboardThickness, GypsumEdgeSpacing,
    GypsumFastener, GypsumOrientation, GypsumThickness, LumberLayout, MaterialKind,
    PlasterFastener, PlasterSpacing, SheathingFace, combine_faces, lookup_face, perforated_co,
};

use serde::{Deserialize, Serialize};
use ses_calc::loads::TypedLoad;
use ses_check::{CalcError, Step};

use crate::diaphragm::{CommonNail, FramingFace, PanelGrade, PanelMaterial, PanelThickness};
use crate::lumber::{Grade, Species};
use crate::section::Nominal;

use own::OwnValues;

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

    /// Studs at 16 in. or closer, or panels laid across the studs: 7/16 in.
    /// panels with 8d nails take the 15/32 in. row (Table 4.3A footnote ?).
    #[serde(default)]
    pub studs_16: bool,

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

    /// SDS, for the vertical seismic effect on the dead load. `None`: left
    /// out, and the sheet says so.
    #[serde(default)]
    pub sds: Option<f64>,
    /// Net roof uplift along the wall from wind, strength level, plf.
    #[serde(default)]
    pub uplift_plf: f64,
    /// Dead load on the headers over the openings, plf. `None`: none is
    /// counted against the uplift they bring to the posts beside them.
    #[serde(default)]
    pub header_dead_plf: Option<f64>,

    #[serde(default)]
    pub holdown_kind: HoldownKind,
    /// A model of the maker's table. `None`: the lightest that holds.
    #[serde(default)]
    pub holdown_model: Option<String>,
    /// Thickness of the concrete under the wall, inches.
    #[serde(default = "six")]
    pub stem_in: f64,
    #[serde(default)]
    pub holdown_place: StrapPlace,
    #[serde(default = "yes")]
    pub cracked: bool,
    /// Strap at the corners of a force-transfer opening. `None`: the
    /// lightest that holds.
    #[serde(default)]
    pub strap_model: Option<String>,
    /// Length of those straps past the corner into the pier, inches.
    /// `None`: what hands their force to the sheathing.
    #[serde(default)]
    pub strap_reach_in: Option<f64>,
    /// Top of a portal frame's header above the plate; the wall's height
    /// when `None`.
    #[serde(default)]
    pub portal_height_ft: Option<f64>,

    /// Anchorage slip Δa for Eq. 4.3-1, inches. `None`: the hold-down's own
    /// stretch.
    #[serde(default)]
    pub delta_a_in: Option<f64>,
    #[serde(default = "half")]
    pub sill_bolt_dia_in: f64,
    #[serde(default = "one_and_a_half")]
    pub sill_in: f64,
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

    /// The other walls of this wall's line: they share the line's shear with
    /// it by equal movement, each its own kind, length and height.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_walls: Vec<LineWall>,
    /// The openings in them, each with the number of its wall.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_openings: Vec<LineOpening>,

    /// The engineer's own factors, table values and limits (ADR 0138).
    #[serde(default, skip_serializing_if = "own::is_blank")]
    pub own: OwnValues,
}

fn one_ply() -> u32 {
    1
}

fn six() -> f64 {
    6.0
}

fn half() -> f64 {
    0.5
}

fn one_and_a_half() -> f64 {
    1.5
}

fn yes() -> bool {
    true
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
            studs_16: false,
            framing_species: Species::DougFirLarch,
            framing_grade: Grade::No2,
            g_override: None,
            end_post_nominal: Nominal::N4x4,
            end_post_plies: 1,
            end_post_hole_area_in2: 0.0,
            end_post_unbraced_ft: None,
            sds: None,
            uplift_plf: 0.0,
            header_dead_plf: None,
            holdown_kind: HoldownKind::default(),
            holdown_model: None,
            stem_in: six(),
            holdown_place: StrapPlace::default(),
            cracked: true,
            strap_model: None,
            strap_reach_in: None,
            portal_height_ft: None,
            delta_a_in: None,
            sill_bolt_dia_in: half(),
            sill_in: one_and_a_half(),
            bolt_allowable_lb: None,
            bolt_spacing_in: None,
            cd: None,
            ie: None,
            allowable_drift_in: None,
            line_walls: Vec::new(),
            line_openings: Vec::new(),
            own: OwnValues::default(),
        }
    }
}

impl WoodShearwallInput {
    pub fn simple_example() -> Self {
        Self { sds: Some(0.5), ..Self::default() }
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
            sds: Some(0.5),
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
            sds: Some(0.5),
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

impl WoodShearwallInput {
    /// A garage door wall that stands alone: 9 ft plate, an 18 x 8 ft door
    /// between piers of 4'-2" and 3'-6", SW6 sheathing, cast-in straps in a
    /// 6 in. stem.
    pub fn garage_door_example() -> Self {
        Self {
            length_ft: 25.0 + 8.0 / 12.0,
            height_ft: 9.0,
            openings: vec![Opening { x_ft: 4.0 + 2.0 / 12.0, width_ft: 18.0, sill_ft: 0.0, height_ft: 8.0 }],
            wind_lb: 3900.0,
            seismic_lb: 1760.0,
            dead_plf: 120.0,
            sds: Some(0.52),
            studs_16: true,
            end_post_nominal: Nominal::N2x6,
            end_post_plies: 2,
            cd: Some(4.0),
            ie: Some(1.0),
            allowable_drift_in: Some(2.7),
            ..Self::default()
        }
    }
}

/// The hold-down of the wall, or one the table offers for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HoldownPick {
    pub device: Holdown,
    pub ratio: f64,
    /// Named by the engineer.
    pub typed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnchorBolts {
    pub dia_in: f64,
    pub sill_in: f64,
    pub allowable_lb: f64,
    pub spacing_in: f64,
    pub per_pier: Vec<u32>,
    pub ratio: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrapPick {
    pub model: String,
    pub allowable_lb: f64,
    pub force_lb: f64,
    pub fasteners: String,
    pub ratio: f64,
    /// Longest it runs past a corner, inches, and the worst of what its
    /// length asks of a pier.
    #[serde(default)]
    pub reach_in: f64,
    #[serde(default)]
    pub length_ratio: f64,
    /// Why a strap's length does not do, and what would put it right.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trouble: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PierForces {
    pub index: usize,
    pub width_ft: f64,
    pub unit_shear_wind_plf: f64,
    pub unit_shear_seismic_plf: f64,
    pub tension_lb: f64,
    pub compression_lb: f64,
    pub aspect: f64,
    /// The narrow-pier factor its capacity took.
    pub factor: f64,
    /// What its shear may be, ASD.
    pub allow_wind_plf: f64,
    pub allow_seismic_plf: f64,
    /// Between the hold-down and the far end post's centre.
    pub arm_ft: f64,
    pub tension_wind_lb: f64,
    pub tension_seismic_lb: f64,
    pub compression_wind_lb: f64,
    pub compression_seismic_lb: f64,
    /// What the headers beside it pull up on its end, net of their dead
    /// load, lb ASD: the worse end, and less than nothing where both ends are
    /// held down. Part of the tension above.
    pub header_wind_lb: f64,
    pub header_seismic_lb: f64,
    /// Its part of the line's shear, 0 to 1, and the shear over the movement
    /// it goes with, lb/in. In a perforated wall this is for comparison: the
    /// code's check takes the wall as one length.
    pub share_wind: f64,
    pub share_seismic: f64,
    /// The shear that is, ASD, lb.
    pub takes_wind_lb: f64,
    pub takes_seismic_lb: f64,
    pub stiff_wind: f64,
    pub stiff_seismic: f64,
    /// Its hold-down's stretch and the movement at its top, inches: wind at
    /// ASD, seismic at strength.
    pub slip_wind_in: f64,
    pub slip_seismic_in: f64,
    pub move_wind_in: f64,
    pub move_seismic_in: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WoodShearwallResult {
    pub passes: bool,
    /// A site value the check needs and does not have. It never passes then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
    pub demand_capacity_ratio: f64,
    pub method: DesignMethod,
    pub vn_plf: f64,
    pub ga_kip_in: f64,
    pub v_wind_plf: f64,
    pub v_seismic_plf: f64,
    pub v_allow_wind_plf: f64,
    pub v_allow_seismic_plf: f64,
    pub shear_ratio: f64,
    pub aspect_ratio: f64,
    pub co: Option<f64>,
    pub governing_tension_lb: f64,
    pub governing_compression_lb: f64,
    pub tension_ratio: f64,
    pub compression_ratio: f64,
    /// The end post's bearing on the sill plate.
    pub plate_ratio: f64,
    pub anchorage_ratio: Option<f64>,
    /// `None` when the dead load holds the wall down.
    pub holdown: Option<HoldownPick>,
    pub holdown_ratio: Option<f64>,
    /// Every hold-down of the kind picked, weakest first.
    pub offers: Vec<HoldownPick>,
    /// What the overturning arm leaves of a pier's width, inches.
    pub end_off_in: f64,
    pub bolts: Option<AnchorBolts>,
    pub strap: Option<StrapPick>,
    pub transfer: Option<Transfer>,
    /// The part of the wall that takes each corner strap's force.
    #[serde(default)]
    pub strap_zones: Vec<StrapZone>,
    pub portal: Option<portal::Portal>,
    pub deflection_wind_in: f64,
    pub deflection_seismic_in: f64,
    pub drift_ratio: Option<f64>,
    /// The lines of the deflection, load by load.
    #[serde(default)]
    pub moved: Vec<Moved>,
    /// The walls that share the shear with this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<Line>,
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

/// A face's row of the table. A 7/16 in. panel with 8d nails on studs at
/// 16 in. takes the 15/32 in. row's strength and keeps its own stiffness.
fn face_row(face: &SheathingFace, studs_16: bool) -> Result<FaceCapacity, CalcError> {
    let row = lookup_face(face)?;
    let mut thicker = face.clone();
    if let SheathingFace::WoodStructuralPanel { thickness, nail: CommonNail::N8d, .. } = &mut thicker
        && *thickness == PanelThickness::T7_16
        && studs_16
    {
        *thickness = PanelThickness::T15_32;
        return Ok(FaceCapacity { vn: lookup_face(&thicker)?.vn, ..row });
    }
    Ok(row)
}

/// One face's capacity with the engineer's own vn and Ga in it. Sheathing
/// the tables do not list works once both are typed.
fn face_of(face: &SheathingFace, studs_16: bool, vn: Option<f64>, ga: Option<f64>) -> Result<FaceCapacity, CalcError> {
    let row = match (face_row(face, studs_16), vn, ga) {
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
/// `vn` of the answer is for wind; seismic has its own.
fn combined(input: &WoodShearwallInput) -> Result<(FaceCapacity, f64, String), CalcError> {
    let geom = Geometry { length_ft: input.length_ft, height_ft: input.height_ft, openings: input.openings.clone() };
    let piers = geom.piers()?;
    // Pier aspect for both-sides combination (use governing / narrowest pier).
    let max_aspect = piers
        .iter()
        .map(|p| input.height_ft / p.width_ft)
        .fold(0.0_f64, f64::max);

    let face_a = face_of(&input.side_a, input.studs_16, input.own.vn_a, input.own.ga_a)?;
    let face_b = match &input.side_b {
        Some(b) => Some(face_of(b, input.studs_16, input.own.vn_b, input.own.ga_b)?),
        None => None,
    };
    let (vn_raw, vn_seismic, ga, combine_note) = combine_faces(&face_a, face_b.as_ref(), max_aspect);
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
    Ok((combined, vn_seismic, combine_note))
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

    /// One 3:1 pier: 1.25 - 0.125 x 3 on wind and seismic alike.
    #[test]
    fn a_narrow_pier_is_cut_for_wind_too() {
        let mut inp = WoodShearwallInput::simple_example();
        (inp.length_ft, inp.height_ft, inp.wind_lb, inp.seismic_lb) = (3.0, 9.0, 1000.0, 1000.0);
        let r = evaluate(&inp).unwrap();
        assert!((r.v_allow_seismic_plf - 670.0 / 2.8 * 0.875).abs() < 1e-6);
        assert!((r.v_allow_wind_plf - 670.0 / 2.0 * 0.875).abs() < 1e-6);
    }

    /// A garage door wall by hand. Piers 4.167 and 3.5 ft, 9 ft tall, share
    /// 0.6W = 2340 lb so that both move 0.5505 in.: solved apart from this
    /// code, on the same equation, 1344.6 and 995.4 lb.
    #[test]
    fn a_garage_door_wall_by_hand() {
        let i = WoodShearwallInput::garage_door_example();
        let r = evaluate(&i).unwrap();
        let p = &r.piers;
        assert!((p[0].unit_shear_wind_plf - 322.71).abs() < 0.05, "{:?}", p[0]);
        assert!((p[1].unit_shear_wind_plf - 284.39).abs() < 0.05);
        assert!(p.iter().all(|p| (p.move_wind_in - 0.5505).abs() < 1e-4 && (p.move_seismic_in - p.stiff_seismic.recip() * p.share_seismic * 1760.0).abs() < 1e-9));
        // 365 plf x (1.25 - 0.125 x 2.16), the narrow-pier factor once.
        assert!((r.shear_ratio - 322.71 / 357.7).abs() < 0.001, "{}", r.shear_ratio);
        // Moments about the far post: (322.71 x 4.167 x 9 - 72 x 4.167 x 1.958) / 3.917.
        assert!((p[0].tension_wind_lb - 2939.8).abs() < 2.0, "{}", p[0].tension_wind_lb);
        assert!((p[1].tension_wind_lb - 2630.4).abs() < 2.0, "{}", p[1].tension_wind_lb);
        let h = r.holdown.as_ref().unwrap();
        assert_eq!(h.device.model, "STHD14");
        assert!((h.ratio - 2939.8 / 3065.0).abs() < 0.001);
        // 1/2 in. bolts: 648 x 1.6 over 323 plf.
        assert_eq!(r.bolts.as_ref().unwrap().spacing_in, 32.0);
        // On the plain 7/16 row there is less to spare.
        let plain = evaluate(&WoodShearwallInput { studs_16: false, ..i.clone() }).unwrap();
        assert!((plain.shear_ratio - 0.983).abs() < 0.001, "{}", plain.shear_ratio);
        // As a portal frame: 2 x 1400 lb seismic, x 1.4 for wind; its straps
        // must hold 3500 lb, which STHD14 does not at the end of a 6 in. stem.
        let q = evaluate(&WoodShearwallInput { method: DesignMethod::PortalFrame, ..i }).unwrap();
        let frame = q.portal.as_ref().unwrap();
        assert!((frame.allow_seismic_lb - 2800.0).abs() < 1e-6 && (frame.allow_wind_lb - 3920.0).abs() < 1e-6);
        assert!((q.shear_ratio - 2340.0 / 3920.0).abs() < 1e-9);
        assert!((q.holdown_ratio.unwrap() - 3500.0 / 2685.0).abs() < 1e-9 && !q.passes);
    }

    #[test]
    fn a_typed_holdown_is_rated_and_an_unknown_one_refused() {
        let mut i = WoodShearwallInput::garage_door_example();
        i.holdown_model = Some("STHD10".into());
        let r = evaluate(&i).unwrap();
        assert!(r.holdown_ratio.unwrap() > 1.0 && !r.passes);
        i.holdown_model = Some("XYZ".into());
        assert!(evaluate(&i).is_err());
    }

    /// Vertical seismic and roof uplift both add to the pull.
    #[test]
    fn sds_and_roof_uplift_add_tension() {
        let mut i = WoodShearwallInput::simple_example();
        let pull = |i: &WoodShearwallInput| {
            let p = evaluate(i).unwrap().piers[0].clone();
            (p.tension_wind_lb, p.tension_seismic_lb)
        };
        let a = pull(&i);
        i.sds = Some(1.0);
        let b = pull(&i);
        assert!(b.1 > a.1 + 50.0 && b.0 == a.0);
        i.uplift_plf = 100.0;
        assert!(pull(&i).0 > b.0 + 300.0);
    }

    /// Two 4 ft piers either side of a 10 ft opening, 200 plf of uplift: the
    /// header adds 0.6 x 200 x 5 = 600 lb to each pier's pull; 100 plf of dead
    /// on it leaves 300 lb. Wind only, no help to a pier's free end, and
    /// compression stays.
    #[test]
    fn a_header_pulls_on_the_posts_beside_it() {
        let run = |header_dead_plf, openings: Vec<Opening>| {
            let i = WoodShearwallInput { length_ft: 18.0, height_ft: 9.0, openings, uplift_plf: 200.0, header_dead_plf, delta_a_in: Some(0.0), sds: Some(0.5), ..WoodShearwallInput::simple_example() };
            evaluate(&i).unwrap().piers
        };
        let door = || vec![Opening { x_ft: 4.0, width_ft: 10.0, sill_ft: 0.0, height_ft: 7.0 }];
        let (bare, with) = (run(None, door()), run(Some(100.0), door()));
        for (a, b) in bare.iter().zip(&with) {
            assert!((a.header_wind_lb - 600.0).abs() < 1e-6 && (b.header_wind_lb - 300.0).abs() < 1e-6);
            assert!((a.tension_wind_lb - b.tension_wind_lb - 300.0).abs() < 1e-6, "{a:?} {b:?}");
            assert_eq!((a.tension_seismic_lb, a.compression_lb), (b.tension_seismic_lb, b.compression_lb));
        }
        // More dead than uplift: the free end is still pulled as before.
        assert_eq!(run(Some(900.0), door())[0].header_wind_lb, 0.0);
        assert_eq!(run(None, Vec::new())[0].header_wind_lb, 0.0);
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
        let r = evaluate(&WoodShearwallInput { sds: None, ..WoodShearwallInput::perforated_example() }).unwrap();
        assert!(r.co.is_some());
        let co = r.co.unwrap();
        // Σb = 20-4 = 16; percent = 80%; max ho/h = 0.4 → column h/2; Co ≈ 0.91
        assert!((co - 0.91).abs() < 0.02);
        // V h / (Co Σb) less 0.6 of the dead load on half the end pier: the
        // 6 ft one, 2400 x 10 / (0.91 x 16) - 60 x 3.
        assert!((r.governing_tension_lb - (2450.0 * 10.0 / (co * 16.0) - 180.0)).abs() < 1.0, "{}", r.governing_tension_lb);
    }

    #[test]
    fn force_transfer_straps() {
        let r = evaluate(&WoodShearwallInput::force_transfer_example()).unwrap();
        assert!(!r.straps.is_empty());
        // 0.6 x 4500 = 2700 lb: va = 2700 x 10 / 16 / 6 = 281 plf over 4 ft.
        assert!((r.straps[0].force_lb - 1125.0).abs() < 1e-6);
        // Solved apart from this code, on Eq. 4.3-1 with each way's height:
        // 634.6 and 2065.4 lb wind, 486.8 and 1613.2 lb seismic.
        let p = &r.piers;
        assert!((p[0].takes_wind_lb - 634.6).abs() < 0.1 && (p[1].takes_seismic_lb - 1613.2).abs() < 0.1, "{p:?}");
        assert!((p[0].move_wind_in - 0.3064).abs() < 1e-4 && (p[1].move_wind_in - r.deflection_wind_in).abs() < 1e-9);
        // The wide pier answers for 2065.4 x 16 / 2700 - 8 = 4.239 ft of the
        // 4 ft opening, so the narrow one's strap works the other way.
        let s = r.strap.unwrap();
        assert!((s.force_lb - 281.25 * 4.239).abs() < 0.5 && r.straps[0].left_lb < 0.0, "{s:?}");
        assert_eq!(s.model, "CS18");
        // Seismic asks more length: T = 1613.2 x 16 / 2100 - 8 = 4.291 ft, so
        // F = 218.75 x 4.291 over 1205 / 2.8 plf.
        let z = &r.strap_zones[1];
        assert!((z.need_nails_ft - 218.75 * 4.291 / 430.357).abs() < 1e-3 && z.load == "seismic" && z.governs == "nails into the sheathing", "{z:?}");
        assert!((z.need_beside_ft - 131.25 * 4.291 / (430.357 - 131.25)).abs() < 1e-3 && z.ratio < 1.0);
    }

    /// The code's uniform shear is checked as written, and the stiffness split
    /// beside it.
    #[test]
    fn a_perforated_wall_shows_the_split_beside_the_code() {
        let r = evaluate(&WoodShearwallInput::perforated_example()).unwrap();
        let p = &r.piers;
        assert!((p.iter().map(|p| p.share_wind).sum::<f64>() - 1.0).abs() < 1e-9 && p.iter().all(|q| q.unit_shear_wind_plf == p[0].unit_shear_wind_plf));
        assert!((p[0].move_seismic_in - p[1].move_seismic_in).abs() < 1e-9);
        let split = r.steps.iter().find(|s| s.n == "3.6").unwrap();
        assert!(split.check.as_ref().is_some_and(|c| c.ok) && split.note.contains("That check stands as written"));
    }

    /// The same walls, wide and narrow: the wide one takes more than its
    /// width's part, and one opening splits by width as T555 has it.
    #[test]
    fn a_wide_segment_takes_more() {
        let door = Opening { x_ft: 4.0, width_ft: 4.0, sill_ft: 0.0, height_ft: 10.0 };
        let i = WoodShearwallInput { length_ft: 16.0, openings: vec![door], ..WoodShearwallInput::default() };
        let r = evaluate(&i).unwrap();
        assert!(r.piers[1].share_wind > 8.0 / 12.0 && (r.piers[0].share_wind + r.piers[1].share_wind - 1.0).abs() < 1e-9);
        assert!((r.piers[0].move_wind_in - r.piers[1].move_wind_in).abs() < 1e-9);
        // A slip typed for every pier: still alike.
        let r = evaluate(&WoodShearwallInput { delta_a_in: Some(0.125), ..i }).unwrap();
        assert!((r.piers[0].move_seismic_in - r.piers[1].move_seismic_in).abs() < 1e-9 && r.piers[0].share_wind < 4.0 / 12.0);
    }

    #[test]
    fn spf_applies_0_92() {
        let mut inp = WoodShearwallInput::simple_example();
        inp.framing_species = Species::Spf;
        let r = evaluate(&inp).unwrap();
        assert!((r.vn_plf - 670.0 * 0.92).abs() < 1.0);
    }
}
