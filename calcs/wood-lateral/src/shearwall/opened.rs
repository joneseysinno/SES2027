//! What the one page, the detailed result and the electronic audit print
//! beyond the steps (ADR 0148): every check with its demand and capacity,
//! the working of each pier, post, bolt and hold-down in a table, what the
//! wall hands to the footing, and the numbers found again another way.

use ses_calc::fbd::Load;
use ses_calc::work::{CheckRow, SecondLook, StepTable};
use ses_wood::section::SawnSection;
use ses_wood::shearwall::anchors::SillBolt;
use ses_wood::shearwall::own::{self, Factors, Post};
use ses_wood::shearwall::{wall_name, DesignMethod, Geometry, Line, Moved, PierForces, StrapZone, WoodShearwallInput, WoodShearwallResult, applied_story};

use super::work::pier_body;

const SDPWS: &str = "SDPWS 2021";
const NDS: &str = "NDS 2024";

fn n0(x: f64) -> String {
    format!("{x:.0}")
}

fn d2(x: f64) -> String {
    format!("{x:.2}")
}

fn factors(i: &WoodShearwallInput) -> Factors {
    let g = i.g_override.unwrap_or_else(|| ses_wood::lumber::values(i.framing_species, i.framing_grade).g);
    Factors::of(&i.own, g, i.sds.unwrap_or(0.0))
}

fn table(title: &str, head: &[&str], rows: Vec<Vec<String>>) -> StepTable {
    StepTable { steps: Vec::new(), title: title.into(), head: head.iter().map(|s| s.to_string()).collect(), rows }
}

/// The IBC adopts these; 0.6W, 0.7E and 0.6D are the same in the 2021 IBC.
pub fn basis() -> Vec<String> {
    ["IBC 2024", "ASCE 7-22 2.4.1, 2.4.5 (ASD combinations)", "SDPWS 2021 (ASD)", "NDS 2024 (ASD)"].map(String::from).to_vec()
}

fn over(demand: f64, capacity: f64) -> f64 {
    if capacity > 0.0 { demand / capacity } else { f64::INFINITY }
}

/// Area of the end post for bearing and compression, and net of its holes.
fn post_areas(i: &WoodShearwallInput) -> (f64, f64) {
    let gross = SawnSection::from_nominal(i.end_post_nominal).area * i.end_post_plies.max(1) as f64;
    (gross, (gross - i.end_post_hole_area_in2).max(0.0))
}

/// The pull (or, with `full`, the push) and which load makes it.
fn most(r: &WoodShearwallResult, full: bool) -> (f64, &'static str) {
    let max = |of: fn(&PierForces) -> f64| r.piers.iter().map(of).fold(0.0, f64::max);
    let (w, e) = if full { (max(|p| p.compression_wind_lb), max(|p| p.compression_seismic_lb)) } else { (max(|p| p.tension_wind_lb), max(|p| p.tension_seismic_lb)) };
    if w >= e { (w, "wind") } else { (e, "seismic") }
}

/// "opening 1: 12 in left, 17 in right".
pub fn strap_lengths(r: &WoodShearwallResult) -> String {
    let one = |left: bool, k: usize| {
        let z = r.strap_zones.iter().find(|z| z.left == left && z.opening_index == k)?;
        Some(if z.across { format!("the full pier {}", if left { "left" } else { "right" }) } else { format!("{:.0} in {}", z.reach_in, if left { "left" } else { "right" }) })
    };
    r.straps.iter().map(|s| format!("opening {}: {}", s.opening_index + 1, [true, false].into_iter().filter_map(|l| one(l, s.opening_index)).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join("; ")
}

/// "pier 1: 1,345 lb wind (57%), ...".
pub fn shares(r: &WoodShearwallResult) -> String {
    r.piers
        .iter()
        .map(|p| format!("pier {}: {:.0} lb W ({:.0}%), {:.0} lb E ({:.0}%)", p.index + 1, p.takes_wind_lb, p.share_wind * 100.0, p.takes_seismic_lb, p.share_seismic * 100.0))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Every check of the sheet, demand against capacity.
pub fn checks(i: &WoodShearwallInput, r: &WoodShearwallResult) -> Vec<CheckRow> {
    let f = factors(i);
    let portal = i.method == DesignMethod::PortalFrame;
    let mut out = Vec::new();
    let mut row = |label: &str, (demand_sym, demand): (&str, f64), (capacity_sym, capacity): (&str, f64), unit: &str, at: String, code: String| {
        out.push(CheckRow {
            label: label.into(),
            demand_sym: demand_sym.into(),
            demand,
            capacity_sym: capacity_sym.into(),
            capacity,
            unit: unit.into(),
            ratio: over(demand, capacity),
            at,
            code,
        });
    };

    // A portal frame's limits are several; the ratio is the worst of them.
    let slim = r.piers.iter().max_by(|a, b| a.aspect.total_cmp(&b.aspect));
    match slim {
        Some(p) if !portal => {
            let limit = p.aspect / r.aspect_ratio.max(1e-9);
            let kind = if i.side_a.kind().is_wsp() { i.side_a.kind() } else { i.side_b.as_ref().map_or(i.side_a.kind(), |b| b.kind()) };
            let blocked = i.side_a.blocked() && i.side_b.as_ref().is_none_or(|b| b.blocked());
            let table = i.own.aspect.unwrap_or_else(|| own::aspect_of(kind, blocked));
            if (table - limit).abs() < 1e-6 * table {
                row("Aspect ratio", ("h/b", p.aspect), ("limit", table), "", format!("pier {}", p.index + 1), format!("{SDPWS} Table 4.3.4"));
            } else {
                row("Aspect ratio", ("worst limit used", r.aspect_ratio), ("all", 1.0), "", "h/b and least pier width".into(), format!("{SDPWS} Table 4.3.4"));
            }
        }
        _ => row("Portal frame size", ("worst limit used", r.aspect_ratio), ("all", 1.0), "", "leg, height, opening".into(), "APA TT-100".into()),
    }

    for (name, v, allow, lf) in [("wind", r.v_wind_plf, r.v_allow_wind_plf, format!("{}W", f.f_w)), ("seismic", r.v_seismic_plf, r.v_allow_seismic_plf, format!("{}E", f.f_e))] {
        if v > 0.0 {
            let code = if portal { "APA TT-100 Table 1".to_string() } else { format!("{SDPWS} 4.1.4, 4.3.3") };
            row(&format!("Shear, {name}"), ("v", v), ("v allow", allow), "plf", lf, code);
        }
    }

    // Beside the code's uniform shear: a perforated wall's piers by stiffness.
    if i.method == DesignMethod::Perforated && r.piers.len() > 1 {
        let blocked = i.side_a.blocked() && i.side_b.as_ref().is_none_or(|b| b.blocked());
        let split = r.piers.iter().flat_map(|p| {
            let k = ses_wood::shearwall::strength_factor(i.side_a.kind(), blocked, i.height_ft / p.width_ft);
            [(p.takes_wind_lb / p.width_ft, p.allow_wind_plf * k), (p.takes_seismic_lb / p.width_ft, p.allow_seismic_plf * k)].map(|(v, may)| (p.index + 1, v, may))
        });
        if let Some((pier, v, may)) = split.max_by(|a, b| over(a.1, a.2).total_cmp(&over(b.1, b.2))) {
            row("Shear by stiffness", ("v", v), ("v allow", may), "plf", format!("pier {pier}, beyond the code's check"), format!("{SDPWS} Eq. 4.3-1"));
        }
    }

    if let Some(h) = &r.holdown {
        let max = |of: fn(&PierForces) -> f64| r.piers.iter().map(of).fold(0.0, f64::max);
        let (tw, te) = (max(|p| p.tension_wind_lb), max(|p| p.tension_seismic_lb));
        let d = &h.device;
        let (t, allow, at) = if over(tw, d.allow_wind_lb) >= over(te, d.allow_seismic_lb) { (tw, d.allow_wind_lb, "wind") } else { (te, d.allow_seismic_lb, "seismic") };
        row(&format!("Hold-down {}", d.model), ("T", t), ("allowable", allow), "lb", at.into(), "Simpson's table".into());
    }
    if let Some(s) = &r.strap {
        row(&format!("Corner straps {}", s.model), ("F", s.force_lb), ("allowable", s.allowable_lb), "lb", "opening corner".into(), "ICC-ES ESR-2105".into());
    }
    if let Some(z) = r.strap_zones.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)) {
        let at = format!("opening {}, {}", z.opening_index + 1, if z.left { "left" } else { "right" });
        if z.across {
            row("Strap across the pier", ("worst limit used", z.ratio), ("all", 1.0), "", at, format!("{SDPWS} 4.3.5.2"));
        } else {
            row("Strap length into the pier", ("s needed", z.need_ft), ("room", z.need_ft / z.ratio.max(1e-9)), "ft", at, format!("{SDPWS} 4.3.5.2"));
        }
    }

    let post = Post::of(i);
    let (gross, net) = post_areas(i);
    let ((t, t_by), (c, c_by)) = (most(r, false), most(r, true));
    row("End post tension", ("T", t), ("T′", post.ft * post.cd * post.cm_t * post.ct * post.cf_t * net), "lb", t_by.into(), format!("{NDS} 3.8"));
    row("End post compression", ("C", c), ("C′", post.fc_star * post.cp * gross), "lb", c_by.into(), format!("{NDS} 3.7.1"));
    row("Sill plate bearing", ("C", c), ("Fc⊥ A", post.fcp * gross), "lb", c_by.into(), format!("{NDS} 3.10.2"));

    if let Some(b) = &r.bolts {
        let hold = b.allowable_lb * 12.0 / b.spacing_in;
        row("Sill bolts", ("v", b.ratio * hold), ("Z′ × 12/s", hold), "plf", format!("{} in at {} in", b.dia_in, b.spacing_in), format!("{SDPWS} 4.3.6.4.1"));
    }
    if let (Some(_), Some(cd), Some(ie), Some(limit)) = (r.drift_ratio, i.cd, i.ie, i.allowable_drift_in) {
        row("Story drift", ("Cd δ / Ie", cd * r.deflection_seismic_in / ie), ("Δa", limit), "in", "strength-level E".into(), "ASCE 7-22 12.12.1".into());
    }
    out
}

/// What each wall of a line takes, and the movement they have in common.
pub fn line_table(line: &Line) -> StepTable {
    let rows = line
        .walls
        .iter()
        .enumerate()
        .map(|(k, p)| {
            vec![
                wall_name(k),
                n0(p.stiff_wind),
                format!("{:.1}%", p.share_wind * 100.0),
                n0(p.wind_lb),
                format!("{:.4}", p.move_wind_in),
                n0(p.stiff_seismic),
                format!("{:.1}%", p.share_seismic * 100.0),
                n0(p.seismic_lb),
                format!("{:.4}", p.move_seismic_in),
            ]
        })
        .collect();
    let head = ["Wall", "k wind, lb/in", "share", "W, lb", "δ wind, in", "k seis, lb/in", "share", "E, lb", "δ seis, in"];
    table("Stiffness, share and movement of every wall (W and E at strength; δ wind at ASD, seismic at strength)", &head, rows)
}

/// The line, from the walls' own checks: their shears add up to it, and the
/// movement each finds under its part is the one it was shared by.
pub fn line_second(i: &WoodShearwallInput, line: &Line) -> Vec<SecondLook> {
    let (wind, seismic, _) = applied_story(i);
    let look = |what: String, by: &str, sheet: f64, again: f64, unit: &str, within: f64| SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within };
    let mut out = vec![
        look("Line shear, wind".into(), "the walls' shears added up", wind, line.walls.iter().map(|p| p.wind_lb).sum(), "lb", 1e-6),
        look("Line shear, seismic".into(), "the walls' shears added up", seismic, line.walls.iter().map(|p| p.seismic_lb).sum(), "lb", 1e-6),
    ];
    for (k, (p, r)) in line.walls.iter().skip(1).zip(&line.others).enumerate() {
        for (load, a, b) in [("wind", p.move_wind_in, r.deflection_wind_in), ("seismic", p.move_seismic_in, r.deflection_seismic_in)] {
            out.push(look(format!("Wall {} moves with the main wall, {load}", k + 1), "its own check under its part of the shear", a, b, "in", 1e-3));
        }
    }
    out
}

/// The working a step does many at a time, by what its title holds.
pub fn tables(i: &WoodShearwallInput, r: &WoodShearwallResult) -> Vec<(&'static str, StepTable)> {
    let f = factors(i);
    let (wind, seismic, dead) = applied_story(i);
    let h = i.height_ft;
    let mut out = Vec::new();

    let rows = r
        .piers
        .iter()
        .map(|p| {
            vec![
                format!("{}", p.index + 1),
                d2(p.width_ft),
                d2(p.aspect),
                format!("{:.3}", p.factor),
                format!("{:.1}", p.unit_shear_wind_plf),
                format!("{:.1}", p.allow_wind_plf),
                d2(over(p.unit_shear_wind_plf, p.allow_wind_plf)),
                format!("{:.1}", p.unit_shear_seismic_plf),
                format!("{:.1}", p.allow_seismic_plf),
                d2(if p.unit_shear_seismic_plf > 0.0 { over(p.unit_shear_seismic_plf, p.allow_seismic_plf) } else { 0.0 }),
            ]
        })
        .collect();
    let head = ["Pier", "b, ft", "h/b", "Factor", "v wind, plf", "allow, plf", "ratio", "v seis, plf", "allow, plf", "ratio"];
    out.push((if i.method == DesignMethod::PortalFrame { "Portal frame capacity" } else { "Wind unit shear" }, table("Shear on every pier (ASD)", &head, rows)));

    // How the line's shear is shared, and the movement they have in common.
    if r.piers.len() > 1 && r.piers.iter().any(|p| p.share_wind + p.share_seismic > 0.0) {
        let total: f64 = r.piers.iter().map(|p| p.width_ft).sum();
        let rows = r
            .piers
            .iter()
            .map(|p| {
                vec![
                    format!("{}", p.index + 1),
                    d2(p.width_ft),
                    format!("{:.1}%", p.width_ft / total * 100.0),
                    n0(p.stiff_wind),
                    format!("{:.1}%", p.share_wind * 100.0),
                    n0(p.takes_wind_lb),
                    format!("{:.4}", p.move_wind_in),
                    n0(p.stiff_seismic),
                    format!("{:.1}%", p.share_seismic * 100.0),
                    n0(p.takes_seismic_lb),
                    format!("{:.4}", p.move_seismic_in),
                ]
            })
            .collect();
        let head = ["Pier", "b, ft", "Part of the width", "k wind, lb/in", "share", "V wind, lb", "δ wind, in", "k seis, lb/in", "share", "V seis, lb", "δ seis, in"];
        let at = match i.method {
            DesignMethod::PortalFrame => "Portal frame capacity",
            DesignMethod::Perforated => "Stiffness split",
            _ => "equal deflection",
        };
        out.push((at, table("Stiffness, share and movement of every pier (V at ASD; δ wind at ASD, seismic at strength)", &head, rows)));
    }

    // The two piers beside an opening, by the panels between its corners.
    if let Some(t) = &r.transfer {
        let geom = Geometry { length_ft: i.length_ft, height_ft: i.height_ft, openings: i.openings.clone() };
        let v = t.pier_plf.iter().zip(&r.piers).map(|(v, p)| v * p.width_ft).sum::<f64>().max(1e-9);
        let by_width = ses_wood::shearwall::force_transfer(&geom, v).ok();
        let rows = geom
            .piers()
            .unwrap_or_default()
            .iter()
            .zip(&t.pier_plf)
            .map(|(p, plf)| {
                let tall = geom.aspect_height(p, i.method);
                vec![format!("{}", p.index + 1), d2(p.width_ft), d2(tall), format!("{plf:.1}"), n0(plf * p.width_ft), format!("{:.1}%", plf * p.width_ft / v * 100.0), by_width.as_ref().and_then(|t| t.pier_plf.get(p.index)).map_or("—".into(), |v| format!("{v:.1}"))]
            })
            .collect();
        let head = ["Pier", "b, ft", "Opening height, ft", "v, plf", "V, lb", "Part of V", "v if by width (T555), plf"];
        out.push(("shear in every part", table("How the piers beside the openings share the shear, and what sharing by width would give", &head, rows)));
    }
    if !r.strap_zones.is_empty() {
        let name = |z: &StrapZone| format!("{} {}", z.opening_index + 1, if z.left { "left" } else { "right" });
        let shape = r.strap_zones.iter().any(|z| z.need_shape_ft > 0.0);
        let mut head = vec!["Corner", "Load", "F, lb", "T, ft", "Beside, ft", "Above and below, ft", "Nails, ft", "Strap, ft"];
        head.extend(shape.then_some("Shape, ft"));
        head.push("Governs");
        let rows = r
            .strap_zones
            .iter()
            .map(|z| {
                let mut row = vec![name(z), z.load.clone(), n0(z.force_lb), d2(z.share_ft)];
                row.extend([z.need_beside_ft, z.need_corner_ft, z.need_nails_ft, z.need_strap_ft].map(d2));
                row.extend(shape.then(|| d2(z.need_shape_ft)));
                row.push(z.governs.clone());
                row
            })
            .collect();
        out.push(("Strap length", table("Length each corner asks for, one reason at a time", &head, rows)));
        let head = ["Corner", "Strap, in", "Blocking, in", "Pier, in", "v1 beside, plf", "v2 above and below, plf", "F / s, plf", "va, plf", "Stud at the strap's end, lb", "ratio"];
        let rows = r
            .strap_zones
            .iter()
            .map(|z| {
                let reach = if z.across { format!("{}, across", n0(z.reach_in)) } else { n0(z.reach_in) };
                vec![name(z), reach, n0(z.block_in), n0(z.pier_ft * 12.0), format!("{:.1}", z.beside_plf), format!("{:.1}", z.corner_plf), format!("{:.1}", z.nails_plf), format!("{:.1}", z.allow_plf), n0(z.stud_lb), d2(z.ratio)]
            })
            .collect();
        out.push(("Strap length", table("The sub-region with strap and blocking as long as they are", &head, rows)));
        let head = ["Corner", "Past the corner, in", "Force left in the strap, lb", "Sheathing, if both stopped here, plf", "va, plf", "Down to va"];
        let rows = r
            .strap_zones
            .iter()
            .flat_map(|z| {
                [0.25, 0.5, 0.75, 1.0].map(|part| {
                    let x = part * z.reach_in / 12.0;
                    let v = z.plf_at(x);
                    let down = v <= z.allow_plf * (1.0 + 1e-9);
                    vec![name(z), format!("{:.1}", x * 12.0), n0(z.left_in_strap(x)), n0(v), n0(z.allow_plf), if down { "yes" } else { "no" }.into()]
                })
            })
            .collect();
        out.push(("Strap length", table("How the force falls along strap and blocking", &head, rows)));
    }

    // Overturning, moment by moment.
    if matches!(i.method, DesignMethod::Segmented | DesignMethod::ForceTransfer) {
        let whole = i.method == DesignMethod::ForceTransfer;
        let mut rows = Vec::new();
        for p in r.piers.iter().take(if whole { 1 } else { r.piers.len() }) {
            let b = if whole { i.length_ft } else { p.width_ft };
            let lines = [
                ("wind", if whole { f.f_w * wind } else { p.unit_shear_wind_plf * b }, f.f_d * dead - f.f_w * i.uplift_plf, f.f_dc * dead, p.tension_wind_lb, p.compression_wind_lb),
                ("seismic", if whole { f.f_e * seismic } else { p.unit_shear_seismic_plf * b }, f.f_de * dead, f.f_dce * dead, p.tension_seismic_lb, p.compression_seismic_lb),
            ];
            for (by, v, down, add, t, c) in lines {
                let header = if by == "wind" { p.header_wind_lb } else { p.header_seismic_lb };
                rows.push(vec![
                    if whole { format!("Wall, {by}") } else { format!("{}, {by}", p.index + 1) },
                    n0(v),
                    n0(v * h),
                    format!("{down:.1}"),
                    format!("{add:.1}"),
                    format!("{:.3}", p.arm_ft),
                    n0(header),
                    n0(t),
                    n0(c),
                ]);
            }
        }
        let head = ["Pier, load", "V, lb", "V h, lb·ft", "D holding down, plf", "D adding, plf", "Arm, ft", "Header, net up, lb", "T, lb", "C, lb"];
        out.push(("Holdown tension", table("Overturning of every pier (ASD)", &head, rows)));
    }

    if !r.offers.is_empty() {
        let rows = r
            .offers
            .iter()
            .map(|o| {
                let d = &o.device;
                vec![
                    if d.old { format!("{} (superseded)", d.model) } else { d.model.clone() },
                    n0(d.allow_wind_lb),
                    n0(d.allow_seismic_lb),
                    format!("{:.3}", d.from_end_in),
                    format!("{:.3}", d.stretch_in),
                    d2(o.ratio),
                ]
            })
            .collect();
        out.push(("Hold-down device", table("Every model of the kind, each on its own arm", &["Model", "Wind, lb", "Seismic, lb", "From the end, in", "Stretch, in", "T / allowable"], rows)));
    }

    let p = Post::of(i);
    let one = |x: f64| format!("{x:.3}");
    let rows = vec![
        vec!["Ft, tension".into(), n0(p.ft), one(p.cd), one(p.cm_t), one(p.ct), one(p.cf_t), "—".into(), n0(p.ft * p.cd * p.cm_t * p.ct * p.cf_t)],
        vec!["Fc, compression".into(), n0(p.fc), one(p.cd), one(p.cm_c), one(p.ct), one(p.cf_c), one(p.cp), n0(p.fc_star * p.cp)],
        vec!["Fc⊥, plate".into(), n0(p.fcp), "—".into(), one(1.0), one(1.0), "—".into(), "—".into(), n0(p.fcp)],
    ];
    out.push(("End-post tension", table("Every reference value and the factors on it", &["Value, psi", "Reference", "CD", "CM", "Ct", "CF", "CP", "Adjusted"], rows)));
    let c = i.own.c.unwrap_or(own::SAWN_C);
    let fce = 0.822 * p.e_min / (p.le_d * p.le_d);
    let rows = vec![
        vec!["Slenderness".into(), "le/d".into(), d2(p.le_d)],
        vec!["Buckling stress".into(), "FcE = 0.822 Emin / (le/d)²".into(), format!("{} psi", n0(fce))],
        vec!["Strength before buckling".into(), "Fc* = Fc CD CM Ct CF".into(), format!("{} psi", n0(p.fc_star))],
        vec!["".into(), "α = FcE / Fc*".into(), one(fce / p.fc_star.max(1e-9))],
        vec!["".into(), format!("(1 + α) / 2c, c = {c}"), one((1.0 + fce / p.fc_star.max(1e-9)) / (2.0 * c))],
        vec!["Column stability factor".into(), if i.own.cp.is_some() { "as set by the engineer" } else { "CP = (1 + α)/2c − √(((1 + α)/2c)² − α/c)" }.into(), one(p.cp)],
    ];
    out.push(("End-post compression", table("How CP is found", &["What", "Equation", "Value"], rows)));

    if let Some(b) = &r.bolts {
        if i.bolt_allowable_lb.is_none_or(|a| a <= 0.0) {
            let bolt = SillBolt {
                dia_in: i.sill_bolt_dia_in,
                sill_in: i.sill_in,
                embed_in: i.own.embed.unwrap_or(own::EMBED),
                g: i.g_override.unwrap_or_else(|| ses_wood::lumber::values(i.framing_species, i.framing_grade).g),
                fem: i.own.fem.unwrap_or(own::FEM),
                fyb: i.own.fyb.unwrap_or(own::FYB),
            };
            let says = |m: &str| match m {
                "Im" => "crushes the concrete",
                "Is" => "crushes the plate",
                "II" => "turns in both",
                "IIIm" => "bends in the plate, turns in the concrete",
                "IIIs" => "bends in the concrete, turns in the plate",
                _ => "bends in both",
            };
            let least = bolt.z().0;
            let rows = bolt.modes().iter().map(|(m, z)| vec![m.to_string(), says(m).into(), n0(*z), if *m == least { "governs".into() } else { String::new() }]).collect();
            out.push(("Sill bolt lateral value", table("Every way the bolt can yield", &["Mode", "The bolt", "Z, lb", ""], rows)));
        }
        let rows = r
            .piers
            .iter()
            .zip(&b.per_pier)
            .map(|(p, n)| vec![format!("{}", p.index + 1), d2(p.width_ft), format!("{:.1}", p.unit_shear_wind_plf.max(p.unit_shear_seismic_plf)), n.to_string()])
            .collect();
        out.push(("Sill anchorage", table(&format!("Bolts in each length of plate at {} in", b.spacing_in), &["Pier", "b, ft", "v, plf", "Bolts"], rows)));
    }

    let area = post_areas(i).1.max(0.1);
    let rows: Vec<Vec<String>> = r
        .moved
        .iter()
        .map(|m| {
            let (v, h, b) = (m.v_plf, m.height_ft, m.width_ft);
            let bend = 8.0 * v * h.powi(3) / (p.e * area * b);
            let slide = if r.ga_kip_in > 0.0 { v * h / (1000.0 * r.ga_kip_in) } else { 0.0 };
            let rock = h * m.slip_in / b;
            vec![format!("{}, {}", m.what, m.load), format!("{v:.1}"), d2(h), d2(b), format!("{bend:.4}"), format!("{slide:.4}"), format!("{rock:.4}"), format!("{:.4}", bend + slide + rock)]
        })
        .collect();
    if !rows.is_empty() {
        out.push(("Shear wall deflection", table("The three parts of each deflection", &["Pier, load", "v, plf", "h, ft", "b, ft", "Posts stretch, in", "Panels and nails, in", "Hold-down stretch, in", "δ, in"], rows)));
    }
    out
}

/// What each pier's ends put on the footing: by case, unfactored, and the
/// largest of the ASD combinations.
pub fn passes_on(i: &WoodShearwallInput, r: &WoodShearwallResult) -> Option<StepTable> {
    let f = factors(i);
    let (wind, seismic, dead) = applied_story(i);
    let whole = i.method == DesignMethod::ForceTransfer;
    // One column a pier; a force-transfer wall presses at its two ends.
    let list: Vec<&PierForces> = if whole { r.piers.iter().take(1).collect() } else { r.piers.iter().collect() };
    if list.is_empty() {
        return None;
    }
    let row = |name: &str, of: &dyn Fn(&PierForces) -> String| std::iter::once(name.to_string()).chain(list.iter().map(|p| of(p))).collect::<Vec<_>>();
    let mut rows = Vec::new();
    if i.method != DesignMethod::PortalFrame {
        let width = |p: &PierForces| if whole { i.length_ft } else { p.width_ft };
        let couple = |asd: f64, k: f64, v: f64, p: &PierForces| {
            let force = if whole { v } else if k > 0.0 { asd * p.width_ft / k } else { 0.0 };
            format!("± {}", n0(force * i.height_ft / p.arm_ft.max(0.1)))
        };
        rows.push(row("D", &|p| n0(dead * width(p) / 2.0)));
        if i.uplift_plf > 0.0 {
            rows.push(row("W, roof uplift", &|p| format!("-{}", n0(i.uplift_plf * width(p) / 2.0))));
        }
        rows.push(row("W", &|p| couple(p.unit_shear_wind_plf, f.f_w, wind, p)));
        rows.push(row("E", &|p| couple(p.unit_shear_seismic_plf, f.f_e, seismic, p)));
    }
    if i.method == DesignMethod::Segmented {
        // The wider opening's header, at the end beside it.
        let wide = |p: &PierForces| {
            let piers = Geometry { length_ft: i.length_ft, height_ft: i.height_ft, openings: i.openings.clone() }.piers().unwrap_or_default();
            let ends = piers.iter().find(|q| q.index == p.index).map_or([0.0; 2], |q| [q.x_ft, q.x_ft + q.width_ft]);
            i.openings.iter().filter(|o| (o.right_ft() - ends[0]).abs() < 1e-6 || (o.x_ft - ends[1]).abs() < 1e-6).map(|o| o.width_ft).fold(0.0, f64::max)
        };
        if !i.openings.is_empty() && i.uplift_plf > 0.0 {
            rows.push(row("W, uplift by the header beside it", &|p| format!("-{}", n0(i.uplift_plf * wide(p) / 2.0))));
        }
        if let Some(d) = i.header_dead_plf.filter(|d| *d > 0.0 && !i.openings.is_empty()) {
            rows.push(row("D, by the header beside it", &|p| n0(d * wide(p) / 2.0)));
        }
    }
    rows.push(row("Largest pull, ASD", &|p| n0(p.tension_lb)));
    rows.push(row("Largest push, ASD", &|p| n0(p.compression_lb)));
    let mut head = vec!["At each end".to_string()];
    head.extend(list.iter().map(|p| if whole { "Wall ends, lb".into() } else { format!("Pier {}, lb", p.index + 1) }));
    Some(StepTable { steps: Vec::new(), title: if i.method == DesignMethod::PortalFrame { "Loads to the footing (ASD)" } else { "Loads to the footing, by case (D, W and E unfactored)" }.into(), head, rows })
}

/// A pier's top movement by the unit load method: the posts' stretch added
/// up slice by slice, the panel's shear, and the turn the slip lets happen.
fn unit_load(v: f64, h: f64, b: f64, ea: f64, ga: f64, da: f64) -> f64 {
    const SLICES: usize = 400;
    let dy = h / SLICES as f64;
    let posts: f64 = (0..SLICES)
        .map(|k| {
            let above = h - (k as f64 + 0.5) * dy;
            // Force in each post under the load, and under one pound.
            2.0 * (v * b * above / b) * (above / b) * dy / ea
        })
        .sum();
    let panel: f64 = if ga > 0.0 { (0..SLICES).map(|_| v / (1000.0 * ga) * dy).sum() } else { 0.0 };
    posts * 12.0 + panel + (da / b) * h
}

fn sliced(m: &Moved, ea: f64, ga: f64) -> f64 {
    unit_load(m.v_plf, m.height_ft, m.width_ft, ea, ga, m.slip_in)
}

/// The numbers the checks rest on, found again another way.
pub fn second(i: &WoodShearwallInput, r: &WoodShearwallResult) -> Vec<SecondLook> {
    let mut out = Vec::new();
    let f = factors(i);
    let (wind, seismic, _) = applied_story(i);
    let mut look = |what: String, by: &str, sheet: f64, again: f64, unit: &str, within: f64| out.push(SecondLook { what, by: by.into(), sheet, again, unit: unit.into(), within });

    // Everything the piers carry is what came in at the top.
    match (i.method, &r.transfer) {
        (DesignMethod::ForceTransfer, Some(t)) => {
            let v = (f.f_w * wind).max(f.f_e * seismic);
            let sum: f64 = t.pier_plf.iter().zip(&r.piers).map(|(v, p)| v * p.width_ft).sum();
            look("Shear beside the openings".into(), "a cut through the piers", v, sum, "lb", 1e-6);
            let above = t.corner_plf.iter().zip(&r.piers).map(|(v, p)| v * p.width_ft).sum::<f64>() + t.straps.iter().map(|s| s.force_lb).sum::<f64>();
            look("Shear over the openings".into(), "a cut through the corners and the straps", v, above, "lb", 1e-6);
            for z in r.strap_zones.iter().filter(|z| !z.across) {
                // Down the sub-region: v1 over the opening's height and v2
                // over the rest carry the wall's own V h / L.
                let at = format!("opening {} {}", z.opening_index + 1, if z.left { "left" } else { "right" });
                let base = if z.load == "wind" { f.f_w * wind } else { f.f_e * seismic } / i.length_ft;
                look(format!("Strap sub-region, {at}"), "a cut down through it", base * i.height_ft, z.beside_plf * z.height_ft + z.corner_plf * z.band_ft, "lb", 1e-6);
            }
        }
        (DesignMethod::Perforated, _) => {
            let geom = Geometry { length_ft: i.length_ft, height_ft: i.height_ft, openings: i.openings.clone() };
            let cut: Vec<f64> = r.piers.iter().map(|p| p.width_ft * p.factor).collect();
            if let (Some(co), None, Ok((_, share, tall))) = (r.co, i.own.co, ses_wood::shearwall::perforated_adjustment(&geom, &cut)) {
                // The table's rows step up to the next opening height.
                let tall = [1.0 / 3.0, 0.5, 2.0 / 3.0, 5.0 / 6.0, 1.0].into_iter().find(|x| tall <= x + 1e-6).unwrap_or(1.0);
                let open = 1.0 / (1.0 + tall * (1.0 - share) / share);
                look("Perforated factor Co".into(), "the sheathing area equation behind the table", co, (open / (3.0 - 2.0 * open) / share).min(1.0), "", 0.025);
            }
        }
        _ => {
            for (name, v, of) in [("wind", f.f_w * wind, (|p| p.unit_shear_wind_plf) as fn(&PierForces) -> f64), ("seismic", f.f_e * seismic, |p| p.unit_shear_seismic_plf)] {
                look(format!("Story shear, {name}"), "the shear of every pier added up", v, r.piers.iter().map(|p| of(p) * p.width_ft).sum(), "lb", 1e-6);
            }
        }
    }
    if matches!(i.method, DesignMethod::Segmented | DesignMethod::ForceTransfer) && r.piers.len() > 1 {
        // The least movement of any pier against the most, each by adding up
        // slices. In a force-transfer wall a pier has a line for each way.
        let ways = if i.method == DesignMethod::ForceTransfer { 2 } else { 1 };
        let ea = Post::of(i).e * post_areas(i).1.max(0.1);
        for load in ["wind", "seismic"] {
            let lines: Vec<f64> = r.moved.iter().filter(|m| m.load == load && m.v_plf > 0.0).map(|m| sliced(m, ea, r.ga_kip_in)).collect();
            let by: Vec<f64> = lines.chunks(ways).map(|c| c.iter().sum::<f64>() / c.len() as f64).collect();
            if by.len() > 1 {
                look(format!("Piers move alike, {load}"), "the stiffest and the softest pier, 400 slices each", by.iter().copied().fold(0.0, f64::max), by.iter().copied().fold(f64::INFINITY, f64::min), "in", 1e-3);
            }
        }
    }

    // The pull and the push, from the free body.
    if i.method != DesignMethod::PortalFrame {
        for (full, tag, what) in [(false, "T", "Hold-down tension"), (true, "C", "Post compression")] {
            let of = |p: &PierForces| if full { p.compression_lb } else { p.tension_lb };
            let Some(p) = r.piers.iter().max_by(|a, b| of(a).total_cmp(&of(b))) else { continue };
            let body = pier_body(i, r, p, full);
            let again = body.actions.iter().find(|a| a.tag == tag).map_or(0.0, |a| match a.load {
                Load::Force { f } => f[1].abs(),
                _ => 0.0,
            });
            look(what.into(), "ΣF and ΣM of the free body drawn", of(p), again, "lb", 1e-3);
        }
    }

    // The deflection, by adding up slices of the wall.
    let ea = Post::of(i).e * post_areas(i).1.max(0.1);
    let by = |load: &str| {
        let all: Vec<f64> = r.moved.iter().filter(|m| m.load == load).map(|m| sliced(m, ea, r.ga_kip_in)).collect();
        // A force-transfer wall moves by the mean of its piers.
        if i.method == DesignMethod::ForceTransfer { all.iter().sum::<f64>() / all.len().max(1) as f64 } else { all.into_iter().fold(0.0, f64::max) }
    };
    if i.method != DesignMethod::PortalFrame {
        look("Deflection, wind".into(), "unit load method, 400 slices", r.deflection_wind_in, by("wind"), "in", 0.002);
        look("Deflection, seismic".into(), "unit load method, 400 slices", r.deflection_seismic_in, by("seismic"), "in", 0.002);
    }
    out
}
