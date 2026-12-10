//! Turn a top force, or a diaphragm line, into the base demand and the
//! forces in each pier and lintel.

use serde_json::Value;
use ses_concrete::rebar::Bar;
use ses_concrete::wall::{
    BarAt, Cantilever, ConcreteSlice, LintelStm, LintelStmInput, RectOpening, SectionStrength,
    ShearInput, demand_ratio, finite, lintel_stm, net_wall, opening_forces, section_at,
    shear_report, solid_elevation,
};

use super::{LoadSource, SpecialWallInput, count};

/// What the diagram and the opening free body produced.
pub struct Resolved {
    pub demand_name: String,
    pub pu_lb: f64,
    pub vu_lb: f64,
    pub mu_lb_in: f64,
    /// The full wall exists at this elevation. When it does not, the pier
    /// checks are the section and this demand is only the reinforcement.
    pub full_section: bool,
    pub top_vu_kips: f64,
    pub load_height_ft: f64,
    pub weight_kips: f64,
    pub seismic_kips: f64,
    pub y_cg_ft: f64,
    pub load_note: String,
    pub warnings: Vec<String>,
    pub segments: Vec<CheckedSegment>,
}

pub struct CheckedSegment {
    pub name: String,
    pub role: String,
    pub shape: String,
    pub length_in: f64,
    pub vu_kips: f64,
    pub mu_kip_ft: f64,
    pub pu_kips: f64,
    pub shear_stress_psi: f64,
    pub sigma_max_psi: f64,
    pub sigma_min_psi: f64,
    pub flexure_ratio: f64,
    pub shear_ratio: f64,
    pub axial_ratio: f64,
    pub note: String,
    /// Where the segment is in the wall, inches from the left end and base.
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    /// The strut-and-tie model of a lintel.
    pub stm: Option<LintelStm>,
}

/// 0.6 wind, 0.7 seismic, 1.0 earth. Anything else is not converted.
pub fn strength_factor(governing: &str) -> Option<f64> {
    if governing.contains("0.7E") {
        Some(0.7)
    } else if governing.contains("0.6W") {
        Some(0.6)
    } else if governing.contains("1.0H") {
        Some(1.0)
    } else {
        None
    }
}

pub fn resolve(input: &SpecialWallInput, diaphragm: Option<&Value>) -> Result<Resolved, String> {
    if input.hw_ft <= 0.0 || input.lw_ft <= 0.0 || input.tw_in <= 0.0 {
        return Err("wall length, thickness and height must be greater than zero".into());
    }
    let lw = input.lw_ft * 12.0;
    let hw = input.hw_ft * 12.0;
    let rects: Vec<RectOpening> = input
        .openings
        .iter()
        .map(|o| RectOpening {
            x: o.x_ft * 12.0,
            sill: o.sill_ft * 12.0,
            width: o.width_ft * 12.0,
            height: o.height_ft * 12.0,
        })
        .collect();
    let net = net_wall(lw, hw, &rects)?;
    let weight_lb = net.area * input.tw_in / 1728.0 * input.unit_weight_pcf.max(0.0);
    let seismic_lb = if input.include_self_weight {
        input.cs.max(0.0) * weight_lb
    } else {
        0.0
    };
    let (top_lb, load_note, mut warnings) = top_force(input, diaphragm);
    let h_load = match input.load_height_ft {
        Some(h) if h.is_finite() => h.clamp(0.0, input.hw_ft),
        _ => input.hw_ft,
    };
    let diagram = Cantilever {
        v_top: top_lb.abs(),
        h_load: h_load * 12.0,
        w_seis: seismic_lb,
        y_cg: net.y_cg,
    };
    let cut = opening_forces(lw, input.tw_in, hw, &rects, &diagram)?;
    let station = solid_elevation(hw, &rects);
    let (y_station, full_section) = match station {
        Some(y) => (y, true),
        None => (0.0, false),
    };
    let (vu, mu) = diagram.at(y_station);
    let pu = axial_lb(input, diaphragm);
    let mut segments = Vec::new();
    let mut pier_n = 0;
    for p in &cut.piers {
        pier_n += 1;
        let length = p.x1 - p.x0;
        let (flex, shear, axial) = pier_ratios(input, p, length);
        let shape = if p.wall_pier { "wall pier" } else { "" };
        let note = if p.wall_pier {
            format!(
                "This segment is a wall pier (18.10.8): height / length = {:.2}. Column-like ties are not designed on this sheet.",
                (p.y1 - p.y0) / length
            )
        } else {
            "Shear is shared by pier length. The end moment is the pier shear times half the band height; the rest of the overturning is the axial couple.".into()
        };
        segments.push(CheckedSegment {
            name: format!("Pier {pier_n}"),
            role: "pier".into(),
            shape: shape.into(),
            length_in: length,
            vu_kips: p.v / 1000.0,
            mu_kip_ft: p.m / 12_000.0,
            pu_kips: p.axial / 1000.0,
            shear_stress_psi: p.shear_stress,
            sigma_max_psi: p.sigma_max,
            sigma_min_psi: p.sigma_min,
            flexure_ratio: flex,
            shear_ratio: shear,
            axial_ratio: axial,
            note,
            x0: p.x0,
            x1: p.x1,
            y0: p.y0,
            y1: p.y1,
            stm: None,
        });
    }
    for (i, lintel) in cut.lintels.iter().enumerate() {
        let opening = input.openings.iter().find(|o| {
            (o.x_ft * 12.0 - lintel.x0).abs() < 1e-2
                && ((o.sill_ft + o.height_ft) * 12.0 - lintel.head).abs() < 1e-2
        });
        let Some(opening) = opening else {
            continue;
        };
        let stm = lintel_stm(LintelStmInput {
            ln: lintel.width,
            h: lintel.depth,
            t: input.tw_in,
            fc: input.fc_psi,
            fy: input.fy_psi,
            fyt: input.fyt_psi,
            lambda: input.lambda,
            cover: input.cover_in,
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
            vu: lintel.v,
            seismic: true,
        });
        let note = lintel_note(&stm);
        let name = if opening.name.trim().is_empty() {
            format!("Lintel {}", i + 1)
        } else {
            format!("Lintel {}", opening.name.trim())
        };
        segments.push(CheckedSegment {
            name,
            role: "lintel".into(),
            shape: "coupling beam".into(),
            length_in: lintel.depth,
            vu_kips: lintel.v / 1000.0,
            mu_kip_ft: lintel.m / 12_000.0,
            pu_kips: 0.0,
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
            note,
            x0: lintel.x0,
            x1: lintel.x0 + lintel.width,
            y0: lintel.head,
            y1: lintel.head + lintel.depth,
            stm: Some(stm),
        });
    }
    if !full_section {
        warnings.push(
            "No horizontal cut of this wall is solid. Shear and flexure are the piers and lintels."
                .into(),
        );
    }
    let name = if (y_station).abs() < 1e-6 {
        "Base".into()
    } else {
        format!("Wall at {:.2} ft", y_station / 12.0)
    };
    Ok(Resolved {
        demand_name: name,
        pu_lb: pu,
        vu_lb: vu,
        mu_lb_in: mu,
        full_section,
        top_vu_kips: top_lb.abs() / 1000.0,
        load_height_ft: h_load,
        weight_kips: weight_lb / 1000.0,
        seismic_kips: seismic_lb / 1000.0,
        y_cg_ft: net.y_cg / 12.0,
        load_note,
        warnings,
        segments,
    })
}

fn lintel_note(s: &LintelStm) -> String {
    let class = if s.diagonal_required {
        format!(
            "ℓn/h = {:.2} < 2 and Vu > 4λ√f′c Acw = {:.1} kip: 18.10.7.2 requires diagonal bars unless loss of this beam's stiffness and strength will not impair vertical load carrying, egress, or nonstructural components. The concrete strut below does not replace them.",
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
            "ℓn/h = {:.2}, Vu ≤ 4λ√f′c Acw = {:.1} kip or ℓn/h ≥ 2: 18.10.7.3 lets this beam be reinforced without diagonals.",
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

fn top_force(input: &SpecialWallInput, diaphragm: Option<&Value>) -> (f64, String, Vec<String>) {
    match input.load_source {
        LoadSource::Point => {
            let h = input.load_height_ft.unwrap_or(input.hw_ft);
            (
                input.vu_kips.abs() * 1000.0,
                format!(
                    "Point load {:.2} kip at {:.2} ft is already a strength-level shear.",
                    input.vu_kips.abs(),
                    if h.is_finite() { h } else { input.hw_ft }
                ),
                Vec::new(),
            )
        }
        LoadSource::Diaphragm => diaphragm_force(input, diaphragm),
    }
}

fn diaphragm_force(
    input: &SpecialWallInput,
    diaphragm: Option<&Value>,
) -> (f64, String, Vec<String>) {
    let Some(doc) = diaphragm else {
        return (
            0.0,
            "No diaphragm run is linked.".into(),
            vec!["No diaphragm run is linked, so no top force was taken.".into()],
        );
    };
    let Some(lines) = doc.get("lines").and_then(Value::as_array) else {
        return (
            0.0,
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
            0.0,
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
    let Some(factor) = strength_factor(governing) else {
        return (
            0.0,
            format!("Combination \"{governing}\" is not 0.6W, 0.7E or 1.0H."),
            vec![format!(
                "The line's combination \"{governing}\" is not 0.6 wind or 0.7 seismic, so no strength shear was taken."
            )],
        );
    };
    let vu = reaction / factor;
    (
        vu,
        format!(
            "Line {label}: ASD {reaction:.0} lb from \"{governing}\" / {factor} = {:.2} kip strength.",
            vu / 1000.0
        ),
        Vec::new(),
    )
}

fn axial_lb(input: &SpecialWallInput, diaphragm: Option<&Value>) -> f64 {
    if let Some(pu) = input.pu_kips {
        return pu * 1000.0;
    }
    diaphragm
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
    let (f1, s1, a1) = at(pier.axial);
    let (f2, s2, a2) = at(-pier.axial);
    (f1.max(f2), s1.max(s2), a1.max(a2))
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
    let section = section_at(length, input.fc_psi, &slices, &bars, pu);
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
        input.cover_in,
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
