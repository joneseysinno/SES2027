//! What the one page, the detailed result and the electronic audit print
//! beyond the steps (ADR 0148): every check with its demand and capacity,
//! the working of each pier, post, bolt and hold-down in a table, what the
//! wall hands to the footing, and the numbers found again another way.

use ses_calc::fbd::Load;
use ses_calc::work::{CheckRow, SecondLook, StepTable};
use ses_wood::section::SawnSection;
use ses_wood::shearwall::anchors::SillBolt;
use ses_wood::shearwall::own::{self, Factors, Post};
use ses_wood::shearwall::{DesignMethod, Geometry, PierForces, WoodShearwallInput, WoodShearwallResult, applied_story};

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

/// Slip of the hold-down under wind (ASD) and seismic (strength), inches.
fn slips(i: &WoodShearwallInput, r: &WoodShearwallResult) -> (f64, f64) {
    if let Some(d) = i.delta_a_in {
        return (d, d);
    }
    let Some(h) = &r.holdown else { return (0.0, 0.0) };
    let max = |of: fn(&PierForces) -> f64| r.piers.iter().map(of).fold(0.0, f64::max);
    let at = |t: f64, allow: f64| if allow > 0.0 { h.device.stretch_in * t / allow } else { 0.0 };
    let f = factors(i);
    let up = if f.f_e > 0.0 { 1.0 / f.f_e } else { 1.0 };
    (at(max(|p| p.tension_wind_lb), h.device.allow_wind_lb), at(max(|p| p.tension_seismic_lb) * up, h.device.allow_seismic_lb))
}

/// (what, unit shear plf, width ft, slip in) of every line of the
/// deflection: a perforated wall moves as one, the others pier by pier.
fn movers(i: &WoodShearwallInput, r: &WoodShearwallResult) -> Vec<(String, f64, f64, f64)> {
    let f = factors(i);
    let up = if f.f_e > 0.0 { 1.0 / f.f_e } else { 1.0 };
    let (dw, de) = slips(i, r);
    let of = |name: String, p: &PierForces, b: f64| [(format!("{name}, wind"), p.unit_shear_wind_plf, b, dw), (format!("{name}, seismic"), p.unit_shear_seismic_plf * up, b, de)];
    match i.method {
        DesignMethod::PortalFrame => Vec::new(),
        DesignMethod::Perforated => r.piers.first().map(|p| of("Wall".into(), p, r.piers.iter().map(|p| p.width_ft).sum()).to_vec()).unwrap_or_default(),
        _ => r.piers.iter().flat_map(|p| of(format!("Pier {}", p.index + 1), p, p.width_ft)).collect(),
    }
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
                rows.push(vec![
                    if whole { format!("Wall, {by}") } else { format!("{}, {by}", p.index + 1) },
                    n0(v),
                    n0(v * h),
                    format!("{down:.1}"),
                    format!("{add:.1}"),
                    format!("{:.3}", p.arm_ft),
                    n0(t),
                    n0(c),
                ]);
            }
        }
        let head = ["Pier, load", "V, lb", "V h, lb·ft", "D holding down, plf", "D adding, plf", "Arm, ft", "T, lb", "C, lb"];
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
    let rows: Vec<Vec<String>> = movers(i, r)
        .into_iter()
        .map(|(what, v, b, da)| {
            let bend = 8.0 * v * h.powi(3) / (p.e * area * b);
            let slide = if r.ga_kip_in > 0.0 { v * h / (1000.0 * r.ga_kip_in) } else { 0.0 };
            let rock = h * da / b;
            vec![what, format!("{v:.1}"), format!("{bend:.4}"), format!("{slide:.4}"), format!("{rock:.4}"), format!("{:.4}", bend + slide + rock)]
        })
        .collect();
    if !rows.is_empty() {
        out.push(("Shear wall deflection", table("The three parts of each deflection", &["Pier, load", "v, plf", "Posts stretch, in", "Panels and nails, in", "Hold-down stretch, in", "δ, in"], rows)));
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
        rows.push(row("W", &|p| couple(p.unit_shear_wind_plf, f.f_w, wind, p)));
        rows.push(row("E", &|p| couple(p.unit_shear_seismic_plf, f.f_e, seismic, p)));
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
    let by = |load: &str| movers(i, r).iter().filter(|m| m.0.ends_with(load)).map(|m| unit_load(m.1, i.height_ft, m.2, ea, r.ga_kip_in, m.3)).fold(0.0, f64::max);
    if i.method != DesignMethod::PortalFrame {
        look("Deflection, wind".into(), "unit load method, 400 slices", r.deflection_wind_in, by("wind"), "in", 0.002);
        look("Deflection, seismic".into(), "unit load method, 400 slices", r.deflection_seismic_in, by("seismic"), "in", 0.002);
    }
    out
}
