//! Turn typed forces, or a diaphragm line, into load cases, the base
//! demand of each, and the forces in each pier and lintel.

use serde_json::Value;
use ses_concrete::rebar::Bar;
use ses_concrete::wall::{
    BarAt, Cantilever, ConcreteSlice, LintelStm, LintelStmInput, OpeningForces, PierForce,
    RectOpening, SectionStrength, ShearInput, demand_ratio, finite, lintel_stm, net_wall,
    opening_forces_with, section_at, shear_report, solid_elevation,
};

use super::own::{ASD_E, ASD_W, OwnValues, short};
use super::{LoadKind, LoadSource, SpecialWallInput, count};

/// One lateral force of a case, as the free body diagram draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct AppliedForce {
    pub name: String,
    pub kips: f64,
    pub height_in: f64,
    pub note: String,
}

/// One load type acting alone, and what it does to the wall.
pub struct LoadCase {
    pub name: String,
    pub kind: LoadKind,
    pub forces: Vec<AppliedForce>,
    /// Cs times the net concrete weight, lb. Seismic case only.
    pub cs_w_lb: f64,
    /// Shear and moment at the wall station, lb and lb-in.
    pub vu_lb: f64,
    pub mu_lb_in: f64,
    pub cut: OpeningForces,
    /// Point loads factored to go with this case, (x in, lb): most and
    /// least compression.
    pub points_max: Vec<(f64, f64)>,
    pub points_min: Vec<(f64, f64)>,
}

impl LoadCase {
    pub fn point_total(&self, most: bool) -> f64 {
        let list = if most { &self.points_max } else { &self.points_min };
        list.iter().map(|(_, p)| p).sum()
    }
}

/// Everything the loads settle before any reinforcement is chosen.
pub struct Loads {
    pub cases: Vec<LoadCase>,
    pub pu_lb: f64,
    /// A horizontal cut of the wall is solid at `y_station`; that section is
    /// checked. When it is not, the piers and lintels are the section.
    pub full_section: bool,
    pub y_station_in: f64,
    pub weight_kips: f64,
    pub y_cg_in: f64,
    pub notes: Vec<String>,
    pub warnings: Vec<String>,
}

/// What the loads say about the web: the inputs of the minimum design.
pub struct Facts {
    pub vu_wall_lb: f64,
    /// Vu ≤ Acv λ √f′c for the wall (when a solid cut exists) and every
    /// pier: Table 11.6.1 may replace 0.0025 (18.10.2.1).
    pub low_shear: bool,
    pub two_required: bool,
    pub two_reason: String,
}

pub struct CheckedSegment {
    pub name: String,
    pub role: String,
    pub shape: String,
    pub case: String,
    pub length_in: f64,
    pub vu_kips: f64,
    pub mu_kip_ft: f64,
    pub pu_kips: f64,
    /// Gravity on the segment with this case, most compression, kips.
    pub gravity_kips: f64,
    pub shear_stress_psi: f64,
    pub sigma_max_psi: f64,
    pub sigma_min_psi: f64,
    pub flexure_ratio: f64,
    pub shear_ratio: f64,
    pub axial_ratio: f64,
    /// 18.10.2.2 for a pier that is a wall segment: demand / the limit that
    /// asks for two curtains. Zero when two curtains are provided.
    pub curtain_ratio: f64,
    /// 18.10.6.3 at the pier edge: σ / 0.2 f′c. Zero for a wall pier and a lintel.
    pub edge_ratio: f64,
    pub note: String,
    /// Where the segment is in the wall, inches from the left end and base.
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    /// The strut-and-tie model of a lintel.
    pub stm: Option<LintelStm>,
}

impl CheckedSegment {
    fn worst(&self) -> f64 {
        self.flexure_ratio
            .max(self.shear_ratio)
            .max(self.axial_ratio)
            .max(self.curtain_ratio)
            .max(self.edge_ratio)
    }
}

/// 0.6 wind, 0.7 seismic, 1.0 earth, or the engineer's. Anything else is
/// not converted.
fn kind_and_factor(governing: &str, o: &OwnValues) -> Option<(LoadKind, f64)> {
    if governing.contains("0.7E") {
        Some((LoadKind::Seismic, o.asd_e.unwrap_or(ASD_E)))
    } else if governing.contains("0.6W") {
        Some((LoadKind::Wind, o.asd_w.unwrap_or(ASD_W)))
    } else if governing.contains("1.0H") {
        Some((LoadKind::Earth, 1.0))
    } else {
        None
    }
}

/// A pier is a wall pier (18.10.8) when it is tall for its length and not
/// long for its thickness. A taller pier that is long for its thickness is
/// a wall segment and follows the wall rules.
pub fn is_wall_pier(p: &PierForce, tw: f64) -> bool {
    let length = p.x1 - p.x0;
    length > 1e-9 && (p.y1 - p.y0) / length >= 2.0 - 1e-9 && length / tw <= 6.0 + 1e-9
}

pub(crate) fn rects_of(input: &SpecialWallInput) -> Vec<RectOpening> {
    input
        .openings
        .iter()
        .map(|o| RectOpening {
            x: o.x_ft * 12.0,
            sill: o.sill_ft * 12.0,
            width: o.width_ft * 12.0,
            height: o.height_ft * 12.0,
        })
        .collect()
}

pub fn loads(input: &SpecialWallInput, diaphragm: Option<&Value>) -> Result<Loads, String> {
    if input.hw_ft <= 0.0 || input.lw_ft <= 0.0 || input.tw_in <= 0.0 {
        return Err("wall length, thickness and height must be greater than zero".into());
    }
    let lw = input.lw_ft * 12.0;
    let hw = input.hw_ft * 12.0;
    let rects = rects_of(input);
    let net = net_wall(lw, hw, &rects)?;
    let weight_lb = net.area * input.tw_in / 1728.0 * input.unit_weight_pcf.max(0.0);
    let seismic_lb = if input.include_self_weight {
        input.cs.max(0.0) * weight_lb
    } else {
        0.0
    };
    let (applied, notes, warnings) = applied_forces(input, diaphragm);
    let (y_station, full_section) = match solid_elevation(hw, &rects) {
        Some(y) => (y, true),
        None => (0.0, false),
    };
    let mut kinds: Vec<LoadKind> = Vec::new();
    for kind in [LoadKind::Wind, LoadKind::Seismic, LoadKind::Earth] {
        let has_force = applied.iter().any(|(k, _)| *k == kind);
        if has_force || (kind == LoadKind::Seismic && seismic_lb > 0.0) {
            kinds.push(kind);
        }
    }
    if kinds.is_empty() {
        kinds.push(LoadKind::Seismic);
    }
    let q = super::gravity::LoadFactors::of(input);
    let mut cases = Vec::new();
    for kind in kinds {
        let forces: Vec<AppliedForce> = applied
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, f)| f.clone())
            .collect();
        let cs_w_lb = if kind == LoadKind::Seismic {
            seismic_lb
        } else {
            0.0
        };
        let diagram = Cantilever {
            forces: forces
                .iter()
                .map(|f| (f.kips * 1000.0, f.height_in))
                .collect(),
            w_seis: cs_w_lb,
            y_cg: net.y_cg,
        };
        let coupled = input.lintel_role == super::LintelRole::Coupling;
        let cut = opening_forces_with(lw, input.tw_in, hw, &rects, &diagram, coupled)?;
        let (vu_lb, mu_lb_in) = diagram.at(y_station);
        let name = if forces.is_empty() && cs_w_lb <= 0.0 {
            "No lateral load".to_string()
        } else {
            kind.label().to_string()
        };
        let factored: Vec<(f64, super::gravity::Factored)> = input
            .point_loads
            .iter()
            .map(|p| (p.x_ft * 12.0, super::gravity::with_lateral(p, kind, &q)))
            .collect();
        cases.push(LoadCase {
            name,
            kind,
            forces,
            cs_w_lb,
            vu_lb,
            mu_lb_in,
            cut,
            points_max: factored.iter().map(|(x, f)| (*x, f.max_lb)).collect(),
            points_min: factored.iter().map(|(x, f)| (*x, f.min_lb)).collect(),
        });
    }
    let mut warnings = warnings;
    if !full_section {
        warnings.push(
            "No horizontal cut of this wall is solid. Shear and flexure are the piers and lintels."
                .into(),
        );
    }
    Ok(Loads {
        cases,
        pu_lb: axial_lb(input, diaphragm),
        full_section,
        y_station_in: y_station,
        weight_kips: weight_lb / 1000.0,
        y_cg_in: net.y_cg,
        notes,
        warnings,
    })
}

impl Loads {
    pub fn station_name(&self) -> String {
        if self.y_station_in.abs() < 1e-6 {
            "base".into()
        } else {
            format!("{:.2} ft above the base", self.y_station_in / 12.0)
        }
    }

    /// Largest strength-level top force of any one case, kips.
    pub fn top_vu_kips(&self) -> f64 {
        self.cases
            .iter()
            .map(|c| c.forces.iter().map(|f| f.kips).sum::<f64>())
            .fold(0.0_f64, f64::max)
    }

    pub fn facts(&self, input: &SpecialWallInput) -> Facts {
        let tw = input.tw_in;
        let lw = input.lw_ft * 12.0;
        let hw = input.hw_ft * 12.0;
        let sq = input.lambda * input.fc_psi.max(0.0).sqrt();
        let acv = lw * tw;
        let vu_wall = self.cases.iter().map(|c| c.vu_lb).fold(0.0_f64, f64::max);
        let ses_concrete::wall::Factors { v_two: two, t_two, .. } = input.factors();
        let mut low = true;
        let mut reasons: Vec<String> = Vec::new();
        if vu_wall > acv * sq {
            low = false;
        }
        if self.full_section {
            if hw / lw >= 2.0 - 1e-9 {
                reasons.push(format!("hw/ℓw = {:.2} ≥ 2 (18.10.2.2)", hw / lw));
            } else if vu_wall > two * acv * sq {
                reasons.push(format!(
                    "Vu = {:.1} kip > {} Acv λ√f′c = {:.1} kip (18.10.2.2)",
                    vu_wall / 1000.0,
                    short(two),
                    two * acv * sq / 1000.0
                ));
            }
        }
        for case in &self.cases {
            for (n, p) in case.cut.piers.iter().enumerate() {
                let length = p.x1 - p.x0;
                if length <= 1e-9 {
                    continue;
                }
                if p.v / (tw * length) > sq {
                    low = false;
                }
                if !is_wall_pier(p, tw) {
                    let hl = (p.y1 - p.y0) / length;
                    if hl >= 2.0 - 1e-9 {
                        reasons.push(format!(
                            "pier {} is a wall segment with h/ℓ = {hl:.2} ≥ 2 (18.10.2.2)",
                            n + 1
                        ));
                    } else if p.v > two * length * tw * sq {
                        reasons.push(format!(
                            "pier {} has V = {:.1} kip > {} Acv λ√f′c = {:.1} kip (18.10.2.2)",
                            n + 1,
                            p.v / 1000.0,
                            short(two),
                            two * length * tw * sq / 1000.0
                        ));
                    }
                }
            }
        }
        if tw > t_two + 1e-9 {
            reasons.insert(
                0,
                format!("tw = {tw:.1} in is more than {} in (11.7.2.3)", short(t_two)),
            );
        }
        reasons.dedup();
        Facts {
            vu_wall_lb: vu_wall,
            low_shear: low,
            two_required: !reasons.is_empty(),
            two_reason: reasons.join("; "),
        }
    }
}

/// The checked segments: each case alone, the governing one kept.
pub fn segments(input: &SpecialWallInput, loads: &Loads) -> Vec<CheckedSegment> {
    let mut merged: Vec<CheckedSegment> = Vec::new();
    for (k, case) in loads.cases.iter().enumerate() {
        let these = case_segments(input, case);
        if k == 0 {
            merged = these;
            continue;
        }
        for (slot, next) in merged.iter_mut().zip(these) {
            let top = |a: f64, b: f64| a.max(b);
            let (fx, sh, ax, cu, ed) = (
                top(slot.flexure_ratio, next.flexure_ratio),
                top(slot.shear_ratio, next.shear_ratio),
                top(slot.axial_ratio, next.axial_ratio),
                top(slot.curtain_ratio, next.curtain_ratio),
                top(slot.edge_ratio, next.edge_ratio),
            );
            if next.worst() > slot.worst() {
                *slot = next;
            }
            slot.flexure_ratio = fx;
            slot.shear_ratio = sh;
            slot.axial_ratio = ax;
            slot.curtain_ratio = cu;
            slot.edge_ratio = ed;
        }
    }
    merged
}

fn case_segments(input: &SpecialWallInput, case: &LoadCase) -> Vec<CheckedSegment> {
    let factors = input.factors();
    let q = super::gravity::LoadFactors::of(input);
    let tw = input.tw_in;
    let sq = input.lambda * input.fc_psi.max(0.0).sqrt();
    let two = input.curtains.count() >= 2;
    let mut segments = Vec::new();
    let mut pier_n = 0;
    let pu_entered = input.pu_kips.unwrap_or(0.0) * 1000.0;
    let g_max = super::gravity::on_piers(&case.cut.piers, &case.points_max, pu_entered);
    let g_min = super::gravity::on_piers(&case.cut.piers, &case.points_min, pu_entered);
    for (k, p) in case.cut.piers.iter().enumerate() {
        pier_n += 1;
        let length = p.x1 - p.x0;
        let (gmax, gmin) = (g_max[k], g_min[k]);
        let (flex, shear, axial) = pier_ratios(input, p, length, gmax, gmin);
        let hl = (p.y1 - p.y0) / length;
        let wall_pier = is_wall_pier(p, tw);
        let slender = !wall_pier && hl >= 2.0 - 1e-9;
        let sigma_edge =
            (gmax + p.axial.abs()).max(0.0) / (length * tw) + 6.0 * p.m.abs() / (tw * length * length);
        let edge_ratio = if wall_pier {
            0.0
        } else {
            finite(sigma_edge / (factors.sigma * input.fc_psi.max(1.0)))
        };
        let curtain_ratio = if wall_pier || two {
            0.0
        } else {
            finite((hl / 2.0).max(p.v / (factors.v_two * length * tw * sq.max(1e-9))))
        };
        let mut note = if wall_pier {
            format!(
                "This segment is a wall pier (18.10.8): h/ℓ = {hl:.2} ≥ 2 and ℓ/tw = {:.1} ≤ 6. Column-like ties are not designed on this sheet.",
                length / tw
            )
        } else if slender {
            format!(
                "Taller than twice its length (h/ℓ = {hl:.2}) but ℓ/tw = {:.1} > 6, so it is a wall segment and follows the wall rules (two curtains, 18.10.2.2). Shear is shared by pier length; the end moment is the pier shear times half the band height.",
                length / tw
            )
        } else if input.lintel_role == super::LintelRole::Gravity {
            "Lintels are not in the lateral system, so this pier, with the wall above it, is its own cantilever: shear and the whole moment at the foot of the band are shared by pier length, and there is no push-pull couple.".into()
        } else {
            "Shear is shared by pier length. The end moment is the pier shear times half the band height; the rest of the overturning is the axial couple.".into()
        };
        if !wall_pier {
            note.push_str(&format!(
                " Edge stress {sigma_edge:.0} psi against {} f′c = {:.0} psi (18.10.6.3).",
                short(factors.sigma),
                factors.sigma * input.fc_psi
            ));
            if edge_ratio > 1.0 {
                note.push_str(
                    " Above it, a special boundary element is asked for at the pier edge; this sheet does not design one there. Lengthen the pier, lower the force, or design the edge separately.",
                );
            }
        }
        if curtain_ratio > 1.0 {
            note.push_str(" Two curtains are asked for by 18.10.2.2 and one is provided.");
        }
        if gmax.abs() > 1e-6 || gmin.abs() > 1e-6 {
            note.push_str(&format!(
                " Gravity on this pier: {:.1} kip most, {:.1} kip least ({}); checked with the couple both ways.",
                gmax / 1000.0,
                gmin / 1000.0,
                super::gravity::label_with(case.kind, &q)
            ));
        }
        segments.push(CheckedSegment {
            name: format!("Pier {pier_n}"),
            role: "pier".into(),
            shape: if wall_pier { "wall pier" } else { "" }.into(),
            case: case.name.clone(),
            length_in: length,
            vu_kips: p.v / 1000.0,
            mu_kip_ft: p.m / 12_000.0,
            pu_kips: p.axial / 1000.0,
            gravity_kips: gmax / 1000.0,
            shear_stress_psi: p.shear_stress,
            sigma_max_psi: p.sigma_max,
            sigma_min_psi: p.sigma_min,
            flexure_ratio: flex,
            shear_ratio: shear,
            axial_ratio: axial,
            curtain_ratio,
            edge_ratio,
            note,
            x0: p.x0,
            x1: p.x1,
            y0: p.y0,
            y1: p.y1,
            stm: None,
        });
    }
    for (i, lintel) in case.cut.lintels.iter().enumerate() {
        let opening = input.openings.iter().find(|o| {
            (o.x_ft * 12.0 - lintel.x0).abs() < 1e-2
                && ((o.sill_ft + o.height_ft) * 12.0 - lintel.head).abs() < 1e-2
        });
        let Some(opening) = opening else {
            continue;
        };
        // Gravity from point loads over the opening: with the lateral case,
        // and alone. The strut-and-tie model takes the larger shear.
        let rects = rects_of(input);
        let alone: Vec<(f64, f64)> = input
            .point_loads
            .iter()
            .map(|p| (p.x_ft * 12.0, super::gravity::alone(p, &q).0))
            .collect();
        let (vg, mg) = super::gravity::on_lintel(lintel, &rects, &case.points_max);
        let (vg_alone, mg_alone) = super::gravity::on_lintel(lintel, &rects, &alone);
        let vu_lintel = (lintel.v + vg).max(vg_alone);
        let cover = input.cover_in.unwrap_or(0.0);
        let stm = lintel_stm(LintelStmInput {
            ln: lintel.width,
            h: lintel.depth,
            t: input.tw_in,
            fc: input.fc_psi,
            fy: input.fy_psi,
            fyt: input.fyt_psi,
            lambda: input.lambda,
            cover,
            chord_count: count(opening.lintel_count),
            chord_bar: opening.lintel_bar,
            hook_bar: opening.hook_bar,
            hook_spacing: opening.hook_spacing_in.max(0.0),
            rho_h: rho(
                input.curtains.count(),
                input.horizontal_bar,
                input.horizontal_spacing_in,
                input.tw_in,
            ),
            rho_v: rho(
                input.curtains.count(),
                input.vertical_bar,
                input.vertical_spacing_in,
                input.tw_in,
            )
            .max(if opening.hook_spacing_in > 0.0 {
                opening.hook_bar.area() / (input.tw_in * opening.hook_spacing_in)
            } else {
                0.0
            }),
            vu: vu_lintel,
            seismic: lintel.coupling,
            factors,
        });
        let mut note = if lintel.coupling {
            lintel_note(&stm, factors.v_diag)
        } else {
            "Not counted in the lateral system (input): a lintel for gravity only, so 18.10.7 does not apply and the strut-and-tie model uses the ordinary 0.85 f′c strut and fy ties. It still rides along as the wall drifts (18.14): it will crack at its ends in a large earthquake, which is the point of leaving it out. The piers beside it take the whole overturning.".to_string()
        };
        if vg_alone > 1e-6 || vg > 1e-6 {
            note.push_str(&format!(
                " Point loads over the opening add {:.1} kip end shear with the {} case ({:.1} kip-ft simple-span moment) and {:.1} kip alone ({:.1} kip-ft); the model uses Vu = {:.1} kip.",
                vg / 1000.0,
                case.kind.label().to_lowercase(),
                mg / 12_000.0,
                vg_alone / 1000.0,
                mg_alone / 12_000.0,
                vu_lintel / 1000.0
            ));
        }
        let name = if opening.name.trim().is_empty() {
            format!("Lintel {}", i + 1)
        } else {
            format!("Lintel {}", opening.name.trim())
        };
        segments.push(CheckedSegment {
            name,
            role: "lintel".into(),
            shape: if lintel.coupling { "coupling beam" } else { "gravity lintel" }.into(),
            case: case.name.clone(),
            length_in: lintel.depth,
            vu_kips: vu_lintel / 1000.0,
            mu_kip_ft: lintel.m / 12_000.0,
            pu_kips: 0.0,
            gravity_kips: vg_alone.max(vg) / 1000.0,
            shear_stress_psi: lintel.shear_stress,
            sigma_max_psi: lintel.sigma,
            sigma_min_psi: -lintel.sigma,
            // The strut-and-tie model replaces the section checks: the chords
            // are the flexure, the strut and C-hooks the shear.
            flexure_ratio: stm.chord_ratio,
            shear_ratio: stm
                .strut_ratio
                .max(stm.hook_ratio)
                .max(if stm.angle_ok { 0.0 } else { 2.0 })
                .max(if stm.diagonal_required { 2.0 } else { 0.0 }),
            axial_ratio: 0.0,
            curtain_ratio: 0.0,
            edge_ratio: 0.0,
            note,
            x0: lintel.x0,
            x1: lintel.x0 + lintel.width,
            y0: lintel.head,
            y1: lintel.head + lintel.depth,
            stm: Some(stm),
        });
    }
    segments
}

fn lintel_note(s: &LintelStm, four: f64) -> String {
    let four = short(four);
    let class = if s.diagonal_required {
        format!(
            "ℓn/h = {:.2} < 2 and Vu > {four}λ√f′c Acw = {:.1} kip: 18.10.7.2 requires diagonal bars unless loss of this beam's stiffness and strength will not impair vertical load carrying, egress, or nonstructural components. The concrete strut below does not replace them.",
            s.span_over_depth,
            s.v_diagonal / 1000.0
        )
    } else if s.span_over_depth >= 4.0 {
        format!(
            "ℓn/h = {:.2} ≥ 4: 18.10.7.1 sends this coupling beam to the special moment frame beam rules (18.6).",
            s.span_over_depth
        )
    } else {
        format!(
            "ℓn/h = {:.2}, Vu ≤ {four}λ√f′c Acw = {:.1} kip or ℓn/h ≥ 2: 18.10.7.3 lets this beam be reinforced without diagonals.",
            s.span_over_depth,
            s.v_diagonal / 1000.0
        )
    };
    format!(
        "{class} Strut-and-tie: {} panel(s), θ = {:.1}°, strut {:.1} kip, chords {:.1} kip each.",
        s.panels,
        s.theta_deg,
        s.strut_force / 1000.0,
        s.chord_force / 1000.0
    )
}


fn push_strength(
    out: &mut Vec<(LoadKind, AppliedForce)>,
    notes: &mut Vec<String>,
    name: &str,
    h_ft: f64,
    pairs: impl IntoIterator<Item = (LoadKind, f64)>,
    shared: &str,
) {
    for (kind, lb) in pairs {
        if lb.abs() < 1e-9 {
            continue;
        }
        let kips = lb.abs() / 1000.0;
        let note = if shared.is_empty() {
            format!(
                "{name}: {} {kips:.2} kip at {h_ft:.2} ft.",
                kind.label().to_lowercase()
            )
        } else {
            format!(
                "{name}: {} {kips:.2} kip at {h_ft:.2} ft. {shared}",
                kind.label().to_lowercase()
            )
        };
        notes.push(note.clone());
        out.push((
            kind,
            AppliedForce {
                name: name.to_string(),
                kips,
                height_in: h_ft * 12.0,
                note,
            },
        ));
    }
}

/// A bound value is one diaphragm result, or a map of results keyed by calc id.
fn resolve_diaphragm<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    if doc.get("lines").is_some() {
        return Some(doc);
    }
    if !id.is_empty() {
        return doc.get(id);
    }
    None
}

/// Every typed force (or the diaphragm line), tagged with its kind.
fn applied_forces(
    input: &SpecialWallInput,
    diaphragm: Option<&Value>,
) -> (Vec<(LoadKind, AppliedForce)>, Vec<String>, Vec<String>) {
    let hw = input.hw_ft * 12.0;
    match input.load_source {
        LoadSource::Point => {
            let mut out = Vec::new();
            let mut notes = Vec::new();
            for (n, l) in input.loads.iter().enumerate() {
                let h_ft = match l.height_ft {
                    Some(h) if h.is_finite() => h.clamp(0.0, input.hw_ft),
                    _ => input.hw_ft,
                };
                let name = if l.name.trim().is_empty() {
                    format!("{} {}", l.kind.label(), n + 1)
                } else {
                    l.name.trim().to_string()
                };
                if l.source == "diaphragm" {
                    if let Some(doc) = diaphragm {
                        if let Ok(forces) = ses_calc::loads::line_forces(doc, &l.diaphragm_id, &l.line)
                        {
                            push_strength(
                                &mut out,
                                &mut notes,
                                &name,
                                h_ft,
                                [
                                    (LoadKind::Wind, forces.wind_lb),
                                    (LoadKind::Seismic, forces.seismic_lb),
                                    (LoadKind::Earth, forces.earth_lb),
                                ],
                                &forces.note,
                            );
                            continue;
                        }
                    }
                }
                if !l.cases.is_empty() {
                    let mut pairs = Vec::new();
                    for c in &l.cases {
                        let Some(kind) = LoadKind::from_id(&c.load) else {
                            continue;
                        };
                        let kips = ses_calc::loads::in_unit(
                            c.value,
                            &c.unit,
                            "kips",
                            l.width_ft,
                            input.lw_ft,
                        );
                        pairs.push((kind, kips * 1000.0));
                    }
                    push_strength(&mut out, &mut notes, &name, h_ft, pairs, "");
                    continue;
                }
                let note = format!(
                    "{name}: {} {:.2} kip at {h_ft:.2} ft, already strength level.",
                    l.kind.label().to_lowercase(),
                    l.kips.abs()
                );
                notes.push(note.clone());
                out.push((
                    l.kind,
                    AppliedForce {
                        name,
                        kips: l.kips.abs(),
                        height_in: h_ft * 12.0,
                        note,
                    },
                ));
            }
            (out, notes, Vec::new())
        }
        LoadSource::Diaphragm => {
            let (found, note, warnings) = diaphragm_force(input, diaphragm);
            let out = found
                .map(|(kind, vu)| {
                    (
                        kind,
                        AppliedForce {
                            name: format!("Line {}", input.line_label.trim()),
                            kips: vu / 1000.0,
                            height_in: hw,
                            note: note.clone(),
                        },
                    )
                })
                .into_iter()
                .collect();
            (out, vec![note], warnings)
        }
    }
}

type Found = Option<(LoadKind, f64)>;

fn diaphragm_force(
    input: &SpecialWallInput,
    diaphragm: Option<&Value>,
) -> (Found, String, Vec<String>) {
    let Some(doc) = diaphragm.and_then(|d| resolve_diaphragm(d, &input.diaphragm_id)) else {
        return (
            None,
            "No diaphragm run is linked.".into(),
            vec!["No diaphragm run is linked, so no top force was taken.".into()],
        );
    };
    let Some(lines) = doc.get("lines").and_then(Value::as_array) else {
        return (
            None,
            "The linked diaphragm has no wall lines.".into(),
            vec!["The linked diaphragm has no wall lines, so no top force was taken.".into()],
        );
    };
    let label = input.line_label.trim();
    let Some(line) = lines
        .iter()
        .find(|l| l.get("label").and_then(Value::as_str) == Some(label))
    else {
        return (
            None,
            format!("Wall line \"{label}\" is not on the linked diaphragm."),
            vec![format!(
                "Wall line \"{label}\" is not on the linked diaphragm, so no top force was taken."
            )],
        );
    };
    let reaction = line
        .get("reaction_lb")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        .abs();
    let governing = line.get("governing").and_then(Value::as_str).unwrap_or("");
    let Some((kind, factor)) = kind_and_factor(governing, &input.own) else {
        return (
            None,
            format!("Combination \"{governing}\" is not 0.6W, 0.7E or 1.0H."),
            vec![format!(
                "The line's combination \"{governing}\" is not 0.6 wind or 0.7 seismic, so no strength shear was taken."
            )],
        );
    };
    let vu = reaction / factor;
    (
        Some((kind, vu)),
        format!(
            "Line {label}: ASD {reaction:.0} lb from \"{governing}\" / {factor} = {:.2} kip strength ({}).",
            vu / 1000.0,
            kind.label().to_lowercase()
        ),
        Vec::new(),
    )
}

fn axial_lb(input: &SpecialWallInput, diaphragm: Option<&Value>) -> f64 {
    if let Some(pu) = input.pu_kips {
        return pu * 1000.0;
    }
    diaphragm
        .and_then(|d| resolve_diaphragm(d, &input.diaphragm_id))
        .and_then(|d| d.get("pu_kips"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        * 1000.0
}

fn rho(curtains: u32, bar: Bar, spacing: f64, tw: f64) -> f64 {
    if spacing <= 0.0 || tw <= 0.0 {
        0.0
    } else {
        curtains as f64 * bar.area() / (tw * spacing)
    }
}

fn pier_ratios(
    input: &SpecialWallInput,
    pier: &ses_concrete::wall::PierForce,
    length: f64,
    g_max: f64,
    g_min: f64,
) -> (f64, f64, f64) {
    let at = |pu: f64| {
        segment_ratios(
            input,
            length,
            pier.y1 - pier.y0,
            pu,
            pier.m,
            pier.v,
            true,
            pier,
        )
    };
    // The couple reverses with the load; gravity does not.
    let mut worst = (0.0_f64, 0.0_f64, 0.0_f64);
    for g in [g_max, g_min] {
        for sign in [1.0, -1.0] {
            let (f, s, a) = at(g + sign * pier.axial);
            worst = (worst.0.max(f), worst.1.max(s), worst.2.max(a));
        }
    }
    worst
}

fn segment_ratios(
    input: &SpecialWallInput,
    length: f64,
    height: f64,
    pu: f64,
    mu: f64,
    vu: f64,
    pier: bool,
    pier_force: &ses_concrete::wall::PierForce,
) -> (f64, f64, f64) {
    if length <= 1.0 {
        return (
            finite(f64::INFINITY),
            finite(f64::INFINITY),
            finite(f64::INFINITY),
        );
    }
    let bars = if pier {
        pier_bars(input, pier_force, length)
    } else {
        Vec::new()
    };
    let slices = vec![ConcreteSlice {
        x0: 0.0,
        x1: length,
        t: input.tw_in,
    }];
    let section = section_at(length, input.fc_psi, &slices, &bars, pu, &input.factors());
    let hw_over = if length > 1e-9 { height / length } else { 0.0 };
    let rho_t = rho(
        input.curtains.count(),
        input.horizontal_bar,
        input.horizontal_spacing_in,
        input.tw_in,
    );
    let shear = shear_report(ShearInput {
        hw_over_lw: hw_over,
        acv: length * input.tw_in,
        lambda: input.lambda,
        fc: input.fc_psi,
        rho_t,
        fyt: input.fyt_psi,
        vu,
        mn: weaker_mn(&section),
        mu,
        factors: input.factors(),
    });
    (
        flexure_ratio(mu, &section),
        shear.ratio,
        axial_ratio(pu, &section),
    )
}

fn pier_bars(
    input: &SpecialWallInput,
    pier: &ses_concrete::wall::PierForce,
    length: f64,
) -> Vec<BarAt> {
    let lw = input.lw_ft * 12.0;
    let left = if pier.x0 <= 1e-3 {
        Some(end_steel(
            input.left.count,
            input.left.bar,
            input.tie_bar.dia(),
        ))
    } else {
        jamb_touching(input, pier.x0, false)
    };
    let right = if (lw - pier.x1).abs() <= 1e-3 {
        Some(end_steel(
            input.right.count,
            input.right.bar,
            input.tie_bar.dia(),
        ))
    } else {
        jamb_touching(input, pier.x1, true)
    };
    layout_bars(
        length,
        input.cover_in.unwrap_or(0.0),
        input.fy_psi,
        left,
        right,
        input.curtains.count(),
        input.vertical_bar,
        input.vertical_spacing_in,
    )
}

fn end_steel(n: f64, bar: Bar, tie: f64) -> (u32, Bar, f64) {
    (count(n), bar, tie)
}

/// `at_right_edge` is the pier edge that touches the left side of an opening
/// when true, and the right side of an opening when false.
fn jamb_touching(
    input: &SpecialWallInput,
    x_in: f64,
    at_right_edge: bool,
) -> Option<(u32, Bar, f64)> {
    let x_ft = x_in / 12.0;
    let opening = input.openings.iter().find(|o| {
        if at_right_edge {
            (o.x_ft - x_ft).abs() < 1e-3
        } else {
            (o.x_ft + o.width_ft - x_ft).abs() < 1e-3
        }
    })?;
    Some((count(opening.jamb_count), opening.jamb_bar, 0.0))
}

fn layout_bars(
    length: f64,
    cover: f64,
    fy: f64,
    left: Option<(u32, Bar, f64)>,
    right: Option<(u32, Bar, f64)>,
    curtains: u32,
    web: Bar,
    spacing: f64,
) -> Vec<BarAt> {
    let mut bars = Vec::new();
    let mut left_x = cover.max(0.0);
    let mut right_x = length - cover.max(0.0);
    if let Some((n, bar, tie)) = left {
        if let Some(b) = place_end(true, length, cover, tie, bar, n, fy) {
            left_x = b.x;
            bars.push(b);
        }
    }
    if let Some((n, bar, tie)) = right {
        if let Some(b) = place_end(false, length, cover, tie, bar, n, fy) {
            right_x = b.x;
            bars.push(b);
        }
    }
    let area = curtains as f64 * web.area();
    if area > 0.0 && spacing > 0.0 && right_x > left_x + spacing {
        let span = right_x - left_x;
        let mut n = (span / spacing).floor() as i32;
        if n < 1 {
            n = 1;
        }
        let used = (n - 1) as f64 * spacing;
        let start = left_x + (span - used) / 2.0;
        for i in 0..n {
            let x = start + i as f64 * spacing;
            if x > left_x + 1e-6 && x < right_x - 1e-6 {
                bars.push(BarAt { x, area, fy });
            }
        }
    }
    bars
}

fn place_end(
    at_start: bool,
    length: f64,
    cover: f64,
    tie: f64,
    bar: Bar,
    n: u32,
    fy: f64,
) -> Option<BarAt> {
    if n == 0 {
        return None;
    }
    let db = bar.dia();
    let inset = cover.max(0.0) + tie.max(0.0) + db / 2.0;
    let mut x = if at_start { inset } else { length - inset };
    x = x.clamp(db / 2.0, (length - db / 2.0).max(db / 2.0));
    Some(BarAt {
        x,
        area: n as f64 * bar.area(),
        fy,
    })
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

fn weaker_phi(section: &SectionStrength) -> f64 {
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

fn flexure_ratio(mu: f64, section: &SectionStrength) -> f64 {
    if mu <= 1e-6 {
        0.0
    } else if !section.from_start.equilibrated && !section.from_end.equilibrated {
        finite(f64::INFINITY)
    } else {
        demand_ratio(mu, weaker_phi(section))
    }
}

fn axial_ratio(pu: f64, section: &SectionStrength) -> f64 {
    if pu > 1e-6 {
        if !section.from_start.equilibrated && !section.from_end.equilibrated {
            return finite(f64::INFINITY);
        }
        demand_ratio(pu, section.phi_pn_max)
    } else if pu < -1e-6 {
        demand_ratio(-pu, section.phi_pn_tension)
    } else {
        0.0
    }
}
