//! Pictures for the roof framing sheet.

use serde_json::Value;
use ses_calc::fbd::{Diagram, FreeBody, Role, num};
use ses_calc::sketch::{Anchor, Fill, Item, LoadKind, Sketch, Stroke, Unit, View};
use ses_wood::roof::{RoofInput, RoofKind, RoofResult, Strip, check, factored, merged, resolved};

pub fn views(i: &RoofInput) -> Vec<View> {
    let i = resolved(i);
    let r = check(&i);
    let r = r.as_ref().ok();
    let body = |id: &str, b: Option<FreeBody>, title: &str| b.map(|b| b.view()).unwrap_or_else(|| View { id: id.into(), title: title.into(), sketch: fix_me() });
    vec![
        View { id: "frame".into(), title: "The member and its bearings".into(), sketch: frame(&i) },
        body("gravity", r.map(|r| down_body(&i, r)), "Largest downward load"),
        body("uplift", r.map(|r| up_body(&i, r)), "Net uplift"),
        View { id: "wall".into(), title: "At the bearing".into(), sketch: r.map(|r| wall(&i, r)).unwrap_or_else(fix_me) },
        View { id: "section".into(), title: "Rafter at the birdsmouth".into(), sketch: if i.sizes_member() { section(&i) } else { fix_me() } },
        body("ridge", r.and_then(|r| ridge_body(r, "ridge")), "Ridge beam"),
        View { id: "ledger".into(), title: "Ledger at one stud".into(), sketch: r.and_then(ledger).unwrap_or_else(fix_me) },
        body("snow", r.and_then(|r| snow_body(&i, r)), "Uneven snow"),
    ]
}

pub fn views_value(input: &Value) -> Vec<View> {
    views(&serde_json::from_value::<RoofInput>(input.clone()).unwrap_or_default())
}

fn fix_me() -> Sketch {
    Sketch { items: vec![], warnings: vec!["Nothing to draw for these inputs.".into()], ..Default::default() }
}

fn rect(id: &str, x0: f64, y0: f64, x1: f64, y1: f64, fill: Fill) -> Item {
    Item::Region { id: id.into(), points: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], fill }
}

fn line(a: [f64; 2], b: [f64; 2]) -> Item {
    Item::Line { a, b, stroke: Stroke::Outline }
}

fn note(id: &str, at: [f64; 2], text: String, size: f64, anchor: Anchor) -> Item {
    Item::Note { id: id.into(), at, text, size, anchor }
}

/// The roof line from the side: a gable, one slope, or a girder's length.
pub fn frame(i: &RoofInput) -> Sketch {
    let l = i.span_ft.max(1.0);
    let (a, b) = (i.overhang_ft.max(0.0), if i.kind == RoofKind::Truss { i.overhang_right_ft.max(0.0) } else { 0.0 });
    let m = i.slope_in12 / 12.0;
    let t = 0.02 * l;
    let post = 0.18 * l;
    let mut items = vec![rect("wall-0", -t, -post, t, 0.0, Fill::Structure), rect("wall-1", l - t, -post, l + t, 0.0, Fill::Structure)];
    let ends = i.kind.ends();
    match i.kind {
        RoofKind::Truss => {
            let h = m * l / 2.0;
            items.push(Item::Region { id: "truss".into(), points: vec![[-a, -m * a], [l / 2.0, h], [l + b, -m * b], [l, 0.0], [0.0, 0.0]], fill: Fill::Structure });
            if b > 0.0 {
                items.push(Item::Dim { id: "over1".into(), a: [l, 0.0], b: [l + b, 0.0], offset: -1.25 * post, text: format!("{} ft", num(b)), input: Some("/overhang_right_ft".into()) });
            }
            items.push(note("slope", [l / 2.0, h + 0.05 * l], format!("{} in 12", num(i.slope_in12)), 0.03 * l, Anchor::Middle));
        }
        RoofKind::Girder => {
            items.push(rect("truss", 0.0, 0.0, l, 0.16 * l, Fill::Structure));
            items.push(note("slope", [l / 2.0, 0.21 * l], format!("holds {} ft trusses at {} in", num(i.carried_ft), num(i.spacing_in)), 0.03 * l, Anchor::Middle));
        }
        RoofKind::Rafter | RoofKind::Jack => {
            let d = 0.045 * l;
            items.push(Item::Region { id: "rafter".into(), points: vec![[-a, -m * a], [l, m * l], [l, m * l + d], [-a, -m * a + d]], fill: Fill::Structure });
            // What holds the top end.
            items[1] = if i.kind == RoofKind::Rafter {
                rect("wall-1", l, m * l - 1.6 * d, l + 1.5 * t, m * l + d, Fill::Structure)
            } else {
                rect("wall-1", l, -post, l + 2.0 * t, m * l + 0.2 * l, Fill::Structure)
            };
            items.push(note("slope", [0.45 * l, m * 0.45 * l + 0.1 * l], format!("{} in 12", num(i.slope_in12)), 0.03 * l, Anchor::End));
        }
    }
    items.push(Item::Dim { id: "span".into(), a: [0.0, -post], b: [l, -post], offset: -0.06 * l, text: format!("L = {} ft, {} to {}", num(i.span_ft), ends[0], ends[1]), input: Some("/span_ft".into()) });
    if a > 0.0 && i.kind != RoofKind::Girder {
        items.push(Item::Dim { id: "over0".into(), a: [-a, 0.0], b: [0.0, 0.0], offset: -1.25 * post, text: format!("{} ft", num(a)), input: Some("/overhang_ft".into()) });
    }
    Sketch { items, unit: Unit::Feet, ..Default::default() }
}

/// The member on its plan length with line loads and the two reactions.
fn body_of(id: &str, title: String, i: &RoofInput, strips: &[Strip], what: &str, role_names: [&str; 2]) -> FreeBody {
    let l = i.span_ft;
    let (a, b) = strips.iter().fold((0.0f64, l), |(a, b), s| (a.min(s.from), b.max(s.to)));
    let mut f = FreeBody::new(id, title);
    f.node("E", [a, 0.0]);
    f.node("A", [0.0, 0.0]);
    f.node("B", [l, 0.0]);
    f.node("F", [b, 0.0]);
    f.member("m", "E", "F", 0.02 * l, Fill::Structure);
    for s in strips {
        let what = if s.what.is_empty() { what.to_string() } else { s.what.clone() };
        f.line("m", s.from - a, s.to - a, s.w0, s.w1, [0.0, -1.0], what, Role::Applied);
    }
    f.hold("A", "B", [0.0, 1.0]);
    f.note(format!("A is the {}, B the {}. Lengths are on the plan.", role_names[0], role_names[1]));
    f
}

/// The bearing with the most load, as an index.
pub fn worst_down(i: &RoofInput, r: &RoofResult) -> usize {
    usize::from(r.combos[r.down[1]].high > r.combos[r.down[0]].low && i.kind.is_truss())
}

pub fn worst_up(i: &RoofInput, r: &RoofResult) -> usize {
    usize::from(r.uplift[1] > r.uplift[0] && i.kind.is_truss())
}

pub fn down_body(i: &RoofInput, r: &RoofResult) -> FreeBody {
    combo_body("gravity", "Largest downward load", i, r, r.down[worst_down(i, r)])
}

pub fn combo_body(id: &str, title: &str, i: &RoofInput, r: &RoofResult, combo: usize) -> FreeBody {
    let c = &r.combos[combo];
    body_of(id, format!("{title}, {}", c.name), i, &merged(&factored(c, &r.sets)), "w", i.kind.ends()).with_diagrams("m", &[])
}

pub fn up_body(i: &RoofInput, r: &RoofResult) -> FreeBody {
    combo_body("uplift", "Net uplift", i, r, r.up[worst_up(i, r)])
}

/// One load case alone, unfactored.
pub fn set_body(id: &str, title: &str, i: &RoofInput, r: &RoofResult, set: usize) -> FreeBody {
    let s = &r.sets[set];
    let name = if s.name.is_empty() { s.case.replace("D0", "D") } else { format!("{}, {}", s.case, s.name) };
    body_of(id, format!("{title}, {name} (unfactored)"), i, &s.strips, &s.case, i.kind.ends())
}

/// The worst uneven arrangement of the snow.
pub fn uneven(r: &RoofResult) -> Option<usize> {
    (0..r.sets.len()).filter(|k| r.sets[*k].case == "S" && r.sets[*k].name != "balanced").max_by(|a, b| r.sets[*a].low.max(r.sets[*a].high).total_cmp(&r.sets[*b].low.max(r.sets[*b].high)))
}

pub fn snow_body(i: &RoofInput, r: &RoofResult) -> Option<FreeBody> {
    let k = uneven(r).or_else(|| r.sets.iter().position(|s| s.case == "S"))?;
    Some(set_body("snow", "Snow", i, r, k))
}

/// The rafter's bending in its governing gravity combination.
pub fn bending_body(i: &RoofInput, r: &RoofResult) -> Option<FreeBody> {
    let k = r.rafter.as_ref()?;
    let c = r.combos.iter().position(|c| c.name == k.m_combo)?;
    let mut b = combo_body("rafter", "Rafter in bending", i, r, c);
    b.diagrams = Some(("m".into(), vec![Diagram::Shear, Diagram::Moment]));
    Some(b)
}

pub fn ridge_body(r: &RoofResult, id: &str) -> Option<FreeBody> {
    let k = r.ridge.as_ref()?;
    let b = ses_calc::fbd::simple_span(id, &format!("Ridge beam {}, {}", k.label, k.combo), k.span_ft, k.d / 12.0, &[], &[(0.0, k.span_ft, k.w_total, k.w_total, "Rafters and its own weight".into())], false);
    Some(b.with_diagrams("m", &[Diagram::Moment]))
}

/// The end of the member on its plate with the force down and the tie.
pub fn wall(i: &RoofInput, r: &RoofResult) -> Sketch {
    let c = &r.combos[r.down[worst_down(i, r)]];
    let down = if worst_down(i, r) == 1 { c.high } else { c.low };
    let up = r.uplift[worst_up(i, r)];
    let lb = i.seat_in;
    let h = 2.2 * lb;
    let mut items = vec![
        rect("member", -0.8 * lb, 0.0, 3.0 * lb, h, Fill::Structure),
        rect("plate", 0.0, -3.0, lb, 0.0, Fill::Structure),
        line([0.0, -1.5], [lb, -1.5]),
        Item::Dim { id: "seat".into(), a: [0.0, -3.0], b: [lb, -3.0], offset: -0.35 * lb, text: format!("{} in", num(lb)), input: Some("/seat_in".into()) },
        Item::Arrow { id: "down".into(), at: [lb / 2.0, h], dir: [0.0, -0.8 * lb], text: format!("{} lb down", num(down)), input: None },
        Item::Arrow { id: "up".into(), at: [2.4 * lb, h], dir: [0.0, 0.8 * lb], text: format!("{} lb net uplift", num(up)), input: Some("/tie".into()) },
    ];
    items.push(note("tie", [1.2 * lb, -1.5], format!("({}) {}", num(r.tie.each), r.tie.model), 0.28 * lb, Anchor::Start));
    Sketch { items, unit: Unit::Inches, ..Default::default() }.tinted("down", LoadKind::Combined).tinted("up", LoadKind::Wind)
}

/// The rafter over the wall, its birdsmouth cut out.
pub fn section(i: &RoofInput) -> Sketch {
    let d = ses_wood::SawnSection::from_nominal(i.nominal).d;
    let (cos, cut) = (i.cos(), i.cut_in.max(0.0));
    let m = i.slope_in12 / 12.0;
    let plumb = d / cos;
    let rise = cut * m;
    let (x0, x1) = (-1.6 * d, cut + 2.0 * d);
    // The seat runs from the heel (x = 0) inside to x = cut; the bottom edge
    // passes through its inside end.
    let bottom = |x: f64| m * (x - cut);
    let points = vec![[x0, bottom(x0)], [0.0, bottom(0.0)], [0.0, 0.0], [cut, 0.0], [x1, bottom(x1)], [x1, bottom(x1) + plumb], [x0, bottom(x0) + plumb]];
    let sin = m * cos;
    let mut items = vec![
        Item::Region { id: "rafter".into(), points, fill: Fill::Structure },
        rect("plate", 0.0, -3.0, cut.max(1.5), 0.0, Fill::Structure),
        line([0.0, -1.5], [cut.max(1.5), -1.5]),
        note("size", [x1 - 0.8 * d, bottom(x1 - 0.8 * d) + plumb + 0.35 * d], i.nominal.label().to_string(), 0.13 * d, Anchor::End),
    ];
    if cut > 0.0 {
        items.push(Item::Dim { id: "cut".into(), a: [0.0, -3.0], b: [cut, -3.0], offset: -0.25 * d, text: format!("seat {} in", num(cut)), input: Some("/cut_in".into()) });
    }
    if rise > 0.0 {
        items.push(note("depth", [cut + 0.35 * d, -0.3 * d], format!("cut {} in deep, d/4 = {} in", num(cut * sin), num(d / 4.0)), 0.11 * d, Anchor::Start));
    }
    Sketch { items, unit: Unit::Inches, ..Default::default() }
}

/// The ledger from the front at one stud, its nails and their load.
pub fn ledger(r: &RoofResult) -> Option<Sketch> {
    let k = r.ledger.as_ref()?;
    let d = k.d;
    let mut items = vec![rect("stud", -0.75, -0.6 * d, 0.75, 1.6 * d, Fill::Structure), rect("ledger", -1.3 * d, 0.0, 1.3 * d, d, Fill::Structure)];
    let n = k.per_stud.max(1.0) as usize;
    for j in 0..n {
        let y = if n == 1 { d / 2.0 } else { 0.15 * d + 0.7 * d * j as f64 / (n - 1) as f64 };
        let x = if n > 3 { if j % 2 == 0 { -0.35 } else { 0.35 } } else { 0.0 };
        items.push(rect(&format!("nail-{j}"), x - 0.08, y - 0.08, x + 0.08, y + 0.08, Fill::Concrete));
    }
    items.push(Item::Dim { id: "depth".into(), a: [1.3 * d, 0.0], b: [1.3 * d, d], offset: -0.25 * d, text: format!("{} ledger, {} in", k.nominal, num(d)), input: None });
    items.push(Item::Arrow { id: "down".into(), at: [-0.8 * d, d], dir: [0.0, -0.5 * d], text: format!("{} lb to each stud", num(k.down)), input: None });
    items.push(note("nails", [1.5, -0.35 * d], format!("({}) {}", num(k.per_stud), k.nail), 0.1 * d, Anchor::Start));
    Some(Sketch { items, unit: Unit::Inches, ..Default::default() }.tinted("down", LoadKind::Combined))
}
