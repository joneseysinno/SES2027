//! Pictures for the concrete column: the section with its bars
//! and ties, the column with its end moments and buckled shape, and the
//! P–M interaction diagram with every combination's demand point.

use serde_json::Value;
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, Unit, View};
use ses_concrete::column::{ConcreteColumnInput, ConcreteColumnResult, Interaction, Shape, check_column};

pub const GOVERNING: &[&str] = &["Axial and bending", "Axial, weak axis", "Slenderness kℓu/r", "Shear", "Steel ratio", "Bars", "Ties or spiral"];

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
    use crate::concrete_column::{ConcreteColumnCalc, schema};
    use ses_concrete::column::Transverse;
    use serde_json::json;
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
            assert!(blank.pointer(&spec.path).is_some() || spec.path.starts_with("/own/"), "missing {}", spec.path);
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

    /// Every value the check works with has a box, and typing in it moves
    /// only the checks the box names.
    #[test]
    fn a_box_names_every_check_it_moves() {
        use ses_concrete::column::own::{OwnValues, assumed};
        let s = schema();
        for (name, ..) in OwnValues::FIELDS {
            assert!(s.input(&format!("/own/{name}")).is_some(), "{name} has no box");
        }
        let slender = ConcreteColumnInput { height_ft: 18.0, h_in: 14.0, ..ConcreteColumnInput::default() };
        let spiral = ConcreteColumnInput { shape: Shape::Round, transverse: Transverse::Spiral, tie_spacing_in: 2.5, ..slender.clone() };
        for i in [ConcreteColumnInput::default(), slender, spiral] {
            let ratios = |i: &ConcreteColumnInput| super::super::governing(&check_column(i).expect("a column"));
            let base = ratios(&i);
            for a in assumed(&i) {
                let spec = s.input(&format!("/own/{}", a.name)).expect("a box");
                let mut typed = serde_json::to_value(&i).expect("json");
                typed["own"] = json!({ a.name: if a.value == 0.0 { 0.1 } else { a.value * 0.9 } });
                let t: ConcreteColumnInput = serde_json::from_value(typed).expect("an input");
                for (g, b) in ratios(&t).iter().zip(&base) {
                    assert!(g.ratio == b.ratio || (g.ratio - b.ratio).abs() < 1e-9 || spec.drives.contains(&g.label), "{} moves {}", a.name, g.label);
                }
            }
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
