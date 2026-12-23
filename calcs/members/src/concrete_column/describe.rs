//! Inputs and pictures for the concrete column: the section with its bars
//! and ties, the column with its end moments and buckled shape, and the
//! P–M interaction diagram with every combination's demand point.

use serde_json::{Value, json};
use ses_calc::loads::LoadList;
use ses_calc::schema::{ClauseRef, Group, InputSpec, Kind, Schema, When};
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, Unit, View};
use ses_calc::units::Dim;
use ses_concrete::column::{ConcreteColumnInput, ConcreteColumnResult, Interaction, Shape, check_column};

pub const GOVERNING: &[&str] = &["Axial and bending", "Axial, weak axis", "Slenderness kℓu/r", "Shear", "Steel ratio", "Bars", "Ties or spiral"];

fn aci(loc: &str, title: &str) -> ClauseRef {
    ClauseRef::new("aci-318-19", loc, title)
}

fn num(path: &str, label: &str, group: &str, unit: &str, dim: Dim) -> InputSpec {
    InputSpec::new(path, label, group, Kind::number(dim, unit)).drives(GOVERNING)
}

fn bars() -> Vec<(&'static str, &'static str)> {
    vec![("N3", "#3"), ("N4", "#4"), ("N5", "#5"), ("N6", "#6"), ("N7", "#7"), ("N8", "#8"), ("N9", "#9"), ("N10", "#10"), ("N11", "#11")]
}

fn shape_is(s: &str) -> When {
    When::is("/shape", &[json!(s)])
}

pub fn schema() -> Schema {
    Schema {
        one_picture: None,
        named_cells: Vec::new(),
        loads: vec![
            LoadList::new("/areas", "Tributary areas", "psf", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr")]),
            LoadList::new("/axial", "Point loads", "lb", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W"), ("seismic", "E")]),
            LoadList::new("/moments", "End moments", "ft·lb", &[("dead", "D"), ("live", "L"), ("snow", "S"), ("roof_live", "Lr"), ("wind", "W"), ("seismic", "E")]),
        ],
        groups: vec![
            Group::new("length", "Length and frame").view("length").note(
                "ℓu is the clear height between floors or beams. Braced (nonsway) frames use k = 1.0 conservatively. From drafting, the height follows the column.",
            ),
            Group::new("section", "Section and reinforcement").view("section").note(
                "For a rectangle, h is the side the entered moments bend (strong axis) and b the other. Bars are counted per face, corners included. f′c and fy link to the project; the office minimum is 2,500 psi.",
            ),
            Group::new("loads", "Axial loads").view("loads").report("interaction").note(
                "Loads from the beam, floor or column above come along the force flow when it is linked in drafting. Add tributary areas (psf × width × length) or point loads in lb. The interaction diagram is with the results.",
            ),
            Group::new("moments", "End moments").view("moments").report("elevation").note(
                "Unfactored end moments by case, ft·lb: x = 0 is the bottom, any other x the top. Single curvature (moments bending the column one way) is the severe case.",
            ),
            Group::new("optimizer", "Optimizer").view("section").note(
                "The optimizer tries square (or round) sections from the smallest side up, each with the least steel that passes, and stops at the first that works. Use puts a row of the table on the sheet; Option adds one to the results and the print.",
            ),
        ],
        inputs: vec![
            num("/height_ft", "Unsupported length", "length", "ft", Dim::Length).symbol("ℓu").sketch("height").code(aci("6.2.5.1", "Slenderness effects may be neglected")),
            num("/k", "Effective length factor", "length", "", Dim::Ratio).symbol("k").code(aci("6.6.4.4.2", "Critical buckling load")),
            InputSpec::new("/sway", "Sway (unbraced) frame", "length", Kind::Toggle)
                .help("Off when shear walls or braces stop the floor from moving sideways.")
                .code(aci("6.6.4.6", "Moment magnification method: sway frames"))
                .drives(GOVERNING),
            InputSpec::new("/shape", "Shape", "section", Kind::choice(&[("rect", "Rectangular"), ("round", "Round")])).drives(GOVERNING),
            num("/b_in", "b (narrow side)", "section", "in", Dim::Length).symbol("b").when(shape_is("rect")).sketch("b"),
            num("/h_in", "h (bending side)", "section", "in", Dim::Length).symbol("h").when(shape_is("rect")).sketch("h"),
            num("/dia_in", "Diameter", "section", "in", Dim::Length).symbol("D").when(shape_is("round")).sketch("dia"),
            num("/cover_in", "Clear cover to ties", "section", "in", Dim::Length).code(aci("Table 20.5.1.3.1", "Specified concrete cover")),
            InputSpec::new("/bar", "Bar", "section", Kind::choice(&bars())).drives(GOVERNING),
            num("/bars_b", "Bars on each b face", "section", "", Dim::Ratio).when(shape_is("rect")).code(aci("10.7.3.1", "Minimum number of longitudinal bars")),
            num("/bars_h", "Bars on each h face", "section", "", Dim::Ratio).when(shape_is("rect")),
            num("/bars_round", "Bars", "section", "", Dim::Ratio).when(shape_is("round")),
            InputSpec::new("/transverse", "Transverse steel", "section", Kind::choice(&[("ties", "Ties"), ("spiral", "Spiral")]))
                .code(aci("Table 21.2.2", "Strength reduction factor"))
                .drives(GOVERNING),
            InputSpec::new("/tie", "Tie or spiral bar", "section", Kind::choice(&bars())).code(aci("25.7.2.2", "Tie bar size")).drives(GOVERNING),
            num("/tie_spacing_in", "Tie spacing or spiral pitch", "section", "in", Dim::Length).code(aci("25.7.2.1", "Tie spacing")),
            num("/fc", "f′c", "section", "psi", Dim::Pressure).symbol("f′c").code(aci("19.2.1.1", "Limits on f'c by application")),
            num("/fy", "fy", "section", "psi", Dim::Pressure).symbol("fy"),
            InputSpec::new("/self_weight", "Add column weight", "loads", Kind::Toggle).drives(GOVERNING),
            InputSpec::new("/double_curvature", "Double curvature", "moments", Kind::Toggle)
                .help("On when the end moments bend the column into an S (common in a braced frame with beams at both ends).")
                .code(aci("6.6.4.5.3", "Factor Cm"))
                .drives(GOVERNING),
            InputSpec::new("/transverse_load", "Loads between the ends (Cm = 1)", "moments", Kind::Toggle).drives(GOVERNING),
            InputSpec::new("/min_size_in", "Smallest side to try", "optimizer", Kind::number(Dim::Length, "in")),
            InputSpec::new("/max_width_in", "Keep b at (0: square)", "optimizer", Kind::number(Dim::Length, "in"))
                .help("A column inside an 8 in wall: b stays 8 in and h grows."),
        ],
        sketch: false,
        layout: None,
    }
}

pub fn views(i: &ConcreteColumnInput) -> Vec<View> {
    let r = check_column(i);
    vec![
        View { id: "section".into(), title: "Section, bars and ties".into(), sketch: section_view(i, r.as_ref().ok()) },
        View { id: "length".into(), title: "Height and buckled shape".into(), sketch: elevation(i, r.as_ref().ok()).without(&["p", "mtop", "mbot"]) },
        View { id: "moments".into(), title: "End moments and curvature".into(), sketch: elevation(i, r.as_ref().ok()).without(&["p", "height", "klur"]) },
        View { id: "loads".into(), title: "Axial load by case".into(), sketch: crate::wood_column::axial_bars(r.as_ref().ok().map(|r| &r.axial)) },
        View { id: "elevation".into(), title: "Column, end moments and buckled shape".into(), sketch: elevation(i, r.as_ref().ok()) },
        View { id: "interaction".into(), title: "P–M interaction (strong axis) and every combination".into(), sketch: interaction_view(r.as_ref().ok()) },
    ]
}

pub fn views_value(input: &Value) -> Vec<View> {
    match serde_json::from_value::<ConcreteColumnInput>(input.clone()) {
        Ok(i) => views(&i),
        Err(_) => views(&ConcreteColumnInput::default()),
    }
}

fn note(id: &str, at: [f64; 2], text: String, size: f64, anchor: Anchor) -> Item {
    Item::Note { id: id.into(), at, text, size, anchor }
}

fn circle(cx: f64, cy: f64, r: f64, n: usize) -> Vec<[f64; 2]> {
    (0..n).map(|k| {
        let t = std::f64::consts::TAU * k as f64 / n as f64;
        [cx + r * t.cos(), cy + r * t.sin()]
    }).collect()
}

/// 1, 2 or 5 times a power of ten, at least `raw`.
fn nice_step(raw: f64) -> f64 {
    if !(raw > 0.0) {
        return 1.0;
    }
    let mag = 10f64.powf(raw.log10().floor());
    [1.0, 2.0, 5.0, 10.0].iter().map(|f| f * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag)
}

fn trim(x: f64) -> String {
    if (x - x.round()).abs() < 1e-9 { format!("{x:.0}") } else { format!("{x:.2}") }
}

/// The section: concrete, the tie or spiral line, every bar, b and h.
pub fn section_view(i: &ConcreteColumnInput, r: Option<&ConcreteColumnResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the section.".into()], ..Default::default() };
    };
    let s = &r.section;
    let mut items = Vec::new();
    let ts = 0.06 * s.h.max(s.b);
    let inner = i.cover_in + i.tie.dia() / 2.0;
    match i.shape {
        Shape::Rect => {
            let (bx, hy) = (s.b / 2.0, s.h / 2.0);
            items.push(Item::Region { id: "concrete".into(), points: vec![[-bx, -hy], [bx, -hy], [bx, hy], [-bx, hy]], fill: Fill::Concrete });
            let (tx, ty) = (bx - inner, hy - inner);
            for (a, b) in [([-tx, -ty], [tx, -ty]), ([tx, -ty], [tx, ty]), ([tx, ty], [-tx, ty]), ([-tx, ty], [-tx, -ty])] {
                items.push(Item::Line { a, b, stroke: Stroke::Rebar });
            }
            items.push(Item::Dim { id: "b".into(), a: [-bx, -hy], b: [bx, -hy], offset: -0.15 * s.h, text: format!("b = {} in", trim(s.b)), input: Some("/b_in".into()) });
            items.push(Item::Dim { id: "h".into(), a: [bx, -hy], b: [bx, hy], offset: -0.15 * s.b.max(s.h), text: format!("h = {} in (bending)", trim(s.h)), input: Some("/h_in".into()) });
        }
        Shape::Round => {
            let rr = s.h / 2.0;
            items.push(Item::Region { id: "concrete".into(), points: circle(0.0, 0.0, rr, 48), fill: Fill::Concrete });
            let ring = circle(0.0, 0.0, rr - inner, 48);
            for k in 0..ring.len() {
                items.push(Item::Line { a: ring[k], b: ring[(k + 1) % ring.len()], stroke: Stroke::Rebar });
            }
            items.push(Item::Dim { id: "dia".into(), a: [-rr, -rr], b: [rr, -rr], offset: -0.12 * s.h, text: format!("D = {} in", trim(s.h)), input: Some("/dia_in".into()) });
        }
    }
    for (k, p) in s.bars.iter().enumerate() {
        items.push(Item::Region { id: format!("bar-{k}"), points: circle(p.x, p.y, i.bar.dia() / 2.0, 10), fill: Fill::Structure });
    }
    let top = s.h / 2.0;
    items.push(note("label", [0.0, top + 0.3 * s.h.max(s.b)], s.label.clone(), ts, Anchor::Middle));
    items.push(note(
        "rho",
        [0.0, top + 0.18 * s.h.max(s.b)],
        format!("Ast {:.2} in², ρg {:.2}%, {} {} @ {} in", s.ast, s.rho * 100.0, i.tie.label(), if i.transverse == ses_concrete::column::Transverse::Spiral { "spiral" } else { "ties" }, trim(i.tie_spacing_in)),
        ts * 0.8,
        Anchor::Middle,
    ));
    Sketch { items, warnings: vec![], unit: Unit::Inches, ..Default::default() }
}

/// The column with its end moments (as curved arrows' tags), the buckled
/// shape in single or double curvature, and kℓu/r.
pub fn elevation(i: &ConcreteColumnInput, r: Option<&ConcreteColumnResult>) -> Sketch {
    let h = i.height_ft.max(1.0);
    let w = r.map(|r| r.section.h / 12.0).unwrap_or(1.0).clamp(0.05 * h, 0.12 * h);
    let ts = 0.03 * h;
    let mut items = vec![
        Item::Region { id: "column".into(), points: vec![[-w / 2.0, 0.0], [w / 2.0, 0.0], [w / 2.0, h], [-w / 2.0, h]], fill: Fill::Concrete },
        Item::Region { id: "floor-bot".into(), points: vec![[-3.0 * w, -0.06 * h], [3.0 * w, -0.06 * h], [3.0 * w, 0.0], [-3.0 * w, 0.0]], fill: Fill::Concrete },
        Item::Region { id: "floor-top".into(), points: vec![[-3.0 * w, h], [3.0 * w, h], [3.0 * w, h + 0.06 * h], [-3.0 * w, h + 0.06 * h]], fill: Fill::Concrete },
        Item::Dim { id: "height".into(), a: [-w / 2.0, 0.0], b: [-w / 2.0, h], offset: 0.3 * h, text: format!("ℓu = {} ft", trim(i.height_ft)), input: Some("/height_ft".into()) },
    ];
    let amp = 0.08 * h;
    let n = 24;
    for k in 0..n {
        let (t0, t1) = (k as f64 / n as f64, (k + 1) as f64 / n as f64);
        let f = |t: f64| if i.double_curvature { amp * (std::f64::consts::TAU * t).sin() } else { amp * (std::f64::consts::PI * t).sin() };
        items.push(Item::Line { a: [w / 2.0 + 0.04 * h + f(t0), t0 * h], b: [w / 2.0 + 0.04 * h + f(t1), t1 * h], stroke: Stroke::Hidden });
    }
    if let Some(r) = r {
        let p = (r.axial[0] + r.axial[1]) / 1000.0;
        items.push(Item::Arrow { id: "p".into(), at: [0.0, h + 0.06 * h], dir: [0.0, -0.15 * h], text: format!("P (D+L) {p:.1} kips"), input: None });
        let mt = (r.m_top[0] + r.m_top[1]) / 1000.0;
        let mb = (r.m_bot[0] + r.m_bot[1]) / 1000.0;
        items.push(note("mtop", [w / 2.0 + 0.2 * h, 0.93 * h], format!("M top (D+L) {mt:.1} kip·ft"), ts, Anchor::Start));
        items.push(note("mbot", [w / 2.0 + 0.2 * h, 0.07 * h], format!("M bottom (D+L) {mb:.1} kip·ft"), ts, Anchor::Start));
        let g = r.combos.iter().find(|c| c.name == r.governing);
        if let Some(g) = g {
            items.push(note(
                "klur",
                [w / 2.0 + 0.2 * h, 0.5 * h],
                format!("kℓu/r = {:.1} (limit {:.1}): {}", g.klu_r, g.limit, if g.slender { format!("δ = {:.2}", g.delta) } else { "short".into() }),
                ts,
                Anchor::Start,
            ));
        }
    }
    items.push(note("curv", [0.0, -0.14 * h], if i.double_curvature { "double curvature".into() } else { "single curvature".into() }, ts, Anchor::Middle));
    Sketch { items, warnings: vec![], ..Default::default() }
}

fn diagram(items: &mut Vec<Item>, d: &Interaction, sx: &dyn Fn(f64) -> f64, sy: &dyn Fn(f64) -> f64, nominal: bool) {
    let pts: Vec<[f64; 2]> = if nominal {
        d.points.iter().map(|p| [sx(p.mn.max(0.0)), sy(p.pn)]).collect()
    } else {
        let mut v = vec![[sx(0.0), sy(d.phi_pn_max_kip)]];
        v.extend(d.points.iter().map(|p| [sx(p.phi_mn.max(0.0)), sy(p.phi_pn)]));
        v
    };
    for w in pts.windows(2) {
        items.push(Item::Line { a: w[0], b: w[1], stroke: if nominal { Stroke::Hidden } else { Stroke::Outline } });
    }
}

/// φPn–φMn about the strong axis (solid), Pn–Mn (dashed), the balanced
/// point, and each combination's (Mc, Pu) as a dot. The tag of the dot that
/// governs is drawn.
pub fn interaction_view(r: Option<&ConcreteColumnResult>) -> Sketch {
    let Some(r) = r else {
        return Sketch { items: vec![], warnings: vec!["Fix the inputs to draw the diagram.".into()], ..Default::default() };
    };
    let d = &r.strong;
    let m_max = d.points.iter().map(|p| p.mn).fold(0.0, f64::max).max(1.0);
    let m_dem = r.combos.iter().map(|c| c.mc).filter(|m| m.is_finite()).fold(0.0, f64::max);
    let m_top = m_max.max(m_dem) * 1.1;
    let p_top = d.po_kip.max(r.combos.iter().map(|c| c.pu).fold(0.0, f64::max)) * 1.05;
    let p_bot = -d.phi_pnt_kip / 0.9;
    let (wd, ht) = (8.0, 10.0);
    let sx = move |m: f64| m / m_top * wd;
    let sy = move |p: f64| (p - p_bot) / (p_top - p_bot) * ht;
    let mut items = vec![
        Item::Line { a: [0.0, sy(p_bot)], b: [0.0, sy(p_top)], stroke: Stroke::Outline },
        Item::Line { a: [0.0, sy(0.0)], b: [wd, sy(0.0)], stroke: Stroke::Outline },
    ];
    diagram(&mut items, d, &sx, &sy, true);
    diagram(&mut items, d, &sx, &sy, false);
    let ts = 0.28;
    let (bp, bm) = d.balanced;
    items.push(Item::Region { id: "balanced".into(), points: circle(sx(bm), sy(bp), 0.1, 8), fill: Fill::Concrete });
    items.push(note("balanced-t", [sx(bm) + 0.2, sy(bp)], format!("balanced {bp:.0} kips, {bm:.0} kip·ft"), ts, Anchor::Start));
    items.push(note("cap", [sx(0.0) + 0.1, sy(d.phi_pn_max_kip) + 0.15], format!("φPn,max {:.0} kips", d.phi_pn_max_kip), ts, Anchor::Start));
    let mut tips = std::collections::BTreeMap::new();
    for (k, c) in r.combos.iter().enumerate() {
        if !c.mc.is_finite() {
            continue;
        }
        let at = [sx(c.mc), sy(c.pu)];
        let gov = c.name == r.governing;
        items.push(Item::Region { id: format!("pt-{k}"), points: circle(at[0], at[1], if gov { 0.13 } else { 0.08 }, 8), fill: if gov { Fill::Opening } else { Fill::Structure } });
        if gov {
            items.push(note("gov", [at[0] + 0.25, at[1] - 0.1], format!("{}: {:.1} kips, {:.1} kip·ft", c.name, c.pu, c.mc), ts, Anchor::Start));
        }
        tips.insert(format!("pt-{k}"), format!("{}: Pu {:.1} kips, Mc {:.1} kip·ft, {:.0}%", c.name, c.pu, c.mc, c.ratio.max(c.ratio_weak) * 100.0));
    }
    let step = nice_step(m_top / 4.0);
    let mut m = 0.0;
    while m <= m_top + 1e-9 {
        items.push(note(&format!("mx{}", (m / step).round()), [sx(m), sy(p_bot) - 0.4], format!("{m:.0}"), ts, Anchor::Middle));
        m += step;
    }
    let step = nice_step((p_top - p_bot) / 5.0);
    let mut p = (p_bot / step).ceil() * step;
    let mut k = 0;
    while p <= p_top + 1e-9 {
        let p0 = if p.abs() < 1e-6 { 0.0 } else { p };
        items.push(note(&format!("py{k}"), [-0.15, sy(p)], format!("{p0:.0}"), ts, Anchor::End));
        k += 1;
        p += step;
    }
    items.push(note("xlabel", [wd / 2.0, sy(p_bot) - 0.8], "M, kip·ft (dashed: nominal Mn, Pn; solid: φ)".into(), ts, Anchor::Middle));
    items.push(note("ylabel", [0.0, sy(p_top) + 0.3], "P, kips".into(), ts, Anchor::Start));
    Sketch { items, warnings: vec![], tips, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::concrete_column::ConcreteColumnCalc;
    use ses_calc::Method;

    #[test]
    fn every_schema_path_exists_and_every_sketch_is_drawn() {
        let s = schema();
        let blank = serde_json::to_value(ConcreteColumnInput::default()).unwrap();
        assert!(s.validate(&blank).is_empty(), "{:?}", s.validate(&blank));
        let pictures = views(&ConcreteColumnInput::default());
        let mut round = ConcreteColumnInput::default();
        round.shape = Shape::Round;
        let pictures_round = views(&round);
        for g in &s.groups {
            if let Some(id) = &g.view {
                assert!(pictures.iter().any(|v| v.id == *id), "{id}");
            }
        }
        for spec in &s.inputs {
            assert!(s.groups.iter().any(|g| g.id == spec.group), "{}", spec.group);
            assert!(blank.pointer(&spec.path).is_some(), "missing {}", spec.path);
            if let Some(id) = &spec.sketch {
                let drawn = pictures.iter().chain(&pictures_round).any(|v| v.sketch.items.iter().any(|item| item.id() == Some(id.as_str())));
                assert!(drawn, "sketch {id} is not drawn");
            }
            for d in &spec.drives {
                assert!(GOVERNING.contains(&d.as_str()), "{d}");
            }
        }
        let out = ConcreteColumnCalc.evaluate(ses_calc::Inputs::new(&blank, &Default::default())).unwrap();
        let labels: Vec<_> = out.governing.iter().map(|g| g.label.clone()).collect();
        assert_eq!(labels, GOVERNING);
        for v in pictures.iter().chain(&pictures_round) {
            assert!(v.sketch.bounds().is_some(), "{} is empty", v.id);
        }
    }

    #[test]
    fn choosing_a_spiral_makes_it_round() {
        let mut v = serde_json::to_value(ConcreteColumnInput::default()).unwrap();
        ConcreteColumnCalc.edit(&mut v, "/transverse", json!("spiral"));
        let i: ConcreteColumnInput = serde_json::from_value(v).unwrap();
        assert_eq!(i.shape, Shape::Round);
        assert_eq!(i.tie_spacing_in, 2.5);
    }
}
