//! Inputs and pictures for the wood column. One field per row; member
//! fields show for the kind picked.

use serde_json::{Value, json};
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::sketch::{Anchor, Fill, Item, LoadKind, Sketch, Stroke, Unit, View};
use ses_calc::units::Dim;
use ses_wood::beam::products;
use ses_wood::column::{ColumnKind, Ends, WoodColumnInput, WoodColumnResult, check_column};

pub const GOVERNING: &[&str] = &["Slenderness ℓe/d", "Compression", "Compression and bending", "Bearing", "Uplift tension"];

fn nds(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("nds-2024", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn kind_is(kinds: &[&str]) -> When {
    let v: Vec<Value> = kinds.iter().map(|k| json!(k)).collect();
    When::is("/kind", &v)
}

pub fn schema() -> Schema {
    let glulam_opts: Vec<(&str, &str)> = products::glulams().iter().map(|p| (p.key.as_str(), p.label.as_str())).collect();
    let scl_opts: Vec<(&str, &str)> = products::column_scl().map(|p| (p.key.as_str(), p.label.as_str())).collect();
    let species_opts = ses_wood::lumber::species_choices();
    let grade_opts = ses_wood::lumber::grade_choices();
    let msr_opts = ses_wood::lumber::msr_choices();
    Schema {
        named_cells: Vec::new(),
        loads: vec![
            LoadList::new("/areas", "Tributary areas", "psf", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr")]),
            LoadList::new("/axial", "Point loads", "lb", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W"), ("seismic", "E")]),
        ],
        groups: vec![
            Group::new("length", "Height and bracing").view("height").note(
                "The height is the unbraced length about the strong axis: top of footing to the underside of the beam. A post in a sheathed wall is braced about its weak axis by the sheathing. From drafting the height follows the column.",
            ),
            Group::new("member", "Member").view("section").note(
                "A solid post, a built-up column of 2x plies, glulam, or a maker's PSL, LVL or LSL (Weyerhaeuser, Boise Cascade). 6x6 and larger are posts and timbers (Table 4D); 4x posts and plies are dimension lumber (Table 4A, Southern Pine 4B, MSR 4C). The optimizer looks at every kind and puts the smallest that passes beside yours.",
            ),
            Group::new("service", "Service conditions and base").view("capacity").note(
                "The picture is the allowable load P′ (D + L) against height for this section: a column loses capacity quickly once it is slender. The dot is your column.",
            ),
            Group::new("loads", "Axial loads").view("loads").note(
                "Loads from the beam or header above come along the force flow when the column is linked in drafting. Add tributary areas (psf × width × length) or point loads in lb. The column's weight is added to dead.",
            ),
            Group::new("bending", "Bending").view("bending").report("elevation").note(
                "A beam bearing on one side of a cap puts the load off centre. Wind on an exterior post bends it about the strong axis; ASD uses 0.6W.",
            ),
        ],
        inputs: vec![
            num("/height_ft", "Height (unbraced, strong axis)", "length", "ft", Dim::Length).symbol("ℓu").sketch("height").code(nds("3.7.1", "Column stability factor")),
            InputSpec::new(
                "/ends",
                "End conditions",
                "length",
                Kind::choice(&[
                    ("pinned", "Pinned both ends, braced (Ke 1.0)"),
                    ("fixed_pinned", "Fixed base, pinned top (Ke 0.80)"),
                    ("fixed", "Fixed both ends (Ke 0.65)"),
                    ("fixed_free", "Fixed base, free top (Ke 2.10)"),
                    ("custom", "Typed Ke"),
                ]),
            )
            .help("Almost every wood post is pinned at both ends: a post base and a cap are not moment connections.")
            .code(nds("Table G1", "Buckling length coefficients"))
            .drives(GOVERNING),
            num("/ke", "Ke", "length", "", Dim::Ratio).when(When::is("/ends", &[json!("custom")])),
            num("/weak_unbraced_ft", "Weak axis unbraced length", "length", "ft", Dim::Length)
                .help("Blocking or a girt part way up. Zero: the full height.")
                .when(When::is("/sheathed", &[json!(false)])),
            InputSpec::new("/sheathed", "Braced by wall sheathing (weak axis)", "length", Kind::Toggle)
                .help("A king, trimmer or post pack inside a sheathed wall.")
                .drives(GOVERNING),
            InputSpec::new(
                "/kind",
                "Kind",
                "member",
                Kind::choice(&[("sawn", "Solid sawn post"), ("built_up", "Built-up 2x plies"), ("glulam", "Glulam"), ("scl", "PSL, LVL, or LSL (maker library)")]),
            )
            .drives(GOVERNING),
            InputSpec::new(
                "/post",
                "Size",
                "member",
                Kind::choice(&[("P4x4", "4x4"), ("P4x6", "4x6"), ("P4x8", "4x8"), ("P6x6", "6x6"), ("P6x8", "6x8"), ("P8x8", "8x8")]),
            )
            .when(kind_is(&["sawn"]))
            .code(nds("Table 4A", "Dimension lumber"))
            .code(nds("Table 4D", "Timbers"))
            .drives(GOVERNING),
            num("/plies", "Plies", "member", "", Dim::Ratio).when(kind_is(&["built_up"])).code(nds("15.3", "Built-up columns")),
            InputSpec::new("/ply", "Ply", "member", Kind::choice(&[("P2x4", "2x4"), ("P2x6", "2x6"), ("P2x8", "2x8")]))
                .when(kind_is(&["built_up"]))
                .drives(GOVERNING),
            InputSpec::new("/fastening", "Plies joined by", "member", Kind::choice(&[("nailed", "Nails (Kf 0.6)"), ("bolted", "Bolts (Kf 0.75)")]))
                .when(kind_is(&["built_up"]))
                .code(nds("15.3.2", "Column stability factor for built-up columns"))
                .drives(GOVERNING),
            InputSpec::new("/species", "Species", "member", Kind::choice(&species_opts))
                .when(kind_is(&["sawn", "built_up"]))
                .drives(GOVERNING),
            InputSpec::new("/grading", "Grading", "member", Kind::choice(&[("visual", "Visually graded"), ("msr", "Machine stress rated (MSR)")]))
                .when(kind_is(&["sawn", "built_up"]))
                .help("MSR is for 4x posts and 2x plies; timbers (6x6 and larger) are visually graded.")
                .code(nds("Table 4C", "Mechanically graded lumber"))
                .drives(GOVERNING),
            InputSpec::new("/grade", "Grade", "member", Kind::choice(&grade_opts))
                .when(kind_is(&["sawn", "built_up"]).and(When::is_not("/grading", &[json!("msr")])))
                .help("Dense grades are Southern Pine only; Construction, Standard and Utility are 4 in. wide only; timbers take Select Structural, No.1, No.2 (Dense for DF-L and Southern Pine).")
                .drives(GOVERNING),
            InputSpec::new("/msr", "MSR grade", "member", Kind::choice(&msr_opts))
                .when(kind_is(&["sawn", "built_up"]).and(When::is("/grading", &[json!("msr")])))
                .help("Fv, Fc⊥ and G come from the species (Table 4C footnote).")
                .code(nds("Table 4C", "Mechanically graded lumber"))
                .drives(GOVERNING),
            InputSpec::new("/glulam", "Combination", "member", Kind::choice(&glulam_opts))
                .when(kind_is(&["glulam"]))
                .code(nds("Table 5A", "Glulam reference values"))
                .drives(GOVERNING),
            InputSpec::new("/scl", "Product", "member", Kind::choice(&scl_opts)).when(kind_is(&["scl"])).drives(GOVERNING),
            num("/width_in", "Width b", "member", "in", Dim::Length).symbol("b").when(kind_is(&["glulam", "scl"])).sketch("b"),
            num("/depth_in", "Depth d", "member", "in", Dim::Length).symbol("d").when(kind_is(&["glulam", "scl"])).sketch("d"),
            InputSpec::new("/max_width_in", "Widest the optimizer may use", "member", Kind::number(Dim::Length, "in"))
                .help("3.5 in inside a 2x4 wall, 5.5 in inside a 2x6 wall. Zero: any width."),
            InputSpec::new("/wet", "Wet service", "service", Kind::Toggle)
                .help("Over 19% moisture in service: exposed, or on concrete without a barrier.")
                .code(nds("Table 4A", "Wet service factor"))
                .drives(GOVERNING),
            InputSpec::new("/incised", "Incised (treated)", "service", Kind::Toggle)
                .when(kind_is(&["sawn", "built_up"]))
                .code(nds("4.3.8", "Incising factor"))
                .drives(GOVERNING),
            InputSpec::new(
                "/base",
                "Bears on",
                "service",
                Kind::choice(&[
                    ("concrete", "Concrete or a steel post base (end grain)"),
                    ("spf_plate", "SPF plate or beam"),
                    ("hem_fir_plate", "Hem-Fir plate or beam"),
                    ("df_plate", "DF-L plate or beam"),
                ]),
            )
            .code(nds("3.10.1", "Bearing parallel to grain"))
            .code(nds("3.10.2", "Bearing perpendicular to grain"))
            .drives(GOVERNING),
            InputSpec::new("/self_weight", "Add column weight", "loads", Kind::Toggle).drives(GOVERNING),
            num("/ecc_in", "Load eccentricity", "bending", "in", Dim::Length).symbol("e").sketch("ecc").code(nds("3.9.2", "Bending and axial compression")),
            num("/wind_psf", "Wind on the face (C&C)", "bending", "psf", Dim::Pressure),
            num("/wind_width_ft", "Width of wall on the post", "bending", "ft", Dim::Length),
        ],
        sketch: false,
        layout: None,
    }
}

pub fn views(i: &WoodColumnInput) -> Vec<View> {
    let r = check_column(i);
    vec![
        View { id: "height".into(), title: "Height, bracing and buckled shape".into(), sketch: post(i, r.as_ref().ok(), Part::Height) },
        View { id: "bending".into(), title: "What bends the column".into(), sketch: post(i, r.as_ref().ok(), Part::Bending).tinted("w", LoadKind::Wind) },
        View { id: "elevation".into(), title: "Column, bracing and loads".into(), sketch: elevation(i, r.as_ref().ok()).tinted("w", LoadKind::Wind) },
        View { id: "section".into(), title: "Section and the axis that buckles".into(), sketch: section(i, r.as_ref().ok()).in_units(Unit::Inches) },
        View { id: "capacity".into(), title: "Allowable load against height".into(), sketch: capacity(i, r.as_ref().ok()) },
        View { id: "loads".into(), title: "Axial load by case".into(), sketch: loads(i, r.as_ref().ok()) },
    ]
}

pub fn views_value(input: &Value) -> Vec<View> {
    match serde_json::from_value::<WoodColumnInput>(input.clone()) {
        Ok(i) => views(&i),
        Err(_) => views(&WoodColumnInput::default()),
    }
}

fn rect(id: String, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id, points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

fn line(a: [f64; 2], b: [f64; 2], stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

fn note(id: &str, at: [f64; 2], text: String, size: f64, anchor: Anchor) -> Item {
    Item::Note { id: id.into(), at, text, size, anchor }
}

fn n0(x: f64) -> String {
    let r = x.round() as i64;
    let s = r.abs().to_string();
    let mut out = String::new();
    for (k, ch) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if r < 0 { format!("-{out}") } else { out }
}

/// Which part of the column's picture to draw: a pod shows its own part.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Height,
    Bending,
    All,
}

/// The column standing on its base, the load on its cap (off centre by e),
/// wind on its face, bracing ticks, and the buckled shape about the axis
/// that governs.
pub fn elevation(i: &WoodColumnInput, r: Option<&WoodColumnResult>) -> Sketch {
    post(i, r, Part::All)
}

fn post(i: &WoodColumnInput, r: Option<&WoodColumnResult>, part: Part) -> Sketch {
    let h = i.height_ft.max(1.0);
    let w = r.map(|r| r.section.d / 12.0).unwrap_or(0.3).clamp(0.04 * h, 0.09 * h);
    let ts = 0.03 * h;
    let mut items = vec![
        rect("column".into(), -w / 2.0, 0.0, w / 2.0, h, Fill::Structure),
        rect("base".into(), -2.5 * w, -0.06 * h, 2.5 * w, 0.0, Fill::Concrete),
        rect("cap".into(), -2.0 * w, h, 2.0 * w, h + 0.05 * h, Fill::Structure),
    ];
    if part != Part::Bending {
        items.push(Item::Dim { id: "height".into(), a: [-w / 2.0, 0.0], b: [-w / 2.0, h], offset: 0.25 * h, text: format!("ℓu = {} ft", trim(i.height_ft)), input: Some("/height_ft".into()) });
        // Buckled shape (dashed), by end condition.
        let ke = r.map(|r| r.factors.ke).unwrap_or(1.0);
        let amp = 0.08 * h;
        let shape = |t: f64| -> f64 {
            match i.ends {
                Ends::FixedFree => amp * (1.0 - (std::f64::consts::FRAC_PI_2 * t).cos()),
                Ends::Fixed => amp * 0.5 * (1.0 - (std::f64::consts::TAU * t).cos()),
                _ => amp * (std::f64::consts::PI * t).sin(),
            }
        };
        let n = 24;
        for k in 0..n {
            let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
            items.push(line([w / 2.0 + 0.03 * h + shape(t0), t0 * h], [w / 2.0 + 0.03 * h + shape(t1), t1 * h], Stroke::Hidden));
        }
        items.push(note("ke", [w / 2.0 + 0.15 * h, 0.5 * h], format!("buckled shape, Ke = {ke:.2}"), ts, Anchor::Start));
        // Weak-axis bracing.
        if i.sheathed {
            items.push(note("braced", [0.0, -0.12 * h], "weak axis braced by sheathing".into(), ts, Anchor::Middle));
        } else if i.weak_unbraced_ft > 0.0 && i.weak_unbraced_ft < i.height_ft {
            let mut y = i.weak_unbraced_ft;
            while y < h - 1e-6 {
                items.push(line([-1.5 * w, y], [1.5 * w, y], Stroke::Outline));
                y += i.weak_unbraced_ft;
            }
            items.push(note("braced", [0.0, -0.12 * h], format!("weak axis braced every {} ft", trim(i.weak_unbraced_ft)), ts, Anchor::Middle));
        }
    }
    if part != Part::Height {
        // The load on the cap, at its eccentricity.
        let e_ft = (i.ecc_in / 12.0).min(1.5 * w);
        // How much P is belongs to the axial loads.
        let p_text = match r {
            Some(r) if part == Part::All => format!("P (D+L) {} lb", n0(r.by_case[0] + r.by_case[1])),
            _ => "P".to_string(),
        };
        items.push(Item::Arrow { id: "ecc".into(), at: [e_ft, h + 0.05 * h], dir: [0.0, -0.15 * h], text: p_text, input: Some("/ecc_in".into()) });
        if i.ecc_in > 0.0 {
            items.push(note("e", [e_ft + 0.1 * h, h + 0.1 * h], format!("e = {} in", trim(i.ecc_in)), ts, Anchor::Start));
        }
        // Wind on the face.
        if i.wind_psf > 0.0 {
            for k in 1..5 {
                let y = h * k as f64 / 5.0;
                items.push(Item::Arrow { id: format!("w{k}"), at: [-w / 2.0, y], dir: [0.08 * h, 0.0], text: String::new(), input: None });
            }
            items.push(note("wind", [-w / 2.0 - 0.1 * h, 0.92 * h], format!("wind {} psf × {} ft", trim(i.wind_psf), trim(i.wind_width_ft)), ts, Anchor::End));
        }
    }
    Sketch { items, warnings: Vec::new(), ..Default::default() }
}

/// The cross-section, plies drawn, with b and d and the buckling axis.
pub fn section(i: &WoodColumnInput, r: Option<&WoodColumnResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the section.".into()], ..Default::default() };
    };
    let (b, d) = (r.section.b, r.section.d);
    let plies = if i.kind == ColumnKind::BuiltUp { i.plies.round().max(1.0) as usize } else { 1 };
    let pw = b / plies as f64;
    let mut items: Vec<Item> = (0..plies)
        .map(|k| rect(format!("ply-{k}"), k as f64 * pw, 0.0, (k + 1) as f64 * pw, d, Fill::Structure))
        .collect();
    let s = b.max(d);
    let ts = 0.07 * s;
    items.push(Item::Dim { id: "b".into(), a: [0.0, 0.0], b: [b, 0.0], offset: -0.15 * s, text: format!("b = {b:.3} in"), input: Some("/width_in".into()) });
    items.push(Item::Dim { id: "d".into(), a: [b, 0.0], b: [b, d], offset: -0.2 * s, text: format!("d = {d:.3} in"), input: Some("/depth_in".into()) });
    // The axis it buckles about, dashed through the centre.
    let weak = r.factors.buckles == "weak";
    if weak {
        items.push(line([b / 2.0, -0.1 * s], [b / 2.0, d + 0.1 * s], Stroke::Hidden));
    } else {
        items.push(line([-0.1 * s, d / 2.0], [b + 0.1 * s, d / 2.0], Stroke::Hidden));
    }
    items.push(note("label", [b / 2.0, d + 0.28 * s], r.section.label.clone(), ts, Anchor::Middle));
    items.push(note(
        "axis",
        [b / 2.0, d + 0.16 * s],
        format!(
            "buckles about the {} axis: ℓe/d = {:.1}{}",
            r.factors.buckles,
            r.factors.slender_strong.max(r.factors.slender_weak),
            if r.factors.kf < 1.0 { format!(", Kf = {}", r.factors.kf) } else { String::new() }
        ),
        ts * 0.8,
        Anchor::Middle,
    ));
    Sketch { items, warnings: vec![], ..Default::default() }
}

/// P′ (D + L, CD = 1.0) against height for this section, the service load
/// as a line, and the column as a dot.
pub fn capacity(i: &WoodColumnInput, r: Option<&WoodColumnResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the capacity curve.".into()], ..Default::default() };
    };
    let h_max = (i.height_ft * 2.0).max(16.0).min(40.0);
    let pts: Vec<(f64, f64)> = (1..=30)
        .filter_map(|k| {
            let h = h_max * k as f64 / 30.0;
            let mut t = i.clone();
            t.height_ft = h;
            if t.weak_unbraced_ft > h {
                t.weak_unbraced_ft = 0.0;
            }
            check_column(&t).ok().map(|x| (h, x.p_allow_lb / 1000.0))
        })
        .collect();
    let p_max = pts.iter().map(|p| p.1).fold(0.0, f64::max).max(1.0);
    let (wd, ht) = (10.0, 6.0);
    let sx = |h: f64| h / h_max * wd;
    let sy = |p: f64| p / p_max * ht;
    let ts = 0.28;
    let mut items = vec![line([0.0, 0.0], [wd, 0.0], Stroke::Outline), line([0.0, 0.0], [0.0, ht], Stroke::Outline)];
    // Flat from zero height to the first point: a short post crushes at Fc*.
    let mut poly = vec![[0.0, 0.0], [0.0, pts.first().map(|p| sy(p.1)).unwrap_or(0.0)]];
    poly.extend(pts.iter().map(|p| [sx(p.0), sy(p.1)]));
    poly.push([sx(h_max), 0.0]);
    items.push(Item::Region { id: "curve".into(), points: poly, fill: Fill::Diagram });
    let demand = (r.by_case[0] + r.by_case[1]) / 1000.0;
    if demand > 0.0 {
        items.push(line([0.0, sy(demand)], [wd, sy(demand)], Stroke::Hidden));
        items.push(note("demand", [wd, sy(demand) + 0.15], format!("D + L = {demand:.1} kips"), ts, Anchor::End));
    }
    let here = r.p_allow_lb / 1000.0;
    let (x, y) = (sx(i.height_ft.min(h_max)), sy(here));
    items.push(Item::Region { id: "you".into(), points: vec![[x - 0.12, y], [x, y + 0.12], [x + 0.12, y], [x, y - 0.12]], fill: Fill::Structure });
    items.push(note("you-t", [x + 0.2, y + 0.2], format!("{} ft: P′ = {:.1} kips", trim(i.height_ft), here), ts, Anchor::Start));
    if r.max_height_ft > 0.0 && r.max_height_ft < h_max {
        let xm = sx(r.max_height_ft);
        items.push(line([xm, 0.0], [xm, ht], Stroke::Hidden));
        items.push(note("max", [xm, ht + 0.15], format!("tallest that passes {:.2} ft", r.max_height_ft), ts, Anchor::Middle));
    }
    for k in 0..=4 {
        let h = h_max * k as f64 / 4.0;
        items.push(note(&format!("hx{k}"), [sx(h), -0.4], format!("{} ft", trim(h)), ts, Anchor::Middle));
        let p = p_max * k as f64 / 4.0;
        items.push(note(&format!("py{k}"), [-0.15, sy(p)], format!("{p:.0}"), ts, Anchor::End));
    }
    items.push(note("ylabel", [0.0, ht + 0.5], "P′ kips (D + L, CD = 1.0)".into(), ts, Anchor::Start));
    Sketch { items, warnings: vec![], ..Default::default() }
}

/// Axial load by case.
pub fn loads(_i: &WoodColumnInput, r: Option<&WoodColumnResult>) -> Sketch {
    axial_bars(r.map(|r| &r.by_case))
}

/// Service axial load by case (D, L, S, Lr, W, E; lb), a bar for each.
pub(crate) fn axial_bars(by_case: Option<&[f64; 6]>) -> Sketch {
    let Some(by_case) = by_case else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to list the loads.".into()], ..Default::default() };
    };
    let pmax = by_case.iter().copied().map(f64::abs).fold(0.0, f64::max).max(1.0);
    let mut items = Vec::new();
    let names = ["D", "L", "S", "Lr", "W", "E"];
    // Only the cases there are, side by side.
    for (n, (k, v)) in by_case.iter().enumerate().filter(|(_, v)| **v != 0.0).enumerate() {
        let x = n as f64 * 1.5;
        let hgt = 4.0 * v.abs() / pmax;
        items.push(rect(format!("bar-{k}"), x, 0.0, x + 1.0, hgt, Fill::Diagram));
        items.push(note(&format!("n-{k}"), [x + 0.5, -0.4], names[k].into(), 0.3, Anchor::Middle));
        items.push(note(&format!("v-{k}"), [x + 0.5, hgt + 0.15], format!("{} lb", n0(*v)), 0.25, Anchor::Middle));
    }
    if items.is_empty() {
        return Sketch { items, warnings: vec!["No axial load yet.".into()], ..Default::default() };
    }
    Sketch { items, warnings: vec![], ..Default::default() }
        .tinted("bar-0", LoadKind::Dead)
        .tinted("bar-1", LoadKind::Live)
        .tinted("bar-2", LoadKind::Snow)
        .tinted("bar-3", LoadKind::RoofLive)
        .tinted("bar-4", LoadKind::Wind)
        .tinted("bar-5", LoadKind::Seismic)
}

fn trim(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 { format!("{x:.0}") } else { format!("{x:.2}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wood_column::WoodColumnCalc;
    use ses_calc::Method;

    #[test]
    fn every_schema_path_exists_and_every_sketch_is_drawn() {
        let s = schema();
        let blank = serde_json::to_value(WoodColumnInput::default()).unwrap();
        assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
        let pictures = views(&WoodColumnInput::default());
        for g in &s.groups {
            if let Some(id) = &g.view {
                assert!(pictures.iter().any(|v| v.id == *id), "{id}");
            }
        }
        for spec in &s.inputs {
            assert!(s.groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
            assert!(blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
            if let Some(id) = &spec.sketch {
                let drawn = pictures.iter().any(|v| v.sketch.items.iter().any(|item| item.id() == Some(id.as_str())));
                assert!(drawn, "sketch {id} is not drawn");
            }
            for d in &spec.drives {
                assert!(GOVERNING.contains(&d.as_str()), "{d}");
            }
        }
        let out = WoodColumnCalc.evaluate(ses_calc::Inputs::new(&blank, &Default::default())).unwrap();
        let labels: Vec<_> = out.governing.iter().map(|g| g.label.clone()).collect();
        assert_eq!(labels, GOVERNING);
        for v in &pictures {
            assert!(v.sketch.bounds().is_some(), "{} is empty", v.id);
        }
    }

    #[test]
    fn choosing_glulam_sets_a_glulam_size() {
        let mut v = serde_json::to_value(WoodColumnInput::default()).unwrap();
        WoodColumnCalc.edit(&mut v, "/kind", json!("glulam"));
        let i: WoodColumnInput = serde_json::from_value(v).unwrap();
        assert_eq!((i.width_in, i.depth_in), (5.125, 6.0));
    }
}
