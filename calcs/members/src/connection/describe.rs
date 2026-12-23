//! Pictures of a connection: the joint as built, the yield modes side by
//! side, and how much of the joint each combination uses.

use ses_calc::fbd::num;
use ses_calc::sketch::{Anchor, Fill, Item, Sketch, Stroke, Unit, View};
use ses_wood::connection::{ConnectionInput, ConnectionResult, Fastener, FastenerCalc, Kind, Layout, Main, check, fasteners};

pub fn views(i: &ConnectionInput) -> Vec<View> {
    let r = check(i).ok();
    let mut out = vec![joint(i, r.as_ref())];
    if let Some(r) = &r {
        if let Some(f) = &r.fastener {
            out.push(modes(f));
        }
        out.push(used(r));
    }
    out
}

fn view(id: &str, title: &str, sketch: Sketch) -> View {
    View { id: id.into(), title: title.into(), sketch }
}

fn rect(id: &str, x: [f64; 2], y: [f64; 2], fill: Fill) -> Item {
    Item::Region { id: id.into(), points: vec![[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]], fill }
}

fn line(a: [f64; 2], b: [f64; 2], stroke: Stroke) -> Item {
    Item::Line { a, b, stroke }
}

fn label(id: &str, at: [f64; 2], text: impl Into<String>) -> Item {
    Item::Label { id: id.into(), at, text: text.into(), input: None }
}

fn dim(id: &str, a: [f64; 2], b: [f64; 2], offset: f64, text: String, input: &str) -> Item {
    Item::Dim { id: id.into(), a, b, offset, text, input: Some(input.into()) }
}

fn arrow(id: &str, at: [f64; 2], dir: [f64; 2], text: &str) -> Item {
    Item::Arrow { id: id.into(), at, dir, text: text.into(), input: None }
}

fn inches(items: Vec<Item>) -> Sketch {
    Sketch { items, ..Default::default() }.in_units(Unit::Inches)
}

/// The joint as built, in inches.
pub fn joint(i: &ConnectionInput, r: Option<&ConnectionResult>) -> View {
    let name = r.map(|r| r.label.clone()).unwrap_or_else(|| i.kind.label().into());
    let items = match i.kind {
        Kind::Fasteners => fastened(i, r.and_then(|r| r.fastener.as_ref())),
        Kind::Hanger => hanger(i),
        Kind::Strap => strap(),
        Kind::Angle => angle(),
        Kind::PostBase => base(i),
        Kind::PostCap => cap(i),
    };
    view("joint", &format!("The joint: {name}"), inches(items))
}

/// Section through the joint: the side member, the main member and the
/// fasteners of one row, up to five of them.
fn fastened(i: &ConnectionInput, f: Option<&FastenerCalc>) -> Vec<Item> {
    let len = f.map(|f| f.len).filter(|l| *l > 0.0);
    let (ts, tm) = (i.side_t_in.max(0.25), i.main_t_in.max(0.5));
    // A main member deeper than the point is cut short.
    let shown = tm.min(len.map_or(tm, |l| (l - ts).max(1.0) + 1.5)).min(12.0);
    let s = i.spacing_in.max(0.5);
    let n = match i.layout {
        Layout::Group => (i.per_row.max(1.0) as usize).min(5),
        Layout::Line => 3,
    };
    let end = if i.layout == Layout::Line { s / 2.0 } else { i.end_in.max(0.5) };
    let top = 2.0 * end + (n as f64 - 1.0) * s;
    let main = if i.main == Main::Concrete { Fill::Concrete } else { Fill::Structure };
    let mut out = vec![rect("main", [0.0, shown], [0.0, top], main), rect("side", [-ts, 0.0], [0.0, top], Fill::Diagram)];
    if i.double_shear {
        out.push(rect("side2", [shown, shown + ts], [0.0, top], Fill::Diagram));
    }
    let tip = match (i.fastener, len) {
        (Fastener::Bolt, _) | (_, None) => shown + if i.double_shear { ts } else { 0.0 },
        (_, Some(l)) => (l - ts).min(shown),
    };
    for k in 0..n {
        let y = end + k as f64 * s;
        if i.toe_nail {
            let l = len.unwrap_or(3.0);
            let (sin, cos) = 30f64.to_radians().sin_cos();
            let up = l / 3.0 * sin / cos;
            out.push(line([-l / 3.0, y + up], [-l / 3.0 + l * cos, y + up - l * sin], Stroke::Rebar));
        } else {
            out.push(line([-ts, y], [tip, y], Stroke::Rebar));
        }
    }
    out.push(dim("ts", [-ts, 0.0], [0.0, 0.0], -0.12 * top, format!("ts = {} in", num(i.side_t_in)), "/side_t_in"));
    out.push(dim("tm", [0.0, 0.0], [shown, 0.0], -0.3 * top, format!("tm = {} in{}", num(i.main_t_in), if shown < tm { " (cut)" } else { "" }), "/main_t_in"));
    if n > 1 {
        out.push(dim("s", [shown, end], [shown, end + s], -0.35 * top, format!("s = {} in", num(s)), "/spacing_in"));
    }
    if i.layout == Layout::Group && !i.double_shear && !i.toe_nail {
        out.push(dim("end", [-ts, 0.0], [-ts, end], 0.35 * top, format!("end {} in", num(i.end_in)), "/end_in"));
    }
    out.push(arrow("V", [-ts / 2.0, top], [0.0, -0.3 * top], "V"));
    out.push(label("size", [shown / 2.0, top + 0.12 * top], fasteners::size_label(i)));
    out
}

/// A joist in its hanger on the face of the carrying member.
fn hanger(i: &ConnectionInput) -> Vec<Item> {
    let (d, t) = (i.member_d_in.max(2.0), i.carrier_t_in.max(1.0));
    vec![
        rect("carrier", [-t, 0.0], [-0.5, d], Fill::Concrete),
        rect("member", [0.1, 2.2 * d], [0.0, d], Fill::Structure),
        line([0.0, -0.1], [0.0, 0.75 * d], Stroke::Rebar),
        line([0.0, -0.1], [2.0, -0.1], Stroke::Rebar),
        line([2.0, -0.1], [2.0, 0.6 * d], Stroke::Outline),
        dim("d", [2.2 * d, 0.0], [2.2 * d, d], -0.2 * d, format!("d = {} in", num(i.member_d_in)), "/member_d_in"),
        arrow("P", [1.1 * d, d], [0.0, -0.35 * d], "P"),
        label("held", [1.2 * d, 0.45 * d], format!("{} in wide", num(i.member_b_in))),
    ]
}

/// Two pieces end to end with the strap across the joint.
fn strap() -> Vec<Item> {
    let mut out = vec![
        rect("left", [-14.0, -0.1], [0.0, 5.5], Fill::Structure),
        rect("right", [0.1, 14.0], [0.0, 5.5], Fill::Structure),
        rect("strap", [-10.0, 10.0], [2.1, 3.4], Fill::Concrete),
        arrow("T1", [-19.0, 2.75], [-4.0, 0.0], "T"),
        arrow("T2", [19.0, 2.75], [4.0, 0.0], "T"),
        label("half", [0.0, 7.5], "half the nails at each end"),
    ];
    for k in 0..4 {
        for side in [-1.0, 1.0] {
            let x = side * (2.5 + 2.0 * k as f64);
            out.push(line([x, 2.5], [x, 3.0], Stroke::Outline));
        }
    }
    out
}

/// Blocking on a plate, held by an angle.
fn angle() -> Vec<Item> {
    vec![
        rect("plate", [-6.0, 6.0], [-3.0, 0.0], Fill::Concrete),
        rect("block", [-6.0, 0.0], [0.0, 9.25], Fill::Structure),
        line([0.0, 0.05], [0.0, 3.0], Stroke::Rebar),
        line([0.0, 0.05], [2.0, 0.05], Stroke::Rebar),
        label("clip", [6.0, 3.0], "angle"),
        label("way", [-3.0, 11.5], "the force runs along the plate"),
    ]
}

/// The post standing in its base on concrete.
fn base(i: &ConnectionInput) -> Vec<Item> {
    let b = i.post_b_in.max(1.5);
    vec![
        rect("pier", [-1.5 * b, 1.5 * b], [-1.5 * b, 0.0], Fill::Concrete),
        rect("post", [-b / 2.0, b / 2.0], [1.0, 3.0 * b], Fill::Structure),
        line([-b / 2.0, 1.0], [-b / 2.0, 0.9 * b + 1.0], Stroke::Rebar),
        line([b / 2.0, 1.0], [b / 2.0, 0.9 * b + 1.0], Stroke::Rebar),
        line([-b / 2.0, 1.0], [b / 2.0, 1.0], Stroke::Rebar),
        line([0.0, 1.0], [0.0, -1.1 * b], Stroke::Rebar),
        dim("b", [-b / 2.0, 3.0 * b], [b / 2.0, 3.0 * b], 0.3 * b, format!("{} × {} in", num(i.post_b_in), num(i.post_d_in)), "/post_b_in"),
        label("anchor", [1.1 * b, -0.7 * b], "anchor"),
    ]
}

/// A beam in its cap on the post.
fn cap(i: &ConnectionInput) -> Vec<Item> {
    let b = i.post_d_in.max(1.5);
    let right = if i.beam_ends { b / 2.0 } else { 2.5 * b };
    vec![
        rect("post", [-b / 2.0, b / 2.0], [-3.0 * b, 0.0], Fill::Structure),
        rect("beam", [-2.5 * b, right], [0.1, 1.8 * b], Fill::Structure),
        rect("cap", [-b, if i.beam_ends { b / 2.0 } else { b }], [0.0, 0.7 * b], Fill::Concrete),
        rect("straps", [-0.3 * b, 0.3 * b], [-b, 0.0], Fill::Concrete),
        arrow("P", [0.0, 1.8 * b], [0.0, -0.6 * b], "P"),
        label("wide", [-1.6 * b, 2.2 * b], format!("beam {} in wide", num(i.member_b_in))),
    ]
}

/// Bars across the page, longest is 100 wide, each under its name.
fn bars(rows: &[(String, f64, String)], strong: usize) -> Vec<Item> {
    let top = rows.iter().map(|r| r.1).fold(1e-9, f64::max);
    let mut out = Vec::new();
    let count = rows.len();
    for (k, (name, v, text)) in rows.iter().enumerate() {
        let y = (count - k) as f64 * 14.0;
        let w = (100.0 * v / top).max(0.3);
        out.push(rect(&format!("bar{k}"), [0.0, w], [y, y + 4.5], if k == strong { Fill::Structure } else { Fill::Diagram }));
        out.push(Item::Note { id: format!("name{k}"), at: [0.0, y + 6.5], text: format!("{name}: {text}"), size: 3.6, anchor: Anchor::Start });
    }
    out
}

/// What gives in a yield mode.
pub fn mode_text(mode: &str) -> &'static str {
    match mode {
        "Im" => "main crushes",
        "Is" => "side crushes",
        "II" => "dowel turns",
        "IIIm" => "bends in main",
        "IIIs" => "bends in side",
        _ => "bends twice",
    }
}

/// What each way of yielding would hold: the shortest bar is Z.
pub fn modes(f: &FastenerCalc) -> View {
    let rows: Vec<_> = f.modes.iter().map(|(n, z)| (format!("{n}, {}", mode_text(n)), *z, format!("{} lb", num(z.round())))).collect();
    let strong = f.modes.iter().position(|m| m.0 == f.governs).unwrap_or(0);
    view("modes", "Yield modes of one fastener: the shortest is Z", Sketch { items: bars(&rows, strong), ..Default::default() })
}

/// How much of the joint each loaded combination uses: the six that use
/// the most. The table beside the forces has them all.
pub fn used(r: &ConnectionResult) -> View {
    let mut worst: Vec<_> = r.combos.iter().filter(|c| c.ratio > 0.0).collect();
    worst.sort_by(|a, b| b.ratio.total_cmp(&a.ratio));
    worst.truncate(6);
    let rows: Vec<_> = worst.iter().map(|c| (c.name.clone(), c.ratio, format!("{:.0}%", 100.0 * c.ratio))).collect();
    view("used", "Part of the capacity the worst combinations use", Sketch { items: bars(&rows, 0), ..Default::default() })
}
